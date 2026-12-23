//! Live の開始と停止を受け持つ制御 thread（e05-desktop-ui の live-controls、Issue #86）。
//! 録音（e06-record-routing、Issue #96）も同じ thread が持つ。[`LiveSession`] と [`Recorder`] は
//! 組で使い、`poll` の後に録音の終わりを受け取る。
//!
//! [`LiveSession`] は `Send` でない前提で、作成から停止まで 1 本の thread が持つ。command は
//! channel で操作を送って結果を待ち、thread は操作の合間に約 20ms ごとに `poll` する。
//! 判断は [`LiveController`] に置き、thread を使わずに fake の backend で試験できるようにする。
//! 音声の callback と DSP worker はこの thread と別で、ここで何かを待っても音は止まらない。

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use audio_core::{AudioError, AudioProcessor, FlushResult, Params, SAMPLE_PEAK_CEILING, Timing};
use live_audio::{
    AudioBackend, Cause, EventReceiver, InputChannel, InputLevel, LiveError, LiveSession,
    LiveState, PipelineConfig, Settings, StreamErrorKind, WorkerRunner,
};
use live_capture::{CaptureError, Recorder};
use live_record::{
    FailureCause, FileState, FileStorage, Overwrite, RecordError, RecordOptions, RecordReport,
    Storage,
};

use serde_json::json;

use crate::devices::live_error;
use crate::dto::{
    EngineErrorEvent, EngineState, EngineStateEvent, LevelsEvent, MeterDto, RecordedFile,
    RecordedFileState, RecordingFailure, RecordingFailureCause, RecordingResult, RecordingState,
    RecordingStateEvent, SCHEMA_VERSION, StartLiveRequest, StartRecordingRequest,
};
use crate::error::{ErrorCode, IpcError};
use crate::render::{LiveGate, LiveHold};
use crate::throttle::{LEVELS_INTERVAL, Throttle};

/// 制御 thread が `poll` する間隔。
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// 16-bit 入力の正の最大値（32767/32768）。これ以上の入力は、上限に達したとみなす。
const INPUT_FULL_SCALE: f32 = 32_767.0 / 32_768.0;

/// 線形値を dBFS にする。無信号と有限でない値は `None`（D19）。
fn dbfs(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.0).then(|| 20.0 * value.log10())
}

/// `ceiling` 以上の peak を「上限に達した」にする。
fn meter(level: InputLevel, ceiling: f32) -> MeterDto {
    MeterDto {
        rms_dbfs: dbfs(level.rms),
        peak_dbfs: dbfs(level.peak),
        clipped: level.peak >= ceiling,
    }
}

/// Live の event の送り先。制御 thread から呼ぶ。
pub trait LiveEvents: Send + Sync + 'static {
    /// event `engine_state`。
    fn engine_state(&self, event: EngineStateEvent);
    /// event `engine_error`。
    fn engine_error(&self, event: EngineErrorEvent);
    /// event `levels`。
    fn levels(&self, event: LevelsEvent);
    /// event `recording_state`。
    fn recording_state(&self, event: RecordingStateEvent);
}

/// HRTF のないビルドの processor。値がないので、呼ばれることはない。
/// 代わりの processor で Live を動かさないために使う。
#[derive(Debug, Clone, Copy)]
pub enum NoHrtf {}

impl AudioProcessor for NoHrtf {
    fn timing(&self) -> Timing {
        match *self {}
    }

    fn prepare(&mut self, _sample_rate: u32, _block_frames: usize) -> Result<(), AudioError> {
        match *self {}
    }

    fn process(
        &mut self,
        _mono: &[f32],
        _left: &mut [f32],
        _right: &mut [f32],
        _params: &Params,
    ) -> Result<(), AudioError> {
        match *self {}
    }

    fn flush(&mut self, _left: &mut [f32], _right: &mut [f32]) -> Result<FlushResult, AudioError> {
        match *self {}
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        match *self {}
    }
}

fn hrtf_unavailable() -> IpcError {
    IpcError::new(
        ErrorCode::HrtfUnavailable,
        "このビルドには HRTF エンジンがないため、Live を開始できません",
    )
}

fn not_running() -> IpcError {
    IpcError::new(ErrorCode::LiveNotRunning, "Live は実行していません")
}

/// 停止の原因を、UI の状態と説明にする。
#[must_use]
pub fn describe(cause: &Cause) -> (EngineState, IpcError) {
    let error = match cause {
        Cause::StartFailed(error) => live_error(error),
        Cause::Device { direction, kind } => match kind {
            StreamErrorKind::PermissionDenied => IpcError::new(
                ErrorCode::PermissionDenied,
                format!("OS が{direction}デバイスの権限を拒否しました"),
            ),
            _ => IpcError::new(
                ErrorCode::DeviceLost,
                format!("{direction}デバイスが切断されたか、構成が変わりました"),
            ),
        },
        Cause::SustainedUnderflow | Cause::SustainedOverflow => IpcError::new(
            ErrorCode::StreamStalled,
            "音声の不足か超過が続いたため、停止しました",
        ),
        Cause::NoOutputProgress | Cause::NoDspProgress => IpcError::new(
            ErrorCode::StreamStalled,
            "音声の処理が進まないため、停止しました",
        ),
        Cause::DspFailed => IpcError::new(
            ErrorCode::DspFailed,
            "音声の処理に失敗したため、停止しました",
        ),
    };
    let state = if error.code == ErrorCode::DeviceLost {
        EngineState::ReconnectRequired
    } else {
        EngineState::Failed
    };
    (state, error)
}

fn recording_busy(message: &str) -> IpcError {
    IpcError::new(ErrorCode::RecordingBusy, message)
}

/// 録音を始められない理由を UI の code にする。呼び出し側は Running を確かめてから始める。
fn capture_error(error: &CaptureError) -> IpcError {
    let code = match error {
        CaptureError::AlreadyRecording => {
            return recording_busy("前の録音がまだ終わっていません");
        }
        // Running で受けられないのは、直前の録音の受け口が worker から戻る前だけである。
        CaptureError::Live(LiveError::InvalidState) => {
            return recording_busy("直前の録音の後片付け中です。もう一度押してください");
        }
        CaptureError::Live(error) => return live_error(error),
        CaptureError::Record(RecordError::InvalidPath(_)) => ErrorCode::InvalidDto,
        CaptureError::Record(RecordError::OutputExists(_)) => ErrorCode::OutputExists,
        CaptureError::Record(RecordError::PermissionDenied(_)) => ErrorCode::PermissionDenied,
        CaptureError::Record(RecordError::Io(_)) => ErrorCode::IoFailed,
    };
    // 同じ code でも次の操作が違うので、画面は録音の失敗だと分かるようにする。
    IpcError::new(code, error.to_string()).with_details(json!({ "operation": "record" }))
}

fn failure(cause: FailureCause) -> RecordingFailure {
    let (cause, message) = match cause {
        FailureCause::QueueOverrun => (
            RecordingFailureCause::QueueOverrun,
            "書き込みが追いつかず、録音の queue が満杯になりました".to_owned(),
        ),
        FailureCause::DiskFull => (
            RecordingFailureCause::DiskFull,
            "ディスクが満杯です".to_owned(),
        ),
        FailureCause::PermissionDenied => (
            RecordingFailureCause::PermissionDenied,
            "録音先に書き込む権限がありません".to_owned(),
        ),
        FailureCause::Interrupted => (
            RecordingFailureCause::Interrupted,
            "ライブ経路の異常で中断しました".to_owned(),
        ),
        FailureCause::OutputExists => (
            RecordingFailureCause::OutputExists,
            "録音中に、保存先と同じ名前のファイルができました".to_owned(),
        ),
        FailureCause::Io(kind) => (
            RecordingFailureCause::Io,
            format!("ファイルの読み書きに失敗しました: {kind}"),
        ),
        FailureCause::WriterPanicked => (
            RecordingFailureCause::WriterPanicked,
            "録音の処理が異常終了しました。保存の状態は分かりません".to_owned(),
        ),
    };
    RecordingFailure {
        cause,
        message,
        live_error: None,
    }
}

/// 録音の結果を、中身を変えずに DTO にする。中断の原因はライブ経路が知っているので、
/// `live_error` を組み合わせる。
fn recording_result(report: &RecordReport, live_error: Option<IpcError>) -> RecordingResult {
    RecordingResult {
        files: report
            .files
            .iter()
            .map(|file| RecordedFile {
                path: file.path.to_string_lossy().into_owned(),
                frames: file.frames,
                state: match file.state {
                    FileState::Complete => RecordedFileState::Complete,
                    FileState::Partial => RecordedFileState::Partial,
                    FileState::Unfinalized => RecordedFileState::Unfinalized,
                },
            })
            .collect(),
        saved_frames: report.saved_frames(),
        failure: report.failure.map(|cause| RecordingFailure {
            live_error: live_error.filter(|_| cause == FailureCause::Interrupted),
            ..failure(cause)
        }),
    }
}

/// 結果をまだ送っていない録音。
#[derive(Debug)]
struct Take {
    /// 利用者が選んだ録音先。
    path: String,
    /// 録音中にライブ経路が Faulted になった原因。次の開始で状態機械から消えるので、ここに残す。
    live_error: Option<IpcError>,
}

/// Live の状態機械と、録音、変換との排他、event の送信。
pub struct LiveController<B, R, P> {
    /// `None` は HRTF のないビルド。
    session: Option<LiveSession<B, R, P>>,
    /// `session` より後に置く。drop は宣言の順なので、session が終わりを知らせた後に録音を待つ。
    recorder: Recorder,
    take: Option<Take>,
    changes: Option<EventReceiver>,
    gate: LiveGate,
    /// Starting か Running の間だけ持つ。
    hold: Option<LiveHold>,
    events: Arc<dyn LiveEvents>,
    levels: Throttle,
    /// `tick` の時刻の起点。
    epoch: Instant,
}

impl<B, R, P> std::fmt::Debug for LiveController<B, R, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveController")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl<B, R, P> LiveController<B, R, P>
where
    B: AudioBackend,
    R: WorkerRunner,
    P: AudioProcessor + 'static,
{
    /// `session` が `None` のときは、開始が `hrtf_unavailable` で失敗する。
    pub fn new(
        mut session: Option<LiveSession<B, R, P>>,
        gate: LiveGate,
        events: Arc<dyn LiveEvents>,
    ) -> Self {
        let changes = session.as_mut().and_then(LiveSession::take_event_receiver);
        Self {
            session,
            recorder: Recorder::new(),
            take: None,
            changes,
            gate,
            hold: None,
            events,
            levels: Throttle::new(LEVELS_INTERVAL),
            epoch: Instant::now(),
        }
    }

    /// 状態機械。
    pub fn session(&self) -> Option<&LiveSession<B, R, P>> {
        self.session.as_ref()
    }

    fn state(&self) -> LiveState {
        self.session
            .as_ref()
            .map_or(LiveState::Stopped, LiveSession::state)
    }

    fn is_active(&self) -> bool {
        matches!(self.state(), LiveState::Starting | LiveState::Running)
    }

    /// 開始する。実行中の Start は何も変えずに失敗する。異常で停止した後の Start は、
    /// 利用者が原因を読んで押したものとして、状態を戻してから開始する。
    ///
    /// # Errors
    /// 実行中は `live_running`、変換中は `render_busy`、HRTF がなければ `hrtf_unavailable`、
    /// デバイスを開けなければその理由。
    pub fn start(&mut self, request: &StartLiveRequest) -> Result<(), IpcError> {
        if self.is_active() {
            return Err(IpcError::new(
                ErrorCode::LiveRunning,
                "Live は既に実行中です",
            ));
        }
        let position = request.position.params()?;
        let channel = InputChannel::new(request.input_channel)
            .ok_or_else(|| IpcError::new(ErrorCode::InvalidDto, "input_channel は 1 以上です"))?;
        let Some(session) = &mut self.session else {
            return Err(hrtf_unavailable());
        };
        let hold = self.gate.acquire()?;
        if session.state() == LiveState::Faulted {
            session.reset().map_err(|error| live_error(&error))?;
        }
        session
            .update_settings(Settings {
                position,
                ..Settings::default()
            })
            .map_err(|error| IpcError::new(ErrorCode::InvalidSettings, error.to_string()))?;
        let config = PipelineConfig {
            input_device: Some(request.input_device_id.clone()),
            output_device: Some(request.output_device_id.clone()),
            channel,
            ..PipelineConfig::default()
        };
        let started = session.start(&config);
        // 開けなかった理由は戻り値で伝えるので、途中の状態の event は送らない。
        if let Some(changes) = &mut self.changes {
            drop(changes.drain());
        }
        match started {
            Ok(()) => {
                self.hold = Some(hold);
                self.send_state(EngineState::Starting);
                Ok(())
            }
            Err(error) => {
                self.send_state(EngineState::Stopped);
                Err(live_error(&error))
            }
        }
    }

    /// 停止する。異常で停止した状態は、原因を確認したものとして Stopped に戻す。停止中は何もしない。
    ///
    /// # Errors
    /// stream の停止に失敗したとき。その場合も停止した状態になる。
    pub fn stop(&mut self) -> Result<(), IpcError> {
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        if session.state() == LiveState::Faulted {
            session.reset().map_err(|error| live_error(&error))?;
            // 状態を戻した通知は原因を持ったままなので、異常をもう一度伝えないように捨てる。
            if let Some(changes) = &mut self.changes {
                drop(changes.drain());
            }
            self.send_state(EngineState::Stopped);
            return Ok(());
        }
        let result = session.stop();
        // 停止した状態の原因は、開始の失敗のもので、利用者の停止では伝えない。
        self.forward_changes();
        result.map_err(|error| live_error(&error))
    }

    /// 位置を変える。
    ///
    /// # Errors
    /// 開始の処理中か実行中でなければ `live_not_running`、範囲外は `invalid_position`。
    pub fn set_position(&mut self, position: Params) -> Result<(), IpcError> {
        if !self.is_active() {
            return Err(not_running());
        }
        let session = self.session.as_mut().ok_or_else(not_running)?;
        session
            .update_settings(Settings {
                position,
                ..Settings::default()
            })
            .map_err(|error| IpcError::new(ErrorCode::InvalidPosition, error.to_string()))
    }

    /// ミュートを掛ける、または解く。開始した直後はミュートしている。
    ///
    /// # Errors
    /// 解くときに実行中でなければ `live_not_running`。
    #[expect(clippy::fn_params_excessive_bools, reason = "ミュートするかの 1 値")]
    pub fn set_muted(&mut self, muted: bool) -> Result<(), IpcError> {
        let session = self.session.as_mut().ok_or_else(not_running)?;
        if muted {
            session.mute();
            Ok(())
        } else {
            session.unmute().map_err(|_| not_running())
        }
    }

    /// Running の Live で録音を始める。monitor の mute と出力は変えない。
    ///
    /// # Errors
    /// Running でなければ `live_not_running`、録音中は `recording_busy`、録音先が使えなければ
    /// `output_exists`、`permission_denied`、`io_failed`。どの場合もファイルを作らない。
    pub fn start_recording(&mut self, request: &StartRecordingRequest) -> Result<(), IpcError> {
        self.start_recording_with(request, FileStorage)
    }

    /// [`LiveController::start_recording`] と同じ。書き込み先を `storage` で作る（試験で失敗を
    /// 起こすため）。
    ///
    /// # Errors
    /// [`LiveController::start_recording`] と同じ。
    pub fn start_recording_with<S: Storage>(
        &mut self,
        request: &StartRecordingRequest,
        storage: S,
    ) -> Result<(), IpcError> {
        // 終わった録音の結果は、次を始める前に送る。
        self.collect_recording();
        if self.state() != LiveState::Running {
            return Err(not_running());
        }
        let session = self.session.as_mut().ok_or_else(not_running)?;
        let mut options = RecordOptions::new(&request.path);
        if request.overwrite {
            options.overwrite = Overwrite::Replace;
        }
        self.recorder
            .start_with(session, &options, storage)
            .map_err(|error| capture_error(&error))?;
        self.take = Some(Take {
            path: request.path.clone(),
            live_error: None,
        });
        self.send_recording(RecordingState::Recording, request.path.clone(), None);
        Ok(())
    }

    /// 録音の停止を指示する。書き切るのを待たず、結果は後の周回で送る。録音していなければ
    /// 何もしない。
    pub fn stop_recording(&mut self) {
        if let Some(session) = &mut self.session {
            self.recorder.request_stop(session);
        }
    }

    /// 終わった録音があれば、結果を 1 回だけ送る。待たない。
    fn collect_recording(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(report) = self.recorder.take_finished(session) else {
            return;
        };
        if let Some(take) = self.take.take() {
            let result = recording_result(&report, take.live_error);
            self.send_recording(RecordingState::Finished, take.path, Some(result));
        }
    }

    /// Faulted の原因を、結果を送るまで覚える。異常は `poll` でだけ起きるので、その直後に呼ぶ。
    fn note_fault(&mut self) {
        let (Some(session), Some(take)) = (&self.session, &mut self.take) else {
            return;
        };
        if session.state() == LiveState::Faulted && take.live_error.is_none() {
            take.live_error = session.cause().map(|cause| describe(cause).1);
        }
    }

    fn send_recording(&self, state: RecordingState, path: String, result: Option<RecordingResult>) {
        self.events.recording_state(RecordingStateEvent {
            schema_version: SCHEMA_VERSION,
            state,
            path,
            result,
        });
    }

    /// 起動を進め、異常を調べて event を送る。`now` は単調に増える任意の起点からの時刻。
    pub fn tick(&mut self, now: Duration) {
        if let Some(session) = &mut self.session {
            session.poll(now);
        }
        self.note_fault();
        self.forward_changes();
        self.collect_recording();
        self.send_levels(now);
    }

    /// 実行中だけ、最大 20Hz でレベルを送る。
    fn send_levels(&mut self, now: Duration) {
        if self.state() != LiveState::Running || !self.levels.admit(self.epoch + now) {
            return;
        }
        if let Some(levels) = self.session.as_ref().and_then(LiveSession::levels) {
            self.events.levels(LevelsEvent {
                schema_version: SCHEMA_VERSION,
                input: meter(levels.input, INPUT_FULL_SCALE),
                output: meter(levels.output, SAMPLE_PEAK_CEILING),
            });
        }
    }

    /// アプリの終了時に停止する。event は送らない。録音は書き切って確定するまで待つ。
    pub fn shutdown(&mut self) {
        if let Some(session) = &mut self.session {
            // 終了中で、失敗を知らせる先がない。
            drop(session.stop());
            // 停止の後なので、録音の 0 frame 以降はすべて queue にある。結果の届け先はない。
            drop(self.recorder.stop(session));
            self.take = None;
        }
        self.hold = None;
    }

    fn send_state(&self, state: EngineState) {
        self.events.engine_state(EngineStateEvent {
            schema_version: SCHEMA_VERSION,
            state,
        });
    }

    /// 状態機械の変化を event にする。動いていなければ変換との排他を解く。
    fn forward_changes(&mut self) {
        if !self.is_active() {
            self.hold = None;
        }
        let changes = self.changes.as_mut().map(EventReceiver::drain);
        for change in changes.unwrap_or_default() {
            let state = match (change.state, &change.cause) {
                (LiveState::Stopping, _) => continue,
                (LiveState::Starting, _) => EngineState::Starting,
                (LiveState::Running, _) => EngineState::Running,
                (LiveState::Stopped, None) => EngineState::Stopped,
                (LiveState::Stopped | LiveState::Faulted, Some(cause)) => {
                    let (state, error) = describe(cause);
                    self.events.engine_error(EngineErrorEvent {
                        schema_version: SCHEMA_VERSION,
                        error,
                    });
                    state
                }
                (LiveState::Faulted, None) => EngineState::Failed,
            };
            self.send_state(state);
        }
    }
}

/// command が制御 thread に頼む操作。
enum Action {
    Start(StartLiveRequest),
    Stop,
    SetPosition(Params),
    SetMuted(bool),
    StartRecording(StartRecordingRequest),
    StopRecording,
}

struct Message {
    action: Action,
    reply: SyncSender<Result<(), IpcError>>,
}

fn control_loop<B, R, P>(mut controller: LiveController<B, R, P>, messages: &Receiver<Message>)
where
    B: AudioBackend,
    R: WorkerRunner,
    P: AudioProcessor + 'static,
{
    let started = Instant::now();
    loop {
        match messages.recv_timeout(POLL_INTERVAL) {
            Ok(Message { action, reply }) => {
                let result = match action {
                    Action::Start(request) => controller.start(&request),
                    Action::Stop => controller.stop(),
                    Action::SetPosition(position) => controller.set_position(position),
                    Action::SetMuted(muted) => controller.set_muted(muted),
                    Action::StartRecording(request) => controller.start_recording(&request),
                    Action::StopRecording => {
                        controller.stop_recording();
                        Ok(())
                    }
                };
                // 待つ側がいなくなっていても、操作は済んでいる。
                drop(reply.send(result));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        controller.tick(started.elapsed());
    }
    controller.shutdown();
}

/// 制御 thread の口。command が共有する。
#[derive(Debug)]
pub struct LiveHandle {
    sender: Mutex<Option<Sender<Message>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // 中身は送り手と thread の ID だけで、途中の状態を持たない。
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lost() -> IpcError {
    IpcError::new(ErrorCode::Internal, "Live の制御が終了しています")
}

impl LiveHandle {
    /// 制御 thread を起こす。`build` はその thread で呼ぶので、状態機械は thread の外に出ない。
    ///
    /// # Errors
    /// thread を作れないとき。
    pub fn spawn<B, R, P>(
        build: impl FnOnce() -> LiveController<B, R, P> + Send + 'static,
    ) -> std::io::Result<Self>
    where
        B: AudioBackend + 'static,
        R: WorkerRunner + 'static,
        P: AudioProcessor + 'static,
    {
        let (sender, messages) = channel();
        let thread = thread::Builder::new()
            .name("vc-live-control".to_owned())
            .spawn(move || control_loop(build(), &messages))?;
        Ok(Self {
            sender: Mutex::new(Some(sender)),
            thread: Mutex::new(Some(thread)),
        })
    }

    fn request(&self, action: Action) -> Result<(), IpcError> {
        let (reply, result) = sync_channel(1);
        lock(&self.sender)
            .as_ref()
            .ok_or_else(lost)?
            .send(Message { action, reply })
            .map_err(|_| lost())?;
        result.recv().map_err(|_| lost())?
    }

    /// [`LiveController::start`] を頼む。
    ///
    /// # Errors
    /// [`LiveController::start`] の失敗と、制御 thread の終了。
    pub fn start(&self, request: StartLiveRequest) -> Result<(), IpcError> {
        self.request(Action::Start(request))
    }

    /// [`LiveController::stop`] を頼む。
    ///
    /// # Errors
    /// [`LiveController::stop`] の失敗と、制御 thread の終了。
    pub fn stop(&self) -> Result<(), IpcError> {
        self.request(Action::Stop)
    }

    /// [`LiveController::set_position`] を頼む。
    ///
    /// # Errors
    /// [`LiveController::set_position`] の失敗と、制御 thread の終了。
    pub fn set_position(&self, position: Params) -> Result<(), IpcError> {
        self.request(Action::SetPosition(position))
    }

    /// [`LiveController::set_muted`] を頼む。
    ///
    /// # Errors
    /// [`LiveController::set_muted`] の失敗と、制御 thread の終了。
    #[expect(clippy::fn_params_excessive_bools, reason = "ミュートするかの 1 値")]
    pub fn set_muted(&self, muted: bool) -> Result<(), IpcError> {
        self.request(Action::SetMuted(muted))
    }

    /// [`LiveController::start_recording`] を頼む。
    ///
    /// # Errors
    /// [`LiveController::start_recording`] の失敗と、制御 thread の終了。
    pub fn start_recording(&self, request: StartRecordingRequest) -> Result<(), IpcError> {
        self.request(Action::StartRecording(request))
    }

    /// [`LiveController::stop_recording`] を頼む。
    ///
    /// # Errors
    /// 制御 thread の終了。
    pub fn stop_recording(&self) -> Result<(), IpcError> {
        self.request(Action::StopRecording)
    }

    /// アプリの終了時に、Live を停止して制御 thread の終了を待つ。
    pub fn shutdown(&self) {
        // 送り手を落とすと、thread は受け取りの切断を知って停止する。
        drop(lock(&self.sender).take());
        let thread = lock(&self.thread).take();
        if let Some(thread) = thread {
            // panic した thread の join の失敗は、終了の失敗にしない。
            drop(thread.join());
        }
    }
}

#[cfg(test)]
mod tests {
    use live_audio::InputLevel;

    use super::{INPUT_FULL_SCALE, meter};

    fn level(peak: f32, rms: f32) -> InputLevel {
        InputLevel {
            peak,
            rms,
            frames: 1,
        }
    }

    #[test]
    fn silence_and_non_finite_values_become_null() {
        for value in [0.0, f32::NAN, f32::INFINITY] {
            let meter = meter(level(value, value), INPUT_FULL_SCALE);
            assert_eq!(meter.rms_dbfs, None, "{value}");
            assert_eq!(meter.peak_dbfs, None, "{value}");
        }
    }

    #[test]
    fn full_scale_is_0_dbfs_and_counts_as_clipped() {
        let full = meter(level(1.0, 0.5), INPUT_FULL_SCALE);
        assert_eq!(full.peak_dbfs, Some(0.0), "0 dBFS");
        assert!(full.rms_dbfs.is_some_and(|db| (db + 6.02).abs() < 0.01));
        assert!(full.clipped);
        assert!(meter(level(INPUT_FULL_SCALE, 0.0), INPUT_FULL_SCALE).clipped);
        assert!(!meter(level(0.99, 0.5), INPUT_FULL_SCALE).clipped);
    }
}
