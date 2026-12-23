// fetch-sdk-asset.sh の検査（固定 hash と arch の不一致で失敗すること）。file:// を使い、ネットワークに出ない。
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";

const script = fileURLToPath(new URL("./fetch-sdk-asset.sh", import.meta.url));
const content = "dummy sdk asset\n";
const sha256 = createHash("sha256").update(content).digest("hex");

let dir;
let url;

beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "fetch-sdk-"));
  const source = path.join(dir, "asset.zip");
  writeFileSync(source, content);
  url = pathToFileURL(source).href;
});

afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

describe.skipIf(process.platform === "win32")("fetch-sdk-asset.sh", () => {
  it("一致する hash なら保存する（大文字の指定も受け付ける）", () => {
    const dest = path.join(dir, "out.zip");
    execFileSync("bash", [script, url, sha256.toUpperCase(), dest]);
    expect(existsSync(dest)).toBe(true);
  });

  it("不一致の hash では失敗し、保存先を作らない", () => {
    const dest = path.join(dir, "out.zip");
    const result = spawnSync("bash", [script, url, "0".repeat(64), dest], { encoding: "utf8" });
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("SHA-256 が一致しません");
    expect(existsSync(dest)).toBe(false);
  });

  it("arch が違う場合は取得前に失敗する", () => {
    const dest = path.join(dir, "out.zip");
    const result = spawnSync("bash", [script, url, sha256, dest], {
      encoding: "utf8",
      env: { ...process.env, EXPECTED_ARCH: "no-such-arch" },
    });
    expect(result.status).toBe(1);
    expect(existsSync(dest)).toBe(false);
  });
});
