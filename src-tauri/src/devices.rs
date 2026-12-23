//! デバイスの一覧と、対応しない理由（e05-desktop-ui の live-controls、Issue #86）。
//!
//! 対応の判定は `live_audio` の開始前の判定（48kHz、sample 型、出力 2ch）と同じ関数を使い、
//! 一覧に出る理由と Start の失敗の理由がずれないようにする。列挙だけで stream は開かない。

use live_audio::device::{negotiate_input, negotiate_output, usable_configs};
use live_audio::{
    AudioBackend as _, ConfigRange, CpalBackend, DeviceInfo, Direction, DirectionInfo,
    InputChannel, LiveError,
};

use crate::dto::{DeviceDto, DeviceList, DirectionDto, SCHEMA_VERSION, StreamConfigDto};
use crate::error::{ErrorCode, IpcError};

/// デバイスの列挙の実体。アプリは cpal を使い、テストは差し替える。
pub struct DeviceSource(Box<dyn Fn() -> Result<Vec<DeviceInfo>, LiveError> + Send + Sync>);

impl std::fmt::Debug for DeviceSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceSource").finish_non_exhaustive()
    }
}

impl DeviceSource {
    /// `enumerate` を呼んで列挙する。
    pub fn new(
        enumerate: impl Fn() -> Result<Vec<DeviceInfo>, LiveError> + Send + Sync + 'static,
    ) -> Self {
        Self(Box::new(enumerate))
    }

    /// OS の音声デバイスを列挙する。
    #[must_use]
    pub fn system() -> Self {
        Self::new(|| CpalBackend.devices())
    }

    /// 一覧を作る。結果は保持しないので、呼び直すと接続の変化が反映される。
    ///
    /// # Errors
    /// どの host の一覧も取得できないとき。
    pub fn list(&self) -> Result<DeviceList, IpcError> {
        let devices = (self.0)().map_err(|error| live_error(&error))?;
        Ok(DeviceList {
            schema_version: SCHEMA_VERSION,
            devices: devices.iter().map(device).collect(),
        })
    }
}

fn device(info: &DeviceInfo) -> DeviceDto {
    let input = info.input.as_ref().map(|direction| {
        // 既定の ch1 で判定する。存在しない ch は UI が選ばせない。
        self::direction(
            direction,
            usable_configs(info, Direction::Input),
            negotiate_input(info, InputChannel::default()),
        )
    });
    let output = info.output.as_ref().map(|direction| {
        self::direction(
            direction,
            usable_configs(info, Direction::Output),
            negotiate_output(info),
        )
    });
    DeviceDto {
        id: info.id.clone(),
        name: info.name.clone(),
        host: info.host.clone(),
        input,
        output,
    }
}

fn direction<T>(
    info: &DirectionInfo,
    configs: Vec<&ConfigRange>,
    negotiated: Result<T, LiveError>,
) -> DirectionDto {
    DirectionDto {
        is_default: info.is_default,
        configs: configs.into_iter().map(config).collect(),
        error: negotiated.err().map(|error| live_error(&error)),
    }
}

fn config(range: &ConfigRange) -> StreamConfigDto {
    StreamConfigDto {
        channels: range.channels,
        min_sample_rate: range.min_sample_rate,
        max_sample_rate: range.max_sample_rate,
    }
}

/// `live_audio` の失敗を UI の code にする。説明は `live_audio` の文をそのまま使う。
#[must_use]
pub fn live_error(error: &LiveError) -> IpcError {
    let code = match error {
        LiveError::PermissionDenied => ErrorCode::PermissionDenied,
        LiveError::DeviceNotFound { .. }
        | LiveError::NoDefaultDevice { .. }
        | LiveError::DeviceLost => ErrorCode::DeviceLost,
        LiveError::DirectionNotSupported { .. }
        | LiveError::UnsupportedRate { .. }
        | LiveError::UnsupportedSampleFormat { .. }
        | LiveError::UnsupportedChannels { .. }
        | LiveError::NotStereoInput { .. }
        | LiveError::InvalidChannel { .. } => ErrorCode::UnsupportedDevice,
        LiveError::OutputLoop { .. } => ErrorCode::OutputLoop,
        LiveError::DeviceBusy => ErrorCode::DeviceBusy,
        LiveError::Dsp(_) | LiveError::Resampler => ErrorCode::DspFailed,
        LiveError::InvalidState => ErrorCode::LiveNotRunning,
        // `LiveError` は non_exhaustive なので `_` が要る。いま落ちるのは `Backend` だけで、
        // variant を足すときは `tests/devices.rs` の一覧にも足す。
        _ => ErrorCode::AudioBackend,
    };
    IpcError::new(code, error.to_string())
}
