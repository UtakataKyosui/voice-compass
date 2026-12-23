//! DSP worker と writer thread を分ける bounded SPSC の書き込み側。

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ringbuf::HeapProd;
use ringbuf::traits::{Observer, Producer};

/// 両側で共有する状態。
#[derive(Debug, Default)]
pub(crate) struct Shared {
    /// 制御側が停止を求めた。
    pub(crate) stop: AtomicBool,
    /// ライブ経路の異常で止められた。
    pub(crate) interrupted: AtomicBool,
    /// queue が満杯になった。
    pub(crate) overrun: AtomicBool,
    /// writer が失敗して止まった。
    pub(crate) failed: AtomicBool,
    /// writer が書けた frames。
    pub(crate) written_frames: AtomicU64,
}

/// [`RecordProducer::push`] の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    /// block 全体を queue に積んだ。
    Queued,
    /// queue に入りきらず、録音は失敗した。この block は 1 frame も積んでいない。
    Overrun,
    /// 録音は停止しているか失敗している。何も積んでいない。
    Stopped,
    /// 左右の長さが違う。何も積んでいない。
    LengthMismatch,
}

/// 録音 queue の書き込み側。DSP worker が持つ。
pub struct RecordProducer {
    pub(crate) inner: HeapProd<[f32; 2]>,
    pub(crate) shared: Arc<Shared>,
}

impl fmt::Debug for RecordProducer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordProducer").finish_non_exhaustive()
    }
}

impl RecordProducer {
    /// planar の左右を 1 block 積む。確保、ロック、待ち、IO をしない。
    ///
    /// block が入りきらないときは一部だけを積まず、録音を失敗にする。以後の呼び出しは
    /// 何も積まないので、保存した内容は途切れのない先頭部分になる。
    pub fn push(&mut self, left: &[f32], right: &[f32]) -> PushOutcome {
        if left.len() != right.len() {
            return PushOutcome::LengthMismatch;
        }
        if self.shared.overrun.load(Ordering::Relaxed) {
            return PushOutcome::Overrun;
        }
        if self.shared.stop.load(Ordering::Acquire) || self.shared.failed.load(Ordering::Acquire) {
            return PushOutcome::Stopped;
        }
        if self.inner.vacant_len() < left.len() {
            // Release: writer がこれを見たときには、それまでに積んだ frame も見える。
            self.shared.overrun.store(true, Ordering::Release);
            return PushOutcome::Overrun;
        }
        self.inner
            .push_iter(left.iter().zip(right).map(|(&l, &r)| [l, r]));
        PushOutcome::Queued
    }
}
