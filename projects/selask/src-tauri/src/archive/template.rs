//! @brief Single-pass non-recursive archive template rendering and filename sanitization.

use crate::config::FILENAME_DATE_PLACEHOLDER;
use crate::error::{AppError, ErrorCode};
use crate::llm::types::{ChatMessage, ChatRole};

const OPEN_DELIM: &str = "{{";
const CLOSE_DELIM: &str = "}}";
const OPEN_BRACE: char = '{';
const PARENT_DIR_SEGMENT: &str = "..";
const MARKDOWN_EXT: &str = ".md";
const INVALID_FILENAME_CHARS: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// @brief All eleven placeholder values supported by archive content templates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TemplateVars {
    pub date: String,
    pub time: String,
    pub saved_at: String,
    pub quote: String,
    pub source_app: String,
    pub source_title: String,
    pub source_url: String,
    pub action_name: String,
    pub ai_note: String,
    pub qa: String,
    pub reflection: String,
}

impl TemplateVars {
    fn get(&self, key: &str) -> Option<&str> {
        match key {
            "date" => Some(&self.date),
            "time" => Some(&self.time),
            "saved_at" => Some(&self.saved_at),
            "quote" => Some(&self.quote),
            "source_app" => Some(&self.source_app),
            "source_title" => Some(&self.source_title),
            "source_url" => Some(&self.source_url),
            "action_name" => Some(&self.action_name),
            "ai_note" => Some(&self.ai_note),
            "qa" => Some(&self.qa),
            "reflection" => Some(&self.reflection),
            _ => None,
        }
    }
}

/// @brief Render `template` in a single pass without re-scanning substituted placeholder values.
pub fn render_template(template: &str, vars: &TemplateVars) -> String {
    let mut output = String::with_capacity(template.len());
    let mut cursor = 0;

    while let Some(rel_open) = template[cursor..].find(OPEN_DELIM) {
        let open = cursor + rel_open;
        output.push_str(&template[cursor..open]);

        let after_open = open + OPEN_DELIM.len();
        if template[after_open..].starts_with(OPEN_BRACE) {
            output.push(OPEN_BRACE);
            cursor = open + 1;
            continue;
        }
        let Some(rel_close) = template[after_open..].find(CLOSE_DELIM) else {
            output.push_str(&template[open..]);
            return output;
        };
        let close = after_open + rel_close;
        let key = &template[after_open..close];
        if let Some(rel_next) = key.find(OPEN_DELIM) {
            let next_open = after_open + rel_next;
            output.push_str(&template[open..next_open]);
            cursor = next_open;
            continue;
        }
        let token_end = close + CLOSE_DELIM.len();
        match vars.get(key) {
            Some(value) => output.push_str(value),
            None => output.push_str(&template[open..token_end]),
        }
        cursor = token_end;
    }

    output.push_str(&template[cursor..]);
    output
}

/// @brief Format multi-turn follow-up chat messages as compact Markdown paragraphs.
pub fn format_follow_ups(follow_ups: &[ChatMessage]) -> String {
    if follow_ups.is_empty() {
        return String::new();
    }
    follow_ups
        .iter()
        .map(|msg| {
            let label = match msg.role {
                ChatRole::User => "问",
                ChatRole::Assistant => "答",
            };
            format!("**{label}**：{}", msg.content.trim())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// @brief Substitute `{{date}}` and strip illegal path/filename characters from a filename template.
pub fn sanitize_filename(template: &str, date: &str) -> Result<String, AppError> {
    let substituted = template.replace(FILENAME_DATE_PLACEHOLDER, date);
    let filtered: String = substituted
        .chars()
        .filter(|ch| !ch.is_control() && !INVALID_FILENAME_CHARS.contains(ch))
        .collect();
    let trimmed = filtered.trim();
    let (raw_stem, ext) = if has_markdown_ext(trimmed) {
        let split = trimmed.len() - MARKDOWN_EXT.len();
        (&trimmed[..split], &trimmed[split..])
    } else {
        (trimmed, "")
    };
    let clean_stem = strip_parent_segments(raw_stem)
        .trim_end_matches(|ch: char| ch.is_whitespace() || ch == '.')
        .trim_start()
        .to_string();
    if clean_stem.is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "文件名模板过滤非法字符后不能为空或仅剩 .md",
        ));
    }
    let base_name = clean_stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ');
    if is_windows_reserved_name(base_name) {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "文件名模板不能使用 Windows 保留设备名",
        ));
    }
    Ok(format!("{clean_stem}{ext}"))
}

fn is_windows_reserved_name(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn strip_parent_segments(input: &str) -> String {
    let mut cleaned = input.to_string();
    while cleaned.contains(PARENT_DIR_SEGMENT) {
        cleaned = cleaned.replace(PARENT_DIR_SEGMENT, "");
    }
    cleaned
}

fn has_markdown_ext(name: &str) -> bool {
    name.len() >= MARKDOWN_EXT.len()
        && name.as_bytes()[name.len() - MARKDOWN_EXT.len()..]
            .eq_ignore_ascii_case(MARKDOWN_EXT.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::ChatRole;

    #[test]
    fn tc_027_render_template_is_single_pass_and_renders_all_placeholders() {
        let follow_ups = vec![
            ChatMessage {
                role: ChatRole::User,
                content: "什么是单遍扫描？".to_string(),
            },
            ChatMessage {
                role: ChatRole::Assistant,
                content: "替换后的内容不再参与第二次占位符解析。".to_string(),
            },
        ];
        assert_eq!(format_follow_ups(&[]), "");
        let qa = format_follow_ups(&follow_ups);
        assert!(qa.contains("**问**：什么是单遍扫描？"));
        assert!(qa.contains("**答**：替换后的内容不再参与第二次占位符解析。"));

        let vars = TemplateVars {
            date: "2026-12-17".to_string(),
            time: "22:45:10".to_string(),
            saved_at: "2026-12-17 22:45:10".to_string(),
            quote: "原文包含字面量 {{reflection}} 与 {{ai_note}}".to_string(),
            source_app: "chrome.exe".to_string(),
            source_title: "Rust Docs".to_string(),
            source_url: "https://doc.rust-lang.org".to_string(),
            action_name: "归档".to_string(),
            ai_note: "核心注解 {{quote}}".to_string(),
            qa,
            reflection: "我的感悟".to_string(),
        };
        let tpl = "\
d={{date}}|t={{time}}|s={{saved_at}}|a={{action_name}}|app={{source_app}}|\
title={{source_title}}|url={{source_url}}|q={{quote}}|n={{ai_note}}|qa={{qa}}|\
r={{reflection}}|keep={{unknown}}|unclosed={{open";

        let rendered = render_template(tpl, &vars);
        assert!(rendered.contains("d=2026-12-17|t=22:45:10|s=2026-12-17 22:45:10"));
        assert!(rendered.contains("a=归档|app=chrome.exe|title=Rust Docs|url=https://doc.rust-lang.org"));
        assert!(rendered.contains("q=原文包含字面量 {{reflection}} 与 {{ai_note}}|"));
        assert!(rendered.contains("n=核心注解 {{quote}}|"));
        assert!(rendered.contains("r=我的感悟|"));
        assert!(rendered.contains("keep={{unknown}}|"));
        assert!(rendered.ends_with("unclosed={{open"));
    }

    #[test]
    fn tc_028_sanitize_filename_filters_illegal_chars_and_rejects_empty_results() {
        assert_eq!(
            sanitize_filename("{{date}}.md", "2026-12-17").expect("default date"),
            "2026-12-17.md"
        );
        let cleaned = sanitize_filename("../evil:a?.md", "2026-12-17").expect("strip illegal");
        assert_eq!(cleaned, "evila.md");
        assert!(!cleaned.contains(".."));
        assert_eq!(
            sanitize_filename("day\x00-\n{{date}}.md", "2026-12-17").expect("strip control"),
            "day-2026-12-17.md"
        );
        assert_eq!(
            sanitize_filename("  note.. . ", "2026-12-17").expect("trim dots and spaces"),
            "note"
        );
        assert_eq!(
            sanitize_filename("custom.txt", "2026-12-17").expect("keep extension"),
            "custom.txt"
        );

        for invalid in [":::*.md", ".md", "  .MD  ", "...", "   ", "..\\..", ".:.md"] {
            let err = sanitize_filename(invalid, "2026-12-17")
                .expect_err(&format!("must reject '{invalid}'"));
            assert_eq!(err.code, ErrorCode::ConfigInvalid);
        }
    }

    #[test]
    fn sanitize_filename_rejects_windows_reserved_device_names() {
        for reserved in [
            "NUL",
            "nul.md",
            "CON.md",
            "CON .md",
            "CON .foo.md",
            "aux.foo.md",
            "com1",
            "LPT9.md",
        ] {
            let err = sanitize_filename(reserved, "2026-12-17")
                .expect_err(&format!("must reject reserved name '{reserved}'"));
            assert_eq!(err.code, ErrorCode::ConfigInvalid);
        }

        assert_eq!(
            sanitize_filename("null.md", "2026-12-17").expect("allow null.md"),
            "null.md"
        );
        assert_eq!(
            sanitize_filename("{{date}}-con.md", "2026-12-17").expect("allow prefixed con"),
            "2026-12-17-con.md"
        );
    }
}
