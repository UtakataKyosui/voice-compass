//! 実機のない環境（CI など）で使う試験用の backend。
//!
//! デバイスの一覧を自由に差し替えられる。

use std::cell::RefCell;

use crate::SAMPLE_RATE_HZ;
use crate::backend::AudioBackend;
use crate::device::{ConfigRange, DeviceInfo, Direction, DirectionInfo, SampleKind, SampleType};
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

/// 試験用の backend。
#[derive(Debug, Default)]
pub struct FakeBackend {
    devices: RefCell<Vec<DeviceInfo>>,
}

impl FakeBackend {
    /// デバイスの一覧から作る。
    #[must_use]
    pub fn new(devices: Vec<DeviceInfo>) -> Self {
        Self {
            devices: RefCell::new(devices),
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
}

impl AudioBackend for FakeBackend {
    fn devices(&self) -> Result<Vec<DeviceInfo>, LiveError> {
        Ok(self.devices.borrow().clone())
    }
}
