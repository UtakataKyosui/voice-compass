import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";
import { latestThrottle, PARAMETER_INTERVAL_MS } from "@/ipc/throttle";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("latestThrottle", () => {
  it("最初の値はすぐに送り、間隔の中の値は最新の 1 つにまとめる", () => {
    const sent: number[] = [];
    const throttle = latestThrottle<number>((value) => sent.push(value), PARAMETER_INTERVAL_MS);

    throttle.push(1);
    throttle.push(2);
    throttle.push(3);
    expect(sent).toEqual([1]);
    vi.advanceTimersByTime(34);
    expect(sent).toEqual([1, 3]);
  });

  it("1 秒間に 1ms ごとに変えても 30 回を超えず、最後の値を送る", () => {
    const sent: number[] = [];
    const throttle = latestThrottle<number>((value) => sent.push(value), PARAMETER_INTERVAL_MS);

    for (let ms = 0; ms < 1000; ms += 1) {
      throttle.push(ms);
      vi.advanceTimersByTime(1);
    }
    expect(sent.length).toBeLessThanOrEqual(30);
    vi.advanceTimersByTime(100);
    expect(sent[sent.length - 1]).toBe(999);
  });

  it("取りやめた値は送らない", () => {
    const sent: number[] = [];
    const throttle = latestThrottle<number>((value) => sent.push(value), PARAMETER_INTERVAL_MS);

    throttle.push(1);
    throttle.push(2);
    throttle.cancel();
    vi.advanceTimersByTime(100);
    expect(sent).toEqual([1]);
  });
});
