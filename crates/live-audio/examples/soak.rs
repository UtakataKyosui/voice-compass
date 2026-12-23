//! 長時間の実行。停止の有無、warm-up の後のドロップアウト、5 分からの RSS の増加を判定し、
//! CPU、queue 深さ、headroom も報告する。手順は `docs/benchmarks/soak.md`。
//!
//! `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio \
//!  --example soak -- <入力id> <出力id> [分] [warm-up 秒]`
//!
//! 機器がない環境では `-- --fake [分] [warm-up 秒]`。fake の機器を実時間の間隔で動かし、
//! 本物の worker の thread と HRTF を通す。実機の合否には使えない。
//!
//! 既定は 60 分、warm-up 60 秒（ドロップアウトを数え始める時点）。不合格なら終了コード 1。
//! 60 分に満たない実行は、失敗がなければ「未判定」で終了コード 0。クラッシュは終了コードと
//! OS の記録で確かめる。

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::resource::{
    Environment, Judgement, ResourceSummary, Sample, SoakResult, Usage, read_usage,
};
use live_audio::{
    AudioBackend, CpalBackend, Direction, InputSamples, LiveSession, LiveState, OutputSamples,
    PipelineConfig, SampleType, ThreadRunner, hrtf_factory,
};
use spatial_dsp::steam_audio::SteamAudioProcessor;

/// 制御の周回の間隔。fake の機器は、この間隔で 1 回分の callback を呼ぶ。
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// fake の 1 回の callback の frames。[`POLL_INTERVAL`] の分。
const FAKE_CALLBACK: usize = 480;
/// 使用量を読む間隔。
const SAMPLE_INTERVAL: Duration = Duration::from_secs(5);
/// 経過を表示する間隔。
const REPORT_INTERVAL: Duration = Duration::from_secs(60);

type Session<B> = LiveSession<B, ThreadRunner, SteamAudioProcessor>;

struct Run {
    config: PipelineConfig,
    duration: Duration,
    warm_up: Duration,
}

/// `ps` の起動で制御の周回が遅れないように、別の thread で読む。
fn usage_sampler() -> Receiver<Result<Usage, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        while tx.send(read_usage()).is_ok() {
            std::thread::sleep(SAMPLE_INTERVAL);
        }
    });
    rx
}

/// `drive` は周回ごとに呼ぶ。fake の機器の callback を進めるのに使う。
fn run<B: AudioBackend>(
    mut session: Session<B>,
    run: &Run,
    mut drive: impl FnMut(&Session<B>, u32),
) -> Result<(), Box<dyn std::error::Error>> {
    let usage = usage_sampler();
    session.start(&run.config)?;
    let started = Instant::now();
    let mut unmuted = false;
    let mut samples = Vec::new();
    let mut warm_up_sample = None;
    let mut next_report = REPORT_INTERVAL;
    let mut tick = 0_u32;
    while started.elapsed() < run.duration {
        drive(&session, tick);
        match session.poll(started.elapsed()) {
            LiveState::Running if !unmuted => {
                session.unmute()?;
                unmuted = true;
            }
            LiveState::Faulted | LiveState::Stopped => break,
            _ => {}
        }
        // ドロップアウトは warm-up の時点から終了の時点までを数えるので、観測値はその場で取る。
        // この周回は fake の機器の callback も動かすので、`ps` は別の thread で待つ。
        if warm_up_sample.is_none() && started.elapsed() >= run.warm_up {
            warm_up_sample = Some((
                started.elapsed(),
                session.metrics(),
                std::thread::spawn(read_usage),
            ));
        }
        if let Ok(read) = usage.try_recv() {
            samples.push(Sample {
                elapsed: started.elapsed(),
                usage: read?,
                metrics: session.metrics(),
            });
        }
        if started.elapsed() >= next_report {
            println!("{:?}: {:?}", started.elapsed(), samples.last());
            next_report += REPORT_INTERVAL;
        }
        tick = tick.saturating_add(1);
        // 遅れを持ち越さないように、開始からの予定の時刻まで待つ。
        std::thread::sleep((POLL_INTERVAL * tick).saturating_sub(started.elapsed()));
    }
    // `ps` を待つ間の分を数えないように、終了の時点の観測値も読む前に取る。
    let (elapsed, metrics) = (started.elapsed(), session.metrics());
    samples.push(Sample {
        elapsed,
        metrics,
        usage: read_usage()?,
    });
    if let Some((elapsed, metrics, usage)) = warm_up_sample {
        samples.push(Sample {
            elapsed,
            metrics,
            usage: usage
                .join()
                .map_err(|_| "ps を読む thread が失敗しました")??,
        });
        // 使用量が届く前に周回の中で読んだ sample があるので、時刻の順に戻す。
        samples.sort_by_key(|s| s.elapsed);
    }
    let state = session.state();
    let cause = session.cause().cloned();
    session.stop()?;

    let result = SoakResult {
        elapsed: started.elapsed(),
        state,
        dropout_warm_up: run.warm_up,
        samples,
    };
    let environment = Environment::collect(
        run.config.input_device.as_deref().unwrap_or("既定"),
        run.config.output_device.as_deref().unwrap_or("既定"),
    );
    println!("停止の原因: {cause:?}");
    println!("{}", result.to_markdown());
    // 早く停止すると warm-up の後の読み取りがないことがある。判定は上に出ている。
    if let Some(summary) = ResourceSummary::after(&result.samples, run.warm_up) {
        println!(
            "{}",
            summary.to_markdown(&environment, run.config.block.frames())
        );
    }
    match result.judge() {
        Judgement::Pass | Judgement::NotJudged => Ok(()),
        Judgement::Fail(failures) => Err(format!("不合格: {failures:?}").into()),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let input = args
        .next()
        .ok_or("入力デバイスの id か --fake を指定してください")?;
    let fake = input == "--fake";
    let (input, output) = if fake {
        ("fake-mic".to_owned(), "fake-phones".to_owned())
    } else {
        let output = args.next().ok_or("出力デバイスの id を指定してください")?;
        (input, output)
    };
    let minutes: u64 = args.next().map_or(Ok(60), |v| v.parse())?;
    let warm_up = Duration::from_secs(args.next().map_or(Ok(60), |v| v.parse())?);
    let settings = Run {
        config: PipelineConfig {
            input_device: Some(input.clone()),
            output_device: Some(output.clone()),
            ..PipelineConfig::default()
        },
        duration: Duration::from_secs(minutes * 60),
        warm_up,
    };

    if !fake {
        let session = LiveSession::new(CpalBackend, ThreadRunner, hrtf_factory());
        return run(session, &settings, |_, _| {});
    }
    let backend = FakeBackend::new(vec![
        device(
            &input,
            Direction::Input,
            vec![range_48k(1, SampleType::F32)],
        ),
        device(
            &output,
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ]);
    let session = LiveSession::new(backend, ThreadRunner, hrtf_factory());
    // 1kHz の正弦波。
    let signal: Vec<f32> = (0..48_000_u16)
        .map(|n| 0.3 * (std::f32::consts::TAU * f32::from(n % 48) / 48.0).sin())
        .collect();
    let mut played = [0.0_f32; 2 * FAKE_CALLBACK];
    run(session, &settings, |session, tick| {
        let start = usize::try_from(tick % 100).unwrap_or(0) * FAKE_CALLBACK;
        // stream を開始する前の呼び出しは何もしない。
        session
            .backend()
            .feed_input(InputSamples::F32(&signal[start..start + FAKE_CALLBACK]));
        session
            .backend()
            .drain_output(OutputSamples::F32(&mut played));
    })
}
