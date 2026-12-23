//! DSP worker: 入力側の ring から block を作り、共通 DSP chain（[`effects::Chain`]）を通して
//! 出力側の ring へ積む。
//!
//! chain はファイル変換と同じ実装で、input gain、mono EQ、HRTF、任意の reverb、master gain、
//! limiter、guard の順に処理する。出力側の ring へ積む値は master と limiter の後で、出力
//! callback のミュートの前である。同じ値を [`crate::tap::OutputTap`] にも渡す（録音の分岐、
//! Issue #99）。limiter は 240 frames の遅延を足す。
//!
//! chain とリサンプリングはこの worker だけで行う。callback は ring の読み書きだけをする。
//! 処理ループ（[`DspWorker::run_available`]）は確保、ロック、I/O、ログをしない。
//! processor は SDK のハンドルを持ち `Send` でないことがあるので、worker の thread の上で作る。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use audio_core::AudioProcessor;
use effects::{Chain, ReverbWet};

use crate::SAMPLE_RATE_HZ;
use crate::control::{AppliedSettings, Settings, SettingsReceiver};
use crate::convert::DeviceSample;
use crate::error::LiveError;
use crate::ring::{FrameConsumer, FrameProducer};
use crate::stage::{BlockSize, InputStage};
use crate::tap::TapReceiver;

/// 入力が足りないときに worker が待つ長さ。block 256 frames（5.3ms）より短くする。
const IDLE_WAIT: Duration = Duration::from_millis(1);

/// 停止で worker の終了を待つ上限。超えたら thread を切り離し、制御側を止めない。
const JOIN_TIMEOUT: Duration = Duration::from_millis(500);

/// worker の thread の上で HRTF の processor を作る関数。worker はそれを chain の中に入れる。
pub type ProcessorFactory<P> = Arc<dyn Fn() -> P + Send + Sync>;

/// worker が書き、制御側が読む観測値。
#[derive(Debug, Default)]
pub struct WorkerStatus {
    blocks: AtomicU64,
    worst_block_nanos: AtomicU64,
    // f64 の bit 表現。
    correction_ppm_bits: AtomicU64,
    failed: AtomicBool,
    applied_version: AtomicU64,
}

impl WorkerStatus {
    /// 出力側の ring へ積んだ block の累計。
    #[must_use]
    pub fn blocks(&self) -> u64 {
        self.blocks.load(Ordering::Acquire)
    }

    /// 1 block の処理時間（リサンプリング、chain、出力側の ring への書き込み）の最大値。
    #[must_use]
    pub fn worst_block_time(&self) -> Duration {
        Duration::from_nanos(self.worst_block_nanos.load(Ordering::Relaxed))
    }

    /// 直近の入力クロックの補正量（ppm）。
    #[must_use]
    pub fn correction_ppm(&self) -> f64 {
        f64::from_bits(self.correction_ppm_bits.load(Ordering::Relaxed))
    }

    /// worker が適用した設定の最後のバージョン。更新がなければ 0。
    #[must_use]
    pub fn applied_version(&self) -> u64 {
        self.applied_version.load(Ordering::Acquire)
    }

    /// DSP かリサンプラーが失敗して、worker が処理を止めた。
    #[must_use]
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

/// worker を起動するための材料。
pub struct WorkerLaunch<P> {
    /// HRTF の processor を作る関数。
    pub factory: ProcessorFactory<P>,
    /// 入力側の ring。
    pub input: FrameConsumer<f32>,
    /// 出力側の ring。
    pub output: FrameProducer<[f32; 2]>,
    /// DSP block の長さ。
    pub block: BlockSize,
    /// 起動時の設定。
    pub settings: Settings,
    /// stereo reverb の wet。作った後は変えない。
    pub reverb: ReverbWet,
    /// 以後の設定の受け口。[`crate::Pipeline`] が作ったものは、出力の分岐先の受け渡しも持つ。
    pub updates: SettingsReceiver,
    /// 観測値の書き先。
    pub status: Arc<WorkerStatus>,
}

impl<P> std::fmt::Debug for WorkerLaunch<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerLaunch")
            .field("block", &self.block)
            .finish_non_exhaustive()
    }
}

impl<P: AudioProcessor + 'static> WorkerLaunch<P> {
    /// HRTF の processor を作って chain に入れ、prepare して buffer を確保する。呼んだ thread が
    /// worker になる。
    ///
    /// # Errors
    ///
    /// chain の prepare か resampler の初期化に失敗したとき。
    pub fn build(self) -> Result<DspWorker, LiveError> {
        let chain_settings = self.settings.chain_settings(self.reverb);
        let mut updates = self.updates;
        let tap = updates.take_tap();
        let settings = AppliedSettings::new(self.settings, updates)?;
        let frames = self.block.frames();
        let mut chain = Chain::new(Box::new((self.factory)()), chain_settings);
        chain.prepare(SAMPLE_RATE_HZ, frames)?;
        Ok(DspWorker {
            stage: InputStage::new(self.input, self.block)?,
            chain,
            output: self.output,
            tap,
            status: self.status,
            settings,
            mono: vec![0.0; frames],
            left: vec![0.0; frames],
            right: vec![0.0; frames],
        })
    }
}

/// DSP の処理ループ。buffer は作成時に確保する。
pub struct DspWorker {
    stage: InputStage,
    chain: Chain,
    output: FrameProducer<[f32; 2]>,
    tap: Option<TapReceiver>,
    status: Arc<WorkerStatus>,
    settings: AppliedSettings,
    mono: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl std::fmt::Debug for DspWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DspWorker")
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}

impl DspWorker {
    /// 入力が足りる限り block を処理し、処理した数を返す。
    ///
    /// # Errors
    ///
    /// DSP かリサンプラーが失敗したとき。[`WorkerStatus::failed`] にも残し、以後は処理しない。
    pub fn run_available(&mut self) -> Result<usize, LiveError> {
        // 入力が届かない間も、受け口の付け外しは進める。
        self.apply_tap_commands();
        if self.status.failed() {
            return Ok(0);
        }
        let result = self.process_blocks();
        if result.is_err() {
            self.status.failed.store(true, Ordering::Release);
        }
        result
    }

    fn apply_tap_commands(&mut self) {
        if let Some(tap) = self.tap.as_mut() {
            tap.apply_commands();
        }
    }

    fn process_blocks(&mut self) -> Result<usize, LiveError> {
        let mut processed = 0;
        loop {
            // 1 block の時間は、リサンプリングから出力側の ring へ積むまでを測る。
            // 時刻の読み出しはシステムの単調時計で、確保もロックもしない。
            let started = Instant::now();
            let Some(block) = self.stage.next_block(self.output.depth())? else {
                break;
            };
            // sinc 補間は full scale の入力で 1 をわずかに超える。chain は範囲外を
            // 拒否するので、ここで [-1, 1] に収める。
            for (slot, &sample) in self.mono.iter_mut().zip(block) {
                *slot = sample.to_internal();
            }
            // 受け口の付け外しと設定は、block の先頭でだけ適用する。
            self.apply_tap_commands();
            if let Some(version) = self.settings.begin_block(&mut self.chain) {
                self.status
                    .applied_version
                    .store(version, Ordering::Release);
            }
            let position = self.settings.next_position(self.mono.len());
            self.chain
                .process(&self.mono, &mut self.left, &mut self.right, &position)?;
            if let Some(tap) = self.tap.as_mut() {
                tap.push(&self.left, &self.right);
            }
            self.output
                .push(self.left.iter().zip(&self.right).map(|(&l, &r)| [l, r]));
            let nanos = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
            self.status
                .worst_block_nanos
                .fetch_max(nanos, Ordering::Relaxed);
            self.status
                .correction_ppm_bits
                .store(self.stage.correction_ppm().to_bits(), Ordering::Relaxed);
            self.status.blocks.fetch_add(1, Ordering::Release);
            processed += 1;
        }
        Ok(processed)
    }
}

/// worker の準備の状況。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    /// processor を準備している。
    Pending,
    /// 処理できる。
    Ready,
    /// 準備に失敗した。
    Failed(LiveError),
}

/// 起動した worker。drop すると停止を指示するが、終了は待たない。
pub trait WorkerHandle: std::fmt::Debug {
    /// 準備の状況。待たない。
    fn readiness(&mut self) -> Readiness;

    /// 停止して、worker の終了を待つ。
    fn stop(&mut self);
}

/// worker の起動の方法。実行には [`ThreadRunner`]、試験には [`crate::fake::ManualRunner`] を使う。
pub trait WorkerRunner {
    /// worker を起動する。
    ///
    /// # Errors
    ///
    /// thread を作れないとき。
    fn spawn<P: AudioProcessor + 'static>(
        &mut self,
        launch: WorkerLaunch<P>,
    ) -> Result<Box<dyn WorkerHandle>, LiveError>;
}

/// worker を専用の thread で動かす。
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadRunner;

#[derive(Debug)]
struct ThreadHandle {
    stop: Arc<AtomicBool>,
    ready: Receiver<Result<(), LiveError>>,
    // thread の終了で送り手が落ち、受け手が切断を知る。
    done: Receiver<()>,
    thread: Option<JoinHandle<()>>,
    readiness: Readiness,
}

fn thread_lost() -> LiveError {
    LiveError::Backend {
        message: "DSP worker の thread が終了しました".to_owned(),
    }
}

impl WorkerHandle for ThreadHandle {
    fn readiness(&mut self) -> Readiness {
        if self.readiness == Readiness::Pending {
            self.readiness = match self.ready.try_recv() {
                Ok(Ok(())) => Readiness::Ready,
                Ok(Err(error)) => Readiness::Failed(error),
                Err(TryRecvError::Empty) => Readiness::Pending,
                Err(TryRecvError::Disconnected) => Readiness::Failed(thread_lost()),
            };
        }
        self.readiness.clone()
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return;
        };
        thread.thread().unpark();
        // 処理が戻らない worker は切り離し、制御側を止めない。
        if self.done.recv_timeout(JOIN_TIMEOUT) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            // panic した thread の join の失敗は、停止の失敗ではない。
            drop(thread.join());
        }
    }
}

impl Drop for ThreadHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

impl WorkerRunner for ThreadRunner {
    fn spawn<P: AudioProcessor + 'static>(
        &mut self,
        launch: WorkerLaunch<P>,
    ) -> Result<Box<dyn WorkerHandle>, LiveError> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready) = sync_channel(1);
        let (done_tx, done) = sync_channel::<()>(1);
        let flag = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("vc-dsp-worker".to_owned())
            .spawn(move || {
                let _done = done_tx;
                let mut worker = match launch.build() {
                    Ok(worker) => worker,
                    Err(error) => {
                        // 受け手が先に落ちていれば、伝える相手はいない。
                        drop(ready_tx.send(Err(error)));
                        return;
                    }
                };
                drop(ready_tx.send(Ok(())));
                while !flag.load(Ordering::Acquire) {
                    match worker.run_available() {
                        Ok(0) => std::thread::park_timeout(IDLE_WAIT),
                        Ok(_) => {}
                        // 失敗は status に残っている。制御側が読んで停止する。
                        Err(_) => break,
                    }
                }
            })
            .map_err(|error| LiveError::Backend {
                message: error.to_string(),
            })?;
        Ok(Box::new(ThreadHandle {
            stop,
            ready,
            done,
            thread: Some(thread),
            readiness: Readiness::Pending,
        }))
    }
}
