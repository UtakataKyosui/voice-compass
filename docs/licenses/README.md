# license 台帳と THIRD_PARTY_NOTICES

配布物に入る第三者の素材とライブラリの記録です（Issue #106、OpenSpec `e07-release-quality` の license-audit）。法務の確認は受けていません。

## 1. 3 つの notice

| ファイル | 対象 | 作り方 | commit |
|---|---|---|---|
| `LICENSE` | voice-compass 自体 | 手書き | する |
| `THIRD_PARTY_NOTICES` | 素材（アイコン、画像、フォントなど） | `ledger.json` から生成 | する |
| `THIRD_PARTY_NOTICES_DEPENDENCIES.txt` | Rust の crate と JavaScript の package | `Cargo.lock` と `pnpm-lock.yaml` から配布時に生成（`target/notices/`） | しない |

`package.yml` は `src-tauri/tauri.notices.conf.json` を重ねてビルドし、3 つを配布物の resource に入れます。手元の `vp run tauri build` には入りません。

依存の一覧を commit しないのは、依存を足す PR のたびに大きな生成物が衝突するのを避けるためです。

## 2. 台帳（ledger.json）

素材ごとに `url`、`version`（tag や commit）、`hash`（取得元の archive の hash）、`license`（利用条件）、`licenseTexts`（同梱する notice の本文）、`files`（ファイルと SHA-256）、`distributed`、`status` を持ちます。`status` が `unconfirmed` の項目は、何が未確認かを `unconfirmed` に書きます。`files` の `external: true` はリポジトリの外のファイル（SDK の zip の中身）です。

| 素材 | 配布 | 状態 | 確認した方法 |
|---|---|---|---|
| アプリアイコン 16 ファイル | する | 未確認 | crates.io の create-tauri-app 4.8.0 の crate を取得し、SHA-256 の一致を確認。商標としての利用条件が未確認 |
| Geist Variable フォント | する | 確認済み | npm の package 同梱の LICENSE（OFL-1.1）。hash は `pnpm-lock.yaml` の integrity とビルド出力の SHA-256 |
| Steam Audio SDK | する（macOS の配布物だけ） | 未確認 | 展開した zip の `THIRDPARTY.md`。SDK 本体はタグの `LICENSE.md`（Apache-2.0）。`texts/Apache-2.0.txt` は同じ license の標準の本文 |
| Steam Audio の内蔵 HRTF | する（libphonon に内蔵） | 未確認 | 元データが CIPIC の subject 124 であることと、その利用条件の文を確認。配布元の原文と、配布してよいかの判断が残る（[調べた結果](web-distribution.md)） |
| 音声 fixture | しない | 確認済み | 本リポジトリの generator が作る。外部音源はない |
| 音響回帰の固定入力と baseline | しない | 確認済み | 入力は本リポジトリの generator、baseline は代替 processor の出力。内蔵 HRTF を畳み込んだ出力は、公開の条件が未確認なので置いていない |
| 追加の HRIR | なし | — | 追加していない。足すときは台帳に `kind: "hrir"` の項目を作る |

配布する素材の未確認は、`check --require-confirmed` が失敗にします。**v1.0 のリリース判定ではこれが通る必要があります。現状は通りません**（アイコン、Steam Audio SDK、内蔵 HRTF）。

Web 版の wasm に入るものは、[`web.json`](web.json) に分けて記録します（[利用条件](web-distribution.md)）。`vp run build:web` が、これと依存の一覧から著作権表示のページ（`licenses.html`）を作ります。

## 3. 検査と更新の手順

リポジトリのルートで実行します。CI の `license-notices` job は `check`、`check-dist`、`deps` を実行します。

```sh
node .github/scripts/license-notices.mjs check                 # 台帳、素材、THIRD_PARTY_NOTICES の一致
node .github/scripts/license-notices.mjs notices               # 台帳から THIRD_PARTY_NOTICES を書き直す
vp run build && node .github/scripts/license-notices.mjs check-dist dist
node .github/scripts/license-notices.mjs deps --out target/notices/THIRD_PARTY_NOTICES_DEPENDENCIES.txt
node .github/scripts/license-notices.mjs check --require-confirmed   # リリース判定
```

| 変更 | 何が失敗するか | すること |
|---|---|---|
| 依存の追加や更新（`cpal`、`rubato`、`ringbuf`、`hound` など） | license の表示があれば失敗しない（Rust の許可する license は `deny.toml`） | 何もしない。依存の notice は自動で変わる |
| license の表示がない依存 | `deps` | その依存を使わないか、条件を確認してから script の扱いを決める |
| `dependencies` にない package を `src/` から import | `check` | `dependencies` へ移すか、`bundledDevDependencies` に足す |
| `public/`、`src/`、`src-tauri/icons/` の素材の追加や差し替え | `check` | 台帳の項目と license 本文を足し、`notices` を実行 |
| フォントの版の更新 | `check`、`check-dist` | 台帳の `version`、`hash`、`files` を更新し、`notices` を実行。`sha256sum` で値を取る |
| tauri の設定に resource や `externalBin` を追加 | `check` | 台帳に `distributed: true` の項目を足す |
| SDK の版の更新 | `check-bundle` | `steam-audio-sdk` と `steam-audio-default-hrtf` の版と SHA-256（署名前の `libphonon.dylib`）を更新し、`notices` を実行 |
| SDK、Emscripten、`build-deps.sh` の版の更新 | 自動では失敗しない | `web.json` の版と SHA-256、`texts/` の本文を、同じ版のものに更新する |
| 配布する binary を追加（`vc-render` は登録済み） | `check-bundle`（検査に含める場合） | script の `generated` に binary のパスを足す |

## 4. 検査していないもの（未確認）

- `check-bundle` を配布時に実行するのは deb、`.app`、macOS の CLI archive の中身だけです。AppImage、rpm、msi、nsis の中身は検査していません。AppImage は build した環境の共有ライブラリを取り込むことがあり、その notice は台帳にも依存の一覧にもありません。Linux と Windows の配布物は experimental の扱いです。
- Windows の installer が取得または同梱する WebView2 の条件。
- Rust の標準ライブラリと toolchain が binary に入れるコードの notice。
- 依存の一覧のうち license 本文を同梱していない package（生成した一覧に「未確認」と出る）。
