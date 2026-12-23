// @vitest-environment jsdom
// 録音の失敗の表示（Issue #100）。Rust の契約テストと同じ fixture の結果を流し、ファイル名、
// frames、原因がそのまま表示されることを確かめる。
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import events from "../../src-tauri/tests/fixtures/ipc/events.json";
import App from "@/App";
import type { RecordingStateEvent } from "@/ipc/types";

const failures = (events.recording_state as RecordingStateEvent[]).filter(
  (event) => event.result?.failure,
);

beforeEach(() => {
  mockIPC(
    (command) => {
      if (command === "app_features") {
        return { schema_version: 1, live: true };
      }
      if (command === "list_devices") {
        return { schema_version: 1, devices: [] };
      }
      if (command === "list_presets") {
        return { schema_version: 1, presets: [], warnings: [] };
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

async function openLive() {
  const user = userEvent.setup();
  render(<App />);
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  await user.click(await within(nav).findByRole("button", { name: "Live" }));
}

const panel = () => screen.getByRole("region", { name: "録音" });

async function engine(state: "running" | "reconnect_required") {
  await act(() => emit("engine_state", { schema_version: 1, state }));
}

describe("録音の失敗の表示", () => {
  it("fixture は、満杯、overrun、権限の拒否、切断を含む", () => {
    expect(failures.map((event) => event.result?.failure?.cause)).toEqual([
      "disk_full",
      "queue_overrun",
      "permission_denied",
      "interrupted",
    ]);
  });

  it.each(failures)(
    "$result.failure.cause: ファイル名、frames、原因を結果のとおりに示す",
    async (event) => {
      await openLive();
      await engine("running");
      await act(() => emit("recording_state", event));

      const text = panel().textContent;
      expect(text).toContain("録音は失敗しました");
      expect(text).toContain(event.result?.failure?.message);
      expect(text).toContain(event.result?.failure?.cause);
      expect(text).toContain(`保存できた長さ: ${event.result?.saved_frames} frames`);
      const items = within(panel()).getAllByRole("listitem");
      expect(items.map((item) => item.textContent)).toEqual(
        event.result?.files.map(
          (file) =>
            `${file.path}: ${file.frames} frames、${
              file.state === "partial"
                ? "途中までを保存しました"
                : "確定できませんでした。開けない可能性があります"
            }`,
        ),
      );
    },
  );

  it("中断はライブ経路の原因と案内を示し、実行中とは表示しない", async () => {
    await openLive();
    const interrupted = failures.find((event) => event.result?.failure?.cause === "interrupted");
    await engine("reconnect_required");
    await act(() => emit("recording_state", interrupted));

    const text = panel().textContent;
    expect(text).toContain("入力デバイスが切断されたか、構成が変わりました（device_lost）");
    expect(text).toContain("デバイスを選び直して「開始」");
    expect(text).not.toContain("Live は実行中です");
  });

  it("保存先の失敗だけなら、Live が実行中のままであることを示す", async () => {
    await openLive();
    await engine("running");
    await act(() => emit("recording_state", failures[0]));

    expect(panel().textContent).toContain("Live は実行中です");
    expect(panel().textContent).toContain("空き容量");
  });
});
