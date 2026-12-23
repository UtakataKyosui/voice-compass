// package.yml が固定する SDK の版と hash が、ci.yml の検査する値と同じかを照合する。
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vite-plus/test";

function pinned(workflow) {
  const text = readFileSync(new URL(`../workflows/${workflow}`, import.meta.url), "utf8");
  return ["NATIVE_SDK_VERSION", "NATIVE_SDK_SHA256"].map(
    (name) => new RegExp(`^  ${name}: "?([^"\\n]+)"?$`, "m").exec(text)?.[1],
  );
}

describe("package.yml の SDK", () => {
  it("ci.yml と同じ版と hash を使う", () => {
    const expected = pinned("ci.yml");
    expect(expected.every(Boolean)).toBe(true);
    expect(pinned("package.yml")).toEqual(expected);
  });
});
