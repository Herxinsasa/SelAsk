//! @brief Incremental byte-buffered Server-Sent Events (SSE) parser safe across UTF-8 splits.

use crate::error::{AppError, ErrorCode};

/// @brief Maximum byte length allowed for a single raw SSE line without a newline delimiter.
pub const MAX_SSE_LINE_BYTES: usize = 256 * 1024;
/// @brief Maximum accumulated byte length allowed for a single SSE event's `data` payload.
pub const MAX_SSE_EVENT_BYTES: usize = 1024 * 1024;

/// @brief Line feed delimiter separating raw SSE lines.
const LINE_FEED: u8 = b'\n';
/// @brief Carriage return stripped from the end of CRLF-terminated SSE lines.
const CARRIAGE_RETURN: u8 = b'\r';

/// @brief A single decoded Server-Sent Event frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// @brief Stateful SSE parser operating on raw bytes before decoding complete lines.
#[derive(Debug, Default, Clone)]
pub struct SseParser {
    buffer: Vec<u8>,
    current_event: Option<String>,
    data_lines: Vec<String>,
    event_bytes: usize,
}

impl SseParser {
    /// @brief Create a new empty SSE parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// @brief Feed raw response bytes and collect all newly completed SSE events.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, AppError> {
        let mut events = Vec::new();
        let mut rest = bytes;

        while let Some(pos) = rest.iter().position(|&b| b == LINE_FEED) {
            let segment = &rest[..pos];
            if self.buffer.len().saturating_add(segment.len()) > MAX_SSE_LINE_BYTES {
                self.reset();
                return Err(sse_limit_error("sse line exceeds maximum byte limit"));
            }
            let raw_line = if self.buffer.is_empty() {
                strip_trailing_cr(segment)
            } else {
                self.buffer.extend_from_slice(segment);
                strip_trailing_cr(&self.buffer)
            };
            let line = String::from_utf8_lossy(raw_line).into_owned();
            self.buffer.clear();
            self.handle_line(&line, &mut events)?;
            rest = &rest[pos + 1..];
        }

        if self.buffer.len().saturating_add(rest.len()) > MAX_SSE_LINE_BYTES {
            self.reset();
            return Err(sse_limit_error("sse line exceeds maximum byte limit"));
        }
        self.buffer.extend_from_slice(rest);
        Ok(events)
    }

    /// @brief Flush a trailing unterminated SSE event when the byte stream reaches EOF.
    pub fn finish(&mut self) -> Result<Option<SseEvent>, AppError> {
        if !self.buffer.is_empty() {
            let raw_line = std::mem::take(&mut self.buffer);
            let line = String::from_utf8_lossy(strip_trailing_cr(&raw_line)).into_owned();
            if !line.is_empty() {
                self.process_line(&line)?;
            }
        }
        Ok(self.flush_event())
    }

    fn handle_line(&mut self, line: &str, events: &mut Vec<SseEvent>) -> Result<(), AppError> {
        if line.is_empty() {
            if let Some(event) = self.flush_event() {
                events.push(event);
            }
            return Ok(());
        }
        self.process_line(line)
    }

    fn process_line(&mut self, line: &str) -> Result<(), AppError> {
        if line.starts_with(':') {
            return Ok(());
        }
        let (field, value) = match line.split_once(':') {
            Some((name, rest)) => (name, rest.strip_prefix(' ').unwrap_or(rest)),
            None => (line, ""),
        };
        match field {
            "event" => self.current_event = Some(value.to_string()),
            "data" => {
                let sep = usize::from(!self.data_lines.is_empty());
                let next_size = self
                    .event_bytes
                    .saturating_add(sep)
                    .saturating_add(value.len());
                if next_size > MAX_SSE_EVENT_BYTES {
                    self.reset();
                    return Err(sse_limit_error("sse event exceeds maximum byte limit"));
                }
                self.event_bytes = next_size;
                self.data_lines.push(value.to_string());
            }
            _ => {}
        }
        Ok(())
    }

    fn flush_event(&mut self) -> Option<SseEvent> {
        self.event_bytes = 0;
        if self.data_lines.is_empty() {
            self.current_event = None;
            return None;
        }
        let event = self.current_event.take();
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        Some(SseEvent { event, data })
    }

    fn reset(&mut self) {
        self.buffer = Vec::new();
        self.current_event = None;
        self.data_lines = Vec::new();
        self.event_bytes = 0;
    }
}

fn strip_trailing_cr(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(&[CARRIAGE_RETURN]).unwrap_or(bytes)
}

fn sse_limit_error(detail: &str) -> AppError {
    AppError::with_detail(ErrorCode::LlmUpstream, "模型服务返回异常响应", detail)
}

#[cfg(test)]
mod tests {
    use super::{SseEvent, SseParser, MAX_SSE_EVENT_BYTES, MAX_SSE_LINE_BYTES};
    use crate::error::ErrorCode;

    #[test]
    fn tc_020_parses_crlf_split_utf8_comments_multiline_and_done() {
        let mut parser = SseParser::new();
        let raw = concat!(
            ": keep-alive comment\r\n",
            "event: content_block_delta\r\n",
            "data: 你好\r\n",
            "data: 世界\r\n",
            "\r\n",
            "data: [DONE]\n",
            "\n",
            "data: tail_without_blank",
        )
        .as_bytes();

        let ni_pos = raw
            .windows(3)
            .position(|w| w == "你".as_bytes())
            .expect("missing '你'");
        let first_split = ni_pos + 1;
        let second_split = ni_pos + 2;

        let mut events = Vec::new();
        events.extend(parser.push(&raw[..first_split]).expect("first split"));
        assert!(events.is_empty());
        events.extend(
            parser
                .push(&raw[first_split..second_split])
                .expect("second split"),
        );
        assert!(events.is_empty());
        events.extend(parser.push(&raw[second_split..]).expect("rest"));

        assert_eq!(
            events,
            vec![
                SseEvent {
                    event: Some("content_block_delta".to_string()),
                    data: "你好\n世界".to_string(),
                },
                SseEvent {
                    event: None,
                    data: "[DONE]".to_string(),
                },
            ]
        );

        assert_eq!(
            parser.finish().expect("finish tail"),
            Some(SseEvent {
                event: None,
                data: "tail_without_blank".to_string(),
            })
        );
        assert_eq!(parser.finish().expect("finish empty"), None);
    }

    #[test]
    fn sse_strips_single_leading_space_and_ignores_event_without_data() {
        let mut parser = SseParser::new();
        let events = parser
            .push(b"event: orphan\n\ndata:  kept_space\n\ndata:no_space\n\n")
            .expect("push valid");
        assert_eq!(
            events,
            vec![
                SseEvent {
                    event: None,
                    data: " kept_space".to_string(),
                },
                SseEvent {
                    event: None,
                    data: "no_space".to_string(),
                },
            ]
        );
    }

    #[test]
    fn sse_rejects_oversized_line_and_event_without_unbounded_growth() {
        let mut line_parser = SseParser::new();
        let half = vec![b'a'; MAX_SSE_LINE_BYTES - 10];
        assert!(line_parser.push(&half).expect("within limit").is_empty());
        let err = line_parser
            .push(&[b'b'; 20])
            .expect_err("must reject line over limit");
        assert_eq!(err.code, ErrorCode::LlmUpstream);
        assert!(line_parser.buffer.is_empty());

        let mut single_chunk_parser = SseParser::new();
        let mut many_short_lines = Vec::new();
        for _ in 0..40_000 {
            many_short_lines.extend_from_slice(b"data: ok\n\n");
        }
        assert!(many_short_lines.len() > MAX_SSE_LINE_BYTES);
        assert_eq!(
            single_chunk_parser
                .push(&many_short_lines)
                .expect("many short lines allowed")
                .len(),
            40_000
        );

        let mut event_parser = SseParser::new();
        let payload_len = 64 * 1024;
        let line = format!("data: {}\n", "x".repeat(payload_len));
        for _ in 0..15 {
            let _ = event_parser.push(line.as_bytes()).expect("under event limit");
        }
        let err = event_parser
            .push(line.as_bytes())
            .expect_err("must reject event over limit");
        assert_eq!(err.code, ErrorCode::LlmUpstream);
        assert!(event_parser.data_lines.is_empty());
        assert_eq!(event_parser.event_bytes, 0);

        let mut tail_parser = SseParser::new();
        let full_chunk = format!("data: {}\n", "y".repeat(64 * 1024));
        for _ in 0..15 {
            let _ = tail_parser.push(full_chunk.as_bytes()).expect("under limit");
        }
        let _ = tail_parser
            .push(format!("data: {}", "z".repeat(MAX_SSE_EVENT_BYTES / 16)).as_bytes())
            .expect("buffered tail line under line limit");
        let tail_err = tail_parser
            .finish()
            .expect_err("finish must reject oversized trailing event");
        assert_eq!(tail_err.code, ErrorCode::LlmUpstream);
        assert!(tail_parser.data_lines.is_empty());
    }
}
