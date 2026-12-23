// @vitest-environment jsdom
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vite-plus/test";
import App from "@/App";
import errors from "../../src-tauri/tests/fixtures/ipc/errors.json";

afterEach(() => {
  cleanup();
  clearMocks();
});

const slider = (name: string) =>
  screen.getByRole<HTMLInputElement>("slider", { name: `${name}のスライダー` });
const input = (name: string) =>
  screen.getByRole<HTMLInputElement>("spinbutton", { name: new RegExp(`^${name}`) });

describe("仰角と距離", () => {
  it("距離は矢印キーで 0.1m、Shift で 1m 動き、範囲の端で止まる", async () => {
    const user = userEvent.setup();
    render(<App />);
    slider("距離").focus();

    await user.keyboard("{ArrowRight}{ArrowRight}{ArrowRight}");
    expect(input("距離").value).toBe("1.3");
    await user.keyboard("{Shift>}{ArrowLeft}{/Shift}");
    expect(input("距離").value).toBe("0.3");
    await user.keyboard("{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}");
    expect(input("距離").value).toBe("0.1");
    expect(slider("距離").step).toBe("0.1");
  });

  it("仰角は矢印キーで 1°、Shift で 10° 動き、±90 で止まる", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(input("仰角"));

    await user.keyboard("{ArrowUp}{Shift>}{ArrowUp}{/Shift}");
    expect(slider("仰角").value).toBe("11");
    slider("仰角").focus();
    await user.keyboard(`{Shift>}${"{ArrowUp}".repeat(9)}{/Shift}`);
    expect(input("仰角").value).toBe("90");
  });

  it("スライダーと数値入力が同じ値になる", async () => {
    const user = userEvent.setup();
    render(<App />);

    fireEvent.change(slider("仰角"), { target: { value: "-30" } });
    expect(input("仰角").value).toBe("-30");
    await user.clear(input("距離"));
    await user.type(input("距離"), "2.5");
    expect(slider("距離").value).toBe("2.5");
  });

  it.each(["0", "11"])(
    "距離 %s は書き換えずに範囲を示し、command のエラーを表示する",
    async (text) => {
      const user = userEvent.setup();
      const sent: number[] = [];
      mockIPC(
        (command, payload) => {
          const { request } = payload as { request: { position: { distance_m: number } } };
          if (command === "app_features") {
            return { schema_version: 1, live: true };
          }
          if (command === "list_devices") {
            return { schema_version: 1, devices: [] };
          }
          if (command === "set_parameters") {
            sent.push(request.position.distance_m);
            if (request.position.distance_m < 0.1 || request.position.distance_m > 10) {
              throw errors.samples[0];
            }
          }
          return null;
        },
        { shouldMockEvents: true },
      );
      render(<App />);
      const nav = screen.getByRole("navigation", { name: "画面の切り替え" });
      await user.click(await within(nav).findByRole("button", { name: "Live" }));
      await waitFor(async () => {
        await emit("engine_state", { schema_version: 1, state: "running" });
        expect(input("距離").disabled).toBe(false);
      });

      await user.clear(input("距離"));
      await user.type(input("距離"), text);

      expect(screen.getByText("距離の範囲は 0.1〜10m です")).toBeTruthy();
      expect((await screen.findByRole("alert")).textContent).toContain("invalid_position");
      expect(sent[sent.length - 1]).toBe(Number(text));
      expect(input("距離").value).toBe(text);
    },
  );
});
