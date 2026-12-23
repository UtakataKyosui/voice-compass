// @vitest-environment jsdom
// 画面のテストだけ DOM を使う。.github/scripts のテストは Node のまま動かす。
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";

/** `app_features` が返す、このビルドの機能。 */
let live: boolean;

beforeEach(() => {
  live = false;
  mockIPC(
    (command) => {
      if (command === "app_features") {
        return { schema_version: 1, live };
      }
      if (command === "list_devices") {
        return { schema_version: 1, devices: [] };
      }
      if (command === "list_presets") {
        return { schema_version: 1, presets: [], warnings: [] };
      }
      if (command === "get_diagnostics") {
        return { schema_version: 1, hrtf: null };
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

const SCREEN_NAMES = ["File", "Presets", "Settings"];
const LIVE_SCREEN_NAMES = ["Live", ...SCREEN_NAMES];

function navButton(name: string) {
  return within(screen.getByRole("navigation", { name: "画面の切り替え" })).getByRole("button", {
    name,
  });
}

function heading() {
  return screen.getByRole("heading", { level: 1 });
}

function navNames() {
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  return within(nav)
    .getAllByRole("button")
    .map((button) => button.textContent);
}

/** 画面を描き、機能の問い合わせの結果が反映されるまで待つ。 */
async function renderApp() {
  render(<App />);
  if (live) {
    await screen.findByRole("button", { name: "Live" });
  }
}

/** Tab だけで目的のボタンまで進む。届かなければ失敗させる。 */
async function tabTo(user: UserEvent, target: HTMLElement) {
  for (let step = 0; step < 20 && document.activeElement !== target; step += 1) {
    await user.tab();
  }
  expect(document.activeElement, "Tab だけで到達できること").toBe(target);
}

describe("起動", () => {
  it("Live のないビルドは、File 画面を表示して 3 画面へのナビゲーションを見せる", async () => {
    await renderApp();

    expect(heading().textContent).toBe("File");
    expect(navButton("File").getAttribute("aria-current")).toBe("page");
    expect(navNames()).toEqual(SCREEN_NAMES);
    expect(document.activeElement, "起動直後はフォーカスを奪わない").toBe(document.body);
  });

  it("Live のあるビルドは、4 画面へのナビゲーションを見せる", async () => {
    live = true;
    await renderApp();

    expect(heading().textContent).toBe("File");
    expect(navNames()).toEqual(LIVE_SCREEN_NAMES);
  });

  it("greet の入力欄とロゴを表示しない", () => {
    render(<App />);

    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
    expect(screen.queryByText(/greet/i)).toBeNull();
  });
});

describe("キーボードでの移動", () => {
  it.each([
    { key: "{Enter}", withLive: false },
    { key: " ", withLive: false },
    { key: "{Enter}", withLive: true },
    { key: " ", withLive: true },
  ])("Tab と $key ですべての画面に移動する（Live: $withLive）", async ({ key, withLive }) => {
    live = withLive;
    const user = userEvent.setup();
    await renderApp();

    for (const name of withLive ? LIVE_SCREEN_NAMES : SCREEN_NAMES) {
      await tabTo(user, navButton(name));
      await user.keyboard(key);

      expect(heading().textContent).toBe(name);
      expect(document.activeElement).toBe(heading());
      expect(screen.getByRole("main", { name })).toBeTruthy();
      expect(navButton(name).getAttribute("aria-current")).toBe("page");
      expect(document.querySelectorAll("[aria-current]")).toHaveLength(1);

      // 次の画面を選ぶために、ナビゲーションの手前まで戻る。
      heading().blur();
    }
  });
});

describe("Settings", () => {
  it("デバイスの既定を選べる項目と、診断の項目を持つ", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(navButton("Settings"));

    for (const name of ["既定の入力デバイス", "既定の出力デバイス"]) {
      expect(screen.getByRole<HTMLSelectElement>("combobox", { name })).toBeTruthy();
    }
    expect(screen.getByText("SDK の診断コード").nextElementSibling).toBeTruthy();
    const log = screen.getByText("ログの場所").nextElementSibling;
    expect(log?.textContent).toContain("未対応");
    expect(screen.getByText(/この版には Live がないため/)).toBeTruthy();
  });
});
