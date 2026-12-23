//! 実機の出力で無音か試験信号を再生する。音量を下げた状態のヘッドホンで確かめる。
//!
//! `cargo run -p live-audio --example play_test_signal -- [silence|sine] [秒数] [device-id]`
//!
//! `sine` は 440Hz、振幅 0.1（-20 dBFS）。

use std::time::Duration;

use live_audio::{CpalBackend, TestSignal, open_output};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let signal = match args.next().as_deref() {
        None | Some("silence") => TestSignal::silence(),
        Some("sine") => TestSignal::sine(440.0, 0.1).ok_or("試験信号の値が範囲外です")?,
        Some(other) => return Err(format!("silence か sine を指定してください: {other}").into()),
    };
    let seconds: u64 = args.next().map_or(Ok(3), |v| v.parse())?;
    let device = args.next();
    let mut stream = open_output(&CpalBackend, device.as_deref(), signal)?;
    println!("{:?}", stream.spec);
    stream.handle.start()?;
    for _ in 0..seconds {
        std::thread::sleep(Duration::from_secs(1));
        for error in stream.errors.take() {
            println!("異常: {error:?}");
        }
    }
    stream.handle.stop()?;
    println!("異常の累計: {}", stream.errors.total());
    Ok(())
}
