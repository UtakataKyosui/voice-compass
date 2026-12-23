//! 入力 stream のチャネル選択、型の変換、拒否、レベル（Issue #62）。fake backend を使う。

use std::sync::mpsc;

use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::{
    ConfigRange, Direction, InputChannel, InputSamples, InputStream, LiveError, MonoSink,
    SampleKind, SampleType, StreamErrorKind, open_input,
};

struct Collect(mpsc::Sender<Vec<f32>>);

impl MonoSink for Collect {
    fn push<I: ExactSizeIterator<Item = f32>>(&mut self, frames: I) {
        // 受け手を先に閉じた試験では結果を読まないので、送れなくてよい。
        let _ = self.0.send(frames.collect());
    }
}

fn backend(channels: u16, sample_type: SampleType) -> FakeBackend {
    let backend = FakeBackend::new(vec![device(
        "mic",
        Direction::Input,
        vec![range_48k(channels, sample_type)],
    )]);
    backend.set_default(Direction::Input, "mic");
    backend
}

fn start(backend: &FakeBackend, channel: InputChannel) -> (InputStream, mpsc::Receiver<Vec<f32>>) {
    let (sender, receiver) = mpsc::channel();
    let mut stream = open_input(backend, None, channel, Collect(sender)).expect("開ける構成");
    stream.handle.start().expect("fake の開始は失敗しない");
    (stream, receiver)
}

#[test]
fn stereo_input_defaults_to_the_first_channel_without_averaging() {
    let backend = backend(2, SampleType::F32);
    let (_stream, received) = start(&backend, InputChannel::default());
    backend.feed_input(InputSamples::F32(&[0.5, -0.9, 0.25, 0.9, -0.5, 0.9]));
    assert_eq!(
        received.try_recv().unwrap(),
        vec![0.5, 0.25, -0.5],
        "ch1 だけが渡る"
    );
}

#[test]
fn selected_second_channel_is_extracted() {
    let backend = backend(2, SampleType::I16);
    let (_stream, received) = start(&backend, InputChannel::new(2).unwrap());
    backend.feed_input(InputSamples::I16(&[0, 16_384, 0, -32_768]));
    assert_eq!(received.try_recv().unwrap(), vec![0.5, -1.0], "ch2 の値");
}

#[test]
fn u16_and_integer_extremes_are_converted_within_range() {
    let backend = backend(1, SampleType::U16);
    let (_stream, received) = start(&backend, InputChannel::default());
    backend.feed_input(InputSamples::U16(&[0, 32_768, u16::MAX]));
    let frames = received.try_recv().unwrap();
    assert!(
        frames.iter().all(|s| s.is_finite() && s.abs() <= 1.0),
        "範囲内の有限値: {frames:?}"
    );
    assert!(frames[1].abs() < f32::EPSILON, "32768 は無音");
}

#[test]
fn missing_channel_and_unsupported_type_are_rejected_before_opening() {
    let mono = backend(1, SampleType::F32);
    let error = open_input(
        &mono,
        None,
        InputChannel::new(2).unwrap(),
        live_audio::DiscardSink,
    )
    .unwrap_err();
    assert_eq!(
        error,
        LiveError::InvalidChannel {
            requested: 2,
            available: 1
        },
        "存在しない ch"
    );
    assert!(mono.input_spec().is_none(), "stream を開かない");

    let config = ConfigRange {
        sample_kind: SampleKind::Other("i32".to_owned()),
        ..range_48k(1, SampleType::F32)
    };
    let backend = FakeBackend::new(vec![device("mic32", Direction::Input, vec![config])]);
    let result = open_input(
        &backend,
        Some("mic32"),
        InputChannel::default(),
        live_audio::DiscardSink,
    );
    assert!(
        matches!(result, Err(LiveError::UnsupportedSampleFormat { .. })),
        "i32 は拒否する"
    );
    assert!(backend.input_spec().is_none(), "stream を開かない");
}

#[test]
fn level_meter_reports_peak_and_rms() {
    let backend = backend(1, SampleType::F32);
    let (stream, _received) = start(&backend, InputChannel::default());
    backend.feed_input(InputSamples::F32(&[0.5, -0.5, 0.5, -0.5]));
    let level = stream.level.take();
    assert!((level.peak - 0.5).abs() < 1e-6, "peak: {}", level.peak);
    assert!((level.rms - 0.5).abs() < 1e-6, "rms: {}", level.rms);
    assert_eq!(level.frames, 4, "frames");
    assert!(
        stream.level.take().peak.abs() < f32::EPSILON,
        "peak は読むと戻る"
    );
}

#[test]
fn empty_and_partial_input_do_not_fail() {
    let backend = backend(2, SampleType::F32);
    let (stream, received) = start(&backend, InputChannel::default());
    let before = stream.level.take();
    assert_eq!(before.frames, 0, "まだ届いていない");
    backend.feed_input(InputSamples::F32(&[]));
    assert!(received.try_recv().unwrap().is_empty(), "空の callback");
    backend.feed_input(InputSamples::F32(&[0.1]));
    assert!(
        received.try_recv().unwrap().is_empty(),
        "1 frame に満たない末尾は捨てる"
    );
    assert_eq!(stream.level.take().frames, 0, "frames は増えない");
}

#[test]
fn stopped_stream_delivers_nothing_and_drop_closes_it() {
    let backend = backend(1, SampleType::F32);
    let (mut stream, received) = start(&backend, InputChannel::default());
    stream.handle.stop().expect("fake の停止は失敗しない");
    assert!(!backend.feed_input(InputSamples::F32(&[0.5])), "停止中");
    assert!(received.try_recv().is_err(), "何も渡らない");
    drop(stream);
    assert!(backend.input_spec().is_none(), "閉じる");
}

#[test]
fn second_input_stream_is_rejected_and_the_first_keeps_running() {
    let backend = backend(1, SampleType::F32);
    let (mut stream, received) = start(&backend, InputChannel::default());
    let second = open_input(
        &backend,
        None,
        InputChannel::default(),
        live_audio::DiscardSink,
    );
    assert_eq!(
        second.map(drop),
        Err(LiveError::DeviceBusy),
        "開いている間の 2 本目は拒否する"
    );
    assert!(
        backend.feed_input(InputSamples::F32(&[0.5])),
        "最初の stream は動き続ける"
    );
    assert_eq!(
        received.try_recv().unwrap(),
        vec![0.5],
        "サンプルは最初の stream に届く"
    );
    assert_eq!(stream.handle.start(), Ok(()), "最初の handle は使える");

    drop(stream);
    let (_reopened, received) = start(&backend, InputChannel::default());
    backend.feed_input(InputSamples::F32(&[0.25]));
    assert_eq!(
        received.try_recv().unwrap(),
        vec![0.25],
        "drop した後はもう一度開ける"
    );
}

#[test]
fn input_stream_errors_reach_the_caller() {
    let backend = backend(1, SampleType::F32);
    let (stream, _received) = start(&backend, InputChannel::default());
    backend.emit_error(Direction::Input, StreamErrorKind::DeviceLost);
    assert_eq!(
        stream.errors.take(),
        vec![StreamErrorKind::DeviceLost],
        "切断が伝わる"
    );
}

#[test]
fn permission_denial_on_open_is_reported() {
    let backend = backend(1, SampleType::F32);
    backend.fail_open(LiveError::PermissionDenied);
    let result = open_input(
        &backend,
        None,
        InputChannel::default(),
        live_audio::DiscardSink,
    );
    assert!(
        matches!(result, Err(LiveError::PermissionDenied)),
        "権限拒否"
    );
}
