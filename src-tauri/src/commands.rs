//! UI が invoke する command（e05-desktop-ui の tauri-ipc）。
//!
//! 引数は検証してから使う。Live の command は制御 thread の結果を待つので、UI の thread を
//! 止めないように async にする。

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use audio_io::Overwrite;
use serde_json::Value;
use tauri::{AppHandle, Emitter as _, Runtime, State};

use crate::devices::DeviceSource;
use crate::dto::{
    AppFeatures, CancelRenderRequest, DeletePresetRequest, DeviceList, Diagnostics,
    ExportTrajectoryRequest, PresetList, RenderProgressEvent, RevealOutputRequest, SCHEMA_VERSION,
    SavePresetRequest, StartRenderRequest, StartRenderResponse, decode,
};
#[cfg(feature = "live")]
use crate::dto::{
    EngineErrorEvent, EngineStateEvent, LevelsEvent, RecordingStateEvent, SetLiveMutedRequest,
    SetParametersRequest, StartLiveRequest, StartRecordingRequest, StopLiveRequest,
    StopRecordingRequest,
};
use crate::error::IpcError;
use crate::export::write_trajectory;
#[cfg(feature = "live")]
use crate::live::{LiveEvents, LiveHandle};
use crate::presets::PresetStore;
use crate::render::{RenderEvents, RenderJobs};
use crate::reveal::in_finder;

/// event を `WebView` に送る。
#[derive(Debug)]
pub(crate) struct WebviewEvents<R: Runtime>(AppHandle<R>);

impl<R: Runtime> WebviewEvents<R> {
    pub(crate) const fn new(app: AppHandle<R>) -> Self {
        Self(app)
    }
}

#[cfg(feature = "live")]
impl<R: Runtime> LiveEvents for WebviewEvents<R> {
    fn engine_state(&self, event: EngineStateEvent) {
        // 送れないのはアプリの終了中だけで、知らせる先がない。
        drop(self.0.emit("engine_state", event));
    }

    fn engine_error(&self, event: EngineErrorEvent) {
        drop(self.0.emit("engine_error", event));
    }

    fn levels(&self, event: LevelsEvent) {
        drop(self.0.emit("levels", event));
    }

    fn recording_state(&self, event: RecordingStateEvent) {
        drop(self.0.emit("recording_state", event));
    }
}

impl<R: Runtime> RenderEvents for WebviewEvents<R> {
    fn render_progress(&self, event: RenderProgressEvent) {
        // 送れないのはアプリの終了中だけで、知らせる先がない。
        drop(self.0.emit("render_progress", event));
    }
}

/// command が共有する preset の保存先。
#[derive(Debug)]
pub struct Presets(Mutex<PresetStore>);

impl Presets {
    /// `store` を共有する。
    #[must_use]
    pub const fn new(store: PresetStore) -> Self {
        Self(Mutex::new(store))
    }

    /// 保存先は操作の途中の状態を持たないので、poison しても使い続ける。
    fn lock(&self) -> MutexGuard<'_, PresetStore> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// このビルドで有効な機能。画面は、ここにない機能を出さない。
#[tauri::command]
#[must_use]
pub const fn app_features() -> AppFeatures {
    AppFeatures {
        schema_version: SCHEMA_VERSION,
        live: cfg!(feature = "live"),
    }
}

/// HRTF エンジンの診断。
#[tauri::command(async)]
#[must_use]
pub fn get_diagnostics() -> Diagnostics {
    crate::diagnostics::diagnose()
}

/// 音声デバイスの一覧。
///
/// # Errors
/// どの host の一覧も取得できないとき。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn list_devices(devices: State<'_, DeviceSource>) -> Result<DeviceList, IpcError> {
    devices.list()
}

#[cfg(feature = "live")]
/// Live を開始する。出力はミュートで始まる。
///
/// # Errors
/// 引数の不正と、[`LiveHandle::start`] の失敗。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn start_live(request: Value, live: State<'_, LiveHandle>) -> Result<(), IpcError> {
    live.start(decode::<StartLiveRequest>(request)?)
}

#[cfg(feature = "live")]
/// Live を停止する。
///
/// # Errors
/// 引数の不正と、[`LiveHandle::stop`] の失敗。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn stop_live(request: Value, live: State<'_, LiveHandle>) -> Result<(), IpcError> {
    decode::<StopLiveRequest>(request)?;
    live.stop()
}

#[cfg(feature = "live")]
/// Live の位置を変える。
///
/// # Errors
/// 引数の不正と、[`LiveHandle::set_position`] の失敗。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn set_parameters(request: Value, live: State<'_, LiveHandle>) -> Result<(), IpcError> {
    let request = decode::<SetParametersRequest>(request)?;
    live.set_position(request.position.params()?)
}

#[cfg(feature = "live")]
/// Live のミュートを掛ける、または解く。
///
/// # Errors
/// 引数の不正と、[`LiveHandle::set_muted`] の失敗。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn set_live_muted(request: Value, live: State<'_, LiveHandle>) -> Result<(), IpcError> {
    let request = decode::<SetLiveMutedRequest>(request)?;
    live.set_muted(request.muted)
}

#[cfg(feature = "live")]
/// Live の録音を始める。
///
/// # Errors
/// 引数の不正と、[`LiveHandle::start_recording`] の失敗。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn start_recording(request: Value, live: State<'_, LiveHandle>) -> Result<(), IpcError> {
    live.start_recording(decode::<StartRecordingRequest>(request)?)
}

#[cfg(feature = "live")]
/// Live の録音を止める。結果は event `recording_state` で届く。
///
/// # Errors
/// 引数の不正と、[`LiveHandle::stop_recording`] の失敗。
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn stop_recording(request: Value, live: State<'_, LiveHandle>) -> Result<(), IpcError> {
    decode::<StopRecordingRequest>(request)?;
    live.stop_recording()
}

/// 変換を始めて、job の番号をすぐに返す。
///
/// # Errors
/// 引数の不正と、[`RenderJobs::start`] の失敗。
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn start_render<R: Runtime>(
    request: Value,
    app: AppHandle<R>,
    jobs: State<'_, RenderJobs>,
) -> Result<StartRenderResponse, IpcError> {
    let request = decode::<StartRenderRequest>(request)?;
    let job_id = jobs.start(request, Arc::new(WebviewEvents::new(app)))?;
    Ok(StartRenderResponse { job_id })
}

/// 変換を取り消す。
///
/// # Errors
/// 引数の不正と、[`RenderJobs::cancel`] の失敗。
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn cancel_render(request: Value, jobs: State<'_, RenderJobs>) -> Result<(), IpcError> {
    let request = decode::<CancelRenderRequest>(request)?;
    jobs.cancel(request.job_id)
}

/// 画面で作った軌跡を、dialog で選んだ `.json` に書き出す。
///
/// # Errors
/// 引数か軌跡の不正と、[`write_trajectory`] の失敗。
#[tauri::command]
pub fn export_trajectory(request: Value) -> Result<(), IpcError> {
    let request = decode::<ExportTrajectoryRequest>(request)?;
    let overwrite = if request.overwrite {
        Overwrite::Replace
    } else {
        Overwrite::Deny
    };
    write_trajectory(Path::new(&request.path), &request.json, overwrite)
}

/// 完了した変換の出力を Finder で表示する。
///
/// # Errors
/// 引数の不正と、[`RenderJobs::reveal`] の失敗。
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn reveal_output(request: Value, jobs: State<'_, RenderJobs>) -> Result<(), IpcError> {
    let request = decode::<RevealOutputRequest>(request)?;
    jobs.reveal(request.job_id, in_finder)
}

/// preset の一覧。
///
/// # Errors
/// 保存先を読めない場合。
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn list_presets(presets: State<'_, Presets>) -> Result<PresetList, IpcError> {
    presets.lock().list()
}

/// preset を保存する。
///
/// # Errors
/// 引数の不正と、[`PresetStore::save`] の失敗。
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn save_preset(request: Value, presets: State<'_, Presets>) -> Result<(), IpcError> {
    let request = decode::<SavePresetRequest>(request)?;
    presets.lock().save(&request.preset)
}

/// preset を削除する。
///
/// # Errors
/// 引数の不正と、[`PresetStore::delete`] の失敗。
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri の command は State を値で受ける"
)]
pub fn delete_preset(request: Value, presets: State<'_, Presets>) -> Result<(), IpcError> {
    let request = decode::<DeletePresetRequest>(request)?;
    presets.lock().delete(&request.id)
}
