//! baseline との音響回帰テスト（Issue #102、OpenSpec `e07-release-quality` の audio-regression）。
//!
//! `tests/fixtures/regression/` の固定入力を `vc-render` で変換し、同じ engine と platform の
//! baseline と、frame 長、有限性、peak、左右の差分波形で比べる。hash は合否に使わない。
//! このテストは baseline を書き換えない。更新の手順と承認は同じディレクトリの README.md にある。
//!
//! `VC_REGRESSION_OUT` を指定すると、各ケースの出力と baseline との差分を WAV で書き出す。

use std::path::{Path, PathBuf};
use std::process::Command;

use audio_core::SAMPLE_PEAK_CEILING;
use audio_io::{Overwrite, WavWriter, WriteOptions};
use tempfile::TempDir;

/// 同じ engine と platform の baseline との差の上限。`docs/AUDIO_PIPELINE.md` の 10 節の 11
/// （同じ環境での再現の誤差）と同じ値で、platform 間の差を吸収するための値ではない。
const TOLERANCE: f32 = 1e-6;
/// 無音の出力の上限（Issue #14）。
const SILENCE_CEILING: f32 = 1e-7;

/// 左右の sample。
#[derive(Debug, Clone, Default, PartialEq)]
struct Stereo {
    left: Vec<f32>,
    right: Vec<f32>,
}

/// このビルドと platform で比べる baseline。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Baseline {
    /// `baseline/` の下のディレクトリ名。
    Recorded(&'static str),
    /// baseline を置いていない組。波形の比較はせず、他の検査だけをする。
    NotRecorded(&'static str),
}

/// HRTF の出力は platform で僅かに違いうるので、engine と platform ごとに baseline を持つ。
/// ディレクトリの有無では決めない（消えた baseline を黙って飛ばさないため）。
/// HRTF の出力は内蔵 HRTF を含み、公開の条件が未確認なので、まだ置いていない。
fn baseline() -> Baseline {
    if !cfg!(feature = "steam-audio") {
        // 代替 processor はゲイン、遅延、三角関数だけなので、platform で分けない。
        Baseline::Recorded("test-engine")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Baseline::NotRecorded("steam-audio-linux-x64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Baseline::NotRecorded("steam-audio-macos-arm64")
    } else {
        panic!("baseline の扱いを決めていない platform");
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/regression")
}

/// stereo float32 48kHz の WAV を読む。
fn read_stereo(path: &Path) -> Stereo {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let at = |tag: &[u8]| {
        bytes
            .windows(4)
            .position(|w| w == tag)
            .unwrap_or_else(|| panic!("{}: chunk がない", path.display()))
    };
    let format = at(b"fmt ") + 8;
    assert_eq!(bytes[format + 2..format + 4], 2_u16.to_le_bytes(), "2ch");
    assert_eq!(
        bytes[format + 4..format + 8],
        48_000_u32.to_le_bytes(),
        "48kHz"
    );
    assert_eq!(
        bytes[format + 14..format + 16],
        32_u16.to_le_bytes(),
        "32bit"
    );
    let data = at(b"data") + 8;
    let samples: Vec<f32> = bytes[data..]
        .as_chunks()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    Stereo {
        left: samples.iter().step_by(2).copied().collect(),
        right: samples.iter().skip(1).step_by(2).copied().collect(),
    }
}

/// `input` を `vc-render` で変換する。HRTF のないビルドでは代替 processor になる。
fn render(input: &Path, placement: &[&str]) -> Stereo {
    let dir = TempDir::new().expect("tempdir");
    let output = dir.path().join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_vc-render"))
        .arg("render")
        .arg("--input")
        .arg(input)
        .arg("--output")
        .arg(&output)
        .args(["--tail", "preserve", "--allow-test-engine"])
        .args(placement)
        .output()
        .expect("起動できる");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&run.stdout).expect("JSON");
    let engine = if cfg!(feature = "steam-audio") {
        "steam-audio-4.8.1"
    } else {
        "test-pan-not-hrtf"
    };
    assert_eq!(report["engine"], engine, "baseline と同じ engine");
    read_stereo(&output)
}

/// 長さ、有限性、peak の検査。違反を 1 件ずつ返す。
fn invariants(actual: &Stereo) -> Vec<String> {
    let mut found = Vec::new();
    for (name, channel) in [("L", &actual.left), ("R", &actual.right)] {
        if let Some(frame) = channel.iter().position(|v| !v.is_finite()) {
            found.push(format!("{name}: frame {frame} が有限でない"));
        }
        if let Some(frame) = channel.iter().position(|v| v.abs() > SAMPLE_PEAK_CEILING) {
            found.push(format!("{name}: frame {frame} が peak の上限を超える"));
        }
    }
    found
}

/// baseline との比較。長さが違えば差分波形は作れないので、長さだけを返す。
fn compare(actual: &Stereo, expected: &Stereo) -> Vec<String> {
    let mut found = invariants(actual);
    for (name, a, e) in [
        ("L", &actual.left, &expected.left),
        ("R", &actual.right, &expected.right),
    ] {
        if a.len() != e.len() {
            found.push(format!(
                "{name}: frame 長 {}（baseline {}）",
                a.len(),
                e.len()
            ));
            continue;
        }
        let over = |(a, e): (&f32, &f32)| (a - e).abs() > TOLERANCE;
        if let Some(frame) = a.iter().zip(e).position(over) {
            let max = a
                .iter()
                .zip(e)
                .fold(0.0_f32, |max, (a, e)| max.max((a - e).abs()));
            let count = a.iter().zip(e).filter(|&pair| over(pair)).count();
            found.push(format!(
                "{name}: 差分波形が許容差を超える（最大 {max:e}、{count} frames、最初は frame {frame}）"
            ));
        }
    }
    found
}

/// `VC_REGRESSION_OUT` があれば、出力と差分（出力 - baseline）を書き出す。
fn export(case: &str, directory: &str, actual: &Stereo, expected: Option<&Stereo>) {
    let Some(out) = std::env::var_os("VC_REGRESSION_OUT") else {
        return;
    };
    let dir = PathBuf::from(out).join(directory);
    let write = |name: String, signal: &Stereo| {
        let options = WriteOptions {
            overwrite: Overwrite::Replace,
            ..WriteOptions::default()
        };
        let mut writer = WavWriter::create(&dir.join(name), options).expect("作れる");
        writer.write(&signal.left, &signal.right).expect("書ける");
        writer.finalize().expect("確定できる");
    };
    write(format!("{case}.wav"), actual);
    if let Some(expected) = expected {
        let diff = |a: &[f32], e: &[f32]| a.iter().zip(e).map(|(a, e)| a - e).collect();
        let difference = Stereo {
            left: diff(&actual.left, &expected.left),
            right: diff(&actual.right, &expected.right),
        };
        write(format!("{case}.diff.wav"), &difference);
    }
}

#[test]
fn renders_match_the_baseline_of_the_same_engine_and_platform() {
    let input = fixtures().join("input.wav");
    let trajectory = fixtures().join("move.json");
    let trajectory = trajectory.to_str().expect("UTF-8 の path");
    let cases: [(&str, &[&str]); 2] = [
        ("right", &["--azimuth", "90"]),
        ("move", &["--trajectory", trajectory]),
    ];
    let mut failures = Vec::new();
    for (case, placement) in cases {
        let actual = render(&input, placement);
        let found = match baseline() {
            Baseline::Recorded(directory) => {
                let path = fixtures()
                    .join("baseline")
                    .join(directory)
                    .join(format!("{case}.wav"));
                if path.exists() {
                    let expected = read_stereo(&path);
                    export(case, directory, &actual, Some(&expected));
                    compare(&actual, &expected)
                } else {
                    export(case, directory, &actual, None);
                    vec![format!("baseline がない: {}", path.display())]
                }
            }
            Baseline::NotRecorded(directory) => {
                println!("{case}: {directory} の baseline は置いていない。波形は比べていない");
                export(case, directory, &actual, None);
                invariants(&actual)
            }
        };
        failures.extend(found.into_iter().map(|f| format!("{case}: {f}")));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn silent_input_renders_silence() {
    let dir = TempDir::new().expect("tempdir");
    let input = dir.path().join("silence.wav");
    let bytes = audio_core::fixtures::encode_wav_f32(&audio_core::fixtures::silence(48_000))
        .expect("作れる");
    std::fs::write(&input, bytes).expect("書ける");
    let output = render(&input, &["--azimuth", "90"]);
    assert!(output.left.len() >= 48_000, "frame 長");
    assert!(
        output
            .left
            .iter()
            .chain(&output.right)
            .all(|v| v.abs() <= SILENCE_CEILING),
        "無音は abs <= 1e-7"
    );
}

/// baseline と比べなくても、左右の向きが逆なら失敗する。
#[test]
fn the_louder_channel_follows_the_side_of_the_source() {
    let input = fixtures().join("input.wav");
    let energy = |x: &[f32]| x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>();
    let right = render(&input, &["--azimuth", "90"]);
    assert!(
        energy(&right.right) > energy(&right.left),
        "+90 は右が大きい"
    );
    let left = render(&input, &["--azimuth", "-90"]);
    assert!(energy(&left.left) > energy(&left.right), "-90 は左が大きい");
}

/// 比較そのものが、壊れた出力を見逃さない。
#[test]
fn the_comparison_rejects_each_kind_of_regression() {
    let expected = Stereo {
        left: vec![0.0, 0.5, -0.25, 0.1],
        right: vec![0.0, 0.25, -0.125, 0.05],
    };
    assert_eq!(compare(&expected, &expected), Vec::<String>::new(), "同じ");
    let changed = |change: fn(&mut Stereo)| {
        let mut actual = expected.clone();
        change(&mut actual);
        compare(&actual, &expected)
    };
    // 許容差の内側の違いは、byte 列（hash）が違っても通る。
    assert!(changed(|s| s.left[1] += 5e-7).is_empty(), "許容差の内側");
    for (name, found) in [
        (
            "左右の逆転",
            changed(|s| std::mem::swap(&mut s.left, &mut s.right)),
        ),
        ("1 frame 短い", changed(|s| _ = s.left.pop())),
        ("NaN", changed(|s| s.right[2] = f32::NAN)),
        ("peak 超過", changed(|s| s.left[1] = 0.9)),
        ("許容差の外側", changed(|s| s.right[3] += 3e-6)),
    ] {
        assert!(!found.is_empty(), "{name} を見逃した");
    }
}
