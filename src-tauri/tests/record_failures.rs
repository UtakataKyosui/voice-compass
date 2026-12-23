//! 録音の失敗の扱い（e06-record-routing の routing-failures、Issue #100）。
//!
//! 通知する内容（ファイル名、frames、原因）が、ディスクに残った内容と一致することを確かめる。
//! 失敗は差し替えた書き込み先と fake の backend で起こし、実際のディスク満杯や切断は使わない。
//! feature `live` のときだけ走る。

#![cfg(feature = "live")]

mod support;

use std::io;

use live_audio::{Direction, LiveState, StreamErrorKind};
use support::{Fault, Faulty, Rig, live_request, request, stalled};
use voice_compass_lib::dto::{RecordedFileState, RecordingFailureCause, RecordingResult};
use voice_compass_lib::error::ErrorCode;

fn frames_of(path: &str) -> u64 {
    u64::from(hound::WavReader::open(path).expect("開ける").duration())
}

/// 通知の内容が、残ったファイルと一致する。
fn assert_matches_the_disk(rig: &Rig, result: &RecordingResult, partial: &str) {
    assert_eq!(result.files.len(), 1, "{result:?}");
    assert_eq!(result.files[0].path, rig.path(partial), "名前");
    assert_eq!(result.files[0].state, RecordedFileState::Partial, "状態");
    assert_eq!(result.files[0].frames, result.saved_frames, "合計");
    assert_eq!(
        frames_of(&result.files[0].path),
        result.saved_frames,
        "中身"
    );
    assert_eq!(rig.entries(), [partial], "ほかのファイルはない");
}

fn cause(result: &RecordingResult) -> RecordingFailureCause {
    result.failure.as_ref().expect("失敗").cause
}

/// Live は実行中のままで、monitor に音が出る。
fn assert_live_continues(rig: &mut Rig) {
    assert_eq!(rig.state(), LiveState::Running, "失敗の直後");
    rig.controller.set_muted(false).expect("解除");
    let mut heard = false;
    for _ in 0..20 {
        heard |= rig.step(0.5).iter().any(|&v| v != 0.0);
    }
    assert!(heard, "音が続く");
    assert_eq!(rig.state(), LiveState::Running, "音を出した後");
}

/// 途中で `kind` の書き込みの失敗が起きる録音をして、結果を返す。
fn record_until_write_fails(rig: &mut Rig, kind: io::ErrorKind) -> RecordingResult {
    rig.controller
        .start_recording_with(
            &request(&rig.path("take.wav")),
            Faulty(Fault::FailAfterFirstChunk(kind, 0)),
        )
        .expect("開始");
    rig.finished()
}

#[test]
fn a_full_disk_reports_what_is_on_disk_and_live_continues() {
    let mut rig = Rig::running();
    let result = record_until_write_fails(&mut rig, io::ErrorKind::StorageFull);
    assert_eq!(cause(&result), RecordingFailureCause::DiskFull);
    assert!(result.saved_frames > 0, "{result:?}");
    assert_eq!(result.failure.as_ref().expect("失敗").live_error, None);
    assert_matches_the_disk(&rig, &result, "take.partial.wav");
    assert_live_continues(&mut rig);
}

#[test]
fn losing_the_write_permission_reports_what_is_on_disk_and_live_continues() {
    let mut rig = Rig::running();
    let result = record_until_write_fails(&mut rig, io::ErrorKind::PermissionDenied);
    assert_eq!(cause(&result), RecordingFailureCause::PermissionDenied);
    assert!(result.saved_frames > 0, "{result:?}");
    assert_matches_the_disk(&rig, &result, "take.partial.wav");
    assert_live_continues(&mut rig);
}

#[test]
fn a_denied_destination_creates_no_file_and_live_continues() {
    let mut rig = Rig::running();
    let error = rig
        .controller
        .start_recording_with(
            &request(&rig.path("take.wav")),
            Faulty(Fault::Create(io::ErrorKind::PermissionDenied)),
        )
        .expect_err("拒否");
    assert_eq!(error.code, ErrorCode::PermissionDenied, "{error}");
    assert_eq!(error.details["operation"], "record", "{error}");
    assert_eq!(rig.entries(), Vec::<String>::new());
    assert_eq!(rig.events.recordings(), []);
    assert_live_continues(&mut rig);
}

#[test]
fn a_queue_overrun_reports_what_is_on_disk_and_live_continues() {
    let mut rig = Rig::running();
    let (storage, entered, release) = stalled();
    rig.controller
        .start_recording_with(&request(&rig.path("take.wav")), storage)
        .expect("開始");
    rig.steps(1);
    entered.recv().expect("writer が書き始めた");
    // queue の 96,000 frames を超えるまで流す。1 回は 256 frames である。
    rig.steps(400);
    release.send(()).expect("writer が待っている");

    let result = rig.finished();
    assert_eq!(cause(&result), RecordingFailureCause::QueueOverrun);
    assert!(result.saved_frames >= 96_000, "{result:?}");
    assert_matches_the_disk(&rig, &result, "take.partial.wav");
    assert_live_continues(&mut rig);
}

#[test]
fn a_header_that_cannot_be_finalized_is_reported_as_unfinalized() {
    let mut rig = Rig::running();
    rig.controller
        .start_recording_with(&request(&rig.path("take.wav")), Faulty(Fault::Sync))
        .expect("開始");
    rig.steps(5);
    rig.controller.stop_recording();
    let result = rig.finished();
    assert_eq!(cause(&result), RecordingFailureCause::DiskFull);
    assert_eq!(result.files[0].path, rig.path("take.part.wav"));
    assert_eq!(result.files[0].state, RecordedFileState::Unfinalized);
    assert_eq!(result.saved_frames, 0);
    assert_eq!(rig.entries(), ["take.part.wav"]);
}

/// 切断の録音は、ライブ経路の原因を組み合わせて通知する。
#[test]
fn a_disconnect_reports_the_live_cause_with_the_partial_file() {
    for (kind, code) in [
        (StreamErrorKind::DeviceLost, ErrorCode::DeviceLost),
        (
            StreamErrorKind::PermissionDenied,
            ErrorCode::PermissionDenied,
        ),
    ] {
        let mut rig = Rig::running();
        rig.controller
            .start_recording(&request(&rig.path("take.wav")))
            .expect("開始");
        rig.steps(5);
        assert!(rig.backend().emit_error(Direction::Input, kind));

        let result = rig.finished();
        assert_eq!(cause(&result), RecordingFailureCause::Interrupted);
        let live = result.failure.as_ref().and_then(|f| f.live_error.as_ref());
        assert_eq!(live.map(|error| error.code), Some(code), "{result:?}");
        assert_matches_the_disk(&rig, &result, "take.partial.wav");
    }
}

/// writer が遅れている間に始め直しても、前の中断の原因は失われない。
#[test]
fn the_live_cause_survives_a_restart_before_the_writer_finishes() {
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
    rig.controller.start(&live_request()).expect("再開始");
    rig.run_until_running();
    release.send(()).expect("writer が待っている");

    let result = rig.finished();
    let live = result.failure.as_ref().and_then(|f| f.live_error.as_ref());
    assert_eq!(
        live.map(|error| error.code),
        Some(ErrorCode::DeviceLost),
        "{result:?}"
    );
}

/// 録音の失敗の後は、次の録音を始められる。
#[test]
fn a_new_recording_can_start_after_a_failure() {
    let mut rig = Rig::running();
    record_until_write_fails(&mut rig, io::ErrorKind::StorageFull);
    // 前の受け口が worker から戻るまで経路を進める。
    rig.steps(2);
    rig.controller
        .start_recording(&request(&rig.path("next.wav")))
        .expect("次の録音");
    rig.steps(5);
    rig.controller.stop_recording();
    assert_eq!(rig.finished().failure, None);
}
