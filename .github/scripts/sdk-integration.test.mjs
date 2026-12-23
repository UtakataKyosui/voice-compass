// sdk-integration.sh の検査。偽の SDK と、PATH に置いた cargo と clang の代役を使い、本物の SDK は読み込まない。
// SHA-256 の期待値は run-smoke.sh だけに書くので、照合を通す検査は sha256sum の代役がそこから読んで返す。
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";

const script = fileURLToPath(new URL("./sdk-integration.sh", import.meta.url));
const smoke = readFileSync(
  new URL("../../crates/steam-audio-sys/smoke/run-smoke.sh", import.meta.url),
  "utf8",
);
const expected = (name) => smoke.match(new RegExp(`^${name}=([0-9a-f]{64})$`, "m"))[1];
const libSha = expected(process.platform === "darwin" ? "OSX_LIB_SHA256" : "LINUX_LIB_SHA256");
const zipSha = expected("ZIP_SHA256");

let dir;

function write(file, content, mode) {
  const full = path.join(dir, file);
  mkdirSync(path.dirname(full), { recursive: true });
  writeFileSync(full, content);
  if (mode) {
    chmodSync(full, mode);
  }
  return full;
}

function stub(name, body) {
  write(`bin/${name}`, `#!/usr/bin/env bash\n${body}\n`, 0o755);
}

function stubHashes(lib, zip) {
  stub("sha256sum", `case "$1" in *.zip) echo "${zip}  $1" ;; *) echo "${lib}  $1" ;; esac`);
}

const read = (file) => readFileSync(path.join(dir, file), "utf8");

function run() {
  return spawnSync(
    "bash",
    [script, path.join(dir, "sdk"), path.join(dir, "out"), path.join(dir, "sdk.zip")],
    {
      encoding: "utf8",
      env: {
        ...process.env,
        PATH: `${path.join(dir, "bin")}${path.delimiter}${process.env.PATH}`,
        GITHUB_STEP_SUMMARY: path.join(dir, "step-summary.md"),
      },
    },
  );
}

beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "sdk-integration-"));
  write("sdk/lib/linux-x64/libphonon.so", "不正な library\n");
  write("sdk/lib/osx/libphonon.dylib", "不正な library\n");
  write("sdk.zip", "不正な zip\n");
  stub("cargo", `echo "$*" >>"${path.join(dir, "cargo.log")}"`);
  // smoke のビルドは失敗させ、後の step が続くことを見る。
  stub("clang", "exit 1");
});

afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

const supported =
  (process.platform === "linux" && process.arch === "x64") ||
  (process.platform === "darwin" && process.arch === "arm64");

describe.skipIf(!supported)("sdk-integration.sh", () => {
  it.each([
    ["library", () => {}, "ライブラリの SHA-256 が一致しません"],
    ["zip", () => stubHashes(libSha, "0".repeat(64)), "zip の SHA-256 が一致しません"],
  ])("%s の hash が違うと、SDK を読み込む step を実行せずに失敗する", (_, arrange, reason) => {
    arrange();
    const result = run();
    expect(result.status).toBe(1);
    expect(existsSync(path.join(dir, "cargo.log"))).toBe(false);
    expect(existsSync(path.join(dir, "out/smoke"))).toBe(false);
    for (const summary of [read("out/summary.md"), read("step-summary.md")]) {
      expect(summary).toContain("| integrity | FAIL | 1 |");
      expect(summary).toContain("SDK の照合に失敗したので、smoke、テスト、ベンチは実行していない");
      expect(summary).toContain(reason);
    }
  });

  it("照合が通れば、途中の step が失敗しても残りを実行する", () => {
    stubHashes(libSha, zipSha);
    const result = run();
    expect(result.status).toBe(1);
    const calls = read("cargo.log").trim().split("\n");
    expect(calls).toHaveLength(6);
    expect(calls.at(-1)).toContain(`--sdk-zip-sha256 ${zipSha}`);
    const summary = read("out/summary.md");
    expect(summary).toContain("| integrity | PASS | 0 |");
    expect(summary).toContain("| smoke | FAIL | 1 |");
    expect(summary).toContain("| bench | PASS | 0 |");
    expect(summary).not.toContain("実行していない");
  });
});
