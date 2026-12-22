//! 近接感の `PoC` の比較用 WAV を作る（Issue #76、e04-asmr-dsp の effect-evaluation）。
//!
//! 左右耳元（方位 ±90°、距離 0.2m）で EQ の案ごとに変換し、全ファイルの実効値を揃えて書き出す。
//! 手順と記録は `docs/spikes/proximity-poc.md`。
//!
//! `cargo run -p voice-compass-cli --features steam-audio --example proximity_poc -- \
//!     <入力 WAV> <出力ディレクトリ> [low,high ...]`
//!
//! EQ の案（dB）を省くと、平坦（0,0）と同梱 preset の Whisper（2,-1）を比べる。
//! HRTF のないビルドでは失敗する。

use std::error::Error;
use std::path::PathBuf;

use audio_core::Params;
use audio_io::{WavReader, WavWriter, WriteOptions};
use effects::{Chain, ChainSettings, EqSettings};
use voice_compass_cli::convert::{FrameSink, RenderError, TailMode, convert};
use voice_compass_cli::engine::{self, TestEnginePolicy};

#[derive(Default)]
struct Stereo {
    left: Vec<f32>,
    right: Vec<f32>,
}

impl FrameSink for Stereo {
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), RenderError> {
        self.left.extend_from_slice(left);
        self.right.extend_from_slice(right);
        Ok(())
    }
}

impl Stereo {
    /// 左右をまとめた実効値。
    fn rms(&self) -> f32 {
        let (sum, count) = self
            .left
            .iter()
            .chain(&self.right)
            .fold((0.0_f64, 0.0_f64), |(sum, count), &v| {
                (sum + f64::from(v) * f64::from(v), count + 1.0)
            });
        let rms = (sum / count).sqrt();
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "f64 から f32 への TryFrom はない。丸めるだけである"
        )]
        let rms = rms as f32;
        rms
    }
}

fn parse_eq(text: &str) -> Result<EqSettings, Box<dyn Error>> {
    let (low, high) = text
        .split_once(',')
        .ok_or("EQ の案は low,high の形にする")?;
    Ok(EqSettings::new(low.parse()?, high.parse()?)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "使い方: proximity_poc <入力 WAV> <出力ディレクトリ> [low,high ...]";
    let input = PathBuf::from(args.next().ok_or(usage)?);
    let directory = PathBuf::from(args.next().ok_or(usage)?);
    let mut variants = args
        .map(|text| parse_eq(&text))
        .collect::<Result<Vec<_>, _>>()?;
    if variants.is_empty() {
        variants = vec![EqSettings::default(), EqSettings::new(2.0, -1.0)?];
    }

    let mut rendered = Vec::new();
    for eq in &variants {
        for (side, azimuth_deg) in [("left", -90.0), ("right", 90.0)] {
            let settings = ChainSettings {
                eq: *eq,
                ..ChainSettings::default()
            };
            let mut engine = engine::create_with(TestEnginePolicy::Deny, &|hrtf| {
                Box::new(Chain::new(hrtf, settings))
            })?;
            let mut params = Params {
                azimuth_deg,
                elevation_deg: 0.0,
                distance_m: 0.2,
            };
            let mut reader = WavReader::open(&input)?;
            let mut output = Stereo::default();
            convert(
                &mut reader,
                engine.processor.as_mut(),
                &mut params,
                TailMode::Preserve,
                &mut output,
            )?;
            let name = format!("{side}_low{}_high{}.wav", eq.low_db(), eq.high_db());
            rendered.push((name, output));
        }
    }

    // 一番小さい実効値に揃える。下げるだけなので ceiling を超えない。
    let target = rendered
        .iter()
        .map(|(_, output)| output.rms())
        .fold(f32::INFINITY, f32::min);
    if !(target.is_finite() && target > 0.0) {
        return Err("入力が無音で、実効値を揃えられない".into());
    }
    std::fs::create_dir_all(&directory)?;
    for (name, mut output) in rendered {
        let gain = target / output.rms();
        for v in output.left.iter_mut().chain(&mut output.right) {
            *v *= gain;
        }
        let path = directory.join(name);
        let mut writer = WavWriter::create(&path, WriteOptions::default())?;
        writer.write(&output.left, &output.right)?;
        writer.finalize()?;
        println!("{}（{:.2} dB）", path.display(), 20.0 * gain.log10());
    }
    Ok(())
}
