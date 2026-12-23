//! Voice Compass のデスクトップシェル。UI（`src/`）との境界は [`commands`] と [`dto`] の IPC だけ。

pub mod commands;
pub mod dto;
pub mod error;
pub mod presets;
pub mod throttle;

use tauri::{Builder, Manager as _, Runtime};

use crate::commands::Presets;
use crate::presets::PresetStore;

/// command を登録する。テストの mock runtime でも同じ登録を使う。
pub fn register_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::list_devices,
        commands::start_live,
        commands::stop_live,
        commands::set_parameters,
        commands::start_render,
        commands::cancel_render,
        commands::list_presets,
        commands::save_preset,
        commands::delete_preset,
    ])
}

/// Tauri アプリを起動する。
///
/// # Panics
///
/// Tauri アプリケーションの実行に失敗したときに panic する。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    register_commands(tauri::Builder::default())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let directory = app.path().app_data_dir()?.join("presets");
            app.manage(Presets::new(PresetStore::new(directory)));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
