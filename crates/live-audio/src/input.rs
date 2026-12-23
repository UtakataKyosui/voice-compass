//! 入力 stream: 選んだ 1ch を取り出して f32 にし、レベルを観測する。
//!
//! callback の中では確保、ロック、I/O をしない。複数チャネルは平均化しない。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::backend::{AudioBackend, InputSamples, StreamErrors, StreamHandle, error_callback};
use crate::convert::DeviceSample;
use crate::device::{Direction, InputChannel, StreamSpec, negotiate_input, select_device};
use crate::error::LiveError;

/// 選んだチャネルの mono サンプルの受け手。RT 側で呼ばれる。
pub trait MonoSink: Send + 'static {
    /// 1 回の callback の分を受け取る。
    fn push<I: ExactSizeIterator<Item = f32>>(&mut self, frames: I);
}

/// 受け取って捨てる。レベルの観測だけをするときに使う。
#[derive(Debug, Default, Clone, Copy)]
pub struct DiscardSink;

impl MonoSink for DiscardSink {
    fn push<I: ExactSizeIterator<Item = f32>>(&mut self, _frames: I) {}
}

/// レベル。入力と出力の両方で使う。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputLevel {
    /// 前回の [`LevelMeter::take`] 以降の sample peak（0 以上 1 以下の線形値）。
    pub peak: f32,
    /// 直近の callback の実効値（線形値）。
    pub rms: f32,
    /// 受け取った frames の累計。0 なら入力がまだ届いていない。
    pub frames: u64,
}

/// 音声 callback が書き、制御側が読むレベル計。
#[derive(Debug, Default)]
pub struct LevelMeter {
    // f32 の bit 表現。非負の値は bit の大小と値の大小が一致するので fetch_max が使える。
    peak_bits: AtomicU32,
    rms_bits: AtomicU32,
    frames: AtomicU64,
}

impl LevelMeter {
    fn record(&self, frames: impl ExactSizeIterator<Item = f32>) {
        let count = frames.len();
        if count == 0 {
            return;
        }
        let mut peak = 0.0_f32;
        let mut sum = 0.0_f32;
        for sample in frames {
            peak = peak.max(sample.abs());
            sum += sample * sample;
        }
        // callback は高々数万 frames で、f32 へ丸めてもレベル表示の精度に影響しない。
        #[expect(
            clippy::cast_precision_loss,
            clippy::as_conversions,
            reason = "平均の分母にする frame 数で、表示用の精度で足りる"
        )]
        let rms = (sum / count as f32).sqrt();
        self.store(peak, rms, count);
    }

    /// 1 回の callback の集計を書く。atomic の書き込みだけで、待たない。
    pub(crate) fn store(&self, peak: f32, rms: f32, count: usize) {
        self.peak_bits.fetch_max(peak.to_bits(), Ordering::Relaxed);
        self.rms_bits.store(rms.to_bits(), Ordering::Relaxed);
        self.frames
            .fetch_add(u64::try_from(count).unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    /// 現在のレベルを読み、peak を 0 に戻す。
    pub fn take(&self) -> InputLevel {
        InputLevel {
            peak: f32::from_bits(self.peak_bits.swap(0, Ordering::Relaxed)),
            rms: f32::from_bits(self.rms_bits.load(Ordering::Relaxed)),
            frames: self.frames.load(Ordering::Relaxed),
        }
    }
}

/// interleaved な入力から 1ch を取り出して sink へ渡す。
#[derive(Debug)]
pub struct InputCapture<S> {
    channels: usize,
    index: usize,
    sink: S,
    meter: Arc<LevelMeter>,
}

impl<S: MonoSink> InputCapture<S> {
    /// `spec` の形の入力から `channel` を取り出す。
    ///
    /// # Errors
    ///
    /// `channel` が `spec` のチャネル数を超えるとき。
    pub fn new(
        spec: StreamSpec,
        channel: InputChannel,
        sink: S,
        meter: Arc<LevelMeter>,
    ) -> Result<Self, LiveError> {
        if channel.number() > spec.channels {
            return Err(LiveError::InvalidChannel {
                requested: channel.number(),
                available: spec.channels,
            });
        }
        Ok(Self {
            channels: usize::from(spec.channels),
            index: usize::from(channel.number() - 1),
            sink,
            meter,
        })
    }

    /// 1 回の callback のバッファを処理する。空でもよい。チャネル数に満たない末尾は捨てる。
    pub fn process(&mut self, samples: InputSamples<'_>) {
        match samples {
            InputSamples::F32(data) => self.extract(data),
            InputSamples::I16(data) => self.extract(data),
            InputSamples::U16(data) => self.extract(data),
        }
    }

    fn extract<T: DeviceSample>(&mut self, data: &[T]) {
        let index = self.index;
        let frames = data
            .chunks_exact(self.channels)
            .map(move |frame| frame[index].to_internal());
        self.meter.record(frames.clone());
        self.sink.push(frames);
    }
}

/// 開いた入力 stream。
#[derive(Debug)]
pub struct InputStream {
    /// stream の開始と停止。開いた直後は止まっている。
    pub handle: Box<dyn StreamHandle>,
    /// 開いた構成。
    pub spec: StreamSpec,
    /// 入力レベル。
    pub level: Arc<LevelMeter>,
    /// 実行中の異常。
    pub errors: Arc<StreamErrors>,
}

/// 入力 stream を開く。`device_id` が `None` なら既定の入力デバイスを使う。
///
/// # Errors
///
/// 開始前の判定で拒否したときと、backend が開けなかったとき。判定で拒否した場合は stream を開かない。
pub fn open_input<B: AudioBackend, S: MonoSink>(
    backend: &B,
    device_id: Option<&str>,
    channel: InputChannel,
    sink: S,
) -> Result<InputStream, LiveError> {
    let devices = backend.devices()?;
    let device = select_device(&devices, device_id, Direction::Input)?;
    let spec = negotiate_input(device, channel)?;
    let level = Arc::new(LevelMeter::default());
    let errors = Arc::new(StreamErrors::default());
    let mut capture = InputCapture::new(spec, channel, sink, Arc::clone(&level))?;
    let handle = backend.open_input(
        &device.id,
        spec,
        Box::new(move |samples| capture.process(samples)),
        error_callback(&errors),
    )?;
    Ok(InputStream {
        handle,
        spec,
        level,
        errors,
    })
}
