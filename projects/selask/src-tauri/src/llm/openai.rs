//! @brief OpenAI-compatible Chat Completions request builder and SSE event parser.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::config::model::ThinkingDepth;
use crate::error::{AppError, ErrorCode};
use crate::llm::sse::SseEvent;
use crate::llm::types::{
    merge_extra_params, non_empty_api_key, LlmStreamEvent, LlmStreamRequest, ParsedSseFrame,
    PreparedHttpRequest, ResolvedLlmProfile,
};

/// @brief Relative endpoint path appended to an OpenAI-compatible base URL.
pub const OPENAI_CHAT_COMPLETIONS_PATH: &str = "/chat/completions";
/// @brief Relative endpoint path appended to an OpenAI-compatible base URL to list models.
pub const OPENAI_MODELS_PATH: &str = "/models";
/// @brief Terminal SSE data marker indicating the end of an OpenAI-compatible stream.
pub const OPENAI_DONE_SENTINEL: &str = "[DONE]";

/// @brief Build a prepared HTTP request for an OpenAI-compatible `/chat/completions` endpoint.
pub fn build_openai_request(
    req: &LlmStreamRequest,
    stream: bool,
) -> Result<PreparedHttpRequest, AppError> {
    let base = req.profile.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "API Base URL 不能为空",
        ));
    }

    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(key) = non_empty_api_key(&req.profile) {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }

    let mut messages = Vec::with_capacity(req.messages.len() + 1);
    if let Some(prompt) = req
        .system_prompt
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        messages.push(json!({ "role": "system", "content": prompt }));
    }
    for msg in &req.messages {
        messages.push(json!({ "role": msg.role, "content": msg.content }));
    }

    let mut body = Map::new();
    body.insert("model".to_string(), Value::String(req.profile.model.clone()));
    body.insert("messages".to_string(), Value::Array(messages));
    body.insert("stream".to_string(), Value::Bool(stream));
    insert_optional_number(&mut body, "temperature", req.profile.temperature);
    if let Some(max_tokens) = req.profile.max_tokens {
        body.insert("max_tokens".to_string(), json!(max_tokens));
    }
    insert_optional_number(&mut body, "top_p", req.profile.top_p);
    if let Some(effort) = reasoning_effort(req.profile.thinking_depth) {
        body.insert("reasoning_effort".to_string(), json!(effort));
    }
    merge_extra_params(&mut body, req.profile.extra_params_json.as_deref())?;

    Ok(PreparedHttpRequest {
        url: format!("{base}{OPENAI_CHAT_COMPLETIONS_PATH}"),
        headers,
        body: Value::Object(body),
    })
}

/// @brief Build a prepared HTTP GET request for listing OpenAI-compatible models (`{base}/models`).
pub fn build_openai_models_request(
    profile: &ResolvedLlmProfile,
) -> Result<PreparedHttpRequest, AppError> {
    let base = profile.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "API Base URL 不能为空",
        ));
    }
    let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
    if let Some(key) = non_empty_api_key(profile) {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    Ok(PreparedHttpRequest {
        url: format!("{base}{OPENAI_MODELS_PATH}"),
        headers,
        body: Value::Null,
    })
}

/// @brief Extract, deduplicate, and sort model identifiers from OpenAI/Anthropic `/models` JSON.
pub fn parse_models_response(body: &Value) -> Vec<String> {
    let items = body
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| body.get("models").and_then(Value::as_array))
        .or_else(|| body.as_array());
    let Some(list) = items else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    for entry in list {
        let raw = entry
            .as_str()
            .or_else(|| entry.get("id").and_then(Value::as_str))
            .or_else(|| entry.get("name").and_then(Value::as_str));
        if let Some(id) = raw.map(str::trim).filter(|s| !s.is_empty()) {
            let cleaned = id.strip_prefix("models/").unwrap_or(id);
            seen.insert(cleaned.to_string());
        }
    }
    seen.into_iter().collect()
}

fn reasoning_effort(depth: ThinkingDepth) -> Option<&'static str> {
    match depth {
        ThinkingDepth::Low => Some("low"),
        ThinkingDepth::Medium => Some("medium"),
        ThinkingDepth::High => Some("high"),
        ThinkingDepth::Off | ThinkingDepth::Auto => None,
    }
}

/// @brief Parse a single decoded SSE frame from an OpenAI-compatible stream.
pub fn parse_openai_sse_event(ev: &SseEvent) -> Option<LlmStreamEvent> {
    parse_openai_sse_frame(ev).into_stream_event()
}

pub(crate) fn parse_openai_sse_frame(ev: &SseEvent) -> ParsedSseFrame {
    let data = ev.data.trim();
    if data.is_empty() {
        return ParsedSseFrame::default();
    }
    if data == OPENAI_DONE_SENTINEL {
        return ParsedSseFrame {
            done: true,
            ..ParsedSseFrame::default()
        };
    }

    let payload: Value = match serde_json::from_str(data) {
        Ok(value) => value,
        Err(err) => {
            crate::log_warn!("llm", "ignored malformed openai sse payload: {err}");
            return ParsedSseFrame::default();
        }
    };

    if let Some(error_obj) = payload.get("error").filter(|v| !v.is_null()) {
        let detail = error_obj
            .as_str()
            .or_else(|| error_obj.get("message").and_then(Value::as_str))
            .filter(|msg| !msg.is_empty())
            .unwrap_or("upstream stream error");
        return ParsedSseFrame {
            error: Some(AppError::with_detail(
                ErrorCode::LlmUpstream,
                "模型服务返回异常响应",
                detail,
            )),
            ..ParsedSseFrame::default()
        };
    }

    let choice = payload.get("choices").and_then(|choices| choices.get(0));
    let delta = choice
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str)
        .filter(|reason| !reason.is_empty())
        .map(str::to_string);

    ParsedSseFrame {
        delta,
        finish_reason,
        ..ParsedSseFrame::default()
    }
}

fn insert_optional_number(body: &mut Map<String, Value>, key: &str, value: Option<f64>) {
    if let Some(number) = value {
        body.insert(key.to_string(), json!(number));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        build_openai_models_request, build_openai_request, parse_models_response,
        parse_openai_sse_event,
    };
    use crate::config::model::{LlmProtocol, ThinkingDepth};
    use crate::error::ErrorCode;
    use crate::llm::sse::SseEvent;
    use crate::llm::types::{
        ChatMessage, ChatRole, LlmStreamEvent, LlmStreamRequest, ResolvedLlmProfile,
    };

    fn sample_request(api_key: Option<&str>, extra: Option<&str>) -> LlmStreamRequest {
        LlmStreamRequest {
            request_id: "req-openai-1".to_string(),
            profile: ResolvedLlmProfile {
                protocol: LlmProtocol::OpenaiCompat,
                base_url: "http://127.0.0.1:11434/v1/".to_string(),
                model: "qwen2.5".to_string(),
                api_key: api_key.map(str::to_string),
                temperature: Some(0.2),
                max_tokens: Some(256),
                top_p: Some(0.9),
                timeout_sec: 60,
                extra_params_json: extra.map(str::to_string),
                thinking_depth: ThinkingDepth::Off,
            },
            system_prompt: Some("你是助手".to_string()),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "你好".to_string(),
            }],
        }
    }

    #[test]
    fn tc_021_builds_openai_request_without_key_and_protects_reserved_fields() {
        let req_no_key =
            sample_request(None, Some(r#"{"stream":false,"messages":[],"seed":42}"#));
        let prepared = build_openai_request(&req_no_key, true).expect("build openai request");
        assert_eq!(prepared.url, "http://127.0.0.1:11434/v1/chat/completions");
        assert!(!prepared
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("authorization")));
        assert_eq!(prepared.body["model"], json!("qwen2.5"));
        assert_eq!(prepared.body["stream"], json!(true));
        assert_eq!(prepared.body["seed"], json!(42));
        assert_eq!(prepared.body["temperature"], json!(0.2));
        assert_eq!(prepared.body["max_tokens"], json!(256));
        assert_eq!(prepared.body["top_p"], json!(0.9));
        assert_eq!(
            prepared.body["messages"],
            json!([
                {"role": "system", "content": "你是助手"},
                {"role": "user", "content": "你好"}
            ])
        );

        let req_empty_key = sample_request(Some(""), None);
        let prepared_empty = build_openai_request(&req_empty_key, true).expect("build empty key");
        assert!(!prepared_empty
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("authorization")));

        let req_with_key = sample_request(Some("sk-test"), None);
        let prepared_key = build_openai_request(&req_with_key, false).expect("build with key");
        assert_eq!(prepared_key.body["stream"], json!(false));
        assert!(prepared_key.headers.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("authorization") && v == "Bearer sk-test"
        }));

        let mut reasoning_req = sample_request(Some("sk-test"), None);
        reasoning_req.profile.thinking_depth = ThinkingDepth::High;
        let prepared_reasoning =
            build_openai_request(&reasoning_req, true).expect("build reasoning request");
        assert_eq!(prepared_reasoning.body["reasoning_effort"], json!("high"));

        let models_req =
            build_openai_models_request(&reasoning_req.profile).expect("build models req");
        assert_eq!(models_req.url, "http://127.0.0.1:11434/v1/models");
        let parsed = parse_models_response(&json!({
            "data": [
                {"id": "gpt-4o"},
                {"id": "deepseek-chat"},
                {"id": "gpt-4o"}
            ]
        }));
        assert_eq!(parsed, vec!["deepseek-chat", "gpt-4o"]);
    }

    #[test]
    fn parses_openai_sse_chunks_empty_deltas_errors_and_done() {
        let chunk = SseEvent {
            event: None,
            data: r#"{"choices":[{"delta":{"content":"你好"}}]}"#.to_string(),
        };
        assert_eq!(
            parse_openai_sse_event(&chunk),
            Some(LlmStreamEvent::Chunk {
                delta: "你好".to_string()
            })
        );

        let space_chunk = SseEvent {
            event: None,
            data: r#"{"choices":[{"delta":{"content":" "}}]}"#.to_string(),
        };
        assert_eq!(
            parse_openai_sse_event(&space_chunk),
            Some(LlmStreamEvent::Chunk {
                delta: " ".to_string()
            })
        );

        let empty = SseEvent {
            event: None,
            data: r#"{"choices":[{"delta":{"content":""},"finish_reason":"stop"}]}"#.to_string(),
        };
        assert_eq!(parse_openai_sse_event(&empty), None);

        let err_event = SseEvent {
            event: None,
            data: r#"{"error":{"message":"model overloaded"}}"#.to_string(),
        };
        match parse_openai_sse_event(&err_event) {
            Some(LlmStreamEvent::Error(err)) => assert_eq!(err.code, ErrorCode::LlmUpstream),
            other => panic!("expected upstream error, got {other:?}"),
        }

        let done = SseEvent {
            event: None,
            data: "[DONE]".to_string(),
        };
        assert_eq!(
            parse_openai_sse_event(&done),
            Some(LlmStreamEvent::Done {
                finish_reason: None
            })
        );
    }

    #[test]
    fn openai_ignores_null_error_and_parses_string_error() {
        let null_err = SseEvent {
            event: None,
            data: r#"{"error":null,"choices":[{"delta":{"content":"hello"},"finish_reason":"stop"}]}"#
                .to_string(),
        };
        let frame = super::parse_openai_sse_frame(&null_err);
        assert_eq!(frame.delta.as_deref(), Some("hello"));
        assert_eq!(frame.finish_reason.as_deref(), Some("stop"));
        assert!(frame.error.is_none());
        assert_eq!(
            parse_openai_sse_event(&null_err),
            Some(LlmStreamEvent::Chunk {
                delta: "hello".to_string()
            })
        );

        let str_err = SseEvent {
            event: None,
            data: r#"{"error":"upstream quota exhausted"}"#.to_string(),
        };
        match parse_openai_sse_event(&str_err) {
            Some(LlmStreamEvent::Error(err)) => {
                assert_eq!(err.code, ErrorCode::LlmUpstream);
                assert_eq!(err.detail.as_deref(), Some("upstream quota exhausted"));
            }
            other => panic!("expected upstream error, got {other:?}"),
        }
    }
}
