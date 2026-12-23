// package.yml の約束を照合する。SDK の版と hash が ci.yml と同じことと、署名の secret を
// 手動実行の packaging の step にだけ渡すこと。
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

describe("package.yml の署名の secret", () => {
  const text = readFileSync(new URL("../workflows/package.yml", import.meta.url), "utf8");

  it("fork の PR で動かないように、手動実行だけを trigger にする", () => {
    const triggers = /^on:\n((?: {2}.*\n)+)/m.exec(text)?.[1];
    expect(triggers).toBe("  workflow_dispatch:\n");
  });

  it("secrets は packaging の 1 step の env でだけ参照する", () => {
    const steps = text.split(/^ {6}- /m).filter((step) => step.includes("secrets."));
    expect(steps).toHaveLength(1);
    expect(steps[0]).toContain(".github/scripts/package-macos.sh");
    // run の行に展開すると、値が引数や log に出うる。
    expect(steps[0].split("run: >-")[1]).not.toContain("secrets.");
  });
});
