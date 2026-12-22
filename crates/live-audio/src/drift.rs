//! クロック差を吸収する補正比の制御。デバイスにも resampler にも依存しない純粋なロジックにする。
//!
//! 出力側の queue 深さと目標の差から、比例・積分の制御で補正量（ppm）を決める。時間は実時刻でなく
//! 出力した frames で数えるので、同じ入力なら同じ結果になる。

/// 補正量の上限（ppm）。
pub const MAX_CORRECTION_PPM: f64 = 1_000.0;

/// 補正量の変化の上限（ppm/秒）。
pub const MAX_SLEW_PPM_PER_SECOND: f64 = 100.0;

/// 比例ゲイン（ppm/frame）と積分ゲイン（ppm/frame/秒）。固有角周波数 0.05 rad/s、減衰比 1。
const PROPORTIONAL_PPM_PER_FRAME: f64 = 2.083;
const INTEGRAL_PPM_PER_FRAME_SECOND: f64 = 0.052;

/// 深さの平滑化の時定数（秒）。callback の位相による鋸歯状の揺れを弱める。
const SMOOTHING_SECONDS: f64 = 5.0;

/// 出力側の queue 深さを目標に保つ補正量を求める。
#[derive(Debug, Clone, Copy)]
pub struct DriftController {
    target_frames: f64,
    smoothed_error: f64,
    integral_ppm: f64,
    correction_ppm: f64,
}

impl DriftController {
    /// 目標の queue 深さ（frames）から作る。補正量は 0 から始まる。
    #[must_use]
    pub fn new(target_frames: u32) -> Self {
        Self {
            target_frames: f64::from(target_frames),
            smoothed_error: 0.0,
            integral_ppm: 0.0,
            correction_ppm: 0.0,
        }
    }

    /// 現在の補正量（ppm）。正は入力 1 frame あたりの出力を増やし、負は減らす。
    #[must_use]
    pub fn correction_ppm(&self) -> f64 {
        self.correction_ppm
    }

    /// 前回から `elapsed_seconds` 経った時点の深さ `depth_frames` で補正量を更新して返す。
    ///
    /// 返す値は ±[`MAX_CORRECTION_PPM`] 以内で、前回からの変化は
    /// `elapsed_seconds` × [`MAX_SLEW_PPM_PER_SECOND`] 以内。`elapsed_seconds` が正の有限値で
    /// なければ何も変えない。
    pub fn update(&mut self, depth_frames: usize, elapsed_seconds: f64) -> f64 {
        if !(elapsed_seconds.is_finite() && elapsed_seconds > 0.0) {
            return self.correction_ppm;
        }
        // queue 深さは ring の容量以下で、u32 に収まる。
        let depth = f64::from(u32::try_from(depth_frames).unwrap_or(u32::MAX));
        let error = depth - self.target_frames;
        self.smoothed_error +=
            (error - self.smoothed_error) * elapsed_seconds / (SMOOTHING_SECONDS + elapsed_seconds);
        self.integral_ppm = (self.integral_ppm
            + INTEGRAL_PPM_PER_FRAME_SECOND * self.smoothed_error * elapsed_seconds)
            .clamp(-MAX_CORRECTION_PPM, MAX_CORRECTION_PPM);
        // 深さが目標より多ければ出力を減らす（負の補正）。
        let wanted = -(PROPORTIONAL_PPM_PER_FRAME * self.smoothed_error + self.integral_ppm);
        let wanted = wanted.clamp(-MAX_CORRECTION_PPM, MAX_CORRECTION_PPM);
        self.correction_ppm = slew_toward(self.correction_ppm, wanted, elapsed_seconds);
        self.correction_ppm
    }
}

/// `current` から `wanted` へ、`elapsed_seconds` の間に [`MAX_SLEW_PPM_PER_SECOND`] で
/// 変えられる分だけ近づけた補正量（ppm）。
pub(crate) fn slew_toward(current: f64, wanted: f64, elapsed_seconds: f64) -> f64 {
    let step = MAX_SLEW_PPM_PER_SECOND * elapsed_seconds;
    current + (wanted - current).clamp(-step, step)
}

#[cfg(test)]
mod tests {
    use super::{DriftController, MAX_CORRECTION_PPM, MAX_SLEW_PPM_PER_SECOND};

    #[test]
    fn direction_opposes_the_depth_error() {
        for (depth, sign) in [(1_000, -1.0), (0, 1.0)] {
            let mut controller = DriftController::new(512);
            for _ in 0..100 {
                controller.update(depth, 0.1);
            }
            assert!(
                controller.correction_ppm() * sign > 0.0,
                "深さ {depth} の補正の向き: {}",
                controller.correction_ppm()
            );
        }
    }

    #[test]
    fn correction_is_clamped_and_changes_slowly() {
        let mut controller = DriftController::new(512);
        let mut previous = 0.0;
        for _ in 0..10_000 {
            let ppm = controller.update(4_096, 0.01);
            assert!(
                (ppm - previous).abs() <= MAX_SLEW_PPM_PER_SECOND * 0.01 + 1e-9,
                "変化: {previous} -> {ppm}"
            );
            assert!(ppm.abs() <= MAX_CORRECTION_PPM, "上限: {ppm}");
            previous = ppm;
        }
        assert!(
            (previous + MAX_CORRECTION_PPM).abs() < 1e-9,
            "下限に達する: {previous}"
        );
    }

    #[test]
    fn invalid_elapsed_time_changes_nothing() {
        let mut controller = DriftController::new(512);
        for elapsed in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(
                controller.update(4_096, elapsed).abs() < f64::EPSILON,
                "{elapsed} 秒では変えない"
            );
        }
    }
}
