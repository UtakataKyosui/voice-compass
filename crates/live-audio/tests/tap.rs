//! 出力の分岐先の付け外しと、ループになる入出力の拒否（Issue #99）。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, Params, Timing};
use common::{CALLBACK, Rig, TICK, config, devices};
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    Cause, DeviceInfo, Direction, InputSamples, KNOWN_LOOPBACK_DEVICE_IDS, LiveError, LiveSession,
    LiveState, OutputTap, PipelineConfig, ProcessorFactory, SampleType, StreamErrorKind, TapEnd,
    ThreadRunner, check_output_loop,
};

/// 受け取った frame を送り、破棄された thread を知らせる受け口。試験用なので確保してよい。
struct Probe {
    frames: Sender<[f32; 2]>,
    dropped: Sender<ThreadId>,
}

impl OutputTap for Probe {
    fn push(&mut self, left: &[f32], right: &[f32]) {
        for (&l, &r) in left.iter().zip(right) {
            let _ = self.frames.send([l, r]);
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.dropped.send(std::thread::current().id());
    }
}

struct Watch {
    frames: Receiver<[f32; 2]>,
    dropped: Receiver<ThreadId>,
    ends: Receiver<TapEnd>,
}

impl Watch {
    /// 制御側（この thread）で 1 回だけ破棄されたことを確かめる。
    fn assert_dropped_here(&self) {
        let ids: Vec<ThreadId> = self.dropped.try_iter().collect();
        assert_eq!(ids, [std::thread::current().id()], "破棄は制御側で 1 回");
    }
}

fn probe() -> (Box<Probe>, Sender<TapEnd>, Watch) {
    let (frames_tx, frames) = channel();
    let (dropped_tx, dropped) = channel();
    let (ends_tx, ends) = channel();
    let tap = Box::new(Probe {
        frames: frames_tx,
        dropped: dropped_tx,
    });
    (
        tap,
        ends_tx,
        Watch {
            frames,
            dropped,
            ends,
        },
    )
}

fn attach<R: live_audio::WorkerRunner, P: AudioProcessor + 'static>(
    session: &mut LiveSession<FakeBackend, R, P>,
) -> (live_audio::TapId, Watch) {
    let (tap, ends, watch) = probe();
    let id = session
        .attach_tap(tap, move |end| {
            let _ = ends.send(end);
        })
        .expect("付けられる");
    (id, watch)
}

fn ends(watch: &Watch) -> Vec<TapEnd> {
    watch.ends.try_iter().collect()
}

#[test]
fn a_tap_can_be_attached_only_while_running_and_only_once() {
    let mut rig = Rig::new(1.0);
    let (tap, sender, watch) = probe();
    assert_eq!(
        rig.session.attach_tap(tap, move |end| {
            let _ = sender.send(end);
        }),
        Err(LiveError::InvalidState),
        "Stopped"
    );
    assert!(ends(&watch).is_empty(), "付かなければ on_end は呼ばない");
    rig.session.start(&config()).expect("開始");
    assert_eq!(
        rig.session.check_tap_attachable(),
        Err(LiveError::InvalidState),
        "Starting"
    );
    for _ in 0..5 {
        rig.tick(0.0);
    }
    let (_, _first) = attach(&mut rig.session);
    assert_eq!(
        rig.session.check_tap_attachable(),
        Err(LiveError::InvalidState),
        "2 つ目"
    );
}

#[test]
fn a_muted_tap_receives_what_is_pushed_to_the_output_ring() {
    let mut rig = Rig::new(1.0);
    rig.start();
    let before = rig.session.metrics().output_depth;
    let (id, watch) = attach(&mut rig.session);
    let mut played = Vec::new();
    for _ in 0..5 {
        played.extend(rig.tick(0.5));
    }
    assert!(rig.session.is_muted(), "ミュートは変わらない");
    assert!(
        played.iter().flatten().all(|v| v.to_bits() == 0),
        "monitor は無音"
    );
    let tapped: Vec<[f32; 2]> = watch.frames.try_iter().collect();
    let blocks = (played.len() - before + rig.session.metrics().output_depth) / 256;
    assert_eq!(tapped.len(), blocks * 256, "付けた後の block がすべて届く");
    assert!(tapped.iter().any(|f| f[0] > 0.4), "音が入る");

    rig.session.detach_tap(id);
    assert_eq!(ends(&watch), [TapEnd::Detached]);
    rig.session.detach_tap(id);
    assert!(ends(&watch).is_empty(), "2 回目は何もしない");
    rig.tick(0.5);
    assert!(
        watch.frames.try_iter().next().is_none(),
        "外した後は届かない"
    );
    watch.assert_dropped_here();
    rig.session.check_tap_attachable().expect("また付けられる");
}

#[test]
fn stop_fault_and_drop_end_the_tap_once_with_the_reason() {
    let mut rig = Rig::new(1.0);
    rig.start();
    let (_, stopped) = attach(&mut rig.session);
    rig.tick(0.5);
    rig.session.stop().expect("停止");
    assert_eq!(ends(&stopped), [TapEnd::Stopped]);
    stopped.assert_dropped_here();

    rig.start();
    let (id, faulted) = attach(&mut rig.session);
    rig.tick(0.5);
    rig.session
        .backend()
        .emit_error(Direction::Output, StreamErrorKind::DeviceLost);
    assert_eq!(rig.poll_after(TICK), LiveState::Faulted);
    assert_eq!(ends(&faulted), [TapEnd::Faulted]);
    faulted.assert_dropped_here();
    rig.session.detach_tap(id);
    assert!(ends(&faulted).is_empty(), "外れた後は何もしない");

    rig.session.reset().expect("戻す");
    rig.start();
    let (_, dropped) = attach(&mut rig.session);
    rig.tick(0.5);
    drop(rig);
    assert_eq!(ends(&dropped), [TapEnd::Stopped]);
    dropped.assert_dropped_here();
}

type Threaded = LiveSession<FakeBackend, ThreadRunner, PanProcessor>;

/// 事象を待つ。上限は失敗を打ち切るためだけのもので、合否の基準ではない。
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "{what} が起きない");
        std::thread::yield_now();
    }
}

/// 入力側の ring があふれない分だけ入力する。あふれが続くと Faulted になる。
fn feed_without_overflow(session: &Threaded) {
    if session.metrics().input_depth < 4 * CALLBACK {
        session
            .backend()
            .feed_input(InputSamples::F32(&[0.1; CALLBACK]));
    }
}

fn threaded() -> Threaded {
    let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
    let mut session = LiveSession::new(FakeBackend::new(devices()), ThreadRunner, factory);
    session.start(&config()).expect("開始");
    wait_until("Running", || {
        feed_without_overflow(&session);
        session.poll(Duration::ZERO) == LiveState::Running
    });
    session
}

/// 受け口に frame が届くまで入力する。出力は読まないので、不足は起きない。
fn wait_for_frames(session: &mut Threaded, watch: &Watch) {
    wait_until("受け口への入力", || {
        feed_without_overflow(session);
        assert_eq!(
            session.poll(Duration::ZERO),
            LiveState::Running,
            "止まらない"
        );
        watch.frames.try_iter().count() > 0
    });
}

/// worker が受け口を返し、後の周回で制御側が破棄するのを待つ。
fn wait_for_return(session: &mut Threaded, watch: &Watch) {
    let mut ids = Vec::new();
    wait_until("返却", || {
        session.poll(Duration::ZERO);
        ids.extend(watch.dropped.try_iter());
        !ids.is_empty()
    });
    assert_eq!(
        ids,
        [std::thread::current().id()],
        "制御側で 1 回だけ破棄する"
    );
}

#[test]
fn a_worker_thread_never_drops_a_tap() {
    let mut session = threaded();
    let (id, watch) = attach(&mut session);
    wait_for_frames(&mut session, &watch);
    session.detach_tap(id);
    wait_for_return(&mut session, &watch);

    let (_, watch) = attach(&mut session);
    wait_for_frames(&mut session, &watch);
    session.stop().expect("停止");
    watch.assert_dropped_here();

    let mut session = threaded();
    let (_, watch) = attach(&mut session);
    wait_for_frames(&mut session, &watch);
    session
        .backend()
        .emit_error(Direction::Input, StreamErrorKind::DeviceLost);
    assert_eq!(session.poll(Duration::ZERO), LiveState::Faulted);
    // Faulted は worker の終了を待たないので、返ってくるのは後の周回になる。
    wait_for_return(&mut session, &watch);

    let mut session = threaded();
    let (_, watch) = attach(&mut session);
    wait_for_frames(&mut session, &watch);
    drop(session);
    watch.assert_dropped_here();
}

/// 合図の後の block で失敗する processor。
struct Failing {
    inner: PanProcessor,
    fail: Arc<AtomicBool>,
}

impl AudioProcessor for Failing {
    fn timing(&self) -> Timing {
        self.inner.timing()
    }

    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
        self.inner.prepare(sample_rate, block_frames)
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError> {
        if self.fail.load(Ordering::Acquire) {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        self.inner.process(mono, left, right, params)
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        self.inner.flush(left, right)
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.inner.reset()
    }
}

/// 終わりの通知と破棄の順を記録する受け口。
struct Ordered(Sender<&'static str>);

impl OutputTap for Ordered {
    fn push(&mut self, _left: &[f32], _right: &[f32]) {}
}

impl Drop for Ordered {
    fn drop(&mut self) {
        let _ = self.0.send("drop");
    }
}

/// 失敗した worker は、外す指示がなくても受け口を返す。終わりを知らせる前には破棄しない。
#[test]
fn a_failed_worker_does_not_end_the_tap_before_the_session_does() {
    let fail = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&fail);
    let factory: ProcessorFactory<Failing> = Arc::new(move || Failing {
        inner: PanProcessor::default(),
        fail: Arc::clone(&flag),
    });
    let mut session = LiveSession::new(FakeBackend::new(devices()), ThreadRunner, factory);
    session.start(&config()).expect("開始");
    wait_until("Running", || {
        if session.metrics().input_depth < 4 * CALLBACK {
            session
                .backend()
                .feed_input(InputSamples::F32(&[0.1; CALLBACK]));
        }
        session.poll(Duration::ZERO) == LiveState::Running
    });
    let (events_tx, events) = channel();
    let end = events_tx.clone();
    session
        .attach_tap(Box::new(Ordered(events_tx)), move |reason| {
            assert_eq!(reason, TapEnd::Faulted, "理由");
            let _ = end.send("end");
        })
        .expect("付けられる");
    fail.store(true, Ordering::Release);
    session
        .backend()
        .feed_input(InputSamples::F32(&[0.1; 4 * CALLBACK]));
    // worker が失敗して終わる時間を置く。置かなくても、順の確認は成り立つ。
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        session.check_tap_attachable(),
        Err(LiveError::InvalidState),
        "付いたまま"
    );
    let mut seen = Vec::new();
    wait_until("通知と破棄", || {
        session.poll(Duration::ZERO);
        seen.extend(events.try_iter());
        seen.len() == 2
    });
    assert_eq!(seen, ["end", "drop"]);
    assert_eq!(session.cause(), Some(&Cause::DspFailed), "原因");
}

/// 入力と出力の両方を持つデバイス。
fn duplex(id: &str) -> DeviceInfo {
    let mut info = device(id, Direction::Input, vec![range_48k(2, SampleType::F32)]);
    info.output = device(id, Direction::Output, vec![range_48k(2, SampleType::F32)]).output;
    info
}

fn loop_session(backend: FakeBackend) -> LiveSession<FakeBackend, ManualRunner, PanProcessor> {
    let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
    LiveSession::new(backend, ManualRunner::default(), factory)
}

fn choose(input: &str, output: &str) -> PipelineConfig {
    PipelineConfig {
        input_device: Some(input.to_owned()),
        output_device: Some(output.to_owned()),
        ..PipelineConfig::default()
    }
}

#[test]
fn the_same_known_loopback_for_input_and_output_is_refused_before_opening() {
    let blackhole = "coreaudio:BlackHole2ch_UID";
    let refused = Err(LiveError::OutputLoop {
        id: blackhole.to_owned(),
    });
    let mut session = loop_session(FakeBackend::new(vec![duplex(blackhole)]));
    assert_eq!(session.start(&choose(blackhole, blackhole)), refused);
    assert_eq!(session.state(), LiveState::Stopped);
    assert!(matches!(
        session.cause(),
        Some(Cause::StartFailed(LiveError::OutputLoop { .. }))
    ));
    assert!(session.backend().input_spec().is_none(), "入力を開かない");
    assert!(session.backend().output_spec().is_none(), "出力を開かない");

    // 指定なしで、両方の既定がループバックの場合も拒否する。
    let backend = FakeBackend::new(vec![duplex(blackhole)]);
    backend.set_default(Direction::Input, blackhole);
    backend.set_default(Direction::Output, blackhole);
    assert_eq!(
        loop_session(backend).start(&PipelineConfig::default()),
        refused
    );
}

#[test]
fn physical_duplex_devices_and_different_ids_are_not_refused() {
    let blackhole = "coreaudio:BlackHole2ch_UID";
    let devices = || vec![duplex("coreaudio:interface"), duplex(blackhole)];
    for (input, output) in [
        ("coreaudio:interface", "coreaudio:interface"),
        ("coreaudio:interface", blackhole),
        (blackhole, "coreaudio:interface"),
    ] {
        let mut session = loop_session(FakeBackend::new(devices()));
        session
            .start(&choose(input, output))
            .unwrap_or_else(|error| panic!("{input} → {output}: {error}"));
    }
}

#[test]
fn every_known_id_is_refused_and_a_name_alone_is_not() {
    for id in KNOWN_LOOPBACK_DEVICE_IDS {
        assert!(check_output_loop(id, id).is_err(), "{id}");
    }
    // 一覧にない ID は、名前に BlackHole を含んでも判定できない。
    assert_eq!(
        check_output_loop("alsa:BlackHole", "alsa:BlackHole"),
        Ok(())
    );
}
