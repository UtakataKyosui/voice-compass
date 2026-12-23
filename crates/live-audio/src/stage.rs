//! DSP worker の入口: 入力側の ring から、固定長の DSP block を出力クロックに合わせて作る。
//!
//! callback のサイズは ring が吸収し、非同期リサンプラーが block 長の出力に必要な分だけを読む。
//! 余りは ring に残り、次の block に使う。`next_block` は確保もロックもしない。

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Adjustable, Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::SAMPLE_RATE_HZ;
use crate::drift::{DriftController, MAX_CORRECTION_PPM, slew_toward};
use crate::error::LiveError;
use crate::ring::{FrameConsumer, PREFILL_FRAMES};

/// DSP block の長さ。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlockSize {
    /// 128 frames（比較用）。
    Frames128,
    /// 256 frames（既定）。
    #[default]
    Frames256,
    /// 512 frames（比較用）。
    Frames512,
}

impl BlockSize {
    /// frames 数。
    #[must_use]
    pub fn frames(self) -> usize {
        match self {
            Self::Frames128 => 128,
            Self::Frames256 => 256,
            Self::Frames512 => 512,
        }
    }
}

/// sinc 補間の長さ。遅延は半分の 32 frames（約 0.67ms）。
const SINC_LEN: usize = 64;

/// resampler が受け付ける比率の幅。[`MAX_CORRECTION_PPM`] を両方向に含めるための余裕を持たせる。
const MAX_RELATIVE_RATIO: f64 = 1.0 + 2.0 * MAX_CORRECTION_PPM * 1e-6;

/// 入力側の ring を読み、DSP block を作る。
pub struct InputStage {
    ring: FrameConsumer<f32>,
    resampler: Async<f32>,
    controller: DriftController,
    /// 直前の block まで resampler に適用した補正量（ppm）。controller の値を block ごとに追う。
    applied_ppm: f64,
    block: BlockSize,
    input: Vec<f32>,
    output: Vec<f32>,
    /// 直前の呼び出しで入力が足りなかった。次の block が、まとまって届いた入力の最初の block になる。
    starved: Starved,
    frames_since_update: usize,
    consumed_frames: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Starved {
    Yes,
    No,
}

impl std::fmt::Debug for InputStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputStage")
            .field("block", &self.block)
            .field("correction_ppm", &self.correction_ppm())
            .finish_non_exhaustive()
    }
}

impl InputStage {
    /// 確保はここで済ませる。
    ///
    /// # Errors
    ///
    /// resampler を作れないとき。
    pub fn new(ring: FrameConsumer<f32>, block: BlockSize) -> Result<Self, LiveError> {
        let parameters =
            SincInterpolationParameters::new(SINC_LEN, WindowFunction::BlackmanHarris2)
                .interpolation(SincInterpolationType::Linear)
                .oversampling_factor(256);
        let resampler = Async::<f32>::new_sinc(
            1.0,
            MAX_RELATIVE_RATIO,
            &parameters,
            block.frames(),
            1,
            FixedAsync::Output,
        )
        .map_err(|_| LiveError::Resampler)?;
        let target = u32::try_from(PREFILL_FRAMES).map_err(|_| LiveError::Resampler)?;
        Ok(Self {
            ring,
            input: vec![0.0; resampler.input_frames_max()],
            output: vec![0.0; block.frames()],
            resampler,
            controller: DriftController::new(target),
            applied_ppm: 0.0,
            block,
            starved: Starved::Yes,
            frames_since_update: 0,
            consumed_frames: 0,
        })
    }

    /// 直前の block までに resampler へ適用した補正量（ppm）。
    #[must_use]
    pub fn correction_ppm(&self) -> f64 {
        self.applied_ppm
    }

    /// 入力側の ring から読んだ frames の累計。
    #[must_use]
    pub fn consumed_frames(&self) -> u64 {
        self.consumed_frames
    }

    /// 次の DSP block を作る。入力が足りなければ何も読まずに `None`。
    ///
    /// `output_depth` は、この block を足す前の出力側 ring の queue 深さ（frames）。
    /// worker は `None` が返るまで続けて呼ぶ。補正量の目標は、まとまって届いた入力の最初の block
    /// （出力側が最も浅い時点）だけで更新するので、callback と block の長さに左右されない。
    /// resampler の比率は 1 block の中で変わり切るので、目標へは block ごとに
    /// [`MAX_SLEW_PPM_PER_SECOND`](crate::drift::MAX_SLEW_PPM_PER_SECOND) 以内で近づける。
    ///
    /// # Errors
    ///
    /// resampler が失敗したとき。
    pub fn next_block(&mut self, output_depth: usize) -> Result<Option<&[f32]>, LiveError> {
        let needed = self.resampler.input_frames_next();
        if self.ring.depth() < needed {
            self.starved = Starved::Yes;
            return Ok(None);
        }
        if self.starved == Starved::Yes && self.frames_since_update > 0 {
            let frames = u32::try_from(self.frames_since_update).unwrap_or(u32::MAX);
            let elapsed = f64::from(frames) / f64::from(SAMPLE_RATE_HZ);
            self.controller.update(output_depth, elapsed);
            self.frames_since_update = 0;
        }
        self.starved = Starved::No;
        let frames = self.block.frames();
        let block_frames = u32::try_from(frames).map_err(|_| LiveError::Resampler)?;
        // 入力が足りず block を作らなかったときは適用済みにしないので、次も同じ値から 1 段だけ進む。
        let ppm = slew_toward(
            self.applied_ppm,
            self.controller.correction_ppm(),
            f64::from(block_frames) / f64::from(SAMPLE_RATE_HZ),
        );
        self.resampler
            .set_resample_ratio(1.0 + ppm * 1e-6, true)
            .map_err(|_| LiveError::Resampler)?;
        let needed = self.resampler.input_frames_next();
        // 比率の更新で必要な frames が増えることがある。
        if self.ring.depth() < needed {
            self.starved = Starved::Yes;
            return Ok(None);
        }
        let input = &mut self.input[..needed];
        self.ring.pop_available(input);
        let source = InterleavedSlice::new(input, 1, needed).map_err(|_| LiveError::Resampler)?;
        let mut sink = InterleavedSlice::new_mut(&mut self.output, 1, frames)
            .map_err(|_| LiveError::Resampler)?;
        self.resampler
            .process_into_buffer(&source, &mut sink, None)
            .map_err(|_| LiveError::Resampler)?;
        self.applied_ppm = ppm;
        self.consumed_frames += u64::try_from(needed).unwrap_or(u64::MAX);
        self.frames_since_update += frames;
        Ok(Some(&self.output))
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use rubato::Resampler;

    use super::{BlockSize, InputStage};
    use crate::SAMPLE_RATE_HZ;
    use crate::drift::MAX_SLEW_PPM_PER_SECOND;
    use crate::ring::{RING_CAPACITY_FRAMES, frame_ring};

    /// resampler に適用した比率の変化は、まとまって届いた入力から何 block 作る場合も、
    /// どの block でも上限以内になる。
    #[test]
    fn applied_ratio_changes_within_the_slew_limit_in_every_block() {
        for block in [
            BlockSize::Frames128,
            BlockSize::Frames256,
            BlockSize::Frames512,
        ] {
            let capacity = NonZeroUsize::new(RING_CAPACITY_FRAMES).expect("容量は 0 でない");
            let (mut input_tx, input_rx, _) = frame_ring::<f32>(capacity);
            let mut stage = InputStage::new(input_rx, block).expect("resampler を作れる");
            let frames = u32::try_from(block.frames()).expect("block 長は u32 に収まる");
            let limit =
                MAX_SLEW_PPM_PER_SECOND * f64::from(frames) / f64::from(SAMPLE_RATE_HZ) + 1e-9;
            // 4 block 分の束と、1 frame ずつの到着（比率を変えた直後に入力が足りなくなる経路）。
            let bursts = std::iter::repeat_n(4 * block.frames(), 200)
                .chain(std::iter::repeat_n(1, 40 * block.frames()))
                .chain(std::iter::repeat_n(4 * block.frames(), 200));
            let mut previous = 0.0;
            for size in bursts {
                input_tx.push(std::iter::repeat_n(0.0, size));
                // 出力側を空のままにして、補正量を上限の速さで増やし続ける。
                while stage
                    .next_block(0)
                    .expect("resampler は失敗しない")
                    .is_some()
                {
                    let applied = (stage.resampler.resample_ratio() - 1.0) * 1e6;
                    assert!(
                        (applied - previous).abs() <= limit,
                        "{block:?}: 1 block で {previous} -> {applied}ppm"
                    );
                    assert!(
                        (stage.correction_ppm() - applied).abs() < 1e-6,
                        "{block:?}: 報告する補正量は適用した値: {} と {applied}",
                        stage.correction_ppm()
                    );
                    previous = applied;
                }
            }
            assert!(previous > 100.0, "{block:?}: 補正が進む: {previous}");
        }
    }
}
