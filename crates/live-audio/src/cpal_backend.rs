//! cpal への薄い adapter。判定のロジックは [`crate::device`] に置き、ここは変換だけにする。

use std::str::FromStr;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::SAMPLE_RATE_HZ;
use crate::backend::{
    AudioBackend, ErrorCallback, InputCallback, InputSamples, OutputCallback, OutputSamples,
    StreamErrorKind, StreamHandle,
};
use crate::device::{ConfigRange, DeviceInfo, DirectionInfo, SampleKind, SampleType, StreamSpec};
use crate::error::LiveError;

/// cpal を使う backend。
#[derive(Debug, Default, Clone, Copy)]
pub struct CpalBackend;

impl AudioBackend for CpalBackend {
    fn devices(&self) -> Result<Vec<DeviceInfo>, LiveError> {
        let default_host = cpal::default_host().id();
        let mut hosts = cpal::available_hosts();
        hosts.sort_by_key(|&id| id != default_host);
        let mut found = Vec::new();
        let mut first_error = None;
        for host_id in hosts {
            match host_devices(host_id) {
                Ok(devices) => found.extend(devices),
                Err(error) => {
                    first_error.get_or_insert(map_error(&error));
                }
            }
        }
        match first_error {
            Some(error) if found.is_empty() => Err(error),
            _ => Ok(found),
        }
    }

    fn open_input(
        &self,
        device_id: &str,
        spec: StreamSpec,
        mut data: InputCallback,
        mut error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError> {
        let device = find_device(device_id)?;
        let stream = device
            .build_input_stream_raw(
                stream_config(spec),
                sample_format(spec.sample_type),
                move |buffer, _| {
                    // 開くときに sample 型を指定しているので、合わない型は渡らない。
                    let samples = match spec.sample_type {
                        SampleType::F32 => buffer.as_slice().map(InputSamples::F32),
                        SampleType::I16 => buffer.as_slice().map(InputSamples::I16),
                        SampleType::U16 => buffer.as_slice().map(InputSamples::U16),
                    };
                    if let Some(samples) = samples {
                        data(samples);
                    }
                },
                move |e| error(stream_error(e.kind())),
                None,
            )
            .map_err(|e| map_error(&e))?;
        Ok(Box::new(CpalStream(stream)))
    }

    fn open_output(
        &self,
        device_id: &str,
        spec: StreamSpec,
        mut data: OutputCallback,
        mut error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError> {
        let device = find_device(device_id)?;
        let stream = device
            .build_output_stream_raw(
                stream_config(spec),
                sample_format(spec.sample_type),
                move |buffer, _| {
                    // 開くときに sample 型を指定しているので、合わない型は渡らない。
                    let samples = match spec.sample_type {
                        SampleType::F32 => buffer.as_slice_mut().map(OutputSamples::F32),
                        SampleType::I16 => buffer.as_slice_mut().map(OutputSamples::I16),
                        SampleType::U16 => buffer.as_slice_mut().map(OutputSamples::U16),
                    };
                    if let Some(samples) = samples {
                        data(samples);
                    }
                },
                move |e| error(stream_error(e.kind())),
                None,
            )
            .map_err(|e| map_error(&e))?;
        Ok(Box::new(CpalStream(stream)))
    }
}

struct CpalStream(cpal::Stream);

impl std::fmt::Debug for CpalStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CpalStream").finish_non_exhaustive()
    }
}

impl StreamHandle for CpalStream {
    fn start(&mut self) -> Result<(), LiveError> {
        self.0.play().map_err(|e| map_error(&e))
    }

    fn stop(&mut self) -> Result<(), LiveError> {
        self.0.pause().map_err(|e| map_error(&e))
    }
}

fn find_device(device_id: &str) -> Result<cpal::Device, LiveError> {
    let not_found = || LiveError::DeviceNotFound {
        id: device_id.to_owned(),
    };
    let id = cpal::DeviceId::from_str(device_id).map_err(|_| not_found())?;
    let host = cpal::host_from_id(id.host()).map_err(|e| map_error(&e))?;
    host.device_by_id(&id).ok_or_else(not_found)
}

fn stream_config(spec: StreamSpec) -> cpal::StreamConfig {
    cpal::StreamConfig {
        channels: spec.channels,
        sample_rate: SAMPLE_RATE_HZ,
        // callback のサイズは固定値を仮定しない。
        buffer_size: cpal::BufferSize::Default,
    }
}

fn sample_format(sample_type: SampleType) -> cpal::SampleFormat {
    match sample_type {
        SampleType::F32 => cpal::SampleFormat::F32,
        SampleType::I16 => cpal::SampleFormat::I16,
        SampleType::U16 => cpal::SampleFormat::U16,
    }
}

fn stream_error(kind: cpal::ErrorKind) -> StreamErrorKind {
    match kind {
        cpal::ErrorKind::DeviceNotAvailable => StreamErrorKind::DeviceLost,
        cpal::ErrorKind::DeviceChanged => StreamErrorKind::DeviceChanged,
        cpal::ErrorKind::StreamInvalidated => StreamErrorKind::Invalidated,
        cpal::ErrorKind::PermissionDenied => StreamErrorKind::PermissionDenied,
        cpal::ErrorKind::Xrun => StreamErrorKind::Xrun,
        cpal::ErrorKind::RealtimeDenied => StreamErrorKind::RealtimeDenied,
        _ => StreamErrorKind::Other,
    }
}

/// 向きの判定が設定の問い合わせそのものになる（`CoreAudio`）。
const QUERIES_DIRECTION: bool = cfg!(target_os = "macos");

fn host_devices(host_id: cpal::HostId) -> Result<Vec<DeviceInfo>, cpal::Error> {
    let host = cpal::host_from_id(host_id)?;
    let default_input = host.default_input_device().and_then(|d| d.id().ok());
    let default_output = host.default_output_device().and_then(|d| d.id().ok());
    let mut found = Vec::new();
    for device in host.devices()? {
        // ID を取れないデバイスは後から開けないので一覧に入れない。
        let Ok(id) = device.id() else { continue };
        let name = device
            .description()
            .map_or_else(|_| id.to_string(), |d| d.name().to_owned());
        let input = direction_configs(
            (!QUERIES_DIRECTION).then(|| device.supports_input()),
            || {
                device
                    .supported_input_configs()
                    .map(|ranges| ranges.map(|r| config_range(&r)).collect())
                    .map_err(|e| query_error(&e))
            },
        )
        .map(|configs| DirectionInfo {
            configs,
            default_channels: device.default_input_config().ok().map(|c| c.channels()),
            is_default: default_input.as_ref() == Some(&id),
        });
        let output = direction_configs(
            (!QUERIES_DIRECTION).then(|| device.supports_output()),
            || {
                device
                    .supported_output_configs()
                    .map(|ranges| ranges.map(|r| config_range(&r)).collect())
                    .map_err(|e| query_error(&e))
            },
        )
        .map(|configs| DirectionInfo {
            configs,
            default_channels: device.default_output_config().ok().map(|c| c.channels()),
            is_default: default_output.as_ref() == Some(&id),
        });
        found.push(DeviceInfo {
            id: id.to_string(),
            name,
            host: host_id.name().to_owned(),
            input,
            output,
        });
    }
    Ok(found)
}

/// 設定の問い合わせの失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
enum QueryError {
    /// host が「その向きには対応しない」と答えた。
    UnsupportedDirection,
    /// それ以外の失敗（権限の拒否、切断など）。
    Failed(LiveError),
}

fn query_error(error: &cpal::Error) -> QueryError {
    match error.kind() {
        cpal::ErrorKind::UnsupportedOperation => QueryError::UnsupportedDirection,
        _ => QueryError::Failed(map_error(error)),
    }
}

/// 片方の向きの設定を問い合わせる。向きがなければ `None`。
///
/// `declared` は、host が device を問い合わせずに向きを判定できるときのその答え。判定が設定の
/// 問い合わせそのものになる host（`CoreAudio`）では `None` を渡し、問い合わせの結果だけで決める。
/// cpal の `CoreAudio` の `supports_input`/`supports_output` は問い合わせの失敗を `false` にするので
/// 使わない。
fn direction_configs(
    declared: Option<bool>,
    query: impl FnOnce() -> Result<Vec<ConfigRange>, QueryError>,
) -> Option<Result<Vec<ConfigRange>, LiveError>> {
    if declared == Some(false) {
        return None;
    }
    match query() {
        // 向きがあると分かっている host では、扱える形式がなくても一覧に残す。
        Ok(configs) if declared.is_none() && configs.is_empty() => None,
        Ok(configs) => Some(Ok(configs)),
        Err(QueryError::UnsupportedDirection) => None,
        Err(QueryError::Failed(error)) => Some(Err(error)),
    }
}

fn config_range(range: &cpal::SupportedStreamConfigRange) -> ConfigRange {
    ConfigRange {
        channels: range.channels(),
        min_sample_rate: range.min_sample_rate(),
        max_sample_rate: range.max_sample_rate(),
        sample_kind: sample_kind(range.sample_format()),
    }
}

fn sample_kind(format: cpal::SampleFormat) -> SampleKind {
    match format {
        cpal::SampleFormat::F32 => SampleKind::Supported(SampleType::F32),
        cpal::SampleFormat::I16 => SampleKind::Supported(SampleType::I16),
        cpal::SampleFormat::U16 => SampleKind::Supported(SampleType::U16),
        other => SampleKind::Other(other.to_string()),
    }
}

fn map_error(error: &cpal::Error) -> LiveError {
    match error.kind() {
        cpal::ErrorKind::PermissionDenied => LiveError::PermissionDenied,
        cpal::ErrorKind::DeviceNotAvailable => LiveError::DeviceLost,
        cpal::ErrorKind::DeviceBusy => LiveError::DeviceBusy,
        _ => LiveError::Backend {
            message: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{
        QueryError, direction_configs, map_error, query_error, sample_format, sample_kind,
        stream_config, stream_error,
    };
    use crate::backend::StreamErrorKind;
    use crate::device::{ConfigRange, SampleKind, SampleType, StreamSpec};
    use crate::error::LiveError;

    #[test]
    fn supported_formats_map_to_sample_types() {
        for (format, expected) in [
            (cpal::SampleFormat::F32, SampleType::F32),
            (cpal::SampleFormat::I16, SampleType::I16),
            (cpal::SampleFormat::U16, SampleType::U16),
        ] {
            assert_eq!(
                sample_kind(format),
                SampleKind::Supported(expected),
                "{format} は扱える型"
            );
        }
        assert_eq!(
            sample_kind(cpal::SampleFormat::I32),
            SampleKind::Other("i32".to_owned()),
            "i32 は扱わない"
        );
    }

    #[test]
    fn permission_and_disconnect_are_distinguished() {
        for (kind, expected) in [
            (
                cpal::ErrorKind::PermissionDenied,
                LiveError::PermissionDenied,
            ),
            (cpal::ErrorKind::DeviceNotAvailable, LiveError::DeviceLost),
            (cpal::ErrorKind::DeviceBusy, LiveError::DeviceBusy),
        ] {
            assert_eq!(
                map_error(&cpal::Error::new(kind)),
                expected,
                "{kind:?} の対応"
            );
        }
    }

    fn stereo() -> Vec<ConfigRange> {
        vec![ConfigRange {
            channels: 2,
            min_sample_rate: 48_000,
            max_sample_rate: 48_000,
            sample_kind: SampleKind::Supported(SampleType::F32),
        }]
    }

    #[test]
    fn failed_query_keeps_the_direction_and_its_reason() {
        for declared in [None, Some(true)] {
            for reason in [
                LiveError::PermissionDenied,
                LiveError::DeviceLost,
                LiveError::DeviceBusy,
            ] {
                assert_eq!(
                    direction_configs(declared, || Err(QueryError::Failed(reason.clone()))),
                    Some(Err(reason.clone())),
                    "{declared:?} {reason:?}: 失敗の理由を残す"
                );
            }
        }
    }

    #[test]
    fn unsupported_direction_is_omitted() {
        assert_eq!(
            direction_configs(None, || Ok(Vec::new())),
            None,
            "問い合わせで判定する host の空の一覧は、向きがない"
        );
        for declared in [None, Some(true)] {
            assert_eq!(
                direction_configs(declared, || Err(QueryError::UnsupportedDirection)),
                None,
                "{declared:?}: 非対応の error は、向きがない"
            );
        }
        assert_eq!(
            direction_configs(Some(false), || Err(QueryError::Failed(
                LiveError::DeviceLost
            ))),
            None,
            "host が向きなしと判定したら、失敗した向きにしない"
        );
    }

    #[test]
    fn declared_direction_keeps_the_queried_configs() {
        assert_eq!(
            direction_configs(None, || Ok(stereo())),
            Some(Ok(stereo())),
            "問い合わせで判定する host"
        );
        assert_eq!(
            direction_configs(Some(true), || Ok(Vec::new())),
            Some(Ok(Vec::new())),
            "向きがあると分かる host では、扱える形式がなくても残す"
        );
    }

    #[test]
    fn direction_known_to_be_absent_is_not_queried() {
        let mut queried = false;
        let found = direction_configs(Some(false), || {
            queried = true;
            Ok(stereo())
        });
        assert_eq!(found, None, "向きがない");
        assert!(!queried, "ALSA は device を開かないよう、問い合わせない");
    }

    #[test]
    fn only_unsupported_operation_means_unsupported_direction() {
        assert_eq!(
            query_error(&cpal::Error::new(cpal::ErrorKind::UnsupportedOperation)),
            QueryError::UnsupportedDirection,
            "向きの非対応"
        );
        // WASAPI は、向きのある device の形式を判定できないときに UnsupportedConfig を返す。
        assert!(
            matches!(
                query_error(&cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)),
                QueryError::Failed(LiveError::Backend { .. })
            ),
            "形式の失敗は理由を残す"
        );
    }

    #[test]
    fn stream_errors_keep_disconnect_and_rate_change_apart() {
        for (kind, expected) in [
            (
                cpal::ErrorKind::DeviceNotAvailable,
                StreamErrorKind::DeviceLost,
            ),
            (
                cpal::ErrorKind::StreamInvalidated,
                StreamErrorKind::Invalidated,
            ),
            (
                cpal::ErrorKind::PermissionDenied,
                StreamErrorKind::PermissionDenied,
            ),
            (
                cpal::ErrorKind::DeviceChanged,
                StreamErrorKind::DeviceChanged,
            ),
            (cpal::ErrorKind::Xrun, StreamErrorKind::Xrun),
            (cpal::ErrorKind::BackendError, StreamErrorKind::Other),
        ] {
            assert_eq!(stream_error(kind), expected, "{kind:?} の対応");
        }
    }

    #[test]
    fn streams_are_opened_at_48khz_without_a_fixed_buffer_size() {
        let config = stream_config(StreamSpec {
            channels: 2,
            sample_type: SampleType::I16,
        });
        assert_eq!(config.sample_rate, 48_000, "レートは 48kHz");
        assert_eq!(config.channels, 2, "チャネル数");
        assert_eq!(
            config.buffer_size,
            cpal::BufferSize::Default,
            "callback サイズは固定しない"
        );
        assert_eq!(
            sample_format(SampleType::I16),
            cpal::SampleFormat::I16,
            "sample 型"
        );
    }
}
