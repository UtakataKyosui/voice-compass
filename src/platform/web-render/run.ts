import { type ErrorCode, SCHEMA_VERSION } from "@/ipc/types";
import { chunkedInput, chunkedOutput } from "@/platform/web-render/chunks";
import {
  internalError,
  type RenderMessage,
  type RenderSettings,
} from "@/platform/web-render/messages";

/** 進捗を送る間隔（ミリ秒）。最大 10Hz。 */
const PROGRESS_INTERVAL_MS = 100;

/** wasm が呼ぶ関数（`crates/web-render/src/host.js`）。失敗は負の値で返す。 */
interface RenderHost {
  inputSize: number;
  read: (offset: number, target: Uint8Array) => number;
  write: (offset: number, bytes: Uint8Array) => number;
  progress: (processed: number, total: number) => void;
  reply: (json: Uint8Array) => void;
}

/** Emscripten の ES module の既定の export。 */
export type ModuleFactory = (options: {
  webRenderHost: RenderHost;
  print: (line: string) => void;
  printErr: (line: string) => void;
}) => Promise<{ callMain: (args: string[]) => number }>;

/** `crates/web-render` の `Reply`。 */
type Reply =
  | { state: "completed"; input_frames: number }
  | { state: "failed"; error: { code: ErrorCode; message: string } };

interface Environment {
  loadModule: () => Promise<ModuleFactory>;
  input: { size: number; readSlice: (start: number, end: number) => Uint8Array };
  now: () => number;
  post: (message: RenderMessage) => void;
}

/** 1 回変換して、進捗と、完了か失敗のどちらか 1 つを送る。 */
export async function runRender(
  settings: RenderSettings,
  { loadModule, input, now, post }: Environment,
) {
  const read = chunkedInput(input.size, input.readSlice);
  const output = chunkedOutput();
  let reply: Reply | null = null;
  let sentAt = Number.NEGATIVE_INFINITY;

  const host: RenderHost = {
    inputSize: input.size,
    // wasm の中へ例外を投げず、Rust の側で読み書きの失敗にする。
    read(offset, target) {
      try {
        return read(offset, target);
      } catch {
        return -1;
      }
    },
    write(offset, bytes) {
      try {
        output.write(offset, bytes);
        return 0;
      } catch {
        return -1;
      }
    },
    progress(processed_frames, total_frames) {
      const time = now();
      if (time - sentAt >= PROGRESS_INTERVAL_MS) {
        sentAt = time;
        post({ state: "running", processed_frames, total_frames });
      }
    },
    reply(json) {
      reply = JSON.parse(new TextDecoder().decode(json)) as Reply;
    },
  };

  try {
    const createModule = await loadModule();
    const lines: string[] = [];
    const module = await createModule({
      webRenderHost: host,
      print: () => undefined,
      printErr: (line) => lines.push(line),
    });
    module.callMain([JSON.stringify({ schema_version: SCHEMA_VERSION, ...settings })]);
    post(finished(reply, output.finish, lines));
  } catch (failure) {
    // メモリの不足と wasm の異常終了もここに来る。
    post({ state: "failed", error: internalError(failure) });
  }
}

function finished(reply: Reply | null, finish: () => Blob, lines: string[]): RenderMessage {
  if (reply === null) {
    throw new Error(lines.join(" ") || "結果が返りませんでした");
  }
  if (reply.state === "failed") {
    return { state: "failed", error: { ...reply.error, retryable: false, details: null } };
  }
  return { state: "completed", input_frames: reply.input_frames, output: finish() };
}
