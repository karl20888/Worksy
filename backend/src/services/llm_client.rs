//! 双协议（openai 兼容 / anthropic）LLM 流式调用。
//! 纯函数（request_url / request_body / extract_delta）易单测；stream_chat 驱动 reqwest 流。
use crate::entity::llm_provider::PROTOCOL_ANTHROPIC;
use crate::services::llm_selector::LlmDecision;

/// 去掉结尾 `/` 与 `/v1`（anthropic 防 `/v1/v1/messages`）。
fn trim_v1(base: &str) -> String {
    base.trim_end_matches('/')
        .trim_end_matches("/v1")
        .trim_end_matches('/')
        .to_string()
}

/// 约定：openai 兼容的 base_url 填到 `/v1` 为止（如 https://api.deepseek.com/v1）。
pub fn request_url(protocol: &str, base_url: &str) -> String {
    match protocol {
        PROTOCOL_ANTHROPIC => format!("{}/v1/messages", trim_v1(base_url)),
        _ => format!("{}/chat/completions", base_url.trim_end_matches('/')),
    }
}

pub fn request_body(decision: &LlmDecision, system: &str, user: &str) -> serde_json::Value {
    let max = decision.max_tokens.unwrap_or(2048);
    match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => serde_json::json!({
            "model": decision.model,
            "system": system,
            "messages": [{ "role": "user", "content": user }],
            "max_tokens": max,
            "temperature": decision.temperature,
            "stream": true,
        }),
        _ => serde_json::json!({
            "model": decision.model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user },
            ],
            "max_tokens": max,
            "temperature": decision.temperature,
            "stream": true,
        }),
    }
}

/// 多轮对话版：传完整 messages 数组（不含 system，system 单独传）。
pub fn request_body_messages(
    decision: &LlmDecision,
    system: &str,
    messages: &[serde_json::Value],
) -> serde_json::Value {
    let max = decision.max_tokens.unwrap_or(2048);
    let mut full: Vec<serde_json::Value> = Vec::with_capacity(messages.len() + 1);
    full.push(serde_json::json!({ "role": "system", "content": system }));
    full.extend_from_slice(messages);
    match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => {
            // system 提到顶层，messages 不含 system 角色
            let msgs: Vec<_> = full
                .iter()
                .filter(|m| m["role"] != "system")
                .cloned()
                .collect();
            serde_json::json!({
                "model": decision.model,
                "system": system,
                "messages": msgs,
                "max_tokens": max,
                "temperature": decision.temperature,
                "stream": true,
            })
        }
        _ => serde_json::json!({
            "model": decision.model,
            "messages": full,
            "max_tokens": max,
            "temperature": decision.temperature,
            "stream": true,
        }),
    }
}

/// 从一行 SSE 的 `data:` 负载（JSON）提取文本增量。`[DONE]`/非文本事件 → None。
pub fn extract_delta(protocol: &str, data_json: &str) -> Option<String> {
    let s = data_json.trim();
    if s.is_empty() || s == "[DONE]" {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    match protocol {
        // {"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}
        PROTOCOL_ANTHROPIC => v.get("delta")?.get("text")?.as_str().map(str::to_string),
        // {"choices":[{"delta":{"content":"x"}}]}
        _ => v
            .get("choices")?
            .get(0)?
            .get("delta")?
            .get("content")?
            .as_str()
            .map(str::to_string),
    }
}

/// 发请求并把文本增量逐个送进 tx。自然结束/接收端关闭即返回 Ok。
pub async fn stream_chat(
    http: &reqwest::Client,
    decision: &LlmDecision,
    system: &str,
    user: &str,
    tx: tokio::sync::mpsc::Sender<String>,
) -> Result<(), String> {
    use futures::StreamExt;

    let url = request_url(&decision.protocol, &decision.base_url);
    let body = request_body(decision, system, user);
    let req = http.post(&url).json(&body);
    let req = match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => req
            .header("x-api-key", &decision.api_key)
            .header("anthropic-version", "2023-06-01"),
        _ => req.header("authorization", format!("Bearer {}", decision.api_key)),
    };

    let resp = req.send().await.map_err(|e| format!("LLM 请求失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %st, body = %t, "LLM provider 返回错误");
        return Err(format!("LLM 服务异常 (HTTP {st})，请稍后重试"));
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("流读取失败: {e}"))?;
        buf.extend_from_slice(&chunk);
        for line in drain_lines(&mut buf)? {
            if let Some(data) = line.strip_prefix("data:") {
                if let Some(delta) = extract_delta(&decision.protocol, data) {
                    if tx.send(delta).await.is_err() {
                        return Ok(()); // 接收端已关闭
                    }
                }
            }
        }
    }
    Ok(())
}

/// 多轮对话版流式聊天：传完整 messages 数组代替 system+user。
pub async fn stream_chat_messages(
    http: &reqwest::Client,
    decision: &LlmDecision,
    system: &str,
    messages: &[serde_json::Value],
    tx: tokio::sync::mpsc::Sender<String>,
) -> Result<(), String> {
    use futures::StreamExt;

    let url = request_url(&decision.protocol, &decision.base_url);
    let body = request_body_messages(decision, system, messages);
    let req = http.post(&url).json(&body);
    let req = match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => req
            .header("x-api-key", &decision.api_key)
            .header("anthropic-version", "2023-06-01"),
        _ => req.header("authorization", format!("Bearer {}", decision.api_key)),
    };

    let resp = req.send().await.map_err(|e| format!("LLM 请求失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %st, body = %t, "LLM provider 返回错误");
        return Err(format!("LLM 服务异常 (HTTP {st})，请稍后重试"));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("流读取失败: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let line = line.trim_end();
            if let Some(data) = line.strip_prefix("data:") {
                if let Some(delta) = extract_delta(&decision.protocol, data) {
                    if tx.send(delta).await.is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }
    Ok(())
}

// ——————————————————————————————————
// 图像生成
// ——————————————————————————————————

/// 图像生成结果。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImageGenResult {
    pub url: Option<String>,
    pub b64_json: Option<String>,
}

/// 调用图像生成 API（同步）。base_url 约定到 /v1，自动拼接 /images/generations。
pub async fn generate_image(
    http: &reqwest::Client,
    decision: &LlmDecision,
    prompt: &str,
    size: &str,
    extra_body: Option<serde_json::Value>,
) -> Result<ImageGenResult, String> {
    let base = decision.base_url.trim_end_matches('/');
    let url = format!("{}/images/generations", base);

    let mut root = serde_json::json!({
        "model": decision.model,
        "prompt": prompt,
        "size": size,
        "extra_body": {
            "response_format": "url"
        }
    });
    if let Some(eb) = extra_body {
        if let Some(obj) = eb.as_object() {
            for (k, v) in obj {
                root["extra_body"][k] = v.clone();
            }
        }
    }

    let req = http
        .post(&url)
        .json(&root)
        .header("authorization", format!("Bearer {}", decision.api_key));

    let resp = req.send().await.map_err(|e| format!("图片生成请求失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %st, body = %t, "图片生成 provider 返回错误");
        return Err(format!("图片生成失败 (HTTP {st})，请稍后重试"));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析图片生成响应失败: {e}"))?;

    let data = &body["data"][0];
    Ok(ImageGenResult {
        url: data["url"].as_str().map(str::to_string),
        b64_json: data["b64_json"].as_str().map(str::to_string),
    })
}

// ——————————————————————————————————
// 视频生成
// ——————————————————————————————————

/// 视频任务创建结果。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VideoTaskResult {
    pub task_id: String,
    pub video_id: String,
    pub status: String,
}

/// 视频轮询结果。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VideoPollResult {
    pub status: String,
    pub progress: Option<i32>,
    pub video_url: Option<String>,
    pub size: Option<String>,
    pub seconds: Option<String>,
    pub error: Option<String>,
}

/// 创建视频任务（异步）。base_url 约定到 /v1，自动拼接 /videos。
pub async fn create_video_task(
    http: &reqwest::Client,
    decision: &LlmDecision,
    body: serde_json::Value,
) -> Result<VideoTaskResult, String> {
    let base = decision.base_url.trim_end_matches('/');
    let url = format!("{}/videos", base);

    let req = http
        .post(&url)
        .json(&body)
        .header("authorization", format!("Bearer {}", decision.api_key));

    let resp = req.send().await.map_err(|e| format!("视频创建请求失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %st, body = %t, "视频创建 provider 返回错误");
        return Err(format!("视频创建失败 (HTTP {st})，请稍后重试"));
    }

    let v: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析视频创建响应失败: {e}"))?;

    Ok(VideoTaskResult {
        task_id: v["id"]
            .as_str()
            .or_else(|| v["task_id"].as_str())
            .unwrap_or("")
            .to_string(),
        video_id: v["video_id"].as_str().unwrap_or("").to_string(),
        status: v["status"].as_str().unwrap_or("queued").to_string(),
    })
}

/// 轮询视频任务状态。base_url 约定到 /v1，轮询端点在根域名 /agnesapi。
pub async fn poll_video_task(
    http: &reqwest::Client,
    decision: &LlmDecision,
    video_id: &str,
) -> Result<VideoPollResult, String> {
    let root = trim_v1(&decision.base_url);
    let url = format!("{}/agnesapi?video_id={}", root, video_id);

    let resp = http
        .get(&url)
        .header("authorization", format!("Bearer {}", decision.api_key))
        .send()
        .await
        .map_err(|e| format!("视频轮询请求失败: {e}"))?;

    if !resp.status().is_success() {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %st, body = %t, "视频轮询返回错误");
        return Err(format!("视频状态查询失败 (HTTP {st})"));
    }

    let v: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析视频轮询响应失败: {e}"))?;

    Ok(VideoPollResult {
        status: v["status"].as_str().unwrap_or("unknown").to_string(),
        progress: v["progress"].as_i64().map(|n| n as i32),
        // Agnes 返回结构不一致：新版详细返回把 URL 放 `url`；旧版简洁返回偶尔塞进 `remixed_from_video_id`。
        // 优先 url，回退 remixed_from_video_id 兼容。
        video_url: v["url"]
            .as_str()
            .or_else(|| v["remixed_from_video_id"].as_str())
            .map(str::to_string),
        size: v["size"].as_str().map(str::to_string),
        seconds: v["seconds"].as_str().map(str::to_string),
        error: v["error"].as_str().map(str::to_string),
    })
}

/// SSE 缓冲上限：上游若长时间不发换行，缓冲不能无限涨。
const MAX_STREAM_BUF: usize = 1 << 20; // 1 MiB

/// 从字节缓冲里切出所有完整行（行尾已 trim）。
/// 必须按**行边界**解码而不是按 chunk 边界：TCP 随时可能把一个汉字切成两半，
/// 逐 chunk 调 from_utf8_lossy 会把它变成替换字符，中文流式输出就会冒乱码。
fn drain_lines(buf: &mut Vec<u8>) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = buf.drain(..=pos).collect();
        lines.push(String::from_utf8_lossy(&line).trim_end().to_string());
    }
    if buf.len() > MAX_STREAM_BUF {
        return Err("流响应异常：单行超出缓冲上限".into());
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_chunk_decoding_corrupts_multibyte_chars() {
        // 记录旧实现为什么不行：汉字被切在两个 chunk 之间时，逐 chunk 解码必然产出替换字符
        let bytes = "你好".as_bytes();
        let joined = format!(
            "{}{}",
            String::from_utf8_lossy(&bytes[..2]),
            String::from_utf8_lossy(&bytes[2..])
        );
        assert!(joined.contains('\u{FFFD}'), "逐 chunk 解码会毁掉跨包汉字");
    }

    #[test]
    fn drain_lines_holds_incomplete_multibyte_until_complete() {
        let full = "data: 你好世界\n".as_bytes();
        let mut buf: Vec<u8> = Vec::new();

        // 在第一个汉字的字节中间断开（模拟 TCP 分片）
        buf.extend_from_slice(&full[..8]);
        let lines = drain_lines(&mut buf).unwrap();
        assert!(lines.is_empty(), "没收到换行前不产出任何行");

        buf.extend_from_slice(&full[8..]);
        let lines = drain_lines(&mut buf).unwrap();
        assert_eq!(lines, vec!["data: 你好世界"]);
        assert!(!lines[0].contains('\u{FFFD}'), "跨包汉字必须完好无损");
    }

    #[test]
    fn drain_lines_splits_multiple_lines() {
        let mut buf = b"data: a\ndata: b\ndata: c".to_vec();
        let lines = drain_lines(&mut buf).unwrap();
        assert_eq!(lines, vec!["data: a", "data: b"]);
        assert_eq!(buf, b"data: c", "不完整的尾行留在缓冲里");
    }

    #[test]
    fn drain_lines_rejects_unbounded_buffer() {
        let mut buf = vec![b'x'; MAX_STREAM_BUF + 1];
        assert!(drain_lines(&mut buf).is_err(), "无换行的超大缓冲必须报错");
    }

    #[test]
    fn url_openai_keeps_v1() {
        assert_eq!(
            request_url("openai", "https://api.deepseek.com/v1"),
            "https://api.deepseek.com/v1/chat/completions"
        );
    }

    #[test]
    fn url_anthropic_dedups_v1() {
        assert_eq!(
            request_url("anthropic", "https://api.anthropic.com"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            request_url("anthropic", "https://relay.example/v1"),
            "https://relay.example/v1/messages"
        );
    }

    #[test]
    fn delta_openai() {
        let line = r#"{"choices":[{"delta":{"content":"你好"}}]}"#;
        assert_eq!(extract_delta("openai", line), Some("你好".to_string()));
        assert_eq!(extract_delta("openai", "[DONE]"), None);
        assert_eq!(
            extract_delta("openai", r#"{"choices":[{"delta":{}}]}"#),
            None
        );
    }

    #[test]
    fn delta_anthropic() {
        let line = r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}"#;
        assert_eq!(extract_delta("anthropic", line), Some("Hi".to_string()));
        let start = r#"{"type":"message_start","message":{}}"#;
        assert_eq!(extract_delta("anthropic", start), None);
    }

    #[test]
    fn body_has_stream_and_model() {
        let d = LlmDecision {
            provider_id: 1,
            provider_name: "x".into(),
            base_url: "b".into(),
            api_key: "k".into(),
            protocol: "openai".into(),
            model: "gpt-4o-mini".into(),
            temperature: 0.5,
            max_tokens: Some(1000),
        };
        let b = request_body(&d, "sys", "usr");
        assert_eq!(b["model"], "gpt-4o-mini");
        assert_eq!(b["stream"], true);
        assert_eq!(b["messages"][0]["role"], "system");
    }

    #[test]
    fn body_messages_includes_system_and_history() {
        let d = LlmDecision {
            provider_id: 1,
            provider_name: "x".into(),
            base_url: "b".into(),
            api_key: "k".into(),
            protocol: "openai".into(),
            model: "agnes-2.0-flash".into(),
            temperature: 0.7,
            max_tokens: Some(4096),
        };
        let msgs = vec![
            serde_json::json!({ "role": "user", "content": "hello" }),
            serde_json::json!({ "role": "assistant", "content": "hi" }),
        ];
        let b = request_body_messages(&d, "sys", &msgs);
        assert_eq!(b["model"], "agnes-2.0-flash");
        assert_eq!(b["stream"], true);
        // system 应在 messages[0]
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][0]["content"], "sys");
        assert_eq!(b["messages"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn body_messages_anthropic_splits_system() {
        let d = LlmDecision {
            provider_id: 1,
            provider_name: "x".into(),
            base_url: "b".into(),
            api_key: "k".into(),
            protocol: "anthropic".into(),
            model: "claude".into(),
            temperature: 0.5,
            max_tokens: Some(1000),
        };
        let msgs = vec![serde_json::json!({ "role": "user", "content": "hello" })];
        let b = request_body_messages(&d, "sys", &msgs);
        assert_eq!(b["system"], "sys");
        // messages 不含 system
        assert_eq!(b["messages"][0]["role"], "user");
    }

    #[test]
    fn trim_v1_strips_trailing() {
        assert_eq!(trim_v1("https://api.example.com/v1"), "https://api.example.com");
        assert_eq!(trim_v1("https://api.example.com/v1/"), "https://api.example.com");
        assert_eq!(trim_v1("https://api.example.com"), "https://api.example.com");
    }
}
