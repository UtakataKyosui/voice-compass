//! cpal を使うリアルタイム音声経路（Issue #10、e03-realtime-audio）。
//!
//! デバイスは [`AudioBackend`] で抽象化する。実機は [`CpalBackend`]、実機のない環境の試験は
//! [`fake::FakeBackend`] を使う。Tauri には依存しない。

pub mod backend;
pub mod convert;
pub mod cpal_backend;
pub mod device;
pub mod drift;
pub mod error;
pub mod fake;
pub mod input;
pub mod output;
pub mod ring;
pub mod stage;

pub use backend::{
    AudioBackend, InputSamples, OutputSamples, StreamErrorKind, StreamErrors, StreamHandle,
};
pub use cpal_backend::CpalBackend;
pub use device::{
    ConfigRange, DeviceInfo, Direction, DirectionInfo, InputChannel, SampleKind, SampleType,
    StreamSpec,
};
pub use error::LiveError;
pub use input::{DiscardSink, InputLevel, InputStream, LevelMeter, MonoSink, open_input};
pub use output::{OutputStream, StereoSource, TestSignal, open_output};
pub use ring::{
    FrameConsumer, FrameProducer, PREFILL_FRAMES, RING_CAPACITY_FRAMES, RingMonitor, RingStats,
    frame_ring,
};
pub use stage::{BlockSize, InputStage};

/// 内部と入出力デバイスのサンプルレート（Hz）。他のレートへの変換はしない。
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// 出力のチャネル数（L、R）。
pub const OUTPUT_CHANNELS: u16 = 2;
