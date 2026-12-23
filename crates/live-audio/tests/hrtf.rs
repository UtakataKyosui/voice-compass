//! 本物の Steam Audio の HRTF をライブ経路に通す（Issue #66）。SDK が要るので feature の試験にする。
#![cfg(feature = "steam-audio")]

use audio_core::Params;
use live_audio::fake::{FakeBackend, ManualRunner, device, range_48k};
use live_audio::{
    Direction, InputSamples, OutputSamples, Pipeline, PipelineConfig, Progress, SampleType,
    Settings, hrtf_factory,
};

/// 方位 `azimuth_deg` に置いた 1kHz をライブ経路に通し、起動の後の左右のエネルギーを返す。
fn energies(azimuth_deg: f32) -> (f32, f32) {
    let backend = FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ]);
    let runner = ManualRunner::default();
    let settings = Settings {
        position: Params {
            azimuth_deg,
            elevation_deg: 0.0,
            distance_m: 1.0,
        },
        ..Settings::default()
    };
    let mut pipeline = Pipeline::open(
        &backend,
        &PipelineConfig {
            input_device: Some("mic".to_owned()),
            output_device: Some("phones".to_owned()),
            ..PipelineConfig::default()
        },
        &mut runner.clone(),
        hrtf_factory(),
        settings,
        |ring| ring,
    )
    .expect("開ける");
    let block: Vec<f32> = (0..480_u16)
        .map(|n| 0.3 * (std::f32::consts::TAU * f32::from(n % 48) / 48.0).sin())
        .collect();
    let (mut left, mut right) = (0.0_f32, 0.0_f32);
    for step in 0..100 {
        pipeline.advance().expect("進む");
        assert!(
            backend.feed_input(InputSamples::F32(&block)),
            "入力は開始している"
        );
        runner.pump().expect("HRTF");
        if pipeline.advance().expect("進む") == Progress::Running {
            let mut buffer = vec![0.0_f32; 960];
            assert!(
                backend.drain_output(OutputSamples::F32(&mut buffer)),
                "出力は開始している"
            );
            if step > 10 {
                for [l, r] in buffer.as_chunks::<2>().0 {
                    left += l * l;
                    right += r * r;
                }
            }
        }
    }
    assert_eq!(
        pipeline.output_ring().stats().underflow_events,
        0,
        "途切れない"
    );
    assert!(!pipeline.worker_status().failed(), "DSP は失敗しない");
    (left, right)
}

#[test]
fn a_source_on_the_right_is_louder_in_the_right_ear_and_vice_versa() {
    let (left, right) = energies(90.0);
    assert!(right > left && right > 0.0, "右: {left} {right}");
    let (left, right) = energies(-90.0);
    assert!(left > right && left > 0.0, "左: {left} {right}");
}
