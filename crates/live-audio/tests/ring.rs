//! ring の容量、蓄積、overflow/underflow（Issue #64）。callback は fake backend で起こす。

use std::num::NonZeroUsize;

use live_audio::fake::{FakeBackend, device, range_48k};
use live_audio::ring::{Prefill, start_when_prefilled};
use live_audio::{
    Direction, InputChannel, InputSamples, OutputSamples, PREFILL_FRAMES, RING_CAPACITY_FRAMES,
    RingStats, SampleType, frame_ring, open_input, open_output,
};

fn capacity(frames: usize) -> NonZeroUsize {
    NonZeroUsize::new(frames).expect("試験の容量は 0 でない")
}

fn backend() -> FakeBackend {
    let backend = FakeBackend::new(vec![
        device("mic", Direction::Input, vec![range_48k(1, SampleType::F32)]),
        device("hp", Direction::Output, vec![range_48k(2, SampleType::F32)]),
    ]);
    backend.set_default(Direction::Input, "mic");
    backend.set_default(Direction::Output, "hp");
    backend
}

#[test]
fn full_ring_keeps_old_frames_and_counts_dropped_new_ones() {
    let (mut producer, mut consumer, monitor) = frame_ring::<f32>(capacity(4));
    producer.push([1.0, 2.0, 3.0].into_iter());
    assert_eq!(
        monitor.stats(),
        RingStats::default(),
        "空きがあれば数えない"
    );
    producer.push([4.0, 5.0, 6.0].into_iter());
    producer.push([7.0].into_iter());
    assert_eq!(
        monitor.stats(),
        RingStats {
            overflow_events: 2,
            overflow_frames: 3,
            ..RingStats::default()
        },
        "捨てた回数と frames"
    );
    let mut out = [0.0; 8];
    assert_eq!(consumer.pop_available(&mut out), 4, "容量の分だけ残る");
    assert_eq!(out[..4], [1.0, 2.0, 3.0, 4.0], "古い順に残り、新規を捨てる");
}

#[test]
fn empty_ring_is_filled_with_silence_and_counted() {
    let (mut producer, mut consumer, monitor) = frame_ring::<[f32; 2]>(capacity(8));
    producer.push([[0.5, -0.5]].into_iter());
    let mut got = Vec::new();
    consumer.pop_or_silence(3, |frame| got.push(frame));
    assert_eq!(got, [[0.5, -0.5], [0.0, 0.0], [0.0, 0.0]], "不足はゼロ");
    consumer.pop_or_silence(2, |_| {});
    consumer.pop_or_silence(0, |_| {});
    assert_eq!(
        monitor.stats(),
        RingStats {
            underflow_events: 2,
            underflow_frames: 4,
            ..RingStats::default()
        },
        "不足した回数と frames"
    );
}

#[test]
fn capacity_and_depth_are_observed_separately() {
    let (mut producer, mut consumer, monitor) = frame_ring::<f32>(capacity(RING_CAPACITY_FRAMES));
    assert_eq!((monitor.capacity(), monitor.depth()), (4096, 0), "空");
    producer.push(std::iter::repeat_n(0.0, 700));
    consumer.pop_or_silence(100, |_| {});
    assert_eq!((monitor.capacity(), monitor.depth()), (4096, 600), "深さ");
}

#[test]
fn input_overflow_injection_does_not_crash() {
    let backend = backend();
    let (producer, _consumer, monitor) = frame_ring::<f32>(capacity(RING_CAPACITY_FRAMES));
    let mut input = open_input(&backend, None, InputChannel::default(), producer).expect("開ける");
    input.handle.start().expect("fake の開始は失敗しない");
    // worker が読まないので ring が満杯になる。
    for _ in 0..20 {
        backend.feed_input(InputSamples::F32(&[0.25; 480]));
    }
    let stats = monitor.stats();
    assert_eq!(monitor.depth(), RING_CAPACITY_FRAMES, "容量で止まる");
    assert_eq!(stats.overflow_frames, 20 * 480 - 4096, "捨てた frames");
    assert_eq!(stats.overflow_events, 12, "9 回目の一部と残り 11 回");
}

#[test]
fn output_underflow_injection_plays_silence_and_counts() {
    let backend = backend();
    let (_producer, consumer, monitor) = frame_ring::<[f32; 2]>(capacity(RING_CAPACITY_FRAMES));
    let mut output = open_output(&backend, None, consumer).expect("開ける");
    output.handle.start().expect("fake の開始は失敗しない");
    let mut data = [1.0_f32; 256];
    backend.drain_output(OutputSamples::F32(&mut data));
    assert!(data.iter().all(|&s| s == 0.0), "ゼロで出る");
    assert_eq!(monitor.stats().underflow_events, 1, "callback 1 回");
    assert_eq!(monitor.stats().underflow_frames, 128, "128 frames");
}

#[test]
fn output_starts_only_after_prefill() {
    let backend = backend();
    let (mut producer, consumer, monitor) = frame_ring::<[f32; 2]>(capacity(RING_CAPACITY_FRAMES));
    let mut output = open_output(&backend, None, consumer).expect("開ける");
    let mut data = [0.0_f32; 2];
    for frames in [256, PREFILL_FRAMES - 257] {
        producer.push(std::iter::repeat_n([0.1, 0.1], frames));
        assert_eq!(
            start_when_prefilled(&monitor, output.handle.as_mut()),
            Ok(Prefill::Waiting),
            "512 frames に満たない"
        );
        assert!(
            !backend.drain_output(OutputSamples::F32(&mut data)),
            "まだ再生しない"
        );
    }
    producer.push([[0.1, 0.1]].into_iter());
    assert_eq!(
        start_when_prefilled(&monitor, output.handle.as_mut()),
        Ok(Prefill::Started),
        "512 frames で始める"
    );
    assert!(
        backend.drain_output(OutputSamples::F32(&mut data)),
        "再生する"
    );
}

#[test]
fn frames_stay_ordered_across_threads() {
    const TOTAL: u32 = 100_000;
    let (mut producer, mut consumer, monitor) = frame_ring::<u32>(capacity(64));
    let writer = std::thread::spawn(move || {
        let mut next = 1;
        while next <= TOTAL {
            let end = (next + 37).min(TOTAL + 1);
            let free = 64 - producer.depth();
            if free >= usize::try_from(end - next).expect("37 以下") {
                producer.push((next..end).collect::<Vec<_>>().into_iter());
                next = end;
            } else {
                std::thread::yield_now();
            }
        }
    });
    let mut expected = 1;
    let mut buffer = [0; 29];
    while expected <= TOTAL {
        let read = consumer.pop_available(&mut buffer);
        for &value in &buffer[..read] {
            assert_eq!(value, expected, "順序と欠落");
            expected += 1;
        }
    }
    writer.join().expect("書き手は panic しない");
    assert_eq!(monitor.stats(), RingStats::default(), "捨てていない");
}
