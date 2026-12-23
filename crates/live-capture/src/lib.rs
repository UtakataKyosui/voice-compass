//! ライブ経路（`live-audio`）の出力を録音（`live-record`）へつなぐ（e06-record-routing の D10、
//! Issue #99）。2 つのクレートは互いに依存しないので、組み合わせはここで行う。Tauri には依存しない。
//!
//! # 使い方
//!
//! [`Recorder`] を [`LiveSession`] と同じ thread（制御側）で持つ。
//!
//! 1. Running になった後に [`Recorder::start`]。ミュートしたままでも録音できる。
//! 2. 制御の周回で [`LiveSession::poll`] の後に [`Recorder::take_finished`] を呼ぶ。`Some` なら
//!    録音が終わっていて、結果を表示する。停止、Faulted、ディスクの失敗、queue の overrun の
//!    どれで終わっても、ここで受け取る。
//! 3. 利用者が録音を止めるときは [`Recorder::request_stop`]（待たない）か [`Recorder::stop`]
//!    （書き切るまで待つ）。
//!
//! 録音の開始と停止は monitor のミュートと出力を変えない。録音の失敗はライブを止めない。
//! [`LiveSession::stop`] と Faulted は、呼び出し側が何もしなくても録音を確定する。停止なら
//! `<name>.wav`、Faulted なら `<name>.partial.wav`（[`live_record::FailureCause::Interrupted`]、
//! 原因は [`LiveSession::cause`]）。
//!
//! [`Recorder::start`] はディレクトリの作成とファイルの作成をするので、RT のスレッドから呼ばない。
//!
//! [`LiveSession`]: live_audio::LiveSession
//! [`LiveSession::poll`]: live_audio::LiveSession::poll
//! [`LiveSession::stop`]: live_audio::LiveSession::stop
//! [`LiveSession::cause`]: live_audio::LiveSession::cause

use std::fmt;

use audio_core::AudioProcessor;
use live_audio::{AudioBackend, LiveError, LiveSession, OutputTap, TapEnd, TapId, WorkerRunner};
use live_record::{
    FileStorage, RecordError, RecordOptions, RecordProducer, RecordReport, Recording, Storage,
    start_with,
};

/// 録音を始められない理由。どれの場合もライブは変わらない。
#[derive(Debug)]
pub enum CaptureError {
    /// 前の録音の結果をまだ受け取っていない（[`Recorder::take_finished`]）。
    AlreadyRecording,
    /// ライブ経路が録音を受けられない。Running でないか、直前に外した録音が worker から
    /// まだ戻っていない（次の周回で解ける）。
    Live(LiveError),
    /// 録音を始められない。
    Record(RecordError),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRecording => f.write_str("すでに録音しています"),
            Self::Live(error) => write!(f, "録音を始められません: {error}"),
            Self::Record(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadyRecording => None,
            Self::Live(error) => Some(error),
            Self::Record(error) => Some(error),
        }
    }
}

impl From<LiveError> for CaptureError {
    fn from(error: LiveError) -> Self {
        Self::Live(error)
    }
}

impl From<RecordError> for CaptureError {
    fn from(error: RecordError) -> Self {
        Self::Record(error)
    }
}

/// DSP worker から録音 queue へ積む受け口。
struct QueueTap(RecordProducer);

impl OutputTap for QueueTap {
    fn push(&mut self, left: &[f32], right: &[f32]) {
        // 失敗は writer が覚えていて、結果で知らせる。ここではライブを続ける。
        let _ = self.0.push(left, right);
    }
}

#[derive(Debug)]
struct Take {
    recording: Recording,
    tap: TapId,
}

/// 1 本の録音の開始から結果の受け取りまで。
///
/// 録音中に破棄すると、書き切って確定するまで待つ。session に付けた受け口は次の停止まで残るので、
/// 破棄の前に [`Recorder::stop`] を呼ぶ。
#[derive(Debug, Default)]
pub struct Recorder {
    take: Option<Take>,
}

impl Recorder {
    /// 録音していない状態で作る。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 開始してから、結果を受け取るまでの間か。
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.take.is_some()
    }

    /// writer が書けた frames。録音していなければ `None`。
    #[must_use]
    pub fn written_frames(&self) -> Option<u64> {
        self.take
            .as_ref()
            .map(|take| take.recording.written_frames())
    }

    /// Running のライブ経路で録音を始める。DSP worker が次に処理する block が 0 frame になる。
    ///
    /// # Errors
    ///
    /// [`CaptureError`]。失敗した場合はファイルを作らない。
    pub fn start<B, R, P>(
        &mut self,
        session: &mut LiveSession<B, R, P>,
        options: &RecordOptions,
    ) -> Result<(), CaptureError>
    where
        B: AudioBackend,
        R: WorkerRunner,
        P: AudioProcessor + 'static,
    {
        self.start_with(session, options, FileStorage)
    }

    /// [`Recorder::start`] と同じ。書き込み先を `storage` で作る（試験で失敗や停止を起こすため）。
    ///
    /// # Errors
    ///
    /// [`Recorder::start`] と同じ。
    pub fn start_with<B, R, P, S>(
        &mut self,
        session: &mut LiveSession<B, R, P>,
        options: &RecordOptions,
        storage: S,
    ) -> Result<(), CaptureError>
    where
        B: AudioBackend,
        R: WorkerRunner,
        P: AudioProcessor + 'static,
        S: Storage,
    {
        if self.take.is_some() {
            return Err(CaptureError::AlreadyRecording);
        }
        // ファイルを作る前に、ライブ経路が受けられることを確かめる。
        session.check_tap_attachable()?;
        let (producer, recording) = start_with(options, storage)?;
        let stopper = recording.stopper();
        let tap = session.attach_tap(Box::new(QueueTap(producer)), move |end| match end {
            TapEnd::Detached | TapEnd::Stopped => stopper.stop(),
            TapEnd::Faulted => stopper.interrupt(),
        })?;
        self.take = Some(Take { recording, tap });
        Ok(())
    }

    /// 録音の停止を指示する。待たない。結果は [`Recorder::take_finished`] で受け取る。
    /// 録音していなければ何もしない。
    pub fn request_stop<B, R, P>(&mut self, session: &mut LiveSession<B, R, P>)
    where
        B: AudioBackend,
        R: WorkerRunner,
        P: AudioProcessor + 'static,
    {
        if let Some(take) = &self.take {
            session.detach_tap(take.tap);
        }
    }

    /// writer が終わっていれば、結果を返して録音していない状態に戻す。待たない。
    pub fn take_finished<B, R, P>(
        &mut self,
        session: &mut LiveSession<B, R, P>,
    ) -> Option<RecordReport>
    where
        B: AudioBackend,
        R: WorkerRunner,
        P: AudioProcessor + 'static,
    {
        if !self.take.as_ref()?.recording.is_finished() {
            return None;
        }
        self.stop(session)
    }

    /// 録音を止め、書き切って確定するまで待って結果を返す。録音していなければ `None`。
    /// ディスク IO を待つので、RT のスレッドから呼ばない。制御の周回を止めたくないときは
    /// [`Recorder::request_stop`] と [`Recorder::take_finished`] を使う。
    pub fn stop<B, R, P>(&mut self, session: &mut LiveSession<B, R, P>) -> Option<RecordReport>
    where
        B: AudioBackend,
        R: WorkerRunner,
        P: AudioProcessor + 'static,
    {
        let take = self.take.take()?;
        session.detach_tap(take.tap);
        Some(take.recording.stop())
    }
}
