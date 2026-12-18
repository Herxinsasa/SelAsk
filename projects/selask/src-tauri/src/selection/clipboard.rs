//! @brief Windows clipboard helpers: text copy and best-effort multi-format snapshot fallback.

use crate::error::{AppError, ErrorCode};

/// @brief Retry attempts when opening the Windows clipboard held briefly by another process.
#[cfg(windows)]
const CLIPBOARD_OPEN_RETRIES: usize = 4;
/// @brief Delay between clipboard open retries in milliseconds.
#[cfg(windows)]
const CLIPBOARD_RETRY_MS: u64 = 10;
/// @brief Maximum time waited for the clipboard sequence number to increment after `Ctrl+C`.
#[cfg(windows)]
const COPY_POLL_LIMIT_MS: u64 = 120;
/// @brief Interval between sequence number polls in milliseconds.
#[cfg(windows)]
const COPY_POLL_STEP_MS: u64 = 12;

/// @brief Write UTF-16 text (`CF_UNICODETEXT`) to the system clipboard without requiring window focus.
pub fn write_clipboard_text(text: &str) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        win_impl::write_unicode_text(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err(AppError::new(
            ErrorCode::SystemError,
            "当前平台不支持系统剪贴板写入",
        ))
    }
}

/// @brief Fallback selection capture: snapshot clipboard, send `Ctrl+C`, read text, then restore.
pub fn capture_via_clipboard() -> Option<String> {
    #[cfg(windows)]
    {
        win_impl::capture_with_snapshot()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win_impl {
    use std::mem::size_of;
    use std::ptr::copy_nonoverlapping;
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::core::w;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_TEXT, CF_UNICODETEXT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_C, VK_CONTROL,
    };

    use super::{
        AppError, ErrorCode, CLIPBOARD_OPEN_RETRIES, CLIPBOARD_RETRY_MS, COPY_POLL_LIMIT_MS,
        COPY_POLL_STEP_MS,
    };

    struct ClipboardGuard;

    impl ClipboardGuard {
        fn open() -> Result<Self, AppError> {
            for attempt in 0..CLIPBOARD_OPEN_RETRIES {
                // SAFETY: `OpenClipboard(None)` associates the clipboard with the current task.
                let opened = unsafe { OpenClipboard(None) };
                if opened.is_ok() {
                    return Ok(Self);
                }
                if attempt + 1 < CLIPBOARD_OPEN_RETRIES {
                    thread::sleep(Duration::from_millis(CLIPBOARD_RETRY_MS));
                }
            }
            Err(AppError::new(
                ErrorCode::SystemError,
                "无法访问系统剪贴板（可能正被其他应用占用）",
            ))
        }
    }

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            // SAFETY: Paired with a successful `OpenClipboard` in `ClipboardGuard::open`.
            let _ = unsafe { CloseClipboard() };
        }
    }

    struct ClipboardSnapshot {
        entries: Vec<(u32, Vec<u8>)>,
    }

    pub fn write_unicode_text(text: &str) -> Result<(), AppError> {
        let _guard = ClipboardGuard::open()?;
        // SAFETY: Clipboard is exclusively open by `_guard`.
        unsafe { EmptyClipboard() }.map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "清空剪贴板失败",
                format!("empty clipboard failed: {err}"),
            )
        })?;
        let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = utf16.len() * size_of::<u16>();
        let raw_bytes = unsafe { std::slice::from_raw_parts(utf16.as_ptr().cast::<u8>(), byte_len) };
        set_global_format(u32::from(CF_UNICODETEXT.0), raw_bytes)
    }

    pub fn capture_with_snapshot() -> Option<String> {
        let snapshot = take_snapshot();
        // SAFETY: Sequence number query does not require owning the clipboard.
        let before_seq = unsafe { GetClipboardSequenceNumber() };
        send_ctrl_c();

        let deadline = Instant::now() + Duration::from_millis(COPY_POLL_LIMIT_MS);
        let mut changed = false;
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(COPY_POLL_STEP_MS));
            // SAFETY: Read-only sequence number check.
            if unsafe { GetClipboardSequenceNumber() } != before_seq {
                changed = true;
                break;
            }
        }
        if !changed {
            return None;
        }
        let captured = read_unicode_text();
        if let Some(snap) = snapshot.as_ref() {
            restore_snapshot(snap);
        }
        captured
    }

    fn take_snapshot() -> Option<ClipboardSnapshot> {
        let _guard = ClipboardGuard::open().ok()?;
        let mut entries = Vec::new();
        let html_fmt = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
        let allowed = [
            u32::from(CF_UNICODETEXT.0),
            u32::from(CF_TEXT.0),
            u32::from(CF_DIB.0),
            u32::from(CF_HDROP.0),
            html_fmt,
        ];
        let mut fmt = 0u32;
        loop {
            // SAFETY: Clipboard is open via `_guard`.
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            if !allowed.contains(&fmt) {
                continue;
            }
            if let Some(bytes) = read_format_bytes(fmt) {
                entries.push((fmt, bytes));
            }
        }
        Some(ClipboardSnapshot { entries })
    }

    fn restore_snapshot(snapshot: &ClipboardSnapshot) {
        let Ok(_guard) = ClipboardGuard::open() else {
            crate::log_warn!("selection", "failed to reopen clipboard for snapshot restore");
            return;
        };
        // SAFETY: Clipboard is open via `_guard`.
        if unsafe { EmptyClipboard() }.is_err() {
            return;
        }
        for (fmt, bytes) in &snapshot.entries {
            if let Err(err) = set_global_format(*fmt, bytes) {
                crate::log_warn!("selection", "failed to restore clipboard format {fmt}: {err}");
            }
        }
    }

    fn read_unicode_text() -> Option<String> {
        let _guard = ClipboardGuard::open().ok()?;
        let bytes = read_format_bytes(u32::from(CF_UNICODETEXT.0))?;
        let u16_len = bytes.len() / size_of::<u16>();
        let mut units = Vec::with_capacity(u16_len);
        for chunk in bytes.chunks_exact(size_of::<u16>()) {
            let code = u16::from_le_bytes([chunk[0], chunk[1]]);
            if code == 0 {
                break;
            }
            units.push(code);
        }
        String::from_utf16(&units).ok()
    }

    fn read_format_bytes(format: u32) -> Option<Vec<u8>> {
        // SAFETY: Clipboard is open; delayed-render formats return null/error and are skipped.
        let handle = unsafe { GetClipboardData(format) }.ok()?;
        if handle.is_invalid() || handle.0.is_null() {
            crate::log_warn!("selection", "skipped delayed-render clipboard format {format}");
            return None;
        }
        let hglobal = HGLOBAL(handle.0);
        // SAFETY: Caller only reads `len` bytes while `GlobalLock` is held.
        let len = unsafe { GlobalSize(hglobal) };
        if len == 0 {
            return None;
        }
        let ptr = unsafe { GlobalLock(hglobal) };
        if ptr.is_null() {
            return None;
        }
        let mut out = vec![0u8; len];
        // SAFETY: Source and destination are non-overlapping and valid for `len` bytes.
        unsafe {
            copy_nonoverlapping(ptr.cast::<u8>(), out.as_mut_ptr(), len);
            let _ = GlobalUnlock(hglobal);
        }
        Some(out)
    }

    fn set_global_format(format: u32, bytes: &[u8]) -> Result<(), AppError> {
        // SAFETY: Allocates movable memory owned by the OS once `SetClipboardData` succeeds.
        let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "分配剪贴板内存失败",
                format!("global alloc failed: {err}"),
            )
        })?;
        let ptr = unsafe { GlobalLock(hglobal) };
        if ptr.is_null() {
            let _ = unsafe { GlobalFree(Some(hglobal)) };
            return Err(AppError::new(ErrorCode::SystemError, "锁定剪贴板内存失败"));
        }
        // SAFETY: `hglobal` was allocated with `bytes.len()` bytes.
        unsafe {
            copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
            let _ = GlobalUnlock(hglobal);
        }
        let handle = HANDLE(hglobal.0);
        if let Err(err) = unsafe { SetClipboardData(format, Some(handle)) } {
            let _ = unsafe { GlobalFree(Some(hglobal)) };
            return Err(AppError::with_detail(
                ErrorCode::SystemError,
                "写入剪贴板数据失败",
                format!("set clipboard data failed: {err}"),
            ));
        }
        Ok(())
    }

    fn send_ctrl_c() {
        let inputs = [
            key_input(VK_CONTROL, false),
            key_input(VK_C, false),
            key_input(VK_C, true),
            key_input(VK_CONTROL, true),
        ];
        // SAFETY: All four `INPUT` entries are fully initialized keyboard events.
        let _ = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    }

    fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
}
