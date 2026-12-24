// Web 版の著作権表示のページを、ビルドの出力に足す（Issue #203、e08-web-render の web-release）。
//
// 使い方（リポジトリのルートで実行する。`vp run build:web` が最後に呼ぶ）:
//   node .github/scripts/web-notices.mjs <web 版のビルドの出力先>
//
// docs/licenses/web.json（wasm に入るもの）、Rust の crate、JavaScript の package を licenses.html に、Rust の標準ライブラリの
// 表示（toolchain に付属するもの）を licenses-rust-std.html に書く。どれかが欠けたら失敗させる。
import { execFileSync } from "node:child_process";
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { javascriptDependencies, rustDependencies } from "./license-notices.mjs";

const LEDGER_PATH = "docs/licenses/web.json";
const RUST_TARGET = "wasm32-unknown-emscripten";
const RUST_STD_PAGE = "licenses-rust-std.html";
const STYLE = `:root { color-scheme: light dark; }
body { max-width: 56rem; margin: 0 auto; padding: 1.5rem; font-family: system-ui, sans-serif; line-height: 1.6; overflow-wrap: anywhere; }
h2 { margin-top: 2.5rem; }
h3 { margin-top: 2rem; }
pre { white-space: pre-wrap; font-size: 0.8125rem; }
`;

export function escapeHtml(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll('"', "&quot;");
}

/** wasm に入るものの記録を、表示する形にする。 */
export function webEntries(root) {
  const { entries } = JSON.parse(readFileSync(path.join(root, LEDGER_PATH), "utf8"));
  return entries.map(({ name, version, license, url, copyright, licenseTexts }) => ({
    name,
    version,
    license,
    url,
    texts: [
      ...(copyright ? [copyright] : []),
      ...licenseTexts.map((file) => readFileSync(path.join(root, file), "utf8")),
    ],
  }));
}

function section({ name, version, license, url, texts }) {
  if (!license || license === "Unknown") {
    throw new Error(`license が分からない依存があります: ${name} ${version}`);
  }
  const body = texts.length > 0 ? texts : ["この package は license の本文を同梱していません。"];
  return [
    `<h3>${escapeHtml(`${name} ${version}`)}</h3>`,
    `<p>条件: ${escapeHtml(license)}<br />取得元: <a href="${escapeHtml(url)}" rel="noreferrer">${escapeHtml(url)}</a></p>`,
    ...body.map((text) => `<pre>${escapeHtml(text.trim())}</pre>`),
  ].join("\n");
}

/** `csp` は、画面と同じ通信の制限を書いた meta。 */
export function renderPage({ entries, crates, packages, csp }) {
  const groups = [
    ["音響データとライブラリ", entries],
    ["Rust の crate", crates],
    ["画面のライブラリ", packages],
  ];
  for (const [title, items] of groups) {
    if (items.length === 0) {
      throw new Error(`著作権表示が空です: ${title}`);
    }
  }
  return `<!doctype html>
<html lang="ja">
<head>
${csp}
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>著作権表示 - Voice Compass</title>
<link rel="icon" href="data:," />
<link rel="stylesheet" href="licenses.css" />
</head>
<body>
<h1>著作権表示</h1>
<p>Voice Compass の Web 版が使っているライブラリと音響データの著作権表示と利用条件です。ビルドのときだけ使うものも含みます。</p>
${groups.map(([title, items]) => `<h2>${title}</h2>\n${items.map(section).join("\n")}`).join("\n")}
<h2>Rust の標準ライブラリ</h2>
<p><a href="${RUST_STD_PAGE}">Rust の標準ライブラリの著作権表示</a></p>
</body>
</html>
`;
}

/** 画面のビルドの出力先 `out` に、著作権表示のページを足す。 */
function writePages(root, out) {
  const csp = /<meta http-equiv="Content-Security-Policy"[^>]*>/.exec(
    readFileSync(path.join(out, "index.html"), "utf8"),
  )?.[0];
  if (!csp) {
    throw new Error(`Web 版のビルドではありません（CSP がない）: ${out}`);
  }
  const byName = (a, b) => a.name.localeCompare(b.name, "en");
  const page = renderPage({
    entries: webEntries(root),
    crates: rustDependencies(root, RUST_TARGET, {
      member: "crates/web-render",
      features: ["steam-audio"],
    }).sort(byName),
    packages: javascriptDependencies(root).sort(byName),
    csp,
  });
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { cwd: root, encoding: "utf8" });
  copyFileSync(
    path.join(sysroot.trim(), "share/doc/rust/COPYRIGHT-library.html"),
    path.join(out, RUST_STD_PAGE),
  );
  writeFileSync(path.join(out, "licenses.css"), STYLE);
  writeFileSync(path.join(out, "licenses.html"), page);
  console.log(`著作権表示を書きました: ${path.join(out, "licenses.html")}`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const dist = process.argv[2];
  if (!dist) {
    throw new Error("使い方: web-notices.mjs <web 版のビルドの出力先>");
  }
  writePages(process.cwd(), path.resolve(dist));
}
