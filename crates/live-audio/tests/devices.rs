//! デバイスの列挙と開始前の判定（Issue #61）。実機の代わりに fake backend を使う。

use live_audio::device::{negotiate_input, negotiate_output, select_device, usable_configs};
use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::{
    AudioBackend, ConfigRange, DeviceInfo, Direction, InputChannel, LiveError, SampleKind,
    SampleType, StreamSpec,
};

fn mic() -> DeviceInfo {
    device("mic", Direction::Input, vec![range_48k(2, SampleType::I16)])
}

fn headphones(id: &str) -> DeviceInfo {
    device(id, Direction::Output, vec![range_48k(2, SampleType::F32)])
}

fn range(channels: u16, rate: u32, sample_type: SampleType) -> ConfigRange {
    ConfigRange {
        channels,
        min_sample_rate: rate,
        max_sample_rate: rate,
        sample_kind: SampleKind::Supported(sample_type),
    }
}

fn default_output(backend: &FakeBackend) -> String {
    let devices = backend.devices().expect("fake の列挙は失敗しない");
    select_device(&devices, None, Direction::Output)
        .expect("この試験では既定を設定してある")
        .id
        .clone()
}

#[test]
fn listing_shows_formats_rates_and_channels_of_both_directions() {
    let backend = FakeBackend::new(vec![mic(), headphones("hp")]);
    let devices = backend.devices().unwrap();
    let input = devices[0].input.as_ref().unwrap().configs.as_ref().unwrap();
    let output = devices[1]
        .output
        .as_ref()
        .unwrap()
        .configs
        .as_ref()
        .unwrap();
    assert_eq!(input[0], range_48k(2, SampleType::I16), "マイクの対応形式");
    assert_eq!(
        output[0],
        range_48k(2, SampleType::F32),
        "ヘッドホンの対応形式"
    );
}

#[test]
fn reenumeration_reflects_the_new_default_device() {
    let backend = FakeBackend::new(vec![headphones("speaker"), headphones("hp")]);
    backend.set_default(Direction::Output, "speaker");
    assert_eq!(default_output(&backend), "speaker", "最初の既定");
    backend.set_default(Direction::Output, "hp");
    assert_eq!(default_output(&backend), "hp", "再列挙で新しい既定になる");
}

#[test]
fn missing_device_and_missing_default_are_reported() {
    let devices = vec![headphones("hp")];
    assert_eq!(
        select_device(&devices, Some("gone"), Direction::Output).unwrap_err(),
        LiveError::DeviceNotFound {
            id: "gone".to_owned()
        },
        "ない ID"
    );
    assert_eq!(
        select_device(&devices, None, Direction::Output).unwrap_err(),
        LiveError::NoDefaultDevice {
            direction: Direction::Output
        },
        "既定なし"
    );
}

#[test]
fn output_without_48khz_is_rejected_with_reason() {
    let device = device(
        "hp44",
        Direction::Output,
        vec![range(2, 44_100, SampleType::F32)],
    );
    let error = negotiate_output(&device).unwrap_err();
    assert_eq!(
        error,
        LiveError::UnsupportedRate {
            supported: vec![(44_100, 44_100)]
        },
        "44.1kHz 専用は拒否する"
    );
    let message = error.to_string();
    assert!(
        message.contains("48000Hz") && message.contains("44100"),
        "理由に必要なレートと対応レートが出る: {message}"
    );
}

#[test]
fn input_without_48khz_is_rejected() {
    let device = device(
        "mic96",
        Direction::Input,
        vec![range(1, 96_000, SampleType::F32)],
    );
    assert!(
        matches!(
            negotiate_input(&device, InputChannel::default()),
            Err(LiveError::UnsupportedRate { .. })
        ),
        "96kHz 専用は拒否する"
    );
}

#[test]
fn range_containing_48khz_is_accepted_and_boundaries_count() {
    for (min, max, accepted) in [
        (8_000, 192_000, true),
        (48_000, 96_000, true),
        (44_100, 48_000, true),
        (48_001, 96_000, false),
        (8_000, 47_999, false),
    ] {
        let config = ConfigRange {
            min_sample_rate: min,
            max_sample_rate: max,
            ..range_48k(2, SampleType::F32)
        };
        let device = device("hp", Direction::Output, vec![config]);
        assert_eq!(
            negotiate_output(&device).is_ok(),
            accepted,
            "{min}-{max}Hz の判定"
        );
    }
}

#[test]
fn usable_configs_match_what_negotiation_accepts() {
    let int32 = ConfigRange {
        sample_kind: SampleKind::Other("i32".to_owned()),
        ..range_48k(4, SampleType::F32)
    };
    let device = device(
        "interface",
        Direction::Input,
        vec![
            range(8, 44_100, SampleType::F32),
            int32,
            range_48k(2, SampleType::F32),
        ],
    );
    assert_eq!(
        usable_configs(&device, Direction::Input),
        [&range_48k(2, SampleType::F32)],
        "48kHz で扱える型の設定だけを残す"
    );
    assert!(
        usable_configs(&device, Direction::Output).is_empty(),
        "ない向きは空"
    );
    assert_eq!(
        negotiate_input(&device, InputChannel::new(3).unwrap()).unwrap_err(),
        LiveError::InvalidChannel {
            requested: 3,
            available: 2
        },
        "一覧に出さない ch は開始できない"
    );
}

#[test]
fn unsupported_sample_format_is_rejected() {
    let config = ConfigRange {
        sample_kind: SampleKind::Other("i32".to_owned()),
        ..range_48k(1, SampleType::F32)
    };
    let device = device("mic32", Direction::Input, vec![config]);
    let error = negotiate_input(&device, InputChannel::default()).unwrap_err();
    assert_eq!(
        error,
        LiveError::UnsupportedSampleFormat {
            offered: vec![SampleKind::Other("i32".to_owned())]
        },
        "i32 だけの機器は拒否する"
    );
    assert!(error.to_string().contains("i32"), "理由に型名が出る");
}

#[test]
fn output_requires_two_channels() {
    let device = device(
        "surround",
        Direction::Output,
        vec![range_48k(8, SampleType::F32), range_48k(1, SampleType::F32)],
    );
    assert_eq!(
        negotiate_output(&device).unwrap_err(),
        LiveError::UnsupportedChannels {
            offered: vec![1, 8]
        },
        "2ch がない出力は拒否する"
    );
}

#[test]
fn output_prefers_f32_over_integer_formats() {
    let device = device(
        "hp",
        Direction::Output,
        vec![
            range_48k(2, SampleType::U16),
            range_48k(2, SampleType::F32),
            range_48k(2, SampleType::I16),
        ],
    );
    assert_eq!(
        negotiate_output(&device).unwrap(),
        StreamSpec {
            channels: 2,
            sample_type: SampleType::F32
        },
        "変換の少ない型を選ぶ"
    );
}

#[test]
fn input_channel_count_avoids_os_downmix() {
    let mut device = device(
        "mic",
        Direction::Input,
        vec![range_48k(1, SampleType::F32), range_48k(2, SampleType::F32)],
    );
    assert_eq!(
        negotiate_input(&device, InputChannel::default())
            .unwrap()
            .channels,
        2,
        "既定のチャネル数が分からなければ多い方を開く"
    );
    if let Some(info) = device.input.as_mut() {
        info.default_channels = Some(1);
    }
    assert_eq!(
        negotiate_input(&device, InputChannel::default())
            .unwrap()
            .channels,
        1,
        "OS の既定が 1ch なら従う"
    );
    assert_eq!(
        negotiate_input(&device, InputChannel::new(2).unwrap())
            .unwrap()
            .channels,
        2,
        "既定に ch2 がなければ含む構成を選ぶ"
    );
}

#[test]
fn missing_input_channel_is_rejected() {
    let device = device(
        "mono",
        Direction::Input,
        vec![range_48k(1, SampleType::F32)],
    );
    assert_eq!(
        negotiate_input(&device, InputChannel::new(2).unwrap()).unwrap_err(),
        LiveError::InvalidChannel {
            requested: 2,
            available: 1
        },
        "1ch の機器の ch2"
    );
    assert!(InputChannel::new(0).is_none(), "ch は 1 始まり");
}

#[test]
fn wrong_direction_and_failed_query_keep_their_reason() {
    assert_eq!(
        negotiate_output(&mic()).unwrap_err(),
        LiveError::DirectionNotSupported {
            direction: Direction::Output
        },
        "入力専用を出力に使う"
    );
    let mut denied = mic();
    if let Some(info) = denied.input.as_mut() {
        info.configs = Err(LiveError::PermissionDenied);
    }
    assert_eq!(
        negotiate_input(&denied, InputChannel::default()).unwrap_err(),
        LiveError::PermissionDenied,
        "問い合わせの失敗理由を返す"
    );
}
