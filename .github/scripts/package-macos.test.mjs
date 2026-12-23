// package-macos.sh の検査。macOS の lipo、ditto、hdiutil は代役を PATH に置き、引数の検査、
// 未署名の名前、失敗の扱い、archive の中身を Linux でも確かめる。実際の .app と .dmg は作らない。
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";

const script = fileURLToPath(new URL("./package-macos.sh", import.meta.url));
const version = JSON.parse(
  readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url), "utf8"),
).version;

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

function run({ app, cli, deps, out } = {}) {
  return spawnSync(
    "bash",
    [
      script,
      app ?? path.join(dir, "voice-compass.app"),
      cli ?? path.join(dir, "vc-render"),
      deps ?? path.join(dir, "deps.txt"),
      out ?? path.join(dir, "out"),
    ],
    {
      encoding: "utf8",
      env: { ...process.env, PATH: `${path.join(dir, "bin")}:${process.env.PATH}` },
    },
  );
}

beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "package-macos-"));
  write("voice-compass.app/Contents/MacOS/voice-compass", "app binary", 0o755);
  write("vc-render", "cli binary", 0o755);
  write("deps.txt", "deps\n");
  stub("lipo", 'echo "${FAKE_ARCHS:-arm64}"');
  // ditto -c -k --keepParent <src> <dest> と ditto <src> <dest> の 2 通りだけを真似る。
  stub("ditto", 'if [[ $1 == -c ]]; then echo zip >"${!#}"; else cp -R "$1" "$2"; fi');
  stub("hdiutil", 'echo dmg >"${!#}"');
});

afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

describe.skipIf(process.platform === "win32")("package-macos.sh", () => {
  it("未署名と分かる名前の dmg、.app の zip、CLI archive と SHA256SUMS を作る", () => {
    const result = run();
    expect(result.stderr).toBe("");
    expect(result.status).toBe(0);
    const out = path.join(dir, "out");
    const app = `voice-compass-${version}-macos-arm64-unsigned`;
    const cli = `vc-render-${version}-macos-arm64-unsigned.tar.gz`;
    expect(readdirSync(out).sort()).toEqual(
      ["SHA256SUMS", "UNSIGNED.txt", `${app}.app.zip`, `${app}.dmg`, cli].sort(),
    );
    const hash = createHash("sha256")
      .update(readFileSync(path.join(out, `${app}.dmg`)))
      .digest("hex");
    expect(readFileSync(path.join(out, "SHA256SUMS"), "utf8")).toContain(`${hash}  ${app}.dmg`);
    const listed = spawnSync("tar", ["-tzf", path.join(out, cli)], { encoding: "utf8" }).stdout;
    for (const name of ["vc-render", "LICENSE", "THIRD_PARTY_NOTICES", "README.txt"]) {
      expect(listed).toContain(`vc-render-${version}-macos-arm64/${name}`);
    }
    expect(listed).toContain("THIRD_PARTY_NOTICES_DEPENDENCIES.txt");
  });

  it("引数が足りなければ使い方を出して失敗する", () => {
    const result = spawnSync("bash", [script, "only-one"], { encoding: "utf8" });
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("usage:");
  });

  it("入力がないと失敗する", () => {
    for (const input of ["app", "cli", "deps"]) {
      const result = run({ [input]: path.join(dir, "missing.app") });
      expect(result.status).toBe(1);
    }
  });

  it("arm64 でない binary は失敗し、配布物を作らない", () => {
    stub("lipo", 'echo "x86_64 arm64"');
    const result = run();
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("arm64 だけの binary ではありません");
    expect(() => readdirSync(path.join(dir, "out"))).toThrow();
  });

  it("出力ディレクトリが空でなければ、何も変えずに失敗する", () => {
    write("out/existing", "keep");
    const result = run();
    expect(result.status).toBe(1);
    expect(readdirSync(path.join(dir, "out"))).toEqual(["existing"]);
  });

  it("dmg の作成に失敗すると全体が失敗し、SHA256SUMS を作らない", () => {
    stub("hdiutil", "exit 1");
    const result = run();
    expect(result.status).not.toBe(0);
    expect(readdirSync(path.join(dir, "out"))).not.toContain("SHA256SUMS");
  });
});
