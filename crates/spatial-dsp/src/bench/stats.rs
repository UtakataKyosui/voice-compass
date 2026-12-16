//! 処理時間の統計。いずれも副作用のない純関数で、不正な入力（空、長さ 0 の時間、NaN、
//! 無限大）は黙って丸めずに [`StatsError`] で拒否する。

use core::fmt;
use std::time::Duration;

/// 統計の入力が不正なときのエラー。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsError {
    /// 標本が 0 件（0 block）。
    EmptyInput,
    /// 時間が 0 以下（計測の失敗。clock の分解能不足を含む）。
    ZeroDuration,
    /// NaN または無限大。
    NonFinite,
    /// `block_frames` または `sample_rate` が 0、または範囲外。
    InvalidFormat,
    /// percentile が `1..=10000`（basis points）の範囲外。
    InvalidPercentile,
}

impl fmt::Display for StatsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::EmptyInput => "標本が 0 件",
            Self::ZeroDuration => "時間が 0 以下",
            Self::NonFinite => "NaN または無限大",
            Self::InvalidFormat => "block_frames または sample_rate が不正",
            Self::InvalidPercentile => "percentile が範囲外",
        };
        f.write_str(text)
    }
}

impl std::error::Error for StatsError {}

/// live 準備の基準: 256 frames で p99 が block 予算のこの割合以下であること。
pub const LIVE_P99_BUDGET_RATIO_MAX: f64 = 0.5;
/// offline の目標: RTF がこの値未満であること。
pub const OFFLINE_RTF_MAX: f64 = 1.0;

/// 1 block あたりの処理時間の統計。単位はすべて ns。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockTimingStats {
    /// 標本数（blocks）。
    pub count: usize,
    /// 最小。
    pub min_ns: u64,
    /// 平均。
    pub mean_ns: f64,
    /// 中央値（nearest-rank）。
    pub p50_ns: u64,
    /// 95 percentile（nearest-rank）。
    pub p95_ns: u64,
    /// 99 percentile（nearest-rank）。
    pub p99_ns: u64,
    /// 最大。
    pub max_ns: u64,
}

/// 昇順に並んだ標本の nearest-rank percentile。`basis_points` は 1/100 %（5000 が p50、
/// 9900 が p99、10000 が最大）。`sorted` が昇順であることは呼出し側の責務で、検査しない。
///
/// # Errors
/// 空なら `EmptyInput`、`basis_points` が `1..=10000` の外なら `InvalidPercentile`。
pub fn percentile_nearest_rank(sorted: &[u64], basis_points: u32) -> Result<u64, StatsError> {
    if sorted.is_empty() {
        return Err(StatsError::EmptyInput);
    }
    if basis_points == 0 || basis_points > 10_000 {
        return Err(StatsError::InvalidPercentile);
    }
    let n = u64::try_from(sorted.len()).unwrap_or(u64::MAX);
    // rank は 1 始まり。n >= 1、basis_points >= 1 なので rank >= 1。
    let rank = n
        .saturating_mul(u64::from(basis_points))
        .div_ceil(10_000)
        .clamp(1, n);
    let index = usize::try_from(rank - 1).unwrap_or(sorted.len() - 1);
    sorted.get(index).copied().ok_or(StatsError::EmptyInput)
}

/// block ごとの処理時間（ns）から統計を求める。入力は並べ替えない（内部で複製する）。
///
/// # Errors
/// 空なら `EmptyInput`、0 ns の標本があれば `ZeroDuration`。
pub fn block_timing_stats(durations_ns: &[u64]) -> Result<BlockTimingStats, StatsError> {
    if durations_ns.is_empty() {
        return Err(StatsError::EmptyInput);
    }
    if durations_ns.contains(&0) {
        return Err(StatsError::ZeroDuration);
    }
    let mut sorted = durations_ns.to_vec();
    sorted.sort_unstable();
    let count = sorted.len();
    let total_ns = sorted.iter().fold(0_u64, |a, v| a.saturating_add(*v));
    let count_f = f64::from(u32::try_from(count).map_err(|_| StatsError::InvalidFormat)?);
    Ok(BlockTimingStats {
        count,
        min_ns: sorted.first().copied().ok_or(StatsError::EmptyInput)?,
        mean_ns: Duration::from_nanos(total_ns).as_secs_f64() * 1e9 / count_f,
        p50_ns: percentile_nearest_rank(&sorted, 5_000)?,
        p95_ns: percentile_nearest_rank(&sorted, 9_500)?,
        p99_ns: percentile_nearest_rank(&sorted, 9_900)?,
        max_ns: percentile_nearest_rank(&sorted, 10_000)?,
    })
}

/// block の処理時間の予算（秒）= `block_frames / sample_rate`。
///
/// # Errors
/// どちらかが 0、または `block_frames` が `u32` に収まらないとき `InvalidFormat`。
pub fn block_budget_secs(block_frames: usize, sample_rate: u32) -> Result<f64, StatsError> {
    let frames = u32::try_from(block_frames).map_err(|_| StatsError::InvalidFormat)?;
    if frames == 0 || sample_rate == 0 {
        return Err(StatsError::InvalidFormat);
    }
    Ok(f64::from(frames) / f64::from(sample_rate))
}

/// RTF（real-time factor）= 処理の壁時計時間 / 対象の音声の時間。1 未満なら実時間より速い。
///
/// # Errors
/// どちらかが NaN か無限大なら `NonFinite`、0 以下なら `ZeroDuration`。
pub fn realtime_factor(wall_secs: f64, audio_secs: f64) -> Result<f64, StatsError> {
    if !wall_secs.is_finite() || !audio_secs.is_finite() {
        return Err(StatsError::NonFinite);
    }
    if wall_secs <= 0.0 || audio_secs <= 0.0 {
        return Err(StatsError::ZeroDuration);
    }
    Ok(wall_secs / audio_secs)
}

/// p99 が予算に占める割合（`p99 / budget`）。1 を超えると予算超過。
///
/// # Errors
/// `p99_ns` が 0 なら `ZeroDuration`、`budget_secs` が NaN か無限大なら `NonFinite`、
/// 0 以下なら `ZeroDuration`。
pub fn p99_budget_ratio(p99_ns: u64, budget_secs: f64) -> Result<f64, StatsError> {
    if !budget_secs.is_finite() {
        return Err(StatsError::NonFinite);
    }
    if p99_ns == 0 || budget_secs <= 0.0 {
        return Err(StatsError::ZeroDuration);
    }
    Ok(Duration::from_nanos(p99_ns).as_secs_f64() / budget_secs)
}

/// headroom = `1 - p99 / budget`。負なら p99 が予算を超えている。
///
/// # Errors
/// [`p99_budget_ratio`] と同じ。
pub fn headroom(p99_ns: u64, budget_secs: f64) -> Result<f64, StatsError> {
    p99_budget_ratio(p99_ns, budget_secs).map(|ratio| 1.0 - ratio)
}

/// 予算を超えた block の数（厳密に予算より長いもの）。
///
/// # Errors
/// `budget_secs` が NaN、無限大、0 以下、または `Duration` に収まらないとき。
pub fn count_over_budget(durations_ns: &[u64], budget_secs: f64) -> Result<usize, StatsError> {
    if !budget_secs.is_finite() {
        return Err(StatsError::NonFinite);
    }
    if budget_secs <= 0.0 {
        return Err(StatsError::ZeroDuration);
    }
    let budget = Duration::try_from_secs_f64(budget_secs).map_err(|_| StatsError::InvalidFormat)?;
    Ok(durations_ns
        .iter()
        .filter(|ns| Duration::from_nanos(**ns) > budget)
        .count())
}

/// offline の目標（RTF < 1）を満たすか。RTF が NaN なら満たさない。
#[must_use]
pub fn meets_offline_target(rtf: f64) -> bool {
    rtf.is_finite() && rtf < OFFLINE_RTF_MAX
}

/// live 準備の基準を満たすか。p99 が予算の半分以下で、steady の全 block で予算超過が 0。
/// 基準を適用する block 長（256 frames）の選択は呼出し側の責務。
#[must_use]
pub fn meets_live_criteria(p99_budget_ratio: f64, over_budget_count: usize) -> bool {
    p99_budget_ratio.is_finite()
        && p99_budget_ratio <= LIVE_P99_BUDGET_RATIO_MAX
        && over_budget_count == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn percentile_uses_nearest_rank() {
        let sorted: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile_nearest_rank(&sorted, 5_000), Ok(50), "p50");
        assert_eq!(percentile_nearest_rank(&sorted, 9_500), Ok(95), "p95");
        assert_eq!(percentile_nearest_rank(&sorted, 9_900), Ok(99), "p99");
        assert_eq!(percentile_nearest_rank(&sorted, 10_000), Ok(100), "max");
        assert_eq!(percentile_nearest_rank(&sorted, 1), Ok(1), "下限");
        assert_eq!(percentile_nearest_rank(&[7], 9_900), Ok(7), "標本 1 件");
        assert_eq!(
            percentile_nearest_rank(&[1, 2, 3], 5_000),
            Ok(2),
            "端数は切り上げ"
        );
    }

    #[test]
    fn percentile_rejects_empty_and_bad_rank() {
        assert_eq!(
            percentile_nearest_rank(&[], 5_000),
            Err(StatsError::EmptyInput)
        );
        assert_eq!(
            percentile_nearest_rank(&[1], 0),
            Err(StatsError::InvalidPercentile)
        );
        assert_eq!(
            percentile_nearest_rank(&[1], 10_001),
            Err(StatsError::InvalidPercentile)
        );
    }

    #[test]
    fn block_stats_sort_a_copy_and_summarize() {
        let input = [30_u64, 10, 20, 50, 40];
        let stats = block_timing_stats(&input).expect("正常な標本");
        assert_eq!(input, [30, 10, 20, 50, 40], "入力は並べ替えない");
        assert_eq!(stats.count, 5, "件数");
        assert_eq!(stats.min_ns, 10, "最小");
        assert_eq!(stats.p50_ns, 30, "p50");
        assert_eq!(stats.p99_ns, 50, "p99");
        assert_eq!(stats.max_ns, 50, "最大");
        assert!(close(stats.mean_ns, 30.0), "平均 {}", stats.mean_ns);
    }

    #[test]
    fn block_stats_reject_zero_blocks_and_zero_duration() {
        assert_eq!(
            block_timing_stats(&[]),
            Err(StatsError::EmptyInput),
            "0 block"
        );
        assert_eq!(
            block_timing_stats(&[5, 0, 7]),
            Err(StatsError::ZeroDuration),
            "0 ns"
        );
    }

    #[test]
    fn budgets_match_the_issue_values() {
        let ms = |frames| block_budget_secs(frames, 48_000).expect("正常") * 1e3;
        assert!((ms(128) - 2.667).abs() < 1e-3, "128: {}", ms(128));
        assert!((ms(256) - 5.333).abs() < 1e-3, "256: {}", ms(256));
        assert!((ms(512) - 10.667).abs() < 1e-3, "512: {}", ms(512));
        assert!((ms(1024) - 21.333).abs() < 1e-3, "1024: {}", ms(1024));
    }

    #[test]
    fn budget_rejects_zero_frames_and_zero_rate() {
        assert_eq!(
            block_budget_secs(0, 48_000),
            Err(StatsError::InvalidFormat),
            "0 frames"
        );
        assert_eq!(
            block_budget_secs(256, 0),
            Err(StatsError::InvalidFormat),
            "0 Hz"
        );
    }

    #[test]
    fn rtf_is_wall_over_audio() {
        assert!(
            close(realtime_factor(1.5, 30.0).expect("正常"), 0.05),
            "0.05"
        );
        assert!(
            close(realtime_factor(60.0, 30.0).expect("正常"), 2.0),
            "遅い場合は 1 超"
        );
    }

    #[test]
    fn rtf_rejects_zero_duration_and_nan() {
        assert_eq!(
            realtime_factor(1.0, 0.0),
            Err(StatsError::ZeroDuration),
            "音声 0 秒"
        );
        assert_eq!(
            realtime_factor(0.0, 30.0),
            Err(StatsError::ZeroDuration),
            "壁時計 0 秒"
        );
        assert_eq!(
            realtime_factor(-1.0, 30.0),
            Err(StatsError::ZeroDuration),
            "負"
        );
        assert_eq!(
            realtime_factor(f64::NAN, 30.0),
            Err(StatsError::NonFinite),
            "壁時計 NaN"
        );
        assert_eq!(
            realtime_factor(1.0, f64::NAN),
            Err(StatsError::NonFinite),
            "音声 NaN"
        );
        assert_eq!(
            realtime_factor(f64::INFINITY, 1.0),
            Err(StatsError::NonFinite),
            "無限大"
        );
    }

    #[test]
    fn headroom_is_one_minus_ratio() {
        let budget = block_budget_secs(256, 48_000).expect("正常");
        let p99 = 2_000_000; // 2 ms
        assert!(
            close(headroom(p99, budget).expect("正常"), 1.0 - 0.002 / budget),
            "余裕率"
        );
        assert!(
            headroom(10_000_000, budget).expect("正常") < 0.0,
            "予算超過は負"
        );
    }

    #[test]
    fn headroom_rejects_bad_inputs() {
        assert_eq!(
            headroom(0, 0.005),
            Err(StatsError::ZeroDuration),
            "p99 が 0"
        );
        assert_eq!(headroom(1, 0.0), Err(StatsError::ZeroDuration), "予算 0");
        assert_eq!(
            headroom(1, f64::NAN),
            Err(StatsError::NonFinite),
            "予算 NaN"
        );
    }

    #[test]
    fn over_budget_counts_strictly_longer_blocks() {
        let budget = 0.001; // 1 ms
        let durations = [999_999, 1_000_000, 1_000_001, 5_000_000];
        assert_eq!(
            count_over_budget(&durations, budget),
            Ok(2),
            "予算ちょうどは超過でない"
        );
        assert_eq!(count_over_budget(&[], budget), Ok(0), "空は 0 件");
        assert_eq!(
            count_over_budget(&durations, f64::NAN),
            Err(StatsError::NonFinite),
            "NaN"
        );
        assert_eq!(
            count_over_budget(&durations, 0.0),
            Err(StatsError::ZeroDuration),
            "0"
        );
    }

    #[test]
    fn criteria_follow_the_issue() {
        assert!(meets_offline_target(0.99), "RTF 0.99");
        assert!(!meets_offline_target(1.0), "RTF 1.0 は満たさない");
        assert!(!meets_offline_target(f64::NAN), "NaN は満たさない");
        assert!(meets_live_criteria(0.5, 0), "p99 が予算の 50% ちょうど");
        assert!(!meets_live_criteria(0.51, 0), "50% 超");
        assert!(
            !meets_live_criteria(0.1, 1),
            "予算超過が 1 件でも満たさない"
        );
        assert!(!meets_live_criteria(f64::NAN, 0), "NaN は満たさない");
    }
}
