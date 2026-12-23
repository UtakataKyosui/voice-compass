//! ASMR 向けの共通 DSP chain（e04-asmr-dsp、Issue #11）。
//!
//! [`Chain`] は処理順序を固定した [`audio_core::AudioProcessor`] で、ファイル変換とライブ処理が
//! 同じ実装を使う。File IO、GUI、CLI には依存しない。

mod chain;
mod eq;
mod gain;
mod limiter;
mod reverb;

pub use chain::{Chain, ChainSettings};
pub use eq::{EqSettings, MAX_EQ_DB, MIN_EQ_DB};
pub use gain::{GainDb, MAX_GAIN_DB, MIN_GAIN_DB, SMOOTHING_FRAMES};
pub use limiter::LOOKAHEAD_FRAMES;
pub use reverb::{MAX_REVERB_WET, REVERB_TAIL_FRAMES, ReverbWet};
