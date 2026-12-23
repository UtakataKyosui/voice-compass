// @vitest-environment jsdom
// Rust の契約テスト（src-tauri/tests/ipc_contract.rs）と同じ fixture を読む。型を付けた値と
// 一致することで、TypeScript の型（tsc が検査する）と Rust の DTO が同じ形だと確かめる。
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vite-plus/test";
import errors from "../../src-tauri/tests/fixtures/ipc/errors.json";
import events from "../../src-tauri/tests/fixtures/ipc/events.json";
import requests from "../../src-tauri/tests/fixtures/ipc/requests.json";
import responses from "../../src-tauri/tests/fixtures/ipc/responses.json";
import { call, subscribe, toIpcError } from "@/ipc/client";
import {
  type Commands,
  type DeviceList,
  ERROR_CODES,
  type Events,
  type IpcError,
  type Position,
  type PresetList,
  type Tone,
} from "@/ipc/types";

afterEach(clearMocks);

const right: Position = { azimuth_deg: 90, elevation_deg: 0, distance_m: 1 };
const tone: Tone = { low_db: 2, high_db: -1, reverb_wet: 0, master_gain_db: -12 };

const VALID: { [K in keyof Commands]?: Commands[K]["request"] } = {
  start_live: {
    schema_version: 1,
    input_device_id: "in-1",
    output_device_id: "out-1",
    input_channel: 1,
    position: right,
  },
  stop_live: { schema_version: 1 },
  set_live_muted: { schema_version: 1, muted: false },
  set_parameters: { schema_version: 1, position: right },
  start_render: {
    schema_version: 1,
    input: "/audio/in.wav",
    output: "/audio/out.wav",
    placement: { kind: "fixed", position: right },
    overwrite: false,
    tone: null,
  },
  cancel_render: { schema_version: 1, job_id: 7 },
  reveal_output: { schema_version: 1, job_id: 7 },
  export_trajectory: {
    schema_version: 1,
    path: "/audio/path.json",
    json: '{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":0,"elevation_deg":0,"distance_m":1}]}',
    overwrite: false,
  },
  save_preset: {
    schema_version: 1,
    preset: {
      id: "user.sample",
      base_id: "builtin.whisper.v1",
      name: "Sample",
      position: right,
      tone,
    },
  },
  delete_preset: { schema_version: 1, id: "user.sample" },
};

function fixtureCase(command: string, name: string) {
  const found = requests.find((entry) => entry.command === command && entry.case === name);
  expect(found, `${command} ${name}`).toBeDefined();
  return found;
}

describe("request の fixture", () => {
  it.each(Object.entries(VALID))(
    "%s は型を付けた引数と同じ形で invoke する",
    async (name, args) => {
      const command = name as keyof Commands;
      const received: unknown[] = [];
      mockIPC((cmd, payload) => {
        received.push([cmd, payload]);
        return null;
      });

      await (call as (command: string, request: unknown) => Promise<unknown>)(command, args);

      expect(received).toEqual([[command, { request: fixtureCase(command, "valid")?.request }]]);
    },
  );

  it("未知の schema と不正な位置は、決まった code で失敗する", async () => {
    for (const [name, code] of [
      ["unknown_schema", "unsupported_schema_version"],
      ["zero_distance", "invalid_position"],
    ]) {
      const entry = fixtureCase("set_parameters", name);
      expect(entry?.error).toBe(code);
      mockIPC(() => {
        throw { ...errors.samples[0], code: entry?.error };
      });
      await expect(
        call("set_parameters", { schema_version: 1, position: right }),
      ).rejects.toMatchObject({ code });
    }
  });
});

describe("error の fixture", () => {
  it("code の一覧が一致する", () => {
    expect([...ERROR_CODES]).toEqual(errors.codes);
  });

  it("IpcError はそのまま、それ以外は internal にする", () => {
    for (const sample of errors.samples) {
      expect(toIpcError(sample)).toBe(sample);
    }
    const unknown: IpcError = {
      code: "internal",
      message: "command greet not found",
      retryable: false,
      details: null,
    };
    expect(toIpcError("command greet not found")).toEqual(unknown);
    expect(toIpcError({ code: "made_up", message: "x" }).code).toBe("internal");
  });
});

describe("response の fixture", () => {
  it("一覧と job_id を型どおりに受け取る", async () => {
    const devices: DeviceList = {
      schema_version: 1,
      devices: [
        {
          id: "out-1",
          name: "Headphones",
          host: "CoreAudio",
          input: null,
          output: {
            is_default: true,
            configs: [{ channels: 2, min_sample_rate: 44100, max_sample_rate: 48000 }],
            error: null,
          },
        },
      ],
    };
    const presets: PresetList = {
      schema_version: 1,
      presets: [
        {
          id: "builtin.whisper.v1",
          name: "Whisper",
          builtin: true,
          position: { azimuth_deg: 0, elevation_deg: 0, distance_m: 1 },
          tone,
        },
      ],
      warnings: [{ file: "broken.json", code: "quarantined", message: "読めないため隔離しました" }],
    };
    const started: Commands["start_render"]["result"] = { job_id: 7 };
    mockIPC((cmd) => responses[cmd as keyof typeof responses]);

    await expect(call("list_devices")).resolves.toEqual(devices);
    await expect(call("list_presets")).resolves.toEqual(presets);
    await expect(call("get_diagnostics")).resolves.toEqual(responses.get_diagnostics);
    await expect(call("app_features")).resolves.toEqual(responses.app_features);
    await expect(call("start_render", VALID.start_render as never)).resolves.toEqual(started);
  });
});

describe("event の fixture", () => {
  it.each(Object.keys(events) as (keyof Events)[])(
    "%s を受け取り、未知の schema は捨てる",
    async (name) => {
      mockIPC(() => null, { shouldMockEvents: true });
      const received: unknown[] = [];
      const stop = subscribe(name, (payload) => received.push(payload));
      // 購読の登録が終わるのを待つ。
      await vi.waitFor(async () => {
        await emit(name, events[name][0]);
        expect(received.length).toBeGreaterThan(0);
      });
      received.length = 0;

      for (const payload of events[name]) {
        await emit(name, payload);
      }
      await emit(name, { ...events[name][0], schema_version: 2 });
      expect(received).toEqual(events[name]);

      stop();
      await emit(name, events[name][0]);
      expect(received).toEqual(events[name]);
    },
  );
});
