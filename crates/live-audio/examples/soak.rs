//! 長時間の実機試験。warm-up の後のドロップアウトと、停止の有無を報告する。
//! 手順は `docs/benchmarks/e03-live-latency.md`。
//!
//! `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio \
//!  --example soak -- <入力id> <出力id> [分] [warm-up 秒]`
//!
//! 既定は 60 分、warm-up 60 秒。合格（ドロップアウト 0、停止なし）でなければ終了コード 1。
//! クラッシュは終了コードと OS の記録で確かめる。

use std::time::{Duration, Instant};

use live_audio::measure::dropouts_between;
use live_audio::{CpalBackend, LiveSession, LiveState, PipelineConfig, ThreadRunner, hrtf_factory};

/// 制御の周回の間隔。
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// 経過を表示する間隔。
const REPORT_INTERVAL: Duration = Duration::from_secs(60);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or("入力デバイスの id を指定してください")?;
    let output = args.next().ok_or("出力デバイスの id を指定してください")?;
    let minutes: u64 = args.next().map_or(Ok(60), |v| v.parse())?;
    let warm_up = Duration::from_secs(args.next().map_or(Ok(60), |v| v.parse())?);

    let mut session = LiveSession::new(CpalBackend, ThreadRunner, hrtf_factory());
    session.start(&PipelineConfig {
        input_device: Some(input),
        output_device: Some(output),
        ..PipelineConfig::default()
    })?;
    let started = Instant::now();
    let end = Duration::from_secs(minutes * 60);
    let mut unmuted = false;
    let mut baseline = None;
    let mut next_report = REPORT_INTERVAL;
    while started.elapsed() < end {
        match session.poll(started.elapsed()) {
            LiveState::Running if !unmuted => {
                session.unmute()?;
                unmuted = true;
            }
            LiveState::Faulted | LiveState::Stopped => break,
            _ => {}
        }
        if baseline.is_none() && started.elapsed() >= warm_up {
            baseline = Some(session.metrics());
        }
        if started.elapsed() >= next_report {
            println!("{:?}: {:?}", started.elapsed(), session.metrics());
            next_report += REPORT_INTERVAL;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    let state = session.state();
    let cause = session.cause().cloned();
    let last = session.metrics();
    session.stop()?;

    let dropouts = baseline.map(|warm| dropouts_between(&warm, &last));
    println!("経過: {:?}", started.elapsed());
    println!("終了時の状態: {state:?} {cause:?}");
    println!("warm-up {warm_up:?} 後のドロップアウト: {dropouts:?}");
    println!("観測値: {last:?}");
    if state == LiveState::Running && dropouts == Some(0) {
        Ok(())
    } else {
        Err("合格の条件を満たしていません".into())
    }
}
