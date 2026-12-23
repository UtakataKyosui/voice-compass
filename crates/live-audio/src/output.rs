//! 出力 stream: 2ch の frame を device の sample 型にして書く。試験信号もここに置く。
//!
//! callback の中では確保、ロック、I/O をしない。出力の sample peak 制限とミュートは
//! 状態機械（Issue #71）の範囲で、ここでは `[-1, 1]` への丸めだけをする。

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::SAMPLE_RATE_HZ;
use crate::backend::{AudioBackend, OutputSamples, StreamErrors, StreamHandle, error_callback};
use crate::convert::SinkSample;
use crate::device::{Direction, StreamSpec, negotiate_output, select_device};
use crate::error::LiveError;

/// 出力する stereo frame（L、R）の供給元。RT 側で呼ばれる。
pub trait StereoSource: Send + 'static {
    /// `write` をちょうど `frames` 回呼んで frame を渡す。
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, write: W);
}

/// 試験信号の sample peak の上限。E-01（#8）の出力制限と同じ値。
pub const TEST_SIGNAL_MAX_AMPLITUDE: f32 = 0.891_251;

/// 再生の確認に使う信号。左右に同じ値を出す。
#[derive(Debug, Clone, Copy)]
pub struct TestSignal {
    /// 1 frame で進む位相（ラジアン）。
    step: f64,
    phase: f64,
    amplitude: f32,
}

impl TestSignal {
    /// 無音。
    #[must_use]
    pub fn silence() -> Self {
        Self {
            step: 0.0,
            phase: 0.0,
            amplitude: 0.0,
        }
    }

    /// 正弦波。`frequency_hz` は 0 より大きく 24000 未満、`amplitude` は 0 以上
    /// [`TEST_SIGNAL_MAX_AMPLITUDE`] 以下。範囲外と非有限値は `None`。
    #[must_use]
    pub fn sine(frequency_hz: f64, amplitude: f32) -> Option<Self> {
        let rate = f64::from(SAMPLE_RATE_HZ);
        let valid = frequency_hz > 0.0
            && frequency_hz < rate / 2.0
            && (0.0..=TEST_SIGNAL_MAX_AMPLITUDE).contains(&amplitude);
        valid.then(|| Self {
            step: TAU * frequency_hz / rate,
            phase: 0.0,
            amplitude,
        })
    }
}

impl StereoSource for TestSignal {
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, mut write: W) {
        for _ in 0..frames {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::as_conversions,
                reason = "[-1, 1] の正弦値を出力の精度に丸める"
            )]
            let value = self.phase.sin() as f32 * self.amplitude;
            write([value, value]);
            self.phase = (self.phase + self.step) % TAU;
        }
    }
}

/// source の frame を device のバッファへ書く。
#[derive(Debug)]
pub struct OutputRenderer<S> {
    source: S,
}

impl<S: StereoSource> OutputRenderer<S> {
    /// source から作る。
    #[must_use]
    pub fn new(source: S) -> Self {
        Self { source }
    }

    /// 2ch interleaved のバッファを 1 回分埋める。source が足りない分と奇数の末尾は無音にする。
    pub fn render(&mut self, samples: OutputSamples<'_>) {
        match samples {
            OutputSamples::F32(data) => self.write(data),
            OutputSamples::I16(data) => self.write(data),
            OutputSamples::U16(data) => self.write(data),
        }
    }

    fn write<T: SinkSample>(&mut self, data: &mut [T]) {
        data.fill(T::SILENCE);
        let frames = data.len() / 2;
        let mut slots = data.as_chunks_mut::<2>().0.iter_mut();
        self.source.pull(frames, |[left, right]| {
            if let Some(slot) = slots.next() {
                *slot = [T::from_internal(left), T::from_internal(right)];
            }
        });
    }
}

/// 開いた出力 stream。
#[derive(Debug)]
pub struct OutputStream {
    /// stream の開始と停止。開いた直後は止まっている。
    pub handle: Box<dyn StreamHandle>,
    /// 開いた構成。
    pub spec: StreamSpec,
    /// 実行中の異常。
    pub errors: Arc<StreamErrors>,
}

/// 2ch の出力 stream を開く。`device_id` が `None` なら既定の出力デバイスを使う。
///
/// # Errors
///
/// 開始前の判定で拒否したときと、backend が開けなかったとき。判定で拒否した場合は stream を開かない。
pub fn open_output<B: AudioBackend, S: StereoSource>(
    backend: &B,
    device_id: Option<&str>,
    source: S,
) -> Result<OutputStream, LiveError> {
    let devices = backend.devices()?;
    let device = select_device(&devices, device_id, Direction::Output)?;
    let spec = negotiate_output(device)?;
    let errors = Arc::new(StreamErrors::default());
    let mut renderer = OutputRenderer::new(source);
    let handle = backend.open_output(
        &device.id,
        spec,
        Box::new(move |samples| renderer.render(samples)),
        error_callback(&errors),
    )?;
    Ok(OutputStream {
        handle,
        spec,
        errors,
    })
}
