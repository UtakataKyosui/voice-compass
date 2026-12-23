//! 録音の試験で共有する、fake の backend の Live と、失敗や停止を起こす書き込み先。

#![expect(dead_code, reason = "試験のバイナリごとに、使う項目が違う")]

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_io::WavSink;
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    Direction, InputSamples, LiveSession, LiveState, OutputSamples, ProcessorFactory, SampleType,
};
use live_record::Storage;
use offline_render::engine::TestEnginePolicy;
use tempfile::TempDir;
use voice_compass_lib::dto::{
    EngineErrorEvent, EngineState, EngineStateEvent, LevelsEvent, PositionDto, RecordingResult,
    RecordingState, RecordingStateEvent, SCHEMA_VERSION, StartLiveRequest, StartRecordingRequest,
};
use voice_compass_lib::live::{LiveController, LiveEvents};
use voice_compass_lib::render::RenderJobs;

/// 1 回の callback の frame 数。
const CALLBACK: usize = 256;
const TICK: Duration = Duration::from_millis(5);
/// data が空の header の長さ。これを超える書き込みだけを、失敗や停止の対象にする。
const HEADER_BYTES: u64 = 68;

#[derive(Default)]
pub(crate) struct Events {
    states: Mutex<Vec<EngineState>>,
    recordings: Mutex<Vec<RecordingStateEvent>>,
}

impl Events {
    pub(crate) fn states(&self) -> Vec<EngineState> {
        std::mem::take(&mut self.states.lock().expect("lock"))
    }

    pub(crate) fn recordings(&self) -> Vec<RecordingStateEvent> {
        std::mem::take(&mut self.recordings.lock().expect("lock"))
    }
}

impl LiveEvents for Events {
    fn engine_state(&self, event: EngineStateEvent) {
        self.states.lock().expect("lock").push(event.state);
    }

    fn engine_error(&self, _event: EngineErrorEvent) {}

    fn levels(&self, _event: LevelsEvent) {}

    fn recording_state(&self, event: RecordingStateEvent) {
        self.recordings.lock().expect("lock").push(event);
    }
}

pub(crate) fn live_request() -> StartLiveRequest {
    StartLiveRequest {
        schema_version: SCHEMA_VERSION,
        input_device_id: "in-1".to_owned(),
        output_device_id: "out-1".to_owned(),
        input_channel: 1,
        position: PositionDto {
            azimuth_deg: 90.0,
            elevation_deg: 0.0,
            distance_m: 1.0,
        },
    }
}

pub(crate) fn request(path: &str) -> StartRecordingRequest {
    StartRecordingRequest {
        schema_version: SCHEMA_VERSION,
        path: path.to_owned(),
        overwrite: false,
    }
}

pub(crate) struct Rig {
    pub(crate) controller: LiveController<FakeBackend, ManualRunner, PanProcessor>,
    runner: ManualRunner,
    pub(crate) events: Arc<Events>,
    pub(crate) directory: TempDir,
    now: Duration,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let runner = ManualRunner::default();
        let events = Arc::new(Events::default());
        let jobs = RenderJobs::new(TestEnginePolicy::Deny);
        let devices = vec![
            device(
                "in-1",
                Direction::Input,
                vec![range_48k(2, SampleType::F32)],
            ),
            device(
                "out-1",
                Direction::Output,
                vec![range_48k(2, SampleType::F32)],
            ),
        ];
        let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
        let session = LiveSession::new(FakeBackend::new(devices), runner.clone(), factory);
        let sink = Arc::clone(&events);
        Self {
            controller: LiveController::new(Some(session), jobs.live_gate(), sink),
            runner,
            events,
            directory: TempDir::new().expect("tempdir"),
            now: Duration::ZERO,
        }
    }

    pub(crate) fn running() -> Self {
        let mut rig = Self::new();
        rig.controller.start(&live_request()).expect("開始");
        rig.run_until_running();
        rig
    }

    pub(crate) fn state(&self) -> LiveState {
        self.controller.session().expect("状態機械がある").state()
    }

    pub(crate) fn backend(&self) -> &FakeBackend {
        self.controller.session().expect("状態機械がある").backend()
    }

    pub(crate) fn path(&self, name: &str) -> String {
        self.directory
            .path()
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    pub(crate) fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.directory.path())
            .expect("読める")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// 入力を 1 回足し、worker を進め、出力を 1 回読んで、制御を 1 周進める。出力を返す。
    pub(crate) fn step(&mut self, value: f32) -> Vec<f32> {
        let input = vec![value; CALLBACK * 2];
        self.backend().feed_input(InputSamples::F32(&input));
        // Faulted の後は worker がない。
        let _ = self.runner.pump();
        let mut output = vec![0.0_f32; CALLBACK * 2];
        self.backend().drain_output(OutputSamples::F32(&mut output));
        self.now += TICK;
        self.controller.tick(self.now);
        output
    }

    pub(crate) fn steps(&mut self, count: usize) {
        for _ in 0..count {
            self.step(0.5);
        }
    }

    pub(crate) fn run_until_running(&mut self) {
        for _ in 0..100 {
            if self.state() == LiveState::Running {
                return;
            }
            self.step(0.0);
        }
        panic!("Running にならない: {:?}", self.state());
    }

    /// 録音の結果の event が届くまで経路を進める。開始の event は読み捨てる。音を流し続けるのは、
    /// 進まない経路が異常と判定されないようにするためである。上限は失敗を打ち切るためだけのもの。
    pub(crate) fn finished(&mut self) -> RecordingResult {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let mut events = self.events.recordings();
            events.retain(|event| event.state == RecordingState::Finished);
            if let Some(event) = events.pop() {
                assert!(events.is_empty(), "結果は 1 回だけ: {events:?}");
                return event.result.expect("結果がある");
            }
            assert!(Instant::now() < deadline, "録音の結果が届かない");
            self.step(0.0);
            std::thread::yield_now();
        }
    }
}

/// 起こす事象。
#[derive(Default)]
pub(crate) enum Fault {
    /// 通常のファイル。
    #[default]
    None,
    /// 最初の data の書き込みで、知らせてから合図があるまで止まる。
    Stall(Option<(Sender<()>, Receiver<()>)>),
    /// 最初の data の塊は書き、次の塊は frame の途中まで書いてから、指定の種類で失敗する。
    /// 塊の大きさは writer の読み方で変わるので、書けた frames は試験の側で決めない。
    FailAfterFirstChunk(io::ErrorKind, u8),
    /// header の確定（同期）に失敗する。
    Sync,
    /// ファイルを作れない。
    Create(io::ErrorKind),
}

/// [`Fault`] を起こすファイルを作る。
#[derive(Default)]
pub(crate) struct Faulty(pub(crate) Fault);

/// writer を止める書き込み先と、止まったことの通知と、再開の合図。
pub(crate) fn stalled() -> (Faulty, Receiver<()>, Sender<()>) {
    let (entered_tx, entered) = channel();
    let (release, release_rx) = channel();
    (
        Faulty(Fault::Stall(Some((entered_tx, release_rx)))),
        entered,
        release,
    )
}

impl Storage for Faulty {
    type Sink = FaultyFile;

    fn create_new(&mut self, path: &Path) -> io::Result<FaultyFile> {
        if let Fault::Create(kind) = self.0 {
            return Err(io::Error::from(kind));
        }
        Ok(FaultyFile {
            file: OpenOptions::new().write(true).create_new(true).open(path)?,
            fault: std::mem::take(&mut self.0),
        })
    }
}

pub(crate) struct FaultyFile {
    file: File,
    fault: Fault,
}

impl Write for FaultyFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let at = self.file.stream_position()?;
        if at >= HEADER_BYTES
            && let Fault::FailAfterFirstChunk(kind, writes) = &mut self.fault
        {
            *writes = writes.saturating_add(1);
            return match *writes {
                1 => self.file.write(buffer),
                2 => self.file.write(&buffer[..3]),
                _ => Err(io::Error::from(*kind)),
            };
        }
        if let Fault::Stall(gate) = &mut self.fault
            && at >= HEADER_BYTES
            && let Some((entered, release)) = gate.take()
        {
            entered.send(()).expect("試験が待っている");
            release.recv().expect("合図が来る");
        }
        self.file.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for FaultyFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

impl WavSink for FaultyFile {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)
    }

    fn sync(&mut self) -> io::Result<()> {
        if matches!(self.fault, Fault::Sync) {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        self.file.sync_all()
    }
}
