//! 位置と音量の一括 snapshot を、制御側から DSP worker へ bounded SPSC で送る（Issue #67）。
//!
//! 値ごとの atomic は使わないので、worker が新旧の混ざった組み合わせを見ることはない。
//! 制御側は待たず、queue が満杯の間は最新の 1 件だけを手元に残す。worker は block の先頭で
//! queue の最後の 1 件を適用し、20ms の ramp で目標へ移る。

use audio_core::{AudioError, ErrorCode, Params};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use spatial_dsp::ramp::{PositionRamp, RAMP_FRAMES};

/// snapshot の queue の容量。worker は最後の 1 件だけを使うので、少数でよい。
pub const SETTINGS_QUEUE_CAPACITY: usize = 4;

/// ライブ経路の設定。1 つの snapshot としてまとめて適用する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// 音源の位置。
    pub position: Params,
    /// 音量の線形ゲイン。`[0, 1]`（増幅しない）。
    pub gain: f32,
}

impl Default for Settings {
    /// 正面 1m、ゲイン 1。
    fn default() -> Self {
        Self {
            position: Params {
                azimuth_deg: 0.0,
                elevation_deg: 0.0,
                distance_m: 1.0,
            },
            gain: 1.0,
        }
    }
}

impl Settings {
    /// 位置が `Params::validate` を通り、ゲインが `[0, 1]` であること。
    ///
    /// # Errors
    ///
    /// 範囲外か非有限の値があるとき `InvalidParameter`。
    pub fn validate(&self) -> Result<(), AudioError> {
        self.position.validate()?;
        // NaN は範囲に含まれない。
        if (0.0..=1.0).contains(&self.gain) {
            Ok(())
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }
}

/// バージョン付きの設定。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot {
    /// 1 から始まり、更新のたびに増える。初期値の設定は 0。
    pub version: u64,
    /// 設定。
    pub settings: Settings,
}

/// 送信の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// 送るものは残っていない。
    Sent,
    /// queue が満杯で、最新の 1 件を手元に残した。[`SettingsSender::flush`] で送り直す。
    Pending,
}

/// 制御側。
pub struct SettingsSender {
    queue: HeapProd<Snapshot>,
    pending: Option<Snapshot>,
    version: u64,
}

/// worker 側。
pub struct SettingsReceiver {
    queue: HeapCons<Snapshot>,
}

impl std::fmt::Debug for SettingsSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsSender")
            .field("version", &self.version)
            .field("pending", &self.pending)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SettingsReceiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsReceiver").finish_non_exhaustive()
    }
}

/// 送り手と受け手の組を作る。
#[must_use]
pub fn settings_queue() -> (SettingsSender, SettingsReceiver) {
    let (producer, consumer) = HeapRb::new(SETTINGS_QUEUE_CAPACITY).split();
    (
        SettingsSender {
            queue: producer,
            pending: None,
            version: 0,
        },
        SettingsReceiver { queue: consumer },
    )
}

impl SettingsSender {
    /// 設定を次のバージョンにして送り、そのバージョンを返す。待たない。
    ///
    /// # Errors
    ///
    /// 不正な設定のとき。何も送らず、バージョンも進めない。
    pub fn send(&mut self, settings: Settings) -> Result<u64, AudioError> {
        settings.validate()?;
        self.version += 1;
        self.pending = Some(Snapshot {
            version: self.version,
            settings,
        });
        self.flush();
        Ok(self.version)
    }

    /// 手元に残った snapshot を送る。制御側が定期的に呼ぶ。
    pub fn flush(&mut self) -> Delivery {
        if let Some(snapshot) = self.pending.take()
            && let Err(rejected) = self.queue.try_push(snapshot)
        {
            self.pending = Some(rejected);
            return Delivery::Pending;
        }
        Delivery::Sent
    }

    /// 直近に受け付けたバージョン。
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }
}

impl SettingsReceiver {
    /// queue の最後の snapshot を取り出す。なければ `None`。確保もロックもしない。
    pub fn latest(&mut self) -> Option<Snapshot> {
        let mut latest = None;
        // 送り手が足し続けても、1 回の呼び出しは容量の分で終える。
        for _ in 0..SETTINGS_QUEUE_CAPACITY {
            match self.queue.try_pop() {
                Some(snapshot) => latest = Some(snapshot),
                None => break,
            }
        }
        latest
    }
}

/// 音量の 20ms ramp。位置の [`PositionRamp`] と同じ長さで、sample ごとに補間する。
#[derive(Debug, Clone, Copy)]
struct GainRamp {
    from: f32,
    to: f32,
    elapsed: u32,
}

impl GainRamp {
    fn new(gain: f32) -> Self {
        Self {
            from: gain,
            to: gain,
            elapsed: RAMP_FRAMES,
        }
    }

    fn current(&self) -> f32 {
        if self.elapsed >= RAMP_FRAMES {
            return self.to;
        }
        // elapsed と RAMP_FRAMES は 960 以下で、u16 に収まる。
        let elapsed = u16::try_from(self.elapsed).unwrap_or(u16::MAX);
        let length = u16::try_from(RAMP_FRAMES).unwrap_or(u16::MAX);
        self.from + (self.to - self.from) * (f32::from(elapsed) / f32::from(length))
    }

    fn set_target(&mut self, gain: f32) {
        if gain.to_bits() != self.to.to_bits() {
            *self = Self {
                from: self.current(),
                to: gain,
                elapsed: 0,
            };
        }
    }

    fn apply(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let gain = self.current();
            *l *= gain;
            *r *= gain;
            self.elapsed = self.elapsed.saturating_add(1).min(RAMP_FRAMES);
        }
    }
}

/// worker が持つ、適用中の設定。
#[derive(Debug)]
pub(crate) struct AppliedSettings {
    updates: SettingsReceiver,
    position: PositionRamp,
    gain: GainRamp,
}

impl AppliedSettings {
    pub(crate) fn new(initial: Settings, updates: SettingsReceiver) -> Result<Self, AudioError> {
        initial.validate()?;
        Ok(Self {
            updates,
            position: PositionRamp::new(initial.position)?,
            gain: GainRamp::new(initial.gain),
        })
    }

    /// block の先頭で呼ぶ。届いた最後の snapshot を目標にし、そのバージョンを返す。
    pub(crate) fn begin_block(&mut self) -> Option<u64> {
        let snapshot = self.updates.latest()?;
        // 送り手が検査済みなので失敗しない。失敗しても直前の目標を使い続ける。
        if self
            .position
            .set_target(snapshot.settings.position)
            .is_err()
        {
            return None;
        }
        self.gain.set_target(snapshot.settings.gain);
        Some(snapshot.version)
    }

    /// 長さ `frames` の block に使う位置を返して進める。
    pub(crate) fn next_position(&mut self, frames: usize) -> Params {
        self.position.next_block(frames)
    }

    /// DSP の出力に音量を掛ける。
    pub(crate) fn apply_gain(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.gain.apply(left, right);
    }
}
