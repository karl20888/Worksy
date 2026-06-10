use std::convert::Infallible;

use axum::{
    extract::State,
    response::sse::{Event, Sse},
    Json,
};
use futures::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use sea_orm::EntityTrait;

use crate::auth::middleware::CurrentUser;
use crate::error::ApiError;
use crate::services::{llm_client, llm_selector};
use crate::state::AppState;

const SYSTEM_PROMPT: &str = r#"你是 Worksy 敏捷工作台的「工作项起草助手」。根据用户一句话，产出一个结构良好的工作项。

类型(type)三选一：
- story：用户故事/需求（顶层，描述"作为…我想要…以便…"）
- task：开发任务
- bug：缺陷

输出规则：
1. 先用一两句中文自然语言摘要，说明你将创建什么工作项。
2. 再输出一个 ```json 代码块，字段：type / title(≤30字) / description(markdown) / priority(p0-p3，默认 p2) / acceptance_criteria(Given-When-Then，story 必填) / story_point(1/2/3/5/8/13/21 之一，可选) / extras(仅 bug：{severity, reproduce_steps})。
3. 全程中文。只输出"摘要 + json"，不要多余解释。"#;

#[derive(Deserialize)]
pub struct DraftRequest {
    pub input: String,
    pub project_id: i64,
    #[serde(default)]
    pub r#type: Option<String>,
}

/// AI 起草输出（对齐 work_items；前端据此填表）。
#[derive(Serialize, Deserialize)]
pub struct WorkItemDraft {
    #[serde(rename = "type")]
    pub item_type: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "de_string_or_array")]
    pub acceptance_criteria: Option<String>,
    #[serde(default)]
    pub story_point: Option<serde_json::Value>,
    #[serde(default)]
    pub extras: Option<serde_json::Value>,
}

/// acceptance_criteria 等字段可能被模型输出成数组(多条 Given-When-Then)或字符串，统一成字符串。
fn de_string_or_array<'de, D>(d: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|val| match val {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Array(arr) => {
            let joined = arr
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect::<Vec<_>>()
                .join("\n\n");
            (!joined.is_empty()).then_some(joined)
        }
        serde_json::Value::Null => None,
        other => Some(other.to_string()),
    }))
}

/// 抠出 ```json ... ``` 之间内容。
fn extract_json_fence(s: &str) -> Option<String> {
    let start = s.find("```json")? + "```json".len();
    let rest = &s[start..];
    let end = rest.find("```")?;
    Some(rest[..end].trim().to_string())
}

pub async fn work_item_draft(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<DraftRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    // 前置权限：项目成员（与"创建工作项"同一道门——work_items.rs:159 同款 ensure_member）
    crate::auth::project_role::ensure_member(&state.db, body.project_id, &user).await?;
    // user 不会被 move 进 spawn，先取出审计要用的字段
    let actor_id = user.id;
    let org_id = user.org_id;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        // 1. 选模型
        let decision = match llm_selector::select_for_work_item_draft(&state.db).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx.send(Ok(Event::default().event("error").data(e.to_string()))).await;
                return;
            }
        };

        // 2. 构造 user 消息（项目名上下文 + 可选类型提示）
        let project_name = crate::entity::project::Entity::find_by_id(body.project_id)
            .one(&state.db).await.ok().flatten().map(|p| p.name).unwrap_or_default();
        let type_hint = body.r#type.as_deref().map(|t| format!("（用户已指定类型：{t}）")).unwrap_or_default();
        let user_msg = format!("项目：{project_name}{type_hint}\n需求描述：{}", body.input);

        // 3. 起 LLM token 流（独立任务，token 经 channel 回流）
        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        let http = reqwest::Client::new(); // 首版每次新建；可优化为 AppState 共享 client
        let dec = decision.clone();
        let umsg = user_msg.clone();
        tokio::spawn(async move {
            let _ = llm_client::stream_chat(&http, &dec, SYSTEM_PROMPT, &umsg, tok_tx).await;
        });

        // 4. fence 状态机：累积全文，仅把 ```json 之前的摘要增量发 delta
        let mut full = String::new();
        let mut sent = 0usize;
        while let Some(tok) = tok_rx.recv().await {
            full.push_str(&tok);
            let summary_end = full.find("```json").unwrap_or(full.len());
            if summary_end > sent {
                let piece = full[sent..summary_end].to_string();
                sent = summary_end;
                let _ = tx.send(Ok(Event::default().event("delta").data(piece))).await;
            }
        }

        // 5. 抠 json 解析 → result / error
        match extract_json_fence(&full).and_then(|j| serde_json::from_str::<WorkItemDraft>(&j).ok()) {
            Some(draft) => {
                let ev = Event::default()
                    .event("result")
                    .json_data(&draft)
                    .unwrap_or_else(|_| Event::default().event("error").data("结果序列化失败"));
                let _ = tx.send(Ok(ev)).await;
                // 6. fire-and-forget 审计（AuditEntry 签名见 services/audit.rs）
                crate::services::audit::log(
                    &state.db,
                    crate::services::audit::AuditEntry {
                        org_id,
                        actor_id,
                        action: "ai_work_item_draft",
                        target_type: "project",
                        target_id: body.project_id,
                        project_id: Some(body.project_id),
                        summary: format!("AI 起草：{}", body.input.chars().take(50).collect::<String>()),
                        before: None,
                        after: None,
                    },
                )
                .await;
            }
            None => {
                let _ = tx.send(Ok(Event::default().event("error").data("AI 输出解析失败，请重试"))).await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_extraction() {
        let s = "好的，这是一个登录任务。\n```json\n{\"type\":\"task\",\"title\":\"x\"}\n```";
        assert_eq!(extract_json_fence(s).as_deref(), Some("{\"type\":\"task\",\"title\":\"x\"}"));
        assert_eq!(extract_json_fence("没有围栏"), None);
    }

    #[test]
    fn draft_parses() {
        let j = r#"{"type":"bug","title":"登录崩溃","priority":"p1","extras":{"severity":"high"}}"#;
        let d: WorkItemDraft = serde_json::from_str(j).unwrap();
        assert_eq!(d.item_type, "bug");
        assert_eq!(d.priority.as_deref(), Some("p1"));
    }

    #[test]
    fn acceptance_criteria_accepts_array_and_string() {
        // 真实 qwen3 会把 acceptance_criteria 输出成数组(多条 GWT)，应被拼成字符串
        let j = r#"{"type":"story","title":"登录","acceptance_criteria":["Given A\nWhen B\nThen C","Given D\nWhen E\nThen F"]}"#;
        let d: WorkItemDraft = serde_json::from_str(j).unwrap();
        let ac = d.acceptance_criteria.as_deref().unwrap();
        assert!(ac.contains("Given A") && ac.contains("Given D"));
        // 字符串形式也正常
        let d2: WorkItemDraft =
            serde_json::from_str(r#"{"type":"story","title":"x","acceptance_criteria":"Given X"}"#).unwrap();
        assert_eq!(d2.acceptance_criteria.as_deref(), Some("Given X"));
        // 缺省也正常
        let d3: WorkItemDraft = serde_json::from_str(r#"{"type":"task","title":"y"}"#).unwrap();
        assert_eq!(d3.acceptance_criteria, None);
    }
}
