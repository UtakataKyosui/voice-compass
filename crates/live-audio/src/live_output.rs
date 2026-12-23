//! 出力 callback の最終段: ミュート、Unmute の ramp、sample peak 制限。
//!
//! RT 側は atomic の読み出しと固定長の計算だけをする。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use audio_core::limit_sample_peak;
use spatial_dsp::ramp::RAMP_FRAMES;

use crate::output::StereoSource;
use crate::ring::FrameConsumer;

/// Unmute の ramp を始めるゲイン（-12dB）。worker の chain が掛ける音量に対する相対値。
pub const UNMUTE_START_GAIN: f32 = 0.251_188_64;

/// 制御側と出力 callback が共有する値。
#[derive(Debug)]
pub struct MuteSwitch {
    muted: AtomicBool,
    callbacks: AtomicU64,
}

impl Default for MuteSwitch {
    /// ミュートした状態。
    fn default() -> Self {
        Self {
            muted: AtomicBool::new(true),
            callbacks: AtomicU64::new(0),
        }
    }
}

impl MuteSwitch {
    /// ミュートする。次の callback から無音になる。
    pub fn mute(&self) {
        self.muted.store(true, Ordering::Release);
    }

    /// ミュートを解く。次の callback から -12dB の ramp で音が出る。
    pub fn unmute(&self) {
        self.muted.store(false, Ordering::Release);
    }

    /// ミュートしているか。
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Acquire)
    }

    /// 出力 callback が呼ばれた回数の累計。
    #[must_use]
    pub fn callbacks(&self) -> u64 {
        self.callbacks.load(Ordering::Acquire)
    }
}

/// 出力側の ring を読み、ミュートと peak 制限を掛けて出力へ渡す。
#[derive(Debug)]
pub struct LiveOutput {
    ring: FrameConsumer<[f32; 2]>,
    switch: Arc<MuteSwitch>,
    /// Unmute してから出力した frames。ミュート中は `None`。
    ramp: Option<u32>,
}

impl LiveOutput {
    /// ring と切り替えから作る。
    #[must_use]
    pub fn new(ring: FrameConsumer<[f32; 2]>, switch: Arc<MuteSwitch>) -> Self {
        Self {
            ring,
            switch,
            ramp: None,
        }
    }
}

fn ramp_gain(position: u32) -> f32 {
    if position >= RAMP_FRAMES {
        return 1.0;
    }
    // position と RAMP_FRAMES は 960 以下で、u16 に収まる。
    let position = u16::try_from(position).unwrap_or(u16::MAX);
    let length = u16::try_from(RAMP_FRAMES).unwrap_or(u16::MAX);
    UNMUTE_START_GAIN + (1.0 - UNMUTE_START_GAIN) * (f32::from(position) / f32::from(length))
}

impl StereoSource for LiveOutput {
    fn pull<W: FnMut([f32; 2])>(&mut self, frames: usize, mut write: W) {
        self.switch.callbacks.fetch_add(1, Ordering::Release);
        // 連続する不足の後は、制御側が Faulted にするのを待たずに無音にする。
        let silent = self.switch.is_muted() || self.ring.sustained_underflow();
        let mut ramp = if silent {
            None
        } else {
            Some(self.ramp.unwrap_or(0))
        };
        self.ring.pop_or_silence(frames, |frame| {
            let Some(position) = ramp.as_mut() else {
                write([0.0; 2]);
                return;
            };
            let gain = ramp_gain(*position);
            *position = position.saturating_add(1).min(RAMP_FRAMES);
            let mut limited = [frame[0] * gain, frame[1] * gain];
            // 制限した sample の数は、RT 側では使わない。
            let _ = limit_sample_peak(&mut limited);
            write(limited);
        });
        self.ramp = ramp;
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;
    use std::sync::Arc;

    use audio_core::SAMPLE_PEAK_CEILING;

    use super::{LiveOutput, MuteSwitch};
    use crate::output::StereoSource;
    use crate::ring::frame_ring;

    /// chain の limiter を通らない値が ring にあっても、callback が上限に収める。
    #[test]
    fn the_callback_limits_the_peak_on_its_own() {
        let capacity = NonZeroUsize::new(2_048).expect("0 でない");
        let (mut tx, rx, _) = frame_ring::<[f32; 2]>(capacity);
        tx.push(std::iter::repeat_n([4.0, -4.0], 1_500));
        let switch = Arc::new(MuteSwitch::default());
        switch.unmute();
        let mut output = LiveOutput::new(rx, switch);
        let mut played = Vec::new();
        output.pull(1_500, |frame| played.push(frame));
        assert!(
            played
                .iter()
                .flatten()
                .all(|v| v.abs() <= SAMPLE_PEAK_CEILING),
            "上限を超えた"
        );
        assert_eq!(
            played.last().map(|[l, _]| l.to_bits()),
            Some(SAMPLE_PEAK_CEILING.to_bits()),
            "制限に達している"
        );
    }
}
