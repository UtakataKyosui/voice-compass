// license-notices.mjs の検査。実リポジトリの台帳と、一時ディレクトリに作る異常系を使う。
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";
import {
  checkBundle,
  checkDist,
  checkRepository,
  dependencySection,
  javascriptPackages,
  renderNotices,
  rustPackages,
  sha256,
} from "./license-notices.mjs";

const repo = fileURLToPath(new URL("../..", import.meta.url));

let root;

function write(file, content) {
  const full = path.join(root, file);
  mkdirSync(path.dirname(full), { recursive: true });
  writeFileSync(full, content);
  return full;
}

function writeLedger(entry = {}) {
  const icon = write("src-tauri/icons/icon.png", "icon");
  const ledger = {
    schema: 1,
    bundledDevDependencies: [],
    entries: [
      {
        id: "icon",
        name: "アイコン",
        kind: "icon",
        url: "https://example.invalid/icon",
        version: "1",
        license: "MIT",
        licenseTexts: ["license.txt"],
        distributed: true,
        status: "confirmed",
        files: [{ path: "src-tauri/icons/icon.png", sha256: sha256(icon) }],
        ...entry,
      },
    ],
  };
  write("docs/licenses/ledger.json", JSON.stringify(ledger));
  write("license.txt", "license 本文\n");
  write("THIRD_PARTY_NOTICES", renderNotices(root, ledger));
}

beforeEach(() => {
  root = mkdtempSync(path.join(tmpdir(), "license-"));
  write("package.json", JSON.stringify({ dependencies: { react: "1" } }));
  write("LICENSE", "project license\n");
  writeLedger();
});

afterEach(() => {
  rmSync(root, { recursive: true, force: true });
});

describe("リポジトリの台帳", () => {
  it("配布対象の素材と THIRD_PARTY_NOTICES が一致する", () => {
    expect(checkRepository(repo)).toEqual([]);
  });

  it("同梱用に写した SDK の THIRDPARTY.md は、台帳に記録した zip 内のファイルと同じ", () => {
    const ledger = JSON.parse(readFileSync(path.join(repo, "docs/licenses/ledger.json"), "utf8"));
    const sdk = ledger.entries.find((entry) => entry.id === "steam-audio-sdk");
    const recorded = sdk.referenceFiles.find((file) => file.path === "THIRDPARTY.md").sha256;
    expect(sha256(path.join(repo, "docs/licenses/texts/steam-audio-THIRDPARTY.md"))).toBe(recorded);
  });

  it("同梱する libphonon と内蔵 HRTF は配布対象で、未確認のままリリース判定を通さない", () => {
    const errors = checkRepository(repo, { requireConfirmed: true }).join("\n");
    expect(errors).toContain("steam-audio-sdk");
    expect(errors).toContain("steam-audio-default-hrtf");
  });

  it("素材の種類（SDK、内蔵 HRTF、音源、アイコン、フォント）を記録している", () => {
    const ledger = JSON.parse(readFileSync(path.join(repo, "docs/licenses/ledger.json"), "utf8"));
    const kinds = new Set(ledger.entries.map((entry) => entry.kind));
    expect([...kinds].sort()).toEqual(["audio", "font", "hrtf", "icon", "sdk"]);
  });
});

describe("check", () => {
  it("一致していれば成功する", () => {
    expect(checkRepository(root)).toEqual([]);
  });

  it("台帳にない素材を足すと失敗する", () => {
    write("public/new.svg", "<svg/>");
    write("src/assets/voice.wav", "RIFF");
    const errors = checkRepository(root).join("\n");
    expect(errors).toContain("public/new.svg");
    expect(errors).toContain("src/assets/voice.wav");
  });

  it("素材の中身が変わると失敗する", () => {
    write("src-tauri/icons/icon.png", "changed");
    expect(checkRepository(root).join("\n")).toContain("SHA-256 が一致しません");
  });

  it("notice を手で書き換えると失敗する", () => {
    write("THIRD_PARTY_NOTICES", "手書き\n");
    expect(checkRepository(root).join("\n")).toContain("THIRD_PARTY_NOTICES が台帳と一致しません");
  });

  it("CRLF の license 本文から作る notice は LF になる", () => {
    write("license.txt", "1 行目\r\n2 行目\r\n");
    expect(renderNotices(root, JSON.parse(readFileSync(path.join(root, "docs/licenses/ledger.json"), "utf8")))).not.toContain("\r");
  });

  it("未確認の素材は、内容の記録を必須にし、リリース判定では失敗する", () => {
    writeLedger({ status: "unconfirmed" });
    expect(checkRepository(root).join("\n")).toContain("unconfirmed）がありません");
    writeLedger({ status: "unconfirmed", unconfirmed: "条件が未確認" });
    expect(checkRepository(root)).toEqual([]);
    expect(checkRepository(root, { requireConfirmed: true }).join("\n")).toContain("icon");
  });

  it("配布する素材に license 本文がないと失敗する", () => {
    writeLedger({ licenseTexts: [] });
    expect(checkRepository(root).join("\n")).toContain("licenseTexts");
  });

  it("dependencies にない package の import は失敗する", () => {
    write("src/main.ts", 'import React from "react";\nimport x from "@scope/dev/sub";\n');
    write("src/a.css", '@import "other";\n');
    const errors = checkRepository(root).join("\n");
    expect(errors).toContain("@scope/dev は");
    expect(errors).toContain("other は");
    expect(errors).not.toContain("react は");
  });

  it("tauri の設定が台帳にないファイルを配布物に足すと失敗する", () => {
    write(
      "src-tauri/tauri.macos.conf.json",
      JSON.stringify({ bundle: { resources: ["../sdk/libphonon.dylib"] } }),
    );
    expect(checkRepository(root).join("\n")).toContain("sdk/libphonon.dylib");
  });
});

describe("check-dist と check-bundle", () => {
  function bundle() {
    const deps = write("deps.txt", "deps\n");
    write("out/usr/bin/voice-compass", "binary");
    write("out/usr/share/applications/voice-compass.desktop", "[Desktop Entry]");
    write("out/usr/share/icons/hicolor/32x32/apps/voice-compass.png", "icon");
    const lib = "out/usr/lib/voice-compass";
    cpSync(path.join(root, "LICENSE"), path.join(root, lib, "LICENSE"), { recursive: true });
    cpSync(path.join(root, "THIRD_PARTY_NOTICES"), path.join(root, lib, "THIRD_PARTY_NOTICES"));
    cpSync(deps, path.join(root, lib, "THIRD_PARTY_NOTICES_DEPENDENCIES.txt"));
    return { out: path.join(root, "out"), deps };
  }

  it("CLI archive は vc-render と README と 3 つの notice を許し、他のファイルは失敗にする", () => {
    const deps = write("deps.txt", "deps\n");
    write("cli/vc-render", "binary");
    write("cli/README.txt", "readme");
    for (const [name, from] of [
      ["LICENSE", "LICENSE"],
      ["THIRD_PARTY_NOTICES", "THIRD_PARTY_NOTICES"],
      ["THIRD_PARTY_NOTICES_DEPENDENCIES.txt", "deps.txt"],
    ]) {
      cpSync(path.join(root, from), path.join(root, "cli", name));
    }
    expect(checkBundle(root, path.join(root, "cli"), { deps })).toEqual([]);
    write("cli/extra.bin", "x");
    expect(checkBundle(root, path.join(root, "cli"), { deps }).join("\n")).toContain("extra.bin");
  });

  it("素材と notice が揃っていれば成功する", () => {
    const { out, deps } = bundle();
    expect(checkBundle(root, out, { deps })).toEqual([]);
  });

  it("台帳にないライブラリが入ると失敗する", () => {
    const { out, deps } = bundle();
    write("out/usr/lib/voice-compass/libphonon.so", "sdk");
    expect(checkBundle(root, out, { deps }).join("\n")).toContain("libphonon.so");
  });

  it("notice がないか古いと失敗する", () => {
    const { out, deps } = bundle();
    write("out/usr/lib/voice-compass/THIRD_PARTY_NOTICES", "old");
    rmSync(path.join(out, "usr/lib/voice-compass/LICENSE"));
    const errors = checkBundle(root, out, { deps }).join("\n");
    expect(errors).toContain("一致しません");
    expect(errors).toContain("LICENSE がありません");
  });

  it("ビルドの素材は台帳の hash と一致するものだけを許す", () => {
    write("dist/index.html", "<html></html>");
    write("dist/assets/icon.png", "icon");
    expect(checkDist(root, path.join(root, "dist"))).toEqual([]);
    write("dist/assets/font.woff2", "font");
    expect(checkDist(root, path.join(root, "dist")).join("\n")).toContain("font.woff2");
    expect(checkDist(root, path.join(root, "nothing")).join("\n")).toContain("出力がありません");
  });
});

describe("依存の notice", () => {
  it("通常の依存だけをたどる", () => {
    const dep = (pkg, kind) => ({ pkg, dep_kinds: [{ kind }] });
    const metadata = {
      workspace_members: ["app"],
      packages: ["app", "normal", "transitive", "dev", "build"].map((id) => ({ id })),
      resolve: {
        nodes: [
          { id: "app", deps: [dep("normal", null), dep("dev", "dev"), dep("build", "build")] },
          { id: "normal", deps: [dep("transitive", null)] },
          { id: "transitive", deps: [] },
          { id: "dev", deps: [] },
          { id: "build", deps: [] },
        ],
      },
    };
    expect(rustPackages(metadata).map((item) => item.id)).toEqual(["normal", "transitive"]);
  });

  it("pnpm の一覧を版ごとに分ける", () => {
    const licenses = { MIT: [{ name: "a", versions: ["1", "2"], paths: ["/1", "/2"] }] };
    expect(javascriptPackages(licenses)).toEqual([
      { name: "a", version: "1", license: "MIT", dir: "/1" },
      { name: "a", version: "2", license: "MIT", dir: "/2" },
    ]);
  });

  it("license 本文がなければ未確認と書き、license の表示もなければ失敗する", () => {
    const item = { ecosystem: "crate", name: "a", version: "1", url: "u", texts: [] };
    expect(dependencySection({ ...item, license: "MIT" })).toContain("未確認");
    expect(() => dependencySection(item)).toThrow("license が分からない");
    expect(() => dependencySection({ ...item, license: "Unknown" })).toThrow();
  });
});
