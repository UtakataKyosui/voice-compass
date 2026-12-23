use audio_core::ErrorCode;

use super::{Coefficients, EQ_TAIL_FRAMES, EqSettings, MAX_EQ_DB, MIN_EQ_DB, Shelves};

fn shelves(low: f32, high: f32) -> Shelves {
    Shelves::new(EqSettings::new(low, high).expect("範囲内")).expect("安定")
}

/// `signal` を流し続けた後の、最後の 1000 sample の振幅。
fn settled_amplitude(mut eq: Shelves, signal: impl Fn(u16) -> f32) -> f32 {
    (0..20_000_u16)
        .map(|i| eq.step(signal(i)))
        .skip(19_000)
        .fold(0.0, |max, v| max.max(v.abs()))
}

fn db(gain: f32) -> f32 {
    20.0 * gain.log10()
}

#[test]
fn gain_range_is_minus_6_to_6_db_and_flat_by_default() {
    for (low, high) in [(-6.0, 6.0), (0.0, 0.0), (6.0, -6.0)] {
        assert!(EqSettings::new(low, high).is_ok(), "{low} {high} は範囲内");
    }
    for bad in [7.0, 6.001, -6.001, f32::NAN, f32::INFINITY] {
        for (low, high) in [(bad, 0.0), (0.0, bad)] {
            let error = EqSettings::new(low, high).expect_err("範囲外");
            assert_eq!(error.code, ErrorCode::InvalidParameter, "{low} {high}");
        }
    }
    assert_eq!(
        EqSettings::default(),
        EqSettings::new(0.0, 0.0).expect("範囲内"),
        "既定は 0dB"
    );
}

#[test]
fn non_finite_and_unstable_coefficients_are_rejected() {
    let cases = [
        ([f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [1.0, 0.0, 1.0]),
        ([1.0, 0.0, 0.0], [1.0, -2.5, 0.9]),
        ([1.0, 0.0, 0.0], [1.0, f64::INFINITY, 0.0]),
    ];
    for (b, a) in cases {
        let error = Coefficients::checked(b, a).expect_err("拒否する");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "{b:?} {a:?}");
    }
}

#[test]
fn flat_settings_pass_the_signal_through() {
    let mut eq = shelves(0.0, 0.0);
    for i in 0..4_000_u16 {
        let x = f32::from(i % 101) / 200.0 - 0.25;
        assert!((eq.step(x) - x).abs() <= 1e-6, "{i}");
    }
}

/// low shelf は DC、high shelf は Nyquist で指定のゲインになり、反対側は変えない。
#[test]
fn each_shelf_reaches_its_gain_at_its_own_end_of_the_band() {
    let dc = |_| 0.25;
    let nyquist = |i: u16| if i.is_multiple_of(2) { 0.25 } else { -0.25 };
    for gain in [MIN_EQ_DB, MAX_EQ_DB] {
        let cases = [
            (shelves(gain, 0.0), gain, 0.0),
            (shelves(0.0, gain), 0.0, gain),
        ];
        for (eq, at_dc, at_nyquist) in cases {
            let low = db(settled_amplitude(eq, dc) / 0.25);
            let high = db(settled_amplitude(eq, nyquist) / 0.25);
            assert!((low - at_dc).abs() < 0.05, "DC {low} dB（{at_dc}）");
            assert!(
                (high - at_nyquist).abs() < 0.05,
                "Nyquist {high} dB（{at_nyquist}）"
            );
        }
    }
}

/// どの端の設定でもインパルス応答の絶対値の和は 4 未満。chain が HRTF の前に空ける余裕の根拠。
#[test]
fn impulse_response_l1_norm_stays_below_4() {
    for low in [MIN_EQ_DB, MAX_EQ_DB] {
        for high in [MIN_EQ_DB, MAX_EQ_DB] {
            let mut eq = shelves(low, high);
            let norm: f32 = (0..48_000_u16)
                .map(|i| eq.step(f32::from(u8::from(i == 0))).abs())
                .sum();
            assert!(norm < 4.0, "low {low} high {high}: {norm}");
        }
    }
}

/// [`EQ_TAIL_FRAMES`] より後の応答は、0.25dB 刻みの全設定で 1e-7 以下。low +6dB では 1 frame 短いと
/// 超えるので、長すぎない。
#[test]
fn eq_tail_covers_the_response_down_to_the_silence_threshold() {
    /// 入力の後の `from` 番目（インパルスが 0 番目）より後の、応答の絶対値の和。
    fn residual(low: f32, high: f32, from: usize) -> f64 {
        let mut eq = shelves(low, high);
        (0..4_000_usize)
            .map(|i| eq.step(f32::from(u8::from(i == 0))))
            .skip(from)
            .map(|v| f64::from(v.abs()))
            .sum()
    }
    for low in -24..=24_i16 {
        for high in -24..=24_i16 {
            let (low, high) = (f32::from(low) / 4.0, f32::from(high) / 4.0);
            if low.abs() > 0.0 || high.abs() > 0.0 {
                let rest = residual(low, high, EQ_TAIL_FRAMES + 1);
                assert!(rest <= 1e-7, "low {low} high {high}: {rest}");
            }
        }
    }
    assert!(
        residual(MAX_EQ_DB, MIN_EQ_DB, EQ_TAIL_FRAMES) > 1e-7,
        "最短の長さ"
    );
}
