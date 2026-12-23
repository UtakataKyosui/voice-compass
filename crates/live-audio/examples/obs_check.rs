//! 録画を経由した左右の確認（Issue #98、docs/OBS.md）。
//!
//! - `cargo run -p live-audio --example obs_check -- play <出力の device-id>`
//!   左だけの短い音を 3 回、右だけを 3 回、7 秒で鳴らす。
//! - `cargo run -p live-audio --example obs_check -- analyze <録音.wav>`
//!   録音（48kHz、2ch、float32 か PCM16 の WAV）の左右、mono 化、二重音を判定する。
//! - `cargo run -p live-audio --example obs_check -- write <出力.wav>`
//!   送る信号をそのまま WAV にする。`analyze` の確かめに使う。既存のファイルは上書きしない。

use std::time::Duration;

use audio_core::gain_to_db;
use live_audio::{
    BurstSignal, CpalBackend, PATTERN_FRAMES, SAMPLE_RATE_HZ, StereoSource, find_bursts,
    judge_recording, open_output,
};

type AnyError = Box<dyn std::error::Error>;

fn play(device: &str) -> Result<(), AnyError> {
    let mut stream = open_output(&CpalBackend, Some(device), BurstSignal::default())?;
    println!("{:?}", stream.spec);
    stream.handle.start()?;
    std::thread::sleep(
        Duration::from_secs(PATTERN_FRAMES / u64::from(SAMPLE_RATE_HZ))
            + Duration::from_millis(500),
    );
    stream.handle.stop()?;
    let errors = stream.errors.take();
    if errors.is_empty() {
        println!("再生しました");
        Ok(())
    } else {
        Err(format!("再生中の異常: {errors:?}").into())
    }
}

fn read(path: &str) -> Result<Vec<[f32; 2]>, AnyError> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    if spec.channels != 2 || spec.sample_rate != SAMPLE_RATE_HZ {
        return Err(format!(
            "48kHz、2ch の WAV が必要です（{}Hz、{}ch）。1ch なら録画が mono です",
            spec.sample_rate, spec.channels
        )
        .into());
    }
    let samples: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => reader.samples::<f32>().collect::<Result<_, _>>()?,
        (hound::SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .map(|sample| sample.map(|value| f32::from(value) / 32_768.0))
            .collect::<Result<_, _>>()?,
        (format, bits) => return Err(format!("対応外の形式です: {format:?} {bits}bit").into()),
    };
    Ok(samples.as_chunks::<2>().0.to_vec())
}

fn analyze(path: &str) -> Result<(), AnyError> {
    let bursts = find_bursts(&read(path)?);
    for (index, burst) in bursts.iter().enumerate() {
        println!(
            "{:>2} 個目: {:>6.2}s から {:>4}ms / 左 {:>7.1} dBFS / 右 {:>7.1} dBFS",
            index + 1,
            f64::from(u32::try_from(burst.start)?) / f64::from(SAMPLE_RATE_HZ),
            burst.frames * 1_000 / u64::from(SAMPLE_RATE_HZ),
            gain_to_db(burst.peak[0]),
            gain_to_db(burst.peak[1])
        );
    }
    let problems = judge_recording(&bursts);
    for problem in &problems {
        println!("問題: {problem}");
    }
    if problems.is_empty() {
        println!("左右の入れ替わり、mono 化、30ms 以上ずれた二重音は見つかりません");
        Ok(())
    } else {
        Err("録音に問題があります".into())
    }
}

fn write(path: &str) -> Result<(), AnyError> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE_HZ,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let file = std::fs::File::create_new(path)?;
    let mut writer = hound::WavWriter::new(std::io::BufWriter::new(file), spec)?;
    let mut result = Ok(());
    BurstSignal::default().pull(usize::try_from(PATTERN_FRAMES)?, |frame| {
        for sample in frame {
            if result.is_ok() {
                result = writer.write_sample(sample);
            }
        }
    });
    result?;
    writer.finalize()?;
    println!("書きました: {path}");
    Ok(())
}

fn main() -> Result<(), AnyError> {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("play"), Some(device)) => play(&device),
        (Some("analyze"), Some(path)) => analyze(&path),
        (Some("write"), Some(path)) => write(&path),
        _ => Err("play <device-id> か analyze <wav> か write <wav> を指定してください".into()),
    }
}
