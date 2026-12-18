#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;

use selask_lib::config::resolve_runtime_paths;
use selask_lib::window_mgr::ensure_webview2_or_prompt;

fn main() {
    if !ensure_webview2_or_prompt() {
        return;
    }

    if let Ok(exe_path) = std::env::current_exe() {
        let paths = resolve_runtime_paths(&exe_path, None);
        if paths.is_portable {
            let _ = fs::create_dir_all(&paths.webview2_data_dir);
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &paths.webview2_data_dir);
        }
    }

    selask_lib::run();
}
