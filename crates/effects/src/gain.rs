//! dB で指定するゲイン。

use audio_core::{AudioError, ErrorCode};

/// ゲインの下限（dB）。
pub const MIN_GAIN_DB: f32 = -60.0;
/// ゲインの上限（dB）。増幅はしない。
pub const MAX_GAIN_DB: f32 = 0.0;

/// 範囲を検査したゲイン。input gain、master gain、`vc-render` の出力ゲインが使う。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GainDb(f32);

impl GainDb {
    /// 0 dB。
    pub const UNITY: Self = Self(0.0);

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

    /// dB の値。
    #[must_use]
    pub const fn db(self) -> f32 {
        self.0
    }

    /// 線形の倍率。
    #[must_use]
    pub fn linear(self) -> f32 {
        10.0_f32.powf(self.0 / 20.0)
    }
}

impl Default for GainDb {
    /// `vc-render` の既定の出力ゲイン（-6 dB）。[`crate::ChainSettings`] の既定は 0 dB。
    fn default() -> Self {
        Self(-6.0)
    }
}

#[cfg(test)]
mod tests {
    use audio_core::ErrorCode;

    use super::GainDb;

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
}
