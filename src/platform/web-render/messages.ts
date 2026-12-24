import type { IpcError, Placement, Tone } from "@/ipc/types";

/** 変換の指定。軌跡のファイルは、画面が読んで JSON の中身を渡す。 */
export interface RenderSettings {
  placement: Exclude<Placement, { kind: "trajectory_file" }>;
  /** `null` は空間化と既定の出力ゲインだけ。 */
  tone: Tone | null;
}

/** 画面から Worker へ。1 つの Worker は 1 回だけ変換する。 */
export interface RenderJob {
  /** `crates/web-render/build-wasm.sh` が作る ES module の URL。 */
  moduleUrl: string;
  input: Blob;
  settings: RenderSettings;
}

/** Worker から画面へ。出力は完成したものだけを渡す。 */
export type RenderMessage =
  | { state: "running"; processed_frames: number; total_frames: number }
  | { state: "completed"; input_frames: number; output: Blob }
  | { state: "failed"; error: IpcError };

/** ブラウザか wasm の側の失敗。 */
export function internalError(cause: unknown): IpcError {
  return {
    code: "internal",
    message: `変換が異常終了しました: ${cause instanceof Error ? cause.message : String(cause)}`,
    retryable: false,
    details: null,
  };
}
