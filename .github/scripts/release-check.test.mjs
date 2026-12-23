// release-check.mjs の検査。実リポジトリと、一時ディレクトリに作る異常系を使う。
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";
import { renderNotices } from "./license-notices.mjs";
import {
  check,
  CHECKLIST_PATH,
  gate,
  main,
  REQUIRED_ITEMS,
  STATUSES,
  VERSION_FILES,
  versionErrors,
} from "./release-check.mjs";

const repo = fileURLToPath(new URL("../..", import.meta.url));

let root;

function write(file, content) {
  const full = path.join(root, file);
  mkdirSync(path.dirname(full), { recursive: true });
  writeFileSync(full, content);
}

function writeLedger(entries) {
  write("docs/licenses/ledger.json", JSON.stringify({ entries }));
  write("THIRD_PARTY_NOTICES", renderNotices(root, { entries }));
}

function writeVersions(overrides = {}) {
  for (const file of VERSION_FILES) {
    const version = overrides[file] ?? "1.0.0";
    write(
      file,
      file.endsWith(".json")
        ? JSON.stringify({ version })
        : `[package]\nname = "x"\nversion = "${version}"\n\n[dependencies.y]\nversion = "9.9.9"\n`,
    );
  }
}

/** 全項目が合格の checklist。`rows` は id ごとの [状態, 証拠] で置き換える。 */
function writeChecklist(rows = {}) {
  const lines = REQUIRED_ITEMS.map((id) => {
    const [status, evidence] = rows[id] ?? ["合格", "[記録](record.md#結果)"];
    return `| \`${id}\` | ${id} の項目 | ${status} | ${evidence} |`;
  });
  write(
    CHECKLIST_PATH,
    ["| id | 項目 | 状態 | 証拠 |", "| --- | --- | --- | --- |", ...lines].join("\n"),
  );
}

beforeEach(() => {
  root = mkdtempSync(path.join(tmpdir(), "release-check-"));
  writeVersions();
  writeChecklist();
  write("docs/release/record.md", "# 記録\n\n## 結果\n\n通った。\n\n## ほかの節\n\n未実測\n");
  writeLedger([]);
});

afterEach(() => {
  rmSync(root, { recursive: true, force: true });
});

describe("実リポジトリ", () => {
  it("version と checklist が規則に合う", () => {
    expect(check(repo)).toEqual([]);
  });
});

describe("version", () => {
  it("4 つのファイルが揃っていれば通る。依存の version は読まない", () => {
    expect(versionErrors(root)).toEqual([]);
  });

  it.each(VERSION_FILES)("%s だけが違うと失敗する", (file) => {
    writeVersions({ [file]: "1.0.1" });
    expect(versionErrors(root)[0]).toContain("揃っていません");
    expect(gate(root).join("\n")).toContain(`${file}: 1.0.1`);
  });

  it("X.Y.Z でない version は失敗する", () => {
    writeVersions(Object.fromEntries(VERSION_FILES.map((file) => [file, "1.0"])));
    expect(versionErrors(root)[0]).toContain("X.Y.Z");
  });
});

describe("checklist の「合格」", () => {
  it("証拠の節に済んでいない語がなければ合格にできる。ほかの節は見ない", () => {
    expect(check(root)).toEqual([]);
  });

  it.each(["未実測", "未署名", "未確認", "未取得", "未実施"])(
    "証拠の節に「%s」があると合格にできない",
    (word) => {
      write("docs/release/record.md", `## 結果\n\n| 値 | ${word} |\n`);
      expect(check(root).join("\n")).toContain("未実測などが残っています");
    },
  );

  it("証拠の下の階層の節も調べる", () => {
    write("docs/release/record.md", "## 結果\n\n### 内訳\n\n未実測\n");
    expect(check(root)).not.toEqual([]);
  });

  it("anchor のないリンクは、ファイル全体を調べる", () => {
    writeChecklist({ soak: ["合格", "[記録](record.md)"] });
    expect(check(root).join("\n")).toContain("soak: 合格の証拠に、未実測などが残っています");
  });

  it.each([
    ["リンクがない", "確かめた", "証拠のリンクが要ります"],
    ["欄に未実測がある", "[記録](record.md#結果) 一部は未実測", "済んでいないことを示す語"],
    ["ファイルがない", "[記録](none.md)", "証拠のファイルがありません"],
    ["見出しがない", "[記録](record.md#ない)", "証拠の見出しがありません"],
  ])("%s と失敗する", (_, evidence, message) => {
    writeChecklist({ e2e: ["合格", evidence] });
    expect(check(root).join("\n")).toContain(message);
  });

  it("合格でない行は、未実測の節を指してよいが、リンク切れは失敗する", () => {
    writeChecklist({ soak: ["未実測", "[記録](record.md#ほかの節)、#104"] });
    expect(check(root)).toEqual([]);
    writeChecklist({ soak: ["未実測", "[記録](none.md)"] });
    expect(check(root)).not.toEqual([]);
  });

  it("知らない状態、行の欠け、重複、知らない id は失敗する", () => {
    writeChecklist({ ci: ["合格（予定）", "[記録](record.md#結果)"] });
    expect(check(root).join("\n")).toContain("状態は");
    write(
      CHECKLIST_PATH,
      "| `ci` | a | 未実測 | |\n| `ci` | a | 未実測 | |\n| `other` | a | 未実測 | |\n",
    );
    const errors = check(root).join("\n");
    expect(errors).toContain("ci: checklist の行が 2 件です");
    expect(errors).toContain("soak: checklist の行が 0 件です");
    expect(errors).toContain("other: 知らない項目です");
  });
});

describe("リリース判定", () => {
  it("全項目が合格で、素材に未確認がなければ通る", () => {
    expect(gate(root)).toEqual([]);
  });

  it.each(STATUSES.filter((status) => status !== "合格"))(
    "「%s」が 1 件でもあると通らない",
    (status) => {
      writeChecklist({ signing: [status, ""] });
      expect(check(root)).toEqual([]);
      expect(gate(root)).toEqual([`signing: ${status}（signing の項目）`]);
    },
  );

  it("配布する素材に未確認があると通らない", () => {
    write("license.txt", "license\n");
    writeLedger([
      {
        id: "sdk",
        name: "SDK",
        kind: "sdk",
        url: "https://example.invalid/sdk",
        version: "1",
        license: "MIT",
        licenseTexts: ["license.txt"],
        distributed: true,
        status: "unconfirmed",
        unconfirmed: "利用条件",
        files: [],
      },
    ]);
    expect(check(root)).toEqual([]);
    expect(gate(root)).toEqual(["条件が未確認の素材を配布しようとしています: sdk"]);
  });

  it("command の終了コード", () => {
    const log = vi.spyOn(console, "log").mockImplementation(() => {});
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(main(["check"], root)).toBe(0);
    writeChecklist({ soak: ["未実測", ""] });
    expect(main(["gate"], root)).toBe(1);
    expect(main(["toString"], root)).toBe(2);
    log.mockRestore();
    error.mockRestore();
  });
});
