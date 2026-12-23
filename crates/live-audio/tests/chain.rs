//! ライブ経路の DSP worker が共通 DSP chain を使うこと（Issue #74）。
//!
//! worker の出力を、同じ入力を [`effects::Chain`] に直接通した結果と比べる。chain への入力は、
//! worker と同じ [`InputStage`] を同じ順で動かして作る（リサンプリングは決定的である）。

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use audio_core::{AudioError, AudioProcessor, FlushResult, Params, SAMPLE_PEAK_CEILING, Timing};
use effects::{Chain, ChainSettings, LOOKAHEAD_FRAMES};
use live_audio::convert::DeviceSample;
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    BlockSize, Direction, EqSettings, FrameConsumer, FrameProducer, GainDb, InputSamples,
    InputStage, OutputSamples, Pipeline, PipelineConfig, ProcessorFactory, RING_CAPACITY_FRAMES,
    ReverbWet, SampleType, Settings, SettingsSender, WorkerLaunch, WorkerStatus, frame_ring,
    settings_queue,
};

const BLOCK: usize = 256;
/// 設定を送る block（0 始まり）。適用はその次の block から。
const SEND_DURING: usize = 6;
const ROUNDS: usize = 24;

fn capacity() -> NonZeroUsize {
    NonZeroUsize::new(RING_CAPACITY_FRAMES).expect("0 でない")
}

/// limiter が働く大きさの、周期の合わない 2 つの正弦波。
fn signal(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| {
            let t = f32::from(u16::try_from(n).expect("65536 未満"));
            0.6 * (t * 0.013).sin() + 0.35 * (t * 0.29).sin()
        })
        .collect()
}

fn loud_settings() -> Settings {
    Settings {
        position: Params {
            azimuth_deg: 30.0,
            elevation_deg: 0.0,
            distance_m: 1.0,
        },
        input_gain: GainDb::UNITY,
        eq: EqSettings::new(6.0, -3.0).expect("範囲内"),
        master_gain: GainDb::UNITY,
    }
}

fn changed_settings() -> Settings {
    Settings {
        input_gain: GainDb::new(-3.0).expect("範囲内"),
        eq: EqSettings::new(-6.0, 6.0).expect("範囲内"),
        master_gain: GainDb::new(-12.0).expect("範囲内"),
        ..loud_settings()
    }
}

type Sender = Arc<Mutex<Option<(SettingsSender, Settings)>>>;

/// [`PanProcessor`] に、block の処理中に snapshot を送る動きを足した HRTF の代わり。
struct SendsDuringBlock {
    inner: PanProcessor,
    blocks: usize,
    send: Sender,
}

impl AudioProcessor for SendsDuringBlock {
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
        if self.blocks == SEND_DURING
            && let Some((sender, settings)) = self.send.lock().expect("送り手").as_mut()
        {
            sender.send(*settings).expect("有効");
        }
        self.blocks += 1;
        self.inner.process(mono, left, right, params)
    }

    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError> {
        self.inner.flush(left, right)
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        self.inner.reset()
    }
}

/// worker に `rounds` 回 1 block 分の入力を与え、出力側の ring の値（出力 callback の前）を返す。
/// `update` があれば、[`SEND_DURING`] 番目の block の処理中に送る。
fn run_worker(
    initial: Settings,
    reverb: ReverbWet,
    update: Option<Settings>,
    input: &[f32],
) -> Vec<[f32; 2]> {
    let (sender, updates) = settings_queue();
    let send: Sender = Arc::new(Mutex::new(update.map(|settings| (sender, settings))));
    let (mut input_tx, input_rx, _) = frame_ring(capacity());
    let (output_tx, mut output_rx, output_ring) = frame_ring::<[f32; 2]>(capacity());
    let mut worker = WorkerLaunch {
        factory: Arc::new(move || SendsDuringBlock {
            inner: PanProcessor::default(),
            blocks: 0,
            send: Arc::clone(&send),
        }),
        input: input_rx,
        output: output_tx,
        block: BlockSize::Frames256,
        settings: initial,
        reverb,
        updates,
        status: Arc::new(WorkerStatus::default()),
    }
    .build()
    .expect("準備できる");
    let mut played = Vec::new();
    for chunk in input.as_chunks::<BLOCK>().0 {
        input_tx.push(chunk.iter().copied());
        worker.run_available().expect("DSP");
        let depth = output_ring.depth();
        output_rx.pop_or_silence(depth, |frame| played.push(frame));
    }
    played
}

/// worker が chain に渡すはずの mono。出力の ring の深さも worker と同じにする。
fn resampled(input: &[f32]) -> Vec<f32> {
    let (mut input_tx, input_rx, _): (FrameProducer<f32>, FrameConsumer<f32>, _) =
        frame_ring(capacity());
    let mut stage = InputStage::new(input_rx, BlockSize::Frames256).expect("作れる");
    let mut mono = Vec::new();
    for chunk in input.as_chunks::<BLOCK>().0 {
        input_tx.push(chunk.iter().copied());
        let mut depth = 0;
        while let Some(block) = stage.next_block(depth).expect("リサンプル") {
            mono.extend(block.iter().map(|&v| v.to_internal()));
            depth += BLOCK;
        }
    }
    mono
}

/// ファイル変換と同じ [`Chain`] に直接通す。`change_at` 番目の block の先頭で設定を替える。
fn offline(
    initial: Settings,
    reverb: ReverbWet,
    change_at: Option<(usize, Settings)>,
    mono: &[f32],
    block: usize,
) -> Vec<[f32; 2]> {
    let mut chain = Chain::new(
        Box::new(PanProcessor::default()),
        ChainSettings {
            input_gain: initial.input_gain,
            eq: initial.eq,
            reverb,
            master_gain: initial.master_gain,
        },
    );
    chain.prepare(48_000, block).expect("prepare");
    let (mut left, mut right) = (vec![0.0; block], vec![0.0; block]);
    let mut out = Vec::new();
    for (index, chunk) in mono.chunks(block).enumerate() {
        if let Some((at, settings)) = change_at
            && at == index
        {
            chain.set_eq(settings.eq).expect("範囲内");
            chain.set_input_gain(settings.input_gain);
            chain.set_master_gain(settings.master_gain);
        }
        let mut padded = chunk.to_vec();
        padded.resize(block, 0.0);
        chain
            .process(&padded, &mut left, &mut right, &initial.position)
            .expect("process");
        out.extend(
            left.iter()
                .zip(&right)
                .take(chunk.len())
                .map(|(&l, &r)| [l, r]),
        );
    }
    out
}

fn largest_difference(a: &[[f32; 2]], b: &[[f32; 2]]) -> f32 {
    assert_eq!(a.len(), b.len(), "長さが同じ");
    a.iter()
        .zip(b)
        .flat_map(|(a, b)| [(a[0] - b[0]).abs(), (a[1] - b[1]).abs()])
        .fold(0.0, f32::max)
}

#[test]
fn the_live_worker_and_the_offline_chain_produce_the_same_output() {
    let input = signal(ROUNDS * BLOCK);
    let mono = resampled(&input);
    assert!(mono.len() >= (ROUNDS - 2) * BLOCK, "{}", mono.len());
    let reverb = ReverbWet::new(0.1).expect("範囲内");
    let settings = Settings {
        input_gain: GainDb::new(-1.0).expect("範囲内"),
        master_gain: GainDb::new(-2.0).expect("範囲内"),
        ..loud_settings()
    };
    let live = run_worker(settings, reverb, None, &input);
    // offline の renderer の block 長（1024）と live の 256 で、同じ結果になる。
    for block in [BLOCK, 1_024] {
        let file = offline(settings, reverb, None, &mono, block);
        let difference = largest_difference(&live, &file);
        assert!(difference <= 1e-6, "block {block}: {difference}");
    }
    let peak = live.iter().flatten().fold(0.0_f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.85, "limiter が働く大きさで比べる: {peak}");
}

#[test]
fn eq_and_gains_change_together_at_the_next_block_boundary() {
    let input = signal(ROUNDS * BLOCK);
    let mono = resampled(&input);
    let live = run_worker(
        loud_settings(),
        ReverbWet::OFF,
        Some(changed_settings()),
        &input,
    );
    let expected = offline(
        loud_settings(),
        ReverbWet::OFF,
        Some((SEND_DURING + 1, changed_settings())),
        &mono,
        BLOCK,
    );
    let difference = largest_difference(&live, &expected);
    assert!(difference <= 1e-6, "{difference}");
    // 1 block 遅い適用や、適用しない場合とは区別できる。
    for change_at in [Some((SEND_DURING + 2, changed_settings())), None] {
        let other = offline(loud_settings(), ReverbWet::OFF, change_at, &mono, BLOCK);
        assert!(largest_difference(&live, &other) > 1e-3, "{change_at:?}");
    }
}

#[test]
fn the_worker_output_is_already_limited_and_delayed_by_the_lookahead() {
    // 出力 callback の前の値が制限済みなので、録音はここから分岐できる（E-06）。
    let input = vec![1.0_f32; ROUNDS * BLOCK];
    let played = run_worker(
        Settings {
            eq: EqSettings::new(6.0, 6.0).expect("範囲内"),
            ..Settings::default()
        },
        ReverbWet::OFF,
        None,
        &input,
    );
    assert!(
        played[..LOOKAHEAD_FRAMES]
            .iter()
            .all(|[l, r]| *l == 0.0 && *r == 0.0),
        "limiter の先読みの分は無音"
    );
    let peak = played.iter().flatten().fold(0.0_f32, |m, v| m.max(v.abs()));
    assert!(peak <= SAMPLE_PEAK_CEILING, "{peak}");
    assert!(peak > SAMPLE_PEAK_CEILING - 1e-3, "{peak}");
}

#[test]
fn the_configured_reverb_reaches_the_live_output() {
    // 入力を止めた後にも音が残るのは、reverb を有効にしたときだけ。
    let tail_energy = |reverb: ReverbWet| {
        let backend = FakeBackend::new(vec![
            device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
            device(
                "phones",
                Direction::Output,
                vec![range_48k(2, SampleType::F32)],
            ),
        ]);
        let runner = ManualRunner::default();
        let factory: ProcessorFactory<PanProcessor> = Arc::new(PanProcessor::default);
        let mut pipeline = Pipeline::open(
            &backend,
            &PipelineConfig {
                input_device: Some("mic".to_owned()),
                output_device: Some("phones".to_owned()),
                reverb,
                ..PipelineConfig::default()
            },
            &mut runner.clone(),
            factory,
            Settings::default(),
            |ring| ring,
        )
        .expect("開ける");
        pipeline.advance().expect("入力を始める");
        let mut energy = 0.0_f32;
        for round in 0..60 {
            let value = if round < 20 { 0.5 } else { 0.0 };
            assert!(backend.feed_input(InputSamples::F32(&[value; BLOCK])));
            runner.pump().expect("DSP");
            pipeline.advance().expect("進む");
            let mut buffer = [0.0_f32; 2 * BLOCK];
            if backend.drain_output(OutputSamples::F32(&mut buffer)) && round >= 30 {
                energy += buffer.iter().map(|v| v * v).sum::<f32>();
            }
        }
        energy
    };
    let dry = tail_energy(ReverbWet::OFF);
    let wet = tail_energy(ReverbWet::new(0.15).expect("範囲内"));
    assert!(dry < 1e-9, "{dry}");
    assert!(wet > 1e-4, "{wet}");
}
