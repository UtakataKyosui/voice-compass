//! E2E 遅延と長時間試験の測定の道具（Issue #68）。実機の代わりに、出力を遅らせて入力へ戻す。

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::measure::{
    LatencyReport, LatencyRun, LatencyStats, Probe, ProbeBackend, REQUIRED_MEASUREMENTS, Range,
    dropouts_between,
};
use live_audio::{
    BlockSize, Direction, InputChannel, InputSamples, LiveSession, LiveState, Metrics,
    OutputSamples, PipelineConfig, ProcessorFactory, RingStats, SampleType,
};

const CALLBACK: usize = 240;
const TICK: Duration = Duration::from_millis(5);

/// 出力の左を `cable` frames 後の入力へ戻しながら、`callbacks` 回動かす。
fn loopback(block: BlockSize, cable: usize, measurements: usize) -> (Vec<u64>, u64) {
    let fake = FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ]);
    let (backend, mut probe): (_, Probe) = ProbeBackend::new(fake, InputChannel::default(), 0.05);
    let runner = ManualRunner::default();
    let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
    let mut session = LiveSession::new(backend, runner.clone(), factory);
    session
        .start(&PipelineConfig {
            input_device: Some("mic".to_owned()),
            output_device: Some("phones".to_owned()),
            block,
            ..PipelineConfig::default()
        })
        .expect("開始");
    let mut line: VecDeque<f32> = std::iter::repeat_n(0.0, cable).collect();
    let mut results = Vec::new();
    let mut now = Duration::ZERO;
    let mut unmuted = false;
    for _ in 0..200_000 {
        let input: Vec<f32> = (0..CALLBACK)
            .map(|_| line.pop_front().unwrap_or(0.0))
            .collect();
        session
            .backend()
            .inner()
            .feed_input(InputSamples::F32(&input));
        runner.pump().expect("DSP");
        let mut output = vec![0.0_f32; CALLBACK * 2];
        session
            .backend()
            .inner()
            .drain_output(OutputSamples::F32(&mut output));
        // ケーブルの減衰。経路を一周するたびに小さくなる。
        line.extend(output.as_chunks::<2>().0.iter().map(|[l, _]| l * 0.8));
        now += TICK;
        let state = session.poll(now);
        assert_ne!(state, LiveState::Faulted, "{:?}", session.cause());
        if state == LiveState::Running && !unmuted {
            session.unmute().expect("Running");
            unmuted = true;
        }
        probe.drain_into(&mut results);
        if results.len() >= measurements {
            break;
        }
    }
    (results, probe.misses())
}

#[test]
fn the_loop_interval_follows_the_path_latency_for_every_block_size() {
    for block in [
        BlockSize::Frames128,
        BlockSize::Frames256,
        BlockSize::Frames512,
    ] {
        let (short, misses) = loopback(block, 480, REQUIRED_MEASUREMENTS);
        assert_eq!(short.len(), REQUIRED_MEASUREMENTS, "{block:?}: 100 回測る");
        assert_eq!(misses, 0, "{block:?}");
        let (long, _) = loopback(block, 960, REQUIRED_MEASUREMENTS);
        let short = LatencyStats::from_frames(&short).expect("空でない");
        let long = LatencyStats::from_frames(&long).expect("空でない");
        // 一周の時間はケーブルの遅延を 1 回含むので、10ms 伸ばした分だけ長くなる。
        let difference = long.p50_ms - short.p50_ms;
        assert!((difference - 10.0).abs() < 1.0, "{block:?}: {difference}");
        assert!(short.p50_ms > 10.0, "経路の遅延がある: {short:?}");
        assert!(short.p50_ms <= short.p95_ms && short.p95_ms <= short.max_ms);
    }
}

#[test]
fn percentiles_use_the_nearest_rank_and_judge_only_with_100_samples() {
    // 48 frames = 1ms。
    let frames: Vec<u64> = (1..=100).map(|ms| ms * 48).collect();
    let stats = LatencyStats::from_frames(&frames).expect("空でない");
    assert_eq!(
        (stats.count, stats.p50_ms, stats.p95_ms, stats.max_ms),
        (100, 50.0, 95.0, 100.0)
    );
    assert_eq!(stats.meets_target(), Some(false));
    let few = LatencyStats::from_frames(&frames[..99]).expect("空でない");
    assert_eq!(few.meets_target(), None, "99 回では判定しない");
    let on_target = LatencyStats::from_frames(&[30 * 48; 100]).expect("空でない");
    assert_eq!(on_target.meets_target(), Some(true), "30ms ちょうどは達成");
    assert_eq!(LatencyStats::from_frames(&[]), None);
}

#[test]
fn the_report_contains_every_recorded_item() {
    let run = |block_frames, ms: u64| LatencyRun {
        block_frames,
        stats: LatencyStats::from_frames(&vec![ms * 48; 100]),
        misses: 2,
        input_depth: Range {
            min: 0.0,
            max: 300.0,
        },
        output_depth: Range::including(Some(Range::including(None, 512.0)), 700.0),
        correction_ppm: Range {
            min: -20.0,
            max: 30.0,
        },
        input_ring: RingStats::default(),
        output_ring: RingStats::default(),
    };
    let text = LatencyReport {
        input_device: "USB mic".to_owned(),
        output_device: "wired phones".to_owned(),
        os: "macOS x".to_owned(),
        runs: vec![run(128, 20), run(256, 35)],
    }
    .to_markdown();
    for expected in [
        "USB mic",
        "wired phones",
        "macOS x",
        "48000Hz",
        "| 128 | 100 | 2 | 20.00 | 20.00 | 20.00 | 0-300 | 512-700 | -20〜30 |",
        "block 128: 達成",
        "block 256: 未達。原因を記録し、ADR か改善まで Gate C を保留する",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

#[test]
fn only_dropouts_after_the_warm_up_count() {
    let mut warm_up = Metrics::default();
    warm_up.output_ring.underflow_events = 1;
    let mut end = warm_up;
    assert_eq!(dropouts_between(&warm_up, &end), 0);
    end.input_ring.overflow_events = 2;
    end.output_ring.underflow_events = 4;
    assert_eq!(dropouts_between(&warm_up, &end), 5);
}
