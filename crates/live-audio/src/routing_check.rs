//! 録画を経由した左右の確認（Issue #98、docs/OBS.md）。
//!
//! 左だけの短い音を 3 回、右だけの短い音を 3 回鳴らす信号と、その録音を判定する関数を置く。
//! 短い音を間を空けて鳴らすので、遅れて重なる二重音は、音の数か長さに現れる。

use crate::SAMPLE_RATE_HZ;
use crate::loopback::{Ear, PROBE_AMPLITUDE, PROBE_FREQUENCY_HZ};
use crate::output::{StereoSource, TestSignal};

/// 片側を鳴らす回数。
pub const BURSTS_PER_SIDE: usize = 3;

/// 最初の音の前の無音（1 秒）。
const LEAD_FRAMES: u64 = 48_000;

/// 1 回の音の長さ（100ms）。
pub const BURST_FRAMES: u64 = 4_800;

/// 音の始まりの間隔（1 秒）。
const PERIOD_FRAMES: u64 = 48_000;

/// 信号全体の長さ（7 秒）。
pub const PATTERN_FRAMES: u64 = LEAD_FRAMES + 2 * 3 * PERIOD_FRAMES;

/// 録音で音があるとみなす下限（線形値、-40 dBFS）。非可逆の圧縮の残りを拾わない値にする。
const HEARD_FLOOR: f32 = 0.01;

/// これより短い無音は 1 つの音の中とみなす（10ms）。
const MERGE_FRAMES: usize = 480;

/// 音の長さのずれの許容（30ms）。非可逆の圧縮で前後に伸びる分を見込む。
const LENGTH_TOLERANCE_FRAMES: u64 = 1_440;

/// 送った値に対する peak の比の許容（±3 dB）。同じ信号が 2 つ重なると +6 dB になる。
const LEVEL_RATIO: std::ops::RangeInclusive<f32> = 0.707_946..=1.412_537;

/// `frame` の位置で鳴らす側。
fn side_at(frame: u64) -> Option<Ear> {
    let elapsed = frame.checked_sub(LEAD_FRAMES)?;
    if frame >= PATTERN_FRAMES || elapsed % PERIOD_FRAMES >= BURST_FRAMES {
        return None;
    }
    Some(if elapsed / PERIOD_FRAMES < 3 {
        Ear::Left
    } else {
        Ear::Right
    })
}

/// 確認の信号を 1 回だけ出し、その後は無音を出す供給元。
#[derive(Debug, Clone, Copy)]
pub struct BurstSignal {
    tone: TestSignal,
    frame: u64,
}

impl Default for BurstSignal {
    fn default() -> Self {
        Self {
            tone: TestSignal::sine(PROBE_FREQUENCY_HZ, PROBE_AMPLITUDE)
                .unwrap_or_else(TestSignal::silence),
            frame: 0,
        }
    }
}

impl StereoSource for BurstSignal {
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, mut write: W) {
        let position = &mut self.frame;
        self.tone.pull(frames, |[value, _]| {
            let mut out = [0.0; 2];
            if let Some(ear) = side_at(*position) {
                out[ear.index()] = value;
            }
            write(out);
            *position = position.saturating_add(1);
        });
    }
}

/// 録音の中の 1 つの音。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Burst {
    /// 始まりの frame。
    pub start: usize,
    /// 長さ（frames）。
    pub frames: u64,
    /// 左右の sample peak（線形値）。
    pub peak: [f32; 2],
}

/// 48kHz、2ch の録音から音を取り出す。
#[must_use]
pub fn find_bursts(samples: &[[f32; 2]]) -> Vec<Burst> {
    let mut found: Vec<Burst> = Vec::new();
    // 直前の音の、終わりの次の frame。
    let mut end = 0;
    for (index, &[left, right]) in samples.iter().enumerate() {
        let peak = [left.abs(), right.abs()];
        if peak[0].max(peak[1]) < HEARD_FLOOR {
            continue;
        }
        match found.last_mut() {
            Some(burst) if index - end <= MERGE_FRAMES => {
                for (held, value) in burst.peak.iter_mut().zip(peak) {
                    *held = held.max(value);
                }
            }
            _ => found.push(Burst {
                start: index,
                frames: 0,
                peak,
            }),
        }
        end = index + 1;
        if let Some(burst) = found.last_mut() {
            burst.frames = u64::try_from(end - burst.start).unwrap_or(u64::MAX);
        }
    }
    found
}

/// 録音の判定で見つかった問題。`burst` は 1 始まりの音の番号。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RecordingProblem {
    /// 音の数が 6 でない。録音が信号の全体を含まないか、遅れた二重音がある。
    BurstCount {
        /// 見つかった数。
        found: usize,
    },
    /// 片側だけの音が反対側にだけある。左右の入れ替わり。
    Swapped {
        /// 音の番号。
        burst: usize,
    },
    /// 片側だけの音が両側にある。mono 化か混合。
    BothSides {
        /// 音の番号。
        burst: usize,
    },
    /// 音の長さが送った長さと違う。長ければ二重音か残響の恐れがある。
    Length {
        /// 音の番号。
        burst: usize,
        /// 録音の中の長さ（frames）。
        frames: u64,
    },
    /// 音量が送った値と違う。二重音か、途中の音量や panning の設定の恐れがある。
    Level {
        /// 音の番号。
        burst: usize,
        /// 大きい側の sample peak（線形値）。
        peak: f32,
    },
}

impl std::fmt::Display for RecordingProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BurstCount { found } => write!(
                f,
                "音が 6 個でなく {found} 個です（録音の範囲か二重音を確かめてください）"
            ),
            Self::Swapped { burst } => write!(f, "{burst} 個目: 左右が入れ替わっています"),
            Self::BothSides { burst } => {
                write!(f, "{burst} 個目: 両側に音があります（mono 化か混合）")
            }
            Self::Length { burst, frames } => write!(
                f,
                "{burst} 個目: 長さが {}ms です（送った音は {}ms）",
                frames * 1_000 / u64::from(SAMPLE_RATE_HZ),
                BURST_FRAMES * 1_000 / u64::from(SAMPLE_RATE_HZ)
            ),
            Self::Level { burst, peak } => write!(
                f,
                "{burst} 個目: peak が {:.1} dBFS です（送った音は {:.1} dBFS）",
                audio_core::gain_to_db(*peak),
                audio_core::gain_to_db(PROBE_AMPLITUDE)
            ),
        }
    }
}

/// [`BurstSignal`] を録音した音を判定する。空なら問題はない。
///
/// 左右は音が 6 個そろったときだけ判定する。長さと音量はどの音も判定する。30ms より短い遅れで
/// 重なる二重音は、見逃すことがある。
#[must_use]
pub fn judge_recording(bursts: &[Burst]) -> Vec<RecordingProblem> {
    let mut problems = Vec::new();
    let complete = bursts.len() == 2 * BURSTS_PER_SIDE;
    if !complete {
        problems.push(RecordingProblem::BurstCount {
            found: bursts.len(),
        });
    }
    for (index, seen) in bursts.iter().enumerate() {
        let burst = index + 1;
        if complete {
            let sent = if index < BURSTS_PER_SIDE {
                Ear::Left
            } else {
                Ear::Right
            };
            let heard = |ear: Ear| seen.peak[ear.index()] >= HEARD_FLOOR;
            match (heard(sent), heard(sent.other())) {
                (false, true) => problems.push(RecordingProblem::Swapped { burst }),
                (true, true) => problems.push(RecordingProblem::BothSides { burst }),
                _ => {}
            }
        }
        if seen.frames.abs_diff(BURST_FRAMES) > LENGTH_TOLERANCE_FRAMES {
            problems.push(RecordingProblem::Length {
                burst,
                frames: seen.frames,
            });
        }
        let peak = seen.peak[0].max(seen.peak[1]);
        if !LEVEL_RATIO.contains(&(peak / PROBE_AMPLITUDE)) {
            problems.push(RecordingProblem::Level { burst, peak });
        }
    }
    problems
}
