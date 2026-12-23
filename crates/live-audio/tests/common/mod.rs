//! 状態機械の試験で共有する、仮想時間の環境。fake backend と手で進める worker を使う。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, Params, Timing};
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    DeviceInfo, Direction, InputSamples, LiveSession, LiveState, OutputSamples, PipelineConfig,
    ProcessorFactory, SampleType,
};

/// 1 回の周回で進む frames と時間。
pub(crate) const CALLBACK: usize = 480;
pub(crate) const TICK: Duration = Duration::from_millis(10);

/// 出力に倍率を掛ける PanProcessor。1 を超える DSP 出力と、途中で失敗する DSP を作る。
pub(crate) struct Loud {
    inner: PanProcessor,
    gain: f32,
    /// 失敗せずに処理できる block の残り。
    healthy_blocks: usize,
}

impl AudioProcessor for Loud {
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
        self.healthy_blocks = self
            .healthy_blocks
            .checked_sub(1)
            .ok_or_else(|| AudioError::new(ErrorCode::NonFiniteSample))?;
        self.inner.process(mono, left, right, params)?;
        for sample in left.iter_mut().chain(right) {
            *sample *= self.gain;
        }
        Ok(())
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        self.inner.flush(left, right)
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.inner.reset()
    }
}

pub(crate) type Session = LiveSession<FakeBackend, ManualRunner, Loud>;

pub(crate) fn devices() -> Vec<DeviceInfo> {
    vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ]
}

pub(crate) fn config() -> PipelineConfig {
    PipelineConfig {
        input_device: Some("mic".to_owned()),
        output_device: Some("phones".to_owned()),
        ..PipelineConfig::default()
    }
}

pub(crate) struct Rig {
    pub(crate) session: Session,
    pub(crate) runner: ManualRunner,
    pub(crate) now: Duration,
}

impl Rig {
    pub(crate) fn new(dsp_gain: f32) -> Self {
        Self::with_healthy_blocks(dsp_gain, Arc::new(AtomicUsize::new(usize::MAX)))
    }

    /// `healthy_blocks` は、次の開始で作る processor が失敗せずに処理できる block の数。
    pub(crate) fn with_healthy_blocks(dsp_gain: f32, healthy_blocks: Arc<AtomicUsize>) -> Self {
        let runner = ManualRunner::default();
        let factory: ProcessorFactory<Loud> = Arc::new(move || Loud {
            inner: PanProcessor::default(),
            gain: dsp_gain,
            healthy_blocks: healthy_blocks.load(Ordering::Relaxed),
        });
        Self {
            session: LiveSession::new(FakeBackend::new(devices()), runner.clone(), factory),
            runner,
            now: Duration::ZERO,
        }
    }

    /// 時刻を進めて poll する。
    pub(crate) fn poll_after(&mut self, elapsed: Duration) -> LiveState {
        self.now += elapsed;
        self.session.poll(self.now)
    }

    pub(crate) fn feed(&self, value: f32, frames: usize) -> bool {
        self.session
            .backend()
            .feed_input(InputSamples::F32(&vec![value; frames]))
    }

    /// 出力 callback を 1 回呼び、出力を返す。出力を始めていなければ `None`。
    pub(crate) fn drain(&self, frames: usize) -> Option<Vec<[f32; 2]>> {
        let mut buffer = vec![9.0_f32; frames * 2];
        self.session
            .backend()
            .drain_output(OutputSamples::F32(&mut buffer))
            .then(|| buffer.as_chunks::<2>().0.to_vec())
    }

    /// 入力、DSP、出力、poll を 1 周する。
    pub(crate) fn tick(&mut self, value: f32) -> Vec<[f32; 2]> {
        self.feed(value, CALLBACK);
        self.runner.pump().expect("DSP は失敗しない");
        let played = self.drain(CALLBACK).unwrap_or_default();
        self.poll_after(TICK);
        played
    }

    /// 開始して Running まで進める。
    pub(crate) fn start(&mut self) {
        self.session.start(&config()).expect("開始できる");
        for _ in 0..10 {
            if self.session.state() == LiveState::Running {
                return;
            }
            self.tick(0.5);
        }
        panic!("Running にならない: {:?}", self.session.state());
    }
}
