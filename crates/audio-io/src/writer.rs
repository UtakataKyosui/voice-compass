//! 48 kHz stereo float32 WAV の書き出しと、安全な出力の置き換え（Issue #43）。
//!
//! 出力先と同じディレクトリの一時ファイルに書き、[`WavWriter::finalize`] が成功してから
//! rename する。`finalize` せずに破棄すると一時ファイルは消え、既存の出力は変わらない。
//! process が強制終了された場合は一時ファイルが残るが、既存の出力は変わらない。

use std::fs;
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use tempfile::{Builder, NamedTempFile};

use crate::{SAMPLE_RATE_HZ, WavError};

/// 出力の 1 frame の大きさ（stereo float32）。
pub(crate) const BYTES_PER_FRAME: u64 = 8;
/// data chunk の大きさの上限。RIFF の 32bit の大きさから、header の 60 バイトを引いた値。
pub(crate) const MAX_DATA_BYTES: u64 = 0xFFFF_FFFF - 60;

/// 出力先にファイルがあるときの扱い。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Overwrite {
    /// 拒否する。
    #[default]
    Deny,
    /// 成功したときだけ置き換える。
    Replace,
}

/// 書き出しの設定。
#[derive(Debug, Clone, Copy)]
pub struct WriteOptions<'a> {
    /// 入力のパス。出力と同じファイルなら拒否する。
    pub input: Option<&'a Path>,
    /// 既存の出力の扱い。
    pub overwrite: Overwrite,
    /// data chunk の上限（bytes）。RIFF の上限より大きい値は切り詰める。
    pub max_data_bytes: u64,
}

impl Default for WriteOptions<'_> {
    fn default() -> Self {
        Self {
            input: None,
            overwrite: Overwrite::Deny,
            max_data_bytes: MAX_DATA_BYTES,
        }
    }
}

/// 出力の形式。
pub(crate) const fn stereo_float_spec() -> hound::WavSpec {
    hound::WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE_HZ,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    }
}

/// 出力 WAV の writer。
pub struct WavWriter {
    // 先に drop して、hound の後始末を一時ファイルの削除より前に済ませる。
    inner: hound::WavWriter<BufWriter<fs::File>>,
    temp: NamedTempFile,
    output: PathBuf,
    overwrite: Overwrite,
    max_frames: u64,
    frames: u64,
}

impl std::fmt::Debug for WavWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavWriter")
            .field("output", &self.output)
            .field("frames", &self.frames)
            .finish_non_exhaustive()
    }
}

pub(crate) fn map_error(error: hound::Error) -> WavError {
    match error {
        hound::Error::IoError(error) => WavError::Io(error),
        other => WavError::Io(io::Error::other(other)),
    }
}

/// 2 つのパスが同じファイルを指すか（symlink と hard link を含む）。どちらかが存在しなければ
/// 同じではない。
#[must_use]
pub fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(canonical_a), Ok(canonical_b)) = (fs::canonicalize(a), fs::canonicalize(b)) else {
        return false;
    };
    if canonical_a == canonical_b {
        return true;
    }
    same_inode(a, b)
}

/// hard link は正規化したパスが違うので、device と inode で比べる。
#[cfg(unix)]
fn same_inode(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// 標準ライブラリの file index は安定版で使えないので、`same-file` で volume と file index を
/// 比べる。どちらかを開けなければ同じではない。
#[cfg(not(unix))]
fn same_inode(a: &Path, b: &Path) -> bool {
    ::same_file::is_same_file(a, b).unwrap_or(false)
}

fn create_temp(directory: &Path) -> io::Result<NamedTempFile> {
    let mut builder = Builder::new();
    builder.prefix(".vc-render-").suffix(".wav.tmp");
    // tempfile の既定は 0600 なので、通常のファイルと同じく umask に従わせる。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    builder.tempfile_in(directory)
}

impl WavWriter {
    /// 親ディレクトリがなければ作り、出力先を検査して、一時ファイルを作る。
    ///
    /// # Errors
    /// 入力と同じファイルは `SamePath`、`Overwrite::Deny` で出力先が既にあるときは
    /// `OutputExists`。作れない場合は `Io`。
    pub fn create(output: &Path, options: WriteOptions<'_>) -> Result<Self, WavError> {
        // `missing/../in.wav` は親を作ってから初めて解決できるので、検査より先に作る。
        // 検査で拒否しても、作ったディレクトリは残す。
        let directory = match output.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        fs::create_dir_all(directory)?;
        if options.input.is_some_and(|input| same_file(input, output)) {
            return Err(WavError::SamePath);
        }
        // 壊れた symlink も「ある」に数えるため、link をたどらない。
        if fs::symlink_metadata(output).is_ok() {
            if output.is_dir() {
                return Err(WavError::Io(io::Error::from(io::ErrorKind::IsADirectory)));
            }
            if options.overwrite == Overwrite::Deny {
                return Err(WavError::OutputExists);
            }
        }
        let temp = create_temp(directory)?;
        let spec = stereo_float_spec();
        let file = temp.as_file().try_clone()?;
        let inner = hound::WavWriter::new(BufWriter::new(file), spec).map_err(map_error)?;
        Ok(Self {
            inner,
            temp,
            output: output.to_path_buf(),
            overwrite: options.overwrite,
            max_frames: options.max_data_bytes.min(MAX_DATA_BYTES) / BYTES_PER_FRAME,
            frames: 0,
        })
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

    /// planar の左右を interleaved にして書く。
    ///
    /// # Errors
    /// 左右の長さが違う場合は `LengthMismatch`、上限を超える場合は `TooLarge`、
    /// 書けない場合は `Io`。
    pub fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), WavError> {
        if left.len() != right.len() {
            return Err(WavError::LengthMismatch);
        }
        let added = u64::try_from(left.len()).unwrap_or(u64::MAX);
        let total = self.frames.saturating_add(added);
        self.ensure_capacity(total)?;
        for (&l, &r) in left.iter().zip(right) {
            self.inner.write_sample(l).map_err(map_error)?;
            self.inner.write_sample(r).map_err(map_error)?;
        }
        self.frames = total;
        Ok(())
    }

    /// header を確定して、出力先へ rename する。
    ///
    /// # Errors
    /// 書き込みや rename の失敗は `Io`。処理中に出力先が作られ、`Overwrite::Deny` の場合は
    /// `OutputExists`。失敗した場合は一時ファイルを消し、出力先を変えない。
    pub fn finalize(self) -> Result<(), WavError> {
        let Self {
            inner,
            temp,
            output,
            overwrite,
            ..
        } = self;
        inner.finalize().map_err(map_error)?;
        temp.as_file().sync_all()?;
        let persisted = match overwrite {
            Overwrite::Deny => temp.persist_noclobber(&output),
            Overwrite::Replace => temp.persist(&output),
        };
        match persisted {
            Ok(_) => Ok(()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                Err(WavError::OutputExists)
            }
            Err(error) => Err(WavError::Io(error.error)),
        }
    }
}
