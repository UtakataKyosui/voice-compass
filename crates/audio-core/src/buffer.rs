//! sample rate、チャンネル数、並び方を型で表す音声 buffer（Issue #41）。
//!
//! チャンネル数は型パラメータ `CH` なので、mono を期待する場所に stereo を渡すとコンパイルに
//! 失敗する。planar と interleaved は別の型で、取り違えられない。どちらも sample を所有し、
//! 長さが `frames * CH` であることを生成時に保証する。frame 数 0 は正しい値。
//!
//! [`AudioProcessor`](crate::AudioProcessor) には、[`PlanarBuffer::mono`] と
//! [`PlanarBuffer::stereo_mut`] が返す slice をそのまま渡せる。生成と変換は確保するので、
//! リアルタイム経路では事前に作った buffer の slice だけを使う。

use crate::processor::{AudioError, ErrorCode};

/// sample rate と長さを検査し、frame 数を返す。
fn checked_frames<const CH: usize>(sample_rate: u32, len: usize) -> Result<usize, AudioError> {
    const { assert!(CH > 0, "チャンネル数は 1 以上") };
    if sample_rate == 0 {
        return Err(AudioError::new(ErrorCode::InvalidParameter));
    }
    if !len.is_multiple_of(CH) {
        return Err(AudioError::new(ErrorCode::BufferLength));
    }
    Ok(len / CH)
}

/// `frames * CH` の長さの無音を作る。
fn silence<const CH: usize>(sample_rate: u32, frames: usize) -> Result<Vec<f32>, AudioError> {
    let len = frames
        .checked_mul(CH)
        .ok_or(AudioError::new(ErrorCode::InvalidParameter))?;
    checked_frames::<CH>(sample_rate, len)?;
    Ok(vec![0.0; len])
}

/// チャンネルごとに連続して並ぶ buffer（`[c0f0, c0f1, ..., c1f0, c1f1, ...]`）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlanarBuffer<const CH: usize> {
    sample_rate: u32,
    frames: usize,
    samples: Vec<f32>,
}

impl<const CH: usize> PlanarBuffer<CH> {
    /// `frames` frames の無音を作る。
    ///
    /// # Errors
    /// `sample_rate == 0` と、長さが `usize` を超える場合は `InvalidParameter`。
    pub fn silent(sample_rate: u32, frames: usize) -> Result<Self, AudioError> {
        Ok(Self {
            sample_rate,
            frames,
            samples: silence::<CH>(sample_rate, frames)?,
        })
    }

    /// planar の sample 列を所有する。長さは `frames * CH`。
    ///
    /// # Errors
    /// `sample_rate == 0` は `InvalidParameter`、長さが `CH` の倍数でなければ `BufferLength`。
    pub fn from_vec(sample_rate: u32, samples: Vec<f32>) -> Result<Self, AudioError> {
        let frames = checked_frames::<CH>(sample_rate, samples.len())?;
        Ok(Self {
            sample_rate,
            frames,
            samples,
        })
    }

    /// サンプルレート（Hz）。
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// 時間軸上の長さ（frames）。
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.frames
    }

    /// `index` 番目のチャンネル。`CH` 以上なら `None`。
    #[must_use]
    pub fn channel(&self, index: usize) -> Option<&[f32]> {
        (index < CH).then(|| &self.samples[index * self.frames..(index + 1) * self.frames])
    }

    /// `index` 番目のチャンネルを書き換える。`CH` 以上なら `None`。
    #[must_use]
    pub fn channel_mut(&mut self, index: usize) -> Option<&mut [f32]> {
        let frames = self.frames;
        (index < CH).then(|| &mut self.samples[index * frames..(index + 1) * frames])
    }

    /// interleaved に並べ替えた写しを作る。
    #[must_use]
    pub fn to_interleaved(&self) -> InterleavedBuffer<CH> {
        let mut samples = Vec::with_capacity(self.samples.len());
        for frame in 0..self.frames {
            samples.extend((0..CH).map(|ch| self.samples[ch * self.frames + frame]));
        }
        InterleavedBuffer {
            sample_rate: self.sample_rate,
            samples,
        }
    }
}

impl PlanarBuffer<1> {
    /// mono の全 sample。
    #[must_use]
    pub fn mono(&self) -> &[f32] {
        &self.samples
    }

    /// mono の全 sample を書き換える。
    #[must_use]
    pub fn mono_mut(&mut self) -> &mut [f32] {
        &mut self.samples
    }
}

impl PlanarBuffer<2> {
    /// 左右のチャンネル。
    #[must_use]
    pub fn stereo(&self) -> (&[f32], &[f32]) {
        self.samples.split_at(self.frames)
    }

    /// 左右のチャンネルを同時に書き換える。
    #[must_use]
    pub fn stereo_mut(&mut self) -> (&mut [f32], &mut [f32]) {
        self.samples.split_at_mut(self.frames)
    }
}

/// frame ごとに全チャンネルが並ぶ buffer（`[c0f0, c1f0, c0f1, c1f1, ...]`）。
///
/// WAV やデバイスとの境界だけで使う（`docs/AUDIO_PIPELINE.md` の 1 節）。
#[derive(Debug, Clone, PartialEq)]
pub struct InterleavedBuffer<const CH: usize> {
    sample_rate: u32,
    samples: Vec<f32>,
}

impl<const CH: usize> InterleavedBuffer<CH> {
    /// interleaved の sample 列を所有する。長さは `frames * CH`。
    ///
    /// # Errors
    /// `sample_rate == 0` は `InvalidParameter`、長さが `CH` の倍数でなければ `BufferLength`。
    pub fn from_vec(sample_rate: u32, samples: Vec<f32>) -> Result<Self, AudioError> {
        checked_frames::<CH>(sample_rate, samples.len())?;
        Ok(Self {
            sample_rate,
            samples,
        })
    }

    /// サンプルレート（Hz）。
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// 時間軸上の長さ（frames）。
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.samples.len() / CH
    }

    /// interleaved の全 sample。長さは `frames * CH`。
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// planar に並べ替えた写しを作る。
    #[must_use]
    pub fn to_planar(&self) -> PlanarBuffer<CH> {
        let mut samples = Vec::with_capacity(self.samples.len());
        for ch in 0..CH {
            samples.extend(self.samples.iter().skip(ch).step_by(CH));
        }
        PlanarBuffer {
            sample_rate: self.sample_rate,
            frames: self.frames(),
            samples,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InterleavedBuffer, PlanarBuffer};
    use crate::processor::ErrorCode;

    /// 境界長。0、1、block 長 1024 の前後。
    const LENGTHS: [usize; 5] = [0, 1, 1023, 1024, 1025];

    fn ramp(len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| f32::from(u16::try_from(i).expect("u16 の範囲")))
            .collect()
    }

    #[test]
    fn silent_buffers_have_the_requested_length_and_are_all_zero() {
        for frames in LENGTHS {
            let buffer = PlanarBuffer::<2>::silent(48_000, frames).expect("作れる");
            assert_eq!(
                (buffer.frames(), buffer.sample_rate()),
                (frames, 48_000),
                "{frames}"
            );
            let (left, right) = buffer.stereo();
            assert_eq!((left.len(), right.len()), (frames, frames), "{frames}");
            assert!(
                left.iter().chain(right).all(|v| v.to_bits() == 0),
                "{frames}: 無音"
            );
        }
    }

    #[test]
    fn planar_and_interleaved_round_trip_at_boundary_lengths() {
        for frames in LENGTHS {
            let planar = PlanarBuffer::<2>::from_vec(48_000, ramp(frames * 2)).expect("偶数長");
            let interleaved = planar.to_interleaved();
            assert_eq!(interleaved.frames(), frames, "{frames}");
            assert_eq!(interleaved.sample_rate(), 48_000, "{frames}");
            let (left, right) = planar.stereo();
            for (i, pair) in interleaved.samples().chunks(2).enumerate() {
                assert_eq!(
                    pair,
                    [left[i], right[i]],
                    "{frames}: frame {i} は L, R の順"
                );
            }
            assert_eq!(interleaved.to_planar(), planar, "{frames}: 元に戻る");
        }
    }

    #[test]
    fn length_not_divisible_by_channel_count_is_rejected() {
        let planar = PlanarBuffer::<2>::from_vec(48_000, vec![0.0; 3]).expect_err("奇数長");
        assert_eq!(planar.code, ErrorCode::BufferLength, "planar");
        let inter = InterleavedBuffer::<2>::from_vec(48_000, vec![0.0; 1]).expect_err("奇数長");
        assert_eq!(inter.code, ErrorCode::BufferLength, "interleaved");
    }

    #[test]
    fn zero_sample_rate_and_overflowing_length_are_rejected() {
        let zero = PlanarBuffer::<1>::silent(0, 4).expect_err("rate 0");
        assert_eq!(zero.code, ErrorCode::InvalidParameter, "rate 0");
        let zero = InterleavedBuffer::<1>::from_vec(0, Vec::new()).expect_err("rate 0");
        assert_eq!(zero.code, ErrorCode::InvalidParameter, "rate 0");
        let huge = PlanarBuffer::<2>::silent(48_000, usize::MAX).expect_err("長さが溢れる");
        assert_eq!(huge.code, ErrorCode::InvalidParameter, "overflow");
    }

    #[test]
    fn channel_index_out_of_range_is_none() {
        let mut buffer = PlanarBuffer::<1>::from_vec(48_000, vec![0.25, 0.5]).expect("mono");
        assert_eq!(buffer.channel(0), Some(buffer.mono()), "0 番は mono");
        assert!(
            buffer.channel(1).is_none(),
            "mono に 1 番のチャンネルはない"
        );
        assert!(buffer.channel_mut(1).is_none(), "書き込みも同じ");
        buffer.mono_mut()[0] = 1.0;
        let first = buffer.channel_mut(0).expect("0 番")[0];
        assert_eq!(first.to_bits(), 1.0_f32.to_bits(), "同じ領域");
    }
}
