//! 録画を経由した左右の確認の信号と判定（Issue #98）。

use live_audio::{
    BurstSignal, PATTERN_FRAMES, RecordingProblem, StereoSource, find_bursts, judge_recording,
};

/// 1ms の frames。
const MS: usize = 48;

fn pattern() -> Vec<[f32; 2]> {
    let frames = usize::try_from(PATTERN_FRAMES).expect("収まる");
    let mut out = Vec::with_capacity(frames);
    BurstSignal::default().pull(frames, |frame| out.push(frame));
    out
}

fn judge(samples: &[[f32; 2]]) -> Vec<RecordingProblem> {
    judge_recording(&find_bursts(samples))
}

/// `delay` frames 遅らせた自分自身を `gain` 倍で足す。
fn echo(samples: &[[f32; 2]], delay: usize, gain: f32) -> Vec<[f32; 2]> {
    let mut out = samples.to_vec();
    for (index, frame) in samples.iter().enumerate() {
        if let Some(target) = out.get_mut(index + delay) {
            for (held, value) in target.iter_mut().zip(frame) {
                *held += value * gain;
            }
        }
    }
    out
}

#[test]
fn the_sent_signal_passes_and_is_three_left_then_three_right() {
    let samples = pattern();
    let bursts = find_bursts(&samples);
    assert_eq!(bursts.len(), 6, "6 個");
    assert!(bursts[..3].iter().all(|b| b.peak[1] == 0.0), "前半は左だけ");
    assert!(bursts[3..].iter().all(|b| b.peak[0] == 0.0), "後半は右だけ");
    assert_eq!(judge_recording(&bursts), vec![], "そのままなら問題なし");
}

#[test]
fn a_late_start_of_the_recording_does_not_matter_if_all_bursts_are_in() {
    let samples = pattern();
    assert_eq!(judge(&samples[500 * MS..]), vec![], "先頭の無音は問わない");
    assert!(
        judge(&samples[1_500 * MS..]).contains(&RecordingProblem::BurstCount { found: 5 }),
        "最初の音を録り逃したら数で分かる"
    );
}

#[test]
fn swapped_channels_are_reported_for_every_burst() {
    let swapped: Vec<[f32; 2]> = pattern().iter().map(|&[l, r]| [r, l]).collect();
    let expected: Vec<_> = (1..=6)
        .map(|burst| RecordingProblem::Swapped { burst })
        .collect();
    assert_eq!(judge(&swapped), expected, "左右の入れ替わり");
}

#[test]
fn a_mono_mix_is_reported() {
    let mixed: Vec<[f32; 2]> = pattern()
        .iter()
        .map(|&[l, r]| [f32::midpoint(l, r); 2])
        .collect();
    let problems = judge(&mixed);
    for burst in 1..=6 {
        assert!(
            problems.contains(&RecordingProblem::BothSides { burst }),
            "{burst} 個目が両側"
        );
    }
}

#[test]
fn a_delayed_copy_shows_as_more_bursts_or_a_longer_burst() {
    let samples = pattern();
    assert!(
        judge(&echo(&samples, 300 * MS, 0.5)).contains(&RecordingProblem::BurstCount { found: 12 }),
        "300ms 遅れは別の音になる"
    );
    let near = judge(&echo(&samples, 50 * MS, 0.5));
    assert!(
        near.iter()
            .any(|p| matches!(p, RecordingProblem::Length { burst: 1, .. })),
        "50ms 遅れは音が伸びる: {near:?}"
    );
}

#[test]
fn an_aligned_copy_shows_as_a_level_change() {
    let doubled = judge(&echo(&pattern(), 0, 1.0));
    assert_eq!(doubled.len(), 6, "全部の音の音量: {doubled:?}");
    assert!(
        doubled
            .iter()
            .all(|p| matches!(p, RecordingProblem::Level { .. })),
        "音量の違いとして出る"
    );
}

#[test]
fn a_silent_recording_is_reported() {
    assert_eq!(
        judge(&vec![[0.0; 2]; 48_000]),
        vec![RecordingProblem::BurstCount { found: 0 }],
        "無音は合格にしない"
    );
}
