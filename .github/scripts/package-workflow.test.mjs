// package.yml の約束を照合する。SDK の版と hash が ci.yml と同じことと、署名の secret を
// 手動実行の packaging の step にだけ渡すこと。macOS のアプリを HRTF 有効で作ること。
import { existsSync, readFileSync } from "node:fs";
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

describe("package.yml の HRTF", () => {
  const text = readFileSync(new URL("../workflows/package.yml", import.meta.url), "utf8");
  const steps = text.split(/^ {6}- /m);
  const index = (name) => steps.findIndex((step) => step.startsWith(`name: ${name}\n`));

  it("SDK を 1 回だけ取得して展開し、アプリのビルドより前に置く", () => {
    expect(text.match(/fetch-sdk-asset\.sh/g)).toHaveLength(1);
    expect(text.match(/unzip /g)).toHaveLength(1);
    const fetch = index("Fetch Steam Audio SDK");
    expect(fetch).toBeGreaterThan(-1);
    expect(index("Build the app bundle")).toBeGreaterThan(fetch);
    expect(index("Build the CLI")).toBeGreaterThan(fetch);
  });

  it("macOS のアプリは SDK を指して feature steam-audio で作る", () => {
    const app = steps[index("Build the app bundle")];
    expect(app).toContain("if: runner.os == 'macOS'");
    expect(app).toContain("STEAM_AUDIO_SDK_DIR: ${{ runner.temp }}/sdk/steamaudio");
    expect(app).toMatch(/tauri build --features steam-audio /);
  });

  it("Linux と Windows の experimental は HRTF なしで作る", () => {
    const build = steps[index("Build (experimental)")];
    expect(build).toContain("if: runner.os != 'macOS'");
    expect(build.split("run: ")[1]).not.toContain("steam-audio");
  });
});

describe("package.yml の Live とマイクの権限", () => {
  const text = readFileSync(new URL("../workflows/package.yml", import.meta.url), "utf8");
  const config = JSON.parse(
    readFileSync(new URL("../../src-tauri/tauri.live.conf.json", import.meta.url), "utf8"),
  );
  const withLive = /tauri build[^\n]*--features [^ \n]*\blive\b/.test(text);

  it("v1.0 の配布物は Live を入れない（Issue #114）", () => {
    expect(withLive).toBe(false);
  });

  it("Live の feature、用途の説明を足す設定、entitlement の署名は、揃えて指定する", () => {
    expect(text.includes("--config src-tauri/tauri.live.conf.json")).toBe(withLive);
    expect(text.includes(`APP_ENTITLEMENTS: src-tauri/${config.bundle.macOS.entitlements}\n`)).toBe(
      withLive,
    );
  });

  it("共通の設定にはマイクの権限を書かない", () => {
    const base = readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url), "utf8");
    expect(base).not.toMatch(/infoPlist|entitlements/);
    // 同じディレクトリの Info.plist は、設定に書かなくてもすべてのビルドに入る。
    expect(existsSync(new URL("../../src-tauri/Info.plist", import.meta.url))).toBe(false);
  });
});
