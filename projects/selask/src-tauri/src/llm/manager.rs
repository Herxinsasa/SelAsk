//! @brief Active LLM stream cancellation manager and HTTP execution helpers.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::config::model::LlmProtocol;
use crate::config::DEFAULT_TIMEOUT_SEC;
use crate::error::{AppError, ErrorCode};
use crate::llm::anthropic::{
    build_anthropic_models_request, build_anthropic_request, parse_anthropic_sse_frame,
};
use crate::llm::openai::{
    build_openai_models_request, build_openai_request, parse_models_response, parse_openai_sse_frame,
};
use crate::llm::sse::{SseEvent, SseParser};
use crate::llm::types::{
    map_http_status_error, map_reqwest_error, non_empty_api_key, redact_secret,
    validate_stream_args, ChatMessage, ChatRole, LlmStreamEvent, LlmStreamRequest, ParsedSseFrame,
    PreparedHttpRequest, ResolvedLlmProfile,
};

const TEST_CONNECTION_REQUEST_ID: &str = "llm-test-connection";
const TEST_CONNECTION_PROMPT: &str = "hi";
const TEST_CONNECTION_MAX_TOKENS: u32 = 1;
const MAX_ERROR_BODY_BYTES: usize = 4096;
const FETCH_MODELS_MAX_TIMEOUT_SEC: u32 = 20;

/// @brief Synchronized holder for the single currently active streaming request and its token.
pub type ActiveStreamState = Mutex<Option<(String, CancellationToken)>>;

/// @brief Tracks the sole active LLM stream so new requests supersede and cancel older ones.
#[derive(Debug, Default)]
pub struct LlmManager {
    active: ActiveStreamState,
}

impl LlmManager {
    /// @brief Create a manager with no active stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// @brief Cancel any previously active stream and register `request_id` as the new active one.
    pub fn register_stream(&self, request_id: String) -> CancellationToken {
        let mut guard = self.lock_active();
        if let Some((_, previous)) = guard.take() {
            previous.cancel();
        }
        let token = CancellationToken::new();
        *guard = Some((request_id, token.clone()));
        token
    }

    /// @brief Cancel and clear the active stream only if its identifier matches `request_id`.
    pub fn cancel_stream(&self, request_id: &str) -> bool {
        let mut guard = self.lock_active();
        let matches = guard
            .as_ref()
            .is_some_and(|(active_id, _)| active_id == request_id);
        if matches {
            if let Some((_, token)) = guard.take() {
                token.cancel();
            }
            return true;
        }
        false
    }

    /// @brief Cancel and clear whichever stream is currently active, returning its identifier.
    pub fn cancel_active(&self) -> Option<String> {
        let mut guard = self.lock_active();
        guard.take().map(|(id, token)| {
            token.cancel();
            id
        })
    }

    /// @brief Clear the active stream only when it still matches `request_id`.
    pub fn finish_if_active(&self, request_id: &str) -> bool {
        let mut guard = self.lock_active();
        let matches = guard
            .as_ref()
            .is_some_and(|(active_id, _)| active_id == request_id);
        if matches {
            guard.take();
            return true;
        }
        false
    }

    /// @brief Return the identifier of the currently active stream, if any.
    pub fn active_request_id(&self) -> Option<String> {
        self.lock_active().as_ref().map(|(id, _)| id.clone())
    }

    fn lock_active(&self) -> MutexGuard<'_, Option<(String, CancellationToken)>> {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// @brief Build a shared `reqwest::Client` using `timeout_sec` only as the connect timeout fallback.
pub fn build_http_client(timeout_sec: u32) -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .connect_timeout(effective_timeout(timeout_sec))
        .use_native_tls()
        .build()
        .map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "初始化 HTTP 客户端失败",
                format!("build http client failed: {err}"),
            )
        })
}

/// @brief Execute a streaming LLM request, emitting normalized events until completion or cancel.
pub async fn execute_stream(
    client: &reqwest::Client,
    req: LlmStreamRequest,
    cancel: CancellationToken,
    mut on_event: impl FnMut(LlmStreamEvent),
) {
    if let Err(err) = validate_stream_args(&req.request_id, &req.messages) {
        on_event(LlmStreamEvent::Error(err));
        return;
    }
    if cancel.is_cancelled() {
        on_event(LlmStreamEvent::Error(cancelled_error()));
        return;
    }

    let protocol = req.profile.protocol;
    let timeout = effective_timeout(req.profile.timeout_sec);
    let secret = non_empty_api_key(&req.profile).map(str::to_string);
    let prepared = match build_protocol_request(&req, true) {
        Ok(prepared) => prepared,
        Err(err) => {
            on_event(LlmStreamEvent::Error(err));
            return;
        }
    };

    let response =
        match send_or_cancel(client, &prepared, &cancel, timeout, secret.as_deref()).await {
            Ok(resp) => resp,
            Err(err) => {
                on_event(LlmStreamEvent::Error(err));
                return;
            }
        };

    let status = response.status();
    if !status.is_success() {
        let Some(snippet) = read_error_body(response, &cancel, secret.as_deref()).await else {
            on_event(LlmStreamEvent::Error(cancelled_error()));
            return;
        };
        on_event(LlmStreamEvent::Error(map_http_status_error(
            status.as_u16(),
            &snippet,
        )));
        return;
    }

    consume_sse_response(
        response,
        protocol,
        &cancel,
        timeout,
        secret.as_deref(),
        &mut on_event,
    )
    .await;
}

/// @brief Send a lightweight non-streaming `max_tokens: 1` probe without touching `LlmManager`.
pub async fn test_connection(
    client: &reqwest::Client,
    mut profile: ResolvedLlmProfile,
) -> Result<u64, AppError> {
    let timeout = effective_timeout(profile.timeout_sec);
    profile.max_tokens = Some(TEST_CONNECTION_MAX_TOKENS);
    let secret = non_empty_api_key(&profile).map(str::to_string);
    let req = LlmStreamRequest {
        request_id: TEST_CONNECTION_REQUEST_ID.to_string(),
        profile,
        system_prompt: None,
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: TEST_CONNECTION_PROMPT.to_string(),
        }],
    };
    let prepared = build_protocol_request(&req, false)?;
    let started = Instant::now();
    let response =
        tokio::time::timeout(timeout, send_prepared(client, &prepared, secret.as_deref()))
            .await
            .unwrap_or_else(|_| Err(timeout_error("http request timed out")))?;
    let status = response.status();
    if !status.is_success() {
        let snippet = tokio::time::timeout(
            timeout,
            read_error_body_unbounded_cancel(response, secret.as_deref()),
        )
        .await
        .unwrap_or_default();
        return Err(map_http_status_error(status.as_u16(), &snippet));
    }
    Ok(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX))
}

/// @brief Fetch available model IDs from `{base}/models` without affecting active streams.
pub async fn fetch_models(
    client: &reqwest::Client,
    profile: ResolvedLlmProfile,
) -> Result<Vec<String>, AppError> {
    let timeout = effective_timeout(profile.timeout_sec.clamp(5, FETCH_MODELS_MAX_TIMEOUT_SEC));
    let secret = non_empty_api_key(&profile).map(str::to_string);
    let prepared = match profile.protocol {
        LlmProtocol::OpenaiCompat => build_openai_models_request(&profile)?,
        LlmProtocol::Anthropic => build_anthropic_models_request(&profile)?,
    };
    let response = tokio::time::timeout(
        timeout,
        send_get_prepared(client, &prepared, secret.as_deref()),
    )
    .await
    .unwrap_or_else(|_| Err(timeout_error("fetch models timed out")))?;

    let status = response.status();
    if !status.is_success() {
        let snippet = tokio::time::timeout(
            timeout,
            read_error_body_unbounded_cancel(response, secret.as_deref()),
        )
        .await
        .unwrap_or_default();
        return Err(map_http_status_error(status.as_u16(), &snippet));
    }

    let body: serde_json::Value = match tokio::time::timeout(timeout, response.json()).await {
        Ok(Ok(val)) => val,
        Ok(Err(err)) => {
            return Err(AppError::with_detail(
                ErrorCode::LlmUpstream,
                "解析模型列表失败",
                redact_secret(&format!("parse models json failed: {err}"), secret.as_deref()),
            ));
        }
        Err(_) => return Err(timeout_error("fetch models body timed out")),
    };
    let models = parse_models_response(&body);
    if models.is_empty() {
        return Err(AppError::new(
            ErrorCode::LlmUpstream,
            "接口未返回可用模型列表，可切换手输模型 ID",
        ));
    }
    Ok(models)
}

fn build_protocol_request(
    req: &LlmStreamRequest,
    stream: bool,
) -> Result<PreparedHttpRequest, AppError> {
    match req.profile.protocol {
        LlmProtocol::OpenaiCompat => build_openai_request(req, stream),
        LlmProtocol::Anthropic => build_anthropic_request(req, stream),
    }
}

fn parse_protocol_frame(protocol: LlmProtocol, ev: &SseEvent) -> ParsedSseFrame {
    match protocol {
        LlmProtocol::OpenaiCompat => parse_openai_sse_frame(ev),
        LlmProtocol::Anthropic => parse_anthropic_sse_frame(ev),
    }
}

fn effective_timeout(timeout_sec: u32) -> Duration {
    let secs = if timeout_sec == 0 {
        DEFAULT_TIMEOUT_SEC
    } else {
        timeout_sec
    };
    Duration::from_secs(u64::from(secs))
}

async fn send_or_cancel(
    client: &reqwest::Client,
    prepared: &PreparedHttpRequest,
    cancel: &CancellationToken,
    timeout: Duration,
    secret: Option<&str>,
) -> Result<reqwest::Response, AppError> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(cancelled_error()),
        result = tokio::time::timeout(timeout, send_prepared(client, prepared, secret)) => {
            result.unwrap_or_else(|_| Err(timeout_error("http response header timed out")))
        }
    }
}

async fn send_prepared(
    client: &reqwest::Client,
    prepared: &PreparedHttpRequest,
    secret: Option<&str>,
) -> Result<reqwest::Response, AppError> {
    let mut builder = client.post(&prepared.url);
    for (name, value) in &prepared.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    builder
        .json(&prepared.body)
        .send()
        .await
        .map_err(|err| redact_error(map_reqwest_error(&err), secret))
}

async fn send_get_prepared(
    client: &reqwest::Client,
    prepared: &PreparedHttpRequest,
    secret: Option<&str>,
) -> Result<reqwest::Response, AppError> {
    let mut builder = client.get(&prepared.url);
    for (name, value) in &prepared.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    builder
        .send()
        .await
        .map_err(|err| redact_error(map_reqwest_error(&err), secret))
}

async fn consume_sse_response(
    response: reqwest::Response,
    protocol: LlmProtocol,
    cancel: &CancellationToken,
    idle_timeout: Duration,
    secret: Option<&str>,
    on_event: &mut impl FnMut(LlmStreamEvent),
) {
    let mut stream = response.bytes_stream();
    let mut parser = SseParser::new();
    let mut last_finish_reason = None;

    while let Some(chunk) = next_stream_chunk(&mut stream, cancel, idle_timeout, secret).await {
        let bytes = match chunk {
            Ok(bytes) => bytes,
            Err(err) => {
                on_event(LlmStreamEvent::Error(err));
                return;
            }
        };
        let events = match parser.push(bytes.as_ref()) {
            Ok(events) => events,
            Err(err) => {
                on_event(LlmStreamEvent::Error(err));
                return;
            }
        };
        for sse_event in events {
            if dispatch_sse_event(
                protocol,
                &sse_event,
                secret,
                &mut last_finish_reason,
                on_event,
            ) {
                return;
            }
        }
    }

    match parser.finish() {
        Ok(Some(tail))
            if dispatch_sse_event(protocol, &tail, secret, &mut last_finish_reason, on_event) => {}
        Ok(_) => on_event(LlmStreamEvent::Done {
            finish_reason: last_finish_reason.take(),
        }),
        Err(err) => on_event(LlmStreamEvent::Error(err)),
    }
}

async fn next_stream_chunk<S, B>(
    stream: &mut S,
    cancel: &CancellationToken,
    idle_timeout: Duration,
    secret: Option<&str>,
) -> Option<Result<B, AppError>>
where
    S: futures_util::Stream<Item = reqwest::Result<B>> + Unpin,
    B: AsRef<[u8]>,
{
    tokio::select! {
        biased;
        () = cancel.cancelled() => Some(Err(cancelled_error())),
        timed = tokio::time::timeout(idle_timeout, stream.next()) => match timed {
            Ok(Some(Ok(bytes))) => Some(Ok(bytes)),
            Ok(Some(Err(err))) => Some(Err(redact_error(map_reqwest_error(&err), secret))),
            Ok(None) => None,
            Err(_) => Some(Err(timeout_error("sse stream idle timed out"))),
        },
    }
}

fn dispatch_sse_event(
    protocol: LlmProtocol,
    sse_event: &SseEvent,
    secret: Option<&str>,
    last_finish_reason: &mut Option<String>,
    on_event: &mut impl FnMut(LlmStreamEvent),
) -> bool {
    let frame = parse_protocol_frame(protocol, sse_event);
    if let Some(err) = frame.error {
        on_event(LlmStreamEvent::Error(redact_error(err, secret)));
        return true;
    }
    if let Some(delta) = frame.delta {
        on_event(LlmStreamEvent::Chunk { delta });
    }
    if let Some(reason) = frame.finish_reason {
        *last_finish_reason = Some(reason);
    }
    if frame.done {
        on_event(LlmStreamEvent::Done {
            finish_reason: last_finish_reason.take(),
        });
        return true;
    }
    false
}

async fn read_error_body(
    response: reqwest::Response,
    cancel: &CancellationToken,
    secret: Option<&str>,
) -> Option<String> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        text = read_error_body_unbounded_cancel(response, secret) => Some(text),
    }
}

async fn read_error_body_unbounded_cancel(
    response: reqwest::Response,
    secret: Option<&str>,
) -> String {
    let mut stream = response.bytes_stream();
    let mut collected = Vec::new();
    while let Some(Ok(chunk)) = stream.next().await {
        let remaining = MAX_ERROR_BODY_BYTES.saturating_sub(collected.len());
        if remaining == 0 {
            break;
        }
        let take = chunk.len().min(remaining);
        collected.extend_from_slice(&chunk[..take]);
    }
    let raw = String::from_utf8_lossy(&collected);
    redact_secret(&raw, secret)
}

fn cancelled_error() -> AppError {
    AppError::new(ErrorCode::LlmCancelled, "已取消生成")
}

fn timeout_error(detail: &str) -> AppError {
    AppError::with_detail(ErrorCode::LlmTimeout, "请求模型服务超时", detail)
}

fn redact_error(mut err: AppError, secret: Option<&str>) -> AppError {
    if let Some(detail) = err.detail.take() {
        err.detail = Some(redact_secret(&detail, secret));
    }
    err
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use tokio::sync::oneshot;
    use tokio_util::sync::CancellationToken;

    use super::{build_http_client, execute_stream, test_connection, LlmManager};
    use crate::config::model::{LlmProtocol, PetState, ThinkingDepth};
    use crate::error::ErrorCode;
    use crate::llm::types::{
        ChatMessage, ChatRole, LlmStreamEvent, LlmStreamRequest, ResolvedLlmProfile,
    };

    fn read_http_request(stream: &mut TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("set read timeout");
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        let mut header_end = None;
        let mut content_length = 0usize;

        while let Ok(read) = stream.read(&mut chunk) {
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..read]);
            if header_end.is_none() {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let end = pos + 4;
                    header_end = Some(end);
                    let headers = String::from_utf8_lossy(&buf[..end]);
                    for line in headers.lines() {
                        if let Some((name, val)) = line.split_once(':') {
                            if name.eq_ignore_ascii_case("content-length") {
                                content_length = val.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(end) = header_end {
                if buf.len() >= end + content_length {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn no_proxy_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .expect("build no-proxy test client")
    }

    fn sample_profile(base_url: String, api_key: Option<&str>) -> ResolvedLlmProfile {
        ResolvedLlmProfile {
            protocol: LlmProtocol::OpenaiCompat,
            base_url,
            model: "test-model".to_string(),
            api_key: api_key.map(str::to_string),
            temperature: None,
            max_tokens: Some(512),
            top_p: None,
            timeout_sec: 10,
            extra_params_json: None,
            thinking_depth: ThinkingDepth::Off,
        }
    }

    #[test]
    fn tc_025_register_cancels_previous_and_stale_finish_preserves_thinking() {
        let manager = LlmManager::new();
        let token_1 = manager.register_stream("req-1".to_string());
        let mut pet_state = PetState::Thinking;
        assert!(!token_1.is_cancelled());

        let token_2 = manager.register_stream("req-2".to_string());
        assert!(token_1.is_cancelled());
        assert!(!token_2.is_cancelled());

        if manager.finish_if_active("req-1") {
            pet_state = PetState::Idle;
        }
        assert_eq!(pet_state, PetState::Thinking);
        assert_eq!(manager.active_request_id().as_deref(), Some("req-2"));

        assert!(!manager.cancel_stream("req-1"));
        assert!(manager.cancel_stream("req-2"));
        assert!(token_2.is_cancelled());
        assert_eq!(manager.active_request_id(), None);
        assert_eq!(manager.cancel_active(), None);

        let token_3 = manager.register_stream("req-3".to_string());
        assert_eq!(manager.cancel_active().as_deref(), Some("req-3"));
        assert!(token_3.is_cancelled());
    }

    #[tokio::test]
    async fn tc_026_test_connection_does_not_interrupt_active_stream() {
        let manager = LlmManager::new();
        let active_token = manager.register_stream("req-1".to_string());
        let pet_state = PetState::Thinking;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock listener");
        let addr = listener.local_addr().expect("mock addr");
        let (tx, rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept probe");
            let raw_req = read_http_request(&mut stream);
            let _ = tx.send(raw_req);
            let body = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).expect("write probe resp");
        });

        let client = no_proxy_client();
        let profile = sample_profile(format!("http://{addr}/v1"), Some("sk-probe"));
        let latency_ms = test_connection(&client, profile)
            .await
            .expect("probe should succeed");
        assert!(latency_ms < 10_000);

        let captured = rx.recv().expect("captured probe request");
        assert!(captured.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(captured.contains("\"max_tokens\":1"));
        assert!(captured.contains("\"stream\":false"));
        assert!(captured.contains("\"hi\""));

        assert!(!active_token.is_cancelled());
        assert_eq!(manager.active_request_id().as_deref(), Some("req-1"));
        assert_eq!(pet_state, PetState::Thinking);
        let _ = server.join();
    }

    #[tokio::test]
    async fn execute_stream_delivers_chunks_redacts_error_secret_and_handles_cancel() {
        assert!(build_http_client(30).is_ok());

        let sse_listener = TcpListener::bind("127.0.0.1:0").expect("bind sse listener");
        let sse_addr = sse_listener.local_addr().expect("sse addr");
        let sse_server = thread::spawn(move || {
            let (mut stream, _) = sse_listener.accept().expect("accept sse");
            let _ = read_http_request(&mut stream);
            let body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).expect("write sse");
        });

        let client = no_proxy_client();
        let manager = LlmManager::new();
        let token = manager.register_stream("req-sse".to_string());
        let req = LlmStreamRequest {
            request_id: "req-sse".to_string(),
            profile: sample_profile(format!("http://{sse_addr}/v1"), None),
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };
        let mut events = Vec::new();
        execute_stream(&client, req, token, |ev| events.push(ev)).await;
        assert_eq!(
            events,
            vec![
                LlmStreamEvent::Chunk {
                    delta: "你好".to_string()
                },
                LlmStreamEvent::Done {
                    finish_reason: None
                },
            ]
        );
        let _ = sse_server.join();

        let hang_listener = TcpListener::bind("127.0.0.1:0").expect("bind hang listener");
        let hang_addr = hang_listener.local_addr().expect("hang addr");
        let (started_tx, started_rx) = oneshot::channel();
        let hang_server = thread::spawn(move || {
            let (mut stream, _) = hang_listener.accept().expect("accept hang");
            let _ = read_http_request(&mut stream);
            let _ = started_tx.send(());
            thread::sleep(Duration::from_millis(400));
        });
        let cancel_token = manager.register_stream("req-cancel".to_string());
        let cancel_clone = cancel_token.clone();
        tokio::spawn(async move {
            let _ = started_rx.await;
            cancel_clone.cancel();
        });
        let cancel_req = LlmStreamRequest {
            request_id: "req-cancel".to_string(),
            profile: sample_profile(format!("http://{hang_addr}/v1"), None),
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };
        let mut cancel_events = Vec::new();
        execute_stream(&client, cancel_req, cancel_token, |ev| {
            cancel_events.push(ev)
        })
        .await;
        assert_eq!(cancel_events.len(), 1);
        match &cancel_events[0] {
            LlmStreamEvent::Error(err) => assert_eq!(err.code, ErrorCode::LlmCancelled),
            other => panic!("expected LlmCancelled, got {other:?}"),
        }
        let _ = hang_server.join();

        let secret = "sk-echoed-secret-12345";
        let err_listener = TcpListener::bind("127.0.0.1:0").expect("bind err listener");
        let err_addr = err_listener.local_addr().expect("err addr");
        let err_server = thread::spawn(move || {
            let (mut stream, _) = err_listener.accept().expect("accept err");
            let _ = read_http_request(&mut stream);
            let body = format!("invalid api key: {secret}");
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).expect("write err");
        });
        let err_token = manager.register_stream("req-err".to_string());
        let err_req = LlmStreamRequest {
            request_id: "req-err".to_string(),
            profile: sample_profile(format!("http://{err_addr}/v1"), Some(secret)),
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };
        let mut err_events = Vec::new();
        execute_stream(&client, err_req, err_token, |ev| err_events.push(ev)).await;
        assert_eq!(err_events.len(), 1);
        match &err_events[0] {
            LlmStreamEvent::Error(err) => {
                assert_eq!(err.code, ErrorCode::LlmUnauthorized);
                assert!(!err.detail.as_deref().unwrap_or_default().contains(secret));
            }
            other => panic!("expected LlmUnauthorized, got {other:?}"),
        }
        let _ = err_server.join();

        let invalid_token = manager.register_stream("req-invalid".to_string());
        let invalid_req = LlmStreamRequest {
            request_id: "   ".to_string(),
            profile: sample_profile("http://127.0.0.1:1/v1".to_string(), None),
            system_prompt: None,
            messages: Vec::new(),
        };
        let mut invalid_events = Vec::new();
        execute_stream(&client, invalid_req, invalid_token, |ev| {
            invalid_events.push(ev)
        })
        .await;
        match &invalid_events[0] {
            LlmStreamEvent::Error(err) => assert_eq!(err.code, ErrorCode::ConfigInvalid),
            other => panic!("expected ConfigInvalid, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn profile_timeout_applies_to_first_byte_idle_chunk_and_test_connection() {
        let client = no_proxy_client();

        let header_listener = TcpListener::bind("127.0.0.1:0").expect("bind header timeout");
        let header_addr = header_listener.local_addr().expect("header addr");
        let (header_stop_tx, header_stop_rx) = mpsc::channel::<()>();
        let header_server = thread::spawn(move || {
            let (mut stream, _) = header_listener.accept().expect("accept header timeout");
            let _ = read_http_request(&mut stream);
            let _ = header_stop_rx.recv_timeout(Duration::from_secs(5));
        });

        let idle_listener = TcpListener::bind("127.0.0.1:0").expect("bind idle timeout");
        let idle_addr = idle_listener.local_addr().expect("idle addr");
        let (idle_stop_tx, idle_stop_rx) = mpsc::channel::<()>();
        let idle_server = thread::spawn(move || {
            let (mut stream, _) = idle_listener.accept().expect("accept idle timeout");
            let _ = read_http_request(&mut stream);
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
            let chunk = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n";
            let _ = write!(stream, "{head}{:x}\r\n{chunk}\r\n", chunk.len());
            let _ = stream.flush();
            let _ = idle_stop_rx.recv_timeout(Duration::from_secs(5));
        });

        let probe_listener = TcpListener::bind("127.0.0.1:0").expect("bind probe timeout");
        let probe_addr = probe_listener.local_addr().expect("probe addr");
        let (probe_stop_tx, probe_stop_rx) = mpsc::channel::<()>();
        let probe_server = thread::spawn(move || {
            let (mut stream, _) = probe_listener.accept().expect("accept probe timeout");
            let _ = read_http_request(&mut stream);
            let _ = probe_stop_rx.recv_timeout(Duration::from_secs(5));
        });

        let mut header_profile = sample_profile(format!("http://{header_addr}/v1"), None);
        header_profile.timeout_sec = 1;
        let header_req = LlmStreamRequest {
            request_id: "req-header-timeout".to_string(),
            profile: header_profile,
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };

        let mut idle_profile = sample_profile(format!("http://{idle_addr}/v1"), None);
        idle_profile.timeout_sec = 1;
        let idle_req = LlmStreamRequest {
            request_id: "req-idle-timeout".to_string(),
            profile: idle_profile,
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };

        let mut probe_profile = sample_profile(format!("http://{probe_addr}/v1"), None);
        probe_profile.timeout_sec = 1;

        let mut header_events = Vec::new();
        let mut idle_events = Vec::new();
        let (_, _, probe_res) = tokio::join!(
            execute_stream(
                &client,
                header_req,
                CancellationToken::new(),
                |ev| header_events.push(ev),
            ),
            execute_stream(
                &client,
                idle_req,
                CancellationToken::new(),
                |ev| idle_events.push(ev),
            ),
            test_connection(&client, probe_profile),
        );

        drop(header_stop_tx);
        drop(idle_stop_tx);
        drop(probe_stop_tx);
        let _ = header_server.join();
        let _ = idle_server.join();
        let _ = probe_server.join();

        assert_eq!(header_events.len(), 1);
        match &header_events[0] {
            LlmStreamEvent::Error(err) => assert_eq!(err.code, ErrorCode::LlmTimeout),
            other => panic!("expected header LlmTimeout, got {other:?}"),
        }
        assert_eq!(idle_events.len(), 2);
        assert_eq!(
            idle_events[0],
            LlmStreamEvent::Chunk {
                delta: "hi".to_string()
            }
        );
        match &idle_events[1] {
            LlmStreamEvent::Error(err) => assert_eq!(err.code, ErrorCode::LlmTimeout),
            other => panic!("expected idle LlmTimeout, got {other:?}"),
        }
        assert_eq!(
            probe_res.expect_err("probe must time out").code,
            ErrorCode::LlmTimeout
        );
    }

    #[tokio::test]
    async fn execute_stream_preserves_finish_reason_and_emits_single_done() {
        let client = no_proxy_client();

        let openai_listener = TcpListener::bind("127.0.0.1:0").expect("bind openai listener");
        let openai_addr = openai_listener.local_addr().expect("openai addr");
        let openai_server = thread::spawn(move || {
            let (mut stream, _) = openai_listener.accept().expect("accept openai");
            let _ = read_http_request(&mut stream);
            let body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}]}\n\n",
                "data: [DONE]\n\n",
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).expect("write openai sse");
        });
        let openai_req = LlmStreamRequest {
            request_id: "req-openai-finish".to_string(),
            profile: sample_profile(format!("http://{openai_addr}/v1"), None),
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };
        let mut openai_events = Vec::new();
        execute_stream(&client, openai_req, CancellationToken::new(), |ev| {
            openai_events.push(ev)
        })
        .await;
        let _ = openai_server.join();
        assert_eq!(
            openai_events,
            vec![
                LlmStreamEvent::Chunk {
                    delta: "hel".to_string()
                },
                LlmStreamEvent::Chunk {
                    delta: "lo".to_string()
                },
                LlmStreamEvent::Done {
                    finish_reason: Some("stop".to_string())
                },
            ]
        );

        let anth_listener = TcpListener::bind("127.0.0.1:0").expect("bind anthropic listener");
        let anth_addr = anth_listener.local_addr().expect("anthropic addr");
        let anth_server = thread::spawn(move || {
            let (mut stream, _) = anth_listener.accept().expect("accept anthropic");
            let _ = read_http_request(&mut stream);
            let body = concat!(
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(resp.as_bytes())
                .expect("write anthropic sse");
        });
        let mut anth_profile = sample_profile(format!("http://{anth_addr}"), Some("sk-ant"));
        anth_profile.protocol = LlmProtocol::Anthropic;
        let anth_req = LlmStreamRequest {
            request_id: "req-anth-finish".to_string(),
            profile: anth_profile,
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };
        let mut anth_events = Vec::new();
        execute_stream(&client, anth_req, CancellationToken::new(), |ev| {
            anth_events.push(ev)
        })
        .await;
        let _ = anth_server.join();
        assert_eq!(
            anth_events,
            vec![
                LlmStreamEvent::Chunk {
                    delta: "ok".to_string()
                },
                LlmStreamEvent::Done {
                    finish_reason: Some("max_tokens".to_string())
                },
            ]
        );
    }

    #[tokio::test]
    async fn execute_stream_cancel_during_slow_error_body_emits_cancelled() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind slow err listener");
        let addr = listener.local_addr().expect("slow err addr");
        let (sent_tx, sent_rx) = oneshot::channel();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept slow err");
            let _ = read_http_request(&mut stream);
            let head = "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain\r\nContent-Length: 100\r\nConnection: close\r\n\r\npartial";
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.flush();
            let _ = sent_tx.send(());
            let _ = stop_rx.recv_timeout(Duration::from_secs(5));
        });

        let client = no_proxy_client();
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            let _ = sent_rx.await;
            tokio::time::sleep(Duration::from_millis(20)).await;
            cancel_clone.cancel();
        });
        let req = LlmStreamRequest {
            request_id: "req-slow-err-cancel".to_string(),
            profile: sample_profile(format!("http://{addr}/v1"), Some("sk-test")),
            system_prompt: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "hi".to_string(),
            }],
        };
        let mut events = Vec::new();
        execute_stream(&client, req, cancel, |ev| events.push(ev)).await;
        drop(stop_tx);
        let _ = server.join();

        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmStreamEvent::Error(err) => assert_eq!(err.code, ErrorCode::LlmCancelled),
            other => panic!("expected LlmCancelled, got {other:?}"),
        }
    }
}
