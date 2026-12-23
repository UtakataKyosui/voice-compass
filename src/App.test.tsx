// @vitest-environment jsdom
// 画面のテストだけ DOM を使う。.github/scripts のテストは Node のまま動かす。
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";

afterEach(cleanup);

const SCREEN_NAMES = ["Live", "File", "Presets", "Settings"];

function navButton(name: string) {
  return within(screen.getByRole("navigation", { name: "画面の切り替え" })).getByRole("button", {
    name,
  });
}

function heading() {
  return screen.getByRole("heading", { level: 1 });
}

/** Tab だけで目的のボタンまで進む。届かなければ失敗させる。 */
async function tabTo(user: UserEvent, target: HTMLElement) {
  for (let step = 0; step < 20 && document.activeElement !== target; step += 1) {
    await user.tab();
  }
  expect(document.activeElement, "Tab だけで到達できること").toBe(target);
}

describe("起動", () => {
  it("File 画面を表示し、4 画面へのナビゲーションを見せる", () => {
    render(<App />);

    expect(heading().textContent).toBe("File");
    expect(navButton("File").getAttribute("aria-current")).toBe("page");
    const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
    expect(
      within(nav)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(SCREEN_NAMES);
    expect(document.activeElement, "起動直後はフォーカスを奪わない").toBe(document.body);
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
  it.each(["{Enter}", " "])("Tab と %j で 4 画面すべてに移動し、見出しへ移る", async (key) => {
    const user = userEvent.setup();
    render(<App />);

    for (const name of SCREEN_NAMES) {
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
  });
});
