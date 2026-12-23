//! 変換ジョブ（e05-desktop-ui の file-render-ui、Issue #92）。
//!
//! command は待たずに返り、変換は別のスレッドで [`offline_render`] が行う。同時に走るのは 1 件で、
//! Live の実行中は始めない。取消は次の block の境界で受け付け、writer を閉じた後に `cancelled` を
//! 通知する。UI に PCM は送らない。

use std::collections::HashMap;
use std::fs;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use audio_io::{Overwrite, WavError, WavErrorKind};
use effects::ChainSettings;
use offline_render::convert::{RenderError, TailMode};
use offline_render::engine::{EngineError, TestEnginePolicy};
use offline_render::job::{
    FailureKind, JobError, Placement, Progress, Request, TrajectorySource, render_file_observed,
};
use offline_render::output::GainDb;
use serde_json::json;

use crate::dto::{
    PlacementDto, RenderProgressEvent, RenderState, SCHEMA_VERSION, StartRenderRequest, ToneDto,
    invalid_trajectory,
};
use crate::error::{ErrorCode, IpcError};
use crate::throttle::{RENDER_PROGRESS_INTERVAL, Throttle};

/// `render_progress` の送り先。
pub trait RenderEvents: Send + Sync + 'static {
    /// 変換のスレッドから呼ぶ。
    fn render_progress(&self, event: RenderProgressEvent);
}

/// 実行中の job。
#[derive(Debug)]
struct Running {
    job_id: u64,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
struct State {
    last_job_id: u64,
    running: Option<Running>,
    worker: Option<JoinHandle<()>>,
    /// 完了した job の出力。Finder で表示できるのはここにあるファイルだけ。
    completed: HashMap<u64, PathBuf>,
    /// Live がデバイスを使っている。変換の開始と同じロックで調べて立てる。
    live_running: bool,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    /// アプリの終了中は event を送らない。
    closing: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Live と変換を同時に動かさないための口（[`RenderJobs::live_gate`]）。
#[derive(Debug, Clone)]
pub struct LiveGate(Arc<Shared>);

impl LiveGate {
    /// 変換がないことを確かめて、Live の実行中にする。確認と記録は 1 つのロックの中で行うので、
    /// この間に変換は始まらない。返す値を drop すると解除する。
    ///
    /// # Errors
    /// 変換の実行中は `render_busy`、別の Live が取っている間は `live_running`。
    pub fn acquire(&self) -> Result<LiveHold, IpcError> {
        let mut state = self.0.lock();
        if let Some(running) = &state.running {
            return Err(invalid(
                ErrorCode::RenderBusy,
                "変換の実行中は Live を始められません。変換の完了か取消を待ってください",
            )
            .with_details(json!({ "job_id": running.job_id })));
        }
        if state.live_running {
            return Err(invalid(ErrorCode::LiveRunning, "Live は既に実行中です"));
        }
        state.live_running = true;
        Ok(LiveHold(Arc::clone(&self.0)))
    }
}

/// Live の実行中の間だけ持つ値。
#[derive(Debug)]
#[must_use = "drop すると変換を始められるようになる"]
pub struct LiveHold(Arc<Shared>);

impl Drop for LiveHold {
    fn drop(&mut self) {
        self.0.lock().live_running = false;
    }
}

/// 変換ジョブの管理。
#[derive(Debug)]
pub struct RenderJobs {
    shared: Arc<Shared>,
    engine_policy: TestEnginePolicy,
}

fn invalid(code: ErrorCode, message: impl Into<String>) -> IpcError {
    IpcError::new(code, message)
}

fn wav_error(error: &WavError) -> ErrorCode {
    match error {
        WavError::SamePath => ErrorCode::PathConflict,
        WavError::OutputExists => ErrorCode::OutputExists,
        _ => match error.kind() {
            WavErrorKind::Input => ErrorCode::InvalidInput,
            WavErrorKind::Io => ErrorCode::IoFailed,
            WavErrorKind::Internal => ErrorCode::DspFailed,
        },
    }
}

/// 変換の失敗を UI の code にする。
fn job_error(error: &JobError) -> IpcError {
    let code = match error {
        JobError::Params(_) => ErrorCode::InvalidPosition,
        JobError::Trajectory(_) => ErrorCode::InvalidTrajectory,
        JobError::PathConflict(_) => ErrorCode::PathConflict,
        JobError::SidecarExists(_) => ErrorCode::OutputExists,
        JobError::Engine(EngineError::HrtfUnavailable) => {
            // CLI 向けの案内（--allow-test-engine）は出さない。
            return invalid(
                ErrorCode::HrtfUnavailable,
                "このビルドには HRTF エンジンがないため、変換できません",
            );
        }
        JobError::Engine(EngineError::Prepare(_)) | JobError::Render(RenderError::Dsp(_)) => {
            ErrorCode::DspFailed
        }
        JobError::Render(RenderError::Wav(wav)) => wav_error(wav),
        JobError::TrajectoryFile(_) if error.kind() == FailureKind::Input => {
            ErrorCode::InvalidTrajectory
        }
        JobError::TrajectoryFile(_)
        | JobError::Sidecar(_)
        | JobError::Render(RenderError::PositionLog(_)) => ErrorCode::IoFailed,
        JobError::Render(RenderError::Cancelled) => ErrorCode::Internal,
    };
    match error {
        JobError::Trajectory(trajectory) => invalid_trajectory(trajectory),
        _ => invalid(code, error.to_string()),
    }
}

/// 検証済みの DTO を変換の指定にする。
fn job_request(
    request: StartRenderRequest,
    engine_policy: TestEnginePolicy,
) -> Result<(Request, Option<ChainSettings>), IpcError> {
    let placement = match request.placement {
        PlacementDto::Fixed { position } => Placement::Fixed(position.params()?),
        PlacementDto::TrajectoryFile { path } => {
            Placement::TrajectoryWithoutLog(TrajectorySource::File(PathBuf::from(path)))
        }
        PlacementDto::TrajectoryJson { json } => {
            Placement::TrajectoryWithoutLog(TrajectorySource::Json(json))
        }
    };
    let tone = request.tone.map(ToneDto::chain_settings).transpose()?;
    let job = Request {
        input: PathBuf::from(request.input),
        output: PathBuf::from(request.output),
        placement,
        tail: TailMode::Preserve,
        gain: GainDb::default(),
        overwrite: if request.overwrite {
            Overwrite::Replace
        } else {
            Overwrite::Deny
        },
        engine_policy,
    };
    Ok((job, tone))
}

/// 1 件の変換を実行して、途中経過を送り、終わりの event を返す。
fn render_job(
    job_id: u64,
    request: &Request,
    tone: Option<&ChainSettings>,
    shared: &Shared,
    cancel: &AtomicBool,
    events: &dyn RenderEvents,
) -> RenderProgressEvent {
    let mut event = RenderProgressEvent {
        schema_version: SCHEMA_VERSION,
        job_id,
        state: RenderState::Running,
        processed_frames: 0,
        total_frames: 0,
        error: None,
    };
    let mut throttle = Throttle::new(RENDER_PROGRESS_INTERVAL);
    let result = catch_unwind(AssertUnwindSafe(|| {
        render_file_observed(request, tone, &mut |progress: Progress| {
            event.processed_frames = progress.processed_frames;
            event.total_frames = progress.total_frames;
            if cancel.load(Ordering::SeqCst) {
                return ControlFlow::Break(());
            }
            if !shared.closing.load(Ordering::SeqCst) && throttle.admit(Instant::now()) {
                events.render_progress(event.clone());
            }
            ControlFlow::Continue(())
        })
    }));
    match result {
        Ok(Ok(outcome)) => {
            event.state = RenderState::Completed;
            event.processed_frames = outcome.lengths.input_frames;
            event.total_frames = outcome.lengths.input_frames;
        }
        Ok(Err(error)) if error.kind() == FailureKind::Cancelled => {
            event.state = RenderState::Cancelled;
        }
        Ok(Err(error)) => {
            event.state = RenderState::Failed;
            event.error = Some(job_error(&error));
        }
        Err(_) => {
            event.state = RenderState::Failed;
            event.error = Some(invalid(ErrorCode::Internal, "変換が異常終了しました"));
        }
    }
    event
}

impl RenderJobs {
    /// アプリは [`TestEnginePolicy::Deny`] を渡す。HRTF のないビルドの変換は失敗にする。
    #[must_use]
    pub fn new(engine_policy: TestEnginePolicy) -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            engine_policy,
        }
    }

    /// Live を始める側が変換との排他を取る口。
    #[must_use]
    pub fn live_gate(&self) -> LiveGate {
        LiveGate(Arc::clone(&self.shared))
    }

    /// 変換を始めて、すぐに job の番号を返す。
    ///
    /// # Errors
    /// Live の実行中は `live_running`、別の変換の実行中は `render_busy`。
    pub fn start(
        &self,
        request: StartRenderRequest,
        events: Arc<dyn RenderEvents>,
    ) -> Result<u64, IpcError> {
        let (request, tone) = job_request(request, self.engine_policy)?;
        let mut state = self.shared.lock();
        if state.live_running {
            return Err(invalid(
                ErrorCode::LiveRunning,
                "Live の実行中は変換できません。Live を停止してください",
            ));
        }
        if let Some(running) = &state.running {
            return Err(invalid(ErrorCode::RenderBusy, "別の変換が実行中です")
                .with_details(json!({ "job_id": running.job_id })));
        }
        let job_id = state.last_job_id + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let (shared, flag) = (Arc::clone(&self.shared), Arc::clone(&cancel));
        let worker = thread::Builder::new()
            .name("offline-render".to_owned())
            .spawn(move || {
                let event = render_job(
                    job_id,
                    &request,
                    tone.as_ref(),
                    &shared,
                    &flag,
                    events.as_ref(),
                );
                // 終わりの event を受けた UI がすぐ次の操作をできるように、先に状態を更新する。
                {
                    let mut state = shared.lock();
                    state.running = None;
                    if event.state == RenderState::Completed {
                        state.completed.insert(job_id, request.output);
                    }
                }
                if !shared.closing.load(Ordering::SeqCst) {
                    events.render_progress(event);
                }
            })
            .map_err(|error| invalid(ErrorCode::Internal, error.to_string()))?;
        state.last_job_id = job_id;
        state.running = Some(Running { job_id, cancel });
        state.worker = Some(worker);
        Ok(job_id)
    }

    /// 取消を頼む。変換は次の block の境界で止まり、`cancelled` を送る。
    ///
    /// # Errors
    /// 実行中の job でなければ `unknown_job`。
    pub fn cancel(&self, job_id: u64) -> Result<(), IpcError> {
        match &self.shared.lock().running {
            Some(running) if running.job_id == job_id => {
                running.cancel.store(true, Ordering::SeqCst);
                Ok(())
            }
            _ => Err(invalid(ErrorCode::UnknownJob, "実行中の変換ではありません")
                .with_details(json!({ "job_id": job_id }))),
        }
    }

    /// 完了した job の出力を、絶対パスにして `show` に渡す。
    ///
    /// # Errors
    /// 完了した job でなければ `unknown_job`、出力がもうなければ `io_failed`、`show` の失敗。
    pub fn reveal(
        &self,
        job_id: u64,
        show: impl FnOnce(&Path) -> Result<(), IpcError>,
    ) -> Result<(), IpcError> {
        let output = self.shared.lock().completed.get(&job_id).cloned();
        let output = output.ok_or_else(|| {
            invalid(ErrorCode::UnknownJob, "完了した変換ではありません")
                .with_details(json!({ "job_id": job_id }))
        })?;
        let absolute = fs::canonicalize(output)
            .map_err(|error| invalid(ErrorCode::IoFailed, format!("出力がありません: {error}")))?;
        show(&absolute)
    }

    /// アプリの終了時に、実行中の変換を取り消して、スレッドの終了を待つ。
    pub fn shutdown(&self) {
        self.shared.closing.store(true, Ordering::SeqCst);
        let worker = {
            let mut state = self.shared.lock();
            if let Some(running) = &state.running {
                running.cancel.store(true, Ordering::SeqCst);
            }
            state.worker.take()
        };
        // ロックを持たずに待つ。worker は終わりにロックを取る。
        if let Some(worker) = worker {
            // worker の panic は `render_job` が捕まえるので、失敗は起きない。
            drop(worker.join());
        }
    }
}
