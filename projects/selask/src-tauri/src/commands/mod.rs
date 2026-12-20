//! @brief All 28 Tauri IPC command handlers matching `接口契约.md §3`.

pub mod search;

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_opener::OpenerExt;

use crate::archive::{save_archive, ArchiveSaveInput, HistoryEntry, RevealTarget, SelectionContext};
use crate::commands::search::build_search_url;
use crate::config::{
    default_roaming_data_dir, migrate_and_set_data_dir, ActionItem, ApiProfileUpsertInput,
    AppConfigView, GeneralConfigPatch, PetState, ResetScope, DEFAULT_ACTIVE_PET_ID,
};
use crate::error::{AppError, ErrorCode};
use crate::llm::{
    execute_stream, fetch_models, test_connection, validate_stream_args,
    validate_test_connection_selector, ChatMessage, Either, LlmStreamEvent, LlmStreamRequest,
};
use crate::pets::{delete_custom_pet, export_pet_template, import_pet_pack, list_all_pets, PetSummary};
use crate::selection::clipboard::write_clipboard_text;
use crate::selection::worker::{CloseReason, PhysicalRect};
use crate::state::{
    broadcast_config_updated, broadcast_pet_status, handle_menu_event, hide_drawer_internal,
    hide_overlay_internal, hide_overlay_window_only, list_running_desktop_apps, monitor_for_point,
    open_drawer_internal, overlay_accepts_toast, quit_app_internal, read_autostart_enabled,
    read_pet_rect, require_window, schedule_pet_revert, AppState, DrawerTab,
    HistoryUpdatedPayload, LlmChunkPayload, LlmDonePayload, LlmErrorPayload, RequestClosePayload,
    RunningAppItem, SettingsSubTab, ShowToastPayload, ToastKind, EVT_HISTORY_UPDATED,
    EVT_LLM_CHUNK, EVT_LLM_DONE, EVT_LLM_ERROR, EVT_REQUEST_CLOSE, EVT_SHOW_PET_MENU,
    EVT_SHOW_TOAST,
};
use crate::window_mgr::{
    apply_overlay_win32_styles, compute_overlay_pos, compute_pet_menu_pos, compute_toast_pos,
    snap_pet_to_edge, style_flags_for_state, window_raw_hwnd, OverlayMode, OverlayRuntimeState,
    DEFAULT_TOAST_DURATION_MS, PET_EDGE_MARGIN_LOGICAL, PET_ERROR_REVERT_MS, PET_HAPPY_REVERT_MS,
    POPUP_GAP_LOGICAL, WIN_DRAWER, WIN_OVERLAY, WIN_PET,
};

const MIN_OVERLAY_LOGICAL: f64 = 16.0;
const MAX_OVERLAY_LOGICAL: f64 = 1600.0;
const MIN_TOAST_DURATION_MS: u64 = 500;
const MAX_TOAST_DURATION_MS: u64 = 15_000;
const MAX_IMPORT_TEMPLATE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedTemplateResult {
    pub content: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub config: AppConfigView,
    pub pets: Vec<PetSummary>,
    pub pet_state: PetState,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestConnectionResult {
    pub ok: bool,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PetImportResult {
    pub pet: PetSummary,
    pub pets: Vec<PetSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PetDeleteResult {
    pub pets: Vec<PetSummary>,
    pub config: AppConfigView,
}

/// @brief Return initial configuration view, available pets, and current pet status.
#[tauri::command]
pub fn app_get_bootstrap(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BootstrapPayload, AppError> {
    let autostart = read_autostart_enabled(&app);
    let (config, pets_dir) = {
        let store = state.config();
        (store.to_view(autostart), store.paths().pets_dir.clone())
    };
    let pets = list_all_pets(&pets_dir);
    let pet_state = state.pet_status().current();
    Ok(BootstrapPayload {
        config,
        pets,
        pet_state,
    })
}

/// @brief Apply a validated partial update to general application settings.
#[tauri::command]
pub fn config_update_general(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: GeneralConfigPatch,
) -> Result<AppConfigView, AppError> {
    if let Some(ref pet_id) = patch.active_pet_id {
        let trimmed = pet_id.trim();
        let pets = list_all_pets(&state.pets_dir());
        if !pets.iter().any(|p| p.id == trimmed) {
            return Err(AppError::new(ErrorCode::PetNotFound, "指定的宠物不存在"));
        }
    }
    let next_paused = patch.selection_paused;
    state.config().update_general(patch)?;
    let view = broadcast_config_updated(&app, &state);
    if let Some(paused) = next_paused {
        if let Some(next_state) = state.pet_status().sync_pause(paused) {
            broadcast_pet_status(&app, next_state);
        }
    }
    Ok(view)
}

/// @brief Create or update an API profile with DPAPI encryption and three-state `apiKey` handling.
#[tauri::command]
pub fn config_save_api_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ApiProfileUpsertInput,
) -> Result<AppConfigView, AppError> {
    state.config().save_api_profile(input)?;
    Ok(broadcast_config_updated(&app, &state))
}

/// @brief Delete an API profile and clear references from actions and archive annotation config.
#[tauri::command]
pub fn config_delete_api_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<AppConfigView, AppError> {
    state.config().delete_api_profile(&profile_id)?;
    Ok(broadcast_config_updated(&app, &state))
}

/// @brief Validate and replace the configured action bar items.
#[tauri::command]
pub fn config_save_actions(
    app: AppHandle,
    state: State<'_, AppState>,
    actions: Vec<ActionItem>,
) -> Result<AppConfigView, AppError> {
    state.config().save_actions(actions)?;
    Ok(broadcast_config_updated(&app, &state))
}

/// @brief Reset the specified configuration scope (`actions` or `archive_template`) to defaults.
#[tauri::command]
pub fn config_reset_defaults(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: ResetScope,
) -> Result<AppConfigView, AppError> {
    state.config().reset_defaults(scope)?;
    Ok(broadcast_config_updated(&app, &state))
}

/// @brief Enable or disable Windows startup launch for the current executable path.
#[tauri::command]
pub fn system_set_autostart(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<AppConfigView, AppError> {
    let result = if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    if let Err(err) = result {
        return Err(AppError::with_detail(
            ErrorCode::SystemError,
            "更新开机自启设置失败",
            format!("autostart toggle failed: {err}"),
        ));
    }
    Ok(broadcast_config_updated(&app, &state))
}

/// @brief Validate a search URL template, percent-encode `query`, and open in the default browser.
#[tauri::command]
pub fn system_open_search(
    app: AppHandle,
    url_template: String,
    query: String,
) -> Result<(), AppError> {
    let url = build_search_url(&url_template, &query)?;
    app.opener().open_url(&url, None::<&str>).map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "打开默认浏览器失败",
            format!("open_url failed: {err}"),
        )
    })
}

/// @brief Write UTF-16 text to the system clipboard without requiring window focus.
#[tauri::command]
pub fn system_copy_text(text: String) -> Result<(), AppError> {
    write_clipboard_text(&text)
}

/// @brief Unhook listeners, cancel active streams, and quit SelAsk immediately.
#[tauri::command]
pub fn system_quit(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    quit_app_internal(&app, &state);
    Ok(())
}

/// @brief List currently running desktop applications with visible top-level windows.
#[tauri::command]
pub fn system_list_running_apps() -> Result<Vec<RunningAppItem>, AppError> {
    Ok(list_running_desktop_apps(std::process::id()))
}

/// @brief Open a local folder or file path in Windows File Explorer.
#[tauri::command]
pub fn system_open_path(app: AppHandle, path: String) -> Result<(), AppError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(ErrorCode::ConfigInvalid, "路径不能为空"));
    }
    app.opener()
        .open_path(trimmed, None::<&str>)
        .map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "打开目录失败",
                format!("open_path failed: {err}"),
            )
        })
}

/// @brief Migrate config/history/pets to a custom directory for standard installations (takes effect after restart).
#[tauri::command]
pub fn system_change_data_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    target_dir: String,
) -> Result<String, AppError> {
    let (is_portable, app_dir, current_data_dir) = {
        let store = state.config();
        let p = store.paths();
        (p.is_portable, p.app_dir.clone(), p.data_dir.clone())
    };
    if is_portable {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "便携版固定使用程序同级 data 目录，无需更改",
        ));
    }
    let roaming_dir = app.path().config_dir().ok();
    let default_roaming = default_roaming_data_dir(&app_dir, roaming_dir.as_deref());
    let next = migrate_and_set_data_dir(
        &current_data_dir,
        &default_roaming,
        Path::new(target_dir.trim()),
    )?;
    Ok(next.to_string_lossy().into_owned())
}

/// @brief Gracefully stop hooks and streams, then restart SelAsk.
#[tauri::command]
pub fn system_restart(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    state.mark_quitting();
    state.llm.cancel_active();
    state.stop_hook();
    app.restart();
}

/// @brief Start a streaming LLM request identified by the caller-generated `request_id`.
#[tauri::command]
pub fn llm_start_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
    profile_id: String,
    system_prompt: Option<String>,
    messages: Vec<ChatMessage>,
) -> Result<(), AppError> {
    validate_stream_args(&request_id, &messages)?;
    let profile = state.config().resolve_llm_profile(&profile_id)?;
    let cancel = state.llm.register_stream(request_id.clone());
    state.pet_status().set_state(PetState::Thinking);
    broadcast_pet_status(&app, PetState::Thinking);

    let http = state.http.clone();
    let req = LlmStreamRequest {
        request_id: request_id.clone(),
        profile,
        system_prompt,
        messages,
    };

    tauri::async_runtime::spawn(async move {
        let app_for_cb = app.clone();
        execute_stream(&http, req, cancel, move |event| {
            handle_stream_event(&app_for_cb, &request_id, event);
        })
        .await;
    });
    Ok(())
}

fn handle_stream_event(app: &AppHandle, request_id: &str, event: LlmStreamEvent) {
    let state = app.state::<AppState>();
    match event {
        LlmStreamEvent::Chunk { delta } => {
            let _ = app.emit_to(
                WIN_OVERLAY,
                EVT_LLM_CHUNK,
                LlmChunkPayload {
                    request_id: request_id.to_string(),
                    delta,
                },
            );
        }
        LlmStreamEvent::Done { finish_reason } => {
            let _ = app.emit_to(
                WIN_OVERLAY,
                EVT_LLM_DONE,
                LlmDonePayload {
                    request_id: request_id.to_string(),
                    finish_reason,
                },
            );
            if state.llm.finish_if_active(request_id) {
                let paused = state.is_paused();
                if let Some(next) = state.pet_status().revert_if_thinking(paused) {
                    broadcast_pet_status(app, next);
                }
            }
        }
        LlmStreamEvent::Error(error) => {
            let is_cancelled = error.code == ErrorCode::LlmCancelled;
            let _ = app.emit_to(
                WIN_OVERLAY,
                EVT_LLM_ERROR,
                LlmErrorPayload {
                    request_id: request_id.to_string(),
                    error,
                },
            );
            if state.llm.finish_if_active(request_id) {
                let paused = state.is_paused();
                if is_cancelled {
                    if let Some(next) = state.pet_status().revert_if_thinking(paused) {
                        broadcast_pet_status(app, next);
                    }
                } else {
                    let epoch = state.pet_status().set_state(PetState::Error);
                    broadcast_pet_status(app, PetState::Error);
                    schedule_pet_revert(app.clone(), epoch, PET_ERROR_REVERT_MS);
                }
            }
        }
    }
}

/// @brief Cancel an active LLM stream matching `request_id` and revert `thinking` pet state.
#[tauri::command]
pub fn llm_cancel_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
) -> Result<(), AppError> {
    if state.llm.cancel_stream(&request_id) {
        let paused = state.is_paused();
        if let Some(next) = state.pet_status().revert_if_thinking(paused) {
            broadcast_pet_status(&app, next);
        }
    }
    Ok(())
}

/// @brief Probe connectivity for either a saved profile or an unsaved draft without touching active streams.
#[tauri::command]
pub async fn llm_test_connection(
    state: State<'_, AppState>,
    profile_id: Option<String>,
    draft: Option<ApiProfileUpsertInput>,
) -> Result<TestConnectionResult, AppError> {
    let selector = validate_test_connection_selector(profile_id, draft)?;
    let profile = {
        let store = state.config();
        match selector {
            Either::Left(id) => store.resolve_llm_profile(&id)?,
            Either::Right(input) => store.resolve_draft_llm_profile(&input)?,
        }
    };
    let client = state.http.clone();
    let latency_ms = test_connection(&client, profile).await?;
    Ok(TestConnectionResult {
        ok: true,
        latency_ms,
    })
}

/// @brief Fetch available model IDs from `{baseUrl}/models` using a saved ID or draft credentials.
#[tauri::command]
pub async fn llm_fetch_models(
    state: State<'_, AppState>,
    profile_id: Option<String>,
    draft: Option<ApiProfileUpsertInput>,
) -> Result<Vec<String>, AppError> {
    let selector = validate_test_connection_selector(profile_id, draft)?;
    let profile = {
        let store = state.config();
        match selector {
            Either::Left(id) => store.resolve_llm_profile(&id)?,
            Either::Right(input) => store.resolve_draft_for_models(&input)?,
        }
    };
    let client = state.http.clone();
    fetch_models(&client, profile).await
}

/// @brief Import a local `.md`/`.txt` archive template file (`<= 64 KiB`, UTF-8, strips optional BOM).
#[tauri::command]
pub fn archive_import_template(source_path: String) -> Result<ImportedTemplateResult, AppError> {
    let path = Path::new(source_path.trim());
    let meta = fs::metadata(path).map_err(|err| {
        AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "无法读取所选模板文件",
            format!("read template metadata failed: {err}"),
        )
    })?;
    if !meta.is_file() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "所选路径不是有效文件",
        ));
    }
    if meta.len() > MAX_IMPORT_TEMPLATE_BYTES {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "模板文件过大（上限 64 KB）",
        ));
    }
    let raw = fs::read(path).map_err(|err| {
        AppError::with_detail(
            ErrorCode::ConfigInvalid,
            "读取模板文件失败",
            format!("read template file failed: {err}"),
        )
    })?;
    let text = String::from_utf8(raw).map_err(|_| {
        AppError::new(ErrorCode::ConfigInvalid, "模板文件必须是 UTF-8 编码文本")
    })?;
    let content = text.strip_prefix('\u{FEFF}').unwrap_or(&text).to_string();
    if content.trim().is_empty() {
        return Err(AppError::new(
            ErrorCode::ConfigInvalid,
            "导入的模板文件内容不能为空",
        ));
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("template.md")
        .to_string();
    Ok(ImportedTemplateResult { content, file_name })
}

/// @brief Render, append, and index a Markdown archive entry, then trigger `happy` pet status.
#[tauri::command]
pub fn archive_save(
    app: AppHandle,
    state: State<'_, AppState>,
    selection: SelectionContext,
    action_name: String,
    ai_note: String,
    follow_ups: Vec<ChatMessage>,
    reflection: String,
) -> Result<HistoryEntry, AppError> {
    let archive_cfg = state.config().config().archive.clone();
    let input = ArchiveSaveInput {
        selection: &selection,
        action_name: &action_name,
        ai_note: &ai_note,
        follow_ups: &follow_ups,
        reflection: &reflection,
    };
    let entry = {
        let mut history = state.history();
        save_archive(&archive_cfg, &mut history, &input)?
    };
    let epoch = state.pet_status().set_state(PetState::Happy);
    broadcast_pet_status(&app, PetState::Happy);
    schedule_pet_revert(app.clone(), epoch, PET_HAPPY_REVERT_MS);
    let _ = app.emit_to(
        WIN_DRAWER,
        EVT_HISTORY_UPDATED,
        HistoryUpdatedPayload {
            entry: entry.clone(),
        },
    );
    Ok(entry)
}

/// @brief List archived history entries in reverse chronological order.
#[tauri::command]
pub fn history_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<HistoryEntry>, AppError> {
    Ok(state.history().list(limit))
}

/// @brief Open an archived Markdown file using the OS default application.
#[tauri::command]
pub fn history_open_file(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
) -> Result<(), AppError> {
    let target = state.history().resolve_open_target(&entry_id)?;
    app.opener()
        .open_path(target.to_string_lossy(), None::<&str>)
        .map_err(|err| {
            AppError::with_detail(
                ErrorCode::SystemError,
                "打开归档文件失败",
                format!("open_path failed: {err}"),
            )
        })
}

/// @brief Reveal an archived file in Explorer, falling back to its parent directory if deleted.
#[tauri::command]
pub fn history_reveal_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
) -> Result<(), AppError> {
    let target = state.history().resolve_reveal_target(&entry_id)?;
    let res = match target {
        RevealTarget::File(path) => app.opener().reveal_item_in_dir(&path),
        RevealTarget::ParentDir(dir) => app.opener().open_path(dir.to_string_lossy(), None::<&str>),
    };
    res.map_err(|err| {
        AppError::with_detail(
            ErrorCode::SystemError,
            "打开归档目录失败",
            format!("reveal target failed: {err}"),
        )
    })
}

/// @brief Validate and import a custom pet pack from a `pet.json` path or directory.
#[tauri::command]
pub fn pet_import_pack(
    app: AppHandle,
    state: State<'_, AppState>,
    source_path: String,
) -> Result<PetImportResult, AppError> {
    let pets_dir = state.pets_dir();
    let pet = import_pet_pack(Path::new(&source_path), &pets_dir)?;
    let _ = broadcast_config_updated(&app, &state);
    let pets = list_all_pets(&pets_dir);
    Ok(PetImportResult { pet, pets })
}

/// @brief Delete an imported custom pet pack, resetting active pet to `"octo"` if it was active.
#[tauri::command]
pub fn pet_delete_custom(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> Result<PetDeleteResult, AppError> {
    let pets_dir = state.pets_dir();
    delete_custom_pet(&pet_id, &pets_dir)?;
    {
        let mut store = state.config();
        if store.config().active_pet_id == pet_id {
            store.set_active_pet_id(DEFAULT_ACTIVE_PET_ID)?;
        }
    }
    let config = broadcast_config_updated(&app, &state);
    let pets = list_all_pets(&pets_dir);
    Ok(PetDeleteResult { pets, config })
}

/// @brief Snap the desktop pet to the nearest horizontal screen edge, move it, and persist.
#[tauri::command]
pub fn pet_save_position(
    app: AppHandle,
    state: State<'_, AppState>,
    x: i32,
    y: i32,
) -> Result<(), AppError> {
    let pet = require_window(&app, WIN_PET)?;
    let size = pet.outer_size().unwrap_or(PhysicalSize::new(88, 88));
    let pet_size = (size.width as i32, size.height as i32);
    let center = (x + pet_size.0 / 2, y + pet_size.1 / 2);
    let (work_area, scale) = monitor_for_point(&app, center);
    let margin = (PET_EDGE_MARGIN_LOGICAL * scale).round() as i32;
    let snapped = snap_pet_to_edge((x, y), pet_size, work_area, margin);
    let _ = pet.set_position(PhysicalPosition::new(snapped.x, snapped.y));
    state.config().set_pet_position(snapped)?;
    hide_drawer_internal(&app);
    Ok(())
}

/// @brief Export an editable custom pet template folder (manifest, SVGs, spec) and open it.
#[tauri::command]
pub fn pet_export_template(app: AppHandle, target_dir: String) -> Result<String, AppError> {
    let out_dir = export_pet_template(Path::new(target_dir.trim()))?;
    let _ = app
        .opener()
        .open_path(out_dir.to_string_lossy(), None::<&str>);
    Ok(out_dir.to_string_lossy().into_owned())
}

/// @brief Clear a transient `error` pet status back to the baseline `idle`/`sleep` state.
#[tauri::command]
pub fn pet_clear_error(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let paused = state.is_paused();
    if let Some(next) = state.pet_status().clear_error(paused) {
        broadcast_pet_status(&app, next);
    }
    Ok(())
}

/// @brief Toggle the themed custom context menu anchored beside the desktop pet.
#[tauri::command]
pub fn pet_show_context_menu(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    if *state.overlay_state() == OverlayRuntimeState::Visible(OverlayMode::PetMenu) {
        hide_overlay_internal(&app, &state);
        let _ = app.emit_to(
            WIN_OVERLAY,
            EVT_REQUEST_CLOSE,
            RequestClosePayload {
                reason: CloseReason::OutsideClick,
            },
        );
        return Ok(());
    }
    if state.was_pet_menu_closed_within(Duration::from_millis(250)) {
        return Ok(());
    }
    let _ = app.emit_to(WIN_OVERLAY, EVT_SHOW_PET_MENU, ());
    Ok(())
}

/// @brief Execute a desktop pet custom menu action and dismiss the menu overlay.
#[tauri::command]
pub fn pet_exec_menu_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action_id: String,
) -> Result<(), AppError> {
    hide_overlay_internal(&app, &state);
    handle_menu_event(&app, action_id.trim());
    Ok(())
}

/// @brief Switch the reusable `overlay` window mode, Win32 extended styles, size, position, and visibility.
#[tauri::command]
pub fn overlay_set_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: OverlayMode,
    logical_width: f64,
    logical_height: f64,
) -> Result<(), AppError> {
    if mode == OverlayMode::Toast {
        if !overlay_accepts_toast(&state) {
            return Ok(());
        }
    } else {
        state.toast().preempt();
    }

    let overlay = require_window(&app, WIN_OVERLAY)?;
    let w_logical = sanitize_logical(logical_width);
    let h_logical = sanitize_logical(logical_height);

    let (x, y, phys_w, phys_h) = match mode {
        OverlayMode::Toast => {
            let pet_rect = read_pet_rect(&app);
            let center = (pet_rect.x + pet_rect.width / 2, pet_rect.y + pet_rect.height / 2);
            let (work_area, scale) = monitor_for_point(&app, center);
            let pw = (w_logical * scale).round() as i32;
            let ph = (h_logical * scale).round() as i32;
            let gap = (POPUP_GAP_LOGICAL * scale).round() as i32;
            let (px, py) = compute_toast_pos(pet_rect, (pw, ph), work_area, gap);
            (px, py, pw, ph)
        }
        OverlayMode::PetMenu => {
            let pet_rect = read_pet_rect(&app);
            let center = (pet_rect.x + pet_rect.width / 2, pet_rect.y + pet_rect.height / 2);
            let (work_area, scale) = monitor_for_point(&app, center);
            let pw = (w_logical * scale).round() as i32;
            let ph = (h_logical * scale).round() as i32;
            let (px, py) = compute_pet_menu_pos(pet_rect, (pw, ph), work_area, scale);
            (px, py, pw, ph)
        }
        OverlayMode::ActionBar | OverlayMode::BubblePassive | OverlayMode::BubbleInteractive => {
            let anchor = *state.active_anchor();
            let (work_area, scale) = monitor_for_point(&app, anchor);
            let pw = (w_logical * scale).round() as i32;
            let ph = (h_logical * scale).round() as i32;
            let gap = (POPUP_GAP_LOGICAL * scale).round() as i32;
            let (px, py) = compute_overlay_pos(anchor, (pw, ph), work_area, gap);
            (px, py, pw, ph)
        }
    };

    let runtime_state = OverlayRuntimeState::Visible(mode);
    let flags = style_flags_for_state(runtime_state);
    let _ = overlay.set_focusable(!flags.no_activate);
    if let Some(hwnd) = window_raw_hwnd(&overlay) {
        apply_overlay_win32_styles(hwnd, flags);
    }
    let _ = overlay.set_ignore_cursor_events(flags.transparent);
    let _ = overlay.set_size(PhysicalSize::new(phys_w.max(1) as u32, phys_h.max(1) as u32));
    let _ = overlay.set_position(PhysicalPosition::new(x, y));

    *state.overlay_state() = runtime_state;
    *state.overlay_rect() = if mode == OverlayMode::Toast {
        None
    } else {
        Some(PhysicalRect {
            x,
            y,
            width: phys_w,
            height: phys_h,
        })
    };

    let _ = overlay.show();
    if flags.should_focus {
        let _ = overlay.set_focus();
    }
    Ok(())
}

/// @brief Update the cached physical-pixel anchor for the `overlay` window.
#[tauri::command]
pub fn overlay_update_anchor(state: State<'_, AppState>, x: i32, y: i32) -> Result<(), AppError> {
    *state.active_anchor() = (x, y);
    Ok(())
}

/// @brief Hide the `overlay` window, cancel any active stream, and reset Win32 styles.
#[tauri::command]
pub fn overlay_hide(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    hide_overlay_internal(&app, &state);
    Ok(())
}

/// @brief Trigger a click-through toast pill when the `overlay` is hidden or already showing a toast.
#[tauri::command]
pub fn overlay_show_toast(
    app: AppHandle,
    state: State<'_, AppState>,
    message: String,
    duration_ms: Option<u64>,
    kind: Option<ToastKind>,
) -> Result<(), AppError> {
    if !overlay_accepts_toast(&state) {
        return Ok(());
    }
    let epoch = state.toast().begin();
    let _ = app.emit_to(
        WIN_OVERLAY,
        EVT_SHOW_TOAST,
        ShowToastPayload {
            message,
            kind: kind.unwrap_or(ToastKind::Ok),
        },
    );
    let wait_ms = duration_ms
        .unwrap_or(DEFAULT_TOAST_DURATION_MS)
        .clamp(MIN_TOAST_DURATION_MS, MAX_TOAST_DURATION_MS);

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        let state = app.state::<AppState>();
        if state.toast().finish_if_epoch_matches(epoch)
            && *state.overlay_state() == OverlayRuntimeState::Visible(OverlayMode::Toast)
        {
            hide_overlay_window_only(&app, &state);
        }
    });
    Ok(())
}

/// @brief Position and open the `drawer` window on the specified tab/sub-tab.
#[tauri::command]
pub fn drawer_open(
    app: AppHandle,
    tab: DrawerTab,
    sub_tab: Option<SettingsSubTab>,
) -> Result<(), AppError> {
    open_drawer_internal(&app, tab, sub_tab)
}

/// @brief Hide the `drawer` window.
#[tauri::command]
pub fn drawer_hide(app: AppHandle) -> Result<(), AppError> {
    if let Some(drawer) = app.get_webview_window(WIN_DRAWER) {
        let _ = drawer.hide();
    }
    Ok(())
}

/// @brief Track native picker dialog lifetime from `drawer` so focus loss never auto-hides it.
#[tauri::command]
pub fn drawer_set_dialog_open(state: State<'_, AppState>, open: bool) -> Result<(), AppError> {
    state.set_drawer_dialog_open(open);
    Ok(())
}

fn sanitize_logical(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(MIN_OVERLAY_LOGICAL, MAX_OVERLAY_LOGICAL)
    } else {
        MIN_OVERLAY_LOGICAL
    }
}
