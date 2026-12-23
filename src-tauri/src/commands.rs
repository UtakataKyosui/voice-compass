//! UI が invoke する command（e05-desktop-ui の tauri-ipc）。
//!
//! 引数は検証してから使う。まだ動かない command は、検証の後に `not_implemented` を返し、
//! 成功に見せない。

use serde_json::Value;

use crate::dto::{
    CancelRenderRequest, DeletePresetRequest, DeviceList, PresetList, SavePresetRequest,
    SetParametersRequest, StartLiveRequest, StartRenderRequest, StartRenderResponse,
    StopLiveRequest, decode,
};
use crate::error::IpcError;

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
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn list_presets() -> Result<PresetList, IpcError> {
    Err(IpcError::not_implemented("list_presets"))
}

/// preset を保存する。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn save_preset(request: Value) -> Result<(), IpcError> {
    pending::<SavePresetRequest, _>("save_preset", request)
}

/// preset を削除する。
///
/// # Errors
/// この版では `not_implemented`。引数があれば先に検証する。
#[tauri::command]
pub fn delete_preset(request: Value) -> Result<(), IpcError> {
    pending::<DeletePresetRequest, _>("delete_preset", request)
}
