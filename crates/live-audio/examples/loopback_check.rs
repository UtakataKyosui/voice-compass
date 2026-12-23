//! 仮想ループバックデバイスの左右の往復を確かめる（Issue #97、docs/spikes/blackhole-2ch.md）。
//!
//! `cargo run -p live-audio --example loopback_check -- <入力の device-id> <出力の device-id>`
//!
//! ID は `list_devices` の表示を使う。出力へ 440Hz、-20 dBFS の試験信号を流すので、スピーカーや
//! ヘッドホンを出力に指定しない。開くと OS 側のデバイスのサンプルレートが 48kHz に変わることがある。

use std::time::Duration;

use audio_core::gain_to_db;
use live_audio::{CpalBackend, Ear, LoopbackProbe, Observation, judge_loopback};

/// 送る側を変えてから観測を始めるまで。前の側の音を観測に含めない。
const SETTLE: Duration = Duration::from_millis(500);

/// 1 つの側を観測する長さ。
const MEASURE: Duration = Duration::from_secs(1);

fn observe(probe: &LoopbackProbe, side: Option<Ear>, label: &str) -> Observation {
    probe.send(side);
    std::thread::sleep(SETTLE);
    let _ = probe.take();
    std::thread::sleep(MEASURE);
    let seen = probe.take();
    println!(
        "{label}: 左 {:>7.1} dBFS / 右 {:>7.1} dBFS / 入力 {} frames / 出力 {} frames",
        gain_to_db(seen.peak[0]),
        gain_to_db(seen.peak[1]),
        seen.input_frames,
        seen.output_frames
    );
    seen
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        return Err("入力と出力の device-id を指定してください（list_devices で確かめる）".into());
    };
    let mut probe = LoopbackProbe::open(&CpalBackend, &input, &output)?;
    println!("入力 {:?}", probe.input_spec());
    println!("出力 {:?}", probe.output_spec());
    probe.start()?;
    let silent = observe(&probe, None, "無音を送る");
    let left = observe(&probe, Some(Ear::Left), "左へ送る  ");
    let right = observe(&probe, Some(Ear::Right), "右へ送る  ");
    let errors = probe.take_errors();
    probe.stop()?;

    let problems = judge_loopback(&silent, &left, &right);
    for problem in &problems {
        println!("問題: {problem}");
    }
    for (direction, kind) in &errors {
        println!("{direction}の異常: {kind:?}");
    }
    if problems.is_empty() && errors.is_empty() {
        println!("左右の往復を確認しました（この 2 つの ID、今の OS の設定で）");
        Ok(())
    } else {
        Err("左右の往復を確認できませんでした".into())
    }
}
