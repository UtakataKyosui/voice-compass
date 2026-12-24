//! パスを使わない変換がファイルの変換と同じ結果になり、失敗で完成した WAV を渡さないこと
//! （Issue #200、e08-web-render の browser-render）。

use std::cell::Cell;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::rc::Rc;

use audio_core::Params;
use audio_io::{Overwrite, WavReader, WavSink};
use effects::ChainSettings;
use offline_render::convert::{BLOCK_FRAMES, TailMode};
use offline_render::engine::TestEnginePolicy;
use offline_render::job::{
    FailureKind, JobError, Outcome, Placement, Progress, Request, TrajectorySource,
    render_file_observed,
};
use offline_render::output::GainDb;
use offline_render::stream::{StreamPlacement, StreamRequest, render_stream};
use tempfile::TempDir;

/// 3 block と半端の長さ。
const FRAMES: usize = 3 * BLOCK_FRAMES + 100;

/// 0 秒で右、0.05 秒で左。
const MOVE: &str = r#"{"schema_version":1,"keyframes":[
    {"time_s":0,"azimuth_deg":90,"elevation_deg":0,"distance_m":1},
    {"time_s":0.05,"azimuth_deg":-90,"elevation_deg":0,"distance_m":2}]}"#;

/// メモリ上の書き込み先。`limit` bytes を超える書き込みは失敗する。
struct Memory {
    bytes: Cursor<Vec<u8>>,
    limit: usize,
}

impl Memory {
    const fn new(limit: usize) -> Self {
        Self {
            bytes: Cursor::new(Vec::new()),
            limit,
        }
    }
}

impl Write for Memory {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.bytes.get_ref().len() + buf.len() > self.limit {
            return Err(io::Error::from(io::ErrorKind::OutOfMemory));
        }
        self.bytes.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Memory {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(position)
    }
}

impl WavSink for Memory {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        let len = usize::try_from(len).map_err(io::Error::other)?;
        self.bytes.get_mut().truncate(len);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn wav(channels: u16, frames: usize) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut bytes = Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(&mut bytes, spec).expect("作れる");
    for i in 0..frames * usize::from(channels) {
        let sample = if i % 7 < 3 { 0.25 } else { -0.125 };
        writer.write_sample(sample).expect("書ける");
    }
    writer.finalize().expect("確定できる");
    bytes.into_inner()
}

const fn at(distance_m: f32) -> StreamPlacement {
    StreamPlacement::Fixed(Params {
        azimuth_deg: 90.0,
        elevation_deg: 0.0,
        distance_m,
    })
}

fn request(placement: StreamPlacement, tail: TailMode) -> StreamRequest {
    StreamRequest {
        placement,
        tail,
        gain: GainDb::default(),
        engine_policy: TestEnginePolicy::Allow,
    }
}

fn run(
    input: &[u8],
    output: &mut Memory,
    request: &StreamRequest,
    settings: Option<&ChainSettings>,
) -> Result<Outcome, JobError> {
    let keep_going = &mut |_| ControlFlow::Continue(());
    render_stream(Cursor::new(input), output, request, settings, keep_going)
}

#[test]
fn the_stream_gives_the_same_bytes_and_progress_as_the_file() {
    let input = wav(1, FRAMES);
    let chain = ChainSettings::default();
    for placement in [at(1.0), StreamPlacement::Trajectory(MOVE.to_owned())] {
        for tail in [TailMode::Preserve, TailMode::Trim] {
            for settings in [None, Some(&chain)] {
                let dir = TempDir::new().expect("tempdir");
                std::fs::write(dir.path().join("in.wav"), &input).expect("書ける");
                let file = Request {
                    input: dir.path().join("in.wav"),
                    output: dir.path().join("out.wav"),
                    placement: match &placement {
                        StreamPlacement::Fixed(params) => Placement::Fixed(*params),
                        StreamPlacement::Trajectory(json) => {
                            Placement::TrajectoryWithoutLog(TrajectorySource::Json(json.clone()))
                        }
                    },
                    tail,
                    gain: GainDb::default(),
                    overwrite: Overwrite::Deny,
                    engine_policy: TestEnginePolicy::Allow,
                };
                let mut expected_progress: Vec<Progress> = Vec::new();
                let expected = render_file_observed(&file, settings, &mut |progress| {
                    expected_progress.push(progress);
                    ControlFlow::Continue(())
                })
                .expect("ファイルを変換できる");

                let mut output = Memory::new(usize::MAX);
                let mut progress = Vec::new();
                let outcome = render_stream(
                    Cursor::new(&input),
                    &mut output,
                    &request(placement.clone(), tail),
                    settings,
                    &mut |step| {
                        progress.push(step);
                        ControlFlow::Continue(())
                    },
                )
                .expect("変換できる");

                let case = format!("{placement:?} {tail:?} chain={}", settings.is_some());
                let file_bytes = std::fs::read(&file.output).expect("読める");
                assert!(output.bytes.get_ref() == &file_bytes, "{case}: 同じ WAV");
                assert_eq!(outcome, expected, "{case}: 同じ結果");
                assert_eq!(progress, expected_progress, "{case}: 同じ途中経過");
            }
        }
    }
}

/// 失敗の後の `output` が、長さのある WAV として読めないこと。
fn assert_not_a_finished_wav(output: &Memory, case: &str) {
    let bytes = output.bytes.get_ref().as_slice();
    let opened = hound::WavReader::new(bytes).map(|reader| reader.duration());
    assert!(!matches!(opened, Ok(1..)), "{case}: {opened:?}");
}

#[test]
fn cancelling_leaves_no_finished_wav() {
    let input = wav(1, FRAMES);
    // 最初の block の前、途中の block、確定の直前。
    for stop_at in [1, 3, 5] {
        let mut output = Memory::new(usize::MAX);
        let mut calls = 0;
        let error = render_stream(
            Cursor::new(&input),
            &mut output,
            &request(at(1.0), TailMode::Preserve),
            None,
            &mut |_| {
                calls += 1;
                if calls == stop_at {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        )
        .expect_err("取り消した");
        assert_eq!(error.kind(), FailureKind::Cancelled, "{error}");
        assert_eq!(calls, stop_at, "取消の後は呼ばない");
        assert_not_a_finished_wav(&output, "取消");
    }
}

#[test]
fn a_failed_write_is_an_io_error_without_a_finished_wav() {
    let input = wav(1, FRAMES);
    for limit in [0, 100, BLOCK_FRAMES * 8 + 100] {
        let mut output = Memory::new(limit);
        let error = run(
            &input,
            &mut output,
            &request(at(1.0), TailMode::Preserve),
            None,
        )
        .expect_err("書けない");
        assert_eq!(error.kind(), FailureKind::Io, "{error}");
        assert_not_a_finished_wav(&output, "書けない");
    }
}

#[test]
fn invalid_requests_are_input_errors_before_anything_is_written() {
    let mono = wav(1, FRAMES);
    let mut truncated = mono.clone();
    truncated.truncate(20);
    let late = MOVE.replace("0.05", "60");
    let cases = [
        ("stereo", wav(2, FRAMES), at(1.0)),
        ("空", wav(1, 0), at(1.0)),
        ("途中で終わる header", truncated, at(1.0)),
        ("WAV でない", b"not a wav file".to_vec(), at(1.0)),
        ("距離 0", mono.clone(), at(0.0)),
        (
            "壊れた軌跡",
            mono.clone(),
            StreamPlacement::Trajectory("{".to_owned()),
        ),
        ("終端を越える軌跡", mono, StreamPlacement::Trajectory(late)),
    ];
    for (case, input, placement) in cases {
        let mut output = Memory::new(usize::MAX);
        let error = run(
            &input,
            &mut output,
            &request(placement, TailMode::Preserve),
            None,
        )
        .expect_err(case);
        assert_eq!(error.kind(), FailureKind::Input, "{case}: {error}");
        assert!(output.bytes.get_ref().is_empty(), "{case}: 何も書かない");
    }
}

/// 1 回に読む大きさの最大を記録する入力。
struct Measured<'a> {
    inner: Cursor<&'a [u8]>,
    largest: Rc<Cell<usize>>,
}

impl Read for Measured<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.largest.set(self.largest.get().max(buf.len()));
        self.inner.read(buf)
    }
}

impl Seek for Measured<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.inner.seek(position)
    }
}

#[test]
fn the_read_size_does_not_grow_with_the_input() {
    let largest_read = |frames| {
        let input = wav(1, frames);
        let largest = Rc::new(Cell::new(0));
        let measured = Measured {
            inner: Cursor::new(&input),
            largest: Rc::clone(&largest),
        };
        let mut reader = WavReader::from_source(measured).expect("開ける");
        let mut block = [0.0; BLOCK_FRAMES];
        while reader.read_block(&mut block).expect("読める") > 0 {}
        largest.get()
    };
    assert_eq!(
        largest_read(FRAMES),
        largest_read(FRAMES * 20),
        "入力の長さによらない"
    );
}
