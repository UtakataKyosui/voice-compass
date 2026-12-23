//! RT 経路の確保の監査（Issue #69）。global allocator で確保と解放を数える。
//!
//! 数えるのは Rust の allocator を通る確保だけで、SDK などの C の確保は `rt_audit_sdk` が見る。
//! 対象は、実際の DSP worker の thread の処理ループと、入力、出力、error の callback。

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use audio_core::{AudioError, AudioProcessor, FlushResult, Params, Timing};
use live_audio::fake::{FakeBackend, PanProcessor, device, range_48k};
use live_audio::{
    Direction, EqSettings, GainDb, InputSamples, LiveSession, LiveState, OutputSamples,
    PipelineConfig, ProcessorFactory, ReverbWet, SampleType, Settings, StreamErrorKind,
    ThreadRunner,
};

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

/// 最初の block から、呼んだ thread（worker）を監視する。解除はしないので、結果は停止の前に読む。
struct Watched {
    inner: PanProcessor,
    /// 監視が worker の thread に効くことを確かめるための、わざとの確保。
    allocate: bool,
}

impl AudioProcessor for Watched {
    fn timing(&self) -> Timing {
        self.inner.timing()
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        self.inner.prepare(sample_rate, block_frames)
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        ARMED.with(|armed| armed.set(true));
        if self.allocate {
            drop(std::hint::black_box(Box::new(1_u8)));
        }
        self.inner.process(mono, left, right, params)
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        self.inner.flush(left, right)
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.inner.reset()
    }
}

/// 事象を待つ。上限は失敗を打ち切るためだけのもので、合否の基準ではない。
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "{what} が起きない");
        std::thread::yield_now();
    }
}

/// わざと確保する processor を実際の worker の thread で動かし、数えられることを確かめる。
/// 監視の回数は process 全体で 1 つなので、試験は 1 本にまとめて順に行う。
fn worker_allocations_are_detected() {
    let backend = FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ]);
    let factory: ProcessorFactory<Watched> = Arc::new(|| Watched {
        inner: PanProcessor::default(),
        allocate: true,
    });
    let mut session = LiveSession::new(backend, ThreadRunner, factory);
    session
        .start(&PipelineConfig {
            input_device: Some("mic".to_owned()),
            output_device: Some("phones".to_owned()),
            ..PipelineConfig::default()
        })
        .expect("開始");
    wait_until("block の処理", || {
        session.backend().feed_input(InputSamples::F32(&[0.1; 64]));
        session.poll(Duration::ZERO);
        session.metrics().blocks >= 2
    });
    session.stop().expect("停止");
    assert!(
        VIOLATIONS.swap(0, Ordering::Relaxed) > 0,
        "worker の確保を数える"
    );
}

#[test]
fn callbacks_and_the_worker_loop_do_not_allocate() {
    // 監視が効くことを先に確かめる。
    let probe = audited(|| std::hint::black_box(Box::new(1_u8)));
    drop(probe);
    assert!(VIOLATIONS.swap(0, Ordering::Relaxed) > 0, "確保を数える");

    let backend = FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(2, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::I16)],
        ),
    ]);
    worker_allocations_are_detected();

    let factory: ProcessorFactory<Watched> = Arc::new(|| Watched {
        inner: PanProcessor::default(),
        allocate: false,
    });
    let mut session = LiveSession::new(backend, ThreadRunner, factory);
    session
        .start(&PipelineConfig {
            input_device: Some("mic".to_owned()),
            output_device: Some("phones".to_owned()),
            // reverb の経路も監査する。
            reverb: ReverbWet::new(0.15).expect("範囲内"),
            ..PipelineConfig::default()
        })
        .expect("開始");
    // EQ のブーストと合わせて、limiter も働く大きさ。
    let input = vec![0.9_f32; 2 * 480];
    let mut output = vec![0_i16; 2 * 480];
    wait_until("Running", || {
        audited(|| session.backend().feed_input(InputSamples::F32(&input)));
        session.poll(Duration::ZERO) == LiveState::Running
    });
    session.unmute().expect("Running");

    for round in 0..200_u16 {
        // 制御側の更新は監視しない。worker が受け取って適用する側を監視する。
        if round % 7 == 0 {
            let mut settings = Settings::default();
            settings.position.azimuth_deg = f32::from(round % 180) - 90.0;
            settings.master_gain = GainDb::new(-6.0).expect("範囲内");
            settings.input_gain = GainDb::new(-f32::from(round % 3)).expect("範囲内");
            let low = if round % 14 == 0 { 6.0 } else { -6.0 };
            settings.eq = EqSettings::new(low, -low).expect("範囲内");
            session.update_settings(settings).expect("有効");
        }
        let before = session.metrics().blocks;
        audited(|| session.backend().feed_input(InputSamples::F32(&input)));
        wait_until("block の処理", || session.metrics().blocks > before);
        audited(|| {
            session
                .backend()
                .drain_output(OutputSamples::I16(&mut output))
        });
    }
    // 出力の不足と入力の超過の経路も通す。
    for _ in 0..40 {
        audited(|| {
            session
                .backend()
                .drain_output(OutputSamples::I16(&mut output))
        });
    }
    // 容量（4096 frames）を超える 1 回分は、worker が同時に読んでいても必ずあふれる。
    let oversized = vec![0.5_f32; 2 * 6_000];
    audited(|| session.backend().feed_input(InputSamples::F32(&oversized)));
    audited(|| {
        session
            .backend()
            .emit_error(Direction::Input, StreamErrorKind::Xrun)
    });
    let metrics = session.metrics();
    let violations = VIOLATIONS.load(Ordering::Relaxed);
    assert!(metrics.blocks >= 200, "{metrics:?}");
    assert!(metrics.output_ring.underflow_events > 0, "不足の経路");
    assert!(metrics.input_ring.overflow_events > 0, "超過の経路");
    assert_eq!(violations, 0, "RT 経路で確保か解放がある");
    session.stop().expect("停止");
}
