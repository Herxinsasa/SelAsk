//! @brief Shared LLM gateway request/response types, validation, redaction, and error mapping.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::config::model::{LlmProtocol, ThinkingDepth};
use crate::error::{AppError, ErrorCode};

/// @brief HTTP status code indicating missing or rejected authentication credentials.
pub const HTTP_UNAUTHORIZED: u16 = 401;
/// @brief HTTP status code indicating authenticated but forbidden upstream access.
pub const HTTP_FORBIDDEN: u16 = 403;
/// @brief HTTP status code indicating upstream rate limiting.
pub const HTTP_TOO_MANY_REQUESTS: u16 = 429;
/// @brief JSON body keys that user-supplied `extra_params_json` must never overwrite.
pub const PROTECTED_EXTRA_PARAM_KEYS: &[&str] = &["stream", "messages"];
/// @brief Placeholder printed in `Debug` output and sanitized details instead of secret values.
pub const REDACTED_SECRET_PLACEHOLDER: &str = "[REDACTED]";
/// @brief Maximum character count preserved from upstream error response snippets.
pub const MAX_ERROR_DETAIL_CHARS: usize = 240;

const SENSITIVE_HEADER_NAMES: &[&str] = &["authorization", "x-api-key", "api-key"];

/// @brief Role of a single turn in an LLM chat conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Assistant,
}

/// @brief Single chat message serialized across the Tauri IPC boundary and provider payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

/// @brief Runtime-resolved LLM profile holding an optional plaintext API key (never serialized).
#[derive(Clone, PartialEq)]
pub struct ResolvedLlmProfile {
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f64>,
    pub timeout_sec: u32,
    pub extra_params_json: Option<String>,
    pub thinking_depth: ThinkingDepth,
}

impl fmt::Debug for ResolvedLlmProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let masked_key = non_empty_api_key(self).map(|_| REDACTED_SECRET_PLACEHOLDER);
        f.debug_struct("ResolvedLlmProfile")
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &masked_key)
            .field("temperature", &self.temperature)
            .field("max_tokens", &self.max_tokens)
            .field("top_p", &self.top_p)
            .field("timeout_sec", &self.timeout_sec)
            .field("extra_params_json", &self.extra_params_json.is_some())
            .field("thinking_depth", &self.thinking_depth)
            .finish()
    }
}

/// @brief Input parameters for starting a streaming or single-shot LLM request.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmStreamRequest {
    pub request_id: String,
    pub profile: ResolvedLlmProfile,
    pub system_prompt: Option<String>,
    pub messages: Vec<ChatMessage>,
}

/// @brief Normalized events emitted while consuming an upstream LLM SSE stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmStreamEvent {
    Chunk { delta: String },
    Done { finish_reason: Option<String> },
    Error(AppError),
}

/// @brief Internal result of parsing a single provider SSE frame before stream-level aggregation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ParsedSseFrame {
    pub delta: Option<String>,
    pub finish_reason: Option<String>,
    pub done: bool,
    pub error: Option<AppError>,
}

impl ParsedSseFrame {
    /// @brief Convert a single parsed frame into its direct public `LlmStreamEvent`, if any.
    pub(crate) fn into_stream_event(self) -> Option<LlmStreamEvent> {
        if let Some(err) = self.error {
            return Some(LlmStreamEvent::Error(err));
        }
        if let Some(delta) = self.delta {
            return Some(LlmStreamEvent::Chunk { delta });
        }
        if self.done {
            return Some(LlmStreamEvent::Done {
                finish_reason: self.finish_reason,
            });
        }
        None
    }
}

/// @brief Prepared upstream HTTP request with secret headers redacted in `Debug` output.
#[derive(Clone, PartialEq)]
pub struct PreparedHttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl fmt::Debug for PreparedHttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, value)| {
                let lower = name.to_ascii_lowercase();
                if SENSITIVE_HEADER_NAMES.contains(&lower.as_str()) {
                    (name.as_str(), REDACTED_SECRET_PLACEHOLDER)
                } else {
                    (name.as_str(), value.as_str())
                }
            })
            .collect();
        f.debug_struct("PreparedHttpRequest")
            .field("url", &self.url)
            .field("headers", &redacted_headers)
            .field("body", &self.body)
            .finish()
    }
}

/// @brief Strictly exclusive choice between a saved profile identifier and an unsaved draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Either<A, B> {
    Left(A),
    Right(B),
}

/// @brief Map a non-success upstream HTTP status code into a unified `AppError`.
pub fn map_http_status_error(status: u16, body_snippet: &str) -> AppError {
    let (code, message) = match status {
        HTTP_UNAUTHORIZED | HTTP_FORBIDDEN => {
            (ErrorCode::LlmUnauthorized, "API 密钥无效或无访问权限")
        }
        HTTP_TOO_MANY_REQUESTS => (ErrorCode::LlmRateLimited, "请求过于频繁，请稍后重试"),
        _ => (ErrorCode::LlmUpstream, "模型服务返回异常响应"),
    };
    let trimmed = body_snippet.trim();
    let detail = if trimmed.is_empty() {
        format!("http {status}")
    } else {
        format!(
            "http {status}: {}",
            truncate_chars(trimmed, MAX_ERROR_DETAIL_CHARS)
        )
    };
    AppError::with_detail(code, message, detail)
}

/// @brief Map a `reqwest` transport error into a unified `AppError`.
pub fn map_reqwest_error(err: &reqwest::Error) -> AppError {
    let (code, message, kind) = if err.is_timeout() {
        (
            ErrorCode::LlmTimeout,
            "请求模型服务超时",
            "http request timed out",
        )
    } else if err.is_connect() {
        (
            ErrorCode::LlmNetwork,
            "无法连接到模型服务",
            "http connection failed",
        )
    } else {
        (
            ErrorCode::LlmUpstream,
            "模型服务通信失败",
            "http upstream transport error",
        )
    };
    let reason = strip_url_query_from_text(&err.to_string(), err.url().map(|u| u.as_str()));
    let detail = format!("{kind}: {}", truncate_chars(&reason, MAX_ERROR_DETAIL_CHARS));
    AppError::with_detail(code, message, detail)
}

/// @brief Merge optional JSON object extra parameters into `target`, skipping protected keys.
pub fn merge_extra_params(
    target: &mut Map<String, Value>,
    extra_json: Option<&str>,
) -> Result<(), AppError> {
    let Some(raw) = extra_json.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    let parsed: Value = serde_json::from_str(raw).map_err(|err| {
        AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "额外参数必须是合法的 JSON 对象",
            format!("invalid extra_params_json: {err}"),
        )
    })?;
    let Value::Object(entries) = parsed else {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "额外参数必须是 JSON 对象",
        ));
    };
    for (key, value) in entries {
        if PROTECTED_EXTRA_PARAM_KEYS.contains(&key.as_str()) {
            continue;
        }
        target.insert(key, value);
    }
    Ok(())
}

/// @brief Validate that a stream request supplies a non-blank `request_id` and at least one message.
pub fn validate_stream_args(request_id: &str, messages: &[ChatMessage]) -> Result<(), AppError> {
    if request_id.trim().is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "请求 ID 不能为空"));
    }
    if messages.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "对话消息列表不能为空",
        ));
    }
    Ok(())
}

/// @brief Validate that `test_connection` specifies exactly one of `profile_id` or `draft`.
pub fn validate_test_connection_selector<A, B>(
    profile_id: Option<A>,
    draft: Option<B>,
) -> Result<Either<A, B>, AppError> {
    match (profile_id, draft) {
        (Some(id), None) => Ok(Either::Left(id)),
        (None, Some(input)) => Ok(Either::Right(input)),
        (None, None) | (Some(_), Some(_)) => Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "测试连接必须且只能提供已保存配置或草稿之一",
        )),
    }
}

/// @brief Return the profile's API key slice only when it is present and non-empty.
pub(crate) fn non_empty_api_key(profile: &ResolvedLlmProfile) -> Option<&str> {
    profile.api_key.as_deref().filter(|key| !key.is_empty())
}

/// @brief Scrub any occurrence of `secret` from `text` before embedding it into diagnostics.
pub(crate) fn redact_secret(text: &str, secret: Option<&str>) -> String {
    match secret.filter(|key| !key.is_empty()) {
        Some(key) => text.replace(key, REDACTED_SECRET_PLACEHOLDER),
        None => text.to_string(),
    }
}

/// @brief Truncate a UTF-8 string to at most `max_chars` Unicode scalar values.
pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

fn strip_url_query_from_text(text: &str, full_url: Option<&str>) -> String {
    let Some(url) = full_url else {
        return text.to_string();
    };
    let Some((base, _query)) = url.split_once('?') else {
        return text.to_string();
    };
    text.replace(url, base)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use serde_json::{json, Map};

    use super::{
        map_http_status_error, map_reqwest_error, merge_extra_params, redact_secret,
        validate_stream_args, validate_test_connection_selector, ChatMessage, ChatRole, Either,
        PreparedHttpRequest, ResolvedLlmProfile,
    };
    use crate::config::model::{LlmProtocol, ThinkingDepth};
    use crate::error::ErrorCode;

    #[tokio::test]
    async fn tc_023_maps_http_status_and_transport_errors() {
        assert_eq!(
            map_http_status_error(401, "invalid key").code,
            ErrorCode::LlmUnauthorized
        );
        assert_eq!(
            map_http_status_error(403, "forbidden").code,
            ErrorCode::LlmUnauthorized
        );
        assert_eq!(
            map_http_status_error(429, "slow down").code,
            ErrorCode::LlmRateLimited
        );
        assert_eq!(
            map_http_status_error(500, "internal").code,
            ErrorCode::LlmUpstream
        );

        let timeout_listener = TcpListener::bind("127.0.0.1:0").expect("bind timeout listener");
        let timeout_addr = timeout_listener.local_addr().expect("local addr");
        let server = thread::spawn(move || {
            let _conn = timeout_listener.accept();
            thread::sleep(Duration::from_millis(250));
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(50))
            .build()
            .expect("build client");
        let timeout_err = client
            .get(format!("http://{timeout_addr}/slow?key=secret123"))
            .send()
            .await
            .expect_err("expected timeout");
        let mapped_timeout = map_reqwest_error(&timeout_err);
        assert_eq!(mapped_timeout.code, ErrorCode::LlmTimeout);
        assert!(!mapped_timeout
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("secret123"));
        let _ = server.join();

        let closed_listener = TcpListener::bind("127.0.0.1:0").expect("bind closed listener");
        let closed_addr = closed_listener.local_addr().expect("closed addr");
        drop(closed_listener);
        let connect_client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("build connect client");
        let connect_err = connect_client
            .get(format!("http://{closed_addr}/closed"))
            .send()
            .await
            .expect_err("expected connection refused");
        assert_eq!(map_reqwest_error(&connect_err).code, ErrorCode::LlmNetwork);
    }

    #[test]
    fn tc_024_validates_stream_args_and_test_connection_selector() {
        let msg = vec![ChatMessage {
            role: ChatRole::User,
            content: "hello".to_string(),
        }];
        assert_eq!(
            validate_stream_args("   ", &msg).unwrap_err().code,
            ErrorCode::ConfigInvalid
        );
        assert_eq!(
            validate_stream_args("req-1", &[]).unwrap_err().code,
            ErrorCode::ConfigInvalid
        );
        assert!(validate_stream_args("req-1", &msg).is_ok());

        assert_eq!(
            validate_test_connection_selector::<String, String>(None, None)
                .unwrap_err()
                .code,
            ErrorCode::ConfigInvalid
        );
        assert_eq!(
            validate_test_connection_selector(Some("id"), Some("draft"))
                .unwrap_err()
                .code,
            ErrorCode::ConfigInvalid
        );
        assert_eq!(
            validate_test_connection_selector::<&str, &str>(Some("id"), None),
            Ok(Either::Left("id"))
        );
        assert_eq!(
            validate_test_connection_selector::<&str, &str>(None, Some("draft")),
            Ok(Either::Right("draft"))
        );
    }

    #[test]
    fn merge_extra_params_protects_stream_and_messages_and_rejects_invalid_json() {
        let mut target = Map::new();
        target.insert("stream".to_string(), json!(true));
        target.insert(
            "messages".to_string(),
            json!([{"role": "user", "content": "hi"}]),
        );

        merge_extra_params(
            &mut target,
            Some(r#"{"stream":false,"messages":[],"seed":42,"stop":["END"]}"#),
        )
        .expect("merge valid object");
        assert_eq!(target["stream"], json!(true));
        assert_eq!(target["messages"].as_array().map(Vec::len), Some(1));
        assert_eq!(target["seed"], json!(42));
        assert_eq!(target["stop"], json!(["END"]));

        assert_eq!(
            merge_extra_params(&mut target, Some("{bad"))
                .unwrap_err()
                .code,
            ErrorCode::ConfigInvalid
        );
        assert_eq!(
            merge_extra_params(&mut target, Some("[1,2,3]"))
                .unwrap_err()
                .code,
            ErrorCode::ConfigInvalid
        );
        assert!(merge_extra_params(&mut target, None).is_ok());
        assert!(merge_extra_params(&mut target, Some("   ")).is_ok());
    }

    #[test]
    fn debug_formats_redact_secrets_and_auth_headers() {
        let secret = "sk-super-secret-value-9876";
        let profile = ResolvedLlmProfile {
            protocol: LlmProtocol::OpenaiCompat,
            base_url: "https://api.example.com/v1".to_string(),
            model: "gpt-4o-mini".to_string(),
            api_key: Some(secret.to_string()),
            temperature: Some(0.5),
            max_tokens: Some(128),
            top_p: None,
            timeout_sec: 30,
            extra_params_json: None,
            thinking_depth: ThinkingDepth::Off,
        };
        let profile_debug = format!("{profile:?}");
        assert!(!profile_debug.contains(secret));
        assert!(!profile_debug.contains("9876"));
        assert!(profile_debug.contains("[REDACTED]"));

        let prepared = PreparedHttpRequest {
            url: "https://api.example.com/v1/chat/completions".to_string(),
            headers: vec![
                ("Authorization".to_string(), format!("Bearer {secret}")),
                ("x-api-key".to_string(), secret.to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            body: json!({"model": "gpt-4o-mini"}),
        };
        let req_debug = format!("{prepared:?}");
        assert!(!req_debug.contains(secret));
        assert!(req_debug.contains("[REDACTED]"));
        assert!(req_debug.contains("application/json"));

        assert_eq!(
            redact_secret(&format!("failed with {secret}"), Some(secret)),
            "failed with [REDACTED]"
        );

        let serialized = serde_json::to_value(ChatMessage {
            role: ChatRole::Assistant,
            content: "ok".to_string(),
        })
        .expect("serialize message");
        assert_eq!(serialized, json!({"role": "assistant", "content": "ok"}));
    }
}
