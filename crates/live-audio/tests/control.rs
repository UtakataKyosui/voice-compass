//! 位置と音量の一括 snapshot（Issue #67）。仮想時間で DSP worker まで通して確かめる。

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushResult, Params, Timing};
use live_audio::fake::{FakeBackend, ManualRunner, PanProcessor, device, range_48k};
use live_audio::{
    BlockSize, Delivery, Direction, EqSettings, GainDb, InputSamples, OutputSamples, Pipeline,
    PipelineConfig, ProcessorFactory, RING_CAPACITY_FRAMES, ReverbWet, SampleType, Settings,
    WorkerLaunch, WorkerStatus, frame_ring, settings_queue,
};

use effects::LOOKAHEAD_FRAMES;

fn settings(azimuth_deg: f32, gain: f32) -> Settings {
    Settings {
        position: Params {
            azimuth_deg,
            elevation_deg: 0.0,
            distance_m: 1.0,
        },
        master_gain: GainDb::new(20.0 * gain.log10()).expect("-60〜0dB"),
        ..Settings::default()
    }
}

type Heads = Arc<Mutex<Vec<f32>>>;
type OnBlock = Arc<Mutex<Option<Box<dyn FnMut(usize) + Send>>>>;

/// block ごとの方位を記録し、block の途中の出来事を起こせる processor。
struct Probe {
    inner: PanProcessor,
    azimuths: Heads,
    on_block: OnBlock,
}

impl AudioProcessor for Probe {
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
        let index = {
            let mut azimuths = self.azimuths.lock().expect("記録");
            azimuths.push(params.azimuth_deg);
            azimuths.len() - 1
        };
        if let Some(hook) = self.on_block.lock().expect("hook").as_mut() {
            hook(index);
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

struct Rig {
    backend: FakeBackend,
    runner: ManualRunner,
    pipeline: Pipeline,
    azimuths: Heads,
    /// 出力した stereo frame。
    played: Vec<[f32; 2]>,
}

fn rig(initial: Settings) -> Rig {
    let backend = FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device(
            "phones",
            Direction::Output,
            vec![range_48k(2, SampleType::F32)],
        ),
    ]);
    let runner = ManualRunner::default();
    let azimuths = Heads::default();
    let log = Arc::clone(&azimuths);
    let factory: ProcessorFactory<Probe> = Arc::new(move || Probe {
        inner: PanProcessor::default(),
        azimuths: Arc::clone(&log),
        on_block: OnBlock::default(),
    });
    let mut pipeline = Pipeline::open(
        &backend,
        &PipelineConfig {
            input_device: Some("mic".to_owned()),
            output_device: Some("phones".to_owned()),
            ..PipelineConfig::default()
        },
        &mut runner.clone(),
        factory,
        initial,
        |ring| ring,
    )
    .expect("開ける");
    pipeline.advance().expect("入力を始める");
    Rig {
        backend,
        runner,
        pipeline,
        azimuths,
        played: Vec::new(),
    }
}

impl Rig {
    /// 定数 0.5 を `frames` 入れ、worker を進め、同じ長さを再生する。
    fn run(&mut self, frames: usize) {
        assert!(
            self.backend
                .feed_input(InputSamples::F32(&vec![0.5; frames])),
            "入力は開始している"
        );
        self.runner.pump().expect("DSP");
        self.pipeline.advance().expect("進む");
        let mut buffer = vec![0.0_f32; frames * 2];
        if self.backend.drain_output(OutputSamples::F32(&mut buffer)) {
            self.played.extend_from_slice(buffer.as_chunks::<2>().0);
        }
    }

    fn version(&self) -> u64 {
        self.pipeline.worker_status().applied_version()
    }
}

#[test]
fn azimuth_and_gain_move_together_and_never_mix_old_and_new() {
    let mut rig = rig(settings(-45.0, 1.0));
    for _ in 0..20 {
        rig.run(256);
    }
    rig.pipeline
        .update_settings(settings(45.0, 0.5))
        .expect("有効");
    let from = rig.azimuths.lock().expect("記録").len();
    let played_from = rig.played.len();
    for _ in 0..20 {
        rig.run(256);
    }
    let azimuths = rig.azimuths.lock().expect("記録")[from..].to_vec();
    // chain の limiter は出力を 240 frames 遅らせるので、block の先頭もその分だけ後ろになる。
    let played = &rig.played[played_from + LOOKAHEAD_FRAMES..];
    assert_eq!(azimuths[0].to_bits(), (-45.0_f32).to_bits(), "始点");
    assert_eq!(
        azimuths.last().map(|a| a.to_bits()),
        Some(45.0_f32.to_bits()),
        "目標"
    );
    // PanProcessor の出力は (左, 右) = 入力 × (1 - pan+, 1 + pan-) × gain。
    // 大きい方の ch が gain を表すので、block の先頭の gain と方位の進み具合が一致する。
    let mut compared = 0;
    for head in played.as_chunks::<256>().0.iter().map(|block| block[0]) {
        let gain = head[0].max(head[1]) / 0.5;
        let pan_scale_left = head[0] / head[0].max(head[1]);
        let pan_scale_right = head[1] / head[0].max(head[1]);
        // pan = 左が小さければ正、右が小さければ負。
        let pan = (1.0 - pan_scale_left) - (1.0 - pan_scale_right);
        let position_progress = (pan * 90.0 + 45.0) / 90.0;
        let gain_progress = (1.0 - gain) / 0.5;
        // chain のゲインの ramp は sample を出すたびに 1/960 進んでから掛けるので、ramp 中の
        // block の先頭は位置より 1 sample 分先にある。
        let ahead = if position_progress > 1e-4 && position_progress < 1.0 - 1e-4 {
            1.0 / 960.0
        } else {
            0.0
        };
        // 更新前の位置のまま、ゲインだけが最初の 1 sample 分進んだ block もある。
        let ahead = if position_progress <= 1e-4 && gain_progress > 1e-4 {
            1.0 / 960.0
        } else {
            ahead
        };
        assert!(
            (position_progress + ahead - gain_progress).abs() < 2e-4,
            "方位の進み {position_progress} と音量の進み {gain_progress} が食い違う"
        );
        compared += 1;
    }
    assert!(compared >= 10, "{compared}");
}

#[test]
fn an_update_during_a_block_takes_effect_from_the_next_block() {
    let (mut sender, updates) = settings_queue();
    let azimuths = Heads::default();
    let on_block = OnBlock::default();
    // 2 番目の block の処理中に、制御側が新しい snapshot を送る。
    *on_block.lock().expect("hook") = Some(Box::new(move |index| {
        if index == 1 {
            sender.send(settings(96.0, 1.0)).expect("有効");
        }
    }));
    let (log, hook) = (Arc::clone(&azimuths), Arc::clone(&on_block));
    let capacity = NonZeroUsize::new(RING_CAPACITY_FRAMES).expect("0 でない");
    let (mut input_tx, input, _) = frame_ring(capacity);
    let (output, _output_rx, _) = frame_ring(capacity);
    let status = Arc::new(WorkerStatus::default());
    let mut worker = WorkerLaunch {
        factory: Arc::new(move || Probe {
            inner: PanProcessor::default(),
            azimuths: Arc::clone(&log),
            on_block: Arc::clone(&hook),
        }),
        input,
        output,
        block: BlockSize::Frames256,
        settings: settings(0.0, 1.0),
        reverb: ReverbWet::OFF,
        updates,
        status: Arc::clone(&status),
    }
    .build()
    .expect("準備できる");
    input_tx.push(std::iter::repeat_n(0.5, 1_200));
    assert!(worker.run_available().expect("DSP") >= 4);
    let heads = azimuths.lock().expect("記録").clone();
    // block 1 は送る前、block 2 は処理中に届くので前の設定のまま。block 3 が新しい目標への
    // ramp の始点（今の位置）で、block 4 から動く。
    let step = 96.0 * 256.0 / 960.0;
    assert_eq!(&heads[..3], &[0.0, 0.0, 0.0], "{heads:?}");
    assert!((heads[3] - step).abs() < 1e-3, "{heads:?}");
    assert_eq!(status.applied_version(), 1);
}

#[test]
fn a_hundred_updates_one_millisecond_apart_end_at_the_last_version() {
    let mut rig = rig(settings(-90.0, 1.0));
    for _ in 0..20 {
        rig.run(48);
    }
    let from = rig.azimuths.lock().expect("記録").len();
    let mut last = 0;
    for step in 1..=100_u16 {
        let azimuth = -90.0 + f32::from(step) * 1.8;
        last = rig
            .pipeline
            .update_settings(settings(azimuth, 1.0))
            .expect("有効");
        rig.run(48);
    }
    assert_eq!(last, 100);
    for _ in 0..200 {
        rig.run(48);
    }
    assert_eq!(rig.version(), 100, "最後のバージョンを適用する");
    let azimuths = rig.azimuths.lock().expect("記録")[from..].to_vec();
    assert_eq!(
        azimuths.last().map(|a| a.to_bits()),
        Some(90.0_f32.to_bits()),
        "最後の目標に着く"
    );
    // 移動は連続で、戻りも飛びもない。
    for pair in azimuths.windows(2) {
        assert!(pair[1] >= pair[0] - 1e-3, "戻った: {pair:?}");
        // 1 block の間に目標は高々 6 回（1.8 deg ずつ）進む。追う側はそれより速くならない。
        assert!(
            pair[1] - pair[0] <= 6.0 * 1.8 + 1e-3,
            "急に飛んだ: {pair:?}"
        );
    }
    // 音は止まらない。
    assert!(
        rig.played[1_024..].iter().all(|[l, r]| l + r > 0.1),
        "無音の frame がある"
    );
}

#[test]
fn a_full_queue_never_blocks_and_keeps_only_the_latest() {
    let mut rig = rig(settings(0.0, 1.0));
    // worker を動かさずに送り続けても、呼び出しはすべて戻る。
    for step in 1..=100_u16 {
        rig.pipeline
            .update_settings(settings(f32::from(step), 1.0))
            .expect("有効");
    }
    assert_eq!(rig.pipeline.flush_settings(), Delivery::Pending);
    rig.run(512);
    assert_eq!(rig.pipeline.flush_settings(), Delivery::Sent);
    for _ in 0..10 {
        rig.run(512);
    }
    assert_eq!(rig.version(), 100);
    assert_eq!(
        rig.azimuths
            .lock()
            .expect("記録")
            .last()
            .map(|a| a.to_bits()),
        Some(100.0_f32.to_bits())
    );
}

#[test]
fn invalid_settings_are_rejected_and_the_previous_ones_stay() {
    // EQ とゲインの範囲外は、型を作る時点で拒否する。
    for db in [0.1, -60.1, f32::NAN, f32::NEG_INFINITY] {
        let error = GainDb::new(db).expect_err("範囲外");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "{db}");
    }
    for (low, high) in [(6.1, 0.0), (0.0, -6.1), (f32::NAN, 0.0)] {
        let error = EqSettings::new(low, high).expect_err("範囲外");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "{low} {high}");
    }
    let (mut sender, mut receiver) = settings_queue();
    let mut far = Settings::default();
    far.position.distance_m = 20.0;
    for bad in [settings(f32::NAN, 1.0), far] {
        let error = sender.send(bad).expect_err("範囲外");
        assert_eq!(error.code, ErrorCode::InvalidParameter, "{bad:?}");
    }
    assert_eq!(sender.version(), 0);
    assert!(receiver.latest().is_none(), "何も送らない");
    assert_eq!(sender.send(settings(5.0, 1.0)), Ok(1), "有効な値は送る");
}
