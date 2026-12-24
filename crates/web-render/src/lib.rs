//! ブラウザの中での WAV の変換（e08-web-render、Issue #204）。
//!
//! 変換は `offline-render` がそのまま行う。この crate は、画面から届いた指定（JSON）を検証し、
//! 結果をデスクトップ版の IPC と同じ `code` の JSON にする。JavaScript との受け渡しは
//! バイナリの側（`main.rs` と `host.rs`）だけにあり、ここはネイティブのテストで動く。

use std::fmt;
use std::io::{Read, Seek};

use audio_core::Params;
use audio_io::{WavError, WavErrorKind, WavSink};
use effects::{ChainSettings, EqSettings, GainDb, ReverbWet};
use offline_render::convert::{RenderError, TailMode};
use offline_render::engine::{EngineError, TestEnginePolicy};
use offline_render::job::{FailureKind, JobError, Observer};
use offline_render::stream::{StreamPlacement, StreamRequest, render_stream};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 指定の `schema_version`。デスクトップ版の IPC と同じ。
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    azimuth_deg: f32,
    elevation_deg: f32,
    distance_m: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Placement {
    Fixed { position: Position },
    TrajectoryJson { json: String },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tone {
    low_db: f32,
    high_db: f32,
    reverb_wet: f32,
    master_gain_db: f32,
}

/// 変換の指定。形は IPC の `start_render` からパスを除いたもの。`schema_version` は [`parse`] が確かめる。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    placement: Placement,
    /// `null` は空間化と既定の出力ゲインだけ。
    tone: Option<Tone>,
}

/// 失敗の分類。値はデスクトップ版の IPC の `code` と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 指定の形が違う。
    InvalidDto,
    /// 知らない `schema_version`。
    UnsupportedSchemaVersion,
    /// 位置が範囲外。
    InvalidPosition,
    /// EQ、reverb、ゲインが範囲外。
    InvalidSettings,
    /// 入力の WAV が不正か、対応していない。
    InvalidInput,
    /// 軌跡が不正。
    InvalidTrajectory,
    /// 入力の読み出しか、出力の書き込みの失敗。
    IoFailed,
    /// このビルドに HRTF がない。
    HrtfUnavailable,
    /// DSP の失敗。
    DspFailed,
    /// ほかの失敗。
    Internal,
}

/// 変換の失敗。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Failure {
    /// 分類。
    pub code: ErrorCode,
    /// 画面に出す理由。
    pub message: String,
}

impl Failure {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// 変換の結果。JSON にして Worker に返す。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reply {
    /// 出力が完成した。
    Completed {
        /// 入力の長さ。
        input_frames: u64,
    },
    /// 失敗した。出力は使えない。
    Failed {
        /// 理由。
        error: Failure,
    },
}

impl From<Result<u64, Failure>> for Reply {
    fn from(result: Result<u64, Failure>) -> Self {
        match result {
            Ok(input_frames) => Self::Completed { input_frames },
            Err(error) => Self::Failed { error },
        }
    }
}

fn parse(json: &str) -> Result<Request, Failure> {
    let invalid = |reason: &dyn fmt::Display| {
        Failure::new(
            ErrorCode::InvalidDto,
            format!("変換の指定の形式が不正です: {reason}"),
        )
    };
    let mut fields: Map<String, Value> =
        serde_json::from_str(json).map_err(|error| invalid(&error))?;
    // 版が違う場合は、他の field の違いより先に版を理由にする。
    let version = fields
        .remove("schema_version")
        .ok_or_else(|| invalid(&"schema_version がありません"))?;
    if version.as_u64() != Some(u64::from(SCHEMA_VERSION)) {
        return Err(Failure::new(
            ErrorCode::UnsupportedSchemaVersion,
            format!("対応していない schema_version です: {version}"),
        ));
    }
    serde_json::from_value(Value::Object(fields)).map_err(|error| invalid(&error))
}

fn chain_settings(tone: Tone) -> Result<ChainSettings, Failure> {
    let invalid = |field: &str| {
        Failure::new(
            ErrorCode::InvalidSettings,
            format!("音の設定が範囲外です: {field}"),
        )
    };
    EqSettings::new(tone.low_db, 0.0).map_err(|_| invalid("low_db"))?;
    Ok(ChainSettings {
        input_gain: GainDb::UNITY,
        eq: EqSettings::new(tone.low_db, tone.high_db).map_err(|_| invalid("high_db"))?,
        reverb: ReverbWet::new(tone.reverb_wet).map_err(|_| invalid("reverb_wet"))?,
        master_gain: GainDb::new(tone.master_gain_db).map_err(|_| invalid("master_gain_db"))?,
    })
}

fn wav_code(error: &WavError) -> ErrorCode {
    match error.kind() {
        WavErrorKind::Input => ErrorCode::InvalidInput,
        WavErrorKind::Io => ErrorCode::IoFailed,
        WavErrorKind::Internal => ErrorCode::DspFailed,
    }
}

/// デスクトップ版と同じ `code` にする。
fn failure(error: &JobError) -> Failure {
    let code = match error {
        JobError::Params(_) => {
            return Failure::new(
                ErrorCode::InvalidPosition,
                "位置が範囲外です。仰角は -90〜90、距離は 0.1〜10 m にしてください",
            );
        }
        JobError::Engine(EngineError::HrtfUnavailable) => {
            // CLI 向けの案内（--allow-test-engine）は出さない。
            return Failure::new(
                ErrorCode::HrtfUnavailable,
                "このビルドには HRTF エンジンがないため、変換できません",
            );
        }
        JobError::Trajectory(_) => ErrorCode::InvalidTrajectory,
        JobError::Engine(EngineError::Prepare(_)) | JobError::Render(RenderError::Dsp(_)) => {
            ErrorCode::DspFailed
        }
        JobError::Render(RenderError::Wav(wav)) => wav_code(wav),
        _ => match error.kind() {
            FailureKind::Io => ErrorCode::IoFailed,
            // パスを使わない変換と、取消をしない呼び出しでは起きない。
            _ => ErrorCode::Internal,
        },
    };
    Failure::new(code, error.to_string())
}

/// `json` の指定で `input` の WAV を変換して `output` に書き、入力の frames を返す。
///
/// 出力の長さとゲインの決め方はデスクトップ版と同じ。製品は `policy` に
/// [`TestEnginePolicy::Deny`] を渡し、HRTF がなければ失敗する。
///
/// # Errors
/// 指定、入力、軌跡、DSP、読み書きの失敗。`output` に残ったものは使えない。
pub fn render<R: Read + Seek, S: WavSink>(
    json: &str,
    input: R,
    output: S,
    policy: TestEnginePolicy,
    observe: &mut Observer<'_>,
) -> Result<u64, Failure> {
    let Request { placement, tone } = parse(json)?;
    let settings = tone.map(chain_settings).transpose()?;
    let request = StreamRequest {
        placement: match placement {
            Placement::Fixed { position } => StreamPlacement::Fixed(Params {
                azimuth_deg: position.azimuth_deg,
                elevation_deg: position.elevation_deg,
                distance_m: position.distance_m,
            }),
            Placement::TrajectoryJson { json } => StreamPlacement::Trajectory(json),
        },
        tail: TailMode::Preserve,
        gain: offline_render::output::GainDb::default(),
        engine_policy: policy,
    };
    render_stream(input, output, &request, settings.as_ref(), observe)
        .map(|outcome| outcome.lengths.input_frames)
        .map_err(|error| failure(&error))
}
