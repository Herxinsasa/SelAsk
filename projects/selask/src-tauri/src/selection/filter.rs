//! @brief Pure anti-false-trigger filter for left-drag text selection (zero Win32 dependency).

/// @brief Minimum logical-pixel drag distance required before treating a release as text selection.
pub const MIN_DRAG_LOGICAL_PX: f64 = 6.0;
/// @brief Top-level dialog window classes where auto-selection must never trigger (e.g. Windows file dialogs).
const IGNORED_TOP_WINDOW_CLASSES: &[&str] = &["#32770"];
/// @brief Shell desktop and IME candidate window classes ignored whether hovered or focused.
const IGNORED_SHELL_OR_IME_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "SysListView32",
    "IME",
    "MSCTFIME UI",
    "CiceroUIWndFrame",
    "SoPY_Comp",
    "SoPY_Status",
    "Microsoft.IME.UIManager.CandidateWindow.Host",
];
/// @brief Non-reading navigation/chrome control classes ignored when directly under the drag endpoints.
const IGNORED_CONTROL_CLASSES: &[&str] = &[
    "DirectUIHWND",
    "SysTreeView32",
    "ToolbarWindow32",
    "Breadcrumb Parent",
    "Address Band Root",
    "ScrollBar",
    "Button",
    "SysHeader32",
];
/// @brief Epsilon for floating-point distance comparisons.
const DISTANCE_EPSILON: f64 = 1e-6;

/// @brief Normalized hit-test category recorded on mouse-down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTestKind {
    Client,
    Caption,
    Border,
    Other,
}

/// @brief Reason why a candidate mouse drag was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    Paused,
    ModifierHeld,
    SelfWindow,
    DistanceTooShort,
    NonClientDrag,
    CrossWindowDrag,
    IgnoredWindowClass,
    BlacklistedProcess,
}

/// @brief Snapshot of a completed left-mouse drag gesture evaluated by `should_trigger_selection`.
#[derive(Debug, Clone)]
pub struct DragCandidate {
    pub is_paused: bool,
    pub ctrl_down: bool,
    pub alt_down: bool,
    pub win_down: bool,
    pub down_x: i32,
    pub down_y: i32,
    pub up_x: i32,
    pub up_y: i32,
    pub scale_factor: f64,
    pub hit_test: HitTestKind,
    pub down_top_hwnd: isize,
    pub up_top_hwnd: isize,
    pub foreground_pid: u32,
    pub self_pid: u32,
    pub self_hwnds: Vec<isize>,
    pub top_window_class: String,
    pub down_window_class: String,
    pub window_class: String,
    pub focused_class: String,
    pub process_name: String,
    pub blacklist: Vec<String>,
}

/// @brief Evaluate whether a completed drag gesture should trigger text capture.
pub fn should_trigger_selection(candidate: &DragCandidate) -> Result<(), RejectReason> {
    if candidate.is_paused {
        return Err(RejectReason::Paused);
    }
    if candidate.ctrl_down || candidate.alt_down || candidate.win_down {
        return Err(RejectReason::ModifierHeld);
    }
    if is_self_window(candidate) {
        return Err(RejectReason::SelfWindow);
    }
    if candidate.hit_test != HitTestKind::Client {
        return Err(RejectReason::NonClientDrag);
    }
    if candidate.down_top_hwnd != candidate.up_top_hwnd {
        return Err(RejectReason::CrossWindowDrag);
    }
    if !meets_drag_distance(candidate) {
        return Err(RejectReason::DistanceTooShort);
    }
    if is_ignored_window_context(
        &candidate.top_window_class,
        &candidate.down_window_class,
        &candidate.window_class,
        &candidate.focused_class,
    ) {
        return Err(RejectReason::IgnoredWindowClass);
    }
    if is_blacklisted(&candidate.process_name, &candidate.blacklist) {
        return Err(RejectReason::BlacklistedProcess);
    }
    Ok(())
}

fn is_self_window(candidate: &DragCandidate) -> bool {
    if candidate.self_pid != 0 && candidate.foreground_pid == candidate.self_pid {
        return true;
    }
    candidate.self_hwnds.contains(&candidate.down_top_hwnd)
        || candidate.self_hwnds.contains(&candidate.up_top_hwnd)
}

fn meets_drag_distance(candidate: &DragCandidate) -> bool {
    let scale = if candidate.scale_factor.is_finite() && candidate.scale_factor > 0.0 {
        candidate.scale_factor
    } else {
        1.0
    };
    let dx = f64::from(candidate.up_x - candidate.down_x);
    let dy = f64::from(candidate.up_y - candidate.down_y);
    let dist = (dx * dx + dy * dy).sqrt();
    let threshold = MIN_DRAG_LOGICAL_PX * scale;
    dist + DISTANCE_EPSILON >= threshold
}

pub(crate) fn is_ignored_window_context(
    top_window_class: &str,
    down_window_class: &str,
    window_class: &str,
    focused_class: &str,
) -> bool {
    if IGNORED_TOP_WINDOW_CLASSES
        .iter()
        .any(|cls| cls.eq_ignore_ascii_case(top_window_class))
    {
        return true;
    }
    if IGNORED_SHELL_OR_IME_CLASSES.iter().any(|cls| {
        cls.eq_ignore_ascii_case(down_window_class)
            || cls.eq_ignore_ascii_case(window_class)
            || cls.eq_ignore_ascii_case(focused_class)
    }) {
        return true;
    }
    IGNORED_CONTROL_CLASSES.iter().any(|cls| {
        cls.eq_ignore_ascii_case(down_window_class) || cls.eq_ignore_ascii_case(window_class)
    })
}

pub(crate) fn is_blacklisted(process_name: &str, blacklist: &[String]) -> bool {
    let trimmed = process_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    blacklist
        .iter()
        .any(|entry| entry.trim().eq_ignore_ascii_case(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_candidate() -> DragCandidate {
        DragCandidate {
            is_paused: false,
            ctrl_down: false,
            alt_down: false,
            win_down: false,
            down_x: 100,
            down_y: 100,
            up_x: 112,
            up_y: 100,
            scale_factor: 1.0,
            hit_test: HitTestKind::Client,
            down_top_hwnd: 0x1001,
            up_top_hwnd: 0x1001,
            foreground_pid: 4242,
            self_pid: 9999,
            self_hwnds: vec![0x9001, 0x9002],
            top_window_class: "Chrome_WidgetWin_1".to_string(),
            down_window_class: "Chrome_RenderWidgetHostHWND".to_string(),
            window_class: "Chrome_RenderWidgetHostHWND".to_string(),
            focused_class: "Chrome_RenderWidgetHostHWND".to_string(),
            process_name: "msedge.exe".to_string(),
            blacklist: vec!["cs2.exe".to_string(), "chrome.exe".to_string()],
        }
    }

    #[test]
    fn tc_033_respects_logical_pixel_drag_threshold_across_dpi() {
        let mut short_1x = valid_candidate();
        short_1x.up_x = 105; // 5.0 < 6.0
        assert_eq!(should_trigger_selection(&short_1x), Err(RejectReason::DistanceTooShort));

        let mut exact_1x = valid_candidate();
        exact_1x.up_x = 106; // 6.0 >= 6.0
        assert_eq!(should_trigger_selection(&exact_1x), Ok(()));

        let mut short_150 = valid_candidate();
        short_150.scale_factor = 1.5; // threshold 9.0
        short_150.up_x = 108;
        assert_eq!(should_trigger_selection(&short_150), Err(RejectReason::DistanceTooShort));

        let mut pass_150 = valid_candidate();
        pass_150.scale_factor = 1.5;
        pass_150.up_x = 110;
        assert_eq!(should_trigger_selection(&pass_150), Ok(()));
    }

    #[test]
    fn tc_034_rejects_paused_modifiers_nonclient_cross_window_shell_and_blacklist() {
        let mut c = valid_candidate();
        c.is_paused = true;
        assert_eq!(should_trigger_selection(&c), Err(RejectReason::Paused));

        let mut c = valid_candidate();
        c.ctrl_down = true;
        assert_eq!(should_trigger_selection(&c), Err(RejectReason::ModifierHeld));

        let mut c = valid_candidate();
        c.hit_test = HitTestKind::Caption;
        assert_eq!(should_trigger_selection(&c), Err(RejectReason::NonClientDrag));

        let mut c = valid_candidate();
        c.up_top_hwnd = 0x2002;
        assert_eq!(should_trigger_selection(&c), Err(RejectReason::CrossWindowDrag));

        for cls in [
            "Progman",
            "WorkerW",
            "SysListView32",
            "IME",
            "MSCTFIME UI",
            "SoPY_Comp",
            "Microsoft.IME.UIManager.CandidateWindow.Host",
        ] {
            let mut c = valid_candidate();
            c.window_class = cls.to_string();
            assert_eq!(should_trigger_selection(&c), Err(RejectReason::IgnoredWindowClass));
        }

        let mut c = valid_candidate();
        c.process_name = "Chrome.EXE".to_string();
        assert_eq!(should_trigger_selection(&c), Err(RejectReason::BlacklistedProcess));
    }

    #[test]
    fn rejects_file_dialogs_and_explorer_navigation_controls_even_when_edit_is_focused() {
        // Windows standard Open/Save/Folder picker top-level dialog class `#32770`.
        let mut dialog = valid_candidate();
        dialog.top_window_class = "#32770".to_string();
        dialog.down_window_class = "Edit".to_string();
        dialog.window_class = "Edit".to_string();
        dialog.focused_class = "Edit".to_string();
        assert_eq!(
            should_trigger_selection(&dialog),
            Err(RejectReason::IgnoredWindowClass)
        );

        // File list (`DirectUIHWND`) must stay ignored even when address/filename `Edit` holds focus.
        let mut file_list = valid_candidate();
        file_list.top_window_class = "CabinetWClass".to_string();
        file_list.down_window_class = "DirectUIHWND".to_string();
        file_list.window_class = "DirectUIHWND".to_string();
        file_list.focused_class = "Edit".to_string();
        assert_eq!(
            should_trigger_selection(&file_list),
            Err(RejectReason::IgnoredWindowClass)
        );

        // Explorer navigation & chrome controls on either drag endpoint are ignored.
        for ctrl in [
            "SysTreeView32",
            "ToolbarWindow32",
            "Breadcrumb Parent",
            "Address Band Root",
            "ScrollBar",
            "Button",
            "SysHeader32",
        ] {
            let mut down_hit = valid_candidate();
            down_hit.down_window_class = ctrl.to_string();
            assert_eq!(
                should_trigger_selection(&down_hit),
                Err(RejectReason::IgnoredWindowClass)
            );

            let mut up_hit = valid_candidate();
            up_hit.window_class = ctrl.to_string();
            assert_eq!(
                should_trigger_selection(&up_hit),
                Err(RejectReason::IgnoredWindowClass)
            );
        }

        // Focused Button elsewhere in a normal app must NOT block dragging real text in a content pane.
        let mut focused_btn = valid_candidate();
        focused_btn.focused_class = "Button".to_string();
        assert_eq!(should_trigger_selection(&focused_btn), Ok(()));
    }

    #[test]
    fn tc_035_excludes_self_pid_and_self_hwnds() {
        let mut same_pid = valid_candidate();
        same_pid.foreground_pid = same_pid.self_pid;
        assert_eq!(should_trigger_selection(&same_pid), Err(RejectReason::SelfWindow));

        let mut same_hwnd = valid_candidate();
        same_hwnd.down_top_hwnd = 0x9001;
        same_hwnd.up_top_hwnd = 0x9001;
        assert_eq!(should_trigger_selection(&same_hwnd), Err(RejectReason::SelfWindow));
    }
}
