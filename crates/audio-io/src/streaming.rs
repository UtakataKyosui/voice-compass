//! 途中で失敗しても、書けた frame までを WAV にできる writer（ライブ録音用、Issue #95）。
//!
//! [`WavWriter`](crate::WavWriter) は一時ファイルに書き、失敗すると消す。録音は逆に、書けた分を
//! 残す必要がある。そこで sample を [`WavSink`] に直接書き、成功した分だけを数える。
//! [`StreamingWavWriter::finish`] はその長さに切り詰めて header を確定する。
//! 出力の形式は [`WavWriter`](crate::WavWriter) と同じ 48kHz stereo float32。

use std::fs;
use std::io::{self, Cursor, Seek, SeekFrom, Write};
use std::path::Path;

use tempfile::TempPath;

use crate::WavError;
use crate::writer::{BYTES_PER_FRAME, MAX_DATA_BYTES, map_error, stereo_float_spec};

/// 録音の書き込み先。通常はファイルで、試験では失敗や停止を起こすものに差し替える。
pub trait WavSink: Write + Seek + Send {
    /// 長さを `len` bytes にする。
    ///
    /// # Errors
    /// OS の失敗。
    fn truncate(&mut self, len: u64) -> io::Result<()>;

    /// 書いた内容を記憶装置まで届ける。
    ///
    /// # Errors
    /// OS の失敗。遅延して現れる容量不足を含む。
    fn sync(&mut self) -> io::Result<()>;
}

impl WavSink for fs::File {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.set_len(len)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

/// 呼び出し側が持つ書き込み先に書く。[`StreamingWavWriter::finish`] の後で中身を取り出せる。
impl<S: WavSink + ?Sized> WavSink for &mut S {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        (**self).truncate(len)
    }

    fn sync(&mut self) -> io::Result<()> {
        (**self).sync()
    }
}

/// data が空の header。末尾の 4 bytes が data chunk の大きさ。
fn empty_header() -> Result<Vec<u8>, WavError> {
    let mut header = Cursor::new(Vec::new());
    hound::WavWriter::new(&mut header, stereo_float_spec())
        .and_then(hound::WavWriter::finalize)
        .map_err(map_error)?;
    Ok(header.into_inner())
}

/// 逐次書き出しの writer。
pub struct StreamingWavWriter<S: WavSink> {
    sink: S,
    header: Vec<u8>,
    frames: u64,
    max_frames: u64,
    bytes: Vec<u8>,
}

impl<S: WavSink> std::fmt::Debug for StreamingWavWriter<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamingWavWriter")
            .field("frames", &self.frames)
            .field("max_frames", &self.max_frames)
            .finish_non_exhaustive()
    }
}

impl<S: WavSink> StreamingWavWriter<S> {
    /// 空の `sink` の先頭に header を書く。`max_data_bytes` は data chunk の上限で、
    /// RIFF の上限より大きい値は切り詰める。`finish` するまで header の大きさは 0 のまま。
    ///
    /// # Errors
    /// 書けない場合は `Io`。
    pub fn new(mut sink: S, max_data_bytes: u64) -> Result<Self, WavError> {
        let header = empty_header()?;
        sink.write_all(&header)?;
        Ok(Self {
            sink,
            header,
            frames: 0,
            max_frames: max_data_bytes.min(MAX_DATA_BYTES) / BYTES_PER_FRAME,
            bytes: Vec::new(),
        })
    }

    /// 書けた frames。
    #[must_use]
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// このファイルに書ける frames の上限。
    #[must_use]
    pub const fn max_frames(&self) -> u64 {
        self.max_frames
    }

    /// 合計 `frames` frames が上限に収まるかを、書く前に確かめる。
    ///
    /// # Errors
    /// 上限を超える場合は `TooLarge`。
    pub const fn ensure_capacity(&self, frames: u64) -> Result<(), WavError> {
        if frames > self.max_frames {
            Err(WavError::TooLarge {
                frames,
                max_frames: self.max_frames,
            })
        } else {
            Ok(())
        }
    }

    /// `[L, R]` の frame を末尾に足す。失敗した呼び出しの frame は数えない。
    /// 失敗した後は [`finish`](Self::finish) だけを呼ぶ。
    ///
    /// # Errors
    /// 上限を超える場合は何も書かず `TooLarge`、書けない場合は `Io`。
    pub fn append(&mut self, frames: &[[f32; 2]]) -> Result<(), WavError> {
        let added = u64::try_from(frames.len()).unwrap_or(u64::MAX);
        let total = self.frames.saturating_add(added);
        self.ensure_capacity(total)?;
        self.bytes.clear();
        self.bytes
            .extend(frames.iter().flatten().flat_map(|v| v.to_le_bytes()));
        self.sink.write_all(&self.bytes)?;
        self.frames = total;
        Ok(())
    }

    /// 書けた frames の長さに切り詰め、header を確定する。
    ///
    /// # Errors
    /// 切り詰め、書き直し、同期の失敗は `Io`。その場合、header は確定していない。
    pub fn finish(mut self) -> Result<(), WavError> {
        let header_len = u64::try_from(self.header.len()).unwrap_or(u64::MAX);
        let data_len = self.frames * BYTES_PER_FRAME;
        self.sink.truncate(header_len + data_len)?;
        // `max_frames` が RIFF の上限以内なので、どちらも 32bit に収まる。
        let size = |value: u64| u32::try_from(value).map_err(io::Error::other);
        let riff = size(header_len - 8 + data_len)?.to_le_bytes();
        let data = size(data_len)?.to_le_bytes();
        self.sink.seek(SeekFrom::Start(4))?;
        self.sink.write_all(&riff)?;
        self.sink.seek(SeekFrom::Start(header_len - 4))?;
        self.sink.write_all(&data)?;
        self.sink.flush()?;
        self.sink.sync()?;
        Ok(())
    }
}

/// `from` を `to` へ移す。`to` が既にあれば置き換えずに失敗する。失敗しても `from` は残る。
///
/// # Errors
/// `to` があるときは `AlreadyExists`、ほかは OS の失敗。
pub fn rename_without_clobber(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = TempPath::try_from_path(from)?;
    // 失敗したときに `TempPath` の drop が録音を消さないようにする。
    source.disable_cleanup(true);
    source.persist_noclobber(to).map_err(|e| e.error)
}
