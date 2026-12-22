//! 出力の最終段の sample peak 制限（Issue #73）。
//!
//! オフライン変換（`vc-render`、Issue #8）とライブ経路（`live-audio`、Issue #10）が同じ実装を使う。
//! リアルタイム経路から呼べるように、確保、ロック、IO をしない。これは sample peak の制限で、
//! true-peak は保証しない。

/// 出力サンプルの絶対値の上限。-1 dBFS の sample peak。
pub const SAMPLE_PEAK_CEILING: f32 = 0.891_251;

/// 各サンプルを `±SAMPLE_PEAK_CEILING` に収め、値を置き換えたサンプルの数を返す。
///
/// 非有限値（NaN、±Inf）は大きな音を出さないように 0 にして、置き換えた数に含める。
/// 非有限値をエラーにする呼び出し側は、この関数より前に検査する。
#[must_use]
pub fn limit_sample_peak(samples: &mut [f32]) -> usize {
    let mut limited = 0;
    for sample in samples {
        if !sample.is_finite() {
            *sample = 0.0;
            limited += 1;
        } else if sample.abs() > SAMPLE_PEAK_CEILING {
            *sample = SAMPLE_PEAK_CEILING.copysign(*sample);
            limited += 1;
        }
    }
    limited
}

#[cfg(test)]
mod tests {
    use super::{SAMPLE_PEAK_CEILING, limit_sample_peak};

    #[test]
    fn values_up_to_the_ceiling_are_unchanged() {
        let c = SAMPLE_PEAK_CEILING;
        let mut x = [0.0, -0.0, 0.5, -0.5, c, -c, c.next_down(), (-c).next_up()];
        let before = x.map(f32::to_bits);
        assert_eq!(limit_sample_peak(&mut x), 0, "上限以下は数えない");
        assert_eq!(x.map(f32::to_bits), before, "値を変えない");
    }

    #[test]
    fn values_over_the_ceiling_are_clamped_and_counted() {
        let c = SAMPLE_PEAK_CEILING;
        let mut x = [
            c.next_up(),
            (-c).next_down(),
            1.0,
            -1.0,
            100.0,
            f32::MIN,
            0.1,
        ];
        assert_eq!(limit_sample_peak(&mut x), 6, "超過した 6 個を数える");
        let expected = [c, -c, c, -c, c, -c, 0.1].map(f32::to_bits);
        assert_eq!(x.map(f32::to_bits), expected, "符号を保って上限に収める");
    }

    #[test]
    fn non_finite_values_become_silence_and_are_counted() {
        let mut x = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        assert_eq!(limit_sample_peak(&mut x), 3, "非有限値も数える");
        assert_eq!(x.map(f32::to_bits), [0; 3], "非有限値は +0 にする");
    }

    #[test]
    fn empty_slice_is_allowed() {
        assert_eq!(limit_sample_peak(&mut []), 0, "空は何もしない");
    }
}
