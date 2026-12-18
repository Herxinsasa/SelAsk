//! @brief Multi-window positioning (physical pixels), Win32 style bit resets, and epoch trackers.

use serde::{Deserialize, Serialize};

use crate::config::model::{PetPosition, PetState};
use crate::selection::worker::PhysicalRect;

/// @brief Canonical Tauri window labels.
pub const WIN_PET: &str = "pet";
pub const WIN_OVERLAY: &str = "overlay";
pub const WIN_DRAWER: &str = "drawer";
/// @brief Fixed logical drawer width in CSS pixels.
pub const DRAWER_LOGICAL_WIDTH: f64 = 380.0;
/// @brief Maximum logical drawer height in CSS pixels.
pub const DRAWER_MAX_LOGICAL_HEIGHT: f64 = 620.0;
/// @brief Vertical margin reserved around the drawer inside a monitor work area.
pub const DRAWER_VERTICAL_MARGIN_LOGICAL: f64 = 48.0;
/// @brief Default gap between anchor/pet and popup in logical pixels.
pub const POPUP_GAP_LOGICAL: f64 = 10.0;
/// @brief Default pet margin from screen work area edge in logical pixels.
pub const PET_EDGE_MARGIN_LOGICAL: f64 = 18.0;
/// @brief Auto-revert duration for the `happy` pet state (milliseconds).
pub const PET_HAPPY_REVERT_MS: u64 = 3000;
/// @brief Auto-revert duration for the `error` pet state (milliseconds).
pub const PET_ERROR_REVERT_MS: u64 = 5000;
/// @brief Default duration for the click-through archive toast pill (milliseconds).
pub const DEFAULT_TOAST_DURATION_MS: u64 = 2400;

/// @brief Active visual mode rendered inside the single reusable `overlay` window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayMode {
    ActionBar,
    BubblePassive,
    BubbleInteractive,
    Toast,
}

/// @brief Runtime visibility/mode state of the `overlay` window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayRuntimeState {
    Hidden,
    Visible(OverlayMode),
}

/// @brief Target Win32 extended style flags for the `overlay` window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayStyleFlags {
    pub no_activate: bool,
    pub transparent: bool,
    pub should_focus: bool,
}

/// @brief Map `OverlayRuntimeState` to its required Win32 extended style bits (ADR-002).
pub fn style_flags_for_state(state: OverlayRuntimeState) -> OverlayStyleFlags {
    match state {
        OverlayRuntimeState::Hidden
        | OverlayRuntimeState::Visible(OverlayMode::ActionBar)
        | OverlayRuntimeState::Visible(OverlayMode::BubblePassive) => OverlayStyleFlags {
            no_activate: true,
            transparent: false,
            should_focus: false,
        },
        OverlayRuntimeState::Visible(OverlayMode::BubbleInteractive) => OverlayStyleFlags {
            no_activate: false,
            transparent: false,
            should_focus: true,
        },
        OverlayRuntimeState::Visible(OverlayMode::Toast) => OverlayStyleFlags {
            no_activate: true,
            transparent: true,
            should_focus: false,
        },
    }
}

/// @brief Compute overlay top-left physical position below `anchor`, flipping above if clipped.
pub fn compute_overlay_pos(
    anchor: (i32, i32),
    size: (i32, i32),
    work_area: PhysicalRect,
    offset_px: i32,
) -> (i32, i32) {
    let below_y = anchor.1 + offset_px;
    let work_bottom = work_area.y + work_area.height;
    let y = if below_y + size.1 > work_bottom {
        anchor.1 - size.1 - offset_px
    } else {
        below_y
    };
    (
        clamp_axis(anchor.0, size.0, work_area.x, work_area.width),
        clamp_axis(y, size.1, work_area.y, work_area.height),
    )
}

/// @brief Compute drawer physical position expanding inward from the docked `pet_rect`.
pub fn compute_drawer_pos(
    pet_rect: PhysicalRect,
    drawer_size: (i32, i32),
    work_area: PhysicalRect,
    gap_px: i32,
) -> (i32, i32) {
    let pet_center_x = pet_rect.x + pet_rect.width / 2;
    let area_mid_x = work_area.x + work_area.width / 2;
    let x = if pet_center_x > area_mid_x {
        pet_rect.x - drawer_size.0 - gap_px
    } else {
        pet_rect.x + pet_rect.width + gap_px
    };
    let y = pet_rect.y + pet_rect.height - drawer_size.1;
    (
        clamp_axis(x, drawer_size.0, work_area.x, work_area.width),
        clamp_axis(y, drawer_size.1, work_area.y, work_area.height),
    )
}

/// @brief Compute toast pill physical position centered/right-aligned above `pet_rect`.
pub fn compute_toast_pos(
    pet_rect: PhysicalRect,
    toast_size: (i32, i32),
    work_area: PhysicalRect,
    gap_px: i32,
) -> (i32, i32) {
    let preferred_x = pet_rect.x + pet_rect.width - toast_size.0;
    let preferred_y = pet_rect.y - toast_size.1 - gap_px;
    let y = if preferred_y < work_area.y {
        pet_rect.y + pet_rect.height + gap_px
    } else {
        preferred_y
    };
    (
        clamp_axis(preferred_x, toast_size.0, work_area.x, work_area.width),
        clamp_axis(y, toast_size.1, work_area.y, work_area.height),
    )
}

/// @brief Snap pet window horizontally to the nearest left or right edge of `work_area`.
pub fn snap_pet_to_edge(
    pos: (i32, i32),
    pet_size: (i32, i32),
    work_area: PhysicalRect,
    margin_px: i32,
) -> PetPosition {
    let center_x = pos.0 + pet_size.0 / 2;
    let area_mid_x = work_area.x + work_area.width / 2;
    let snapped_x = if center_x <= area_mid_x {
        work_area.x + margin_px
    } else {
        work_area.x + work_area.width - pet_size.0 - margin_px
    };
    let clamped_y = clamp_axis(
        pos.1,
        pet_size.1,
        work_area.y + margin_px,
        (work_area.height - margin_px * 2).max(pet_size.1),
    );
    PetPosition {
        x: clamp_axis(snapped_x, pet_size.0, work_area.x, work_area.width),
        y: clamped_y,
    }
}

/// @brief Restore saved pet coordinate if inside any monitor work area, else primary bottom-right.
pub fn resolve_pet_position(
    saved: Option<PetPosition>,
    pet_size: (i32, i32),
    monitors: &[PhysicalRect],
    primary: PhysicalRect,
    margin_px: i32,
) -> PetPosition {
    if let Some(pos) = saved {
        let cx = pos.x + pet_size.0 / 2;
        let cy = pos.y + pet_size.1 / 2;
        if let Some(area) = monitors.iter().find(|m| m.contains(cx, cy)) {
            return PetPosition {
                x: clamp_axis(pos.x, pet_size.0, area.x, area.width),
                y: clamp_axis(pos.y, pet_size.1, area.y, area.height),
            };
        }
    }
    PetPosition {
        x: clamp_axis(
            primary.x + primary.width - pet_size.0 - margin_px,
            pet_size.0,
            primary.x,
            primary.width,
        ),
        y: clamp_axis(
            primary.y + primary.height - pet_size.1 - margin_px,
            pet_size.1,
            primary.y,
            primary.height,
        ),
    }
}

/// @brief Return the resting baseline pet state for the current pause toggle.
pub fn base_pet_state(paused: bool) -> PetState {
    if paused {
        PetState::Sleep
    } else {
        PetState::Idle
    }
}

/// @brief Epoch-guarded pet status state machine preventing stale timers or cancels from clobbering.
#[derive(Debug, Clone)]
pub struct PetStatusTracker {
    current: PetState,
    epoch: u64,
}

impl PetStatusTracker {
    /// @brief Initialize tracker with the baseline state for `paused`.
    pub fn new(paused: bool) -> Self {
        Self {
            current: base_pet_state(paused),
            epoch: 0,
        }
    }

    /// @brief Return current visible pet state.
    pub fn current(&self) -> PetState {
        self.current
    }

    /// @brief Transition to `state`, bump `epoch`, and return the new epoch.
    pub fn set_state(&mut self, state: PetState) -> u64 {
        self.current = state;
        self.epoch = self.epoch.wrapping_add(1);
        self.epoch
    }

    /// @brief Revert to baseline only if `epoch` still matches the active transition.
    pub fn revert_if_epoch_matches(&mut self, epoch: u64, paused: bool) -> Option<PetState> {
        if self.epoch != epoch {
            return None;
        }
        let next = base_pet_state(paused);
        if self.current == next {
            return None;
        }
        self.set_state(next);
        Some(next)
    }

    /// @brief Revert to baseline only when currently `Thinking` (preserves `Happy`/`Error`).
    pub fn revert_if_thinking(&mut self, paused: bool) -> Option<PetState> {
        if self.current != PetState::Thinking {
            return None;
        }
        let next = base_pet_state(paused);
        self.set_state(next);
        Some(next)
    }

    /// @brief Clear `Error` state back to baseline on user click.
    pub fn clear_error(&mut self, paused: bool) -> Option<PetState> {
        if self.current != PetState::Error {
            return None;
        }
        let next = base_pet_state(paused);
        self.set_state(next);
        Some(next)
    }

    /// @brief Sync baseline state when pause flag toggles (does not interrupt `Thinking`/`Happy`).
    pub fn sync_pause(&mut self, paused: bool) -> Option<PetState> {
        if matches!(self.current, PetState::Idle | PetState::Sleep) {
            let next = base_pet_state(paused);
            if next != self.current {
                self.set_state(next);
                return Some(next);
            }
        }
        None
    }
}

/// @brief Epoch-guarded tracker for auto-dismissing overlay toast pills.
#[derive(Debug, Default, Clone)]
pub struct ToastTracker {
    epoch: u64,
    active: bool,
}

impl ToastTracker {
    /// @brief Start a new toast lifecycle and return its epoch token.
    pub fn begin(&mut self) -> u64 {
        self.epoch = self.epoch.wrapping_add(1);
        self.active = true;
        self.epoch
    }

    /// @brief Invalidate any pending toast timer (called on non-toast mode entry or hide).
    pub fn preempt(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.active = false;
    }

    /// @brief Return `true` and clear `active` if `epoch` matches the currently running toast.
    pub fn finish_if_epoch_matches(&mut self, epoch: u64) -> bool {
        if self.active && self.epoch == epoch {
            self.active = false;
            return true;
        }
        false
    }
}

/// @brief Validate a WebView2 Runtime registry `pv` version string.
pub fn is_valid_webview2_version(pv: Option<&str>) -> bool {
    match pv.map(str::trim) {
        Some(version) => !version.is_empty() && version != "0.0.0.0",
        None => false,
    }
}

/// @brief Check WebView2 availability on Windows; if missing, prompt via Win32 `MessageBoxW`.
pub fn ensure_webview2_or_prompt() -> bool {
    #[cfg(windows)]
    {
        win_impl::ensure_webview2_or_prompt()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// @brief Apply `WS_EX_NOACTIVATE` and `WS_EX_TRANSPARENT` bits to a raw Win32 `HWND`.
pub fn apply_overlay_win32_styles(hwnd_raw: isize, flags: OverlayStyleFlags) {
    #[cfg(windows)]
    {
        win_impl::apply_overlay_styles(hwnd_raw, flags);
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, flags);
    }
}

/// @brief Extract a raw Win32 `isize` window handle from a Tauri `WebviewWindow`.
pub fn window_raw_hwnd(window: &tauri::WebviewWindow) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

fn clamp_axis(pos: i32, size: i32, min: i32, span: i32) -> i32 {
    let max = min + (span - size).max(0);
    pos.clamp(min, max)
}

#[cfg(windows)]
mod win_impl {
    use std::ffi::c_void;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, MessageBoxW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, IDYES,
        MB_ICONWARNING, MB_YESNO, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SW_SHOWNORMAL, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
    };

    use super::{is_valid_webview2_version, OverlayStyleFlags};

    pub fn apply_overlay_styles(hwnd_raw: isize, flags: OverlayStyleFlags) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut c_void);
        // SAFETY: Valid Win32 `HWND` bridged from Tauri's `raw-window-handle`.
        let mut ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if flags.no_activate {
            ex_style |= WS_EX_NOACTIVATE.0;
        } else {
            ex_style &= !WS_EX_NOACTIVATE.0;
        }
        if flags.transparent {
            ex_style |= WS_EX_TRANSPARENT.0;
        } else {
            ex_style &= !WS_EX_TRANSPARENT.0;
        }
        unsafe {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn ensure_webview2_or_prompt() -> bool {
        let candidates = [
            (
                HKEY_LOCAL_MACHINE,
                w!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
            ),
            (
                HKEY_LOCAL_MACHINE,
                w!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
            ),
            (
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
            ),
        ];
        for (root, subkey) in candidates {
            if let Some(pv) = read_reg_string(root, subkey, w!("pv")) {
                if is_valid_webview2_version(Some(&pv)) {
                    return true;
                }
            }
        }
        // SAFETY: Displays a standard native modal prompt before Tauri/WebView2 initializes.
        let choice = unsafe {
            MessageBoxW(
                None,
                w!("SelAsk 需要 Microsoft Edge WebView2 运行时才能正常显示界面。\n\n是否立即打开微软官方页面下载安装 Evergreen 引导程序（约 2 MB）？"),
                w!("SelAsk — 缺少 WebView2 运行时"),
                MB_YESNO | MB_ICONWARNING,
            )
        };
        if choice == IDYES {
            let _ = unsafe {
                ShellExecuteW(
                    None,
                    w!("open"),
                    w!("https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section"),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
        }
        false
    }

    fn read_reg_string(root: HKEY, subkey: PCWSTR, value_name: PCWSTR) -> Option<String> {
        let mut hkey = HKEY::default();
        // SAFETY: Read-only registry key query; closed before returning.
        if unsafe { RegOpenKeyExW(root, subkey, Some(0), KEY_READ, &mut hkey) }.is_err() {
            return None;
        }
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut byte_len = 0u32;
        let queried = unsafe {
            RegQueryValueExW(hkey, value_name, None, Some(&mut reg_type), None, Some(&mut byte_len))
        };
        if queried.is_err() || reg_type != REG_SZ || byte_len < 2 {
            let _ = unsafe { RegCloseKey(hkey) };
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let read_ok = unsafe {
            RegQueryValueExW(
                hkey,
                value_name,
                None,
                Some(&mut reg_type),
                Some(buf.as_mut_ptr().cast::<u8>()),
                Some(&mut byte_len),
            )
            .is_ok()
        };
        let _ = unsafe { RegCloseKey(hkey) };
        if !read_ok {
            return None;
        }
        if let Some(nul) = buf.iter().position(|&c| c == 0) {
            buf.truncate(nul);
        }
        String::from_utf16(&buf).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primary() -> PhysicalRect {
        PhysicalRect { x: 0, y: 0, width: 1920, height: 1040 }
    }

    #[test]
    fn tc_037_computes_overlay_pos_with_bottom_flip_and_negative_secondary_monitor() {
        let wa = primary();
        let (x, y) = compute_overlay_pos((1800, 1000), (400, 60), wa, 10);
        assert_eq!(x, 1520);
        assert!(y + 60 <= wa.y + wa.height);
        assert!(y < 1000);

        let left_monitor = PhysicalRect { x: -1920, y: 0, width: 1920, height: 1080 };
        let (lx, ly) = compute_overlay_pos((-1900, 200), (400, 60), left_monitor, 10);
        assert_eq!(lx, -1900);
        assert_eq!(ly, 210);
    }

    #[test]
    fn tc_038_drawer_expands_inward_and_offscreen_pet_resets_to_primary() {
        let wa = primary();
        let right_pet = PhysicalRect { x: 1830, y: 800, width: 72, height: 72 };
        let (dx_r, _) = compute_drawer_pos(right_pet, (380, 600), wa, 10);
        assert!(dx_r + 380 <= right_pet.x);

        let left_pet = PhysicalRect { x: 18, y: 800, width: 72, height: 72 };
        let (dx_l, _) = compute_drawer_pos(left_pet, (380, 600), wa, 10);
        assert!(dx_l >= left_pet.x + left_pet.width);

        let disconnected = PetPosition { x: 3200, y: 400 };
        let resolved = resolve_pet_position(Some(disconnected), (72, 72), &[wa], wa, 18);
        assert_eq!(resolved, PetPosition { x: 1830, y: 950 });
    }

    #[test]
    fn tc_039_overlay_style_flags_reset_cleanly_across_all_modes() {
        let bar = style_flags_for_state(OverlayRuntimeState::Visible(OverlayMode::ActionBar));
        assert!(bar.no_activate && !bar.transparent && !bar.should_focus);

        let inter = style_flags_for_state(OverlayRuntimeState::Visible(OverlayMode::BubbleInteractive));
        assert!(!inter.no_activate && !inter.transparent && inter.should_focus);

        let toast = style_flags_for_state(OverlayRuntimeState::Visible(OverlayMode::Toast));
        assert!(toast.no_activate && toast.transparent && !toast.should_focus);

        let hidden = style_flags_for_state(OverlayRuntimeState::Hidden);
        assert!(hidden.no_activate && !hidden.transparent && !hidden.should_focus);
    }

    #[test]
    fn tc_040_epoch_guards_prevent_stale_revert_and_respect_sleep_baseline() {
        let mut tracker = PetStatusTracker::new(true);
        assert_eq!(tracker.current(), PetState::Sleep);
        let ep1 = tracker.set_state(PetState::Happy);
        assert_eq!(tracker.revert_if_epoch_matches(ep1, true), Some(PetState::Sleep));

        let ep2 = tracker.set_state(PetState::Happy);
        let _ep3 = tracker.set_state(PetState::Thinking);
        assert_eq!(tracker.revert_if_epoch_matches(ep2, false), None);
        assert_eq!(tracker.current(), PetState::Thinking);

        let mut toast = ToastTracker::default();
        let tep = toast.begin();
        toast.preempt();
        assert!(!toast.finish_if_epoch_matches(tep));
    }

    #[test]
    fn tc_041_revert_if_thinking_preserves_happy_and_error() {
        let mut tracker = PetStatusTracker::new(false);
        tracker.set_state(PetState::Happy);
        assert_eq!(tracker.revert_if_thinking(false), None);
        assert_eq!(tracker.current(), PetState::Happy);

        tracker.set_state(PetState::Error);
        assert_eq!(tracker.revert_if_thinking(false), None);

        tracker.set_state(PetState::Thinking);
        assert_eq!(tracker.revert_if_thinking(false), Some(PetState::Idle));
    }

    #[test]
    fn tc_042_validates_webview2_version_strings() {
        assert!(!is_valid_webview2_version(None));
        assert!(!is_valid_webview2_version(Some("")));
        assert!(!is_valid_webview2_version(Some("   ")));
        assert!(!is_valid_webview2_version(Some("0.0.0.0")));
        assert!(is_valid_webview2_version(Some("159.0.4402.55")));
    }
}
