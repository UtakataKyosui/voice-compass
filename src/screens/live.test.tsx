// @vitest-environment jsdom
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";
import type { Device, DeviceDirection, EngineState, IpcError, Meter } from "@/ipc/types";

const stereo: DeviceDirection = {
  is_default: true,
  configs: [{ channels: 2, min_sample_rate: 48000, max_sample_rate: 48000 }],
  error: null,
};

const unsupported: IpcError = {
  code: "unsupported_device",
  message: "48000Hz に対応していません（対応レート Hz: 44100）",
  retryable: false,
  details: null,
};

const DEVICES: Device[] = [
  { id: "mic", name: "Mic", host: "CoreAudio", input: stereo, output: null },
  { id: "phones", name: "Phones", host: "CoreAudio", input: null, output: stereo },
  {
    id: "speaker44",
    name: "Speaker 44.1",
    host: "CoreAudio",
    input: null,
    output: { is_default: false, configs: [], error: unsupported },
  },
];

let devices: Device[];
let calls: { command: string; request: unknown }[];
let startError: IpcError | null;

beforeEach(() => {
  devices = DEVICES;
  calls = [];
  startError = null;
  mockIPC(
    (command, payload) => {
      const { request } = (payload ?? {}) as { request?: unknown };
      if (command === "app_features") {
        return { schema_version: 1, live: true };
      }
      if (command === "list_devices") {
        return { schema_version: 1, devices };
      }
      if (command === "list_presets") {
        return { schema_version: 1, presets: [], warnings: [] };
      }
      calls.push({ command, request });
      if (command === "start_live" && startError) {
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

async function openLive(): Promise<UserEvent> {
  const user = userEvent.setup();
  render(<App />);
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  await user.click(await within(nav).findByRole("button", { name: "Live" }));
  await screen.findByRole("option", { name: "Phones" });
  return user;
}

async function engine(state: EngineState) {
  await act(() => emit("engine_state", { schema_version: 1, state }));
}

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const select = (name: string) => screen.getByRole<HTMLSelectElement>("combobox", { name });
const status = () => screen.getByRole("status").textContent;

describe("Live 画面", () => {
  it("既定のデバイスと ch を選んで、キーボードだけで開始と停止ができる", async () => {
    const user = await openLive();
    await user.selectOptions(select("入力チャンネル"), "2");

    button("開始").focus();
    await user.keyboard("{Enter}");
    expect(calls).toEqual([
      {
        command: "start_live",
        request: {
          schema_version: 1,
          input_device_id: "mic",
          output_device_id: "phones",
          input_channel: 2,
          position: { azimuth_deg: 0, elevation_deg: 0, distance_m: 1 },
        },
      },
    ]);
    await engine("running");
    expect(status()).toBe("実行中です（ミュート中）");
    expect(button("開始").disabled, "実行中の Start は押せない").toBe(true);
    expect(select("出力デバイス").disabled).toBe(true);

    button("ミュートを解除").focus();
    await user.keyboard(" ");
    expect(calls[calls.length - 1]).toEqual({
      command: "set_live_muted",
      request: { schema_version: 1, muted: false },
    });
    expect(status()).toBe("実行中です");

    button("停止").focus();
    await user.keyboard("{Enter}");
    expect(calls[calls.length - 1]).toEqual({
      command: "stop_live",
      request: { schema_version: 1 },
    });
    await engine("stopped");
    expect(status()).toBe("停止しています");
  });

  it("対応しないデバイスは理由を示し、開始できない", async () => {
    const user = await openLive();
    await user.selectOptions(select("出力デバイス"), "speaker44");

    expect(screen.getByText(unsupported.message)).toBeTruthy();
    expect(select("出力デバイス").getAttribute("aria-describedby")).toBeTruthy();
    expect(button("開始").disabled).toBe(true);
  });

  it("開始の失敗は理由と code を示す", async () => {
    startError = {
      code: "render_busy",
      message: "変換の実行中は Live を始められません",
      retryable: true,
      details: null,
    };
    const user = await openLive();
    await user.click(button("開始"));

    expect(screen.getByRole("alert").textContent).toContain("render_busy");
  });

  it("レベルと無信号とクリップ警告を表示し、NaN を出さない", async () => {
    const user = await openLive();
    const levels = (input: Meter, output: Meter) =>
      act(() => emit("levels", { schema_version: 1, input, output }));
    const silent: Meter = { rms_dbfs: null, peak_dbfs: null, clipped: false };
    const meters = () => screen.getByRole("group", { name: "入力レベル" }).textContent;

    expect(meters()).toContain("RMS -∞ dBFS / peak -∞ dBFS");
    await user.click(button("開始"));
    await engine("running");
    await levels({ rms_dbfs: -18.25, peak_dbfs: 0, clipped: true }, silent);
    expect(meters()).toContain("RMS -18.3 dBFS / peak 0.0 dBFS");
    expect(screen.getByRole("alert").textContent).toBe("入力レベルがクリップしました");
    expect(screen.getByRole("group", { name: "出力レベル" }).textContent).toContain("-∞ dBFS");

    await levels(silent, silent);
    expect(meters()).toContain("RMS -∞ dBFS");
    expect(screen.queryByRole("alert"), "警告は消すまで残る").toBeTruthy();
    button("クリップ警告を消す").focus();
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("alert")).toBeNull();

    await levels({ rms_dbfs: -6, peak_dbfs: -3, clipped: false }, silent);
    await engine("stopped");
    expect(meters(), "停止中は無信号").toContain("RMS -∞ dBFS");
    expect(document.body.textContent).not.toContain("NaN");
  });

  it("マイクの拒否は OS の設定を案内する", async () => {
    startError = {
      code: "permission_denied",
      message: "音声デバイスを使う権限がありません",
      retryable: false,
      details: null,
    };
    const user = await openLive();
    await user.click(button("開始"));

    const alert = screen.getByRole("alert").textContent;
    expect(alert).toContain("プライバシーとセキュリティ");
    expect(alert).toContain("permission_denied");
  });

  it("入力がずっと無音なら、権限の確認を促し、音が届けば消す", async () => {
    const user = await openLive();
    const silent: Meter = { rms_dbfs: null, peak_dbfs: null, clipped: false };
    const hint = () => screen.queryByText(/開始してから入力が無音です/);
    const input = (meter: Meter) =>
      act(() => emit("levels", { schema_version: 1, input: meter, output: silent }));
    await user.click(button("開始"));
    await engine("running");
    expect(hint(), "値が届く前は出さない").toBeNull();

    await input(silent);
    expect(hint()).toBeTruthy();
    await input({ rms_dbfs: -50, peak_dbfs: -40, clipped: false });
    expect(hint()).toBeNull();
    await input(silent);
    expect(hint(), "一度届いた後の無音では出さない").toBeNull();
  });

  it("切断の案内は再選択と開始を促す", async () => {
    await openLive();
    await act(() =>
      emit("engine_error", {
        schema_version: 1,
        error: { code: "device_lost", message: "切断", retryable: false, details: null },
      }),
    );

    expect(screen.getByRole("alert").textContent).toContain("デバイスを選び直して「開始」");
  });

  it("切断の後は一覧を取り直し、消えたデバイスは選び直すまで開始できない", async () => {
    const user = await openLive();
    await user.click(button("開始"));
    await engine("running");
    devices = DEVICES.filter((device) => device.id !== "mic");

    await engine("reconnect_required");

    expect(await screen.findByRole("option", { name: "選び直してください" })).toBeTruthy();
    expect(button("開始").disabled).toBe(true);
    expect(calls.filter((call) => call.command === "start_live")).toHaveLength(1);
  });
});
