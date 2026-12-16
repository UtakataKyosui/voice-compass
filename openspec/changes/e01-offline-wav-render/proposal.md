## Why

Issue #8（Epic E-01 オフライン WAV のバイノーラル変換 v0.1）を詳細化する。E-00（#7）で `audio-core` の `AudioProcessor` 契約と `spatial-dsp` の HRTF PoC ができた。これを使い、48kHz モノラル WAV を任意方向に定位した 2ch float32 WAV として保存する CLI を作る。DSP コアはファイル IO と GUI に依存させず、次の E-02（#9）と E-03（#10）で再利用する。

根拠は #8 本文の「実装仕様・決定事項（2026-10-28）」節を最優先とする。

## What Changes

- `crates/audio-io` を追加する。hound で 48kHz/1ch の PCM16 と float32 の WAV をストリーミングで読み、2ch float32 WAV を一時ファイル経由で書く
- 固定ブロック（1024 frames）でファイルを分割し、末尾の padding と HRTF tail を flush するレンダリング処理を追加する
- `crates/voice-compass-cli`（バイナリ名 `vc-render`）を追加し、`render` サブコマンド、終了コード、stdout の JSON レポートを提供する
- 出力ゲイン（既定 -6dB、-60〜0dB）と最終段のサンプルピーク制限（±0.891251、-1dBFS）を入れ、制限したサンプル数を報告する
- 回帰テスト（境界長、不正入力、60 分ストリーミング、独立 header 検査）を CI で動かす
- README/docs に v0.1 の使用手順と音声例を記載する

## Capabilities

### New Capabilities
- `wav-io`: WAV 入力の検証とストリーミング読み出し、2ch float32 WAV の安全な書き出し
- `offline-render`: ブロック分割、tail 処理、ゲインとピーク制限、`vc-render` CLI の引数・終了コード・レポート

### Modified Capabilities
なし（`audio-core` の `AudioProcessor` 契約はそのまま使う）

## Impact

- 新しい crate: `crates/audio-io`、`crates/voice-compass-cli`。ルート `Cargo.toml` の members と default-members に足す
- 新しい依存: `hound`（WAV）。CLI 引数解析の crate は design で決める
- `Cargo.lock` が更新される
- CI（`.github/workflows/ci.yml`）の Rust job に新 crate のテストが入る
- Out of Scope: MP3、多チャンネル混合、複数マイクの空間復元、ライブ入力、Tauri UI、自動リサンプリング、`--trajectory`（#9）
