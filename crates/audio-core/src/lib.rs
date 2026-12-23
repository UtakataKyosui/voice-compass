//! Tauri、cpal、hound などに依存しない音声処理のコア。

pub mod buffer;
pub mod fixtures;
pub mod peak;
pub mod processor;

pub use buffer::{InterleavedBuffer, PlanarBuffer};
pub use peak::{SAMPLE_PEAK_CEILING, limit_sample_peak};
pub use processor::{
    AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, MAX_DISTANCE_M,
    MIN_DISTANCE_M, Params, Timing,
};

/// 線形のゲインをデシベルへ変換する。0 以下は負の無限大になる。
#[must_use]
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 0.0 {
        f32::NEG_INFINITY
    } else {
        20.0 * gain.log10()
    }
}

#[cfg(test)]
mod tests {
    use super::gain_to_db;

    #[test]
    fn unity_gain_is_zero_db() {
        assert!(gain_to_db(1.0).abs() < f32::EPSILON, "1.0 は 0 dB");
    }

    #[test]
    fn non_positive_gain_is_negative_infinity() {
        assert!(gain_to_db(0.0).is_infinite(), "0 は -inf dB");
    }
}
