//! @brief SelAsk Tauri v2 backend entry module.

pub mod archive;
pub mod commands;
pub mod config;
pub mod error;
pub mod llm;
pub mod logging;
pub mod pets;
pub mod selection;
pub mod state;
pub mod window_mgr;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::http::{Method, Response, StatusCode};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as AutostartManagerExt};

use crate::archive::HistoryStore;
use crate::config::{resolve_runtime_paths, ConfigStore, WindowsDpapiCipher, DEFAULT_TIMEOUT_SEC};
use crate::llm::build_http_client;
use crate::pets::{resolve_pet_asset, PET_PROTOCOL_SCHEME};
use crate::selection::start_selection_service;
use crate::state::{
    all_monitors, apply_theme_icon, build_app_menu, handle_menu_event, hide_overlay_internal,
    show_pet_window, AppState, TauriSelectionHost, TRAY_ID,
};
use crate::window_mgr::{
    install_pet_work_area_clamp, resolve_pet_position, window_raw_hwnd, PET_EDGE_MARGIN_LOGICAL,
    WIN_DRAWER, WIN_OVERLAY, WIN_PET,
};

const DRAWER_BLUR_HIDE_DELAY_MS: u64 = 140;

/// @brief Start the SelAsk desktop application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Contract: single-instance plugin MUST be registered first.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_pet_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol(PET_PROTOCOL_SCHEME, |ctx, req| {
            handle_pet_protocol(ctx.app_handle(), &req)
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let state = app.state::<AppState>();
                    if !state.is_quitting() {
                        api.prevent_close();
                        if window.label() == WIN_OVERLAY {
                            hide_overlay_internal(app, &state);
                        } else {
                            let _ = window.hide();
                        }
                    }
                }
                WindowEvent::Focused(false) if window.label() == WIN_DRAWER => {
                    let app_clone = app.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(DRAWER_BLUR_HIDE_DELAY_MS)).await;
                        let state = app_clone.state::<AppState>();
                        if state.is_drawer_dialog_open() {
                            return;
                        }
                        let drawer_focused = app_clone
                            .get_webview_window(WIN_DRAWER)
                            .is_some_and(|w| w.is_focused().unwrap_or(false));
                        if !drawer_focused {
                            if let Some(drawer) = app_clone.get_webview_window(WIN_DRAWER) {
                                let _ = drawer.hide();
                            }
                        }
                    });
                }
                _ => {}
            }
        })
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .setup(|app| {
            setup_app(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_get_bootstrap,
            commands::config_update_general,
            commands::config_save_api_profile,
            commands::config_delete_api_profile,
            commands::config_save_actions,
            commands::config_reset_defaults,
            commands::system_set_autostart,
            commands::system_open_search,
            commands::system_copy_text,
            commands::system_quit,
            commands::system_list_running_apps,
            commands::system_open_path,
            commands::system_change_data_dir,
            commands::system_restart,
            commands::llm_start_stream,
            commands::llm_cancel_stream,
            commands::llm_test_connection,
            commands::llm_fetch_models,
            commands::archive_save,
            commands::archive_import_template,
            commands::history_list,
            commands::history_open_file,
            commands::history_reveal_dir,
            commands::pet_import_pack,
            commands::pet_export_template,
            commands::pet_delete_custom,
            commands::pet_save_position,
            commands::pet_clear_error,
            commands::pet_show_context_menu,
            commands::pet_exec_menu_action,
            commands::overlay_set_mode,
            commands::overlay_update_anchor,
            commands::overlay_hide,
            commands::overlay_show_toast,
            commands::drawer_open,
            commands::drawer_hide,
            commands::drawer_set_dialog_open,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run selask application");
}

fn setup_app(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("selask.exe"));
    let roaming_dir = app.path().config_dir().ok();
    let paths = resolve_runtime_paths(&exe_path, roaming_dir.as_deref());
    let config_store = ConfigStore::load(paths.clone(), Arc::new(WindowsDpapiCipher))?;
    let history_store = HistoryStore::load(&paths.data_dir);
    let http_client = build_http_client(DEFAULT_TIMEOUT_SEC)?;
    let saved_pet_pos = config_store.config().pet_position;
    let paused = config_store.config().selection_paused;
    let theme = config_store.config().theme;

    if app.autolaunch().is_enabled().unwrap_or(false) {
        if let Err(err) = app.autolaunch().enable() {
            crate::log_warn!("app", "failed to refresh autostart path: {err}");
        }
    }

    app.manage(AppState::new(config_store, history_store, http_client));
    setup_tray(app, paused)?;
    apply_theme_icon(app, theme);
    position_and_show_pet(app, saved_pet_pos);

    let hook = start_selection_service(Arc::new(TauriSelectionHost::new(app.clone())));
    app.state::<AppState>().set_hook(hook);
    crate::log_info!(
        "app",
        "selask initialized portable={} paused={}",
        paths.is_portable,
        paused
    );
    Ok(())
}

fn setup_tray(app: &AppHandle, paused: bool) -> tauri::Result<()> {
    let menu = build_app_menu(app, paused, true)?;
    let tooltip = if paused {
        "SelAsk（划词已暂停）"
    } else {
        "SelAsk — 划词 AI 助手"
    };
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(tooltip)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_pet_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    let _ = builder.build(app)?;
    Ok(())
}

fn position_and_show_pet(app: &AppHandle, saved_pos: Option<crate::config::PetPosition>) {
    let Some(pet) = app.get_webview_window(WIN_PET) else {
        return;
    };
    let size = pet.outer_size().unwrap_or(PhysicalSize::new(88, 88));
    let (monitors, primary, scale) = all_monitors(app);
    let margin = (PET_EDGE_MARGIN_LOGICAL * scale).round() as i32;
    let resolved = resolve_pet_position(
        saved_pos,
        (size.width as i32, size.height as i32),
        &monitors,
        primary,
        margin,
    );
    let _ = pet.set_position(PhysicalPosition::new(resolved.x, resolved.y));
    if let Some(hwnd) = window_raw_hwnd(&pet) {
        install_pet_work_area_clamp(hwnd);
    }
    let _ = pet.show();
}

fn handle_pet_protocol(app: &AppHandle, req: &tauri::http::Request<Vec<u8>>) -> Response<Vec<u8>> {
    if req.method() != Method::GET {
        return empty_response(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Some(state) = app.try_state::<AppState>() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let pets_dir = state.pets_dir();
    match resolve_pet_asset(&pets_dir, req.uri().path()) {
        Ok((bytes, mime)) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", mime)
            .header("X-Content-Type-Options", "nosniff")
            .header("Cache-Control", "no-cache")
            .body(bytes)
            .unwrap_or_else(|_| empty_response(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(code) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::FORBIDDEN);
            empty_response(status)
        }
    }
}

fn empty_response(status: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = status;
    response
}
