//! @brief Background worker processing raw mouse/keyboard events off the Win32 hook thread.

use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Local, SecondsFormat};
use serde::Serialize;
use uuid::Uuid;

use crate::archive::SelectionContext;
use crate::selection::clipboard::capture_via_clipboard;
use crate::selection::filter::{
    is_blacklisted, is_ignored_window_context, should_trigger_selection, DragCandidate, HitTestKind,
};
use crate::selection::hook::RawInputEvent;
use crate::selection::uia::{inspect_point, DragHitCheck, UiaOutcome, UiaReader};

/// @brief Reason emitted when the user attempts to dismiss a visible overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    OutsideClick,
    Escape,
}

/// @brief Physical-pixel bounding rectangle of the overlay window for outside-click checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysicalRect {
    /// @brief Return whether `(px, py)` lies inside this rectangle (inclusive of top-left).
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }
}

/// @brief Snapshot of runtime guard state read by the selection worker.
#[derive(Debug, Clone)]
pub struct WorkerSnapshot {
    pub is_paused: bool,
    pub blacklist: Vec<String>,
    pub self_pid: u32,
    pub self_hwnds: Vec<isize>,
    pub overlay_dismiss_rect: Option<PhysicalRect>,
    pub drawer_dismiss_rect: Option<PhysicalRect>,
}

/// @brief Host callbacks bridging the selection worker to Tauri state and windows.
pub trait SelectionHost: Send + Sync + 'static {
    fn snapshot(&self) -> WorkerSnapshot;
    fn on_selection(&self, selection: SelectionContext);
    fn on_request_close(&self, reason: CloseReason);
    fn on_drawer_outside_click(&self);
}

const TYPING_COOLDOWN: Duration = Duration::from_millis(700);
const MAX_DRAG_DURATION: Duration = Duration::from_secs(8);
const EMPTY_LINE_COPY_MAX_DY_LOGICAL_PX: f64 = 10.0;
const EMPTY_LINE_COPY_MAX_DX_LOGICAL_PX: f64 = 18.0;
const AUTO_SELECT_PATH_MAX_DX_LOGICAL_PX: f64 = 14.0;
const AUTO_SELECT_PATH_MAX_DY_LOGICAL_PX: f64 = 10.0;

#[derive(Debug, Clone)]
struct PendingDown {
    x: i32,
    y: i32,
    top_hwnd: isize,
    window_class: String,
    hit_test: HitTestKind,
    down_at: Instant,
    started_in_typing_cooldown: bool,
    saw_key_during_drag: bool,
    pre_down_selection: Option<String>,
}

/// @brief Spawn the dedicated `selection_worker` thread consuming raw hook events.
pub fn spawn_worker(rx: Receiver<RawInputEvent>, host: Arc<dyn SelectionHost>) {
    let _ = thread::Builder::new()
        .name("selask-selection-worker".to_string())
        .spawn(move || run_worker_loop(rx, host));
}

fn run_worker_loop(rx: Receiver<RawInputEvent>, host: Arc<dyn SelectionHost>) {
    let uia = UiaReader::new();
    let mut pending_down: Option<PendingDown> = None;
    let mut last_key_at: Option<Instant> = None;

    for event in rx {
        match event {
            RawInputEvent::MouseDown { x, y } => {
                let snap = host.snapshot();
                if let Some(rect) = snap.overlay_dismiss_rect {
                    if !rect.contains(x, y) {
                        host.on_request_close(CloseReason::OutsideClick);
                    }
                }
                if let Some(rect) = snap.drawer_dismiss_rect {
                    if !rect.contains(x, y) {
                        host.on_drawer_outside_click();
                    }
                }
            }
            RawInputEvent::EscapePressed => {
                let snap = host.snapshot();
                if snap.overlay_dismiss_rect.is_some() {
                    host.on_request_close(CloseReason::Escape);
                }
            }
            RawInputEvent::KeyActivity => {
                last_key_at = Some(Instant::now());
                if let Some(ref mut down) = pending_down {
                    down.saw_key_during_drag = true;
                }
            }
            RawInputEvent::LeftDown { x, y } => {
                let meta = inspect_point(x, y);
                let in_cooldown = last_key_at.is_some_and(|t| t.elapsed() < TYPING_COOLDOWN);
                let snap = host.snapshot();
                let should_probe_pre_selection = !in_cooldown
                    && !snap.is_paused
                    && meta.hit_test == HitTestKind::Client
                    && !(snap.self_pid != 0 && meta.pid == snap.self_pid)
                    && !snap.self_hwnds.contains(&meta.top_hwnd)
                    && !is_ignored_window_context(
                        &meta.top_window_class,
                        &meta.window_class,
                        &meta.window_class,
                        &meta.focused_class,
                    )
                    && !is_blacklisted(&meta.process_name, &snap.blacklist);
                let pre_down_selection = if should_probe_pre_selection {
                    match uia.capture_focused_selection(None) {
                        UiaOutcome::Text(found) => Some(found),
                        _ => None,
                    }
                } else {
                    None
                };
                pending_down = Some(PendingDown {
                    x,
                    y,
                    top_hwnd: meta.top_hwnd,
                    window_class: meta.window_class,
                    hit_test: meta.hit_test,
                    down_at: Instant::now(),
                    started_in_typing_cooldown: in_cooldown,
                    saw_key_during_drag: false,
                    pre_down_selection,
                });
            }
            RawInputEvent::LeftUp {
                x,
                y,
                ctrl,
                alt,
                win,
            } => {
                let Some(down) = pending_down.take() else {
                    continue;
                };
                if down.started_in_typing_cooldown
                    || down.saw_key_during_drag
                    || down.down_at.elapsed() > MAX_DRAG_DURATION
                    || last_key_at.is_some_and(|t| t.elapsed() < TYPING_COOLDOWN)
                {
                    continue;
                }
                handle_left_up(down, (x, y), (ctrl, alt, win), &uia, &*host);
            }
        }
    }
    crate::log_info!("selection", "selection worker exited");
}

fn handle_left_up(
    down: PendingDown,
    up: (i32, i32),
    mods: (bool, bool, bool),
    uia: &UiaReader,
    host: &dyn SelectionHost,
) {
    let snap = host.snapshot();
    if snap.is_paused {
        return;
    }
    let meta = inspect_point(up.0, up.1);
    let candidate = DragCandidate {
        is_paused: snap.is_paused,
        ctrl_down: mods.0,
        alt_down: mods.1,
        win_down: mods.2,
        down_x: down.x,
        down_y: down.y,
        up_x: up.0,
        up_y: up.1,
        scale_factor: meta.scale_factor,
        hit_test: down.hit_test,
        down_top_hwnd: down.top_hwnd,
        up_top_hwnd: meta.top_hwnd,
        foreground_pid: meta.pid,
        self_pid: snap.self_pid,
        self_hwnds: snap.self_hwnds,
        top_window_class: meta.top_window_class,
        down_window_class: down.window_class,
        window_class: meta.window_class.clone(),
        focused_class: meta.focused_class.clone(),
        process_name: meta.process_name.clone(),
        blacklist: snap.blacklist,
    };
    if should_trigger_selection(&candidate).is_err() {
        return;
    }
    let text = match uia.capture_focused_selection(Some(DragHitCheck {
        down: (down.x, down.y),
        up,
        scale_factor: meta.scale_factor,
    })) {
        UiaOutcome::Password | UiaOutcome::Empty => return,
        UiaOutcome::Text(found) => found,
        UiaOutcome::Unavailable => match capture_via_clipboard() {
            Some(found)
                if !is_likely_empty_line_copy(&found, (down.x, down.y), up, meta.scale_factor) =>
            {
                found
            }
            _ => return,
        },
    };
    if text.trim().is_empty() {
        return;
    }
    if is_unchanged_pre_selection(down.pre_down_selection.as_deref(), &text) {
        return;
    }
    if is_likely_auto_selected_path(
        &text,
        (down.x, down.y),
        up,
        meta.scale_factor,
        &meta.window_class,
        &meta.focused_class,
    ) {
        return;
    }
    host.on_selection(SelectionContext {
        selection_id: Uuid::new_v4().to_string(),
        text,
        source_app: meta.process_name,
        window_title: meta.window_title,
        source_url: None,
        anchor_x: up.0,
        anchor_y: up.1,
        captured_at: Local::now().to_rfc3339_opts(SecondsFormat::Secs, false),
    });
}

fn is_unchanged_pre_selection(pre_down: Option<&str>, captured: &str) -> bool {
    match pre_down {
        Some(prev) => prev.trim() == captured.trim(),
        None => false,
    }
}

fn is_likely_auto_selected_path(
    text: &str,
    down: (i32, i32),
    up: (i32, i32),
    scale_factor: f64,
    window_class: &str,
    focused_class: &str,
) -> bool {
    let in_edit = window_class.eq_ignore_ascii_case("Edit")
        || focused_class.eq_ignore_ascii_case("Edit");
    if !in_edit {
        return false;
    }
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let dx = f64::from((up.0 - down.0).abs());
    let dy = f64::from((up.1 - down.1).abs());
    if dx >= AUTO_SELECT_PATH_MAX_DX_LOGICAL_PX * scale
        || dy >= AUTO_SELECT_PATH_MAX_DY_LOGICAL_PX * scale
    {
        return false;
    }
    looks_like_file_path(text)
}

fn looks_like_file_path(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    let is_unc = trimmed.starts_with(r"\\") && trimmed.len() >= 4;
    let is_unix_abs = trimmed.starts_with('/') && trimmed.len() >= 4 && !trimmed.starts_with("//");
    is_windows_drive || is_unc || is_unix_abs
}

fn is_likely_empty_line_copy(
    text: &str,
    down: (i32, i32),
    up: (i32, i32),
    scale_factor: f64,
) -> bool {
    if !text.ends_with('\n') {
        return false;
    }
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let dx = f64::from((up.0 - down.0).abs());
    let dy = f64::from((up.1 - down.1).abs());
    dy < EMPTY_LINE_COPY_MAX_DY_LOGICAL_PX * scale && dx < EMPTY_LINE_COPY_MAX_DX_LOGICAL_PX * scale
}

#[cfg(test)]
mod tests {
    use super::{
        is_likely_auto_selected_path, is_likely_empty_line_copy, is_unchanged_pre_selection,
    };

    #[test]
    fn suppresses_short_jitter_whole_line_copy_while_allowing_real_selections() {
        assert!(is_likely_empty_line_copy(
            "const x = 1;\r\n",
            (100, 200),
            (110, 202),
            1.0
        ));
        assert!(is_likely_empty_line_copy(
            "let s = \"hi\";\n",
            (100, 200),
            (120, 205),
            1.5
        ));
        assert!(!is_likely_empty_line_copy(
            "hello world",
            (100, 200),
            (110, 202),
            1.0
        ));
        assert!(!is_likely_empty_line_copy(
            "selected line\r\n",
            (100, 200),
            (180, 202),
            1.0
        ));
        assert!(!is_likely_empty_line_copy(
            "line 1\r\nline 2\r\n",
            (100, 200),
            (105, 240),
            1.0
        ));
    }

    #[test]
    fn suppresses_address_bar_click_jitter_auto_selected_paths_and_stale_selections() {
        // Tiny click-jitter in an Edit address bar that auto-selected a Windows/UNC path.
        assert!(is_likely_auto_selected_path(
            r"F:\Dev\Vibe Coding\SelAsk",
            (200, 50),
            (208, 52),
            1.0,
            "Edit",
            "Edit"
        ));
        assert!(is_likely_auto_selected_path(
            r"\\fileserver\docs\notes",
            (200, 50),
            (214, 52),
            1.5,
            "Edit",
            "Edit"
        ));

        // Wide intentional drag in Edit (>= 14 logical px) is still allowed.
        assert!(!is_likely_auto_selected_path(
            r"F:\Dev\Vibe Coding\SelAsk",
            (200, 50),
            (320, 50),
            1.0,
            "Edit",
            "Edit"
        ));

        // Normal prose in Edit or a path rendered inside a browser article is allowed.
        assert!(!is_likely_auto_selected_path(
            "hello world",
            (200, 50),
            (208, 52),
            1.0,
            "Edit",
            "Edit"
        ));
        assert!(!is_likely_auto_selected_path(
            r"C:\Windows\System32",
            (200, 50),
            (208, 52),
            1.0,
            "Chrome_RenderWidgetHostHWND",
            "Chrome_RenderWidgetHostHWND"
        ));

        // Pre-existing unchanged selection is suppressed; changed or fresh selection is allowed.
        assert!(is_unchanged_pre_selection(
            Some(r"F:\Dev\SelAsk"),
            r"F:\Dev\SelAsk"
        ));
        assert!(!is_unchanged_pre_selection(
            Some(r"F:\Dev\SelAsk"),
            "different text"
        ));
        assert!(!is_unchanged_pre_selection(None, "fresh text"));
    }
}
