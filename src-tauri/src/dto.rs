//! UI と Rust の間で運ぶ DTO。契約の正本はこの型である（e05-desktop-ui の D4）。
//!
//! TypeScript 側の型は `src/ipc/types.ts` に手で書き、`tests/fixtures/ipc/` の JSON を両方の
//! テストが読む。IPC で PCM は送らない。
//!
//! command の引数は [`serde_json::Value`] で受けて [`decode`] する。Tauri の引数の型に直接すると、
//! 失敗が `{code, message, retryable, details}` にならないためである。

use audio_core::Params;
use effects::{ChainSettings, EqSettings, GainDb, ReverbWet};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use trajectory::{Trajectory, TrajectoryError};

use crate::error::{ErrorCode, IpcError};

/// DTO の `schema_version`。
pub const SCHEMA_VERSION: u32 = 1;

/// 音源の位置。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PositionDto {
    /// 方位角（deg）。正面 0、右 +90。
    pub azimuth_deg: f32,
    /// 仰角（deg）。
    pub elevation_deg: f32,
    /// 距離（m）。
    pub distance_m: f32,
}

impl PositionDto {
    /// `Params::validate` を通した値にする。
    ///
    /// # Errors
    /// 範囲外は `invalid_position`。
    pub fn params(self) -> Result<Params, IpcError> {
        let params = Params {
            azimuth_deg: self.azimuth_deg,
            elevation_deg: self.elevation_deg,
            distance_m: self.distance_m,
        };
        params.validate().map_err(|_| {
            IpcError::new(
                ErrorCode::InvalidPosition,
                "位置が範囲外です。仰角は -90〜90、距離は 0.1〜10 m にしてください",
            )
        })?;
        Ok(params)
    }
}

impl From<Params> for PositionDto {
    fn from(params: Params) -> Self {
        Self {
            azimuth_deg: params.azimuth_deg,
            elevation_deg: params.elevation_deg,
            distance_m: params.distance_m,
        }
    }
}

/// EQ、reverb、master gain。preset と同じ範囲である。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToneDto {
    /// 低域の shelf（dB）。
    pub low_db: f32,
    /// 高域の shelf（dB）。
    pub high_db: f32,
    /// reverb の量。
    pub reverb_wet: f32,
    /// 出力ゲイン（dB）。
    pub master_gain_db: f32,
}

fn invalid_setting(field: &str) -> IpcError {
    IpcError::new(
        ErrorCode::InvalidSettings,
        format!("音の設定が範囲外です: {field}"),
    )
    .with_details(json!({ "field": field }))
}

impl ToneDto {
    /// DSP chain の設定にする。input gain は 0dB。
    ///
    /// # Errors
    /// 範囲外は `invalid_settings`。
    pub fn chain_settings(self) -> Result<ChainSettings, IpcError> {
        EqSettings::new(self.low_db, 0.0).map_err(|_| invalid_setting("low_db"))?;
        let eq =
            EqSettings::new(self.low_db, self.high_db).map_err(|_| invalid_setting("high_db"))?;
        Ok(ChainSettings {
            input_gain: GainDb::UNITY,
            eq,
            reverb: ReverbWet::new(self.reverb_wet).map_err(|_| invalid_setting("reverb_wet"))?,
            master_gain: GainDb::new(self.master_gain_db)
                .map_err(|_| invalid_setting("master_gain_db"))?,
        })
    }
}

/// UI から受け取る DTO。
pub trait Request: DeserializeOwned {
    /// 型で表せない条件を確かめる。
    ///
    /// # Errors
    /// 条件を満たさない field があるとき。
    fn validate(&self) -> Result<(), IpcError>;
}

fn invalid_dto(reason: impl Into<String>) -> IpcError {
    IpcError::new(ErrorCode::InvalidDto, "リクエストの形式が不正です")
        .with_details(json!({ "reason": reason.into() }))
}

/// `schema_version` を確かめてから DTO にして検証する。版が違う場合は、他の field の違いより先に
/// 版を理由にする。
///
/// # Errors
/// `invalid_dto`、`unsupported_schema_version`、[`Request::validate`] の失敗。
pub fn decode<T: Request>(value: Value) -> Result<T, IpcError> {
    let version = value
        .get("schema_version")
        .ok_or_else(|| invalid_dto("schema_version がありません"))?;
    if version.as_u64() != Some(u64::from(SCHEMA_VERSION)) {
        return Err(IpcError::new(
            ErrorCode::UnsupportedSchemaVersion,
            "対応していない schema_version です",
        )
        .with_details(json!({ "schema_version": version })));
    }
    let request: T =
        serde_json::from_value(value).map_err(|error| invalid_dto(error.to_string()))?;
    request.validate()?;
    Ok(request)
}

fn required(value: &str, field: &str) -> Result<(), IpcError> {
    if value.is_empty() {
        Err(invalid_dto(format!("{field} が空です")))
    } else {
        Ok(())
    }
}

/// `start_live` の引数。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartLiveRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 入力デバイスの ID。
    pub input_device_id: String,
    /// 出力デバイスの ID。
    pub output_device_id: String,
    /// 使う入力 ch（1 始まり）。
    pub input_channel: u16,
    /// 開始時の位置。
    pub position: PositionDto,
}

impl Request for StartLiveRequest {
    fn validate(&self) -> Result<(), IpcError> {
        required(&self.input_device_id, "input_device_id")?;
        required(&self.output_device_id, "output_device_id")?;
        if self.input_channel == 0 {
            return Err(invalid_dto("input_channel は 1 以上です"));
        }
        self.position.params().map(drop)
    }
}

/// `stop_live` の引数。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopLiveRequest {
    /// DTO の版。
    pub schema_version: u32,
}

impl Request for StopLiveRequest {
    fn validate(&self) -> Result<(), IpcError> {
        Ok(())
    }
}

/// `set_parameters` の引数。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetParametersRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 新しい位置。
    pub position: PositionDto,
}

impl Request for SetParametersRequest {
    fn validate(&self) -> Result<(), IpcError> {
        self.position.params().map(drop)
    }
}

/// `set_live_muted` の引数。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetLiveMutedRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// ミュートするか。開始した直後はミュートしている。
    pub muted: bool,
}

impl Request for SetLiveMutedRequest {
    fn validate(&self) -> Result<(), IpcError> {
        Ok(())
    }
}

/// `start_recording` の引数。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRecordingRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// dialog で選んだ録音先。拡張子は `.wav`。
    pub path: String,
    /// 録音先に既にあるファイルを、録音が失敗なく確定した後に置き換える。
    pub overwrite: bool,
}

impl Request for StartRecordingRequest {
    fn validate(&self) -> Result<(), IpcError> {
        let is_wav = Path::new(&self.path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"));
        if !is_wav {
            return Err(invalid_dto("path の拡張子は .wav です"));
        }
        Ok(())
    }
}

/// `stop_recording` の引数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopRecordingRequest {
    /// DTO の版。
    pub schema_version: u32,
}

impl Request for StopRecordingRequest {
    fn validate(&self) -> Result<(), IpcError> {
        Ok(())
    }
}

/// 録音の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingState {
    /// 録音を始めて、まだ結果がない。
    Recording,
    /// 録音が終わった。成否は `result` にある。
    Finished,
}

/// 録音で残ったファイルの状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedFileState {
    /// 確定して目的の名前になった。
    Complete,
    /// 録音は失敗したが、header は確定した。
    Partial,
    /// header を確定できなかった。読める保証はない。
    Unfinalized,
}

/// 録音で残った 1 つのファイル。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFile {
    /// 実際に残っている path。
    pub path: String,
    /// 書けた frames。`unfinalized` では header に反映されていない。
    pub frames: u64,
    /// 状態。
    pub state: RecordedFileState,
}

/// 録音が途中で失敗した原因の分類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingFailureCause {
    /// 録音の queue が満杯になった。
    QueueOverrun,
    /// ディスクが満杯。
    DiskFull,
    /// 書き込む権限がない。
    PermissionDenied,
    /// ライブ経路の異常で止まった。
    Interrupted,
    /// 確定先や分割先に、録音中に別のファイルができた。
    OutputExists,
    /// ほかの読み書きの失敗。
    Io,
    /// 録音の thread が異常終了した。保存の状態は分からない。
    WriterPanicked,
}

/// 録音の失敗。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingFailure {
    /// 分類。
    pub cause: RecordingFailureCause,
    /// 利用者向けの説明。
    pub message: String,
    /// `interrupted` のときの、録音を止めたライブ経路の異常（`engine_error` と同じ内容）。
    /// それ以外は `null`。
    pub live_error: Option<IpcError>,
}

/// 録音の結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingResult {
    /// 録音の順。
    pub files: Vec<RecordedFile>,
    /// header を確定できたファイルの frames の合計。
    pub saved_frames: u64,
    /// 失敗していれば、最初の原因。
    pub failure: Option<RecordingFailure>,
}

/// event `recording_state`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingStateEvent {
    /// DTO の版。
    pub schema_version: u32,
    /// 状態。
    pub state: RecordingState,
    /// 利用者が選んだ録音先。
    pub path: String,
    /// `finished` の結果。`recording` では `null`。
    pub result: Option<RecordingResult>,
}

/// `get_diagnostics` の結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostics {
    /// DTO の版。
    pub schema_version: u32,
    /// HRTF エンジンを使えない理由。使えれば `null`。
    pub hrtf: Option<IpcError>,
}

/// `app_features` の結果。このビルドで有効な機能。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppFeatures {
    /// DTO の版。
    pub schema_version: u32,
    /// Live の画面と command があるか（Cargo の feature `live`）。
    pub live: bool,
}

/// 変換する音源の位置の指定。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlacementDto {
    /// 全体で同じ位置。
    Fixed {
        /// 位置。
        position: PositionDto,
    },
    /// dialog で選んだ軌跡 JSON。
    TrajectoryFile {
        /// 軌跡 JSON のパス。
        path: String,
    },
    /// 画面で作った軌跡 JSON。
    TrajectoryJson {
        /// 軌跡 schema v1 の JSON。
        json: String,
    },
}

/// `start_render` の引数。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRenderRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 入力の WAV。
    pub input: String,
    /// 出力の WAV。
    pub output: String,
    /// 位置の指定。
    pub placement: PlacementDto,
    /// 既存の出力を置き換える。
    pub overwrite: bool,
    /// EQ と reverb を通す場合の設定。`null` は空間化と -6dB のゲインだけ。
    pub tone: Option<ToneDto>,
}

impl Request for StartRenderRequest {
    fn validate(&self) -> Result<(), IpcError> {
        required(&self.input, "input")?;
        required(&self.output, "output")?;
        match &self.placement {
            PlacementDto::Fixed { position } => position.params().map(drop)?,
            PlacementDto::TrajectoryFile { path } => required(path, "placement.path")?,
            PlacementDto::TrajectoryJson { json } => required(json, "placement.json")?,
        }
        match self.tone {
            Some(tone) => tone.chain_settings().map(drop),
            None => Ok(()),
        }
    }
}

/// `start_render` の結果。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StartRenderResponse {
    /// 変換ジョブの番号。
    pub job_id: u64,
}

/// `cancel_render` の引数。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelRenderRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 取り消す job。
    pub job_id: u64,
}

impl Request for CancelRenderRequest {
    fn validate(&self) -> Result<(), IpcError> {
        Ok(())
    }
}

/// `export_trajectory` の引数。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportTrajectoryRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// dialog で選んだ保存先。拡張子は `.json`。
    pub path: String,
    /// 軌跡 schema v1 の JSON。
    pub json: String,
    /// 既存のファイルを置き換える。
    pub overwrite: bool,
}

impl Request for ExportTrajectoryRequest {
    fn validate(&self) -> Result<(), IpcError> {
        // 軌跡以外のファイル（入力の WAV など）を置き換えないように、拡張子を限る。
        let is_json = Path::new(&self.path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
        if !is_json {
            return Err(invalid_dto("path の拡張子は .json です"));
        }
        Trajectory::parse(&self.json)
            .map(drop)
            .map_err(|error| invalid_trajectory(&error))
    }
}

/// 軌跡の不正を UI の code にする。
pub(crate) fn invalid_trajectory(error: &TrajectoryError) -> IpcError {
    IpcError::new(ErrorCode::InvalidTrajectory, error.to_string()).with_details(json!({
        "field": error.field,
        "reason": error.reason.code(),
    }))
}

/// `reveal_output` の引数。パスは受け取らず、完了した job を指定する。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevealOutputRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 完了した job。
    pub job_id: u64,
}

impl Request for RevealOutputRequest {
    fn validate(&self) -> Result<(), IpcError> {
        Ok(())
    }
}

/// preset の ID はファイル名にも使うので、英数字と `.` `_` `-` だけにする。
///
/// # Errors
/// 空、128 文字超、`.` 始まり、使えない文字は `invalid_preset`。
pub fn check_preset_id(id: &str) -> Result<(), IpcError> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if id.is_empty() || id.len() > 128 || id.starts_with('.') || !id.chars().all(allowed) {
        return Err(
            IpcError::new(ErrorCode::InvalidPreset, "preset の ID が不正です")
                .with_details(json!({ "field": "id" })),
        );
    }
    Ok(())
}

/// 保存する preset の内容。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetDraft {
    /// 保存する preset の ID。同じ ID の利用者の preset は置き換える。
    pub id: String,
    /// 複製元の ID。画面にない項目（軌跡など）を引き継ぐ。
    pub base_id: Option<String>,
    /// 表示名。
    pub name: String,
    /// 位置。
    pub position: PositionDto,
    /// EQ、reverb、master gain。
    pub tone: ToneDto,
}

/// `save_preset` の引数。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavePresetRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 保存する内容。
    pub preset: PresetDraft,
}

impl Request for SavePresetRequest {
    fn validate(&self) -> Result<(), IpcError> {
        check_preset_id(&self.preset.id)?;
        required(&self.preset.name, "preset.name")?;
        self.preset.position.params()?;
        self.preset.tone.chain_settings().map(drop)
    }
}

/// `delete_preset` の引数。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeletePresetRequest {
    /// DTO の版。
    pub schema_version: u32,
    /// 削除する preset の ID。
    pub id: String,
}

impl Request for DeletePresetRequest {
    fn validate(&self) -> Result<(), IpcError> {
        check_preset_id(&self.id)
    }
}

/// 一覧の 1 件の preset。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetDto {
    /// 識別子。
    pub id: String,
    /// 表示名。
    pub name: String,
    /// 同梱で読み取り専用か。
    pub builtin: bool,
    /// 位置。
    pub position: PositionDto,
    /// EQ、reverb、master gain。
    pub tone: ToneDto,
}

/// 読めなかった preset の警告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetWarning {
    /// 対象のファイル名。
    pub file: String,
    /// 理由の分類。
    pub code: PresetWarningCode,
    /// 利用者向けの説明。
    pub message: String,
}

/// preset の警告の分類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetWarningCode {
    /// 読めないので隔離した。
    Quarantined,
    /// 知らない `schema_version`。ファイルは残す。
    UnsupportedSchemaVersion,
    /// 他の preset と ID が同じ。ファイルは残す。
    DuplicateId,
    /// 読み込みや隔離に失敗した。
    Unreadable,
}

/// `list_presets` の結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetList {
    /// DTO の版。
    pub schema_version: u32,
    /// 同梱と利用者の preset。
    pub presets: Vec<PresetDto>,
    /// この起動で見つけた読めないファイル。
    pub warnings: Vec<PresetWarning>,
}

/// デバイスが対応する設定の 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamConfigDto {
    /// チャネル数。
    pub channels: u16,
    /// 対応するサンプルレートの下限（Hz）。
    pub min_sample_rate: u32,
    /// 対応するサンプルレートの上限（Hz）。
    pub max_sample_rate: u32,
}

/// デバイスの片方の向き。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectionDto {
    /// host の既定デバイスか。
    pub is_default: bool,
    /// 開始に使える設定（48kHz かつ扱える sample 型）。画面はここから入力の ch 数を出す。
    pub configs: Vec<StreamConfigDto>,
    /// 設定を取得できない理由（権限の拒否など）。
    pub error: Option<IpcError>,
}

/// 音声デバイス。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceDto {
    /// 再起動をまたいで同じデバイスを指す ID。
    pub id: String,
    /// 表示名。
    pub name: String,
    /// host の名前。
    pub host: String,
    /// 入力に対応しないときは `null`。
    pub input: Option<DirectionDto>,
    /// 出力に対応しないときは `null`。
    pub output: Option<DirectionDto>,
}

/// `list_devices` の結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceList {
    /// DTO の版。
    pub schema_version: u32,
    /// 列挙したデバイス。
    pub devices: Vec<DeviceDto>,
}

/// Live の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineState {
    /// 停止中。
    Stopped,
    /// 開始の処理中。
    Starting,
    /// 実行中。
    Running,
    /// デバイスが切れた。再選択と明示的な Start が要る。
    ReconnectRequired,
    /// 失敗して停止した。
    Failed,
}

/// event `engine_state`。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EngineStateEvent {
    /// DTO の版。
    pub schema_version: u32,
    /// 現在の状態。
    pub state: EngineState,
}

/// 変換ジョブの状態。Idle は job がない状態なので、event には現れない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderState {
    /// 実行中。
    Running,
    /// 出力を確定した。
    Completed,
    /// 取り消した。
    Cancelled,
    /// 失敗した。
    Failed,
}

/// event `render_progress`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderProgressEvent {
    /// DTO の版。
    pub schema_version: u32,
    /// 対象の job。
    pub job_id: u64,
    /// 状態。
    pub state: RenderState,
    /// 処理を終えた入力の長さ。
    pub processed_frames: u64,
    /// 入力の長さ。入力を開く前に失敗した場合は 0。
    pub total_frames: u64,
    /// `failed` の理由。
    pub error: Option<IpcError>,
}

/// 1 系統のレベル。無信号（-∞dBFS）は `null` にする。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MeterDto {
    /// RMS（dBFS）。
    pub rms_dbfs: Option<f32>,
    /// sample peak（dBFS）。
    pub peak_dbfs: Option<f32>,
    /// 上限に達した。
    pub clipped: bool,
}

/// event `levels`。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LevelsEvent {
    /// DTO の版。
    pub schema_version: u32,
    /// 入力。
    pub input: MeterDto,
    /// 出力。
    pub output: MeterDto,
}

/// event `engine_error`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineErrorEvent {
    /// DTO の版。
    pub schema_version: u32,
    /// 原因。
    pub error: IpcError,
}
