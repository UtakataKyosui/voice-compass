//! ファイルからファイルへの 1 回の変換（Issue #46、#58）。
//!
//! CLI の引数とレポートの形式は知らない。入力と軌跡の検査、processor の用意、出力の作成、変換、
//! 確定の順に進め、どこで失敗しても、取り消しても、既存の出力は変わらず、途中のファイルも残さない。

use std::fmt;
use std::fs;
use std::io::{self, Read, Seek, Write as _};
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};

use audio_core::{AudioError, Params};
use audio_io::{Overwrite, WavError, WavErrorKind, WavReader, WavWriter, WriteOptions};
use effects::{Chain, ChainSettings};
use trajectory::{Trajectory, TrajectoryError};

use crate::convert::{FrameSink, Lengths, PositionSource, RenderError, TailMode, convert};
use crate::engine::{self, Engine, EngineError, EngineKind, TestEnginePolicy};
use crate::output::{GainDb, OutputStage};
use crate::positions::{TrajectoryPositions, Unlogged};
use crate::sidecar::Staged;

/// 音源の位置の指定。
#[derive(Debug, Clone, PartialEq)]
pub enum Placement {
    /// 全体で同じ位置。
    Fixed(Params),
    /// 軌跡 JSON に従う。
    Trajectory {
        /// 軌跡 JSON。
        path: PathBuf,
        /// 位置ログの出力先。`None` は出力の拡張子を `positions.jsonl` にしたパス。
        log: Option<PathBuf>,
    },
    /// 軌跡に従い、位置ログと軌跡の写しは書かない。出力の WAV だけを作る（デスクトップアプリ）。
    TrajectoryWithoutLog(TrajectorySource),
}

/// 軌跡 JSON の渡し方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrajectorySource {
    /// ファイル。
    File(PathBuf),
    /// メモリ上の JSON。
    Json(String),
}

/// 変換の指定。
#[derive(Debug, Clone)]
pub struct Request {
    /// 入力の WAV。
    pub input: PathBuf,
    /// 出力の WAV。
    pub output: PathBuf,
    /// 音源の位置。
    pub placement: Placement,
    /// 出力の長さの決め方。
    pub tail: TailMode,
    /// 出力ゲイン。
    pub gain: GainDb,
    /// 既存の出力の扱い。位置ログと軌跡の写しにも使う。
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

/// 変換の途中経過。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// 処理を終えた入力の長さ（frames）。
    pub processed_frames: u64,
    /// 入力の長さ（frames）。
    pub total_frames: u64,
}

/// 途中経過を受け取る関数。[`ControlFlow::Break`] を返すと、そこで変換を取り消す。
pub type Observer<'a> = dyn FnMut(Progress) -> ControlFlow<()> + 'a;

/// `observe` に途中経過を伝え、取消なら失敗にする。
fn report(observe: &mut Observer<'_>, progress: Progress) -> Result<(), RenderError> {
    match observe(progress) {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(()) => Err(RenderError::Cancelled),
    }
}

/// block の処理の前に毎回、途中経過を伝えてから位置を返す。
struct Observed<'a, 'b, P> {
    positions: &'a mut P,
    observe: &'a mut Observer<'b>,
    total_frames: u64,
}

impl<P: PositionSource> PositionSource for Observed<'_, '_, P> {
    fn position(&mut self, start_frame: u64) -> Result<audio_core::Params, RenderError> {
        let progress = Progress {
            processed_frames: start_frame,
            total_frames: self.total_frames,
        };
        report(self.observe, progress)?;
        self.positions.position(start_frame)
    }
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
    /// 呼び出し側が取り消した。[`render_file_observed`] でだけ起きる。
    Cancelled,
}

/// 変換の失敗。
#[derive(Debug)]
pub enum JobError {
    /// 位置の指定が範囲外。
    Params(AudioError),
    /// 軌跡の内容が不正。
    Trajectory(TrajectoryError),
    /// 軌跡のファイルを読めない。
    TrajectoryFile(io::Error),
    /// 入力、軌跡、出力、位置ログ、軌跡の写しのうち、2 つが同じファイルを指す。
    PathConflict(PathBuf),
    /// 位置ログか軌跡の写しの出力先が既にある。
    SidecarExists(PathBuf),
    /// 位置ログか軌跡の写しを書けない。
    Sidecar(io::Error),
    /// processor を用意できない。
    Engine(EngineError),
    /// 読み込み、DSP、書き出しの失敗。
    Render(RenderError),
}

impl JobError {
    /// 失敗の分類。
    #[must_use]
    pub fn kind(&self) -> FailureKind {
        match self {
            Self::Params(_)
            | Self::Trajectory(_)
            | Self::PathConflict(_)
            | Self::SidecarExists(_) => FailureKind::Input,
            // UTF-8 でない内容は、入力の誤りにする。
            Self::TrajectoryFile(error) if error.kind() == io::ErrorKind::InvalidData => {
                FailureKind::Input
            }
            Self::TrajectoryFile(_)
            | Self::Sidecar(_)
            | Self::Render(RenderError::PositionLog(_)) => FailureKind::Io,
            Self::Render(RenderError::Wav(error)) => match error.kind() {
                WavErrorKind::Input => FailureKind::Input,
                WavErrorKind::Io => FailureKind::Io,
                WavErrorKind::Internal => FailureKind::Dsp,
            },
            Self::Engine(_) | Self::Render(RenderError::Dsp(_)) => FailureKind::Dsp,
            Self::Render(RenderError::Cancelled) => FailureKind::Cancelled,
        }
    }
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Params(_) => f.write_str(
                "位置の指定が範囲外です。仰角は -90〜90、距離は 0.1〜10 m にしてください",
            ),
            Self::Trajectory(error) => write!(f, "軌跡が不正です: {error}"),
            Self::TrajectoryFile(error) => write!(f, "軌跡を読めません: {error}"),
            Self::PathConflict(path) => write!(
                f,
                "入力、軌跡、出力、位置ログ、軌跡の写しは別のファイルにしてください: {}",
                path.display()
            ),
            Self::SidecarExists(path) => write!(
                f,
                "出力が既にあります（置き換えるには --overwrite）: {}",
                path.display()
            ),
            Self::Sidecar(error) => write!(f, "位置ログか軌跡の写しを書けません: {error}"),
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

/// 読み込んだ位置の指定。
enum Source {
    Fixed(Params),
    Trajectory(Box<Loaded>),
    Unlogged(Box<Trajectory>),
}

/// 読み込んで検査した軌跡。
struct Loaded {
    trajectory: Trajectory,
    /// ファイルの内容そのまま。写しに使う。
    source: String,
    path: PathBuf,
    log: PathBuf,
    copy: PathBuf,
}

/// まだないディレクトリを作った後に指す先と同じになるように、`..` と symlink を解決したパス。
///
/// `missing/../in.wav` は `missing` を作るまで開けないが、書き出しの前には作られる。存在する
/// 部分は正規化し、存在しない部分は作ると実ディレクトリになるので、字面のとおりにたどる。
fn resolved(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut real = PathBuf::new();
    for component in absolute.components() {
        if component == Component::ParentDir {
            real.pop();
        } else {
            real.push(component);
            if let Ok(canonical) = fs::canonicalize(&real) {
                real = canonical;
            }
        }
    }
    real
}

fn same_target(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolved(a), resolved(b));
    a == b || audio_io::same_file(&a, &b)
}

/// 書き出す 3 つのファイルが、互いにも読み込むファイルとも重ならないことを確かめる。
fn check_paths(request: &Request, loaded: &Loaded) -> Result<(), JobError> {
    let written = [&request.output, &loaded.log, &loaded.copy];
    let read = [&request.input, &loaded.path];
    for (index, target) in written.iter().enumerate() {
        let others = read.iter().chain(&written[index + 1..]);
        for other in others {
            if same_target(target, other) {
                return Err(JobError::PathConflict((*target).clone()));
            }
        }
    }
    for target in [&loaded.log, &loaded.copy] {
        if target.is_dir() {
            return Err(JobError::Sidecar(io::Error::from(
                io::ErrorKind::IsADirectory,
            )));
        }
        // 壊れた symlink も「ある」に数えるため、link をたどらない。
        if request.overwrite == Overwrite::Deny && fs::symlink_metadata(target).is_ok() {
            return Err(JobError::SidecarExists(target.clone()));
        }
    }
    Ok(())
}

fn load(request: &Request) -> Result<Source, JobError> {
    let (path, log) = match &request.placement {
        Placement::Fixed(params) => {
            params.validate().map_err(JobError::Params)?;
            return Ok(Source::Fixed(*params));
        }
        Placement::Trajectory { path, log } => (path, log),
        Placement::TrajectoryWithoutLog(source) => {
            let json = match source {
                TrajectorySource::File(path) => {
                    if same_target(&request.output, path) {
                        return Err(JobError::PathConflict(request.output.clone()));
                    }
                    fs::read_to_string(path).map_err(JobError::TrajectoryFile)?
                }
                TrajectorySource::Json(json) => json.clone(),
            };
            let trajectory = Trajectory::parse(&json).map_err(JobError::Trajectory)?;
            return Ok(Source::Unlogged(Box::new(trajectory)));
        }
    };
    let source = fs::read_to_string(path).map_err(JobError::TrajectoryFile)?;
    let trajectory = Trajectory::parse(&source).map_err(JobError::Trajectory)?;
    Ok(Source::Trajectory(Box::new(Loaded {
        trajectory,
        source,
        path: path.clone(),
        log: log
            .clone()
            .unwrap_or_else(|| request.output.with_extension("positions.jsonl")),
        copy: request.output.with_extension("trajectory.json"),
    })))
}

/// 変換に使う開いた入出力。
struct Session<'a> {
    reader: WavReader,
    engine: Engine,
    writer: WavWriter,
    request: &'a Request,
    /// 出力段で掛けるゲイン。chain を通すときは chain が掛けるので 1 倍にする。
    gain: GainDb,
}

/// `reader` を変換して `sink` に書き、確定はしない。確定の直前まで取消を受け付ける。
pub(crate) fn convert_observed<R: Read + Seek>(
    reader: &mut WavReader<R>,
    engine: &mut Engine,
    sink: &mut impl FrameSink,
    (tail, gain): (TailMode, GainDb),
    positions: &mut impl PositionSource,
    observe: &mut Observer<'_>,
) -> Result<Outcome, JobError> {
    let total_frames = reader.frames();
    let mut stage = OutputStage::new(sink, gain).map_err(|error| JobError::Render(error.into()))?;
    let lengths = convert(
        reader,
        engine.processor.as_mut(),
        &mut Observed {
            positions,
            observe: &mut *observe,
            total_frames,
        },
        tail,
        &mut stage,
    )?;
    // flush の後、確定の前にもう一度だけ確かめる。これより後の取消は受け付けない。
    let done = Progress {
        processed_frames: total_frames,
        total_frames,
    };
    report(observe, done)?;
    Ok(Outcome {
        lengths,
        peak: stage.peak(),
        limited_samples: stage.limited_samples(),
        engine: engine.name,
        engine_kind: engine.kind,
    })
}

/// processor と、出力段で掛けるゲインを用意する。chain を通すときは chain がゲインを掛けるので、
/// 出力段は 1 倍にする。
pub(crate) fn prepare(
    policy: TestEnginePolicy,
    chain: Option<ChainSettings>,
    gain: GainDb,
) -> Result<(Engine, GainDb), JobError> {
    let prepared = match chain {
        None => engine::create(policy).map(|engine| (engine, gain)),
        Some(settings) => engine::create_with(policy, &|hrtf| Box::new(Chain::new(hrtf, settings)))
            .map(|engine| (engine, GainDb::UNITY)),
    };
    prepared.map_err(JobError::Engine)
}

/// 出力の長さ（frames）。長い入力を処理してから上限で失敗しないように、変換の前に使う。
pub(crate) fn expected_frames(input_frames: u64, engine: &Engine, tail: TailMode) -> u64 {
    let tail = match tail {
        TailMode::Preserve => engine.processor.timing().tail_frames,
        TailMode::Trim => 0,
    };
    input_frames.saturating_add(u64::try_from(tail).unwrap_or(u64::MAX))
}

impl Session<'_> {
    fn convert(
        &mut self,
        positions: &mut impl PositionSource,
        observe: &mut Observer<'_>,
    ) -> Result<Outcome, JobError> {
        convert_observed(
            &mut self.reader,
            &mut self.engine,
            &mut self.writer,
            (self.request.tail, self.gain),
            positions,
            observe,
        )
    }

    /// 出力の WAV だけを作る変換。
    fn render_alone(
        mut self,
        positions: &mut impl PositionSource,
        observe: &mut Observer<'_>,
    ) -> Result<Outcome, JobError> {
        let outcome = self.convert(positions, observe)?;
        self.writer.finalize()?;
        Ok(outcome)
    }

    /// 位置ログと軌跡の写しを伴う変換。WAV の確定に失敗したら、置いた 2 つも元に戻す。
    fn render_trajectory(
        mut self,
        loaded: &Loaded,
        observe: &mut Observer<'_>,
    ) -> Result<Outcome, JobError> {
        let mut log = Staged::create(&loaded.log).map_err(JobError::Sidecar)?;
        let mut copy = Staged::create(&loaded.copy).map_err(JobError::Sidecar)?;
        copy.writer()
            .write_all(loaded.source.as_bytes())
            .map_err(JobError::Sidecar)?;
        let mut positions = TrajectoryPositions::new(&loaded.trajectory, log.writer());
        let outcome = self.convert(&mut positions, observe)?;

        let overwrite = self.request.overwrite;
        let publish = |staged: Staged| {
            let target = staged.target().to_path_buf();
            staged.publish(overwrite).map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    JobError::SidecarExists(target)
                } else {
                    JobError::Sidecar(error)
                }
            })
        };
        let published = (publish(log)?, publish(copy)?);
        self.writer.finalize()?;
        published.0.keep();
        published.1.keep();
        Ok(outcome)
    }
}

/// `request` のとおりに変換して、出力を確定する。
///
/// # Errors
/// 指定、入力、軌跡、processor、DSP、書き出しのいずれかの失敗。失敗した場合は出力を作らず、
/// 既存の出力を変えない。
pub fn render_file(request: &Request) -> Result<Outcome, JobError> {
    render(request, None, &mut |_| ControlFlow::Continue(()))
}

/// [`render_file`] と同じ変換を、共通 DSP chain（[`Chain`]）を通して行う。ライブ処理と同じ実装を
/// 使う。ゲインは chain が limiter の前で掛けるので、`request.gain` は使わず
/// `settings.master_gain` を使う。chain が先に制限するので、`limited_samples` は通常 0 になる。
///
/// # Errors
/// [`render_file`] と同じ。
pub fn render_file_with_chain(
    request: &Request,
    settings: &ChainSettings,
) -> Result<Outcome, JobError> {
    render(request, Some(*settings), &mut |_| ControlFlow::Continue(()))
}

/// [`render_file`]（`settings` があれば [`render_file_with_chain`]）と同じ変換で、途中経過を
/// `observe` に伝える。`observe` は入力の block を処理する前に毎回と、出力を確定する直前に 1 回
/// 呼ぶ。
///
/// # Errors
/// [`render_file`] の失敗に加えて、`observe` が [`ControlFlow::Break`] を返した場合は
/// [`RenderError::Cancelled`]（[`JobError::kind`] は [`FailureKind::Cancelled`]）。一時ファイルは
/// 消え、既存の出力、位置ログ、軌跡の写しは変わらない。
pub fn render_file_observed(
    request: &Request,
    settings: Option<&ChainSettings>,
    observe: &mut Observer<'_>,
) -> Result<Outcome, JobError> {
    render(request, settings.copied(), observe)
}

fn render(
    request: &Request,
    chain: Option<ChainSettings>,
    observe: &mut Observer<'_>,
) -> Result<Outcome, JobError> {
    let source = load(request)?;
    let reader = WavReader::open(&request.input)?;
    match &source {
        Source::Fixed(_) => {}
        Source::Unlogged(trajectory) => trajectory
            .ensure_within(reader.frames())
            .map_err(JobError::Trajectory)?,
        Source::Trajectory(loaded) => {
            loaded
                .trajectory
                .ensure_within(reader.frames())
                .map_err(JobError::Trajectory)?;
            check_paths(request, loaded)?;
        }
    }
    let (engine, gain) = prepare(request.engine_policy, chain, request.gain)?;
    let options = WriteOptions {
        input: Some(&request.input),
        overwrite: request.overwrite,
        ..WriteOptions::default()
    };
    let writer = WavWriter::create(&request.output, options)?;
    writer.ensure_capacity(expected_frames(reader.frames(), &engine, request.tail))?;

    let session = Session {
        reader,
        engine,
        writer,
        request,
        gain,
    };
    match source {
        Source::Trajectory(loaded) => session.render_trajectory(&loaded, observe),
        Source::Fixed(mut params) => session.render_alone(&mut params, observe),
        Source::Unlogged(trajectory) => session.render_alone(&mut Unlogged(&trajectory), observe),
    }
}
