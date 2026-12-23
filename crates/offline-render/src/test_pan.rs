//! HRTF の代わりにはならない、開発と CI のための代替 processor。
//!
//! SDK がない環境で、入出力、長さ、終了コードを確かめるために使う。左右の音量差と、遠い側の
//! 耳の 32 frames の遅れと、距離ゲインだけを作る。仰角は左右の寄りにだけ影響し、前後は区別しない。
//! 定位の品質の評価に使ってはならない。

use std::f32::consts::FRAC_PI_4;

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing};
use spatial_dsp::distance::distance_gain;

/// 遠い側の耳の遅れと、tail の長さ（frames）。
const DELAY: usize = 32;

/// `DELAY` frames の遅延線。確保しない。
#[derive(Debug, Clone, Copy)]
struct DelayLine {
    samples: [f32; DELAY],
    next: usize,
}

impl DelayLine {
    const fn new() -> Self {
        Self {
            samples: [0.0; DELAY],
            next: 0,
        }
    }

    /// `x` を積んで、`DELAY` frames 前の値を返す。
    fn push(&mut self, x: f32) -> f32 {
        let out = std::mem::replace(&mut self.samples[self.next], x);
        self.next = (self.next + 1) % DELAY;
        out
    }
}

/// 左右の音量と、どちらの耳を遅らせるか。
#[derive(Debug, Clone, Copy)]
struct Pan {
    left: f32,
    right: f32,
    /// 右向き成分。正なら左耳、負なら右耳が遠い側。
    side: f32,
}

impl Pan {
    fn from_params(params: &Params) -> Self {
        let x = params.normalized_azimuth_deg().to_radians().sin()
            * params.elevation_deg.to_radians().cos();
        let (right, left) = ((x + 1.0) * FRAC_PI_4).sin_cos();
        // 正面と背面の丸め誤差で片耳が遅れないようにする。
        let side = if x.abs() < 1e-6 { 0.0 } else { x };
        let gain = distance_gain(params.distance_m);
        Self {
            left: left * gain,
            right: right * gain,
            side,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Created,
    Prepared,
    Running,
    Flushed,
}

#[derive(Debug)]
pub(crate) struct TestPanProcessor {
    state: State,
    block_frames: usize,
    delay: DelayLine,
    pan: Pan,
    /// flush で残っている tail。
    remaining: usize,
}

impl TestPanProcessor {
    pub(crate) const fn new() -> Self {
        Self {
            state: State::Created,
            block_frames: 0,
            delay: DelayLine::new(),
            pan: Pan {
                left: 0.0,
                right: 0.0,
                side: 0.0,
            },
            remaining: 0,
        }
    }

    fn step(&mut self, x: f32) -> (f32, f32) {
        let late = self.delay.push(x);
        let Pan { left, right, side } = self.pan;
        let near_left = if side > 0.0 { late } else { x };
        let near_right = if side < 0.0 { late } else { x };
        (left * near_left, right * near_right)
    }
}

impl AudioProcessor for TestPanProcessor {
    fn timing(&self) -> Timing {
        Timing {
            latency_frames: 0,
            tail_frames: if self.state == State::Created {
                0
            } else {
                DELAY
            },
        }
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        if self.state != State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if sample_rate != audio_io::SAMPLE_RATE_HZ {
            return Err(AudioError::new(ErrorCode::UnsupportedFormat));
        }
        if block_frames == 0 {
            return Err(AudioError::new(ErrorCode::InvalidParameter));
        }
        self.block_frames = block_frames;
        self.state = State::Prepared;
        Ok(())
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        if !matches!(self.state, State::Prepared | State::Running) {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if [mono.len(), left.len(), right.len()] != [self.block_frames; 3] {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        params.validate()?;
        if mono.iter().any(|v| !v.is_finite() || v.abs() > 1.0) {
            return Err(AudioError::new(ErrorCode::NonFiniteSample));
        }
        self.pan = Pan::from_params(params);
        for ((&x, l), r) in mono.iter().zip(left).zip(right) {
            (*l, *r) = self.step(x);
        }
        self.remaining = DELAY;
        self.state = State::Running;
        Ok(())
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        if self.state == State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if [left.len(), right.len()] != [self.block_frames; 2] {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        self.state = State::Flushed;
        let valid_frames = self.remaining.min(self.block_frames);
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
        if self.state == State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        self.delay = DelayLine::new();
        self.remaining = 0;
        self.state = State::Prepared;
        Ok(())
    }
}
