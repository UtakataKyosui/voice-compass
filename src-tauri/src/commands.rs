//! UI が invoke する command（e05-desktop-ui の tauri-ipc）。
//!
//! 引数は検証してから使う。まだ動かない command は、検証の後に `not_implemented` を返し、
//! 成功に見せない。

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use tauri::State;

use crate::dto::{
    CancelRenderRequest, DeletePresetRequest, DeviceList, PresetList, SavePresetRequest,
    SetParametersRequest, StartLiveRequest, StartRenderRequest, StartRenderResponse,
    StopLiveRequest, decode,
};
use crate::error::IpcError;
use crate::presets::PresetStore;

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

/// 検証を通った場合に `not_implemented` を返す。
fn pending<T: crate::dto::Request, R>(command: &str, request: Value) -> Result<R, IpcError> {
    decode::<T>(request)?;
    Err(IpcError::not_implemented(command))
}

/// 音声デバイスの一覧。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn list_devices() -> Result<DeviceList, IpcError> {
    Err(IpcError::not_implemented("list_devices"))
}

/// Live を開始する。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn start_live(request: Value) -> Result<(), IpcError> {
    pending::<StartLiveRequest, _>("start_live", request)
}

/// Live を停止する。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn stop_live(request: Value) -> Result<(), IpcError> {
    pending::<StopLiveRequest, _>("stop_live", request)
}

/// Live の位置を変える。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn set_parameters(request: Value) -> Result<(), IpcError> {
    pending::<SetParametersRequest, _>("set_parameters", request)
}

/// 変換を始める。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn start_render(request: Value) -> Result<StartRenderResponse, IpcError> {
    pending::<StartRenderRequest, _>("start_render", request)
}

/// 変換を取り消す。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn cancel_render(request: Value) -> Result<(), IpcError> {
    pending::<CancelRenderRequest, _>("cancel_render", request)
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
