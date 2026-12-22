//! stereo-linked の lookahead limiter（Issue #78、e04-asmr-dsp の D5）。
//!
//! 左右の大きい方の絶対値から 1 つの gain を決め、両方に掛ける。音は [`LOOKAHEAD_FRAMES`]
//! 遅らせ、gain はピークの [`LOOKAHEAD_FRAMES`] 前から滑らかに下げて、ピークの時点で ceiling に
//! 収める。戻りは時定数 50ms。sample peak の制限で、true-peak と聴覚保護は保証しない。
//!
//! 処理は確保もロックもしない。

use std::collections::VecDeque;

use audio_core::SAMPLE_PEAK_CEILING;

/// limiter の先読み（frames）。48kHz で 5ms。chain の遅延に含まれる。
pub const LOOKAHEAD_FRAMES: usize = 240;
/// 必要な gain の最小値と、平均を取る区間の frames。今の frame と先読みの分。
const WINDOW: usize = LOOKAHEAD_FRAMES + 1;
/// release の時定数（frames）。48kHz で 50ms。
const RELEASE_FRAMES: f64 = 2_400.0;

/// 左右共通の gain で動く limiter。
#[derive(Debug, Clone)]
pub(crate) struct Limiter {
    delay: [[f32; 2]; LOOKAHEAD_FRAMES],
    delay_next: usize,
    /// 区間の最小値の候補。`(frame 番号, 必要な gain)` で、gain は前から後ろへ増える。
    minima: VecDeque<(u64, f64)>,
    frame: u64,
    /// release を掛けた後の gain。
    released: f64,
    release_step: f64,
    /// `released` の直近 [`WINDOW`] 個と、その和。平均が出力の gain になる。
    history: [f64; WINDOW],
    history_next: usize,
    sum: f64,
}

impl Limiter {
    pub(crate) fn new() -> Self {
        Self {
            delay: [[0.0; 2]; LOOKAHEAD_FRAMES],
            delay_next: 0,
            // 追加してから古いものを捨てるので、1 つ余分に持つ。
            minima: VecDeque::with_capacity(WINDOW + 1),
            frame: 0,
            released: 1.0,
            release_step: 1.0 - (-1.0 / RELEASE_FRAMES).exp(),
            history: [1.0; WINDOW],
            history_next: 0,
            sum: f64::from(u16::try_from(WINDOW).unwrap_or(u16::MAX)),
        }
    }

    /// 履歴を消す。確保し直さない。
    pub(crate) fn reset(&mut self) {
        self.delay = [[0.0; 2]; LOOKAHEAD_FRAMES];
        self.delay_next = 0;
        self.minima.clear();
        self.frame = 0;
        self.released = 1.0;
        self.history = [1.0; WINDOW];
        self.history_next = 0;
        self.sum = f64::from(u16::try_from(WINDOW).unwrap_or(u16::MAX));
    }

    /// 次の frame の `peak` を受け取り、[`LOOKAHEAD_FRAMES`] 前の frame に掛ける gain を返す。
    fn next_gain(&mut self, peak: f32) -> f64 {
        let ceiling = SAMPLE_PEAK_CEILING;
        let required = if peak > ceiling {
            f64::from(ceiling) / f64::from(peak)
        } else {
            1.0
        };
        while self.minima.back().is_some_and(|&(_, g)| g >= required) {
            self.minima.pop_back();
        }
        self.minima.push_back((self.frame, required));
        let window = u64::try_from(WINDOW).unwrap_or(u64::MAX);
        while self
            .minima
            .front()
            .is_some_and(|&(at, _)| at + window <= self.frame)
        {
            self.minima.pop_front();
        }
        self.frame += 1;
        let minimum = self.minima.front().map_or(1.0, |&(_, g)| g);

        // 下げる方向は直ちに、戻す方向は時定数で追う。常に `minimum` 以下になる。
        let recovering = self.released + (1.0 - self.released) * self.release_step;
        self.released = minimum.min(recovering);

        self.sum += self.released - self.history[self.history_next];
        self.history[self.history_next] = self.released;
        self.history_next = (self.history_next + 1) % WINDOW;
        self.sum / f64::from(u16::try_from(WINDOW).unwrap_or(u16::MAX))
    }

    /// `left` と `right` を [`LOOKAHEAD_FRAMES`] 前の値に gain を掛けたものに置き換える。
    /// 入力は finite であること。
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let gain = self.next_gain(l.abs().max(r.abs()));
            let [old_l, old_r] = std::mem::replace(&mut self.delay[self.delay_next], [*l, *r]);
            self.delay_next = (self.delay_next + 1) % LOOKAHEAD_FRAMES;
            (*l, *r) = (scale(old_l, gain), scale(old_r, gain));
        }
    }
}

fn scale(sample: f32, gain: f64) -> f32 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "f64 から f32 への TryFrom はない。丸めるだけである"
    )]
    let scaled = (f64::from(sample) * gain) as f32;
    scaled
}

#[cfg(test)]
mod tests;
