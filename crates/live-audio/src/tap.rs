//! 出力側の ring へ積む値の受け口（録音の分岐、Issue #99、e06-record-routing の D10）。
//!
//! DSP worker は block ごとに、master gain と limiter の後の左右を [`OutputTap::push`] に渡してから
//! 出力側の ring へ積む。出力 callback のミュートと Unmute の ramp は通らないので、ミュートしていても
//! 受け口には音が届く。このクレートは受け取り側（録音など）を知らない。
//!
//! 受け口は制御側が作って worker へ送り、worker は使い終えたら制御側へ返す。worker は受け口を
//! 破棄しない（破棄は確保を解放しうる）。受け渡しは 2 本の bounded SPSC で、どちらの側も待たない。
//! 例外は、切り離した worker が終わる前に session を破棄した場合で、受け口は worker の thread の
//! 終了と一緒に破棄されることがある（処理ループの外）。

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

/// DSP worker が出力を渡す先。
pub trait OutputTap: Send + 'static {
    /// 1 block の planar の左右を受け取る。DSP worker の上で呼ばれるので、確保、解放、ロック、
    /// 待ち、IO、ログをしてはならない。
    fn push(&mut self, left: &[f32], right: &[f32]);
}

/// 同時に制御側へ戻っていない受け口の上限。外した受け口が worker から戻る前に、次を付けられる。
const OUTSTANDING: usize = 2;

enum Command {
    Attach(Box<dyn OutputTap>),
    Detach,
}

/// 制御側の端。
pub(crate) struct TapSender {
    commands: HeapProd<Command>,
    returned: HeapCons<Box<dyn OutputTap>>,
    outstanding: usize,
}

/// worker 側の端。
pub(crate) struct TapReceiver {
    commands: HeapCons<Command>,
    returned: HeapProd<Box<dyn OutputTap>>,
    current: Option<Box<dyn OutputTap>>,
}

impl std::fmt::Debug for TapSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TapSender")
            .field("outstanding", &self.outstanding)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for TapReceiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TapReceiver")
            .field("attached", &self.current.is_some())
            .finish_non_exhaustive()
    }
}

/// 制御側の端と worker 側の端を作る。
pub(crate) fn tap_channel() -> (TapSender, TapReceiver) {
    // 1 つの受け口につき、付ける指示と外す指示の 2 件まで。
    let (commands_tx, commands_rx) = HeapRb::new(2 * OUTSTANDING).split();
    let (returned_tx, returned_rx) = HeapRb::new(OUTSTANDING).split();
    (
        TapSender {
            commands: commands_tx,
            returned: returned_rx,
            outstanding: 0,
        },
        TapReceiver {
            commands: commands_rx,
            returned: returned_tx,
            current: None,
        },
    )
}

impl TapReceiver {
    /// 届いた指示を適用する。block の境界で呼ぶ。確保もロックもしない。
    pub(crate) fn apply_commands(&mut self) {
        while let Some(command) = self.commands.try_pop() {
            let previous = match command {
                Command::Attach(tap) => self.current.replace(tap),
                Command::Detach => self.current.take(),
            };
            if let Some(previous) = previous {
                self.give_back(previous);
            }
        }
    }

    pub(crate) fn push(&mut self, left: &[f32], right: &[f32]) {
        if let Some(tap) = self.current.as_mut() {
            tap.push(left, right);
        }
    }

    fn give_back(&mut self, tap: Box<dyn OutputTap>) {
        // 戻っていない受け口は OUTSTANDING 個までで、戻り口の容量と同じなので満杯にならない。
        // 万一入らなくても worker の上では破棄せず、漏らす。
        if let Err(tap) = self.returned.try_push(tap) {
            std::mem::forget(tap);
        }
    }
}

impl Drop for TapReceiver {
    /// worker の終了で、使っていた受け口を制御側へ返す。
    fn drop(&mut self) {
        if let Some(tap) = self.current.take() {
            self.give_back(tap);
        }
    }
}

impl TapSender {
    /// 戻ってきた受け口を、呼んだ thread（制御側）で破棄する。戻っていない受け口が `keep` 個に
    /// なるまでで止める。受け口は付けた順に戻るので、`keep` に今の受け口の数を渡すと、終わりを
    /// 知らせる前の受け口は破棄しない（worker は失敗すると、外す指示の前でも受け口を返す）。
    pub(crate) fn collect(&mut self, keep: usize) {
        while self.outstanding > keep && self.returned.try_pop().is_some() {
            self.outstanding -= 1;
        }
    }

    /// worker が端を手放していて、残りを制御側で破棄できる。
    pub(crate) fn is_released(&self) -> bool {
        !self.returned.write_is_held()
    }

    /// 次の受け口を送れるか。
    pub(crate) fn has_room(&mut self) -> bool {
        self.collect(0);
        self.outstanding < OUTSTANDING
    }

    /// 受け口を worker へ送る。[`Self::has_room`] を確かめてから呼ぶ。
    pub(crate) fn attach(&mut self, tap: Box<dyn OutputTap>) -> bool {
        let sent = self.has_room() && self.commands.try_push(Command::Attach(tap)).is_ok();
        if sent {
            self.outstanding += 1;
        }
        sent
    }

    /// 今の受け口を返すよう指示する。
    pub(crate) fn detach(&mut self) {
        // 指示は受け口 1 つにつき 2 件までなので、満杯にならない。
        let _ = self.commands.try_push(Command::Detach);
    }
}
