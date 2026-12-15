// Claude Code Plugin の追加だけの変更かどうかを判定する。
//
// 使い方: node is-plugin-addition.mjs <変更前の settings.json> <変更後の settings.json>
//
// 次をすべて満たすとき終了コード 0、満たさないとき 1 で終わる。
// - enabledPlugins 以外のキーが変わっていない（extraKnownMarketplaces も含む）
// - enabledPlugins の既存エントリが変わっていない（削除、無効化も不可）
// - enabledPlugins に増えたエントリが 1 つ以上あり、値が true
// - 増えたエントリの `名前@マーケットプレイス` が、変更前から登録済みのマーケットプレイスを指す
//
// 未登録のマーケットプレイスは任意のリポジトリを信頼する変更になるので、自動マージの対象にしない。
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";

const PLUGIN_ID = /^[\w.-]+@([\w.-]+)$/;

const isObject = (value) =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const fail = (reason) => {
  console.log(`Claude Code Plugin の追加だけではない: ${reason}`);
  process.exit(1);
};

const [basePath, headPath] = process.argv.slice(2);
if (!basePath || !headPath) {
  console.error("usage: is-plugin-addition.mjs <base.json> <head.json>");
  process.exit(2);
}

const base = JSON.parse(readFileSync(basePath, "utf8"));
const head = JSON.parse(readFileSync(headPath, "utf8"));
if (!isObject(base) || !isObject(head)) fail("JSON のトップレベルがオブジェクトではない");

const { enabledPlugins: baseEnabled = {}, ...baseRest } = base;
const { enabledPlugins: headEnabled, ...headRest } = head;
if (!isObject(baseEnabled) || !isObject(headEnabled)) {
  fail("enabledPlugins がオブジェクトではない");
}
if (!isDeepStrictEqual(baseRest, headRest)) {
  fail("enabledPlugins 以外の設定が変わっている");
}

for (const [id, value] of Object.entries(baseEnabled)) {
  if (!isDeepStrictEqual(headEnabled[id], value)) {
    fail(`既存のプラグイン ${id} が変更または削除されている`);
  }
}

const marketplaces = new Set(Object.keys(base.extraKnownMarketplaces ?? {}));
const added = Object.keys(headEnabled).filter((id) => !(id in baseEnabled));
if (added.length === 0) fail("追加されたプラグインがない");

for (const id of added) {
  const marketplace = PLUGIN_ID.exec(id)?.[1];
  if (headEnabled[id] !== true) fail(`${id} の値が true ではない`);
  if (!marketplace) fail(`${id} が 名前@マーケットプレイス の形式ではない`);
  if (!marketplaces.has(marketplace)) {
    fail(`${id} のマーケットプレイス ${marketplace} が未登録`);
  }
}

console.log(`Claude Code Plugin の追加だけ: ${added.join(", ")}`);
