//! CPU、メモリ、buffer、リアルタイム headroom の記録（Issue #103、e07-release-quality の
//! resource-soak）。
//!
//! 制御側だけで使う。process の常駐メモリと CPU 時間は `ps` で読むので、RT の経路は変えない。
//! `ps` の起動は callback と DSP worker の外の thread で行う。

use std::fmt::Write as _;
use std::time::Duration;

use spatial_dsp::bench::env;

use crate::SAMPLE_RATE_HZ;
use crate::measure::{Range, dropouts_between};
use crate::session::{LiveState, Metrics};

/// process の使用量の 1 回の読み取り。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// 常駐メモリ（KiB）。
    pub rss_kib: u64,
    /// 開始からの CPU 時間の累計（全 thread）。
    pub cpu_time: Duration,
}

/// `[[dd-]hh:]mm:ss[.ff]` の形の CPU 時間。Linux と macOS の `ps` の書き方を読む。
fn parse_cpu_time(text: &str) -> Option<Duration> {
    let (days, clock) = match text.split_once('-') {
        Some((days, clock)) => (days.parse::<u32>().ok()?, clock),
        None => (0, text),
    };
    let mut seconds = f64::from(days) * 24.0;
    let mut fields = clock.split(':').peekable();
    while let Some(field) = fields.next() {
        let value: f64 = field.parse().ok()?;
        // 後ろに field が続くあいだは 60 倍して下の単位にする。
        seconds += value;
        if fields.peek().is_some() {
            seconds *= 60.0;
        }
    }
    Duration::try_from_secs_f64(seconds).ok()
}

/// `ps -o rss= -o time=` の出力を読む。
#[must_use]
pub fn parse_ps(text: &str) -> Option<Usage> {
    let mut fields = text.split_whitespace();
    let rss_kib = fields.next()?.parse().ok()?;
    let cpu_time = parse_cpu_time(fields.next()?)?;
    fields
        .next()
        .is_none()
        .then_some(Usage { rss_kib, cpu_time })
}

/// この process の使用量を読む。子 process を起こすので、RT の thread から呼ばない。
///
/// # Errors
/// `ps` を実行できないか、出力を読めないとき。
pub fn read_usage() -> Result<Usage, String> {
    let pid = std::process::id().to_string();
    let text = env::run_command("ps", &["-o", "rss=", "-o", "time=", "-p", &pid])?;
    parse_ps(&text).ok_or_else(|| format!("ps の出力を読めない: {text}"))
}

/// 記録に書く、機械と条件。
#[derive(Debug, Clone, PartialEq)]
pub struct Environment {
    /// OS と版。
    pub os: String,
    /// CPU の型番と論理 core の数。
    pub cpu: String,
    /// 物理メモリ。
    pub ram: String,
    /// 入力の機器。
    pub input_device: String,
    /// 出力の機器。
    pub output_device: String,
    /// commit。
    pub commit: String,
}

impl Environment {
    /// この機械の情報を集める。取れない項目には理由を書く。
    #[must_use]
    pub fn collect(input_device: &str, output_device: &str) -> Self {
        let reason = |e: String| format!("取得できない（{e}）");
        let cores = std::thread::available_parallelism().map_or(0, std::num::NonZeroUsize::get);
        Self {
            os: env::os_description().unwrap_or_else(reason),
            cpu: format!(
                "{}、論理 {cores} core",
                env::cpu_model().unwrap_or_else(reason)
            ),
            ram: env::ram_total_kib().map_or_else(reason, |kib| format!("{} MiB", kib / 1024)),
            input_device: input_device.to_owned(),
            output_device: output_device.to_owned(),
            commit: env::commit().unwrap_or_else(reason),
        }
    }
}

/// ある時刻の使用量と経路の観測値。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// 開始からの時間。
    pub elapsed: Duration,
    /// process の使用量。
    pub usage: Usage,
    /// 経路の観測値。
    pub metrics: Metrics,
}

/// warm-up の後の資源の使い方。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResourceSummary {
    /// 集計した区間の長さ。
    pub span: Duration,
    /// 区間の CPU 時間を経過時間で割った値（%）。1 core を使い切ると 100。
    pub cpu_percent: f64,
    /// 区間の最初の常駐メモリ（KiB）。
    pub rss_first_kib: u64,
    /// 区間の最後の常駐メモリ（KiB）。
    pub rss_last_kib: u64,
    /// 区間の最大の常駐メモリ（KiB）。
    pub rss_peak_kib: u64,
    /// 入力側の ring の queue 深さ（frames）の範囲。
    pub input_depth: Range,
    /// 出力側の ring の queue 深さ（frames）の範囲。
    pub output_depth: Range,
    /// 区間の overflow と underflow の回数の合計。
    pub dropouts: u64,
    /// 開始からの 1 block の処理時間の最大値。
    pub worst_block_time: Duration,
}

/// frames 数を `f64` にする。queue の深さと block 長に使う。
fn frames(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

impl ResourceSummary {
    /// `warm_up` 以後の sample を集計する。2 個に満たなければ `None`。
    #[must_use]
    pub fn after(samples: &[Sample], warm_up: Duration) -> Option<Self> {
        let start = samples.iter().position(|s| s.elapsed >= warm_up)?;
        let window = &samples[start..];
        let (first, last) = (window.first()?, window.last()?);
        let span = last.elapsed.checked_sub(first.elapsed)?;
        if span.is_zero() {
            return None;
        }
        let cpu = last.usage.cpu_time.saturating_sub(first.usage.cpu_time);
        let (mut input_depth, mut output_depth) = (None, None);
        for sample in window {
            input_depth = Some(Range::including(
                input_depth,
                frames(sample.metrics.input_depth),
            ));
            output_depth = Some(Range::including(
                output_depth,
                frames(sample.metrics.output_depth),
            ));
        }
        Some(Self {
            span,
            cpu_percent: 100.0 * cpu.as_secs_f64() / span.as_secs_f64(),
            rss_first_kib: first.usage.rss_kib,
            rss_last_kib: last.usage.rss_kib,
            rss_peak_kib: window.iter().map(|s| s.usage.rss_kib).max()?,
            input_depth: input_depth?,
            output_depth: output_depth?,
            dropouts: dropouts_between(&first.metrics, &last.metrics),
            worst_block_time: last.metrics.worst_block_time,
        })
    }

    /// 1 block の時間に対する、最悪の block の余裕。`1 - 最悪値 / block の時間`。超えると負。
    #[must_use]
    pub fn headroom(&self, block_frames: usize) -> f64 {
        let budget = frames(block_frames) / f64::from(SAMPLE_RATE_HZ);
        1.0 - self.worst_block_time.as_secs_f64() / budget
    }

    /// 機械と条件を付けた Markdown。
    #[must_use]
    pub fn to_markdown(&self, environment: &Environment, block_frames: usize) -> String {
        let Environment {
            os,
            cpu,
            ram,
            input_device,
            output_device,
            commit,
        } = environment;
        let mut out = String::from("| 項目 | 値 |\n| --- | --- |\n");
        let mut row = |name: &str, value: String| {
            // String への書き込みは失敗しない。
            let _ = writeln!(out, "| {name} | {value} |");
        };
        row("OS", os.clone());
        row("CPU", cpu.clone());
        row("RAM", ram.clone());
        row("入力の機器", input_device.clone());
        row("出力の機器", output_device.clone());
        row("commit", commit.clone());
        row("block", format!("{block_frames} frames"));
        row("集計した区間", format!("{:.0} 秒", self.span.as_secs_f64()));
        row(
            "CPU 使用率（1 core = 100%）",
            format!("{:.1}%", self.cpu_percent),
        );
        row(
            "RSS（最初 / 最後 / 最大）",
            format!(
                "{} / {} / {} KiB",
                self.rss_first_kib, self.rss_last_kib, self.rss_peak_kib
            ),
        );
        row(
            "入力 / 出力の queue 深さ",
            format!(
                "{}-{} / {}-{} frames",
                self.input_depth.min,
                self.input_depth.max,
                self.output_depth.min,
                self.output_depth.max
            ),
        );
        row("区間の overflow + underflow", self.dropouts.to_string());
        row(
            "最悪 block 時間 / headroom",
            format!(
                "{:.3} ms / {:.1}%",
                self.worst_block_time.as_secs_f64() * 1e3,
                100.0 * self.headroom(block_frames)
            ),
        );
        out
    }
}

/// 合否を判定する soak の長さ（#14、e07-release-quality の resource-soak）。
pub const SOAK_DURATION: Duration = Duration::from_hours(1);
/// RSS の増加を測り始める時点。
pub const RSS_WARM_UP: Duration = Duration::from_mins(5);
/// [`RSS_WARM_UP`] から終了までの RSS の増加の上限（20MiB）。
pub const RSS_GROWTH_LIMIT_KIB: u64 = 20 * 1024;
/// 記録に RSS の推移を書く間隔。
const RSS_TREND_INTERVAL: Duration = Duration::from_mins(5);

/// [`RSS_WARM_UP`] からの常駐メモリ。終了時の増加は残った分、最大の増加との差は
/// 一時的に増えて戻った分。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RssGrowth {
    /// 起点の常駐メモリ（KiB）。
    pub baseline_kib: u64,
    /// 終了時の常駐メモリ（KiB）。
    pub end_kib: u64,
    /// 起点から終了までの最大の常駐メモリ（KiB）。
    pub peak_kib: u64,
}

impl RssGrowth {
    /// 起点から終了時までの増加（KiB）。減っていれば 0。
    #[must_use]
    pub const fn retained_kib(self) -> u64 {
        self.end_kib.saturating_sub(self.baseline_kib)
    }

    /// 最大値のうち、終了までに戻った分（KiB）。
    #[must_use]
    pub const fn transient_kib(self) -> u64 {
        let end = if self.end_kib > self.baseline_kib {
            self.end_kib
        } else {
            self.baseline_kib
        };
        self.peak_kib.saturating_sub(end)
    }
}

/// soak が満たさなかった条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoakFailure {
    /// 終了時に Running でない。
    Stopped,
    /// warm-up の後にドロップアウトがある。
    Dropouts,
    /// RSS の増加が上限を超える。
    RssGrowth,
}

/// soak の判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judgement {
    /// 長さが足り、条件をすべて満たす。
    Pass,
    /// 満たさない条件がある。
    Fail(Vec<SoakFailure>),
    /// 失敗はないが、合否を判定できる長さがない。
    NotJudged,
}

/// soak の 1 回の結果。クラッシュはこの型では分からないので、終了コードと OS の記録で確かめる。
#[derive(Debug, Clone, PartialEq)]
pub struct SoakResult {
    /// 実行した時間。
    pub elapsed: Duration,
    /// 停止を指示する直前の状態。
    pub state: LiveState,
    /// ドロップアウトを数え始める時点。
    pub dropout_warm_up: Duration,
    /// 開始からの読み取り。時刻の順。
    pub samples: Vec<Sample>,
}

impl SoakResult {
    /// warm-up の後のドロップアウト。warm-up より後まで続かなければ `None`。
    #[must_use]
    pub fn dropouts(&self) -> Option<u64> {
        let first = self
            .samples
            .iter()
            .find(|s| s.elapsed >= self.dropout_warm_up)?;
        Some(dropouts_between(
            &first.metrics,
            &self.samples.last()?.metrics,
        ))
    }

    /// [`RSS_WARM_UP`] からの RSS。起点より後の読み取りがなければ `None`。
    #[must_use]
    pub fn rss_growth(&self) -> Option<RssGrowth> {
        let start = self.samples.iter().position(|s| s.elapsed >= RSS_WARM_UP)?;
        let window = &self.samples[start..];
        if window.len() < 2 {
            return None;
        }
        Some(RssGrowth {
            baseline_kib: window.first()?.usage.rss_kib,
            end_kib: window.last()?.usage.rss_kib,
            peak_kib: window.iter().map(|s| s.usage.rss_kib).max()?,
        })
    }

    /// 合否。短い実行でも、停止、ドロップアウト、RSS の超過は失敗にする。
    #[must_use]
    pub fn judge(&self) -> Judgement {
        let (dropouts, rss) = (self.dropouts(), self.rss_growth());
        let failures: Vec<SoakFailure> = [
            (self.state != LiveState::Running, SoakFailure::Stopped),
            (dropouts.is_some_and(|n| n > 0), SoakFailure::Dropouts),
            (
                rss.is_some_and(|r| r.retained_kib() > RSS_GROWTH_LIMIT_KIB),
                SoakFailure::RssGrowth,
            ),
        ]
        .into_iter()
        .filter_map(|(failed, failure)| failed.then_some(failure))
        .collect();
        if !failures.is_empty() {
            Judgement::Fail(failures)
        } else if self.elapsed >= SOAK_DURATION && dropouts.is_some() && rss.is_some() {
            Judgement::Pass
        } else {
            Judgement::NotJudged
        }
    }

    /// 判定と RSS の推移の Markdown。
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::from("| 項目 | 値 |\n| --- | --- |\n");
        // String への書き込みは失敗しない。
        let _ = writeln!(
            out,
            "| 実行した時間 | {:.0} 秒 |",
            self.elapsed.as_secs_f64()
        );
        let _ = writeln!(out, "| 終了時の状態 | {:?} |", self.state);
        let dropouts = self
            .dropouts()
            .map_or_else(|| "未測定".to_owned(), |n| n.to_string());
        let _ = writeln!(
            out,
            "| {:.0} 秒より後のドロップアウト | {dropouts} |",
            self.dropout_warm_up.as_secs_f64()
        );
        let rss = self.rss_growth().map_or_else(
            || "未測定".to_owned(),
            |r| {
                format!(
                    "起点 {} / 終了 {} / 最大 {} KiB、残った増加 {} KiB、戻った増加 {} KiB",
                    r.baseline_kib,
                    r.end_kib,
                    r.peak_kib,
                    r.retained_kib(),
                    r.transient_kib()
                )
            },
        );
        let _ = writeln!(out, "| 5 分からの RSS | {rss} |");
        let judgement = match self.judge() {
            Judgement::Pass => "合格（クラッシュは別に確かめる）".to_owned(),
            Judgement::Fail(failures) => format!("不合格 {failures:?}"),
            Judgement::NotJudged => "未判定（60 分に満たない）".to_owned(),
        };
        let _ = writeln!(out, "| 判定 | {judgement} |");
        out.push_str("\n| 経過 秒 | RSS KiB |\n| --- | --- |\n");
        let mut next = Duration::ZERO;
        let last = self.samples.len().saturating_sub(1);
        for (index, sample) in self.samples.iter().enumerate() {
            if sample.elapsed >= next || index == last {
                let _ = writeln!(
                    out,
                    "| {:.0} | {} |",
                    sample.elapsed.as_secs_f64(),
                    sample.usage.rss_kib
                );
                while next <= sample.elapsed {
                    next += RSS_TREND_INTERVAL;
                }
            }
        }
        out
    }
}
