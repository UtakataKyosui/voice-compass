// Worker の寿命と、画面に渡す event（Issue #204）。
import { beforeEach, describe, expect, it, vi } from "vite-plus/test";
import type { RenderProgressEvent } from "@/ipc/types";
import type { RenderMessage, RenderSettings } from "@/platform/web-render/messages";
import { createRenderer } from "@/platform/web-render/renderer";

class FakeWorker extends EventTarget {
  posted: unknown[] = [];
  terminated = false;
  postMessage(message: unknown) {
    this.posted.push(message);
  }
  terminate() {
    this.terminated = true;
  }
  send(data: RenderMessage) {
    this.dispatchEvent(new MessageEvent("message", { data }));
  }
}

const INPUT = new Blob(["wav"]);
const OUTPUT = new Blob(["out"]);
const SETTINGS: RenderSettings = {
  placement: { kind: "trajectory_json", json: "{}" },
  tone: null,
};
const COMPLETED: RenderMessage = { state: "completed", input_frames: 10, output: OUTPUT };

let workers: FakeWorker[];
let events: [RenderProgressEvent, Blob | null][];
let renderer: ReturnType<typeof createRenderer>;

beforeEach(() => {
  workers = [];
  events = [];
  renderer = createRenderer({
    moduleUrl: "/wasm/web-render.mjs",
    onEvent: (event, output) => events.push([event, output]),
    createWorker: () => {
      const worker = new FakeWorker();
      workers.push(worker);
      return worker as unknown as Worker;
    },
  });
});

const states = () => events.map(([{ job_id, state }]) => [job_id, state]);

describe("createRenderer", () => {
  it("reports progress and hands over the finished output", () => {
    const job_id = renderer.start(INPUT, SETTINGS);
    expect(workers[0].posted).toEqual([
      { moduleUrl: "/wasm/web-render.mjs", input: INPUT, settings: SETTINGS },
    ]);
    workers[0].send({ state: "running", processed_frames: 4, total_frames: 10 });
    workers[0].send(COMPLETED);

    const event = { schema_version: 1, job_id, total_frames: 10, error: null };
    expect(events).toEqual([
      [{ ...event, state: "running", processed_frames: 4 }, null],
      [{ ...event, state: "completed", processed_frames: 10 }, OUTPUT],
    ]);
    expect(workers[0].terminated).toBe(true);
  });

  it("refuses a second conversion and keeps the first one", () => {
    const job_id = renderer.start(INPUT, SETTINGS);
    expect(() => renderer.start(INPUT, SETTINGS)).toThrow(
      expect.objectContaining({ code: "render_busy", details: { job_id } }),
    );
    expect(workers).toHaveLength(1);
    workers[0].send(COMPLETED);
    expect(states()).toEqual([[job_id, "completed"]]);
  });

  it("drops the output of a cancelled conversion and can start again", () => {
    const first = renderer.start(INPUT, SETTINGS);
    renderer.cancel(first);
    expect(workers[0].terminated).toBe(true);
    // 取消と行き違いに届いた message。
    workers[0].send({ state: "running", processed_frames: 9, total_frames: 10 });
    workers[0].send(COMPLETED);
    expect(events).toEqual([[expect.objectContaining({ state: "cancelled", error: null }), null]]);

    const second = renderer.start(INPUT, SETTINGS);
    workers[1].send(COMPLETED);
    expect(states()).toEqual([
      [first, "cancelled"],
      [second, "completed"],
    ]);
  });

  it("only cancels the running conversion", () => {
    const unknown = expect.objectContaining({ code: "unknown_job" });
    expect(() => renderer.cancel(1)).toThrow(unknown);
    const job_id = renderer.start(INPUT, SETTINGS);
    expect(() => renderer.cancel(job_id + 1)).toThrow(unknown);
    expect(workers[0].terminated).toBe(false);
  });

  it.each(["error", "messageerror"])("fails on the worker's %s and can start again", (type) => {
    renderer.start(INPUT, SETTINGS);
    workers[0].dispatchEvent(Object.assign(new Event(type), { message: "読み込めない" }));
    expect(events).toEqual([
      [expect.objectContaining({ state: "failed", error: expect.anything() }), null],
    ]);
    expect(events[0][0].error?.code).toBe("internal");
    expect(workers[0].terminated).toBe(true);
    renderer.start(INPUT, SETTINGS);
    expect(workers).toHaveLength(2);
  });

  it("can start the next conversion from the end event", () => {
    const onEvent = vi.fn(() => {
      if (workers.length === 1) {
        next.start(INPUT, SETTINGS);
      }
    });
    const next = createRenderer({
      moduleUrl: "",
      onEvent,
      createWorker: () => {
        const worker = new FakeWorker();
        workers.push(worker);
        return worker as unknown as Worker;
      },
    });
    next.start(INPUT, SETTINGS);
    workers[0].send(COMPLETED);
    expect(workers).toHaveLength(2);
  });
});
