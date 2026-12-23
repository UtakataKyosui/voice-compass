//! 実機のない環境（CI など）で使う試験用の backend。
//!
//! デバイスの一覧を自由に差し替え、callback と異常を手で起こせる。

use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::SAMPLE_RATE_HZ;
use crate::backend::{
    AudioBackend, ErrorCallback, InputCallback, InputSamples, OutputCallback, OutputSamples,
    StreamErrorKind, StreamHandle,
};
use crate::device::{
    ConfigRange, DeviceInfo, Direction, DirectionInfo, SampleKind, SampleType, StreamSpec,
};
use crate::error::LiveError;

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
}

impl std::fmt::Debug for Streams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Streams")
            .field("input_open", &self.input.is_some())
            .field("output_open", &self.output.is_some())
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
