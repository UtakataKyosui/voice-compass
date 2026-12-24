//! ファイルのパスを使わない変換（e08-web-render の D5、Issue #200）。
//!
//! 入力を読む口と出力を書く口を受け取り、[`job::render_file`](crate::job::render_file) と同じ
//! 変換をする。全体をメモリに載せるかどうかは、渡す口が決める。位置ログと軌跡の写しは書かない。

use std::io::{Read, Seek};

use audio_core::Params;
use audio_io::{StreamingWavWriter, WavReader, WavSink};
use effects::ChainSettings;
use trajectory::Trajectory;

use crate::convert::{BLOCK_FRAMES, FrameSink, PositionSource, RenderError, TailMode};
use crate::engine::TestEnginePolicy;
use crate::job::{JobError, Observer, Outcome, convert_observed, expected_frames, prepare};
use crate::output::GainDb;
use crate::positions::Unlogged;

/// 音源の位置の指定。
#[derive(Debug, Clone, PartialEq)]
pub enum StreamPlacement {
    /// 全体で同じ位置。
    Fixed(Params),
    /// 軌跡 JSON（schema v1）の内容に従う。
    Trajectory(String),
}

/// 変換の指定。
#[derive(Debug, Clone, PartialEq)]
pub struct StreamRequest {
    /// 音源の位置。
    pub placement: StreamPlacement,
    /// 出力の長さの決め方。
    pub tail: TailMode,
    /// 出力ゲイン。共通 DSP chain を通すときは使わない。
    pub gain: GainDb,
    /// HRTF がないときの扱い。
    pub engine_policy: TestEnginePolicy,
}

/// 検査した位置の指定。
enum Positions {
    Fixed(Params),
    Trajectory(Box<Trajectory>),
}

impl PositionSource for Positions {
    fn position(&mut self, start_frame: u64) -> Result<Params, RenderError> {
        match self {
            Self::Fixed(params) => Ok(*params),
            Self::Trajectory(trajectory) => Unlogged(trajectory).position(start_frame),
        }
    }
}

/// 左右を `[L, R]` の列にして writer に渡す。
struct Interleaved<'a, S: WavSink> {
    writer: &'a mut StreamingWavWriter<S>,
    frames: Vec<[f32; 2]>,
}

impl<S: WavSink> FrameSink for Interleaved<'_, S> {
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
        if left.len() != right.len() {
            return Err(audio_io::WavError::LengthMismatch.into());
        }
        self.frames.clear();
        self.frames
            .extend(left.iter().zip(right).map(|(&l, &r)| [l, r]));
        Ok(self.writer.append(&self.frames)?)
    }
}

/// `input` の WAV を変換して `output` に書く。`settings` があれば共通 DSP chain を通す。
///
/// `output` は空のものを渡す。中身を後で使う場合は `&mut` で渡す。header の長さは最後に確定する
/// ので、書き込み先は先頭の header を書き直せなければならない。`observe` を呼ぶ時点は
/// [`render_file_observed`](crate::job::render_file_observed) と同じ。
///
/// # Errors
/// 指定、入力、軌跡、processor、DSP、書き出しの失敗と、`observe` による取消。失敗した場合、
/// `output` には何もないか、完成していない WAV（header の長さが未確定か、途中までの書き直し）が残る。
/// 呼び出し側は `Ok` を受け取るまで `output` を使わず、失敗したら捨てる。
pub fn render_stream<R: Read + Seek, S: WavSink>(
    input: R,
    output: S,
    request: &StreamRequest,
    settings: Option<&ChainSettings>,
    observe: &mut Observer<'_>,
) -> Result<Outcome, JobError> {
    let mut positions = match &request.placement {
        StreamPlacement::Fixed(params) => {
            params.validate().map_err(JobError::Params)?;
            Positions::Fixed(*params)
        }
        StreamPlacement::Trajectory(json) => {
            let trajectory = Trajectory::parse(json).map_err(JobError::Trajectory)?;
            Positions::Trajectory(Box::new(trajectory))
        }
    };
    let mut reader = WavReader::from_source(input)?;
    if let Positions::Trajectory(trajectory) = &positions {
        trajectory
            .ensure_within(reader.frames())
            .map_err(JobError::Trajectory)?;
    }
    let (mut engine, gain) = prepare(request.engine_policy, settings.copied(), request.gain)?;
    // 上限は writer が RIFF の範囲に切り詰める。
    let mut writer = StreamingWavWriter::new(output, u64::MAX)?;
    writer.ensure_capacity(expected_frames(reader.frames(), &engine, request.tail))?;

    let mut sink = Interleaved {
        writer: &mut writer,
        frames: Vec::with_capacity(BLOCK_FRAMES),
    };
    let outcome = convert_observed(
        &mut reader,
        &mut engine,
        &mut sink,
        (request.tail, gain),
        &mut positions,
        observe,
    )?;
    writer.finish()?;
    Ok(outcome)
}
