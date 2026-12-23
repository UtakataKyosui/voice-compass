//! ライブ録音（e06-record-routing の live-record、Issue #95）。
//!
//! DSP worker は [`RecordProducer::push`] で録音専用の bounded SPSC に積むだけで、WAV は writer
//! thread が書く。`push` は確保、ロック、待ち、IO をしない。録音は `push` した最初の frame を
//! 0 frame とする 48kHz stereo float32（L/R interleaved）になる。
//!
//! ファイル名は、書込中が `<name>.part.wav`、停止して確定すると `<name>.wav`、失敗して確定すると
//! `<name>.partial.wav`。[`SPLIT_FRAMES`] を超えると `<name>_002.wav` … に分ける。
//! 既存のファイルは既定で置き換えない。[`RecordOptions::overwrite`] を指定すると、開始の時点で
//! あった出力先だけを、録音全体が失敗なく確定した後に置き換える。それまで元のファイルは変えない。
//!
//! # 停止
//!
//! [`Recording::stop`] は書き切って確定するまで待つ。待てない場所（ライブ経路の制御の周回など）
//! では [`Recording::stopper`] で指示だけを出す。
//!
//! # 呼び出し側の約束
//!
//! - monitor mute の前、master/limiter の後の信号を渡す。
//! - [`RecordProducer`] は、破棄するときに確保を解放しうる。callback や DSP worker で drop せず、
//!   制御側へ返して drop する。

mod files;
mod queue;
mod report;
mod writer;

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

pub use audio_io::Overwrite;
pub use files::{FileStorage, Storage};
pub use queue::{PushOutcome, RecordProducer};
pub use report::{FailureCause, FileState, RecordError, RecordReport, SavedFile};
pub use writer::{RecordStopper, Recording};

/// queue の容量（stereo frames）。48kHz で 2 秒。
pub const QUEUE_CAPACITY_FRAMES: usize = 96_000;

/// 1 ファイルの長さの上限（frames）。48kHz で 60 分。
pub const SPLIT_FRAMES: u64 = 60 * 60 * 48_000;

/// 録音の設定。
#[derive(Debug, Clone)]
pub struct RecordOptions {
    /// 出力先。拡張子は `.wav`。
    pub path: PathBuf,
    /// 1 ファイルの長さの上限（frames）。
    pub split_frames: NonZeroU64,
    /// queue の容量（frames）。
    pub queue_frames: NonZeroUsize,
    /// 1 ファイルの data chunk の上限（bytes）。RIFF の上限より大きい値は切り詰める。
    pub max_data_bytes: u64,
    /// 開始の時点で出力先にあるファイルの扱い。`.part.wav`、`.partial.wav`、連番の名前の
    /// ファイルは、指定にかかわらず置き換えない。
    pub overwrite: Overwrite,
}

impl RecordOptions {
    /// 仕様どおりの上限（60 分、96,000 frames の queue）。
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            split_frames: NonZeroU64::new(SPLIT_FRAMES).unwrap_or(NonZeroU64::MAX),
            queue_frames: NonZeroUsize::new(QUEUE_CAPACITY_FRAMES).unwrap_or(NonZeroUsize::MIN),
            max_data_bytes: u64::MAX,
            overwrite: Overwrite::Deny,
        }
    }
}

/// 録音を始める。返した [`RecordProducer`] を DSP worker に渡す。
///
/// # Errors
/// [`RecordError`]。失敗した場合はファイルを作らない。
pub fn start(options: &RecordOptions) -> Result<(RecordProducer, Recording), RecordError> {
    writer::start(options, FileStorage)
}

/// [`start`] と同じ。書き込み先を `storage` で作る（試験で失敗や停止を起こすため）。
///
/// # Errors
/// [`start`] と同じ。
pub fn start_with<S: Storage>(
    options: &RecordOptions,
    storage: S,
) -> Result<(RecordProducer, Recording), RecordError> {
    writer::start(options, storage)
}
