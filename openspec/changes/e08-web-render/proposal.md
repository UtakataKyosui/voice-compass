## Why

Issue #198（Epic E-08 Web 版）を詳細化する。アプリを入れずに、ブラウザで mono WAV を立体的な stereo WAV に変換できるようにする。変換はブラウザの中だけで行い、音声をサーバーに送らない。

根拠は #198 の「方針」と、試作の記録 `docs/spikes/steam-audio-wasm.md`（#199）。試作では Steam Audio 4.8.1 が Chromium の Web Worker で動き、ネイティブ版（Linux x86_64）との差は 5 条件で最大 1.8e-7 だった。

## 既に実装済みのもの（この change から除外）

- wasm の静的ライブラリをリンクする `crates/steam-audio-sys/build.rs` と、試作のビルドと比較（#199）
- 変換の処理 `convert`、位置と軌跡の検証、移動テンプレート、同梱 preset（E-01、E-02、E-04、E-05）

## What Changes

- ファイルのパスを使わず、読み取りと書き出しの口を受け取る変換を `crates/offline-render` と `crates/audio-io` に足す
- wasm の入口になる crate `crates/web-render` と、それを動かす Web Worker を作る
- 画面の Tauri に依存する部分を差し替えられるようにし、Tauri を含まない Web 用のビルドを作る
- Web 版の File 画面で、WAV の選択、位置と音の設定、変換、取消、試聴、保存をできるようにする
- CI で wasm をビルドし、ネイティブ版の出力と比べる
- 内蔵 HRTF の配布条件が確認できるまで公開しない規則を置く

## Capabilities

### New Capabilities
- `browser-render`: ブラウザの中での変換、取消、失敗、デスクトップ版との一致
- `web-render-ui`: Web 版の画面、ファイルの選択、試聴、保存、対応環境の表示
- `web-release`: 公開の条件、対応ブラウザの確認、著作権表示

### Modified Capabilities
なし。デスクトップ版の振る舞いは変えない。

## Impact

- 新しい crate `crates/web-render`（component `web_render`）。ルート `Cargo.toml` の members に足し、`Cargo.lock` が更新される
- `crates/audio-io`、`crates/offline-render`: 読み取りと書き出しの口を足す。既存の関数と vc-render の挙動は変えない
- `src/`（web_ui）: Tauri の呼び出しをまとめて差し替えられるようにする
- `.github/workflows/ci.yml`: wasm のビルドと比較
- Out of Scope: ブラウザでのリアルタイム処理、録音、OBS への送出、サーバー側での変換、preset のブラウザへの保存、公開の作業そのもの
