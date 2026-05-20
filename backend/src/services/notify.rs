use std::collections::HashMap;

use chrono::Duration;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, DatabaseConnection, EntityTrait};
use serde::Serialize;
use serde_json::Value as JsonValue;
use tokio::sync::{broadcast, RwLock};

use crate::{
    entity::{
        notification,
        outbound_email::{self, STATUS_PENDING},
        user,
    },
    utils::time,
};

/// 查用户邮箱（找不到 / 不可用时返回 None，调用方可决定是否跳过邮件）。
pub async fn lookup_email(db: &DatabaseConnection, user_id: i64) -> Option<String> {
    user::Entity::find_by_id(user_id)
        .one(db)
        .await
        .ok()
        .flatten()
        .filter(|u| u.is_active && u.deleted_at.is_none())
        .map(|u| u.email)
}

/// SSE 推送给前端的事件载荷。
#[derive(Clone, Serialize)]
pub struct NotificationEvent {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    pub payload: JsonValue,
    pub created_at: String,
}

/// 内存广播 + DB 持久化的通知调度器。
pub struct NotifyDispatcher {
    senders: RwLock<HashMap<i64, broadcast::Sender<NotificationEvent>>>,
}

impl NotifyDispatcher {
    pub fn new() -> Self {
        Self {
            senders: RwLock::new(HashMap::new()),
        }
    }

    /// 订阅某用户的通知通道；如不存在则创建。
    pub async fn subscribe(&self, user_id: i64) -> broadcast::Receiver<NotificationEvent> {
        let mut guard = self.senders.write().await;
        let sender = guard
            .entry(user_id)
            .or_insert_with(|| broadcast::channel(64).0);
        sender.subscribe()
    }

    /// 派发一个通知。
    /// - 写 `notifications` 表
    /// - 如果 `email_to` 非空，写 `outbound_emails` 表（worker 异步发）
    /// - 通过 broadcast 推送给在线订阅者；无订阅者时静默丢弃
    #[allow(clippy::too_many_arguments)]
    pub async fn emit(
        &self,
        db: &DatabaseConnection,
        recipient_id: i64,
        kind: &str,
        title: &str,
        body: Option<&str>,
        payload: JsonValue,
        email_to: Option<&str>,
    ) -> anyhow::Result<i64> {
        let now = time::now();

        // 1) 入库通知
        let am = notification::ActiveModel {
            recipient_id: Set(recipient_id),
            kind: Set(kind.to_string()),
            title: Set(title.to_string()),
            body: Set(body.map(|s| s.to_string())),
            payload: Set(payload.clone()),
            read_at: Set(None),
            created_at: Set(now),
            ..Default::default()
        };
        let inserted = am.insert(db).await?;
        let notification_id = inserted.id;

        // 2) 出站邮件（可选）
        if let Some(addr) = email_to {
            if !addr.is_empty() {
                let html = build_email_html(title, body, &payload);
                let mail = outbound_email::ActiveModel {
                    to_address: Set(addr.to_string()),
                    subject: Set(format!("[Worksy] {title}")),
                    body_html: Set(html),
                    status: Set(STATUS_PENDING.to_string()),
                    attempts: Set(0),
                    next_retry_at: Set(now),
                    last_error: Set(None),
                    payload: Set(serde_json::json!({
                        "notification_id": notification_id,
                        "kind": kind,
                    })),
                    created_at: Set(now),
                    updated_at: Set(now),
                    ..Default::default()
                };
                mail.insert(db).await.ok();
            }
        }

        // 3) 内存广播
        let evt = NotificationEvent {
            id: inserted.id,
            kind: inserted.kind,
            title: inserted.title,
            body: inserted.body,
            payload: inserted.payload,
            created_at: inserted.created_at.to_rfc3339(),
        };
        let senders = self.senders.read().await;
        if let Some(s) = senders.get(&recipient_id) {
            let _ = s.send(evt);
        }

        Ok(notification_id)
    }

}

impl Default for NotifyDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

fn build_email_html(title: &str, body: Option<&str>, payload: &JsonValue) -> String {
    let escaped_title = html_escape(title);
    let escaped_body = body.map(|s| html_escape(s)).unwrap_or_default();
    let payload_str = serde_json::to_string_pretty(payload).unwrap_or_default();
    format!(
        r#"<!doctype html>
<html><body style="font-family:-apple-system,Segoe UI,Microsoft YaHei,sans-serif">
  <div style="max-width:560px;margin:24px auto;padding:24px;border:1px solid #e4e7ed;border-radius:8px">
    <h2 style="margin:0 0 12px;color:#409eff">{escaped_title}</h2>
    <p style="margin:0 0 16px;color:#1f2937;white-space:pre-wrap">{escaped_body}</p>
    <details style="margin-top:8px"><summary style="color:#909399;cursor:pointer">业务细节</summary>
      <pre style="background:#f4f4f5;padding:12px;border-radius:6px;font-size:12px;overflow:auto">{payload_str}</pre>
    </details>
    <p style="font-size:12px;color:#909399;margin-top:24px">— Worksy 自动通知，请勿回复 —</p>
  </div>
</body></html>"#
    )
}

fn html_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '<' => "&lt;".chars().collect::<Vec<_>>(),
            '>' => "&gt;".chars().collect(),
            '&' => "&amp;".chars().collect(),
            '"' => "&quot;".chars().collect(),
            '\'' => "&#39;".chars().collect(),
            other => vec![other],
        })
        .collect()
}

/// 计算指数退避：第 N 次失败的下次重试相对当前时间的偏移。
/// 2^attempts * 30s，上限 6 小时。
pub fn retry_delay(attempts: i32) -> Duration {
    let secs = 30_i64.saturating_mul(1_i64 << attempts.min(8));
    let capped = secs.min(6 * 3600);
    Duration::seconds(capped)
}
