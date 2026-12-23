//! 48 kHz の WAV をストリーミングで読み書きする（e01-offline-wav-render の wav-io、Issue #8）。
//!
//! DSP には依存しない。入力は mono の PCM16 か float32 だけを受け付ける。

mod error;
mod reader;
mod streaming;
mod writer;

pub use error::{WavError, WavErrorKind};
pub use reader::{InputFormat, WavReader};
pub use streaming::{StreamingWavWriter, WavSink, rename_without_clobber};
pub use writer::{Overwrite, WavWriter, WriteOptions, same_file};

/// 対応する唯一のサンプルレート（Hz）。
pub const SAMPLE_RATE_HZ: u32 = 48_000;
