//! callback と DSP worker を分ける bounded SPSC ring と、overflow/underflow のカウンタ。
//!
//! 入力側は入力 callback が書き worker が読み、出力側は worker が書き出力 callback が読む。
//! 単位は frame（mono は `f32`、stereo は `[f32; 2]`）。どの操作も待たず、確保もロックもしない。

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::backend::StreamHandle;
use crate::error::LiveError;
use crate::input::MonoSink;
use crate::output::StereoSource;

/// ring の容量の初期値（frames）。実際に溜まっている量（queue 深さ）とは別。
pub const RING_CAPACITY_FRAMES: usize = 4096;

/// 出力 stream を始める前に出力側の ring へ溜める量（frames）。
pub const PREFILL_FRAMES: usize = 512;

/// 連続異常とみなす、不足か超過が続いた操作（callback）の回数。
pub const SUSTAINED_XRUN_CALLBACKS: usize = 10;

/// 連続異常を数える窓（frames）。48kHz の 1 秒。
const SUSTAINED_WINDOW_FRAMES: u64 = 48_000;

/// 直近の操作が続けて失敗したかを調べる。確保しない。
#[derive(Debug, Default, Clone, Copy)]
struct Run {
    /// 続いている失敗の、直近の各回の frames。
    frames: [usize; SUSTAINED_XRUN_CALLBACKS],
    length: usize,
    next: usize,
}

impl Run {
    /// 1 回の操作を記録し、直近 [`SUSTAINED_XRUN_CALLBACKS`] 回がすべて失敗で、その長さの合計が
    /// 1 秒以内なら `true`。
    fn observe(&mut self, frames: usize, missing: usize) -> bool {
        if missing == 0 {
            self.length = 0;
            return false;
        }
        self.frames[self.next] = frames;
        self.next = (self.next + 1) % SUSTAINED_XRUN_CALLBACKS;
        self.length = (self.length + 1).min(SUSTAINED_XRUN_CALLBACKS);
        let total: u64 = self
            .frames
            .iter()
            .map(|&n| u64::try_from(n).unwrap_or(u64::MAX))
            .fold(0, u64::saturating_add);
        self.length == SUSTAINED_XRUN_CALLBACKS && total <= SUSTAINED_WINDOW_FRAMES
    }
}

#[derive(Debug, Default)]
struct Counters {
    overflow_events: AtomicU64,
    overflow_frames: AtomicU64,
    underflow_events: AtomicU64,
    underflow_frames: AtomicU64,
    // 一度立てたら下ろさない。ring は起動のたびに作り直す。
    sustained_overflow: AtomicBool,
    sustained_underflow: AtomicBool,
}

fn count(events: &AtomicU64, frames: &AtomicU64, missing: usize) {
    if missing > 0 {
        events.fetch_add(1, Ordering::Relaxed);
        frames.fetch_add(
            u64::try_from(missing).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }
}

/// overflow と underflow の累計。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RingStats {
    /// frame を捨てた書き込みの回数。
    pub overflow_events: u64,
    /// 捨てた frames。
    pub overflow_frames: u64,
    /// 不足した読み出しの回数。
    pub underflow_events: u64,
    /// ゼロで埋めた frames。
    pub underflow_frames: u64,
}

/// ring の書き込み側。
pub struct FrameProducer<F> {
    inner: HeapProd<F>,
    counters: Arc<Counters>,
    run: Run,
}

/// ring の読み出し側。
pub struct FrameConsumer<F> {
    inner: HeapCons<F>,
    counters: Arc<Counters>,
    run: Run,
}

/// ring の容量、queue 深さ、カウンタを、RT でないスレッドから読む。
pub struct RingMonitor {
    capacity: usize,
    depth: Box<dyn Fn() -> usize + Send + Sync>,
    counters: Arc<Counters>,
}

macro_rules! opaque_debug {
    ($($name:ident$(<$frame:ident>)?),*) => {$(
        impl$(<$frame>)? std::fmt::Debug for $name$(<$frame>)? {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
opaque_debug!(FrameProducer<F>, FrameConsumer<F>, RingMonitor);

/// 容量 `capacity` frames の ring を作る。確保はここでだけ行う。
#[must_use]
pub fn frame_ring<F: Copy + Default + Send + Sync + 'static>(
    capacity: NonZeroUsize,
) -> (FrameProducer<F>, FrameConsumer<F>, RingMonitor) {
    let (producer, consumer) = HeapRb::<F>::new(capacity.get()).split();
    let counters = Arc::new(Counters::default());
    let observer = producer.observe();
    let monitor = RingMonitor {
        capacity: capacity.get(),
        depth: Box::new(move || observer.occupied_len()),
        counters: Arc::clone(&counters),
    };
    (
        FrameProducer {
            inner: producer,
            counters: Arc::clone(&counters),
            run: Run::default(),
        },
        FrameConsumer {
            inner: consumer,
            counters,
            run: Run::default(),
        },
        monitor,
    )
}

impl<F: Copy + Default> FrameProducer<F> {
    /// 空きの分だけ書く。入らない新しい frame は捨てて overflow を数える。
    pub fn push<I: ExactSizeIterator<Item = F>>(&mut self, frames: I) {
        let total = frames.len();
        let written = self.inner.push_iter(frames);
        let dropped = total.saturating_sub(written);
        count(
            &self.counters.overflow_events,
            &self.counters.overflow_frames,
            dropped,
        );
        if self.run.observe(total, dropped) {
            self.counters
                .sustained_overflow
                .store(true, Ordering::Release);
        }
    }

    /// いま溜まっている frames。
    #[must_use]
    pub fn depth(&self) -> usize {
        self.inner.occupied_len()
    }
}

impl<F: Copy + Default> FrameConsumer<F> {
    /// `write` をちょうど `frames` 回呼ぶ。足りない分は無音を渡して underflow を数える。
    pub fn pop_or_silence<W: FnMut(F)>(&mut self, frames: usize, mut write: W) {
        let mut popped = 0;
        for frame in self.inner.pop_iter().take(frames) {
            write(frame);
            popped += 1;
        }
        for _ in popped..frames {
            write(F::default());
        }
        count(
            &self.counters.underflow_events,
            &self.counters.underflow_frames,
            frames - popped,
        );
        if self.run.observe(frames, frames - popped) {
            self.counters
                .sustained_underflow
                .store(true, Ordering::Release);
        }
    }

    /// 読み出しの不足が [`SUSTAINED_XRUN_CALLBACKS`] 回続いた（1 秒以内）。
    #[must_use]
    pub fn sustained_underflow(&self) -> bool {
        self.counters.sustained_underflow.load(Ordering::Acquire)
    }

    /// 溜まっている分を `out` の先頭から読み、読んだ frames を返す。underflow は数えない。
    /// 読み手がまとまる量を待つ側（DSP worker）のための口。
    pub fn pop_available(&mut self, out: &mut [F]) -> usize {
        self.inner.pop_slice(out)
    }

    /// いま溜まっている frames。
    #[must_use]
    pub fn depth(&self) -> usize {
        self.inner.occupied_len()
    }
}

impl MonoSink for FrameProducer<f32> {
    fn push<I: ExactSizeIterator<Item = f32>>(&mut self, frames: I) {
        FrameProducer::push(self, frames);
    }
}

impl StereoSource for FrameConsumer<[f32; 2]> {
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, write: W) {
        self.pop_or_silence(frames, write);
    }
}

impl RingMonitor {
    /// 容量（frames）。
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 書き込みの超過が [`SUSTAINED_XRUN_CALLBACKS`] 回続いた（1 秒以内）。
    #[must_use]
    pub fn sustained_overflow(&self) -> bool {
        self.counters.sustained_overflow.load(Ordering::Acquire)
    }

    /// 読み出しの不足が [`SUSTAINED_XRUN_CALLBACKS`] 回続いた（1 秒以内）。
    #[must_use]
    pub fn sustained_underflow(&self) -> bool {
        self.counters.sustained_underflow.load(Ordering::Acquire)
    }

    /// 実際の queue 深さ（frames）。
    #[must_use]
    pub fn depth(&self) -> usize {
        (self.depth)()
    }

    /// overflow と underflow の累計。
    #[must_use]
    pub fn stats(&self) -> RingStats {
        let load = |value: &AtomicU64| value.load(Ordering::Relaxed);
        RingStats {
            overflow_events: load(&self.counters.overflow_events),
            overflow_frames: load(&self.counters.overflow_frames),
            underflow_events: load(&self.counters.underflow_events),
            underflow_frames: load(&self.counters.underflow_frames),
        }
    }
}

/// 出力の起動前の蓄積の状況。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefill {
    /// まだ [`PREFILL_FRAMES`] に満たず、始めていない。
    Waiting,
    /// 出力を始めた。
    Started,
}

/// 出力側の ring に [`PREFILL_FRAMES`] 以上溜まっていれば、出力 stream を始める。
/// 制御側が `Started` になるまで呼ぶ。
///
/// # Errors
///
/// stream の開始に失敗したとき。
pub fn start_when_prefilled(
    output_ring: &RingMonitor,
    stream: &mut dyn StreamHandle,
) -> Result<Prefill, LiveError> {
    if output_ring.depth() < PREFILL_FRAMES {
        return Ok(Prefill::Waiting);
    }
    stream.start()?;
    Ok(Prefill::Started)
}

#[cfg(test)]
mod tests {
    use super::{Run, SUSTAINED_XRUN_CALLBACKS};

    #[test]
    fn ten_failures_in_a_row_within_one_second_trip() {
        let mut run = Run::default();
        for callback in 1..SUSTAINED_XRUN_CALLBACKS {
            assert!(!run.observe(4_800, 1), "{callback} 回目");
        }
        assert!(run.observe(4_800, 1), "10 回目で、合計はちょうど 1 秒");
    }

    #[test]
    fn a_success_resets_the_run_and_long_callbacks_exceed_the_window() {
        let mut run = Run::default();
        for _ in 0..9 {
            run.observe(128, 1);
        }
        assert!(!run.observe(128, 0));
        for _ in 0..9 {
            assert!(!run.observe(128, 1), "数え直す");
        }
        assert!(run.observe(128, 128));
        let mut slow = Run::default();
        for _ in 0..40 {
            assert!(!slow.observe(4_801, 1), "10 回で 1 秒を超える");
        }
    }
}
