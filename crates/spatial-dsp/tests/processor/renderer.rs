//! `docs/AUDIO_PIPELINE.md` の 5 節の offline renderer を、テスト用に最小限で再現する。
//!
//! 入力を `block_frames` ごとに区切って（最終 block だけゼロ padding）`process` に渡し、
//! 必要長 `L + N + T` に足りない分だけ `flush` を呼び、先頭 `L` frames を捨てて切り出す。

use audio_core::{AudioError, AudioProcessor, ErrorCode, FlushStatus, Params};

/// 切り出し方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// 長さ `N + T`。
    Preserve,
    /// 長さ `N`。
    Trim,
}

/// 描画結果。
#[derive(Debug)]
pub(crate) struct Rendered {
    pub(crate) left: Vec<f32>,
    pub(crate) right: Vec<f32>,
    /// `process` が出した frames（`P`）。
    pub(crate) processed_frames: usize,
}

/// 準備済みの processor で、`input`（mono、finite、`[-1, 1]`）を描画する。
pub(crate) fn render<P: AudioProcessor>(
    processor: &mut P,
    block_frames: usize,
    input: &[f32],
    params: &Params,
    mode: Mode,
) -> Result<Rendered, AudioError> {
    let timing = processor.timing();
    let n = input.len();
    let need = match mode {
        Mode::Preserve => timing.latency_frames + n + timing.tail_frames,
        Mode::Trim => timing.latency_frames + n,
    };

    let mut stream_l = Vec::new();
    let mut stream_r = Vec::new();
    let mut block = vec![0.0_f32; block_frames];
    let mut left = vec![0.0_f32; block_frames];
    let mut right = vec![0.0_f32; block_frames];
    for chunk in input.chunks(block_frames) {
        block.fill(0.0);
        block[..chunk.len()].copy_from_slice(chunk);
        processor.process(&block, &mut left, &mut right, params)?;
        stream_l.extend_from_slice(&left);
        stream_r.extend_from_slice(&right);
    }
    let processed_frames = stream_l.len();

    while stream_l.len() < need {
        let result = processor.flush(&mut left, &mut right)?;
        stream_l.extend_from_slice(&left[..result.valid_frames]);
        stream_r.extend_from_slice(&right[..result.valid_frames]);
        if result.status == FlushStatus::Complete {
            break;
        }
    }
    if stream_l.len() < need {
        // 契約では、必要長に達する前に Complete にはならない。
        return Err(AudioError::new(ErrorCode::BufferLength));
    }
    let start = timing.latency_frames;
    Ok(Rendered {
        left: stream_l[start..need].to_vec(),
        right: stream_r[start..need].to_vec(),
        processed_frames,
    })
}

/// `input` の後ろにゼロ block を `extra_blocks` 個足して `process` だけで流した、全ストリーム。
/// flush を使わない基準で、flush が応答を切り捨てていないかの比較に使う。
#[cfg(feature = "steam-audio")]
pub(crate) fn render_by_zero_extension<P: AudioProcessor>(
    processor: &mut P,
    block_frames: usize,
    input: &[f32],
    params: &Params,
    extra_blocks: usize,
) -> Result<(Vec<f32>, Vec<f32>), AudioError> {
    let mut stream_l = Vec::new();
    let mut stream_r = Vec::new();
    let mut block = vec![0.0_f32; block_frames];
    let mut left = vec![0.0_f32; block_frames];
    let mut right = vec![0.0_f32; block_frames];
    let chunks = input
        .chunks(block_frames)
        .chain(std::iter::repeat_n(&[][..], extra_blocks));
    for chunk in chunks {
        block.fill(0.0);
        block[..chunk.len()].copy_from_slice(chunk);
        processor.process(&block, &mut left, &mut right, params)?;
        stream_l.extend_from_slice(&left);
        stream_r.extend_from_slice(&right);
    }
    Ok((stream_l, stream_r))
}
