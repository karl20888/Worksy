use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, EntityTrait};
use serde_json::json;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project_member::{ROLE_OWNER, ROLE_PM},
        work_item::{self, review_can_transition, REVIEW_APPROVED, REVIEW_PENDING, TYPE_STORY},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

/// POST /work-items/:id/review/submit
/// 任何项目成员可提交 / 重新提交 Story 评审。
pub async fn submit_review(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item::Entity::find_by_id(wi_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("工作项"));
    }
    if row.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest("仅 Story 类型支持评审".into()));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_PENDING) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: work_item::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_PENDING.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_WORK_ITEM_REVIEW_SUBMIT,
            target_type: audit::TARGET_WORK_ITEM,
            target_id: wi_id,
            project_id: Some(row_pid),
            summary: format!("提交 Story {} 评审", row_key),
            before: Some(json!({"review_status": from_str})),
            after: Some(json!({"review_status": REVIEW_PENDING})),
        },
    )
    .await;

    Ok(Json(json!({"review_status": REVIEW_PENDING})))
}

/// POST /work-items/:id/review/approve
/// 仅 OWNER / PM 可批准（pending → approved）。
pub async fn approve_review(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item::Entity::find_by_id(wi_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("工作项"));
    }
    if row.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest("仅 Story 类型支持评审".into()));
    }
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_APPROVED) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: work_item::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_APPROVED.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_WORK_ITEM_REVIEW_APPROVE,
            target_type: audit::TARGET_WORK_ITEM,
            target_id: wi_id,
            project_id: Some(row_pid),
            summary: format!("批准 Story {} 评审", row_key),
            before: Some(json!({"review_status": from_str})),
            after: Some(json!({"review_status": REVIEW_APPROVED})),
        },
    )
    .await;

    Ok(Json(json!({"review_status": REVIEW_APPROVED})))
}
