//! HRTF を除いた chain の 1 block の処理時間と、遅延と tail を測る（Issue #79、design の D9）。
//!
//! HRTF の代わりに、入力を左右にそのまま写す processor を使う。結果は実行した機械の値で、
//! 基準実機の合否には使わない。
//!
//! `cargo run --release -p effects --example effects_bench`

use std::time::{Duration, Instant};

use audio_core::{AudioError, AudioProcessor, FlushResult, FlushStatus, Params, Timing};
use effects::{Chain, ChainSettings, EqSettings, ReverbWet};

const BLOCK: usize = 256;
const WARMUP_BLOCKS: usize = 1_000;
const BLOCKS: usize = 50_000;

struct Passthrough;

impl AudioProcessor for Passthrough {
    fn timing(&self) -> Timing {
        Timing {
            latency_frames: 0,
            tail_frames: 0,
        }
    }

    fn prepare(&mut self, _: u32, _: usize) -> Result<(), AudioError> {
        Ok(())
    }

    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        _: &Params,
    ) -> Result<(), AudioError> {
        left.copy_from_slice(mono);
        right.copy_from_slice(mono);
        Ok(())
    }

    fn flush(&mut self, _: &mut [f32], _: &mut [f32]) -> Result<FlushResult, AudioError> {
        Ok(FlushResult {
            valid_frames: 0,
            status: FlushStatus::Complete,
        })
    }

    fn reset(&mut self) -> Result<(), AudioError> {
        Ok(())
    }
}

/// EQ を替え続けるかどうか。
#[derive(Clone, Copy, PartialEq)]
enum Change {
    None,
    /// crossfade が常に動くように、切り替え続ける。
    EveryFourBlocks,
}

fn measure(name: &str, settings: ChainSettings, change: Change) -> Result<(), AudioError> {
    let mut chain = Chain::new(Box::new(Passthrough), settings);
    chain.prepare(48_000, BLOCK)?;
    let params = Params {
        azimuth_deg: 90.0,
        elevation_deg: 0.0,
        distance_m: 1.0,
    };
    // limiter が働く大きさの、周期の合わない 2 つの正弦波。
    let input: Vec<f32> = (0..BLOCK * 64)
        .map(|i| {
            let t = f32::from(u16::try_from(i).unwrap_or(u16::MAX));
            0.6 * (t * 0.013).sin() + 0.4 * (t * 0.71).sin()
        })
        .collect();
    let (mut left, mut right) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    let mut times = Vec::with_capacity(BLOCKS);
    let eqs = [EqSettings::new(6.0, 6.0)?, EqSettings::new(-6.0, -6.0)?];
    for index in 0..WARMUP_BLOCKS + BLOCKS {
        let mono = &input[(index % 64) * BLOCK..][..BLOCK];
        if change == Change::EveryFourBlocks && index % 4 == 0 {
            chain.set_eq(eqs[(index / 4) % 2])?;
        }
        let start = Instant::now();
        chain.process(mono, &mut left, &mut right, &params)?;
        let elapsed = start.elapsed();
        if index >= WARMUP_BLOCKS {
            times.push(elapsed);
        }
    }
    // EQ を替えると tail が増えるので、計測の後に読む。
    let timing = chain.timing();
    times.sort_unstable();
    let micros = |d: Duration| d.as_secs_f64() * 1e6;
    let percentile = |permille: usize| micros(times[(times.len() - 1) * permille / 1000]);
    println!(
        "| {name} | {} | {} | {:.1} | {:.1} | {:.1} |",
        timing.latency_frames,
        timing.tail_frames,
        percentile(500),
        percentile(999),
        percentile(1000),
    );
    Ok(())
}

fn main() -> Result<(), AudioError> {
    println!("| 設定 | latency (frames) | tail (frames) | p50 (µs) | p99.9 (µs) | 最悪 (µs) |");
    println!("| --- | --- | --- | --- | --- | --- |");
    let off = ChainSettings::default();
    let on = ChainSettings {
        reverb: ReverbWet::new(0.15)?,
        ..off
    };
    measure("reverb OFF", off, Change::None)?;
    measure("reverb ON", on, Change::None)?;
    measure("reverb OFF + EQ crossfade", off, Change::EveryFourBlocks)?;
    measure("reverb ON + EQ crossfade", on, Change::EveryFourBlocks)?;
    Ok(())
}
