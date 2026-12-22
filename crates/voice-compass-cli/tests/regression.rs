//! オフライン変換の回帰テスト（Issue #47）。CI の Rust job で実行する。
//!
//! SDK のないビルドでは代替 processor で、長さ、終了コード、ファイルの健全性を確かめる。
//! 出力の header は、hound を使わずに読む。

use std::path::Path;
use std::process::{Command, Output, Stdio};

use audio_core::SAMPLE_PEAK_CEILING;
use audio_core::fixtures::{
    NOISE_SEED, encode_wav_f32, encode_wav_pcm16, impulse, noise, sha256_hex, silence,
};
use tempfile::TempDir;

fn command(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_vc-render"));
    command.current_dir(dir).args(args);
    command
}

/// `in.wav` を `out.wav` に変換する。`extra` は追加の引数。
fn render(dir: &TempDir, extra: &[&str]) -> Output {
    let mut args = vec![
        "render",
        "--input",
        "in.wav",
        "--output",
        "out.wav",
        "--allow-test-engine",
    ];
    args.extend_from_slice(extra);
    command(dir.path(), &args).output().expect("起動できる")
}

fn dir_with_input(bytes: &[u8]) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    std::fs::write(dir.path().join("in.wav"), bytes).expect("書ける");
    dir
}

fn dir_with_samples(samples: &[f32]) -> TempDir {
    dir_with_input(&encode_wav_f32(samples).expect("encode"))
}

/// 成功を確かめて、stdout の JSON を返す。
fn report(output: &Output) -> serde_json::Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn frames(report: &serde_json::Value, key: &str) -> u64 {
    report[key].as_u64().expect("整数")
}

fn entries(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .expect("読める")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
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

/// 出力の header が 48kHz stereo IEEE float32 であることを確かめ、左右の sample を返す。
fn read_output(dir: &TempDir) -> (Vec<f32>, Vec<f32>) {
    let bytes = std::fs::read(dir.path().join("out.wav")).expect("読める");
    assert_eq!(
        (&bytes[0..4], &bytes[8..12]),
        (&b"RIFF"[..], &b"WAVE"[..]),
        "RIFF"
    );
    assert_eq!(length(u32_at(&bytes, 4)), bytes.len() - 8, "RIFF の大きさ");
    let mut at = 12;
    let mut format_checked = false;
    while at + 8 <= bytes.len() {
        let size = length(u32_at(&bytes, at + 4));
        let body = &bytes[at + 8..at + 8 + size];
        if &bytes[at..at + 4] == b"fmt " {
            // WAVE_FORMAT_EXTENSIBLE の SubFormat が IEEE float（3）。
            assert_eq!(u16_at(body, 0), 0xFFFE, "format tag");
            assert_eq!(u16_at(body, 24), 3, "SubFormat");
            assert_eq!(u16_at(body, 2), 2, "2ch");
            assert_eq!(u32_at(body, 4), 48_000, "48kHz");
            assert_eq!(u32_at(body, 8), 48_000 * 8, "bytes/s");
            assert_eq!(u16_at(body, 12), 8, "block align");
            assert_eq!(u16_at(body, 14), 32, "32bit");
            format_checked = true;
        } else if &bytes[at..at + 4] == b"data" {
            assert!(format_checked, "fmt が先にある");
            assert_eq!(at + 8 + size, bytes.len(), "data の大きさ");
            assert_eq!(size % 8, 0, "frame の途中で終わらない");
            let samples: Vec<f32> = body
                .as_chunks()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            return (
                samples.iter().step_by(2).copied().collect(),
                samples.iter().skip(1).step_by(2).copied().collect(),
            );
        }
        at += 8 + size + size % 2;
    }
    panic!("data がない");
}

/// ±1 に近い振幅の雑音。
fn loud_noise(len: u32) -> Vec<f32> {
    noise(len, NOISE_SEED)
        .expect("seed は 0 でない")
        .iter()
        .map(|v| v * 4.0)
        .collect()
}

#[test]
fn silence_stays_silent() {
    let dir = dir_with_samples(&silence(4096));
    report(&render(&dir, &["--azimuth", "90"]));
    let (left, right) = read_output(&dir);
    // 無音の許容値は Issue #14。
    assert!(left.iter().chain(&right).all(|v| v.abs() <= 1e-7), "無音");
}

#[test]
fn impulse_response_is_not_delayed_by_processor_latency() {
    let dir = dir_with_samples(&impulse(4096));
    report(&render(&dir, &[]));
    let (left, _) = read_output(&dir);
    let peak = left
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .expect("空でない");
    assert!(peak.1.abs() > 0.0, "応答がある");
    // HRTF の応答は先頭の 256 frames 以内に peak がある（処理遅延は取り除いている）。
    assert!(peak.0 < 256, "peak の位置 {}", peak.0);
}

#[test]
fn header_and_length_match_the_report_for_preserve_and_trim() {
    for len in [1_u32, 1023, 1024, 1025, 480_000] {
        for tail in ["preserve", "trim"] {
            let dir = dir_with_samples(&loud_noise(len));
            let report = report(&render(&dir, &["--tail", tail]));
            let (left, _) = read_output(&dir);
            let output_frames = frames(&report, "output_frames");
            assert_eq!(
                u64::try_from(left.len()).expect("u64"),
                output_frames,
                "header"
            );
            assert_eq!(frames(&report, "input_frames"), u64::from(len), "入力");
            let tail_frames = frames(&report, "tail_frames");
            assert_eq!(output_frames, u64::from(len) + tail_frames, "{len} {tail}");
            assert_eq!(tail_frames == 0, tail == "trim", "{len} {tail}: tail");
        }
    }
}

#[test]
fn ten_second_pcm16_input_is_converted_in_both_tail_modes() {
    let input = encode_wav_pcm16(&vec![1000; 480_000]).expect("encode");
    for tail in ["preserve", "trim"] {
        let dir = dir_with_input(&input);
        let report = report(&render(&dir, &["--tail", tail]));
        let (left, _) = read_output(&dir);
        let output_frames = u64::try_from(left.len()).expect("u64");
        assert_eq!(output_frames, frames(&report, "output_frames"), "{tail}");
        assert_eq!(
            output_frames,
            480_000 + frames(&report, "tail_frames"),
            "{tail}"
        );
    }
}

#[test]
fn limited_samples_matches_the_samples_at_the_ceiling() {
    let dir = dir_with_samples(&loud_noise(48_000));
    let report = report(&render(&dir, &["--azimuth", "90", "--gain-db", "0"]));
    let (left, right) = read_output(&dir);
    let all = left.iter().chain(&right);
    assert!(
        all.clone().all(|v| v.abs() <= SAMPLE_PEAK_CEILING),
        "上限以下"
    );
    let at_ceiling = all
        .filter(|v| v.abs().to_bits() == SAMPLE_PEAK_CEILING.to_bits())
        .count();
    assert!(at_ceiling > 0, "制限が起きる入力");
    assert_eq!(
        frames(&report, "limited_samples"),
        u64::try_from(at_ceiling).expect("u64"),
        "数が一致する"
    );
}

#[test]
fn same_input_and_arguments_give_the_same_sha256() {
    let dir = dir_with_samples(&loud_noise(10_000));
    let run = |extra: &[&str]| {
        report(&render(&dir, extra));
        sha256_hex(&std::fs::read(dir.path().join("out.wav")).expect("読める"))
    };
    let first = run(&["--azimuth", "30"]);
    let second = run(&["--azimuth", "30", "--overwrite"]);
    assert_eq!(first, second, "同じ環境では一致する");
}

/// 失敗する入力と、その終了コード。
fn bad_inputs() -> Vec<(&'static str, Vec<u8>, i32)> {
    let valid = encode_wav_f32(&[0.0; 16]).expect("encode");
    // sample rate と byte rate を 44.1kHz に書き換える。
    let mut rate = valid.clone();
    rate[24..28].copy_from_slice(&44_100_u32.to_le_bytes());
    rate[28..32].copy_from_slice(&(44_100_u32 * 4).to_le_bytes());
    let mut stereo = valid.clone();
    stereo[22..24].copy_from_slice(&2_u16.to_le_bytes());
    stereo[28..32].copy_from_slice(&(48_000_u32 * 8).to_le_bytes());
    stereo[32..34].copy_from_slice(&8_u16.to_le_bytes());
    let mut rf64 = valid.clone();
    rf64[..4].copy_from_slice(b"RF64");
    let mut nan = vec![0.0; 3000];
    nan[2500] = f32::NAN;
    // header だけが 4GiB 近い長さを示す。出力が RIFF の上限を超えるので、処理の前に止まる。
    let mut huge = valid;
    let data_size_at = huge.len() - 16 * 4 - 4;
    huge[data_size_at..data_size_at + 4].copy_from_slice(&0xFFFF_FF00_u32.to_le_bytes());
    vec![
        ("44.1kHz", rate, 2),
        ("stereo", stereo, 2),
        ("RF64", rf64, 2),
        ("壊れた header", b"RIFFxxxx".to_vec(), 2),
        ("空入力", encode_wav_pcm16(&[]).expect("encode"), 2),
        ("NaN", encode_wav_f32(&nan).expect("encode"), 2),
        ("RIFF の上限", huge, 3),
    ]
}

#[test]
fn bad_inputs_leave_no_output_and_keep_the_existing_one() {
    for (name, bytes, code) in bad_inputs() {
        let dir = dir_with_input(&bytes);
        let output = render(&dir, &[]);
        assert_eq!(output.status.code(), Some(code), "{name}");
        assert!(
            !output.stderr.is_empty() && output.stdout.is_empty(),
            "{name}"
        );
        assert_eq!(entries(&dir), ["in.wav"], "{name}: 何も残さない");

        std::fs::write(dir.path().join("out.wav"), b"keep").expect("書ける");
        let output = render(&dir, &["--overwrite"]);
        assert_eq!(output.status.code(), Some(code), "{name} --overwrite");
        let kept = std::fs::read(dir.path().join("out.wav")).expect("読める");
        assert_eq!(kept, b"keep", "{name}: 既存の出力は不変");
        assert_eq!(
            entries(&dir),
            ["in.wav", "out.wav"],
            "{name}: 一時ファイルなし"
        );
    }
}

#[test]
fn existing_output_and_same_path_exit_2_without_changes() {
    let input = encode_wav_f32(&impulse(100)).expect("encode");
    let dir = dir_with_input(&input);
    std::fs::write(dir.path().join("out.wav"), b"keep").expect("書ける");
    assert_eq!(render(&dir, &[]).status.code(), Some(2), "既存の出力");
    let kept = std::fs::read(dir.path().join("out.wav")).expect("読める");
    assert_eq!(kept, b"keep", "不変");

    for output in ["in.wav", "./in.wav"] {
        let status = command(
            dir.path(),
            &[
                "render",
                "--input",
                "in.wav",
                "--output",
                output,
                "--overwrite",
                "--allow-test-engine",
            ],
        )
        .output()
        .expect("起動できる")
        .status;
        assert_eq!(status.code(), Some(2), "同一パス {output}");
    }
    assert_eq!(
        std::fs::read(dir.path().join("in.wav")).expect("読める"),
        input,
        "不変"
    );
}

#[test]
fn invalid_paths_and_arguments_have_the_specified_exit_codes() {
    let dir = dir_with_samples(&impulse(100));
    let run = |args: &[&str]| {
        command(dir.path(), args)
            .output()
            .expect("起動できる")
            .status
            .code()
    };
    let base = ["render", "--allow-test-engine"];
    let with = |rest: &[&str]| run(&[&base[..], rest].concat());
    assert_eq!(
        with(&["--input", "no.wav", "--output", "o.wav"]),
        Some(3),
        "入力がない"
    );
    assert_eq!(
        with(&["--input", ".", "--output", "o.wav"]),
        Some(3),
        "入力がディレクトリ"
    );
    assert_eq!(
        with(&["--input", "in.wav", "--output", "."]),
        Some(3),
        "出力がディレクトリ"
    );
    assert_eq!(
        with(&["--input", "in.wav", "--output", "in.wav/o.wav"]),
        Some(3),
        "親がファイル"
    );
    for bad in [
        ["--gain-db", "3"],
        ["--distance", "0"],
        ["--distance", "0.09"],
        ["--distance", "10.01"],
        ["--distance", "NaN"],
        ["--distance", "inf"],
        ["--elevation", "90.5"],
        ["--elevation", "91"],
    ] {
        let args = [&["--input", "in.wav", "--output", "o.wav"][..], &bad].concat();
        assert_eq!(with(&args), Some(2), "{bad:?}");
    }
    assert_eq!(entries(&dir), ["in.wav"], "何も作らない");
}

#[cfg(not(feature = "steam-audio"))]
#[test]
fn missing_hrtf_exits_4_and_keeps_the_existing_output() {
    let dir = dir_with_samples(&impulse(100));
    std::fs::write(dir.path().join("out.wav"), b"keep").expect("書ける");
    let output = command(
        dir.path(),
        &[
            "render",
            "--input",
            "in.wav",
            "--output",
            "out.wav",
            "--overwrite",
        ],
    )
    .output()
    .expect("起動できる");
    assert_eq!(output.status.code(), Some(4), "DSP の失敗");
    let kept = std::fs::read(dir.path().join("out.wav")).expect("読める");
    assert_eq!(kept, b"keep", "不変");
}

/// `seconds` 秒の PCM16 を変換し、子 process の最大常駐メモリ（KiB）を測る。
///
/// `/proc/<pid>/status` の `VmHWM`（それまでの最大値）を、終了まで繰り返し読む。起動の途中の
/// 子はこのテストのメモリを共有していて、入力を作った親の値が見えることがある。`exe` が変換の
/// バイナリに替わったことを確かめてから読む。
#[cfg(target_os = "linux")]
fn peak_rss_kib(seconds: usize) -> u64 {
    let dir = dir_with_input(&encode_wav_pcm16(&vec![1000; seconds * 48_000]).expect("encode"));
    let mut child = command(
        dir.path(),
        &[
            "render",
            "--input",
            "in.wav",
            "--output",
            "out.wav",
            "--allow-test-engine",
        ],
    )
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .expect("起動できる");
    let exe = std::fs::canonicalize(env!("CARGO_BIN_EXE_vc-render")).expect("バイナリがある");
    let exe_path = format!("/proc/{}/exe", child.id());
    let status_path = format!("/proc/{}/status", child.id());
    let mut peak = 0;
    loop {
        let started = std::fs::read_link(&exe_path).is_ok_and(|path| path == exe);
        if let Some(kib) = started
            .then(|| std::fs::read_to_string(&status_path).ok())
            .flatten()
            .and_then(|status| {
                let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
                line.trim().strip_suffix(" kB")?.parse::<u64>().ok()
            })
        {
            peak = peak.max(kib);
        }
        if let Some(status) = child.try_wait().expect("待てる") {
            assert!(status.success(), "{seconds} 秒の変換に失敗した");
            assert!(peak > 0, "VmHWM を読めなかった");
            return peak;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// 長い入力でもメモリが入力長に比例して増えないこと。
///
/// 10 秒と 5 分の差を見る。入力か出力の全体を保持する実装なら、5 分では 55MiB 以上増える。
/// 16MiB はその退行を見つけるための閾値で、製品の目標値ではない。60 分の実測は
/// `docs/benchmarks/offline-render-memory.md` にある。
#[cfg(target_os = "linux")]
#[test]
fn memory_does_not_grow_with_input_length() {
    let short = peak_rss_kib(10);
    let long = peak_rss_kib(300);
    assert!(
        long.saturating_sub(short) < 16 * 1024,
        "10 秒 {short} KiB、5 分 {long} KiB"
    );
}
