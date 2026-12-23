//! Live の制御と録音の接続（e06-record-routing の record-export、Issue #96）。
//!
//! 実機の代わりに `live_audio` の fake の backend を使い、WAV は一時ディレクトリに書く。
//! feature `live` のときだけ走る。

#![cfg(feature = "live")]

mod support;

use live_audio::{Direction, LiveState, StreamErrorKind};
use support::{Faulty, Rig, request, stalled};
use voice_compass_lib::dto::{
    EngineState, RecordedFileState, RecordingFailureCause, RecordingState,
};
use voice_compass_lib::error::ErrorCode;

#[test]
fn a_recording_reports_its_start_and_one_result_that_matches_the_file() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    rig.controller
        .start_recording(&request(&path))
        .expect("開始");
    let events = rig.events.recordings();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].state, RecordingState::Recording);
    assert_eq!(events[0].result, None);
    rig.steps(10);

    rig.controller.stop_recording();
    let result = rig.finished();
    assert_eq!(result.failure, None);
    assert_eq!(result.files.len(), 1, "{result:?}");
    assert_eq!(result.files[0].state, RecordedFileState::Complete);
    assert_eq!(result.files[0].path, path);
    assert_eq!(result.saved_frames, result.files[0].frames);
    assert_eq!(u64::from(frames_of(&path)), result.saved_frames);
    assert!(result.saved_frames > 0, "音が入る");
    rig.steps(20);
    assert_eq!(rig.events.recordings(), [], "結果は 1 回だけ");
    assert_eq!(rig.state(), LiveState::Running, "Live は変わらない");
}

fn frames_of(path: &str) -> u32 {
    hound::WavReader::open(path).expect("開ける").duration()
}

#[test]
fn recording_does_not_unmute_the_monitor() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    rig.controller
        .start_recording(&request(&path))
        .expect("開始");
    for _ in 0..10 {
        assert!(rig.step(0.5).iter().all(|&v| v == 0.0), "ミュートのまま");
    }
}

#[test]
fn recording_needs_a_running_session() {
    let mut rig = Rig::new();
    let path = rig.path("take.wav");
    let error = rig
        .controller
        .start_recording(&request(&path))
        .expect_err("停止中");
    assert_eq!(error.code, ErrorCode::LiveNotRunning, "{error}");
    rig.controller.stop_recording();
    assert_eq!(rig.entries(), Vec::<String>::new(), "何も作らない");
    assert_eq!(rig.events.recordings(), []);
}

#[test]
fn an_existing_file_is_refused_unless_overwrite_is_requested() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    std::fs::write(&path, b"original").expect("書ける");
    let error = rig
        .controller
        .start_recording(&request(&path))
        .expect_err("既存");
    assert_eq!(error.code, ErrorCode::OutputExists, "{error}");
    assert_eq!(error.details["operation"], "record", "{error}");
    assert_eq!(rig.events.recordings(), [], "始まらない");
    assert_eq!(rig.entries(), ["take.wav"]);

    let mut replace = request(&path);
    replace.overwrite = true;
    rig.controller.start_recording(&replace).expect("上書き");
    rig.steps(5);
    assert_eq!(std::fs::read(&path).expect("読める"), b"original", "録音中");
    rig.controller.stop_recording();
    let result = rig.finished();
    assert_eq!(result.failure, None);
    assert_eq!(u64::from(frames_of(&path)), result.saved_frames);
}

#[test]
fn a_second_recording_is_refused_while_one_is_active() {
    let mut rig = Rig::running();
    rig.controller
        .start_recording(&request(&rig.path("a.wav")))
        .expect("開始");
    let error = rig
        .controller
        .start_recording(&request(&rig.path("b.wav")))
        .expect_err("録音中");
    assert_eq!(error.code, ErrorCode::RecordingBusy, "{error}");
    assert_eq!(rig.entries(), ["a.part.wav"]);
}

#[test]
fn stopping_live_finishes_the_recording_and_reports_it_once() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    rig.controller
        .start_recording(&request(&path))
        .expect("開始");
    rig.steps(5);
    rig.events.recordings();

    rig.controller.stop().expect("停止");
    let result = rig.finished();
    assert_eq!(result.failure, None);
    assert_eq!(result.files[0].state, RecordedFileState::Complete);
    assert_eq!(u64::from(frames_of(&path)), result.saved_frames);
    rig.steps(10);
    assert_eq!(rig.events.recordings(), []);
}

#[test]
fn a_fault_saves_a_partial_file_and_reports_it_once() {
    let mut rig = Rig::running();
    rig.controller
        .start_recording(&request(&rig.path("take.wav")))
        .expect("開始");
    rig.steps(5);
    rig.events.recordings();

    assert!(
        rig.backend()
            .emit_error(Direction::Input, StreamErrorKind::DeviceLost)
    );
    let result = rig.finished();
    let failure = result.failure.expect("中断");
    assert_eq!(failure.cause, RecordingFailureCause::Interrupted);
    assert_eq!(result.files[0].path, rig.path("take.partial.wav"));
    assert_eq!(result.files[0].state, RecordedFileState::Partial);
    assert_eq!(
        u64::from(frames_of(&result.files[0].path)),
        result.saved_frames
    );
    rig.steps(10);
    assert_eq!(rig.events.recordings(), []);
}

/// writer が遅れている間に Live を止めて始め直しても、前の録音の結果は失われず 1 回だけ届く。
#[test]
fn a_restart_while_the_writer_is_busy_keeps_the_result() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    let (storage, entered, release) = stalled();
    rig.controller
        .start_recording_with(&request(&path), storage)
        .expect("開始");
    rig.steps(5);
    entered.recv().expect("writer が書き始めた");
    rig.controller.stop().expect("停止");
    rig.controller
        .start(&support::live_request())
        .expect("再開始");
    rig.run_until_running();
    rig.events.recordings();

    let error = rig
        .controller
        .start_recording(&request(&rig.path("next.wav")))
        .expect_err("前の録音を保存している");
    assert_eq!(error.code, ErrorCode::RecordingBusy, "{error}");

    release.send(()).expect("writer が待っている");
    let result = rig.finished();
    assert_eq!(result.failure, None);
    assert_eq!(u64::from(frames_of(&path)), result.saved_frames);
    rig.steps(10);
    assert_eq!(rig.events.recordings(), [], "1 回だけ");
    // 後片付けの後は、次の録音を始められる。
    rig.controller
        .start_recording(&request(&rig.path("next.wav")))
        .expect("次の録音");
}

#[test]
fn shutdown_finalizes_the_recording_without_events() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    rig.controller
        .start_recording(&request(&path))
        .expect("開始");
    rig.steps(5);
    rig.events.recordings();

    rig.controller.shutdown();
    assert!(frames_of(&path) > 0, "確定している");
    assert_eq!(rig.entries(), ["take.wav"]);
    assert_eq!(rig.events.recordings(), []);
    assert_eq!(rig.events.states().last(), Some(&EngineState::Running));
}

#[test]
fn shutdown_after_a_fault_waits_for_the_partial_file() {
    let mut rig = Rig::running();
    let (storage, entered, release) = stalled();
    rig.controller
        .start_recording_with(&request(&rig.path("take.wav")), storage)
        .expect("開始");
    rig.steps(5);
    entered.recv().expect("writer が書き始めた");
    assert!(
        rig.backend()
            .emit_error(Direction::Output, StreamErrorKind::DeviceLost)
    );
    rig.step(0.0);
    assert_eq!(rig.state(), LiveState::Faulted);
    release.send(()).expect("writer が待っている");

    rig.controller.shutdown();
    assert!(frames_of(&rig.path("take.partial.wav")) > 0, "確定している");
}

#[test]
fn a_drop_of_the_controller_finalizes_the_recording() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    rig.controller
        .start_recording(&request(&path))
        .expect("開始");
    rig.steps(5);
    let Rig {
        controller,
        directory,
        ..
    } = rig;
    drop(controller);
    assert!(frames_of(&path) > 0, "確定している");
    drop(directory);
}

/// 試験用の書き込み先は、止めない場合は通常のファイルと同じである。
#[test]
fn the_test_storage_writes_a_normal_file() {
    let mut rig = Rig::running();
    let path = rig.path("take.wav");
    rig.controller
        .start_recording_with(&request(&path), Faulty::default())
        .expect("開始");
    rig.steps(5);
    rig.controller.stop_recording();
    assert_eq!(rig.finished().failure, None);
}
