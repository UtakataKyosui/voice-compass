//! `vc-render`。モノラル WAV を指定方向のバイノーラル WAV にする（Issue #8、#46）。

mod args;

use std::io::Write as _;
use std::process::ExitCode;

use offline_render::engine::EngineKind;
use offline_render::job::{FailureKind, Outcome, render_file};

/// 引数と入力の誤りの終了コード。
const EXIT_INPUT: u8 = 2;
/// 読み書きの失敗の終了コード。
const EXIT_IO: u8 = 3;
/// DSP の失敗の終了コード。
const EXIT_DSP: u8 = 4;

fn report(outcome: &Outcome) -> String {
    serde_json::json!({
        "input_frames": outcome.lengths.input_frames,
        "output_frames": outcome.lengths.output_frames,
        "tail_frames": outcome.lengths.tail_frames,
        "peak": outcome.peak,
        "limited_samples": outcome.limited_samples,
        "engine": outcome.engine,
        "version": env!("CARGO_PKG_VERSION"),
    })
    .to_string()
}

fn print(text: &str) -> ExitCode {
    // 出力先が閉じていても panic しない。
    match writeln!(std::io::stdout(), "{text}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("エラー: 標準出力に書けません: {error}");
            ExitCode::from(EXIT_IO)
        }
    }
}

fn main() -> ExitCode {
    let request = match args::parse(std::env::args_os().skip(1)) {
        Ok(args::Command::Render(request)) => request,
        Ok(args::Command::Help) => return print(args::USAGE.trim_end()),
        Err(message) => {
            eprintln!("エラー: {message}\n\n{}", args::USAGE);
            return ExitCode::from(EXIT_INPUT);
        }
    };
    match render_file(&request) {
        Ok(outcome) => {
            if outcome.engine_kind == EngineKind::Test {
                eprintln!(
                    "警告: HRTF でない試験用の代替（{}）で変換しました。定位の確認には使えません",
                    outcome.engine
                );
            }
            print(&report(&outcome))
        }
        Err(error) => {
            eprintln!("エラー: {error}");
            ExitCode::from(match error.kind() {
                FailureKind::Input => EXIT_INPUT,
                // CLI は途中経過を受け取らないので、取消は起きない。
                FailureKind::Io | FailureKind::Cancelled => EXIT_IO,
                FailureKind::Dsp => EXIT_DSP,
            })
        }
    }
}
