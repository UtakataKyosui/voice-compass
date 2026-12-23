//! 変換ジョブの開始、進捗、取消（Issue #92）。
//!
//! HRTF のないビルドでは、試験用の代替を許可した [`RenderJobs`] で流れを確かめる。アプリは
//! 代替を許可しない（`an_app_without_hrtf_fails_instead_of_pretending`）。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use offline_render::engine::TestEnginePolicy;
use tempfile::TempDir;
use voice_compass_lib::dto::{
    PlacementDto, PositionDto, RenderProgressEvent, RenderState, StartRenderRequest, ToneDto,
};
use voice_compass_lib::error::ErrorCode;
use voice_compass_lib::render::{RenderEvents, RenderJobs};

const WAIT: Duration = Duration::from_secs(60);

/// event を channel に送る。`gate` があれば、最初の途中経過で変換のスレッドを止める。
struct Events {
    sender: Mutex<Sender<(Instant, RenderProgressEvent)>>,
    gate: Mutex<Option<Receiver<()>>>,
}

impl RenderEvents for Events {
    fn render_progress(&self, event: RenderProgressEvent) {
        self.sender
            .lock()
            .expect("lock")
            .send((Instant::now(), event))
            .expect("受け取り側がある");
        let gate = self.gate.lock().expect("lock").take();
        if let Some(gate) = gate {
            gate.recv_timeout(WAIT).expect("再開の合図");
        }
    }
}

type Received = Receiver<(Instant, RenderProgressEvent)>;

fn events(gate: Option<Receiver<()>>) -> (Arc<Events>, Received) {
    let (sender, receiver) = channel();
    let events = Events {
        sender: Mutex::new(sender),
        gate: Mutex::new(gate),
    };
    (Arc::new(events), receiver)
}

/// 終わりの event まで受け取る。
fn until_done(receiver: &Received) -> Vec<(Instant, RenderProgressEvent)> {
    let mut all = Vec::new();
    loop {
        let next = receiver.recv_timeout(WAIT).expect("event が届く");
        let done = next.1.state != RenderState::Running;
        all.push(next);
        if done {
            return all;
        }
    }
}

fn last_event(receiver: &Received) -> RenderProgressEvent {
    until_done(receiver).pop().expect("1 件以上").1
}

fn write_input(path: &Path, frames: u32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("入力を作れる");
    for i in 0..frames {
        let sample: i16 = if i % 2 == 0 { 8000 } else { -8000 };
        writer.write_sample(sample).expect("書ける");
    }
    writer.finalize().expect("確定できる");
}

fn request(dir: &Path) -> StartRenderRequest {
    let text = |path: PathBuf| path.to_str().expect("UTF-8").to_owned();
    StartRenderRequest {
        schema_version: 1,
        input: text(dir.join("in.wav")),
        output: text(dir.join("out.wav")),
        placement: PlacementDto::Fixed {
            position: PositionDto {
                azimuth_deg: 90.0,
                elevation_deg: 0.0,
                distance_m: 1.0,
            },
        },
        overwrite: true,
        tone: None,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .expect("読める")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn input(frames: u32) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    write_input(&dir.path().join("in.wav"), frames);
    dir
}

fn jobs() -> RenderJobs {
    RenderJobs::new(TestEnginePolicy::Allow)
}

#[test]
fn a_job_reports_progress_at_most_every_100_ms_and_completes() {
    // 30 秒の入力。
    let dir = input(30 * 48_000);
    let jobs = jobs();
    let (sink, receiver) = events(None);
    let job_id = jobs.start(request(dir.path()), sink).expect("始まる");

    let all = until_done(&receiver);
    let (_, done) = all.last().expect("終わり");
    assert_eq!(done.state, RenderState::Completed, "{done:?}");
    assert_eq!(done.processed_frames, 30 * 48_000, "全部");
    assert_eq!(done.total_frames, 30 * 48_000, "全部");
    assert!(
        all.iter().all(|(_, event)| event.job_id == job_id),
        "同じ job"
    );
    let running: Vec<_> = all[..all.len() - 1].iter().collect();
    assert!(!running.is_empty(), "途中経過がある");
    for pair in running.windows(2) {
        // 受け取った時刻はスレッドの切り替えで前後するので、送った側の間引きの回数を確かめる。
        assert!(
            pair[0].1.processed_frames < pair[1].1.processed_frames,
            "前に進む"
        );
    }
    let elapsed = all[all.len() - 1].0 - all[0].0;
    let limit = elapsed.as_millis() / 100 + 2;
    assert!(
        u128::try_from(running.len()).expect("件数") <= limit,
        "{} 件 / {elapsed:?}",
        running.len()
    );
    assert!(dir.path().join("out.wav").exists(), "出力");
}

#[test]
fn start_returns_while_running_and_only_one_job_runs() {
    let dir = input(48_000);
    fs::write(dir.path().join("out.wav"), b"before").expect("書ける");
    let jobs = jobs();
    let (resume, gate) = channel();
    let (sink, receiver) = events(Some(gate));
    // 変換のスレッドは最初の途中経過で止まるので、ここに戻れば start は待っていない。
    let job_id = jobs.start(request(dir.path()), sink).expect("始まる");
    let (_, first) = receiver.recv_timeout(WAIT).expect("途中経過");
    assert_eq!(first.state, RenderState::Running, "実行中");

    let (other, _other_receiver) = events(None);
    let busy = jobs
        .start(request(dir.path()), other)
        .expect_err("同時には始めない");
    assert_eq!(busy.code, ErrorCode::RenderBusy, "{busy}");

    jobs.cancel(job_id).expect("取り消せる");
    resume.send(()).expect("再開");
    let done = last_event(&receiver);
    assert_eq!(done.state, RenderState::Cancelled, "{done:?}");
    assert_eq!(done.error, None, "取消はエラーでない");
    assert_eq!(
        fs::read(dir.path().join("out.wav")).expect("読める"),
        b"before",
        "既存の出力は不変"
    );
    assert_eq!(
        names(dir.path()),
        ["in.wav", "out.wav"],
        "一時ファイルはない"
    );

    let finished = jobs.cancel(job_id).expect_err("終わった job");
    assert_eq!(finished.code, ErrorCode::UnknownJob, "{finished}");
    let (next, next_receiver) = events(None);
    assert_eq!(
        jobs.start(request(dir.path()), next)
            .expect("次を始められる"),
        job_id + 1,
        "新しい番号"
    );
    assert_eq!(
        last_event(&next_receiver).state,
        RenderState::Completed,
        "完了"
    );
}

#[test]
fn shutdown_cancels_the_running_job_and_waits_for_it() {
    let dir = input(600 * 48_000);
    let jobs = jobs();
    let (sink, receiver) = events(None);
    jobs.start(request(dir.path()), sink).expect("始まる");
    receiver.recv_timeout(WAIT).expect("途中経過");

    jobs.shutdown();

    assert_eq!(names(dir.path()), ["in.wav"], "出力も一時ファイルもない");
    assert!(
        receiver
            .try_iter()
            .all(|(_, event)| event.state == RenderState::Running),
        "終了中は終わりの event を送らない"
    );
}

#[test]
fn no_job_starts_while_live_is_running() {
    let dir = input(1000);
    let jobs = jobs();
    let hold = jobs.live_gate().acquire().expect("変換がなければ取れる");
    let (sink, _receiver) = events(None);
    let error = jobs.start(request(dir.path()), sink).expect_err("拒否する");
    assert_eq!(error.code, ErrorCode::LiveRunning, "{error}");
    assert_eq!(names(dir.path()), ["in.wav"], "何も作らない");

    drop(hold);
    let (sink, receiver) = events(None);
    jobs.start(request(dir.path()), sink)
        .expect("停止後は始められる");
    assert_eq!(last_event(&receiver).state, RenderState::Completed, "完了");
}

/// 1 件を実行して、失敗の code を返す。
fn failure(jobs: &RenderJobs, request: StartRenderRequest) -> Option<ErrorCode> {
    let (sink, receiver) = events(None);
    jobs.start(request, sink).expect("job_id は返る");
    let done = last_event(&receiver);
    done.error.map(|error| error.code)
}

#[test]
fn failures_carry_their_code_and_create_no_output() {
    let dir = input(1000);
    let jobs = jobs();
    let base = request(dir.path());
    let trajectory = |json: &str| StartRenderRequest {
        placement: PlacementDto::TrajectoryJson {
            json: json.to_owned(),
        },
        ..base.clone()
    };
    let cases = [
        (
            StartRenderRequest {
                input: base.output.clone(),
                output: base.input.clone(),
                overwrite: false,
                ..base.clone()
            },
            ErrorCode::IoFailed,
        ),
        (
            StartRenderRequest {
                output: base.input.clone(),
                ..base.clone()
            },
            ErrorCode::PathConflict,
        ),
        (trajectory("{}"), ErrorCode::InvalidTrajectory),
    ];
    for (request, code) in cases {
        assert_eq!(failure(&jobs, request), Some(code), "{code:?}");
    }
    assert_eq!(names(dir.path()), ["in.wav"], "何も作らない");

    fs::write(dir.path().join("out.wav"), b"before").expect("書ける");
    let keep = StartRenderRequest {
        overwrite: false,
        ..base
    };
    assert_eq!(
        failure(&jobs, keep),
        Some(ErrorCode::OutputExists),
        "上書きしない"
    );
    assert_eq!(
        fs::read(dir.path().join("out.wav")).expect("読める"),
        b"before",
        "不変"
    );
}

#[test]
fn a_trajectory_and_a_tone_render_only_the_wav() {
    let dir = input(48_000);
    let path = dir.path().join("path.json");
    let json = r#"{"schema_version":1,"keyframes":[
        {"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":1},
        {"time_s":1,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}]}"#;
    fs::write(&path, json).expect("書ける");
    let jobs = jobs();
    let request = StartRenderRequest {
        placement: PlacementDto::TrajectoryFile {
            path: path.to_str().expect("UTF-8").to_owned(),
        },
        tone: Some(ToneDto {
            low_db: 2.0,
            high_db: -1.0,
            reverb_wet: 0.05,
            master_gain_db: -12.0,
        }),
        ..request(dir.path())
    };
    assert_eq!(failure(&jobs, request), None, "成功");
    assert_eq!(
        names(dir.path()),
        ["in.wav", "out.wav", "path.json"],
        "位置ログと写しは書かない"
    );
}

#[cfg(not(feature = "steam-audio"))]
#[test]
fn an_app_without_hrtf_fails_instead_of_pretending() {
    let dir = input(1000);
    let jobs = RenderJobs::new(TestEnginePolicy::Deny);
    assert_eq!(
        failure(&jobs, request(dir.path())),
        Some(ErrorCode::HrtfUnavailable),
        "代替で変換しない"
    );
    assert_eq!(names(dir.path()), ["in.wav"], "出力を作らない");
}

#[cfg(feature = "steam-audio")]
#[test]
fn an_app_with_hrtf_renders_with_the_deny_policy() {
    let dir = TempDir::new().expect("tempdir");
    write_tone(&dir.path().join("in.wav"));
    let jobs = RenderJobs::new(TestEnginePolicy::Deny);
    assert_eq!(failure(&jobs, request(dir.path())), None, "HRTF で変換する");
    let mut reader = hound::WavReader::open(dir.path().join("out.wav")).expect("出力");
    assert_eq!(reader.spec().channels, 2, "バイノーラル");
    let samples: Vec<f32> = reader
        .samples::<f32>()
        .map(|sample| sample.expect("読める"))
        .collect();
    let energy = |channel: usize| -> f32 {
        samples
            .iter()
            .skip(channel)
            .step_by(2)
            .map(|sample| sample * sample)
            .sum()
    };
    // 方位角 +90 度は右。
    assert!(
        energy(1) > energy(0),
        "右が大きい: L={} R={}",
        energy(0),
        energy(1)
    );
}

/// 左右の差を確かめる入力（1 秒、周期 48 frame の正弦波）。
#[cfg(feature = "steam-audio")]
fn write_tone(path: &Path) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("入力を作れる");
    for i in 0..48_000_u32 {
        let step = f32::from(u16::try_from(i % 48).expect("48 未満"));
        let sample = 0.25 * (std::f32::consts::TAU * step / 48.0).sin();
        writer.write_sample(sample).expect("書ける");
    }
    writer.finalize().expect("確定できる");
}

#[test]
fn only_the_output_of_a_completed_job_can_be_revealed() {
    let dir = input(1000);
    let jobs = jobs();
    let mut shown = Vec::new();
    let mut reveal = |job_id| {
        jobs.reveal(job_id, |path| {
            shown.push(path.to_owned());
            Ok(())
        })
        .map_err(|error| error.code)
    };

    assert_eq!(reveal(1), Err(ErrorCode::UnknownJob), "始める前");
    let mut failing = request(dir.path());
    failing.input.push_str(".missing");
    let (sink, receiver) = events(None);
    let failed = jobs.start(failing, sink).expect("始まる");
    assert_eq!(last_event(&receiver).state, RenderState::Failed, "失敗");
    let (sink, receiver) = events(None);
    let completed = jobs.start(request(dir.path()), sink).expect("始まる");
    assert_eq!(last_event(&receiver).state, RenderState::Completed, "完了");

    assert_eq!(reveal(failed), Err(ErrorCode::UnknownJob), "失敗した job");
    assert_eq!(reveal(completed), Ok(()), "完了した job");
    let output = dir.path().join("out.wav");
    let expected = fs::canonicalize(&output).expect("絶対パス");
    fs::remove_file(&output).expect("消せる");
    assert_eq!(reveal(completed), Err(ErrorCode::IoFailed), "出力がない");
    assert_eq!(shown, [expected], "表示するのは出力だけ");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn finder_is_reported_as_unsupported_elsewhere() {
    let error = voice_compass_lib::reveal::in_finder(Path::new("/tmp/out.wav"))
        .expect_err("成功に見せない");
    assert_eq!(error.code, ErrorCode::NotSupported, "{error}");
}
