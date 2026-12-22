//! `vc-render render --trajectory` の受け入れ条件（Issue #58）。
//!
//! SDK のないビルドでは代替 processor で、feature `steam-audio` では実際の HRTF で走る。

use std::path::Path;
use std::process::{Command, Output};

use audio_core::SAMPLE_PEAK_CEILING;
use audio_core::fixtures::{NOISE_SEED, encode_wav_f32, noise, sha256_hex, silence, sine_1khz};
use tempfile::TempDir;

/// 4 秒の入力の frames。
const FOUR_SECONDS: u32 = 192_000;
/// Issue #9 の例。
const PASS: &str = r#"{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":1},{"time_s":4,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}]}"#;
/// 距離が 0.1 m から 10 m に変わる。
const RECEDE: &str = r#"{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":0.1},{"time_s":4,"azimuth_deg":90,"elevation_deg":0,"distance_m":10}]}"#;

fn dir_with(samples: &[f32], trajectory: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    std::fs::write(
        dir.path().join("in.wav"),
        encode_wav_f32(samples).expect("encode"),
    )
    .expect("書ける");
    std::fs::write(dir.path().join("t.json"), trajectory).expect("書ける");
    dir
}

fn hiss() -> Vec<f32> {
    noise(FOUR_SECONDS, NOISE_SEED).expect("seed は 0 でない")
}

/// `in.wav` を `t.json` で `out.wav` に変換する。`extra` は追加の引数。
fn render(dir: &Path, extra: &[&str]) -> Output {
    let mut args = vec!["--output", "out.wav"];
    args.extend_from_slice(extra);
    render_with(dir, &args)
}

/// [`render`] と同じで、`--output` も `args` で指定する。
fn render_with(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vc-render"))
        .current_dir(dir)
        .args([
            "render",
            "--input",
            "in.wav",
            "--trajectory",
            "t.json",
            "--allow-test-engine",
        ])
        .args(args)
        .output()
        .expect("起動できる")
}

fn succeed(dir: &TempDir, extra: &[&str]) -> serde_json::Value {
    let output = render(dir.path(), extra);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn read(dir: &TempDir, name: &str) -> Vec<u8> {
    std::fs::read(dir.path().join(name)).expect("読める")
}

fn log_lines(dir: &TempDir, name: &str) -> Vec<serde_json::Value> {
    String::from_utf8(read(dir, name))
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("1 行が 1 つの JSON"))
        .collect()
}

fn number(line: &serde_json::Value, key: &str) -> f64 {
    line[key].as_f64().expect("数値")
}

/// `data` chunk の stereo float32。
fn samples(dir: &TempDir) -> (Vec<f32>, Vec<f32>) {
    let bytes = read(dir, "out.wav");
    let at = bytes
        .windows(4)
        .position(|w| w == b"data")
        .expect("data がある");
    let (chunks, _) = bytes[at + 8..].as_chunks::<4>();
    let all: Vec<f32> = chunks.iter().map(|&b| f32::from_le_bytes(b)).collect();
    (
        all.iter().step_by(2).copied().collect(),
        all.iter().skip(1).step_by(2).copied().collect(),
    )
}

fn names(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .expect("読める")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_four_second_pass_moves_from_left_to_right() {
    let dir = dir_with(&hiss(), PASS);
    let report = succeed(&dir, &[]);
    assert_eq!(report.as_object().expect("object").len(), 7, "7 キーのまま");
    let lines = log_lines(&dir, "out.positions.jsonl");
    let azimuths: Vec<f64> = lines.iter().map(|l| number(l, "azimuth_deg")).collect();
    assert_eq!(azimuths[0].to_bits(), (-90.0_f64).to_bits(), "始点");
    assert!(azimuths.windows(2).all(|w| w[0] < w[1]), "単調に増える");
    assert!(azimuths[azimuths.len() - 1] > 89.0, "右まで動く");
    let at_two_seconds = lines
        .iter()
        .find(|l| number(l, "time_s") >= 2.0)
        .expect("2 秒の block");
    assert!(
        number(at_two_seconds, "azimuth_deg").abs() < 1.0,
        "{at_two_seconds}"
    );

    let (left, right) = samples(&dir);
    assert!(
        left.iter().chain(&right).all(|v| v.is_finite()),
        "すべて有限"
    );
    let energy = |x: &[f32]| x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>();
    let second = 48_000;
    assert!(
        energy(&left[..second]) > energy(&right[..second]),
        "前半は左"
    );
    assert!(
        energy(&right[3 * second..4 * second]) > energy(&left[3 * second..4 * second]),
        "後半は右"
    );
}

#[test]
fn the_log_has_one_line_per_block_with_the_applied_values() {
    let dir = dir_with(&hiss(), RECEDE);
    succeed(&dir, &["--position-log", "logs/applied.jsonl"]);
    assert!(
        !dir.path().join("out.positions.jsonl").exists(),
        "指定した場所だけに書く"
    );
    let lines = log_lines(&dir, "logs/applied.jsonl");
    assert_eq!(
        lines.len(),
        usize::try_from(FOUR_SECONDS.div_ceil(1024)).expect("usize"),
        "block 数"
    );
    for (index, line) in (0_u32..).zip(&lines) {
        let mut keys: Vec<&String> = line.as_object().expect("object").keys().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "azimuth_deg",
                "block_index",
                "distance_m",
                "elevation_deg",
                "gain",
                "start_frame",
                "time_s"
            ],
            "{line}"
        );
        assert_eq!(line["block_index"], index, "番号");
        assert_eq!(line["start_frame"], index * 1024, "先頭 frame");
        let time = f64::from(index * 1024) / 48_000.0;
        assert!((number(line, "time_s") - time).abs() < 1e-12, "{line}");
        let gain = (1.0 / number(line, "distance_m")).min(1.0);
        assert!((number(line, "gain") - gain).abs() < 1e-6, "{line}");
    }
}

#[test]
fn a_full_scale_signal_stays_finite_and_below_the_ceiling() {
    let loud: Vec<f32> = sine_1khz(FOUR_SECONDS).iter().map(|v| v * 4.0).collect();
    let dir = dir_with(&loud, RECEDE);
    succeed(&dir, &["--gain-db", "0"]);
    let (left, right) = samples(&dir);
    assert!(
        left.iter()
            .chain(&right)
            .all(|v| v.is_finite() && v.abs() <= SAMPLE_PEAK_CEILING),
        "有限で ±0.891251 以内"
    );
}

#[test]
fn silence_stays_exactly_silent_while_moving() {
    let dir = dir_with(&silence(FOUR_SECONDS), RECEDE);
    let report = succeed(&dir, &[]);
    assert_eq!(report["limited_samples"], 0, "制限なし");
    let (left, right) = samples(&dir);
    assert!(
        left.iter().chain(&right).all(|&v| v.abs() <= 0.0),
        "すべて 0"
    );
}

#[test]
fn the_same_input_and_trajectory_give_the_same_output_and_log() {
    let dir = dir_with(&hiss(), PASS);
    succeed(&dir, &[]);
    let first = (
        sha256_hex(&read(&dir, "out.wav")),
        read(&dir, "out.positions.jsonl"),
    );
    assert_eq!(
        read(&dir, "out.trajectory.json"),
        PASS.as_bytes(),
        "軌跡の写し"
    );
    // 残した写しを使って再現する。
    std::fs::copy(
        dir.path().join("out.trajectory.json"),
        dir.path().join("t.json"),
    )
    .expect("copy");
    succeed(&dir, &["--overwrite"]);
    let second = (
        sha256_hex(&read(&dir, "out.wav")),
        read(&dir, "out.positions.jsonl"),
    );
    assert_eq!(first, second, "出力の SHA-256 とログが一致する");
    assert_eq!(
        names(&dir),
        [
            "in.wav",
            "out.positions.jsonl",
            "out.trajectory.json",
            "out.wav",
            "t.json"
        ],
        "一時ファイルを残さない"
    );
}

#[test]
fn invalid_trajectories_exit_2_without_creating_files() {
    let key = |time: &str| {
        format!(r#"{{"time_s":{time},"azimuth_deg":0,"elevation_deg":0,"distance_m":1}}"#)
    };
    let json = |times: &[&str]| {
        let keys: Vec<String> = times.iter().map(|t| key(t)).collect();
        format!(r#"{{"schema_version":1,"keyframes":[{}]}}"#, keys.join(","))
    };
    for (trajectory, field, reason) in [
        // 4 秒の入力の終端より後。
        (
            json(&["0", "4.001"]),
            "keyframes[1].time_s",
            "beyond_end_of_input",
        ),
        (
            json(&["0", "4", "2"]),
            "keyframes[2].time_s",
            "not_strictly_increasing",
        ),
        ("{".to_owned(), "$", "invalid_json"),
    ] {
        let dir = dir_with(&hiss(), &trajectory);
        let output = render(dir.path(), &[]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(
            stderr.contains(field) && stderr.contains(reason),
            "{stderr}"
        );
        assert_eq!(names(&dir), ["in.wav", "t.json"], "何も作らない");
    }
}

#[test]
fn argument_conflicts_and_missing_files_have_the_specified_exit_codes() {
    let dir = dir_with(&hiss(), PASS);
    for extra in [
        &["--azimuth", "0"][..],
        &["--elevation", "0"],
        &["--distance", "1"],
        // 出力先どうし、読み込むファイルとの衝突。
        &["--position-log", "out.wav", "--overwrite"],
        &["--position-log", "./in.wav", "--overwrite"],
        &["--position-log", "t.json", "--overwrite"],
        &["--position-log", "out.trajectory.json"],
    ] {
        let output = render(dir.path(), extra);
        assert_eq!(output.status.code(), Some(2), "{extra:?}");
        assert!(!output.stderr.is_empty(), "{extra:?}: 理由を書く");
    }
    assert_eq!(read(&dir, "t.json"), PASS.as_bytes(), "軌跡は変わらない");
    assert_eq!(names(&dir), ["in.wav", "t.json"], "何も作らない");

    std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
    let output = render(dir.path(), &["--position-log", "sub"]);
    assert_eq!(output.status.code(), Some(3), "ログがディレクトリ");
    std::fs::remove_file(dir.path().join("t.json")).expect("消せる");
    let output = render(dir.path(), &[]);
    assert_eq!(output.status.code(), Some(3), "軌跡がない");
    assert_eq!(names(&dir), ["in.wav", "sub"], "何も作らない");
}

#[test]
fn existing_files_are_not_replaced_without_overwrite() {
    for existing in ["out.wav", "out.positions.jsonl", "out.trajectory.json"] {
        let dir = dir_with(&hiss(), PASS);
        std::fs::write(dir.path().join(existing), b"keep").expect("書ける");
        let output = render(dir.path(), &[]);
        assert_eq!(output.status.code(), Some(2), "{existing}");
        assert_eq!(read(&dir, existing), b"keep", "{existing}");
        let mut expected = vec!["in.wav", existing, "t.json"];
        expected.sort_unstable();
        assert_eq!(names(&dir), expected, "{existing}: ほかを作らない");
    }
}

#[test]
fn a_failure_during_conversion_leaves_every_file_as_it_was() {
    let mut broken = hiss();
    broken[2000] = f32::NAN;
    let dir = dir_with(&broken, PASS);
    let kept = ["out.positions.jsonl", "out.trajectory.json", "out.wav"];
    for name in kept {
        std::fs::write(dir.path().join(name), b"keep").expect("書ける");
    }
    let output = render(dir.path(), &["--overwrite"]);
    assert_eq!(output.status.code(), Some(2), "NaN の入力");
    for name in kept {
        assert_eq!(read(&dir, name), b"keep", "{name}");
    }
    assert_eq!(names(&dir).len(), 5, "一時ファイルを残さない");
}

/// 親ディレクトリが未作成で `..` を含むパスでも、作った後の実体で重なりを拒否する（#58）。
#[test]
fn overlaps_through_a_missing_directory_are_refused_without_creating_anything() {
    for extra in [
        &["--output", "out.wav", "--position-log", "missing/../in.wav"][..],
        &["--output", "out.wav", "--position-log", "missing/../t.json"],
        &["--output", "missing/../t.json"],
        &[
            "--output",
            "new/out.wav",
            "--position-log",
            "new/sub/../out.wav",
        ],
    ] {
        let dir = dir_with(&hiss(), PASS);
        let input = read(&dir, "in.wav");
        let args = [extra, &["--overwrite"]].concat();
        let output = render_with(dir.path(), &args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{extra:?}: {stderr}");
        assert_eq!(read(&dir, "in.wav"), input, "{extra:?}: 入力は変わらない");
        assert_eq!(read(&dir, "t.json"), PASS.as_bytes(), "{extra:?}: 軌跡");
        assert_eq!(names(&dir), ["in.wav", "t.json"], "{extra:?}: 何も作らない");
    }
}

/// 入力が symlink のとき、未作成のディレクトリを経由してリンク先を指しても拒否する。
#[cfg(unix)]
#[test]
fn a_link_target_reached_through_a_missing_directory_is_refused() {
    let dir = dir_with(&hiss(), PASS);
    std::fs::rename(dir.path().join("in.wav"), dir.path().join("real.wav")).expect("改名");
    std::os::unix::fs::symlink("real.wav", dir.path().join("in.wav")).expect("symlink");
    let input = read(&dir, "real.wav");
    let output = render(
        dir.path(),
        &["--position-log", "missing/../real.wav", "--overwrite"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert_eq!(read(&dir, "real.wav"), input, "入力は変わらない");
}
