//! @brief Dual-protocol LLM SSE streaming gateway and active-request cancellation manager.

pub mod anthropic;
pub mod manager;
pub mod openai;
pub mod sse;
pub mod types;

pub use anthropic::{
    build_anthropic_models_request, build_anthropic_request, normalize_anthropic_base_url,
    parse_anthropic_sse_event, ANTHROPIC_DEFAULT_MAX_TOKENS, ANTHROPIC_MESSAGES_PATH,
    ANTHROPIC_MODELS_PATH, ANTHROPIC_VERSION,
};
pub use manager::{
    build_http_client, execute_stream, fetch_models, test_connection, ActiveStreamState,
    LlmManager,
};
pub use openai::{
    build_openai_models_request, build_openai_request, parse_models_response,
    parse_openai_sse_event, OPENAI_CHAT_COMPLETIONS_PATH, OPENAI_DONE_SENTINEL,
    OPENAI_MODELS_PATH,
};
pub use sse::{SseEvent, SseParser, MAX_SSE_EVENT_BYTES, MAX_SSE_LINE_BYTES};
pub use types::{
    map_http_status_error, map_reqwest_error, merge_extra_params, validate_stream_args,
    validate_test_connection_selector, ChatMessage, ChatRole, Either, LlmStreamEvent,
    LlmStreamRequest, PreparedHttpRequest, ResolvedLlmProfile, HTTP_FORBIDDEN,
    HTTP_TOO_MANY_REQUESTS, HTTP_UNAUTHORIZED, MAX_ERROR_DETAIL_CHARS, PROTECTED_EXTRA_PARAM_KEYS,
    REDACTED_SECRET_PLACEHOLDER,
};
