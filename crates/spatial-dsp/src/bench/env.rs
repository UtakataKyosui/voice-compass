//! 計測の記録に書く、実行した機械の情報。Linux と macOS で読む。
//!
//! 取得できないときは理由を返す。呼び出し側は空欄にせず、理由を記録する。計測区間の外で呼ぶ。

use std::process::Command;

/// コマンドを実行して、標準出力の前後の空白を除いたものを返す。
///
/// # Errors
/// 実行できないか、失敗の終了コードのとき。
pub fn run_command(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program} を実行できない: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} が失敗: {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// file の内容の前後の空白を除いたもの。
///
/// # Errors
/// 読めないとき。
pub fn read_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_owned())
        .map_err(|e| format!("{path} を読めない: {e}"))
}

/// 取得方法を実装していない OS の理由。
#[must_use]
pub fn unsupported_os() -> String {
    format!("この OS（{}）の取得方法は未実装", std::env::consts::OS)
}

/// CPU の型番。
///
/// # Errors
/// 取得できないとき。
pub fn cpu_model() -> Result<String, String> {
    match std::env::consts::OS {
        "linux" => read_file("/proc/cpuinfo")?
            .lines()
            .find_map(|l| {
                let (key, value) = l.split_once(':')?;
                matches!(key.trim(), "model name" | "Model" | "Hardware")
                    .then(|| value.trim().to_owned())
            })
            .ok_or_else(|| "/proc/cpuinfo に model name がない".to_owned()),
        "macos" => run_command("sysctl", &["-n", "machdep.cpu.brand_string"]),
        _ => Err(unsupported_os()),
    }
}

/// 物理メモリの量（KiB）。
///
/// # Errors
/// 取得できないとき。
pub fn ram_total_kib() -> Result<u64, String> {
    match std::env::consts::OS {
        "linux" => read_file("/proc/meminfo")?
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))
            .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
            .ok_or_else(|| "/proc/meminfo に MemTotal がない".to_owned()),
        "macos" => run_command("sysctl", &["-n", "hw.memsize"])?
            .parse::<u64>()
            .map(|bytes| bytes / 1024)
            .map_err(|e| format!("hw.memsize: {e}")),
        _ => Err(unsupported_os()),
    }
}

/// OS の名前と版。
///
/// # Errors
/// 取得できないとき。
pub fn os_description() -> Result<String, String> {
    match std::env::consts::OS {
        "linux" => read_file("/etc/os-release")?
            .lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map(|v| v.trim_matches('"').to_owned())
            .ok_or_else(|| "/etc/os-release に PRETTY_NAME がない".to_owned()),
        "macos" => run_command("sw_vers", &["-productVersion"]).map(|v| format!("macOS {v}")),
        _ => Err(unsupported_os()),
    }
}

/// 作業 tree の commit。未 commit の変更があれば末尾に `（未 commit の変更あり）` を付ける。
///
/// # Errors
/// git の作業 tree でないか、git を実行できないとき。
pub fn commit() -> Result<String, String> {
    let head = run_command("git", &["rev-parse", "HEAD"])?;
    let dirty = !run_command("git", &["status", "--porcelain"])?.is_empty();
    Ok(if dirty {
        format!("{head}（未 commit の変更あり）")
    } else {
        head
    })
}
