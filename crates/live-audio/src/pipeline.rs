//! 入力 callback → ring → DSP worker → ring → 出力 callback の組み立て。
//!
//! 開いて、worker の準備ができたら入力を始め、出力側の ring に起動前の蓄積がたまったら出力を始める。
//! 状態機械とミュートは持たない（[`crate::session`] の範囲）。制御側が [`Pipeline::advance`] を呼ぶ。

use std::num::NonZeroUsize;
use std::sync::Arc;

use audio_core::{AudioError, AudioProcessor};
use effects::ReverbWet;

use crate::backend::AudioBackend;
use crate::control::{Delivery, Settings, SettingsSender, settings_queue};
use crate::device::{Direction, InputChannel, check_output_loop, select_device};
use crate::error::LiveError;
use crate::input::{InputStream, open_input};
use crate::output::{OutputStream, StereoSource, open_output};
use crate::ring::{
    FrameConsumer, Prefill, RING_CAPACITY_FRAMES, RingMonitor, frame_ring, start_when_prefilled,
};
use crate::stage::BlockSize;
use crate::tap::{TapSender, tap_channel};
use crate::worker::{
    ProcessorFactory, Readiness, WorkerHandle, WorkerLaunch, WorkerRunner, WorkerStatus,
};

/// デバイスと DSP の選択。
#[derive(Debug, Clone, Default)]
pub struct PipelineConfig {
    /// 入力デバイス。`None` は既定。
    pub input_device: Option<String>,
    /// 出力デバイス。`None` は既定。
    pub output_device: Option<String>,
    /// 入力 ch（既定 ch1）。
    pub channel: InputChannel,
    /// DSP block の長さ（既定 256）。
    pub block: BlockSize,
    /// stereo reverb の wet（既定 OFF）。開始した後は変えられない。
    pub reverb: ReverbWet,
}

/// 起動の進み具合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// worker の準備か、起動前の蓄積を待っている。
    Starting,
    /// 入力と出力が動いている。
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    AwaitingWorker,
    Prefilling,
    Running,
}

/// 開いたライブ経路。drop すると stream を閉じ、worker に停止を指示する。
#[derive(Debug)]
pub struct Pipeline {
    input: InputStream,
    output: OutputStream,
    worker: Box<dyn WorkerHandle>,
    settings: SettingsSender,
    // 取り出すのは停止のときだけ。
    tap: Option<TapSender>,
    status: Arc<WorkerStatus>,
    input_ring: RingMonitor,
    output_ring: RingMonitor,
    phase: Phase,
}

impl Pipeline {
    /// 両方の stream を開いてから worker を起動する。再生はまだ始まらない。
    /// `wrap` は出力側の ring から、出力 callback が読む供給元を作る。
    ///
    /// # Errors
    ///
    /// デバイスを開始前の判定で拒否したとき（入出力が同じ既知の仮想ループバックの
    /// [`LiveError::OutputLoop`] を含む）、backend が開けなかったとき、worker を作れないとき。
    pub fn open<B, R, P, S, W>(
        backend: &B,
        config: &PipelineConfig,
        runner: &mut R,
        factory: ProcessorFactory<P>,
        settings: Settings,
        wrap: W,
    ) -> Result<Self, LiveError>
    where
        B: AudioBackend,
        R: WorkerRunner,
        P: AudioProcessor + 'static,
        S: StereoSource,
        W: FnOnce(FrameConsumer<[f32; 2]>) -> S,
    {
        let capacity = NonZeroUsize::new(RING_CAPACITY_FRAMES).unwrap_or(NonZeroUsize::MIN);
        reject_loop(backend, config)?;
        let (input_tx, input_rx, input_ring) = frame_ring(capacity);
        let (output_tx, output_rx, output_ring) = frame_ring(capacity);
        let input = open_input(
            backend,
            config.input_device.as_deref(),
            config.channel,
            input_tx,
        )?;
        let output = open_output(backend, config.output_device.as_deref(), wrap(output_rx))?;
        let status = Arc::new(WorkerStatus::default());
        let (sender, mut updates) = settings_queue();
        let (tap, tap_receiver) = tap_channel();
        updates.set_tap(tap_receiver);
        let worker = runner.spawn(WorkerLaunch {
            factory,
            input: input_rx,
            output: output_tx,
            block: config.block,
            settings,
            reverb: config.reverb,
            updates,
            status: Arc::clone(&status),
        })?;
        Ok(Self {
            input,
            output,
            worker,
            settings: sender,
            tap: Some(tap),
            status,
            input_ring,
            output_ring,
            phase: Phase::AwaitingWorker,
        })
    }

    /// 位置、EQ、ゲインを 1 つの snapshot として送り、バージョンを返す。待たない。
    ///
    /// # Errors
    ///
    /// 不正な設定のとき。直前の設定のまま処理を続ける。
    pub fn update_settings(&mut self, settings: Settings) -> Result<u64, AudioError> {
        self.settings.send(settings)
    }

    /// queue が満杯で手元に残った設定を送る。[`Pipeline::advance`] も呼ぶ。
    pub fn flush_settings(&mut self) -> Delivery {
        self.settings.flush()
    }

    /// 起動を進め、手元に残った設定を送る。制御側が繰り返し呼ぶ。待たない。
    ///
    /// # Errors
    ///
    /// worker の準備か stream の開始に失敗したとき。
    pub fn advance(&mut self) -> Result<Progress, LiveError> {
        self.settings.flush();
        if self.phase == Phase::AwaitingWorker {
            match self.worker.readiness() {
                Readiness::Pending => return Ok(Progress::Starting),
                Readiness::Failed(error) => return Err(error),
                Readiness::Ready => {
                    self.input.handle.start()?;
                    self.phase = Phase::Prefilling;
                }
            }
        }
        if self.phase == Phase::Prefilling {
            match start_when_prefilled(&self.output_ring, self.output.handle.as_mut())? {
                Prefill::Waiting => return Ok(Progress::Starting),
                Prefill::Started => self.phase = Phase::Running,
            }
        }
        Ok(Progress::Running)
    }

    /// 出力の分岐先の受け渡し口。[`Self::take_tap`] の後は `None`。
    pub(crate) fn tap_mut(&mut self) -> Option<&mut TapSender> {
        self.tap.as_mut()
    }

    /// 受け渡し口を取り出す。停止の後も、worker が受け口を返すまで制御側が持つ。
    pub(crate) fn take_tap(&mut self) -> Option<TapSender> {
        self.tap.take()
    }

    /// stream を止めずに、worker を止めて終了を待つ。
    pub(crate) fn stop_worker(&mut self) {
        self.worker.stop();
    }

    /// 出力、入力の順に止める。worker には停止を指示するだけで、終了は待たない。
    /// 異常のときに使う。
    pub fn abort(mut self) {
        // 異常の後の停止の失敗は、伝える原因を変えない。
        drop(self.output.handle.stop());
        drop(self.input.handle.stop());
    }

    /// 出力、入力の順に止めてから worker の終了を待つ。
    ///
    /// # Errors
    ///
    /// stream の停止に失敗したとき。失敗しても残りは止める。
    pub fn stop(mut self) -> Result<(), LiveError> {
        let output = self.output.handle.stop();
        let input = self.input.handle.stop();
        self.worker.stop();
        output.and(input)
    }

    /// 入力 stream。
    #[must_use]
    pub fn input(&self) -> &InputStream {
        &self.input
    }

    /// 出力 stream。
    #[must_use]
    pub fn output(&self) -> &OutputStream {
        &self.output
    }

    /// worker の観測値。
    #[must_use]
    pub fn worker_status(&self) -> &WorkerStatus {
        &self.status
    }

    /// 入力側の ring の容量、深さ、カウンタ。
    #[must_use]
    pub fn input_ring(&self) -> &RingMonitor {
        &self.input_ring
    }

    /// 出力側の ring の容量、深さ、カウンタ。
    #[must_use]
    pub fn output_ring(&self) -> &RingMonitor {
        &self.output_ring
    }
}

/// 開く前に、入力と出力が同じ既知の仮想ループバックでないことを確かめる。選べないデバイスは、
/// 後の [`open_input`] と [`open_output`] がそれぞれの理由で拒否する。
fn reject_loop<B: AudioBackend>(backend: &B, config: &PipelineConfig) -> Result<(), LiveError> {
    let devices = backend.devices()?;
    let input = select_device(&devices, config.input_device.as_deref(), Direction::Input);
    let output = select_device(&devices, config.output_device.as_deref(), Direction::Output);
    match (input, output) {
        (Ok(input), Ok(output)) => check_output_loop(&input.id, &output.id),
        _ => Ok(()),
    }
}
