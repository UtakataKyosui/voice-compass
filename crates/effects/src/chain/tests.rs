use std::collections::VecDeque;

use audio_core::{
    AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, SAMPLE_PEAK_CEILING,
    Timing,
};

use super::{Chain, ChainSettings};
use crate::eq::EqSettings;
use crate::gain::GainDb;
use crate::limiter::LOOKAHEAD_FRAMES;
use crate::reverb::{REVERB_TAIL_FRAMES, ReverbWet};

/// HRTF の代わり。`latency` frames 遅らせて、左右に倍率を掛ける。
struct Mock {
    latency: usize,
    tail: usize,
    gains: (f32, f32),
    line: VecDeque<f32>,
    block: usize,
    remaining: usize,
}

impl Mock {
    fn boxed(latency: usize, tail: usize, gains: (f32, f32)) -> Box<Self> {
        Box::new(Self {
            latency,
            tail,
            gains,
            line: VecDeque::from(vec![0.0; latency]),
            block: 0,
            remaining: 0,
        })
    }

    fn step(&mut self, x: f32) -> (f32, f32) {
        self.line.push_back(x);
        let y = self.line.pop_front().expect("1 つ積んだ");
        (y * self.gains.0, y * self.gains.1)
    }
}

impl AudioProcessor for Mock {
    fn timing(&self) -> Timing {
        Timing {
            latency_frames: self.latency,
            tail_frames: self.tail,
        }
    }

    fn prepare(&mut self, _: u32, block_frames: usize) -> Result<(), AudioError> {
        self.block = block_frames;
        Ok(())
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        _: &Params,
    ) -> Result<(), AudioError> {
        if mono.iter().any(|v| v.abs() > 1.0) {
            return Err(AudioError::new(ErrorCode::NonFiniteSample));
        }
        for ((&x, l), r) in mono.iter().zip(left).zip(right) {
            (*l, *r) = self.step(x);
        }
        self.remaining = self.latency + self.tail;
        Ok(())
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        let valid_frames = self.remaining.min(self.block);
        for (l, r) in left.iter_mut().zip(right.iter_mut()).take(valid_frames) {
            (*l, *r) = self.step(0.0);
        }
        self.remaining -= valid_frames;
        let status = if self.remaining == 0 {
            FlushStatus::Complete
        } else {
            FlushStatus::Remaining
        };
        Ok(FlushResult {
            valid_frames,
            status,
        })
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.line = VecDeque::from(vec![0.0; self.latency]);
        self.remaining = 0;
        Ok(())
    }
}

fn front() -> Params {
    Params {
        azimuth_deg: 0.0,
        elevation_deg: 0.0,
        distance_m: 1.0,
    }
}

fn prepared(mock: Box<Mock>, settings: ChainSettings, block: usize) -> Chain {
    let mut chain = Chain::new(mock, settings);
    chain.prepare(48_000, block).expect("prepare");
    chain
}

/// `input` を `block` ずつ処理して flush し、`process` と `flush` をつないだ列を返す。
fn stream(chain: &mut Chain, input: &[f32], block: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
    for chunk in input.chunks(block) {
        let mut mono = chunk.to_vec();
        mono.resize(block, 0.0);
        chain
            .process(&mono, &mut l, &mut r, &front())
            .expect("process");
        left.extend_from_slice(&l);
        right.extend_from_slice(&r);
    }
    loop {
        let result = chain.flush(&mut l, &mut r).expect("flush");
        left.extend_from_slice(&l[..result.valid_frames]);
        right.extend_from_slice(&r[..result.valid_frames]);
        if result.status == FlushStatus::Complete {
            break;
        }
    }
    (left, right)
}

fn impulse(len: usize, amplitude: f32) -> Vec<f32> {
    let mut x = vec![0.0; len];
    x[0] = amplitude;
    x
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-6
}

#[test]
fn latency_is_the_sum_of_hrtf_and_lookahead() {
    let mut chain = Chain::new(Mock::boxed(64, 100, (1.0, 1.0)), ChainSettings::default());
    assert_eq!(
        chain.timing(),
        Timing {
            latency_frames: 0,
            tail_frames: 0
        },
        "prepare 前は 0"
    );
    chain.prepare(48_000, 256).expect("prepare");
    assert_eq!(
        chain.timing(),
        Timing {
            latency_frames: 64 + LOOKAHEAD_FRAMES,
            tail_frames: 100
        },
        "limiter の 240 を含む"
    );
}

/// input gain は HRTF の前、master gain は後、その後に左右共通の limiter。
#[test]
fn stages_run_in_the_fixed_order() {
    let settings = ChainSettings {
        input_gain: GainDb::new(-6.0).expect("範囲内"),
        master_gain: GainDb::new(-6.0).expect("範囲内"),
        ..ChainSettings::default()
    };
    let g = settings.input_gain.linear();
    // HRTF が 8 倍にしても、master を掛けてから guard する。
    let mut chain = prepared(Mock::boxed(0, 0, (8.0, 0.5)), settings, 256);
    let (left, right) = stream(&mut chain, &impulse(256, 0.8), 256);
    assert!(
        close(left[LOOKAHEAD_FRAMES], SAMPLE_PEAK_CEILING),
        "8 倍は limiter で収める: {}",
        left[LOOKAHEAD_FRAMES]
    );
    // limiter の前は、左が 0.8·g·8·g、右が 0.8·g·0.5·g。
    let limit = SAMPLE_PEAK_CEILING / (0.8 * g * 8.0 * g);
    assert!(
        close(right[LOOKAHEAD_FRAMES], 0.8 * g * 0.5 * g * limit),
        "input gain → HRTF → master gain → limiter: {}",
        right[LOOKAHEAD_FRAMES]
    );
}

/// HRTF が無音を出せば出力も無音で、dry は混ざらない。
#[test]
fn hrtf_output_is_fully_wet() {
    let mut chain = prepared(Mock::boxed(0, 0, (0.0, 0.0)), ChainSettings::default(), 256);
    let (left, right) = stream(&mut chain, &[0.5; 512], 256);
    assert!(
        left.iter().chain(&right).all(|v| v.to_bits() == 0),
        "dry が混ざらない"
    );
}

#[test]
fn flush_completes_the_stream_up_to_latency_plus_tail() {
    let mut chain = prepared(
        Mock::boxed(64, 300, (1.0, 1.0)),
        ChainSettings::default(),
        128,
    );
    let (left, _) = stream(&mut chain, &impulse(128, 0.5), 128);
    assert_eq!(left.len(), 128 + 64 + LOOKAHEAD_FRAMES + 300, "L + P + T");
    assert!(close(left[64 + LOOKAHEAD_FRAMES], 0.5), "遅延の後に現れる");
}

#[test]
fn flush_without_input_has_no_tail() {
    let mut chain = prepared(
        Mock::boxed(64, 300, (1.0, 1.0)),
        ChainSettings::default(),
        128,
    );
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    let result = chain.flush(&mut l, &mut r).expect("flush");
    assert_eq!(
        (result.valid_frames, result.status),
        (0, FlushStatus::Complete),
        "tail はない"
    );
}

/// `flush` を 3 回呼び、どれも出力のない完了になることを確かめる。
fn assert_flush_stays_complete(chain: &mut Chain, context: &str) {
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    for call in 1..=3 {
        let result = chain.flush(&mut l, &mut r).expect("flush");
        assert_eq!(
            (result.valid_frames, result.status),
            (0, FlushStatus::Complete),
            "{context}: {call} 回目"
        );
    }
}

#[test]
fn repeated_flush_without_input_stays_complete() {
    let mut chain = prepared(
        Mock::boxed(64, 300, (1.0, 1.0)),
        ChainSettings::default(),
        128,
    );
    assert_flush_stays_complete(&mut chain, "process 前");
}

#[test]
fn repeated_flush_after_completion_stays_complete() {
    let mut chain = prepared(
        Mock::boxed(64, 300, (1.0, 1.0)),
        ChainSettings::default(),
        128,
    );
    let (left, _) = stream(&mut chain, &impulse(128, 0.5), 128);
    assert_eq!(left.len(), 128 + 64 + LOOKAHEAD_FRAMES + 300, "L + P + T");
    assert_flush_stays_complete(&mut chain, "flush の完了後");
}

#[test]
fn repeated_flush_after_reset_stays_complete() {
    let mut chain = prepared(
        Mock::boxed(64, 300, (1.0, 1.0)),
        ChainSettings::default(),
        128,
    );
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    chain
        .process(&[0.5; 128], &mut l, &mut r, &front())
        .expect("process");
    chain.reset().expect("reset");
    assert_flush_stays_complete(&mut chain, "reset の後");
}

/// block の分け方が違っても同じ出力になる（オフラインとライブの差）。
#[test]
fn block_size_does_not_change_the_output() {
    let input: Vec<f32> = (0..3000_u16)
        .map(|i| f32::from(i % 97) / 100.0 - 0.4)
        .collect();
    let settings = ChainSettings {
        input_gain: GainDb::new(-3.0).expect("範囲内"),
        master_gain: GainDb::new(-12.0).expect("範囲内"),
        eq: EqSettings::new(6.0, -6.0).expect("範囲内"),
        reverb: ReverbWet::new(0.1).expect("範囲内"),
    };
    let run = |block| {
        let mut chain = prepared(Mock::boxed(64, 100, (0.9, 0.3)), settings, block);
        stream(&mut chain, &input, block)
    };
    let (offline_l, offline_r) = run(1024);
    let (live_l, live_r) = run(256);
    let len = input.len() + 64 + LOOKAHEAD_FRAMES + 100 + REVERB_TAIL_FRAMES;
    for (a, b) in [(&offline_l, &live_l), (&offline_r, &live_r)] {
        assert!(
            a[..len].iter().zip(&b[..len]).all(|(&x, &y)| close(x, y)),
            "差は 1e-6 以内"
        );
    }
}

#[test]
fn reset_clears_the_delay_line() {
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), ChainSettings::default(), 128);
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    chain
        .process(&[0.5; 128], &mut l, &mut r, &front())
        .expect("process");
    chain.reset().expect("reset");
    let (left, _) = stream(&mut chain, &[0.0; 512], 128);
    assert!(left.iter().all(|v| v.to_bits() == 0), "前の入力が残らない");
}

#[test]
fn non_finite_stage_output_mutes_and_faults() {
    for bad in [f32::NAN, f32::INFINITY] {
        let mut chain = prepared(Mock::boxed(0, 0, (bad, 1.0)), ChainSettings::default(), 128);
        let (mut l, mut r) = (vec![1.0; 128], vec![1.0; 128]);
        let error = chain
            .process(&[0.5; 128], &mut l, &mut r, &front())
            .expect_err("非有限値");
        assert_eq!(error.code, ErrorCode::NonFiniteSample, "{bad}: {error}");
        assert!(l.iter().chain(&r).all(|v| v.to_bits() == 0), "ミュートする");
        let state = chain.process(&[0.0; 128], &mut l, &mut r, &front());
        assert_eq!(
            state.expect_err("Faulted").code,
            ErrorCode::InvalidState,
            "reset するまで受け付けない"
        );
        chain.reset().expect("reset で戻る");
    }
}

#[test]
fn caller_mistakes_do_not_fault_the_chain() {
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), ChainSettings::default(), 128);
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    let error = chain
        .process(&[0.0; 64], &mut l, &mut r, &front())
        .expect_err("長さ違い");
    assert_eq!(error.code, ErrorCode::BufferLength, "{error}");
    chain
        .process(&[0.0; 128], &mut l, &mut r, &front())
        .expect("続けられる");
}

/// 不正な音声入力は、当該 block を無音にして `Faulted` にする
/// （`docs/AUDIO_PIPELINE.md` の 8、9 節）。`reset` で戻る。
#[test]
fn invalid_input_mutes_and_faults() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.5, -1.0001] {
        let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), ChainSettings::default(), 128);
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        chain
            .process(&[0.5; 128], &mut l, &mut r, &front())
            .expect("process");
        let mut mono = [0.0; 128];
        mono[5] = bad;
        l.fill(0.5);
        r.fill(0.5);
        let error = chain
            .process(&mono, &mut l, &mut r, &front())
            .expect_err("不正な入力");
        assert_eq!(
            (error.code, error.frame),
            (ErrorCode::NonFiniteSample, Some(5)),
            "{bad}"
        );
        assert!(
            l.iter().chain(&r).all(|v| v.to_bits() == 0),
            "当該 block は無音: {bad}"
        );
        let error = chain
            .process(&[0.0; 128], &mut l, &mut r, &front())
            .expect_err("Faulted の process");
        assert_eq!(error.code, ErrorCode::InvalidState, "{bad}");
        let error = chain.flush(&mut l, &mut r).expect_err("Faulted の flush");
        assert_eq!(error.code, ErrorCode::InvalidState, "{bad}");
        chain.reset().expect("reset で戻る");
        chain
            .process(&[0.0; 128], &mut l, &mut r, &front())
            .expect("復帰後は process できる");
        assert!(
            l.iter().chain(&r).all(|v| v.to_bits() == 0),
            "reset 後は前の入力が limiter の遅延線に残らない: {bad}"
        );
    }
}

#[test]
fn prepare_checks_rate_block_and_state() {
    let new = || Chain::new(Mock::boxed(0, 0, (1.0, 1.0)), ChainSettings::default());
    for (rate, block, code) in [
        (44_100, 256, ErrorCode::UnsupportedFormat),
        (48_000, 0, ErrorCode::InvalidParameter),
    ] {
        let error = new().prepare(rate, block).expect_err("規約外");
        assert_eq!(error.code, code, "{rate} {block}");
    }
    let mut chain = new();
    chain.prepare(48_000, 256).expect("prepare");
    let error = chain.prepare(48_000, 256).expect_err("2 回目");
    assert_eq!(error.code, ErrorCode::InvalidState, "{error}");
}

/// 両 shelf が +6dB でも、インパルスと最大振幅の正弦波は finite で ceiling 以下。
#[test]
fn maximum_eq_stays_finite_and_below_the_ceiling() {
    let settings = ChainSettings {
        eq: EqSettings::new(6.0, 6.0).expect("範囲内"),
        ..ChainSettings::default()
    };
    let sine = |hz: f32| -> Vec<f32> {
        (0..4_800_u16)
            .map(|i| (core::f32::consts::TAU * hz * f32::from(i) / 48_000.0).sin())
            .collect()
    };
    let square: Vec<f32> = (0..4_800_u16)
        .map(|i| if (i / 3).is_multiple_of(2) { 1.0 } else { -1.0 })
        .collect();
    for input in [
        impulse(4_800, 1.0),
        sine(100.0),
        sine(1_000.0),
        sine(8_000.0),
        square,
    ] {
        let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), settings, 256);
        let (left, right) = stream(&mut chain, &input, 256);
        assert!(
            left.iter()
                .chain(&right)
                .all(|v| v.is_finite() && v.abs() <= 0.891_252),
            "finite かつ ceiling 以下"
        );
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Attempt {
    None,
    RejectedChange,
}

/// 範囲外の EQ は型で拒否するので、chain は旧設定のまま処理する。
#[test]
fn rejected_eq_keeps_the_previous_setting() {
    let settings = ChainSettings {
        eq: EqSettings::new(6.0, 0.0).expect("範囲内"),
        ..ChainSettings::default()
    };
    let run = |attempt: Attempt| {
        let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), settings, 256);
        if attempt == Attempt::RejectedChange {
            let rejected = EqSettings::new(7.0, 0.0).and_then(|eq| chain.set_eq(eq));
            assert!(rejected.is_err(), "+7dB は拒否する");
        }
        stream(&mut chain, &[0.25; 512], 256).0
    };
    assert_eq!(
        run(Attempt::RejectedChange),
        run(Attempt::None),
        "出力は変わらない"
    );
}

fn sine(hz: f32, amplitude: f32) -> Vec<f32> {
    (0..256 * 40_u16)
        .map(|i| amplitude * (core::f32::consts::TAU * hz * f32::from(i) / 48_000.0).sin())
        .collect()
}

/// `input` の後に無音の block を足し続けたときの出力。`flush` が返すべき列の基準にする。
fn continued_with_silence(chain: &mut Chain, input: &[f32], block: usize, len: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
    let mut input = input.to_vec();
    input.resize(input.len().next_multiple_of(block), 0.0);
    input.resize(len.next_multiple_of(block), 0.0);
    let mut out = Vec::new();
    for mono in input.chunks(block) {
        chain
            .process(mono, &mut l, &mut r, &front())
            .expect("process");
        out.extend_from_slice(&l);
    }
    out
}

/// `input` を処理し、`change` を呼んでから flush すると、無音を続けて処理した場合と一致し、長さは
/// 報告する `L + P + T` になる。
fn assert_flush_matches_silence(
    settings: ChainSettings,
    input: &[f32],
    block: usize,
    change: impl Fn(&mut Chain),
) {
    let new = || prepared(Mock::boxed(64, 300, (1.0, 1.0)), settings, block);
    let mut chain = new();
    let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
    let mut out = Vec::new();
    for chunk in input.chunks(block) {
        let mut mono = chunk.to_vec();
        mono.resize(block, 0.0);
        chain
            .process(&mono, &mut l, &mut r, &front())
            .expect("process");
        out.extend_from_slice(&l);
    }
    change(&mut chain);
    let timing = chain.timing();
    let processed = out.len();
    loop {
        let result = chain.flush(&mut l, &mut r).expect("flush");
        out.extend_from_slice(&l[..result.valid_frames]);
        if result.status == FlushStatus::Complete {
            break;
        }
    }
    assert_eq!(
        out.len(),
        processed + timing.latency_frames + timing.tail_frames,
        "{block}: 報告した長さだけ出す"
    );

    let mut reference = new();
    let mut silent = input.to_vec();
    silent.resize(processed, 0.0);
    let head = continued_with_silence(&mut reference, &silent, block, processed);
    change(&mut reference);
    let rest = continued_with_silence(&mut reference, &[], block, out.len() + 4_096 - processed);
    let expected: Vec<f32> = head.into_iter().chain(rest).collect();
    // reverb は入力が完全な 0 になってから打ち切る。基準の側は EQ がごく小さい値を出し続けて
    // 打ち切りが遅れるので、reverb が ON なら fade（最後の 200ms）の手前までを比べる。
    let reverb = settings.reverb != ReverbWet::OFF;
    let compared = if reverb {
        processed + REVERB_TAIL_FRAMES - 9_600
    } else {
        out.len()
    };
    for (i, (&a, &b)) in out.iter().zip(&expected).take(compared).enumerate() {
        assert!(close(a, b), "{block}: {i} frame 目 {a} != {b}");
    }
    if reverb {
        // HRTF の応答は、EQ の tail と mock の遅延 64 frames で終わる。
        let end = processed + 1_044 + 64 + LOOKAHEAD_FRAMES + REVERB_TAIL_FRAMES;
        assert!(
            out.iter().skip(end).all(|v| v.to_bits() == 0),
            "{block}: reverb を打ち切る"
        );
    } else {
        assert!(
            expected[out.len()..].iter().all(|v| v.abs() <= 1e-6),
            "{block}: 打ち切った後に応答が残らない"
        );
    }
}

/// 最後の frame まで音があっても、EQ の応答を捨てない（`timing` の tail に含める）。
#[test]
fn eq_response_after_the_last_input_is_flushed() {
    let mut input = vec![0.0; 256];
    input[255] = 0.25;
    let loud = sine(100.0, 1.0);
    for (low, high) in [(6.0, 0.0), (6.0, -6.0), (-6.0, -6.0), (0.0, 6.0)] {
        let settings = ChainSettings {
            eq: EqSettings::new(low, high).expect("範囲内"),
            ..ChainSettings::default()
        };
        for block in [64, 256, 1_024] {
            assert_flush_matches_silence(settings, &input, block, |_| {});
        }
        assert_flush_matches_silence(settings, &loud, 256, |_| {});
    }
}

/// EQ の tail は平坦でないときだけ足す。
#[test]
fn eq_tail_is_added_only_when_the_eq_is_not_flat() {
    let tail = |eq| {
        let settings = ChainSettings {
            eq,
            ..ChainSettings::default()
        };
        prepared(Mock::boxed(64, 300, (1.0, 1.0)), settings, 256)
            .timing()
            .tail_frames
    };
    assert_eq!(
        tail(EqSettings::default()),
        300,
        "平坦なら HRTF の tail だけ"
    );
    assert_eq!(
        tail(EqSettings::new(0.0, -0.5).expect("範囲内")),
        300 + 1_044,
        "EQ の tail を足す"
    );
}

/// `process` の後、`flush` の前に EQ を替えても、EQ の応答を捨てない。
#[test]
fn eq_changed_just_before_flush_is_drained() {
    let flat = EqSettings::default();
    let boost = EqSettings::new(6.0, 6.0).expect("範囲内");
    let input = sine(100.0, 1.0);
    for (from, to) in [
        (flat, boost),
        (boost, flat),
        (boost, EqSettings::new(-6.0, 0.0).expect("範囲内")),
    ] {
        let settings = ChainSettings {
            eq: from,
            ..ChainSettings::default()
        };
        assert_flush_matches_silence(settings, &input, 256, |chain| {
            chain.set_eq(to).expect("安定");
        });
    }
}

/// 隣接サンプル差の最大。
fn max_step(x: &[f32]) -> f32 {
    x.windows(2)
        .fold(0.0, |max, w| max.max((w[1] - w[0]).abs()))
}

/// `input` を 256 frames ずつ処理し、`at` block 目の前に `change` を呼ぶ。
fn run_with_change(
    settings: ChainSettings,
    input: &[f32],
    at: usize,
    change: impl Fn(&mut Chain),
) -> Vec<f32> {
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), settings, 256);
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    let mut out = Vec::new();
    for (block, mono) in input.as_chunks::<256>().0.iter().enumerate() {
        if block == at {
            change(&mut chain);
        }
        chain
            .process(mono, &mut l, &mut r, &front())
            .expect("process");
        out.extend_from_slice(&l);
    }
    out
}

/// EQ を -6dB から +6dB に切り替える。960 frames で新しい設定の出力になり、隣接サンプル差は
/// 切替なしの最大を超えない。
#[test]
fn eq_switch_crossfades_without_clicks() {
    let low = ChainSettings {
        eq: EqSettings::new(-6.0, -6.0).expect("範囲内"),
        ..ChainSettings::default()
    };
    let high = ChainSettings {
        eq: EqSettings::new(6.0, 6.0).expect("範囲内"),
        ..ChainSettings::default()
    };
    for hz in [100.0, 1_000.0, 8_000.0] {
        let input = sine(hz, 0.25);
        let old = run_with_change(low, &input, usize::MAX, |_| {});
        let new = run_with_change(high, &input, usize::MAX, |_| {});
        let switched = run_with_change(low, &input, 20, |chain| {
            chain.set_eq(high.eq).expect("安定");
        });
        let limit = max_step(&old).max(max_step(&new));
        assert!(
            max_step(&switched) <= limit,
            "{hz} Hz: {} > {limit}",
            max_step(&switched)
        );
        assert!(
            switched
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 0.891_252),
            "{hz} Hz"
        );
        let change = 20 * 256;
        assert_eq!(switched[..change], old[..change], "block 境界の前は旧設定");
        let done = change + LOOKAHEAD_FRAMES + 960;
        assert!(
            switched[done..]
                .iter()
                .zip(&new[done..])
                .all(|(&a, &b)| (a - b).abs() < 1e-4),
            "{hz} Hz: 切替後は新しい設定"
        );
    }
}

/// ゲインを最小から最大に切り替える。
#[test]
fn gain_switch_ramps_without_clicks() {
    let quiet = ChainSettings {
        input_gain: GainDb::new(-60.0).expect("範囲内"),
        master_gain: GainDb::new(-60.0).expect("範囲内"),
        ..ChainSettings::default()
    };
    let input = sine(1_000.0, 0.8);
    let loud = run_with_change(ChainSettings::default(), &input, usize::MAX, |_| {});
    for which in [Which::Input, Which::Master] {
        let start = match which {
            Which::Input => ChainSettings {
                master_gain: GainDb::UNITY,
                ..quiet
            },
            Which::Master => ChainSettings {
                input_gain: GainDb::UNITY,
                ..quiet
            },
        };
        let switched = run_with_change(start, &input, 20, |chain| match which {
            Which::Input => chain.set_input_gain(GainDb::UNITY),
            Which::Master => chain.set_master_gain(GainDb::UNITY),
        });
        assert!(
            max_step(&switched) <= max_step(&loud),
            "{which:?}: クリックしない"
        );
        assert!(
            switched
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 0.891_252),
            "{which:?}"
        );
        let done = 20 * 256 + LOOKAHEAD_FRAMES + 960;
        assert!(
            switched[done..]
                .iter()
                .zip(&loud[done..])
                .all(|(&a, &b)| (a - b).abs() < 1e-5),
            "{which:?}: 960 frames で完了"
        );
    }
}

#[derive(Debug, Clone, Copy)]
enum Which {
    Input,
    Master,
}

/// 移行中の変更は、移行が終わってから最後の設定へ移る。
#[test]
fn a_change_during_the_crossfade_is_applied_after_it() {
    let flat = ChainSettings::default();
    let target = EqSettings::new(-6.0, 0.0).expect("範囲内");
    let input = sine(100.0, 0.25);
    let expected = run_with_change(
        ChainSettings { eq: target, ..flat },
        &input,
        usize::MAX,
        |_| {},
    );
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), flat, 256);
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    let mut out = Vec::new();
    for (block, mono) in input.as_chunks::<256>().0.iter().enumerate() {
        let eq = match block {
            10 => Some(EqSettings::new(6.0, 0.0).expect("範囲内")),
            11 => Some(target),
            _ => None,
        };
        if let Some(eq) = eq {
            chain.set_eq(eq).expect("安定");
        }
        chain
            .process(mono, &mut l, &mut r, &front())
            .expect("process");
        out.extend_from_slice(&l);
    }
    assert!(max_step(&out) < 0.01, "跳ばない: {}", max_step(&out));
    let done = 30 * 256;
    assert!(
        out[done..]
            .iter()
            .zip(&expected[done..])
            .all(|(&a, &b)| (a - b).abs() < 1e-4),
        "最後の設定になる"
    );
}

/// reverb は既定で OFF で、tail に含めない。ON なら tail に 2 秒を足し、flush はそこまで出す。
#[test]
fn reverb_adds_its_tail_only_when_enabled() {
    let off = prepared(
        Mock::boxed(0, 100, (1.0, 1.0)),
        ChainSettings::default(),
        256,
    );
    assert_eq!(off.timing().tail_frames, 100, "OFF");

    let settings = ChainSettings {
        reverb: ReverbWet::new(0.05).expect("範囲内"),
        ..ChainSettings::default()
    };
    let mut on = prepared(Mock::boxed(0, 100, (1.0, 1.0)), settings, 256);
    assert_eq!(on.timing().tail_frames, 100 + REVERB_TAIL_FRAMES, "ON");
    let (left, _) = stream(&mut on, &impulse(256, 0.5), 256);
    assert_eq!(
        left.len(),
        256 + LOOKAHEAD_FRAMES + 100 + REVERB_TAIL_FRAMES,
        "L + P + T"
    );
    // 入力のインパルスは limiter の遅延の後にあるので、そこから 2 秒後以降は 0。
    let end = LOOKAHEAD_FRAMES + REVERB_TAIL_FRAMES;
    assert!(left[end..].iter().all(|v| v.to_bits() == 0), "打ち切る");
    assert!(
        left[end - 48_000..end].iter().any(|v| v.to_bits() != 0),
        "それまで残響がある"
    );
}

/// 最大の EQ と reverb でも ceiling を超えない。
#[test]
fn maximum_reverb_and_eq_stay_below_the_ceiling() {
    let settings = ChainSettings {
        eq: EqSettings::new(6.0, 6.0).expect("範囲内"),
        reverb: ReverbWet::new(0.15).expect("範囲内"),
        ..ChainSettings::default()
    };
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), settings, 256);
    let (left, right) = stream(&mut chain, &sine(100.0, 1.0), 256);
    assert!(
        left.iter()
            .chain(&right)
            .all(|v| v.is_finite() && v.abs() <= 0.891_252),
        "finite かつ ceiling 以下"
    );
}

/// EQ の切替（crossfade）の途中、次の切替が待っている状態で flush しても同じ。reverb が ON でも同じ。
#[test]
fn eq_crossfade_and_reverb_are_flushed_to_the_end() {
    let boost = EqSettings::new(6.0, 6.0).expect("範囲内");
    let cut = EqSettings::new(-6.0, -6.0).expect("範囲内");
    let input = sine(100.0, 1.0);
    for wet in [0.0, 0.15] {
        for eq in [EqSettings::default(), boost] {
            let settings = ChainSettings {
                eq,
                reverb: ReverbWet::new(wet).expect("範囲内"),
                ..ChainSettings::default()
            };
            assert_flush_matches_silence(settings, &input, 256, |chain| {
                chain.set_eq(cut).expect("安定");
            });
            assert_flush_matches_silence(settings, &input, 256, |chain| {
                chain.set_eq(cut).expect("安定");
                chain.set_eq(boost).expect("安定");
            });
        }
    }
}

/// flush を始めた後の `set_eq` は、出力の長さを変えない。
#[test]
fn eq_change_during_flush_keeps_the_length() {
    for eq in [
        EqSettings::default(),
        EqSettings::new(6.0, 0.0).expect("範囲内"),
    ] {
        let settings = ChainSettings {
            eq,
            ..ChainSettings::default()
        };
        let mut chain = prepared(Mock::boxed(64, 300, (1.0, 1.0)), settings, 128);
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        chain
            .process(&[0.5; 128], &mut l, &mut r, &front())
            .expect("process");
        let timing = chain.timing();
        let mut frames = 0;
        loop {
            let result = chain.flush(&mut l, &mut r).expect("flush");
            frames += result.valid_frames;
            chain
                .set_eq(EqSettings::new(-6.0, 6.0).expect("範囲内"))
                .expect("安定");
            if result.status == FlushStatus::Complete {
                break;
            }
        }
        assert_eq!(chain.timing(), timing, "{eq:?}");
        assert_eq!(frames, timing.latency_frames + timing.tail_frames, "{eq:?}");
    }
}

/// `process` していない stream は、何度 flush しても何も出さない。`reset` の後も同じ。
#[test]
fn flush_without_input_stays_empty_however_often_it_is_called() {
    let flat = ChainSettings::default();
    let eq = EqSettings::new(6.0, -6.0).expect("範囲内");
    let reverb = ReverbWet::new(0.15).expect("範囲内");
    for settings in [
        flat,
        ChainSettings { eq, ..flat },
        ChainSettings { reverb, ..flat },
        ChainSettings { eq, reverb, ..flat },
    ] {
        let mut chain = prepared(Mock::boxed(64, 300, (1.0, 1.0)), settings, 128);
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        for round in ["prepare の後", "reset の後"] {
            for call in 0..3 {
                let result = chain.flush(&mut l, &mut r).expect("flush");
                assert_eq!(
                    (result.valid_frames, result.status),
                    (0, FlushStatus::Complete),
                    "{settings:?} {round} {call} 回目"
                );
            }
            chain.reset().expect("reset");
            chain
                .process(&[0.5; 128], &mut l, &mut r, &front())
                .expect("process");
            chain.reset().expect("reset");
        }
    }
}

/// 全部の段を有効にしても、固定 fixture の無音は無音のまま出る。信号を流した後の `reset` でも
/// 同じ（`docs/AUDIO_PIPELINE.md` の 10 節の 6、Issue #101）。
///
/// `flush` すると各段の履歴は出力しきって消えるので、信号は `process` だけで入れて `reset` する。
#[test]
fn silent_input_stays_silent_with_every_stage_enabled() {
    let settings = ChainSettings {
        eq: EqSettings::new(6.0, 6.0).expect("範囲内"),
        reverb: ReverbWet::new(0.15).expect("範囲内"),
        ..ChainSettings::default()
    };
    let silent = audio_core::fixtures::silence(1_025);
    let make = || prepared(Mock::boxed(64, 100, (1.0, 1.0)), settings, 256);
    let is_silent =
        |(left, right): (Vec<f32>, Vec<f32>)| left.iter().chain(&right).all(|v| v.abs() <= 1e-7);
    let with_history = || {
        let mut chain = make();
        let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
        for chunk in sine(1_000.0, 0.8).chunks(256) {
            let mut mono = chunk.to_vec();
            mono.resize(256, 0.0);
            chain
                .process(&mono, &mut l, &mut r, &front())
                .expect("process");
        }
        chain
    };

    assert!(
        is_silent(stream(&mut make(), &silent, 256)),
        "最初: 無音は abs <= 1e-7"
    );
    // 対照: reset しなければ、無音の入力にも履歴が出る。下の検査が空でないことを示す。
    assert!(
        !is_silent(stream(&mut with_history(), &silent, 256)),
        "reset の前には履歴が残っている"
    );
    let mut chain = with_history();
    chain.reset().expect("reset");
    assert!(
        is_silent(stream(&mut chain, &silent, 256)),
        "信号の後の reset 後: 無音は abs <= 1e-7"
    );
}

/// 不正な位置は、段の処理に入る前に拒否し、出力にも状態にも触れない（Issue #101）。
#[test]
fn invalid_positions_are_rejected_without_side_effects() {
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), ChainSettings::default(), 128);
    let (mut l, mut r) = (vec![0.5; 128], vec![0.5; 128]);
    let invalid = [
        Params {
            azimuth_deg: f32::NAN,
            ..front()
        },
        Params {
            elevation_deg: f32::NAN,
            ..front()
        },
        Params {
            distance_m: f32::INFINITY,
            ..front()
        },
    ];
    for params in invalid {
        let error = chain
            .process(&[0.25; 128], &mut l, &mut r, &params)
            .expect_err("不正な位置");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "{params:?}");
    }
    assert!(
        l.iter().chain(&r).all(|v| v.to_bits() == 0.5_f32.to_bits()),
        "出力の buffer は変えない"
    );
    chain
        .process(&[0.0; 128], &mut l, &mut r, &front())
        .expect("Faulted にならない");
    assert!(
        l.iter().chain(&r).all(|v| v.to_bits() == 0),
        "拒否した block は limiter の遅延線に残らない"
    );
}
