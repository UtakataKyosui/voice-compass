import { type IpcError, type RenderProgressEvent, SCHEMA_VERSION } from "@/ipc/types";
import {
  internalError,
  type RenderJob,
  type RenderMessage,
  type RenderSettings,
} from "@/platform/web-render/messages";

interface Options {
  /** wasm の ES module の URL。 */
  moduleUrl: string;
  /** 途中経過と終わり。`output` は完了したときだけある。 */
  onEvent: (event: RenderProgressEvent, output: Blob | null) => void;
  createWorker?: () => Worker;
}

const startWorker = () => new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });

function ipcError(code: IpcError["code"], message: string, job_id: number): IpcError {
  return { code, message, retryable: false, details: { job_id } };
}

/**
 * Web Worker での変換。同時に 1 件だけ動く。変換ごとに Worker を作り、終わるか取り消したら
 * 終了させるので、途中の出力も wasm のメモリも残らない（e08-web-render の D4）。
 */
export function createRenderer({ moduleUrl, onEvent, createWorker = startWorker }: Options) {
  let lastJobId = 0;
  let running: { job_id: number; end: (message: EndMessage) => void } | null = null;

  return {
    /** 変換を始めて job の番号を返す。実行中なら `render_busy` を投げる。 */
    start(input: Blob, settings: RenderSettings): number {
      if (running) {
        throw ipcError("render_busy", "別の変換が実行中です", running.job_id);
      }
      const worker = createWorker();
      lastJobId += 1;
      const job_id = lastJobId;
      let event: RenderProgressEvent = {
        schema_version: SCHEMA_VERSION,
        job_id,
        state: "running",
        processed_frames: 0,
        total_frames: 0,
        error: null,
      };
      const end = (message: EndMessage) => {
        // 取消と行き違いに届いた完了を渡さない。
        if (running?.job_id !== job_id) {
          return;
        }
        // 終わりを受けた画面がすぐ次を始められるように、先に片付ける。
        running = null;
        worker.terminate();
        if (message.state === "completed") {
          const frames = message.input_frames;
          onEvent(
            { ...event, state: "completed", processed_frames: frames, total_frames: frames },
            message.output,
          );
        } else {
          const error = message.state === "failed" ? message.error : null;
          onEvent({ ...event, state: message.state, error }, null);
        }
      };
      running = { job_id, end };
      worker.addEventListener("message", ({ data }: MessageEvent<RenderMessage>) => {
        if (data.state !== "running") {
          end(data);
        } else if (running?.job_id === job_id) {
          event = { ...event, ...data };
          onEvent(event, null);
        }
      });
      worker.addEventListener("error", ({ message }) => {
        end({ state: "failed", error: internalError(message) });
      });
      worker.addEventListener("messageerror", () => {
        end({ state: "failed", error: internalError("結果を受け取れません") });
      });
      worker.postMessage({ moduleUrl, input, settings } satisfies RenderJob);
      return job_id;
    },

    /** 取り消す。実行中の job でなければ `unknown_job` を投げる。 */
    cancel(job_id: number) {
      if (running?.job_id !== job_id) {
        throw ipcError("unknown_job", "実行中の変換ではありません", job_id);
      }
      running.end({ state: "cancelled" });
    },
  };
}

type EndMessage = Exclude<RenderMessage, { state: "running" }> | { state: "cancelled" };
