use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, JoinType, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, RelationTrait, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use validator::Validate;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_perm, ensure_role_in},
    },
    entity::{
        project::{self, STATUS_ACTIVE, STATUS_ARCHIVED},
        project_member::{self, ROLE_OWNER},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize, Validate)]
pub struct CreateProjectPayload {
    #[validate(length(min = 2, max = 20))]
    pub key: String,
    #[validate(length(min = 1, max = 100))]
    pub name: String,
    #[validate(length(max = 2000))]
    pub description: Option<String>,
}

#[derive(Debug, Deserialize, Validate)]
pub struct UpdateProjectPayload {
    #[validate(length(min = 1, max = 100))]
    pub name: Option<String>,
    #[validate(length(max = 2000))]
    pub description: Option<String>,
    pub status: Option<String>,
    /// 看板列 WIP 限制（仅 owner/pm 可改）。结构 `{"doing":5,"reviewing":3}`。
    pub wip_limits: Option<JsonValue>,
    /// DoD 默认模板字符串数组（仅 owner/pm 可改）。
    pub dod_template: Option<JsonValue>,
}

#[derive(Debug, Serialize)]
pub struct ProjectView {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub owner_id: i64,
    pub wip_limits: Option<JsonValue>,
    pub dod_template: Option<JsonValue>,
    pub created_at: String,
    pub updated_at: String,
    /// 当前请求者在本项目内的角色（super_admin 但不是成员时为 None）
    pub my_role: Option<String>,
}

impl ProjectView {
    fn from_model(m: project::Model, my_role: Option<String>) -> Self {
        Self {
            id: m.id,
            key: m.key,
            name: m.name,
            description: m.description,
            status: m.status,
            owner_id: m.owner_id,
            wip_limits: m.wip_limits,
            dod_template: m.dod_template,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
            my_role,
        }
    }
}

// ============ Handlers ============

pub async fn list_projects(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<ProjectView>>> {
    let mut query = project::Entity::find()
        .filter(project::Column::DeletedAt.is_null())
        .filter(project::Column::OrgId.eq(user.org_id))
        .order_by_desc(project::Column::UpdatedAt);

    // 非 super_admin：仅看自己加入的项目
    if !user.is_super_admin() {
        query = query
            .join(JoinType::InnerJoin, project::Relation::Members.def())
            .filter(project_member::Column::UserId.eq(user.id));
    }

    let rows = query.all(&state.db).await?;
    let project_ids: Vec<i64> = rows.iter().map(|p| p.id).collect();
    let memberships = project_member::Entity::find()
        .filter(project_member::Column::UserId.eq(user.id))
        .filter(project_member::Column::ProjectId.is_in(project_ids))
        .all(&state.db)
        .await?;
    let role_map: std::collections::HashMap<i64, String> = memberships
        .into_iter()
        .map(|m| (m.project_id, m.role))
        .collect();

    let result = rows
        .into_iter()
        .map(|m| {
            let role = role_map.get(&m.id).cloned();
            ProjectView::from_model(m, role)
        })
        .collect();
    Ok(Json(result))
}

pub async fn create_project(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(payload): Json<CreateProjectPayload>,
) -> ApiResult<Json<ProjectView>> {
    validate_payload(&payload)?;
    if !is_valid_key(&payload.key) {
        return Err(ApiError::Validation(vec![(
            "key".into(),
            "项目 key 须字母开头，2-20 位字母/数字/减号".into(),
        )]));
    }

    let dup = project::Entity::find()
        .filter(project::Column::Key.eq(&payload.key))
        .filter(project::Column::DeletedAt.is_null())
        .count(&state.db)
        .await?;
    if dup > 0 {
        return Err(ApiError::Conflict("项目 key 已存在"));
    }

    let now = time::now();
    let txn = state.db.begin().await?;

    let project_am = project::ActiveModel {
        org_id: Set(user.org_id),
        key: Set(payload.key.clone()),
        name: Set(payload.name.clone()),
        description: Set(payload.description.clone()),
        status: Set(STATUS_ACTIVE.to_string()),
        owner_id: Set(user.id),
        next_work_item_seq: Set(1),
        next_test_case_seq: Set(1),
        next_drawing_seq: Set(1),
        next_design_seq: Set(1),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = project_am.insert(&txn).await?;

    let member_am = project_member::ActiveModel {
        project_id: Set(inserted.id),
        user_id: Set(user.id),
        role: Set(ROLE_OWNER.to_string()),
        joined_at: Set(now),
        ..Default::default()
    };
    member_am.insert(&txn).await?;

    txn.commit().await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_PROJECT_CREATE,
            target_type: audit::TARGET_PROJECT,
            target_id: inserted.id,
            project_id: Some(inserted.id),
            summary: format!("创建了项目「{}」({})", inserted.name, inserted.key),
            before: None,
            after: Some(serde_json::json!({
                "key": inserted.key,
                "name": inserted.name,
                "description": inserted.description,
            })),
        },
    )
    .await;

    Ok(Json(ProjectView::from_model(
        inserted,
        Some(ROLE_OWNER.to_string()),
    )))
}

pub async fn get_project(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<ProjectView>> {
    let row = project::Entity::find_by_id(id)
        .filter(project::Column::DeletedAt.is_null())
        .filter(project::Column::OrgId.eq(user.org_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let role = ensure_member(&state.db, id, &user).await?;
    Ok(Json(ProjectView::from_model(row, role)))
}

pub async fn update_project(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateProjectPayload>,
) -> ApiResult<Json<ProjectView>> {
    validate_payload(&payload)?;

    // 改 status（归档/激活）：需 project.archive 权限；其它编辑：需 project.edit 权限
    if payload.status.is_some() {
        ensure_perm(&state.db, id, &user, "project.archive").await?;
    } else {
        ensure_perm(&state.db, id, &user, "project.edit").await?;
    }

    let row = project::Entity::find_by_id(id)
        .filter(project::Column::DeletedAt.is_null())
        .filter(project::Column::OrgId.eq(user.org_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let old_name = row.name.clone();
    let old_desc = row.description.clone();
    let old_status = row.status.clone();
    let mut am: project::ActiveModel = row.into();
    if let Some(name) = payload.name {
        am.name = Set(name);
    }
    if let Some(desc) = payload.description {
        am.description = Set(Some(desc));
    }
    if let Some(status) = payload.status {
        if status != STATUS_ACTIVE && status != STATUS_ARCHIVED {
            return Err(ApiError::BadRequest(
                "status 只能是 active 或 archived".into(),
            ));
        }
        am.status = Set(status);
    }
    if let Some(wip) = payload.wip_limits {
        if !wip.is_object() {
            return Err(ApiError::BadRequest("wip_limits 必须是对象".into()));
        }
        am.wip_limits = Set(Some(wip));
    }
    if let Some(tpl) = payload.dod_template {
        if !tpl.is_array() {
            return Err(ApiError::BadRequest("dod_template 必须是字符串数组".into()));
        }
        am.dod_template = Set(Some(tpl));
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    let role = ensure_member(&state.db, id, &user).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_PROJECT_UPDATE,
            target_type: audit::TARGET_PROJECT,
            target_id: id,
            project_id: Some(id),
            summary: format!("更新了项目「{}」的设置", updated.name),
            before: Some(serde_json::json!({
                "name": old_name,
                "description": old_desc,
                "status": old_status,
            })),
            after: Some(serde_json::json!({
                "name": updated.name,
                "description": updated.description,
                "status": updated.status,
            })),
        },
    )
    .await;

    Ok(Json(ProjectView::from_model(updated, role)))
}

pub async fn delete_project(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_role_in(&state.db, id, &user, &[ROLE_OWNER]).await?;

    let row = project::Entity::find_by_id(id)
        .filter(project::Column::DeletedAt.is_null())
        .filter(project::Column::OrgId.eq(user.org_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let proj_key = row.key.clone();
    let proj_name = row.name.clone();
    let mut am: project::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_PROJECT_ARCHIVE,
            target_type: audit::TARGET_PROJECT,
            target_id: id,
            project_id: Some(id),
            summary: format!("归档了项目「{}」({})", proj_name, proj_key),
            before: None,
            after: None,
        },
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ============ helpers ============

fn is_valid_key(s: &str) -> bool {
    // 字母开头 + 后续字母/数字/减号，长度 2-20
    (2..=20).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub(crate) fn validate_payload<T: Validate>(p: &T) -> ApiResult<()> {
    if let Err(errors) = p.validate() {
        let fields = errors
            .field_errors()
            .into_iter()
            .map(|(field, errs)| {
                let msg = errs
                    .iter()
                    .map(|e| {
                        e.message
                            .clone()
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| e.code.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                (field.to_string(), msg)
            })
            .collect();
        return Err(ApiError::Validation(fields));
    }
    Ok(())
}
