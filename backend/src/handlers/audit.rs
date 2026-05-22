use axum::{
    extract::{Query, State},
    Json,
};
use sea_orm::{
    ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;

use crate::{
    auth::{middleware::CurrentUser, project_role::ensure_member},
    entity::{audit_log, user},
    error::{ApiError, ApiResult},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct ListAuditQuery {
    pub project_id: Option<i64>,
    pub actor_id: Option<i64>,
    pub target_type: Option<String>,
    /// 分页：传上一页最后一条的 id，会取小于它的
    pub before_id: Option<i64>,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct AuditEntryView {
    pub id: i64,
    pub actor_id: i64,
    pub actor_name: String,
    pub actor_username: String,
    pub action: String,
    pub target_type: String,
    pub target_id: i64,
    pub project_id: Option<i64>,
    pub summary: String,
    pub before: Option<JsonValue>,
    pub after: Option<JsonValue>,
    pub created_at: String,
}

pub async fn list_audit_logs(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<ListAuditQuery>,
) -> ApiResult<Json<Vec<AuditEntryView>>> {
    // 权限
    match q.project_id {
        Some(pid) => {
            ensure_member(&state.db, pid, &user).await?;
        }
        None => {
            if !user.is_super_admin() {
                return Err(ApiError::Forbidden);
            }
        }
    }

    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut find = audit_log::Entity::find();
    if let Some(pid) = q.project_id {
        find = find.filter(audit_log::Column::ProjectId.eq(pid));
    }
    if let Some(aid) = q.actor_id {
        find = find.filter(audit_log::Column::ActorId.eq(aid));
    }
    if let Some(t) = q.target_type {
        find = find.filter(audit_log::Column::TargetType.eq(t));
    }
    if let Some(before) = q.before_id {
        find = find.filter(audit_log::Column::Id.lt(before));
    }

    let rows = find
        .order_by_desc(audit_log::Column::Id)
        .limit(limit)
        .all(&state.db)
        .await?;

    // 一次性查所有 actor 名字
    let actor_ids: Vec<i64> = rows.iter().map(|r| r.actor_id).collect();
    let users = if actor_ids.is_empty() {
        vec![]
    } else {
        user::Entity::find()
            .filter(user::Column::Id.is_in(actor_ids))
            .all(&state.db)
            .await?
    };
    let user_map: HashMap<i64, user::Model> = users.into_iter().map(|u| (u.id, u)).collect();

    let views = rows
        .into_iter()
        .map(|r| {
            let (name, username) = user_map
                .get(&r.actor_id)
                .map(|u| (u.display_name.clone(), u.username.clone()))
                .unwrap_or_else(|| ("(未知)".to_string(), "unknown".to_string()));
            AuditEntryView {
                id: r.id,
                actor_id: r.actor_id,
                actor_name: name,
                actor_username: username,
                action: r.action,
                target_type: r.target_type,
                target_id: r.target_id,
                project_id: r.project_id,
                summary: r.summary,
                before: r.before,
                after: r.after,
                created_at: r.created_at.to_rfc3339(),
            }
        })
        .collect();
    Ok(Json(views))
}
