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
        return "/music/out.wav";
      }
      if (command === "start_render") {
        started.push(request as StartRenderRequest);
        await onStart?.();
        return { job_id: 7 };
      }
      if (command === "cancel_render") {
        cancelled.push((request as { job_id: number }).job_id);
      }
      return null;
    },
    { shouldMockEvents: true },
  );
}

beforeEach(() => {
  started = [];
  cancelled = [];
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
});
