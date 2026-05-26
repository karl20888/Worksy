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
use std::collections::HashMap;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        notification, project,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        requirement::{
            self, can_transition, is_valid_priority, is_valid_status, STATUS_APPROVED,
            STATUS_ARCHIVED, STATUS_DRAFT, STATUS_REJECTED, STATUS_REVIEWING,
        },
        requirement_review::{
            self, ACTION_APPROVE, ACTION_ARCHIVE, ACTION_REJECT, ACTION_REOPEN, ACTION_SUBMIT,
        },
        requirement_story_link, work_item,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        notify::lookup_email,
    },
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
    pub content: Option<Option<String>>,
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

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REQUIREMENT_CREATE,
            target_type: audit::TARGET_REQUIREMENT,
            target_id: inserted.id,
            project_id: Some(inserted.project_id),
            summary: format!("创建了 {}：{}", inserted.key, inserted.title),
            before: None,
            after: Some(serde_json::json!({
                "title": inserted.title,
                "priority": inserted.priority,
                "status": inserted.status,
            })),
        },
    )
    .await;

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
        // draft / rejected: PO 可继续打磨或修改后再提交
        requirement::STATUS_DRAFT | requirement::STATUS_REJECTED => {
            &[ROLE_OWNER, ROLE_PM, ROLE_PO]
        }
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

    let req_key = row.key.clone();
    let project_id_snap = row.project_id;

    let mut am: requirement::ActiveModel = row.into();
    if let Some(title) = payload.title {
        am.title = Set(title);
    }
    if let Some(content) = payload.content {
        am.content = Set(content);
    }
    if let Some(priority) = payload.priority {
        am.priority = Set(priority);
    }
    if let Some(extras) = payload.extras {
        am.extras = Set(extras);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REQUIREMENT_UPDATE,
            target_type: audit::TARGET_REQUIREMENT,
            target_id: updated.id,
            project_id: Some(project_id_snap),
            summary: format!("更新了 {}：{}", req_key, updated.title),
            before: None,
            after: Some(serde_json::json!({
                "title": updated.title,
                "priority": updated.priority,
                "status": updated.status,
            })),
        },
    )
    .await;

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

    let req_key = row.key.clone();
    let req_title = row.title.clone();
    let req_project_id = row.project_id;

    let mut am: requirement::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REQUIREMENT_DELETE,
            target_type: audit::TARGET_REQUIREMENT,
            target_id: id,
            project_id: Some(req_project_id),
            summary: format!("删除了 {}：{}", req_key, req_title),
            before: Some(serde_json::json!({ "key": req_key, "title": req_title })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ============ 状态机 + 评审时间线 ============

#[derive(Debug, Deserialize, Default)]
pub struct StatusActionPayload {
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReviewView {
    pub id: i64,
    pub actor_id: i64,
    pub action: String,
    pub reason: Option<String>,
    pub created_at: String,
}

impl From<requirement_review::Model> for ReviewView {
    fn from(m: requirement_review::Model) -> Self {
        Self {
            id: m.id,
            actor_id: m.actor_id,
            action: m.action,
            reason: m.reason,
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

/// 通用的状态迁移工具：找 → 鉴权 → 校验 can_transition → 事务（更新需求 + 插入 review）→ audit + 通知。
async fn transition_status(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    target_status: &str,
    action: &str,
    reason: Option<String>,
    allowed_roles: &[&str],
) -> ApiResult<RequirementView> {
    // 1. 找需求
    let row = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;

    // 2. 鉴权
    ensure_role_in(&state.db, row.project_id, user, allowed_roles).await?;

    // 3. 状态机合法性
    if !can_transition(&row.status, target_status) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let old_status = row.status.clone();
    let req_key = row.key.clone();
    let req_title = row.title.clone();
    let project_id_snap = row.project_id;
    let req_id = row.id;
    let org_id = row.org_id;
    let author_id = row.author_id;

    // 4. 事务：状态 + 时间线
    let now = time::now();
    let txn = state.db.begin().await?;

    let mut am: requirement::ActiveModel = row.into();
    am.status = Set(target_status.to_string());
    am.updated_at = Set(now);
    let updated = am.update(&txn).await?;

    let review_am = requirement_review::ActiveModel {
        org_id: Set(org_id),
        requirement_id: Set(req_id),
        actor_id: Set(user.id),
        action: Set(action.to_string()),
        reason: Set(reason.clone()),
        created_at: Set(now),
        ..Default::default()
    };
    review_am.insert(&txn).await?;

    txn.commit().await?;

    // 5. 取项目 key（用于通知 payload）
    let proj_key = project::Entity::find_by_id(project_id_snap)
        .one(&state.db)
        .await
        .ok()
        .flatten()
        .map(|p| p.key)
        .unwrap_or_default();

    // 6. 通知作者（动手的不是作者本人时）
    if author_id != user.id {
        let email = lookup_email(&state.db, author_id).await;
        let payload_json = serde_json::json!({
            "project_id": project_id_snap,
            "project_key": proj_key,
            "requirement_id": req_id,
            "key": req_key,
            "actor_id": user.id,
            "actor_name": user.username,
            "old_status": old_status,
            "new_status": target_status,
            "action": action,
            "reason": reason,
        });
        let title_msg = format!(
            "{} 把需求 {} 从「{}」推到「{}」",
            user.username, req_key, old_status, target_status
        );
        let _ = state
            .notifier
            .emit(
                &state.db,
                author_id,
                notification::KIND_REQUIREMENT_TRANSITION,
                &title_msg,
                Some(&req_title),
                payload_json,
                email.as_deref(),
            )
            .await;
    }

    // 7. 审计
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REQUIREMENT_TRANSITION,
            target_type: audit::TARGET_REQUIREMENT,
            target_id: req_id,
            project_id: Some(project_id_snap),
            summary: format!(
                "把需求 {} 从「{}」推到「{}」",
                req_key, old_status, target_status
            ),
            before: Some(serde_json::json!({ "status": old_status })),
            after: Some(serde_json::json!({
                "status": target_status,
                "action": action,
                "reason": reason,
            })),
        },
    )
    .await;

    Ok(RequirementView::from(updated))
}

pub async fn submit_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let view = transition_status(
        &state,
        &user,
        id,
        STATUS_REVIEWING,
        ACTION_SUBMIT,
        payload.reason,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;
    Ok(Json(view))
}

pub async fn approve_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let view = transition_status(
        &state,
        &user,
        id,
        STATUS_APPROVED,
        ACTION_APPROVE,
        payload.reason,
        &[ROLE_OWNER, ROLE_PM],
    )
    .await?;
    Ok(Json(view))
}

pub async fn reject_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    // reject 必须给出理由
    let reason = payload
        .reason
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .ok_or_else(|| ApiError::BadRequest("驳回时必须填写理由".into()))?;

    let view = transition_status(
        &state,
        &user,
        id,
        STATUS_REJECTED,
        ACTION_REJECT,
        Some(reason),
        &[ROLE_OWNER, ROLE_PM],
    )
    .await?;
    Ok(Json(view))
}

pub async fn archive_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let view = transition_status(
        &state,
        &user,
        id,
        STATUS_ARCHIVED,
        ACTION_ARCHIVE,
        payload.reason,
        &[ROLE_OWNER, ROLE_PM],
    )
    .await?;
    Ok(Json(view))
}

pub async fn reopen_requirement(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let view = transition_status(
        &state,
        &user,
        id,
        STATUS_DRAFT,
        ACTION_REOPEN,
        payload.reason,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;
    Ok(Json(view))
}

pub async fn list_reviews(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<ReviewView>>> {
    let row = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;
    ensure_member(&state.db, row.project_id, &user).await?;

    let rows = requirement_review::Entity::find()
        .filter(requirement_review::Column::RequirementId.eq(id))
        .order_by_asc(requirement_review::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(ReviewView::from).collect()))
}

// ============ requirements ↔ Story 多对多关联 ============

#[derive(Debug, Deserialize)]
pub struct AddLinkPayload {
    pub work_item_id: i64,
}

#[derive(Debug, Serialize)]
pub struct LinkedStoryView {
    pub work_item_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
    pub assignee_id: Option<i64>,
    pub linked_by: i64,
    pub linked_at: String,
}

#[derive(Debug, Serialize)]
pub struct LinkedRequirementView {
    pub requirement_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
}

/// GET /api/requirements/:id/links
pub async fn list_requirement_links(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<LinkedStoryView>>> {
    let row = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;
    ensure_member(&state.db, row.project_id, &user).await?;

    let links = requirement_story_link::Entity::find()
        .filter(requirement_story_link::Column::RequirementId.eq(id))
        .order_by_asc(requirement_story_link::Column::CreatedAt)
        .all(&state.db)
        .await?;

    // 批量拉 work_items，避免 N+1
    let wi_ids: Vec<i64> = links.iter().map(|l| l.work_item_id).collect();
    let wis: Vec<work_item::Model> = if wi_ids.is_empty() {
        Vec::new()
    } else {
        work_item::Entity::find()
            .filter(work_item::Column::Id.is_in(wi_ids))
            .filter(work_item::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?
    };
    let wi_map: HashMap<i64, work_item::Model> =
        wis.into_iter().map(|w| (w.id, w)).collect();

    let views: Vec<LinkedStoryView> = links
        .into_iter()
        .filter_map(|link| {
            wi_map.get(&link.work_item_id).map(|wi| LinkedStoryView {
                work_item_id: wi.id,
                key: wi.key.clone(),
                title: wi.title.clone(),
                status: wi.status.clone(),
                assignee_id: wi.assignee_id,
                linked_by: link.linked_by,
                linked_at: link.created_at.to_rfc3339(),
            })
        })
        .collect();

    Ok(Json(views))
}

/// POST /api/requirements/:id/links
pub async fn add_requirement_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<AddLinkPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let req = requirement::Entity::find_by_id(id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;

    ensure_role_in(
        &state.db,
        req.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;

    let wi = work_item::Entity::find_by_id(payload.work_item_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;

    if wi.project_id != req.project_id {
        return Err(ApiError::BadRequest(
            "工作项与需求不在同一项目".into(),
        ));
    }
    if wi.r#type != work_item::TYPE_STORY {
        return Err(ApiError::BadRequest(
            "只能关联 Story 类型的工作项".into(),
        ));
    }

    // 直接 insert，依赖复合主键的 UNIQUE 约束抵御并发
    // 命中重复时再查一次：若已存在则视为并发对手已写入，幂等返回 200
    let now = time::now();
    let am = requirement_story_link::ActiveModel {
        requirement_id: Set(req.id),
        work_item_id: Set(wi.id),
        org_id: Set(req.org_id),
        linked_by: Set(user.id),
        created_at: Set(now),
    };

    match am.insert(&state.db).await {
        Ok(_) => {
            // 真正首次插入，才记录审计
            audit::log(
                &state.db,
                AuditEntry {
                    org_id: user.org_id,
                    actor_id: user.id,
                    action: audit::ACTION_REQUIREMENT_LINK,
                    target_type: audit::TARGET_REQUIREMENT,
                    target_id: req.id,
                    project_id: Some(req.project_id),
                    summary: format!("关联了 Story {} 到需求 {}", wi.key, req.key),
                    before: None,
                    after: Some(serde_json::json!({
                        "work_item_id": wi.id,
                        "work_item_key": wi.key,
                    })),
                },
            )
            .await;
        }
        Err(err) => {
            // 重查复合主键，若已存在 → 并发胜出者已写入，幂等吞下
            let exists = requirement_story_link::Entity::find_by_id((req.id, wi.id))
                .one(&state.db)
                .await?;
            if exists.is_none() {
                // 真正的插入错误，向上传递
                return Err(ApiError::Internal(anyhow::anyhow!(err)));
            }
            // 已存在：不再 audit，避免并发重试制造重复审计
        }
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// DELETE /api/requirements/:req_id/links/:wi_id
pub async fn remove_requirement_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((req_id, wi_id)): Path<(i64, i64)>,
) -> ApiResult<Json<serde_json::Value>> {
    let req = requirement::Entity::find_by_id(req_id)
        .filter(requirement::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("需求"))?;

    ensure_role_in(
        &state.db,
        req.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;

    // 幂等：找不到也返回 OK
    requirement_story_link::Entity::delete_by_id((req_id, wi_id))
        .exec(&state.db)
        .await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REQUIREMENT_UNLINK,
            target_type: audit::TARGET_REQUIREMENT,
            target_id: req_id,
            project_id: Some(req.project_id),
            summary: format!("解除了需求 {} 与 Story #{} 的关联", req.key, wi_id),
            before: Some(serde_json::json!({ "work_item_id": wi_id })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// GET /api/work-items/:id/requirements
pub async fn list_work_item_requirements(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<LinkedRequirementView>>> {
    let wi = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    let links = requirement_story_link::Entity::find()
        .filter(requirement_story_link::Column::WorkItemId.eq(id))
        .order_by_asc(requirement_story_link::Column::CreatedAt)
        .all(&state.db)
        .await?;

    // 批量拉 requirements，避免 N+1
    let req_ids: Vec<i64> = links.iter().map(|l| l.requirement_id).collect();
    let reqs: Vec<requirement::Model> = if req_ids.is_empty() {
        Vec::new()
    } else {
        requirement::Entity::find()
            .filter(requirement::Column::Id.is_in(req_ids))
            .filter(requirement::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?
    };
    let req_map: HashMap<i64, requirement::Model> =
        reqs.into_iter().map(|r| (r.id, r)).collect();

    let views: Vec<LinkedRequirementView> = links
        .into_iter()
        .filter_map(|link| {
            req_map.get(&link.requirement_id).map(|r| LinkedRequirementView {
                requirement_id: r.id,
                key: r.key.clone(),
                title: r.title.clone(),
                status: r.status.clone(),
            })
        })
        .collect();

    Ok(Json(views))
}
