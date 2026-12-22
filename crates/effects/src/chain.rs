//! 共通 DSP chain（e04-asmr-dsp の dsp-chain、Issue #74）。
//!
//! 順序は input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain →
//! stereo-linked limiter → sample-peak guard で、呼び出し側は並べ替えられない。
//! 距離 gain は chain に持たない。HRTF の processor が位置（[`Params`]）から掛ける（E-02、#9）。
//! mono EQ と reverb は後の Issue（#75、#79）で同じ順序の位置に足す。
//!
//! `process`、`flush`、設定の変更は確保、ロック、IO をしない。確保は `prepare` で済ませる
//! （HRTF の processor も同じ契約である）。

use std::fmt;

use audio_core::{
    AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing,
    limit_sample_peak,
};

use crate::gain::GainDb;
use crate::limiter::{LOOKAHEAD_FRAMES, Limiter};

/// 内部のサンプルレート（Hz）。
const SAMPLE_RATE_HZ: u32 = 48_000;

/// chain の設定。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainSettings {
    /// 入力の直後に掛けるゲイン。
    pub input_gain: GainDb,
    /// limiter の直前に掛けるゲイン。
    pub master_gain: GainDb,
}

impl Default for ChainSettings {
    /// input、master とも 0 dB。
    fn default() -> Self {
        Self {
            input_gain: GainDb::UNITY,
            master_gain: GainDb::UNITY,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Created,
    Prepared,
    Running,
    Flushed,
    Faulted,
}

/// HRTF の processor を中に持つ、順序を固定した chain。
pub struct Chain {
    hrtf: Box<dyn AudioProcessor>,
    settings: ChainSettings,
    state: State,
    block_frames: usize,
    /// HRTF に渡す mono。`prepare` で確保する。
    mono: Vec<f32>,
    limiter: Limiter,
    /// `reset` の後に `process` が成功したか。状態は flush で `Flushed` に変わるので別に持つ。
    has_input: bool,
    /// flush で出力した frames。
    flushed_frames: usize,
    /// HRTF の flush が終わったか。
    hrtf_drained: bool,
}

impl fmt::Debug for Chain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chain")
            .field("settings", &self.settings)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Chain {
    /// `hrtf` は `prepare` 前のものを渡す。chain の `prepare` が中で `prepare` する。
    #[must_use]
    pub fn new(hrtf: Box<dyn AudioProcessor>, settings: ChainSettings) -> Self {
        Self {
            hrtf,
            settings,
            state: State::Created,
            block_frames: 0,
            mono: Vec::new(),
            limiter: Limiter::new(),
            has_input: false,
            flushed_frames: 0,
            hrtf_drained: false,
        }
    }

    /// HRTF より後の段。master gain、limiter、guard の順。
    fn post(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), AudioError> {
        let gain = self.settings.master_gain.linear();
        for sample in left.iter_mut().chain(right.iter_mut()) {
            *sample *= gain;
        }
        // limiter の状態に非有限値を入れないよう、先に検査する。
        if let Some(index) = left
            .iter()
            .zip(right.iter())
            .position(|(l, r)| !l.is_finite() || !r.is_finite())
        {
            left.fill(0.0);
            right.fill(0.0);
            let frame = u64::try_from(index).unwrap_or(u64::MAX);
            return Err(AudioError::new(ErrorCode::NonFiniteSample).with_frame(frame));
        }
        self.limiter.process(left, right);
        // 置き換えた数は使わない。
        let _ = limit_sample_peak(left) + limit_sample_peak(right);
        Ok(())
    }

    fn process_inner(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        let gain = self.settings.input_gain.linear();
        for (out, &x) in self.mono.iter_mut().zip(mono) {
            *out = x * gain;
        }
        self.hrtf.process(&self.mono, left, right, params)?;
        self.post(left, right)
    }

    fn flush_inner(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), AudioError> {
        let mut valid = 0;
        if !self.hrtf_drained {
            let result = self.hrtf.flush(left, right)?;
            valid = result.valid_frames.min(left.len());
            self.hrtf_drained = result.status == FlushStatus::Complete;
        }
        left[valid..].fill(0.0);
        right[valid..].fill(0.0);
        Ok(())
    }

    /// 状態と長さと入力を検査する。chain の状態は変えない。
    fn check_process(
        &self,
        mono: &[f32],
        left: &[f32],
        right: &[f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        if !matches!(self.state, State::Prepared | State::Running) {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if [mono.len(), left.len(), right.len()] != [self.block_frames; 3] {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        params.validate()?;
        if let Some(index) = mono.iter().position(|v| !v.is_finite() || v.abs() > 1.0) {
            let frame = u64::try_from(index).unwrap_or(u64::MAX);
            return Err(AudioError::new(ErrorCode::NonFiniteSample).with_frame(frame));
        }
        Ok(())
    }
}

impl AudioProcessor for Chain {
    /// 遅延は HRTF の L と limiter の先読みの和。`prepare` 前は 0。
    fn timing(&self) -> Timing {
        if self.state == State::Created {
            return Timing {
                latency_frames: 0,
                tail_frames: 0,
            };
        }
        let hrtf = self.hrtf.timing();
        Timing {
            latency_frames: hrtf.latency_frames + LOOKAHEAD_FRAMES,
            tail_frames: hrtf.tail_frames,
        }
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        if self.state != State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if sample_rate != SAMPLE_RATE_HZ {
            return Err(AudioError::new(ErrorCode::UnsupportedFormat));
        }
        if block_frames == 0 {
            return Err(AudioError::new(ErrorCode::InvalidParameter));
        }
        self.hrtf.prepare(sample_rate, block_frames)?;
        self.block_frames = block_frames;
        self.mono = vec![0.0; block_frames];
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
        // 呼び出しの誤りは `Faulted` にしない。
        self.check_process(mono, left, right, params)?;
        match self.process_inner(mono, left, right, params) {
            Ok(()) => {
                self.state = State::Running;
                self.has_input = true;
                Ok(())
            }
            Err(error) => {
                left.fill(0.0);
                right.fill(0.0);
                self.state = State::Faulted;
                Err(error)
            }
        }
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        if matches!(self.state, State::Created | State::Faulted) {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if [left.len(), right.len()] != [self.block_frames; 2] {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        // `process` していなければ tail はない。
        let total = if self.has_input {
            let timing = self.timing();
            timing.latency_frames + timing.tail_frames
        } else {
            0
        };
        let valid_frames = self
            .block_frames
            .min(total.saturating_sub(self.flushed_frames));
        if valid_frames > 0 {
            self.state = State::Flushed;
            let result = self
                .flush_inner(left, right)
                .and_then(|()| self.post(&mut left[..valid_frames], &mut right[..valid_frames]));
            if let Err(error) = result {
                left.fill(0.0);
                right.fill(0.0);
                self.state = State::Faulted;
                return Err(error);
            }
        }
        self.flushed_frames += valid_frames;
        let status = if self.flushed_frames >= total {
            self.state = State::Flushed;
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
        self.hrtf.reset()?;
        self.limiter.reset();
        self.has_input = false;
        self.flushed_frames = 0;
        self.hrtf_drained = false;
        self.state = State::Prepared;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
