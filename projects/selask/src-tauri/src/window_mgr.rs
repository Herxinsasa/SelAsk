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
/// @brief Visual transparent inset around the 54x54 pixel pet inside the 88x88 window.
pub const PET_SPRITE_INSET_LOGICAL: f64 = 17.0;
/// @brief Desired visual gap between the pet sprite and pet-anchored popups (menu & drawer).
pub const PET_MENU_GAP_LOGICAL: f64 = 6.0;
/// @brief Horizontal transparent shadow padding in `.overlay-stage-menu`.
pub const PET_MENU_PAD_X_LOGICAL: f64 = 20.0;
/// @brief Top transparent shadow padding in `.overlay-stage-menu`.
pub const PET_MENU_PAD_TOP_LOGICAL: f64 = 14.0;
/// @brief Bottom transparent shadow padding in `.overlay-stage-menu`.
pub const PET_MENU_PAD_BOTTOM_LOGICAL: f64 = 26.0;
/// @brief Horizontal transparent padding in `.drawer-root`.
pub const DRAWER_PAD_X_LOGICAL: f64 = 8.0;
/// @brief Top transparent padding in `.drawer-root`.
pub const DRAWER_PAD_TOP_LOGICAL: f64 = 6.0;
/// @brief Bottom transparent padding in `.drawer-root`.
pub const DRAWER_PAD_BOTTOM_LOGICAL: f64 = 10.0;
/// @brief Default pet margin from screen work area edge in logical pixels.
pub const PET_EDGE_MARGIN_LOGICAL: f64 = 14.0;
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
    PetMenu,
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
        | OverlayRuntimeState::Visible(OverlayMode::BubblePassive)
        | OverlayRuntimeState::Visible(OverlayMode::PetMenu) => OverlayStyleFlags {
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

/// @brief Compute custom pet menu position tightly anchored (`6px` visual gap) beside the pet sprite.
pub fn compute_pet_menu_pos(
    pet_rect: PhysicalRect,
    menu_win_size: (i32, i32),
    work_area: PhysicalRect,
    scale: f64,
) -> (i32, i32) {
    compute_pet_anchored_pos(
        pet_rect,
        menu_win_size,
        work_area,
        scale,
        (
            PET_MENU_PAD_X_LOGICAL,
            PET_MENU_PAD_TOP_LOGICAL,
            PET_MENU_PAD_BOTTOM_LOGICAL,
        ),
    )
}

/// @brief Compute settings drawer position with the exact same `6px` pet-anchored behavior as `PetMenu`.
pub fn compute_drawer_beside_pet_pos(
    pet_rect: PhysicalRect,
    drawer_win_size: (i32, i32),
    work_area: PhysicalRect,
    scale: f64,
) -> (i32, i32) {
    compute_pet_anchored_pos(
        pet_rect,
        drawer_win_size,
        work_area,
        scale,
        (
            DRAWER_PAD_X_LOGICAL,
            DRAWER_PAD_TOP_LOGICAL,
            DRAWER_PAD_BOTTOM_LOGICAL,
        ),
    )
}

fn compute_pet_anchored_pos(
    pet_rect: PhysicalRect,
    popup_win_size: (i32, i32),
    work_area: PhysicalRect,
    scale: f64,
    pad_logical: (f64, f64, f64),
) -> (i32, i32) {
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let pet_inset = (PET_SPRITE_INSET_LOGICAL * s).round() as i32;
    let gap = (PET_MENU_GAP_LOGICAL * s).round() as i32;
    let pad_x = (pad_logical.0 * s).round() as i32;
    let pad_top = (pad_logical.1 * s).round() as i32;
    let pad_bottom = (pad_logical.2 * s).round() as i32;
    let edge = (6.0 * s).round() as i32;

    let sprite_left = pet_rect.x + pet_inset;
    let sprite_right = pet_rect.x + pet_rect.width - pet_inset;
    let sprite_top = pet_rect.y + pet_inset;
    let sprite_bottom = pet_rect.y + pet_rect.height - pet_inset;

    let pet_center_x = pet_rect.x + pet_rect.width / 2;
    let pet_center_y = pet_rect.y + pet_rect.height / 2;
    let area_mid_x = work_area.x + work_area.width / 2;
    let area_mid_y = work_area.y + work_area.height / 2;

    let raw_x = if pet_center_x > area_mid_x {
        sprite_left - gap - (popup_win_size.0 - pad_x)
    } else {
        sprite_right + gap - pad_x
    };
    let min_x = work_area.x + edge - pad_x;
    let max_x = (work_area.x + work_area.width - edge - (popup_win_size.0 - pad_x)).max(min_x);
    let x = raw_x.clamp(min_x, max_x);

    let raw_y = if pet_center_y > area_mid_y {
        sprite_bottom - (popup_win_size.1 - pad_bottom)
    } else {
        sprite_top - pad_top
    };
    let min_y = work_area.y + edge - pad_top;
    let max_y =
        (work_area.y + work_area.height - edge - (popup_win_size.1 - pad_bottom)).max(min_y);
    let y = raw_y.clamp(min_y, max_y);

    (x, y)
}

/// @brief Clamp a window rectangle `(left, top, right, bottom)` strictly inside `work_area`.
pub fn clamp_window_rect_to_work_area(
    rect: (i32, i32, i32, i32),
    work_area: PhysicalRect,
) -> (i32, i32, i32, i32) {
    let w = (rect.2 - rect.0).max(1);
    let h = (rect.3 - rect.1).max(1);
    let left = clamp_axis(rect.0, w, work_area.x, work_area.width);
    let top = clamp_axis(rect.1, h, work_area.y, work_area.height);
    (left, top, left + w, top + h)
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

/// @brief Install a lightweight Win32 `WM_MOVING` subclass keeping the pet strictly inside desktop work areas.
pub fn install_pet_work_area_clamp(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        win_impl::install_pet_work_area_clamp(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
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
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::UI::Shell::{
        DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowLongPtrW, MessageBoxW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE,
        IDYES, MB_ICONWARNING, MB_YESNO, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SW_SHOWNORMAL, WM_MOVING, WM_NCDESTROY, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
    };

    use super::{
        clamp_window_rect_to_work_area, is_valid_webview2_version, OverlayStyleFlags, PhysicalRect,
    };

    const PET_CLAMP_SUBCLASS_ID: usize = 0x5345_4C41;

    pub fn install_pet_work_area_clamp(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut c_void);
        // SAFETY: Installs a standard ComCtl32 window subclass on our own `pet` HWND.
        let _ = unsafe {
            SetWindowSubclass(hwnd, Some(pet_clamp_subclass_proc), PET_CLAMP_SUBCLASS_ID, 0)
        };
    }

    unsafe extern "system" fn pet_clamp_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid_subclass: usize,
        _ref_data: usize,
    ) -> LRESULT {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(pet_clamp_subclass_proc), uid_subclass);
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        if msg == WM_MOVING && lparam.0 != 0 {
            // SAFETY: Win32 guarantees `lparam` points to a mutable `RECT` during `WM_MOVING`.
            let rect = &mut *(lparam.0 as *mut RECT);
            let mut cursor = POINT::default();
            let monitor = if GetCursorPos(&mut cursor).is_ok() {
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST)
            };
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let wa = PhysicalRect {
                    x: info.rcWork.left,
                    y: info.rcWork.top,
                    width: info.rcWork.right - info.rcWork.left,
                    height: info.rcWork.bottom - info.rcWork.top,
                };
                let (l, t, r, b) = clamp_window_rect_to_work_area(
                    (rect.left, rect.top, rect.right, rect.bottom),
                    wa,
                );
                rect.left = l;
                rect.top = t;
                rect.right = r;
                rect.bottom = b;
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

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

        let pet_menu = style_flags_for_state(OverlayRuntimeState::Visible(OverlayMode::PetMenu));
        assert!(pet_menu.no_activate && !pet_menu.transparent && !pet_menu.should_focus);

        let hidden = style_flags_for_state(OverlayRuntimeState::Hidden);
        assert!(hidden.no_activate && !hidden.transparent && !hidden.should_focus);
    }

    #[test]
    fn pet_menu_anchors_tightly_and_clamp_keeps_pet_out_of_taskbar() {
        let wa = primary();
        let pet = PhysicalRect { x: 1818, y: 938, width: 88, height: 88 };
        let (mx, my) = compute_pet_menu_pos(pet, (212, 224), wa, 1.0);
        // Card right edge = mx + 212 - 20; sprite left edge = 1818 + 17 = 1835; gap = 6px.
        assert_eq!(mx + 212 - 20, 1835 - 6);
        // Card bottom edge = my + 224 - 26; sprite bottom = 938 + 88 - 17 = 1009.
        assert_eq!(my + 224 - 26, 1009);

        let (dx, dy) = compute_drawer_beside_pet_pos(pet, (380, 620), wa, 1.0);
        // Drawer card right edge = dx + 380 - 8; sprite left = 1835; gap = 6px.
        assert_eq!(dx + 380 - 8, 1835 - 6);
        // Drawer card bottom edge = dy + 620 - 10; sprite bottom = 1009.
        assert_eq!(dy + 620 - 10, 1009);

        let clamped = clamp_window_rect_to_work_area((1860, 1010, 1948, 1098), wa);
        assert_eq!(clamped, (1832, 952, 1920, 1040));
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
