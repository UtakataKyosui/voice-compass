//! 軽量なアルゴリズム reverb（Issue #79、e04-asmr-dsp の D7）。
//!
//! 静的な初期反射（左右 4 本ずつの tap）と、4 本の FDN（Feedback Delay Network）の残響を dry に
//! 足す。IR は使わない。tail は 2 秒で打ち切る。処理は確保もロックもしない。

use audio_core::{AudioError, ErrorCode};

/// reverb wet の上限。
pub const MAX_REVERB_WET: f32 = 0.15;

/// 範囲を検査した reverb wet。0 は reverb OFF（既定）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReverbWet(f32);

impl ReverbWet {
    /// reverb OFF。
    pub const OFF: Self = Self(0.0);

    /// `0..=0.15` の値を受け付ける。
    ///
    /// # Errors
    /// 範囲外と非有限値は `InvalidParameter`（clamp しない）。
    pub fn new(wet: f32) -> Result<Self, AudioError> {
        if (0.0..=MAX_REVERB_WET).contains(&wet) {
            Ok(Self(wet))
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }

    /// 線形の wet の量。
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

/// reverb の tail の上限（frames）。48kHz で 2 秒。無音の入力がこれだけ続くと出力は 0 になる。
pub const REVERB_TAIL_FRAMES: usize = 96_000;
/// tail の最後に直線で fade する長さ（frames）。200ms。
const FADE_FRAMES: usize = 9_600;
/// 残響が 60dB 減衰するまでの frames。1.2 秒。
const DECAY_FRAMES: f32 = 57_600.0;
/// 初期反射の `(遅延 frames, ゲイン)`。左右それぞれの入力から取る。
const EARLY_TAPS: [[(usize, f32); 4]; 2] = [
    [(341, 0.7), (638, 0.5), (1_147, 0.35), (1_810, 0.25)],
    [(427, 0.7), (821, 0.5), (1_406, 0.35), (2_011, 0.25)],
];
/// FDN の 4 本の遅延（frames）。互いに素。
const FDN_DELAYS: [usize; 4] = [1_433, 1_601, 1_867, 2_053];

/// 固定長の遅延線。`new` の後は確保しない。
#[derive(Debug, Clone)]
struct Delay {
    samples: Vec<f32>,
    next: usize,
}

impl Delay {
    fn new(frames: usize) -> Self {
        Self {
            samples: vec![0.0; frames],
            next: 0,
        }
    }

    /// `frames` 前（`1..=長さ`）の値。
    fn tap(&self, frames: usize) -> f32 {
        self.samples[(self.next + self.samples.len() - frames) % self.samples.len()]
    }

    /// 長さの分だけ前の値。
    fn oldest(&self) -> f32 {
        self.samples[self.next]
    }

    fn push(&mut self, x: f32) {
        self.samples[self.next] = x;
        self.next = (self.next + 1) % self.samples.len();
    }

    fn clear(&mut self) {
        self.samples.fill(0.0);
    }
}

/// 初期反射と FDN の残響を dry に足す stereo の reverb。
#[derive(Debug, Clone)]
pub(crate) struct Reverb {
    wet: f32,
    early: [Delay; 2],
    lines: [Delay; 4],
    gains: [f32; 4],
    /// 最後に 0 でない入力があってからの frames。[`REVERB_TAIL_FRAMES`] で頭打ち。
    silent_frames: usize,
}

impl Reverb {
    /// buffer を確保する。
    pub(crate) fn new(wet: ReverbWet) -> Self {
        let longest = EARLY_TAPS
            .iter()
            .flatten()
            .fold(1, |max, &(at, _)| max.max(at));
        let gain = |delay: usize| {
            let delay = f32::from(u16::try_from(delay).unwrap_or(u16::MAX));
            10.0_f32.powf(-3.0 * delay / DECAY_FRAMES)
        };
        Self {
            wet: wet.value(),
            early: [Delay::new(longest), Delay::new(longest)],
            lines: FDN_DELAYS.map(Delay::new),
            gains: FDN_DELAYS.map(gain),
            silent_frames: REVERB_TAIL_FRAMES,
        }
    }

    /// 履歴を消す。
    pub(crate) fn reset(&mut self) {
        self.clear();
        self.silent_frames = REVERB_TAIL_FRAMES;
    }

    fn clear(&mut self) {
        self.early
            .iter_mut()
            .chain(&mut self.lines)
            .for_each(Delay::clear);
    }

    /// 1 frame 分の反射と残響（dry を含まない）。
    fn reflect(&mut self, input: [f32; 2]) -> [f32; 2] {
        let mut early = [0.0; 2];
        for ((out, line), (taps, x)) in early
            .iter_mut()
            .zip(&mut self.early)
            .zip(EARLY_TAPS.iter().zip(input))
        {
            *out = taps.iter().map(|&(at, gain)| gain * line.tap(at)).sum();
            line.push(x);
        }
        let [a, b, c, d] = std::array::from_fn(|i| self.lines[i].oldest() * self.gains[i]);
        // 4 次の Hadamard 行列（直交）で混ぜる。
        let mixed = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        let [left, right] = input;
        for ((line, feedback), x) in self
            .lines
            .iter_mut()
            .zip(mixed)
            .zip([left, right, left, right])
        {
            line.push(0.5 * feedback + 0.5 * x);
        }
        [
            early[0] + f32::midpoint(a, c),
            early[1] + f32::midpoint(b, d),
        ]
    }

    /// `left` と `right` に反射と残響を足す。入力は finite であること。確保しない。
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            if l.abs() > 0.0 || r.abs() > 0.0 {
                self.silent_frames = 0;
            } else if self.silent_frames < REVERB_TAIL_FRAMES {
                self.silent_frames += 1;
                if self.silent_frames == REVERB_TAIL_FRAMES {
                    self.clear();
                }
            }
            if self.silent_frames == REVERB_TAIL_FRAMES {
                continue;
            }
            let fade = (REVERB_TAIL_FRAMES - self.silent_frames).min(FADE_FRAMES);
            let fade = f32::from(u16::try_from(fade).unwrap_or(u16::MAX))
                / f32::from(u16::try_from(FADE_FRAMES).unwrap_or(u16::MAX));
            let [wet_l, wet_r] = self.reflect([*l, *r]);
            *l += self.wet * fade * wet_l;
            *r += self.wet * fade * wet_r;
        }
    }
}

#[cfg(test)]
mod tests {
    use audio_core::ErrorCode;

    use super::{FADE_FRAMES, REVERB_TAIL_FRAMES, Reverb, ReverbWet};

    #[test]
    fn wet_range_is_0_to_0_15_and_off_by_default() {
        for wet in [0.0, 0.05, 0.15] {
            assert!(ReverbWet::new(wet).is_ok(), "{wet} は範囲内");
        }
        for wet in [0.2, 0.150_1, -0.001, f32::NAN, f32::INFINITY] {
            let error = ReverbWet::new(wet).expect_err("範囲外");
            assert_eq!(error.code, ErrorCode::InvalidParameter, "{wet}");
        }
        assert_eq!(ReverbWet::default(), ReverbWet::OFF, "既定は OFF");
    }

    /// 左だけのインパルスを `len` frames 処理する。
    fn impulse_response(len: usize) -> (Vec<f32>, Vec<f32>) {
        let mut reverb = Reverb::new(ReverbWet::new(0.15).expect("範囲内"));
        let (mut left, mut right) = (vec![0.0; len], vec![0.0; len]);
        left[0] = 1.0;
        for (l, r) in left.chunks_mut(256).zip(right.chunks_mut(256)) {
            reverb.process(l, r);
        }
        (left, right)
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |max, v| max.max(v.abs()))
    }

    #[test]
    fn dry_passes_unchanged_and_the_first_reflection_follows_it() {
        let (left, _) = impulse_response(1_000);
        assert_eq!(left[0].to_bits(), 1.0_f32.to_bits(), "dry はそのまま");
        assert_eq!(peak(&left[1..341]), 0.0, "反射の前は無音");
        assert!((left[341] - 0.15 * 0.7).abs() < 1e-6, "最初の反射");
    }

    #[test]
    fn tail_fades_out_over_the_last_200_ms_and_is_zero_after_2_s() {
        let (left, right) = impulse_response(REVERB_TAIL_FRAMES + 4_800);
        for channel in [&left, &right] {
            assert!(
                channel[REVERB_TAIL_FRAMES..]
                    .iter()
                    .all(|v| v.to_bits() == 0),
                "2 秒後以降は 0"
            );
            let fade = &channel[REVERB_TAIL_FRAMES - FADE_FRAMES..REVERB_TAIL_FRAMES];
            let peaks: Vec<f32> = fade.chunks(FADE_FRAMES / 4).map(peak).collect();
            assert!(peaks[0] > 0.0, "fade の前半は鳴っている");
            assert!(
                peaks.windows(2).all(|w| w[1] < w[0]),
                "単調に減衰する: {peaks:?}"
            );
        }
    }

    #[test]
    fn reset_silences_the_reverb() {
        let mut reverb = Reverb::new(ReverbWet::new(0.15).expect("範囲内"));
        let (mut l, mut r) = (vec![0.5; 4_096], vec![0.5; 4_096]);
        reverb.process(&mut l, &mut r);
        reverb.reset();
        let (mut l, mut r) = (vec![0.0; 4_096], vec![0.0; 4_096]);
        reverb.process(&mut l, &mut r);
        assert_eq!(peak(&l) + peak(&r), 0.0, "前の音は残らない");
    }
}
