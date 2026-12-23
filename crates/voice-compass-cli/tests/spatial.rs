//! 空間化の受け入れ条件（Issue #45）。
//!
//! feature `steam-audio` では実際の HRTF を、なしでは代替 processor を検査する。代替の検査は
//! 配線の確認で、HRTF の合格判定ではない。

use audio_core::{Params, SAMPLE_PEAK_CEILING};
use voice_compass_cli::convert::{FrameSink, RenderError, TailMode, convert};
use voice_compass_cli::engine::{self, EngineKind, TestEnginePolicy};
use voice_compass_cli::output::{GainDb, OutputStage};

#[derive(Default)]
struct Collected(Vec<f32>, Vec<f32>);

impl FrameSink for Collected {
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
        self.0.extend_from_slice(left);
        self.1.extend_from_slice(right);
        Ok(())
    }
}

/// 1 秒の雑音を `azimuth_deg`、距離 1 m に置き、(左の energy, 右の energy) を返す。
fn energies(azimuth_deg: f32) -> (f64, f64) {
    energies_at(azimuth_deg, 1.0)
}

fn energies_at(azimuth_deg: f32, distance_m: f32) -> (f64, f64) {
    let input = audio_core::fixtures::noise(48_000, audio_core::fixtures::NOISE_SEED)
        .expect("seed は 0 でない");
    let mut engine = engine::create(TestEnginePolicy::Allow).expect("作れる");
    let mut sink = Collected::default();
    let mut stage = OutputStage::new(&mut sink, GainDb::default()).expect("作れる");
    let params = Params {
        azimuth_deg,
        elevation_deg: 0.0,
        distance_m,
    };
    let lengths = convert(
        &mut input.as_slice(),
        engine.processor.as_mut(),
        &params,
        TailMode::Preserve,
        &mut stage,
    )
    .expect("変換できる");
    assert_eq!(
        lengths.output_frames,
        lengths.input_frames + lengths.tail_frames,
        "preserve の長さ"
    );
    let energy = |x: &[f32]| {
        assert!(
            x.iter()
                .all(|v| v.is_finite() && v.abs() <= SAMPLE_PEAK_CEILING),
            "有限で上限以下"
        );
        x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>()
    };
    (energy(&sink.0), energy(&sink.1))
}

#[test]
fn energy_ratio_is_reversed_between_plus_and_minus_90_degrees() {
    let (right_l, right_r) = energies(90.0);
    let (left_l, left_r) = energies(-90.0);
    assert!(right_r > right_l, "+90 は右が大きい: {right_l} {right_r}");
    assert!(left_l > left_r, "-90 は左が大きい: {left_l} {left_r}");
}

#[test]
fn engine_name_tells_hrtf_and_test_engine_apart() {
    let engine = engine::create(TestEnginePolicy::Allow).expect("作れる");
    let expected = if cfg!(feature = "steam-audio") {
        ("steam-audio-4.8.1", EngineKind::Hrtf)
    } else {
        ("test-pan-not-hrtf", EngineKind::Test)
    };
    assert_eq!((engine.name, engine.kind), expected, "名前と種類");
}

#[cfg(not(feature = "steam-audio"))]
#[test]
fn without_hrtf_the_default_policy_fails() {
    let error = engine::create(TestEnginePolicy::default()).expect_err("黙って代替を使わない");
    assert_eq!(error, engine::EngineError::HrtfUnavailable, "理由");
}

/// どちらの processor でも、距離は出力の振幅を `min(1, 1/d)` 倍にする（Issue #53）。
#[test]
fn distance_scales_the_energy_by_the_square_of_the_gain() {
    let (near_l, near_r) = energies_at(90.0, 1.0);
    for (distance_m, gain) in [(0.1, 1.0), (2.0, 0.5), (10.0, 0.1)] {
        let (l, r) = energies_at(90.0, distance_m);
        for (far, near) in [(l, near_l), (r, near_r)] {
            assert!(
                (far / near - gain * gain).abs() < 1e-4,
                "{distance_m} m: {far} / {near}"
            );
        }
    }
}
