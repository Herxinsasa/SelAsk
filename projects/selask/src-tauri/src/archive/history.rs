//! @brief Persistent FIFO archive history index (`history-index.json`) with atomic writes.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, ErrorCode};

/// @brief Maximum number of history entries retained in `history-index.json`.
pub const MAX_HISTORY_ENTRIES: usize = 500;
/// @brief Filename of the persistent history index stored under `data_dir`.
pub const HISTORY_INDEX_FILE: &str = "history-index.json";
/// @brief Maximum Unicode scalar length of `HistoryEntry::quote_preview` (including ellipsis).
pub const QUOTE_PREVIEW_MAX_CHARS: usize = 120;

const HISTORY_TMP_FILE: &str = "history-index.json.tmp";
/// @brief Filename prefix used when backing up a corrupted history index file.
pub const HISTORY_BACKUP_PREFIX: &str = "history-index.json.bak.";
const ELLIPSIS: char = '…';

/// @brief Indexed snapshot of a single archived Markdown record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub saved_at: String,
    pub file_path: String,
    pub action_name: String,
    pub source_title: String,
    pub quote_preview: String,
    pub rendered_markdown: String,
}

/// @brief Resolved filesystem target for revealing an archived entry in Explorer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevealTarget {
    File(PathBuf),
    ParentDir(PathBuf),
}

/// @brief Truncate a quote to at most `QUOTE_PREVIEW_MAX_CHARS` Unicode scalar values with `…`.
pub fn build_quote_preview(text: &str) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let prefix: String = chars.by_ref().take(QUOTE_PREVIEW_MAX_CHARS).collect();
    if chars.next().is_none() {
        return prefix;
    }
    let mut shortened: String = prefix.chars().take(QUOTE_PREVIEW_MAX_CHARS - 1).collect();
    shortened.push(ELLIPSIS);
    shortened
}

/// @brief In-memory and disk-backed FIFO store for archived Markdown snapshots.
#[derive(Debug, Clone)]
pub struct HistoryStore {
    data_dir: PathBuf,
    entries: Vec<HistoryEntry>,
}

impl HistoryStore {
    /// @brief Load `history-index.json` from `data_dir`, backing up corrupt JSON and falling back to empty.
    pub fn load(data_dir: &Path) -> Self {
        let index_path = data_dir.join(HISTORY_INDEX_FILE);
        if !index_path.exists() {
            return Self::empty(data_dir);
        }
        let raw = match fs::read(&index_path) {
            Ok(bytes) => bytes,
            Err(err) => {
                crate::log_warn!(
                    "archive",
                    "failed to read history index '{}': {err}",
                    index_path.display()
                );
                return Self::empty(data_dir);
            }
        };
        match serde_json::from_slice::<Vec<HistoryEntry>>(&raw) {
            Ok(mut entries) => {
                entries.truncate(MAX_HISTORY_ENTRIES);
                Self {
                    data_dir: data_dir.to_path_buf(),
                    entries,
                }
            }
            Err(err) => {
                backup_corrupt_index(data_dir, &index_path, &err);
                Self::empty(data_dir)
            }
        }
    }

    fn empty(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            entries: Vec::new(),
        }
    }

    /// @brief Prepend a new entry, evict entries past `MAX_HISTORY_ENTRIES`, and persist atomically.
    pub fn push(&mut self, entry: HistoryEntry) -> Result<(), AppError> {
        self.entries.insert(0, entry);
        let evicted = if self.entries.len() > MAX_HISTORY_ENTRIES {
            self.entries.split_off(MAX_HISTORY_ENTRIES)
        } else {
            Vec::new()
        };
        if let Err(err) = write_index_atomic(&self.data_dir, &self.entries) {
            self.entries.remove(0);
            self.entries.extend(evicted);
            return Err(err);
        }
        Ok(())
    }

    /// @brief Return indexed entries in reverse chronological order, optionally truncated to `limit`.
    pub fn list(&self, limit: Option<usize>) -> Vec<HistoryEntry> {
        match limit {
            Some(count) => self.entries.iter().take(count).cloned().collect(),
            None => self.entries.clone(),
        }
    }

    /// @brief Find an indexed history entry by its unique identifier.
    pub fn find_by_id(&self, entry_id: &str) -> Option<&HistoryEntry> {
        self.entries.iter().find(|entry| entry.id == entry_id)
    }

    /// @brief Resolve an entry's `.md` file path for opening, returning `ARCHIVE_FILE_MISSING` if absent.
    pub fn resolve_open_target(&self, entry_id: &str) -> Result<PathBuf, AppError> {
        let entry = self.require_entry(entry_id)?;
        let path = PathBuf::from(&entry.file_path);
        if path.is_file() {
            return Ok(path);
        }
        Err(AppError::with_detail(
            ErrorCode::ArchiveFileMissing,
            "归档文件不存在或已被移除",
            format!("path '{}': open failed: file missing", path.display()),
        ))
    }

    /// @brief Resolve an entry's `.md` file or existing parent directory for revealing in Explorer.
    pub fn resolve_reveal_target(&self, entry_id: &str) -> Result<RevealTarget, AppError> {
        let entry = self.require_entry(entry_id)?;
        let path = PathBuf::from(&entry.file_path);
        if path.is_file() {
            return Ok(RevealTarget::File(path));
        }
        if let Some(parent) = path.parent().filter(|dir| dir.is_dir()) {
            return Ok(RevealTarget::ParentDir(parent.to_path_buf()));
        }
        Err(AppError::with_detail(
            ErrorCode::ArchiveFileMissing,
            "归档文件及所在目录均不存在",
            format!(
                "path '{}': reveal failed: file and parent directory missing",
                path.display()
            ),
        ))
    }

    fn require_entry(&self, entry_id: &str) -> Result<&HistoryEntry, AppError> {
        self.find_by_id(entry_id).ok_or_else(|| {
            AppError::with_detail(
                ErrorCode::ArchiveFileMissing,
                "历史归档记录不存在",
                format!("entry '{entry_id}': lookup failed: not found"),
            )
        })
    }
}

fn backup_corrupt_index(data_dir: &Path, index_path: &Path, parse_err: &serde_json::Error) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let backup_name = format!("{HISTORY_BACKUP_PREFIX}{ts}");
    let backup_path = data_dir.join(&backup_name);
    match fs::rename(index_path, &backup_path) {
        Ok(()) => crate::log_warn!(
            "archive",
            "corrupt history index backed up to {backup_name}, parse error: {parse_err}"
        ),
        Err(io_err) => crate::log_warn!(
            "archive",
            "failed to backup corrupt history index '{}' to '{}': {io_err}; parse error: {parse_err}",
            index_path.display(),
            backup_path.display()
        ),
    }
}

fn write_index_atomic(data_dir: &Path, entries: &[HistoryEntry]) -> Result<(), AppError> {
    fs::create_dir_all(data_dir).map_err(|err| {
        AppError::with_detail(
            ErrorCode::ArchiveIoError,
            "创建历史索引目录失败",
            format!("path '{}': create_dir_all failed: {err}", data_dir.display()),
        )
    })?;
    let mut bytes = serde_json::to_vec_pretty(entries).map_err(|err| {
        AppError::with_detail(
            ErrorCode::ArchiveIoError,
            "序列化历史索引失败",
            format!("history index: serialize failed: {err}"),
        )
    })?;
    bytes.push(b'\n');

    let tmp_path = data_dir.join(HISTORY_TMP_FILE);
    let index_path = data_dir.join(HISTORY_INDEX_FILE);
    fs::write(&tmp_path, &bytes).map_err(|err| {
        AppError::with_detail(
            ErrorCode::ArchiveIoError,
            "写入临时历史索引失败",
            format!("path '{}': write failed: {err}", tmp_path.display()),
        )
    })?;
    fs::rename(&tmp_path, &index_path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        AppError::with_detail(
            ErrorCode::ArchiveIoError,
            "替换历史索引失败",
            format!(
                "path '{}': rename to '{}' failed: {err}",
                tmp_path.display(),
                index_path.display()
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn make_entry(index: usize, file_path: &Path) -> HistoryEntry {
        HistoryEntry {
            id: format!("entry-{index:04}"),
            saved_at: format!("2026-12-17T12:00:{:02}+08:00", index % 60),
            file_path: file_path.to_string_lossy().into_owned(),
            action_name: "归档".to_string(),
            source_title: format!("Doc {index}"),
            quote_preview: format!("Preview {index}"),
            rendered_markdown: format!("## Entry {index}\n"),
        }
    }

    #[test]
    fn tc_031_history_store_keeps_latest_500_fifo_without_deleting_markdown_files() {
        let temp = TempDir::new().expect("create temp dir");
        let data_dir = temp.path().join("data");
        let notes_dir = temp.path().join("notes");
        fs::create_dir_all(&notes_dir).expect("create notes dir");

        let oldest_md = notes_dir.join("oldest.md");
        fs::write(&oldest_md, "## oldest\n").expect("write oldest md");
        let latest_md = notes_dir.join("latest.md");
        fs::write(&latest_md, "## latest\n").expect("write latest md");

        let mut store = HistoryStore::load(&data_dir);
        assert!(store.list(None).is_empty());

        for i in 0..=MAX_HISTORY_ENTRIES {
            let path = if i == 0 { &oldest_md } else { &latest_md };
            store.push(make_entry(i, path)).expect("push entry");
        }

        let all = store.list(None);
        assert_eq!(all.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(all[0].id, format!("entry-{MAX_HISTORY_ENTRIES:04}"));
        assert_eq!(all[MAX_HISTORY_ENTRIES - 1].id, "entry-0001");
        assert_eq!(store.list(Some(3)).len(), 3);
        assert!(oldest_md.is_file(), "eviction must never delete .md files");
        assert!(!data_dir.join("history-index.json.tmp").exists());

        let reloaded = HistoryStore::load(&data_dir);
        assert_eq!(reloaded.list(None).len(), MAX_HISTORY_ENTRIES);
        assert_eq!(
            reloaded.list(Some(1))[0].id,
            format!("entry-{MAX_HISTORY_ENTRIES:04}")
        );
    }

    #[test]
    fn tc_032_corrupt_index_backup_and_missing_file_resolution() {
        let temp = TempDir::new().expect("create temp dir");
        let data_dir = temp.path().join("data");
        let notes_dir = temp.path().join("notes").join("sub");
        fs::create_dir_all(&notes_dir).expect("create notes dir");
        let md_path = notes_dir.join("2026-12-17.md");
        fs::write(&md_path, "## Snapshot\n").expect("write md");

        let mut store = HistoryStore::load(&data_dir);
        let mut entry = make_entry(1, &md_path);
        entry.rendered_markdown = "## Full Snapshot\n".to_string();
        store.push(entry.clone()).expect("push entry");

        // Existing file: find/open/reveal work.
        assert_eq!(store.find_by_id(&entry.id), Some(&entry));
        assert_eq!(store.resolve_open_target(&entry.id).expect("open"), md_path);
        assert_eq!(
            store.resolve_reveal_target(&entry.id).expect("reveal file"),
            RevealTarget::File(md_path.clone())
        );

        // Delete .md: snapshot remains in list, open returns missing, reveal falls back to parent dir.
        fs::remove_file(&md_path).expect("remove md");
        let listed = store.list(None);
        assert_eq!(listed[0].rendered_markdown, "## Full Snapshot\n");
        assert_eq!(
            store.resolve_open_target(&entry.id).unwrap_err().code,
            ErrorCode::ArchiveFileMissing
        );
        assert_eq!(
            store
                .resolve_reveal_target(&entry.id)
                .expect("reveal parent"),
            RevealTarget::ParentDir(notes_dir.clone())
        );

        // Remove parent dir: reveal also returns missing; invalid id returns missing.
        fs::remove_dir(&notes_dir).expect("remove parent dir");
        assert_eq!(
            store.resolve_reveal_target(&entry.id).unwrap_err().code,
            ErrorCode::ArchiveFileMissing
        );
        assert_eq!(
            store.resolve_open_target("missing-id").unwrap_err().code,
            ErrorCode::ArchiveFileMissing
        );
        assert_eq!(
            store.resolve_reveal_target("missing-id").unwrap_err().code,
            ErrorCode::ArchiveFileMissing
        );

        // Corrupt history-index.json: backed up to .bak.<ts> and recovered as empty.
        let corrupt_payload = b"[{broken json";
        fs::write(data_dir.join(HISTORY_INDEX_FILE), corrupt_payload).expect("write corrupt");
        let recovered = HistoryStore::load(&data_dir);
        assert!(recovered.list(None).is_empty());
        let backups: Vec<PathBuf> = fs::read_dir(&data_dir)
            .expect("read data_dir")
            .filter_map(|e| e.ok().map(|item| item.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(HISTORY_BACKUP_PREFIX))
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).expect("read backup"), corrupt_payload);
    }
}
