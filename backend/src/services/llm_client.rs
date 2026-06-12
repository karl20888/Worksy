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
        // 供应商错误体可能含账号/配额等内部信息：全文只进日志，对外给通用文案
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
                        return Ok(()); // 接收端已关闭
                    }
                }
            }
        }
    }
    Ok(())
}

/// 探活：发一个最小非流式请求，2xx 即通；否则返回状态+截断的错误体。
pub async fn probe(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    protocol: &str,
    model: &str,
) -> Result<(), String> {
    let url = request_url(protocol, base_url);
    let body = serde_json::json!({
        "model": model,
        "messages": [{ "role": "user", "content": "ping" }],
        "max_tokens": 1,
        "stream": false,
    });
    let req = http.post(&url).json(&body);
    let req = match protocol {
        PROTOCOL_ANTHROPIC => req
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01"),
        _ => req.header("authorization", format!("Bearer {api_key}")),
    };
    let resp = req.send().await.map_err(|e| format!("连接失败: {e}"))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        Err(format!("{st}: {}", t.chars().take(200).collect::<String>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
