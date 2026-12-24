//! 指定の検証と失敗の分類（Issue #204、e08-web-render の browser-render）。

use std::io::{self, Cursor, Seek, SeekFrom, Write};
use std::ops::ControlFlow;

use audio_io::WavSink;
use offline_render::engine::TestEnginePolicy;
use web_render::{ErrorCode, Failure, Reply, render};

#[derive(Default)]
struct Memory(Cursor<Vec<u8>>);

impl Write for Memory {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Memory {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.0.seek(position)
    }
}

impl WavSink for Memory {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        // Worker の出力と同じく、縮められない。
        if u64::try_from(self.0.get_ref().len()).ok() == Some(len) {
            Ok(())
        } else {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}

const FRAMES: u32 = 2_000;
const FRONT: &str =
    r#"{"kind":"fixed","position":{"azimuth_deg":0,"elevation_deg":0,"distance_m":1}}"#;
const TONE: &str = r#"{"low_db":2,"high_db":-1,"reverb_wet":0.05,"master_gain_db":-12}"#;

fn wav(channels: u16) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut bytes = Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(&mut bytes, spec).expect("作れる");
    for i in 0..FRAMES * u32::from(channels) {
        let sample: i16 = if i % 7 < 3 { 8_000 } else { -4_000 };
        writer.write_sample(sample).expect("書ける");
    }
    writer.finalize().expect("確定できる");
    bytes.into_inner()
}

fn request(placement: &str, tone: &str) -> String {
    format!(r#"{{"schema_version":1,"placement":{placement},"tone":{tone}}}"#)
}

fn run(json: &str, input: Vec<u8>, policy: TestEnginePolicy) -> (Result<u64, Failure>, Vec<u8>) {
    let mut output = Memory::default();
    let result = render(json, Cursor::new(input), &mut output, policy, &mut |_| {
        ControlFlow::Continue(())
    });
    (result, output.0.into_inner())
}

#[test]
fn every_placement_and_tone_renders_the_whole_input() {
    let trajectory = r#"{"kind":"trajectory_json","json":"{\"schema_version\":1,\"keyframes\":[{\"time_s\":0,\"azimuth_deg\":90,\"elevation_deg\":0,\"distance_m\":1}]}"}"#;
    for placement in [FRONT, trajectory] {
        for tone in ["null", TONE] {
            let (result, output) = run(&request(placement, tone), wav(1), TestEnginePolicy::Allow);
            assert_eq!(result, Ok(u64::from(FRAMES)), "{placement} {tone}");
            let reader = hound::WavReader::new(output.as_slice()).expect("WAV になる");
            assert_eq!(reader.spec().channels, 2, "{placement} {tone}");
            assert!(reader.duration() >= FRAMES, "{placement} {tone}");
        }
    }
}

#[test]
#[cfg(not(feature = "steam-audio"))]
fn a_build_without_hrtf_fails_without_output() {
    let (result, output) = run(&request(FRONT, "null"), wav(1), TestEnginePolicy::Deny);
    let failure = result.expect_err("HRTF がない");
    assert_eq!(failure.code, ErrorCode::HrtfUnavailable, "{failure:?}");
    assert!(output.is_empty(), "出力を作らない");
}

#[test]
fn failures_have_the_same_codes_as_the_desktop_ipc() {
    let position = |distance: &str| FRONT.replace(r#""distance_m":1"#, distance);
    let trajectory = |json: &str| format!(r#"{{"kind":"trajectory_json","json":"{json}"}}"#);
    let cases = [
        (String::new(), ErrorCode::InvalidDto),
        (request(FRONT, "{}"), ErrorCode::InvalidDto),
        (
            request(r#"{"kind":"trajectory_file","path":"a.json"}"#, "null"),
            ErrorCode::InvalidDto,
        ),
        (
            r#"{"schema_version":2}"#.to_owned(),
            ErrorCode::UnsupportedSchemaVersion,
        ),
        (
            request(&position(r#""distance_m":0"#), "null"),
            ErrorCode::InvalidPosition,
        ),
        (
            request(FRONT, &TONE.replace("0.05", "2")),
            ErrorCode::InvalidSettings,
        ),
        (
            request(&trajectory("{"), "null"),
            ErrorCode::InvalidTrajectory,
        ),
    ];
    for (json, code) in cases {
        let (result, output) = run(&json, wav(1), TestEnginePolicy::Allow);
        assert_eq!(result.expect_err(&json).code, code, "{json}");
        assert!(output.is_empty(), "{json}: 何も書かない");
    }
    for input in [wav(2), b"not a wav".to_vec()] {
        let (result, output) = run(&request(FRONT, "null"), input, TestEnginePolicy::Allow);
        assert_eq!(
            result.expect_err("不正な WAV").code,
            ErrorCode::InvalidInput
        );
        assert!(output.is_empty(), "何も書かない");
    }
}

#[test]
fn the_reply_is_tagged_json() {
    let json = |result| serde_json::to_string(&Reply::from(result)).expect("JSON にできる");
    assert_eq!(json(Ok(5)), r#"{"state":"completed","input_frames":5}"#);
    let failure = Failure {
        code: ErrorCode::HrtfUnavailable,
        message: "理由".to_owned(),
    };
    assert_eq!(
        json(Err(failure)),
        r#"{"state":"failed","error":{"code":"hrtf_unavailable","message":"理由"}}"#
    );
}
