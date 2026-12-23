//! 共通 DSP chain（e04-asmr-dsp の dsp-chain、Issue #74）。
//!
//! 順序は input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain →
//! stereo-linked limiter → sample-peak guard で、呼び出し側は並べ替えられない。
//! 距離 gain は chain に持たない。HRTF の processor が位置（[`Params`]）から掛ける（E-02、#9）。
//! EQ のブーストで mono が 1 を超えると HRTF の入力の契約（`[-1, 1]`）を外れるので、
//! HRTF に渡す前に 1/8 にして、後で 8 倍に戻す。HRTF は線形なので結果は変わらない。
//!
//! `process`、`flush`、設定の変更は確保、ロック、IO をしない。確保は `prepare` で済ませる
//! （HRTF の processor も同じ契約である）。

use std::fmt;

use audio_core::{
    AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing,
    limit_sample_peak,
};

use crate::eq::{EQ_TAIL_FRAMES, EqSettings, EqStage};
use crate::gain::{GainDb, Ramp};
use crate::limiter::{LOOKAHEAD_FRAMES, Limiter};
use crate::reverb::{REVERB_TAIL_FRAMES, Reverb, ReverbWet};

/// 内部のサンプルレート（Hz）。
const SAMPLE_RATE_HZ: u32 = 48_000;
/// HRTF の前後で空ける余裕。2 の冪なので丸め誤差は増えない。
const HRTF_HEADROOM: f32 = 8.0;

/// chain の設定。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainSettings {
    /// 入力の直後に掛けるゲイン。
    pub input_gain: GainDb,
    /// mono の shelf EQ。
    pub eq: EqSettings,
    /// stereo reverb の wet。0 は OFF。chain を作った後は変えない。
    pub reverb: ReverbWet,
    /// limiter の直前に掛けるゲイン。
    pub master_gain: GainDb,
}

impl Default for ChainSettings {
    /// input、master とも 0 dB で、EQ は平坦、reverb は OFF。
    fn default() -> Self {
        Self {
            input_gain: GainDb::UNITY,
            eq: EqSettings::default(),
            reverb: ReverbWet::OFF,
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
    /// `prepare` で作る。
    eq: Option<EqStage>,
    input_gain: Ramp,
    master_gain: Ramp,
    /// reverb が ON なら `prepare` で作る。
    reverb: Option<Reverb>,
    limiter: Limiter,
    /// `reset` の後に `process` が成功したか。状態は flush で `Flushed` に変わるので別に持つ。
    has_input: bool,
    /// EQ の tail。平坦でない EQ を使ったら [`EQ_TAIL_FRAMES`] にし、`reset` まで下げない。
    eq_tail_frames: usize,
    /// flush で HRTF に通した EQ の tail の frames。
    eq_drained_frames: usize,
    /// 直近の `process` の位置。EQ の tail を HRTF に通すときに使う。
    last_params: Params,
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
            eq: None,
            input_gain: Ramp::steady(settings.input_gain.linear()),
            master_gain: Ramp::steady(settings.master_gain.linear()),
            reverb: None,
            limiter: Limiter::new(),
            has_input: false,
            eq_tail_frames: 0,
            eq_drained_frames: 0,
            // `process` の前には使わない。
            last_params: Params {
                azimuth_deg: 0.0,
                elevation_deg: 0.0,
                distance_m: 1.0,
            },
            flushed_frames: 0,
            hrtf_drained: false,
        }
    }

    /// EQ を替える。旧/新フィルタを 20ms で混ぜ替える。移行中の変更は、移行が終わってから
    /// 最後のものへ移る。
    ///
    /// 設定の変更（`set_*`）は `process` の呼び出しの間（block 境界）で呼ぶ。確保しない。
    ///
    /// # Errors
    /// 係数が非有限か不安定になる場合は `InvalidParameter`。そのとき旧設定を保つ。
    pub fn set_eq(&mut self, eq: EqSettings) -> Result<(), AudioError> {
        if let Some(stage) = self.eq.as_mut() {
            stage.set(eq)?;
        }
        self.settings.eq = eq;
        // flush を始めた後は、出力の長さを変えない。
        if self.state != State::Flushed {
            self.eq_tail_frames = self.eq_tail_frames.max(eq_tail_frames(eq));
        }
        Ok(())
    }

    /// input gain を 20ms の ramp で替える。`prepare` 前は直ちに替える。
    pub fn set_input_gain(&mut self, gain: GainDb) {
        self.settings.input_gain = gain;
        if self.state == State::Created {
            self.input_gain = Ramp::steady(gain.linear());
        } else {
            self.input_gain.set_target(gain.linear());
        }
    }

    /// master gain を 20ms の ramp で替える。`prepare` 前は直ちに替える。
    pub fn set_master_gain(&mut self, gain: GainDb) {
        self.settings.master_gain = gain;
        if self.state == State::Created {
            self.master_gain = Ramp::steady(gain.linear());
        } else {
            self.master_gain.set_target(gain.linear());
        }
    }

    /// HRTF より後の段。reverb、master gain、limiter、guard の順。
    fn post(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), AudioError> {
        if let Some(reverb) = self.reverb.as_mut() {
            reverb.process(left, right);
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = self.master_gain.step() * HRTF_HEADROOM;
            *l *= gain;
            *r *= gain;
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
        let Some(eq) = self.eq.as_mut() else {
            return Err(AudioError::new(ErrorCode::InvalidState));
        };
        for (out, &x) in self.mono.iter_mut().zip(mono) {
            *out = eq.step(x * self.input_gain.step()) / HRTF_HEADROOM;
        }
        self.hrtf.process(&self.mono, left, right, params)?;
        self.last_params = *params;
        self.post(left, right)
    }

    /// EQ に 0 を入れた応答を、HRTF に 1 block 通す。
    fn drain_eq(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), AudioError> {
        let Some(eq) = self.eq.as_mut() else {
            return Err(AudioError::new(ErrorCode::InvalidState));
        };
        let rest = self.eq_tail_frames - self.eq_drained_frames;
        for (index, out) in self.mono.iter_mut().enumerate() {
            // tail より後は 0 にする。出力が block の長さに依存しない。
            *out = if index < rest {
                eq.step(0.0) / HRTF_HEADROOM
            } else {
                0.0
            };
        }
        self.eq_drained_frames += rest.min(self.block_frames);
        self.hrtf
            .process(&self.mono, left, right, &self.last_params)
    }

    fn flush_inner(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), AudioError> {
        if self.eq_drained_frames < self.eq_tail_frames {
            return self.drain_eq(left, right);
        }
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

    /// 状態と長さと位置を検査する。呼び出しの誤りなので、chain の状態は変えない。
    /// 音声入力の値は [`check_input`] で検査する。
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
        params.validate()
    }
}

/// 入力は finite かつ `[-1, 1]`。違反は、最初の frame の位置を付けて返す。
fn check_input(mono: &[f32]) -> Result<(), AudioError> {
    match mono.iter().position(|v| !v.is_finite() || v.abs() > 1.0) {
        Some(index) => {
            let frame = u64::try_from(index).unwrap_or(u64::MAX);
            Err(AudioError::new(ErrorCode::NonFiniteSample).with_frame(frame))
        }
        None => Ok(()),
    }
}

impl AudioProcessor for Chain {
    /// 遅延は HRTF の L と limiter の先読みの和。tail は HRTF の T に、EQ が平坦でなければ
    /// [`EQ_TAIL_FRAMES`] を、reverb が ON なら [`REVERB_TAIL_FRAMES`] を足す。`prepare` 前は 0。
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
            tail_frames: hrtf.tail_frames
                + self.eq_tail_frames
                + self.reverb.as_ref().map_or(0, |_| REVERB_TAIL_FRAMES),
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
        let eq = EqStage::new(self.settings.eq)?;
        self.hrtf.prepare(sample_rate, block_frames)?;
        self.eq = Some(eq);
        self.eq_tail_frames = eq_tail_frames(self.settings.eq);
        let reverb = self.settings.reverb;
        self.reverb = (reverb != ReverbWet::OFF).then(|| Reverb::new(reverb));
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
        // 不正な音声入力は、段の失敗と同じく当該 block を無音にして `Faulted` にする
        // （`docs/AUDIO_PIPELINE.md` の 8、9 節）。段には入力を渡さない。
        match check_input(mono).and_then(|()| self.process_inner(mono, left, right, params)) {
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
        if let Some(eq) = self.eq.as_mut() {
            eq.reset();
        }
        self.input_gain = Ramp::steady(self.settings.input_gain.linear());
        self.master_gain = Ramp::steady(self.settings.master_gain.linear());
        if let Some(reverb) = self.reverb.as_mut() {
            reverb.reset();
        }
        self.limiter.reset();
        self.eq_tail_frames = eq_tail_frames(self.settings.eq);
        self.eq_drained_frames = 0;
        self.has_input = false;
        self.flushed_frames = 0;
        self.hrtf_drained = false;
        self.state = State::Prepared;
        Ok(())
    }
}

/// 平坦な EQ は入力をそのまま返すので、tail はない。
fn eq_tail_frames(eq: EqSettings) -> usize {
    if eq == EqSettings::default() {
        0
    } else {
        EQ_TAIL_FRAMES
    }
}

#[cfg(test)]
mod tests;
