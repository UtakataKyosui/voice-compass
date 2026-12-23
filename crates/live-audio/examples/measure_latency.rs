//! loopback で E2E 遅延を測り、Markdown の報告を出す。手順は `docs/benchmarks/e03-live-latency.md`。
//!
//! `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio \
//!  --example measure_latency -- <入力id> <出力id> [回数] [しきい値]`
//!
//! デバイスの id は `list_devices` で調べる。block 128、256、512 を順に測る。出力を入力へ
//! ケーブルで戻し、ヘッドホンは外す（クリックが繰り返し鳴る）。

use std::process::Command;
use std::time::{Duration, Instant};

use live_audio::measure::{
    LatencyReport, LatencyRun, LatencyStats, ProbeBackend, REQUIRED_MEASUREMENTS, Range,
};
use live_audio::{
    BlockSize, CpalBackend, InputChannel, LiveSession, LiveState, PipelineConfig, ThreadRunner,
    hrtf_factory,
};

/// 制御の周回の間隔。
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// 測定が 1 件も増えないときに打ち切るまでの時間。
const GIVE_UP_AFTER: Duration = Duration::from_secs(30);

fn os_version() -> String {
    Command::new("uname").arg("-sr").output().map_or_else(
        |_| std::env::consts::OS.to_owned(),
        |out| String::from_utf8_lossy(&out.stdout).trim().to_owned(),
    )
}

fn measure(
    config: &PipelineConfig,
    measurements: usize,
    threshold: f32,
) -> Result<LatencyRun, Box<dyn std::error::Error>> {
    let (backend, mut probe) = ProbeBackend::new(CpalBackend, InputChannel::default(), threshold);
    let mut session = LiveSession::new(backend, ThreadRunner, hrtf_factory());
    session.start(config)?;
    let mut frames = Vec::new();
    let (mut input_depth, mut output_depth, mut correction) = (None, None, None);
    let started = Instant::now();
    let mut last_progress = Instant::now();
    let mut unmuted = false;
    while frames.len() < measurements && last_progress.elapsed() < GIVE_UP_AFTER {
        match session.poll(started.elapsed()) {
            LiveState::Running if !unmuted => {
                session.unmute()?;
                unmuted = true;
                last_progress = Instant::now();
            }
            LiveState::Faulted | LiveState::Stopped => {
                return Err(format!("停止しました: {:?}", session.cause()).into());
            }
            _ => {}
        }
        let before = frames.len();
        probe.drain_into(&mut frames);
        if frames.len() > before {
            last_progress = Instant::now();
            let metrics = session.metrics();
            let depth = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
            input_depth = Some(Range::including(input_depth, depth(metrics.input_depth)));
            output_depth = Some(Range::including(output_depth, depth(metrics.output_depth)));
            correction = Some(Range::including(correction, metrics.correction_ppm));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    session.stop()?;
    let metrics = session.metrics();
    Ok(LatencyRun {
        block_frames: config.block.frames(),
        stats: LatencyStats::from_frames(&frames),
        misses: probe.misses(),
        input_depth: input_depth.unwrap_or_default(),
        output_depth: output_depth.unwrap_or_default(),
        correction_ppm: correction.unwrap_or_default(),
        input_ring: metrics.input_ring,
        output_ring: metrics.output_ring,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or("入力デバイスの id を指定してください")?;
    let output = args.next().ok_or("出力デバイスの id を指定してください")?;
    let measurements: usize = args
        .next()
        .map_or(Ok(REQUIRED_MEASUREMENTS), |v| v.parse())?;
    let threshold: f32 = args.next().map_or(Ok(0.05), |v| v.parse())?;

    let mut runs = Vec::new();
    for block in [
        BlockSize::Frames128,
        BlockSize::Frames256,
        BlockSize::Frames512,
    ] {
        let config = PipelineConfig {
            input_device: Some(input.clone()),
            output_device: Some(output.clone()),
            block,
            ..PipelineConfig::default()
        };
        eprintln!("block {} を測定しています", block.frames());
        runs.push(measure(&config, measurements, threshold)?);
    }
    let report = LatencyReport {
        input_device: input,
        output_device: output,
        os: os_version(),
        runs,
    };
    print!("{}", report.to_markdown());
    Ok(())
}
