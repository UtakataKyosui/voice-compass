// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";
import type { Preset, PresetDraft, PresetWarning } from "@/ipc/types";
import responses from "../../src-tauri/tests/fixtures/ipc/responses.json";

const whisper = responses.list_presets.presets[0] as Preset;

/** 保存先の代わり。 */
let stored: Preset[];
let warnings: PresetWarning[];
let saved: PresetDraft[];

beforeEach(() => {
  stored = [whisper];
  warnings = [];
  saved = [];
  mockIPC((command, payload) => {
    const request = (payload as { request?: { preset: PresetDraft; id: string } }).request;
    if (command === "list_presets") {
      return { schema_version: 1, presets: [...stored], warnings };
    }
    if (command === "save_preset" && request) {
      const { id, name, position, tone } = request.preset;
      saved.push(request.preset);
      stored = [...stored.filter((p) => p.id !== id), { id, name, position, tone, builtin: false }];
    }
    if (command === "delete_preset" && request) {
      stored = stored.filter((p) => p.id !== request.id);
    }
    return null;
  });
});
afterEach(() => {
  cleanup();
  clearMocks();
});

async function open(user: UserEvent, name: string) {
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  await user.click(within(nav).getByRole("button", { name }));
}

const row = (name: string) => screen.findByRole("listitem", { name });

/** キーボードで押す。 */
async function press(user: UserEvent, target: HTMLElement) {
  target.focus();
  await user.keyboard("{Enter}");
}

describe("Presets 画面", () => {
  it("同梱は読み取り専用で、読み込むと位置を File 画面と共有する", async () => {
    stored = [{ ...whisper, position: { azimuth_deg: -90, elevation_deg: 0, distance_m: 0.5 } }];
    const user = userEvent.setup();
    render(<App />);
    await open(user, "Presets");

    const item = await row("Whisper");
    expect(within(item).getByText("同梱（読み取り専用）")).toBeTruthy();
    expect(within(item).queryByRole("button", { name: "削除" })).toBeNull();
    expect(within(item).queryByRole("button", { name: "編集" })).toBeNull();
    await press(user, within(item).getByRole("button", { name: "読み込む" }));
    expect(screen.getByText("読み込み中の preset: Whisper")).toBeTruthy();

    await open(user, "File");
    const azimuth = screen.getByRole<HTMLInputElement>("spinbutton", { name: /^方位角/ });
    expect(azimuth.value).toBe("-90");
  });

  it("同梱を複製して編集し、元に戻し、削除する", async () => {
    const user = userEvent.setup();
    render(<App />);
    await open(user, "Presets");

    await press(user, within(await row("Whisper")).getByRole("button", { name: "複製" }));
    await screen.findByRole("heading", { name: "「Whisper のコピー」の編集" });
    expect(saved[0]).toMatchObject({ base_id: whisper.id, name: "Whisper のコピー" });
    expect(saved[0].id).toMatch(/^user\./);

    const name = screen.getByRole<HTMLInputElement>("textbox", { name: "名前" });
    await user.clear(name);
    await user.type(name, "耳元");
    await press(user, screen.getByRole("button", { name: "元に戻す" }));
    expect(name.value).toBe("Whisper のコピー");
    await user.clear(name);
    await user.type(name, "耳元");
    await press(user, screen.getByRole("button", { name: "変更を保存" }));
    const item = await row("耳元");
    expect(saved[1]).toMatchObject({ id: saved[0].id, base_id: null, name: "耳元" });

    await press(user, within(item).getByRole("button", { name: "削除" }));
    expect(stored, "1 回目では消さない").toHaveLength(2);
    await press(user, within(item).getByRole("button", { name: "削除を確定" }));
    await waitFor(() => expect(screen.queryByRole("listitem", { name: "耳元" })).toBeNull());
    expect(stored).toEqual([whisper]);
  });

  it("現在の位置を新しい preset として保存する", async () => {
    const user = userEvent.setup();
    render(<App />);
    await open(user, "Presets");
    await row("Whisper");

    await user.type(screen.getByRole("textbox", { name: "現在の設定を保存する名前" }), "正面");
    await press(user, screen.getByRole("button", { name: "新しい preset として保存" }));

    await row("正面");
    expect(saved[0]).toMatchObject({
      base_id: null,
      position: { azimuth_deg: 0, elevation_deg: 0, distance_m: 1 },
      tone: { low_db: 0, high_db: 0, reverb_wet: 0, master_gain_db: -12 },
    });
  });

  it("読めないファイルの警告は起動直後の画面に出る", async () => {
    warnings = responses.list_presets.warnings as PresetWarning[];
    render(<App />);

    const list = await screen.findByRole("list", { name: "preset の警告" });
    expect(list.textContent).toContain("broken.json: 読めないため隔離しました");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("File");
  });

  it("保存の失敗は code と一緒に表示する", async () => {
    mockIPC((command) => {
      if (command === "list_presets") {
        return { schema_version: 1, presets: [whisper], warnings: [] };
      }
      throw {
        code: "preset_conflict",
        message: "保存しませんでした",
        retryable: false,
        details: null,
      };
    });
    const user = userEvent.setup();
    render(<App />);
    await open(user, "Presets");

    await press(user, within(await row("Whisper")).getByRole("button", { name: "複製" }));

    expect((await screen.findByRole("alert")).textContent).toContain("preset_conflict");
  });
});
