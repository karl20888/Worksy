//! AI 对话聊天 Handler：会话 CRUD + SSE 文本聊天 + 图片生成 + 视频生成 + 轮询。
use std::convert::Infallible;

use axum::{
    extract::{Path, Query, State},
    response::sse::{Event, Sse},
    Json,
};
use futures::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};

use crate::auth::middleware::CurrentUser;
use crate::auth::project_role;
use crate::entity::{ai_conversation, ai_message, ai_conversation::ALL_AGENT_TYPES};
use crate::error::ApiError;
use crate::services::{llm_client, llm_selector, rate_limit};
use crate::state::AppState;
use crate::utils::time;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};

/// 下载外部视频并保存到 upload_dir，返回本地 API URL。
async fn download_and_store_video(upload_dir: &str, ext_url: &str) -> Option<String> {
    // no_proxy：避免 WSL/生产代理把下载卡死；timeout 兜底防悬挂
    let http = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .ok()?;
    let resp = http.get(ext_url).send().await.ok()?;
    let bytes = resp.bytes().await.ok()?;
    let now = time::now();
    let dir = format!("{}/inline/{}/{}", upload_dir.trim_end_matches('/'), now.format("%Y"), now.format("%m"));
    std::fs::create_dir_all(&dir).ok()?;
    let filename = format!("{}.mp4", uuid::Uuid::new_v4());
    let path = format!("{}/{}", dir, filename);
    std::fs::write(&path, &bytes).ok()?;
    Some(format!("/api/uploads/inline/{}/{}/{}", now.format("%Y"), now.format("%m"), filename))
}

/// 查 DB 是否已有该 video_id 的**本地**视频 URL（之前下载过，避免重复下载堆积孤儿文件）。
/// 只认 `/api/uploads/inline/` 开头的本地 URL；外部 URL 不算已落盘。
async fn find_existing_local_video_url(
    db: &sea_orm::DatabaseConnection,
    conv_id: i64,
    video_id: &str,
) -> Option<String> {
    let msgs = ai_message::Entity::find()
        .filter(ai_message::Column::ConversationId.eq(conv_id))
        .filter(ai_message::Column::Role.eq(ai_message::ROLE_ASSISTANT.to_string()))
        .filter(ai_message::Column::DeletedAt.is_null())
        .all(db)
        .await
        .ok()?;
    for msg in msgs {
        if let Some(ref meta) = msg.metadata {
            if meta.get("video_id").and_then(|v| v.as_str()) == Some(video_id) {
                if let Some(url) = meta.get("video_url").and_then(|v| v.as_str()) {
                    if url.starts_with("/api/uploads/inline/") {
                        return Some(url.to_string());
                    }
                }
            }
        }
    }
    None
}

/// 更新视频消息的 metadata（回写本地 URL）。
async fn update_video_message(
    db: &sea_orm::DatabaseConnection,
    conv_id: i64,
    video_id: &str,
    local_url: &str,
    decision: &llm_selector::LlmDecision,
    result: &llm_client::VideoPollResult,
) -> Result<(), ApiError> {
    use sea_orm::EntityTrait;
    let msgs = ai_message::Entity::find()
        .filter(ai_message::Column::ConversationId.eq(conv_id))
        .filter(ai_message::Column::Role.eq("assistant"))
        .filter(ai_message::Column::DeletedAt.is_null())
        .all(db)
        .await?;
    for msg in msgs {
        if let Some(ref meta) = msg.metadata {
            if meta.get("video_id").and_then(|v| v.as_str()) == Some(video_id) {
                let mut am: ai_message::ActiveModel = msg.into();
                am.metadata = Set(Some(serde_json::json!({
                    "model": decision.model,
                    "provider": decision.provider_name,
                    "video_id": video_id,
                    "status": "completed",
                    "video_url": local_url,
                    "size": result.size,
                    "seconds": result.seconds,
                })));
                am.content = Set("视频已生成完成".to_string());
                am.update(db).await?;
            }
        }
    }
    Ok(())
}

/// 下载外部图片并保存到 upload_dir，返回本地 API URL。
async fn download_and_store_image(upload_dir: &str, ext_url: &str) -> Option<String> {
    let resp = reqwest::get(ext_url).await.ok()?;
    let bytes = resp.bytes().await.ok()?;
    let now = time::now();
    let dir = format!("{}/inline/{}/{}", upload_dir.trim_end_matches('/'), now.format("%Y"), now.format("%m"));
    std::fs::create_dir_all(&dir).ok()?;
    let ext = ext_url.rsplit('.').next().unwrap_or("png");
    let filename = format!("{}.{}", uuid::Uuid::new_v4(), ext);
    let path = format!("{}/{}", dir, filename);
    std::fs::write(&path, &bytes).ok()?;
    // 返回本地 URL（与 /api/uploads/inline 路由一致）
    Some(format!("/api/uploads/inline/{}/{}/{}", now.format("%Y"), now.format("%m"), filename))
}

/// 把上传图片的 API URL（/api/uploads/inline/...）转为 base64 data URI。
fn image_to_data_uri(upload_dir: &str, url: &str) -> Option<String> {
    // URL 格式: /api/uploads/inline/2026/07/uuid-file.png
    // 文件路径: {upload_dir}/inline/2026/07/uuid-file.png
    let rel = url
        .trim_start_matches("/api/uploads/")
        .trim_start_matches('/');
    let abs = std::path::Path::new(upload_dir).join(rel);
    let bytes = std::fs::read(&abs).ok()?;
    let ext = abs.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let mime = match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "image/png",
    };
    Some(format!("data:{};base64,{}", mime, BASE64.encode(&bytes)))
}

// ——————————————————————————————————
// DTO
// ——————————————————————————————————

#[derive(Serialize)]
pub struct ConversationView {
    pub id: i64,
    pub title: String,
    pub agent_type: String,
    pub user_id: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct MessageView {
    pub id: i64,
    pub conversation_id: i64,
    pub role: String,
    pub content: String,
    pub metadata: Option<serde_json::Value>,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct ConversationDetail {
    pub conversation: ConversationView,
    pub messages: Vec<MessageView>,
}

#[derive(Deserialize)]
pub struct CreateConversationInput {
    #[serde(default)]
    pub title: Option<String>,
    pub agent_type: String,
}

#[derive(Deserialize)]
pub struct UpdateConversationInput {
    pub title: String,
}

#[derive(Deserialize)]
pub struct ListConversationsQuery {
    #[serde(default)]
    pub agent_type: Option<String>,
}

#[derive(Deserialize)]
pub struct ChatStreamInput {
    pub content: String,
    /// 可选：多模态图片 URL（Agnes 2.0 Flash 支持视觉理解）
    #[serde(default)]
    pub image_url: Option<String>,
}

#[derive(Deserialize)]
pub struct ImageGenInput {
    pub prompt: String,
    #[serde(default = "default_size")]
    pub size: String,
    #[serde(default)]
    pub extra_body: Option<serde_json::Value>,
}

fn default_size() -> String {
    "1024x768".into()
}

#[derive(Deserialize)]
pub struct VideoCreateInput {
    pub prompt: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default = "default_video_height")]
    pub height: i32,
    #[serde(default = "default_video_width")]
    pub width: i32,
    #[serde(default = "default_num_frames")]
    pub num_frames: i32,
    #[serde(default = "default_frame_rate")]
    pub frame_rate: f64,
    #[serde(default)]
    pub negative_prompt: Option<String>,
    #[serde(default)]
    pub extra_body: Option<serde_json::Value>,
}

fn default_video_height() -> i32 {
    768
}
fn default_video_width() -> i32 {
    1152
}
fn default_num_frames() -> i32 {
    121
}
fn default_frame_rate() -> f64 {
    24.0
}

// ——————————————————————————————————
// 视图转换
// ——————————————————————————————————

fn conv_view(m: &ai_conversation::Model) -> ConversationView {
    ConversationView {
        id: m.id,
        title: m.title.clone(),
        agent_type: m.agent_type.clone(),
        user_id: m.user_id,
        created_at: m.created_at.to_rfc3339(),
        updated_at: m.updated_at.to_rfc3339(),
    }
}

fn msg_view(m: &ai_message::Model) -> MessageView {
    MessageView {
        id: m.id,
        conversation_id: m.conversation_id,
        role: m.role.clone(),
        content: m.content.clone(),
        metadata: m.metadata.clone(),
        created_at: m.created_at.to_rfc3339(),
    }
}

// ——————————————————————————————————
// 辅助：标题自动回填
// ——————————————————————————————————

/// 取字符串前 N 个 Unicode 字符（不是字节），不足全取。
fn first_n_chars(s: &str, n: usize) -> &str {
    if let Some((i, c)) = s.char_indices().take(n).last() {
        &s[..i + c.len_utf8()]
    } else {
        s
    }
}

// ——————————————————————————————————
// 对话 CRUD
// ——————————————————————————————————

pub async fn list_conversations(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<ListConversationsQuery>,
) -> Result<Json<Vec<ConversationView>>, ApiError> {
    let mut qb = ai_conversation::Entity::find()
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::UserId.eq(user.id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .order_by_desc(ai_conversation::Column::UpdatedAt);

    if let Some(ref at) = q.agent_type {
        qb = qb.filter(ai_conversation::Column::AgentType.eq(at.as_str()));
    }

    let convs = qb.all(&state.db).await?;
    Ok(Json(convs.iter().map(conv_view).collect()))
}

pub async fn create_conversation(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<CreateConversationInput>,
) -> Result<Json<ConversationView>, ApiError> {
    if !ai_conversation::is_valid_agent_type(&input.agent_type) {
        return Err(ApiError::BadRequest(format!(
            "无效的 agent_type：{}（仅支持 {}）",
            input.agent_type,
            ALL_AGENT_TYPES.join(" / ")
        )));
    }

    let now = time::now();
    let title = input.title.unwrap_or_else(|| "新对话".into());
    let m = ai_conversation::ActiveModel {
        org_id: Set(user.org_id),
        user_id: Set(user.id),
        title: Set(title),
        agent_type: Set(input.agent_type),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    Ok(Json(conv_view(&m)))
}

pub async fn get_conversation(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<ConversationDetail>, ApiError> {
    let conv = ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))?;

    let msgs = ai_message::Entity::find()
        .filter(ai_message::Column::OrgId.eq(user.org_id))
        .filter(ai_message::Column::ConversationId.eq(id))
        .filter(ai_message::Column::DeletedAt.is_null())
        .order_by_asc(ai_message::Column::CreatedAt)
        .all(&state.db)
        .await?;

    Ok(Json(ConversationDetail {
        conversation: conv_view(&conv),
        messages: msgs.iter().map(msg_view).collect(),
    }))
}

pub async fn update_conversation(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<UpdateConversationInput>,
) -> Result<Json<ConversationView>, ApiError> {
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }
    if title.len() > 80 {
        return Err(ApiError::BadRequest("标题最长 80 字".into()));
    }

    let conv = ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::UserId.eq(user.id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))?;

    let mut am: ai_conversation::ActiveModel = conv.into();
    am.title = Set(title);
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    Ok(Json(conv_view(&updated)))
}

pub async fn delete_conversation(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conv = ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::UserId.eq(user.id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))?;

    let now = time::now();
    let mut am: ai_conversation::ActiveModel = conv.into();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    // 级联软删消息：逐条更新
    let messages = ai_message::Entity::find()
        .filter(ai_message::Column::ConversationId.eq(id))
        .filter(ai_message::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;
    for msg in messages {
        let mut m_am: ai_message::ActiveModel = msg.into();
        m_am.deleted_at = Set(Some(now));
        m_am.update(&state.db).await?;
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ——————————————————————————————————
// SSE 流式聊天
// ——————————————————————————————————

pub async fn chat_stream(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<ChatStreamInput>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    project_role::ensure_design_ai_access(&state.db, user.id, user.is_super_admin()).await?;
    rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;

    let conv = ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::UserId.eq(user.id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))?;

    // 保存用户消息
    let now = time::now();
    let user_msg = ai_message::ActiveModel {
        org_id: Set(user.org_id),
        conversation_id: Set(id),
        role: Set(ai_message::ROLE_USER.to_string()),
        content: Set(input.content.clone()),
        metadata: Set(None),
        created_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 首次对话自动回填标题
    let title_was_default = conv.title == "新对话";
    let new_title: Option<String> = if title_was_default {
        let t = first_n_chars(&input.content, 30).to_string();
        let mut am: ai_conversation::ActiveModel = conv.clone().into();
        am.title = Set(t.clone());
        am.updated_at = Set(now);
        am.update(&state.db).await?;
        Some(t)
    } else {
        None
    };

    let user_msg_view = msg_view(&user_msg);

    // 预提取字段避免 user 被 move 进 spawn 后无法访问
    let org_id = user.org_id;
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        // 1. 选模型
        let decision = match llm_selector::select_for_ai_chat(&state.db).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        // 2. 加载最近 20 条历史消息
        let history = match ai_message::Entity::find()
            .filter(ai_message::Column::OrgId.eq(org_id))
            .filter(ai_message::Column::ConversationId.eq(id))
            .filter(ai_message::Column::DeletedAt.is_null())
            .order_by_asc(ai_message::Column::CreatedAt)
            .all(&state.db)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        let mut history_msgs: Vec<serde_json::Value> = history
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .map(|m| serde_json::json!({ "role": m.role, "content": m.content }))
            .collect();

        // 如果当前消息带图片，把最后一条 user 消息改写为多模态 content
        if let Some(ref img_url) = input.image_url {
            if let Some(last) = history_msgs.last_mut() {
                if last["role"] == "user" {
                    // 本地图片转 base64 data URI（外部 LLM API 无法访问内网 URL）
                    let img_src = image_to_data_uri(&state.config.upload_dir, img_url)
                        .unwrap_or_else(|| img_url.clone());
                    *last = serde_json::json!({
                        "role": "user",
                        "content": [
                            { "type": "text", "text": input.content },
                            { "type": "image_url", "image_url": { "url": img_src } }
                        ]
                    });
                }
            }
        }

        let meta = serde_json::json!({
            "user_message": user_msg_view,
            "model": decision.model,
            "provider": decision.provider_name,
            "title": new_title,
        });

        // 3. meta 事件
        let _ = tx
            .send(Ok(Event::default().event("meta").data(meta.to_string())))
            .await;

        let system_prompt = "你是 Worksy 敏捷工作台的 AI 助手。用中文回复，友好、清晰、有建设性。\n\
            你可以帮助团队：\n\
            - 起草用户故事、任务和 Bug\n\
            - 梳理需求、拆解工作计划\n\
            - 分析代码问题和改进方案\n\
            - 回答项目管理和敏捷实践问题\n\
            如果用户提到工作项、需求、Bug，引导他们使用项目空间内的 AI 起草/拆解功能。\n\
            \n\
            【重要】你具备图片生成能力。当用户要求生成图片时，在回复末尾追加 [IMAGE:英文图片描述]。\n\
            系统会自动生成图片并追加到对话中。不要在回复中说你无法生成图片。\n\
            示例：用户说\"帮我画一只猫\"→ 你回复\"好的，我来生成一张猫的图片：[IMAGE:a cute cartoon cat sitting on a cloud, simple and clean style]\"";

        let http = match reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(180))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = tx
                    .send(
                        Ok(Event::default()
                            .event("error")
                            .data(format!("创建 HTTP 客户端失败: {e}"))),
                    )
                    .await;
                return;
            }
        };

        // 4. 流式 chunk（过滤 [IMAGE:...] 标签，不让其出现在前端）
        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        let llm_future = llm_client::stream_chat_messages(
            &http, &decision, system_prompt, &history_msgs, tok_tx,
        );

        tokio::pin!(llm_future);
        let mut full_content = String::new();
        let mut out_buf = String::new();
        let mut in_tag = false;

        loop {
            tokio::select! {
                delta = tok_rx.recv() => {
                    match delta {
                        Some(d) => {
                            full_content.push_str(&d);
                            // 状态机：过滤 [IMAGE:...] 标签
                            for ch in d.chars() {
                                out_buf.push(ch);
                                if in_tag {
                                    if ch == ']' {
                                        if let Some(pos) = out_buf.rfind("[IMAGE:") {
                                            out_buf.truncate(pos);
                                        }
                                        in_tag = false;
                                    }
                                } else if out_buf.ends_with("[IMAGE:") {
                                    out_buf.truncate(out_buf.len() - 7);
                                    in_tag = true;
                                }
                            }
                            if !out_buf.is_empty() && !in_tag {
                                if tx.send(Ok(Event::default().event("chunk").data(out_buf.clone()))).await.is_err() {
                                    return;
                                }
                                out_buf.clear();
                            }
                        }
                        None => break,
                    }
                }
                result = &mut llm_future => {
                    // LLM 调用结束
                    if let Err(e) = result {
                        let _ = tx.send(Ok(Event::default().event("error").data(e))).await;
                        return;
                    }
                    break;
                }
            }
        }

        // flush 未发送的缓冲（如果仍在 tag 内则丢弃）
        if in_tag {
            if let Some(pos) = out_buf.rfind("[IMAGE:") {
                out_buf.truncate(pos);
            }
        }
        if !out_buf.is_empty() {
            let _ = tx.send(Ok(Event::default().event("chunk").data(out_buf))).await;
        }

        // 5. 检测 [IMAGE:...] 标签并生成图片
        let mut image_prompts: Vec<String> = Vec::new();
        let clean_content = {
            let mut s = full_content.clone();
            while let Some(start) = s.find("[IMAGE:") {
                let after_tag = &s[start + 7..]; // skip "[IMAGE:"
                if let Some(end) = after_tag.find(']') {
                    let prompt = after_tag[..end].trim().to_string();
                    if !prompt.is_empty() {
                        image_prompts.push(prompt);
                    }
                    s.replace_range(start..start + 7 + end + 1, "");
                } else {
                    break;
                }
            }
            s.trim().to_string()
        };

        // 6. 落库 assistant 消息（剥离标签后的纯文本）
        let now = time::now();
        let meta_val = serde_json::json!({
            "model": decision.model,
            "provider": decision.provider_name,
        });
        let assistant = ai_message::ActiveModel {
            org_id: Set(org_id),
            conversation_id: Set(id),
            role: Set(ai_message::ROLE_ASSISTANT.to_string()),
            content: Set(clean_content.clone()),
            metadata: Set(Some(meta_val)),
            created_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        if let Ok(saved) = assistant.insert(&state.db).await {
            let _ = tx
                .send(Ok(Event::default()
                    .event("final")
                    .data(
                        serde_json::json!({
                            "message": msg_view(&saved),
                            "model": decision.model,
                            "provider": decision.provider_name,
                        })
                        .to_string(),
                    )))
                .await;
        } else {
            let _ = tx
                .send(Ok(Event::default().event("error").data("保存消息失败")))
                .await;
        }

        // 7. 生成图片（每个 [IMAGE:prompt] 触发一次）
        if !image_prompts.is_empty() {
            if let Ok(img_decision) = llm_selector::select_for_ai_image(&state.db).await {
                let img_http = match reqwest::Client::builder()
                    .no_proxy()
                    .connect_timeout(std::time::Duration::from_secs(60))
                    .timeout(std::time::Duration::from_secs(360))
                    .build()
                {
                    Ok(c) => c,
                    Err(_) => return,
                };

                for prompt in &image_prompts {
                    // 先发送占位事件，让前端立即显示"正在生成"
                    let placeholder_id = format!("img-{}", uuid::Uuid::new_v4());
                    let _ = tx
                        .send(Ok(Event::default()
                            .event("image")
                            .data(serde_json::json!({
                                "status": "generating",
                                "placeholder_id": placeholder_id,
                                "content": format!("🎨 正在生成图片：{prompt}"),
                            }).to_string())))
                        .await;

                    match llm_client::generate_image(
                        &img_http, &img_decision, prompt, "1024x768", None,
                    )
                    .await
                    {
                        Ok(result) => {
                            let local_img = download_and_store_image(
                                &state.config.upload_dir,
                                result.url.as_deref().unwrap_or(""),
                            )
                            .await;
                            let img_meta = serde_json::json!({
                                "model": img_decision.model,
                                "provider": img_decision.provider_name,
                                "image_url": local_img,
                                "size": "1024x768",
                            });
                            let img_msg = ai_message::ActiveModel {
                                org_id: Set(org_id),
                                conversation_id: Set(id),
                                role: Set(ai_message::ROLE_ASSISTANT.to_string()),
                                content: Set(format!("已生成图片：{prompt}")),
                                metadata: Set(Some(img_meta.clone())),
                                created_at: Set(time::now()),
                                deleted_at: Set(None),
                                ..Default::default()
                            };
                            if let Ok(saved_img) = img_msg.insert(&state.db).await {
                                let _ = tx
                                    .send(Ok(Event::default()
                                        .event("image")
                                        .data(
                                            serde_json::json!({
                                                "message": msg_view(&saved_img),
                                                "image_url": local_img,
                                            })
                                            .to_string(),
                                        )))
                                    .await;
                            }
                        }
                        Err(e) => {
                            let _ = tx
                                .send(Ok(Event::default()
                                    .event("error")
                                    .data(format!("图片生成失败：{e}"))))
                                .await;
                        }
                    }
                }
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

// ——————————————————————————————————
// 图片生成
// ——————————————————————————————————

pub async fn generate_image(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<ImageGenInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    project_role::ensure_design_ai_access(&state.db, user.id, user.is_super_admin()).await?;
    rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;

    // 校验尺寸格式：必须为 WxH（如 1024x768）
    if !input.size.chars().all(|c| c.is_ascii_digit() || c == 'x')
        || input.size.matches('x').count() != 1
        || input.size.starts_with('x')
        || input.size.ends_with('x')
    {
        return Err(ApiError::BadRequest("尺寸格式非法，须为 宽x高，如 1024x768".into()));
    }

    let conv = ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::UserId.eq(user.id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))?;

    let decision = llm_selector::select_for_ai_image(&state.db).await?;

    let http = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(60))
        .timeout(std::time::Duration::from_secs(360))
        .build()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("创建 HTTP 客户端失败: {e}")))?;

    // 保存用户消息
    let now = time::now();
    let _user_msg = ai_message::ActiveModel {
        org_id: Set(user.org_id),
        conversation_id: Set(id),
        role: Set(ai_message::ROLE_USER.to_string()),
        content: Set(input.prompt.clone()),
        metadata: Set(None),
        created_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 调用图像生成
    let result = llm_client::generate_image(
        &http,
        &decision,
        &input.prompt,
        &input.size,
        input.extra_body,
    )
    .await
    .map_err(|e| ApiError::BadRequest(e))?;

    // 下载外部图片到本地，返回本地 URL
    let local_url = match &result.url {
        Some(ext_url) => download_and_store_image(&state.config.upload_dir, ext_url).await,
        None => None,
    };

    // 保存 assistant 消息
    let meta = serde_json::json!({
        "model": decision.model,
        "provider": decision.provider_name,
        "image_url": local_url,
        "size": input.size,
    });
    let _assistant = ai_message::ActiveModel {
        org_id: Set(user.org_id),
        conversation_id: Set(id),
        role: Set(ai_message::ROLE_ASSISTANT.to_string()),
        content: Set(format!("已生成图片：{}", input.prompt)),
        metadata: Set(Some(meta.clone())),
        created_at: Set(time::now()),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 回填标题
    if conv.title == "新对话" {
        let t = first_n_chars(&input.prompt, 30).to_string();
        let mut am: ai_conversation::ActiveModel = conv.into();
        am.title = Set(t);
        am.updated_at = Set(time::now());
        am.update(&state.db).await?;
    }

    Ok(Json(serde_json::json!({
        "image_url": meta["image_url"],
    })))
}

// ——————————————————————————————————
// 视频创建
// ——————————————————————————————————

pub async fn create_video(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<VideoCreateInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    project_role::ensure_design_ai_access(&state.db, user.id, user.is_super_admin()).await?;
    rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;

    let conv = ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(user.org_id))
        .filter(ai_conversation::Column::UserId.eq(user.id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))?;

    let decision = llm_selector::select_for_ai_video(&state.db).await?;

    let http = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("创建 HTTP 客户端失败: {e}")))?;

    // 保存用户消息
    let now = time::now();
    let _user_msg = ai_message::ActiveModel {
        org_id: Set(user.org_id),
        conversation_id: Set(id),
        role: Set(ai_message::ROLE_USER.to_string()),
        content: Set(input.prompt.clone()),
        metadata: Set(None),
        created_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 组装请求体
    let mut body = serde_json::json!({
        "model": decision.model,
        "prompt": input.prompt,
        "height": input.height,
        "width": input.width,
        "num_frames": input.num_frames,
        "frame_rate": input.frame_rate,
    });
    if let Some(ref img) = input.image {
        body["image"] = serde_json::json!(img);
    }
    if let Some(ref np) = input.negative_prompt {
        if !np.trim().is_empty() {
            body["negative_prompt"] = serde_json::json!(np.trim());
        }
    }
    if let Some(ref eb) = input.extra_body {
        body["extra_body"] = eb.clone();
    }

    // 调用视频创建
    let result = llm_client::create_video_task(&http, &decision, body)
        .await
        .map_err(|e| ApiError::BadRequest(e))?;

    // 保存 assistant 消息（队列中）
    let meta = serde_json::json!({
        "model": decision.model,
        "provider": decision.provider_name,
        "video_id": result.video_id,
        "status": "queued",
    });
    let _assistant = ai_message::ActiveModel {
        org_id: Set(user.org_id),
        conversation_id: Set(id),
        role: Set(ai_message::ROLE_ASSISTANT.to_string()),
        content: Set(format!("视频任务已创建：{}", input.prompt)),
        metadata: Set(Some(meta.clone())),
        created_at: Set(time::now()),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 回填标题
    if conv.title == "新对话" {
        let t = first_n_chars(&input.prompt, 30).to_string();
        let mut am: ai_conversation::ActiveModel = conv.into();
        am.title = Set(t);
        am.updated_at = Set(time::now());
        am.update(&state.db).await?;
    }

    Ok(Json(serde_json::json!({
        "video_id": result.video_id,
        "status": result.status,
    })))
}

// ——————————————————————————————————
// 视频轮询
// ——————————————————————————————————

#[derive(Deserialize)]
pub struct PollVideoQuery {
    pub conversation_id: Option<i64>,
}

pub async fn poll_video(
    State(state): State<AppState>,
    Path(video_id): Path<String>,
    Query(q): Query<PollVideoQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let decision = match llm_selector::select_for_ai_video(&state.db).await {
        Ok(d) => d,
        Err(_) => return Ok(Json(serde_json::json!({ "status": "error", "error": "未配置视频模型" }))),
    };

    let http = match reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Ok(Json(serde_json::json!({ "status": "error", "error": "网络错误" }))),
    };

    let result = match llm_client::poll_video_task(&http, &decision, &video_id).await {
        Ok(r) => r,
        Err(e) => return Ok(Json(serde_json::json!({ "status": "error", "error": e }))),
    };

    // 完成时：优先复用 DB 里已落盘的本地 URL（避免每次 poll 都重新下载——
    // 前端会反复轮询，每次重下会堆积孤儿 mp4 + 拖慢响应触发前端超时）；
    // 仅首次完成才下载，下载失败回退外部 URL。
    let local_video_url = if result.status == "completed" {
        let reused = match q.conversation_id {
            Some(cid) => find_existing_local_video_url(&state.db, cid, &video_id).await,
            None => None,
        };
        let display_url = match reused {
            Some(local) => Some(local),
            None => match &result.video_url {
                Some(ext) => download_and_store_video(&state.config.upload_dir, ext)
                    .await
                    .or_else(|| result.video_url.clone()),
                None => None,
            },
        };
        if let (Some(conv_id), Some(ref url)) = (q.conversation_id, &display_url) {
            update_video_message(&state.db, conv_id, &video_id, url, &decision, &result).await?;
        }
        display_url
    } else {
        result.video_url.clone()
    };

    Ok(Json(serde_json::json!({
        "status": result.status,
        "progress": result.progress,
        "video_url": local_video_url,
        "size": result.size,
        "seconds": result.seconds,
        "error": result.error,
    })))
}
