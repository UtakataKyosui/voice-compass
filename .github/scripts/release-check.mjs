// version の一致と release checklist（docs/release/CHECKLIST.md）の検査（Issue #108）。
//
// 使い方（リポジトリのルートで実行する）:
//   node .github/scripts/release-check.mjs check
//       アプリと CLI の version が揃い、checklist の項目、状態、証拠のリンクが規則に合うかを検査する。
//       CI が毎回実行する。項目が未実測でも失敗しない。
//   node .github/scripts/release-check.mjs gate
//       リリース判定。check に加えて、全項目が「合格」で、配布する素材に未確認がないことを求める。
//
// 証拠の内容が正しいかは判定しない。「合格」の行に証拠のリンクがあり、リンク先の節に未実測などの
// 語が残っていないことだけを確かめる。https のリンク先は読まない。
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { checkRepository } from "./license-notices.mjs";

export const CHECKLIST_PATH = "docs/release/CHECKLIST.md";
export const VERSION_FILES = [
  "src-tauri/tauri.conf.json",
  "src-tauri/Cargo.toml",
  "crates/voice-compass-cli/Cargo.toml",
  "package.json",
];
// 行を消して判定を通せないように、項目の id をここに固定する。
export const REQUIRED_ITEMS = [
  "version",
  "ci",
  "security",
  "license",
  "package",
  "signing",
  "install-macos14",
  "install-current",
  "first-run",
  "soak",
  "e2e",
  "listening",
  "known-issues",
  "approval",
];
export const PASS = "合格";
export const STATUSES = [PASS, "不合格", "保留", "未実測", "未署名", "未確認"];

const UNFINISHED = /未実測|未署名|未確認|未取得|未実施/;
const SEMVER = /^\d+\.\d+\.\d+$/;
const LINK = /\]\(([^)\s]+)\)/g;

function read(root, file) {
  return readFileSync(path.join(root, file), "utf8");
}

function manifestVersion(root, file) {
  if (file.endsWith(".json")) {
    return JSON.parse(read(root, file)).version;
  }
  // [package] の節だけを読む。依存の version を拾わない。
  const section = read(root, file)
    .split(/^(?=\[)/m)
    .find((part) => part.startsWith("[package]"));
  return /^version\s*=\s*"([^"]*)"/m.exec(section ?? "")?.[1];
}

export function versionErrors(root) {
  const versions = VERSION_FILES.map((file) => [file, manifestVersion(root, file)]);
  const list = versions.map(([file, version]) => `  ${file}: ${version ?? "なし"}`).join("\n");
  if (versions.some(([, version]) => !SEMVER.test(version ?? ""))) {
    return [`version が X.Y.Z の形ではありません:\n${list}`];
  }
  if (new Set(versions.map(([, version]) => version)).size > 1) {
    return [`アプリと CLI の version が揃っていません:\n${list}`];
  }
  return [];
}

/** 見出しから anchor を作る（GitHub の規則のうち、この repo の見出しに要る分）。 */
function slug(heading) {
  return heading
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\p{M} _-]/gu, "")
    .replaceAll(" ", "-");
}

/** `anchor` の見出しから、同じか上の階層の次の見出しまで。なければ `undefined`。 */
export function section(markdown, anchor) {
  let fenced = false;
  let level = 0;
  const found = [];
  for (const line of markdown.split("\n")) {
    if (line.startsWith("```")) {
      fenced = !fenced;
    }
    const heading = fenced ? null : /^(#+)\s+(.*)$/.exec(line);
    if (heading && level > 0 && heading[1].length <= level) {
      break;
    }
    if (heading && level === 0 && slug(heading[2]) === anchor) {
      level = heading[1].length;
    }
    if (level > 0) {
      found.push(line);
    }
  }
  return level > 0 ? found.join("\n") : undefined;
}

/** `| `id` | 項目 | 状態 | 証拠 |` の行。 */
export function parseItems(markdown) {
  return markdown
    .split("\n")
    .filter((line) => /^\|\s*`[a-z0-9-]+`\s*\|/.test(line))
    .map((line) => {
      const [id, title, status, ...evidence] = line
        .split("|")
        .slice(1, -1)
        .map((cell) => cell.trim());
      return { id: id.replaceAll("`", ""), title, status, evidence: evidence.join("|") };
    });
}

function evidenceErrors(root, item) {
  const errors = [];
  const passed = item.status === PASS;
  const links = [...item.evidence.matchAll(LINK)].map((match) => match[1]);
  if (passed && links.length === 0) {
    errors.push(`${item.id}: 合格には証拠のリンクが要ります`);
  }
  if (passed && UNFINISHED.test(item.evidence)) {
    errors.push(`${item.id}: 合格の証拠の欄に、済んでいないことを示す語があります`);
  }
  for (const link of links) {
    if (link.startsWith("https://")) {
      continue;
    }
    const [relative, anchor] = link.split("#");
    const file = relative
      ? path.posix.join(path.posix.dirname(CHECKLIST_PATH), relative)
      : CHECKLIST_PATH;
    if (!existsSync(path.join(root, file))) {
      errors.push(`${item.id}: 証拠のファイルがありません: ${link}`);
      continue;
    }
    const content = read(root, file);
    const target = anchor ? section(content, anchor) : content;
    if (target === undefined) {
      errors.push(`${item.id}: 証拠の見出しがありません: ${link}`);
    } else if (passed && UNFINISHED.test(target)) {
      errors.push(`${item.id}: 合格の証拠に、未実測などが残っています: ${link}`);
    }
  }
  return errors;
}

export function checklistErrors(root) {
  if (!existsSync(path.join(root, CHECKLIST_PATH))) {
    return [`checklist がありません: ${CHECKLIST_PATH}`];
  }
  const items = parseItems(read(root, CHECKLIST_PATH));
  const errors = [];
  for (const id of REQUIRED_ITEMS) {
    const count = items.filter((item) => item.id === id).length;
    if (count !== 1) {
      errors.push(`${id}: checklist の行が ${count} 件です（1 件にする）`);
    }
  }
  for (const item of items) {
    if (!REQUIRED_ITEMS.includes(item.id)) {
      errors.push(`${item.id}: 知らない項目です（release-check.mjs の REQUIRED_ITEMS に足す）`);
    }
    if (!STATUSES.includes(item.status)) {
      errors.push(`${item.id}: 状態は ${STATUSES.join("、")} のどれかにします: ${item.status}`);
    }
    errors.push(...evidenceErrors(root, item));
  }
  return errors;
}

export function check(root) {
  return [...versionErrors(root), ...checklistErrors(root)];
}

export function gate(root) {
  const errors = check(root);
  if (existsSync(path.join(root, CHECKLIST_PATH))) {
    for (const item of parseItems(read(root, CHECKLIST_PATH))) {
      if (item.status !== PASS) {
        errors.push(`${item.id}: ${item.status}（${item.title}）`);
      }
    }
  }
  return [...errors, ...checkRepository(root, { requireConfirmed: true })];
}

export function main(args, root = process.cwd()) {
  const [command] = args;
  const commands = {
    check: [check, "version と release checklist は規則に合っています。"],
    gate: [gate, "リリース判定の条件を満たしています。公開は人が承認します。"],
  };
  if (!Object.hasOwn(commands, command)) {
    console.error("使い方: release-check.mjs check|gate");
    return 2;
  }
  const [run, success] = commands[command];
  const errors = run(root);
  if (errors.length > 0) {
    console.error(errors.join("\n"));
    console.error(`方針と記録: ${CHECKLIST_PATH}`);
    return 1;
  }
  console.log(success);
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
