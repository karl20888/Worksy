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
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        test_case::{self, review_can_transition, REVIEW_APPROVED, REVIEW_PENDING},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

pub async fn submit_review(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = test_case::Entity::find_by_id(tc_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("测试用例"));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_PENDING) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: test_case::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_PENDING.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_CASE_REVIEW_SUBMIT,
            target_type: audit::TARGET_TEST_CASE,
            target_id: tc_id,
            project_id: Some(row_pid),
            summary: format!("提交测试用例 {} 评审", row_key),
            before: Some(json!({ "review_status": from_str })),
            after: Some(json!({ "review_status": REVIEW_PENDING })),
        },
    )
    .await;

    Ok(Json(json!({ "review_status": REVIEW_PENDING })))
}

pub async fn approve_review(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = test_case::Entity::find_by_id(tc_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("测试用例"));
    }
    ensure_role_in(
        &state.db,
        row.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_APPROVED) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: test_case::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_APPROVED.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_CASE_REVIEW_APPROVE,
            target_type: audit::TARGET_TEST_CASE,
            target_id: tc_id,
            project_id: Some(row_pid),
            summary: format!("批准测试用例 {} 评审", row_key),
            before: Some(json!({ "review_status": from_str })),
            after: Some(json!({ "review_status": REVIEW_APPROVED })),
        },
    )
    .await;

    Ok(Json(json!({ "review_status": REVIEW_APPROVED })))
}
