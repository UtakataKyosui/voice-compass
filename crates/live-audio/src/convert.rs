//! デバイスの sample 型と、内部の `[-1, 1]` の f32 の変換。RT 経路で使うので確保しない。

/// i16 と u16 の中点からの距離を `[-1, 1)` にする除数。
const INT16_SCALE: f32 = 32_768.0;

/// 変換して f32 にできるデバイスの sample。
pub trait DeviceSample: Copy {
    /// `[-1, 1]` の有限値にする。
    fn to_internal(self) -> f32;
}

impl DeviceSample for f32 {
    /// 範囲外は `[-1, 1]` に丸め、NaN は 0 にする。
    fn to_internal(self) -> f32 {
        if self.is_nan() {
            0.0
        } else {
            self.clamp(-1.0, 1.0)
        }
    }
}

impl DeviceSample for i16 {
    fn to_internal(self) -> f32 {
        f32::from(self) / INT16_SCALE
    }
}

impl DeviceSample for u16 {
    /// 32768 が無音。
    fn to_internal(self) -> f32 {
        (f32::from(self) - INT16_SCALE) / INT16_SCALE
    }
}

/// `[-1, 1]` の f32 から作れるデバイスの sample。
pub trait SinkSample: Copy {
    /// 無音の値。
    const SILENCE: Self;

    /// 範囲外は丸め、NaN は無音にする。
    fn from_internal(value: f32) -> Self;
}

impl SinkSample for f32 {
    const SILENCE: Self = 0.0;

    fn from_internal(value: f32) -> Self {
        value.to_internal()
    }
}

/// `[-32767, 32767]` の整数値へ丸める。
fn to_int16(value: f32) -> i16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "[-32767, 32767] に丸めた値なので切り捨ても符号の欠落も起きない"
    )]
    let scaled = (value.to_internal() * f32::from(i16::MAX)).round() as i16;
    scaled
}

impl SinkSample for i16 {
    const SILENCE: Self = 0;

    fn from_internal(value: f32) -> Self {
        to_int16(value)
    }
}

impl SinkSample for u16 {
    const SILENCE: Self = 32_768;

    fn from_internal(value: f32) -> Self {
        Self::SILENCE.wrapping_add_signed(to_int16(value))
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceSample, SinkSample};

    #[test]
    fn integer_extremes_stay_within_unit_range() {
        assert_eq!(i16::MAX.to_internal(), 32_767.0 / 32_768.0, "i16 の最大値");
        assert_eq!(i16::MIN.to_internal(), -1.0, "i16 の最小値");
        assert_eq!(0_i16.to_internal(), 0.0, "i16 の無音");
        assert_eq!(u16::MAX.to_internal(), 32_767.0 / 32_768.0, "u16 の最大値");
        assert_eq!(u16::MIN.to_internal(), -1.0, "u16 の最小値");
        assert_eq!(32_768_u16.to_internal(), 0.0, "u16 の無音");
    }

    #[test]
    fn float_input_is_made_finite_and_bounded() {
        assert_eq!(f32::NAN.to_internal(), 0.0, "NaN は無音");
        assert_eq!(f32::INFINITY.to_internal(), 1.0, "+Inf は上限");
        assert_eq!(f32::NEG_INFINITY.to_internal(), -1.0, "-Inf は下限");
        assert_eq!(1.5_f32.to_internal(), 1.0, "超過は丸める");
        assert_eq!(0.25_f32.to_internal(), 0.25, "範囲内はそのまま");
    }

    #[test]
    fn output_conversion_rounds_and_saturates() {
        assert_eq!(i16::from_internal(1.0), 32_767, "上限");
        assert_eq!(i16::from_internal(2.0), 32_767, "超過は丸める");
        assert_eq!(i16::from_internal(-2.0), -32_767, "下限側も丸める");
        assert_eq!(i16::from_internal(f32::NAN), 0, "NaN は無音");
        assert_eq!(u16::from_internal(0.0), 32_768, "u16 の無音");
        assert_eq!(u16::from_internal(1.0), 65_535, "u16 の上限");
        assert_eq!(u16::from_internal(-1.0), 1, "u16 の下限");
    }
}
