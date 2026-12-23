//! queue の overrun と書き込みの失敗（Issue #95）。失敗は差し替えた書き込み先で起こす。

use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};

use audio_io::WavSink;
use live_record::{
    FailureCause, FileState, PushOutcome, RecordError, RecordOptions, Storage, start_with,
};
use tempfile::TempDir;

/// data が空の header の長さ。これを超える書き込みだけを、失敗や停止の対象にする。
const HEADER_BYTES: u64 = 68;

/// 起こす事象。
enum Fault {
    /// ファイルがこの長さを超える書き込みは `StorageFull`。
    Quota(u64),
    /// 最初の data の書き込みで、知らせてから合図があるまで止まる。
    Stall(Option<(Sender<()>, Receiver<()>)>),
    /// header の確定（同期）に失敗する。
    Sync,
}

struct Faulty {
    file: File,
    fault: Fault,
}

impl Write for Faulty {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let at = self.file.stream_position()?;
        match &mut self.fault {
            Fault::Quota(quota) => {
                let room = usize::try_from(quota.saturating_sub(at)).unwrap_or(usize::MAX);
                if room == 0 {
                    return Err(io::Error::from(io::ErrorKind::StorageFull));
                }
                self.file.write(&buffer[..buffer.len().min(room)])
            }
            Fault::Stall(gate) => {
                if at >= HEADER_BYTES
                    && let Some((entered, release)) = gate.take()
                {
                    entered.send(()).expect("試験が待っている");
                    release.recv().expect("合図が来る");
                }
                self.file.write(buffer)
            }
            Fault::Sync => self.file.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Faulty {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

impl WavSink for Faulty {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)
    }

    fn sync(&mut self) -> io::Result<()> {
        match self.fault {
            Fault::Sync => Err(io::Error::from(io::ErrorKind::StorageFull)),
            Fault::Quota(_) | Fault::Stall(_) => self.file.sync_all(),
        }
    }
}

/// ファイルを作るたびに、次の事象を割り当てる。
struct Faults(Vec<io::Result<Fault>>);

impl Storage for Faults {
    type Sink = Faulty;

    fn create_new(&mut self, path: &Path) -> io::Result<Faulty> {
        let fault = self.0.remove(0)?;
        let file = File::create_new(path)?;
        Ok(Faulty { file, fault })
    }
}

fn frames_of(path: &Path) -> u32 {
    hound::WavReader::open(path).expect("開ける").duration()
}

fn wait_for(finished: impl Fn() -> bool) {
    while !finished() {
        std::thread::yield_now();
    }
}

/// writer が止まって queue が満杯になると、録音は失敗し、受け取れた分を partial に残す。
#[test]
fn a_queue_overrun_stops_the_recording_and_keeps_what_was_queued() {
    let dir = TempDir::new().expect("tempdir");
    let (entered_tx, entered) = channel();
    let (release, release_rx) = channel();
    let mut options = RecordOptions::new(dir.path().join("take.wav"));
    options.queue_frames = NonZeroUsize::new(1_000).expect("0 でない");
    let stall = Fault::Stall(Some((entered_tx, release_rx)));
    let (mut producer, recording) =
        start_with(&options, Faults(vec![Ok(stall)])).expect("始められる");
    let block = [0.25_f32; 256];
    assert_eq!(producer.push(&block, &block), PushOutcome::Queued, "1 個目");
    entered.recv().expect("writer が書き始めた");
    // writer は 1 個目を取り出して止まっている。queue は 1,000 frames なので 3 個入る。
    for _ in 0..3 {
        assert_eq!(producer.push(&block, &block), PushOutcome::Queued, "空き");
    }
    assert_eq!(producer.push(&block, &block), PushOutcome::Overrun, "満杯");
    release.send(()).expect("writer が待っている");
    wait_for(|| recording.is_finished());
    assert_eq!(
        producer.push(&[0.0], &[0.0]),
        PushOutcome::Overrun,
        "空いても再開しない"
    );
    let report = recording.stop();
    assert_eq!(report.failure, Some(FailureCause::QueueOverrun), "原因");
    assert_eq!(report.saved_frames(), 4 * 256, "積めた frame");
    let partial = dir.path().join("take.partial.wav");
    assert_eq!(report.files[0].path, partial, "partial");
    assert_eq!(report.files[0].state, FileState::Partial, "状態");
    assert_eq!(frames_of(&partial), 4 * 256, "通知と中身が一致する");
}

/// ディスク満杯では、書けた frame 数とファイルの中身が一致する。
#[test]
fn a_full_disk_leaves_a_partial_file_that_matches_the_report() {
    let dir = TempDir::new().expect("tempdir");
    // header、1,000 frames、次の frame の途中まで。
    let quota = HEADER_BYTES + 1_000 * 8 + 3;
    let (mut producer, recording) = start_with(
        &RecordOptions::new(dir.path().join("take.wav")),
        Faults(vec![Ok(Fault::Quota(quota))]),
    )
    .expect("始められる");
    let block = [0.5_f32; 250];
    for written in 1..=4 {
        assert_eq!(producer.push(&block, &block), PushOutcome::Queued, "空き");
        wait_for(|| recording.written_frames() == written * 250);
    }
    producer.push(&block, &block);
    wait_for(|| recording.is_finished());
    assert_eq!(
        producer.push(&block, &block),
        PushOutcome::Stopped,
        "失敗の後は積まない"
    );
    let report = recording.stop();
    assert_eq!(report.failure, Some(FailureCause::DiskFull), "原因");
    assert_eq!(report.saved_frames(), 1_000, "書けた frame");
    let partial = dir.path().join("take.partial.wav");
    assert_eq!(frames_of(&partial), 1_000, "frame の途中は残さない");
    assert_eq!(
        std::fs::metadata(&partial).expect("ある").len(),
        HEADER_BYTES + 1_000 * 8,
        "長さ"
    );
    assert!(!dir.path().join("take.part.wav").exists(), "part はない");
}

/// header を確定できなければ `.part.wav` のままにして、確定できていないと伝える。
#[test]
fn a_file_that_cannot_be_finalized_stays_as_part() {
    let dir = TempDir::new().expect("tempdir");
    let (mut producer, recording) = start_with(
        &RecordOptions::new(dir.path().join("take.wav")),
        Faults(vec![Ok(Fault::Sync)]),
    )
    .expect("始められる");
    producer.push(&[0.0; 16], &[0.0; 16]);
    let report = recording.stop();
    assert_eq!(report.failure, Some(FailureCause::DiskFull), "原因");
    assert_eq!(report.files[0].state, FileState::Unfinalized, "状態");
    assert_eq!(report.saved_frames(), 0, "確定した frame はない");
    assert_eq!(
        report.files[0].path,
        dir.path().join("take.part.wav"),
        "part"
    );
    assert!(report.files[0].path.exists(), "消さない");
}

/// 2 本目を作れなくても、1 本目は確定したまま残る。
#[test]
fn a_failure_to_open_the_next_file_keeps_the_finished_ones() {
    let dir = TempDir::new().expect("tempdir");
    let mut options = RecordOptions::new(dir.path().join("take.wav"));
    options.split_frames = NonZeroU64::new(100).expect("0 でない");
    let faults = Faults(vec![
        Ok(Fault::Quota(u64::MAX)),
        Err(io::Error::from(io::ErrorKind::PermissionDenied)),
    ]);
    let (mut producer, recording) = start_with(&options, faults).expect("始められる");
    producer.push(&[0.0; 150], &[0.0; 150]);
    wait_for(|| recording.is_finished());
    let report = recording.stop();
    assert_eq!(report.failure, Some(FailureCause::PermissionDenied), "原因");
    assert_eq!(report.saved_frames(), 100, "1 本目");
    assert_eq!(frames_of(&dir.path().join("take.wav")), 100, "読める");
}

#[test]
fn a_denied_start_creates_no_file() {
    let dir = TempDir::new().expect("tempdir");
    let faults = Faults(vec![Err(io::Error::from(io::ErrorKind::PermissionDenied))]);
    let error = start_with(&RecordOptions::new(dir.path().join("take.wav")), faults)
        .expect_err("権限がない");
    assert!(matches!(error, RecordError::PermissionDenied(_)), "{error}");
    assert_eq!(
        std::fs::read_dir(dir.path()).expect("読める").count(),
        0,
        "何も作らない"
    );
}

#[test]
fn a_header_that_cannot_be_written_removes_the_created_file() {
    let dir = TempDir::new().expect("tempdir");
    let error = start_with(
        &RecordOptions::new(dir.path().join("take.wav")),
        Faults(vec![Ok(Fault::Quota(10))]),
    )
    .expect_err("header を書けない");
    assert!(matches!(error, RecordError::Io(_)), "{error}");
    assert_eq!(
        std::fs::read_dir(dir.path()).expect("読める").count(),
        0,
        "何も残さない"
    );
}
