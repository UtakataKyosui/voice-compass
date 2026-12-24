// @vitest-environment jsdom
// Web 版の実装に差し替えた画面（Issue #201、#206）。変換の Worker は偽物を使う。
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";
import App from "@/App";
import { call } from "@/ipc/client";
import type { RenderJob, RenderMessage } from "@/platform/web-render/messages";

vi.mock("@/platform/desktop", () => import("@/platform/web"));

/** 作られた Worker。 */
let workers: FakeWorker[];
/** 保存のリンクが指す、まだ捨てていない出力。 */
let urls: Map<string, Blob>;

class FakeWorker extends EventTarget {
  job: RenderJob | null = null;
  terminated = false;
  constructor() {
    super();
    workers.push(this);
  }
  postMessage(job: RenderJob) {
    this.job = job;
  }
  terminate() {
    this.terminated = true;
  }
  send(data: RenderMessage) {
    act(() => {
      this.dispatchEvent(new MessageEvent("message", { data }));
    });
  }
}

beforeEach(() => {
  workers = [];
  urls = new Map();
  let created = 0;
  vi.stubGlobal("Worker", FakeWorker);
  vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
    created += 1;
    urls.set(`blob:${created}`, blob as Blob);
    return `blob:${created}`;
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => void urls.delete(url));
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const buttonNames = () => screen.getAllByRole("button").map((button) => button.textContent);

async function openPresets() {
  const user = userEvent.setup();
  render(<App />);
  await user.click(screen.getByRole("button", { name: "Presets" }));
  const list = await screen.findByRole("list", { name: "preset の一覧" });
  return { user, rows: await within(list).findAllByRole("listitem") };
}

describe("Web 版の画面", () => {
  it("starts on File and has neither Live nor Settings", () => {
    render(<App />);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("File");
    const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
    const names = within(nav).getAllByRole("button");
    expect(names.map((button) => button.textContent)).toEqual(["File", "Presets"]);
  });

  it("explains privacy and headphones before anything is chosen", () => {
    render(<App />);
    expect(screen.getByText(/音声はサーバーに送らず/)).toBeTruthy();
    // 同じタブで開くと、変換中の結果を失う。
    const notices = screen.getByRole("link", { name: /著作権表示/ });
    expect(notices.getAttribute("href")).toBe("licenses.html");
    expect(notices.getAttribute("target")).toBe("_blank");
    expect(screen.getByText(/ヘッドホンで聞いてください/)).toBeTruthy();
  });

  it("has no control for a path, Finder or exporting a trajectory", async () => {
    render(<App />);
    await userEvent.click(screen.getByRole("radio", { name: "移動テンプレート" }));
    expect(buttonNames()).toEqual(["File", "Presets", "入力を選ぶ", "変換を開始"]);
    expect(screen.queryByRole("checkbox")).toBeNull();
  });

  it("lists the built-in presets without any way to change them", async () => {
    const { rows } = await openPresets();
    expect(rows.map((row) => row.getAttribute("aria-label"))).toEqual([
      "Whisper",
      "Tapping",
      "Brushing",
      "Orbit",
    ]);
    expect(new Set(buttonNames())).toEqual(new Set(["File", "Presets", "読み込む"]));
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("offers a loaded preset as the sound setting of a conversion", async () => {
    const { user, rows } = await openPresets();
    await user.click(within(rows[0]).getByRole("button", { name: "読み込む" }));
    await user.click(screen.getByRole("button", { name: "File" }));
    expect(screen.getByRole("checkbox", { name: /preset「Whisper」の音の設定/ })).toBeTruthy();
  });
});

/** 次に開くファイルの選択で `file` を選ぶ。`null` は選ばずに閉じる。 */
function pick(file: File | null) {
  vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (
    this: HTMLInputElement,
  ) {
    if (file) {
      Object.defineProperty(this, "files", { value: [file] });
    }
    this.dispatchEvent(new Event(file ? "change" : "cancel"));
  });
}

const WAV = new File(["wav"], "voice.wav");
const OUTPUT = new Blob(["stereo"]);
const COMPLETED: RenderMessage = { state: "completed", input_frames: 10, output: OUTPUT };
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const saveLink = () => screen.queryByText<HTMLAnchorElement>("WAV を保存");

/** 入力を選んで変換を始め、Worker を返す。 */
async function startConversion(user = userEvent.setup()) {
  pick(WAV);
  await user.click(button("入力を選ぶ"));
  await user.click(button("変換を開始"));
  return { user, worker: workers[workers.length - 1] };
}

describe("Web 版の変換", () => {
  it("hands the chosen file to the worker and offers the finished output", async () => {
    render(<App />);
    expect(button("変換を開始").disabled).toBe(true);
    const { worker } = await startConversion();
    expect(worker.job).toEqual({
      moduleUrl: new URL("wasm/web-render.mjs", document.baseURI).href,
      input: WAV,
      settings: {
        placement: {
          kind: "fixed",
          position: { azimuth_deg: 0, elevation_deg: 0, distance_m: 1 },
        },
        tone: null,
      },
    });
    worker.send({ state: "running", processed_frames: 5, total_frames: 10 });
    expect(screen.getByText("50%")).toBeTruthy();
    expect(saveLink()).toBeNull();

    worker.send(COMPLETED);
    const player = screen.getByLabelText<HTMLAudioElement>("変換の結果");
    expect(urls.get(player.src)).toBe(OUTPUT);
    expect(player.autoplay).toBe(false);
    expect(saveLink()?.href).toBe(player.src);
    expect(saveLink()?.download).toBe("voice-binaural.wav");
  });

  it("keeps saving when the browser cannot play the output", async () => {
    render(<App />);
    const { worker } = await startConversion();
    worker.send(COMPLETED);
    fireEvent.error(screen.getByLabelText("変換の結果"));
    expect(screen.getByRole("alert").textContent).toContain("再生できません");
    expect(saveLink()).toBeTruthy();
  });

  it("cancels without a result and can convert again", async () => {
    render(<App />);
    const { user, worker } = await startConversion();
    await user.click(button("取消"));
    expect(worker.terminated).toBe(true);
    expect(screen.getByRole("status").textContent).toContain("取り消しました");
    expect(saveLink()).toBeNull();

    await startConversion(user);
    workers[1].send(COMPLETED);
    expect(saveLink()).toBeTruthy();
  });

  it("discards the previous output when the next conversion starts", async () => {
    render(<App />);
    const { user, worker } = await startConversion();
    worker.send(COMPLETED);
    await startConversion(user);
    expect(urls.size).toBe(0);
    expect(saveLink()).toBeNull();
    workers[1].send({
      state: "failed",
      error: { code: "invalid_input", message: "mono ではない", retryable: false, details: null },
    });
    expect(screen.getByRole("alert").textContent).toContain("invalid_input");
    expect(saveLink()).toBeNull();
  });

  it("asks before leaving only while a result would be lost", async () => {
    // jsdom はリンクでの保存に対応していないので、ここではクリックだけを確かめる。
    const leaving = () => !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    render(<App />);
    expect(leaving(), "始める前").toBe(false);
    const { user, worker } = await startConversion();
    expect(leaving(), "変換中").toBe(true);
    await user.click(button("取消"));
    expect(leaving(), "取消の後").toBe(false);

    await startConversion(user);
    workers[1].send({
      state: "failed",
      error: { code: "invalid_input", message: "mono ではない", retryable: false, details: null },
    });
    expect(leaving(), "失敗の後").toBe(false);

    await startConversion(user);
    workers[2].send(COMPLETED);
    await user.click(button("Presets"));
    expect(leaving(), "保存前は、ほかの画面でも").toBe(true);
    await user.click(button("File"));
    await user.click(screen.getByText("WAV を保存"));
    expect(leaving(), "保存の後").toBe(false);
    expect(worker.terminated).toBe(true);
  });

  it("reads the chosen trajectory file and keeps the choice when the dialog is closed", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("radio", { name: "軌跡の JSON" }));
    const file = new File(["{}"], "move.json");
    // jsdom の File には text() がない。
    Object.defineProperty(file, "text", { value: async () => "{}" });
    pick(file);
    await user.click(button("軌跡を選ぶ"));
    pick(null);
    await user.click(button("軌跡を選ぶ"));
    expect(screen.getByText("move.json")).toBeTruthy();
    const { worker } = await startConversion(user);
    expect(worker.job?.settings.placement).toEqual({ kind: "trajectory_json", json: "{}" });
  });

  it.each([
    ["Web Worker", () => vi.stubGlobal("Worker", undefined)],
    ["SIMD", () => vi.spyOn(WebAssembly, "validate").mockReturnValue(false)],
  ])("%s がなければ、理由を示して変換を無効にする", async (feature, remove) => {
    remove();
    render(<App />);
    expect(screen.getByRole("alert").textContent).toContain(feature);
    pick(WAV);
    await userEvent.click(button("入力を選ぶ"));
    expect(button("変換を開始").disabled).toBe(true);
  });
});

it("maps every tone value of a built-in preset", async () => {
  const { presets } = await call("list_presets");
  expect(presets[0]).toEqual({
    id: "builtin.whisper.v1",
    name: "Whisper",
    builtin: true,
    position: { azimuth_deg: 0, elevation_deg: 0, distance_m: 1 },
    tone: { low_db: 2, high_db: -1, reverb_wet: 0, master_gain_db: -12 },
  });
});

it("rejects a command that the web version does not have", async () => {
  await expect(call("list_devices")).rejects.toMatchObject({ code: "not_implemented" });
});
