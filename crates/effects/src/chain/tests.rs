use std::collections::VecDeque;

use audio_core::{
    AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, SAMPLE_PEAK_CEILING,
    Timing,
};

use super::{Chain, ChainSettings};
use crate::gain::GainDb;
use crate::limiter::LOOKAHEAD_FRAMES;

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

/// input gain は HRTF の前、master gain は後、guard は最後。
#[test]
fn stages_run_in_the_fixed_order() {
    let settings = ChainSettings {
        input_gain: GainDb::new(-6.0).expect("範囲内"),
        master_gain: GainDb::new(-6.0).expect("範囲内"),
    };
    let g = settings.input_gain.linear();
    // HRTF が 8 倍にしても、master を掛けてから guard する。
    let mut chain = prepared(Mock::boxed(0, 0, (8.0, 0.5)), settings, 256);
    let (left, right) = stream(&mut chain, &impulse(256, 0.8), 256);
    assert!(
        close(left[LOOKAHEAD_FRAMES], SAMPLE_PEAK_CEILING),
        "8 倍は guard で収める: {}",
        left[LOOKAHEAD_FRAMES]
    );
    assert!(
        close(right[LOOKAHEAD_FRAMES], 0.8 * g * 0.5 * g),
        "input gain → HRTF → master gain: {}",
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
    };
    let run = |block| {
        let mut chain = prepared(Mock::boxed(64, 100, (0.9, 0.3)), settings, block);
        stream(&mut chain, &input, block)
    };
    let (offline_l, offline_r) = run(1024);
    let (live_l, live_r) = run(256);
    let len = input.len() + 64 + LOOKAHEAD_FRAMES + 100;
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
    let mut chain = prepared(
        Mock::boxed(0, 0, (f32::NAN, 1.0)),
        ChainSettings::default(),
        128,
    );
    let (mut l, mut r) = (vec![1.0; 128], vec![1.0; 128]);
    let error = chain
        .process(&[0.5; 128], &mut l, &mut r, &front())
        .expect_err("NaN");
    assert_eq!(error.code, ErrorCode::NonFiniteSample, "{error}");
    assert!(l.iter().chain(&r).all(|v| v.to_bits() == 0), "ミュートする");
    let state = chain.process(&[0.0; 128], &mut l, &mut r, &front());
    assert_eq!(
        state.expect_err("Faulted").code,
        ErrorCode::InvalidState,
        "reset するまで受け付けない"
    );
    chain.reset().expect("reset で戻る");
}

#[test]
fn caller_mistakes_do_not_fault_the_chain() {
    let mut chain = prepared(Mock::boxed(0, 0, (1.0, 1.0)), ChainSettings::default(), 128);
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    let mut bad = [0.0; 128];
    bad[3] = 1.5;
    let error = chain
        .process(&bad, &mut l, &mut r, &front())
        .expect_err("範囲外の入力");
    assert_eq!(
        (error.code, error.frame),
        (ErrorCode::NonFiniteSample, Some(3)),
        "位置を返す"
    );
    let error = chain
        .process(&[0.0; 64], &mut l, &mut r, &front())
        .expect_err("長さ違い");
    assert_eq!(error.code, ErrorCode::BufferLength, "{error}");
    chain
        .process(&[0.0; 128], &mut l, &mut r, &front())
        .expect("続けられる");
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
