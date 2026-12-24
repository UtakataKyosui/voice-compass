# アーキテクチャ

## 構成（#15 時点）

```text
voice-compass/
├── Cargo.toml          # Cargo の virtual workspace（resolver = "3"、edition 2024）
├── Cargo.lock          # workspace 全体で 1 つ。commit する
├── clippy.toml         # workspace 共通の clippy 設定
├── target/             # 全 crate のビルド成果物（git 管理外）
├── crates/
│   ├── audio-core/     # Tauri や音声 I/O に依存しない音声処理のコア
│   ├── audio-io/       # WAV の読み書き
│   ├── effects/        # 共通 DSP chain と ASMR 向けの effect
│   ├── live-audio/     # cpal を使うリアルタイム音声経路（Linux では libasound2-dev が要る）
│   ├── live-capture/   # live-audio の出力を live-record の録音へつなぐ
│   ├── live-record/    # ライブの処理結果の WAV 録音（bounded SPSC と writer thread）
│   ├── offline-render/ # WAV のオフライン変換（vc-render とアプリが共有）
│   ├── preset/         # ASMR preset の schema と検証
│   ├── spatial-dsp/    # 空間化 DSP
│   ├── steam-audio-sys/ # Steam Audio の FFI
│   ├── trajectory/     # 音源の軌跡 JSON の検証と補間
│   ├── voice-compass-cli/ # vc-render（オフライン変換の CLI）
│   └── web-render/     # ブラウザの Web Worker で動く変換（wasm）
├── src-tauri/          # Tauri アプリ（package: voice-compass、lib: voice_compass_lib）
├── src/                # React フロントエンド
├── package.json        # vp run build / vp run tauri dev / blaze:* などのスクリプト
├── pnpm-workspace.yaml
└── vite.config.ts
```

フロントエンドは Vite+（`vp`）でビルドし、`dist/` を Tauri が `src-tauri/tauri.conf.json` の
`frontendDist` から読み込む。Tauri の起動は `vp run tauri dev`、パッケージは `vp run tauri build`。

## crate の責務と依存方向

| crate | 責務 | 依存してよいもの |
| --- | --- | --- |
| `audio-core` | 純粋な音声処理（数値計算、データ型） | 標準ライブラリと純 Rust の小さな crate だけ |
| `audio-io` | hound による WAV の読み書き | 音声処理の crate には依存しない |
| `effects` | 順序を固定した共通 DSP chain（gain、EQ、reverb、limiter、guard） | `audio-core` |
| `live-record` | ライブの処理結果の録音（DSP worker からの bounded SPSC、writer thread、分割、`.part`/`.partial`） | `audio-io`、`ringbuf`（`live-audio` には依存しない） |
| `live-capture` | ライブ経路の出力の受け口と録音の組み合わせ、停止と Faulted での録音の確定 | `audio-core`、`live-audio`、`live-record` |
| `preset` | ASMR preset の JSON の読み書きと検証（File IO はしない） | `audio-core`、`effects`、`trajectory` |
| `offline-render` | WAV のオフライン変換（変換ループ、位置ログ、進捗の通知と取消） | `audio-core`、`audio-io`、`effects`、`spatial-dsp`、`trajectory` |
| `spatial-dsp` | 空間化 DSP | `audio-core`、`steam-audio-sys`（feature） |
| `steam-audio-sys` | SDK のバインディング | なし |
| `trajectory` | 軌跡 JSON schema v1 の読み込み、検証、補間 | `audio-core`、serde、serde_json |
| `voice-compass-cli` | `vc-render` の引数とレポート | `offline-render`、`audio-core`、`audio-io` |
| `voice-compass`（`src-tauri`） | Tauri アプリ、UI との橋渡し | 上記すべて。`live-capture` と `live-record` は feature `live` のときだけ |

依存は `src-tauri` / `voice-compass-cli` → `audio-io` / `spatial-dsp` → `audio-core` の一方向とする。
`audio-core` は Tauri、cpal、hound、各種 SDK に依存しない。これにより `cargo test -p audio-core` は
Tauri のシステムライブラリ（webkit2gtk など）も Tauri ランタイムも無い環境で動く。

未実装の crate は空のまま追加しない。必要になった Issue で members に足す。

## デスクトップシェルと UI の境界

UI（`src/`）は Tauri の command と event だけで Rust を呼ぶ。引数の型は `src-tauri/src/dto.rs`、エラーの code は `src-tauri/src/error.rs` にある。

| 種類 | 常に使える | feature `live` のときだけ |
| --- | --- | --- |
| command | `app_features`、`list_devices`、`get_diagnostics`、`start_render`、`cancel_render`、`reveal_output`、`export_trajectory`、`list_presets`、`save_preset`、`delete_preset` | `start_live`、`stop_live`、`set_parameters`、`set_live_muted`、`start_recording`、`stop_recording` |
| event | `render_progress` | `engine_state`、`engine_error`、`levels`、`recording_state` |

録音は Live の制御 thread が `live_capture::Recorder` を持って行う。`start_recording` は録音先と上書きの指定を `live_record::RecordOptions` にして始め、`stop_recording` は停止を指示するだけで待たない。`recording_state` は開始で `recording`、確定の後に `finished`（ファイルごとの状態、保存できた frames、失敗の原因）を 1 回ずつ送る。

## workspace の決定事項

- `default-members` は `audio-core`。ルートで素の `cargo test` を打つと速いコアだけを検査する。
  全体の検査は `--workspace` を明示する（CI も同様）。
- edition、lint（`[workspace.lints]`）、release profile はルートで共有する。各 crate は
  `edition.workspace = true` と `[lints] workspace = true` を書く。
- `Cargo.lock` と `target/` はルートに 1 つ。旧 `src-tauri/Cargo.lock` は `git mv` で移し、
  依存のバージョンは変えていない。
- `--manifest-path src-tauri/Cargo.toml` を使う既存コマンド（Blaze の `blaze:*` スクリプト、
  `cargo machete src-tauri` など）はそのまま動く。Cargo が親ディレクトリの workspace を見つけるため、
  lockfile と target はルートのものが使われる。

## 移行で変えた箇所

- `.github/workflows/ci.yml`：キャッシュのパスとキーをルートの `target/` と `Cargo.lock` に変更。
  変更検知に `crates/*`、ルートの `Cargo.toml` / `Cargo.lock` / `clippy.toml` を追加。
  fmt / clippy / test を `--all` / `--workspace` にした。本格的な検査範囲の拡張は #16。
- `.github/workflows/package.yml`：キャッシュと成果物のパスを `target/release/bundle/` に変更。
- `cargo audit --file Cargo.lock`。
- `.gitignore` にルートの `/target/` を追加した。
