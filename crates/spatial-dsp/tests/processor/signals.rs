//! テスト信号の生成。#21 のフィクスチャには依存せず、ここで決定的に作る。

/// f64 から f32 への丸め。信号生成だけが使う。
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "テスト信号の振幅を f32 に丸める。範囲は [-1, 1] で切り捨てが問題にならない"
)]
fn to_f32(x: f64) -> f32 {
    x as f32
}

/// 無音。
#[cfg(feature = "steam-audio")]
pub(crate) fn silence(frames: usize) -> Vec<f32> {
    vec![0.0; frames]
}

/// `position` に 1.0 を 1 つ置いたインパルス。
#[cfg(feature = "steam-audio")]
pub(crate) fn impulse(frames: usize, position: usize) -> Vec<f32> {
    let mut x = vec![0.0; frames];
    x[position] = 1.0;
    x
}

/// 48 kHz の正弦波。`freq_hz` と振幅 `amplitude`。
#[cfg(feature = "steam-audio")]
pub(crate) fn sine(frames: usize, freq_hz: f64, amplitude: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            let t = f64::from(u32::try_from(i).expect("テストの長さは u32 に収まる")) / 48_000.0;
            to_f32(amplitude * (std::f64::consts::TAU * freq_hz * t).sin())
        })
        .collect()
}

/// seed 付きの一様雑音（xorshift32）。値は `[-amplitude, amplitude]`。
pub(crate) fn noise(frames: usize, seed: u32, amplitude: f64) -> Vec<f32> {
    let mut state = seed.max(1);
    (0..frames)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let unit = f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0;
            to_f32(unit * amplitude)
        })
        .collect()
}

/// 二乗平均平方根。
#[cfg(feature = "steam-audio")]
pub(crate) fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let sum: f64 = x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum();
    (sum / f64::from(u32::try_from(x.len()).expect("テストの長さは u32 に収まる"))).sqrt()
}

/// 絶対値の最大。
#[cfg(feature = "steam-audio")]
pub(crate) fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0_f32, |a, v| a.max(v.abs()))
}

/// 2 つの信号の差の絶対値の最大。長さは同じであること。
pub(crate) fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len(), "比較する信号の長さが違う");
    a.iter()
        .zip(b)
        .fold(0.0_f32, |m, (x, y)| m.max((x - y).abs()))
}
