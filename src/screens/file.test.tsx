// @vitest-environment jsdom
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";
import type { RenderProgressEvent, StartRenderRequest } from "@/ipc/types";

let started: StartRenderRequest[];
let cancelled: number[];
let exported: unknown[];
let revealed: unknown[];
/** `plugin:dialog|open` が順に返すパス。 */
let chosen: (string | null)[];

function progress(
  state: RenderProgressEvent["state"],
  processed: number,
  job_id = 7,
): RenderProgressEvent {
  return {
    schema_version: 1,
    job_id,
    state,
    processed_frames: processed,
    total_frames: 1000,
    error: null,
  };
}

function mock(onStart?: () => Promise<void>) {
  mockIPC(
    async (command, payload) => {
      const { request } = payload as { request?: unknown };
      if (command === "list_presets") {
        return { schema_version: 1, presets: [], warnings: [] };
      }
      if (command === "plugin:dialog|open") {
        return chosen.shift() ?? null;
      }
      if (command === "plugin:dialog|save") {
        const { options } = payload as { options: { filters: { extensions: string[] }[] } };
        return `/music/out.${options.filters[0].extensions[0]}`;
      }
      if (command === "start_render") {
        started.push(request as StartRenderRequest);
        await onStart?.();
        return { job_id: 7 };
      }
      if (command === "cancel_render") {
        cancelled.push((request as { job_id: number }).job_id);
      }
      if (command === "reveal_output") {
        revealed.push(request);
      }
      if (command === "export_trajectory") {
        exported.push(request);
      }
      return null;
    },
    { shouldMockEvents: true },
  );
}

beforeEach(() => {
  started = [];
  cancelled = [];
  exported = [];
  revealed = [];
  chosen = ["/music/in.wav"];
  mock();
});
afterEach(() => {
  cleanup();
  clearMocks();
});

/** キーボードで押す。 */
async function press(user: UserEvent, name: string) {
  screen.getByRole("button", { name }).focus();
  await user.keyboard("{Enter}");
}

const startButton = () => screen.getByRole<HTMLButtonElement>("button", { name: "変換を開始" });
const status = () => screen.getByRole("status").textContent;
const send = (event: RenderProgressEvent) => act(() => emit("render_progress", event));

async function choosePaths(user: UserEvent) {
  await press(user, "入力を選ぶ");
  await press(user, "保存先を選ぶ");
}

describe("File 画面", () => {
  it("キーボードだけで選んで変換し、進捗を見て取り消せる", async () => {
    const user = userEvent.setup();
    render(<App />);
    expect(startButton().disabled, "選ぶ前").toBe(true);
    expect(status()).toBe("まだ変換していません");

    await choosePaths(user);
    await press(user, "変換を開始");

    expect(started[0]).toMatchObject({
      input: "/music/in.wav",
      output: "/music/out.wav",
      placement: { kind: "fixed" },
      overwrite: false,
      tone: null,
    });
    expect(startButton().disabled, "同時に 1 件").toBe(true);
    await send(progress("running", 250));
    const bar = screen.getByRole<HTMLProgressElement>("progressbar", { name: "変換の進捗" });
    expect(bar.value).toBe(25);

    await press(user, "取消");
    expect(cancelled).toEqual([7]);
    await send(progress("cancelled", 500));
    expect(status()).toBe("取り消しました。出力は変えていません");
    expect(startButton().disabled, "次を始められる").toBe(false);
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("画面を切り替えても、指定と変換の状態が残る", async () => {
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);
    await press(user, "変換を開始");

    const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
    await user.click(within(nav).getByRole("button", { name: "Settings" }));
    await send(progress("completed", 1000));
    await user.click(within(nav).getByRole("button", { name: "File" }));

    expect(status()).toBe("変換が終わりました");
    expect(screen.getByText("/music/in.wav")).toBeTruthy();
  });

  it("呼び出しが返る前に終わりの event が届いても、状態を失わない", async () => {
    mock(() => emit("render_progress", progress("completed", 1000)));
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);

    await press(user, "変換を開始");

    expect(status()).toBe("変換が終わりました");
  });

  it("軌跡 JSON を選ぶと、そのファイルを指定して上書きの指定も送る", async () => {
    chosen = ["/music/in.wav", null, "/music/path.json"];
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);
    await user.click(screen.getByRole("radio", { name: "軌跡の JSON" }));
    await user.click(screen.getByRole("checkbox", { name: "保存先にファイルがあれば上書きする" }));
    // 選ばずに閉じた場合。
    await press(user, "軌跡を選ぶ");
    expect(startButton().disabled, "軌跡がない").toBe(true);
    await press(user, "軌跡を選ぶ");

    await press(user, "変換を開始");

    expect(started[0]).toMatchObject({
      placement: { kind: "trajectory_file", path: "/music/path.json" },
      overwrite: true,
    });
  });

  it("失敗は code と一緒に表示する", async () => {
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);
    await press(user, "変換を開始");

    await send({
      ...progress("failed", 0),
      error: {
        code: "hrtf_unavailable",
        message: "このビルドには HRTF エンジンがないため、変換できません",
        retryable: false,
        details: null,
      },
    });

    expect(status()).toBe("変換できませんでした");
    expect(screen.getByRole("alert").textContent).toContain("hrtf_unavailable");
  });

  it("移動テンプレートをキーボードで選び、値を変えて変換と書き出しに使う", async () => {
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);
    screen.getByRole("radio", { name: "固定の位置" }).focus();
    await user.keyboard("{ArrowRight}{ArrowRight}");
    const select = screen.getByRole<HTMLSelectElement>("combobox", { name: "テンプレート" });
    // jsdom は select の矢印キーを扱わないので、選択は selectOptions で行う。
    await user.selectOptions(select, "orbit");
    screen.getByRole("spinbutton", { name: "長さ（秒）" }).focus();
    await user.keyboard("{ArrowUp}");
    screen.getByRole("spinbutton", { name: "周回数（回）" }).focus();
    await user.keyboard("{ArrowUp}");

    await press(user, "軌跡を JSON に書き出す");
    await press(user, "変換を開始");

    const placement = started[0].placement;
    const json = placement.kind === "trajectory_json" ? placement.json : "";
    const { keyframes } = JSON.parse(json);
    expect(keyframes).toHaveLength(9);
    expect(keyframes[8].time_s).toBe(11);
    expect(exported).toEqual([
      { schema_version: 1, path: "/music/out.json", json, overwrite: false },
    ]);
  });

  it("範囲外の回数では、変換も書き出しもできない", async () => {
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);
    await user.click(screen.getByRole("radio", { name: "移動テンプレート" }));
    await user.selectOptions(screen.getByRole("combobox", { name: "テンプレート" }), "orbit");
    const count = screen.getByRole("spinbutton", { name: "周回数（回）" });

    await user.clear(count);
    await user.type(count, "0");

    expect(screen.getByText("周回数の範囲は 1〜100回 です")).toBeTruthy();
    expect(startButton().disabled).toBe(true);
    const write = screen.getByRole<HTMLButtonElement>("button", {
      name: "軌跡を JSON に書き出す",
    });
    expect(write.disabled).toBe(true);
  });

  it("完了した出力を、job の番号だけを指定して Finder で表示できる", async () => {
    const user = userEvent.setup();
    render(<App />);
    await choosePaths(user);
    await press(user, "変換を開始");
    expect(screen.queryByRole("button", { name: "Finder で表示" })).toBeNull();
    await send(progress("completed", 1000));

    await press(user, "Finder で表示");

    expect(revealed).toEqual([{ schema_version: 1, job_id: 7 }]);
  });
});
