# 開発者向けの手順

利用者向けの説明は [README](../README.md) と [利用ガイド](USER_GUIDE.md) にあります。コマンドはリポジトリのルートで実行します。

## アプリをビルドして動かす

HRTF で変換するには、展開した [Steam Audio SDK 4.8.1](https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1) が要ります。
SDK はリポジトリに含めません。**macOS の実機では未確認です。**

```sh
vp install
export STEAM_AUDIO_SDK_DIR=/path/to/steamaudio
export DYLD_LIBRARY_PATH="$STEAM_AUDIO_SDK_DIR/lib/osx"
vp run tauri dev --features steam-audio
```

Live を含むビルドは `--features steam-audio,live` にします。`steam-audio` を付けないビルドは、変換が `hrtf_unavailable` で失敗します。
Linux のビルドには `libwebkit2gtk-4.1-dev` と `libasound2-dev` などが要ります（`.github/workflows/ci.yml` の一覧）。
macOS の配布物の作り方は [release/macos-package.md](release/macos-package.md) にあります。

## 推奨する IDE

[VS Code](https://code.visualstudio.com/) に [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) と [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) の拡張を入れます。

## BlazeでRustの開発ビルドを実行する

[Blazeの利用ガイド](https://github.com/indexable-inc/blaze/blob/main/docs/usage.md)と
[Cargo連携の詳細](https://github.com/indexable-inc/blaze/blob/main/docs/cargo.md)を参照。
macOSではApple Siliconが必要です。未導入の場合は
[公式のインストール手順](https://github.com/indexable-inc/blaze/blob/main/docs/install.md)に従い、
`cargo-blaze`とそのエンジンを同じディレクトリに置いてPATHを通してください。

```sh
vp install
vp run blaze:status
vp run dev:blaze
```

`dev:blaze`はTauriのrunnerに`cargo-blaze`を指定します。フロントエンドの起動と
Rust変更時の再起動はTauriが担当します。通常の開発は`vp run tauri dev`で実行できます。
Live 画面と Live の command は v1.1 向けで、既定では無効です（Issue #114）。開発で使うときは`vp run tauri dev --features live`、
音も出すときは`--features steam-audio,live`を付けます。画面は Rust のこの指定に合わせて出ます。
`cargo blaze enable`によるユーザー全体のCargo設定変更は不要です。

Rustだけを操作する場合は、リポジトリのルートから次を使います。

```sh
vp run blaze:build
vp run blaze:check
vp run blaze:test
vp run blaze:status
vp run blaze:stop
```

各Rustコマンドは`src-tauri/Cargo.toml`を指定します。初回ビルドは依存関係のコンパイルや
ツールチェーンの準備に時間がかかります。`blaze:status`でデーモンの状態と
Cargoへのフォールバック理由を確認してください。インストール済みのバージョンによって
動作が異なり、コマンドが成功してもBlazeによる高速化が有効とは限りません。

Blazeのチェックだけで完了とせず、変更の最終確認には通常のCargoも使ってください。

```sh
cargo check --locked --workspace
cargo test --locked --workspace
```

配布用ビルドは従来どおり`vp run tauri build`を使います。

## GitHub Actions

プルリクエストと `main` / `master` への push で CI を実行します。フロントエンドと
Rust の変更を判定し、該当する検証とビルドを実行します。共通設定の変更や比較元を
取得できない場合は両方を検証します。フロントエンドのソースだけを変更した場合は
関連テストを実行し、ファイルの追加・削除や設定変更時は全テストを実行します。
依存関係と Rust のビルド結果（ルートの `target/`）はキャッシュされます。キャッシュの
キーには OS、arch、Rust ツールチェーン、ルートの `Cargo.lock`、ネイティブ SDK の版を含めます。
既存ファイルにフォーマット違反があるため、CI では lint と型チェックに加えて
ワークフローのフォーマットを確認します。全体の `vp check` は違反解消後に有効化できます。

Actions の「Package」を手動実行すると、Linux、macOS、Windows の配布物を
成果物として7日間保存します。macOS の配布物は資格情報があるときだけ署名と notarization をします
（[release/macos-package.md](release/macos-package.md)）。公開と配布先へのデプロイは設定していません。
GitHub Actions の参照はコミット SHA に固定し、Dependabot で更新を確認します。

### PR の差分と起動するジョブ

分類は `.github/scripts/classify-changes.sh` が行います。`cargo audit`、`pnpm audit`、
`actions-lock` は差分に関係なく毎回動きます。

| 変更内容 | frontend | rust | rust-unused-dependencies |
| --- | --- | --- | --- |
| Rust のみ（`src-tauri/**`、`crates/**`、`Cargo.toml`、`Cargo.lock`、`clippy.toml`、`rust-toolchain.toml`） | 省略 | 実行 | 実行 |
| フロントのみ（`src/**`、`public/**`） | 実行 | 省略 | 省略 |
| `src-tauri/tests/fixtures/ipc/**`、`crates/preset/presets/**`、`src-tauri/tauri*.json`、`src-tauri/*.plist` | 実行 | 実行 | 実行 |
| `fixtures/**` のみ | 省略 | 実行 | 実行 |
| 共通 workflow・設定（上記以外。例: `ci.yml`、`package.json`） | 実行 | 実行 | 実行 |
| docs のみ（`README.md`、`LICENSE`、`docs/**`） | 省略 | 省略 | 省略 |

`rust` ジョブは workspace 全体に対して `cargo fmt --all --check`、
`cargo clippy --locked --workspace --all-targets -- -D warnings`、
`cargo nextest run --locked --workspace --all-targets`、`cargo test --locked --workspace --doc` を実行し、
アプリの feature `live` を有効にした clippy とテストも実行します。実行前に `cargo metadata` で、
workspace のルート、`target/` の位置、`Cargo.lock` が 1 個であることを確認します。
SDK なしの core 検査（`rust`）と、本物の SDK を使う統合検査（`sdk-integration`。macOS arm64 と
Linux x64）は分けています。

`web-render` ジョブは、フロントエンドと Rust のどちらかの検査が動く変更で動きます。
`.github/scripts/web-render.sh` で Web 版の wasm と画面を作り、Chromium での変換をネイティブ版と比べ、
画面の操作と通信先を確かめます。差の最大はログに出すだけで、合否にしません。

ネイティブ SDK は固定した release asset を取得し、SHA-256 を照合します
（`.github/scripts/fetch-sdk-asset.sh`）。不一致のときは失敗し、別の版へは
フォールバックしません。配布物は `target/release/bundle/` に出力します
（`--target` を指定した場合は `target/<triple>/release/bundle/`）。

### Web 版のビルド

`vp run build:web` は、Tauri を使わない Web 版の画面を `dist-web/` に出力します。環境に頼む処理は
`src/platform/desktop.ts` にまとめてあり、このビルドでは `src/platform/web.ts` に差し替わります。
Tauri の API を画面から直接 import しないでください。手元で試すには、ビルドの後に wasm を `dist-web/wasm/` に
作り（ビルドは `dist-web/` を空にするので、この順にします）、`vp preview --outDir dist-web` で開きます。

変換の本体は `crates/web-render` で、`src/platform/web-render/` の Web Worker から呼びます。wasm は
`crates/web-render/build-wasm.sh` で作り、`vp run check:web-render` で Chromium の Worker での動作を
ネイティブ版と比べます。`vp run check:web-ui` は、画面の操作、保存した WAV、通信先を確かめます
（使い方は各ファイルの先頭）。`.github/scripts/web-render.sh <SDK>` は、これらをまとめて実行します。
HRTF ありの wasm と変換後の WAV には内蔵 HRTF が
含まれるので、リポジトリにも artifact にも置かないでください（Issue #203）。

対応ブラウザは人が確かめます。手順と記録は [release/web-browsers.md](release/web-browsers.md) にあります。

Web 用のビルドは、通信先を配信元だけにする Content Security Policy を HTML に入れます。Worker には
HTML の指定が効かないので、同じ内容の HTTP ヘッダを `dist-web/_headers` にも書きます（[配信の手順](release/web-site.md)）。

### コード品質

`vp run lint:biome` は TypeScript の静的検査を実行します。フォーマットは Vite+ に
任せ、Biome のフォーマッターは無効にしています。`vp run lint:fallow` は未使用コードや
依存関係を検査します。導入前からの検出結果は `.fallow-baseline.json` に記録しており、
解消した項目は確認のうえ基準から削除してください。新しい検出は CI を失敗させます。
`vp run lint:duplicates` はコードの重複も検査します。

Rust は `cargo fmt --all --check` と
`cargo clippy --locked --workspace --all-targets -- -D warnings`
で確認します。CI の `rust-deny`（`cargo deny`）は脆弱性、license、取得元を毎回および毎週確認します。
`cargo machete` は未使用の Rust 依存関係を検出します。
JavaScript の本番依存関係も `vp pm audit -- --prod` で監査します。

## vc-render（オフライン変換）

48kHz mono の WAV を、指定方向のバイノーラル WAV にします。実際の HRTF には Steam Audio SDK 4.8.1 が必要です。
デスクトップアプリのファイル変換も同じで、feature `steam-audio` を付けずにビルドしたアプリ（Linux と Windows の experimental の配布物を含む）の変換は `hrtf_unavailable` で失敗します。

```sh
cargo run -p audio-core --example generate_fixtures -- fixtures/audio
export STEAM_AUDIO_SDK_DIR=/path/to/steamaudio
export LD_LIBRARY_PATH="$STEAM_AUDIO_SDK_DIR/lib/linux-x64"
cargo run -p voice-compass-cli --features steam-audio --bin vc-render -- \
  render --input fixtures/audio/impulse_f32.wav --output out/right.wav \
  --azimuth 90 --elevation 0 --distance 1 --gain-db -6 --tail preserve
```

引数、SDK がない場合の確認方法、終了コード、音声例の測定値は [vc-render.md](vc-render.md) を参照。

## Rust workspace

ルートの `Cargo.toml` は Cargo の virtual workspace です。`Cargo.lock` と `target/` はルートにあります。
Tauri に依存しない `crates/audio-core` は `cargo test -p audio-core` で単独にテストできます。
全体は `cargo test --workspace` で確認します。構成と依存方向は [ARCHITECTURE.md](ARCHITECTURE.md) を参照。
