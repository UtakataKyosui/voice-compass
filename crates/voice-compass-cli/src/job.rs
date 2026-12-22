//! ファイルからファイルへの 1 回の変換（Issue #46）。
//!
//! CLI の引数とレポートの形式は知らない。入力の検査、processor の用意、出力の作成、変換、
//! 確定の順に進め、どこで失敗しても既存の出力は変わらない。

use std::fmt;
use std::path::PathBuf;

use audio_core::{AudioError, Params};
use audio_io::{Overwrite, WavError, WavErrorKind, WavReader, WavWriter, WriteOptions};

use crate::convert::{Lengths, RenderError, TailMode, convert};
use crate::engine::{self, EngineError, EngineKind, TestEnginePolicy};
use crate::output::{GainDb, OutputStage};

/// 変換の指定。
#[derive(Debug, Clone)]
pub struct Request {
    /// 入力の WAV。
    pub input: PathBuf,
    /// 出力の WAV。
    pub output: PathBuf,
    /// 音源の位置。
    pub params: Params,
    /// 出力の長さの決め方。
    pub tail: TailMode,
    /// 出力ゲイン。
    pub gain: GainDb,
    /// 既存の出力の扱い。
    pub overwrite: Overwrite,
    /// HRTF がないときの扱い。
    pub engine_policy: TestEnginePolicy,
}

/// 成功した変換の結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outcome {
    /// 入力、出力、tail の長さ。
    pub lengths: Lengths,
    /// 出力の絶対値の最大。
    pub peak: f32,
    /// 制限した sample の数。
    pub limited_samples: u64,
    /// 使った processor の名前。
    pub engine: &'static str,
    /// 使った processor の種類。
    pub engine_kind: EngineKind,
}

/// 失敗の分類。終了コードに対応する。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// 引数と入力の仕様の誤り。
    Input,
    /// ファイルの読み書きの失敗。
    Io,
    /// DSP の失敗。
    Dsp,
}

/// 変換の失敗。
#[derive(Debug)]
pub enum JobError {
    /// 位置の指定が範囲外。
    Params(AudioError),
    /// processor を用意できない。
    Engine(EngineError),
    /// 読み込み、DSP、書き出しの失敗。
    Render(RenderError),
}

impl JobError {
    /// 失敗の分類。
    #[must_use]
    pub const fn kind(&self) -> FailureKind {
        match self {
            Self::Params(_) => FailureKind::Input,
            Self::Render(RenderError::Wav(error)) => match error.kind() {
                WavErrorKind::Input => FailureKind::Input,
                WavErrorKind::Io => FailureKind::Io,
                WavErrorKind::Internal => FailureKind::Dsp,
            },
            Self::Engine(_) | Self::Render(RenderError::Dsp(_)) => FailureKind::Dsp,
        }
    }
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Params(_) => f.write_str(
                "位置の指定が範囲外です。仰角は -90〜90、距離は 0.1〜10 m にしてください",
            ),
            Self::Engine(error) => error.fmt(f),
            Self::Render(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for JobError {}

impl From<RenderError> for JobError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}

impl From<WavError> for JobError {
    fn from(error: WavError) -> Self {
        Self::Render(error.into())
    }
}

/// `request` のとおりに変換して、出力を確定する。
///
/// # Errors
/// 指定、入力、processor、DSP、書き出しのいずれかの失敗。失敗した場合は出力を作らず、
/// 既存の出力を変えない。
pub fn render_file(request: &Request) -> Result<Outcome, JobError> {
    request.params.validate().map_err(JobError::Params)?;
    let mut reader = WavReader::open(&request.input)?;
    let mut engine = engine::create(request.engine_policy).map_err(JobError::Engine)?;
    let options = WriteOptions {
        input: Some(&request.input),
        overwrite: request.overwrite,
        ..WriteOptions::default()
    };
    let mut writer = WavWriter::create(&request.output, options)?;
    // 長い入力を処理してから上限で失敗しないように、先に確かめる。
    let tail = match request.tail {
        TailMode::Preserve => engine.processor.timing().tail_frames,
        TailMode::Trim => 0,
    };
    let tail = u64::try_from(tail).unwrap_or(u64::MAX);
    writer.ensure_capacity(reader.frames().saturating_add(tail))?;

    let mut stage = OutputStage::new(&mut writer, request.gain)
        .map_err(|error| JobError::Render(error.into()))?;
    let lengths = convert(
        &mut reader,
        engine.processor.as_mut(),
        &mut { request.params },
        request.tail,
        &mut stage,
    )?;
    let (peak, limited_samples) = (stage.peak(), stage.limited_samples());
    writer.finalize()?;
    Ok(Outcome {
        lengths,
        peak,
        limited_samples,
        engine: engine.name,
        engine_kind: engine.kind,
    })
}
