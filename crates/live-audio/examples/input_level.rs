//! 実機の入力レベルを 1 秒ごとに表示する。
//!
//! `cargo run -p live-audio --example input_level -- [秒数] [ch] [device-id]`

use std::time::Duration;

use live_audio::{CpalBackend, DiscardSink, InputChannel, open_input};

fn to_dbfs(linear: f32) -> f32 {
    audio_core::gain_to_db(linear)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let seconds: u64 = args.next().map_or(Ok(10), |v| v.parse())?;
    let channel = match args.next() {
        Some(value) => InputChannel::new(value.parse()?).ok_or("ch は 1 始まりです")?,
        None => InputChannel::default(),
    };
    let device = args.next();
    let mut stream = open_input(&CpalBackend, device.as_deref(), channel, DiscardSink)?;
    println!("{:?} / ch{}", stream.spec, channel.number());
    stream.handle.start()?;
    for second in 1..=seconds {
        std::thread::sleep(Duration::from_secs(1));
        let level = stream.level.take();
        println!(
            "{second:>3}s peak {:>7.1} dBFS / rms {:>7.1} dBFS / {} frames",
            to_dbfs(level.peak),
            to_dbfs(level.rms),
            level.frames
        );
        for error in stream.errors.take() {
            println!("     異常: {error:?}");
        }
    }
    stream.handle.stop()?;
    Ok(())
}
