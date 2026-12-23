// Rust の DTO（`src-tauri/src/dto.rs` と `error.rs`）の写し。契約の正本は Rust 側にある。
// ずれは `contract.test.ts` と `src-tauri/tests/ipc_contract.rs` が同じ fixture を読んで検出する。

export const SCHEMA_VERSION = 1;

export const ERROR_CODES = [
  "invalid_dto",
  "unsupported_schema_version",
  "invalid_position",
  "invalid_settings",
  "not_implemented",
  "render_busy",
  "live_running",
  "live_not_running",
  "recording_busy",
  "unsupported_device",
  "permission_denied",
  "device_lost",
  "output_loop",
  "device_busy",
  "stream_stalled",
  "audio_backend",
  "unknown_job",
  "invalid_input",
  "invalid_trajectory",
  "path_conflict",
  "output_exists",
  "io_failed",
  "hrtf_unavailable",
  "dsp_failed",
  "preset_read_only",
  "preset_not_found",
  "invalid_preset",
  "preset_conflict",
  "not_supported",
  "internal",
] as const;

export type ErrorCode = (typeof ERROR_CODES)[number];

export interface IpcError {
  code: ErrorCode;
  message: string;
  retryable: boolean;
  details: unknown;
}

export interface Position {
  azimuth_deg: number;
  elevation_deg: number;
  distance_m: number;
}

export interface Tone {
  low_db: number;
  high_db: number;
  reverb_wet: number;
  master_gain_db: number;
}

export type Placement =
  | { kind: "fixed"; position: Position }
  | { kind: "trajectory_file"; path: string }
  | { kind: "trajectory_json"; json: string };

export interface StartRenderRequest {
  schema_version: number;
  input: string;
  output: string;
  placement: Placement;
  overwrite: boolean;
  tone: Tone | null;
}

export interface PresetDraft {
  id: string;
  base_id: string | null;
  name: string;
  position: Position;
  tone: Tone;
}

export interface Preset {
  id: string;
  name: string;
  builtin: boolean;
  position: Position;
  tone: Tone;
}

export interface PresetWarning {
  file: string;
  code: "quarantined" | "unsupported_schema_version" | "duplicate_id" | "unreadable";
  message: string;
}

export interface PresetList {
  schema_version: number;
  presets: Preset[];
  warnings: PresetWarning[];
}

export interface StreamConfig {
  channels: number;
  min_sample_rate: number;
  max_sample_rate: number;
}

export interface DeviceDirection {
  is_default: boolean;
  configs: StreamConfig[];
  error: IpcError | null;
}

export interface Device {
  id: string;
  name: string;
  host: string;
  input: DeviceDirection | null;
  output: DeviceDirection | null;
}

export interface DeviceList {
  schema_version: number;
  devices: Device[];
}

export type EngineState = "stopped" | "starting" | "running" | "reconnect_required" | "failed";

export type RenderState = "running" | "completed" | "cancelled" | "failed";

export interface RenderProgressEvent {
  schema_version: number;
  job_id: number;
  state: RenderState;
  processed_frames: number;
  total_frames: number;
  error: IpcError | null;
}

/** 無信号（-∞dBFS）は `null`。 */
export interface Meter {
  rms_dbfs: number | null;
  peak_dbfs: number | null;
  clipped: boolean;
}

export interface AppFeatures {
  schema_version: number;
  /** Live の画面と command があるか。 */
  live: boolean;
}

export interface Diagnostics {
  schema_version: number;
  /** HRTF エンジンを使えない理由。使えれば `null`。 */
  hrtf: IpcError | null;
}

export type RecordingState = "recording" | "finished";

export type RecordedFileState = "complete" | "partial" | "unfinalized";

export type RecordingFailureCause =
  | "queue_overrun"
  | "disk_full"
  | "permission_denied"
  | "interrupted"
  | "output_exists"
  | "io"
  | "writer_panicked";

export interface RecordedFile {
  path: string;
  frames: number;
  state: RecordedFileState;
}

export interface RecordingFailure {
  cause: RecordingFailureCause;
  message: string;
  /** `interrupted` のときの、ライブ経路の異常。 */
  live_error: IpcError | null;
}

export interface RecordingResult {
  files: RecordedFile[];
  /** header を確定できたファイルの frames の合計。 */
  saved_frames: number;
  failure: RecordingFailure | null;
}

export interface RecordingStateEvent {
  schema_version: number;
  state: RecordingState;
  /** 利用者が選んだ録音先。 */
  path: string;
  result: RecordingResult | null;
}

/** command ごとの引数（`request`）と結果。引数のない command は `undefined`。 */
export interface Commands {
  app_features: { request: undefined; result: AppFeatures };
  get_diagnostics: { request: undefined; result: Diagnostics };
  list_devices: { request: undefined; result: DeviceList };
  start_live: {
    request: {
      schema_version: number;
      input_device_id: string;
      output_device_id: string;
      input_channel: number;
      position: Position;
    };
    result: null;
  };
  stop_live: { request: { schema_version: number }; result: null };
  set_live_muted: { request: { schema_version: number; muted: boolean }; result: null };
  set_parameters: { request: { schema_version: number; position: Position }; result: null };
  start_recording: {
    request: { schema_version: number; path: string; overwrite: boolean };
    result: null;
  };
  stop_recording: { request: { schema_version: number }; result: null };
  start_render: { request: StartRenderRequest; result: { job_id: number } };
  cancel_render: { request: { schema_version: number; job_id: number }; result: null };
  export_trajectory: {
    request: { schema_version: number; path: string; json: string; overwrite: boolean };
    result: null;
  };
  reveal_output: { request: { schema_version: number; job_id: number }; result: null };
  list_presets: { request: undefined; result: PresetList };
  save_preset: { request: { schema_version: number; preset: PresetDraft }; result: null };
  delete_preset: { request: { schema_version: number; id: string }; result: null };
}

export interface Events {
  engine_state: { schema_version: number; state: EngineState };
  render_progress: RenderProgressEvent;
  levels: { schema_version: number; input: Meter; output: Meter };
  engine_error: { schema_version: number; error: IpcError };
  recording_state: RecordingStateEvent;
}
