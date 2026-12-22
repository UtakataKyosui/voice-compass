//! 出力の最終段。ゲインを掛けてから sample peak を制限し、peak と制限数を数える（Issue #45）。

use audio_core::{AudioError, ErrorCode, PlanarBuffer, limit_sample_peak};
use audio_io::SAMPLE_RATE_HZ;

use crate::convert::{BLOCK_FRAMES, FrameSink, RenderError};

/// 出力ゲインの下限（dB）。
const MIN_GAIN_DB: f32 = -60.0;
/// 出力ゲインの上限（dB）。
const MAX_GAIN_DB: f32 = 0.0;

/// 範囲を検査した出力ゲイン。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GainDb(f32);

impl GainDb {
    /// `-60..=0` dB の値を受け付ける。
    ///
    /// # Errors
    /// 範囲外と非有限値は `InvalidParameter`。
    pub fn new(db: f32) -> Result<Self, AudioError> {
        if (MIN_GAIN_DB..=MAX_GAIN_DB).contains(&db) {
            Ok(Self(db))
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }

    fn linear(self) -> f32 {
        10.0_f32.powf(self.0 / 20.0)
    }
}

impl Default for GainDb {
    fn default() -> Self {
        Self(-6.0)
    }
}

/// ゲインと sample peak 制限を掛けて、次の sink に渡す。
#[derive(Debug)]
pub struct OutputStage<'a, S> {
    sink: &'a mut S,
    gain: f32,
    scratch: PlanarBuffer<2>,
    peak: f32,
    limited_samples: u64,
}

impl<'a, S: FrameSink> OutputStage<'a, S> {
    /// `sink` の前に置く最終段を作る。
    ///
    /// # Errors
    /// 作業用の buffer を作れない場合。
    pub fn new(sink: &'a mut S, gain: GainDb) -> Result<Self, AudioError> {
        Ok(Self {
            sink,
            gain: gain.linear(),
            scratch: PlanarBuffer::silent(SAMPLE_RATE_HZ, BLOCK_FRAMES)?,
            peak: 0.0,
            limited_samples: 0,
        })
    }

    /// これまでに書いた sample の絶対値の最大（ゲインと制限の後）。
    #[must_use]
    pub const fn peak(&self) -> f32 {
        self.peak
    }

    /// 制限した sample の数。左右を別々に数える。
    #[must_use]
    pub const fn limited_samples(&self) -> u64 {
        self.limited_samples
    }
}

/// `input` にゲインと制限を掛けて `output` に書き、peak と制限数を更新する。
fn apply(input: &[f32], output: &mut [f32], gain: f32, peak: &mut f32, limited: &mut u64) {
    for (out, &x) in output.iter_mut().zip(input) {
        *out = x * gain;
    }
    let count = limit_sample_peak(output);
    *limited += u64::try_from(count).unwrap_or(u64::MAX);
    *peak = output.iter().fold(*peak, |max, v| max.max(v.abs()));
}

impl<S: FrameSink> FrameSink for OutputStage<'_, S> {
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
        let len = left.len();
        if len != right.len() || len > BLOCK_FRAMES {
            return Err(AudioError::new(ErrorCode::BufferLength).into());
        }
        let (out_left, out_right) = self.scratch.stereo_mut();
        let (out_left, out_right) = (&mut out_left[..len], &mut out_right[..len]);
        for (input, output) in [(left, &mut *out_left), (right, &mut *out_right)] {
            apply(
                input,
                output,
                self.gain,
                &mut self.peak,
                &mut self.limited_samples,
            );
        }
        self.sink.write(out_left, out_right)
    }
}

#[cfg(test)]
mod tests {
    use audio_core::{ErrorCode, SAMPLE_PEAK_CEILING};

    use super::{GainDb, OutputStage};
    use crate::convert::{BLOCK_FRAMES, FrameSink, RenderError};

    #[derive(Default)]
    struct Collected(Vec<f32>, Vec<f32>);

    impl FrameSink for Collected {
        fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
            self.0.extend_from_slice(left);
            self.1.extend_from_slice(right);
            Ok(())
        }
    }

    #[test]
    fn gain_range_is_minus_60_to_0_db() {
        for db in [-60.0, -6.0, 0.0] {
            assert!(GainDb::new(db).is_ok(), "{db} は範囲内");
        }
        for db in [3.0, 0.001, -60.001, f32::NAN, f32::NEG_INFINITY] {
            let error = GainDb::new(db).expect_err("範囲外");
            assert_eq!(error.code, ErrorCode::InvalidParameter, "{db}");
        }
        assert_eq!(
            GainDb::default(),
            GainDb::new(-6.0).expect("範囲内"),
            "既定"
        );
    }

    #[test]
    fn gain_is_applied_before_the_limit() {
        let mut sink = Collected::default();
        let mut stage = OutputStage::new(&mut sink, GainDb::default()).expect("作れる");
        stage.write(&[1.0, 0.5], &[-2.0, 0.0]).expect("書ける");
        let gain = 10.0_f32.powf(-6.0 / 20.0);
        assert_eq!(stage.limited_samples(), 1, "-2.0 だけが上限を超える");
        assert_eq!(
            stage.peak().to_bits(),
            SAMPLE_PEAK_CEILING.to_bits(),
            "制限後の peak"
        );
        let expected = [gain, 0.5 * gain].map(f32::to_bits);
        assert_eq!(
            sink.0.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            expected,
            "左"
        );
        assert_eq!(sink.1[0].to_bits(), (-SAMPLE_PEAK_CEILING).to_bits(), "右");
    }

    #[test]
    fn limited_samples_equals_the_number_of_clamped_samples_across_writes() {
        let mut sink = Collected::default();
        let mut stage =
            OutputStage::new(&mut sink, GainDb::new(0.0).expect("0 dB")).expect("作れる");
        let loud: Vec<f32> = (0..BLOCK_FRAMES)
            .map(|i| if i % 3 == 0 { 1.0 } else { 0.25 })
            .collect();
        let quiet = vec![0.25; BLOCK_FRAMES];
        stage.write(&loud, &quiet).expect("書ける");
        stage.write(&quiet, &loud).expect("書ける");
        let counted = stage.limited_samples();
        let clamped = sink
            .0
            .iter()
            .chain(&sink.1)
            .filter(|v| v.abs().to_bits() == SAMPLE_PEAK_CEILING.to_bits())
            .count();
        assert_eq!(
            clamped,
            2 * BLOCK_FRAMES.div_ceil(3),
            "1.0 はすべて制限する"
        );
        assert_eq!(
            counted,
            u64::try_from(clamped).expect("u64"),
            "数が一致する"
        );
    }

    #[test]
    fn oversized_or_mismatched_blocks_are_rejected() {
        let mut sink = Collected::default();
        let mut stage = OutputStage::new(&mut sink, GainDb::default()).expect("作れる");
        let long = vec![0.0; BLOCK_FRAMES + 1];
        assert!(stage.write(&long, &long).is_err(), "block 超え");
        assert!(stage.write(&[0.0], &[]).is_err(), "長さ違い");
    }
}
