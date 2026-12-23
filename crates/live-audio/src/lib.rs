//! cpal を使うリアルタイム音声経路（Issue #10、e03-realtime-audio）。
//!
//! デバイスは [`AudioBackend`] で抽象化する。実機は [`CpalBackend`]、実機のない環境の試験は
//! [`fake::FakeBackend`] を使う。Tauri には依存しない。

pub mod backend;
pub mod control;
pub mod convert;
pub mod cpal_backend;
pub mod device;
pub mod drift;
pub mod error;
pub mod fake;
pub mod input;
pub mod live_output;
pub mod loopback;
pub mod measure;
pub mod output;
pub mod pipeline;
pub mod resource;
pub mod ring;
pub mod routing_check;
pub mod session;
pub mod stage;
pub mod tap;
pub mod worker;

pub use backend::{
    AudioBackend, InputSamples, OutputSamples, StreamErrorKind, StreamErrors, StreamHandle,
};
pub use control::{
    Delivery, SETTINGS_QUEUE_CAPACITY, Settings, SettingsReceiver, SettingsSender, Snapshot,
    settings_queue,
};
pub use cpal_backend::CpalBackend;
pub use device::{
    ConfigRange, DeviceInfo, Direction, DirectionInfo, InputChannel, KNOWN_LOOPBACK_DEVICE_IDS,
    SampleKind, SampleType, StreamSpec, check_output_loop,
};
pub use effects::{EqSettings, GainDb, ReverbWet};
pub use error::LiveError;
pub use input::{DiscardSink, InputLevel, InputStream, LevelMeter, MonoSink, open_input};
pub use live_output::{LiveOutput, MuteSwitch, UNMUTE_START_GAIN};
pub use loopback::{
    Ear, LoopbackProbe, Observation, Problem as LoopbackProblem, SIGNAL_FLOOR,
    judge as judge_loopback,
};
pub use output::{OutputStream, StereoSource, TestSignal, open_output};
pub use pipeline::{Pipeline, PipelineConfig, Progress};
pub use ring::{
    FrameConsumer, FrameProducer, PREFILL_FRAMES, RING_CAPACITY_FRAMES, RingMonitor, RingStats,
    SUSTAINED_XRUN_CALLBACKS, frame_ring,
};
pub use routing_check::{
    BURST_FRAMES, BURSTS_PER_SIDE, Burst, BurstSignal, PATTERN_FRAMES, RecordingProblem,
    find_bursts, judge_recording,
};
pub use session::{
    Cause, EventReceiver, Levels, LiveSession, LiveState, Metrics, NO_PROGRESS_TIMEOUT,
    StateChange, TapEnd, TapId,
};
pub use stage::{BlockSize, InputStage};
pub use tap::OutputTap;
pub use worker::{
    DspWorker, ProcessorFactory, Readiness, ThreadRunner, WorkerHandle, WorkerLaunch, WorkerRunner,
    WorkerStatus,
};

/// Steam Audio の HRTF を掛ける processor を worker の上で作る関数。worker が共通 chain に入れる。
#[cfg(feature = "steam-audio")]
pub fn hrtf_factory() -> ProcessorFactory<spatial_dsp::steam_audio::SteamAudioProcessor> {
    std::sync::Arc::new(spatial_dsp::steam_audio::SteamAudioProcessor::new)
}

/// 内部と入出力デバイスのサンプルレート（Hz）。他のレートへの変換はしない。
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// 出力のチャネル数（L、R）。
pub const OUTPUT_CHANNELS: u16 = 2;
