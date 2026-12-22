//! 聴感テスト（Issue #59）の入力を生成する。信号は #21 の fixture と同じ雑音と無音で、
//! 軌跡の長さ（4 秒、8 秒）に合わせて長くする。
//!
//! 使い方: `cargo run -p audio-core --example generate_listening_inputs -- <出力先>`

use audio_core::fixtures::{NOISE_SEED, SAMPLE_RATE, encode_wav_f32, noise, sha256_hex, silence};
use std::path::PathBuf;
use std::process::ExitCode;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("出力先ディレクトリを指定する")?,
    );
    std::fs::create_dir_all(&out_dir)?;
    let inputs = [
        ("noise_4s", noise(4 * SAMPLE_RATE, NOISE_SEED)?),
        ("noise_8s", noise(8 * SAMPLE_RATE, NOISE_SEED)?),
        ("silence_4s", silence(4 * SAMPLE_RATE)),
    ];
    for (name, samples) in &inputs {
        let wav = encode_wav_f32(samples)?;
        let file = out_dir.join(format!("{name}.wav"));
        std::fs::write(&file, &wav)?;
        println!("{} {}", sha256_hex(&wav), file.display());
    }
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
