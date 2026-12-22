//! 距離による振幅の減衰（`e02-spatial-trajectory` の spatial-position、Issue #9）。
//!
//! 左右の両チャネルに同じ値を掛けるだけで、近接 HRTF、伝搬遅延、Doppler は扱わない。
//! HRTF の方向の処理とは独立している。

/// 距離 `distance_m`（m）の振幅ゲイン `min(1, 1/distance_m)`。増幅はしない。
///
/// 値の検査はしない。呼び出し側が `Params::validate`（`[0.1, 10]` m）を済ませる。
/// 範囲内の戻り値は `[0.1, 1]` の有限値。
#[must_use]
pub fn distance_gain(distance_m: f32) -> f32 {
    (1.0 / distance_m).min(1.0)
}

/// `left` と `right` に距離ゲインを掛ける。確保もロックもしない。
pub fn apply_distance_gain(distance_m: f32, left: &mut [f32], right: &mut [f32]) {
    let gain = distance_gain(distance_m);
    for sample in left.iter_mut().chain(right.iter_mut()) {
        *sample *= gain;
    }
}

#[cfg(test)]
mod tests {
    use audio_core::{MAX_DISTANCE_M, MIN_DISTANCE_M};

    use super::{apply_distance_gain, distance_gain};

    #[test]
    fn representative_distances_give_the_specified_gains() {
        for (distance, gain) in [(0.1_f32, 1.0_f32), (1.0, 1.0), (2.0, 0.5), (10.0, 0.1)] {
            assert_eq!(
                distance_gain(distance).to_bits(),
                gain.to_bits(),
                "{distance} m"
            );
        }
    }

    #[test]
    fn gain_never_amplifies_within_the_accepted_range() {
        let mut distance = MIN_DISTANCE_M;
        while distance <= MAX_DISTANCE_M {
            let gain = distance_gain(distance);
            assert!((0.1..=1.0).contains(&gain), "{distance} m -> {gain}");
            distance += 0.01;
        }
    }

    #[test]
    fn both_channels_get_the_same_gain() {
        let (mut left, mut right) = ([0.8_f32, -0.4], [0.2_f32, 1.0]);
        apply_distance_gain(2.0, &mut left, &mut right);
        assert_eq!(
            left.map(f32::to_bits),
            [0.4_f32, -0.2].map(f32::to_bits),
            "左"
        );
        assert_eq!(
            right.map(f32::to_bits),
            [0.1_f32, 0.5].map(f32::to_bits),
            "右"
        );
    }
}
