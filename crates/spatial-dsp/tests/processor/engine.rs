//! Steam Audio 4.8.1 の実エンジンでの検査（feature `steam-audio`）。

use audio_core::{AudioProcessor, Params};
use spatial_dsp::steam_audio::SteamAudioProcessor;

use crate::renderer::{Mode, render, render_by_zero_extension};
use crate::signals::{impulse, max_abs_diff, noise, peak, rms, silence, sine};
use crate::{FRONT, LEFT, RIGHT, suite};

const B: usize = 1024;

fn prepared(block: usize) -> SteamAudioProcessor {
    let mut p = SteamAudioProcessor::new();
    p.prepare(48_000, block)
        .expect("48 kHz と対応範囲の block は受理する");
    p
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

fn first_above(x: &[f32], threshold: f32) -> Option<usize> {
    x.iter().position(|v| v.abs() > threshold)
}

fn last_above(x: &[f32], threshold: f32) -> Option<usize> {
    x.iter().rposition(|v| v.abs() > threshold)
}

fn peak_index(x: &[f32]) -> usize {
    x.iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map_or(0, |(i, _)| i)
}

/// 左右の耳の差の指標。
struct EarMetrics {
    /// 左耳 / 右耳の RMS 比（dB）。正なら左耳が大きい。
    ild: f64,
    /// 右耳の peak 位置 - 左耳の peak 位置（frames）。正なら左耳が先。
    itd: i64,
}

/// 信号を作る関数。
type MakeSignal = fn(usize) -> Vec<f32>;

fn directions() -> [(&'static str, Params); 3] {
    [("front", FRONT), ("left", LEFT), ("right", RIGHT)]
}

#[test]
fn engine_passes_the_contract_suite() {
    suite::lifecycle_errors(SteamAudioProcessor::new, B);
    suite::input_validation_and_fault(SteamAudioProcessor::new, B);
    suite::flush_contract(SteamAudioProcessor::new, B);
    suite::flush_contract(SteamAudioProcessor::new, 256);
    suite::reset_reproduces_output(SteamAudioProcessor::new, B);
    suite::reset_reproduces_output(SteamAudioProcessor::new, 256);
}

#[test]
fn engine_timing_for_the_poc_configuration() {
    let timing = prepared(B).timing();
    assert_eq!(timing.latency_frames, 256, "L = block_frames / 4");
    assert_eq!(timing.tail_frames, 768, "T = GetTailSize(1024) - L");
    assert_eq!(
        SteamAudioProcessor::new().timing().latency_frames,
        0,
        "prepare 前は 0"
    );
}

#[test]
fn engine_silence_stays_silent() {
    for (name, params) in directions() {
        for blocks in [1, 4] {
            let n = blocks * B;
            let mut p = prepared(B);
            let out = render(&mut p, B, &silence(n), &params, Mode::Preserve).expect("無音の描画");
            let t = p.timing().tail_frames;
            assert_eq!(out.left.len(), n + t, "{name} {blocks} block: 長さ");
            for ch in [&out.left, &out.right] {
                assert!(
                    peak(ch) <= 1e-7,
                    "{name} {blocks} block: 無音の出力は abs <= 1e-7"
                );
            }
        }
    }
}

#[test]
fn engine_signals_have_expected_length_and_are_finite() {
    let signals: [(&str, MakeSignal); 4] = [
        ("impulse", |n| impulse(n, 0)),
        ("last-impulse", |n| impulse(n, n - 1)),
        ("sine1k", |n| sine(n, 1000.0, 0.5)),
        ("noise", |n| noise(n, 12345, 0.5)),
    ];
    for (name, params) in directions() {
        for (signal, make) in signals {
            for n in [1, B - 1, B, B + 1, 4 * B] {
                let mut p = prepared(B);
                let t = p.timing().tail_frames;
                let input = make(n);
                let full = render(&mut p, B, &input, &params, Mode::Preserve).expect("preserve");
                assert_eq!(
                    full.left.len(),
                    n + t,
                    "{name} {signal} N={n}: preserve の長さ（L）"
                );
                assert_eq!(
                    full.right.len(),
                    n + t,
                    "{name} {signal} N={n}: preserve の長さ（R）"
                );
                let all = full.left.iter().chain(&full.right);
                assert!(
                    all.clone().all(|v| v.is_finite()),
                    "{name} {signal} N={n}: finite"
                );
                if peak(&input) > 0.0 {
                    assert!(
                        peak(&full.left).max(peak(&full.right)) > 1e-3,
                        "{name} {signal} N={n}: 非無音"
                    );
                }

                p.reset().expect("reset");
                let trimmed = render(&mut p, B, &input, &params, Mode::Trim).expect("trim");
                assert_eq!(trimmed.left.len(), n, "{name} {signal} N={n}: trim の長さ");
                assert_eq!(
                    trimmed.right.len(),
                    n,
                    "{name} {signal} N={n}: trim の長さ（R）"
                );
                assert!(
                    max_abs_diff(&trimmed.left, &full.left[..n]) <= 1e-6,
                    "{name} {signal} N={n}: trim は preserve の先頭 N frames と一致する"
                );
            }
        }
    }
}

#[test]
fn engine_four_blocks_equal_one_long_process_after_reset() {
    // 1 block ずつ 4 回と、reset してもう一度 4 回が一致する（block 境界で状態を持ち越す）。
    let input = noise(4 * B, 99, 0.5);
    let mut p = prepared(B);
    let a = render(&mut p, B, &input, &LEFT, Mode::Preserve).expect("1 回目");
    p.reset().expect("reset");
    let b = render(&mut p, B, &input, &LEFT, Mode::Preserve).expect("2 回目");
    assert!(max_abs_diff(&a.left, &b.left) <= 1e-6, "reset 再現（L）");
    assert!(max_abs_diff(&a.right, &b.right) <= 1e-6, "reset 再現（R）");
}

/// 入力の終端付近のインパルスでも、flush が応答を切り捨てない（5 節、10 節の 12）。
#[test]
fn engine_flush_does_not_truncate_a_late_impulse() {
    for (n, position) in [
        (B, 0),
        (B, 1),
        (B, B / 2),
        (B, 3 * B / 4),
        (B, 3 * B / 4 + 1),
        (B, B - 1),
        (1, 0),
        (B + 1, B),
        (2 * B, 2 * B - 1),
    ] {
        let input = impulse(n, position);
        let mut p = prepared(B);
        let timing = p.timing();
        let rendered = render(&mut p, B, &input, &RIGHT, Mode::Preserve).expect("preserve");

        // 基準: 同じ入力にゼロ block を足して process だけで流した全ストリーム。
        p.reset().expect("reset");
        let (ref_l, ref_r) = render_by_zero_extension(&mut p, B, &input, &RIGHT, 6).expect("基準");
        let start = timing.latency_frames;
        let end = start + n + timing.tail_frames;
        let label = format!("N={n} pos={position}");
        assert!(
            max_abs_diff(&rendered.left, &ref_l[start..end]) <= 1e-6,
            "{label}: L は基準と一致"
        );
        assert!(
            max_abs_diff(&rendered.right, &ref_r[start..end]) <= 1e-6,
            "{label}: R は基準と一致"
        );
        // T の外に有意な応答が残らない（-120 dBFS）。
        for (ch, name) in [(&ref_l, "L"), (&ref_r, "R")] {
            assert!(
                peak(&ch[end..]) <= 1e-6,
                "{label}: {name} の応答が L + N + T の後に残る"
            );
        }
    }
}

/// L と T が実測と一致する（10 節の 12）。block 長を変えても `L = block / 4`。
#[test]
fn engine_latency_and_tail_match_measured_impulse_response() {
    for block in [64, 100, 256, 1000, 1024, 4096] {
        for position in [0, block / 2, block - 1] {
            let input = impulse(position + 1, position);
            let mut p = prepared(block);
            let timing = p.timing();
            assert_eq!(timing.latency_frames, block / 4, "block {block}: L");
            let (l, r) = render_by_zero_extension(&mut p, block, &input, &LEFT, 8).expect("応答");
            let label = format!("block {block} pos {position}");
            let first = first_above(&l, 1e-6)
                .min(first_above(&r, 1e-6))
                .expect("応答がある");
            assert_eq!(
                first,
                position + timing.latency_frames,
                "{label}: 応答は入力位置の L frames 後に始まる"
            );
            let last = last_above(&l, 1e-6)
                .max(last_above(&r, 1e-6))
                .expect("応答がある");
            assert!(
                last < position + 1 + timing.latency_frames + timing.tail_frames,
                "{label}: 応答の終わり {last} は L + N + T の内側"
            );
        }
    }
}

/// 左右の方向で出力が変わる（HRTF 効果の存在）。物理的な左右の正しさの根拠は、
/// ILD と ITD の符号と、`coords` の単体テスト（座標変換）に置く。主観評価はしない。
#[test]
fn engine_left_and_right_differ_with_correct_ild_and_itd_sign() {
    let n = 4 * B;
    let noise_in = noise(n, 2024, 0.5);
    let mut results: Vec<EarMetrics> = Vec::new();
    for (name, params) in directions() {
        let mut p = prepared(B);
        let out = render(&mut p, B, &noise_in, &params, Mode::Trim).expect("noise");
        let ild = db(rms(&out.left) / rms(&out.right));
        assert!(
            max_abs_diff(&out.left, &out.right) > 1e-3,
            "{name}: 左右のチャンネルは同一ではない"
        );

        p.reset().expect("reset");
        let ir = render(&mut p, B, &impulse(1, 0), &params, Mode::Preserve).expect("impulse");
        let itd = i64::try_from(peak_index(&ir.right)).expect("収まる")
            - i64::try_from(peak_index(&ir.left)).expect("収まる");
        println!(
            "METRIC {name}: ILD(L/R) = {ild:.2} dB, ITD(peakR - peakL) = {itd} frames, peak L {:.4} R {:.4}",
            peak(&ir.left),
            peak(&ir.right)
        );
        results.push(EarMetrics { ild, itd });
    }
    let [front, side_a, side_b] = &results[..] else {
        panic!("3 方向の結果");
    };
    assert!(
        side_a.ild > 3.0,
        "左の音源は左耳が大きい: {} dB",
        side_a.ild
    );
    assert!(
        side_b.ild < -3.0,
        "右の音源は右耳が大きい: {} dB",
        side_b.ild
    );
    assert!(
        front.ild.abs() < 3.0,
        "正面の ILD は小さい: {} dB",
        front.ild
    );
    assert!(
        side_a.itd > 0,
        "左の音源は左耳が先に届く: ITD {} frames",
        side_a.itd
    );
    assert!(
        side_b.itd < 0,
        "右の音源は右耳が先に届く: ITD {} frames",
        side_b.itd
    );
}

/// 1 kHz の連続正弦波で、block の境目に方向を切り替えたときの連続性を測る（PoC の記録用）。
#[test]
fn engine_direction_change_at_block_boundary_is_measured() {
    let blocks = 8;
    let input = sine(blocks * B, 1000.0, 0.5);
    let mut p = prepared(B);
    let mut left = vec![0.0; B];
    let mut right = vec![0.0; B];
    let mut stream_l = Vec::new();
    for (i, chunk) in input.chunks(B).enumerate() {
        let params = if i < blocks / 2 { LEFT } else { RIGHT };
        p.process(chunk, &mut left, &mut right, &params)
            .expect("process");
        stream_l.extend_from_slice(&left);
    }
    assert!(stream_l.iter().all(|v| v.is_finite()), "finite");
    let boundary = blocks / 2 * B;
    // 定常区間の最大のサンプル間差分と、切替の前後 8 frames の最大差分を比べる。
    let steady = stream_l[B..2 * B]
        .windows(2)
        .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()));
    let around = stream_l[boundary - 8..boundary + 8]
        .windows(2)
        .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()));
    // 切替後の応答の頭 L frames は切替前の方向の残りなので、全体の最大差分も測る。
    let overall = stream_l[B..]
        .windows(2)
        .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()));
    println!(
        "METRIC direction switch: steady max step {steady:.5}, around boundary {around:.5}, overall max step {overall:.5}, ratio overall/steady {:.2}",
        overall / steady
    );
    assert!(
        overall / steady < 8.0,
        "切替で大きな不連続（クリック）が出ていない: {}",
        overall / steady
    );
}

/// 呼出し側の slice が 16 byte に揃っていなくても処理できる（staging buffer 経由）。
#[test]
fn engine_accepts_unaligned_caller_slices() {
    let mut p = prepared(B);
    let mut storage = vec![0.0_f32; B + 4];
    storage[1..=B].copy_from_slice(&noise(B, 5, 0.5));
    let mut out_l = vec![0.0_f32; B + 4];
    let mut out_r = vec![0.0_f32; B + 4];
    p.process(
        &storage[1..=B],
        &mut out_l[3..B + 3],
        &mut out_r[1..=B],
        &RIGHT,
    )
    .expect("alignment が揃っていない slice でも process できる");
    let mut q = prepared(B);
    let (mut ref_l, mut ref_r) = (vec![0.0; B], vec![0.0; B]);
    q.process(&noise(B, 5, 0.5), &mut ref_l, &mut ref_r, &RIGHT)
        .expect("基準");
    assert!(
        max_abs_diff(&out_l[3..B + 3], &ref_l) <= 1e-6,
        "L は alignment によらない"
    );
    assert!(
        max_abs_diff(&out_r[1..=B], &ref_r) <= 1e-6,
        "R は alignment によらない"
    );
}

/// 同じ processor を何度も flush と reset で使い回しても、毎回同じ結果になる。
#[test]
fn engine_is_reusable_across_flush_and_reset() {
    let input = noise(B + 300, 8, 0.5);
    let mut p = prepared(B);
    let first = render(&mut p, B, &input, &FRONT, Mode::Preserve).expect("1 回目");
    for round in 0..5 {
        p.reset().expect("reset");
        let again = render(&mut p, B, &input, &FRONT, Mode::Preserve).expect("再描画");
        assert!(
            max_abs_diff(&first.left, &again.left) <= 1e-6
                && max_abs_diff(&first.right, &again.right) <= 1e-6,
            "{round} 回目の再描画が一致する"
        );
    }
}

/// 出力の peak を測る（PoC の記録用）。guard は #8 以降の範囲で、ここでは値を記録する。
#[test]
fn engine_reports_output_peaks() {
    for (name, params) in directions() {
        let mut p = prepared(B);
        let full_scale = vec![1.0_f32; B];
        let out = render(&mut p, B, &full_scale, &params, Mode::Preserve).expect("最大振幅の入力");
        let peak_out = peak(&out.left).max(peak(&out.right));
        println!("METRIC {name}: 直流 1.0 の入力に対する出力 peak = {peak_out:.4}");
        assert!(
            out.left.iter().chain(&out.right).all(|v| v.is_finite()),
            "{name}: finite"
        );
    }
}

/// 最後の block の最終 frame のインパルスの応答が、flush の出力に残る。
/// （SDK の `GetTail` はこの応答を欠く。processor の flush は `GetTail` を使わない。）
#[test]
fn engine_flush_keeps_the_response_of_the_last_frame() {
    let mut p = prepared(B);
    let input = impulse(B, B - 1);
    let rendered = render(&mut p, B, &input, &FRONT, Mode::Preserve).expect("preserve");
    assert!(
        peak(&rendered.left[B..]) > 0.1,
        "末尾のインパルスの応答が flush の出力に現れる"
    );
}
