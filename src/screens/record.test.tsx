// @vitest-environment jsdom
// Live 画面の録音（Issue #96）。command と event と dialog は mockIPC で差し替える。
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";
import type { Device, DeviceDirection, IpcError, RecordingStateEvent } from "@/ipc/types";

const stereo: DeviceDirection = {
  is_default: true,
  configs: [{ channels: 2, min_sample_rate: 48000, max_sample_rate: 48000 }],
  error: null,
};

const DEVICES: Device[] = [
  { id: "mic", name: "Mic", host: "CoreAudio", input: stereo, output: null },
  { id: "phones", name: "Phones", host: "CoreAudio", input: null, output: stereo },
];

let calls: { command: string; request: unknown }[];
let startError: IpcError | null;
let chosen: string | null;

beforeEach(() => {
  calls = [];
  startError = null;
  chosen = "/audio/take.wav";
  mockIPC(
    (command, payload) => {
      const { request } = (payload ?? {}) as { request?: unknown };
      if (command === "app_features") {
        return { schema_version: 1, live: true };
      }
      if (command === "list_devices") {
        return { schema_version: 1, devices: DEVICES };
      }
      if (command === "list_presets") {
        return { schema_version: 1, presets: [], warnings: [] };
      }
      if (command === "plugin:dialog|save") {
        return chosen;
      }
      // 実行中の画面は位置も送るので、録音の command だけを残す。
      if (command.endsWith("_recording")) {
        calls.push({ command, request });
      }
      if (command === "start_recording" && startError) {
        throw startError;
      }
      return null;
    },
    { shouldMockEvents: true },
  );
});

afterEach(() => {
  cleanup();
  clearMocks();
});

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const panel = () => screen.getByRole("region", { name: "録音" });
const overwrite = () =>
  screen.getByRole<HTMLInputElement>("checkbox", { name: "録音先にファイルがあれば上書きする" });

async function openRunningLive(): Promise<UserEvent> {
  const user = userEvent.setup();
  render(<App />);
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  await user.click(await within(nav).findByRole("button", { name: "Live" }));
  await screen.findByRole("option", { name: "Phones" });
  await act(() => emit("engine_state", { schema_version: 1, state: "running" }));
  return user;
}

const recordingState = (event: Omit<RecordingStateEvent, "schema_version">) =>
  act(() => emit("recording_state", { schema_version: 1, ...event }));

describe("Live 画面の録音", () => {
  it("録音先を選ぶまで開始できず、選んだパスと上書きの指定を送る", async () => {
    const user = await openRunningLive();
    expect(button("録音を開始").disabled).toBe(true);

    await user.click(button("録音先を選ぶ"));
    expect(panel().textContent).toContain("/audio/take.wav");
    await user.click(overwrite());
    button("録音を開始").focus();
    await user.keyboard("{Enter}");

    expect(calls).toEqual([
      {
        command: "start_recording",
        request: { schema_version: 1, path: "/audio/take.wav", overwrite: true },
      },
    ]);
  });

  it("録音先を選び直すと、上書きの指定は外れる", async () => {
    const user = await openRunningLive();
    await user.click(button("録音先を選ぶ"));
    await user.click(overwrite());
    chosen = "/audio/other.wav";
    await user.click(button("録音先を選ぶ"));
    expect(overwrite().checked).toBe(false);

    chosen = null;
    await user.click(button("録音先を選ぶ"));
    expect(panel().textContent, "選ばなければ前の指定を残す").toContain("/audio/other.wav");
  });

  it("形式は float32 固定で、選択肢を出さない", async () => {
    await openRunningLive();
    expect(panel().textContent).toContain("32-bit float（固定）");
    expect(within(panel()).queryByRole("combobox")).toBeNull();
    expect(within(panel()).queryByRole("radio")).toBeNull();
  });

  it("録音中は停止でき、結果のファイルと frames を示す", async () => {
    const user = await openRunningLive();
    await user.click(button("録音先を選ぶ"));
    await recordingState({ state: "recording", path: "/audio/take.wav", result: null });
    expect(panel().textContent).toContain("録音中です");
    expect(button("録音先を選ぶ").disabled).toBe(true);

    await user.click(button("録音を停止"));
    expect(calls[calls.length - 1]).toEqual({
      command: "stop_recording",
      request: { schema_version: 1 },
    });
    expect(panel().textContent).toContain("録音を保存しています");

    await recordingState({
      state: "finished",
      path: "/audio/take.wav",
      result: {
        files: [{ path: "/audio/take.wav", frames: 48000, state: "complete" }],
        saved_frames: 48000,
        failure: null,
      },
    });
    expect(panel().textContent).toContain("録音を保存しました");
    expect(panel().textContent).toContain("/audio/take.wav: 48000 frames、保存しました");
  });

  it("開始の失敗は、録音の案内と code を示す", async () => {
    startError = {
      code: "output_exists",
      message: "録音先に既にファイルがあります",
      retryable: false,
      details: { operation: "record" },
    };
    const user = await openRunningLive();
    await user.click(button("録音先を選ぶ"));
    await user.click(button("録音を開始"));

    const alert = screen.getByRole("alert").textContent;
    expect(alert).toContain("output_exists");
    expect(alert).toContain("上書きを指定");
  });

  it("録音先の権限の拒否には、マイクの案内を出さない", async () => {
    startError = {
      code: "permission_denied",
      message: "録音先に書き込めません",
      retryable: false,
      details: { operation: "record" },
    };
    const user = await openRunningLive();
    await user.click(button("録音先を選ぶ"));
    await user.click(button("録音を開始"));

    const alert = screen.getByRole("alert").textContent;
    expect(alert).toContain("書き込める場所");
    expect(alert).not.toContain("マイク");
  });

  it("Live が実行中でなければ開始できない", async () => {
    const user = await openRunningLive();
    await user.click(button("録音先を選ぶ"));
    await act(() => emit("engine_state", { schema_version: 1, state: "stopped" }));
    expect(button("録音を開始").disabled).toBe(true);
  });
});
