//! Steam Audio 4.8.1 の binaural effect を使う `AudioProcessor`（feature `steam-audio`）。
//!
//! - [`ffi`]: C API を呼ぶ唯一の unsafe module。SDK のハンドルと buffer の所有権を持つ。
//! - [`processor`]: 契約（状態遷移、検査、L/T、flush）を実装する safe な層。unsafe を含まない。
//!
//! 設定は 48 kHz、内蔵 HRTF、100% wet、直接音のみ、HRTF 補間は nearest で固定する
//! （理由は `ffi.rs` の `HRTF_INTERPOLATION`）。
//! block ごとに effect を作り直さない。

mod ffi;
mod processor;

pub use processor::{MAX_BLOCK_FRAMES, MIN_BLOCK_FRAMES, SteamAudioProcessor};
