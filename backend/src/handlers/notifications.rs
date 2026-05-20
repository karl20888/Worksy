use std::{convert::Infallible, time::Duration};

use axum::{
    extract::{Query, State},
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use futures::Stream;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::{
    auth::middleware::CurrentUser,
    entity::notification,
    error::{ApiError, ApiResult},
    services::notify::NotificationEvent,
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub unread_only: Option<bool>,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct NotificationView {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    pub payload: JsonValue,
    pub read_at: Option<String>,
    pub created_at: String,
}

impl From<notification::Model> for NotificationView {
    fn from(m: notification::Model) -> Self {
        Self {
            id: m.id,
            kind: m.kind,
            title: m.title,
            body: m.body,
            payload: m.payload,
            read_at: m.read_at.map(|t| t.to_rfc3339()),
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ReadPayload {
    pub ids: Option<Vec<i64>>,
    pub all: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct UnreadCount {
    pub unread: u64,
}

// ============ Handlers ============

pub async fn list_notifications(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<NotificationView>>> {
    let limit = q.limit.unwrap_or(50).min(200);
    let mut find = notification::Entity::find()
        .filter(notification::Column::RecipientId.eq(user.id));
    if q.unread_only.unwrap_or(false) {
        find = find.filter(notification::Column::ReadAt.is_null());
    }
    let rows = find
        .order_by_desc(notification::Column::CreatedAt)
        .limit(limit)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(NotificationView::from).collect()))
}

pub async fn unread_count(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<UnreadCount>> {
    let cnt = notification::Entity::find()
        .filter(notification::Column::RecipientId.eq(user.id))
        .filter(notification::Column::ReadAt.is_null())
        .count(&state.db)
        .await?;
    Ok(Json(UnreadCount { unread: cnt }))
}

pub async fn mark_read(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(payload): Json<ReadPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let now = time::now();
    let mut find = notification::Entity::find()
        .filter(notification::Column::RecipientId.eq(user.id))
        .filter(notification::Column::ReadAt.is_null());
    if let Some(ids) = payload.ids {
        if ids.is_empty() && !payload.all.unwrap_or(false) {
            return Err(ApiError::BadRequest("ids 不能为空".into()));
        }
        if !ids.is_empty() {
            find = find.filter(notification::Column::Id.is_in(ids));
        }
    } else if !payload.all.unwrap_or(false) {
        return Err(ApiError::BadRequest("需提供 ids 或 all=true".into()));
    }

    let rows = find.all(&state.db).await?;
    let touched = rows.len();
    for row in rows {
        let mut am: notification::ActiveModel = row.into();
        am.read_at = Set(Some(now));
        am.update(&state.db).await?;
    }
    Ok(Json(serde_json::json!({ "ok": true, "touched": touched })))
}

/// SSE 长连接，事件名 "notification"，data 为 NotificationEvent JSON。
pub async fn stream(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.notifier.subscribe(user.id).await;

    let upstream = BroadcastStream::new(rx).map(|res| -> Result<Event, Infallible> {
        match res {
            Ok(evt) => Ok(serialize_event(&evt)),
            Err(_lag) => Ok(Event::default().event("lag").data("dropped")),
        }
    });

    // 用一个起始 hello 事件，告诉前端已连通；再连上广播流
    let hello = futures::stream::once(async {
        Ok::<Event, Infallible>(Event::default().event("hello").data("connected"))
    });
    let stream = hello.chain(upstream);

    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    )
}

fn serialize_event(evt: &NotificationEvent) -> Event {
    match serde_json::to_string(evt) {
        Ok(data) => Event::default().event("notification").data(data),
        Err(_) => Event::default().event("error").data("serialize"),
    }
}
