//! @brief Shared Tauri application state, cross-window event dispatch, menus, and window helpers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;

use crate::archive::{HistoryEntry, HistoryStore, SelectionContext};
use crate::config::{AppConfigView, ConfigStore, GeneralConfigPatch, PetState, ThemeMode};
use crate::error::{AppError, ErrorCode};
use crate::llm::LlmManager;
use crate::pets::{list_all_pets, PetSummary};
use crate::selection::hook::HookHandle;
use crate::selection::worker::{CloseReason, PhysicalRect, SelectionHost, WorkerSnapshot};
use crate::window_mgr::{
    apply_overlay_win32_styles, compute_drawer_beside_pet_pos, style_flags_for_state,
    window_raw_hwnd, OverlayMode, OverlayRuntimeState, PetStatusTracker, ToastTracker,
    DRAWER_LOGICAL_WIDTH, DRAWER_MAX_LOGICAL_HEIGHT, DRAWER_VERTICAL_MARGIN_LOGICAL, WIN_DRAWER,
    WIN_OVERLAY, WIN_PET,
};

/// @brief Canonical tray icon identifier used for dynamic menu/tooltip updates.
pub const TRAY_ID: &str = "selask-tray";
/// @brief Canonical Tauri event names matching `接口契约.md §4`.
pub const EVT_CONFIG_UPDATED: &str = "state:config-updated";
pub const EVT_PET_STATUS: &str = "state:pet-status";
pub const EVT_HISTORY_UPDATED: &str = "state:history-updated";
pub const EVT_SHOW_ACTION_BAR: &str = "overlay:show-action-bar";
pub const EVT_SHOW_TOAST: &str = "overlay:show-toast";
pub const EVT_SHOW_PET_MENU: &str = "overlay:show-pet-menu";
pub const EVT_REQUEST_CLOSE: &str = "overlay:request-close";
pub const EVT_DRAWER_OPEN: &str = "drawer:open";
pub const EVT_LLM_CHUNK: &str = "llm:chunk";
pub const EVT_LLM_DONE: &str = "llm:done";
pub const EVT_LLM_ERROR: &str = "llm:error";

/// @brief Native menu item IDs shared between the tray menu and desktop pet popup menu.
pub const MENU_SHOW_PET: &str = "selask_show_pet";
pub const MENU_TOGGLE_PAUSE: &str = "selask_toggle_pause";
pub const MENU_OPEN_HISTORY: &str = "selask_open_history";
pub const MENU_OPEN_SETTINGS: &str = "selask_open_settings";
pub const MENU_HIDE_TO_TRAY: &str = "selask_hide_to_tray";
pub const MENU_QUIT: &str = "selask_quit";

const FALLBACK_WORK_AREA: PhysicalRect = PhysicalRect {
    x: 0,
    y: 0,
    width: 1920,
    height: 1040,
};
const DRAWER_MIN_LOGICAL_HEIGHT: f64 = 320.0;
const DEFAULT_PET_LOGICAL_SIZE: f64 = 88.0;
const ICON_LIGHT_BYTES: &[u8] = include_bytes!("../icons/icon-light.png");
const ICON_WHITE_BYTES: &[u8] = include_bytes!("../icons/icon-white.png");
const ICON_DARK_BYTES: &[u8] = include_bytes!("../icons/icon-dark.png");

/// @brief Primary tab inside the `drawer` window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawerTab {
    Settings,
    History,
}

/// @brief Sub-tab inside the `settings` panel of the `drawer` window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsSubTab {
    Pet,
    Api,
    Actions,
    Archive,
    Blacklist,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigUpdatedPayload {
    pub config: AppConfigView,
    pub pets: Vec<PetSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PetStatusPayload {
    pub state: PetState,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryUpdatedPayload {
    pub entry: HistoryEntry,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowActionBarPayload {
    pub selection: SelectionContext,
}

/// @brief Semantic visual tone for floating toast notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastKind {
    #[default]
    Ok,
    Err,
    Warn,
    Info,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowToastPayload {
    pub message: String,
    pub kind: ToastKind,
}

/// @brief Visible desktop application candidate for quick blacklist addition.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningAppItem {
    pub process_name: String,
    pub window_title: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestClosePayload {
    pub reason: CloseReason,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawerOpenPayload {
    pub tab: DrawerTab,
    pub sub_tab: Option<SettingsSubTab>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmChunkPayload {
    pub request_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmDonePayload {
    pub request_id: String,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmErrorPayload {
    pub request_id: String,
    pub error: AppError,
}

/// @brief Process-wide backend state managed by Tauri.
pub struct AppState {
    config: Mutex<ConfigStore>,
    history: Mutex<HistoryStore>,
    pet_status: Mutex<PetStatusTracker>,
    toast: Mutex<ToastTracker>,
    overlay_state: Mutex<OverlayRuntimeState>,
    overlay_rect: Mutex<Option<PhysicalRect>>,
    pet_menu_closed_at: Mutex<Option<Instant>>,
    active_anchor: Mutex<(i32, i32)>,
    pub llm: LlmManager,
    pub http: reqwest::Client,
    hook: Mutex<Option<HookHandle>>,
    is_quitting: AtomicBool,
    drawer_dialog_open: AtomicBool,
    drawer_positioned: AtomicBool,
}

impl AppState {
    /// @brief Construct shared backend state from loaded stores and HTTP client.
    pub fn new(config: ConfigStore, history: HistoryStore, http: reqwest::Client) -> Self {
        let paused = config.config().selection_paused;
        Self {
            config: Mutex::new(config),
            history: Mutex::new(history),
            pet_status: Mutex::new(PetStatusTracker::new(paused)),
            toast: Mutex::new(ToastTracker::default()),
            overlay_state: Mutex::new(OverlayRuntimeState::Hidden),
            overlay_rect: Mutex::new(None),
            pet_menu_closed_at: Mutex::new(None),
            active_anchor: Mutex::new((240, 240)),
            llm: LlmManager::new(),
            http,
            hook: Mutex::new(None),
            is_quitting: AtomicBool::new(false),
            drawer_dialog_open: AtomicBool::new(false),
            drawer_positioned: AtomicBool::new(false),
        }
    }

    /// @brief Acquire the configuration store mutex, recovering from poisoning cleanly.
    pub fn config(&self) -> MutexGuard<'_, ConfigStore> {
        lock_unpoisoned(&self.config)
    }

    /// @brief Acquire the archive history store mutex.
    pub fn history(&self) -> MutexGuard<'_, HistoryStore> {
        lock_unpoisoned(&self.history)
    }

    /// @brief Acquire the pet status epoch tracker mutex.
    pub fn pet_status(&self) -> MutexGuard<'_, PetStatusTracker> {
        lock_unpoisoned(&self.pet_status)
    }

    /// @brief Acquire the toast epoch tracker mutex.
    pub fn toast(&self) -> MutexGuard<'_, ToastTracker> {
        lock_unpoisoned(&self.toast)
    }

    /// @brief Acquire the overlay runtime visibility/mode mutex.
    pub fn overlay_state(&self) -> MutexGuard<'_, OverlayRuntimeState> {
        lock_unpoisoned(&self.overlay_state)
    }

    /// @brief Acquire the overlay dismiss-rect mutex (`None` when hidden or in `Toast` mode).
    pub fn overlay_rect(&self) -> MutexGuard<'_, Option<PhysicalRect>> {
        lock_unpoisoned(&self.overlay_rect)
    }

    /// @brief Check and consume whether the pet context menu was closed within `window`.
    pub fn was_pet_menu_closed_within(&self, window: Duration) -> bool {
        let mut guard = lock_unpoisoned(&self.pet_menu_closed_at);
        let recent = guard.is_some_and(|at| at.elapsed() < window);
        if recent {
            *guard = None;
        }
        recent
    }

    /// @brief Acquire the cached active anchor coordinate (physical pixels).
    pub fn active_anchor(&self) -> MutexGuard<'_, (i32, i32)> {
        lock_unpoisoned(&self.active_anchor)
    }

    /// @brief Store the active low-level Win32 input hook handle.
    pub fn set_hook(&self, handle: HookHandle) {
        *lock_unpoisoned(&self.hook) = Some(handle);
    }

    /// @brief Stop and drop the active Win32 input hook handle, if any.
    pub fn stop_hook(&self) {
        if let Some(handle) = lock_unpoisoned(&self.hook).take() {
            handle.stop();
        }
    }

    /// @brief Return a clone of the custom pets root directory path.
    pub fn pets_dir(&self) -> PathBuf {
        self.config().paths().pets_dir.clone()
    }

    /// @brief Return whether selection triggering is currently paused.
    pub fn is_paused(&self) -> bool {
        self.config().config().selection_paused
    }

    /// @brief Return whether the application is shutting down intentionally.
    pub fn is_quitting(&self) -> bool {
        self.is_quitting.load(Ordering::SeqCst)
    }

    /// @brief Mark the application as intentionally shutting down.
    pub fn mark_quitting(&self) {
        self.is_quitting.store(true, Ordering::SeqCst);
    }

    /// @brief Record whether a modal file/folder picker launched from `drawer` is currently open.
    pub fn set_drawer_dialog_open(&self, open: bool) {
        self.drawer_dialog_open.store(open, Ordering::SeqCst);
    }

    /// @brief Return whether a modal picker launched from `drawer` is open (suppresses blur hide).
    pub fn is_drawer_dialog_open(&self) -> bool {
        self.drawer_dialog_open.load(Ordering::SeqCst)
    }

    /// @brief Return whether `drawer` has already been placed on screen during this session.
    pub fn is_drawer_positioned(&self) -> bool {
        self.drawer_positioned.load(Ordering::SeqCst)
    }

    /// @brief Mark `drawer` as positioned so subsequent opens preserve manual drag coordinates.
    pub fn mark_drawer_positioned(&self) {
        self.drawer_positioned.store(true, Ordering::SeqCst);
    }
}

/// @brief Read the live OS autostart status via `tauri-plugin-autostart`.
pub fn read_autostart_enabled(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// @brief Broadcast `state:config-updated` to all three windows and refresh the tray menu & icon.
pub fn broadcast_config_updated(app: &AppHandle, state: &AppState) -> AppConfigView {
    let autostart = read_autostart_enabled(app);
    let (config_view, pets_dir, paused, theme) = {
        let store = state.config();
        (
            store.to_view(autostart),
            store.paths().pets_dir.clone(),
            store.config().selection_paused,
            store.config().theme,
        )
    };
    let pets = list_all_pets(&pets_dir);
    let _ = app.emit(
        EVT_CONFIG_UPDATED,
        ConfigUpdatedPayload {
            config: config_view.clone(),
            pets,
        },
    );
    refresh_tray_menu(app, paused);
    apply_theme_icon(app, theme);
    config_view
}

/// @brief Update the system tray and window icons to match `theme`.
pub fn apply_theme_icon(app: &AppHandle, theme: ThemeMode) {
    let bytes = match resolve_effective_theme(theme) {
        ThemeMode::White => ICON_WHITE_BYTES,
        ThemeMode::Dark => ICON_DARK_BYTES,
        ThemeMode::Light | ThemeMode::System => ICON_LIGHT_BYTES,
    };
    let Ok(icon) = Image::from_bytes(bytes) else {
        return;
    };
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_icon(Some(icon.clone()));
    }
    for label in [WIN_PET, WIN_OVERLAY, WIN_DRAWER] {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.set_icon(icon.clone());
        }
    }
}

fn resolve_effective_theme(theme: ThemeMode) -> ThemeMode {
    if theme != ThemeMode::System {
        return theme;
    }
    if windows_prefers_light_mode() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

#[cfg(windows)]
fn windows_prefers_light_mode() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_VALUE_TYPE,
    };

    let mut hkey = HKEY::default();
    let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return true;
    }
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            Some(&mut reg_type),
            Some((&mut value as *mut u32).cast::<u8>()),
            Some(&mut size),
        )
        .is_ok()
    };
    let _ = unsafe { RegCloseKey(hkey) };
    if ok && reg_type == REG_DWORD {
        value != 0
    } else {
        true
    }
}

#[cfg(not(windows))]
fn windows_prefers_light_mode() -> bool {
    true
}

/// @brief Broadcast `state:pet-status` to all three windows.
pub fn broadcast_pet_status(app: &AppHandle, pet_state: PetState) {
    let _ = app.emit(EVT_PET_STATUS, PetStatusPayload { state: pet_state });
}

/// @brief Schedule an epoch-guarded timer reverting transient `happy`/`error` states to baseline.
pub fn schedule_pet_revert(app: AppHandle, epoch: u64, delay_ms: u64) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        let state = app.state::<AppState>();
        let paused = state.is_paused();
        let next = state.pet_status().revert_if_epoch_matches(epoch, paused);
        if let Some(reverted) = next {
            broadcast_pet_status(&app, reverted);
        }
    });
}

/// @brief Hide `overlay`, cancel any active LLM stream, preempt toast, and reset Win32 style bits.
pub fn hide_overlay_internal(app: &AppHandle, state: &AppState) {
    state.llm.cancel_active();
    state.toast().preempt();
    hide_overlay_window_only(app, state);
    let paused = state.is_paused();
    let next = state.pet_status().revert_if_thinking(paused);
    if let Some(reverted) = next {
        broadcast_pet_status(app, reverted);
    }
}

/// @brief Hide `overlay` and reset its state/Win32 bits without canceling an unrelated LLM stream.
pub fn hide_overlay_window_only(app: &AppHandle, state: &AppState) {
    let was_pet_menu = {
        let mut guard = state.overlay_state();
        let prev = *guard;
        *guard = OverlayRuntimeState::Hidden;
        prev == OverlayRuntimeState::Visible(OverlayMode::PetMenu)
    };
    if was_pet_menu {
        *lock_unpoisoned(&state.pet_menu_closed_at) = Some(Instant::now());
    }
    *state.overlay_rect() = None;
    if let Some(win) = app.get_webview_window(WIN_OVERLAY) {
        let flags = style_flags_for_state(OverlayRuntimeState::Hidden);
        let _ = win.set_focusable(false);
        if let Some(hwnd) = window_raw_hwnd(&win) {
            apply_overlay_win32_styles(hwnd, flags);
        }
        let _ = win.set_ignore_cursor_events(false);
        let _ = win.hide();
    }
}

/// @brief Display the `drawer` window, anchoring `6px` beside the pet on open while still allowing manual drags.
pub fn open_drawer_internal(
    app: &AppHandle,
    tab: DrawerTab,
    sub_tab: Option<SettingsSubTab>,
) -> Result<(), AppError> {
    let drawer = app
        .get_webview_window(WIN_DRAWER)
        .ok_or_else(|| AppError::new(ErrorCode::SystemError, "设置抽屉窗口不存在"))?;
    let state = app.state::<AppState>();
    let is_visible = drawer.is_visible().unwrap_or(false);
    let needs_layout =
        !is_visible || !state.is_drawer_positioned() || !is_drawer_on_any_monitor(app, &drawer);
    if needs_layout {
        let (x, y, phys_w, phys_h) = compute_drawer_initial_layout(app);
        let _ = drawer.set_size(PhysicalSize::new(phys_w.max(1) as u32, phys_h.max(1) as u32));
        let _ = drawer.set_position(PhysicalPosition::new(x, y));
        state.mark_drawer_positioned();
    }
    let _ = drawer.unminimize();
    let _ = drawer.show();
    let _ = drawer.set_focus();
    let _ = app.emit_to(WIN_DRAWER, EVT_DRAWER_OPEN, DrawerOpenPayload { tab, sub_tab });
    Ok(())
}

/// @brief Hide the `drawer` window if it is currently visible.
pub fn hide_drawer_internal(app: &AppHandle) {
    if let Some(drawer) = app.get_webview_window(WIN_DRAWER) {
        if drawer.is_visible().unwrap_or(false) {
            let _ = drawer.hide();
        }
    }
}

fn is_drawer_on_any_monitor(app: &AppHandle, drawer: &WebviewWindow) -> bool {
    let (Ok(pos), Ok(size)) = (drawer.outer_position(), drawer.outer_size()) else {
        return false;
    };
    if size.width == 0 || size.height == 0 {
        return false;
    }
    let cx = pos.x + (size.width as i32) / 2;
    let cy = pos.y + (size.height as i32) / 2;
    let (monitors, _, _) = all_monitors(app);
    monitors.iter().any(|wa| wa.contains(cx, cy))
}

fn compute_drawer_initial_layout(app: &AppHandle) -> (i32, i32, i32, i32) {
    let pet_rect = read_pet_rect(app);
    let pet_center = (pet_rect.x + pet_rect.width / 2, pet_rect.y + pet_rect.height / 2);
    let (work_area, scale) = monitor_for_point(app, pet_center);
    let work_logical_h = f64::from(work_area.height) / scale;
    let logical_h = (work_logical_h - DRAWER_VERTICAL_MARGIN_LOGICAL)
        .clamp(DRAWER_MIN_LOGICAL_HEIGHT, DRAWER_MAX_LOGICAL_HEIGHT);
    let phys_w = (DRAWER_LOGICAL_WIDTH * scale).round() as i32;
    let phys_h = (logical_h * scale).round() as i32;
    let (x, y) = compute_drawer_beside_pet_pos(pet_rect, (phys_w, phys_h), work_area, scale);
    (x, y, phys_w, phys_h)
}

/// @brief Toggle global selection pause, persist, broadcast config & pet baseline status.
pub fn toggle_pause_internal(app: &AppHandle, state: &AppState) {
    let next_paused = !state.is_paused();
    let patch = GeneralConfigPatch {
        selection_paused: Some(next_paused),
        ..GeneralConfigPatch::default()
    };
    if let Err(err) = state.config().update_general(patch) {
        crate::log_error!("config", "toggle selection pause failed: {err}");
        return;
    }
    let _ = broadcast_config_updated(app, state);
    if let Some(next_state) = state.pet_status().sync_pause(next_paused) {
        broadcast_pet_status(app, next_state);
    }
}

/// @brief Ensure the desktop pet window is visible and unminimized.
pub fn show_pet_window(app: &AppHandle) {
    if let Some(pet) = app.get_webview_window(WIN_PET) {
        let _ = pet.unminimize();
        let _ = pet.show();
    }
}

/// @brief Unhook global listeners, cancel active LLM streams, and exit cleanly.
pub fn quit_app_internal(app: &AppHandle, state: &AppState) {
    state.mark_quitting();
    state.llm.cancel_active();
    state.stop_hook();
    crate::log_info!("app", "shutting down selask");
    app.exit(0);
}

/// @brief Build the native Win32 menu for either the system tray or the desktop pet popup.
pub fn build_app_menu(
    app: &AppHandle,
    paused: bool,
    include_show_pet: bool,
) -> tauri::Result<Menu<tauri::Wry>> {
    let pause_label = if paused {
        "恢复划词"
    } else {
        "暂停划词"
    };
    let toggle_pause = MenuItem::with_id(app, MENU_TOGGLE_PAUSE, pause_label, true, None::<&str>)?;
    let history = MenuItem::with_id(app, MENU_OPEN_HISTORY, "历史归档", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, MENU_OPEN_SETTINGS, "设置", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "退出 SelAsk", true, None::<&str>)?;

    if include_show_pet {
        let show_pet = MenuItem::with_id(app, MENU_SHOW_PET, "显示桌宠", true, None::<&str>)?;
        let hide_pet = MenuItem::with_id(app, MENU_HIDE_TO_TRAY, "隐藏桌宠", true, None::<&str>)?;
        Menu::with_items(
            app,
            &[
                &show_pet,
                &hide_pet,
                &sep1,
                &toggle_pause,
                &history,
                &settings,
                &sep2,
                &quit,
            ],
        )
    } else {
        let hide_tray =
            MenuItem::with_id(app, MENU_HIDE_TO_TRAY, "隐藏至托盘", true, None::<&str>)?;
        Menu::with_items(
            app,
            &[&toggle_pause, &history, &settings, &sep1, &hide_tray, &quit],
        )
    }
}

/// @brief Refresh the system tray menu label and tooltip to match the current pause state.
pub fn refresh_tray_menu(app: &AppHandle, paused: bool) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    if let Ok(menu) = build_app_menu(app, paused, true) {
        let _ = tray.set_menu(Some(menu));
    }
    let tooltip = if paused {
        "SelAsk（划词已暂停）"
    } else {
        "SelAsk — 划词 AI 助手"
    };
    let _ = tray.set_tooltip(Some(tooltip));
}

/// @brief Dispatch a native tray or pet context menu item click.
pub fn handle_menu_event(app: &AppHandle, id: &str) {
    let state = app.state::<AppState>();
    match id {
        MENU_SHOW_PET => show_pet_window(app),
        MENU_HIDE_TO_TRAY => {
            if let Some(pet) = app.get_webview_window(WIN_PET) {
                let _ = pet.hide();
            }
        }
        MENU_TOGGLE_PAUSE => toggle_pause_internal(app, &state),
        MENU_OPEN_HISTORY => {
            let _ = open_drawer_internal(app, DrawerTab::History, None);
        }
        MENU_OPEN_SETTINGS => {
            let _ = open_drawer_internal(app, DrawerTab::Settings, Some(SettingsSubTab::Pet));
        }
        MENU_QUIT => quit_app_internal(app, &state),
        _ => {}
    }
}

/// @brief Read the current physical rectangle of the `pet` window (falling back to primary bottom-right).
pub fn read_pet_rect(app: &AppHandle) -> PhysicalRect {
    if let Some(pet) = app.get_webview_window(WIN_PET) {
        if let (Ok(pos), Ok(size)) = (pet.outer_position(), pet.outer_size()) {
            if size.width > 0 && size.height > 0 {
                return PhysicalRect {
                    x: pos.x,
                    y: pos.y,
                    width: size.width as i32,
                    height: size.height as i32,
                };
            }
        }
    }
    let (_, primary, scale) = all_monitors(app);
    let side = (DEFAULT_PET_LOGICAL_SIZE * scale).round() as i32;
    PhysicalRect {
        x: primary.x + primary.width - side - 18,
        y: primary.y + primary.height - side - 18,
        width: side,
        height: side,
    }
}

/// @brief Return `(all_work_areas, primary_work_area, primary_scale_factor)`.
pub fn all_monitors(app: &AppHandle) -> (Vec<PhysicalRect>, PhysicalRect, f64) {
    let monitors = app.available_monitors().unwrap_or_default();
    let mut rects = Vec::with_capacity(monitors.len());
    for monitor in &monitors {
        let wa = monitor.work_area();
        rects.push(PhysicalRect {
            x: wa.position.x,
            y: wa.position.y,
            width: wa.size.width as i32,
            height: wa.size.height as i32,
        });
    }
    let (primary_rect, primary_scale) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let wa = m.work_area();
            (
                PhysicalRect {
                    x: wa.position.x,
                    y: wa.position.y,
                    width: wa.size.width as i32,
                    height: wa.size.height as i32,
                },
                m.scale_factor().max(0.5),
            )
        })
        .unwrap_or((FALLBACK_WORK_AREA, 1.0));
    if rects.is_empty() {
        rects.push(primary_rect);
    }
    (rects, primary_rect, primary_scale)
}

/// @brief Find the monitor work area and scale factor containing physical `point`.
pub fn monitor_for_point(app: &AppHandle, point: (i32, i32)) -> (PhysicalRect, f64) {
    if let Ok(monitors) = app.available_monitors() {
        for monitor in monitors {
            let pos = monitor.position();
            let size = monitor.size();
            let bounds = PhysicalRect {
                x: pos.x,
                y: pos.y,
                width: size.width as i32,
                height: size.height as i32,
            };
            if bounds.contains(point.0, point.1) {
                let wa = monitor.work_area();
                return (
                    PhysicalRect {
                        x: wa.position.x,
                        y: wa.position.y,
                        width: wa.size.width as i32,
                        height: wa.size.height as i32,
                    },
                    monitor.scale_factor().max(0.5),
                );
            }
        }
    }
    let (_, primary, scale) = all_monitors(app);
    (primary, scale)
}

/// @brief Obtain a managed window by label or return a `SYSTEM_ERROR`.
pub fn require_window(app: &AppHandle, label: &str) -> Result<WebviewWindow, AppError> {
    app.get_webview_window(label).ok_or_else(|| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "目标窗口不可用",
            format!("missing window: {label}"),
        )
    })
}

/// @brief Return whether `overlay` is currently idle (`Hidden`) or showing a `Toast`.
pub fn overlay_accepts_toast(state: &AppState) -> bool {
    matches!(
        *state.overlay_state(),
        OverlayRuntimeState::Hidden | OverlayRuntimeState::Visible(OverlayMode::Toast)
    )
}

/// @brief Bridge connecting the background `selection_worker` thread to Tauri state and events.
pub struct TauriSelectionHost {
    app: AppHandle,
}

impl TauriSelectionHost {
    /// @brief Create a new selection host bound to `app`.
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl SelectionHost for TauriSelectionHost {
    fn snapshot(&self) -> WorkerSnapshot {
        let state = self.app.state::<AppState>();
        let (is_paused, blacklist) = {
            let store = state.config();
            let cfg = store.config();
            (cfg.selection_paused, cfg.blacklist.clone())
        };
        let mut self_hwnds = Vec::with_capacity(3);
        for label in [WIN_PET, WIN_OVERLAY, WIN_DRAWER] {
            if let Some(win) = self.app.get_webview_window(label) {
                if let Some(hwnd) = window_raw_hwnd(&win) {
                    self_hwnds.push(hwnd);
                }
            }
        }
        let overlay_dismiss_rect = *state.overlay_rect();
        let drawer_dialog_open = state.is_drawer_dialog_open();
        let drawer_dismiss_rect = if drawer_dialog_open {
            None
        } else {
            self.app.get_webview_window(WIN_DRAWER).and_then(|drawer| {
                if !drawer.is_visible().unwrap_or(false) {
                    return None;
                }
                let pos = drawer.outer_position().ok()?;
                let size = drawer.outer_size().ok()?;
                if size.width == 0 || size.height == 0 {
                    return None;
                }
                Some(PhysicalRect {
                    x: pos.x,
                    y: pos.y,
                    width: size.width as i32,
                    height: size.height as i32,
                })
            })
        };
        WorkerSnapshot {
            is_paused: is_paused || drawer_dialog_open,
            blacklist,
            self_pid: std::process::id(),
            self_hwnds,
            overlay_dismiss_rect,
            drawer_dismiss_rect,
        }
    }

    fn on_selection(&self, selection: SelectionContext) {
        // Contract: do NOT call show() or overwrite active_anchor here; frontend guards unsaved text first.
        let _ = self.app.emit_to(
            WIN_OVERLAY,
            EVT_SHOW_ACTION_BAR,
            ShowActionBarPayload { selection },
        );
    }

    fn on_request_close(&self, reason: CloseReason) {
        let _ = self
            .app
            .emit_to(WIN_OVERLAY, EVT_REQUEST_CLOSE, RequestClosePayload { reason });
    }

    fn on_drawer_outside_click(&self) {
        hide_drawer_internal(&self.app);
    }
}

/// @brief Enumerate visible desktop windows so users can pick running apps for the blacklist.
#[cfg(windows)]
pub fn list_running_desktop_apps(self_pid: u32) -> Vec<RunningAppItem> {
    use std::collections::BTreeMap;
    use std::path::Path;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible, GW_OWNER,
    };

    const SYSTEM_HOSTS: &[&str] = &[
        "applicationframehost.exe",
        "textinputhost.exe",
        "systemsettings.exe",
        "shellexperiencehost.exe",
        "searchhost.exe",
        "startmenuexperiencehost.exe",
        "lockapp.exe",
        "explorer.exe",
    ];

    struct Collector {
        self_pid: u32,
        seen: BTreeMap<String, RunningAppItem>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        if lparam.0 == 0 {
            return false.into();
        }
        let state = &mut *(lparam.0 as *mut Collector);
        if !IsWindowVisible(hwnd).as_bool() {
            return true.into();
        }
        if matches!(GetWindow(hwnd, GW_OWNER), Ok(owner) if !owner.0.is_null()) {
            return true.into();
        }
        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return true.into();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == state.self_pid {
            return true.into();
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return true.into();
        };
        let mut path_buf = vec![0u16; 512];
        let mut path_len = path_buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path_buf.as_mut_ptr()),
            &mut path_len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || path_len == 0 {
            return true.into();
        }
        let safe_len = (path_len as usize).min(path_buf.len());
        let full_path = String::from_utf16_lossy(&path_buf[..safe_len]);
        let Some(base) = Path::new(&full_path).file_name().and_then(|n| n.to_str()) else {
            return true.into();
        };
        let lower = base.to_ascii_lowercase();
        if !lower.ends_with(".exe") || SYSTEM_HOSTS.contains(&lower.as_str()) {
            return true.into();
        }
        if state.seen.contains_key(&lower) {
            return true.into();
        }
        let mut title_buf = vec![0u16; (title_len as usize).min(128) + 1];
        let copied = GetWindowTextW(hwnd, &mut title_buf);
        let title = if copied > 0 {
            String::from_utf16_lossy(&title_buf[..copied as usize])
                .trim()
                .to_string()
        } else {
            String::new()
        };
        if title.is_empty() {
            return true.into();
        }
        state.seen.insert(
            lower.clone(),
            RunningAppItem {
                process_name: lower,
                window_title: title,
            },
        );
        true.into()
    }

    let mut collector = Collector {
        self_pid,
        seen: BTreeMap::new(),
    };
    let ptr = (&mut collector as *mut Collector) as isize;
    // SAFETY: `collector` outlives the synchronous `EnumWindows` invocation.
    let _ = unsafe { EnumWindows(Some(enum_proc), LPARAM(ptr)) };
    collector.seen.into_values().collect()
}

#[cfg(not(windows))]
pub fn list_running_desktop_apps(_self_pid: u32) -> Vec<RunningAppItem> {
    Vec::new()
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
