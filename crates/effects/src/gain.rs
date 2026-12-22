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

/// パラメータ変更を移す長さ（frames）。48kHz で 20ms。
pub const SMOOTHING_FRAMES: u16 = 960;

/// 線形の倍率を [`SMOOTHING_FRAMES`] かけて目標まで直線で変える。確保しない。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ramp {
    from: f32,
    target: f32,
    /// 目標までに出力した frames。[`SMOOTHING_FRAMES`] なら到達済み。
    position: u16,
}

impl Ramp {
    /// `value` で静止した状態。
    pub(crate) const fn steady(value: f32) -> Self {
        Self {
            from: value,
            target: value,
            position: SMOOTHING_FRAMES,
        }
    }

    fn current(&self) -> f32 {
        if self.position >= SMOOTHING_FRAMES {
            self.target
        } else {
            let t = f32::from(self.position) / f32::from(SMOOTHING_FRAMES);
            self.from + (self.target - self.from) * t
        }
    }

    /// 今の値から `target` へ移り始める。同じ目標なら何もしない。
    pub(crate) fn set_target(&mut self, target: f32) {
        if target.to_bits() != self.target.to_bits() {
            self.from = self.current();
            self.target = target;
            self.position = 0;
        }
    }

    /// 次の 1 frame の値。
    pub(crate) fn step(&mut self) -> f32 {
        if self.position < SMOOTHING_FRAMES {
            self.position += 1;
        }
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use audio_core::ErrorCode;

    use super::{GainDb, Ramp, SMOOTHING_FRAMES};

    #[test]
    fn ramp_reaches_the_target_after_960_frames_and_restarts_from_the_current_value() {
        let mut ramp = Ramp::steady(0.0);
        ramp.set_target(1.0);
        let values: Vec<f32> = (0..SMOOTHING_FRAMES).map(|_| ramp.step()).collect();
        assert!((values[479] - 0.5).abs() < 1e-6, "中間");
        assert!(values[958] < 1.0, "959 frame 目はまだ届かない");
        assert_eq!(
            values[959].to_bits(),
            1.0_f32.to_bits(),
            "960 frame 目で到達"
        );

        ramp.set_target(0.0);
        let half = (0..480).map(|_| ramp.step()).last().expect("480 個");
        ramp.set_target(1.0);
        let next = ramp.step();
        assert!(
            (next - half).abs() < 0.002,
            "途中の変更で跳ばない: {half} {next}"
        );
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
}
