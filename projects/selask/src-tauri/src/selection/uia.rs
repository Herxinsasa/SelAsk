//! @brief Windows UI Automation selection reader and foreground window inspector.

use crate::selection::filter::HitTestKind;

/// @brief Standard Windows 100% scaling DPI baseline.
#[cfg(windows)]
const BASE_DPI: f64 = 96.0;
/// @brief Short timeout for `WM_NCHITTEST` so hung windows never block the selection worker.
#[cfg(windows)]
const HIT_TEST_TIMEOUT_MS: u32 = 50;
/// @brief Maximum UTF-16 buffer length for window titles, class names, and executable paths.
#[cfg(windows)]
const MAX_WIN_TEXT_LEN: usize = 512;

/// @brief Metadata collected from a window under a physical screen coordinate.
#[derive(Debug, Clone)]
pub struct WindowMeta {
    pub top_hwnd: isize,
    pub pid: u32,
    pub process_name: String,
    pub window_title: String,
    pub top_window_class: String,
    pub window_class: String,
    pub focused_class: String,
    pub hit_test: HitTestKind,
    pub scale_factor: f64,
}

/// @brief Drag endpoints and DPI scale used to verify the drag occurred within the focused UIA element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragHitCheck {
    pub down: (i32, i32),
    pub up: (i32, i32),
    pub scale_factor: f64,
}

/// @brief Result of querying the currently focused element via Windows UI Automation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiaOutcome {
    Password,
    Empty,
    Text(String),
    Unavailable,
}

/// @brief Inspect the window at physical screen coordinates `(x, y)`.
pub fn inspect_point(x: i32, y: i32) -> WindowMeta {
    #[cfg(windows)]
    {
        win_impl::inspect_point(x, y)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        WindowMeta {
            top_hwnd: 0,
            pid: 0,
            process_name: String::new(),
            window_title: String::new(),
            top_window_class: String::new(),
            window_class: String::new(),
            focused_class: String::new(),
            hit_test: HitTestKind::Other,
            scale_factor: 1.0,
        }
    }
}

/// @brief Thread-bound UI Automation client initialized on the selection worker thread.
pub struct UiaReader {
    #[cfg(windows)]
    inner: Option<win_impl::UiaState>,
}

impl UiaReader {
    /// @brief Initialize COM (MTA) and create `CUIAutomation` on the calling worker thread.
    pub fn new() -> Self {
        #[cfg(windows)]
        {
            Self {
                inner: win_impl::UiaState::new(),
            }
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }

    /// @brief Read selected text from the focused UIA element, rejecting password fields and off-element drags.
    pub fn capture_focused_selection(&self, drag_check: Option<DragHitCheck>) -> UiaOutcome {
        #[cfg(windows)]
        {
            match &self.inner {
                Some(state) => state.capture(drag_check),
                None => UiaOutcome::Unavailable,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = drag_check;
            UiaOutcome::Unavailable
        }
    }
}

/// @brief Check whether either drag endpoint falls within `bounds` expanded by `margin_px`.
/// Returns `true` when `bounds` is empty/degenerate (some custom providers report zero rects).
pub fn drag_hits_bounds(
    down: (i32, i32),
    up: (i32, i32),
    bounds: (i32, i32, i32, i32),
    margin_px: i32,
) -> bool {
    let (left, top, right, bottom) = bounds;
    if right <= left || bottom <= top {
        return true;
    }
    let m = margin_px.max(0);
    let min_x = left.saturating_sub(m);
    let max_x = right.saturating_add(m);
    let min_y = top.saturating_sub(m);
    let max_y = bottom.saturating_add(m);
    let hit = |pt: (i32, i32)| pt.0 >= min_x && pt.0 <= max_x && pt.1 >= min_y && pt.1 <= max_y;
    hit(down) || hit(up)
}

impl Default for UiaReader {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
mod win_impl {
    use std::mem::size_of;
    use std::path::Path;

    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetGUIThreadInfo, GetWindowTextW, GetWindowThreadProcessId,
        SendMessageTimeoutW, WindowFromPoint, GA_ROOT, GUITHREADINFO, HTBOTTOM, HTBOTTOMLEFT,
        HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
        HTTRANSPARENT, SMTO_ABORTIFHUNG, WM_NCHITTEST,
    };

    use super::{
        drag_hits_bounds, DragHitCheck, HitTestKind, UiaOutcome, WindowMeta, BASE_DPI,
        HIT_TEST_TIMEOUT_MS, MAX_WIN_TEXT_LEN,
    };

    const FOCUSED_BOUNDS_MARGIN_LOGICAL_PX: f64 = 16.0;

    pub struct UiaState {
        automation: Option<IUIAutomation>,
        com_initialized: bool,
    }

    impl UiaState {
        pub fn new() -> Option<Self> {
            // SAFETY: Initializes COM once for this dedicated worker thread.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let com_initialized = hr.is_ok();
            if !com_initialized {
                crate::log_warn!("selection", "com initialize failed for uia worker: {hr:?}");
            }
            // SAFETY: Standard in-process COM instantiation of `CUIAutomation`.
            match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
                Ok(automation) => Some(Self {
                    automation: Some(automation),
                    com_initialized,
                }),
                Err(err) => {
                    if com_initialized {
                        // SAFETY: Balances the successful `CoInitializeEx` on this thread.
                        unsafe { CoUninitialize() };
                    }
                    crate::log_warn!("selection", "failed to create uiautomation instance: {err}");
                    None
                }
            }
        }

        pub fn capture(&self, drag_check: Option<DragHitCheck>) -> UiaOutcome {
            let Some(automation) = &self.automation else {
                return UiaOutcome::Unavailable;
            };
            // SAFETY: Invokes read-only UIA queries on the thread-owned automation instance.
            let Ok(element) = (unsafe { automation.GetFocusedElement() }) else {
                return UiaOutcome::Unavailable;
            };
            if matches!(unsafe { element.CurrentIsPassword() }, Ok(flag) if flag.as_bool()) {
                return UiaOutcome::Password;
            }
            let Ok(pattern) =
                (unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) })
            else {
                return UiaOutcome::Unavailable;
            };
            if let Some(check) = drag_check {
                if let Ok(rect) = unsafe { element.CurrentBoundingRectangle() } {
                    let scale = if check.scale_factor.is_finite() && check.scale_factor > 0.0 {
                        check.scale_factor
                    } else {
                        1.0
                    };
                    let margin = (FOCUSED_BOUNDS_MARGIN_LOGICAL_PX * scale).round() as i32;
                    if !drag_hits_bounds(
                        check.down,
                        check.up,
                        (rect.left, rect.top, rect.right, rect.bottom),
                        margin,
                    ) {
                        return UiaOutcome::Empty;
                    }
                }
            }
            let Ok(ranges) = (unsafe { pattern.GetSelection() }) else {
                return UiaOutcome::Unavailable;
            };
            let Ok(count) = (unsafe { ranges.Length() }) else {
                return UiaOutcome::Empty;
            };
            if count <= 0 {
                return UiaOutcome::Empty;
            }
            const MAX_UIA_SELECTION_CHARS: i32 = 4096;
            let mut combined = String::new();
            for idx in 0..count {
                if let Ok(range) = unsafe { ranges.GetElement(idx) } {
                    if let Ok(bstr) = unsafe { range.GetText(MAX_UIA_SELECTION_CHARS) } {
                        combined.push_str(&bstr.to_string());
                    }
                }
            }
            if combined.trim().is_empty() {
                UiaOutcome::Empty
            } else {
                UiaOutcome::Text(combined)
            }
        }
    }

    impl Drop for UiaState {
        fn drop(&mut self) {
            // Release COM interface pointer strictly before calling `CoUninitialize`.
            self.automation.take();
            if self.com_initialized {
                // SAFETY: Matches a successful `CoInitializeEx` on the same worker thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    pub fn inspect_point(x: i32, y: i32) -> WindowMeta {
        // SAFETY: Read-only Win32 point-to-window query.
        let hwnd = unsafe { WindowFromPoint(POINT { x, y }) };
        let top = if hwnd.0.is_null() {
            hwnd
        } else {
            let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
            if root.0.is_null() { hwnd } else { root }
        };
        let mut pid = 0u32;
        let thread_id = if top.0.is_null() {
            0
        } else {
            unsafe { GetWindowThreadProcessId(top, Some(&mut pid)) }
        };
        let scale_factor = read_scale_factor(top);
        let hit_test = query_hit_test(hwnd, top, x, y);
        let focused_class = read_focused_class(thread_id);
        WindowMeta {
            top_hwnd: top.0 as isize,
            pid,
            process_name: read_process_name(pid),
            window_title: read_window_title(top),
            top_window_class: read_class_name(top),
            window_class: read_class_name(hwnd),
            focused_class,
            hit_test,
            scale_factor,
        }
    }

    fn query_hit_test(hwnd: HWND, top: HWND, x: i32, y: i32) -> HitTestKind {
        if hwnd.0.is_null() {
            return HitTestKind::Other;
        }
        let packed = ((y as u16 as u32) << 16) | (x as u16 as u32);
        let mut result = send_hit_test(hwnd, packed);
        if result.map(|code| code as i32) == Some(HTTRANSPARENT)
            && top.0 != hwnd.0
            && !top.0.is_null()
        {
            result = send_hit_test(top, packed);
        }
        match result.map(|code| code as u32) {
            Some(HTCLIENT) => HitTestKind::Client,
            Some(HTCAPTION) => HitTestKind::Caption,
            Some(
                HTLEFT | HTRIGHT | HTTOP | HTTOPLEFT | HTTOPRIGHT | HTBOTTOM | HTBOTTOMLEFT
                | HTBOTTOMRIGHT,
            ) => HitTestKind::Border,
            _ => HitTestKind::Other,
        }
    }

    fn send_hit_test(hwnd: HWND, packed: u32) -> Option<usize> {
        let mut result = 0usize;
        // SAFETY: `SMTO_ABORTIFHUNG` with 50ms timeout avoids blocking on unresponsive windows.
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_NCHITTEST,
                WPARAM(0),
                LPARAM(packed as isize),
                SMTO_ABORTIFHUNG,
                HIT_TEST_TIMEOUT_MS,
                Some(&mut result),
            )
        };
        if sent.0 == 0 {
            None
        } else {
            Some(result)
        }
    }

    fn read_scale_factor(hwnd: HWND) -> f64 {
        if hwnd.0.is_null() {
            return 1.0;
        }
        // SAFETY: Read-only DPI lookup; returns 0 on error.
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            f64::from(dpi) / BASE_DPI
        }
    }

    fn read_focused_class(thread_id: u32) -> String {
        if thread_id == 0 {
            return String::new();
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `cbSize` is initialized before calling `GetGUIThreadInfo`.
        if unsafe { GetGUIThreadInfo(thread_id, &mut info) }.is_ok() && !info.hwndFocus.0.is_null()
        {
            return read_class_name(info.hwndFocus);
        }
        String::new()
    }

    fn read_window_title(hwnd: HWND) -> String {
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut buf = [0u16; MAX_WIN_TEXT_LEN];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_class_name(hwnd: HWND) -> String {
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut buf = [0u16; MAX_WIN_TEXT_LEN];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_process_name(pid: u32) -> String {
        if pid == 0 {
            return String::new();
        }
        // SAFETY: Opens process with minimal read-only query rights and closes immediately.
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return String::new();
        };
        let mut buf = [0u16; MAX_WIN_TEXT_LEN];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut len)
                .is_ok()
        };
        let _ = unsafe { CloseHandle(handle) };
        if !ok || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::drag_hits_bounds;

    #[test]
    fn checks_drag_endpoints_against_focused_element_bounds() {
        let edit_bounds = (100, 40, 500, 70);
        // Drag inside focused Edit box hits.
        assert!(drag_hits_bounds((120, 55), (260, 55), edit_bounds, 16));
        // Drag starts inside Edit box and releases past right edge still hits.
        assert!(drag_hits_bounds((480, 55), (560, 55), edit_bounds, 16));
        // Drag inside margin tolerance hits.
        assert!(drag_hits_bounds((120, 82), (200, 82), edit_bounds, 16));
        // Drag in file list far below address bar misses (prevents phantom capture).
        assert!(!drag_hits_bounds((180, 220), (240, 225), edit_bounds, 16));
        // Degenerate zero bounds fail-open so custom WebViews without rects keep working.
        assert!(drag_hits_bounds((180, 220), (240, 225), (0, 0, 0, 0), 16));
    }
}
