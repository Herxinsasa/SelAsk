//! @brief Anthropic native Messages API request builder and SSE event parser.

use serde_json::{json, Map, Value};

use crate::config::model::ThinkingDepth;
use crate::error::{AppError, ErrorCode};
use crate::llm::sse::SseEvent;
use crate::llm::types::{
    merge_extra_params, non_empty_api_key, LlmStreamEvent, LlmStreamRequest, ParsedSseFrame,
    PreparedHttpRequest, ResolvedLlmProfile,
};

/// @brief Required `anthropic-version` HTTP header value for the Messages API.
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
/// @brief Fallback `max_tokens` applied when an Anthropic profile leaves it unspecified.
pub const ANTHROPIC_DEFAULT_MAX_TOKENS: u32 = 4096;
/// @brief Relative endpoint path appended to a normalized Anthropic base URL.
pub const ANTHROPIC_MESSAGES_PATH: &str = "/v1/messages";
/// @brief Relative endpoint path appended to a normalized Anthropic base URL for listing models.
pub const ANTHROPIC_MODELS_PATH: &str = "/v1/models";

const THINKING_BUDGET_LOW: u32 = 1024;
const THINKING_BUDGET_MEDIUM: u32 = 4096;
const THINKING_BUDGET_HIGH: u32 = 10240;
const THINKING_MAX_TOKENS_HEADROOM: u32 = 1024;

const VERSION_SUFFIX: &str = "/v1";

/// @brief Strip trailing slashes and repeated trailing `/v1` segments from an Anthropic base URL.
pub fn normalize_anthropic_base_url(base_url: &str) -> String {
    let mut current = base_url.trim();
    loop {
        let without_slash = current.trim_end_matches('/');
        if let Some(without_version) = without_slash.strip_suffix(VERSION_SUFFIX) {
            current = without_version;
            continue;
        }
        return without_slash.to_string();
    }
}

/// @brief Build a prepared HTTP request for the Anthropic `/v1/messages` endpoint.
pub fn build_anthropic_request(
    req: &LlmStreamRequest,
    stream: bool,
) -> Result<PreparedHttpRequest, AppError> {
    let base = normalize_anthropic_base_url(&req.profile.base_url);
    if base.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "API Base URL 不能为空",
        ));
    }

    let mut headers = vec![
        (
            "anthropic-version".to_string(),
            ANTHROPIC_VERSION.to_string(),
        ),
        ("content-type".to_string(), "application/json".to_string()),
    ];
    if let Some(key) = non_empty_api_key(&req.profile) {
        headers.push(("x-api-key".to_string(), key.to_string()));
    }

    let messages: Vec<Value> = req
        .messages
        .iter()
        .map(|msg| json!({ "role": msg.role, "content": msg.content }))
        .collect();
    let thinking_budget = anthropic_thinking_budget(req.profile.thinking_depth);
    let mut max_tokens = req
        .profile
        .max_tokens
        .unwrap_or(ANTHROPIC_DEFAULT_MAX_TOKENS);
    if let Some(budget) = thinking_budget {
        max_tokens = max_tokens.max(budget + THINKING_MAX_TOKENS_HEADROOM);
    }

    let mut body = Map::new();
    body.insert("model".to_string(), Value::String(req.profile.model.clone()));
    body.insert("messages".to_string(), Value::Array(messages));
    body.insert("max_tokens".to_string(), json!(max_tokens));
    body.insert("stream".to_string(), Value::Bool(stream));
    if let Some(budget) = thinking_budget {
        body.insert(
            "thinking".to_string(),
            json!({ "type": "enabled", "budget_tokens": budget }),
        );
    }
    if let Some(prompt) = req
        .system_prompt
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        body.insert("system".to_string(), Value::String(prompt.to_string()));
    }
    if thinking_budget.is_none() {
        if let Some(temperature) = req.profile.temperature {
            body.insert("temperature".to_string(), json!(temperature));
        }
    }
    if let Some(top_p) = req.profile.top_p {
        body.insert("top_p".to_string(), json!(top_p));
    }
    merge_extra_params(&mut body, req.profile.extra_params_json.as_deref())?;

    Ok(PreparedHttpRequest {
        url: format!("{base}{ANTHROPIC_MESSAGES_PATH}"),
        headers,
        body: Value::Object(body),
    })
}

/// @brief Build a prepared HTTP GET request for listing Anthropic models (`/v1/models`).
pub fn build_anthropic_models_request(
    profile: &ResolvedLlmProfile,
) -> Result<PreparedHttpRequest, AppError> {
    let base = normalize_anthropic_base_url(&profile.base_url);
    if base.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "API Base URL 不能为空",
        ));
    }
    let mut headers = vec![
        (
            "anthropic-version".to_string(),
            ANTHROPIC_VERSION.to_string(),
        ),
        ("accept".to_string(), "application/json".to_string()),
    ];
    if let Some(key) = non_empty_api_key(profile) {
        headers.push(("x-api-key".to_string(), key.to_string()));
    }
    Ok(PreparedHttpRequest {
        url: format!("{base}{ANTHROPIC_MODELS_PATH}"),
        headers,
        body: Value::Null,
    })
}

fn anthropic_thinking_budget(depth: ThinkingDepth) -> Option<u32> {
    match depth {
        ThinkingDepth::Low => Some(THINKING_BUDGET_LOW),
        ThinkingDepth::Medium => Some(THINKING_BUDGET_MEDIUM),
        ThinkingDepth::High => Some(THINKING_BUDGET_HIGH),
        ThinkingDepth::Off | ThinkingDepth::Auto => None,
    }
}

/// @brief Parse a single decoded SSE frame from an Anthropic Messages stream.
pub fn parse_anthropic_sse_event(ev: &SseEvent) -> Option<LlmStreamEvent> {
    parse_anthropic_sse_frame(ev).into_stream_event()
}

pub(crate) fn parse_anthropic_sse_frame(ev: &SseEvent) -> ParsedSseFrame {
    if ev.event.as_deref() == Some("message_stop") {
        return ParsedSseFrame {
            done: true,
            ..ParsedSseFrame::default()
        };
    }
    let data = ev.data.trim();
    if data.is_empty() {
        return ParsedSseFrame::default();
    }

    let payload: Value = match serde_json::from_str(data) {
        Ok(value) => value,
        Err(err) => {
            crate::log_warn!("llm", "ignored malformed anthropic sse payload: {err}");
            return ParsedSseFrame::default();
        }
    };

    let Some(event_type) = ev
        .event
        .as_deref()
        .or_else(|| payload.get("type").and_then(Value::as_str))
    else {
        return ParsedSseFrame::default();
    };

    match event_type {
        "content_block_delta" => ParsedSseFrame {
            delta: parse_text_delta(&payload),
            ..ParsedSseFrame::default()
        },
        "message_delta" => ParsedSseFrame {
            finish_reason: parse_stop_reason(&payload),
            ..ParsedSseFrame::default()
        },
        "message_stop" => ParsedSseFrame {
            done: true,
            ..ParsedSseFrame::default()
        },
        "error" => ParsedSseFrame {
            error: Some(parse_error_payload(&payload)),
            ..ParsedSseFrame::default()
        },
        _ => ParsedSseFrame::default(),
    }
}

fn parse_text_delta(payload: &Value) -> Option<String> {
    let delta = payload.get("delta")?;
    if delta.get("type").and_then(Value::as_str) != Some("text_delta") {
        return None;
    }
    delta
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn parse_stop_reason(payload: &Value) -> Option<String> {
    payload
        .get("delta")
        .and_then(|delta| delta.get("stop_reason"))
        .and_then(Value::as_str)
        .filter(|reason| !reason.is_empty())
        .map(str::to_string)
}

fn parse_error_payload(payload: &Value) -> AppError {
    let error_obj = payload.get("error");
    let kind = error_obj.and_then(|e| e.get("type")).and_then(Value::as_str);
    let msg = error_obj
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("anthropic stream error");
    let detail = match kind {
        Some(code) => format!("{code}: {msg}"),
        None => msg.to_string(),
    };
    AppError::with_detail(ErrorCode::LlmUpstream, "模型服务返回异常响应", detail)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        build_anthropic_models_request, build_anthropic_request, normalize_anthropic_base_url,
        parse_anthropic_sse_event, ANTHROPIC_DEFAULT_MAX_TOKENS, ANTHROPIC_VERSION,
    };
    use crate::config::model::{LlmProtocol, ThinkingDepth};
    use crate::error::ErrorCode;
    use crate::llm::sse::SseEvent;
    use crate::llm::types::{
        ChatMessage, ChatRole, LlmStreamEvent, LlmStreamRequest, ResolvedLlmProfile,
    };

    #[test]
    fn tc_022_normalizes_url_applies_default_max_tokens_and_protects_stream() {
        assert_eq!(
            normalize_anthropic_base_url("https://proxy.example/v1/"),
            "https://proxy.example"
        );
        assert_eq!(
            normalize_anthropic_base_url("https://proxy.example/v1/v1//"),
            "https://proxy.example"
        );
        assert_eq!(
            normalize_anthropic_base_url("https://proxy.example/v1beta/"),
            "https://proxy.example/v1beta"
        );

        let req = LlmStreamRequest {
            request_id: "req-anth-1".to_string(),
            profile: ResolvedLlmProfile {
                protocol: LlmProtocol::Anthropic,
                base_url: "https://proxy.example/v1/".to_string(),
                model: "claude-3-5-sonnet-latest".to_string(),
                api_key: Some("sk-ant-test".to_string()),
                temperature: Some(0.3),
                max_tokens: None,
                top_p: Some(0.95),
                timeout_sec: 60,
                extra_params_json: Some(r#"{"stream":false,"messages":[],"top_k":16}"#.to_string()),
                thinking_depth: ThinkingDepth::Off,
            },
            system_prompt: Some("Be concise".to_string()),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "Explain Rust".to_string(),
            }],
        };

        let prepared = build_anthropic_request(&req, true).expect("build anthropic request");
        assert_eq!(prepared.url, "https://proxy.example/v1/messages");
        assert!(prepared
            .headers
            .iter()
            .any(|(k, v)| k == "x-api-key" && v == "sk-ant-test"));
        assert!(prepared
            .headers
            .iter()
            .any(|(k, v)| k == "anthropic-version" && v == ANTHROPIC_VERSION));
        assert!(prepared
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v == "application/json"));
        assert_eq!(
            prepared.body["max_tokens"],
            json!(ANTHROPIC_DEFAULT_MAX_TOKENS)
        );
        assert_eq!(prepared.body["temperature"], json!(0.3));
        assert_eq!(prepared.body["top_p"], json!(0.95));
        assert_eq!(prepared.body["top_k"], json!(16));
        assert_eq!(prepared.body["stream"], json!(true));
        assert!(prepared.body.get("thinking").is_none());

        let mut thinking_req = req;
        thinking_req.profile.thinking_depth = ThinkingDepth::Medium;
        thinking_req.profile.max_tokens = Some(1024);
        let prepared_thinking =
            build_anthropic_request(&thinking_req, true).expect("build thinking request");
        assert_eq!(
            prepared_thinking.body["thinking"],
            json!({"type": "enabled", "budget_tokens": 4096})
        );
        assert_eq!(prepared_thinking.body["max_tokens"], json!(5120));
        assert!(prepared_thinking.body.get("temperature").is_none());

        let models_req =
            build_anthropic_models_request(&thinking_req.profile).expect("build models req");
        assert_eq!(models_req.url, "https://proxy.example/v1/models");
        assert_eq!(prepared.body["system"], json!("Be concise"));
        assert_eq!(
            prepared.body["messages"],
            json!([{"role": "user", "content": "Explain Rust"}])
        );
    }

    #[test]
    fn parses_anthropic_text_delta_stop_and_error_events() {
        let delta = SseEvent {
            event: Some("content_block_delta".to_string()),
            data: r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}"#
                .to_string(),
        };
        assert_eq!(
            parse_anthropic_sse_event(&delta),
            Some(LlmStreamEvent::Chunk {
                delta: "hi".to_string()
            })
        );

        let non_text = SseEvent {
            event: Some("content_block_delta".to_string()),
            data: r#"{"delta":{"type":"input_json_delta","partial_json":"{}"}}"#.to_string(),
        };
        assert_eq!(parse_anthropic_sse_event(&non_text), None);

        let stop = SseEvent {
            event: Some("message_stop".to_string()),
            data: r#"{"type":"message_stop"}"#.to_string(),
        };
        assert_eq!(
            parse_anthropic_sse_event(&stop),
            Some(LlmStreamEvent::Done {
                finish_reason: None
            })
        );

        let err_ev = SseEvent {
            event: Some("error".to_string()),
            data: r#"{"error":{"type":"overloaded_error","message":"Overloaded"}}"#.to_string(),
        };
        match parse_anthropic_sse_event(&err_ev) {
            Some(LlmStreamEvent::Error(err)) => assert_eq!(err.code, ErrorCode::LlmUpstream),
            other => panic!("expected upstream error, got {other:?}"),
        }

        let msg_delta = SseEvent {
            event: Some("message_delta".to_string()),
            data: r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#.to_string(),
        };
        let frame = super::parse_anthropic_sse_frame(&msg_delta);
        assert_eq!(frame.finish_reason.as_deref(), Some("max_tokens"));
        assert!(!frame.done);
        assert!(frame.delta.is_none());
    }
}
