//! 仮想ループバックの往復の確認（Issue #97）。実機の代わりに fake の backend を使う。

use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::{
    ConfigRange, DeviceInfo, Direction, Ear, InputSamples, LiveError, LoopbackProbe,
    LoopbackProblem, Observation, OutputSamples, SampleKind, SampleType, StreamErrorKind,
    judge_loopback,
};

fn input(id: &str, configs: Vec<ConfigRange>) -> DeviceInfo {
    device(id, Direction::Input, configs)
}

fn output(id: &str, configs: Vec<ConfigRange>) -> DeviceInfo {
    device(id, Direction::Output, configs)
}

fn stereo() -> Vec<ConfigRange> {
    vec![range_48k(2, SampleType::F32)]
}

fn backend() -> FakeBackend {
    FakeBackend::new(vec![input("in", stereo()), output("out", stereo())])
}

/// 出力した frame を `wire` で加工して入力へ戻し、その間の観測を取り出す。
fn run(
    backend: &FakeBackend,
    probe: &LoopbackProbe,
    side: Option<Ear>,
    wire: impl Fn([f32; 2]) -> [f32; 2],
) -> Observation {
    probe.send(side);
    let mut played = vec![0.0_f32; 2 * 480];
    assert!(
        backend.drain_output(OutputSamples::F32(&mut played)),
        "出力が動いている"
    );
    let captured: Vec<f32> = played
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|&frame| wire(frame))
        .collect();
    assert!(
        backend.feed_input(InputSamples::F32(&captured)),
        "入力が動いている"
    );
    probe.take()
}

fn judge_wire(wire: impl Fn([f32; 2]) -> [f32; 2] + Copy) -> Vec<LoopbackProblem> {
    let backend = backend();
    let mut probe = LoopbackProbe::open(&backend, "in", "out").expect("開ける");
    probe.start().expect("開始できる");
    let silent = run(&backend, &probe, None, wire);
    let left = run(&backend, &probe, Some(Ear::Left), wire);
    let right = run(&backend, &probe, Some(Ear::Right), wire);
    judge_loopback(&silent, &left, &right)
}

#[test]
fn a_straight_wire_passes() {
    assert_eq!(judge_wire(|frame| frame), vec![], "そのまま戻れば問題なし");
}

#[test]
fn swapped_channels_are_reported() {
    assert_eq!(
        judge_wire(|[l, r]| [r, l]),
        vec![
            LoopbackProblem::NotReached(Ear::Left),
            LoopbackProblem::Leaked(Ear::Left),
            LoopbackProblem::NotReached(Ear::Right),
            LoopbackProblem::Leaked(Ear::Right),
        ],
        "左右の入れ替わり"
    );
}

#[test]
fn a_mono_mix_is_reported_as_leak_on_both_sides() {
    assert_eq!(
        judge_wire(|[l, r]| [f32::midpoint(l, r); 2]),
        vec![
            LoopbackProblem::Leaked(Ear::Left),
            LoopbackProblem::Leaked(Ear::Right),
        ],
        "mono 化"
    );
}

#[test]
fn a_silent_loop_is_reported_even_though_the_device_opened() {
    assert_eq!(
        judge_wire(|_| [0.0; 2]),
        vec![
            LoopbackProblem::NotReached(Ear::Left),
            LoopbackProblem::NotReached(Ear::Right),
        ],
        "開けても音が戻らなければ正常としない"
    );
}

#[test]
fn a_foreign_signal_during_silence_is_reported() {
    assert_eq!(
        judge_wire(|[l, r]| [l, r + 0.01]),
        vec![
            LoopbackProblem::NoiseWhileSilent(Ear::Right),
            LoopbackProblem::Leaked(Ear::Left),
        ],
        "別の音が混ざっている"
    );
}

#[test]
fn callbacks_that_never_run_are_reported_and_signals_are_not_judged() {
    let backend = backend();
    let mut probe = LoopbackProbe::open(&backend, "in", "out").expect("開ける");
    probe.start().expect("開始できる");
    let nothing = probe.take();
    assert_eq!(
        judge_loopback(&nothing, &nothing, &nothing),
        vec![LoopbackProblem::NoInput, LoopbackProblem::NoOutput],
        "callback が進まなければ、名前や開けたことからは正常としない"
    );
}

#[test]
fn only_48khz_stereo_devices_are_opened_whatever_the_name() {
    let rate_44k = vec![ConfigRange {
        channels: 2,
        min_sample_rate: 44_100,
        max_sample_rate: 44_100,
        sample_kind: SampleKind::Supported(SampleType::F32),
    }];
    let backend = FakeBackend::new(vec![
        input("BlackHole 2ch", rate_44k),
        input("mono", vec![range_48k(1, SampleType::F32)]),
        input("16ch", vec![range_48k(16, SampleType::F32)]),
        input("in", stereo()),
        output("out", stereo()),
        output("out16", vec![range_48k(16, SampleType::F32)]),
    ]);
    let error = |input_id: &str, output_id: &str| {
        LoopbackProbe::open(&backend, input_id, output_id).expect_err("開かない")
    };
    assert!(
        matches!(
            error("BlackHole 2ch", "out"),
            LiveError::UnsupportedRate { .. }
        ),
        "名前が合っていても 48kHz で使えなければ開かない"
    );
    assert_eq!(
        error("mono", "out"),
        LiveError::NotStereoInput { channels: 1 },
        "1ch の入力"
    );
    assert_eq!(
        error("16ch", "out"),
        LiveError::NotStereoInput { channels: 16 },
        "2ch の構成がない入力"
    );
    assert!(
        matches!(error("in", "out16"), LiveError::UnsupportedChannels { .. }),
        "2ch の構成がない出力"
    );
    assert!(backend.input_spec().is_none(), "断ったときは入力を開かない");
}

#[test]
fn stream_errors_are_reported_with_their_direction() {
    let backend = backend();
    let probe = LoopbackProbe::open(&backend, "in", "out").expect("開ける");
    assert!(
        backend.emit_error(Direction::Input, StreamErrorKind::DeviceLost),
        "入力は開いている"
    );
    assert_eq!(
        probe.take_errors(),
        vec![(Direction::Input, StreamErrorKind::DeviceLost)],
        "向きと種類"
    );
}
