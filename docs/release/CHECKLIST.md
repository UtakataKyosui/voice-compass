# release checklist と version 方針（Issue #108）

v1.0 を公開するかを、この 1 つの表で判断します。OpenSpec の `e07-release-quality`（release-gate、design D5）。

**現在の判定: 保留。公開しません。** 実機の計測、署名、notarization が済んでいません。

## 1. 使い方

- 状態は `合格`、`不合格`、`保留`、`未実測`、`未署名`、`未確認` のどれかです。**測っていない、署名していない、確かめていない項目を `合格` にしません。**
- `合格` にする行には、証拠のリンクを 1 つ以上付けます。リポジトリの記録は、結果の節を `ファイル#見出し` で指します。CI の run は URL を付けます。
- リポジトリの記録を指す場合、その節に「未実測」「未署名」「未確認」「未取得」「未実施」が残っていると `合格` にできません。
- 検査は `node .github/scripts/release-check.mjs check`（CI の `license-notices` job が毎回実行する）。
- 公開の前に `node .github/scripts/release-check.mjs gate` を通します。全項目が `合格` で、配布する素材に未確認がないことを求めます。

script が確かめるのは行、状態、リンク、語だけです。証拠の内容と、URL の先は人が確かめます。

## 2. 項目

| id | 項目 | 状態 | 証拠 |
| --- | --- | --- | --- |
| `version` | アプリと CLI の version が、公開する版に揃っている | 保留 | 今は全部 `0.1.0`（雛形の値）。[version 方針](#4-version-方針)。一致は CI が検査する |
| `ci` | 公開する commit で CI（`.github/workflows/ci.yml`）の全 job が成功した | 未確認 | 公開する commit が未定 |
| `security` | `rust-deny` と `javascript-audit` が公開する commit で成功した | 未確認 | 公開する commit が未定 |
| `license` | 配布する素材に未確認がなく、第三者の notice が配布物の中身と一致する | 未確認 | [台帳の状態](../licenses/README.md#2-台帳ledgerjson)（アイコン、Steam Audio SDK、内蔵 HRTF が未確認）。配布物の `check-bundle` は未実行 |
| `package` | Package workflow が `.dmg`、`.app.zip`、CLI archive を作った | 未実測 | [配布物の未実測](macos-package.md#5-未実測) |
| `signing` | Developer ID 署名、notarization、staple が成功した | 未署名 | [署名と notarization](macos-package.md#4-developer-id-署名と-notarization) |
| `install-macos14` | macOS 14 で、インストール、起動、変換、アンインストールができた | 未実測 | [利用ガイド](../USER_GUIDE.md#インストール) の手順で行う |
| `install-current` | 公開時の現行 macOS で、同じことができた | 未実測 | 同上 |
| `first-run` | 初めての利用者が docs だけで WAV を変換できた | 未実測 | [初回導入の確認](first-run-check.md#記録) |
| `soak` | 60 分の soak と、停止/開始 20 回、切断、権限拒否、スリープ復帰を記録した | 未実測 | [soak の基準実機の結果](../benchmarks/soak.md#基準実機)、[計測の基準実機の欄](../benchmarks/resource-usage.md#基準実機) |
| `e2e` | E2E 遅延の p50、p95、max を記録した | 未実測 | [E2E 遅延の結果](../benchmarks/e03-live-latency.md#e2e-遅延) |
| `listening` | 聴感評価票を記入した | 未実測 | [E-02 の評価票](../listening/e02-evaluation.md) |
| `known-issues` | 既知の不具合を確かめ、公開してよいと判断した | 未確認 | 公開する commit が未定 |
| `approval` | 公開を人が承認した | 保留 | ほかの全項目が合格になってから |

`soak` と `e2e` は Live の経路の計測です。v1.0 の配布物に Live はありませんが、Issue #14 の確定仕様が求めるので項目に残します。
Live を含むビルドで測ります。

## 3. 対応 OS

| OS | 区分 | 音声機能 | 検証 |
| --- | --- | --- | --- |
| macOS 14（Apple Silicon） | v1.0 の対象 | あり | `install-macos14` |
| 公開時の現行 macOS（Apple Silicon） | v1.0 の対象 | あり | `install-current` |
| Linux、Windows | experimental | なし（HRTF がない） | 対応を意味しない |
| Intel の Mac、macOS 13 以前 | 対象外 | — | — |

検証が `合格` でない版を、対応済みと表示しません。

## 4. version 方針

- アプリと CLI は同じ version です。`X.Y.Z` の形で、次の 4 つを同じ PR で変えます: `src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`crates/voice-compass-cli/Cargo.toml`、`package.json`。`Cargo.lock` も更新します。
- 配布物の名前は `tauri.conf.json` の値、`vc-render` が表示する `version` は CLI の `Cargo.toml` の値です。
- `0.x` は開発用です。未署名の artifact は、開発用と明示して配布できます。
- 一般の利用者向けの `1.0.0` は、署名と notarization の成功が条件です。
- 雛形の `0.1.0` は、機能がそろった証拠にしません。

## 5. 公開の手順

公開の workflow はありません。人が行います。

1. version を変える PR を merge し、その commit で CI と Package workflow を実行する。
2. 実機の確認を行い、記録を残す。
3. この表を更新する。`node .github/scripts/release-check.mjs gate` が成功することを確かめる。
4. 承認する人が判断記録を書き、GitHub Releases に draft を作って、確認してから公開する。

自動更新と App Store での配布はしません。

## 6. 判断記録

| 日付 | version / commit | 判断 | 理由 |
| --- | --- | --- | --- |
| 2026-12-23 | 0.1.0 / 公開する commit は未定 | 保留 | 実機の計測、署名、notarization が未実施 |
