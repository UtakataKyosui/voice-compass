//! 切断、権限拒否、サンプルレート変更での安全停止（Issue #70）。

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{CALLBACK, Rig, TICK, config, devices};
use live_audio::fake::{FakeBackend, PanProcessor};
use live_audio::{
    Cause, Direction, InputSamples, LiveError, LiveSession, LiveState, OutputSamples,
    ProcessorFactory, StreamErrorKind, ThreadRunner,
};

#[test]
fn a_disconnected_output_stops_muted_and_does_not_resume_on_reconnect() {
    let mut rig = Rig::new(1.0);
    rig.start();
    rig.session.unmute().expect("Running");
    rig.tick(0.5);
    let backend = rig.session.backend();
    assert!(backend.emit_error(Direction::Output, StreamErrorKind::DeviceLost));
    backend.set_devices(devices().into_iter().filter(|d| d.id != "phones").collect());
    assert_eq!(rig.poll_after(TICK), LiveState::Faulted);
    assert_eq!(
        rig.session.cause(),
        Some(&Cause::Device {
            direction: Direction::Output,
            kind: StreamErrorKind::DeviceLost
        })
    );
    assert!(rig.session.is_muted());
    assert!(rig.drain(CALLBACK).is_none(), "再生しない");

    // 抜けたままの開始は失敗する。
    rig.session.reset().expect("確認");
    assert!(matches!(
        rig.session.start(&config()),
        Err(LiveError::DeviceNotFound { .. })
    ));

    // 再接続しても、利用者が開始するまで何も開かない。
    rig.session.backend().set_devices(devices());
    for _ in 0..100 {
        assert_eq!(rig.poll_after(TICK), LiveState::Stopped);
    }
    assert!(rig.session.backend().output_spec().is_none());
    assert!(rig.session.backend().input_spec().is_none());
    rig.start();
    assert!(rig.session.is_muted(), "再開してもミュート");
}

#[test]
fn rate_change_route_change_and_permission_loss_stop_the_session() {
    for (direction, kind) in [
        (Direction::Input, StreamErrorKind::Invalidated),
        (Direction::Output, StreamErrorKind::Invalidated),
        (Direction::Output, StreamErrorKind::DeviceChanged),
        (Direction::Input, StreamErrorKind::DeviceLost),
        (Direction::Input, StreamErrorKind::PermissionDenied),
    ] {
        let mut rig = Rig::new(1.0);
        rig.start();
        assert!(rig.session.backend().emit_error(direction, kind));
        assert_eq!(rig.poll_after(TICK), LiveState::Faulted, "{kind:?}");
        assert_eq!(
            rig.session.cause(),
            Some(&Cause::Device { direction, kind }),
            "{kind:?}"
        );
        assert!(rig.session.backend().output_spec().is_none(), "閉じる");
    }
}

#[test]
fn errors_that_do_not_break_the_stream_keep_running() {
    let mut rig = Rig::new(1.0);
    rig.start();
    for kind in [
        StreamErrorKind::Xrun,
        StreamErrorKind::RealtimeDenied,
        StreamErrorKind::Other,
    ] {
        assert!(rig.session.backend().emit_error(Direction::Input, kind));
        rig.tick(0.0);
        assert_eq!(rig.session.state(), LiveState::Running, "{kind:?}");
    }
}

#[test]
fn denied_permission_never_reaches_running() {
    // 開くときの拒否。
    let mut rig = Rig::new(1.0);
    let mut events = rig.session.take_event_receiver().expect("1 回目");
    rig.session.backend().fail_open(LiveError::PermissionDenied);
    assert_eq!(
        rig.session.start(&config()),
        Err(LiveError::PermissionDenied)
    );
    assert_eq!(rig.session.state(), LiveState::Stopped);
    assert_eq!(
        rig.session.cause(),
        Some(&Cause::StartFailed(LiveError::PermissionDenied))
    );
    assert!(events.drain().iter().all(|c| c.state != LiveState::Running));

    // 開始するときの拒否。
    let mut rig = Rig::new(1.0);
    rig.session
        .backend()
        .fail_start(Some(LiveError::PermissionDenied));
    rig.session.start(&config()).expect("開ける");
    assert_eq!(rig.poll_after(TICK), LiveState::Stopped);
    assert_eq!(
        rig.session.cause(),
        Some(&Cause::StartFailed(LiveError::PermissionDenied))
    );

    // 起動の途中に backend が報告する拒否。
    let mut rig = Rig::new(1.0);
    rig.session.start(&config()).expect("開ける");
    assert!(
        rig.session
            .backend()
            .emit_error(Direction::Input, StreamErrorKind::PermissionDenied)
    );
    assert_eq!(rig.poll_after(TICK), LiveState::Faulted);
    assert!(matches!(
        rig.session.cause(),
        Some(Cause::Device {
            kind: StreamErrorKind::PermissionDenied,
            ..
        })
    ));
}

#[test]
fn twenty_stop_start_cycles_go_through_every_state() {
    let mut rig = Rig::new(1.0);
    let mut events = rig.session.take_event_receiver().expect("1 回目");
    for cycle in 0..20 {
        rig.start();
        rig.session.unmute().expect("Running");
        rig.tick(0.5);
        rig.session.stop().expect("停止");
        let states: Vec<LiveState> = events.drain().into_iter().map(|c| c.state).collect();
        assert_eq!(
            states,
            [
                LiveState::Starting,
                LiveState::Running,
                LiveState::Stopping,
                LiveState::Stopped
            ],
            "{cycle}"
        );
    }
}

/// 事象を待つ。上限は失敗を打ち切るためだけのもので、合否の基準ではない。
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "{what} が起きない");
        std::thread::yield_now();
    }
}

#[test]
fn twenty_stop_start_cycles_with_a_real_worker_thread() {
    let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
    let mut session = LiveSession::new(FakeBackend::new(devices()), ThreadRunner, factory);
    for cycle in 0..20 {
        session.start(&config()).expect("開始");
        // 時刻を進めないので、負荷で遅い runner でも無進捗にならない。
        wait_until("Running", || {
            session.backend().feed_input(InputSamples::F32(&[0.1; 64]));
            let before = session.metrics().blocks;
            if session.metrics().input_depth > 512 {
                wait_until("block の処理", || session.metrics().blocks > before);
            }
            session.poll(Duration::ZERO) == LiveState::Running
        });
        let mut buffer = [0.0_f32; 128];
        assert!(
            session
                .backend()
                .drain_output(OutputSamples::F32(&mut buffer)),
            "{cycle}"
        );
        session.stop().expect("停止");
        assert_eq!(session.state(), LiveState::Stopped, "{cycle}");
    }
}

#[test]
fn a_gap_without_callbacks_stops_muted_and_does_not_resume() {
    // スリープ復帰の 1 つの形: 制御側の時刻に停止の分が含まれ、callback より先に周回する。
    let mut rig = Rig::new(1.0);
    rig.start();
    rig.session.unmute().expect("Running");
    rig.tick(0.5);
    assert_eq!(rig.poll_after(Duration::from_secs(600)), LiveState::Faulted);
    assert_eq!(rig.session.cause(), Some(&Cause::NoOutputProgress));
    assert!(rig.session.is_muted());
    for _ in 0..100 {
        assert!(rig.tick(0.5).iter().all(|frame| *frame == [0.0, 0.0]));
        assert_eq!(rig.session.state(), LiveState::Faulted);
    }
}
