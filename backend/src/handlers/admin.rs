use axum::{
    extract::{Query, State},
    Json,
};
use sea_orm::{
    ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::{
    auth::middleware::CurrentUser,
    entity::outbound_email,
    error::{ApiError, ApiResult},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct OutboundEmailQuery {
    pub status: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct OutboundEmailView {
    pub id: i64,
    pub to_address: String,
    pub subject: String,
    pub status: String,
    pub attempts: i32,
    pub next_retry_at: String,
    pub last_error: Option<String>,
    pub payload: JsonValue,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct OutboundEmailSummary {
    pub pending: u64,
    pub sent: u64,
    pub failed: u64,
    pub dead: u64,
    pub smtp_enabled: bool,
    pub smtp_host: Option<String>,
    pub smtp_from: String,
}

pub async fn list_outbound_emails(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<OutboundEmailQuery>,
) -> ApiResult<Json<Vec<OutboundEmailView>>> {
    if !user.is_super_admin() {
        return Err(ApiError::Forbidden);
    }
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let mut find = outbound_email::Entity::find();
    if let Some(s) = q.status {
        find = find.filter(outbound_email::Column::Status.eq(s));
    }
    let rows = find
        .order_by_desc(outbound_email::Column::Id)
        .limit(limit)
        .all(&state.db)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|m| OutboundEmailView {
                id: m.id,
                to_address: m.to_address,
                subject: m.subject,
                status: m.status,
                attempts: m.attempts,
                next_retry_at: m.next_retry_at.to_rfc3339(),
                last_error: m.last_error,
                payload: m.payload,
                created_at: m.created_at.to_rfc3339(),
                updated_at: m.updated_at.to_rfc3339(),
            })
            .collect(),
    ))
}

pub async fn outbound_email_summary(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<OutboundEmailSummary>> {
    if !user.is_super_admin() {
        return Err(ApiError::Forbidden);
    }
    async fn cnt(state: &AppState, status: &str) -> ApiResult<u64> {
        use sea_orm::PaginatorTrait;
        Ok(outbound_email::Entity::find()
            .filter(outbound_email::Column::Status.eq(status))
            .count(&state.db)
            .await?)
    }
    let pending = cnt(&state, outbound_email::STATUS_PENDING).await?;
    let sent = cnt(&state, outbound_email::STATUS_SENT).await?;
    let failed = cnt(&state, outbound_email::STATUS_FAILED).await?;
    let dead = cnt(&state, outbound_email::STATUS_DEAD).await?;

    Ok(Json(OutboundEmailSummary {
        pending,
        sent,
        failed,
        dead,
        smtp_enabled: state.config.smtp.is_enabled(),
        smtp_host: state.config.smtp.host.clone(),
        smtp_from: state.config.smtp.from.clone(),
    }))
}
