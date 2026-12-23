//! 仮想ループバックデバイス（BlackHole 2ch など）の往復の確認（Issue #97）。
//!
//! 出力へ左だけ、右だけの試験信号を順に書き、同じ経路の入力の 2ch を観測する。デバイスの名前は
//! 見ない。48kHz、2ch で開けたか、入力と出力の callback が進んだか、左右の ch が入れ替わらず、
//! 混ざらずに届いたかを、観測した値だけで判定する。callback の中では確保もロックもしない。

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use crate::backend::{
    AudioBackend, InputSamples, StreamErrorKind, StreamErrors, StreamHandle, error_callback,
};
use crate::convert::DeviceSample;
use crate::device::{Direction, InputChannel, StreamSpec, negotiate_input, select_device};
use crate::error::LiveError;
use crate::output::{OutputStream, StereoSource, TestSignal, open_output};

/// 信号が届いたとみなす sample peak の下限（線形値、-60 dBFS）。
///
/// 送る試験信号（-20 dBFS）より 40 dB 低い。品質の合否ではなく、有無を分けるための値。
pub const SIGNAL_FLOOR: f32 = 0.001;

/// 送る試験信号の周波数（Hz）。
pub const PROBE_FREQUENCY_HZ: f64 = 440.0;

/// 送る試験信号の振幅（-20 dBFS）。
pub const PROBE_AMPLITUDE: f32 = 0.1;

/// ループバックの ch 数。
const CHANNELS: u16 = 2;

/// 左右の位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ear {
    /// 左（ch1）。
    Left,
    /// 右（ch2）。
    Right,
}

impl Ear {
    /// 2ch の frame 内の添字。
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    /// 反対側。
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// 送る側の指定。`None` は両 ch とも無音。
const fn code(ear: Option<Ear>) -> u8 {
    match ear {
        None => 0,
        Some(Ear::Left) => 1,
        Some(Ear::Right) => 2,
    }
}

/// 指定された側だけに試験信号を出す供給元。
struct SidedTone {
    tone: TestSignal,
    side: Arc<AtomicU8>,
}

impl StereoSource for SidedTone {
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, mut write: W) {
        let side = self.side.load(Ordering::Relaxed);
        self.tone.pull(frames, |[value, _]| {
            write([
                if side == code(Some(Ear::Left)) {
                    value
                } else {
                    0.0
                },
                if side == code(Some(Ear::Right)) {
                    value
                } else {
                    0.0
                },
            ]);
        });
    }
}

/// callback が書き、制御側が取り出す値。
#[derive(Debug, Default)]
struct Counters {
    input_frames: AtomicU64,
    output_frames: AtomicU64,
    // 非負の f32 は bit の大小と値の大小が一致するので fetch_max が使える。
    peak_bits: [AtomicU32; 2],
}

impl Counters {
    fn record<T: DeviceSample>(&self, data: &[T]) {
        let mut peak = [0.0_f32; 2];
        let frames = data.as_chunks::<2>().0;
        for frame in frames {
            for (held, sample) in peak.iter_mut().zip(frame) {
                *held = held.max(sample.to_internal().abs());
            }
        }
        for (slot, value) in self.peak_bits.iter().zip(peak) {
            slot.fetch_max(value.to_bits(), Ordering::Relaxed);
        }
        self.input_frames.fetch_add(
            u64::try_from(frames.len()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }
}

/// 出力の frame 数を数えるための包み。
struct Counted {
    inner: SidedTone,
    counters: Arc<Counters>,
}

impl StereoSource for Counted {
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, write: W) {
        self.counters
            .output_frames
            .fetch_add(u64::try_from(frames).unwrap_or(u64::MAX), Ordering::Relaxed);
        self.inner.pull(frames, write);
    }
}

/// 前回の取り出し以降に観測した値。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observation {
    /// 入力 callback が受け取った frames。
    pub input_frames: u64,
    /// 出力 callback が求めた frames。
    pub output_frames: u64,
    /// 入力の左右の sample peak（線形値）。
    pub peak: [f32; 2],
}

/// 往復の確認で見つかった問題。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// 入力 callback が進まなかった。
    NoInput,
    /// 出力 callback が進まなかった。
    NoOutput,
    /// 無音を送っている間に、この ch へ音が届いた。別のアプリが同じデバイスへ書いている恐れがある。
    NoiseWhileSilent(Ear),
    /// この側へ送った音が、同じ側に届かなかった。
    NotReached(Ear),
    /// この側へ送った音が、反対側に届いた。[`Problem::NotReached`] と同時なら左右の入れ替わり、
    /// 単独なら混合（mono 化など）。
    Leaked(Ear),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = |ear: &Ear| match ear {
            Ear::Left => "左",
            Ear::Right => "右",
        };
        match self {
            Self::NoInput => f.write_str("入力の callback が進んでいません"),
            Self::NoOutput => f.write_str("出力の callback が進んでいません"),
            Self::NoiseWhileSilent(ear) => {
                write!(f, "無音を送っている間に{}に音が届いています", name(ear))
            }
            Self::NotReached(ear) => {
                write!(f, "{}へ送った音が{}に届いていません", name(ear), name(ear))
            }
            Self::Leaked(ear) => write!(
                f,
                "{}へ送った音が{}に届いています",
                name(ear),
                name(&ear.other())
            ),
        }
    }
}

/// 無音、左だけ、右だけの順に観測した値を判定する。空なら問題はない。
///
/// callback が進んでいない区間があれば、その区間の音の有無は判定しない。
#[must_use]
pub fn judge(silent: &Observation, left: &Observation, right: &Observation) -> Vec<Problem> {
    let steps = [
        (None, silent),
        (Some(Ear::Left), left),
        (Some(Ear::Right), right),
    ];
    let mut problems = Vec::new();
    if steps.iter().any(|(_, seen)| seen.input_frames == 0) {
        problems.push(Problem::NoInput);
    }
    if steps.iter().any(|(_, seen)| seen.output_frames == 0) {
        problems.push(Problem::NoOutput);
    }
    for (sent, seen) in steps {
        if seen.input_frames == 0 || seen.output_frames == 0 {
            continue;
        }
        let heard = |ear: Ear| seen.peak[ear.index()] >= SIGNAL_FLOOR;
        match sent {
            None => problems.extend(
                [Ear::Left, Ear::Right]
                    .into_iter()
                    .filter(|&ear| heard(ear))
                    .map(Problem::NoiseWhileSilent),
            ),
            Some(ear) => {
                if !heard(ear) {
                    problems.push(Problem::NotReached(ear));
                }
                if heard(ear.other()) {
                    problems.push(Problem::Leaked(ear));
                }
            }
        }
    }
    problems
}

/// 開いた往復の経路。
#[derive(Debug)]
pub struct LoopbackProbe {
    input: Box<dyn StreamHandle>,
    input_spec: StreamSpec,
    input_errors: Arc<StreamErrors>,
    output: OutputStream,
    side: Arc<AtomicU8>,
    counters: Arc<Counters>,
}

impl LoopbackProbe {
    /// 入力と出力を 48kHz、2ch で開く。開いた直後は止まっていて、送る音は無音。
    ///
    /// ID は必ず指定する。既定のデバイスや名前からは選ばない。
    ///
    /// # Errors
    ///
    /// どちらかが 48kHz、f32/i16/u16、2ch で開けないとき。
    pub fn open<B: AudioBackend>(
        backend: &B,
        input_id: &str,
        output_id: &str,
    ) -> Result<Self, LiveError> {
        let devices = backend.devices()?;
        let device = select_device(&devices, Some(input_id), Direction::Input)?;
        // ch1 を含む構成を求め、2ch でないものは断る。
        let input_spec = negotiate_input(device, InputChannel::default())?;
        if input_spec.channels != CHANNELS {
            return Err(LiveError::NotStereoInput {
                channels: input_spec.channels,
            });
        }
        let side = Arc::new(AtomicU8::new(code(None)));
        let counters = Arc::new(Counters::default());
        let tone = TestSignal::sine(PROBE_FREQUENCY_HZ, PROBE_AMPLITUDE)
            .unwrap_or_else(TestSignal::silence);
        let source = Counted {
            inner: SidedTone {
                tone,
                side: Arc::clone(&side),
            },
            counters: Arc::clone(&counters),
        };
        let output = open_output(backend, Some(output_id), source)?;
        let input_errors = Arc::new(StreamErrors::default());
        let seen = Arc::clone(&counters);
        let input = backend.open_input(
            &device.id,
            input_spec,
            Box::new(move |samples| match samples {
                InputSamples::F32(data) => seen.record(data),
                InputSamples::I16(data) => seen.record(data),
                InputSamples::U16(data) => seen.record(data),
            }),
            error_callback(&input_errors),
        )?;
        Ok(Self {
            input,
            input_spec,
            input_errors,
            output,
            side,
            counters,
        })
    }

    /// 開いた入力の構成。
    #[must_use]
    pub fn input_spec(&self) -> StreamSpec {
        self.input_spec
    }

    /// 開いた出力の構成。
    #[must_use]
    pub fn output_spec(&self) -> StreamSpec {
        self.output.spec
    }

    /// 入力、出力の順に始める。
    ///
    /// # Errors
    ///
    /// backend が開始に失敗したとき。
    pub fn start(&mut self) -> Result<(), LiveError> {
        self.input.start()?;
        self.output.handle.start()
    }

    /// 両方を止める。片方が失敗しても、もう片方は止める。
    ///
    /// # Errors
    ///
    /// backend が停止に失敗したとき。
    pub fn stop(&mut self) -> Result<(), LiveError> {
        let output = self.output.handle.stop();
        let input = self.input.stop();
        output.and(input)
    }

    /// 以後に送る側を選ぶ。`None` は無音。
    pub fn send(&self, side: Option<Ear>) {
        self.side.store(code(side), Ordering::Relaxed);
    }

    /// 観測した値を取り出して消す。
    pub fn take(&self) -> Observation {
        let counters = &self.counters;
        Observation {
            input_frames: counters.input_frames.swap(0, Ordering::Relaxed),
            output_frames: counters.output_frames.swap(0, Ordering::Relaxed),
            peak: [0, 1]
                .map(|index| f32::from_bits(counters.peak_bits[index].swap(0, Ordering::Relaxed))),
        }
    }

    /// 前回の呼び出し以降に入力と出力の stream が報告した異常。
    #[must_use]
    pub fn take_errors(&self) -> Vec<(Direction, StreamErrorKind)> {
        let input = self.input_errors.take().into_iter();
        let output = self.output.errors.take().into_iter();
        input
            .map(|kind| (Direction::Input, kind))
            .chain(output.map(|kind| (Direction::Output, kind)))
            .collect()
    }
}
