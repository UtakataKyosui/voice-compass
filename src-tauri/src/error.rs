//! command が返すエラー（e05-desktop-ui の tauri-ipc）。
//!
//! すべての command は失敗を `{code, message, retryable, details}` で返す。`code` は `snake_case` で、
//! 一覧は [`ErrorCode::ALL`] と `tests/fixtures/ipc/errors.json` が持つ。

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// エラーの分類。UI はこの値で案内を選ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// DTO の形が違う（欠落、未知の field、型の違い）。
    InvalidDto,
    /// 知らない `schema_version`。
    UnsupportedSchemaVersion,
    /// 位置が範囲外。
    InvalidPosition,
    /// EQ、reverb、ゲインが範囲外。
    InvalidSettings,
    /// この版ではまだ動かない。
    NotImplemented,
    /// 別の変換が実行中。
    RenderBusy,
    /// Live の実行中なので、変換も次の Start もできない。
    LiveRunning,
    /// Live が実行中でないと使えない操作。
    LiveNotRunning,
    /// 録音中か、直前の録音の保存が終わっていない。
    RecordingBusy,
    /// デバイスが 48kHz、sample 型、ch 数のどれかに対応しない。
    UnsupportedDevice,
    /// OS が音声デバイスの権限を拒否した。
    PermissionDenied,
    /// デバイスの切断、経路の切り替え、構成の変更。
    DeviceLost,
    /// 入力と出力が同じ既知の仮想ループバックデバイスで、音が戻り続ける。
    OutputLoop,
    /// 他が使用中などで、デバイスを一時的に使えない。
    DeviceBusy,
    /// 音声の処理が進まないか、不足と超過が続いた。
    StreamStalled,
    /// その他の音声 API の失敗。
    AudioBackend,
    /// 指定した job がない。
    UnknownJob,
    /// 入力ファイルの内容か指定が不正。
    InvalidInput,
    /// 軌跡が不正。
    InvalidTrajectory,
    /// 入力、軌跡、出力が同じファイルを指す。
    PathConflict,
    /// 出力が既にある。
    OutputExists,
    /// ファイルの読み書きの失敗。
    IoFailed,
    /// このビルドに HRTF がない。
    HrtfUnavailable,
    /// DSP の失敗。
    DspFailed,
    /// 同梱 preset は変えられない。
    PresetReadOnly,
    /// 指定した preset がない。
    PresetNotFound,
    /// preset の内容が不正。
    InvalidPreset,
    /// 保存先に別の preset か読めないファイルがある。
    PresetConflict,
    /// この OS では使えない。
    NotSupported,
    /// 想定しない失敗。
    Internal,
}

impl ErrorCode {
    /// すべての code。
    pub const ALL: [Self; 30] = [
        Self::InvalidDto,
        Self::UnsupportedSchemaVersion,
        Self::InvalidPosition,
        Self::InvalidSettings,
        Self::NotImplemented,
        Self::RenderBusy,
        Self::LiveRunning,
        Self::LiveNotRunning,
        Self::RecordingBusy,
        Self::UnsupportedDevice,
        Self::PermissionDenied,
        Self::DeviceLost,
        Self::OutputLoop,
        Self::DeviceBusy,
        Self::StreamStalled,
        Self::AudioBackend,
        Self::UnknownJob,
        Self::InvalidInput,
        Self::InvalidTrajectory,
        Self::PathConflict,
        Self::OutputExists,
        Self::IoFailed,
        Self::HrtfUnavailable,
        Self::DspFailed,
        Self::PresetReadOnly,
        Self::PresetNotFound,
        Self::InvalidPreset,
        Self::PresetConflict,
        Self::NotSupported,
        Self::Internal,
    ];

    /// 同じ操作をそのまま繰り返して成功しうるか。
    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Self::RenderBusy
                | Self::LiveRunning
                | Self::RecordingBusy
                | Self::DeviceBusy
                | Self::IoFailed
        )
    }
}

/// command と event が運ぶエラー。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcError {
    /// 分類。
    pub code: ErrorCode,
    /// 利用者向けの説明。
    pub message: String,
    /// 同じ操作を繰り返して成功しうるか。
    pub retryable: bool,
    /// 原因の field などの補足。なければ `null`。
    pub details: Value,
}

impl IpcError {
    /// 補足のないエラー。
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: code.retryable(),
            details: Value::Null,
        }
    }

    /// 補足を付ける。
    #[must_use]
    pub fn with_details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    /// まだ動かない command の失敗。成功に見せない。
    #[must_use]
    pub fn not_implemented(command: &str) -> Self {
        Self::new(ErrorCode::NotImplemented, "この機能はまだ使えません")
            .with_details(serde_json::json!({ "command": command }))
    }
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for IpcError {}
