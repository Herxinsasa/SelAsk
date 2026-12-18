//! @brief Safe UTF-8 (no BOM) daily Markdown append writer.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use crate::error::{AppError, ErrorCode};

const TAIL_PROBE_BYTES: usize = 2;
const NEWLINE: u8 = b'\n';
const SEP_NONE: &str = "";
const SEP_SINGLE: &str = "\n";
const SEP_DOUBLE: &str = "\n\n";

/// @brief Append `content` as UTF-8 without BOM into `root_dir/filename`, separated by `\n\n`.
pub fn append_markdown(
    root_dir: &Path,
    filename: &str,
    content: &str,
) -> Result<PathBuf, AppError> {
    validate_single_filename(filename)?;
    if root_dir.is_file() {
        return Err(AppError::with_detail(
            ErrorCode::ArchiveIoError,
            "归档目录不能是已存在的普通文件",
            format!(
                "archive root '{}': check directory failed: path is a regular file",
                root_dir.display()
            ),
        ));
    }
    fs::create_dir_all(root_dir).map_err(|err| {
        io_error(root_dir, "create archive directory", &err, "创建归档目录失败")
    })?;

    let target = resolve_absolute_path(&root_dir.join(filename));
    if target.is_dir() {
        return Err(AppError::with_detail(
            ErrorCode::ArchiveIoError,
            "目标归档路径是目录而非文件",
            format!(
                "archive file '{}': check file failed: path is a directory",
                target.display()
            ),
        ));
    }

    let separator = compute_leading_separator(&target)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target)
        .map_err(|err| io_error(&target, "open for append", &err, "打开归档文件失败"))?;
    write_payload(&mut file, &target, separator, content)?;
    Ok(target)
}

fn validate_single_filename(filename: &str) -> Result<(), AppError> {
    let mut components = Path::new(filename).components();
    let is_single_normal = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    );
    if !is_single_normal || filename.contains('/') || filename.contains('\\') {
        return Err(AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "归档文件名不能包含路径分隔符或上级目录引用",
            format!("archive filename '{filename}': validate failed: must be a single file name"),
        ));
    }
    Ok(())
}

fn resolve_absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn compute_leading_separator(target: &Path) -> Result<&'static str, AppError> {
    if !target.exists() {
        return Ok(SEP_NONE);
    }
    let mut file = File::open(target)
        .map_err(|err| io_error(target, "open to probe tail", &err, "读取归档文件末尾失败"))?;
    let len = file
        .metadata()
        .map_err(|err| io_error(target, "read metadata", &err, "读取归档文件元数据失败"))?
        .len();
    if len == 0 {
        return Ok(SEP_NONE);
    }
    let probe_len = usize::try_from(len.min(TAIL_PROBE_BYTES as u64)).unwrap_or(TAIL_PROBE_BYTES);
    let offset = -i64::try_from(probe_len).unwrap_or(TAIL_PROBE_BYTES as i64);
    file.seek(SeekFrom::End(offset))
        .map_err(|err| io_error(target, "seek tail", &err, "定位归档文件末尾失败"))?;
    let mut buf = [0u8; TAIL_PROBE_BYTES];
    file.read_exact(&mut buf[..probe_len])
        .map_err(|err| io_error(target, "read tail", &err, "读取归档文件末尾失败"))?;
    Ok(match &buf[..probe_len] {
        [NEWLINE, NEWLINE] => SEP_NONE,
        [.., NEWLINE] => SEP_SINGLE,
        _ => SEP_DOUBLE,
    })
}

fn write_payload(
    file: &mut File,
    target: &Path,
    separator: &str,
    content: &str,
) -> Result<(), AppError> {
    if !separator.is_empty() {
        file.write_all(separator.as_bytes())
            .map_err(|err| io_error(target, "write separator", &err, "写入归档分隔符失败"))?;
    }
    file.write_all(content.as_bytes())
        .map_err(|err| io_error(target, "write content", &err, "写入归档内容失败"))?;
    if !content.is_empty() && !content.ends_with('\n') {
        file.write_all(SEP_SINGLE.as_bytes())
            .map_err(|err| io_error(target, "write trailing newline", &err, "写入归档换行失败"))?;
    }
    file.flush()
        .map_err(|err| io_error(target, "flush file", &err, "刷新归档文件失败"))
}

fn io_error(path: &Path, operation: &str, err: &std::io::Error, message: &str) -> AppError {
    AppError::with_detail(
        ErrorCode::ArchiveIoError,
        message,
        format!("path '{}': {operation} failed: {err}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

    #[test]
    fn tc_029_append_markdown_creates_dir_writes_utf8_no_bom_and_separates_entries() {
        let temp = TempDir::new().expect("create temp dir");
        let notes_dir = temp.path().join("nested").join("notes");
        assert!(!notes_dir.exists());

        let path1 =
            append_markdown(&notes_dir, "2026-12-17.md", "## 第一条").expect("first append");
        assert!(notes_dir.is_dir());
        assert_eq!(path1, notes_dir.join("2026-12-17.md"));
        let bytes1 = fs::read(&path1).expect("read after first");
        assert!(!bytes1.starts_with(&UTF8_BOM));
        assert_eq!(String::from_utf8(bytes1).expect("valid utf8"), "## 第一条\n");

        let path2 =
            append_markdown(&notes_dir, "2026-12-17.md", "## 第二条\n").expect("second append");
        assert_eq!(path2, path1);
        let bytes2 = fs::read(&path2).expect("read after second");
        assert!(!bytes2.starts_with(&UTF8_BOM));
        assert_eq!(
            String::from_utf8(bytes2).expect("valid utf8"),
            "## 第一条\n\n## 第二条\n"
        );

        // Existing file without trailing newline gets \n\n; already ending with \n\n gets none.
        let no_nl = notes_dir.join("no-nl.md");
        fs::write(&no_nl, "bare").expect("seed no newline");
        append_markdown(&notes_dir, "no-nl.md", "next").expect("append after bare");
        assert_eq!(fs::read_to_string(&no_nl).expect("read"), "bare\n\nnext\n");

        let two_nl = notes_dir.join("two-nl.md");
        fs::write(&two_nl, "spaced\n\n").expect("seed double newline");
        append_markdown(&notes_dir, "two-nl.md", "next").expect("append after two nl");
        assert_eq!(
            fs::read_to_string(&two_nl).expect("read"),
            "spaced\n\nnext\n"
        );
    }

    #[test]
    fn tc_030_append_markdown_returns_archive_io_error_when_root_is_regular_file() {
        let temp = TempDir::new().expect("create temp dir");
        let blocking_file = temp.path().join("not-a-dir");
        fs::write(&blocking_file, b"occupied").expect("create regular file");

        let err = append_markdown(&blocking_file, "2026-12-17.md", "body")
            .expect_err("must reject regular file root");
        assert_eq!(err.code, ErrorCode::ArchiveIoError);
        assert!(err
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("regular file")));

        let escape_err = append_markdown(temp.path(), "../escape.md", "body")
            .expect_err("must reject path traversal filename");
        assert_eq!(escape_err.code, ErrorCode::ConfigInvalid);
    }
}
