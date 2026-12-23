use audio_core::SAMPLE_PEAK_CEILING as CEILING;

use super::{LOOKAHEAD_FRAMES, Limiter};

/// `block` ずつ処理し、遅延の分の無音を足して全部を取り出す。guard は掛けない。
fn run(left: &[f32], right: &[f32], block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut limiter = Limiter::new();
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    l.resize(left.len() + LOOKAHEAD_FRAMES, 0.0);
    r.resize(right.len() + LOOKAHEAD_FRAMES, 0.0);
    for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        limiter.process(l, r);
    }
    (l, r)
}

/// `at` だけが `peak`、他は 0.25 の列。
fn spike(len: usize, at: usize, peak: f32) -> Vec<f32> {
    let mut x = vec![0.25; len];
    x[at] = peak;
    x
}

#[test]
fn signals_below_the_ceiling_are_only_delayed() {
    let x: Vec<f32> = (0..2_000_u16)
        .map(|i| f32::from(i % 89) / 100.0 - 0.44)
        .collect();
    let (l, r) = run(&x, &x, 256);
    assert!(
        l[..LOOKAHEAD_FRAMES].iter().all(|v| v.to_bits() == 0),
        "先頭は無音"
    );
    assert_eq!(&l[LOOKAHEAD_FRAMES..], &x[..], "値は変えない");
    assert_eq!(l, r, "左右同じ");
}

/// ピークの 240 frames 前から gain を下げ始め、ピークの時点で ceiling に収める。
#[test]
fn gain_ramps_down_over_the_lookahead_and_meets_the_ceiling() {
    let x = spike(2_000, 1_000, 2.0);
    let (l, _) = run(&x, &x, 256);
    let out = &l[LOOKAHEAD_FRAMES..];
    let gain = |i: usize| out[i] / x[i];
    assert!((gain(759) - 1.0).abs() < 1e-6, "241 frames 前はそのまま");
    assert!(gain(760) < 1.0, "240 frames 前から下げる");
    for i in 760..1_000 {
        assert!(gain(i + 1) <= gain(i), "単調に下げる: {i}");
    }
    assert!((out[1_000] - CEILING).abs() < 1e-6, "ピークは ceiling");
    assert!(
        out.iter().all(|v| v.abs() <= CEILING + 1e-6),
        "guard がなくても超えない"
    );
}

/// 戻りの時定数は 50ms（2400 frames）。下げた量が 1/e になる。
#[test]
fn gain_recovers_with_a_50_ms_time_constant() {
    let x = spike(12_000, 500, 2.0);
    let (l, _) = run(&x, &x, 256);
    let out = &l[LOOKAHEAD_FRAMES..];
    let reduction = |i: usize| 1.0 - out[i] / x[i];
    // 区間の最小値が外れ、平均の区間も抜けた後から数える。
    let start = 500 + 2 * LOOKAHEAD_FRAMES + 1;
    let ratio = reduction(start + 2_400) / reduction(start);
    assert!((ratio - (-1.0_f32).exp()).abs() < 0.01, "{ratio}");
    assert!(reduction(11_999) < 0.01, "戻る");
}

/// 左だけが ceiling を超えても、左右に同じ gain が掛かる。
#[test]
fn both_channels_share_one_gain() {
    let left: Vec<f32> = (0..4_800_u16)
        .map(|i| 3.0 * (f32::from(i) * 0.05).sin())
        .collect();
    let right: Vec<f32> = left.iter().map(|v| v * 0.1).collect();
    let (l, r) = run(&left, &right, 256);
    assert!(l.iter().all(|v| v.abs() <= CEILING + 1e-6), "左は収まる");
    assert!(
        l.iter().zip(&r).all(|(l, r)| (l * 0.1 - r).abs() < 1e-6),
        "振幅比を保つ"
    );
    let reduced = r.iter().fold(0.0_f32, |max, v| max.max(v.abs()));
    assert!(reduced < 0.1, "超えていない右も下がる: {reduced}");
}

#[test]
fn silence_and_full_scale_impulses_stay_below_the_ceiling() {
    let silence = vec![0.0; 1_000];
    let (l, _) = run(&silence, &silence, 256);
    assert!(l.iter().all(|v| v.to_bits() == 0), "無音は無音");
    for amplitude in [1.0, -1.0, 8.0] {
        let mut x = vec![0.0; 1_000];
        x[0] = amplitude;
        x[999] = -amplitude;
        let (l, r) = run(&x, &x, 128);
        assert!(
            l.iter()
                .chain(&r)
                .all(|v| v.is_finite() && v.abs() <= 0.891_252),
            "{amplitude}"
        );
    }
}

#[test]
fn block_size_does_not_change_the_output() {
    let x: Vec<f32> = (0..6_000_u16)
        .map(|i| 1.5 * (f32::from(i) * 0.01).sin() * f32::from(i % 700) / 700.0)
        .collect();
    let (expected, _) = run(&x, &x, 1_024);
    for block in [1, 128, 256] {
        assert_eq!(run(&x, &x, block).0, expected, "block {block}");
    }
}

#[test]
fn reset_forgets_the_previous_signal() {
    let mut limiter = Limiter::new();
    let (mut l, mut r) = (vec![4.0; 256], vec![4.0; 256]);
    limiter.process(&mut l, &mut r);
    limiter.reset();
    let x = vec![0.5; 512];
    let (mut l, mut r) = (x.clone(), x.clone());
    limiter.process(&mut l, &mut r);
    assert!(
        l[..LOOKAHEAD_FRAMES].iter().all(|v| v.to_bits() == 0),
        "前の音は残らない"
    );
    assert_eq!(&l[LOOKAHEAD_FRAMES..], &x[..272], "gain も戻る");
}
