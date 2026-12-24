//! WAV エンコーダと安全な出力置き換えの受け入れ条件（Issue #43、wav-io）。

use std::path::Path;

use audio_io::{Overwrite, WavError, WavErrorKind, WavWriter, WriteOptions};
use tempfile::TempDir;

/// hound を使わずに読んだ WAV の内容。
struct Parsed {
    format_tag: u16,
    sub_format: u16,
    channels: u16,
    sample_rate: u32,
    bits: u16,
    samples: Vec<f32>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().expect("2 bytes"))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

fn length(value: u32) -> usize {
    usize::try_from(value).expect("usize に収まる")
}

/// RIFF の chunk をたどる独立した reader。大きさの矛盾は失敗にする。
fn parse(path: &Path) -> Parsed {
    let bytes = std::fs::read(path).expect("読める");
    assert_eq!(&bytes[0..4], b"RIFF", "RIFF");
    assert_eq!(length(u32_at(&bytes, 4)), bytes.len() - 8, "RIFF の大きさ");
    assert_eq!(&bytes[8..12], b"WAVE", "WAVE");
    let mut at = 12;
    let mut fmt = None;
    while at < bytes.len() {
        let id = &bytes[at..at + 4];
        let size = length(u32_at(&bytes, at + 4));
        let body = &bytes[at + 8..at + 8 + size];
        if id == b"fmt " {
            fmt = Some(body.to_vec());
        } else if id == b"data" {
            assert_eq!(at + 8 + size, bytes.len(), "data の大きさ");
            let fmt = fmt.expect("fmt が data より前");
            let format_tag = u16_at(&fmt, 0);
            return Parsed {
                format_tag,
                sub_format: if format_tag == 0xFFFE {
                    u16_at(&fmt, 24)
                } else {
                    format_tag
                },
                channels: u16_at(&fmt, 2),
                sample_rate: u32_at(&fmt, 4),
                bits: u16_at(&fmt, 14),
                samples: body
                    .as_chunks()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect(),
            };
        }
        at += 8 + size + size % 2;
    }
    panic!("data がない");
}

fn replace() -> WriteOptions<'static> {
    WriteOptions {
        overwrite: Overwrite::Replace,
        ..WriteOptions::default()
    }
}

fn entries(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .expect("読める")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn write_two_frames(path: &Path, options: WriteOptions<'_>) -> Result<(), WavError> {
    let mut writer = WavWriter::create(path, options)?;
    writer.write(&[0.1, 0.2], &[-0.1, -0.2])?;
    writer.finalize()
}

#[test]
fn output_is_48k_stereo_float32_interleaved() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    let mut writer = WavWriter::create(&out, WriteOptions::default()).expect("作れる");
    writer.write(&[0.1, 0.2], &[-0.1, -0.2]).expect("書ける");
    writer.write(&[0.3], &[-0.3]).expect("書ける");
    writer.finalize().expect("finalize");

    let wav = parse(&out);
    assert_eq!(
        (
            wav.format_tag,
            wav.sub_format,
            wav.channels,
            wav.sample_rate,
            wav.bits
        ),
        // WAVE_FORMAT_EXTENSIBLE で、SubFormat が IEEE float。
        (0xFFFE, 3, 2, 48_000, 32),
        "header"
    );
    let got: Vec<u32> = wav.samples.iter().map(|v| v.to_bits()).collect();
    let expected = [0.1_f32, -0.1, 0.2, -0.2, 0.3, -0.3].map(f32::to_bits);
    assert_eq!(got, expected, "L, R の順");
    assert_eq!(entries(&dir), ["out.wav"], "一時ファイルは残らない");
}

#[test]
fn missing_parent_directory_is_created() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("a/b/out.wav");
    write_two_frames(&out, WriteOptions::default()).expect("書ける");
    assert_eq!(parse(&out).samples.len(), 4, "2 frames");
}

#[test]
fn existing_output_is_refused_without_overwrite() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    std::fs::write(&out, b"keep").expect("書ける");
    let error = write_two_frames(&out, WriteOptions::default()).expect_err("拒否する");
    assert!(matches!(error, WavError::OutputExists), "{error:?}");
    assert_eq!(error.kind(), WavErrorKind::Input, "使い方の誤り");
    assert_eq!(std::fs::read(&out).expect("読める"), b"keep", "内容は不変");
    assert_eq!(entries(&dir), ["out.wav"], "一時ファイルは残らない");
}

#[test]
fn existing_output_is_replaced_with_overwrite() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    std::fs::write(&out, b"old").expect("書ける");
    write_two_frames(&out, replace()).expect("置き換える");
    assert_eq!(parse(&out).samples.len(), 4, "新しい内容");
}

#[test]
fn output_created_during_processing_is_not_clobbered() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    let writer = WavWriter::create(&out, WriteOptions::default()).expect("作れる");
    std::fs::write(&out, b"keep").expect("書ける");
    let error = writer.finalize().expect_err("置き換えない");
    assert!(matches!(error, WavError::OutputExists), "{error:?}");
    assert_eq!(std::fs::read(&out).expect("読める"), b"keep", "内容は不変");
    assert_eq!(entries(&dir), ["out.wav"], "一時ファイルは残らない");
}

#[test]
fn abandoned_write_keeps_the_existing_output_and_removes_the_temporary_file() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    std::fs::write(&out, b"keep").expect("書ける");
    let mut writer = WavWriter::create(&out, replace()).expect("作れる");
    writer.write(&[0.5; 4096], &[0.5; 4096]).expect("書ける");
    assert_eq!(
        entries(&dir).len(),
        2,
        "同じディレクトリに一時ファイルがある"
    );
    drop(writer);
    assert_eq!(std::fs::read(&out).expect("読める"), b"keep", "内容は不変");
    assert_eq!(entries(&dir), ["out.wav"], "一時ファイルは残らない");
}

#[test]
fn same_path_is_refused_even_with_overwrite() {
    let dir = TempDir::new().expect("tempdir");
    let input = dir.path().join("in.wav");
    std::fs::write(&input, b"keep").expect("書ける");
    std::fs::create_dir(dir.path().join("sub")).expect("作れる");
    let hard_link = dir.path().join("hard.wav");
    std::fs::hard_link(&input, &hard_link).expect("hard link");
    let aliases = [
        input.clone(),
        dir.path().join("sub/../in.wav"),
        hard_link,
        #[cfg(unix)]
        {
            let symlink = dir.path().join("symlink.wav");
            std::os::unix::fs::symlink(&input, &symlink).expect("symlink");
            symlink
        },
    ];
    let before = entries(&dir);
    for alias in aliases {
        let options = WriteOptions {
            input: Some(&input),
            ..replace()
        };
        let error = WavWriter::create(&alias, options).expect_err("拒否する");
        assert!(matches!(error, WavError::SamePath), "{alias:?}: {error:?}");
        assert_eq!(error.kind(), WavErrorKind::Input, "使い方の誤り");
    }
    assert_eq!(
        std::fs::read(&input).expect("読める"),
        b"keep",
        "入力は不変"
    );
    assert_eq!(entries(&dir), before, "何も作らない");
}

/// 親ディレクトリを作ると初めて解決できるパス（`missing/..`）でも、作った後の実体で判定する（#43）。
#[test]
fn same_path_through_a_missing_directory_is_refused() {
    let dir = TempDir::new().expect("tempdir");
    let input = dir.path().join("in.wav");
    std::fs::write(&input, b"keep").expect("書ける");
    let alias = dir.path().join("missing/../in.wav");
    let options = WriteOptions {
        input: Some(&input),
        ..replace()
    };

    let result = write_two_frames(&alias, options);

    assert_eq!(
        std::fs::read(&input).expect("読める"),
        b"keep",
        "入力は不変"
    );
    let error = result.expect_err("拒否する");
    assert!(matches!(error, WavError::SamePath), "{error:?}");
    assert!(
        !entries(&dir).iter().any(|n| n.starts_with(".vc-render-")),
        "一時ファイルは残らない"
    );
}

#[test]
fn existing_output_through_a_missing_directory_is_refused_before_writing() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    std::fs::write(&out, b"keep").expect("書ける");
    let alias = dir.path().join("missing/../out.wav");

    let error = WavWriter::create(&alias, WriteOptions::default()).expect_err("拒否する");

    assert!(matches!(error, WavError::OutputExists), "{error:?}");
    assert_eq!(std::fs::read(&out).expect("読める"), b"keep", "内容は不変");
    assert!(
        !entries(&dir).iter().any(|n| n.starts_with(".vc-render-")),
        "一時ファイルは残らない"
    );
}

#[test]
fn directory_as_output_is_an_io_error() {
    let dir = TempDir::new().expect("tempdir");
    let error = WavWriter::create(dir.path(), replace()).expect_err("書けない");
    assert_eq!(error.kind(), WavErrorKind::Io, "{error:?}");
}

#[test]
fn size_limit_stops_before_it_is_exceeded() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    std::fs::write(&out, b"keep").expect("書ける");
    let options = WriteOptions {
        max_data_bytes: 8 * 3 + 7,
        ..replace()
    };
    let mut writer = WavWriter::create(&out, options).expect("作れる");
    writer.ensure_capacity(3).expect("3 frames は収まる");
    let error = writer.ensure_capacity(4).expect_err("4 frames は超える");
    assert!(
        matches!(
            error,
            WavError::TooLarge {
                frames: 4,
                max_frames: 3
            }
        ),
        "{error:?}"
    );
    assert_eq!(error.kind(), WavErrorKind::Io, "IO の失敗に分類する");
    writer.write(&[0.0; 3], &[0.0; 3]).expect("上限ちょうど");
    let error = writer.write(&[0.0], &[0.0]).expect_err("超える");
    assert!(matches!(error, WavError::TooLarge { .. }), "{error:?}");
    drop(writer);
    assert_eq!(std::fs::read(&out).expect("読める"), b"keep", "内容は不変");
    assert_eq!(entries(&dir), ["out.wav"], "壊れた WAV を残さない");
}

#[test]
fn default_limit_keeps_the_riff_size_within_32_bits() {
    let dir = TempDir::new().expect("tempdir");
    let options = WriteOptions {
        max_data_bytes: u64::MAX,
        ..WriteOptions::default()
    };
    let writer = WavWriter::create(&dir.path().join("out.wav"), options).expect("作れる");
    let max = (u64::from(u32::MAX) - 60) / 8;
    writer.ensure_capacity(max).expect("上限ちょうど");
    writer
        .ensure_capacity(max + 1)
        .expect_err("指定しても超えない");
}

#[test]
fn mismatched_channel_lengths_are_rejected() {
    let dir = TempDir::new().expect("tempdir");
    let out = dir.path().join("out.wav");
    let mut writer = WavWriter::create(&out, WriteOptions::default()).expect("作れる");
    let error = writer.write(&[0.0; 2], &[0.0]).expect_err("長さが違う");
    assert!(matches!(error, WavError::LengthMismatch), "{error:?}");
    assert_eq!(error.kind(), WavErrorKind::Internal, "呼び出し側の誤り");
}
