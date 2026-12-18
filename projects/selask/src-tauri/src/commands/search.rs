//! @brief Safe browser search URL validation and query percent-encoding.

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};

use crate::error::{AppError, ErrorCode};

/// @brief Placeholder token replaced by the percent-encoded selection query.
pub const SEARCH_QUERY_PLACEHOLDER: &str = "{{query}}";
/// @brief RFC 3986 unreserved-only encode set (encodes spaces, `&`, `#`, `?`, `%`, `+`, and UTF-8).
const QUERY_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'$')
    .add(b'%')
    .add(b'&')
    .add(b'\'')
    .add(b'(')
    .add(b')')
    .add(b'*')
    .add(b'+')
    .add(b',')
    .add(b'/')
    .add(b':')
    .add(b';')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// @brief Validate `url_template` (`http(s)` + `{{query}}`) and encode `query` into it.
pub fn build_search_url(url_template: &str, query: &str) -> Result<String, AppError> {
    let trimmed = url_template.trim();
    if !has_http_scheme(trimmed) {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "搜索引擎 URL 必须以 http:// 或 https:// 开头",
        ));
    }
    if !trimmed.contains(SEARCH_QUERY_PLACEHOLDER) {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "搜索引擎 URL 模板必须包含 {{query}} 占位符",
        ));
    }
    let clean_query = query.trim();
    if clean_query.is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "搜索关键词不能为空"));
    }
    let encoded = utf8_percent_encode(clean_query, QUERY_ENCODE_SET).to_string();
    Ok(trimmed.replace(SEARCH_QUERY_PLACEHOLDER, &encoded))
}

fn has_http_scheme(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") && url.len() > "http://".len())
        || (lower.starts_with("https://") && url.len() > "https://".len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    #[test]
    fn tc_036_encodes_query_and_rejects_invalid_templates() {
        let url = build_search_url(
            "https://www.google.com/search?q={{query}}",
            "Rust 异步 & #1",
        )
        .expect("valid template should encode");
        assert!(url.starts_with("https://www.google.com/search?q="));
        assert!(url.contains("Rust%20"));
        assert!(url.contains("%26"));
        assert!(url.contains("%231"));
        assert!(!url.contains("异步"));

        let missing = build_search_url("https://www.google.com/search", "abc");
        assert_eq!(missing.unwrap_err().code, ErrorCode::ConfigInvalid);

        let js = build_search_url("javascript:alert({{query}})", "1");
        assert_eq!(js.unwrap_err().code, ErrorCode::ConfigInvalid);

        let empty_q = build_search_url("https://www.google.com/search?q={{query}}", "   ");
        assert_eq!(empty_q.unwrap_err().code, ErrorCode::ConfigInvalid);
    }
}
