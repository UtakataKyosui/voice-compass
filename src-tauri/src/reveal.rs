//! 書き出した WAV を Finder で表示する（Issue #115）。
//!
//! 表示するパスは、完了した変換ジョブから Rust が引く。UI からパスは受け取らない。

use std::path::Path;
use std::process::Command;

use crate::error::{ErrorCode, IpcError};

/// Finder で `path` を選んだ状態にする。`path` は絶対パスを渡す（`-` で始まる値を
/// option と解釈させない）。
///
/// # Errors
/// macOS 以外は `not_supported`、Finder を呼べない場合は `io_failed`。
pub fn in_finder(path: &Path) -> Result<(), IpcError> {
    if !cfg!(target_os = "macos") {
        return Err(IpcError::new(
            ErrorCode::NotSupported,
            "Finder での表示は macOS でだけ使えます",
        ));
    }
    let failed = |reason: String| {
        IpcError::new(
            ErrorCode::IoFailed,
            format!("Finder で表示できません: {reason}"),
        )
    };
    let status = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .status()
        .map_err(|error| failed(error.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(failed(status.to_string()))
    }
}
