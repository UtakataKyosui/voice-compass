//! テスト信号 fixture を生成する。ネットワークは使わない。
//!
//! 使い方: `cargo run -p audio-core --example generate_fixtures -- fixtures/audio [manifest のパス]`
//! manifest のパスを省略すると `<出力先>/manifest.json` に書く。

use audio_core::fixtures::{generate_all, manifest_json};
use std::path::PathBuf;
use std::process::ExitCode;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let out_dir = PathBuf::from(args.next().ok_or("出力先ディレクトリを指定する")?);
    let manifest_path = args
        .next()
        .map_or_else(|| out_dir.join("manifest.json"), PathBuf::from);
    std::fs::create_dir_all(&out_dir)?;
    let fixtures = generate_all()?;
    for f in &fixtures {
        std::fs::write(out_dir.join(f.file_name()), &f.wav)?;
    }
    std::fs::write(&manifest_path, manifest_json(&fixtures))?;
    println!("{} 件を {} に生成した", fixtures.len(), out_dir.display());
    for f in &fixtures {
        println!("{} {}", f.sha256(), f.file_name());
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
