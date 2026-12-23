//! Voice Compass のデスクトップシェル。UI（`src/`）との境界は [`commands`] と [`dto`] の IPC だけ。

pub mod commands;
pub mod devices;
pub mod diagnostics;
pub mod dto;
pub mod error;
pub mod export;
pub mod live;
pub mod presets;
pub mod render;
pub mod reveal;
pub mod throttle;

use std::sync::Arc;

#[cfg(feature = "steam-audio")]
use audio_core::AudioProcessor;
#[cfg(feature = "steam-audio")]
use live_audio::LiveSession;
use live_audio::{CpalBackend, ThreadRunner};
use offline_render::engine::TestEnginePolicy;
use tauri::{Builder, Manager as _, RunEvent, Runtime};

use crate::commands::{Presets, WebviewEvents};
use crate::devices::DeviceSource;
#[cfg(not(feature = "steam-audio"))]
use crate::live::NoHrtf;
use crate::live::{LiveController, LiveEvents, LiveHandle};
use crate::presets::PresetStore;
use crate::render::{LiveGate, RenderJobs};

/// command を登録する。テストの mock runtime でも同じ登録を使う。
pub fn register_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::list_devices,
        commands::get_diagnostics,
        commands::start_live,
        commands::stop_live,
        commands::set_parameters,
        commands::set_live_muted,
        commands::start_render,
        commands::cancel_render,
        commands::reveal_output,
        commands::export_trajectory,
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
            // HRTF でない代替は使わない。HRTF のないビルドの変換は失敗にする。
            let jobs = RenderJobs::new(TestEnginePolicy::Deny);
            let gate = jobs.live_gate();
            let events = Arc::new(WebviewEvents::new(app.handle().clone()));
            app.manage(jobs);
            app.manage(DeviceSource::system());
            app.manage(LiveHandle::spawn(move || system_controller(gate, events))?);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<LiveHandle>().shutdown();
                app.state::<RenderJobs>().shutdown();
            }
        });
}

/// 実機の backend と Steam Audio の HRTF を使う Live。
#[cfg(feature = "steam-audio")]
fn system_controller(
    gate: LiveGate,
    events: Arc<dyn LiveEvents>,
) -> LiveController<CpalBackend, ThreadRunner, impl AudioProcessor> {
    let session = LiveSession::new(CpalBackend, ThreadRunner, live_audio::hrtf_factory());
    LiveController::new(Some(session), gate, events)
}

/// HRTF のないビルドは状態機械を作らず、開始を `hrtf_unavailable` にする。代替の processor は使わない。
#[cfg(not(feature = "steam-audio"))]
fn system_controller(
    gate: LiveGate,
    events: Arc<dyn LiveEvents>,
) -> LiveController<CpalBackend, ThreadRunner, NoHrtf> {
    LiveController::new(None, gate, events)
}
