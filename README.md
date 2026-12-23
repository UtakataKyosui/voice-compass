# Tauri + React + Typescript

This template should help get you started developing with Tauri, React and Typescript in Vite.

## Recommended IDE Setup

- [VS Code](https://code.visualstudio.com/) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)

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
成果物として7日間保存します。署名、公開、配布先へのデプロイは設定していません。
GitHub Actions の参照はコミット SHA に固定し、Dependabot で更新を確認します。

### PR の差分と起動するジョブ

分類は `.github/scripts/classify-changes.sh` が行います。`cargo audit`、`pnpm audit`、
`actions-lock` は差分に関係なく毎回動きます。

| 変更内容 | frontend | rust | rust-unused-dependencies |
| --- | --- | --- | --- |
| Rust のみ（`src-tauri/**`、`crates/**`、`Cargo.toml`、`Cargo.lock`、`clippy.toml`、`rust-toolchain.toml`） | 省略 | 実行 | 実行 |
| フロントのみ（`src/**`、`public/**`） | 実行 | 省略 | 省略 |
| `src-tauri/tests/fixtures/ipc/**`、`src-tauri/tauri*.json`、`src-tauri/*.plist` | 実行 | 実行 | 実行 |
| `fixtures/**` のみ | 省略 | 実行 | 実行 |
| 共通 workflow・設定（上記以外。例: `ci.yml`、`package.json`） | 実行 | 実行 | 実行 |
| docs のみ（`README.md`、`LICENSE`、`docs/**`） | 省略 | 省略 | 省略 |

`rust` ジョブは workspace 全体に対して `cargo fmt --all --check`、
`cargo check --locked --workspace`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、
`cargo test --locked --workspace` を実行します。実行前に `cargo metadata` で、
workspace のルート、`target/` の位置、`Cargo.lock` が 1 個であることを確認します。
SDK なしの core 検査と、macOS arm64 の SDK 統合検査は分けます。後者は native backend を
追加する PR（#19）で別 job として足します。

ネイティブ SDK は固定した release asset を取得し、SHA-256 を照合します
（`.github/scripts/fetch-sdk-asset.sh`）。不一致のときは失敗し、別の版へは
フォールバックしません。配布物は `target/release/bundle/` に出力します
（`--target` を指定した場合は `target/<triple>/release/bundle/`）。

### コード品質

`vp run lint:biome` は TypeScript の静的検査を実行します。フォーマットは Vite+ に
任せ、Biome のフォーマッターは無効にしています。`vp run lint:fallow` は未使用コードや
依存関係を検査します。導入前からの検出結果は `.fallow-baseline.json` に記録しており、
解消した項目は確認のうえ基準から削除してください。新しい検出は CI を失敗させます。
`vp run lint:duplicates` はコードの重複も検査します。

Rust は `cargo fmt --all --check` と
`cargo clippy --locked --workspace --all-targets -- -D warnings`
で確認します。CI の `cargo-audit` はロックファイルの脆弱性を毎回および毎週確認し、
保守終了などの警告も表示します。`cargo-machete` は未使用の Rust 依存関係を検出します。
既存の未使用依存 `serde` と `serde_json` は一時的に対象外にしています。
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

引数、SDK がない場合の確認方法、終了コード、音声例の測定値は [docs/vc-render.md](docs/vc-render.md) を参照。

## Rust workspace

ルートの `Cargo.toml` は Cargo の virtual workspace です。`Cargo.lock` と `target/` はルートにあります。
Tauri に依存しない `crates/audio-core` は `cargo test -p audio-core` で単独にテストできます。
全体は `cargo test --workspace` で確認します。構成と依存方向は [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) を参照。
