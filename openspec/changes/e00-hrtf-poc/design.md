# Design

## Context

現状と動機は proposal.md と research.md を参照。Rust は `src-tauri` の単一 crate だけで、CI と package.yml は `src-tauri/Cargo.lock` と `src-tauri/target` を前提にしている。HRTF エンジンは未決定で、Steam Audio が Apple Silicon で動くかは実機でしか確かめられない。

## Goals / Non-Goals

**Goals:**
- HRTF エンジンを差し替えても、audio-core の契約（specs/audio-core/spec.md）が変わらない構成にする
- 既存の Tauri アプリと CI を壊さずに workspace に移る
- Gate A の判定に必要なログと数値を、再現できる形で残す

**Non-Goals:**
- 品質の作り込み（ASMR 調整、補間方式の比較）
- macOS arm64 以外での SDK 動作保証

## Decisions

### Cargo virtual workspace をルートに置く
members は `src-tauri`、`crates/audio-core`、`crates/spatial-dsp`、必要なら `crates/steam-audio-sys`。lock と target はルートに一本化し、default-members は audio-core 系にする。
- 代替: `src-tauri` を workspace ルートにする案。Tauri の設定と DSP が混ざり、Tauri なしでテストできなくなるため採らない。
- crate 名 `voice-compass` と lib 名 `voice_compass_lib` は維持し、フロントエンドとバンドル設定への影響をなくす。

### crate の分割
- `audio-core`: PCM 型、処理 trait（prepare/process/flush/reset）、エラー型。外部依存なし。
- `spatial-dsp`: trait の実装（Steam Audio 版か FIR 版）とベンチ。safe な API だけを公開する。
- `steam-audio-sys`: Steam Audio C API の FFI。unsafe はここに閉じる。
- 代替: 1 crate にまとめる案。FFI の unsafe が core に漏れるため採らない。

### HRTF エンジンの選び方
第一選択は Steam Audio 4.8.1。#18 で arm64 の初期化・インパルス・tail・解放が確認できなければ、ライセンスを確認した HRIR をビルド前に固定データへ変換し、Rust の FIR で畳み込む。どちらも `spatial-dsp` の実装を差し替えるだけで済むようにする。両方成立しなければ Gate A は No-Go とし、左右パンでは代用しない。

### 内部表現
DSP 内部は planar（ch ごとの連続バッファ）で持つ。Steam Audio の API と FIR の実装がどちらも ch 単位で扱いやすいため。入出力の境界で interleaved との変換が要る場合は audio-core 側で行う。

### SDK の取得
Steam Audio はリポジトリに入れず、固定した release asset を取得して SHA-256 で照合する。SDK を使うジョブは macOS arm64 runner に分け、`uname -m` で arm64 を確認する。通常の CI（ubuntu）は SDK なしで audio-core と FIR 経路だけをテストする。

### fixtures
WAV はコミットせず、Rust の generator と JSON manifest（種類・長さ・seed）から生成する。テストとベンチは manifest の SHA-256 と照合する。

### 実 SDK の統合検査（実装時の判断（要レビュー））
`sdk-integration` job を `macos-15`（arm64）と `ubuntu-latest`（x86_64）で動かし、Rust の差分があるときだけ実行する。smoke は `crates/steam-audio-sys/smoke/`、まとめて実行するのは `.github/scripts/sdk-integration.sh` とする。job の失敗は他の Rust の検査と同じく失敗として扱い、性能の値は合否に使わない。機械判定は smoke とテストの合否だけで、Go / No-Go は人が判断する。
- 代替: runner の成功を Go とする案。仮想環境は基準実機ではなく、署名と主観評価も確かめないので採らない。
- 代替: 失敗を無視する（`continue-on-error`）案。壊れても気づけないので採らない。
- 代替: `macos-14` を使う案。GitHub の runner image が 2026-11-02 に廃止されたので使えない。

## Risks / Trade-offs

- [Steam Audio の C API 配布物に arm64 スライスがない] → ソースビルドを試し、2 開発日で打ち切って FIR 方式に切り替える
- [workspace 移行で CI と package.yml のパスが壊れる] → #15 の PR に最小限の CI 修正を含め、#16 で拡張する。package.yml の成果物パスは `target/release/bundle/` に直す
- [HRIR データの再配布条件が成り立たない] → 原典のライセンス文を ADR に引用できないデータは使わない。成り立たなければ No-Go と記録する
- [live の性能が予算を超える] → offline が成立すれば Conditional Go とし、性能課題を v0.1 の前提条件として残す
- [Steam Audio の FFI で未定義動作] → unsafe を `steam-audio-sys` に閉じ、解放漏れを smoke テストで確認する

## Migration Plan

1. ルートに workspace を作り、`src-tauri/Cargo.lock` をルートへ移す（`git mv`）
2. ci.yml の cache キー、`--manifest-path`、audit の lock パスをルート基準に直す
3. package.yml の成果物パスを `target/release/bundle/` に直す
4. `vp run tauri dev` と CI 一式が通ることを確認する

ロールバックはこの PR を revert すればよい。lock の内容は変えないため依存は変わらない。

## Open Questions

- Steam Audio の C API 配布物に arm64 スライスがあるか（#18 で確認）
- 採用する HRIR データセット（SADIE II、MIT KEMAR など）とそのライセンス文（#20 で確認）
