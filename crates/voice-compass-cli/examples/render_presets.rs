//! 同梱 preset のサンプル WAV とパラメータを作る（Issue #82）。
//!
//! `cargo run -p voice-compass-cli --features steam-audio --example render_presets -- <出力先>`
//!
//! 入力は `audio-core` の固定 seed の雑音（8 秒。Orbit の 1 周が入る長さ）なので、同じ環境では
//! 同じ出力になる。軌跡を持つ preset は軌跡を `<id>.keyframes.json` に書き、`--trajectory` と同じ
//! 経路で変換する（位置ログと軌跡の写しもできる）。
//! HRTF のないビルドでは、`--allow-test-engine` を付けたときだけ代替で作る（HRTF ではない）。

use std::error::Error;
use std::path::PathBuf;

use audio_core::fixtures::{NOISE_SEED, encode_wav_f32, noise};
use audio_io::Overwrite;
use voice_compass_cli::convert::TailMode;
use voice_compass_cli::engine::TestEnginePolicy;
use voice_compass_cli::job::{Placement, Request, render_file_with_chain};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let allowed = args.iter().any(|a| a == "--allow-test-engine");
    args.retain(|a| a != "--allow-test-engine");
    let [directory] = args.as_slice() else {
        return Err("使い方: render_presets <出力先> [--allow-test-engine]".into());
    };
    let directory = PathBuf::from(directory);
    std::fs::create_dir_all(&directory)?;
    let input = directory.join("input.wav");
    std::fs::write(&input, encode_wav_f32(&noise(384_000, NOISE_SEED)?)?)?;

    for preset in preset::bundled()? {
        let settings = preset.chain_settings();
        let output = directory.join(format!("{}.wav", preset.id()));
        let placement = match preset.trajectory_json()? {
            None => Placement::Fixed(preset.position()),
            Some(json) => {
                let path = directory.join(format!("{}.keyframes.json", preset.id()));
                std::fs::write(&path, json)?;
                Placement::Trajectory { path, log: None }
            }
        };
        let outcome = render_file_with_chain(
            &Request {
                input: input.clone(),
                output: output.clone(),
                placement,
                tail: TailMode::Preserve,
                gain: settings.master_gain,
                overwrite: Overwrite::Replace,
                engine_policy: if allowed {
                    TestEnginePolicy::Allow
                } else {
                    TestEnginePolicy::Deny
                },
            },
            &settings,
        )?;
        std::fs::write(
            directory.join(format!("{}.json", preset.id())),
            preset.to_json()?,
        )?;
        println!(
            "{}: engine {}, {} frames, peak {}",
            output.display(),
            outcome.engine,
            outcome.lengths.output_frames,
            outcome.peak
        );
    }
    Ok(())
}
