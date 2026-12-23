//! WAV ファイルのオフライン変換（e05-desktop-ui の D10、Issue #91）。
//!
//! `vc-render` とデスクトップアプリが同じ変換を使う。CLI の引数、レポート、GUI は知らない。
//! 変換ループ（[`convert`]）と、ファイルからファイルへの 1 回の変換（[`job`]）を持つ。
//! [`job::render_file_observed`] は進捗を通知し、処理 block の境界で取消を受け付ける。

pub mod convert;
pub mod engine;
pub mod job;
pub mod output;
pub mod positions;
mod sidecar;
#[cfg(not(feature = "steam-audio"))]
mod test_pan;
