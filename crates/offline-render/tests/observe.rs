//! 進捗の通知と block 境界での取消（Issue #91）。

use std::ops::ControlFlow;
use std::path::Path;

use audio_core::Params;
use audio_io::Overwrite;
use offline_render::convert::{BLOCK_FRAMES, TailMode};
use offline_render::engine::TestEnginePolicy;
use offline_render::job::{
    FailureKind, Placement, Progress, Request, TrajectorySource, render_file, render_file_observed,
};
use offline_render::output::GainDb;
use tempfile::TempDir;

/// 3 block と半端の長さ。
const FRAMES: usize = 3 * BLOCK_FRAMES + 100;

/// 48kHz mono float32 の入力を作る。
fn write_input(path: &Path) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("入力を作れる");
    for i in 0..FRAMES {
        let sample = if i % 2 == 0 { 0.25 } else { -0.25 };
        writer.write_sample(sample).expect("書ける");
    }
    writer.finalize().expect("確定できる");
}

fn request(dir: &Path, placement: Placement) -> Request {
    Request {
        input: dir.join("in.wav"),
        output: dir.join("out.wav"),
        placement,
        tail: TailMode::Preserve,
        gain: GainDb::default(),
        overwrite: Overwrite::Replace,
        engine_policy: TestEnginePolicy::Allow,
    }
}

fn front() -> Placement {
    Placement::Fixed(Params {
        azimuth_deg: 0.0,
        elevation_deg: 0.0,
        distance_m: 1.0,
    })
}

/// ディレクトリの中身（名前と内容）。
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("読める")
        .map(|entry| {
            let entry = entry.expect("entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, std::fs::read(entry.path()).expect("読める"))
        })
        .collect();
    files.sort();
    files
}

#[test]
fn progress_is_reported_before_every_block_and_before_finalizing() {
    let dir = TempDir::new().expect("tempdir");
    write_input(&dir.path().join("in.wav"));
    let mut seen = Vec::new();
    render_file_observed(&request(dir.path(), front()), None, &mut |progress| {
        seen.push(progress);
        ControlFlow::Continue(())
    })
    .expect("変換できる");
    let total = u64::try_from(FRAMES).expect("u64");
    let block = u64::try_from(BLOCK_FRAMES).expect("u64");
    let expected = [0, block, 2 * block, 3 * block, total].map(|processed_frames| Progress {
        processed_frames,
        total_frames: total,
    });
    assert_eq!(seen, expected, "block ごとと確定の直前");
}

#[test]
fn observing_does_not_change_the_output() {
    let dir = TempDir::new().expect("tempdir");
    write_input(&dir.path().join("in.wav"));
    let request = request(dir.path(), front());
    render_file(&request).expect("変換できる");
    let plain = std::fs::read(&request.output).expect("読める");
    render_file_observed(&request, None, &mut |_| ControlFlow::Continue(())).expect("変換できる");
    let observed = std::fs::read(&request.output).expect("読める");
    assert_eq!(plain, observed, "同じ出力");
}

/// `stop_at` 回目の通知で取り消し、ディレクトリが元のままであることを確かめる。
fn assert_cancel_leaves_no_trace(placement: Placement, stop_at: usize) {
    let dir = TempDir::new().expect("tempdir");
    write_input(&dir.path().join("in.wav"));
    std::fs::write(
        dir.path().join("path.json"),
        r#"{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}]}"#,
    )
    .expect("軌跡を書ける");
    for name in ["out.wav", "out.positions.jsonl", "out.trajectory.json"] {
        std::fs::write(dir.path().join(name), b"before").expect("書ける");
    }
    let before = files(dir.path());
    let placement = match placement {
        Placement::Trajectory { log, .. } => Placement::Trajectory {
            path: dir.path().join("path.json"),
            log,
        },
        other => other,
    };
    let mut calls = 0;
    let error = render_file_observed(&request(dir.path(), placement), None, &mut |_| {
        calls += 1;
        if calls == stop_at {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .expect_err("取り消した");
    assert_eq!(error.kind(), FailureKind::Cancelled, "{error}");
    assert_eq!(calls, stop_at, "取消の後は呼ばない");
    assert_eq!(
        files(dir.path()),
        before,
        "既存の出力は不変で一時ファイルもない"
    );
}

#[test]
fn cancel_at_a_block_boundary_keeps_the_existing_output() {
    // 最初の block の前、途中の block、確定の直前。
    for stop_at in [1, 3, 5] {
        assert_cancel_leaves_no_trace(front(), stop_at);
    }
}

#[test]
fn cancel_keeps_the_existing_sidecar_files() {
    for stop_at in [2, 5] {
        let placement = Placement::Trajectory {
            path: "path.json".into(),
            log: None,
        };
        assert_cancel_leaves_no_trace(placement, stop_at);
    }
}

/// 左から右へ 1 回動く軌跡。
const PASS: &str = r#"{"schema_version":1,"keyframes":[
    {"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":1},
    {"time_s":0.06,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}]}"#;

#[test]
fn a_trajectory_without_log_writes_the_same_audio_and_only_the_wav() {
    let dir = TempDir::new().expect("tempdir");
    write_input(&dir.path().join("in.wav"));
    let path = dir.path().join("path.json");
    std::fs::write(&path, PASS).expect("書ける");
    let logged = Placement::Trajectory {
        path: path.clone(),
        log: None,
    };
    render_file(&request(dir.path(), logged)).expect("変換できる");
    let expected = std::fs::read(dir.path().join("out.wav")).expect("読める");
    for name in ["out.wav", "out.positions.jsonl", "out.trajectory.json"] {
        std::fs::remove_file(dir.path().join(name)).expect("消せる");
    }

    for source in [
        TrajectorySource::File(path),
        TrajectorySource::Json(PASS.to_owned()),
    ] {
        let placement = Placement::TrajectoryWithoutLog(source);
        render_file(&request(dir.path(), placement)).expect("変換できる");
        let names: Vec<_> = files(dir.path())
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            ["in.wav", "out.wav", "path.json"],
            "ログも写しもない"
        );
        let output = std::fs::read(dir.path().join("out.wav")).expect("読める");
        assert_eq!(output, expected, "同じ音");
    }
}

#[test]
fn a_trajectory_without_log_is_still_checked() {
    let dir = TempDir::new().expect("tempdir");
    write_input(&dir.path().join("in.wav"));
    let late = PASS.replace("0.06", "60");
    for (source, kind) in [
        (TrajectorySource::Json(late), FailureKind::Input),
        (TrajectorySource::Json("{}".to_owned()), FailureKind::Input),
        (
            TrajectorySource::File(dir.path().join("none.json")),
            FailureKind::Io,
        ),
        (
            TrajectorySource::File(dir.path().join("out.wav")),
            FailureKind::Input,
        ),
    ] {
        let placement = Placement::TrajectoryWithoutLog(source);
        let error = render_file(&request(dir.path(), placement)).expect_err("拒否する");
        assert_eq!(error.kind(), kind, "{error}");
    }
    assert!(!dir.path().join("out.wav").exists(), "出力を作らない");
}
