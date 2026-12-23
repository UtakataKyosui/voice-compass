//! デバイスの一覧（e05-desktop-ui の live-controls）。Live のないビルドの Settings も使う。

use live_audio::fake::{device, range_48k};
use live_audio::{ConfigRange, DeviceInfo, Direction, LiveError, SampleKind, SampleType};
use voice_compass_lib::devices::{DeviceSource, live_error};
use voice_compass_lib::error::ErrorCode;

fn devices() -> Vec<DeviceInfo> {
    let mut range = range_48k(2, SampleType::F32);
    let good = device("out-1", Direction::Output, vec![range.clone()]);
    range.min_sample_rate = 44_100;
    range.max_sample_rate = 44_100;
    vec![good, device("out-44k", Direction::Output, vec![range])]
}

#[test]
fn the_device_list_counts_only_the_usable_input_channels() {
    let at = |channels, rate, sample_kind| ConfigRange {
        channels,
        min_sample_rate: rate,
        max_sample_rate: rate,
        sample_kind,
    };
    let f32_kind = SampleKind::Supported(SampleType::F32);
    let interface = device(
        "interface",
        Direction::Input,
        vec![
            at(8, 44_100, f32_kind.clone()),
            at(4, 48_000, SampleKind::Other("i32".to_owned())),
            at(2, 48_000, f32_kind),
        ],
    );
    let list = DeviceSource::new(move || Ok(vec![interface.clone()]))
        .list()
        .expect("一覧");
    let input = list.devices[0].input.as_ref().expect("入力がある");
    assert_eq!(input.error, None);
    let channels: Vec<u16> = input.configs.iter().map(|config| config.channels).collect();
    assert_eq!(channels, [2], "開始できない設定の ch 数は画面に渡さない");
}

#[test]
fn the_device_list_shows_why_a_device_is_unsupported() {
    let list = DeviceSource::new(|| Ok(devices())).list().expect("一覧");
    let reason = |id: &str| {
        let found = list.devices.iter().find(|d| d.id == id).expect("ある");
        found
            .output
            .as_ref()
            .and_then(|direction| direction.error.clone())
    };
    assert_eq!(reason("out-1"), None);
    let error = reason("out-44k").expect("理由がある");
    assert_eq!(error.code, ErrorCode::UnsupportedDevice);
    assert!(error.message.contains("48000"), "{error}");

    let denied = DeviceSource::new(|| Err(LiveError::PermissionDenied))
        .list()
        .expect_err("失敗");
    assert_eq!(denied.code, ErrorCode::PermissionDenied);
}

/// `LiveError` のすべての variant が、意図した code になる。専用の code がある失敗が
/// `audio_backend` に落ちないことを確かめる。
#[test]
fn every_live_error_has_its_own_code() {
    let cases = [
        (
            LiveError::DeviceNotFound { id: "x".into() },
            ErrorCode::DeviceLost,
        ),
        (
            LiveError::NoDefaultDevice {
                direction: Direction::Input,
            },
            ErrorCode::DeviceLost,
        ),
        (
            LiveError::OutputLoop { id: "x".into() },
            ErrorCode::OutputLoop,
        ),
        (
            LiveError::DirectionNotSupported {
                direction: Direction::Output,
            },
            ErrorCode::UnsupportedDevice,
        ),
        (
            LiveError::UnsupportedRate {
                supported: vec![(44_100, 44_100)],
            },
            ErrorCode::UnsupportedDevice,
        ),
        (
            LiveError::UnsupportedSampleFormat {
                offered: Vec::new(),
            },
            ErrorCode::UnsupportedDevice,
        ),
        (
            LiveError::UnsupportedChannels { offered: vec![1] },
            ErrorCode::UnsupportedDevice,
        ),
        (
            LiveError::NotStereoInput { channels: 1 },
            ErrorCode::UnsupportedDevice,
        ),
        (
            LiveError::InvalidChannel {
                requested: 3,
                available: 2,
            },
            ErrorCode::UnsupportedDevice,
        ),
        (LiveError::PermissionDenied, ErrorCode::PermissionDenied),
        (LiveError::DeviceLost, ErrorCode::DeviceLost),
        (LiveError::DeviceBusy, ErrorCode::DeviceBusy),
        (LiveError::Resampler, ErrorCode::DspFailed),
        (LiveError::InvalidState, ErrorCode::LiveNotRunning),
        (
            LiveError::Dsp(audio_core::AudioError::new(
                audio_core::ErrorCode::InvalidParameter,
            )),
            ErrorCode::DspFailed,
        ),
        (
            LiveError::Backend {
                message: "x".into(),
            },
            ErrorCode::AudioBackend,
        ),
    ];
    for (error, code) in cases {
        assert_eq!(live_error(&error).code, code, "{error:?}");
    }
}
