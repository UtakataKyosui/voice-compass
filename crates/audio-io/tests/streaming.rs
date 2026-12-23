//! 逐次書き出しの writer（Issue #95）。

use std::fs::File;

use audio_io::{StreamingWavWriter, WavError, WavWriter, WriteOptions, rename_without_clobber};
use tempfile::TempDir;

#[test]
fn the_output_is_byte_identical_to_the_offline_writer() {
    let dir = TempDir::new().expect("tempdir");
    let (left, right) = ([0.0, 0.25, -0.5], [1.0, -0.25, 0.5]);
    let offline = dir.path().join("offline.wav");
    let mut writer = WavWriter::create(&offline, WriteOptions::default()).expect("作れる");
    writer.write(&left, &right).expect("書ける");
    writer.finalize().expect("確定できる");

    let streamed = dir.path().join("streamed.wav");
    let file = File::create_new(&streamed).expect("作れる");
    let mut writer = StreamingWavWriter::new(file, u64::MAX).expect("作れる");
    let frames: Vec<[f32; 2]> = left.iter().zip(right).map(|(&l, r)| [l, r]).collect();
    writer.append(&frames[..1]).expect("書ける");
    writer.append(&frames[1..]).expect("書ける");
    writer.finish().expect("確定できる");

    let read = |path| std::fs::read(path).expect("読める");
    assert_eq!(read(streamed), read(offline), "同じ形式");
}

#[test]
fn an_append_over_the_limit_writes_nothing() {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("a.wav");
    let file = File::create_new(&path).expect("作れる");
    let mut writer = StreamingWavWriter::new(file, 2 * 8).expect("作れる");
    writer.append(&[[0.5, 0.5]]).expect("上限内");
    let error = writer.append(&[[0.5, 0.5]; 2]).expect_err("上限超え");
    assert!(matches!(error, WavError::TooLarge { .. }), "{error}");
    assert_eq!(writer.frames(), 1, "数えない");
    writer.finish().expect("確定できる");
    assert_eq!(
        std::fs::metadata(&path).expect("ある").len(),
        68 + 8,
        "長さ"
    );
}

#[test]
fn renaming_never_replaces_and_keeps_the_source_on_failure() {
    let dir = TempDir::new().expect("tempdir");
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::write(&from, b"recording").expect("書ける");
    std::fs::write(&to, b"keep").expect("書ける");
    let error = rename_without_clobber(&from, &to).expect_err("既にある");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists, "原因");
    assert_eq!(std::fs::read(&from).expect("残る"), b"recording", "元");
    assert_eq!(std::fs::read(&to).expect("残る"), b"keep", "先");
    std::fs::remove_file(&to).expect("消せる");
    rename_without_clobber(&from, &to).expect("移せる");
    assert_eq!(std::fs::read(&to).expect("ある"), b"recording", "移動");
    assert!(!from.exists(), "元は消える");
}
