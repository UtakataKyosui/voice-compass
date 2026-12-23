//! DSP 処理時間のベンチマーク用の部品（Issue #22）。
//!
//! SDK に依存しない。統計（[`stats`]）、JSON の組み立て（[`json`]）、
//! `AudioProcessor` を回す計測ループ（[`harness`]）、時刻の整形（[`time`]）、実行した機械の
//! 情報の取得（[`env`]。ここだけは file と外部コマンドを読む）を持つ。
//! 実エンジンを使う実行ファイルは `examples/dsp_bench.rs`（feature `steam-audio`）。
//! ここの純関数と計測ループは、SDK なしの CI でも単体テストで検査する。
//! 性能の絶対値は CI の合否に使わない。

pub mod env;
pub mod harness;
pub mod json;
pub mod stats;
pub mod time;
