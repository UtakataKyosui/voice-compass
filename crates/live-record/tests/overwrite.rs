//! 上書きの指定（Issue #96）。元のファイルは、録音全体が失敗なく確定するまで変えない。

use std::num::NonZeroU64;
use std::path::Path;

use live_record::{
    FailureCause, FileState, Overwrite, RecordError, RecordOptions, RecordReport, start,
};
use tempfile::TempDir;

const ORIGINAL: &[u8] = b"original";

fn options(target: &Path) -> RecordOptions {
    let mut options = RecordOptions::new(target);
    options.overwrite = Overwrite::Replace;
    options
}

fn existing(dir: &Path) -> std::path::PathBuf {
    let target = dir.join("take.wav");
    std::fs::write(&target, ORIGINAL).expect("書ける");
    target
}

fn unchanged(target: &Path) -> bool {
    std::fs::read(target).expect("読める") == ORIGINAL
}

fn frames_of(path: &Path) -> u32 {
    hound::WavReader::open(path).expect("開ける").duration()
}

fn names(report: &RecordReport) -> Vec<(String, u64, FileState)> {
    report
        .files
        .iter()
        .map(|file| {
            let name = file.path.file_name().expect("名前がある");
            (name.to_string_lossy().into_owned(), file.frames, file.state)
        })
        .collect()
}

fn wait_for(finished: impl Fn() -> bool) {
    while !finished() {
        std::thread::yield_now();
    }
}

#[test]
fn the_original_is_unchanged_until_the_recording_is_finalized() {
    let dir = TempDir::new().expect("tempdir");
    let target = existing(dir.path());
    let (mut producer, recording) = start(&options(&target)).expect("始められる");
    producer.push(&[0.25; 300], &[0.25; 300]);
    wait_for(|| recording.written_frames() == 300);
    assert!(unchanged(&target), "録音中");

    let report = recording.stop();
    assert_eq!(report.failure, None, "失敗していない");
    assert_eq!(
        names(&report),
        [("take.wav".to_owned(), 300, FileState::Complete)]
    );
    assert_eq!(frames_of(&target), 300, "置き換わる");
    assert!(!dir.path().join("take.part.wav").exists(), "part はない");
}

#[test]
fn an_interrupted_overwrite_keeps_the_original_and_saves_a_partial_file() {
    let dir = TempDir::new().expect("tempdir");
    let target = existing(dir.path());
    let (mut producer, recording) = start(&options(&target)).expect("始められる");
    producer.push(&[0.25; 300], &[0.25; 300]);
    recording.stopper().interrupt();
    let report = recording.stop();

    assert_eq!(report.failure, Some(FailureCause::Interrupted), "原因");
    assert!(unchanged(&target), "元のファイル");
    assert_eq!(frames_of(&dir.path().join("take.partial.wav")), 300, "中身");
}

/// 分割の後に失敗しても、1 本目で元のファイルを置き換えない。
#[test]
fn a_failure_after_the_split_keeps_the_original() {
    let dir = TempDir::new().expect("tempdir");
    let target = existing(dir.path());
    let mut options = options(&target);
    options.split_frames = NonZeroU64::new(100).expect("0 でない");
    let (mut producer, recording) = start(&options).expect("始められる");
    producer.push(&[0.0; 150], &[0.0; 150]);
    wait_for(|| recording.written_frames() == 150);
    assert!(unchanged(&target), "分割の後");
    recording.stopper().interrupt();
    let report = recording.stop();

    assert!(unchanged(&target), "元のファイル");
    assert_eq!(
        names(&report),
        [
            ("take.partial.wav".to_owned(), 100, FileState::Partial),
            ("take_002.partial.wav".to_owned(), 50, FileState::Partial),
        ]
    );
    assert_eq!(report.saved_frames(), 150, "欠落がない");
}

#[test]
fn a_successful_split_overwrite_replaces_the_original_at_the_end() {
    let dir = TempDir::new().expect("tempdir");
    let target = existing(dir.path());
    let mut options = options(&target);
    options.split_frames = NonZeroU64::new(100).expect("0 でない");
    let (mut producer, recording) = start(&options).expect("始められる");
    producer.push(&[0.0; 250], &[0.0; 250]);
    let report = recording.stop();

    assert_eq!(report.failure, None, "失敗していない");
    assert_eq!(
        names(&report),
        [
            ("take.wav".to_owned(), 100, FileState::Complete),
            ("take_002.wav".to_owned(), 100, FileState::Complete),
            ("take_003.wav".to_owned(), 50, FileState::Complete),
        ]
    );
    assert_eq!(frames_of(&target), 100, "置き換わる");
}

/// 上書きの指定は出力先だけに効き、前の録音の途中のファイルや連番は置き換えない。
#[test]
fn overwrite_applies_to_the_chosen_file_only() {
    for name in ["take.part.wav", "take.partial.wav", "take_002.wav"] {
        let dir = TempDir::new().expect("tempdir");
        let target = existing(dir.path());
        let other = dir.path().join(name);
        std::fs::write(&other, ORIGINAL).expect("書ける");
        let error = start(&options(&target)).expect_err("拒否");
        assert!(
            matches!(&error, RecordError::OutputExists(path) if *path == other),
            "{error}"
        );
        assert!(unchanged(&target) && unchanged(&other), "{name}");
    }
}

#[test]
fn a_directory_is_never_replaced() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    std::fs::create_dir(&target).expect("作れる");
    let error = start(&options(&target)).expect_err("拒否");
    assert!(matches!(error, RecordError::OutputExists(_)), "{error}");
    assert!(target.is_dir(), "残る");
}

/// 開始の時点で出力先がなければ、録音中にできたファイルは上書きの指定があっても置き換えない。
#[test]
fn a_file_created_during_the_recording_is_not_replaced() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let (mut producer, recording) = start(&options(&target)).expect("始められる");
    producer.push(&[0.0; 10], &[0.0; 10]);
    std::fs::write(&target, ORIGINAL).expect("書ける");
    let report = recording.stop();

    assert_eq!(report.failure, Some(FailureCause::OutputExists), "原因");
    assert!(unchanged(&target), "後からできたファイル");
}

#[test]
fn the_default_refuses_an_existing_file() {
    let dir = TempDir::new().expect("tempdir");
    let target = existing(dir.path());
    let error = start(&RecordOptions::new(&target)).expect_err("拒否");
    assert!(matches!(error, RecordError::OutputExists(_)), "{error}");
    assert!(unchanged(&target), "変えない");
}
