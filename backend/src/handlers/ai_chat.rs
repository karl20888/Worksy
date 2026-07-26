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
    QuerySelect,
};

use crate::auth::middleware::CurrentUser;
use crate::auth::project_role;
use crate::entity::{ai_conversation, ai_message, ai_conversation::ALL_AGENT_TYPES};
use crate::error::ApiError;
use crate::services::{ai_context, llm_client, llm_selector, rate_limit};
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
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let filename = format!("{}.mp4", uuid::Uuid::new_v4());
    let path = format!("{}/{}", dir, filename);
    tokio::fs::write(&path, &bytes).await.ok()?;
    Some(format!("/api/uploads/inline/{}/{}/{}", now.format("%Y"), now.format("%m"), filename))
}

/// 查 DB 是否已有该 video_id 的**本地**视频 URL（之前下载过，避免重复下载堆积孤儿文件）。
/// 只认 `/api/uploads/inline/` 开头的本地 URL；外部 URL 不算已落盘。
async fn find_existing_local_video_url(
    db: &sea_orm::DatabaseConnection,
    org_id: i64,
    conv_id: i64,
    video_id: &str,
) -> Option<String> {
    let msgs = ai_message::Entity::find()
        .filter(ai_message::Column::OrgId.eq(org_id))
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
    org_id: i64,
    conv_id: i64,
    video_id: &str,
    local_url: &str,
    decision: &llm_selector::LlmDecision,
    result: &llm_client::VideoPollResult,
) -> Result<(), ApiError> {
    use sea_orm::EntityTrait;
    let msgs = ai_message::Entity::find()
        .filter(ai_message::Column::OrgId.eq(org_id))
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
    // 裸 reqwest::get 没有任何超时，慢上游会把这个任务一直挂住
    let http = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .ok()?;
    let resp = http.get(ext_url).send().await.ok()?;
    let bytes = resp.bytes().await.ok()?;
    let now = time::now();
    let dir = format!("{}/inline/{}/{}", upload_dir.trim_end_matches('/'), now.format("%Y"), now.format("%m"));
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let ext = ext_url.rsplit('.').next().unwrap_or("png");
    let filename = format!("{}.{}", uuid::Uuid::new_v4(), ext);
    let path = format!("{}/{}", dir, filename);
    tokio::fs::write(&path, &bytes).await.ok()?;
    // 返回本地 URL（与 /api/uploads/inline 路由一致）
    Some(format!("/api/uploads/inline/{}/{}/{}", now.format("%Y"), now.format("%m"), filename))
}

/// 按归属加载会话：org + 用户双重过滤，防同组织内跨用户越权读写。
async fn load_owned_conversation<C: sea_orm::ConnectionTrait>(
    db: &C,
    id: i64,
    org_id: i64,
    user_id: i64,
) -> Result<ai_conversation::Model, ApiError> {
    ai_conversation::Entity::find_by_id(id)
        .filter(ai_conversation::Column::OrgId.eq(org_id))
        .filter(ai_conversation::Column::UserId.eq(user_id))
        .filter(ai_conversation::Column::DeletedAt.is_null())
        .one(db)
        .await?
        .ok_or(ApiError::NotFound("会话不存在"))
}

/// 把 inline 图片 URL 解析成磁盘路径。
/// URL 格式: /api/uploads/inline/2026/07/uuid-file.png
/// 文件路径: {upload_dir}/inline/2026/07/uuid-file.png
/// 只放行 inline 目录下的相对路径：url 由用户提交，不校验则可穿越到任意文件
/// 并被 base64 塞进多模态消息发往外部 LLM。
fn resolve_inline_path(upload_dir: &str, url: &str) -> Option<std::path::PathBuf> {
    let rel = url.strip_prefix("/api/uploads/inline/")?;
    if rel.is_empty() || rel.contains("..") || rel.starts_with('/') {
        return None;
    }
    Some(std::path::Path::new(upload_dir).join("inline").join(rel))
}

/// 单条回复最多触发几张生图：模型可能被提示注入诱导吐出大量 [IMAGE:] 标签，
/// 每个标签都是一次付费调用，必须封顶。
const MAX_IMAGES_PER_TURN: usize = 3;

/// 喂给模型的历史消息上限：条数挡住长会话，字符数挡住少数超长消息。
/// 不设限则请求体随会话无限膨胀，最终上游 400 或按超额 token 计费。
const MAX_HISTORY_MSGS: usize = 40;
const MAX_HISTORY_CHARS: usize = 24_000;

/// 把历史消息裁进上下文窗口：保留最近的若干条，并在字符预算内从新往旧收。
/// 最后一条（当前这轮用户输入）无论多长都必须保留，否则请求没有意义。
fn window_history(
    msgs: Vec<(String, String)>,
    max_msgs: usize,
    max_chars: usize,
) -> Vec<serde_json::Value> {
    let start = msgs.len().saturating_sub(max_msgs);
    let recent = &msgs[start..];

    let mut picked: Vec<&(String, String)> = Vec::new();
    let mut used = 0usize;
    for (i, m) in recent.iter().enumerate().rev() {
        let cost = m.1.chars().count();
        let is_last = i + 1 == recent.len();
        if !is_last && used + cost > max_chars {
            break;
        }
        used += cost;
        picked.push(m);
    }
    picked.reverse();
    picked
        .into_iter()
        .map(|(role, content)| serde_json::json!({ "role": role, "content": content }))
        .collect()
}

/// 从回复正文剥离 [IMAGE:...] 标签，返回（纯文本, 生图提示词列表）。
fn extract_image_prompts(full_content: &str) -> (String, Vec<String>) {
    let mut image_prompts: Vec<String> = Vec::new();
    let mut s = full_content.to_string();
    while let Some(start) = s.find("[IMAGE:") {
        let after_tag = &s[start + 7..];
        if let Some(end) = after_tag.find(']') {
            let prompt = after_tag[..end].trim().to_string();
            if !prompt.is_empty() && image_prompts.len() < MAX_IMAGES_PER_TURN {
                image_prompts.push(prompt);
            }
            // 超限的标签照样从正文剥离，只是不再触发生图
            s.replace_range(start..start + 7 + end + 1, "");
        } else {
            break;
        }
    }
    (s.trim().to_string(), image_prompts)
}

/// 组装 user 消息的 content：有图走多模态数组，无图退回纯文本。
fn user_message_content(text: &str, image_data_uri: Option<String>) -> serde_json::Value {
    match image_data_uri {
        Some(url) => serde_json::json!([
            { "type": "text", "text": text },
            { "type": "image_url", "image_url": { "url": url } }
        ]),
        None => serde_json::json!(text),
    }
}

/// 把上传图片的 API URL（/api/uploads/inline/...）转为 base64 data URI。
async fn image_to_data_uri(upload_dir: &str, url: &str) -> Option<String> {
    let abs = resolve_inline_path(upload_dir, url)?;
    let bytes = tokio::fs::read(&abs).await.ok()?;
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
    pub project_id: Option<i64>,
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
    /// 可选：把会话挂到某个项目，之后才能 @ 引用该项目的实体做上下文
    #[serde(default)]
    pub project_id: Option<i64>,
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
    /// 可选：@ 引用的项目实体，形如 ["work_item:12", "document:5"]，
    /// 其正文会被拼成隐藏上下文块喂给模型
    #[serde(default)]
    pub refs: Option<Vec<String>>,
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
        project_id: m.project_id,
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

    // 绑定项目前先验成员身份：否则任何人都能把会话挂到别人的项目上，
    // 进而通过 @ 引用读到那个项目的需求与文档正文。
    // 同时要单独确认项目确实存在且同组织——super_admin 会被 ensure_member 直接放行，
    // 光靠它会让会话挂到一个根本不存在的项目上。
    if let Some(pid) = input.project_id {
        let exists = crate::entity::project::Entity::find_by_id(pid)
            .filter(crate::entity::project::Column::OrgId.eq(user.org_id))
            .filter(crate::entity::project::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .is_some();
        if !exists {
            return Err(ApiError::NotFound("项目不存在"));
        }
        project_role::ensure_member(&state.db, pid, &user).await?;
    }

    let now = time::now();
    let title = input.title.unwrap_or_else(|| "新对话".into());
    let m = ai_conversation::ActiveModel {
        org_id: Set(user.org_id),
        user_id: Set(user.id),
        project_id: Set(input.project_id),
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
    let conv = load_owned_conversation(&state.db, id, user.org_id, user.id).await?;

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
    // @ 引用的上下文只在绑了项目的会话里生效：没有项目就无从判断能读哪些资料
    let ctx_project_id = conv.project_id;
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        // 1. 选模型
        let decision = match llm_selector::select_for_ai_chat(&state.db, org_id).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        // 2. 加载历史消息：DB 侧先按时间倒序取最近若干条（别把长会话整段拉进内存），
        //    再翻回正序交给 window_history 做条数 + 字符预算的二次收口。
        let history = match ai_message::Entity::find()
            .filter(ai_message::Column::OrgId.eq(org_id))
            .filter(ai_message::Column::ConversationId.eq(id))
            .filter(ai_message::Column::DeletedAt.is_null())
            .order_by_desc(ai_message::Column::CreatedAt)
            .limit(MAX_HISTORY_MSGS as u64)
            .all(&state.db)
            .await
        {
            Ok(mut rows) => {
                rows.reverse();
                rows
            }
            Err(e) => {
                let _ = tx
                    .send(Ok(Event::default().event("error").data(e.to_string())))
                    .await;
                return;
            }
        };

        let mut history_msgs = window_history(
            history
                .iter()
                .filter(|m| m.role == "user" || m.role == "assistant")
                .map(|m| (m.role.clone(), m.content.clone()))
                .collect(),
            MAX_HISTORY_MSGS,
            MAX_HISTORY_CHARS,
        );

        // 如果当前消息带图片，把最后一条 user 消息改写为多模态 content。
        // 本地图片转 base64 data URI（外部 LLM API 无法访问内网 URL）；解析失败则不附图，
        // 绝不回退透传原始 URL——那等于把任意内网地址交给外部模型去取。
        if let Some(ref img_url) = input.image_url {
            if let Some(img_src) = image_to_data_uri(&state.config.upload_dir, img_url).await {
                if let Some(last) = history_msgs.last_mut() {
                    if last["role"] == "user" {
                        last["content"] = user_message_content(&input.content, Some(img_src));
                    }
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

        let base_prompt = "你是 Worksy 敏捷工作台的 AI 助手。用中文回复，友好、清晰、有建设性。\n\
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

        // 把用户 @ 的项目实体正文作为隐藏上下文附在 system 后面：
        // 取数受会话绑定的项目约束，用户读不到的资料模型也读不到。
        let ctx_block = match (ctx_project_id, input.refs.as_ref()) {
            (Some(pid), Some(refs)) if !refs.is_empty() => {
                let items = ai_context::load_ref_bodies(&state.db, pid, refs).await;
                ai_context::build_context_block(&items)
            }
            _ => String::new(),
        };
        let system_prompt = if ctx_block.is_empty() {
            base_prompt.to_string()
        } else {
            format!("{base_prompt}\n\n{ctx_block}")
        };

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
            &http, &decision, &system_prompt, &history_msgs, tok_tx,
        );

        tokio::pin!(llm_future);
        let mut full_content = String::new();
        let mut out_buf = String::new();
        let mut in_tag = false;
        // 客户端中途断开（用户点了停止/关了页面）：不能直接 return 丢掉已生成的内容，
        // 否则用户刷新后那半截回复凭空消失。改为跳出循环走统一落库点。
        let mut client_gone = false;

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
                                    client_gone = true;
                                    break;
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
        let (clean_content, image_prompts) = extract_image_prompts(&full_content);

        // 6. 落库 assistant 消息（剥离标签后的纯文本）。
        //    被用户中断时也要落库已生成的部分，并标记 stopped 供前端显示"（已停止）"；
        //    但一个字都没生成就没必要留空消息。
        if client_gone && clean_content.is_empty() {
            return;
        }
        let now = time::now();
        let mut meta_val = serde_json::json!({
            "model": decision.model,
            "provider": decision.provider_name,
        });
        if client_gone {
            meta_val["stopped"] = serde_json::json!(true);
        }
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

        // 客户端已经走了：内容已保存，没必要再发 final，更不该继续为无人接收的图片付费
        if client_gone {
            return;
        }

        // 7. 生成图片（每个 [IMAGE:prompt] 触发一次）
        if !image_prompts.is_empty() {
            if let Ok(img_decision) = llm_selector::select_for_ai_image(&state.db, org_id).await {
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
                    // 先发送占位事件，让前端立即显示"正在生成"。
                    // 发送失败即客户端已断开：立刻停手，否则会继续为没人接收的图片付费。
                    let placeholder_id = format!("img-{}", uuid::Uuid::new_v4());
                    if tx
                        .send(Ok(Event::default()
                            .event("image")
                            .data(serde_json::json!({
                                "status": "generating",
                                "placeholder_id": placeholder_id,
                                "content": format!("🎨 正在生成图片：{prompt}"),
                            }).to_string())))
                        .await
                        .is_err()
                    {
                        return;
                    }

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

    let decision = llm_selector::select_for_ai_image(&state.db, user.org_id).await?;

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

    let decision = llm_selector::select_for_ai_video(&state.db, user.org_id).await?;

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
    user: CurrentUser,
    Path(video_id): Path<String>,
    Query(q): Query<PollVideoQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // 轮询走独立的宽松桶：前端每几秒查一次状态，占生成配额会把用户自己的聊天挤成 429
    rate_limit::ensure_ai_poll_rate(&state, user.org_id, user.id).await?;
    // 带会话时先校验归属：轮询会用我方 key 打上游、落盘文件、回写消息，
    // 不校验就等于让任何人拿别人的会话 id 触发这些副作用。
    if let Some(cid) = q.conversation_id {
        load_owned_conversation(&state.db, cid, user.org_id, user.id).await?;
    }

    let decision = match llm_selector::select_for_ai_video(&state.db, user.org_id).await {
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
            Some(cid) => find_existing_local_video_url(&state.db, user.org_id, cid, &video_id).await,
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
            update_video_message(&state.db, user.org_id, conv_id, &video_id, url, &decision, &result).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::{Database, DatabaseConnection, TransactionTrait};
    use serial_test::serial;

    async fn db() -> DatabaseConnection {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();
        db
    }

    /// 在事务里 seed 一个会话，用完回滚不污染库。
    async fn seed_conversation<C: sea_orm::ConnectionTrait>(
        conn: &C,
        org_id: i64,
        user_id: i64,
    ) -> ai_conversation::Model {
        let now = time::now();
        ai_conversation::ActiveModel {
            org_id: Set(org_id),
            user_id: Set(user_id),
            title: Set("t".into()),
            agent_type: Set("chat".into()),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(conn)
        .await
        .unwrap()
    }

    #[tokio::test]
    #[serial]
    #[ignore] // 需 docker PG：cargo test -- --ignored
    async fn load_owned_conversation_allows_owner() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        let conv = seed_conversation(&txn, 1, 9001).await;

        let got = load_owned_conversation(&txn, conv.id, 1, 9001).await;
        assert!(got.is_ok(), "本人必须能读自己的会话");
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[serial]
    #[ignore]
    async fn load_owned_conversation_rejects_same_org_other_user() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        let conv = seed_conversation(&txn, 1, 9001).await;

        // 同组织的另一个用户拿着 id 直接读 —— 必须拒绝
        let got = load_owned_conversation(&txn, conv.id, 1, 9002).await;
        assert!(got.is_err(), "同组织其他用户不得读取他人 AI 会话");
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[serial]
    #[ignore]
    async fn load_owned_conversation_rejects_other_org() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        let conv = seed_conversation(&txn, 1, 9001).await;

        let got = load_owned_conversation(&txn, conv.id, 2, 9001).await;
        assert!(got.is_err(), "跨组织不得读取会话");
        txn.rollback().await.unwrap();
    }

    #[test]
    fn resolve_inline_path_accepts_normal_inline_url() {
        let got = resolve_inline_path("/srv/uploads", "/api/uploads/inline/2026/07/abc-pic.png");
        assert_eq!(
            got,
            Some(std::path::PathBuf::from(
                "/srv/uploads/inline/2026/07/abc-pic.png"
            ))
        );
    }

    #[test]
    fn resolve_inline_path_rejects_parent_traversal() {
        let got = resolve_inline_path("/srv/uploads", "/api/uploads/inline/../../../../etc/passwd");
        assert_eq!(got, None, "含 .. 的穿越路径必须拒绝");
    }

    #[test]
    fn resolve_inline_path_rejects_non_inline_prefix() {
        // 绕过 inline 目录直接读 uploads 下其它区域（如附件私有目录）也必须拒绝
        let got = resolve_inline_path("/srv/uploads", "/api/uploads/2026/07/private-attachment.pdf");
        assert_eq!(got, None, "非 inline 前缀必须拒绝");
    }

    fn pairs(n: usize, body: &str) -> Vec<(String, String)> {
        (0..n)
            .map(|i| {
                let role = if i % 2 == 0 { "user" } else { "assistant" };
                (role.to_string(), format!("{body}{i}"))
            })
            .collect()
    }

    #[test]
    fn window_history_keeps_only_recent_messages() {
        let got = window_history(pairs(100, "m"), 40, MAX_HISTORY_CHARS);
        assert_eq!(got.len(), 40, "超出条数上限时只保留最近 40 条");
        assert_eq!(got.last().unwrap()["content"], "m99", "最后一条必须是最新的");
        assert_eq!(got[0]["content"], "m60", "应从第 60 条开始（最近 40 条）");
    }

    #[test]
    fn window_history_respects_char_budget() {
        // 每条 100 字符，预算 250 → 从新往旧只装得下 2 条
        let msgs: Vec<(String, String)> = (0..10)
            .map(|i| ("user".to_string(), format!("{i}").repeat(100)))
            .collect();
        let got = window_history(msgs, 40, 250);
        assert_eq!(got.len(), 2, "超字符预算时丢弃更旧的消息");
        assert_eq!(got.last().unwrap()["content"], "9".repeat(100));
    }

    #[test]
    fn window_history_always_keeps_last_message() {
        // 当前这轮输入本身就超预算，也不能被裁掉，否则请求没有意义
        let msgs = vec![
            ("user".to_string(), "旧".repeat(100)),
            ("user".to_string(), "超长当前输入".repeat(9999)),
        ];
        let got = window_history(msgs, 40, 100);
        assert_eq!(got.len(), 1);
        assert!(got[0]["content"].as_str().unwrap().starts_with("超长当前输入"));
    }

    #[test]
    fn window_history_passes_short_history_through() {
        let got = window_history(pairs(3, "x"), 40, MAX_HISTORY_CHARS);
        assert_eq!(got.len(), 3, "未超限时原样保留");
        assert_eq!(got[0]["role"], "user");
        assert_eq!(got[1]["role"], "assistant");
    }

    #[test]
    fn extract_image_prompts_caps_per_turn() {
        // 被诱导吐出大量标签时只取前 MAX_IMAGES_PER_TURN 个，其余忽略
        let content = "[IMAGE:a][IMAGE:b][IMAGE:c][IMAGE:d][IMAGE:e]";
        let (_, prompts) = extract_image_prompts(content);
        assert_eq!(prompts, vec!["a", "b", "c"]);
    }

    #[test]
    fn extract_image_prompts_strips_tags_from_text() {
        let (text, prompts) = extract_image_prompts("给你画一只猫[IMAGE:一只橘猫]喜欢吗");
        assert_eq!(text, "给你画一只猫喜欢吗");
        assert_eq!(prompts, vec!["一只橘猫"]);
    }

    #[test]
    fn extract_image_prompts_ignores_unclosed_tag() {
        let (text, prompts) = extract_image_prompts("正文[IMAGE:没有闭合");
        assert_eq!(text, "正文[IMAGE:没有闭合");
        assert!(prompts.is_empty());
    }

    #[test]
    fn extract_image_prompts_without_tag_returns_text_as_is() {
        let (text, prompts) = extract_image_prompts("普通回复");
        assert_eq!(text, "普通回复");
        assert!(prompts.is_empty());
    }

    #[test]
    fn user_message_content_without_image_is_plain_text() {
        // 图片解析失败时必须退回纯文本，绝不能把原始 URL 透传给外部 LLM
        let got = user_message_content("看看这张图", None);
        assert_eq!(got, serde_json::json!("看看这张图"));
    }

    #[test]
    fn user_message_content_with_image_is_multimodal() {
        let got = user_message_content("看看这张图", Some("data:image/png;base64,AAA".into()));
        assert_eq!(
            got,
            serde_json::json!([
                { "type": "text", "text": "看看这张图" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAA" } }
            ])
        );
    }

    #[test]
    fn resolve_inline_path_rejects_absolute_escape() {
        let got = resolve_inline_path("/srv/uploads", "/etc/passwd");
        assert_eq!(got, None, "绝对路径必须拒绝");
    }
}
