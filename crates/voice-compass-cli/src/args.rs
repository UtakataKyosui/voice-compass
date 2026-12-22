//! `vc-render` の引数の解析。

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use audio_core::Params;
use audio_io::Overwrite;
use voice_compass_cli::convert::TailMode;
use voice_compass_cli::engine::TestEnginePolicy;
use voice_compass_cli::job::{Placement, Request};
use voice_compass_cli::output::GainDb;

pub(crate) const USAGE: &str = "\
使い方: vc-render render --input <path> --output <path> [オプション]

48kHz mono の WAV（PCM16 か float32）を、指定方向のバイノーラル WAV（2ch float32）にする。

  --input <path>       入力の WAV（必須）
  --output <path>      出力の WAV（必須）
  --azimuth <deg>      方位角。正面 0、右 +90、左 -90（既定 0）
  --elevation <deg>    仰角。-90〜90、上が +（既定 0）
  --distance <m>       距離。0.1〜10（既定 1）。1 より遠いと振幅が 1/距離になる
  --trajectory <json>  軌跡に従って位置を変える。--azimuth、--elevation、--distance とは同時に使えない
  --position-log <path>
                       block ごとの位置ログ（JSON Lines）の出力先。--trajectory のときだけ使える
                       （既定は出力の拡張子を positions.jsonl にしたパス）。軌跡の写しは、
                       出力の拡張子を trajectory.json にしたパスに書く
  --gain-db <db>       出力ゲイン。-60〜0（既定 -6）
  --tail <mode>        preserve（既定。残響を残す）か trim（入力と同じ長さ）
  --overwrite          既存の出力を置き換える
  --allow-test-engine  HRTF のないビルドで、HRTF でない試験用の代替を使う
  -h, --help           この説明を表示する

終了コード: 0 成功 / 2 引数・入力の誤り / 3 読み書きの失敗 / 4 DSP の失敗
";

/// 解析した指示。
#[derive(Debug)]
pub(crate) enum Command {
    Help,
    Render(Box<Request>),
}

/// 値を 1 つ取るオプション。
#[derive(Default)]
struct Values {
    input: Option<OsString>,
    output: Option<OsString>,
    azimuth: Option<OsString>,
    elevation: Option<OsString>,
    distance: Option<OsString>,
    gain_db: Option<OsString>,
    tail: Option<OsString>,
    trajectory: Option<OsString>,
    position_log: Option<OsString>,
}

impl Values {
    fn slot(&mut self, flag: &str) -> Option<&mut Option<OsString>> {
        match flag {
            "--input" => Some(&mut self.input),
            "--output" => Some(&mut self.output),
            "--azimuth" => Some(&mut self.azimuth),
            "--elevation" => Some(&mut self.elevation),
            "--distance" => Some(&mut self.distance),
            "--gain-db" => Some(&mut self.gain_db),
            "--tail" => Some(&mut self.tail),
            "--trajectory" => Some(&mut self.trajectory),
            "--position-log" => Some(&mut self.position_log),
            _ => None,
        }
    }
}

fn number(flag: &str, value: Option<OsString>, default: f32) -> Result<f32, String> {
    let Some(value) = value else {
        return Ok(default);
    };
    value
        .to_str()
        .and_then(|text| text.parse::<f32>().ok())
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("{flag} には数値を指定してください: {}", value.display()))
}

fn path(flag: &str, value: Option<OsString>) -> Result<PathBuf, String> {
    value
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("{flag} <path> が必要です"))
}

/// 固定方向の引数か、軌跡の引数のどちらかを位置の指定にする。
fn placement(values: &mut Values) -> Result<Placement, String> {
    let (azimuth, elevation, distance) = (
        values.azimuth.take(),
        values.elevation.take(),
        values.distance.take(),
    );
    let log = values
        .position_log
        .take()
        .map(|value| path("--position-log", Some(value)))
        .transpose()?;
    let Some(trajectory) = values.trajectory.take() else {
        if log.is_some() {
            return Err("--position-log は --trajectory と一緒に指定してください".to_owned());
        }
        return Ok(Placement::Fixed(Params {
            azimuth_deg: number("--azimuth", azimuth, 0.0)?,
            elevation_deg: number("--elevation", elevation, 0.0)?,
            distance_m: number("--distance", distance, 1.0)?,
        }));
    };
    // 片方を黙って無視しない。
    if azimuth.is_some() || elevation.is_some() || distance.is_some() {
        return Err(
            "--trajectory は --azimuth、--elevation、--distance と同時に指定できません".to_owned(),
        );
    }
    Ok(Placement::Trajectory {
        path: path("--trajectory", Some(trajectory))?,
        log,
    })
}

/// program 名を除いた引数を解析する。
///
/// # Errors
/// 未知の引数、値の欠落や重複、範囲外の値。
pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    match args
        .next()
        .as_deref()
        .map(OsStr::to_string_lossy)
        .as_deref()
    {
        Some("render") => {}
        Some("-h" | "--help") => return Ok(Command::Help),
        Some(other) => return Err(format!("未知のコマンドです: {other}")),
        None => return Err("コマンドがありません".to_owned()),
    }

    let mut values = Values::default();
    let mut overwrite = Overwrite::Deny;
    let mut engine_policy = TestEnginePolicy::Deny;
    while let Some(arg) = args.next() {
        let flag = arg.to_string_lossy();
        match flag.as_ref() {
            "-h" | "--help" => return Ok(Command::Help),
            "--overwrite" => overwrite = Overwrite::Replace,
            "--allow-test-engine" => engine_policy = TestEnginePolicy::Allow,
            name => {
                let slot = values
                    .slot(name)
                    .ok_or_else(|| format!("未知の引数です: {name}"))?;
                let value = args
                    .next()
                    .ok_or_else(|| format!("{name} の値がありません"))?;
                if slot.replace(value).is_some() {
                    return Err(format!("{name} が 2 回指定されています"));
                }
            }
        }
    }

    let tail = match values
        .tail
        .as_deref()
        .map(OsStr::to_string_lossy)
        .as_deref()
    {
        None | Some("preserve") => TailMode::Preserve,
        Some("trim") => TailMode::Trim,
        Some(other) => return Err(format!("--tail は preserve か trim です: {other}")),
    };
    let placement = placement(&mut values)?;
    let gain = match values.gain_db {
        None => GainDb::default(),
        value => GainDb::new(number("--gain-db", value, 0.0)?)
            .map_err(|_| "--gain-db は -60〜0 です".to_owned())?,
    };
    Ok(Command::Render(Box::new(Request {
        input: path("--input", values.input)?,
        output: path("--output", values.output)?,
        placement,
        tail,
        gain,
        overwrite,
        engine_policy,
    })))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use audio_core::Params;
    use audio_io::Overwrite;
    use voice_compass_cli::convert::TailMode;
    use voice_compass_cli::engine::TestEnginePolicy;
    use voice_compass_cli::job::{Placement, Request};
    use voice_compass_cli::output::GainDb;

    use super::{Command, parse};

    fn args(text: &str) -> Vec<OsString> {
        text.split_whitespace().map(OsString::from).collect()
    }

    fn request(text: &str) -> Request {
        match parse(args(text)) {
            Ok(Command::Render(request)) => *request,
            other => panic!("{text}: {other:?}"),
        }
    }

    fn fixed(azimuth_deg: f32, elevation_deg: f32, distance_m: f32) -> Placement {
        Placement::Fixed(Params {
            azimuth_deg,
            elevation_deg,
            distance_m,
        })
    }

    #[test]
    fn defaults_are_front_one_metre_minus_6_db_preserve() {
        let r = request("render --input a.wav --output b.wav");
        assert_eq!(r.placement, fixed(0.0, 0.0, 1.0), "正面 1m");
        assert_eq!(r.gain, GainDb::default(), "-6dB");
        assert_eq!(r.tail, TailMode::Preserve, "preserve");
        assert_eq!(r.overwrite, Overwrite::Deny, "上書きしない");
        assert_eq!(r.engine_policy, TestEnginePolicy::Deny, "代替を使わない");
    }

    #[test]
    fn all_options_are_parsed_including_negative_values() {
        let r = request(
            "render --input a.wav --output b.wav --azimuth -90 --elevation -10 --distance 2 \
             --gain-db -60 --tail trim --overwrite --allow-test-engine",
        );
        assert_eq!(r.placement, fixed(-90.0, -10.0, 2.0), "位置");
        assert_eq!(r.tail, TailMode::Trim, "trim");
        assert_eq!(r.overwrite, Overwrite::Replace, "上書き");
        assert_eq!(r.engine_policy, TestEnginePolicy::Allow, "代替");
    }

    #[test]
    fn invalid_arguments_are_rejected() {
        let base = "render --input a.wav --output b.wav";
        let mut cases = vec![
            String::new(),
            "convert".to_owned(),
            "render".to_owned(),
            "render --input a.wav".to_owned(),
            "render --output b.wav".to_owned(),
        ];
        cases.extend(
            [
                "--unknown 1",
                "--trajectory path.json --azimuth 0",
                "--trajectory path.json --elevation 0",
                "--trajectory path.json --distance 1",
                "--position-log log.jsonl",
                "--azimuth",
                "--azimuth east",
                "--azimuth NaN",
                "--elevation inf",
                "--gain-db 3",
                "--gain-db -61",
                "--tail cut",
                "--input c.wav",
            ]
            .map(|extra| format!("{base} {extra}")),
        );
        for text in cases {
            assert!(parse(args(&text)).is_err(), "{text:?} は拒否する");
        }
    }

    #[test]
    fn a_trajectory_replaces_the_fixed_position() {
        let r = request("render --input a.wav --output b.wav --trajectory t.json");
        assert_eq!(
            r.placement,
            Placement::Trajectory {
                path: "t.json".into(),
                log: None
            },
            "軌跡"
        );
        let r = request(
            "render --input a.wav --output b.wav --trajectory t.json --position-log p.jsonl",
        );
        assert_eq!(
            r.placement,
            Placement::Trajectory {
                path: "t.json".into(),
                log: Some("p.jsonl".into())
            },
            "ログの指定"
        );
    }

    #[test]
    fn help_is_recognised() {
        for text in ["-h", "--help", "render --help"] {
            assert!(matches!(parse(args(text)), Ok(Command::Help)), "{text}");
        }
    }
}
