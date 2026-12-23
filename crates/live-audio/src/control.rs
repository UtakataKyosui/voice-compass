//! 位置、EQ、ゲインの一括 snapshot を、制御側から DSP worker へ bounded SPSC で送る
//! （Issue #67、#74）。
//!
//! 値ごとの atomic は使わないので、worker が新旧の混ざった組み合わせを見ることはない。
//! 制御側は待たず、queue が満杯の間は最新の 1 件だけを手元に残す。worker は block の先頭で
//! queue の最後の 1 件を適用し、20ms の ramp（EQ は crossfade）で目標へ移る。
//! reverb の wet は snapshot に含めない。開始時に決まる（[`crate::PipelineConfig::reverb`]）。

use audio_core::{AudioError, Params};
use effects::{Chain, ChainSettings, EqSettings, GainDb, ReverbWet};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use spatial_dsp::ramp::PositionRamp;

use crate::tap::TapReceiver;

/// snapshot の queue の容量。worker は最後の 1 件だけを使うので、少数でよい。
pub const SETTINGS_QUEUE_CAPACITY: usize = 4;

/// ライブ経路の設定。1 つの snapshot としてまとめて適用する。
///
/// EQ とゲインは型が範囲を保証する（[`EqSettings::new`]、[`GainDb::new`]）。範囲外の値は
/// `Settings` にできない。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// 音源の位置。
    pub position: Params,
    /// 入力の直後に掛けるゲイン（-60〜0dB）。
    pub input_gain: GainDb,
    /// HRTF の前の mono の shelf EQ。
    pub eq: EqSettings,
    /// limiter の直前に掛ける音量（-60〜0dB）。無音にするときはミュートを使う。
    pub master_gain: GainDb,
}

impl Default for Settings {
    /// 正面 1m、EQ は平坦、input と master は 0dB。
    fn default() -> Self {
        Self {
            position: Params {
                azimuth_deg: 0.0,
                elevation_deg: 0.0,
                distance_m: 1.0,
            },
            input_gain: GainDb::UNITY,
            eq: EqSettings::default(),
            master_gain: GainDb::UNITY,
        }
    }
}

impl Settings {
    /// 位置が `Params::validate` を通ること。
    ///
    /// # Errors
    ///
    /// 位置に範囲外か非有限の値があるとき `InvalidParameter`。
    pub fn validate(&self) -> Result<(), AudioError> {
        self.position.validate()
    }

    /// 開始時の chain の設定にする。
    pub(crate) fn chain_settings(self, reverb: ReverbWet) -> ChainSettings {
        ChainSettings {
            input_gain: self.input_gain,
            eq: self.eq,
            reverb,
            master_gain: self.master_gain,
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
    // 制御側から worker へ渡すもう 1 つの口。worker は作るときに取り出す。
    tap: Option<TapReceiver>,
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
        SettingsReceiver {
            queue: consumer,
            tap: None,
        },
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
    /// 出力の分岐先の受け渡しを持たせる。
    pub(crate) fn set_tap(&mut self, tap: TapReceiver) {
        self.tap = Some(tap);
    }

    pub(crate) fn take_tap(&mut self) -> Option<TapReceiver> {
        self.tap.take()
    }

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

/// worker が持つ、適用中の設定。位置の ramp はここで持ち、EQ とゲインは [`Chain`] が移す。
#[derive(Debug)]
pub(crate) struct AppliedSettings {
    updates: SettingsReceiver,
    position: PositionRamp,
}

impl AppliedSettings {
    pub(crate) fn new(initial: Settings, updates: SettingsReceiver) -> Result<Self, AudioError> {
        initial.validate()?;
        Ok(Self {
            updates,
            position: PositionRamp::new(initial.position)?,
        })
    }

    /// block の先頭で呼ぶ。届いた最後の snapshot を位置の ramp と `chain` の目標にし、その
    /// バージョンを返す。確保もロックもしない。
    pub(crate) fn begin_block(&mut self, chain: &mut Chain) -> Option<u64> {
        let Snapshot { version, settings } = self.updates.latest()?;
        // 送り手が検査済みなので失敗しない。失敗しても直前の目標を使い続ける。
        // 失敗しうる 2 つを先に済ませ、一部だけが変わらないようにする。
        if settings.position.validate().is_err() || chain.set_eq(settings.eq).is_err() {
            return None;
        }
        self.position.set_target(settings.position).ok()?;
        chain.set_input_gain(settings.input_gain);
        chain.set_master_gain(settings.master_gain);
        Some(version)
    }

    /// 長さ `frames` の block に使う位置を返して進める。
    pub(crate) fn next_position(&mut self, frames: usize) -> Params {
        self.position.next_block(frames)
    }
}
