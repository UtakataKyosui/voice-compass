//! マイク → DSP worker → ヘッドホンの経路（Issue #66）。fake backend と仮想時間で動かす。

use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, Params, Timing};
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    BlockSize, Direction, InputSamples, LiveError, OutputSamples, PREFILL_FRAMES, Pipeline,
    PipelineConfig, ProcessorFactory, Progress, RING_CAPACITY_FRAMES, SampleType, Settings,
    ThreadRunner,
};

const CALLBACK: usize = 480;

fn backend() -> FakeBackend {
    FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ])
}

fn config(block: BlockSize) -> PipelineConfig {
    PipelineConfig {
        input_device: Some("mic".to_owned()),
        output_device: Some("phones".to_owned()),
        block,
        ..PipelineConfig::default()
    }
}

fn position(azimuth_deg: f32) -> Settings {
    Settings {
        position: Params {
            azimuth_deg,
            elevation_deg: 0.0,
            distance_m: 1.0,
        },
        ..Settings::default()
    }
}

/// processor の呼び出しを記録する。
#[derive(Default)]
struct Log {
    block_lengths: Vec<usize>,
    threads: Vec<ThreadId>,
    max_abs_input: f32,
}

struct Recording {
    inner: PanProcessor,
    log: Arc<Mutex<Log>>,
}

impl AudioProcessor for Recording {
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
        let mut log = self.log.lock().expect("試験の記録");
        log.block_lengths.push(mono.len());
        log.threads.push(std::thread::current().id());
        log.max_abs_input = mono.iter().fold(log.max_abs_input, |m, v| m.max(v.abs()));
        drop(log);
        self.inner.process(mono, left, right, params)
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        self.inner.flush(left, right)
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.inner.reset()
    }
}

fn recording() -> (ProcessorFactory<Recording>, Arc<Mutex<Log>>) {
    let log = Arc::new(Mutex::new(Log::default()));
    let shared = Arc::clone(&log);
    let factory: ProcessorFactory<Recording> = Arc::new(move || Recording {
        inner: PanProcessor::default(),
        log: Arc::clone(&shared),
    });
    (factory, log)
}

fn sine(start: usize, frames: usize) -> Vec<f32> {
    (start..start + frames)
        .map(|n| {
            let n = u16::try_from(n % 48).expect("48 未満");
            0.5 * (std::f32::consts::TAU * f32::from(n) / 48.0).sin()
        })
        .collect()
}

#[test]
fn microphone_reaches_the_headphones_continuously_through_the_dsp() {
    let backend = backend();
    let runner = ManualRunner::default();
    let (factory, log) = recording();
    let mut pipeline = Pipeline::open(
        &backend,
        &config(BlockSize::Frames256),
        &mut runner.clone(),
        factory,
        position(90.0),
        |ring| ring,
    )
    .expect("開ける");
    assert_eq!(pipeline.advance().expect("進む"), Progress::Starting);

    let mut played = Vec::new();
    let mut fed = 0;
    let mut running_at = None;
    for step in 0..400 {
        assert!(backend.feed_input(InputSamples::F32(&sine(fed, CALLBACK))));
        fed += CALLBACK;
        runner.pump().expect("DSP");
        if pipeline.advance().expect("進む") == Progress::Running {
            running_at.get_or_insert(step);
            let mut buffer = vec![9.0_f32; CALLBACK * 2];
            assert!(backend.drain_output(OutputSamples::F32(&mut buffer)));
            played.extend(buffer);
        }
    }
    assert!(running_at.is_some_and(|step| step < 3), "すぐ再生が始まる");
    assert_eq!(
        pipeline.output_ring().stats().underflow_events,
        0,
        "途切れない"
    );
    assert_eq!(pipeline.input_ring().stats().overflow_events, 0, "捨てない");
    // 方位 +90 deg の PanProcessor は右だけに出す。
    let frames = played.as_chunks::<2>().0;
    assert!(frames.iter().all(|[l, _]| l.abs() < 1e-6), "左は無音");
    for (index, window) in frames[CALLBACK..].chunks(480).enumerate() {
        assert!(
            window.iter().any(|[_, r]| r.abs() > 0.4),
            "区間 {index} で右の音が途切れた"
        );
    }
    assert!(
        log.lock()
            .expect("記録")
            .block_lengths
            .iter()
            .all(|&n| n == 256),
        "block 256 だけを処理する"
    );
}

#[test]
fn output_starts_only_after_the_prefill_and_depth_is_not_the_capacity() {
    let backend = backend();
    let runner = ManualRunner::default();
    let (factory, _log) = recording();
    let mut pipeline = Pipeline::open(
        &backend,
        &config(BlockSize::Frames256),
        &mut runner.clone(),
        factory,
        position(0.0),
        |ring| ring,
    )
    .expect("開ける");
    let mut buffer = vec![0.0_f32; 64];
    assert!(
        !backend.feed_input(InputSamples::F32(&[0.0; 256])),
        "worker の準備を確かめる前は入力も始めない"
    );
    assert_eq!(pipeline.advance().expect("進む"), Progress::Starting);
    while pipeline.output_ring().depth() < PREFILL_FRAMES {
        assert!(
            !backend.drain_output(OutputSamples::F32(&mut buffer)),
            "蓄積前は再生しない"
        );
        assert_eq!(pipeline.advance().expect("進む"), Progress::Starting);
        assert!(backend.feed_input(InputSamples::F32(&[0.0; 100])));
        runner.pump().expect("DSP");
    }
    assert_eq!(pipeline.advance().expect("進む"), Progress::Running);
    assert!(backend.drain_output(OutputSamples::F32(&mut buffer)));
    assert_eq!(pipeline.output_ring().capacity(), RING_CAPACITY_FRAMES);
    assert!(pipeline.output_ring().depth() < RING_CAPACITY_FRAMES);
}

#[test]
fn callbacks_neither_resample_nor_call_the_dsp() {
    let backend = backend();
    let runner = ManualRunner::default();
    let (factory, log) = recording();
    let mut pipeline = Pipeline::open(
        &backend,
        &config(BlockSize::Frames128),
        &mut runner.clone(),
        factory,
        position(0.0),
        |ring| ring,
    )
    .expect("開ける");
    pipeline.advance().expect("入力を始める");
    for _ in 0..4 {
        assert!(backend.feed_input(InputSamples::F32(&[0.25; 300])));
    }
    assert!(
        log.lock().expect("記録").block_lengths.is_empty(),
        "DSP を呼ばない"
    );
    assert_eq!(
        pipeline.input_ring().depth(),
        1_200,
        "読まずに ring へ置くだけ"
    );
    assert_eq!(pipeline.output_ring().depth(), 0, "出力側は空");
    assert!(runner.pump().expect("DSP") > 0);
    assert!(
        log.lock()
            .expect("記録")
            .block_lengths
            .iter()
            .all(|&n| n == 128),
        "選んだ block 長"
    );
}

#[test]
fn overshoot_after_resampling_does_not_fail_the_dsp() {
    let backend = backend();
    let runner = ManualRunner::default();
    let (factory, log) = recording();
    let mut pipeline = Pipeline::open(
        &backend,
        &config(BlockSize::Frames256),
        &mut runner.clone(),
        factory,
        position(0.0),
        |ring| ring,
    )
    .expect("開ける");
    pipeline.advance().expect("入力を始める");
    // full scale の矩形波は sinc 補間で 1 を超える。
    let square: Vec<f32> = (0..2_048)
        .map(|n| if (n / 16) % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    assert!(backend.feed_input(InputSamples::F32(&square)));
    assert!(runner.pump().expect("DSP は失敗しない") > 0);
    assert!(!pipeline.worker_status().failed());
    let max = log.lock().expect("記録").max_abs_input;
    // chain は HRTF に渡す前に 1/8 にする（e04-asmr-dsp の D13）。
    assert!(max <= 0.125 && max > 0.99 * 0.125, "{max}");
}

struct Broken;

impl AudioProcessor for Broken {
    fn timing(&self) -> Timing {
        Timing {
            latency_frames: 0,
            tail_frames: 0,
        }
    }

    fn prepare(&mut self, _sample_rate: u32, _block_frames: usize) -> Result<(), AudioError> {
        Err(AudioError::new(ErrorCode::BackendFailure))
    }

    fn process(
        &mut self,
        _mono: &[f32],
        _left: &mut [f32],
        _right: &mut [f32],
        _params: &Params,
    ) -> Result<(), AudioError> {
        Err(AudioError::new(ErrorCode::BackendFailure))
    }

    fn flush(&mut self, _left: &mut [f32], _right: &mut [f32]) -> Result<FlushResult, AudioError> {
        Err(AudioError::new(ErrorCode::InvalidState))
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        Err(AudioError::new(ErrorCode::InvalidState))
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

#[test]
fn a_failed_prepare_never_starts_the_streams() {
    let backend = backend();
    let factory: ProcessorFactory<Broken> = Arc::new(|| Broken);
    let mut pipeline = Pipeline::open(
        &backend,
        &config(BlockSize::Frames256),
        &mut ThreadRunner,
        factory,
        position(0.0),
        |ring| ring,
    )
    .expect("stream は開ける");
    let mut error = None;
    wait_until("準備の失敗", || match pipeline.advance() {
        Ok(_) => false,
        Err(e) => {
            error = Some(e);
            true
        }
    });
    assert_eq!(
        error,
        Some(LiveError::Dsp(AudioError::new(ErrorCode::BackendFailure)))
    );
    assert!(
        !backend.feed_input(InputSamples::F32(&[0.0; 16])),
        "入力を始めない"
    );
}

#[test]
fn the_threaded_worker_processes_off_the_callback_thread_and_stops() {
    let backend = backend();
    let (factory, log) = recording();
    let mut pipeline = Pipeline::open(
        &backend,
        &config(BlockSize::Frames256),
        &mut ThreadRunner,
        factory,
        position(0.0),
        |ring| ring,
    )
    .expect("開ける");
    wait_until("入力の開始", || {
        pipeline.advance().expect("進む");
        backend.feed_input(InputSamples::F32(&[0.0; 16]))
    });
    for round in 1..=20_u64 {
        let before = pipeline.worker_status().blocks();
        assert!(backend.feed_input(InputSamples::F32(&[0.1; 512])));
        wait_until("block の処理", || {
            pipeline.worker_status().blocks() > before
        });
        if pipeline.advance().expect("進む") == Progress::Running {
            let mut buffer = vec![0.0_f32; 512];
            assert!(
                backend.drain_output(OutputSamples::F32(&mut buffer)),
                "{round}"
            );
        }
    }
    let threads = log.lock().expect("記録").threads.clone();
    let me = std::thread::current().id();
    assert!(threads.iter().all(|&id| id != me), "DSP は別の thread");
    pipeline.stop().expect("止まる");
    assert_eq!(Arc::strong_count(&log), 1, "worker は processor を破棄した");
}
