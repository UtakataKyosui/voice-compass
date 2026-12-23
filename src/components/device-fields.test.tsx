// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vite-plus/test";
import { DeviceFields } from "@/components/device-fields";
import type { Device } from "@/ipc/types";
import { DevicesProvider } from "@/state/devices";

function mic(channels: number): Device {
  const config = { channels, min_sample_rate: 48000, max_sample_rate: 48000 };
  return {
    id: "mic",
    name: "Mic",
    host: "CoreAudio",
    input: { is_default: true, configs: [config], error: null },
    output: null,
  };
}

afterEach(() => {
  cleanup();
  clearMocks();
});

describe("入力チャンネルの選択肢", () => {
  it("取り直して ch が減ったら、選んだ ch は変えず、ほかの使えない ch は出さない", async () => {
    let devices = [mic(8)];
    mockIPC(() => ({ schema_version: 1, devices }));
    const user = userEvent.setup();
    render(
      <DevicesProvider>
        <DeviceFields />
      </DevicesProvider>,
    );
    await screen.findByRole("option", { name: "ch8" });
    const select = screen.getByRole<HTMLSelectElement>("combobox", { name: "入力チャンネル" });
    await user.selectOptions(select, "5");

    devices = [mic(2)];
    await user.click(screen.getByRole("button", { name: "デバイス一覧を更新" }));

    const options = within(select).getAllByRole<HTMLOptionElement>("option");
    expect(options.map((option) => option.value)).toEqual(["1", "2", "5"]);
    expect(select.value).toBe("5");
  });
});
