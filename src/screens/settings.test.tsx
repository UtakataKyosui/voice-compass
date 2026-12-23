// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";
import type { IpcError } from "@/ipc/types";

afterEach(() => {
  cleanup();
  clearMocks();
});

async function openSettings(hrtf: IpcError | null) {
  mockIPC(
    (command) => {
      if (command === "get_diagnostics") {
        return { schema_version: 1, hrtf };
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
  const user = userEvent.setup();
  render(<App />);
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  await user.click(within(nav).getByRole("button", { name: "Settings" }));
}

describe("Settings の診断", () => {
  it("HRTF エンジンがなければ、診断コードと SDK の番号を示す", async () => {
    await openSettings({
      code: "hrtf_unavailable",
      message: "HRTF エンジンの初期化に失敗しました",
      retryable: false,
      details: { audio_code: "BackendFailure", backend_code: 3 },
    });

    expect((await screen.findByRole("alert")).textContent).toContain("hrtf_unavailable");
    expect(screen.getByText("SDK の番号: 3")).toBeTruthy();
  });

  it("使えれば、診断コードはないと示す", async () => {
    await openSettings(null);

    expect(
      await screen.findByText("診断コードはありません（HRTF エンジンを使えます）"),
    ).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
