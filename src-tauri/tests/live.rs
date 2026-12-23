//! Live の制御（e05-desktop-ui の live-controls、Issue #86）。
//!
//! 実機の代わりに `live_audio` の fake の backend を使う。worker は [`ManualRunner`] で手動で進め、
//! callback はこのテストが呼ぶ。HRTF の代わりの [`PanProcessor`] はテストでだけ使う。

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    ConfigRange, DeviceInfo, Direction, InputSamples, LiveError, LiveSession, LiveState,
    OutputSamples, SampleKind, SampleType, StreamErrorKind, ThreadRunner,
};
use offline_render::engine::TestEnginePolicy;
use voice_compass_lib::devices::DeviceSource;
use voice_compass_lib::dto::{
    EngineErrorEvent, EngineState, EngineStateEvent, LevelsEvent, PositionDto, SCHEMA_VERSION,
    StartLiveRequest,
};
use voice_compass_lib::error::ErrorCode;
use voice_compass_lib::live::{LiveController, LiveEvents, LiveHandle, NoHrtf};
use voice_compass_lib::render::{LiveGate, RenderJobs};

/// 1 回の callback の frame 数。
const CALLBACK: usize = 256;
const TICK: Duration = Duration::from_millis(5);

#[derive(Default)]
struct Recorder {
    states: Mutex<Vec<EngineState>>,
    errors: Mutex<Vec<ErrorCode>>,
    levels: Mutex<Vec<LevelsEvent>>,
}

impl Recorder {
    fn states(&self) -> Vec<EngineState> {
        std::mem::take(&mut self.states.lock().expect("lock"))
    }

    fn errors(&self) -> Vec<ErrorCode> {
        std::mem::take(&mut self.errors.lock().expect("lock"))
    }

    fn levels(&self) -> Vec<LevelsEvent> {
        std::mem::take(&mut self.levels.lock().expect("lock"))
    }
}

impl LiveEvents for Recorder {
    fn engine_state(&self, event: EngineStateEvent) {
        self.states.lock().expect("lock").push(event.state);
    }

    fn engine_error(&self, event: EngineErrorEvent) {
        self.errors.lock().expect("lock").push(event.error.code);
    }

    fn levels(&self, event: LevelsEvent) {
        self.levels.lock().expect("lock").push(event);
    }
}

fn devices() -> Vec<DeviceInfo> {
    vec![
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
        device(
            "out-44k",
            Direction::Output,
            vec![{
                let mut range = range_48k(2, SampleType::F32);
                range.min_sample_rate = 44_100;
                range.max_sample_rate = 44_100;
                range
            }],
        ),
    ]
}

fn request() -> StartLiveRequest {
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

struct Rig {
    controller: LiveController<FakeBackend, ManualRunner, PanProcessor>,
    runner: ManualRunner,
    events: Arc<Recorder>,
    gate: LiveGate,
    now: Duration,
}

impl Rig {
    fn new() -> Self {
        let runner = ManualRunner::default();
        let events = Arc::new(Recorder::default());
        let jobs = RenderJobs::new(TestEnginePolicy::Deny);
        let factory: live_audio::ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
        let session = LiveSession::new(FakeBackend::new(devices()), runner.clone(), factory);
        let recorder = Arc::clone(&events);
        let controller = LiveController::new(Some(session), jobs.live_gate(), recorder);
        let gate = jobs.live_gate();
        Self {
            controller,
            runner,
            events,
            gate,
            now: Duration::ZERO,
        }
    }

    fn session(&self) -> &LiveSession<FakeBackend, ManualRunner, PanProcessor> {
        self.controller.session().expect("状態機械がある")
    }

    fn backend(&self) -> &FakeBackend {
        self.session().backend()
    }

    /// 入力を 1 回足し、worker を進め、出力を 1 回読んで、制御を 1 周進める。出力の ch を返す。
    fn step(&mut self, value: f32) -> Vec<f32> {
        let input = vec![value; CALLBACK * 2];
        self.backend().feed_input(InputSamples::F32(&input));
        self.runner.pump().expect("DSP");
        let mut output = vec![0.0_f32; CALLBACK * 2];
        self.backend().drain_output(OutputSamples::F32(&mut output));
        self.now += TICK;
        self.controller.tick(self.now);
        output
    }

    fn run_until_running(&mut self) {
        for _ in 0..100 {
            if self.session().state() == LiveState::Running {
                return;
            }
            self.step(0.0);
        }
        panic!("Running にならない: {:?}", self.session().state());
    }

    /// 変換の開始と同じ排他が取れる（Live が使っていない）か。
    fn render_is_allowed(&self) -> bool {
        self.gate.acquire().is_ok()
    }
}

#[test]
fn start_reaches_running_muted_and_stop_returns_to_stopped() {
    let mut rig = Rig::new();
    rig.controller.start(&request()).expect("開始");
    assert!(!rig.render_is_allowed(), "開始の処理中から変換を始めない");
    rig.run_until_running();
    assert_eq!(
        rig.events.states(),
        [EngineState::Starting, EngineState::Running]
    );
    assert!(rig.step(0.5).iter().all(|&v| v == 0.0), "開始直後は無音");
    rig.controller.set_muted(false).expect("解除");
    let mut heard = false;
    for _ in 0..20 {
        heard |= rig.step(0.5).iter().any(|&v| v != 0.0);
    }
    assert!(heard, "解除すると音が出る");
    rig.controller.set_muted(true).expect("ミュート");
    assert!(rig.step(0.5).iter().all(|&v| v == 0.0), "ミュートは即時");

    rig.controller.stop().expect("停止");
    assert_eq!(rig.events.states(), [EngineState::Stopped]);
    assert_eq!(rig.events.errors(), []);
    assert!(rig.backend().input_spec().is_none(), "入力を閉じる");
    assert!(rig.backend().output_spec().is_none(), "出力を閉じる");
    assert!(!rig.runner.is_running(), "worker も止まる");
    assert!(rig.render_is_allowed(), "停止後は変換できる");
}

#[test]
fn levels_are_sent_only_while_running_and_at_most_at_20_hz() {
    let mut rig = Rig::new();
    rig.controller.start(&request()).expect("開始");
    rig.run_until_running();
    rig.events.levels();
    // 5 ms 刻みで 1 秒。
    for _ in 0..200 {
        rig.step(0.5);
    }
    let levels = rig.events.levels();
    assert!((19..=20).contains(&levels.len()), "{}", levels.len());
    let last = levels.last().expect("ある");
    let input = last.input.peak_dbfs.expect("入力がある");
    assert!((input + 6.02).abs() < 0.01, "0.5 は約 -6 dBFS: {input}");
    assert_eq!(last.output.peak_dbfs, None, "ミュート中の出力は無信号");
    assert!(!last.input.clipped);

    rig.controller.set_muted(false).expect("解除");
    for _ in 0..40 {
        rig.step(1.0);
    }
    let levels = rig.events.levels();
    let last = levels.last().expect("ある");
    assert!(last.input.clipped, "{last:?}");
    assert!(last.output.rms_dbfs.is_some(), "{last:?}");

    for _ in 0..20 {
        rig.step(0.0);
    }
    let levels = rig.events.levels();
    assert_eq!(levels.last().expect("ある").input.rms_dbfs, None, "無信号");

    rig.controller.stop().expect("停止");
    for _ in 0..40 {
        rig.step(0.5);
    }
    assert_eq!(rig.events.levels(), [], "停止中は送らない");
}

#[test]
fn a_second_start_fails_and_keeps_the_one_stream() {
    let mut rig = Rig::new();
    rig.controller.start(&request()).expect("開始");
    for _ in 0..2 {
        // 開始の処理中と実行中の両方。
        let error = rig.controller.start(&request()).expect_err("二重の Start");
        assert_eq!(error.code, ErrorCode::LiveRunning, "{error}");
        rig.run_until_running();
    }
    rig.events.states();
    rig.step(0.0);
    assert_eq!(rig.session().state(), LiveState::Running, "動いたまま");
    assert_eq!(rig.events.states(), [], "状態は変わらない");
}

#[test]
fn an_unsupported_output_fails_with_the_reason_and_opens_nothing() {
    let mut rig = Rig::new();
    let mut bad = request();
    bad.output_device_id = "out-44k".to_owned();
    let error = rig.controller.start(&bad).expect_err("48kHz でない");
    assert_eq!(error.code, ErrorCode::UnsupportedDevice, "{error}");
    assert!(error.message.contains("44100"), "理由: {error}");
    assert!(
        rig.backend().input_spec().is_none(),
        "何も開いたままにしない"
    );
    assert!(rig.render_is_allowed(), "失敗したら排他を解く");
    assert_eq!(rig.events.states(), [EngineState::Stopped]);
}

#[test]
fn live_does_not_start_while_a_render_job_holds_the_gate() {
    let mut rig = Rig::new();
    // 変換の実行中は render.rs のテストで確かめる。ここは排他を他が持つ場合。
    let held = rig.gate.acquire().expect("取れる");
    let error = rig.controller.start(&request()).expect_err("拒否");
    assert_eq!(error.code, ErrorCode::LiveRunning, "{error}");
    assert!(rig.backend().input_spec().is_none(), "開かない");
    drop(held);
    rig.controller
        .start(&request())
        .expect("解除後は始められる");
}

#[test]
fn a_disconnect_stops_releases_the_gate_and_needs_an_explicit_start() {
    let mut rig = Rig::new();
    rig.controller.start(&request()).expect("開始");
    rig.run_until_running();
    rig.events.states();
    assert!(
        rig.backend()
            .emit_error(Direction::Input, StreamErrorKind::DeviceLost)
    );
    rig.step(0.0);
    assert_eq!(rig.events.states(), [EngineState::ReconnectRequired]);
    assert_eq!(rig.events.errors(), [ErrorCode::DeviceLost]);
    assert!(rig.backend().input_spec().is_none(), "stream を閉じる");
    assert!(rig.render_is_allowed(), "停止したら変換できる");
    for _ in 0..50 {
        rig.step(0.0);
    }
    assert_eq!(rig.events.states(), [], "自動で再開しない");
    assert!(rig.backend().input_spec().is_none(), "開き直さない");

    rig.controller.start(&request()).expect("明示の Start");
    rig.run_until_running();
}

#[test]
fn a_denied_permission_at_start_is_reported_with_its_code() {
    let mut rig = Rig::new();
    rig.backend().fail_open(LiveError::PermissionDenied);
    let error = rig.controller.start(&request()).expect_err("拒否");
    assert_eq!(error.code, ErrorCode::PermissionDenied, "{error}");
    assert!(rig.render_is_allowed(), "排他を解く");
}

#[test]
fn stop_after_a_fault_returns_to_stopped() {
    let mut rig = Rig::new();
    rig.controller.start(&request()).expect("開始");
    rig.run_until_running();
    rig.backend()
        .emit_error(Direction::Output, StreamErrorKind::PermissionDenied);
    rig.step(0.0);
    assert_eq!(rig.events.errors(), [ErrorCode::PermissionDenied]);
    assert_eq!(rig.events.states().last(), Some(&EngineState::Failed));
    rig.controller.stop().expect("確認");
    assert_eq!(rig.events.states(), [EngineState::Stopped]);
    assert_eq!(rig.session().state(), LiveState::Stopped);
}

#[test]
fn set_position_and_unmute_need_a_running_session() {
    let mut rig = Rig::new();
    let position = request().position.params().expect("範囲内");
    let error = rig.controller.set_position(position).expect_err("停止中");
    assert_eq!(error.code, ErrorCode::LiveNotRunning, "{error}");
    let error = rig.controller.set_muted(false).expect_err("停止中");
    assert_eq!(error.code, ErrorCode::LiveNotRunning, "{error}");
    rig.controller
        .set_muted(true)
        .expect("ミュートは常にできる");

    rig.controller.start(&request()).expect("開始");
    rig.run_until_running();
    rig.controller.set_position(position).expect("実行中");
}

#[test]
fn shutdown_stops_the_streams() {
    let mut rig = Rig::new();
    rig.controller.start(&request()).expect("開始");
    rig.run_until_running();
    rig.events.states();
    rig.controller.shutdown();
    assert!(rig.backend().input_spec().is_none());
    assert!(rig.backend().output_spec().is_none());
    assert!(!rig.runner.is_running());
    assert_eq!(rig.events.states(), [], "終了中は event を送らない");
    assert!(rig.render_is_allowed());
}

/// 制御 thread の上で状態機械を作り、command の口から操作する。終了時は thread を待ち、
/// stream が閉じたことを backend の drop で確かめる。
#[test]
fn the_control_thread_serves_requests_and_stops_on_shutdown() {
    struct OnDrop(std::sync::mpsc::Sender<EngineState>);
    impl LiveEvents for OnDrop {
        fn engine_state(&self, event: EngineStateEvent) {
            let _ = self.0.send(event.state);
        }
        fn engine_error(&self, _event: EngineErrorEvent) {}
        fn levels(&self, _event: LevelsEvent) {}
    }
    let jobs = RenderJobs::new(TestEnginePolicy::Deny);
    let gate = jobs.live_gate();
    let (sender, states): (_, Receiver<EngineState>) = channel();
    let handle = LiveHandle::spawn(move || {
        let factory: live_audio::ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
        let session = LiveSession::new(FakeBackend::new(devices()), ThreadRunner, factory);
        LiveController::new(Some(session), gate, Arc::new(OnDrop(sender)))
    })
    .expect("thread を作れる");
    handle.start(request()).expect("開始");
    assert_eq!(
        states.recv_timeout(Duration::from_secs(5)).expect("event"),
        EngineState::Starting
    );
    let error = handle.start(request()).expect_err("二重の Start");
    assert_eq!(error.code, ErrorCode::LiveRunning, "{error}");
    handle.shutdown();
    assert!(
        jobs.live_gate().acquire().is_ok(),
        "終了で Live を停止し、排他を解く"
    );
    let error = handle.stop().expect_err("終了後は受け付けない");
    assert_eq!(error.code, ErrorCode::Internal, "{error}");
    handle.shutdown();
}

#[test]
fn an_app_without_hrtf_does_not_start_live() {
    let jobs = RenderJobs::new(TestEnginePolicy::Deny);
    let mut controller = LiveController::<FakeBackend, ManualRunner, NoHrtf>::new(
        None,
        jobs.live_gate(),
        Arc::new(Recorder::default()),
    );
    let error = controller.start(&request()).expect_err("代替で動かさない");
    assert_eq!(error.code, ErrorCode::HrtfUnavailable, "{error}");
    assert!(jobs.live_gate().acquire().is_ok(), "排他を取らない");
}

#[test]
fn the_device_list_shows_why_a_device_is_unsupported() {
    let list = DeviceSource::new(|| Ok(devices())).list().expect("一覧");
    let reason = |id: &str| {
        let found = list.devices.iter().find(|d| d.id == id).expect("ある");
        found
            .output
            .as_ref()
            .and_then(|direction| direction.error.clone())
    };
    assert_eq!(reason("out-1"), None);
    let error = reason("out-44k").expect("理由がある");
    assert_eq!(error.code, ErrorCode::UnsupportedDevice);
    assert!(error.message.contains("48000"), "{error}");

    let denied = DeviceSource::new(|| Err(LiveError::PermissionDenied))
        .list()
        .expect_err("失敗");
    assert_eq!(denied.code, ErrorCode::PermissionDenied);
}

#[test]
fn the_device_list_counts_only_the_usable_input_channels() {
    let at = |channels, rate, sample_kind| ConfigRange {
        channels,
        min_sample_rate: rate,
        max_sample_rate: rate,
        sample_kind,
    };
    let f32_kind = SampleKind::Supported(SampleType::F32);
    let interface = device(
        "interface",
        Direction::Input,
        vec![
            at(8, 44_100, f32_kind.clone()),
            at(4, 48_000, SampleKind::Other("i32".to_owned())),
            at(2, 48_000, f32_kind),
        ],
    );
    let list = DeviceSource::new(move || Ok(vec![interface.clone()]))
        .list()
        .expect("一覧");
    let input = list.devices[0].input.as_ref().expect("入力がある");
    assert_eq!(input.error, None);
    let channels: Vec<u16> = input.configs.iter().map(|config| config.channels).collect();
    assert_eq!(channels, [2], "開始できない設定の ch 数は画面に渡さない");
}
