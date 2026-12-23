//! monitor と録音の分離、停止と Faulted での確定（Issue #99）。fake backend と一時ディレクトリで行う。

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::{Fault, Faulty, backend, config, stalled, wait_until};
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor};
use live_audio::{
    Direction, InputSamples, LiveError, LiveSession, LiveState, OutputSamples, PipelineConfig,
    ProcessorFactory, ReverbWet, Settings, StreamErrorKind,
};
use live_capture::{CaptureError, Recorder};
use live_record::{FailureCause, FileState, RecordError, RecordOptions, RecordReport};
use tempfile::TempDir;

/// 1 回の callback の frames。
const CALLBACK: usize = 480;

/// 仮想時間で進めるライブ経路。入力は frame ごとに変わる値で、左右も違う。
struct Rig {
    session: LiveSession<FakeBackend, ManualRunner, PanProcessor>,
    runner: ManualRunner,
    now: Duration,
    fed: u16,
}

impl Rig {
    fn new() -> Self {
        let runner = ManualRunner::default();
        let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
        let mut session = LiveSession::new(backend(), runner.clone(), factory);
        let mut settings = Settings::default();
        settings.position.azimuth_deg = 45.0;
        session.update_settings(settings).expect("有効");
        Self {
            session,
            runner,
            now: Duration::ZERO,
            fed: 0,
        }
    }

    fn running() -> Self {
        let mut rig = Self::new();
        rig.session
            .start(&PipelineConfig {
                reverb: ReverbWet::new(0.15).expect("範囲内"),
                ..config()
            })
            .expect("開始");
        for _ in 0..5 {
            rig.tick();
        }
        assert_eq!(rig.session.state(), LiveState::Running, "Running");
        rig
    }

    fn drain(&self, frames: usize) -> Vec<[f32; 2]> {
        let mut buffer = vec![9.0_f32; frames * 2];
        if !self
            .session
            .backend()
            .drain_output(OutputSamples::F32(&mut buffer))
        {
            return Vec::new();
        }
        buffer.as_chunks::<2>().0.to_vec()
    }

    fn poll(&mut self) -> LiveState {
        self.now += Duration::from_millis(10);
        self.session.poll(self.now)
    }

    /// 入力、DSP、出力、poll を 1 周し、monitor に出た値を返す。
    fn tick(&mut self) -> Vec<[f32; 2]> {
        let input: Vec<f32> = (0..CALLBACK)
            .map(|_| {
                self.fed = (self.fed + 1) % 997;
                f32::from(self.fed) / 997.0 - 0.5
            })
            .collect();
        self.session.backend().feed_input(InputSamples::F32(&input));
        self.runner.pump().expect("DSP は失敗しない");
        let played = self.drain(CALLBACK);
        self.poll();
        played
    }

    fn ticks(&mut self, count: usize) -> Vec<[f32; 2]> {
        (0..count).flat_map(|_| self.tick()).collect()
    }
}

/// WAV の形式を確かめて frame を読む。
fn read(path: &Path) -> Vec<[f32; 2]> {
    let mut reader = hound::WavReader::open(path).expect("開ける");
    let spec = reader.spec();
    assert_eq!(
        (spec.channels, spec.sample_rate, spec.bits_per_sample),
        (2, 48_000, 32),
        "形式"
    );
    let samples: Vec<f32> = reader.samples().map(|s| s.expect("読める")).collect();
    samples.as_chunks::<2>().0.to_vec()
}

fn bits(frames: &[[f32; 2]]) -> Vec<[u32; 2]> {
    frames
        .iter()
        .map(|[l, r]| [l.to_bits(), r.to_bits()])
        .collect()
}

/// writer の終了を待って結果を受け取る。
fn finished(recorder: &mut Recorder, rig: &mut Rig) -> RecordReport {
    let mut report = None;
    wait_until("録音の確定", || {
        report = recorder.take_finished(&mut rig.session);
        report.is_some()
    });
    assert!(!recorder.is_active(), "受け取った後");
    report.expect("待った")
}

/// 1 本の、失敗のない録音の frame。
fn completed(report: &RecordReport, target: &Path) -> Vec<[f32; 2]> {
    assert_eq!(report.failure, None, "{report:?}");
    assert_eq!(report.files.len(), 1, "1 本");
    assert_eq!(report.files[0].state, FileState::Complete, "確定");
    assert_eq!(report.files[0].path, target, "指定の名前");
    assert!(
        !target.with_extension("part.wav").exists(),
        "part は残らない"
    );
    let frames = read(target);
    assert_eq!(
        u64::try_from(frames.len()).ok(),
        Some(report.saved_frames()),
        "frames が報告と一致"
    );
    frames
}

#[test]
fn the_wav_matches_the_monitor_signal_sample_by_sample() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let mut rig = Rig::running();
    rig.session.unmute().expect("Running");
    // Unmute の ramp（960 frames）と、それまでに積まれた分を過ぎるまで進める。
    rig.ticks(10);
    let ahead = rig.session.metrics().output_depth;
    let mut recorder = Recorder::new();
    recorder
        .start(&mut rig.session, &RecordOptions::new(&target))
        .expect("始められる");
    let mut played = rig.ticks(20);
    recorder.request_stop(&mut rig.session);
    played.extend(rig.drain(rig.session.metrics().output_depth));
    let wav = completed(&finished(&mut recorder, &mut rig), &target);

    assert!(wav.len() > 20 * CALLBACK - 512, "{}", wav.len());
    assert_eq!(wav.len(), played.len() - ahead, "開始前の音を含まない");
    assert_eq!(bits(&wav), bits(&played[ahead..]));
    assert!(
        wav.iter().any(|[l, r]| l.to_bits() != r.to_bits()),
        "左右が区別できる信号"
    );
}

#[test]
fn a_muted_monitor_records_the_same_sound_as_an_unmuted_one() {
    let dir = TempDir::new().expect("tempdir");
    let mut files = Vec::new();
    for (name, unmute) in [("muted.wav", false), ("unmuted.wav", true)] {
        let target = dir.path().join(name);
        let mut rig = Rig::running();
        if unmute {
            rig.session.unmute().expect("Running");
        }
        let mut recorder = Recorder::new();
        recorder
            .start(&mut rig.session, &RecordOptions::new(&target))
            .expect("始められる");
        let played = rig.ticks(10);
        assert_eq!(rig.session.is_muted(), !unmute, "録音はミュートを変えない");
        assert_eq!(
            bits(&played).iter().all(|f| *f == [0, 0]),
            !unmute,
            "ミュート中の monitor は無音"
        );
        recorder.request_stop(&mut rig.session);
        files.push(completed(&finished(&mut recorder, &mut rig), &target));
    }
    assert!(files[0].iter().any(|f| f[0].abs() > 0.1), "音が入る");
    assert_eq!(bits(&files[0]), bits(&files[1]));
}

#[test]
fn starting_and_stopping_a_recording_does_not_change_the_monitor() {
    let dir = TempDir::new().expect("tempdir");
    let monitor = |record: bool| {
        let mut rig = Rig::running();
        rig.session.unmute().expect("Running");
        let mut recorder = Recorder::new();
        let mut played = rig.ticks(3);
        for take in ["a.wav", "b.wav"] {
            if record {
                recorder
                    .start(&mut rig.session, &RecordOptions::new(dir.path().join(take)))
                    .expect("始められる");
            }
            played.extend(rig.ticks(3));
            if record {
                recorder.stop(&mut rig.session).expect("録音していた");
            }
            played.extend(rig.ticks(3));
        }
        assert_eq!(rig.session.state(), LiveState::Running);
        assert!(!rig.session.is_muted());
        bits(&played)
    };
    assert_eq!(monitor(true), monitor(false));
    assert!(
        !read(&dir.path().join("b.wav")).is_empty(),
        "2 本目も録れる"
    );
}

#[test]
fn stopping_the_live_path_completes_the_recording_by_itself() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let mut rig = Rig::running();
    let mut recorder = Recorder::new();
    recorder
        .start(&mut rig.session, &RecordOptions::new(&target))
        .expect("始められる");
    rig.ticks(5);
    rig.session.stop().expect("停止");
    let report = finished(&mut recorder, &mut rig);
    assert_ne!(completed(&report, &target).len(), 0, "音が残る");
}

#[test]
fn a_faulted_live_path_finalizes_the_recording_as_partial() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let mut rig = Rig::running();
    let mut recorder = Recorder::new();
    recorder
        .start(&mut rig.session, &RecordOptions::new(&target))
        .expect("始められる");
    let before = rig.session.metrics().blocks;
    rig.ticks(5);
    let blocks = rig.session.metrics().blocks - before;
    rig.session
        .backend()
        .emit_error(Direction::Output, StreamErrorKind::DeviceLost);
    assert_eq!(rig.poll(), LiveState::Faulted);
    let report = finished(&mut recorder, &mut rig);

    assert_eq!(report.failure, Some(FailureCause::Interrupted));
    let partial = dir.path().join("take.partial.wav");
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].state, FileState::Partial);
    assert_eq!(report.files[0].path, partial);
    assert_eq!(
        report.saved_frames(),
        blocks * 256,
        "処理した block はすべて残る"
    );
    assert_eq!(
        read(&partial).len(),
        usize::try_from(blocks * 256).expect("小さい")
    );
    assert!(!target.exists());
}

#[test]
fn a_fault_does_not_wait_for_a_stalled_writer() {
    let dir = TempDir::new().expect("tempdir");
    let mut rig = Rig::running();
    let mut recorder = Recorder::new();
    let (storage, entered, release) = stalled();
    let options = RecordOptions::new(dir.path().join("take.wav"));
    recorder
        .start_with(&mut rig.session, &options, storage)
        .expect("始められる");
    rig.ticks(3);
    entered.recv().expect("writer が書き込みで止まる");
    rig.session
        .backend()
        .emit_error(Direction::Input, StreamErrorKind::DeviceLost);
    assert_eq!(rig.poll(), LiveState::Faulted);
    assert!(
        recorder.take_finished(&mut rig.session).is_none(),
        "確定は後"
    );
    release.send(()).expect("writer が待っている");
    let report = finished(&mut recorder, &mut rig);
    assert_eq!(report.failure, Some(FailureCause::Interrupted));
}

#[test]
fn a_disk_failure_stops_only_the_recording() {
    let dir = TempDir::new().expect("tempdir");
    let mut rig = Rig::running();
    rig.session.unmute().expect("Running");
    let mut recorder = Recorder::new();
    let storage = Faulty(Some(Fault::Quota(1_000)));
    let options = RecordOptions::new(dir.path().join("take.wav"));
    recorder
        .start_with(&mut rig.session, &options, storage)
        .expect("始められる");
    let mut report = None;
    wait_until("失敗", || {
        rig.tick();
        report = recorder.take_finished(&mut rig.session);
        report.is_some()
    });
    let report = report.expect("待った");
    assert_eq!(report.failure, Some(FailureCause::DiskFull));
    assert_eq!(report.files[0].state, FileState::Partial);
    let played = rig.ticks(10);
    assert_eq!(rig.session.state(), LiveState::Running, "ライブは続く");
    assert!(played.iter().any(|f| f[0].abs() > 0.1), "monitor も続く");
    rig.session.check_tap_attachable().expect("録り直せる");
}

#[test]
fn a_refused_recording_leaves_the_live_path_and_the_files_alone() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let options = RecordOptions::new(&target);
    let mut recorder = Recorder::new();
    let mut idle = Rig::new();
    assert!(matches!(
        recorder.start(&mut idle.session, &options),
        Err(CaptureError::Live(LiveError::InvalidState))
    ));
    assert!(
        !target.with_extension("part.wav").exists(),
        "ファイルを作らない"
    );

    let mut rig = Rig::running();
    std::fs::write(&target, b"mine").expect("書ける");
    assert!(matches!(
        recorder.start(&mut rig.session, &options),
        Err(CaptureError::Record(RecordError::OutputExists(_)))
    ));
    assert_eq!(std::fs::read(&target).expect("読める"), b"mine");
    assert!(!recorder.is_active());
    assert_eq!(rig.session.state(), LiveState::Running);

    let other = RecordOptions::new(dir.path().join("other.wav"));
    recorder
        .start(&mut rig.session, &other)
        .expect("始められる");
    assert!(matches!(
        recorder.start(&mut rig.session, &options),
        Err(CaptureError::AlreadyRecording)
    ));
}

#[test]
fn dropping_the_session_completes_the_recording() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let mut rig = Rig::running();
    let mut recorder = Recorder::new();
    recorder
        .start(&mut rig.session, &RecordOptions::new(&target))
        .expect("始められる");
    rig.ticks(3);
    drop(rig);
    let report = recorder
        .stop(&mut Rig::new().session)
        .expect("録音していた");
    assert_ne!(completed(&report, &target).len(), 0, "音が残る");
}
