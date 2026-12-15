# Epic #7 調査メモ（2026-12-15）

SubAgent による GitHub Issue（#7、#15〜#22）とローカルのコードベースの調査結果。技術メモのうち「未検証」とした項目は原典で確認すること。

## 状況

- #7 と #15〜#22 はすべて open で、コメントはない。各 Issue の「実装仕様・決定事項（2026-10-28）」が確定仕様になっている。チェックボックスは全て未チェック。
- 紐づく PR はない（既存 PR は CI・依存更新・設定関連のみ。Dependabot の #2〜#4 が open）。
- 第一選択は Steam Audio C API v4.8.1、次点はライセンスを確認した HRIR を使う Rust FIR。左右パンを HRTF の代わりにすることは認めない。

## サブ Issue

| # | 要点 | 進捗 | 残作業 |
|---|---|---|---|
| #15 workspace | virtual workspace（resolver=3、edition 2024）。members は `src-tauri`、`crates/audio-core`。lock と target はルート。crate 名 `voice-compass`、lib 名 `voice_compass_lib` は維持 | 未着手 | workspace 作成、lock 移動、CI の最小修正、`docs/ARCHITECTURE.md` |
| #16 CI | 変更検知に `crates/**`、ルート Cargo.*、`fixtures/**` を追加。`--workspace` で fmt/check/clippy/test。SDK ジョブは macOS arm64 で分離し、asset は SHA-256 で照合 | 未着手（ci.yml は `src-tauri/Cargo.lock` と `--manifest-path` 前提） | #15 の後 |
| #17 PCM 仕様 | 48kHz、f32、内部 planar。prepare/process/flush/reset。block は offline 1024、live 256。latency L と tail T の契約、エラー6種 | Issue 本文でほぼ確定 | `docs/AUDIO_PIPELINE.md` |
| #18 Steam Audio arm64 | `libphonon.dylib` を `file`/`lipo` で確認。arm64 がなければソースビルド。無音・インパルス → 2ch → tail → 解放 の smoke | 未着手 | Apple Silicon 実機が必要 |
| #19 Rust PoC | `crates/spatial-dsp`（safe API）と必要なら `steam-audio-sys`。正面・左・右の3点、bilinear 補間。mock のみは不合格 | 未着手 | #15/#17/#18/#20 待ち |
| #20 比較 ADR | A（Steam Audio）と B（HRIR FIR）のみ比較。データの利用条件が確認できなければ B も No-Go | 未着手 | `docs/adr/0001-hrtf-engine.md` |
| #21 fixtures | Rust generator と JSON manifest で silence・impulse・1kHz sine・seed 付き noise と境界長を生成。WAV は .gitignore | 未着手 | generator、manifest、README、licenses |
| #22 ベンチ | `crates/spatial-dsp/examples/dsp_bench.rs`。p50/p95/p99、RTF、headroom。live は 256 frames で p99 が予算の50%以下 | 未着手 | #19/#21 待ち |

## コードベースの現状

- Rust は `src-tauri/` の単一 crate のみ。workspace、`crates/`、`fixtures/`、`docs/` はない。
- `.github/workflows/ci.yml` は ubuntu-latest のみ。`package.yml` は 3 OS matrix で成果物パスが `src-tauri/target/release/bundle/`。移行時に両方を直す。

## 技術メモ（未検証）

- Steam Audio: v4.6.0 の release に Apple Silicon 対応の記載があるとされる（#18）。C API の `libphonon.dylib` に arm64 スライスがあるかは未確認で、#18 の最初の確認項目。ライセンスは Apache-2.0 と記憶しているが、同梱 third-party の notice は個別確認が要る。
- HRIR データ: MIT KEMAR（明示的なライセンス文の確認が要る）、CIPIC（独自条件、再配布に条件の可能性）、SADIE II（Apache-2.0 とされる）、ARI（CC BY-SA）。SOFA は形式であって許諾ではない。

## リスク

1. #18 は Apple Silicon 実機がないと判定できない（CI の macos-latest は arm64 だが聴感確認は手元）。
2. workspace 移行で CI と package.yml のパスを壊す。
3. B 方式で HRIR の再配布条件が成り立たなければ Gate A は No-Go。
4. live 性能（256 frames、p99 ≤ 予算の50%）は未知。

## 推奨する着手順

1. #15、#17（文書化）、#21 を並行（実機不要）
2. #16 で CI を workspace 対応
3. 実機で #18（最大2日）、並行して #20 の骨子と HRIR ライセンス調査
4. #18 の結果で #20 を確定し #19 に着手
5. #22 で測定し、Gate A 判定を ADR に記録
