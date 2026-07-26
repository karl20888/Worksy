use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::HeaderMap,
    response::Response,
    Json,
};
use serde::Serialize;

use crate::auth::middleware::CurrentUser;
use crate::auth::project_role;
use crate::auth::proxy_auth::ProxyUser;
use crate::entity::llm_provider::PROTOCOL_ANTHROPIC;
use crate::error::ApiError;
use crate::services::{llm_client, llm_selector, rate_limit};
use crate::state::AppState;

const PROXY_BASE_PATH: &str = "/api/ai/llm-proxy";

/// 转发上游时从客户端**白名单**透传的协议特性头（绝不含 authorization / x-api-key——
/// 那俩必须被真实 provider key 覆盖）。`anthropic-beta` / `openai-beta`：AI SDK 启用
/// token-efficient-tools / fine-grained-tool-streaming / prompt-caching 等高级特性时下发，
/// 透明代理若吞掉它们，OpenPencil 的 tool-calling agent 会在上游静默降级。
const FORWARD_HEADERS: &[&str] = &["anthropic-beta", "openai-beta"];

#[derive(Serialize)]
pub struct DesignAiConfig {
    pub configured: bool,
    pub protocol: String,
    pub model: String,
    pub base_path: String,
}

pub async fn design_config(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<DesignAiConfig>, ApiError> {
    // 可用人群门：与 llm_proxy 同一道（super_admin 或项目成员），孤儿账号 403
    project_role::ensure_design_ai_access(&state.db, user.id, user.is_super_admin()).await?;
    match llm_selector::select_for_design_assist(&state.db, user.org_id).await {
        Ok(d) => Ok(Json(DesignAiConfig {
            configured: true,
            protocol: d.protocol,
            model: d.model,
            base_path: PROXY_BASE_PATH.into(),
        })),
        // 仅"未配置"语义（BadRequest）才返回 configured:false；DB 等内部故障冒泡成 500，别掩盖
        Err(ApiError::BadRequest(_)) => Ok(Json(DesignAiConfig {
            configured: false,
            protocol: String::new(),
            model: String::new(),
            base_path: PROXY_BASE_PATH.into(),
        })),
        Err(e) => Err(e),
    }
}

pub async fn llm_proxy(
    State(state): State<AppState>,
    user: ProxyUser,
    Path(_rest): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    // 可用人群门 + 限流（都在转发前）
    project_role::ensure_design_ai_access(&state.db, user.id, user.is_super_admin()).await?;
    rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;
    let decision = llm_selector::select_for_design_assist(&state.db, user.org_id).await?;

    // 改写 model 为 Worksy 配置（覆盖客户端值），其余字段（messages/tools/stream…）原样透传
    let mut payload: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|_| ApiError::BadRequest("代理请求体必须是 JSON".into()))?;
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "model".into(),
            serde_json::Value::String(decision.model.clone()),
        );
    }
    let out_body = serde_json::to_vec(&payload)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("代理请求体序列化失败: {e}")))?;

    let url = llm_client::request_url(&decision.protocol, &decision.base_url);
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        // 流式刻意不设总超时（长对话/多轮 agent 合理），但设 read 超时：相邻字节最大间隔，
        // 挡上游建连后静默挂死把连接钉死。
        .read_timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("构造 HTTP 客户端失败: {e}")))?;

    let mut req = http
        .post(&url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(out_body);

    // 注入真实上游鉴权（覆盖客户端携带的 Worksy JWT）
    req = match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => {
            // 优先用客户端下发的 anthropic-version（与其请求体格式匹配），缺省再兜底基线版本
            let ver = headers
                .get("anthropic-version")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("2023-06-01")
                .to_string();
            req.header("x-api-key", &decision.api_key)
                .header("anthropic-version", ver)
        }
        _ => req.header(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {}", decision.api_key),
        ),
    };

    // 白名单透传客户端的协议特性头，保住 tool-calling 高级特性
    for name in FORWARD_HEADERS {
        if let Some(val) = headers.get(*name).and_then(|v| v.to_str().ok()) {
            req = req.header(*name, val);
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("LLM 代理转发失败: {e}")))?;

    let status = resp.status();

    // 上游错误：按既有约定（llm_client.rs:88-93）只把错误体写日志、对外给脱敏通用体，
    // 但保留原 status 让 AI SDK 正常感知 4xx/5xx（避免泄漏 provider 账号/配额/组织信息）。
    if !status.is_success() {
        let raw = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %status, body = %raw, "LLM 上游返回错误（全文仅入日志，对外脱敏）");
        let generic = serde_json::json!({
            "error": { "message": format!("LLM 上游返回错误 (HTTP {})，请稍后重试", status.as_u16()) }
        });
        return Response::builder()
            .status(status.as_u16())
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .body(Body::from(generic.to_string()))
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("构造代理错误响应失败: {e}")));
    }

    // 成功：透明回传 content-type + 流式 body（SSE token 流 / tool_calls，不解析）
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    Response::builder()
        .status(status.as_u16())
        .header(axum::http::header::CONTENT_TYPE, content_type)
        .body(Body::from_stream(resp.bytes_stream()))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("构造代理响应失败: {e}")))
}
