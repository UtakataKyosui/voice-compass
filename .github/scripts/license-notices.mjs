// 第三者素材の台帳（docs/licenses/ledger.json）と notice の生成・検査（Issue #106）。
//
// 使い方（リポジトリのルートで実行する）:
//   node .github/scripts/license-notices.mjs check [--require-confirmed]
//       台帳、配布対象の素材、THIRD_PARTY_NOTICES が一致するかを検査する。
//       --require-confirmed は、配布する素材に「未確認」があれば失敗する（リリース判定用）。
//   node .github/scripts/license-notices.mjs notices
//       台帳から THIRD_PARTY_NOTICES を書き直す。
//   node .github/scripts/license-notices.mjs deps --out <file>
//       Cargo.lock と pnpm-lock.yaml の依存から、依存の notice を生成する（配布時に作る。commit しない）。
//   node .github/scripts/license-notices.mjs check-dist <dist>
//       ビルドしたフロントエンドの素材（JS、CSS、HTML 以外）が台帳の hash と一致するかを検査する。
//   node .github/scripts/license-notices.mjs check-bundle <dir> [--deps <file>]
//       展開した配布物（.app、deb、CLI archive の中身）の全ファイルが説明できるかと、notice の一致を検査する。
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

export const LEDGER_PATH = "docs/licenses/ledger.json";
export const NOTICES_PATH = "THIRD_PARTY_NOTICES";
export const DEPENDENCY_NOTICES_NAME = "THIRD_PARTY_NOTICES_DEPENDENCIES.txt";

// ここに置いたファイルは、拡張子によらず配布物に入るとみなす。
const ASSET_DIRS = ["public", "src-tauri/icons"];
// src/ は素材の拡張子のファイルだけを対象にする（コードは依存の notice で扱う）。
const SOURCE_DIR = "src";
const ASSET_EXTENSIONS = new Set(
  "png jpg jpeg gif svg webp avif ico icns woff woff2 ttf otf wav mp3 flac ogg m4a sofa bin dylib so dll".split(
    " ",
  ),
);
const CODE_OUTPUT = /\.(?:js|css|html|map)$/;
const LICENSE_FILE = /^(?:licen[cs]e|copying|notice|unlicense)/i;
const HEX_SHA256 = /^[0-9a-f]{64}$/;
const RULE = "=".repeat(78);

export function sha256(file) {
  return createHash("sha256").update(readFileSync(file)).digest("hex");
}

function walk(dir) {
  if (!existsSync(dir)) {
    return [];
  }
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? walk(full) : [full];
  });
}

function relative(root, file) {
  return path.relative(root, file).split(path.sep).join("/");
}

function readJson(file) {
  return JSON.parse(readFileSync(file, "utf8"));
}

export function loadLedger(root) {
  return readJson(path.join(root, LEDGER_PATH));
}

function entryErrors(root, entry) {
  const errors = [];
  const missing = ["id", "name", "kind", "url", "version", "license", "status"].filter(
    (key) => !entry[key],
  );
  if (missing.length > 0) {
    errors.push(`台帳 ${entry.id}: 項目がありません: ${missing.join(", ")}`);
  }
  if (entry.status !== "confirmed" && entry.status !== "unconfirmed") {
    errors.push(`台帳 ${entry.id}: status は confirmed か unconfirmed にします`);
  }
  if (entry.status === "unconfirmed" && !entry.unconfirmed) {
    errors.push(`台帳 ${entry.id}: 未確認の内容（unconfirmed）がありません`);
  }
  if (entry.distributed && (entry.licenseTexts ?? []).length === 0) {
    errors.push(`台帳 ${entry.id}: 配布する素材には license 本文（licenseTexts）が要ります`);
  }
  for (const text of entry.licenseTexts ?? []) {
    if (!existsSync(path.join(root, text))) {
      errors.push(`台帳 ${entry.id}: license 本文がありません: ${text}`);
    }
  }
  return errors;
}

function fileErrors(root, entry) {
  const errors = [];
  for (const file of entry.files ?? []) {
    if (!HEX_SHA256.test(file.sha256 ?? "")) {
      errors.push(`台帳 ${entry.id}: ${file.path} の sha256 が 64 桁の 16 進数ではありません`);
    } else if (!file.external) {
      // external はリポジトリの外（SDK の zip の中など）にあるので、ここでは照合できない。
      const full = path.join(root, file.path);
      if (!existsSync(full)) {
        errors.push(`台帳 ${entry.id}: ファイルがありません: ${file.path}`);
      } else if (sha256(full) !== file.sha256) {
        errors.push(`台帳 ${entry.id}: SHA-256 が一致しません: ${file.path}`);
      }
    }
  }
  return errors;
}

function listedFiles(ledger, filter) {
  return ledger.entries.filter(filter).flatMap((entry) => entry.files ?? []);
}

function unlistedAssetErrors(root, ledger) {
  const listed = new Set(listedFiles(ledger, (entry) => entry.distributed).map((file) => file.path));
  const assets = ASSET_DIRS.flatMap((dir) => walk(path.join(root, dir))).concat(
    walk(path.join(root, SOURCE_DIR)).filter((file) =>
      ASSET_EXTENSIONS.has(path.extname(file).slice(1).toLowerCase()),
    ),
  );
  return assets
    .map((file) => relative(root, file))
    .filter((file) => !listed.has(file))
    .map((file) => `台帳にない素材です: ${file}（${LEDGER_PATH} に distributed の項目を足す）`);
}

export function packageNameOf(specifier) {
  const parts = specifier.split("/");
  return specifier.startsWith("@") ? parts.slice(0, 2).join("/") : parts[0];
}

// src/ が import する package は、依存の notice の対象（dependencies か bundledDevDependencies）に限る。
function importErrors(root, ledger) {
  const manifest = readJson(path.join(root, "package.json"));
  const covered = new Set([
    ...Object.keys(manifest.dependencies ?? {}),
    ...(ledger.bundledDevDependencies ?? []),
  ]);
  const pattern = /(?:\bfrom\s+|\bimport\s*\(\s*|\bimport\s+|@import\s+)["']([^"']+)["']/g;
  const errors = new Set();
  const sources = walk(path.join(root, SOURCE_DIR)).filter(
    (file) => /\.(?:tsx?|jsx?|css)$/.test(file) && !/\.test\./.test(file),
  );
  for (const file of sources) {
    for (const [, specifier] of readFileSync(file, "utf8").matchAll(pattern)) {
      const bare = !specifier.startsWith(".") && !specifier.startsWith("@/");
      if (bare && !covered.has(packageNameOf(specifier))) {
        errors.add(
          `${relative(root, file)} が import する ${packageNameOf(specifier)} は依存の notice の対象外です（dependencies へ移すか、台帳の bundledDevDependencies に足す）`,
        );
      }
    }
  }
  return [...errors];
}

// tauri の設定で配布物に足すファイルは、notice か台帳の素材に限る。
function tauriConfigErrors(root, ledger) {
  const allowed = new Set([
    "LICENSE",
    NOTICES_PATH,
    `target/notices/${DEPENDENCY_NOTICES_NAME}`,
    ...listedFiles(ledger, (entry) => entry.distributed).map((file) => file.path),
  ]);
  const dir = path.join(root, "src-tauri");
  const configs = existsSync(dir)
    ? readdirSync(dir).filter((name) => /^tauri(?:\..+)?\.conf\.json$/.test(name))
    : [];
  return configs.flatMap((name) => {
    const bundle = readJson(path.join(dir, name)).bundle ?? {};
    const resources = Array.isArray(bundle.resources)
      ? bundle.resources
      : Object.keys(bundle.resources ?? {});
    return [...resources, ...(bundle.externalBin ?? [])]
      .map((source) => path.posix.normalize(path.posix.join("src-tauri", source)))
      .filter((source) => !allowed.has(source))
      .map((source) => `src-tauri/${name} が台帳にないファイルを配布物に足します: ${source}`);
  });
}

export function renderNotices(root, ledger) {
  const out = [
    "THIRD PARTY NOTICES",
    "",
    "voice-compass の配布物に入る第三者の素材です。このファイルは docs/licenses/ledger.json から生成します",
    "（node .github/scripts/license-notices.mjs notices）。手で編集しないでください。",
    `ライブラリ（Rust の crate と JavaScript の package）の notice は、配布時に生成する ${DEPENDENCY_NOTICES_NAME} にあります。`,
    "voice-compass 自体の license は LICENSE にあります。",
    "",
  ];
  for (const entry of ledger.entries.filter((item) => item.distributed)) {
    out.push(RULE, entry.name, RULE);
    out.push(`取得元: ${entry.url}`, `版: ${entry.version}`, `license: ${entry.license}`);
    if (entry.status === "unconfirmed") {
      out.push(`未確認: ${entry.unconfirmed}`);
    }
    out.push("ファイル:", ...entry.files.map((file) => `  ${file.path}`), "");
    for (const text of entry.licenseTexts) {
      // 本文は取得元の改行のまま置くので、生成物だけ LF にそろえる。CRLF を混ぜると、
      // git が commit 時に変換して、checkout した notice が生成結果と一致しなくなる。
      out.push(readFileSync(path.join(root, text), "utf8").replaceAll("\r\n", "\n").trimEnd(), "");
    }
  }
  return `${out.join("\n").trimEnd()}\n`;
}

export function checkRepository(root, { requireConfirmed = false } = {}) {
  const ledger = loadLedger(root);
  const errors = ledger.entries.flatMap((entry) => entryErrors(root, entry));
  if (errors.length > 0) {
    return errors;
  }
  errors.push(
    ...ledger.entries.flatMap((entry) => fileErrors(root, entry)),
    ...unlistedAssetErrors(root, ledger),
    ...importErrors(root, ledger),
    ...tauriConfigErrors(root, ledger),
  );
  const notices = path.join(root, NOTICES_PATH);
  if (!existsSync(notices) || readFileSync(notices, "utf8") !== renderNotices(root, ledger)) {
    errors.push(`${NOTICES_PATH} が台帳と一致しません（notices サブコマンドで書き直す）`);
  }
  if (requireConfirmed) {
    errors.push(
      ...ledger.entries
        .filter((entry) => entry.distributed && entry.status !== "confirmed")
        .map((entry) => `条件が未確認の素材を配布しようとしています: ${entry.id}`),
    );
  }
  return errors;
}

function distributedHashes(root) {
  const files = listedFiles(loadLedger(root), (entry) => entry.distributed);
  return new Set(files.map((file) => file.sha256));
}

export function checkDist(root, dist) {
  const known = distributedHashes(root);
  const files = walk(dist);
  if (files.length === 0) {
    return [`ビルドの出力がありません: ${dist}`];
  }
  return files
    .filter((file) => !CODE_OUTPUT.test(file) && !known.has(sha256(file)))
    .map((file) => `台帳にない素材がビルドに入っています: ${relative(dist, file)}`);
}

export function checkBundle(root, bundle, { deps } = {}) {
  const known = distributedHashes(root);
  const notices = new Map([
    ["LICENSE", path.join(root, "LICENSE")],
    [NOTICES_PATH, path.join(root, NOTICES_PATH)],
    [DEPENDENCY_NOTICES_NAME, deps],
  ]);
  // 本アプリと CLI の binary、CLI archive の説明、bundler が作る metadata。
  // これ以外の素材でないファイルは失敗にする。
  const generated = [
    /^vc-render$/,
    /^README\.txt$/,
    /(?:^|\/)usr\/bin\/voice-compass$/,
    /(?:^|\/)Contents\/MacOS\/voice-compass$/,
    /(?:^|\/)usr\/share\/applications\/[^/]+\.desktop$/,
    /(?:^|\/)Contents\/(?:Info\.plist|PkgInfo|_CodeSignature\/CodeResources)$/,
  ];
  const errors = [];
  const found = new Set();
  for (const file of walk(bundle)) {
    const name = path.basename(file);
    const shown = relative(bundle, file);
    if (notices.has(name)) {
      found.add(name);
      const expected = notices.get(name);
      if (expected && sha256(expected) !== sha256(file)) {
        errors.push(`配布物の notice が元のファイルと一致しません: ${shown}`);
      }
    } else if (!known.has(sha256(file)) && !generated.some((pattern) => pattern.test(shown))) {
      errors.push(`配布物に台帳にないファイルがあります: ${shown}`);
    }
  }
  for (const name of notices.keys()) {
    if (!found.has(name)) {
      errors.push(`配布物に ${name} がありません`);
    }
  }
  return errors;
}

// cargo metadata の resolve から、workspace の member が通常の依存で到達する外部 crate を返す。
// dev 依存と build 依存は配布物に入らないのでたどらない。roots は、たどり始める member の id。
export function rustPackages(metadata, roots = metadata.workspace_members) {
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const seen = new Set(roots);
  const queue = [...roots];
  while (queue.length > 0) {
    for (const dep of nodes.get(queue.pop()).deps) {
      if (!seen.has(dep.pkg) && dep.dep_kinds.some((kind) => kind.kind === null)) {
        seen.add(dep.pkg);
        queue.push(dep.pkg);
      }
    }
  }
  const members = new Set(metadata.workspace_members);
  return metadata.packages.filter((item) => seen.has(item.id) && !members.has(item.id));
}

// `pnpm licenses list --json` の出力を package ごとの一覧にする。
export function javascriptPackages(licenses) {
  return Object.entries(licenses).flatMap(([license, packages]) =>
    packages.flatMap((item) =>
      item.versions.map((version, index) => ({
        name: item.name,
        version,
        license,
        dir: item.paths[index] ?? item.paths[0],
      })),
    ),
  );
}

function licenseTexts(dir, extra) {
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
    .map((entry) => entry.name);
  if (extra && !files.includes(extra) && existsSync(path.join(dir, extra))) {
    files.push(extra);
  }
  return files.sort().map((name) => readFileSync(path.join(dir, name), "utf8").trimEnd());
}

// 依存 1 件分の節を作る。license の表示がない依存は配布できないので例外にする。
export function dependencySection({ ecosystem, name, version, license, url, texts }) {
  if (!license || license === "Unknown") {
    throw new Error(`license が分からない依存があります: ${ecosystem} ${name} ${version}`);
  }
  const body =
    texts.length > 0
      ? texts.join("\n\n")
      : "未確認: この package は license 本文を同梱していません。上の license の表記だけが根拠です。";
  return [
    RULE,
    `${ecosystem}: ${name} ${version}`,
    `license: ${license}`,
    `取得元: ${url}`,
    RULE,
    body,
    "",
  ].join("\n");
}

function run(command, args, cwd) {
  // Windows の pnpm は .cmd の場合があるので shell を通す。引数はこの script が持つ固定値だけ。
  const shell = process.platform === "win32" && command === "pnpm";
  return execFileSync(command, args, {
    cwd,
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
    shell,
  });
}

// `target` 向けの Rust の依存。`member` を渡すと、その crate を `features` 付きで使うときの依存に絞る。
export function rustDependencies(root, target, { member, features = [] } = {}) {
  const selected = member
    ? ["--manifest-path", `${member}/Cargo.toml`, "--features", features.join(",")]
    : [];
  const metadata = JSON.parse(
    run(
      "cargo",
      ["metadata", "--format-version", "1", "--locked", "--filter-platform", target, ...selected],
      root,
    ),
  );
  const roots = member
    ? metadata.packages
        .filter((item) => item.manifest_path === path.join(metadata.workspace_root, member, "Cargo.toml"))
        .map((item) => item.id)
    : undefined;
  if (roots?.length === 0) {
    throw new Error(`workspace に crate がありません: ${member}`);
  }
  return rustPackages(metadata, roots).map((item) => ({
    ecosystem: "crate",
    name: item.name,
    version: item.version,
    license: item.license ?? (item.license_file ? `${item.license_file} を参照` : undefined),
    url: `https://crates.io/crates/${item.name}/${item.version}`,
    texts: licenseTexts(path.dirname(item.manifest_path), item.license_file),
  }));
}

// 画面に使う JavaScript の依存。
export function javascriptDependencies(root) {
  // `vp pm licenses` は package.json の vp（1.0.0）にないので、vp が用意する pnpm を直接呼ぶ。
  const list = (flags) =>
    javascriptPackages(JSON.parse(run("pnpm", ["licenses", "list", ...flags, "--json"], root)));
  const bundled = new Set(loadLedger(root).bundledDevDependencies ?? []);
  return [...list(["--prod"]), ...list(["--dev"]).filter((x) => bundled.has(x.name))].map(
    (item) => ({
      ecosystem: "npm",
      name: item.name,
      version: item.version,
      license: item.license,
      url: `https://www.npmjs.com/package/${item.name}/v/${item.version}`,
      texts: licenseTexts(item.dir),
    }),
  );
}

function generateDependencyNotices(root) {
  const host = /^host: (.+)$/m.exec(run("rustc", ["-vV"], root))[1];
  const rust = rustDependencies(root, host);
  const javascript = javascriptDependencies(root);
  const packages = [...rust, ...javascript].sort((a, b) =>
    `${a.ecosystem} ${a.name} ${a.version}`.localeCompare(`${b.ecosystem} ${b.name} ${b.version}`, "en"),
  );
  const withoutText = packages.filter((item) => item.texts.length === 0).length;
  const header = [
    "THIRD PARTY NOTICES: DEPENDENCIES",
    "",
    `対象: ${host} の Cargo.lock の通常の依存と、pnpm-lock.yaml の依存。`,
    "配布物に実際に入らないもの（build 時だけの package など）も含みます。",
    "ソースコードは各項目の取得元から入手できます（MPL-2.0 の依存を含みます）。",
    `件数: ${packages.length}（license 本文がないもの: ${withoutText}）`,
    "",
  ].join("\n");
  return { text: header + packages.map(dependencySection).join("\n"), packages, withoutText };
}

function option(args, name) {
  const index = args.indexOf(name);
  return index === -1 ? undefined : args[index + 1];
}

function report(errors, success) {
  if (errors.length > 0) {
    console.error(errors.join("\n"));
    console.error("更新の手順: docs/licenses/README.md");
    return 1;
  }
  console.log(success);
  return 0;
}

export function main(args, root = process.cwd()) {
  const [command, target] = args;
  if (command === "check") {
    const requireConfirmed = args.includes("--require-confirmed");
    return report(checkRepository(root, { requireConfirmed }), "台帳と notice は一致しています。");
  }
  if (command === "notices") {
    writeFileSync(path.join(root, NOTICES_PATH), renderNotices(root, loadLedger(root)));
    return 0;
  }
  if (command === "deps" && option(args, "--out")) {
    const out = path.resolve(root, option(args, "--out"));
    const { text, packages, withoutText } = generateDependencyNotices(root);
    mkdirSync(path.dirname(out), { recursive: true });
    writeFileSync(out, text);
    console.log(`依存 ${packages.length} 件（license 本文なし ${withoutText} 件）: ${out}`);
    return 0;
  }
  if (command === "check-dist" && target) {
    return report(checkDist(root, path.resolve(root, target)), "ビルドの素材は台帳にあります。");
  }
  if (command === "check-bundle" && target) {
    const deps = option(args, "--deps");
    return report(
      checkBundle(root, path.resolve(root, target), {
        deps: deps && path.resolve(root, deps),
      }),
      "配布物は台帳と notice に一致しています。",
    );
  }
  console.error("使い方: license-notices.mjs check|notices|deps|check-dist|check-bundle");
  return 2;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
