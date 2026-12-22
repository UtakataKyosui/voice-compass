//! callback サイズの組み直しとクロック差の吸収（Issue #65）。
//!
//! 長時間の試験は仮想時間の決定的なシミュレーションで、入力と出力の callback を
//! それぞれのクロックの順に起こし、そのたびに worker の代わりに block を作り切る。

use std::num::NonZeroUsize;

use live_audio::{
    BlockSize, FrameConsumer, FrameProducer, InputStage, PREFILL_FRAMES, RING_CAPACITY_FRAMES,
    RingMonitor, frame_ring,
};

const RATE: f64 = 48_000.0;

/// 起動直後とみなす時間（秒）。この間の不足は別に数える。
const WARM_UP_SECONDS: f64 = 60.0;

fn ring() -> (FrameProducer<f32>, FrameConsumer<f32>, RingMonitor) {
    let capacity = NonZeroUsize::new(RING_CAPACITY_FRAMES).expect("容量は 0 でない");
    frame_ring(capacity)
}

fn frames_f64(frames: usize) -> f64 {
    f64::from(u32::try_from(frames).expect("試験の frame 数は u32 に収まる"))
}

/// 1 区間（5 分）の出力側 queue 深さの平均と、補正量の平均。
#[derive(Debug, Clone, Copy)]
struct Window {
    depth: f64,
    correction_ppm: f64,
}

#[derive(Debug)]
struct Report {
    windows: Vec<Window>,
    max_abs_correction_ppm: f64,
    /// 補正量の変化を、変化の間に出力した時間で割った値の最大（ppm/秒）。
    max_slew: f64,
    input_overflows: u64,
    output_overflows: u64,
    output_underflows: u64,
    underflows_in_warm_up: u64,
}

/// `drift_ppm` は出力に対する入力クロックの差。callback サイズは順に繰り返す。
fn simulate(drift_ppm: f64, inputs: &[usize], output: usize, minutes: u32) -> Report {
    const WINDOW_SECONDS: f64 = 300.0;
    let (mut input_tx, input_rx, input_ring) = ring();
    let capacity = NonZeroUsize::new(RING_CAPACITY_FRAMES).expect("容量は 0 でない");
    let (mut output_tx, mut output_rx, output_ring) = frame_ring::<f32>(capacity);
    let mut stage = InputStage::new(input_rx, BlockSize::Frames256).expect("resampler を作れる");

    let input_rate = RATE * (1.0 + drift_ppm * 1e-6);
    let silence = vec![0.25_f32; inputs.iter().copied().max().unwrap_or(0)];
    let mut sizes = inputs.iter().copied().cycle();
    let mut next_input_size = sizes.next().expect("入力サイズは 1 つ以上");
    // 入力 callback は、その分の frames が録れた時刻に届く。
    let mut next_input = frames_f64(next_input_size) / input_rate;
    let mut next_output = f64::INFINITY;

    let end = f64::from(minutes) * 60.0;
    let mut now = 0.0;
    let mut report = Report {
        windows: Vec::new(),
        max_abs_correction_ppm: 0.0,
        max_slew: 0.0,
        input_overflows: 0,
        output_overflows: 0,
        output_underflows: 0,
        underflows_in_warm_up: 0,
    };
    let (mut depth_sum, mut ppm_sum, mut samples) = (0.0, 0.0, 0.0);
    let mut window_end = WINDOW_SECONDS;
    let (mut produced, mut last_change_at) = (0_usize, 0_usize);
    let mut last_ppm = 0.0;

    while now < end {
        if next_input <= next_output {
            now = next_input;
            input_tx.push(silence[..next_input_size].iter().copied());
            next_input_size = sizes.next().expect("繰り返すので尽きない");
            next_input += frames_f64(next_input_size) / input_rate;
        } else {
            now = next_output;
            next_output += frames_f64(output) / RATE;
            depth_sum += frames_f64(output_ring.depth());
            ppm_sum += stage.correction_ppm();
            samples += 1.0;
            output_rx.pop_or_silence(output, |_| {});
            if now < WARM_UP_SECONDS {
                report.underflows_in_warm_up = output_ring.stats().underflow_events;
            }
        }
        while let Some(block) = stage
            .next_block(output_ring.depth())
            .expect("resampler は失敗しない")
        {
            let length = block.len();
            produced += length;
            output_tx.push(block.iter().copied());
            let ppm = stage.correction_ppm();
            report.max_abs_correction_ppm = report.max_abs_correction_ppm.max(ppm.abs());
            if (ppm - last_ppm).abs() > 0.0 {
                // 今の block より前に出力した時間の間の変化。
                let elapsed = frames_f64(produced - length - last_change_at) / RATE;
                report.max_slew = report.max_slew.max((ppm - last_ppm).abs() / elapsed);
                last_change_at = produced - length;
                last_ppm = ppm;
            }
        }
        if next_output.is_infinite() && output_ring.depth() >= PREFILL_FRAMES {
            next_output = now + frames_f64(output) / RATE;
        }
        if now >= window_end {
            report.windows.push(Window {
                depth: depth_sum / samples,
                correction_ppm: ppm_sum / samples,
            });
            (depth_sum, ppm_sum, samples) = (0.0, 0.0, 0.0);
            window_end += WINDOW_SECONDS;
        }
    }
    report.input_overflows = input_ring.stats().overflow_events;
    report.output_overflows = output_ring.stats().overflow_events;
    report.output_underflows = output_ring.stats().underflow_events;
    report
}

fn assert_absorbs(drift_ppm: f64) {
    let report = simulate(drift_ppm, &[100, 300, 37], 480, 60);
    assert_eq!(
        (
            report.input_overflows,
            report.output_overflows,
            report.output_underflows - report.underflows_in_warm_up
        ),
        (0, 0, 0),
        "{drift_ppm}ppm で起動後の取りこぼしがない"
    );
    // 蓄積 512 frames と 480 frames の出力 callback では、起動直後の余裕が block より小さい。
    assert!(
        report.underflows_in_warm_up <= 1,
        "起動直後の不足: {}",
        report.underflows_in_warm_up
    );
    assert!(
        report.max_abs_correction_ppm <= 1_000.0,
        "補正量: {}",
        report.max_abs_correction_ppm
    );
    assert!(
        report.max_slew <= 100.0 + 1e-6,
        "補正量の変化: {}ppm/秒",
        report.max_slew
    );
    assert_eq!(report.windows.len(), 12, "5 分の区間が 12 個");
    // 立ち上がりの最初の区間を除き、深さの平均が 1 block 以上は動かない。
    let base = report.windows[1];
    for (index, window) in report.windows.iter().enumerate().skip(1) {
        assert!(
            (window.depth - base.depth).abs() < 256.0,
            "区間 {index} の深さが一方向に動く: {:?}",
            report.windows
        );
        assert!(
            (window.correction_ppm + drift_ppm).abs() < 20.0,
            "区間 {index} の平均の補正量がクロック差を打ち消さない: {:?}",
            report.windows
        );
    }
}

#[test]
fn faster_input_clock_is_absorbed_for_60_virtual_minutes() {
    assert_absorbs(200.0);
}

#[test]
fn slower_input_clock_is_absorbed_for_60_virtual_minutes() {
    assert_absorbs(-200.0);
}

#[test]
fn drift_beyond_the_correction_range_saturates_and_is_counted() {
    // 1000ppm を超える差は吸収できず、入力側か出力側があふれる。上の試験が発散を検出できることの確認でもある。
    let fast = simulate(3_000.0, &[480], 480, 5);
    assert!(fast.max_abs_correction_ppm <= 1_000.0, "上限を超えない");
    assert!(
        fast.input_overflows + fast.output_overflows > 0,
        "あふれを数える: {fast:?}"
    );
    let slow = simulate(-3_000.0, &[480], 480, 5);
    assert!(slow.max_abs_correction_ppm <= 1_000.0, "上限を超えない");
    assert!(slow.output_underflows > 0, "不足を数える: {slow:?}");
}

#[test]
fn irregular_callbacks_become_fixed_blocks_and_the_rest_is_carried_over() {
    for block in [
        BlockSize::Frames128,
        BlockSize::Frames256,
        BlockSize::Frames512,
    ] {
        let (mut input_tx, input_rx, input_ring) = ring();
        let mut stage = InputStage::new(input_rx, block).expect("resampler を作れる");
        let (mut pushed, mut blocks) = (0, 0);
        for size in [100, 300, 37, 100, 300, 37, 1_000] {
            input_tx.push(std::iter::repeat_n(0.5, size));
            pushed += size;
            while let Some(out) = stage.next_block(0).expect("resampler は失敗しない") {
                assert_eq!(out.len(), block.frames(), "{block:?} の長さだけ");
                blocks += 1;
            }
            let consumed = usize::try_from(stage.consumed_frames()).expect("usize に収まる");
            assert_eq!(consumed + input_ring.depth(), pushed, "余りは ring に残る");
            assert!(
                input_ring.depth() <= block.frames() + 1,
                "1 block 分あれば処理する: 残り {}",
                input_ring.depth()
            );
        }
        assert!(
            blocks >= pushed / block.frames() - 1,
            "{block:?}: {blocks} block"
        );
    }
}

#[test]
fn first_three_callbacks_of_the_spec_scenario_make_one_block() {
    let (mut input_tx, input_rx, input_ring) = ring();
    let mut stage = InputStage::new(input_rx, BlockSize::default()).expect("resampler を作れる");
    let mut lengths = Vec::new();
    for size in [100, 300, 37] {
        input_tx.push(std::iter::repeat_n(0.0, size));
        while let Some(out) = stage.next_block(0).expect("resampler は失敗しない") {
            lengths.push(out.len());
        }
    }
    assert_eq!(lengths, [256], "437 frames から 256 の block が 1 つ");
    assert!(input_ring.depth() > 0, "余りは次の block に持ち越す");
}

#[test]
fn insufficient_input_is_not_consumed() {
    let (mut input_tx, input_rx, input_ring) = ring();
    let mut stage = InputStage::new(input_rx, BlockSize::default()).expect("resampler を作れる");
    input_tx.push(std::iter::repeat_n(0.0, 100));
    assert!(
        stage.next_block(0).expect("失敗しない").is_none(),
        "block に満たない"
    );
    assert_eq!(input_ring.depth(), 100, "読まない");
}

#[test]
fn resampled_sine_has_no_discontinuity_between_blocks() {
    let (mut input_tx, input_rx, _) = ring();
    let mut stage = InputStage::new(input_rx, BlockSize::default()).expect("resampler を作れる");
    let step = std::f32::consts::TAU * 1_000.0 / 48_000.0;
    let mut phase = 0.0_f32;
    let mut output = Vec::new();
    for size in [100, 300, 37].into_iter().cycle().take(90) {
        input_tx.push(
            (0..size)
                .map(|_| {
                    let value = 0.5 * phase.sin();
                    phase = (phase + step) % std::f32::consts::TAU;
                    value
                })
                .collect::<Vec<_>>()
                .into_iter(),
        );
        while let Some(block) = stage.next_block(0).expect("失敗しない") {
            output.extend_from_slice(block);
        }
    }
    // resampler の立ち上がりを除き、1 sample の変化が正弦波の最大傾きを超えない。
    let steady = &output[256..];
    assert!(steady.len() > 9_000, "十分な長さ");
    let max_step = steady
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(max_step <= 0.5 * step * 1.01, "不連続: {max_step}");
    let peak = steady.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    assert!((peak - 0.5).abs() < 0.01, "振幅: {peak}");
}
