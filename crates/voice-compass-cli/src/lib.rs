//! `vc-render` のオフライン変換（e01-offline-wav-render、Issue #8）。
//!
//! 変換ループ（[`convert`]）は CLI の引数やレポートを知らない。`crates/offline-render` への
//! 切り出し（Issue #91）のときに、そのまま移せるようにしている。

pub mod convert;
pub mod engine;
pub mod job;
pub mod output;
pub mod positions;
mod sidecar;
#[cfg(not(feature = "steam-audio"))]
mod test_pan;
