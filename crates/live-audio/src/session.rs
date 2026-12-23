//! ライブ経路の状態機械と安全停止（Issue #71）。
//!
//! 制御側の thread が [`LiveSession::poll`] を定期的に呼ぶ（20ms 程度の間隔を想定）。時刻は
//! 呼び出し側が渡すので、試験は仮想時間で行える。
//!
//! Stopped → Starting → Running → Stopping → Stopped。実行中の異常は Faulted にし、stream を
//! 止めて worker を切り離す。Faulted からは [`LiveSession::reset`] でだけ Stopped に戻る。
//! どの経路でも、再生を自動で再開しない。
//!
//! 出力の分岐先（[`LiveSession::attach_tap`]、録音）は Running の間だけ付けられる。ミュートとは
//! 独立で、付け外しは monitor の出力を変えない。停止と Faulted では外し、理由を [`TapEnd`] で
//! 制御側に知らせる。
//!
//! 切断、経路の切り替え、サンプルレートの変更、権限拒否は backend の error callback で知り、
//! 次の [`LiveSession::poll`] で Faulted にする（Issue #70）。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use audio_core::{AudioError, AudioProcessor};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::backend::{AudioBackend, StreamErrorKind};
use crate::control::Settings;
use crate::device::Direction;
use crate::error::LiveError;
use crate::input::{InputLevel, LevelMeter};
use crate::live_output::{LiveOutput, MuteSwitch};
use crate::pipeline::{Pipeline, PipelineConfig, Progress};
use crate::ring::RingStats;
use crate::tap::{OutputTap, TapSender};
use crate::worker::{ProcessorFactory, WorkerRunner};

/// 進捗がないとみなすまでの時間。
pub const NO_PROGRESS_TIMEOUT: Duration = Duration::from_millis(100);

/// 状態の通知の queue の容量。
const EVENT_CAPACITY: usize = 64;

/// ライブ経路の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveState {
    /// 停止している。
    Stopped,
    /// デバイスを開き、worker の準備と起動前の蓄積を待っている。
    Starting,
    /// 動いている。開始直後はミュート。
    Running,
    /// 停止の途中。
    Stopping,
    /// 異常で停止した。[`LiveSession::reset`] まで開始できない。
    Faulted,
}

/// 停止か異常の原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cause {
    /// 開始できなかった。
    StartFailed(LiveError),
    /// 出力の不足が続いた。
    SustainedUnderflow,
    /// 入力の超過が続いた。
    SustainedOverflow,
    /// 出力 callback が呼ばれなくなった。
    NoOutputProgress,
    /// DSP worker が block を作らなくなった。
    NoDspProgress,
    /// DSP かリサンプラーが失敗した。
    DspFailed,
    /// デバイスの切断、経路の切り替え、構成（サンプルレート）の変更、権限拒否。
    Device {
        /// 異常を報告した stream の向き。
        direction: Direction,
        /// 異常の種類。
        kind: StreamErrorKind,
    },
}

/// 状態の変化。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateChange {
    /// 移った先の状態。
    pub state: LiveState,
    /// その時点で分かっている原因。
    pub cause: Option<Cause>,
}

/// 出力の分岐先を外した理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapEnd {
    /// [`LiveSession::detach_tap`] で外した。
    Detached,
    /// 利用者の停止か、session の破棄。
    Stopped,
    /// ライブ経路が Faulted になった。原因は [`LiveSession::cause`]。
    Faulted,
}

/// [`TapId`] の払い出し。session を作り直しても同じ番号にならない。
static NEXT_TAP: AtomicU64 = AtomicU64::new(1);

/// 付けた出力の分岐先を指す番号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapId(u64);

struct Tapped {
    id: TapId,
    on_end: Box<dyn FnOnce(TapEnd) + Send>,
}

/// 状態の変化の受け口。UI へ中継する側が持つ。
pub struct EventReceiver {
    queue: HeapCons<StateChange>,
}

impl std::fmt::Debug for EventReceiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventReceiver").finish_non_exhaustive()
    }
}

impl EventReceiver {
    /// 届いている変化を古い順に取り出す。
    pub fn drain(&mut self) -> Vec<StateChange> {
        std::iter::from_fn(|| self.queue.try_pop()).collect()
    }
}

/// 観測値。停止した後は、停止の直前の値が残る。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Metrics {
    /// 入力側の ring の overflow と underflow。
    pub input_ring: RingStats,
    /// 出力側の ring の overflow と underflow。
    pub output_ring: RingStats,
    /// 入力側の ring の queue 深さ（frames）。
    pub input_depth: usize,
    /// 出力側の ring の queue 深さ（frames）。
    pub output_depth: usize,
    /// 入力クロックの補正量（ppm）。
    pub correction_ppm: f64,
    /// DSP が処理した block の数。
    pub blocks: u64,
    /// 1 block の DSP の処理時間の最大値。
    pub worst_block_time: Duration,
}

/// 入力と出力のレベル。出力は、ミュートと peak 制限の後のデバイスへ渡した値。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    /// 選んだ入力 ch。
    pub input: InputLevel,
    /// 出力の 2ch をまとめた値。
    pub output: InputLevel,
}

/// 値が最後に変わった時刻を覚える。
#[derive(Debug, Clone, Copy, Default)]
struct Watchdog {
    value: u64,
    changed_at: Duration,
}

impl Watchdog {
    fn new(value: u64, now: Duration) -> Self {
        Self {
            value,
            changed_at: now,
        }
    }

    /// 値が [`NO_PROGRESS_TIMEOUT`] 以上変わっていなければ `true`。
    fn stalled(&mut self, value: u64, now: Duration) -> bool {
        if value != self.value {
            *self = Self::new(value, now);
        }
        now.saturating_sub(self.changed_at) >= NO_PROGRESS_TIMEOUT
    }
}

struct Active {
    pipeline: Pipeline,
    switch: Arc<MuteSwitch>,
    output_level: Arc<LevelMeter>,
    output: Watchdog,
    dsp: Watchdog,
}

/// ライブ経路の状態機械。
pub struct LiveSession<B, R, P> {
    backend: B,
    runner: R,
    factory: ProcessorFactory<P>,
    settings: Settings,
    state: LiveState,
    cause: Option<Cause>,
    active: Option<Active>,
    metrics: Metrics,
    events: HeapProd<StateChange>,
    receiver: Option<EventReceiver>,
    tapped: Option<Tapped>,
    // 止めたが、worker がまだ受け口を返していない経路の受け渡し口。
    retired: Vec<TapSender>,
}

impl<B, R, P> std::fmt::Debug for LiveSession<B, R, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveSession")
            .field("state", &self.state)
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}

impl<B, R, P> LiveSession<B, R, P>
where
    B: AudioBackend,
    R: WorkerRunner,
    P: AudioProcessor + 'static,
{
    /// Stopped の状態で作る。
    pub fn new(backend: B, runner: R, factory: ProcessorFactory<P>) -> Self {
        let (events, queue) = HeapRb::new(EVENT_CAPACITY).split();
        Self {
            backend,
            runner,
            factory,
            settings: Settings::default(),
            state: LiveState::Stopped,
            cause: None,
            active: None,
            metrics: Metrics::default(),
            events,
            receiver: Some(EventReceiver { queue }),
            tapped: None,
            retired: Vec::new(),
        }
    }

    /// 現在の状態。
    pub fn state(&self) -> LiveState {
        self.state
    }

    /// 直近の停止か異常の原因。次の開始で消える。
    pub fn cause(&self) -> Option<&Cause> {
        self.cause.as_ref()
    }

    /// backend。
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// 状態の変化の受け口を取り出す。2 回目からは `None`。queue（64 件）が満杯の間の変化は
    /// 捨てるので、現在の状態は [`LiveSession::state`] を正とする。
    pub fn take_event_receiver(&mut self) -> Option<EventReceiver> {
        self.receiver.take()
    }

    /// 出力がミュートか。動いていなければ `true`。
    pub fn is_muted(&self) -> bool {
        self.active
            .as_ref()
            .is_none_or(|active| active.switch.is_muted())
    }

    /// 観測値。
    pub fn metrics(&self) -> Metrics {
        self.active
            .as_ref()
            .map_or(self.metrics, |active| observe(&active.pipeline))
    }

    /// 動いている経路のレベル。読むと peak は 0 に戻る。動いていなければ `None`。
    /// atomic を読むだけで、音声 callback と DSP を待たせない。
    pub fn levels(&self) -> Option<Levels> {
        self.active.as_ref().map(|active| Levels {
            input: active.pipeline.input().level.take(),
            output: active.output_level.take(),
        })
    }

    /// Stopped から開始する。デバイスを開いて worker を起動し、Starting にする。以後は
    /// [`LiveSession::poll`] が Running まで進める。出力はミュートで始まる。
    ///
    /// # Errors
    ///
    /// Stopped でないとき `InvalidState`。開けなかったときは Stopped に戻り、原因を残す。
    pub fn start(&mut self, config: &PipelineConfig) -> Result<(), LiveError> {
        if self.state != LiveState::Stopped {
            return Err(LiveError::InvalidState);
        }
        self.cause = None;
        self.metrics = Metrics::default();
        self.enter(LiveState::Starting);
        let switch = Arc::new(MuteSwitch::default());
        let shared = Arc::clone(&switch);
        let output_level = Arc::new(LevelMeter::default());
        let meter = Arc::clone(&output_level);
        let opened = Pipeline::open(
            &self.backend,
            config,
            &mut self.runner,
            Arc::clone(&self.factory),
            self.settings,
            move |ring| LiveOutput::new(ring, shared).with_meter(meter),
        );
        match opened {
            Ok(pipeline) => {
                self.active = Some(Active {
                    pipeline,
                    switch,
                    output_level,
                    output: Watchdog::default(),
                    dsp: Watchdog::default(),
                });
                Ok(())
            }
            Err(error) => {
                self.cause = Some(Cause::StartFailed(error.clone()));
                self.enter(LiveState::Stopped);
                Err(error)
            }
        }
    }

    /// 出力の分岐先を付けられることを確かめる。
    ///
    /// # Errors
    ///
    /// Running でないとき、すでに付いているとき、外した分岐先が worker からまだ戻らないとき
    /// `InvalidState`。
    pub fn check_tap_attachable(&mut self) -> Result<(), LiveError> {
        // 付いている間は、戻り口を読まない（終わりを知らせる前に分岐先を破棄しないため）。
        if self.state != LiveState::Running || self.tapped.is_some() {
            return Err(LiveError::InvalidState);
        }
        let room = self
            .active
            .as_mut()
            .and_then(|active| active.pipeline.tap_mut())
            .is_some_and(TapSender::has_room);
        if room {
            Ok(())
        } else {
            Err(LiveError::InvalidState)
        }
    }

    /// DSP worker が次の block から、出力側の ring へ積む値を `tap` にも渡すようにする。
    /// ミュートの状態と monitor の出力は変えない。同時に付けられるのは 1 つ。
    ///
    /// `on_end` は、外すときにこのメソッドを呼んだのと同じ制御側で 1 回だけ呼ぶ
    /// （[`TapEnd`]）。worker の応答を待たないので、worker が止まっていても呼ばれる。
    /// `on_end` で IO や待ちをすると制御の周回が止まるので、しない。`tap` は worker から戻った後に
    /// 制御側で破棄する。
    ///
    /// # Errors
    ///
    /// [`LiveSession::check_tap_attachable`] と同じ。`tap` は呼んだ thread で破棄し、`on_end` は
    /// 呼ばない。
    pub fn attach_tap(
        &mut self,
        tap: Box<dyn OutputTap>,
        on_end: impl FnOnce(TapEnd) + Send + 'static,
    ) -> Result<TapId, LiveError> {
        self.check_tap_attachable()?;
        let sent = self
            .active
            .as_mut()
            .and_then(|active| active.pipeline.tap_mut())
            .is_some_and(|sender| sender.attach(tap));
        if !sent {
            return Err(LiveError::InvalidState);
        }
        let id = TapId(NEXT_TAP.fetch_add(1, Ordering::Relaxed));
        self.tapped = Some(Tapped {
            id,
            on_end: Box::new(on_end),
        });
        Ok(id)
    }

    /// `id` の分岐先を外す。すでに外れていれば何もしない。`on_end` は戻る前に呼ぶ。分岐先の
    /// 破棄は、worker が返した後の [`LiveSession::poll`] などで行う。
    pub fn detach_tap(&mut self, id: TapId) {
        if self.tapped.as_ref().is_none_or(|tapped| tapped.id != id) {
            return;
        }
        self.end_tap(TapEnd::Detached);
        if let Some(sender) = self
            .active
            .as_mut()
            .and_then(|active| active.pipeline.tap_mut())
        {
            sender.detach();
        }
    }

    /// 起動を進め、異常を調べる。`now` は単調に増える任意の起点からの時刻。
    pub fn poll(&mut self, now: Duration) -> LiveState {
        self.collect_taps();
        match self.state {
            LiveState::Starting => self.poll_starting(now),
            LiveState::Running => self.poll_running(now),
            LiveState::Stopped | LiveState::Stopping | LiveState::Faulted => {}
        }
        self.state
    }

    /// 停止する。Stopped では何もしない。Faulted は戻さない（[`LiveSession::reset`] を使う）。
    ///
    /// # Errors
    ///
    /// stream の停止に失敗したとき。その場合も Stopped になる。
    pub fn stop(&mut self) -> Result<(), LiveError> {
        if !matches!(self.state, LiveState::Starting | LiveState::Running) {
            return Ok(());
        }
        self.enter(LiveState::Stopping);
        self.end_tap(TapEnd::Stopped);
        let mut result = Ok(());
        if let Some(mut active) = self.active.take() {
            active.switch.mute();
            self.metrics = observe(&active.pipeline);
            let tap = active.pipeline.take_tap();
            result = active.pipeline.stop();
            // worker の終了を待った後なので、受け口はここで戻っている。
            self.retire(tap);
        }
        self.enter(LiveState::Stopped);
        result
    }

    /// Faulted を確認して Stopped に戻す。再生は始めない。
    ///
    /// # Errors
    ///
    /// Faulted でないとき `InvalidState`。
    pub fn reset(&mut self) -> Result<(), LiveError> {
        if self.state != LiveState::Faulted {
            return Err(LiveError::InvalidState);
        }
        self.enter(LiveState::Stopped);
        Ok(())
    }

    /// ミュートを解く。
    ///
    /// # Errors
    ///
    /// Running でないとき `InvalidState`。
    pub fn unmute(&mut self) -> Result<(), LiveError> {
        match (self.state, &self.active) {
            (LiveState::Running, Some(active)) => {
                active.switch.unmute();
                Ok(())
            }
            _ => Err(LiveError::InvalidState),
        }
    }

    /// ミュートする。どの状態でも呼べる。
    pub fn mute(&mut self) {
        if let Some(active) = &self.active {
            active.switch.mute();
        }
    }

    /// 位置、EQ、ゲインを更新する。停止中の値は次の開始で使う。
    ///
    /// # Errors
    ///
    /// 不正な値のとき。直前の設定を使い続ける。
    pub fn update_settings(&mut self, settings: Settings) -> Result<(), AudioError> {
        settings.validate()?;
        self.settings = settings;
        if let Some(active) = &mut self.active {
            active.pipeline.update_settings(settings)?;
        }
        Ok(())
    }

    fn enter(&mut self, state: LiveState) {
        self.state = state;
        // 満杯なら捨てる。現在の状態は state() で読める。
        drop(self.events.try_push(StateChange {
            state,
            cause: self.cause.clone(),
        }));
    }

    fn end_tap(&mut self, end: TapEnd) {
        if let Some(tapped) = self.tapped.take() {
            (tapped.on_end)(end);
        }
    }

    fn retire(&mut self, tap: Option<TapSender>) {
        self.retired.extend(tap);
        self.collect_taps();
    }

    /// worker が返した分岐先を破棄する。worker が端を手放した受け渡し口は捨てる。
    fn collect_taps(&mut self) {
        let keep = usize::from(self.tapped.is_some());
        if let Some(sender) = self
            .active
            .as_mut()
            .and_then(|active| active.pipeline.tap_mut())
        {
            sender.collect(keep);
        }
        self.retired.retain_mut(|sender| {
            let released = sender.is_released();
            sender.collect(0);
            !released
        });
    }

    /// stream を止めて Faulted にする。worker の終了は待たない。
    fn fault(&mut self, cause: Cause) {
        self.end_tap(TapEnd::Faulted);
        if let Some(mut active) = self.active.take() {
            active.switch.mute();
            self.metrics = observe(&active.pipeline);
            let tap = active.pipeline.take_tap();
            active.pipeline.abort();
            self.retire(tap);
        }
        self.cause = Some(cause);
        self.enter(LiveState::Faulted);
    }

    fn poll_starting(&mut self, now: Duration) {
        let Some(active) = &mut self.active else {
            return;
        };
        if let Some(cause) = device_failure(&active.pipeline) {
            self.fault(cause);
            return;
        }
        // 起動前の蓄積の間に worker が失敗すると block が増えないので、ここで調べる。
        if active.pipeline.worker_status().failed() {
            self.fail_start(Cause::DspFailed);
            return;
        }
        match active.pipeline.advance() {
            Ok(Progress::Starting) => {}
            Ok(Progress::Running) => {
                active.output = Watchdog::new(active.switch.callbacks(), now);
                active.dsp = Watchdog::new(active.pipeline.worker_status().blocks(), now);
                self.enter(LiveState::Running);
            }
            Err(error) => self.fail_start(Cause::StartFailed(error)),
        }
    }

    /// 起動中の失敗。何も再生していないので Faulted にせず、stream を止めて Stopped に戻す。
    /// worker の終了は待たない。
    fn fail_start(&mut self, cause: Cause) {
        if let Some(active) = self.active.take() {
            active.switch.mute();
            self.metrics = observe(&active.pipeline);
            active.pipeline.abort();
        }
        self.cause = Some(cause);
        self.enter(LiveState::Stopped);
    }

    fn poll_running(&mut self, now: Duration) {
        let Some(active) = &mut self.active else {
            return;
        };
        let cause = detect(active, now);
        if let Some(cause) = cause {
            self.fault(cause);
        } else if let Err(error) = active.pipeline.advance() {
            self.fault(Cause::StartFailed(error));
        }
    }
}

impl<B, R, P> Drop for LiveSession<B, R, P> {
    /// 停止せずに破棄しても、分岐先を外して知らせ、worker の上で破棄させない。
    fn drop(&mut self) {
        if let Some(tapped) = self.tapped.take() {
            (tapped.on_end)(TapEnd::Stopped);
        }
        if let Some(mut active) = self.active.take() {
            active.switch.mute();
            let tap = active.pipeline.take_tap();
            active.pipeline.stop_worker();
            if let Some(mut tap) = tap {
                tap.collect(0);
            }
        }
    }
}

/// 実行中の異常を調べる。
fn detect(active: &mut Active, now: Duration) -> Option<Cause> {
    let pipeline = &active.pipeline;
    // 切断では callback も止まるので、原因の分かる backend の報告を先に見る。
    if let Some(cause) = device_failure(pipeline) {
        return Some(cause);
    }
    if pipeline.worker_status().failed() {
        return Some(Cause::DspFailed);
    }
    if pipeline.output_ring().sustained_underflow() {
        return Some(Cause::SustainedUnderflow);
    }
    if pipeline.input_ring().sustained_overflow() {
        return Some(Cause::SustainedOverflow);
    }
    let output_stalled = active.output.stalled(active.switch.callbacks(), now);
    let dsp_stalled = active.dsp.stalled(pipeline.worker_status().blocks(), now);
    if output_stalled {
        Some(Cause::NoOutputProgress)
    } else if dsp_stalled {
        Some(Cause::NoDspProgress)
    } else {
        None
    }
}

/// 停止が必要な backend の異常。xrun は ring のカウンタで扱い、リアルタイム優先度の拒否と
/// 分類できない異常は止めない（callback が止まれば無進捗になる）。
fn device_failure(pipeline: &Pipeline) -> Option<Cause> {
    [
        (Direction::Input, &pipeline.input().errors),
        (Direction::Output, &pipeline.output().errors),
    ]
    .into_iter()
    .find_map(|(direction, errors)| {
        errors.take().into_iter().find_map(|kind| {
            matches!(
                kind,
                StreamErrorKind::DeviceLost
                    | StreamErrorKind::DeviceChanged
                    | StreamErrorKind::Invalidated
                    | StreamErrorKind::PermissionDenied
            )
            .then_some(Cause::Device { direction, kind })
        })
    })
}

fn observe(pipeline: &Pipeline) -> Metrics {
    let status = pipeline.worker_status();
    Metrics {
        input_ring: pipeline.input_ring().stats(),
        output_ring: pipeline.output_ring().stats(),
        input_depth: pipeline.input_ring().depth(),
        output_depth: pipeline.output_ring().depth(),
        correction_ppm: status.correction_ppm(),
        blocks: status.blocks(),
        worst_block_time: status.worst_block_time(),
    }
}
