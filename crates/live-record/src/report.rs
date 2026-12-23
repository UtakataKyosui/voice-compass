//! 録音の結果と失敗の型。表示は呼び出し側（Issue #100）が組み立てる。

use std::fmt;
use std::io;
use std::path::PathBuf;

use audio_io::WavError;

/// 録音を始められない理由。
#[derive(Debug)]
pub enum RecordError {
    /// 出力先の拡張子が `.wav` でないか、ファイル名がない。
    InvalidPath(PathBuf),
    /// 出力先か、この録音が使う名前（`.part`、`.partial`、連番）のファイルが既にある。
    OutputExists(PathBuf),
    /// 書き込む権限がない。
    PermissionDenied(io::Error),
    /// ほかの失敗。
    Io(io::Error),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => {
                write!(
                    f,
                    "録音先には .wav のファイル名を指定してください: {}",
                    path.display()
                )
            }
            Self::OutputExists(path) => {
                write!(f, "録音先に既にファイルがあります: {}", path.display())
            }
            Self::PermissionDenied(error) => write!(f, "録音先に書き込めません: {error}"),
            Self::Io(error) => write!(f, "録音を始められません: {error}"),
        }
    }
}

impl std::error::Error for RecordError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::PermissionDenied(error) | Self::Io(error) => Some(error),
            Self::InvalidPath(_) | Self::OutputExists(_) => None,
        }
    }
}

impl From<io::Error> for RecordError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::PermissionDenied {
            Self::PermissionDenied(error)
        } else {
            Self::Io(error)
        }
    }
}

/// 録音が途中で失敗した原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCause {
    /// queue が満杯になった。
    QueueOverrun,
    /// ディスクが満杯。
    DiskFull,
    /// 書き込む権限がない。
    PermissionDenied,
    /// ライブ経路の異常（切断など）で止められた（[`crate::RecordStopper::interrupt`]）。
    /// 異常の内容は呼び出し側がライブ経路から得る。
    Interrupted,
    /// 分割先や確定先に、録音中に別のファイルができた。
    OutputExists,
    /// ほかの読み書きの失敗。
    Io(io::ErrorKind),
    /// writer thread が異常終了した。保存の状態は分からない。
    WriterPanicked,
}

impl From<&io::Error> for FailureCause {
    fn from(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::DiskFull,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            io::ErrorKind::AlreadyExists => Self::OutputExists,
            kind => Self::Io(kind),
        }
    }
}

impl From<&WavError> for FailureCause {
    fn from(error: &WavError) -> Self {
        match error {
            WavError::Io(error) => Self::from(error),
            _ => Self::Io(io::ErrorKind::Other),
        }
    }
}

/// 残ったファイルの状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileState {
    /// 確定して目的の名前になった。
    Complete,
    /// 録音が失敗したが header は確定した。`.partial.wav`（名前を変えられなければ `.part.wav`）。
    Partial,
    /// header を確定できなかった。`.part.wav` のままで、読める保証はない。
    Unfinalized,
}

/// 残った 1 つのファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedFile {
    /// 実際に残っている path。
    pub path: PathBuf,
    /// 書けた frames。`Unfinalized` では header に反映されていない。
    pub frames: u64,
    /// 状態。
    pub state: FileState,
}

/// 録音の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordReport {
    /// 録音の順。
    pub files: Vec<SavedFile>,
    /// 失敗していれば、最初の原因。
    pub failure: Option<FailureCause>,
}

impl RecordReport {
    /// header を確定できたファイルの frames の合計。
    #[must_use]
    pub fn saved_frames(&self) -> u64 {
        self.files
            .iter()
            .filter(|file| file.state != FileState::Unfinalized)
            .map(|file| file.frames)
            .sum()
    }
}
