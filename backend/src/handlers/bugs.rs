use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        notification,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_QA},
        test_run,
        work_item::{self, bug_action_to_target, bug_can_transition, BUG_STATUS_OPEN, TYPE_BUG},
    },
    error::{ApiError, ApiResult},
    services::{audit, notify::lookup_email},
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct BugTransitionPayload {
    /// "assign" | "fix" | "verify" | "close" | "reopen"
    pub action: String,
    pub reason: Option<String>,
    /// 可选 —— verify 时关联证明修复的 test_run_id
    pub test_run_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct RelatedRun {
    pub run_id: i64,
    pub test_case_id: i64,
    pub result: String,
    pub executed_at: String,
}

#[derive(Debug, Serialize)]
pub struct BugExtrasView {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub bug_status: Option<String>,
    pub extras: JsonValue,
    pub related_runs: Vec<RelatedRun>,
}

pub async fn bug_transition(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<BugTransitionPayload>,
) -> ApiResult<Json<JsonValue>> {
    let row = work_item::Entity::find_by_id(wi_id)
        .one(&state.db)
        .await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound("Bug"))?;
    if row.r#type != TYPE_BUG {
        return Err(ApiError::BadRequest("仅 Bug 类型工作项支持此操作".into()));
    }
    let target = bug_action_to_target(&payload.action)
        .ok_or_else(|| ApiError::BadRequest("非法的 action".into()))?;
    let from = row
        .bug_status
        .clone()
        .unwrap_or_else(|| BUG_STATUS_OPEN.to_string());
    if !bug_can_transition(&from, target) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    // 按 action 决定可操作角色
    let allowed_roles: &[&str] = match payload.action.as_str() {
        "assign" | "fix" => &[ROLE_OWNER, ROLE_PM, ROLE_DEV],
        "verify" | "close" => &[ROLE_OWNER, ROLE_PM, ROLE_QA],
        "reopen" => {
            if row.reporter_id == user.id {
                &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV]
            } else {
                &[ROLE_OWNER, ROLE_PM, ROLE_QA]
            }
        }
        _ => return Err(ApiError::BadRequest("非法的 action".into())),
    };
    ensure_role_in(&state.db, row.project_id, &user, allowed_roles).await?;

    let mut am: work_item::ActiveModel = row.clone().into();
    am.bug_status = Set(Some(target.to_string()));
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    // Audit
    audit::log(
        &state.db,
        audit::AuditEntry {
            org_id: 1,
            actor_id: user.id,
            action: audit::ACTION_BUG_TRANSITION,
            target_type: audit::TARGET_WORK_ITEM,
            target_id: updated.id,
            project_id: Some(updated.project_id),
            summary: format!("Bug {} {} → {}", updated.key, from, target),
            before: Some(json!({ "bug_status": from })),
            after: Some(json!({
                "bug_status": target,
                "action": payload.action,
                "reason": payload.reason,
                "test_run_id": payload.test_run_id,
            })),
        },
    )
    .await;

    // 按 action 通知（自己改自己不通知）
    let kind = match payload.action.as_str() {
        "assign" => Some(notification::KIND_BUG_ASSIGNED),
        "fix" => Some(notification::KIND_BUG_FIXED),
        "verify" => Some(notification::KIND_BUG_VERIFIED),
        "close" => Some(notification::KIND_BUG_CLOSED),
        _ => None,
    };
    if let Some(k) = kind {
        let recipient = if payload.action == "assign" {
            updated.assignee_id
        } else {
            Some(updated.reporter_id)
        };
        if let Some(rid) = recipient {
            if rid != user.id {
                let email = lookup_email(&state.db, rid).await;
                let title = format!("[{}] {}", updated.key, updated.title);
                let body = payload.reason.clone();
                let payload_json = json!({
                    "work_item_id": updated.id,
                    "action": payload.action,
                });
                let _ = state
                    .notifier
                    .emit(
                        &state.db,
                        rid,
                        k,
                        &title,
                        body.as_deref(),
                        payload_json,
                        email.as_deref(),
                    )
                    .await;
            }
        }
    }

    Ok(Json(json!({
        "bug_status": target,
        "key": updated.key,
    })))
}

pub async fn get_bug_extras(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<BugExtrasView>> {
    let row = work_item::Entity::find_by_id(wi_id)
        .one(&state.db)
        .await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound("Bug"))?;
    if row.r#type != TYPE_BUG {
        return Err(ApiError::BadRequest("仅 Bug 类型工作项".into()));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let runs = test_run::Entity::find()
        .filter(test_run::Column::BugId.eq(wi_id))
        .all(&state.db)
        .await?;
    let related_runs = runs
        .into_iter()
        .map(|r| RelatedRun {
            run_id: r.id,
            test_case_id: r.test_case_id,
            result: r.result,
            executed_at: r.executed_at.to_rfc3339(),
        })
        .collect();

    Ok(Json(BugExtrasView {
        id: row.id,
        key: row.key,
        title: row.title,
        bug_status: row.bug_status,
        extras: row.extras,
        related_runs,
    }))
}
