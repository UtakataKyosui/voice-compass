//! 実機のない環境（CI など）で使う試験用の backend。
//!
//! デバイスの一覧を自由に差し替え、callback と異常を手で起こせる。

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing};

use crate::SAMPLE_RATE_HZ;
use crate::backend::{
    AudioBackend, ErrorCallback, InputCallback, InputSamples, OutputCallback, OutputSamples,
    StreamErrorKind, StreamHandle,
};
use crate::device::{
    ConfigRange, DeviceInfo, Direction, DirectionInfo, SampleKind, SampleType, StreamSpec,
};
use crate::error::LiveError;
use crate::worker::{DspWorker, Readiness, WorkerHandle, WorkerLaunch, WorkerRunner};

/// 48kHz 固定の設定範囲を作る。
#[must_use]
pub fn range_48k(channels: u16, sample_type: SampleType) -> ConfigRange {
    ConfigRange {
        channels,
        min_sample_rate: SAMPLE_RATE_HZ,
        max_sample_rate: SAMPLE_RATE_HZ,
        sample_kind: SampleKind::Supported(sample_type),
    }
}

/// 片方の向きだけを持つデバイスを作る。
#[must_use]
pub fn device(id: &str, direction: Direction, configs: Vec<ConfigRange>) -> DeviceInfo {
    let info = DirectionInfo {
        configs: Ok(configs),
        default_channels: None,
        is_default: false,
    };
    let (input, output) = match direction {
        Direction::Input => (Some(info), None),
        Direction::Output => (None, Some(info)),
    };
    DeviceInfo {
        id: id.to_owned(),
        name: id.to_owned(),
        host: "fake".to_owned(),
        input,
        output,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Running,
    Stopped,
}

struct Open<C> {
    spec: StreamSpec,
    run: Run,
    data: C,
    error: ErrorCallback,
}

#[derive(Default)]
struct Streams {
    input: Option<Open<InputCallback>>,
    output: Option<Open<OutputCallback>>,
    start_error: Option<LiveError>,
}

impl std::fmt::Debug for Streams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Streams")
            .field("input_open", &self.input.is_some())
            .field("output_open", &self.output.is_some())
            .field("start_error", &self.start_error)
            .finish()
    }
}

/// 試験用の backend。開ける stream は向きごとに 1 本。開いている間の 2 本目は
/// [`LiveError::DeviceBusy`] で拒否する。
#[derive(Debug, Default)]
pub struct FakeBackend {
    devices: RefCell<Vec<DeviceInfo>>,
    streams: Arc<Mutex<Streams>>,
    open_error: RefCell<Option<LiveError>>,
}

fn lock(streams: &Mutex<Streams>) -> MutexGuard<'_, Streams> {
    // 試験用で、毒された状態でも中身は壊れない。
    streams.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeBackend {
    /// デバイスの一覧から作る。
    #[must_use]
    pub fn new(devices: Vec<DeviceInfo>) -> Self {
        Self {
            devices: RefCell::new(devices),
            ..Self::default()
        }
    }

    /// OS の既定デバイスを切り替える。該当する ID がなければ既定なしになる。
    pub fn set_default(&self, direction: Direction, id: &str) {
        for device in self.devices.borrow_mut().iter_mut() {
            let matches = device.id == id;
            let info = match direction {
                Direction::Input => device.input.as_mut(),
                Direction::Output => device.output.as_mut(),
            };
            if let Some(info) = info {
                info.is_default = matches;
            }
        }
    }

    /// 以後の stream を開く操作を失敗させる。
    pub fn fail_open(&self, error: LiveError) {
        *self.open_error.borrow_mut() = Some(error);
    }

    /// 接続されているデバイスを差し替える。切断と再接続の試験に使う。開いた stream は残る。
    pub fn set_devices(&self, devices: Vec<DeviceInfo>) {
        *self.devices.borrow_mut() = devices;
    }

    /// 以後の stream の開始を失敗させる。`None` で戻す。
    pub fn fail_start(&self, error: Option<LiveError>) {
        lock(&self.streams).start_error = error;
    }

    /// 開いている入力 stream の構成。閉じていれば `None`。
    pub fn input_spec(&self) -> Option<StreamSpec> {
        lock(&self.streams).input.as_ref().map(|open| open.spec)
    }

    /// 開始した入力 stream の callback を 1 回呼ぶ。開始していなければ呼ばずに `false`。
    pub fn feed_input(&self, samples: InputSamples<'_>) -> bool {
        match lock(&self.streams).input.as_mut() {
            Some(open) if open.run == Run::Running => {
                (open.data)(samples);
                true
            }
            _ => false,
        }
    }

    /// 開いている出力 stream の構成。閉じていれば `None`。
    pub fn output_spec(&self) -> Option<StreamSpec> {
        lock(&self.streams).output.as_ref().map(|open| open.spec)
    }

    /// 開始した出力 stream の callback を 1 回呼んで `samples` を埋めさせる。
    /// 開始していなければ呼ばずに `false`。
    pub fn drain_output(&self, samples: OutputSamples<'_>) -> bool {
        match lock(&self.streams).output.as_mut() {
            Some(open) if open.run == Run::Running => {
                (open.data)(samples);
                true
            }
            _ => false,
        }
    }

    /// 開いている stream の error callback を呼ぶ。開いていなければ `false`。
    pub fn emit_error(&self, direction: Direction, kind: StreamErrorKind) -> bool {
        let mut streams = lock(&self.streams);
        let error = match direction {
            Direction::Input => streams.input.as_mut().map(|open| &mut open.error),
            Direction::Output => streams.output.as_mut().map(|open| &mut open.error),
        };
        match error {
            Some(error) => {
                error(kind);
                true
            }
            None => false,
        }
    }

    fn check_open(&self, device_id: &str) -> Result<(), LiveError> {
        if let Some(error) = self.open_error.borrow().clone() {
            return Err(error);
        }
        if self.devices.borrow().iter().any(|d| d.id == device_id) {
            Ok(())
        } else {
            Err(LiveError::DeviceNotFound {
                id: device_id.to_owned(),
            })
        }
    }
}

#[derive(Debug)]
struct FakeStream {
    direction: Direction,
    streams: Arc<Mutex<Streams>>,
}

impl FakeStream {
    fn set_run(&self, run: Run) -> Result<(), LiveError> {
        let mut streams = lock(&self.streams);
        if run == Run::Running
            && let Some(error) = &streams.start_error
        {
            return Err(error.clone());
        }
        let open = match self.direction {
            Direction::Input => streams.input.as_mut().map(|open| &mut open.run),
            Direction::Output => streams.output.as_mut().map(|open| &mut open.run),
        };
        match open {
            Some(current) => {
                *current = run;
                Ok(())
            }
            None => Err(LiveError::DeviceLost),
        }
    }
}

impl StreamHandle for FakeStream {
    fn start(&mut self) -> Result<(), LiveError> {
        self.set_run(Run::Running)
    }

    fn stop(&mut self) -> Result<(), LiveError> {
        self.set_run(Run::Stopped)
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        let mut streams = lock(&self.streams);
        match self.direction {
            Direction::Input => streams.input = None,
            Direction::Output => streams.output = None,
        }
    }
}

impl AudioBackend for FakeBackend {
    fn devices(&self) -> Result<Vec<DeviceInfo>, LiveError> {
        Ok(self.devices.borrow().clone())
    }

    fn open_input(
        &self,
        device_id: &str,
        spec: StreamSpec,
        data: InputCallback,
        error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError> {
        self.check_open(device_id)?;
        let mut streams = lock(&self.streams);
        // 置き換えると、古い handle の drop が新しい stream を閉じてしまう。
        if streams.input.is_some() {
            return Err(LiveError::DeviceBusy);
        }
        streams.input = Some(Open {
            spec,
            run: Run::Stopped,
            data,
            error,
        });
        drop(streams);
        Ok(Box::new(FakeStream {
            direction: Direction::Input,
            streams: Arc::clone(&self.streams),
        }))
    }

    fn open_output(
        &self,
        device_id: &str,
        spec: StreamSpec,
        data: OutputCallback,
        error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError> {
        self.check_open(device_id)?;
        let mut streams = lock(&self.streams);
        if streams.output.is_some() {
            return Err(LiveError::DeviceBusy);
        }
        streams.output = Some(Open {
            spec,
            run: Run::Stopped,
            data,
            error,
        });
        drop(streams);
        Ok(Box::new(FakeStream {
            direction: Direction::Output,
            streams: Arc::clone(&self.streams),
        }))
    }
}

/// HRTF の代わりに使う試験用の processor。方位が正なら左を、負なら右を小さくするだけで、
/// 定位の性質は持たない。
#[derive(Debug, Default)]
pub struct PanProcessor {
    block_frames: usize,
}

impl AudioProcessor for PanProcessor {
    fn timing(&self) -> Timing {
        Timing {
            latency_frames: 0,
            tail_frames: 0,
        }
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        if sample_rate != SAMPLE_RATE_HZ {
            return Err(AudioError::new(ErrorCode::UnsupportedFormat));
        }
        self.block_frames = block_frames;
        Ok(())
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        if mono.len() != self.block_frames || left.len() != mono.len() || right.len() != mono.len()
        {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        if mono.iter().any(|v| !v.is_finite() || v.abs() > 1.0) {
            return Err(AudioError::new(ErrorCode::NonFiniteSample));
        }
        let pan = (params.normalized_azimuth_deg() / 90.0).clamp(-1.0, 1.0);
        for ((&x, l), r) in mono.iter().zip(left).zip(right) {
            *l = x * (1.0 - pan.max(0.0));
            *r = x * (1.0 + pan.min(0.0));
        }
        Ok(())
    }

    fn flush(&mut self, _left: &mut [f32], _right: &mut [f32]) -> Result<FlushResult, AudioError> {
        Ok(FlushResult {
            valid_frames: 0,
            status: FlushStatus::Complete,
        })
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        Ok(())
    }
}

trait Step {
    fn step(&mut self) -> Result<usize, LiveError>;
}

impl<P: AudioProcessor> Step for DspWorker<P> {
    fn step(&mut self) -> Result<usize, LiveError> {
        self.run_available()
    }
}

type Slot = Rc<RefCell<Option<Box<dyn Step>>>>;

/// thread を作らず、呼び出し側が [`ManualRunner::pump`] で処理ループを 1 周ずつ進める runner。
/// 仮想時間の試験に使う。
#[derive(Default, Clone)]
pub struct ManualRunner {
    slot: Slot,
}

impl std::fmt::Debug for ManualRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManualRunner").finish_non_exhaustive()
    }
}

impl ManualRunner {
    /// 起動している worker に、入力が足りる限り block を処理させる。
    ///
    /// # Errors
    ///
    /// DSP かリサンプラーが失敗したとき。
    pub fn pump(&self) -> Result<usize, LiveError> {
        self.slot
            .borrow_mut()
            .as_mut()
            .map_or(Ok(0), |worker| worker.step())
    }

    /// worker が起動していて止められていない。
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.slot.borrow().is_some()
    }
}

struct ManualHandle {
    slot: Slot,
    readiness: Readiness,
}

impl std::fmt::Debug for ManualHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManualHandle").finish_non_exhaustive()
    }
}

impl WorkerHandle for ManualHandle {
    fn readiness(&mut self) -> Readiness {
        self.readiness.clone()
    }

    fn stop(&mut self) {
        self.slot.borrow_mut().take();
    }
}

impl Drop for ManualHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

impl WorkerRunner for ManualRunner {
    fn spawn<P: AudioProcessor + 'static>(
        &mut self,
        launch: WorkerLaunch<P>,
    ) -> Result<Box<dyn WorkerHandle>, LiveError> {
        let readiness = match launch.build() {
            Ok(worker) => {
                *self.slot.borrow_mut() = Some(Box::new(worker));
                Readiness::Ready
            }
            Err(error) => Readiness::Failed(error),
        };
        Ok(Box::new(ManualHandle {
            slot: Rc::clone(&self.slot),
            readiness,
        }))
    }
}
