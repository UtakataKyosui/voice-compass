//! 出力 stream の 2ch の再生、開始と停止、異常の通知（Issue #63）。fake backend を使う。

use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::output::TEST_SIGNAL_MAX_AMPLITUDE;
use live_audio::{
    Direction, LiveError, OutputSamples, OutputStream, SampleType, StereoSource, StreamErrorKind,
    TestSignal, open_output,
};

fn backend(sample_type: SampleType) -> FakeBackend {
    let backend = FakeBackend::new(vec![device(
        "hp",
        Direction::Output,
        vec![range_48k(2, sample_type)],
    )]);
    backend.set_default(Direction::Output, "hp");
    backend
}

fn start<S: StereoSource>(backend: &FakeBackend, source: S) -> OutputStream {
    let mut stream = open_output(backend, None, source).expect("開ける構成");
    stream.handle.start().expect("fake の開始は失敗しない");
    stream
}

#[test]
fn silence_is_written_in_every_sample_format() {
    let f32_backend = backend(SampleType::F32);
    let _stream = start(&f32_backend, TestSignal::silence());
    let mut f32_data = [1.0_f32; 8];
    assert!(f32_backend.drain_output(OutputSamples::F32(&mut f32_data)));
    assert!(f32_data.iter().all(|&s| s == 0.0), "f32 の無音");

    let u16_backend = backend(SampleType::U16);
    let _stream = start(&u16_backend, TestSignal::silence());
    let mut u16_data = [0_u16; 8];
    u16_backend.drain_output(OutputSamples::U16(&mut u16_data));
    assert!(u16_data.iter().all(|&s| s == 32_768), "u16 の無音");
}

#[test]
fn sine_plays_on_both_channels_and_continues_across_callbacks() {
    let backend = backend(SampleType::F32);
    let signal = TestSignal::sine(1_000.0, 0.5).expect("範囲内");
    let _stream = start(&backend, signal);
    let mut first = [0.0_f32; 200];
    let mut second = [0.0_f32; 46];
    backend.drain_output(OutputSamples::F32(&mut first));
    backend.drain_output(OutputSamples::F32(&mut second));
    let left: Vec<f32> = first.iter().chain(&second).step_by(2).copied().collect();
    for (index, pair) in first.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(
            pair[0].to_bits(),
            pair[1].to_bits(),
            "frame {index} の左右は同じ"
        );
    }
    // 1kHz は 48kHz で 48 frames の周期。callback をまたいでも位相が続く。
    for (index, sample) in left.iter().enumerate().skip(48) {
        assert!(
            (sample - left[index - 48]).abs() < 1e-5,
            "frame {index} が 1 周期前と一致する"
        );
    }
    assert!((left[12] - 0.5).abs() < 1e-5, "4 分の 1 周期で振幅になる");
}

#[test]
fn integer_output_is_scaled() {
    let backend = backend(SampleType::I16);
    let _stream = start(&backend, TestSignal::sine(12_000.0, 0.5).expect("範囲内"));
    let mut data = [7_i16; 5];
    backend.drain_output(OutputSamples::I16(&mut data));
    assert_eq!(data, [0, 0, 16_384, 16_384, 0], "値と、奇数の末尾の無音");
}

#[test]
fn test_signal_rejects_unsafe_values() {
    for (frequency, amplitude) in [
        (1_000.0, 0.9),
        (1_000.0, -0.1),
        (1_000.0, f32::NAN),
        (0.0, 0.1),
        (24_000.0, 0.1),
        (f64::NAN, 0.1),
    ] {
        assert!(
            TestSignal::sine(frequency, amplitude).is_none(),
            "{frequency}Hz / {amplitude} は拒否する"
        );
    }
    assert!(
        TestSignal::sine(1_000.0, TEST_SIGNAL_MAX_AMPLITUDE).is_some(),
        "上限は使える"
    );
}

#[test]
fn start_and_stop_control_playback() {
    let backend = backend(SampleType::F32);
    let mut stream = open_output(&backend, None, TestSignal::silence()).expect("開ける構成");
    let mut data = [0.0_f32; 4];
    assert!(
        !backend.drain_output(OutputSamples::F32(&mut data)),
        "開いた直後は止まっている"
    );
    stream.handle.start().expect("開始");
    assert!(
        backend.drain_output(OutputSamples::F32(&mut data)),
        "開始後"
    );
    stream.handle.stop().expect("停止");
    assert!(
        !backend.drain_output(OutputSamples::F32(&mut data)),
        "停止後"
    );
    drop(stream);
    assert!(backend.output_spec().is_none(), "drop で閉じる");
}

#[test]
fn second_output_stream_is_rejected_and_the_first_keeps_running() {
    let backend = backend(SampleType::F32);
    let mut stream = start(&backend, TestSignal::silence());
    let second = open_output(&backend, None, TestSignal::silence());
    assert_eq!(
        second.map(drop),
        Err(LiveError::DeviceBusy),
        "開いている間の 2 本目は拒否する"
    );
    let mut data = [1.0_f32; 4];
    assert!(
        backend.drain_output(OutputSamples::F32(&mut data)),
        "最初の stream は動き続ける"
    );
    assert!(
        data.iter().all(|&s| s == 0.0),
        "最初の stream が書き込む: {data:?}"
    );
    assert_eq!(stream.handle.start(), Ok(()), "最初の handle は使える");

    drop(stream);
    let _reopened = start(&backend, TestSignal::silence());
    assert!(
        backend.drain_output(OutputSamples::F32(&mut data)),
        "drop した後はもう一度開ける"
    );
}

#[test]
fn stream_errors_reach_the_caller_once() {
    let backend = backend(SampleType::F32);
    let stream = start(&backend, TestSignal::silence());
    backend.emit_error(Direction::Output, StreamErrorKind::Xrun);
    backend.emit_error(Direction::Output, StreamErrorKind::Xrun);
    backend.emit_error(Direction::Output, StreamErrorKind::DeviceLost);
    assert_eq!(
        stream.errors.take(),
        vec![StreamErrorKind::DeviceLost, StreamErrorKind::Xrun],
        "種類ごとに 1 件"
    );
    assert!(stream.errors.take().is_empty(), "取り出すと消える");
    assert_eq!(stream.errors.total(), 3, "回数は累計する");
}

#[test]
fn open_failures_and_unsupported_devices_are_reported() {
    let failing = backend(SampleType::F32);
    failing.fail_open(LiveError::DeviceBusy);
    assert!(
        matches!(
            open_output(&failing, None, TestSignal::silence()),
            Err(LiveError::DeviceBusy)
        ),
        "backend の失敗"
    );
    let mono = FakeBackend::new(vec![device(
        "mono",
        Direction::Output,
        vec![range_48k(1, SampleType::F32)],
    )]);
    assert!(
        matches!(
            open_output(&mono, Some("mono"), TestSignal::silence()),
            Err(LiveError::UnsupportedChannels { .. })
        ),
        "1ch の出力は拒否する"
    );
    assert!(mono.output_spec().is_none(), "stream を開かない");
}
