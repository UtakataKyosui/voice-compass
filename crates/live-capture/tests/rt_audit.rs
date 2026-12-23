//! 録音の開始、停止、queue overrun の間も、DSP worker と callback が確保と解放をしないことを、
//! 確保を数える allocator で確かめる（Issue #99。方法は `live-audio` の `rt_audit` と同じ）。

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use audio_core::{AudioError, AudioProcessor, FlushResult, Params, Timing};
use common::{backend, config, stalled, wait_until};
use live_audio::fake::{FakeBackend, PanProcessor};
use live_audio::{
    InputSamples, LiveSession, LiveState, OutputSamples, OutputTap, ProcessorFactory, ThreadRunner,
};
use live_capture::Recorder;
use live_record::{FailureCause, RecordOptions};

/// 監視中の thread が行った確保と解放の回数。
static VIOLATIONS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    // thread の終了中は監視しない。
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        VIOLATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

struct Counting;

// SAFETY: 数えるだけで、確保と解放はすべて同じ引数で System へ渡す。
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note();
        // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
        unsafe { System.realloc(pointer, layout, size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        note();
        // SAFETY: 呼び出し側の契約をそのまま引き継ぐ。
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// 呼び出しを監視して実行する。
fn audited<T>(run: impl FnOnce() -> T) -> T {
    ARMED.with(|armed| armed.set(true));
    let result = run();
    ARMED.with(|armed| armed.set(false));
    result
}

/// 最初の block から、呼んだ thread（worker）を監視する。
#[derive(Default)]
struct Watched(PanProcessor);

impl AudioProcessor for Watched {
    fn timing(&self) -> Timing {
        self.0.timing()
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        self.0.prepare(sample_rate, block_frames)
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        ARMED.with(|armed| armed.set(true));
        self.0.process(mono, left, right, params)
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        self.0.flush(left, right)
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.0.reset()
    }
}

/// わざと確保する受け口。監視が worker の受け口に効くことを確かめる。
struct Allocates;

impl OutputTap for Allocates {
    fn push(&mut self, _left: &[f32], _right: &[f32]) {
        drop(std::hint::black_box(Box::new(1_u8)));
    }
}

type Session = LiveSession<FakeBackend, ThreadRunner, Watched>;

/// 入力と出力の callback を監視しながら、worker が `count` block 進むまで回す。入力側の ring を
/// あふれさせず、出力側の ring を不足させないように呼ぶ（どちらも続くと Faulted になる）。
fn run_blocks(session: &mut Session, count: u64) {
    let input = [0.5_f32; 480];
    let mut output = [0.0_f32; 2 * 480];
    let target = session.metrics().blocks + count;
    wait_until("block の処理", || {
        if session.metrics().input_depth < 1_024 {
            audited(|| session.backend().feed_input(InputSamples::F32(&input)));
        }
        if session.metrics().output_depth >= 480 {
            audited(|| {
                session
                    .backend()
                    .drain_output(OutputSamples::F32(&mut output))
            });
        }
        assert_eq!(
            session.poll(Duration::ZERO),
            LiveState::Running,
            "止まらない"
        );
        session.metrics().blocks >= target
    });
}

#[test]
fn recording_keeps_the_worker_and_the_callbacks_allocation_free() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factory: ProcessorFactory<Watched> = Arc::new(Watched::default);
    let mut session = LiveSession::new(backend(), ThreadRunner, factory);
    session.start(&config()).expect("開始");
    wait_until("Running", || {
        // 入力側の ring があふれない分だけ入力する。
        if session.metrics().input_depth < 2_048 {
            audited(|| session.backend().feed_input(InputSamples::F32(&[0.5; 480])));
        }
        session.poll(Duration::ZERO) == LiveState::Running
    });
    session.unmute().expect("Running");

    let probe = session
        .attach_tap(Box::new(Allocates), |_| {})
        .expect("付けられる");
    run_blocks(&mut session, 4);
    session.detach_tap(probe);
    run_blocks(&mut session, 4);
    assert!(
        VIOLATIONS.swap(0, Ordering::Relaxed) > 0,
        "worker の確保を数える"
    );

    let mut recorder = Recorder::new();
    // 開始と停止を繰り返す。
    for index in 0..3 {
        let options = RecordOptions::new(dir.path().join(format!("take{index}.wav")));
        recorder.start(&mut session, &options).expect("始められる");
        run_blocks(&mut session, 8);
        recorder.request_stop(&mut session);
        run_blocks(&mut session, 4);
        let report = recorder.stop(&mut session).expect("録音していた");
        assert_eq!(report.failure, None);
        assert!(report.saved_frames() > 0);
    }

    // writer を止めて queue をあふれさせ、あふれた後も進める。
    let mut options = RecordOptions::new(dir.path().join("overrun.wav"));
    options.queue_frames = NonZeroUsize::new(512).expect("0 でない");
    let (storage, entered, release) = stalled();
    recorder
        .start_with(&mut session, &options, storage)
        .expect("始められる");
    run_blocks(&mut session, 1);
    entered.recv().expect("writer が書き込みで止まる");
    run_blocks(&mut session, 16);
    release.send(()).expect("writer が待っている");
    let report = recorder.stop(&mut session).expect("録音していた");
    assert_eq!(report.failure, Some(FailureCause::QueueOverrun));
    run_blocks(&mut session, 4);

    // 停止の後の worker の後始末は処理ループではないので、止める前に読む。
    assert_eq!(
        VIOLATIONS.load(Ordering::Relaxed),
        0,
        "RT 経路で確保か解放がある"
    );
    session.stop().expect("停止");
}
