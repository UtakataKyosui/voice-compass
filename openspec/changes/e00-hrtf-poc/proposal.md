## Why

Epic #7（E-00 技術検証・開発基盤 PoC）では、Apple Silicon macOS 上で mono f32 PCM を stereo のバイノーラル音声に変換できるかを確かめ、Gate A の判定（Go / Conditional Go / No-Go）を ADR に残す。2026-12-15 時点で #7 と #15〜#22 はすべて open、関連 PR もない。調査の詳細は `research.md` にまとめた。

## What Changes

- ルートに Cargo virtual workspace を作り、`src-tauri` と `crates/audio-core` を members にする（#15）
- CI と package.yml を workspace 前提に移す（#16）
- PCM/DSP パイプライン仕様を `docs/AUDIO_PIPELINE.md` に文書化する（#17）
- Steam Audio 4.8.1 の arm64 spike を行う（#18、最大2開発日）
- 代替 HRTF（事前変換した HRIR を使う Rust FIR）との比較 ADR を書く（#20）
- Rust HRTF 最小 PoC、fixtures、DSP ベンチマークを作る（#19、#21、#22）

## Capabilities

### New Capabilities
- `audio-core`: Tauri に依存しない DSP 基盤（PCM 契約、HRTF レンダリング、ベンチマーク）

### Modified Capabilities
なし

## Impact

- `src-tauri/Cargo.lock` と `src-tauri/target` はルートに移るため、`.github/workflows/ci.yml` と `package.yml` のパス修正が必要
- Steam Audio を採用する場合は FFI（unsafe）を `steam-audio-sys` に閉じ込める
- Out of Scope: 実用 CLI/WAV 変換の本実装、ライブマイク処理、GUI、OBS 配信
