//! 出力段の lookahead（先読み）の遅延線。
//!
//! いまは遅延だけを持つ。chain の `latency_frames` と出力の時間軸を先に固定し、
//! gain を下げる処理は Issue #78 で足す。

/// limiter の先読み（frames）。48kHz で 5ms。chain の遅延に含まれる。
pub const LOOKAHEAD_FRAMES: usize = 240;

/// 左右を [`LOOKAHEAD_FRAMES`] 遅らせる。確保しない。
#[derive(Debug, Clone)]
pub(crate) struct Limiter {
    delay: [[f32; 2]; LOOKAHEAD_FRAMES],
    next: usize,
}

impl Limiter {
    pub(crate) const fn new() -> Self {
        Self {
            delay: [[0.0; 2]; LOOKAHEAD_FRAMES],
            next: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }

    /// `left` と `right` を [`LOOKAHEAD_FRAMES`] 前の値に置き換える。
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let [old_l, old_r] = std::mem::replace(&mut self.delay[self.next], [*l, *r]);
            (*l, *r) = (old_l, old_r);
            self.next = (self.next + 1) % LOOKAHEAD_FRAMES;
        }
    }
}
