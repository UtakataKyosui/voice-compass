import brushing from "../../crates/preset/presets/brushing.json";
import orbit from "../../crates/preset/presets/orbit.json";
import tapping from "../../crates/preset/presets/tapping.json";
import whisper from "../../crates/preset/presets/whisper.json";
import {
  type Commands,
  type IpcError,
  type Preset,
  type RenderProgressEvent,
  SCHEMA_VERSION,
  type StartRenderRequest,
} from "@/ipc/types";
import type { Platform, RenderedFile } from "@/platform/types";
import { createRenderer } from "@/platform/web-render/renderer";

/** 同梱 preset。並びは `crates/preset` と同じ。 */
const PRESETS: Preset[] = [whisper, tapping, brushing, orbit].map((preset) => ({
  id: preset.id,
  name: preset.name,
  builtin: true,
  position: preset.position,
  tone: { ...preset.eq, reverb_wet: preset.reverb.wet, master_gain_db: preset.master_gain_db },
}));

async function unavailable(name: string): Promise<never> {
  throw ipcError("not_implemented", `Web 版では使えません（${name}）`);
}

function ipcError(code: IpcError["code"], message: string): IpcError {
  return { code, message, retryable: false, details: null };
}

/** 選んだファイル。画面にはパスの代わりに名前を渡す。 */
const chosen = new Map<string, File>();
const listeners = new Set<(event: RenderProgressEvent) => void>();
let rendered: (RenderedFile & { job_id: number }) | null = null;
/** 変換中の入力の名前。 */
let inputName = "";

/** 前の出力を捨てる。URL を残すと、ブラウザが中身を持ち続ける。 */
function discardRendered() {
  if (rendered) {
    URL.revokeObjectURL(rendered.url);
    rendered = null;
  }
}

/** 閉じると変換中か保存前の結果を失うときに、ブラウザの確認を出す。文はブラウザが決める。 */
function confirmLeaving(event: BeforeUnloadEvent) {
  event.preventDefault();
  // Chrome 118 以前は preventDefault だけでは確認を出さない。
  event.returnValue = true;
}

function stopConfirming() {
  window.removeEventListener("beforeunload", confirmLeaving);
}

const renderer = createRenderer({
  // `crates/web-render/build-wasm.sh` の出力を、ページと同じ場所の `wasm/` に置く。
  moduleUrl: new URL("wasm/web-render.mjs", document.baseURI).href,
  onEvent(event, output) {
    if (output) {
      const name = `${inputName.replace(/\.wav$/i, "")}-binaural.wav`;
      const url = URL.createObjectURL(output);
      rendered = { job_id: event.job_id, url, name, onSave: stopConfirming };
    } else if (event.state !== "running") {
      stopConfirming();
    }
    for (const listener of listeners) {
      listener(event);
    }
  },
});

function chosenFile(name: string): File {
  const file = chosen.get(name);
  if (!file) {
    throw ipcError("io_failed", `ファイルを選び直してください: ${name}`);
  }
  return file;
}

async function readTrajectory(name: string): Promise<string> {
  const file = chosenFile(name);
  try {
    return await file.text();
  } catch {
    throw ipcError("io_failed", `軌跡のファイルを読めません: ${name}`);
  }
}

async function startRender({ input, placement, tone }: StartRenderRequest) {
  const file = chosenFile(input);
  const settings = {
    placement:
      placement.kind === "trajectory_file"
        ? { kind: "trajectory_json" as const, json: await readTrajectory(placement.path) }
        : placement,
    tone,
  };
  const job_id = renderer.start(file, settings);
  discardRendered();
  inputName = input;
  window.addEventListener("beforeunload", confirmLeaving);
  return { job_id };
}

/** Web 版が答えられる command。ほかは `not_implemented` で失敗させ、成功に見せない。 */
const ANSWERS: {
  [K in keyof Commands]?: (
    request: Commands[K]["request"],
  ) => Commands[K]["result"] | Promise<Commands[K]["result"]>;
} = {
  app_features: () => ({ schema_version: SCHEMA_VERSION, live: false }),
  list_presets: () => ({ schema_version: SCHEMA_VERSION, presets: PRESETS, warnings: [] }),
  start_render: startRender,
  cancel_render: ({ job_id }) => {
    renderer.cancel(job_id);
    return null;
  },
};

/** ブラウザのファイルの選択を開く。 */
function openFile(filters: { extensions: string[] }[]): Promise<string | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = filters
      .flatMap(({ extensions }) => extensions.map((extension) => `.${extension}`))
      .join(",");
    input.addEventListener("cancel", () => resolve(null));
    input.addEventListener("change", () => {
      const file = input.files?.[0];
      if (file) {
        chosen.set(file.name, file);
      }
      resolve(file?.name ?? null);
    });
    input.click();
  });
}

/** v128 の命令を 1 つ使う最小の wasm。読めれば SIMD を使える。 */
const SIMD_PROBE = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0, 253, 15,
  253, 98, 11,
]);

function unsupportedReason(): string | null {
  if (typeof Worker === "undefined") {
    return "このブラウザでは Web Worker を使えないため、変換できません。";
  }
  if (typeof WebAssembly === "undefined" || !WebAssembly.validate(SIMD_PROBE)) {
    return "このブラウザでは WebAssembly の SIMD を使えないため、変換できません。";
  }
  return null;
}

/** ブラウザで動く Web 版。変換は Web Worker で行い、音声を外に送らない。 */
const platform: Platform = {
  capabilities: { output: "download", presetEditing: false, settings: false },
  async invoke(command, { request }) {
    const answer = Object.keys(ANSWERS).includes(command)
      ? ANSWERS[command as keyof Commands]
      : undefined;
    // command と request の組は `call` の型が保証する。
    return answer ? await answer(request as never) : unavailable(command);
  },
  async listen(event, handler) {
    if (event !== "render_progress") {
      return () => undefined;
    }
    listeners.add(handler);
    return () => listeners.delete(handler);
  },
  openFile,
  saveFile: () => unavailable("saveFile"),
  unsupportedReason,
  renderedFile: (jobId) => (rendered?.job_id === jobId ? rendered : null),
};

export default platform;
