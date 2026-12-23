//! 出力の WAV に添えるファイル（位置ログと軌跡の写し）の書き出し（Issue #58）。
//!
//! 同じディレクトリの一時ファイルに書き、[`Staged::publish`] で出力先に置く。[`Published`] は
//! [`Published::keep`] を呼ばずに捨てると元に戻すので、後の手順が失敗しても途中のファイルを
//! 残さず、置き換える前の内容も失わない。

use std::fs::{self, File};
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};

use audio_io::Overwrite;
use tempfile::{Builder, NamedTempFile, TempPath};

fn directory(target: &Path) -> &Path {
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn temp_in(directory: &Path) -> io::Result<NamedTempFile> {
    let mut builder = Builder::new();
    builder.prefix(".vc-render-").suffix(".tmp");
    // tempfile の既定は 0600 なので、通常のファイルと同じく umask に従わせる。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    builder.tempfile_in(directory)
}

/// まだ出力先に置いていないファイル。捨てると一時ファイルは消える。
#[derive(Debug)]
pub(crate) struct Staged {
    writer: BufWriter<File>,
    temp: TempPath,
    target: PathBuf,
}

impl Staged {
    /// `target` と同じディレクトリに一時ファイルを作る。ディレクトリがなければ作る。
    pub(crate) fn create(target: &Path) -> io::Result<Self> {
        let directory = directory(target);
        fs::create_dir_all(directory)?;
        let (file, temp) = temp_in(directory)?.into_parts();
        Ok(Self {
            writer: BufWriter::new(file),
            temp,
            target: target.to_path_buf(),
        })
    }

    /// 出力先。
    pub(crate) fn target(&self) -> &Path {
        &self.target
    }

    /// 内容の書き込み先。
    pub(crate) fn writer(&mut self) -> &mut BufWriter<File> {
        &mut self.writer
    }

    /// 出力先に置く。`Overwrite::Deny` で出力先があれば `AlreadyExists`。
    pub(crate) fn publish(mut self, overwrite: Overwrite) -> io::Result<Published> {
        self.writer.flush()?;
        self.writer.get_ref().sync_all()?;
        // 置き換える場合は、元のファイルを別名に退避してから置く。
        let exists = fs::symlink_metadata(&self.target).is_ok();
        let backup = if exists && overwrite == Overwrite::Replace {
            let backup = temp_in(directory(&self.target))?.into_temp_path();
            fs::rename(&self.target, &backup)?;
            Some(backup)
        } else {
            None
        };
        match self.temp.persist_noclobber(&self.target) {
            Ok(()) => Ok(Published {
                target: self.target,
                backup,
                kept: false,
            }),
            Err(error) => {
                if let Some(backup) = backup {
                    fs::rename(&backup, &self.target)?;
                }
                Err(error.error)
            }
        }
    }
}

/// 出力先に置いたファイル。[`Published::keep`] を呼ばなければ、drop で元に戻す。
#[derive(Debug)]
pub(crate) struct Published {
    target: PathBuf,
    /// 置き換える前のファイル。
    backup: Option<TempPath>,
    kept: bool,
}

impl Published {
    /// 置いたファイルを残す。退避した元のファイルは消える。
    pub(crate) fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Published {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        // 失敗の後始末なので、ここで起きた失敗は呼び出し元の失敗に重ねて報告しない。
        match &self.backup {
            Some(backup) => drop(fs::rename(backup, &self.target)),
            None => drop(fs::remove_file(&self.target)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use audio_io::Overwrite;
    use tempfile::TempDir;

    use super::Staged;

    fn staged(dir: &TempDir, name: &str, content: &[u8]) -> Staged {
        let mut staged = Staged::create(&dir.path().join(name)).expect("作れる");
        staged.writer().write_all(content).expect("書ける");
        staged
    }

    fn files(dir: &TempDir) -> Vec<(String, Vec<u8>)> {
        let mut files: Vec<_> = std::fs::read_dir(dir.path())
            .expect("読める")
            .map(|entry| {
                let entry = entry.expect("entry");
                let name = entry.file_name().to_string_lossy().into_owned();
                (name, std::fs::read(entry.path()).expect("読める"))
            })
            .collect();
        files.sort();
        files
    }

    #[test]
    fn a_published_file_that_is_not_kept_is_rolled_back() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join("old"), b"before").expect("書ける");
        let replaced = staged(&dir, "old", b"after")
            .publish(Overwrite::Replace)
            .expect("置ける");
        let created = staged(&dir, "new", b"after")
            .publish(Overwrite::Deny)
            .expect("置ける");
        drop((replaced, created));
        assert_eq!(
            files(&dir),
            [("old".to_owned(), b"before".to_vec())],
            "元に戻る"
        );
    }

    #[test]
    fn kept_files_stay_and_leave_no_temporary_file() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join("old"), b"before").expect("書ける");
        staged(&dir, "old", b"after")
            .publish(Overwrite::Replace)
            .expect("置ける")
            .keep();
        assert_eq!(
            files(&dir),
            [("old".to_owned(), b"after".to_vec())],
            "新しい内容だけ"
        );
    }

    #[test]
    fn an_existing_file_is_not_replaced_without_permission() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join("old"), b"before").expect("書ける");
        let error = staged(&dir, "old", b"after")
            .publish(Overwrite::Deny)
            .expect_err("拒否する");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists, "理由");
        drop(staged(&dir, "unused", b"x"));
        assert_eq!(
            files(&dir),
            [("old".to_owned(), b"before".to_vec())],
            "変わらない"
        );
    }
}
