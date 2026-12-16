//! `AudioProcessor` の契約（`docs/AUDIO_PIPELINE.md` の 2〜6 節と 9、10 節）を検査する、
//! processor に依存しない検査の集まり。mock と実エンジンの両方に同じ検査をかける。

use audio_core::{AudioProcessor, ErrorCode, FlushResult, FlushStatus, Params};

use crate::FRONT;
use crate::renderer::{Mode, render};
use crate::signals::{max_abs_diff, noise};

fn buffers(block: usize) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    (vec![0.0; block], vec![0.0; block], vec![0.0; block])
}

fn prepared<P: AudioProcessor>(make: &impl Fn() -> P, block: usize) -> P {
    let mut proc = make();
    proc.prepare(48_000, block)
        .expect("48 kHz と有効な block は受理する");
    proc
}

/// 状態と引数の検査（10 節の 14、15 と 9 節）。
pub(crate) fn lifecycle_errors<P: AudioProcessor>(make: impl Fn() -> P, block: usize) {
    let (mono, mut out_l, mut out_r) = buffers(block);

    // prepare 前
    let mut proc = make();
    let code = |e: audio_core::AudioError| e.code;
    assert_eq!(
        code(
            proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
                .expect_err("prepare 前の process")
        ),
        ErrorCode::InvalidState,
        "prepare 前の process"
    );
    assert_eq!(
        code(
            proc.flush(&mut out_l, &mut out_r)
                .expect_err("prepare 前の flush")
        ),
        ErrorCode::InvalidState,
        "prepare 前の flush"
    );
    assert_eq!(
        code(proc.reset().expect_err("prepare 前の reset")),
        ErrorCode::InvalidState,
        "prepare 前の reset"
    );

    // prepare の引数
    assert_eq!(
        code(proc.prepare(44_100, block).expect_err("44.1 kHz")),
        ErrorCode::UnsupportedFormat,
        "48 kHz 以外"
    );
    assert_eq!(
        code(proc.prepare(48_000, 0).expect_err("block 0")),
        ErrorCode::InvalidParameter,
        "block_frames = 0"
    );
    proc.prepare(48_000, block)
        .expect("引数が正しければ失敗後でも prepare できる");
    assert_eq!(
        code(proc.prepare(48_000, block).expect_err("二重 prepare")),
        ErrorCode::InvalidState,
        "Created 以外からの prepare"
    );

    // process 前の flush は 0 frames で完了（15）。再 flush も同じ（10）。
    let expected = FlushResult {
        valid_frames: 0,
        status: FlushStatus::Complete,
    };
    assert_eq!(
        proc.flush(&mut out_l, &mut out_r)
            .expect("Prepared の flush"),
        expected,
        "process 前の flush"
    );
    assert_eq!(
        proc.flush(&mut out_l, &mut out_r).expect("再 flush"),
        expected,
        "完了後の flush"
    );
    assert_eq!(
        code(
            proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
                .expect_err("flush 後の process")
        ),
        ErrorCode::InvalidState,
        "flush 開始後の process"
    );
    proc.reset().expect("Flushed から reset できる");
    proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
        .expect("reset 後は process できる");
}

/// 入力の検査と `Faulted` からの復帰（9 節、10 節の 8、9、16）。
pub(crate) fn input_validation_and_fault<P: AudioProcessor>(make: impl Fn() -> P, block: usize) {
    let (mono, mut out_l, mut out_r) = buffers(block);
    let code = |e: audio_core::AudioError| e.code;

    // 長さの不一致（mono、left、right のそれぞれ）
    for which in 0..3 {
        let mut proc = prepared(&make, block);
        let (mut short_x, mut short_l, mut short_r) = (mono.clone(), out_l.clone(), out_r.clone());
        match which {
            0 => short_x.pop(),
            1 => short_l.pop(),
            _ => short_r.pop(),
        };
        let err = proc
            .process(&short_x, &mut short_l, &mut short_r, &FRONT)
            .expect_err("長さの不一致は拒否する");
        assert_eq!(
            err.code,
            ErrorCode::BufferLength,
            "slice {which} の長さ不一致"
        );
        // flush の buffer 長は、Faulted になっていない別の instance で確かめる。
        let mut second = prepared(&make, block);
        second
            .process(&mono, &mut out_l, &mut out_r, &FRONT)
            .expect("process");
        let (mut long_l, mut long_r) = (out_l.clone(), out_r.clone());
        long_l.push(0.0);
        long_r.push(0.0);
        assert_eq!(
            code(
                second
                    .flush(&mut long_l, &mut long_r)
                    .expect_err("flush の長さ")
            ),
            ErrorCode::BufferLength,
            "flush の buffer 長"
        );
    }

    // 非 finite と範囲外は frame 位置付きで拒否し、Faulted になる。reset で戻る。
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.5, -1.0001] {
        let mut proc = prepared(&make, block);
        let mut input = mono.clone();
        input[block - 1] = bad;
        let err = proc
            .process(&input, &mut out_l, &mut out_r, &FRONT)
            .expect_err("非 finite / 範囲外は拒否する");
        assert_eq!(err.code, ErrorCode::NonFiniteSample, "{bad}");
        assert_eq!(
            err.frame,
            Some(u64::try_from(block - 1).expect("収まる")),
            "block 内の位置 {bad}"
        );
        assert_eq!(
            code(
                proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
                    .expect_err("Faulted の process")
            ),
            ErrorCode::InvalidState,
            "Faulted の process"
        );
        assert_eq!(
            code(
                proc.flush(&mut out_l, &mut out_r)
                    .expect_err("Faulted の flush")
            ),
            ErrorCode::InvalidState,
            "Faulted の flush"
        );
        proc.reset().expect("Faulted から reset で戻る");
        proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
            .expect("復帰後は process できる");
    }

    // 絶対値が 1.0 ちょうどは受理する（7）。
    let mut proc = prepared(&make, block);
    let full = vec![1.0_f32; block];
    proc.process(&full, &mut out_l, &mut out_r, &FRONT)
        .expect("abs = 1.0 は受理する");

    // 不正な Params は InvalidParameter で、状態は変わらない（16）。
    let mut proc = prepared(&make, block);
    for bad in [
        Params {
            azimuth_deg: f32::NAN,
            ..FRONT
        },
        Params {
            elevation_deg: 91.0,
            ..FRONT
        },
        Params {
            distance_m: 0.0,
            ..FRONT
        },
        Params {
            distance_m: f32::NAN,
            ..FRONT
        },
    ] {
        let err = proc
            .process(&mono, &mut out_l, &mut out_r, &bad)
            .expect_err("不正な Params");
        assert_eq!(err.code, ErrorCode::InvalidParameter, "{bad:?}");
    }
    proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
        .expect("不正な Params の後も使える");
}

/// flush の会計（5 節）。`N` を境界の値で変えて、process と flush を合わせたストリームが
/// `L + P + T` frames で `Complete` になること、再 flush が `0 / Complete` であることを確かめる。
pub(crate) fn flush_contract<P: AudioProcessor>(make: impl Fn() -> P, block: usize) {
    for len in [1, block - 1, block, block + 1, 2 * block + 3, 3 * block] {
        let mut proc = prepared(&make, block);
        let timing = proc.timing();
        let input = noise(len, 7, 0.5);
        let rendered =
            render(&mut proc, block, &input, &FRONT, Mode::Preserve).expect("描画できる");
        let padded = len.div_ceil(block) * block;
        assert_eq!(
            rendered.processed_frames, padded,
            "N = {len}: P は block の倍数に切り上げ"
        );
        assert_eq!(
            rendered.left.len(),
            len + timing.tail_frames,
            "N = {len}: preserve の長さ"
        );
        assert_eq!(
            rendered.right.len(),
            len + timing.tail_frames,
            "N = {len}: preserve の長さ（R）"
        );

        // 続けて flush を最後まで呼ぶ。合計は L + P + T - (renderer が既に取った分) で、
        // Complete は最後の 1 回だけ。
        let (_mono, mut out_l, mut out_r) = buffers(block);
        let total_after_p = timing.latency_frames + timing.tail_frames;
        // render は必要長に達した時点で flush を打ち切るので、新しい instance で数え直す。
        let mut second = prepared(&make, block);
        let (mut scratch_l, mut scratch_r) = (vec![0.0; block], vec![0.0; block]);
        for chunk in input.chunks(block) {
            let mut padded = vec![0.0; block];
            padded[..chunk.len()].copy_from_slice(chunk);
            second
                .process(&padded, &mut scratch_l, &mut scratch_r, &FRONT)
                .expect("process");
        }
        let mut sum = 0;
        let mut calls = 0;
        loop {
            let result = second.flush(&mut out_l, &mut out_r).expect("flush");
            assert!(result.valid_frames <= block, "valid_frames は block 以下");
            sum += result.valid_frames;
            calls += 1;
            if result.status == FlushStatus::Complete {
                break;
            }
            assert_eq!(
                result.valid_frames, block,
                "N = {len}: Remaining の間は block 分を返す"
            );
            assert!(calls < 1000, "flush が終わらない");
        }
        assert_eq!(
            sum, total_after_p,
            "N = {len}: flush の合計は L + T（ストリームは L + P + T）"
        );
        assert_eq!(
            calls,
            total_after_p.div_ceil(block),
            "N = {len}: flush の回数"
        );
        let again = second
            .flush(&mut out_l, &mut out_r)
            .expect("Complete 後の flush");
        assert_eq!(
            again,
            FlushResult {
                valid_frames: 0,
                status: FlushStatus::Complete
            },
            "N = {len}: Complete 後は 0 / Complete"
        );
        assert!(
            second
                .process(&vec![0.0; block], &mut scratch_l, &mut scratch_r, &FRONT)
                .is_err(),
            "flush 後の process は拒否する"
        );
        second.reset().expect("reset");
        second
            .process(&vec![0.0; block], &mut scratch_l, &mut scratch_r, &FRONT)
            .expect("reset 後は process できる");

        // trim は N frames で、flush を呼ばない（P >= N なので足りている）。
        let mut trimmer = prepared(&make, block);
        let cut = render(&mut trimmer, block, &input, &FRONT, Mode::Trim).expect("trim");
        assert_eq!(cut.left.len(), len, "N = {len}: trim の長さ");
        assert_eq!(cut.right.len(), len, "N = {len}: trim の長さ（R）");
    }
}

/// reset 後に同じ入力で同じ出力になる（10 節の 11。誤差 1e-6 以下）。
pub(crate) fn reset_reproduces_output<P: AudioProcessor>(make: impl Fn() -> P, block: usize) {
    let mut proc = prepared(&make, block);
    let input = noise(4 * block, 42, 0.5);
    let first = render(&mut proc, block, &input, &FRONT, Mode::Preserve).expect("1 回目");
    proc.reset().expect("reset");
    let second = render(&mut proc, block, &input, &FRONT, Mode::Preserve).expect("2 回目");
    assert!(
        max_abs_diff(&first.left, &second.left) <= 1e-6,
        "L の再現誤差"
    );
    assert!(
        max_abs_diff(&first.right, &second.right) <= 1e-6,
        "R の再現誤差"
    );

    // flush を途中で打ち切った状態からの reset でも同じ。
    let mut mono = vec![0.0; block];
    mono.copy_from_slice(&input[..block]);
    let (mut out_l, mut out_r) = (vec![0.0; block], vec![0.0; block]);
    proc.reset().expect("reset");
    proc.process(&mono, &mut out_l, &mut out_r, &FRONT)
        .expect("process");
    proc.flush(&mut out_l, &mut out_r)
        .expect("flush を 1 回だけ呼ぶ");
    proc.reset().expect("reset");
    let third = render(&mut proc, block, &input, &FRONT, Mode::Preserve).expect("3 回目");
    assert!(
        max_abs_diff(&first.left, &third.left) <= 1e-6,
        "打ち切り後の L の再現誤差"
    );
    assert!(
        max_abs_diff(&first.right, &third.right) <= 1e-6,
        "打ち切り後の R の再現誤差"
    );
}
