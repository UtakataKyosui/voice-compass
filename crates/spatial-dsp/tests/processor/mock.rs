//! SDK なしの契約テスト専用 processor。
//!
//! 契約（状態、検査、L/T、flush）を `suite` が正しく検査できるかを確かめるためのもので、
//! HRTF の代わりにはならない。出力は mono を `L` frames 遅らせて、左はそのまま、右は
//! 0.5 倍に `T` frames 遅れの 0.25 倍の反響を足したもの（応答長が `L + T` になる）。

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params, Timing};

const LATENCY: usize = 3;
const TAIL: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Created,
    Prepared,
    Running,
    Flushed,
    Faulted,
}

#[derive(Debug)]
pub(crate) struct MockProcessor {
    state: State,
    block: usize,
    /// これまでの入力の全履歴（テスト用なので素朴に伸ばす）。
    history: Vec<f32>,
    /// ストリームのうち出力済みの frames。
    emitted: usize,
}

impl MockProcessor {
    pub(crate) const fn new() -> Self {
        Self {
            state: State::Created,
            block: 0,
            history: Vec::new(),
            emitted: 0,
        }
    }

    /// ストリームの位置 `k` の値（左右）。入力履歴は 0 で延長する。
    fn stream_at(&self, k: usize) -> (f32, f32) {
        let x = |i: Option<usize>| i.and_then(|i| self.history.get(i)).copied().unwrap_or(0.0);
        let base = k.checked_sub(LATENCY);
        let echo = base.and_then(|b| b.checked_sub(TAIL));
        (x(base), 0.5 * x(base) + 0.25 * x(echo))
    }

    fn fill(&self, start: usize, left: &mut [f32], right: &mut [f32]) {
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            (*l, *r) = self.stream_at(start + i);
        }
    }
}

impl AudioProcessor for MockProcessor {
    fn timing(&self) -> Timing {
        if self.state == State::Created {
            Timing {
                latency_frames: 0,
                tail_frames: 0,
            }
        } else {
            Timing {
                latency_frames: LATENCY,
                tail_frames: TAIL,
            }
        }
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        if self.state != State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if sample_rate != 48_000 {
            return Err(AudioError::new(ErrorCode::UnsupportedFormat));
        }
        if block_frames == 0 {
            return Err(AudioError::new(ErrorCode::InvalidParameter));
        }
        self.block = block_frames;
        self.state = State::Prepared;
        Ok(())
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        if !matches!(self.state, State::Prepared | State::Running) {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        let fail = |this: &mut Self, e: AudioError| {
            if e.code != ErrorCode::InvalidParameter {
                this.state = State::Faulted;
            }
            Err(e)
        };
        if mono.len() != self.block || left.len() != self.block || right.len() != self.block {
            return fail(self, AudioError::new(ErrorCode::BufferLength));
        }
        if let Err(e) = params.validate() {
            return fail(self, e);
        }
        if let Some(i) = mono.iter().position(|v| !v.is_finite() || v.abs() > 1.0) {
            let e = AudioError::new(ErrorCode::NonFiniteSample)
                .with_frame(u64::try_from(i).unwrap_or(0));
            return fail(self, e);
        }
        self.history.extend_from_slice(mono);
        self.fill(self.emitted, left, right);
        self.emitted += self.block;
        self.state = State::Running;
        Ok(())
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        if matches!(self.state, State::Created | State::Faulted) {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        if left.len() != self.block || right.len() != self.block {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        // process 前の flush に tail はない。
        let end = if self.history.is_empty() {
            0
        } else {
            self.history.len() + LATENCY + TAIL
        };
        self.state = State::Flushed;
        let valid_frames = self.block.min(end.saturating_sub(self.emitted));
        self.fill(self.emitted, left, right);
        self.emitted += valid_frames;
        let status = if self.emitted >= end {
            FlushStatus::Complete
        } else {
            FlushStatus::Remaining
        };
        Ok(FlushResult {
            valid_frames,
            status,
        })
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        if self.state == State::Created {
            return Err(AudioError::new(ErrorCode::InvalidState));
        }
        self.history.clear();
        self.emitted = 0;
        self.state = State::Prepared;
        Ok(())
    }
}
