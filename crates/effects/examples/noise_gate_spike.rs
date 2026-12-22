//! ノイズ除去の Spike（Issue #80）。自前の gate と無処理を合成信号で比べる。
//!
//! gate は製品の chain に入れない。しきい値などは比較のための実験値で、合格基準ではない。
//!
//! `cargo run --release -p effects --example noise_gate_spike`

use std::time::Instant;

use audio_core::fixtures::{AMPLITUDE, FixtureError, NOISE_SEED, noise};

const RATE: f32 = 48_000.0;
/// 全体の長さ（frames）。8 秒。
const FRAMES: u32 = 384_000;
/// 減衰する音を鳴らす間隔（frames）。1 秒。
const PERIOD: usize = 48_000;
const BLOCK: usize = 256;

/// peak の包絡線がしきい値を超えると開く gate。
struct Gate {
    threshold: f32,
    envelope: f32,
    gain: f32,
    open: bool,
    /// 開閉した回数。
    transitions: u32,
}

/// 時定数 `seconds` の 1 frame 分の追従率。
fn follow(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * RATE)).exp()
}

impl Gate {
    fn new(threshold_db: f32) -> Self {
        Self {
            threshold: 10.0_f32.powf(threshold_db / 20.0),
            envelope: 0.0,
            gain: 0.0,
            open: false,
            transitions: 0,
        }
    }

    /// `block` に gate を掛け、frame ごとの gain を `on_gain` へ渡す。
    fn process(&mut self, block: &mut [f32], mut on_gain: impl FnMut(f32)) {
        let (decay, attack, release) = (follow(0.010), follow(0.001), follow(0.050));
        for x in block {
            self.envelope = x.abs().max(self.envelope * (1.0 - decay));
            let open = self.envelope >= self.threshold;
            if open != self.open {
                self.open = open;
                self.transitions += 1;
            }
            let (target, rate) = if open { (1.0, attack) } else { (0.0, release) };
            self.gain += (target - self.gain) * rate;
            *x *= self.gain;
            on_gain(self.gain);
        }
    }
}

/// 1 秒ごとに鳴る、peak が `level_db` の減衰する 2kHz の音（タッピングの代わり）。
fn detail(level_db: f32) -> Vec<f32> {
    let peak = 10.0_f32.powf(level_db / 20.0);
    let frames = usize::try_from(FRAMES).unwrap_or(0);
    (0..frames)
        .map(|i| {
            let t = f32::from(u16::try_from(i % PERIOD).unwrap_or(u16::MAX)) / RATE;
            peak * (-t / 0.08).exp() * (std::f32::consts::TAU * 2_000.0 * t).sin()
        })
        .collect()
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|&v| f64::from(v) * f64::from(v)).sum()
}

/// 処理の前後の energy 比（線形）。
struct Change {
    /// 各周期の前半の、雑音のない音の残り具合。
    sound: f64,
    /// 各周期の後半（音が消えた区間）の、雑音の残り具合。
    noise: f64,
}

/// `x` に frame ごとの gain を掛けた信号。
fn gated(x: &[f32], gains: &[f32]) -> Vec<f32> {
    x.iter().zip(gains).map(|(v, g)| v * g).collect()
}

/// frame ごとの `gains` を掛けたときの変化。無処理も gate もこの関数で測る。
fn change(gains: &[f32], clean: &[f32], mixed: &[f32]) -> Change {
    let (mut kept, mut total, mut quiet_out, mut quiet_in) = (0.0, 0.0, 0.0, 0.0);
    for ((gain, sound), mix) in gains
        .chunks(PERIOD)
        .zip(clean.chunks(PERIOD))
        .zip(mixed.chunks(PERIOD))
    {
        let half = PERIOD / 2;
        // 音は、混ぜた出力ではなく gain を掛けた雑音のない成分で測る。
        // 出力全体で測ると、残った雑音の energy が失われた音を埋めてしまう。
        kept += energy(&gated(&sound[..half], &gain[..half]));
        total += energy(&sound[..half]);
        quiet_out += energy(&gated(&mix[half..], &gain[half..]));
        quiet_in += energy(&mix[half..]);
    }
    Change {
        sound: kept / total,
        noise: quiet_out / quiet_in,
    }
}

/// エネルギー比の dB。出力が完全な 0 なら「全消失」。
fn db(ratio: f64) -> String {
    if ratio > 0.0 {
        format!("{:.1}", 10.0 * ratio.log10())
    } else {
        "全消失".to_owned()
    }
}

fn main() -> Result<(), FixtureError> {
    // 一様雑音の背景。peak が -60dBFS。
    let floor: Vec<f32> = noise(FRAMES, NOISE_SEED)?
        .iter()
        .map(|v| v / AMPLITUDE * 0.001)
        .collect();

    println!(
        "| 音の peak | gate のしきい値 | 音のエネルギーの変化 (dB) | 無音区間の雑音の変化 (dB) | 開閉の回数 |"
    );
    println!("| --- | --- | --- | --- | --- |");
    for level in [-55.0, -45.0, -30.0] {
        let clean = detail(level);
        let mixed: Vec<f32> = clean.iter().zip(&floor).map(|(a, b)| a + b).collect();
        let untouched = change(&vec![1.0; mixed.len()], &clean, &mixed);
        println!(
            "| {level} dBFS | 無処理 | {} | {} | 0 |",
            db(untouched.sound),
            db(untouched.noise)
        );
        for threshold in [-55.0, -50.0, -40.0] {
            let mut gate = Gate::new(threshold);
            let mut output = mixed.clone();
            let mut gains = Vec::with_capacity(mixed.len());
            output
                .chunks_mut(BLOCK)
                .for_each(|b| gate.process(b, |g| gains.push(g)));
            let result = change(&gains, &clean, &mixed);
            println!(
                "| {level} dBFS | {threshold} dBFS | {} | {} | {} |",
                db(result.sound),
                db(result.noise),
                gate.transitions
            );
        }
    }

    let mut gate = Gate::new(-50.0);
    let mut block = vec![0.0; BLOCK];
    let blocks = 100_000_u32;
    let source = detail(-30.0);
    let start = Instant::now();
    for chunk in source
        .chunks(BLOCK)
        .cycle()
        .take(usize::try_from(blocks).unwrap_or(0))
    {
        block[..chunk.len()].copy_from_slice(chunk);
        gate.process(std::hint::black_box(&mut block), |_| {});
    }
    println!(
        "\ngate の処理時間（256 frames の平均）: {:.2} µs",
        start.elapsed().as_secs_f64() * 1e6 / f64::from(blocks)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 雑音入りの 1 周期。音は前半、後半は雑音だけになる。
    fn signals() -> (Vec<f32>, Vec<f32>) {
        let clean: Vec<f32> = (0..PERIOD)
            .map(|i| if i < PERIOD / 2 { 0.01 } else { 0.0 })
            .collect();
        let mixed = clean.iter().map(|v| v + 0.01).collect();
        (clean, mixed)
    }

    #[test]
    fn untouched_signal_reports_no_change() {
        let (clean, mixed) = signals();
        let result = change(&vec![1.0; PERIOD], &clean, &mixed);
        assert!(
            (result.sound - 1.0).abs() < 1e-9,
            "無処理の音の比が 1 でない: {}",
            result.sound
        );
        assert!(
            (result.noise - 1.0).abs() < 1e-9,
            "無処理の雑音の比が 1 でない: {}",
            result.noise
        );
    }

    #[test]
    fn residual_noise_does_not_hide_lost_sound() {
        let (clean, mixed) = signals();
        let result = change(&vec![0.5; PERIOD], &clean, &mixed);
        assert!(
            (result.sound - 0.25).abs() < 1e-9,
            "gain 0.5 の音の比が 0.25 でない: {}",
            result.sound
        );
        assert!(
            (result.noise - 0.25).abs() < 1e-9,
            "gain 0.5 の雑音の比が 0.25 でない: {}",
            result.noise
        );
    }
}
