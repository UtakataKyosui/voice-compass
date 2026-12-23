//! 録音の受け入れ条件（Issue #95）。入力は固定の信号で、デバイスは使わない。
//! 60 分の分割は、上限を小さくして確かめる（実際の境界の計算は `writer.rs` の試験）。

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};

use live_record::{
    FileState, PushOutcome, QUEUE_CAPACITY_FRAMES, RecordError, RecordOptions, RecordProducer,
    RecordReport, SPLIT_FRAMES, start,
};
use tempfile::TempDir;

/// frame 番号を左右に書き分けた信号。欠落、重複、順序、左右の逆転が値で分かる。
/// 2^24 未満の整数は f32 で正確に表せる。
fn sample(frame: u32) -> [f32; 2] {
    let value = f32::from(u16::try_from(frame % 65_536).expect("u16")) / 65_536.0;
    [value, -value]
}

/// `frames` を 256 frames ずつ積む。
fn push(producer: &mut RecordProducer, frames: std::ops::Range<u32>) {
    let all: Vec<[f32; 2]> = frames.map(sample).collect();
    for block in all.chunks(256) {
        let left: Vec<f32> = block.iter().map(|f| f[0]).collect();
        let right: Vec<f32> = block.iter().map(|f| f[1]).collect();
        assert_eq!(producer.push(&left, &right), PushOutcome::Queued, "積める");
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
    assert_eq!(spec.sample_format, hound::SampleFormat::Float, "float");
    let samples: Vec<f32> = reader.samples().map(|s| s.expect("読める")).collect();
    samples.as_chunks::<2>().0.to_vec()
}

fn expected(frames: std::ops::Range<u32>) -> Vec<[f32; 2]> {
    frames.map(sample).collect()
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("読める")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn complete(report: &RecordReport) -> Vec<(PathBuf, u64)> {
    assert_eq!(report.failure, None, "失敗していない");
    report
        .files
        .iter()
        .map(|file| {
            assert_eq!(file.state, FileState::Complete, "{file:?}");
            (file.path.clone(), file.frames)
        })
        .collect()
}

#[test]
fn the_defaults_follow_the_issue() {
    let options = RecordOptions::new("take.wav");
    assert_eq!(options.queue_frames.get(), 96_000, "queue");
    assert_eq!(QUEUE_CAPACITY_FRAMES, 96_000, "queue の定数");
    assert_eq!(options.split_frames.get(), SPLIT_FRAMES, "60 分");
}

#[test]
fn a_one_second_recording_keeps_every_frame_in_order() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let (mut producer, recording) = start(&RecordOptions::new(&target)).expect("始められる");
    assert_eq!(
        entries(dir.path()),
        ["take.part.wav"],
        "書込中は .part.wav だけ"
    );
    push(&mut producer, 0..48_000);
    let report = recording.stop();
    assert_eq!(complete(&report), [(target.clone(), 48_000)], "1 本");
    assert_eq!(read(&target), expected(0..48_000), "0 frame から欠落なく");
    assert_eq!(entries(dir.path()), ["take.wav"], ".part.wav は残らない");
    assert_eq!(
        producer.push(&[0.0], &[0.0]),
        PushOutcome::Stopped,
        "停止後は積まない"
    );
}

#[test]
fn twenty_start_stop_cycles_leave_twenty_readable_files() {
    let dir = TempDir::new().expect("tempdir");
    for take in 0..20_u32 {
        let target = dir.path().join(format!("take{take:02}.wav"));
        let (mut producer, recording) = start(&RecordOptions::new(&target)).expect("始められる");
        let frames = take * 1_000..take * 1_000 + 1_000 + take;
        push(&mut producer, frames.clone());
        complete(&recording.stop());
        assert_eq!(read(&target), expected(frames), "{take}");
    }
    let names = entries(dir.path());
    assert_eq!(names.len(), 20, "{names:?}");
    assert!(names.iter().all(|n| !n.contains(".part")), "{names:?}");
}

#[test]
fn an_empty_recording_is_a_readable_empty_file() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let (_producer, recording) = start(&RecordOptions::new(&target)).expect("始められる");
    complete(&recording.stop());
    assert_eq!(read(&target), Vec::<[f32; 2]>::new(), "0 frames");
}

/// 上限 10,000 frames を 61/60 だけ超える録音は 2 本になり、つなぐと欠落がない。
#[test]
fn crossing_the_split_length_gives_two_files_without_a_gap() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let mut options = RecordOptions::new(&target);
    options.split_frames = NonZeroU64::new(10_000).expect("0 でない");
    let (mut producer, recording) = start(&options).expect("始められる");
    push(&mut producer, 0..10_167);
    let report = recording.stop();
    let second = dir.path().join("take_002.wav");
    assert_eq!(
        complete(&report),
        [(target.clone(), 10_000), (second.clone(), 167)],
        "境界は frame 単位"
    );
    assert_eq!(
        [read(&target), read(&second)].concat(),
        expected(0..10_167),
        "つなぐと元の信号"
    );
    assert_eq!(entries(dir.path()), ["take.wav", "take_002.wav"], "名前");
}

#[test]
fn exactly_the_split_length_does_not_create_an_empty_second_file() {
    let dir = TempDir::new().expect("tempdir");
    let mut options = RecordOptions::new(dir.path().join("take.wav"));
    options.split_frames = NonZeroU64::new(1_000).expect("0 でない");
    let (mut producer, recording) = start(&options).expect("始められる");
    push(&mut producer, 0..3_000);
    let report = recording.stop();
    assert_eq!(complete(&report).len(), 3, "3 本ちょうど");
    assert_eq!(
        entries(dir.path()),
        ["take.wav", "take_002.wav", "take_003.wav"],
        "連番"
    );
}

/// header の上限が分割の長さより小さければ、超える前に次のファイルへ移る。
#[test]
fn the_header_limit_switches_files_before_it_is_exceeded() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let mut options = RecordOptions::new(&target);
    options.max_data_bytes = 100 * 8;
    let (mut producer, recording) = start(&options).expect("始められる");
    push(&mut producer, 0..150);
    assert_eq!(
        complete(&recording.stop()),
        [(target, 100), (dir.path().join("take_002.wav"), 50)],
        "上限で分ける"
    );
}

#[test]
fn dropping_the_producer_or_the_handle_finalizes_the_recording() {
    let dir = TempDir::new().expect("tempdir");
    let first = dir.path().join("a.wav");
    let (mut producer, recording) = start(&RecordOptions::new(&first)).expect("始められる");
    push(&mut producer, 0..500);
    drop(producer);
    // producer がなくなると writer は書き切って終わる。
    while !recording.is_finished() {
        std::thread::yield_now();
    }
    assert_eq!(recording.written_frames(), 500, "書けた数");
    complete(&recording.stop());
    assert_eq!(read(&first), expected(0..500), "producer の破棄");

    let second = dir.path().join("b.wav");
    let (mut producer, recording) = start(&RecordOptions::new(&second)).expect("始められる");
    push(&mut producer, 0..500);
    drop(recording);
    assert_eq!(read(&second), expected(0..500), "handle の破棄");
}

#[test]
fn a_block_of_mismatched_lengths_is_not_queued() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let (mut producer, recording) = start(&RecordOptions::new(&target)).expect("始められる");
    assert_eq!(
        producer.push(&[0.0; 2], &[0.0]),
        PushOutcome::LengthMismatch,
        "長さ違い"
    );
    complete(&recording.stop());
    assert!(read(&target).is_empty(), "何も書かない");
}

/// 出力先と、この録音が使う名前のファイルがあれば始めず、中身を変えない。
#[test]
fn existing_files_are_never_replaced() {
    for existing in [
        "take.wav",
        "take.part.wav",
        "take.partial.wav",
        "take_002.wav",
        "take_003.part.wav",
        "take_1000.partial.wav",
    ] {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join(existing), b"keep").expect("書ける");
        let error = start(&RecordOptions::new(dir.path().join("take.wav"))).expect_err(existing);
        assert!(matches!(error, RecordError::OutputExists(_)), "{error}");
        assert_eq!(entries(dir.path()), [existing], "何も作らない");
        let kept = std::fs::read(dir.path().join(existing)).expect("読める");
        assert_eq!(kept, b"keep", "{existing}: 不変");
    }
    // 似ているだけの名前は妨げない。
    let dir = TempDir::new().expect("tempdir");
    for name in ["take_2.wav", "take_002.txt", "retake.wav", "take_v2.wav"] {
        std::fs::write(dir.path().join(name), b"keep").expect("書ける");
    }
    let (_producer, recording) =
        start(&RecordOptions::new(dir.path().join("take.wav"))).expect("始められる");
    complete(&recording.stop());
}

/// 録音中に別のファイルが出力先にできても置き換えず、録音は `.partial.wav` に残す。
#[test]
fn a_target_created_during_the_recording_is_not_clobbered() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("take.wav");
    let (mut producer, recording) = start(&RecordOptions::new(&target)).expect("始められる");
    push(&mut producer, 0..300);
    std::fs::write(&target, b"other").expect("書ける");
    let report = recording.stop();
    let partial = dir.path().join("take.partial.wav");
    assert_eq!(
        report.failure,
        Some(live_record::FailureCause::OutputExists),
        "原因"
    );
    assert_eq!(report.files[0].path, partial, "partial に残す");
    assert_eq!(read(&partial), expected(0..300), "内容");
    assert_eq!(std::fs::read(&target).expect("読める"), b"other", "不変");
}

#[test]
fn parent_directories_are_created_and_only_wav_names_are_accepted() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("sub/dir/take.WAV");
    let (_producer, recording) = start(&RecordOptions::new(&target)).expect("始められる");
    complete(&recording.stop());
    assert!(target.exists(), "指定した名前");
    for name in ["take", "take.mp3", ".wav"] {
        let error = start(&RecordOptions::new(dir.path().join(name))).expect_err(name);
        assert!(matches!(error, RecordError::InvalidPath(_)), "{error}");
    }
}

#[test]
fn a_header_limit_below_one_frame_is_rejected_without_a_file() {
    let dir = TempDir::new().expect("tempdir");
    let mut options = RecordOptions::new(dir.path().join("take.wav"));
    options.max_data_bytes = 7;
    options.queue_frames = NonZeroUsize::MIN;
    assert!(start(&options).is_err(), "1 frame も書けない");
    assert!(entries(dir.path()).is_empty(), "何も残さない");
}
