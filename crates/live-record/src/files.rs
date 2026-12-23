//! 録音のファイル名と、書き込み先の作成。

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use audio_io::{Overwrite, WavSink};

use crate::RecordError;

/// 書込中のファイルを作る口。
pub trait Storage: Send + 'static {
    /// 書き込み先の型。
    type Sink: WavSink + 'static;

    /// `path` を新しく作る。既にあれば `AlreadyExists` で失敗し、中身を変えない。
    ///
    /// # Errors
    /// OS の失敗。
    fn create_new(&mut self, path: &Path) -> io::Result<Self::Sink>;
}

/// 通常のファイル。
#[derive(Debug, Clone, Copy, Default)]
pub struct FileStorage;

impl Storage for FileStorage {
    type Sink = File;

    fn create_new(&mut self, path: &Path) -> io::Result<File> {
        OpenOptions::new().write(true).create_new(true).open(path)
    }
}

/// 目的の名前で確定するときの扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetRule {
    /// 先にあるファイルは置き換えない。
    Keep,
    /// 開始の時点であった出力先を置き換える。
    Replace,
}

const PART: &str = ".part.wav";
const PARTIAL: &str = ".partial.wav";
const WAV: &str = ".wav";

/// 出力先から作る名前。
#[derive(Debug, Clone)]
pub(crate) struct Names {
    directory: PathBuf,
    stem: OsString,
    target: PathBuf,
}

/// 1 本分の 3 つの名前。
#[derive(Debug, Clone)]
pub(crate) struct Segment {
    pub(crate) target: PathBuf,
    pub(crate) part: PathBuf,
    pub(crate) partial: PathBuf,
}

impl Names {
    pub(crate) fn new(target: &Path) -> Result<Self, RecordError> {
        let invalid = || RecordError::InvalidPath(target.to_path_buf());
        let is_wav = target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
        let stem = target.file_stem().filter(|_| is_wav).ok_or_else(invalid)?;
        let directory = match target.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        Ok(Self {
            directory: directory.to_path_buf(),
            stem: stem.to_os_string(),
            target: target.to_path_buf(),
        })
    }

    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    /// `number` 本目（1 始まり）の名前。1 本目は指定名、2 本目から `_002`。
    pub(crate) fn segment(&self, number: u32) -> Segment {
        let mut stem = self.stem.clone();
        if number > 1 {
            stem.push(format!("_{number:03}"));
        }
        let with = |suffix: &str| {
            let mut name = stem.clone();
            name.push(suffix);
            self.directory.join(name)
        };
        Segment {
            target: if number > 1 {
                with(WAV)
            } else {
                self.target.clone()
            },
            part: with(PART),
            partial: with(PARTIAL),
        }
    }

    /// この録音が使いうる名前のファイルがあれば拒否する。1 時間後の分割で初めて衝突しない
    /// ように、連番も始める前に調べる。
    ///
    /// [`Overwrite::Replace`] のときは出力先だけを許し、[`TargetRule::Replace`] を返す。
    /// 出力先がなければ [`TargetRule::Keep`] で、録音中にできたファイルは置き換えない。
    pub(crate) fn check_unused(&self, overwrite: Overwrite) -> Result<TargetRule, RecordError> {
        let first = self.segment(1);
        let mut rule = TargetRule::Keep;
        // 壊れた symlink も「ある」に数えるため、link をたどらない。
        if let Ok(metadata) = fs::symlink_metadata(&first.target) {
            if overwrite == Overwrite::Deny || metadata.is_dir() {
                return Err(RecordError::OutputExists(first.target));
            }
            rule = TargetRule::Replace;
        }
        for path in [first.part, first.partial] {
            if fs::symlink_metadata(&path).is_ok() {
                return Err(RecordError::OutputExists(path));
            }
        }
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            if self.is_numbered(&entry.file_name()) {
                return Err(RecordError::OutputExists(entry.path()));
            }
        }
        Ok(rule)
    }

    /// `<stem>_<3 桁以上の数字>` の `.wav`、`.part.wav`、`.partial.wav`。
    fn is_numbered(&self, name: &OsStr) -> bool {
        let Some(rest) = name
            .as_encoded_bytes()
            .strip_prefix(self.stem.as_encoded_bytes())
            .and_then(|rest| rest.strip_prefix(b"_"))
        else {
            return false;
        };
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let suffix = &rest[digits..];
        digits >= 3 && [WAV, PART, PARTIAL].iter().any(|s| suffix == s.as_bytes())
    }
}
