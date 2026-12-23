//! 書き出し先と読み込むファイルの重なり（Issue #58）。

use std::path::Path;

use audio_io::Overwrite;
use offline_render::convert::TailMode;
use offline_render::engine::TestEnginePolicy;
use offline_render::job::{JobError, Placement, Request, TrajectorySource, render_file};
use offline_render::output::GainDb;
use tempfile::TempDir;

const TRAJECTORY: &str = r#"{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":0,"elevation_deg":0,"distance_m":1}]}"#;

/// 48kHz mono float32 の短い入力を作る。
fn write_input(path: &Path) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("入力を作れる");
    for _ in 0..100 {
        writer.write_sample(0.25_f32).expect("書ける");
    }
    writer.finalize().expect("確定できる");
}

/// 位置ログを書かない変換（デスクトップアプリ）でも、未作成のディレクトリを経由して軌跡の
/// ファイルを出力に指定したら拒否する。
#[test]
fn a_trajectory_file_reached_through_a_missing_directory_is_not_overwritten() {
    let dir = TempDir::new().expect("tempdir");
    let input = dir.path().join("in.wav");
    write_input(&input);
    let trajectory = dir.path().join("t.json");
    std::fs::write(&trajectory, TRAJECTORY).expect("書ける");
    let request = Request {
        input,
        output: dir.path().join("missing/../t.json"),
        placement: Placement::TrajectoryWithoutLog(TrajectorySource::File(trajectory.clone())),
        tail: TailMode::Preserve,
        gain: GainDb::default(),
        overwrite: Overwrite::Replace,
        engine_policy: TestEnginePolicy::Allow,
    };

    let result = render_file(&request);

    assert_eq!(
        std::fs::read(&trajectory).expect("読める"),
        TRAJECTORY.as_bytes(),
        "軌跡は変わらない"
    );
    let error = result.expect_err("拒否する");
    assert!(matches!(error, JobError::PathConflict(_)), "{error:?}");
    assert!(
        !dir.path().join("missing").exists(),
        "ディレクトリを作らない"
    );
}
