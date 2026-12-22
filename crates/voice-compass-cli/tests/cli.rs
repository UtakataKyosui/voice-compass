//! `vc-render` の受け入れ条件（Issue #46）。
//!
//! SDK のないビルドでも走るように `--allow-test-engine` を付ける。HRTF を含むビルドでは、
//! この指定は結果に影響しない。

use std::path::Path;
use std::process::{Command, Output};

use audio_core::fixtures::{encode_wav_f32, impulse};
use tempfile::TempDir;

fn vc_render(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vc-render"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("起動できる")
}

fn input_dir() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    std::fs::write(
        dir.path().join("in.wav"),
        encode_wav_f32(&impulse(48_000)).expect("encode"),
    )
    .expect("書ける");
    dir
}

#[test]
fn render_writes_the_output_and_reports_seven_keys() {
    let dir = input_dir();
    // README のコマンド例と同じ引数。
    let output = vc_render(
        dir.path(),
        &[
            "render",
            "--input",
            "in.wav",
            "--output",
            "out/right.wav",
            "--azimuth",
            "90",
            "--elevation",
            "0",
            "--distance",
            "1",
            "--gain-db",
            "-6",
            "--tail",
            "preserve",
            "--allow-test-engine",
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let report: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout は JSON 1 つ");
    let mut keys: Vec<&String> = report.as_object().expect("object").keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "engine",
            "input_frames",
            "limited_samples",
            "output_frames",
            "peak",
            "tail_frames",
            "version"
        ],
        "7 つのキー"
    );
    assert_eq!(report["input_frames"], 48_000, "入力長");
    assert_eq!(report["version"], env!("CARGO_PKG_VERSION"), "版");
    assert!(dir.path().join("out/right.wav").is_file(), "出力がある");
    let is_test = report["engine"] == "test-pan-not-hrtf";
    assert_eq!(
        stderr.contains("警告"),
        is_test,
        "代替なら警告する: {stderr}"
    );
}

#[test]
fn failures_exit_non_zero_with_a_reason_on_stderr() {
    let dir = input_dir();
    for (args, code) in [
        (&["render", "--input", "in.wav"][..], 2),
        (
            &["render", "--input", "no.wav", "--output", "out.wav"][..],
            3,
        ),
    ] {
        let output = vc_render(dir.path(), args);
        assert_eq!(output.status.code(), Some(code), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}: stdout は空");
        assert!(!output.stderr.is_empty(), "{args:?}: 理由を書く");
    }
    assert!(!dir.path().join("out.wav").exists(), "出力を作らない");
}

#[test]
fn help_exits_zero() {
    let dir = TempDir::new().expect("tempdir");
    let output = vc_render(dir.path(), &["--help"]);
    assert_eq!(output.status.code(), Some(0), "help");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("vc-render render"),
        "使い方"
    );
}
