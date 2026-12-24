//! 48 kHz mono の PCM16 / float32 WAV のストリーミング読み出し（Issue #42）。
//!
//! 全体をメモリに読み込まず、呼び出し側の buffer の大きさずつ読む。

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crate::{SAMPLE_RATE_HZ, WavError};

/// 対応する入力のサンプル形式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    /// 符号付き PCM 16bit。32768 で割って f32 にする。
    Pcm16,
    /// IEEE float 32bit。値を変えない。
    Float32,
}

/// OS の読み出しエラーを記録する reader。
///
/// hound は「データが途中で終わる」ことも `io::Error` で返すので、OS の失敗と区別するために使う。
#[derive(Debug)]
struct Source<R> {
    input: BufReader<R>,
    failure: Arc<OnceLock<(io::ErrorKind, String)>>,
}

impl<R: Read> Read for Source<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.input.read(buf).inspect_err(|error| {
            if error.kind() != io::ErrorKind::Interrupted {
                // 2 回目以降の失敗は、最初の原因を残せばよいので捨てる。
                let _ = self.failure.set((error.kind(), error.to_string()));
            }
        })
    }
}

/// 入力 WAV の reader。既定はファイルから読む。
pub struct WavReader<R = File> {
    inner: hound::WavReader<Source<R>>,
    failure: Arc<OnceLock<(io::ErrorKind, String)>>,
    format: InputFormat,
    frames: u64,
    position: u64,
}

impl<R> std::fmt::Debug for WavReader<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavReader")
            .field("format", &self.format)
            .field("frames", &self.frames)
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}

/// hound のエラーを分類する。`frame` は読み出し中の位置。
fn map_error(
    error: &hound::Error,
    failure: &OnceLock<(io::ErrorKind, String)>,
    truncated: WavError,
) -> WavError {
    if let Some((kind, message)) = failure.get() {
        return WavError::Io(io::Error::new(*kind, message.clone()));
    }
    match error {
        hound::Error::IoError(_) => truncated,
        &hound::Error::FormatError(reason) => WavError::InvalidHeader(reason),
        _ => WavError::UnsupportedEncoding,
    }
}

/// 先頭 4 バイトで RF64（BW64）を判定してから、位置を先頭に戻す。
fn reject_rf64<R: Read + Seek>(input: &mut BufReader<R>) -> Result<(), WavError> {
    let mut magic = Vec::with_capacity(4);
    input.by_ref().take(4).read_to_end(&mut magic)?;
    if magic == b"RF64" || magic == b"BW64" {
        return Err(WavError::Rf64);
    }
    input.seek(SeekFrom::Start(0))?;
    Ok(())
}

impl WavReader {
    /// `path` を開き、header を検査する。音声データはまだ読まない。
    ///
    /// # Errors
    /// 対応外の形式、壊れた header、空の入力は入力の誤り。開けない、読めない場合は `Io`。
    pub fn open(path: &Path) -> Result<Self, WavError> {
        Self::from_source(File::open(path)?)
    }
}

impl<R: Read + Seek> WavReader<R> {
    /// `input` の先頭から読み、header を検査する。音声データはまだ読まない。
    ///
    /// ファイルのパスがない入力（ブラウザで選んだファイルなど）に使う。
    ///
    /// # Errors
    /// [`open`](WavReader::open) と同じ。
    pub fn from_source(input: R) -> Result<Self, WavError> {
        let mut input = BufReader::new(input);
        reject_rf64(&mut input)?;
        let failure = Arc::new(OnceLock::new());
        let source = Source {
            input,
            failure: Arc::clone(&failure),
        };
        let inner = hound::WavReader::new(source).map_err(|error| {
            let truncated = WavError::InvalidHeader("header が途中で終わっている");
            map_error(&error, &failure, truncated)
        })?;

        let spec = inner.spec();
        if spec.channels != 1 {
            return Err(WavError::UnsupportedChannels(spec.channels));
        }
        if spec.sample_rate != SAMPLE_RATE_HZ {
            return Err(WavError::UnsupportedSampleRate(spec.sample_rate));
        }
        let format = match (spec.sample_format, spec.bits_per_sample) {
            (hound::SampleFormat::Int, 16) => InputFormat::Pcm16,
            (hound::SampleFormat::Float, 32) => InputFormat::Float32,
            (sample_format, bits) => {
                return Err(WavError::UnsupportedSampleFormat {
                    bits,
                    float: sample_format == hound::SampleFormat::Float,
                });
            }
        };
        let frames = u64::from(inner.duration());
        if frames == 0 {
            return Err(WavError::Empty);
        }
        Ok(Self {
            inner,
            failure,
            format,
            frames,
            position: 0,
        })
    }

    /// 入力のサンプル形式。
    #[must_use]
    pub const fn format(&self) -> InputFormat {
        self.format
    }

    /// header が示す全体の長さ（frames）。
    #[must_use]
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// 最大 `out.len()` frames を読み、読んだ frames を返す。終端では 0 を返す。
    ///
    /// # Errors
    /// 途中で終わるデータ、NaN/Inf、絶対値が 1 を超える値は、frame 位置付きの入力の誤り。
    /// OS の読み出しの失敗は `Io`。エラーの後の読み出しの結果は保証しない。
    pub fn read_block(&mut self, out: &mut [f32]) -> Result<usize, WavError> {
        match self.format {
            InputFormat::Pcm16 => self.read_samples(out, |value: i16| f32::from(value) / 32_768.0),
            InputFormat::Float32 => self.read_samples(out, |value: f32| value),
        }
    }

    fn read_samples<S: hound::Sample>(
        &mut self,
        out: &mut [f32],
        convert: impl Fn(S) -> f32,
    ) -> Result<usize, WavError> {
        let mut read = 0;
        let mut samples = self.inner.samples::<S>();
        for slot in out {
            let Some(sample) = samples.next() else {
                break;
            };
            let frame = self.position;
            let value = convert(sample.map_err(|error| {
                map_error(&error, &self.failure, WavError::Truncated { frame })
            })?);
            if !value.is_finite() {
                return Err(WavError::NonFiniteSample { frame });
            }
            if value.abs() > 1.0 {
                return Err(WavError::SampleOutOfRange { frame });
            }
            *slot = value;
            self.position += 1;
            read += 1;
        }
        Ok(read)
    }
}
