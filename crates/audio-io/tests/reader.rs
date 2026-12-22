//! WAV デコーダの受け入れ条件（Issue #42、wav-io）。

use std::path::PathBuf;

use audio_core::fixtures::{NOISE_SEED, encode_wav_f32, encode_wav_pcm16, noise, to_pcm16};
use audio_io::{InputFormat, WavError, WavErrorKind, WavReader};
use tempfile::TempDir;

const TEN_SECONDS: u32 = 480_000;

fn write(dir: &TempDir, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join("in.wav");
    std::fs::write(&path, bytes).expect("書ける");
    path
}

/// hound で任意の形式の WAV を作る。
fn hound_wav(dir: &TempDir, channels: u16, rate: u32, bits: u16) -> PathBuf {
    let path = dir.path().join("hound.wav");
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: bits,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).expect("作れる");
    for _ in 0..u32::from(channels) * 8 {
        writer.write_sample(0_i16).expect("書ける");
    }
    writer.finalize().expect("finalize");
    path
}

/// 1024 frames ずつ最後まで読む。
fn read_all(reader: &mut WavReader) -> Result<Vec<f32>, WavError> {
    let mut all = Vec::new();
    let mut block = [0.0_f32; 1024];
    loop {
        let n = reader.read_block(&mut block)?;
        if n == 0 {
            return Ok(all);
        }
        all.extend_from_slice(&block[..n]);
    }
}

fn open_error(bytes: &[u8]) -> WavError {
    let dir = TempDir::new().expect("tempdir");
    WavReader::open(&write(&dir, bytes)).expect_err("拒否する")
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn ten_second_float32_input_is_passed_through_unchanged() {
    let dir = TempDir::new().expect("tempdir");
    let source = noise(TEN_SECONDS, NOISE_SEED).expect("seed は 0 でない");
    let path = write(&dir, &encode_wav_f32(&source).expect("encode"));
    let mut reader = WavReader::open(&path).expect("開ける");
    assert_eq!(reader.format(), InputFormat::Float32, "float32");
    assert_eq!(reader.frames(), u64::from(TEN_SECONDS), "長さ");
    assert_eq!(
        bits(&read_all(&mut reader).expect("読める")),
        bits(&source),
        "値"
    );
}

#[test]
fn ten_second_pcm16_input_is_divided_by_32768() {
    let dir = TempDir::new().expect("tempdir");
    let mut source = to_pcm16(&noise(TEN_SECONDS, NOISE_SEED).expect("seed は 0 でない"));
    source[0] = i16::MIN;
    source[1] = i16::MAX;
    let path = write(&dir, &encode_wav_pcm16(&source).expect("encode"));
    let mut reader = WavReader::open(&path).expect("開ける");
    assert_eq!(reader.format(), InputFormat::Pcm16, "PCM16");
    let got = read_all(&mut reader).expect("読める");
    let expected: Vec<f32> = source.iter().map(|&v| f32::from(v) / 32_768.0).collect();
    assert_eq!(bits(&got), bits(&expected), "値");
}

#[test]
fn one_frame_input_is_read() {
    let dir = TempDir::new().expect("tempdir");
    let path = write(&dir, &encode_wav_f32(&[0.5]).expect("encode"));
    let mut reader = WavReader::open(&path).expect("開ける");
    assert_eq!(
        bits(&read_all(&mut reader).expect("読める")),
        bits(&[0.5]),
        "1 frame"
    );
}

#[test]
fn full_scale_float_values_are_accepted() {
    let dir = TempDir::new().expect("tempdir");
    let path = write(&dir, &encode_wav_f32(&[1.0, -1.0]).expect("encode"));
    let mut reader = WavReader::open(&path).expect("開ける");
    assert_eq!(
        read_all(&mut reader).expect("読める").len(),
        2,
        "±1 は範囲内"
    );
}

#[test]
fn unsupported_formats_are_input_errors() {
    let dir = TempDir::new().expect("tempdir");
    let stereo = WavReader::open(&hound_wav(&dir, 2, 48_000, 16)).expect_err("stereo");
    assert!(
        matches!(stereo, WavError::UnsupportedChannels(2)),
        "{stereo:?}"
    );
    let rate = WavReader::open(&hound_wav(&dir, 1, 44_100, 16)).expect_err("44.1kHz");
    assert!(
        matches!(rate, WavError::UnsupportedSampleRate(44_100)),
        "{rate:?}"
    );
    let depth = WavReader::open(&hound_wav(&dir, 1, 48_000, 24)).expect_err("24bit");
    assert!(
        matches!(
            depth,
            WavError::UnsupportedSampleFormat {
                bits: 24,
                float: false
            }
        ),
        "{depth:?}"
    );
    for error in [stereo, rate, depth] {
        assert_eq!(error.kind(), WavErrorKind::Input, "{error}");
    }
}

#[test]
fn rf64_is_rejected_by_name() {
    for magic in [b"RF64", b"BW64"] {
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(b"WAVEds64");
        let error = open_error(&bytes);
        assert!(matches!(error, WavError::Rf64), "{error:?}");
        assert_eq!(error.kind(), WavErrorKind::Input, "RF64");
    }
}

#[test]
fn broken_headers_are_input_errors_without_panic() {
    let valid = encode_wav_f32(&[0.0; 4]).expect("encode");
    let mut cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"RIF".to_vec(),
        b"not a wav file at all".to_vec(),
    ];
    // RIFF、WAVE、fmt の各 ID を壊す。
    for offset in [0, 8, 12] {
        let mut broken = valid.clone();
        broken[offset] = b'X';
        cases.push(broken);
    }
    // fmt の channels と block align を 0 にする。
    for offset in [22, 32] {
        let mut broken = valid.clone();
        broken[offset..offset + 2].copy_from_slice(&0_u16.to_le_bytes());
        cases.push(broken);
    }
    // data の直前までの、すべての長さで打ち切る。
    let data_start = valid.len() - 16;
    cases.extend((0..data_start).map(|len| valid[..len].to_vec()));
    for bytes in cases {
        let error = open_error(&bytes);
        assert_eq!(
            error.kind(),
            WavErrorKind::Input,
            "{} bytes: {error:?}",
            bytes.len()
        );
    }
}

#[test]
fn truncated_data_reports_the_first_missing_frame() {
    let dir = TempDir::new().expect("tempdir");
    let bytes = encode_wav_f32(&[0.25; 100]).expect("encode");
    let path = write(&dir, &bytes[..bytes.len() - 6]);
    let mut reader = WavReader::open(&path).expect("header は読める");
    let error = read_all(&mut reader).expect_err("data が足りない");
    assert!(
        matches!(error, WavError::Truncated { frame: 98 }),
        "{error:?}"
    );
    assert_eq!(error.kind(), WavErrorKind::Input, "入力の誤り");
}

#[test]
fn empty_input_is_rejected() {
    for bytes in [
        encode_wav_f32(&[]).expect("encode"),
        encode_wav_pcm16(&[]).expect("encode"),
    ] {
        let error = open_error(&bytes);
        assert!(matches!(error, WavError::Empty), "{error:?}");
        assert_eq!(error.kind(), WavErrorKind::Input, "空入力");
    }
}

#[test]
fn non_finite_and_out_of_range_samples_report_the_frame() {
    let dir = TempDir::new().expect("tempdir");
    // 2 block 目にも正しい位置が出ることを、frame 1500 で確かめる。
    for (bad, frame) in [
        (f32::NAN, 500_u16),
        (f32::INFINITY, 0),
        (f32::NEG_INFINITY, 1500),
        (1.0_f32.next_up(), 1500),
        (-2.0, 1023),
    ] {
        let mut source = vec![0.0; 2000];
        source[usize::from(frame)] = bad;
        let path = write(&dir, &encode_wav_f32(&source).expect("encode"));
        let mut reader = WavReader::open(&path).expect("開ける");
        let error = read_all(&mut reader).expect_err("拒否する");
        let got = match error {
            WavError::NonFiniteSample { frame } if !bad.is_finite() => frame,
            WavError::SampleOutOfRange { frame } if bad.is_finite() => frame,
            ref other => panic!("{bad}: {other:?}"),
        };
        assert_eq!(got, u64::from(frame), "{bad}");
        assert_eq!(error.kind(), WavErrorKind::Input, "{bad}");
    }
}

#[test]
fn missing_file_and_directory_are_io_errors() {
    let dir = TempDir::new().expect("tempdir");
    for path in [dir.path().join("no.wav"), dir.path().to_path_buf()] {
        let error = WavReader::open(&path).expect_err("開けない");
        assert_eq!(error.kind(), WavErrorKind::Io, "{error:?}");
    }
}
