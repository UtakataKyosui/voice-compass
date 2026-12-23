// @vitest-environment jsdom
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";

/** `set_parameters` に渡った位置。 */
let sent: unknown[];

beforeEach(() => {
  sent = [];
  mockIPC(
    (command, payload) => {
      if (command === "app_features") {
        return { schema_version: 1, live: true };
      }
      if (command === "list_devices") {
        return { schema_version: 1, devices: [] };
      }
      if (command === "set_parameters") {
        sent.push((payload as { request: { position: unknown } }).request.position);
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

const dial = () => screen.getByRole<HTMLInputElement>("slider", { name: "方位角（上面図）" });
const azimuthInput = () => screen.getByRole<HTMLInputElement>("spinbutton", { name: /^方位角/ });
const azimuth = () => dial().value;

/** 上面図の中心を (100, 100) にして、点 (x, y) を押す。 */
function press(x: number, y: number) {
  const area = dial().parentElement as HTMLElement;
  area.getBoundingClientRect = () => new DOMRect(0, 0, 200, 200);
  fireEvent.pointerDown(area, { clientX: x, clientY: y, buttons: 1, pointerId: 1 });
}

async function type(user: UserEvent, input: HTMLInputElement, text: string) {
  await user.clear(input);
  await user.type(input, text);
}

/** Live 画面へ移り、実行中の状態を届ける。 */
async function openRunningLive(user: UserEvent) {
  const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
  await user.click(await within(nav).findByRole("button", { name: "Live" }));
  await waitFor(async () => {
    await emit("engine_state", { schema_version: 1, state: "running" });
    expect(dial().disabled).toBe(false);
  });
}

describe("上面図と方位角の数値入力", () => {
  it("ドラッグと数値入力が同じ値になる", async () => {
    const user = userEvent.setup();
    render(<App />);
    await openRunningLive(user);

    press(190, 100);
    expect(azimuth()).toBe("90");
    expect(azimuthInput().value).toBe("90");
    await waitFor(() => expect(sent.length).toBeGreaterThan(0));
    await waitFor(() =>
      expect(sent[sent.length - 1]).toEqual({ azimuth_deg: 90, elevation_deg: 0, distance_m: 1 }),
    );
    const dragged = sent[sent.length - 1];

    press(100, 10);
    await waitFor(() => expect(sent[sent.length - 1]).not.toEqual(dragged));
    await type(user, azimuthInput(), "90");
    expect(azimuth()).toBe("90");
    await waitFor(() => expect(sent[sent.length - 1]).toEqual(dragged));
  });

  it("左と背後をドラッグで指定できる", () => {
    render(<App />);

    press(10, 100);
    expect(azimuth()).toBe("-90");
    expect(dial().getAttribute("aria-valuetext")).toBe("左 90度");
    press(100, 190);
    expect(azimuth()).toBe("-180");
    expect(dial().getAttribute("aria-valuetext")).toBe("背後");
  });

  it("矢印キーは 1°、Shift では 10° 動き、180° で回り込む", async () => {
    const user = userEvent.setup();
    render(<App />);
    dial().focus();

    await user.keyboard("{ArrowRight}");
    expect(azimuth()).toBe("1");
    await user.keyboard("{Shift>}{ArrowRight}{/Shift}");
    expect(azimuth()).toBe("11");
    await user.keyboard("{ArrowLeft}{ArrowDown}{ArrowUp}");
    expect(azimuth()).toBe("10");
    await type(user, azimuthInput(), "179");
    dial().focus();
    await user.keyboard("{ArrowRight}");
    expect(azimuth()).toBe("-180");
    await user.keyboard("{ArrowLeft}");
    expect(azimuth()).toBe("179");
  });

  it("数値入力の上下の矢印も 1° と 10°", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(azimuthInput());

    await user.keyboard("{ArrowUp}{Shift>}{ArrowUp}{/Shift}{ArrowDown}");
    expect(azimuthInput().value).toBe("10");
  });

  it("範囲の外の角度は回り込んだ値にし、数値でない入力は適用しない", async () => {
    const user = userEvent.setup();
    render(<App />);

    await type(user, azimuthInput(), "270");
    expect(azimuth()).toBe("-90");
    await user.clear(azimuthInput());
    expect(azimuth()).toBe("-90");
    await user.tab();
    expect(azimuthInput().value).toBe("-90");
  });
});

describe("Live の位置の操作", () => {
  it("停止中は操作できず、何も送らない", async () => {
    const user = userEvent.setup();
    render(<App />);
    const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
    await user.click(await within(nav).findByRole("button", { name: "Live" }));

    expect(azimuthInput().disabled).toBe(true);
    press(190, 100);
    expect(azimuth()).toBe("0");
    expect(sent).toEqual([]);
  });

  it("画面を移っても位置を保つ", async () => {
    const user = userEvent.setup();
    render(<App />);
    press(190, 100);
    const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
    await user.click(within(nav).getByRole("button", { name: "Settings" }));
    await user.click(within(nav).getByRole("button", { name: "File" }));

    expect(azimuth()).toBe("90");
  });
});
