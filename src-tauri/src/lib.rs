//! Voice Compass のデスクトップシェル。UI（`src/`）との境界は [`commands`] と [`dto`] の IPC だけ。

pub mod commands;
pub mod devices;
pub mod diagnostics;
pub mod dto;
pub mod error;
pub mod export;
#[cfg(feature = "live")]
pub mod live;
pub mod presets;
pub mod render;
pub mod reveal;
pub mod throttle;

use offline_render::engine::TestEnginePolicy;
use tauri::{Builder, Manager as _, RunEvent, Runtime};

use crate::commands::Presets;
use crate::devices::DeviceSource;
use crate::presets::PresetStore;
use crate::render::RenderJobs;

/// command を登録する。テストの mock runtime でも同じ登録を使う。
pub fn register_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::app_features,
        commands::list_devices,
        commands::get_diagnostics,
        #[cfg(feature = "live")]
        commands::start_live,
        #[cfg(feature = "live")]
        commands::stop_live,
        #[cfg(feature = "live")]
        commands::set_parameters,
        #[cfg(feature = "live")]
        commands::set_live_muted,
        #[cfg(feature = "live")]
        commands::start_recording,
        #[cfg(feature = "live")]
        commands::stop_recording,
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
            #[cfg(feature = "live")]
            live_setup::start(app.handle(), jobs.live_gate())?;
            app.manage(jobs);
            app.manage(DeviceSource::system());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                #[cfg(feature = "live")]
                app.state::<live::LiveHandle>().shutdown();
                app.state::<RenderJobs>().shutdown();
            }
        });
}

/// Live の制御 thread の起動（feature `live`）。
#[cfg(feature = "live")]
mod live_setup {
    use std::sync::Arc;

    #[cfg(feature = "steam-audio")]
    use audio_core::AudioProcessor;
    #[cfg(feature = "steam-audio")]
    use live_audio::LiveSession;
    use live_audio::{CpalBackend, ThreadRunner};
    use tauri::{AppHandle, Manager as _, Runtime};

    use crate::commands::WebviewEvents;
    #[cfg(not(feature = "steam-audio"))]
    use crate::live::NoHrtf;
    use crate::live::{LiveController, LiveEvents, LiveHandle};
    use crate::render::LiveGate;

    pub(crate) fn start<R: Runtime>(app: &AppHandle<R>, gate: LiveGate) -> std::io::Result<()> {
        let events = Arc::new(WebviewEvents::new(app.clone()));
        app.manage(LiveHandle::spawn(move || controller(gate, events))?);
        Ok(())
    }

    /// 実機の backend と Steam Audio の HRTF を使う Live。
    #[cfg(feature = "steam-audio")]
    fn controller(
        gate: LiveGate,
        events: Arc<dyn LiveEvents>,
    ) -> LiveController<CpalBackend, ThreadRunner, impl AudioProcessor> {
        let session = LiveSession::new(CpalBackend, ThreadRunner, live_audio::hrtf_factory());
        LiveController::new(Some(session), gate, events)
    }

    /// HRTF のないビルドは状態機械を作らず、開始を `hrtf_unavailable` にする。代替の processor は
    /// 使わない。
    #[cfg(not(feature = "steam-audio"))]
    fn controller(
        gate: LiveGate,
        events: Arc<dyn LiveEvents>,
    ) -> LiveController<CpalBackend, ThreadRunner, NoHrtf> {
        LiveController::new(None, gate, events)
    }
}
