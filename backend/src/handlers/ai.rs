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
    // 限流（默认 0=不限）：系统设置 ai_rate_limit_per_minute 可调
    crate::services::rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;
    if body.input.chars().count() > 2000 {
        return Err(ApiError::BadRequest("需求描述不超过 2000 字".into()));
    }
    // user 不会被 move 进 spawn，先取出审计要用的字段
    let actor_id = user.id;
    let org_id = user.org_id;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        // 1. 选模型
        let decision = match llm_selector::select_for_work_item_draft(&state.db, org_id).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        // 2. 构造 user 消息（项目名上下文 + 可选类型提示）
        let project_name = crate::entity::project::Entity::find_by_id(body.project_id)
            .one(&state.db)
            .await
            .ok()
            .flatten()
            .map(|p| p.name)
            .unwrap_or_default();
        let type_hint = body
            .r#type
            .as_deref()
            .map(|t| format!("（用户已指定类型：{t}）"))
            .unwrap_or_default();
        let user_msg = format!("项目：{project_name}{type_hint}\n需求描述：{}", body.input);

        // 3. 起 LLM token 流（独立任务，token 经 channel 回流；带超时防 LLM 卡死）
        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .unwrap_or_default();
        let dec = decision.clone();
        let umsg = user_msg.clone();
        tokio::spawn(async move {
            let _ = llm_client::stream_chat(&http, &dec, SYSTEM_PROMPT, &umsg, tok_tx).await;
        });

        // 4. fence 状态机：累积全文，仅把 ```json 之前的摘要增量发 delta；
        //    客户端断开即停止消费，整体设硬超时。
        let mut full = String::new();
        let mut sent = 0usize;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(240);
        loop {
            let tok = match tokio::time::timeout_at(deadline, tok_rx.recv()).await {
                Ok(Some(tok)) => tok,
                Ok(None) => break,
                Err(_) => {
                    let _ = tx
                        .send(Ok(Event::default().event("error").data("起草超时，请重试")))
                        .await;
                    return;
                }
            };
            full.push_str(&tok);
            let summary_end = full.find("```json").unwrap_or(full.len());
            if summary_end > sent {
                let piece = full[sent..summary_end].to_string();
                sent = summary_end;
                if tx
                    .send(Ok(Event::default().event("delta").data(piece)))
                    .await
                    .is_err()
                {
                    return; // 客户端已断开，停止白耗 LLM 流
                }
            }
        }

        // 5. 抠 json 解析 → result / error
        match extract_json_fence(&full).and_then(|j| serde_json::from_str::<WorkItemDraft>(&j).ok())
        {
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
                        summary: format!(
                            "AI 起草：{}",
                            body.input.chars().take(50).collect::<String>()
                        ),
                        before: None,
                        after: None,
                    },
                )
                .await;
            }
            None => {
                let _ = tx
                    .send(Ok(Event::default()
                        .event("error")
                        .data("AI 输出解析失败，请重试")))
                    .await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

const SYSTEM_PROMPT_BREAKDOWN: &str = r#"你是 Worksy 的「需求拆解助手」。把一个用户故事(Story)拆成若干可执行的开发任务(task)或缺陷(bug)。
输入：Story 标题+描述（+可选拆解提示）。
输出规则：
1. 每行输出一个完整 JSON 对象(JSONL)，代表一个子任务。
2. 不要数组、不要 markdown 代码块、不要解释/编号，只有一行行 JSON。
3. 字段：type("task"|"bug") / title(≤30字) / description(markdown) / priority(p0-p3,默认p2) / story_point(1/2/3/5/8/13/21,可选) / extras(仅 bug,可选:{"severity":"low|medium|high|critical"})。
4. 拆成 3-8 条，粒度适中(每条独立可交付)。全程中文。"#;

#[derive(Deserialize)]
pub struct BreakdownRequest {
    pub story_id: i64,
    #[serde(default)]
    pub hint: Option<String>,
}

/// 一条拆解子任务（全字段容错，吸取 iter/8 教训）。
#[derive(Serialize, Deserialize)]
pub struct SubTaskDraft {
    #[serde(rename = "type")]
    pub item_type: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub story_point: Option<serde_json::Value>,
    /// 仅 bug：{"severity": ...} 等附加字段，批量创建时透传
    #[serde(default)]
    pub extras: Option<serde_json::Value>,
}

/// 解析 JSONL 一行：空行/markdown 围栏行/坏 json 跳过；type 非 task/bug 归 task；空标题跳过；
/// priority/story_point 非法值归 None（批量创建走默认，不让一条脏数据废整批——iter/8 教训）。
fn parse_subtask_line(line: &str) -> Option<SubTaskDraft> {
    use crate::entity::work_item::{is_valid_priority, is_valid_story_point, TYPE_BUG, TYPE_TASK};
    let line = line.trim();
    if line.is_empty() || line.starts_with("```") {
        return None;
    }
    let mut d: SubTaskDraft = serde_json::from_str(line).ok()?;
    if d.title.trim().is_empty() {
        return None;
    }
    if d.item_type != TYPE_TASK && d.item_type != TYPE_BUG {
        d.item_type = TYPE_TASK.to_string();
    }
    if let Some(p) = &d.priority {
        if !is_valid_priority(p) {
            d.priority = None;
        }
    }
    // 数字/数字字符串统一成整数，仅保留合法斐波那契值
    d.story_point = d.story_point.take().and_then(|v| {
        let n = v
            .as_i64()
            .or_else(|| v.as_f64().map(|f| f as i64))
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))?;
        i32::try_from(n)
            .ok()
            .filter(|sp| is_valid_story_point(*sp))
            .map(serde_json::Value::from)
    });
    Some(d)
}

/// count=0 兜底：模型没按 JSONL 逐行输出时，对全文再抢救一次——
/// 剥 markdown 围栏 → 试 JSON 数组 → 试单对象。仍失败返回空。
fn fallback_parse_subtasks(full: &str) -> Vec<SubTaskDraft> {
    let mut s = full.trim();
    if let Some(start) = s.find("```") {
        let after = &s[start + 3..];
        let after = after.strip_prefix("json").unwrap_or(after);
        if let Some(end) = after.find("```") {
            s = after[..end].trim();
        }
    }
    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(s) {
        return arr
            .into_iter()
            .filter_map(|v| parse_subtask_line(&v.to_string()))
            .collect();
    }
    parse_subtask_line(s).into_iter().collect()
}

pub async fn work_item_breakdown(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<BreakdownRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    // 取 Story，确认存在、未删；先过成员门再校验类型，避免非成员借状态码差异探测工作项信息
    let story = crate::entity::work_item::Entity::find_by_id(body.story_id)
        .one(&state.db)
        .await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("Story"))?;
    crate::auth::project_role::ensure_member(&state.db, story.project_id, &user).await?;
    // 限流（默认 0=不限）：系统设置 ai_rate_limit_per_minute 可调
    crate::services::rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;
    if story.r#type != crate::entity::work_item::TYPE_STORY {
        return Err(ApiError::BadRequest("只能拆解 Story 类型的工作项".into()));
    }
    if body.hint.as_ref().is_some_and(|h| h.chars().count() > 500) {
        return Err(ApiError::BadRequest("拆解提示不超过 500 字".into()));
    }
    // spawn 内审计要用的字段（user 不 move 进去）
    let actor_id = user.id;
    let org_id = user.org_id;
    let project_id = story.project_id;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        let decision = match llm_selector::select_for_breakdown(&state.db, org_id).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        let hint_line = body
            .hint
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|h| format!("\n拆解提示：{h}"))
            .unwrap_or_default();
        let user_msg = format!(
            "Story：{}\n描述：{}{}",
            story.title,
            story.description.as_deref().unwrap_or(""),
            hint_line
        );

        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        // 带超时：连接 10s / 整请求 180s，LLM 端卡死不至于挂住任务
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .unwrap_or_default();
        let dec = decision.clone();
        let umsg = user_msg.clone();
        tokio::spawn(async move {
            let _ =
                llm_client::stream_chat(&http, &dec, SYSTEM_PROMPT_BREAKDOWN, &umsg, tok_tx).await;
        });

        // 行缓冲：每满一行 → 解析 → item 事件；同时另存全文供 count=0 兜底。
        // 客户端断开（send Err）即停止消费并 drop tok_rx，让上游 stream_chat 尽快退出。
        let mut buf = String::new();
        let mut full = String::new();
        let mut count = 0u32;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(240);
        'consume: loop {
            let tok = match tokio::time::timeout_at(deadline, tok_rx.recv()).await {
                Ok(Some(tok)) => tok,
                Ok(None) => break,
                Err(_) => {
                    let _ = tx
                        .send(Ok(Event::default().event("error").data("拆解超时，请重试")))
                        .await;
                    return;
                }
            };
            full.push_str(&tok);
            buf.push_str(&tok);
            while let Some(pos) = buf.find('\n') {
                let line: String = buf.drain(..=pos).collect();
                if let Some(item) = parse_subtask_line(&line) {
                    count += 1;
                    if let Ok(ev) = Event::default().event("item").json_data(&item) {
                        if tx.send(Ok(ev)).await.is_err() {
                            break 'consume; // 客户端已断开
                        }
                    }
                }
            }
        }
        drop(tok_rx);
        // 处理最后无换行结尾的残留行
        if let Some(item) = parse_subtask_line(&buf) {
            count += 1;
            if let Ok(ev) = Event::default().event("item").json_data(&item) {
                let _ = tx.send(Ok(ev)).await;
            }
        }

        // 一条都没解出来：模型可能整体输出了数组/围栏包裹，全文兜底抢救
        if count == 0 {
            for item in fallback_parse_subtasks(&full) {
                count += 1;
                if let Ok(ev) = Event::default().event("item").json_data(&item) {
                    let _ = tx.send(Ok(ev)).await;
                }
            }
        }

        let _ = tx
            .send(Ok(Event::default().event("done").data(count.to_string())))
            .await;

        // fire-and-forget 审计：拆解调用本身留痕（与 draft 对齐，便于追踪 AI 用量）
        crate::services::audit::log(
            &state.db,
            crate::services::audit::AuditEntry {
                org_id,
                actor_id,
                action: "ai_work_item_breakdown",
                target_type: "work_item",
                target_id: body.story_id,
                project_id: Some(project_id),
                summary: format!("AI 拆解 Story #{}，产出 {count} 条子任务", body.story_id),
                before: None,
                after: None,
            },
        )
        .await;
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

// ============ PR AI 摘要（iter/16）============

const SYSTEM_PROMPT_PR_SUMMARY: &str = r#"你是 Worksy 的「PR 评审助手」。根据 PR 的标题、描述与代码 diff，用中文产出简洁的 Markdown 评审，包含：
## 变更摘要
3-5 条要点，说清这个 PR 实质改了什么。
## 潜在风险
可能的 bug、边界、兼容性或安全隐患；没有就写「未见明显风险」。
## 评审建议
给作者的具体建议。
不要逐行复述 diff，聚焦实质改动与影响。"#;

/// 把 PR 累积 diff 渲染成喂给 LLM 的紧凑文本（封顶 cap **字节**，超出整行截断；中文约 3 字节/字）。
fn render_diff_text(files: &[crate::services::repo_browse::FileDiff], cap: usize) -> String {
    let mut out = String::new();
    for f in files {
        if out.len() >= cap {
            out.push_str("\n…（diff 过长已截断）\n");
            break;
        }
        let path = f
            .new_path
            .as_deref()
            .or(f.old_path.as_deref())
            .unwrap_or("?");
        out.push_str(&format!("\n=== {} [{}] ===\n", path, f.status));
        if f.is_binary {
            out.push_str("(二进制文件)\n");
            continue;
        }
        for h in &f.hunks {
            out.push_str(&h.header);
            out.push('\n');
            for l in &h.lines {
                out.push_str(&l.origin);
                out.push_str(&l.content);
                out.push('\n');
                if out.len() >= cap {
                    break;
                }
            }
            if out.len() >= cap {
                break;
            }
        }
    }
    out
}

/// POST /api/pulls/:id/ai-summary —— SSE 流式产出 PR 的 AI 评审摘要。
pub async fn pr_summary(
    State(state): State<AppState>,
    user: CurrentUser,
    axum::extract::Path(pr_id): axum::extract::Path<i64>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    // 成员鉴权（复用 pulls 的 load_pr_as_member）+ AI 限流
    let (pr, repo) = crate::handlers::pulls::load_pr_as_member(&state, pr_id, &user).await?;
    crate::services::rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;
    let actor_id = user.id;
    let org_id = user.org_id;
    let project_id = repo.project_id;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        let decision = match llm_selector::select_for_pr_summary(&state.db, org_id).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        // 算累积 diff（git2 阻塞，丢 spawn_blocking）
        let disk = repo.disk_path.clone();
        let src = pr.source_branch.clone();
        let tgt = pr.target_branch.clone();
        let files = match tokio::task::spawn_blocking(move || {
            crate::services::git_pull::pr_cumulative_diff(&disk, &src, &tgt)
        })
        .await
        {
            Ok(Ok(f)) => f,
            _ => {
                let _ = tx
                    .send(Ok(Event::default()
                        .event("error")
                        .data("无法计算 PR diff（分支可能已变更）")))
                    .await;
                return;
            }
        };
        let diff_text = render_diff_text(&files, 12000);
        let user_msg = format!(
            "PR 标题：{}\nPR 描述：{}\n\n代码 diff：\n{}",
            pr.title,
            pr.description.clone().unwrap_or_default(),
            diff_text
        );

        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .unwrap_or_default();
        let dec = decision.clone();
        let umsg = user_msg.clone();
        tokio::spawn(async move {
            let _ =
                llm_client::stream_chat(&http, &dec, SYSTEM_PROMPT_PR_SUMMARY, &umsg, tok_tx).await;
        });

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(240);
        loop {
            match tokio::time::timeout_at(deadline, tok_rx.recv()).await {
                Ok(Some(tok)) => {
                    if tx
                        .send(Ok(Event::default().event("delta").data(tok)))
                        .await
                        .is_err()
                    {
                        return; // 客户端断开
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    let _ = tx
                        .send(Ok(Event::default()
                            .event("error")
                            .data("AI 摘要超时，请重试")))
                        .await;
                    return;
                }
            }
        }
        let _ = tx.send(Ok(Event::default().event("done").data(""))).await;

        crate::services::audit::log(
            &state.db,
            crate::services::audit::AuditEntry {
                org_id,
                actor_id,
                action: "ai_pr_summary",
                target_type: "pull_request",
                target_id: pr_id,
                project_id: Some(project_id),
                summary: format!("AI 评审摘要 PR #{}", pr.number),
                before: None,
                after: None,
            },
        )
        .await;
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

#[cfg(test)]
mod breakdown_tests {
    use super::*;

    #[test]
    fn parse_line_ok_and_normalizes_type() {
        let d =
            parse_subtask_line(r#"{"type":"task","title":"后端接口","priority":"p1"}"#).unwrap();
        assert_eq!(d.item_type, "task");
        assert_eq!(d.title, "后端接口");
        // 非 task/bug 归 task
        let d2 = parse_subtask_line(r#"{"type":"story","title":"x"}"#).unwrap();
        assert_eq!(d2.item_type, "task");
        // bug 保留
        let d3 = parse_subtask_line(r#"{"type":"bug","title":"修复登录"}"#).unwrap();
        assert_eq!(d3.item_type, "bug");
    }

    #[test]
    fn parse_line_skips_junk() {
        assert!(parse_subtask_line("").is_none());
        assert!(parse_subtask_line("   ").is_none());
        assert!(parse_subtask_line("```json").is_none());
        assert!(parse_subtask_line("这是一段解释文字").is_none());
        assert!(parse_subtask_line(r#"{"type":"task","title":"  "}"#).is_none());
        // 空标题
    }

    #[test]
    fn parse_line_normalizes_priority_and_story_point() {
        // 非法 priority 归 None；字符串故事点转整数
        let d = parse_subtask_line(
            r#"{"type":"task","title":"x","priority":"HIGH","story_point":"3"}"#,
        )
        .unwrap();
        assert_eq!(d.priority, None);
        assert_eq!(d.story_point, Some(serde_json::Value::from(3)));
        // 合法 priority 保留；4 不是合法故事点 → None
        let d2 =
            parse_subtask_line(r#"{"type":"task","title":"y","priority":"p1","story_point":4}"#)
                .unwrap();
        assert_eq!(d2.priority.as_deref(), Some("p1"));
        assert_eq!(d2.story_point, None);
        // 浮点 5.0 → 5
        let d3 = parse_subtask_line(r#"{"type":"task","title":"z","story_point":5.0}"#).unwrap();
        assert_eq!(d3.story_point, Some(serde_json::Value::from(5)));
    }

    #[test]
    fn parse_line_keeps_extras() {
        let d = parse_subtask_line(r#"{"type":"bug","title":"崩溃","extras":{"severity":"high"}}"#)
            .unwrap();
        let sev = d
            .extras
            .as_ref()
            .and_then(|e| e.get("severity"))
            .and_then(|s| s.as_str());
        assert_eq!(sev, Some("high"));
    }

    #[test]
    fn fallback_recovers_array_and_fence() {
        // 围栏包裹的数组
        let fenced = "```json\n[{\"type\":\"task\",\"title\":\"a\"},{\"type\":\"bug\",\"title\":\"b\"}]\n```";
        let got = fallback_parse_subtasks(fenced);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].item_type, "bug");
        // 裸数组
        assert_eq!(
            fallback_parse_subtasks(r#"[{"type":"task","title":"x"}]"#).len(),
            1
        );
        // 单对象
        assert_eq!(
            fallback_parse_subtasks(r#"{"type":"task","title":"only"}"#).len(),
            1
        );
        // 纯解释文字 → 空
        assert!(fallback_parse_subtasks("抱歉，我无法拆解。").is_empty());
        // 数组里坏元素跳过、好元素保留
        let mixed = r#"[{"type":"task","title":"ok"},{"type":"task","title":"  "}]"#;
        assert_eq!(fallback_parse_subtasks(mixed).len(), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_extraction() {
        let s = "好的，这是一个登录任务。\n```json\n{\"type\":\"task\",\"title\":\"x\"}\n```";
        assert_eq!(
            extract_json_fence(s).as_deref(),
            Some("{\"type\":\"task\",\"title\":\"x\"}")
        );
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
            serde_json::from_str(r#"{"type":"story","title":"x","acceptance_criteria":"Given X"}"#)
                .unwrap();
        assert_eq!(d2.acceptance_criteria.as_deref(), Some("Given X"));
        // 缺省也正常
        let d3: WorkItemDraft = serde_json::from_str(r#"{"type":"task","title":"y"}"#).unwrap();
        assert_eq!(d3.acceptance_criteria, None);
    }
}
