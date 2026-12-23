// @vitest-environment jsdom
// 録音の command の引数が、Rust と共有する fixture と同じ形かを確かめる（Issue #96）。
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vite-plus/test";
import requests from "../../src-tauri/tests/fixtures/ipc/requests.json";
import { call } from "@/ipc/client";

afterEach(clearMocks);

const sent: unknown[] = [];

function valid(command: string) {
  const found = requests.find((entry) => entry.command === command && entry.case === "valid");
  expect(found, command).toBeDefined();
  return [command, { request: found?.request }];
}

describe("録音の command の fixture", () => {
  it("型を付けた引数と同じ形で invoke する", async () => {
    mockIPC((cmd, payload) => {
      sent.push([cmd, payload]);
      return null;
    });

    await call("start_recording", {
      schema_version: 1,
      path: "/audio/take.wav",
      overwrite: false,
    });
    await call("stop_recording", { schema_version: 1 });

    expect(sent).toEqual([valid("start_recording"), valid("stop_recording")]);
  });
});
