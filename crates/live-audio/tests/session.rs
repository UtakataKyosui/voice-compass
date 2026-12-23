//! 状態機械、Faulted、開始時ミュートと Unmute、出力の peak 制限（Issue #71）。仮想時間で行う。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{CALLBACK, Rig, TICK, config};
use live_audio::{Cause, GainDb, LiveError, LiveState, Settings, UNMUTE_START_GAIN};

const PEAK: f32 = 0.891_251;

fn silent([l, r]: [f32; 2]) -> bool {
    l == 0.0 && r == 0.0
}

fn states(receiver: &mut live_audio::EventReceiver) -> Vec<LiveState> {
    receiver.drain().into_iter().map(|c| c.state).collect()
}

#[test]
fn start_runs_through_starting_to_running_and_stop_returns_to_stopped() {
    let mut rig = Rig::new(1.0);
    let mut events = rig.session.take_event_receiver().expect("1 回目");
    assert!(rig.session.take_event_receiver().is_none());
    assert_eq!(rig.session.state(), LiveState::Stopped);
    rig.session.start(&config()).expect("開始");
    assert_eq!(rig.session.state(), LiveState::Starting);
    assert_eq!(rig.session.unmute(), Err(LiveError::InvalidState));
    assert_eq!(rig.session.start(&config()), Err(LiveError::InvalidState));
    for _ in 0..5 {
        rig.tick(0.0);
    }
    assert_eq!(rig.session.state(), LiveState::Running);
    rig.session.stop().expect("停止");
    assert_eq!(
        states(&mut events),
        [
            LiveState::Starting,
            LiveState::Running,
            LiveState::Stopping,
            LiveState::Stopped
        ]
    );
    assert!(!rig.runner.is_running(), "worker も止まる");
    assert_eq!(rig.session.reset(), Err(LiveError::InvalidState));
}

#[test]
fn output_is_silent_until_unmute_and_reaches_the_target_after_960_frames() {
    let mut rig = Rig::new(1.0);
    rig.start();
    assert!(rig.session.is_muted(), "開始直後はミュート");
    for _ in 0..10 {
        let played = rig.tick(0.5);
        assert!(played.iter().all(|f| silent(*f)), "Unmute まで無音");
    }
    rig.session.unmute().expect("Running");
    let mut played = Vec::new();
    for _ in 0..4 {
        played.extend(rig.tick(0.5));
    }
    let gain = |index: usize| played[index][0] / 0.5;
    assert!(
        (gain(0) - UNMUTE_START_GAIN).abs() < 1e-3,
        "-12dB から: {}",
        gain(0)
    );
    for index in 1..=960 {
        let step = gain(index) - gain(index - 1);
        assert!((-1e-4..2e-3).contains(&step), "{index}: 段差 {step}");
    }
    assert!(gain(959) < 1.0 - 1e-4, "960 frames より前は目標未満");
    assert!((gain(960) - 1.0).abs() < 1e-3, "960 frames で到達");
    assert!((gain(1_500) - 1.0).abs() < 1e-3);
    rig.session.mute();
    assert!(rig.tick(0.5).iter().all(|f| silent(*f)), "ミュートは即時");
    rig.session.unmute().expect("Running");
    let again = rig.tick(0.5);
    assert!(
        (again[0][0] / 0.5 - UNMUTE_START_GAIN).abs() < 1e-3,
        "ramp し直す"
    );
}

#[test]
fn the_ramp_is_relative_to_the_configured_gain() {
    let mut rig = Rig::new(1.0);
    rig.session
        .update_settings(Settings {
            // -6.0206dB は線形で 0.5。
            master_gain: GainDb::new(-6.020_6).expect("範囲内"),
            ..Settings::default()
        })
        .expect("有効");
    rig.start();
    for _ in 0..5 {
        rig.tick(0.5);
    }
    rig.session.unmute().expect("Running");
    let first = rig.tick(0.5);
    assert!((first[0][0] - 0.25 * UNMUTE_START_GAIN).abs() < 1e-3);
    let later = rig.tick(0.5);
    assert!(later.last().is_some_and(|f| (f[0] - 0.25).abs() < 1e-3));
}

#[test]
fn loud_dsp_output_never_exceeds_the_sample_peak_ceiling() {
    for value in [1.0, -1.0] {
        let mut rig = Rig::new(4.0);
        rig.start();
        rig.session.unmute().expect("Running");
        let mut peak = 0.0_f32;
        for _ in 0..20 {
            for [l, r] in rig.tick(value) {
                peak = peak.max(l.abs()).max(r.abs());
                assert!(l.abs() <= PEAK && r.abs() <= PEAK, "{l} {r}");
            }
        }
        assert!((peak - PEAK).abs() < 1e-6, "制限に達している: {peak}");
    }
}

/// 出力だけを回し、不足した callback の回数を数えながら、Faulted か `limit` 回まで進める。
fn drain_until_faulted(rig: &mut Rig, frames: usize, limit: usize) -> u64 {
    let start = rig.session.metrics().output_ring.underflow_events;
    for _ in 0..limit {
        rig.drain(frames);
        // worker と入力は進めるが、出力より少ない量にして進捗は保つ。
        rig.feed(0.0, 16);
        rig.runner.pump().expect("DSP");
        if rig.poll_after(Duration::from_millis(1)) == LiveState::Faulted {
            break;
        }
    }
    rig.session.metrics().output_ring.underflow_events - start
}

#[test]
fn ten_consecutive_underflows_mute_and_fault_with_the_cause() {
    let mut rig = Rig::new(1.0);
    rig.start();
    rig.session.unmute().expect("Running");
    let underflows = drain_until_faulted(&mut rig, CALLBACK, 100);
    assert_eq!(rig.session.state(), LiveState::Faulted);
    assert_eq!(rig.session.cause(), Some(&Cause::SustainedUnderflow));
    assert_eq!(underflows, 10, "10 回目で成立する");
    assert!(rig.session.is_muted());
    assert!(rig.drain(CALLBACK).is_none(), "stream は閉じている");
    assert!(!rig.runner.is_running());
}

#[test]
fn nine_underflows_followed_by_a_good_callback_do_not_fault() {
    let mut rig = Rig::new(1.0);
    rig.start();
    for _ in 0..3 {
        // ring を空にする。
        while rig.session.metrics().output_depth > 0 {
            rig.drain(64);
        }
        for _ in 0..9 {
            rig.drain(64);
        }
        // 1 回は足りる。
        rig.feed(0.0, 1_024);
        rig.runner.pump().expect("DSP");
        rig.drain(64);
        assert_eq!(rig.poll_after(TICK), LiveState::Running);
    }
}

#[test]
fn a_stopped_output_callback_faults_after_100_ms() {
    let mut rig = Rig::new(1.0);
    rig.start();
    assert_eq!(rig.poll_after(Duration::from_millis(1)), LiveState::Running);
    for _ in 0..98 {
        rig.feed(0.0, 16);
        rig.runner.pump().expect("DSP");
        assert_eq!(rig.poll_after(Duration::from_millis(1)), LiveState::Running);
    }
    assert_eq!(rig.poll_after(Duration::from_millis(1)), LiveState::Faulted);
    assert!(
        matches!(
            rig.session.cause(),
            Some(Cause::NoOutputProgress | Cause::NoDspProgress)
        ),
        "{:?}",
        rig.session.cause()
    );
}

#[test]
fn a_stopped_dsp_worker_faults_after_100_ms_even_without_underflows() {
    let mut rig = Rig::new(1.0);
    rig.start();
    rig.session.unmute().expect("Running");
    // worker は動かさず、出力は少しずつ読んで、ring が空になる前に 100ms が経つようにする。
    let mut elapsed = Duration::ZERO;
    while rig.session.state() == LiveState::Running {
        rig.drain(4);
        rig.poll_after(Duration::from_millis(5));
        elapsed += Duration::from_millis(5);
        assert!(elapsed <= Duration::from_millis(100), "100ms で止まる");
    }
    assert_eq!(elapsed, Duration::from_millis(100));
    assert_eq!(rig.session.cause(), Some(&Cause::NoDspProgress));
    assert!(rig.session.is_muted());
    assert_eq!(rig.session.metrics().output_ring.underflow_events, 0);
}

#[test]
fn input_overflow_that_persists_faults() {
    let mut rig = Rig::new(1.0);
    rig.start();
    // worker が止まり、入力だけが届く。poll の前に 10 回あふれる。
    for _ in 0..30 {
        rig.feed(0.0, CALLBACK);
    }
    assert_eq!(rig.poll_after(Duration::from_millis(1)), LiveState::Faulted);
    assert_eq!(rig.session.cause(), Some(&Cause::SustainedOverflow));
}

#[test]
fn faulted_needs_an_explicit_reset_and_never_restarts_by_itself() {
    let mut rig = Rig::new(1.0);
    rig.start();
    drain_until_faulted(&mut rig, CALLBACK, 100);
    rig.session.stop().expect("Faulted では何もしない");
    assert_eq!(rig.session.state(), LiveState::Faulted);
    assert_eq!(rig.session.start(&config()), Err(LiveError::InvalidState));
    for _ in 0..100 {
        rig.poll_after(TICK);
    }
    assert_eq!(rig.session.state(), LiveState::Faulted);
    rig.session.reset().expect("確認して戻す");
    assert_eq!(rig.session.state(), LiveState::Stopped);
    assert!(
        rig.session.backend().output_spec().is_none(),
        "自動で開かない"
    );
    rig.start();
    assert!(rig.session.is_muted(), "開始し直してもミュート");
    assert_eq!(rig.session.cause(), None);
}

#[test]
fn a_failed_open_returns_to_stopped_with_the_cause() {
    let mut rig = Rig::new(1.0);
    rig.session.backend().fail_open(LiveError::DeviceBusy);
    assert_eq!(rig.session.start(&config()), Err(LiveError::DeviceBusy));
    assert_eq!(rig.session.state(), LiveState::Stopped);
    assert_eq!(
        rig.session.cause(),
        Some(&Cause::StartFailed(LiveError::DeviceBusy))
    );
}

#[test]
fn a_dsp_failure_before_the_prefill_stops_the_start_with_the_cause() {
    // 起動前の蓄積は 512 frames（2 block）。最初の block と、次の block で失敗させる。
    for healthy in [0, 1] {
        let healthy_blocks = Arc::new(AtomicUsize::new(healthy));
        let mut rig = Rig::with_healthy_blocks(1.0, Arc::clone(&healthy_blocks));
        let mut events = rig.session.take_event_receiver().expect("1 回目");
        rig.session.start(&config()).expect("開始");
        assert_eq!(rig.poll_after(TICK), LiveState::Starting);
        assert!(rig.feed(0.5, CALLBACK * 2), "入力は始まっている");
        rig.runner.pump().expect_err("DSP が失敗する");

        assert_eq!(rig.poll_after(TICK), LiveState::Stopped, "{healthy}");
        assert_eq!(rig.session.cause(), Some(&Cause::DspFailed));
        assert_eq!(
            events
                .drain()
                .last()
                .and_then(|change| change.cause.clone()),
            Some(Cause::DspFailed)
        );
        assert!(rig.session.is_muted());
        assert!(rig.drain(CALLBACK).is_none(), "再生しない");
        assert!(rig.session.backend().input_spec().is_none(), "入力を閉じる");
        assert!(
            rig.session.backend().output_spec().is_none(),
            "出力を閉じる"
        );
        assert!(!rig.runner.is_running(), "worker も止まる");

        // reset なしで開始し直せる。
        healthy_blocks.store(usize::MAX, Ordering::Relaxed);
        rig.start();
        assert!(rig.session.is_muted(), "開始し直してもミュート");
        assert_eq!(rig.session.cause(), None);
    }
}
