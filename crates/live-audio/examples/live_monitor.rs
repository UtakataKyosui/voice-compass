//! マイク → HRTF → ヘッドホンを実機で動かす。有線ヘッドホンを使い、OS の音量を下げて始める。
//!
//! `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio \
//!  --example live_monitor -- [秒数] [方位deg] [unmute]`
//!
//! 開始直後はミュート。`unmute` を指定したときだけ、Running になった後に -12dB から音を出す。

use std::time::{Duration, Instant};

use live_audio::{
    CpalBackend, LiveSession, LiveState, PipelineConfig, Settings, ThreadRunner, hrtf_factory,
};

/// 制御の周回の間隔。
const POLL_INTERVAL: Duration = Duration::from_millis(20);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let seconds: u64 = args.next().map_or(Ok(10), |v| v.parse())?;
    let azimuth_deg: f32 = args.next().map_or(Ok(90.0), |v| v.parse())?;
    let unmute = args.next().as_deref() == Some("unmute");

    let mut session = LiveSession::new(CpalBackend, ThreadRunner, hrtf_factory());
    let mut settings = Settings::default();
    settings.position.azimuth_deg = azimuth_deg;
    session.update_settings(settings)?;
    session.start(&PipelineConfig::default())?;

    let started = Instant::now();
    let mut previous = LiveState::Stopped;
    while started.elapsed() < Duration::from_secs(seconds) {
        let state = session.poll(started.elapsed());
        if state != previous {
            println!("状態: {state:?} {:?}", session.cause());
            if state == LiveState::Running && unmute {
                session.unmute()?;
            }
            previous = state;
        }
        if matches!(state, LiveState::Stopped | LiveState::Faulted) {
            break;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    session.stop()?;
    println!("状態: {:?} {:?}", session.state(), session.cause());
    println!("観測値: {:?}", session.metrics());
    Ok(())
}
