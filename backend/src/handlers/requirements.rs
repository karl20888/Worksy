use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        requirement::{self, is_valid_priority, is_valid_status, STATUS_DRAFT},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateRequirementPayload {
    pub title: String,
    pub content: Option<String>,
    pub priority: Option<String>,
    pub extras: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRequirementPayload {
    pub title: Option<String>,
    pub content: Option<String>,
    pub priority: Option<String>,
    pub extras: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct ListRequirementsQuery {
    pub status: Option<String>,
    pub priority: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RequirementView {
    pub id: i64,
    pub project_id: i64,
    pub key: String,
    pub title: String,
    pub content: Option<String>,
    pub status: String,
    pub priority: String,
    pub author_id: i64,
    pub extras: JsonValue,
    pub created_at: String,
    pub updated_at: String,
}

impl From<requirement::Model> for RequirementView {
    fn from(m: requirement::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            content: m.content,
            status: m.status,
            priority: m.priority,
            author_id: m.author_id,
            extras: m.extras,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

// ============ Handlers ============

pub async fn list_requirements(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Query(query): Query<ListRequirementsQuery>,
) -> ApiResult<Json<Vec<RequirementView>>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    let mut find = requirement::Entity::find()
        .filter(requirement::Column::ProjectId.eq(project_id))
        .filter(requirement::Column::DeletedAt.is_null());

    if let Some(s) = query.status {
        if !is_valid_status(&s) {
            return Err(ApiError::BadRequest("非法的状态".into()));
        }
        find = find.filter(requirement::Column::Status.eq(s));
    }
    if let Some(p) = query.priority {
        if !is_valid_priority(&p) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
        find = find.filter(requirement::Column::Priority.eq(p));
    }
    if let Some(q) = query.q.as_ref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", q.trim());
        find = find.filter(
            requirement::Column::Title
                .like(&like)
                .or(requirement::Column::Content.like(&like)),
        );
    }

    let rows = find
        .order_by_desc(requirement::Column::UpdatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(RequirementView::from).collect()))
}

pub async fn create_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateRequirementPayload>,
) -> ApiResult<Json<RequirementView>> {
    ensure_role_in(
        &state.db,
        project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;

    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }

    let priority = payload.priority.unwrap_or_else(|| "p2".to_string());
    if !is_valid_priority(&priority) {
        return Err(ApiError::BadRequest("非法的优先级".into()));
    }

    let now = time::now();
    let txn = state.db.begin().await?;

    let proj = project::Entity::find_by_id(project_id)
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    let seq = proj.next_requirement_seq;
    let key = format!("{}-REQ-{}", proj.key, seq);
    let proj_id = proj.id;
    let org_id = proj.org_id;

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_requirement_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let am = requirement::ActiveModel {
        org_id: Set(org_id),
        project_id: Set(proj_id),
        key: Set(key),
        title: Set(payload.title),
        content: Set(payload.content),
        status: Set(STATUS_DRAFT.to_string()),
        priority: Set(priority),
        author_id: Set(user.id),
        extras: Set(payload.extras.unwrap_or_else(|| JsonValue::Object(Default::default()))),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;

    Ok(Json(RequirementView::from(inserted)))
}

pub async fn get_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<RequirementView>> {
    let row = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;
    ensure_member(&state.db, row.project_id, &user).await?;
    Ok(Json(RequirementView::from(row)))
}

pub async fn update_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateRequirementPayload>,
) -> ApiResult<Json<RequirementView>> {
    let row = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;

    // 根据当前状态决定允许的角色
    let allowed_roles: &[&str] = match row.status.as_str() {
        // draft: PO 可继续打磨
        requirement::STATUS_DRAFT => &[ROLE_OWNER, ROLE_PM, ROLE_PO],
        // rejected: PO 可修改后再提交
        requirement::STATUS_REJECTED => &[ROLE_OWNER, ROLE_PM, ROLE_PO],
        // reviewing / approved / archived: PO 不再可改，仅 owner/pm
        _ => &[ROLE_OWNER, ROLE_PM],
    };
    ensure_role_in(&state.db, row.project_id, &user, allowed_roles).await?;

    if let Some(title) = payload.title.as_ref() {
        if title.trim().is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
    }
    if let Some(priority) = payload.priority.as_ref() {
        if !is_valid_priority(priority) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
    }

    let mut am: requirement::ActiveModel = row.into();
    if let Some(title) = payload.title {
        am.title = Set(title);
    }
    if let Some(content) = payload.content {
        am.content = Set(Some(content));
    }
    if let Some(priority) = payload.priority {
        am.priority = Set(priority);
    }
    if let Some(extras) = payload.extras {
        am.extras = Set(extras);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    Ok(Json(RequirementView::from(updated)))
}

pub async fn delete_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let mut am: requirement::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}
