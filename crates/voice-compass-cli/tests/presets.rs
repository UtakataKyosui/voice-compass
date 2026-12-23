//! 同梱 preset の変換の再現（Issue #82）。HRTF があればそれを、なければ代替を使う。

use std::path::Path;

use audio_io::Overwrite;
use preset::Preset;
use voice_compass_cli::convert::TailMode;
use voice_compass_cli::engine::TestEnginePolicy;
use voice_compass_cli::job::{Outcome, Placement, Request, render_file_with_chain};

/// 軌跡を持つ preset は、軌跡をファイルに書いて `--trajectory` と同じ経路で変換する。
fn placement(dir: &Path, preset: &Preset, output: &str) -> Placement {
    let Some(json) = preset.trajectory_json().expect("書ける") else {
        return Placement::Fixed(preset.position());
    };
    let path = dir.join(format!("{output}.keyframes.json"));
    std::fs::write(&path, json).expect("書ける");
    Placement::Trajectory { path, log: None }
}

fn render(dir: &Path, preset: &Preset, output: &str) -> (Outcome, Vec<f32>) {
    let request = Request {
        input: dir.join("in.wav"),
        output: dir.join(output),
        placement: placement(dir, preset, output),
        tail: TailMode::Preserve,
        gain: preset.chain_settings().master_gain,
        overwrite: Overwrite::Deny,
        engine_policy: TestEnginePolicy::Allow,
    };
    let outcome = render_file_with_chain(&request, &preset.chain_settings()).expect("変換");
    let bytes = std::fs::read(&request.output).expect("読める");
    let data = bytes
        .windows(4)
        .position(|w| w == b"data")
        .expect("data chunk");
    let samples = bytes[data + 8..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    (outcome, samples)
}

const EIGHT_SECONDS: u32 = 384_000;

/// interleaved の stereo で、`center` frame の前後 0.1 秒の左右のエネルギー。
fn energy(samples: &[f32], center: usize) -> (f32, f32) {
    samples[(center - 4_800) * 2..(center + 4_800) * 2]
        .as_chunks::<2>()
        .0
        .iter()
        .fold((0.0, 0.0), |(l, r), [x, y]| (l + x * x, r + y * y))
}

/// 全 preset を書いて読み直しても、同じ入力からの出力は 1e-6 以内で、ceiling を超えない。
#[test]
fn every_bundled_preset_reproduces_its_output() {
    let dir = tempfile::tempdir().expect("作れる");
    // 同梱の設定で最大になる入力を含める: フルスケールの雑音。Orbit の 1 周（8 秒）が入る長さ。
    let input: Vec<f32> =
        audio_core::fixtures::noise(EIGHT_SECONDS, audio_core::fixtures::NOISE_SEED)
            .expect("seed は 0 でない")
            .iter()
            .map(|v| v / audio_core::fixtures::AMPLITUDE)
            .collect();
    let bytes = audio_core::fixtures::encode_wav_f32(&input).expect("作れる");
    std::fs::write(dir.path().join("in.wav"), bytes).expect("書ける");

    let presets = preset::bundled().expect("読める");
    assert_eq!(presets.len(), 4, "同梱は 4 つ");
    for original in presets {
        let id = original.id();
        let reloaded = Preset::parse(&original.to_json().expect("書ける")).expect("読める");
        let (first, a) = render(dir.path(), &original, &format!("{id}.a.wav"));
        let (second, b) = render(dir.path(), &reloaded, &format!("{id}.b.wav"));
        assert_eq!(first.lengths, second.lengths, "{id}");
        assert_eq!(a.len(), b.len(), "{id}");
        assert!(
            a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-6),
            "{id}: 同じ出力"
        );
        assert!(
            a.iter().all(|v| v.is_finite() && v.abs() <= 0.891_252),
            "{id}: ceiling 以下"
        );
        assert!(a.iter().any(|v| v.abs() > 0.01), "{id}: 無音でない");
        if original.trajectory().is_some() {
            // 2 秒で右、6 秒で左。
            let (left, right) = energy(&a, 96_000);
            assert!(right > left, "{id}: 2 秒は右 ({left} {right})");
            let (left, right) = energy(&a, 288_000);
            assert!(left > right, "{id}: 6 秒は左 ({left} {right})");
        }
    }
}
