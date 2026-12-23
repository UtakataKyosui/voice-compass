// package-macos.sh の検査。macOS の lipo、otool、codesign、ditto、hdiutil は代役を PATH に置き、
// 引数の検査、未署名の名前、otool の出力の解釈、署名の順、archive の中身を Linux でも確かめる。
// 実際の .app と .dmg は作らない。notice の検査は実物の license-notices.mjs を使うので、
// libphonon の代役は台帳の hash に合わない。hash の照合を通す検査は node の代役で切り替える。
import { Buffer } from "node:buffer";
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

const SECRETS = [
  "MACOS_CERTIFICATE_P12_BASE64",
  "MACOS_CERTIFICATE_PASSWORD",
  "APPLE_API_KEY_P8_BASE64",
  "APPLE_API_KEY_ID",
  "APPLE_API_ISSUER_ID",
];
// 手元や CI の環境の値で、テストの結果を変えない。
const ISOLATED = [...SECRETS, "APP_ENTITLEMENTS"];
const base64 = (text) => Buffer.from(text).toString("base64");
const entitlements = fileURLToPath(
  new URL("../../src-tauri/Entitlements.live.plist", import.meta.url),
);
const microphone = readFileSync(
  new URL("../../src-tauri/Info.live.plist", import.meta.url),
  "utf8",
);
const credentials = {
  MACOS_CERTIFICATE_P12_BASE64: base64("CERTIFICATE-BYTES"),
  MACOS_CERTIFICATE_PASSWORD: 'p@ss "word"\\',
  APPLE_API_KEY_P8_BASE64: base64("PRIVATE-KEY-BYTES"),
  APPLE_API_KEY_ID: "KEYID12345",
  APPLE_API_ISSUER_ID: "issuer-uuid",
};
const IDENTITY = "A".repeat(40);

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

function run({ app, cli, phonon, deps, out, env } = {}) {
  return spawnSync(
    "bash",
    [
      script,
      app ?? path.join(dir, "voice-compass.app"),
      cli ?? path.join(dir, "vc-render"),
      phonon ?? path.join(dir, "libphonon.dylib"),
      deps ?? path.join(dir, "deps.txt"),
      out ?? path.join(dir, "out"),
    ],
    {
      encoding: "utf8",
      env: {
        // 手元や CI の環境に資格情報があっても、テストの結果を変えない。
        ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !ISOLATED.includes(key))),
        ...env,
        PATH: `${path.join(dir, "bin")}:${process.env.PATH}`,
        SIGN_LOG: path.join(dir, "sign.log"),
        NOTICE_LOG: path.join(dir, "notice.log"),
      },
    },
  );
}

beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "package-macos-"));
  write("voice-compass.app/Contents/MacOS/voice-compass", "app binary", 0o755);
  write("vc-render", "cli binary", 0o755);
  write("deps.txt", "deps\n");
  write("libphonon.dylib", "phonon");
  stub("lipo", 'if [[ $2 == *.dylib ]]; then echo "x86_64 arm64"; else echo "${FAKE_ARCHS:-arm64}"; fi');
  // otool -L と otool -l の出力の形を真似る。参照と rpath は環境変数で変える。
  stub(
    "otool",
    `if [[ $1 == -L ]]; then
  echo "$2:"
  if [[ $2 == *vc-render ]]; then
    ref=\${CLI_REF-@rpath/libphonon.dylib}
  else
    ref=\${APP_REF-@rpath/libphonon.dylib}
  fi
  [[ -z $ref ]] || echo "\t$ref (compatibility version 0.0.0, current version 0.0.0)"
  echo "\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1.0.0)"
else
  echo "Load command 14"
  echo "          cmd LC_RPATH"
  echo "      cmdsize 32"
  if [[ $2 == *vc-render ]]; then
    echo "         path \${CLI_RPATH-@executable_path} (offset 12)"
  else
    echo "         path \${APP_RPATH-@executable_path/../Frameworks} (offset 12)"
  fi
fi`,
  );
  stub("codesign", 'echo "$*" >>"$SIGN_LOG"');
  // 署名の代役。呼び出しと、受け取った環境変数を記録する。security -i の標準入力は別に残す。
  stub(
    "security",
    `echo "security $*" >>"$SIGN_LOG"
env >>"$SIGN_LOG.env"
case $1 in
  -i) cat >"$SIGN_LOG.stdin" ;;
  list-keychains) echo '    "/Users/runner/Library/Keychains/login.keychain-db"' ;;
  find-identity)
    [[ -n \${NO_IDENTITY-} ]] || echo '  1) ${IDENTITY} "Developer ID Application: Test (TEAM)"'
    echo "     valid identities found" ;;
esac`,
  );
  stub(
    "xcrun",
    `echo "xcrun $*" >>"$SIGN_LOG"
env >>"$SIGN_LOG.env"
if [[ $2 == submit ]]; then
  echo "{\\"id\\":\\"sub-1\\",\\"status\\":\\"\${NOTARY_STATUS:-Accepted}\\"}"
fi`,
  );
  stub("spctl", 'echo "spctl $*" >>"$SIGN_LOG"; exit "${SPCTL_STATUS:-0}"');
  // license-notices.mjs check-bundle は呼び出しだけを記録する。中身の検査は license-notices.test.mjs。
  stub("node", `if [[ $1 == -p ]]; then exec ${process.execPath} "$@"; fi
echo "$*" >>"$NOTICE_LOG"; exit "\${NOTICE_STATUS:-0}"`);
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
    for (const name of ["vc-render", "libphonon.dylib", "LICENSE", "THIRD_PARTY_NOTICES", "README.txt"]) {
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
    for (const input of ["app", "cli", "phonon", "deps"]) {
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

  it("dylib を先に、次にそれを使う binary を署名し、.app の deep 検証をする", () => {
    expect(run().status).toBe(0);
    const log = readFileSync(path.join(dir, "sign.log"), "utf8").trim().split("\n");
    const signed = log.filter((line) => line.startsWith("--force --sign - "));
    expect(signed.map((line) => path.basename(line))).toEqual([
      "libphonon.dylib",
      "vc-render",
      "libphonon.dylib",
      "voice-compass.app",
    ]);
    expect(signed[2]).toContain("voice-compass.app/Contents/Frameworks/libphonon.dylib");
    expect(log.some((line) => line.startsWith("--verify --deep --strict "))).toBe(true);
  });

  it("マイクを使うアプリは、entitlement を付けて署名する", () => {
    write("voice-compass.app/Contents/Info.plist", microphone);
    const result = run({ env: { APP_ENTITLEMENTS: entitlements } });
    expect(result.stderr).toBe("");
    expect(result.status).toBe(0);
    const signed = readFileSync(path.join(dir, "sign.log"), "utf8")
      .split("\n")
      .filter((line) => line.includes("--entitlements"));
    expect(signed).toHaveLength(1);
    expect(signed[0]).toContain(`--entitlements ${entitlements} `);
    expect(signed[0].endsWith("voice-compass.app")).toBe(true);
  });

  it("マイクの用途の説明と entitlement が片方だけなら、配布物を作らない", () => {
    const missing = run({ env: { APP_ENTITLEMENTS: entitlements } });
    expect(missing.status).toBe(1);
    expect(missing.stderr).toContain("NSMicrophoneUsageDescription");
    write("voice-compass.app/Contents/Info.plist", microphone);
    const unsigned = run();
    expect(unsigned.status).toBe(1);
    expect(unsigned.stderr).toContain("APP_ENTITLEMENTS");
    expect(() => readdirSync(path.join(dir, "out"))).toThrow();
  });

  it("notice の検査に失敗すると、署名の前に止まる", () => {
    const result = run({ env: { NOTICE_STATUS: "1" } });
    expect(result.status).not.toBe(0);
    expect(() => readFileSync(path.join(dir, "sign.log"))).toThrow();
  });

  it("vc-render が libphonon に link していないと失敗する", () => {
    const result = run({ env: { CLI_REF: "" } });
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("link していません");
  });

  it("libphonon の参照が @rpath でないか、rpath がないと失敗する", () => {
    const absolute = run({ env: { CLI_REF: "/tmp/sdk/lib/osx/libphonon.dylib" } });
    expect(absolute.status).toBe(1);
    expect(absolute.stderr).toContain("@rpath ではありません");
    const noRpath = run({ env: { CLI_RPATH: "/tmp/sdk/lib/osx" } });
    expect(noRpath.status).toBe(1);
    expect(noRpath.stderr).toContain("rpath @executable_path がありません");
  });

  it("アプリが libphonon に link していないと失敗し、配布物を作らない", () => {
    const result = run({ env: { APP_REF: "" } });
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("link していません");
    expect(result.stderr).toContain("voice-compass.app/Contents/MacOS/voice-compass");
    expect(() => readdirSync(path.join(dir, "out"))).toThrow();
  });

  it("アプリの参照が @rpath でないか、Frameworks を指す rpath がないと失敗する", () => {
    const absolute = run({ env: { APP_REF: "/tmp/sdk/lib/osx/libphonon.dylib" } });
    expect(absolute.status).toBe(1);
    expect(absolute.stderr).toContain("@rpath ではありません");
    const noRpath = run({ env: { APP_RPATH: "@executable_path" } });
    expect(noRpath.status).toBe(1);
    expect(noRpath.stderr).toContain("rpath @executable_path/../Frameworks がありません");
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

describe.skipIf(process.platform === "win32")("package-macos.sh の署名と notarization", () => {
  const log = () => readFileSync(path.join(dir, "sign.log"), "utf8").trim().split("\n");

  it("資格情報がなければ、keychain と Apple のコマンドを呼ばずに unsigned にする", () => {
    const output = path.join(dir, "github-output");
    const result = run({ env: { GITHUB_OUTPUT: output } });
    expect(result.status).toBe(0);
    expect(result.stdout).toContain("（unsigned）");
    expect(readFileSync(output, "utf8")).toBe("state=unsigned\n");
    expect(log().filter((line) => /^(security|xcrun|spctl) /.test(line))).toEqual([]);
  });

  it("資格情報があれば署名、notarization、staple、検証をして、unsigned を付けない", () => {
    const output = path.join(dir, "github-output");
    const result = run({ env: { ...credentials, GITHUB_OUTPUT: output } });
    expect(result.stderr).toBe("");
    expect(result.status).toBe(0);
    expect(readFileSync(output, "utf8")).toBe("state=signed\n");
    const files = readdirSync(path.join(dir, "out"));
    expect(files.filter((name) => /unsigned/i.test(name))).toEqual([]);
    expect(files).toContain(`voice-compass-${version}-macos-arm64.dmg`);

    const lines = log();
    const signed = lines.filter((line) => line.startsWith("--force "));
    expect(signed).toHaveLength(5);
    for (const line of signed) {
      expect(line).toContain(`--options runtime --timestamp --keychain`);
      expect(line).toContain(`--sign ${IDENTITY}`);
    }
    expect(lines.filter((line) => line.startsWith("xcrun notarytool submit"))).toHaveLength(3);
    // CLI の単体の binary には staple できないので、.app と .dmg だけ。
    expect(lines.filter((line) => line.startsWith("xcrun stapler staple"))).toHaveLength(2);
    expect(lines.filter((line) => line.startsWith("spctl --assess"))).toHaveLength(2);
    expect(lines.some((line) => line.includes("--check-notarization"))).toBe(true);
    expect(lines.at(-1)).toContain("security delete-keychain");
  });

  it("秘密を出力、コマンドライン、子 process の環境、配布物に出さない", () => {
    const result = run({ env: credentials });
    expect(result.status).toBe(0);
    const visible = [
      result.stdout,
      result.stderr,
      log().join("\n"),
      readFileSync(path.join(dir, "sign.log.env"), "utf8"),
      ...readdirSync(path.join(dir, "out")).map((name) =>
        readFileSync(path.join(dir, "out", name), "latin1"),
      ),
    ].join("\n");
    for (const secret of [
      credentials.MACOS_CERTIFICATE_P12_BASE64,
      credentials.MACOS_CERTIFICATE_PASSWORD,
      credentials.APPLE_API_KEY_P8_BASE64,
      "CERTIFICATE-BYTES",
      "PRIVATE-KEY-BYTES",
    ]) {
      expect(visible).not.toContain(secret);
    }
    // password は security -i の標準入力にだけ、quote と escape をして渡る。
    expect(readFileSync(path.join(dir, "sign.log.stdin"), "utf8")).toContain(
      '-P "p@ss \\"word\\"\\\\"',
    );
  });

  it("一時 keychain を、今の検索リストを残したまま先頭に足す", () => {
    expect(run({ env: credentials }).status).toBe(0);
    expect(readFileSync(path.join(dir, "sign.log.stdin"), "utf8")).toMatch(
      /^list-keychains -d user -s "[^"]+signing\.keychain-db" "\/Users\/runner\/Library\/Keychains\/login\.keychain-db"$/m,
    );
  });

  it("一部の secret だけなら、未署名に落とさず失敗し、ない名前を示す", () => {
    const result = run({ env: { APPLE_API_KEY_ID: "KEYID12345" } });
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("MACOS_CERTIFICATE_P12_BASE64");
    expect(result.stderr).not.toContain("KEYID12345");
    expect(() => readdirSync(path.join(dir, "out"))).toThrow();
  });

  it("identity が取れなければ失敗し、keychain を消す", () => {
    const result = run({ env: { ...credentials, NO_IDENTITY: "1" } });
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("identity が 1 つではありません");
    expect(log().at(-1)).toContain("security delete-keychain");
  });

  it("notarization が Accepted でなければ失敗し、log を取る", () => {
    const result = run({ env: { ...credentials, NOTARY_STATUS: "Invalid" } });
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("notarization が通りませんでした");
    expect(log().some((line) => line.startsWith("xcrun notarytool log sub-1"))).toBe(true);
    expect(readdirSync(path.join(dir, "out"))).not.toContain("SHA256SUMS");
  });

  it("spctl の評価に失敗すると全体が失敗する", () => {
    const result = run({ env: { ...credentials, SPCTL_STATUS: "3" } });
    expect(result.status).not.toBe(0);
    expect(readdirSync(path.join(dir, "out"))).not.toContain("SHA256SUMS");
  });
});
