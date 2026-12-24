//! 固定 block の変換ループ（Issue #44、`docs/AUDIO_PIPELINE.md` の 4、5 節）。
//!
//! 入力を [`BLOCK_FRAMES`] frames ずつ processor に渡し、最後の block はゼロで埋める。出力は
//! `process` と `flush` をつないだ列から、先頭の遅延 L を除いて切り出す。長さは padding を含まない
//! 入力長 N を基準にするので、padding の区間に現れる tail は残り、padding 由来の無音は出ない。

use std::fmt;
use std::io::{Read, Seek};

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushStatus, Params, PlanarBuffer};
use audio_io::{SAMPLE_RATE_HZ, WavError, WavReader, WavWriter};

/// 1 回の `process` に渡す frames。processor はこの長さで `prepare` しておく。
pub const BLOCK_FRAMES: usize = 1024;
/// `flush` で取り出す上限（frames）。超える場合は DSP の失敗にする。HRTF の tail（上限 2 秒）に、
/// 共通 DSP chain の reverb の tail（上限 2 秒）と遅延が足されるので、余裕を持たせる。
const MAX_FLUSH_FRAMES: u64 = 200_000;

/// 出力の長さの決め方。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TailMode {
    /// 入力長 N に tail T を足した `N + T` frames。
    #[default]
    Preserve,
    /// 入力長と同じ N frames。
    Trim,
}

/// 変換の失敗。
#[derive(Debug)]
pub enum RenderError {
    /// WAV の読み書きの失敗。
    Wav(WavError),
    /// DSP の失敗。`frame` は入力の時間軸上の位置。
    Dsp(AudioError),
    /// 適用した位置を記録できない。
    PositionLog(std::io::Error),
    /// 呼び出し側が取り消した。出力は確定しない。
    Cancelled,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wav(error) => error.fmt(f),
            Self::Dsp(error) => write!(f, "DSP の処理に失敗しました: {error}"),
            Self::PositionLog(error) => write!(f, "位置ログを書けません: {error}"),
            Self::Cancelled => f.write_str("変換を取り消しました"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<WavError> for RenderError {
    fn from(error: WavError) -> Self {
        Self::Wav(error)
    }
}

impl From<AudioError> for RenderError {
    fn from(error: AudioError) -> Self {
        Self::Dsp(error)
    }
}

/// mono の入力。
pub trait FrameSource {
    /// 最大 `out.len()` frames を書き、その数を返す。0 だけが終端を表す。
    ///
    /// # Errors
    /// 読めない場合と、入力が不正な場合。
    fn read(&mut self, out: &mut [f32]) -> Result<usize, RenderError>;
}

/// stereo の出力。
pub trait FrameSink {
    /// 左右は同じ長さで、[`BLOCK_FRAMES`] 以下。
    ///
    /// # Errors
    /// 書けない場合。
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError>;
}

/// メモリ上の入力。
impl FrameSource for &[f32] {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, RenderError> {
        let (head, rest) = self.split_at(out.len().min(self.len()));
        out[..head.len()].copy_from_slice(head);
        *self = rest;
        Ok(head.len())
    }
}

impl<R: Read + Seek> FrameSource for WavReader<R> {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, RenderError> {
        Ok(self.read_block(out)?)
    }
}

impl FrameSink for WavWriter {
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
        Ok(WavWriter::write(self, left, right)?)
    }
}

/// block ごとの音源の位置。
///
/// [`convert`] は入力のある block ごとに 1 回だけ、`process` の直前に呼ぶ。返した値は
/// その block 全体に使うので、呼んだ後の変更は次の block から効く。flush では呼ばない
/// （processor は直前の block の位置を使う）。位置に追加の ramp はかけない（Issue #9）。
pub trait PositionSource {
    /// 先頭の入力 frame が `start_frame` の block の位置。
    ///
    /// # Errors
    /// 位置を記録できないなど、この block を処理してはならない場合。
    fn position(&mut self, start_frame: u64) -> Result<Params, RenderError>;
}

/// 全 block で同じ位置（固定方向）。
impl PositionSource for Params {
    fn position(&mut self, _: u64) -> Result<Params, RenderError> {
        Ok(*self)
    }
}

/// 変換した長さ（frames）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lengths {
    /// 入力の長さ N。
    pub input_frames: u64,
    /// 書き出した長さ。
    pub output_frames: u64,
    /// 入力長の後ろに足した長さ。`Trim` では 0。
    pub tail_frames: u64,
}

/// `process` と `flush` をつないだ列のうち、論理出力の区間だけを sink に渡す。
struct Stream<'a, S> {
    sink: &'a mut S,
    /// 列の先頭から捨てる frames（L）。
    skip: u64,
    /// これまでに受け取った列の長さ。
    position: u64,
    written: u64,
}

impl<S: FrameSink> Stream<'_, S> {
    /// `left` と `right` を列の続きとして受け取り、位置 `end` より前の分を書く。
    fn push(&mut self, left: &[f32], right: &[f32], end: u64) -> Result<(), RenderError> {
        let start = self.position;
        let len = frames(left.len());
        self.position += len;
        let from = self.skip.saturating_sub(start).min(len);
        let to = end.saturating_sub(start).min(len);
        if from >= to {
            return Ok(());
        }
        let range = index(from)..index(to);
        let (left, right) = (&left[range.clone()], &right[range]);
        if let Some(bad) = left
            .iter()
            .zip(right)
            .position(|(l, r)| !l.is_finite() || !r.is_finite())
        {
            let frame = self.written + frames(bad);
            return Err(AudioError::new(ErrorCode::NonFiniteSample)
                .with_frame(frame)
                .into());
        }
        self.sink.write(left, right)?;
        self.written += to - from;
        Ok(())
    }
}

fn frames(len: usize) -> u64 {
    u64::try_from(len).unwrap_or(u64::MAX)
}

/// block 内の位置。呼び出し側が block 長以下であることを保証する。
fn index(position: u64) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

/// `block` が埋まるか終端になるまで読み、読んだ frames を返す。
///
/// `source` が渡した長さより多い frames を返した場合は、契約違反として `BufferLength` にする。
fn fill(source: &mut impl FrameSource, block: &mut [f32]) -> Result<usize, RenderError> {
    let mut filled = 0;
    while filled < block.len() {
        let rest = &mut block[filled..];
        let capacity = rest.len();
        let read = source.read(rest)?;
        if read == 0 {
            break;
        }
        if read > capacity {
            return Err(AudioError::new(ErrorCode::BufferLength).into());
        }
        filled += read;
    }
    Ok(filled)
}

/// `source` を全部変換して `sink` に書く。
///
/// `processor` は [`BLOCK_FRAMES`] で `prepare` した直後のものを渡す。変換後は再利用する前に
/// `reset` する。各 block の位置は `positions` から取る。
///
/// # Errors
/// 空入力は `InvalidParameter`。`source` と `sink` の失敗はそのまま返す。processor の失敗、
/// 非有限値の出力、`flush` が必要な長さを出さないか上限を超える場合、`source` が渡した長さより
/// 多い frames を返す場合は `Dsp`。失敗の後の `sink` の内容は不完全。
pub fn convert(
    source: &mut impl FrameSource,
    processor: &mut dyn AudioProcessor,
    positions: &mut impl PositionSource,
    tail: TailMode,
    sink: &mut impl FrameSink,
) -> Result<Lengths, RenderError> {
    let timing = processor.timing();
    let latency = frames(timing.latency_frames);
    let extra = match tail {
        TailMode::Preserve => frames(timing.tail_frames),
        TailMode::Trim => 0,
    };

    let mut input = PlanarBuffer::<1>::silent(SAMPLE_RATE_HZ, BLOCK_FRAMES)?;
    let mut output = PlanarBuffer::<2>::silent(SAMPLE_RATE_HZ, BLOCK_FRAMES)?;
    let mut stream = Stream {
        sink,
        skip: latency,
        position: 0,
        written: 0,
    };
    let mut input_frames = 0_u64;

    loop {
        let filled = fill(source, input.mono_mut())?;
        if filled == 0 {
            break;
        }
        input.mono_mut()[filled..].fill(0.0);
        let params = positions.position(input_frames)?;
        let (left, right) = output.stereo_mut();
        processor
            .process(input.mono(), left, right, &params)
            .map_err(|mut error| {
                error.frame = error.frame.map(|frame| frame + input_frames);
                error
            })?;
        input_frames += frames(filled);
        // block が埋まらないのは終端だけなので、そのときは長さが確定する。埋まった block の
        // 出力は、後に入力が続くかによらず、すべて論理出力に入る。
        let is_last = filled < BLOCK_FRAMES;
        let end = if is_last {
            latency + input_frames + extra
        } else {
            u64::MAX
        };
        stream.push(left, right, end)?;
        if is_last {
            break;
        }
    }
    if input_frames == 0 {
        return Err(AudioError::new(ErrorCode::InvalidParameter).into());
    }

    let end = latency + input_frames + extra;
    let mut flushed = 0_u64;
    while stream.position < end {
        let (left, right) = output.stereo_mut();
        let result = processor.flush(left, right)?;
        let valid = result.valid_frames.min(BLOCK_FRAMES);
        flushed += frames(valid);
        stream.push(&left[..valid], &right[..valid], end)?;
        let exhausted = valid == 0 || result.status == FlushStatus::Complete;
        // 上限は、必要な長さに達した回でも確かめる。
        if flushed > MAX_FLUSH_FRAMES || (stream.position < end && exhausted) {
            return Err(AudioError::new(ErrorCode::BackendFailure).into());
        }
    }

    Ok(Lengths {
        input_frames,
        output_frames: stream.written,
        tail_frames: stream.written - input_frames,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::VecDeque;

    use audio_core::{
        AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing,
    };

    use super::{
        BLOCK_FRAMES, FrameSink, FrameSource, Lengths, MAX_FLUSH_FRAMES, PositionSource,
        RenderError, TailMode, convert,
    };

    const L: usize = 128;
    const T: usize = 2000;

    /// 左は L frames、右は L + T frames 遅らせる。応答の長さが分かるので、欠落を検査できる。
    struct Delay {
        timing: Timing,
        left: VecDeque<f32>,
        right: VecDeque<f32>,
        produced: usize,
        fed: usize,
        flush_calls: usize,
        fault: Fault,
        /// `process` が受け取った方位。
        azimuths: Vec<f32>,
        /// `process` の途中で書き換える位置。
        live: Option<std::rc::Rc<Cell<f32>>>,
    }

    /// 注入する失敗。
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Fault {
        None,
        /// 2 block 目の `process` が、block 内の frame 3 で失敗する。
        SecondBlock,
        /// `process` が NaN を出力する。
        NanOutput,
        /// `flush` が 1 frame も出さない。
        StuckFlush,
    }

    impl Delay {
        fn new(latency: usize, tail: usize) -> Self {
            Self {
                timing: Timing {
                    latency_frames: latency,
                    tail_frames: tail,
                },
                left: VecDeque::from(vec![0.0; latency]),
                right: VecDeque::from(vec![0.0; latency + tail]),
                produced: 0,
                fed: 0,
                flush_calls: 0,
                fault: Fault::None,
                azimuths: Vec::new(),
                live: None,
            }
        }

        fn with_fault(fault: Fault) -> Self {
            Self {
                fault,
                ..Self::new(L, T)
            }
        }

        fn step(&mut self, x: f32) -> (f32, f32) {
            self.left.push_back(x);
            self.right.push_back(x);
            self.produced += 1;
            (
                self.left.pop_front().expect("1 つ積んだ"),
                self.right.pop_front().expect("1 つ積んだ"),
            )
        }
    }

    impl AudioProcessor for Delay {
        fn timing(&self) -> Timing {
            self.timing
        }

        fn prepare(&mut self, _: u32, _: usize) -> Result<(), AudioError> {
            Ok(())
        }

        fn process(
            &mut self,
            mono: &[f32],
            left: &mut [f32],
            right: &mut [f32],
            params: &Params,
        ) -> Result<(), AudioError> {
            // 固定の block 長でなければ失敗させる。
            if [mono.len(), left.len(), right.len()] != [BLOCK_FRAMES; 3] {
                return Err(AudioError::new(ErrorCode::BufferLength));
            }
            if self.fault == Fault::SecondBlock && self.fed > 0 {
                return Err(AudioError::new(ErrorCode::BackendFailure).with_frame(3));
            }
            self.fed += BLOCK_FRAMES;
            // block の途中で新しい位置が与えられても、この block の値は変わらない。
            if let Some(live) = &self.live {
                live.set(live.get() + 10.0);
            }
            self.azimuths.push(params.azimuth_deg);
            for ((&x, l), r) in mono.iter().zip(left).zip(right) {
                (*l, *r) = self.step(x);
                if self.fault == Fault::NanOutput {
                    *l = f32::NAN;
                }
            }
            Ok(())
        }

        fn flush(
            &mut self,
            left: &mut [f32],
            right: &mut [f32],
        ) -> Result<FlushResult, AudioError> {
            self.flush_calls += 1;
            let total = self.timing.latency_frames + self.fed + self.timing.tail_frames;
            let valid = if self.fault == Fault::StuckFlush {
                0
            } else {
                left.len().min(total - self.produced)
            };
            for (l, r) in left.iter_mut().zip(right.iter_mut()).take(valid) {
                (*l, *r) = self.step(0.0);
            }
            let status = if self.produced >= total {
                FlushStatus::Complete
            } else {
                FlushStatus::Remaining
            };
            Ok(FlushResult {
                valid_frames: valid,
                status,
            })
        }

        fn reset(&mut self) -> Result<(), AudioError> {
            Ok(())
        }
    }

    /// `chunk` frames ずつしか返さない入力。
    struct Slice<'a> {
        rest: &'a [f32],
        chunk: usize,
    }

    impl FrameSource for Slice<'_> {
        fn read(&mut self, out: &mut [f32]) -> Result<usize, RenderError> {
            let n = out.len().min(self.chunk).min(self.rest.len());
            out[..n].copy_from_slice(&self.rest[..n]);
            self.rest = &self.rest[n..];
            Ok(n)
        }
    }

    #[derive(Default)]
    struct Collected {
        left: Vec<f32>,
        right: Vec<f32>,
    }

    impl FrameSink for Collected {
        fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
            self.left.extend_from_slice(left);
            self.right.extend_from_slice(right);
            Ok(())
        }
    }

    /// 0 を含まないので、欠落や padding の混入が値で分かる入力。
    fn signal(len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| f32::from(u16::try_from(i % 1000).expect("1000 未満") + 1) / 2000.0)
            .collect()
    }

    fn params() -> Params {
        Params {
            azimuth_deg: 0.0,
            elevation_deg: 0.0,
            distance_m: 1.0,
        }
    }

    fn run(
        input: &[f32],
        chunk: usize,
        processor: &mut Delay,
        tail: TailMode,
    ) -> Result<(Lengths, Collected), RenderError> {
        let mut source = Slice { rest: input, chunk };
        let mut sink = Collected::default();
        let lengths = convert(&mut source, processor, &mut params(), tail, &mut sink)?;
        Ok((lengths, sink))
    }

    fn bits(samples: &[f32]) -> Vec<u32> {
        samples.iter().map(|v| v.to_bits()).collect()
    }

    /// `head` frames の無音、入力、無音の順に並べて `len` にした列。
    fn delayed(input: &[f32], head: usize, len: usize) -> Vec<f32> {
        let mut out = vec![0.0; head];
        out.extend_from_slice(input);
        out.resize(len, 0.0);
        out
    }

    /// 10 秒の入力と block 長の前後で、長さと全 sample を確かめる。
    #[test]
    fn no_input_frame_is_lost_in_preserve_and_trim() {
        for (latency, tail) in [(L, T), (0, 0), (256, 100)] {
            for n in [1, 1023, 1024, 1025, 480_000] {
                let input = signal(n);
                for (mode, len) in [(TailMode::Preserve, n + tail), (TailMode::Trim, n)] {
                    let mut processor = Delay::new(latency, tail);
                    let label = format!("L={latency} T={tail} N={n} {mode:?}");
                    let (lengths, out) =
                        run(&input, BLOCK_FRAMES, &mut processor, mode).expect("成功する");
                    let expected = Lengths {
                        input_frames: u64::try_from(n).expect("u64"),
                        output_frames: u64::try_from(len).expect("u64"),
                        tail_frames: u64::try_from(len - n).expect("u64"),
                    };
                    assert_eq!(lengths, expected, "{label}");
                    assert_eq!(
                        bits(&out.left),
                        bits(&delayed(&input, 0, len)),
                        "{label} 左"
                    );
                    let mut right = delayed(&input, tail, n + tail);
                    right.truncate(len);
                    assert_eq!(bits(&out.right), bits(&right), "{label} 右");
                }
            }
        }
    }

    /// `docs/AUDIO_PIPELINE.md` の表の flush の回数。
    #[test]
    fn flush_is_called_only_as_often_as_needed() {
        for (n, preserve, trim) in [(1, 2, 0), (1024, 3, 1), (1025, 2, 0)] {
            for (mode, calls) in [(TailMode::Preserve, preserve), (TailMode::Trim, trim)] {
                let mut processor = Delay::new(L, T);
                run(&signal(n), BLOCK_FRAMES, &mut processor, mode).expect("成功する");
                assert_eq!(processor.flush_calls, calls, "N={n} {mode:?}");
            }
        }
    }

    #[test]
    fn short_reads_are_accumulated_into_full_blocks() {
        let input = signal(5000);
        let (lengths, out) =
            run(&input, 300, &mut Delay::new(L, T), TailMode::Preserve).expect("成功する");
        assert_eq!(lengths.output_frames, 7000, "長さ");
        assert_eq!(bits(&out.left), bits(&delayed(&input, 0, 7000)), "左");
    }

    /// 呼ばれた block の先頭 frame を記録し、共有の値を方位にする。
    struct Live {
        azimuth: std::rc::Rc<Cell<f32>>,
        starts: Vec<u64>,
    }

    impl PositionSource for Live {
        fn position(&mut self, start_frame: u64) -> Result<Params, RenderError> {
            self.starts.push(start_frame);
            Ok(Params {
                azimuth_deg: self.azimuth.get(),
                ..params()
            })
        }
    }

    #[test]
    fn a_position_given_during_a_block_applies_from_the_next_block() {
        let azimuth = std::rc::Rc::new(Cell::new(0.0));
        let mut positions = Live {
            azimuth: std::rc::Rc::clone(&azimuth),
            starts: Vec::new(),
        };
        let mut processor = Delay::new(L, T);
        processor.live = Some(azimuth);
        let input = signal(3000);
        let mut source = input.as_slice();
        let mut sink = Collected::default();
        convert(
            &mut source,
            &mut processor,
            &mut positions,
            TailMode::Preserve,
            &mut sink,
        )
        .expect("成功する");
        assert_eq!(positions.starts, [0, 1024, 2048], "block ごとに先頭で 1 回");
        assert_eq!(
            processor
                .azimuths
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            [0.0_f32, 10.0, 20.0].map(f32::to_bits),
            "途中の変更は次の block から"
        );
    }

    #[test]
    fn empty_input_is_an_invalid_parameter() {
        let error = run(&[], 1, &mut Delay::new(L, T), TailMode::Preserve).err();
        assert!(
            matches!(&error, Some(RenderError::Dsp(e)) if e.code == ErrorCode::InvalidParameter),
            "{error:?}"
        );
    }

    fn dsp_error(input: &[f32], fault: Fault) -> AudioError {
        let mut processor = Delay::with_fault(fault);
        match run(input, BLOCK_FRAMES, &mut processor, TailMode::Preserve) {
            Err(RenderError::Dsp(error)) => error,
            other => panic!("DSP の失敗にならない: {:?}", other.map(|(l, _)| l)),
        }
    }

    #[test]
    fn processor_error_position_is_on_the_input_timeline() {
        let error = dsp_error(&signal(3000), Fault::SecondBlock);
        assert_eq!(
            (error.code, error.frame),
            (ErrorCode::BackendFailure, Some(1027)),
            "block の開始位置を足す"
        );
    }

    #[test]
    fn non_finite_output_is_a_dsp_error() {
        let error = dsp_error(&signal(10), Fault::NanOutput);
        assert_eq!(error.code, ErrorCode::NonFiniteSample, "{error}");
    }

    #[test]
    fn flush_without_progress_is_a_dsp_error() {
        let error = dsp_error(&signal(10), Fault::StuckFlush);
        assert_eq!(error.code, ErrorCode::BackendFailure, "無限に繰り返さない");
    }

    /// `chunk` frames を書いた後、渡された buffer より `excess` frames 多い数を返す入力。
    struct Overflowing {
        chunk: usize,
        excess: usize,
        calls_before: usize,
    }

    impl FrameSource for Overflowing {
        fn read(&mut self, out: &mut [f32]) -> Result<usize, RenderError> {
            if self.calls_before > 0 {
                self.calls_before -= 1;
                out[..self.chunk].fill(0.5);
                return Ok(self.chunk);
            }
            out.fill(0.5);
            Ok(out.len().saturating_add(self.excess))
        }
    }

    /// `docs/AUDIO_PIPELINE.md` の 9 節: `out.len()` を超える戻り値は `BufferLength`。
    #[test]
    fn source_returning_more_than_the_buffer_is_a_buffer_length_error() {
        for (calls_before, excess) in [(0, 1), (1, 1), (1, usize::MAX)] {
            let mut source = Overflowing {
                chunk: 300,
                excess,
                calls_before,
            };
            let mut sink = Collected::default();
            let error = convert(
                &mut source,
                &mut Delay::new(L, T),
                &mut params(),
                TailMode::Preserve,
                &mut sink,
            )
            .err();
            assert!(
                matches!(&error, Some(RenderError::Dsp(e)) if e.code == ErrorCode::BufferLength),
                "calls_before={calls_before} excess={excess}: {error:?}"
            );
        }
    }

    /// 上限ちょうどの `flush` は成功し、1 frame でも超えれば、必要な長さに達した回でも失敗する。
    #[test]
    fn flush_limit_applies_even_when_the_required_length_is_reached() {
        let limit = usize::try_from(MAX_FLUSH_FRAMES).expect("usize");
        // 入力が 1 block ちょうどで遅延がないので、flush で取り出す長さは tail に等しい。
        let input = signal(BLOCK_FRAMES);
        let mut processor = Delay::new(0, limit);
        let (lengths, _) = run(&input, BLOCK_FRAMES, &mut processor, TailMode::Preserve)
            .expect("上限ちょうどは成功する");
        assert_eq!(lengths.tail_frames, MAX_FLUSH_FRAMES, "tail の長さ");

        let mut processor = Delay::new(0, limit + 1);
        let error = run(&input, BLOCK_FRAMES, &mut processor, TailMode::Preserve)
            .map(|(lengths, _)| lengths)
            .err();
        assert!(
            matches!(&error, Some(RenderError::Dsp(e)) if e.code == ErrorCode::BackendFailure),
            "{error:?}"
        );
    }
}
