//! reverb の設定。

use audio_core::{AudioError, ErrorCode};

/// reverb wet の上限。
pub const MAX_REVERB_WET: f32 = 0.15;

/// 範囲を検査した reverb wet。0 は reverb OFF（既定）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReverbWet(f32);

impl ReverbWet {
    /// reverb OFF。
    pub const OFF: Self = Self(0.0);

    /// `0..=0.15` の値を受け付ける。
    ///
    /// # Errors
    /// 範囲外と非有限値は `InvalidParameter`（clamp しない）。
    pub fn new(wet: f32) -> Result<Self, AudioError> {
        if (0.0..=MAX_REVERB_WET).contains(&wet) {
            Ok(Self(wet))
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }

    /// 線形の wet の量。
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use audio_core::ErrorCode;

    use super::ReverbWet;

    #[test]
    fn wet_range_is_0_to_0_15_and_off_by_default() {
        for wet in [0.0, 0.05, 0.15] {
            assert!(ReverbWet::new(wet).is_ok(), "{wet} は範囲内");
        }
        for wet in [0.2, 0.150_1, -0.001, f32::NAN, f32::INFINITY] {
            let error = ReverbWet::new(wet).expect_err("範囲外");
            assert_eq!(error.code, ErrorCode::InvalidParameter, "{wet}");
        }
        assert_eq!(ReverbWet::default(), ReverbWet::OFF, "既定は OFF");
    }
}
