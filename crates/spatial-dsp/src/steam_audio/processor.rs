//! `AudioProcessor` の契約を Steam Audio の binaural effect の上に実装する。
//!
//! # L と T の写像
//!
//! 4.8.1 の実測（`docs/spikes/hrtf-poc.md`）から次のように決める。
//!
//! - `L = block_frames / 4`（切り捨て）。単位インパルスの応答が `-120 dBFS`（1e-6）を超える
//!   のは入力位置の `L` frames 後で、方向や block 内の位置によらない。HRTF 自体の
//!   耳間時間差（ITD）は純粋遅延ではないので L に含めない。
//! - SDK の `GetTailSize` は、1 block 以上処理した後は `block_frames` に応じた一定値 `F`
//!   を返す（方向と入力の内容によらない）。`F` は「最後の入力 frame の後に出力すべき
//!   frames の総数」なので、契約の `L + T` に当て、`T = F - L` とする。
//! - flush では `GetTail` を使わず、無音を入力した `Apply` を `F` frames 分続ける。
//!   `GetTail` は最後の block の末尾 `L` frames の入力に対する応答を欠くため。

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing};

use super::ffi::Engine;
use crate::coords::{Direction, direction_from_params};
use crate::distance::apply_distance_gain;

/// 対応する最小の `block_frames`。SDK 4.8.1 は 4〜7 frames で NaN を返し、それ未満の短い
/// frame では応答が 1 block に収まらないので、実測で正しく動いた 64 frames を下限にする。
pub const MIN_BLOCK_FRAMES: usize = 64;
/// 対応する最大の `block_frames`。
pub const MAX_BLOCK_FRAMES: usize = 16_384;

/// サンプルレート（Hz）。MVP は 48 kHz 固定。
const SAMPLE_RATE_HZ: u32 = 48_000;
/// HRTF のみの構成の flush 上限（frames）。2 秒。
const MAX_FLUSH_FRAMES: usize = 96_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Created,
    Prepared,
    Running,
    Flushed,
    Faulted,
}

/// 初期化後に確定する値と、事前に確保した buffer。
#[derive(Debug)]
struct Prepared {
    engine: Engine,
    block_frames: usize,
    timing: Timing,
    /// flush で effect に入力する無音。`prepare` で確保する。
    silence: Vec<f32>,
}

/// Steam Audio の binaural effect で mono を stereo にする processor。
///
/// 生成は軽く、SDK object は [`AudioProcessor::prepare`] で作る。SDK のハンドルを持つので
/// `Send` でも `Sync` でもない。`prepare`、`process`、`flush`、`reset`、drop は同じ thread
/// （DSP worker）で行う。
#[derive(Debug)]
pub struct SteamAudioProcessor {
    state: State,
    prepared: Option<Prepared>,
    /// 直近の `process` で使った方向。flush の無音入力にも同じ方向を使う。
    last_direction: Direction,
    /// 直近の `process` で使った距離（m）。flush の出力にも同じ距離ゲインを掛ける。
    last_distance_m: f32,
    /// flush でこれまでに出力した frames。
    flushed_frames: usize,
    /// `prepare` または `reset` の後に、`process` が 1 度でも成功したか。
    /// 偽のとき flush すべき tail はない。
    has_input: bool,
}

impl Default for SteamAudioProcessor {
    fn default() -> Self {
        Self::new()
    }
}

impl SteamAudioProcessor {
    /// `Created` 状態の processor を作る。SDK object はまだ作らない。
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: State::Created,
            prepared: None,
            last_direction: Direction {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            last_distance_m: 1.0,
            flushed_frames: 0,
            has_input: false,
        }
    }

    fn require_prepared(&mut self) -> Result<&mut Prepared, AudioError> {
        self.prepared
            .as_mut()
            .ok_or(AudioError::new(ErrorCode::InvalidState))
    }

    /// 入力を SDK 呼出し前に検査する。
    fn validate_process_input(
        prepared: &Prepared,
        mono: &[f32],
        left: &[f32],
        right: &[f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        let b = prepared.block_frames;
        if mono.len() != b || left.len() != b || right.len() != b {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        params.validate()?;
        if let Some(index) = mono.iter().position(|v| !v.is_finite() || v.abs() > 1.0) {
            let frame = u64::try_from(index).unwrap_or(u64::MAX);
            return Err(AudioError::new(ErrorCode::NonFiniteSample).with_frame(frame));
        }
        Ok(())
    }

    fn process_inner(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        let prepared = self.require_prepared()?;
        Self::validate_process_input(prepared, mono, left, right, params)?;
        let direction = direction_from_params(params);
        prepared
            .engine
            .apply(mono, [direction.x, direction.y, direction.z], left, right)?;
        apply_distance_gain(params.distance_m, left, right);
        self.last_direction = direction;
        self.last_distance_m = params.distance_m;
        Ok(())
    }

    /// 無音を `Apply` に通して、未出力の応答を 1 block 分取り出す。
    fn flush_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<FlushResult, AudioError> {
        let direction = self.last_direction;
        let distance_m = self.last_distance_m;
        let flushed = self.flushed_frames;
        let has_input = self.has_input;
        let prepared = self.require_prepared()?;
        // process が 1 度も成功していなければ tail はない。
        let total = if has_input {
            prepared.timing.latency_frames + prepared.timing.tail_frames
        } else {
            0
        };
        let valid_frames = prepared.block_frames.min(total.saturating_sub(flushed));
        if valid_frames > 0 {
            let Prepared {
                engine, silence, ..
            } = prepared;
            engine.apply(
                silence,
                [direction.x, direction.y, direction.z],
                left,
                right,
            )?;
            apply_distance_gain(distance_m, left, right);
        }
        self.flushed_frames += valid_frames;
        let status = if self.flushed_frames >= total {
            FlushStatus::Complete
        } else {
            FlushStatus::Remaining
        };
        Ok(FlushResult {
            valid_frames,
            status,
        })
    }
}

impl AudioProcessor for SteamAudioProcessor {
    fn timing(&self) -> Timing {
        self.prepared.as_ref().map_or(
            Timing {
                latency_frames: 0,
                tail_frames: 0,
            },
            |p| p.timing,
        )
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        if self.state != State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if sample_rate != SAMPLE_RATE_HZ {
            return Err(AudioError::new(ErrorCode::UnsupportedFormat));
        }
        if !(MIN_BLOCK_FRAMES..=MAX_BLOCK_FRAMES).contains(&block_frames) {
            return Err(AudioError::new(ErrorCode::InvalidParameter));
        }

        let mut engine = Engine::new(sample_rate, block_frames)?;
        let silence = vec![0.0_f32; block_frames];

        // 無音を 1 block 処理して、SDK が示す tail 長 F を読む。F は 1 block 以上処理した後は
        // 方向と入力によらず一定。読み終えたら履歴を消す。
        let mut left = vec![0.0_f32; block_frames];
        let mut right = vec![0.0_f32; block_frames];
        engine.apply(&silence, [0.0, 0.0, -1.0], &mut left, &mut right)?;
        let tail_size = engine.tail_size();
        engine.reset();

        let latency_frames = block_frames / 4;
        if tail_size < latency_frames || tail_size > MAX_FLUSH_FRAMES {
            return Err(AudioError::new(ErrorCode::BackendFailure));
        }
        self.prepared = Some(Prepared {
            engine,
            block_frames,
            timing: Timing {
                latency_frames,
                tail_frames: tail_size - latency_frames,
            },
            silence,
        });
        self.state = State::Prepared;
        self.flushed_frames = 0;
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
        match self.process_inner(mono, left, right, params) {
            Ok(()) => {
                self.state = State::Running;
                self.has_input = true;
                Ok(())
            }
            Err(e) => {
                // 不正な Params は live が捨てて直前値を使うので Faulted にしない。
                // それ以外の失敗は、その block を出力できないので Faulted にする。
                if e.code != ErrorCode::InvalidParameter {
                    self.state = State::Faulted;
                }
                Err(e)
            }
        }
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        match self.state {
            State::Prepared | State::Running | State::Flushed => {}
            State::Created | State::Faulted => {
                return Err(AudioError::new(ErrorCode::InvalidState));
            }
        }
        let b = self.require_prepared()?.block_frames;
        if left.len() != b || right.len() != b {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        self.state = State::Flushed;
        match self.flush_block(left, right) {
            Ok(result) => Ok(result),
            Err(e) => {
                self.state = State::Faulted;
                Err(e)
            }
        }
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        let prepared = self.require_prepared()?;
        prepared.engine.reset();
        self.state = State::Prepared;
        self.flushed_frames = 0;
        self.has_input = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use audio_core::{AudioProcessor, ErrorCode, Params};

    use super::super::ffi::probe::{self, Stage};
    use super::{MAX_BLOCK_FRAMES, MIN_BLOCK_FRAMES, SteamAudioProcessor};

    const B: usize = 1024;

    fn front() -> Params {
        Params {
            azimuth_deg: 0.0,
            elevation_deg: 0.0,
            distance_m: 1.0,
        }
    }

    /// `T` が `Send` なら曖昧になって型検査に失敗する、という既知の手法。
    /// SDK のハンドルを持つ processor が `Send` でないことを確かめる。
    #[test]
    fn processor_is_not_send_or_sync() {
        trait AmbiguousIfSend<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSend<()> for T {}
        impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}
        trait AmbiguousIfSync<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSync<()> for T {}
        impl<T: ?Sized + Sync> AmbiguousIfSync<u8> for T {}
        <SteamAudioProcessor as AmbiguousIfSend<_>>::check();
        <SteamAudioProcessor as AmbiguousIfSync<_>>::check();
    }

    #[test]
    fn failed_prepare_stays_created_and_can_be_retried_without_leak() {
        for stage in [
            Stage::Context,
            Stage::Hrtf,
            Stage::Effect,
            Stage::InputBuffer,
            Stage::OutputBuffer,
        ] {
            let before = probe::live_objects();
            let mut p = SteamAudioProcessor::new();
            probe::fail_at(Some(stage));
            let err = p.prepare(48_000, B).expect_err("注入した段階で失敗する");
            probe::fail_at(None);
            assert_eq!(err.code, ErrorCode::BackendFailure, "{stage:?}");
            assert_eq!(
                probe::live_objects(),
                before,
                "{stage:?}: 失敗後に object が残らない"
            );
            // Created のまま。process はまだ使えず、再度 prepare できる。
            let (mut l, mut r) = (vec![0.0; B], vec![0.0; B]);
            assert_eq!(
                p.process(&vec![0.0; B], &mut l, &mut r, &front())
                    .expect_err("prepare 前")
                    .code,
                ErrorCode::InvalidState,
                "{stage:?}"
            );
            p.prepare(48_000, B).expect("再試行は成功する");
            drop(p);
            assert_eq!(
                probe::live_objects(),
                before,
                "{stage:?}: drop 後も残らない"
            );
        }
    }

    #[test]
    fn prepare_rejects_bad_arguments_before_creating_sdk_objects() {
        let before = probe::live_objects();
        let cases = [
            (44_100, B, ErrorCode::UnsupportedFormat),
            (48_000, 0, ErrorCode::InvalidParameter),
            (48_000, MIN_BLOCK_FRAMES - 1, ErrorCode::InvalidParameter),
            (48_000, MAX_BLOCK_FRAMES + 1, ErrorCode::InvalidParameter),
        ];
        for (rate, frames, code) in cases {
            let mut p = SteamAudioProcessor::new();
            let err = p.prepare(rate, frames).expect_err("規約外");
            assert_eq!(err.code, code, "rate {rate} frames {frames}");
            assert_eq!(probe::live_objects(), before, "SDK object を作らない");
        }
    }

    #[test]
    fn drop_in_every_state_releases_everything() {
        let before = probe::live_objects();
        let x = vec![0.1_f32; B];
        let (mut l, mut r) = (vec![0.0; B], vec![0.0; B]);

        drop(SteamAudioProcessor::new());

        let mut p = SteamAudioProcessor::new();
        p.prepare(48_000, B).expect("prepare");
        drop(p);

        let mut p = SteamAudioProcessor::new();
        p.prepare(48_000, B).expect("prepare");
        p.process(&x, &mut l, &mut r, &front()).expect("process");
        drop(p);

        let mut p = SteamAudioProcessor::new();
        p.prepare(48_000, B).expect("prepare");
        p.process(&x, &mut l, &mut r, &front()).expect("process");
        p.flush(&mut l, &mut r).expect("flush");
        drop(p);

        let mut p = SteamAudioProcessor::new();
        p.prepare(48_000, B).expect("prepare");
        let bad = vec![f32::NAN; B];
        p.process(&bad, &mut l, &mut r, &front())
            .expect_err("NaN は拒否する");
        drop(p);

        assert_eq!(
            probe::live_objects(),
            before,
            "どの状態で drop しても残らない"
        );
    }
}
