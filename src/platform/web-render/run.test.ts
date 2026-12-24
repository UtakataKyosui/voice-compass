// 変換 1 回分の受け渡し。wasm の代わりに host の関数を直接呼ぶ（Issue #204）。
import { describe, expect, it } from "vite-plus/test";
import { CHUNK_BYTES, chunkedInput, chunkedOutput } from "@/platform/web-render/chunks";
import type { RenderMessage, RenderSettings } from "@/platform/web-render/messages";
import { type ModuleFactory, runRender } from "@/platform/web-render/run";

type Host = Parameters<ModuleFactory>[0]["webRenderHost"];

const SETTINGS: RenderSettings = {
  placement: { kind: "fixed", position: { azimuth_deg: 90, elevation_deg: 0, distance_m: 1 } },
  tone: null,
};
const encode = (value: unknown) => new TextEncoder().encode(JSON.stringify(value));
const COMPLETED = encode({ state: "completed", input_frames: 1000 });

/** `main` を wasm の `main` として 1 回変換し、送った message を返す。 */
async function run(main: (host: Host, args: string[]) => void, now: () => number = () => 0) {
  const messages: RenderMessage[] = [];
  await runRender(SETTINGS, {
    loadModule: async () => async (options) => ({
      callMain(args) {
        main(options.webRenderHost, args);
        return 0;
      },
    }),
    input: {
      size: 4,
      readSlice: (start, end) => {
        if (start >= 2) {
          throw new Error("読めない");
        }
        return new Uint8Array([1, 2, 3, 4]).subarray(start, Math.min(end, 2));
      },
    },
    now,
    post: (message) => messages.push(message),
  });
  return messages;
}

describe("runRender", () => {
  it("passes the settings and returns the finished output", async () => {
    let request: unknown;
    const [message, ...rest] = await run((host, args) => {
      request = JSON.parse(args[0]);
      host.write(0, new Uint8Array([0, 0]));
      host.write(2, new Uint8Array([7, 8]));
      host.write(0, new Uint8Array([9]));
      host.reply(COMPLETED);
    });
    expect(request).toEqual({ schema_version: 1, ...SETTINGS });
    expect(rest).toEqual([]);
    if (message.state !== "completed") {
      throw new Error("完了するはず");
    }
    expect(message.input_frames).toBe(1000);
    expect([...new Uint8Array(await message.output.arrayBuffer())]).toEqual([9, 0, 7, 8]);
  });

  it("sends progress at most every 100 ms and the end at once", async () => {
    let time = 0;
    const messages = await run(
      (host) => {
        for (let processed = 0; processed < 100; processed += 1) {
          host.progress(processed, 100);
          time += 10;
        }
        host.reply(COMPLETED);
      },
      () => time,
    );
    const progress = messages.slice(0, -1);
    expect(progress).toHaveLength(10);
    expect(progress[1]).toEqual({ state: "running", processed_frames: 10, total_frames: 100 });
    expect(messages[messages.length - 1].state).toBe("completed");
  });

  it("reports a failure without the partial output", async () => {
    const messages = await run((host) => {
      host.write(0, new Uint8Array(44));
      host.reply(encode({ state: "failed", error: { code: "hrtf_unavailable", message: "ない" } }));
    });
    expect(messages).toEqual([
      {
        state: "failed",
        error: { code: "hrtf_unavailable", message: "ない", retryable: false, details: null },
      },
    ]);
  });

  it.each([
    [
      "wasm が異常終了",
      () => {
        throw new Error("out of memory");
      },
      "out of memory",
    ],
    ["結果がない", () => undefined, "結果が返りませんでした"],
  ])("%s なら internal の失敗にする", async (_, main, reason) => {
    const messages = await run(main);
    expect(messages).toHaveLength(1);
    expect(messages[0]).toMatchObject({ state: "failed", error: { code: "internal" } });
    expect(JSON.stringify(messages[0])).toContain(reason);
  });

  it("returns a negative value instead of throwing into wasm", async () => {
    await run((host) => {
      expect(host.read(0, new Uint8Array(1))).toBe(1);
      expect(host.read(2, new Uint8Array(1))).toBe(-1);
      expect(host.write(5, new Uint8Array(1))).toBe(-1);
      host.reply(COMPLETED);
    });
  });
});

it("reads the input in chunks and joins small reads", () => {
  const size = 2 * CHUNK_BYTES + 3;
  const slices: [number, number][] = [];
  const read = chunkedInput(size, (start, end) => {
    slices.push([start, end]);
    return new Uint8Array(end - start).fill(start / CHUNK_BYTES);
  });
  const target = new Uint8Array(CHUNK_BYTES / 4);
  let offset = 0;
  for (let count = read(0, target); count > 0; count = read(offset, target)) {
    expect(target[0]).toBe(Math.floor(offset / CHUNK_BYTES));
    offset += count;
  }
  expect(offset).toBe(size);
  expect(slices).toEqual([
    [0, CHUNK_BYTES],
    [CHUNK_BYTES, 2 * CHUNK_BYTES],
    [2 * CHUNK_BYTES, size],
  ]);
});

it("keeps the order of the output across chunks", async () => {
  const output = chunkedOutput();
  output.write(0, new Uint8Array([1, 1]));
  const body = Uint8Array.from({ length: CHUNK_BYTES + 5 }, (_, index) => index % 251);
  output.write(2, body.subarray(0, 100));
  output.write(102, body.subarray(100));
  const bytes = new Uint8Array(await output.finish().arrayBuffer());
  expect(bytes.length).toBe(body.length + 2);
  expect(bytes.subarray(2).every((value, index) => value === body[index])).toBe(true);
});
