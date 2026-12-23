//! 音響回帰テスト（Issue #102）の固定入力を生成する。
//!
//! 正本は commit 済みの `tests/fixtures/regression/input.wav` で、この生成器は作り方の記録である。
//! 入力を変えると全 baseline の作り直しになるので、手順は
//! `tests/fixtures/regression/README.md` に従う。
//!
//! 使い方: `cargo run -p audio-core --example generate_regression_input -- <出力の WAV>`

use audio_core::fixtures::{
    NOISE_SEED, SAMPLE_RATE, encode_wav_pcm16, impulse, noise, silence, sine_1khz, to_pcm16,
};
use std::process::ExitCode;

/// 無音 0.25 秒、雑音 1 秒、1kHz 正弦波 0.25 秒、インパルス 1 つを含む無音 0.5 秒の順。計 2 秒。
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args_os()
        .nth(1)
        .ok_or("出力先の WAV を指定する")?;
    let quarter = SAMPLE_RATE / 4;
    let samples = [
        silence(quarter),
        noise(SAMPLE_RATE, NOISE_SEED)?,
        sine_1khz(quarter),
        impulse(quarter),
        silence(quarter),
    ]
    .concat();
    std::fs::write(out, encode_wav_pcm16(&to_pcm16(&samples))?)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::FAILURE
        }
    }
}
