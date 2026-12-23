//! ライブの手動位置更新の ramp（`e02-spatial-trajectory` の spatial-position、Issue #9、#57）。
//!
//! 方位（最短の向き）、仰角、距離を 20ms かけて線形に変える。時間軸だけの計算で、確保、ロック、
//! IO をしないので、DSP worker から使える。オフラインのキーフレーム描画には使わない。

use audio_core::{AudioError, Params};

/// ramp の長さ（frames）。48 kHz の 20ms。
pub const RAMP_FRAMES: u32 = 960;

/// 現在の位置から目標の位置への ramp。
///
/// block 先頭で [`PositionRamp::set_target`] に最新の位置を渡し、[`PositionRamp::next_block`] で
/// その block に使う位置を取る。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionRamp {
    from: Params,
    to: Params,
    /// ramp を始めてからの frames。`RAMP_FRAMES` で止まる。
    elapsed: u32,
}

impl PositionRamp {
    /// `initial` に止まっている状態で作る。
    ///
    /// # Errors
    /// `initial` が `Params::validate` を通らない場合は `InvalidParameter`。
    pub fn new(initial: Params) -> Result<Self, AudioError> {
        initial.validate()?;
        Ok(Self {
            from: initial,
            to: initial,
            elapsed: RAMP_FRAMES,
        })
    }

    /// 目標を変え、今の位置から 20ms の ramp を始め直す。目標が同じなら何もしないので、
    /// 最新の位置を block ごとに渡してよい。
    ///
    /// # Errors
    /// `target` が `Params::validate` を通らない場合は `InvalidParameter`。状態は変えないので、
    /// live の呼び出し側は直前の目標を使い続けられる。
    pub fn set_target(&mut self, target: Params) -> Result<(), AudioError> {
        target.validate()?;
        if target != self.to {
            *self = Self {
                from: self.position(),
                to: target,
                elapsed: 0,
            };
        }
        Ok(())
    }

    /// 今の位置。
    #[must_use]
    pub fn position(&self) -> Params {
        if self.elapsed >= RAMP_FRAMES {
            return self.to;
        }
        // elapsed は 960 未満なので u16 に収まる。
        let elapsed = u16::try_from(self.elapsed).unwrap_or(u16::MAX);
        let length = u16::try_from(RAMP_FRAMES).unwrap_or(u16::MAX);
        self.from
            .interpolate(&self.to, f32::from(elapsed) / f32::from(length))
    }

    /// 長さ `frames` の block に使う位置（block 先頭の値）を返し、`frames` だけ進める。
    pub fn next_block(&mut self, frames: usize) -> Params {
        let head = self.position();
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.elapsed = self.elapsed.saturating_add(frames).min(RAMP_FRAMES);
        head
    }
}

#[cfg(test)]
mod tests {
    use audio_core::{ErrorCode, Params};

    use super::{PositionRamp, RAMP_FRAMES};

    fn params(azimuth_deg: f32, elevation_deg: f32, distance_m: f32) -> Params {
        Params {
            azimuth_deg,
            elevation_deg,
            distance_m,
        }
    }

    fn ramp(from: Params, to: Params) -> PositionRamp {
        let mut ramp = PositionRamp::new(from).expect("有効な位置");
        ramp.set_target(to).expect("有効な位置");
        ramp
    }

    #[test]
    fn left_to_right_moves_forward_and_arrives_after_960_frames() {
        let mut ramp = ramp(params(-90.0, 0.0, 1.0), params(90.0, 0.0, 1.0));
        let mut previous = ramp.position().azimuth_deg;
        assert_eq!(previous.to_bits(), (-90.0_f32).to_bits(), "始点");
        for frame in 1..RAMP_FRAMES {
            ramp.next_block(1);
            let now = ramp.position().azimuth_deg;
            assert!(now > previous && now < 90.0, "{frame}: {previous} -> {now}");
            previous = now;
        }
        ramp.next_block(1);
        assert_eq!(ramp.position(), params(90.0, 0.0, 1.0), "960 frames で到達");
    }

    #[test]
    fn each_block_uses_the_value_at_its_head() {
        let mut ramp = ramp(params(-90.0, -20.0, 1.0), params(90.0, 20.0, 3.0));
        let heads: Vec<Params> = (0..6).map(|_| ramp.next_block(240)).collect();
        let expected = [
            params(-90.0, -20.0, 1.0),
            params(-45.0, -10.0, 1.5),
            params(0.0, 0.0, 2.0),
            params(45.0, 10.0, 2.5),
            params(90.0, 20.0, 3.0),
            params(90.0, 20.0, 3.0),
        ];
        assert_eq!(heads, expected, "240 frames ごとに 1/4 ずつ");
    }

    #[test]
    fn the_shortest_way_is_taken_across_the_back() {
        let mut ramp = ramp(params(170.0, 0.0, 1.0), params(-170.0, 0.0, 1.0));
        ramp.next_block(480);
        let middle = ramp.position().azimuth_deg;
        assert_eq!(middle.to_bits(), (-180.0_f32).to_bits(), "背面を通る");
    }

    #[test]
    fn repeating_the_target_does_not_restart_the_ramp() {
        let target = params(90.0, 0.0, 1.0);
        let mut ramp = ramp(params(0.0, 0.0, 1.0), target);
        for _ in 0..4 {
            ramp.set_target(target).expect("有効");
            ramp.next_block(240);
        }
        assert_eq!(ramp.position(), target, "960 frames で到達");
    }

    #[test]
    fn a_new_target_starts_from_the_current_position() {
        let mut ramp = ramp(params(0.0, 0.0, 1.0), params(90.0, 0.0, 1.0));
        ramp.next_block(480);
        ramp.set_target(params(-45.0, 0.0, 1.0)).expect("有効");
        assert_eq!(ramp.position(), params(45.0, 0.0, 1.0), "位置は飛ばない");
        ramp.next_block(1024);
        assert_eq!(ramp.position(), params(-45.0, 0.0, 1.0), "到達して止まる");
    }

    #[test]
    fn invalid_positions_are_rejected_without_changing_the_state() {
        let error = PositionRamp::new(params(0.0, 0.0, 0.0)).expect_err("距離 0");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "生成");
        let mut ramp = ramp(params(0.0, 0.0, 1.0), params(90.0, 0.0, 1.0));
        let before = ramp;
        let error = ramp
            .set_target(params(f32::NAN, 0.0, 1.0))
            .expect_err("NaN");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "更新");
        assert_eq!(ramp, before, "状態は変わらない");
    }
}
