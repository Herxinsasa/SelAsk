//! @brief Local Markdown archiving: template rendering, daily append writer, and FIFO history.

pub mod history;
pub mod template;
pub mod writer;

use std::path::Path;

use chrono::{Local, SecondsFormat};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::ArchiveConfig;
use crate::error::{AppError, ErrorCode};
use crate::llm::types::ChatMessage;

const DATE_FORMAT: &str = "%Y-%m-%d";
const TIME_FORMAT: &str = "%H:%M:%S";
const SAVED_AT_DISPLAY_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

pub use history::{
    build_quote_preview, HistoryEntry, HistoryStore, RevealTarget, HISTORY_BACKUP_PREFIX,
    HISTORY_INDEX_FILE, MAX_HISTORY_ENTRIES, QUOTE_PREVIEW_MAX_CHARS,
};
pub use template::{format_follow_ups, render_template, sanitize_filename, TemplateVars};
pub use writer::append_markdown;

/// @brief Captured user text selection payload shared across backend modules and Tauri IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionContext {
    pub selection_id: String,
    pub text: String,
    pub source_app: String,
    pub window_title: String,
    pub source_url: Option<String>,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub captured_at: String,
}

/// @brief Bundled payload passed to `save_archive` to render, append, and index a note.
#[derive(Debug, Clone, Copy)]
pub struct ArchiveSaveInput<'a> {
    pub selection: &'a SelectionContext,
    pub action_name: &'a str,
    pub ai_note: &'a str,
    pub follow_ups: &'a [ChatMessage],
    pub reflection: &'a str,
}

/// @brief Render an archive entry from `input`, append it to disk, and record it in `history`.
pub fn save_archive(
    archive_cfg: &ArchiveConfig,
    history: &mut HistoryStore,
    input: &ArchiveSaveInput<'_>,
) -> Result<HistoryEntry, AppError> {
    let trimmed_root = archive_cfg.root_dir.trim();
    if trimmed_root.is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "归档目录不能为空"));
    }
    let now = Local::now();
    let date = now.format(DATE_FORMAT).to_string();
    let filename = sanitize_filename(&archive_cfg.filename_template, &date)?;
    let vars = TemplateVars {
        date,
        time: now.format(TIME_FORMAT).to_string(),
        saved_at: now.format(SAVED_AT_DISPLAY_FORMAT).to_string(),
        quote: input.selection.text.clone(),
        source_app: input.selection.source_app.clone(),
        source_title: input.selection.window_title.clone(),
        source_url: input.selection.source_url.clone().unwrap_or_default(),
        action_name: input.action_name.to_string(),
        ai_note: input.ai_note.to_string(),
        qa: format_follow_ups(input.follow_ups),
        reflection: input.reflection.to_string(),
    };
    let rendered_markdown = render_template(&archive_cfg.content_template, &vars);
    let file_path = append_markdown(Path::new(trimmed_root), &filename, &rendered_markdown)?;
    let entry = HistoryEntry {
        id: Uuid::new_v4().to_string(),
        saved_at: now.to_rfc3339_opts(SecondsFormat::Secs, false),
        file_path: file_path.to_string_lossy().into_owned(),
        action_name: input.action_name.to_string(),
        source_title: input.selection.window_title.clone(),
        quote_preview: build_quote_preview(&input.selection.text),
        rendered_markdown,
    };
    history.push(entry.clone())?;
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use chrono::DateTime;
    use tempfile::TempDir;

    use super::*;
    use crate::config::default_archive_config;
    use crate::llm::types::ChatRole;

    #[test]
    fn save_archive_renders_appends_indexes_and_truncates_quote_preview() {
        let temp = TempDir::new().expect("create temp dir");
        let data_dir = temp.path().join("data");
        let notes_dir = temp.path().join("notes");
        let mut cfg = default_archive_config(&data_dir);
        cfg.root_dir = notes_dir.to_string_lossy().into_owned();

        let long_quote = "测".repeat(QUOTE_PREVIEW_MAX_CHARS + 25);
        let selection = SelectionContext {
            selection_id: "sel-1".to_string(),
            text: long_quote.clone(),
            source_app: "code.exe".to_string(),
            window_title: "main.rs - SelAsk".to_string(),
            source_url: None,
            anchor_x: 120,
            anchor_y: 340,
            captured_at: "2026-12-17T22:45:00+08:00".to_string(),
        };
        let follow_ups = vec![ChatMessage {
            role: ChatRole::User,
            content: "为什么？".to_string(),
        }];
        let input = ArchiveSaveInput {
            selection: &selection,
            action_name: "解释",
            ai_note: "因为单遍扫描最安全。",
            follow_ups: &follow_ups,
            reflection: "记住这一点。",
        };

        let mut history = HistoryStore::load(&data_dir);
        let entry = save_archive(&cfg, &mut history, &input).expect("save archive");

        assert!(!entry.id.is_empty());
        assert!(DateTime::parse_from_rfc3339(&entry.saved_at).is_ok());
        assert_eq!(entry.action_name, "解释");
        assert_eq!(entry.source_title, "main.rs - SelAsk");
        assert_eq!(entry.quote_preview.chars().count(), QUOTE_PREVIEW_MAX_CHARS);
        assert!(entry.quote_preview.ends_with('…'));
        assert_eq!(
            build_quote_preview(&"a".repeat(QUOTE_PREVIEW_MAX_CHARS))
                .chars()
                .count(),
            QUOTE_PREVIEW_MAX_CHARS
        );

        let disk_md = fs::read_to_string(&entry.file_path).expect("read saved md");
        assert!(disk_md.contains(&long_quote));
        assert!(disk_md.contains("因为单遍扫描最安全。"));
        assert!(disk_md.contains("**问**：为什么？"));
        assert!(disk_md.contains("记住这一点。"));
        assert_eq!(history.list(None), vec![entry.clone()]);

        let sel_json = serde_json::to_value(&selection).expect("serialize selection");
        assert!(sel_json.get("selectionId").is_some());
        assert!(sel_json.get("anchorX").is_some());
        let entry_json = serde_json::to_value(&entry).expect("serialize entry");
        assert!(entry_json.get("quotePreview").is_some());
        assert!(entry_json.get("renderedMarkdown").is_some());

        // Blocking file as root_dir leaves history untouched and returns ArchiveIoError.
        let blocking_file = temp.path().join("blocked");
        fs::write(&blocking_file, b"x").expect("write blocking file");
        cfg.root_dir = blocking_file.to_string_lossy().into_owned();
        let err = save_archive(&cfg, &mut history, &input).expect_err("must fail on file root");
        assert_eq!(err.code, ErrorCode::ArchiveIoError);
        assert_eq!(history.list(None).len(), 1);

        // Blank root_dir returns ConfigInvalid.
        cfg.root_dir = "   ".to_string();
        assert_eq!(
            save_archive(&cfg, &mut history, &input).unwrap_err().code,
            ErrorCode::ConfigInvalid
        );
    }
}
