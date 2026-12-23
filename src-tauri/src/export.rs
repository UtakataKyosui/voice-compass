//! 画面で作った軌跡の書き出し（Issue #113）。一時ファイルに書いてから rename する。

use std::io::{self, Write as _};
use std::path::Path;

use audio_io::Overwrite;
use tempfile::NamedTempFile;

use crate::error::{ErrorCode, IpcError};

fn io_error(error: &io::Error) -> IpcError {
    IpcError::new(
        ErrorCode::IoFailed,
        format!("軌跡を書き出せません: {error}"),
    )
}

/// `json` を `path` に書く。内容は呼び出し側が検証する。
///
/// # Errors
/// [`Overwrite::Deny`] で `path` が既にある場合は `output_exists`、書けない場合は `io_failed`。
pub fn write_trajectory(path: &Path, json: &str, overwrite: Overwrite) -> Result<(), IpcError> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = NamedTempFile::new_in(directory).map_err(|error| io_error(&error))?;
    file.write_all(json.as_bytes())
        .and_then(|()| file.as_file().sync_all())
        .map_err(|error| io_error(&error))?;
    let written = match overwrite {
        Overwrite::Replace => file.persist(path),
        Overwrite::Deny => file.persist_noclobber(path),
    };
    written.map(drop).map_err(|error| {
        if error.error.kind() == io::ErrorKind::AlreadyExists {
            IpcError::new(
                ErrorCode::OutputExists,
                "保存先が既にあります。置き換える場合は上書きを指定してください",
            )
        } else {
            io_error(&error.error)
        }
    })
}
