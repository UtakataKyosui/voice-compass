//! E2E 遅延と長時間試験の測定（Issue #68）。DSP 単体の計測（#22）とは別。
//!
//! 出力をケーブルで入力へ戻して測る。出力の callback でクリックを 1 回足すと、入力に 1 回目が
//! 届き、それがライブ経路（入力 → ring → DSP worker → ring → 出力）とケーブルを一周して 2 回目が
//! 届く。2 回の間隔が、入力から出力までの E2E 遅延（ケーブルを含む）になる。経路の RT の処理は
//! 変えず、[`ProbeBackend`] が backend の callback の前後で観測と注入だけをする。

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use audio_core::limit_sample_peak;
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::SAMPLE_RATE_HZ;
use crate::backend::{
    AudioBackend, ErrorCallback, InputCallback, InputSamples, OutputCallback, OutputSamples,
    StreamHandle,
};
use crate::convert::{DeviceSample, SinkSample};
use crate::device::{DeviceInfo, InputChannel, StreamSpec};
use crate::error::LiveError;
use crate::ring::RingStats;
use crate::session::Metrics;

/// 目標の p95（ms）。有線の機器が対象で、Bluetooth は合否に使わない。
pub const LATENCY_TARGET_P95_MS: f64 = 30.0;

/// 判定に必要な測定の回数。
pub const REQUIRED_MEASUREMENTS: usize = 100;

/// 出力に足すクリックの振幅。
const CLICK_AMPLITUDE: f32 = 0.5;

/// 1 回目の直後の響きを 2 回目と数えない長さ（4ms）。経路の遅延（ring の蓄積 512 frames と
/// block）より短い。
const REFRACTORY_FRAMES: u64 = 192;

/// 次のクリックの前に必要な無音（0.5 秒）。
const QUIET_FRAMES: u64 = 24_000;

/// 2 回目を待つ上限（1 秒）。
const TIMEOUT_FRAMES: u64 = 48_000;

/// 結果の queue の容量。制御側は 1 件ごとより短い間隔で取り出す。
const RESULT_CAPACITY: usize = 64;

/// 注入の依頼と、取れなかった回数。
#[derive(Debug, Default)]
struct Shared {
    click: AtomicBool,
    misses: AtomicU64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// 無音が続くのを待っている。
    Quiet { silent: u64 },
    /// クリックを依頼して、1 回目を待っている。
    First { waited: u64 },
    /// 2 回目を待っている。
    Second { since: u64 },
}

/// 入力の frame を順に見て、2 回の到達の間隔を求める。確保しない。
struct Detector {
    threshold: f32,
    phase: Phase,
    shared: Arc<Shared>,
    results: HeapProd<u64>,
}

impl Detector {
    fn observe(&mut self, sample: f32) {
        let heard = sample.abs() >= self.threshold;
        self.phase = match self.phase {
            Phase::Quiet { .. } if heard => Phase::Quiet { silent: 0 },
            Phase::Quiet { silent } if silent >= QUIET_FRAMES => {
                self.shared.click.store(true, Ordering::Release);
                Phase::First { waited: 0 }
            }
            Phase::Quiet { silent } => Phase::Quiet { silent: silent + 1 },
            Phase::First { .. } if heard => Phase::Second { since: 0 },
            Phase::Second { since } if heard && since >= REFRACTORY_FRAMES => {
                // 満杯なら捨てる。制御側が取り出していない。
                let _ = self.results.try_push(since + 1);
                Phase::Quiet { silent: 0 }
            }
            Phase::First { waited: n } | Phase::Second { since: n } if n >= TIMEOUT_FRAMES => {
                self.shared.misses.fetch_add(1, Ordering::Relaxed);
                Phase::Quiet { silent: 0 }
            }
            Phase::First { waited } => Phase::First { waited: waited + 1 },
            Phase::Second { since } => Phase::Second { since: since + 1 },
        };
    }
}

/// 測定の結果の受け口。
pub struct Probe {
    results: HeapCons<u64>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Probe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Probe").finish_non_exhaustive()
    }
}

impl Probe {
    /// 届いた測定値（frames）を `into` に足す。
    pub fn drain_into(&mut self, into: &mut Vec<u64>) {
        into.extend(std::iter::from_fn(|| self.results.try_pop()));
    }

    /// 2 回の到達がそろわなかった回数。
    #[must_use]
    pub fn misses(&self) -> u64 {
        self.shared.misses.load(Ordering::Relaxed)
    }
}

/// 測定のために backend を包む。stream は 1 回だけ開ける（測定の 1 条件につき 1 つ作る）。
pub struct ProbeBackend<B> {
    inner: B,
    channel: InputChannel,
    shared: Arc<Shared>,
    detector: std::cell::RefCell<Option<Detector>>,
}

impl<B> std::fmt::Debug for ProbeBackend<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProbeBackend").finish_non_exhaustive()
    }
}

impl<B: AudioBackend> ProbeBackend<B> {
    /// `threshold` 以上の入力を到達とみなして包む。`channel` は経路が使う入力 ch。
    pub fn new(inner: B, channel: InputChannel, threshold: f32) -> (Self, Probe) {
        let (producer, consumer) = HeapRb::new(RESULT_CAPACITY).split();
        let shared = Arc::new(Shared::default());
        let detector = Detector {
            threshold,
            phase: Phase::Quiet { silent: 0 },
            shared: Arc::clone(&shared),
            results: producer,
        };
        (
            Self {
                inner,
                channel,
                shared: Arc::clone(&shared),
                detector: std::cell::RefCell::new(Some(detector)),
            },
            Probe {
                results: consumer,
                shared,
            },
        )
    }

    /// 包んだ backend。
    pub fn inner(&self) -> &B {
        &self.inner
    }
}

fn observe_channel<T: DeviceSample>(
    detector: &mut Detector,
    data: &[T],
    channels: usize,
    index: usize,
) {
    for frame in data.chunks_exact(channels) {
        detector.observe(frame[index].to_internal());
    }
}

/// 出力の先頭の frame にクリックを足し、peak 制限の範囲に収める。
fn add_click<T: SinkSample + DeviceSample>(data: &mut [T]) {
    for slot in data.iter_mut().take(2) {
        let mut value = [slot.to_internal() + CLICK_AMPLITUDE];
        // 制限した数は使わない。
        let _ = limit_sample_peak(&mut value);
        *slot = T::from_internal(value[0]);
    }
}

impl<B: AudioBackend> AudioBackend for ProbeBackend<B> {
    fn devices(&self) -> Result<Vec<DeviceInfo>, LiveError> {
        self.inner.devices()
    }

    fn open_input(
        &self,
        device_id: &str,
        spec: StreamSpec,
        mut data: InputCallback,
        error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError> {
        let mut detector = self
            .detector
            .borrow_mut()
            .take()
            .ok_or(LiveError::InvalidState)?;
        let channels = usize::from(spec.channels);
        let index = usize::from(self.channel.number() - 1).min(channels.saturating_sub(1));
        self.inner.open_input(
            device_id,
            spec,
            Box::new(move |samples| {
                match samples {
                    InputSamples::F32(s) => observe_channel(&mut detector, s, channels, index),
                    InputSamples::I16(s) => observe_channel(&mut detector, s, channels, index),
                    InputSamples::U16(s) => observe_channel(&mut detector, s, channels, index),
                }
                data(samples);
            }),
            error,
        )
    }

    fn open_output(
        &self,
        device_id: &str,
        spec: StreamSpec,
        mut data: OutputCallback,
        error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError> {
        let shared = Arc::clone(&self.shared);
        self.inner.open_output(
            device_id,
            spec,
            Box::new(move |samples| {
                let click = shared.click.swap(false, Ordering::AcqRel);
                match samples {
                    OutputSamples::F32(s) => {
                        data(OutputSamples::F32(&mut *s));
                        if click {
                            add_click(s);
                        }
                    }
                    OutputSamples::I16(s) => {
                        data(OutputSamples::I16(&mut *s));
                        if click {
                            add_click(s);
                        }
                    }
                    OutputSamples::U16(s) => {
                        data(OutputSamples::U16(&mut *s));
                        if click {
                            add_click(s);
                        }
                    }
                }
            }),
            error,
        )
    }
}

/// 遅延の分布（ms）。百分位は nearest-rank。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatencyStats {
    /// 測定の回数。
    pub count: usize,
    /// 中央値。
    pub p50_ms: f64,
    /// 95 パーセンタイル。
    pub p95_ms: f64,
    /// 最大。
    pub max_ms: f64,
}

/// frames を ms にする。
fn frames_to_ms(frames: u64) -> f64 {
    f64::from(u32::try_from(frames).unwrap_or(u32::MAX)) * 1_000.0 / f64::from(SAMPLE_RATE_HZ)
}

impl LatencyStats {
    /// 測定値（frames）から作る。空なら `None`。
    #[must_use]
    pub fn from_frames(frames: &[u64]) -> Option<Self> {
        let mut sorted = frames.to_vec();
        sorted.sort_unstable();
        let at = |percent: usize| sorted[(sorted.len() * percent).div_ceil(100) - 1];
        sorted.last().map(|&max| Self {
            count: sorted.len(),
            p50_ms: frames_to_ms(at(50)),
            p95_ms: frames_to_ms(at(95)),
            max_ms: frames_to_ms(max),
        })
    }

    /// 30ms の目標の判定。回数が足りなければ `None`。
    #[must_use]
    pub fn meets_target(&self) -> Option<bool> {
        (self.count >= REQUIRED_MEASUREMENTS).then_some(self.p95_ms <= LATENCY_TARGET_P95_MS)
    }
}

/// 値の最小と最大。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Range {
    /// 最小。
    pub min: f64,
    /// 最大。
    pub max: f64,
}

impl Range {
    /// `value` を含むように広げる。`None` からは 1 点になる。
    #[must_use]
    pub fn including(range: Option<Self>, value: f64) -> Self {
        range.map_or(
            Self {
                min: value,
                max: value,
            },
            |r| Self {
                min: r.min.min(value),
                max: r.max.max(value),
            },
        )
    }
}

/// 1 つの block 長の測定の条件と結果。
#[derive(Debug, Clone, PartialEq)]
pub struct LatencyRun {
    /// block 長（frames）。
    pub block_frames: usize,
    /// 分布。
    pub stats: Option<LatencyStats>,
    /// 2 回の到達がそろわなかった回数。
    pub misses: u64,
    /// 入力側の ring の実際の queue 深さ（frames）の範囲。
    pub input_depth: Range,
    /// 出力側の ring の実際の queue 深さ（frames）の範囲。
    pub output_depth: Range,
    /// 補正量（ppm）の範囲。
    pub correction_ppm: Range,
    /// 入力側の ring の異常。
    pub input_ring: RingStats,
    /// 出力側の ring の異常。
    pub output_ring: RingStats,
}

/// E2E 遅延の測定の報告。
#[derive(Debug, Clone, PartialEq)]
pub struct LatencyReport {
    /// 入力の機器。
    pub input_device: String,
    /// 出力の機器。
    pub output_device: String,
    /// OS と版。
    pub os: String,
    /// block 長ごとの結果。
    pub runs: Vec<LatencyRun>,
}

impl LatencyReport {
    /// Markdown にする。
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = format!(
            "## E2E 遅延の測定\n\n- 入力: {}\n- 出力: {}\n- OS: {}\n- サンプルレート: {SAMPLE_RATE_HZ}Hz\n\n",
            self.input_device, self.output_device, self.os
        );
        out.push_str(
            "| block | 回数 | 失敗 | p50 ms | p95 ms | max ms | 入力 queue | 出力 queue | 補正 ppm | overflow 入/出 | underflow 入/出 |\n",
        );
        out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
        for run in &self.runs {
            let stats = run.stats.map_or_else(
                || "0 | {} | - | - | -".replace("{}", &run.misses.to_string()),
                |s| {
                    format!(
                        "{} | {} | {:.2} | {:.2} | {:.2}",
                        s.count, run.misses, s.p50_ms, s.p95_ms, s.max_ms
                    )
                },
            );
            // String への書き込みは失敗しない。
            let _ = writeln!(
                out,
                "| {} | {stats} | {}-{} | {}-{} | {:.0}〜{:.0} | {}/{} | {}/{} |",
                run.block_frames,
                run.input_depth.min,
                run.input_depth.max,
                run.output_depth.min,
                run.output_depth.max,
                run.correction_ppm.min,
                run.correction_ppm.max,
                run.input_ring.overflow_events,
                run.output_ring.overflow_events,
                run.input_ring.underflow_events,
                run.output_ring.underflow_events,
            );
        }
        out.push_str("\n### p95 30ms の判定（有線の機器）\n\n");
        for run in &self.runs {
            let verdict = match run.stats.and_then(|s| s.meets_target()) {
                Some(true) => "達成",
                Some(false) => "未達。原因を記録し、ADR か改善まで Gate C を保留する",
                None => "判定できない（100 回に満たない）",
            };
            let _ = writeln!(out, "- block {}: {verdict}", run.block_frames);
        }
        out
    }
}

/// warm-up の後のドロップアウト（overflow と underflow の回数の合計）。
#[must_use]
pub fn dropouts_between(warm_up: &Metrics, end: &Metrics) -> u64 {
    let count = |m: &Metrics| {
        m.input_ring.overflow_events
            + m.input_ring.underflow_events
            + m.output_ring.overflow_events
            + m.output_ring.underflow_events
    };
    count(end).saturating_sub(count(warm_up))
}
