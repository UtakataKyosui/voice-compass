// @vitest-environment jsdom
// Web 版の実装に差し替えた画面。動かない操作を出さないことを確かめる（Issue #201）。
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vite-plus/test";
import App from "@/App";
import { call } from "@/ipc/client";

vi.mock("@/platform/desktop", () => import("@/platform/web"));

afterEach(cleanup);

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

  it("says that conversion is unavailable instead of showing its controls", async () => {
    render(<App />);
    expect(screen.getByText("Web 版の変換はまだ作っている途中で、使えません。")).toBeTruthy();
    await userEvent.click(screen.getByRole("radio", { name: "移動テンプレート" }));
    expect(screen.queryByRole("radio", { name: "軌跡の JSON" })).toBeNull();
    expect(buttonNames()).toEqual(["File", "Presets"]);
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
