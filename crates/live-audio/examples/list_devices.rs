//! 実機の入出力デバイスと、対応形式・レート・ch・既定を一覧表示する。
//!
//! `cargo run -p live-audio --example list_devices`

use live_audio::{AudioBackend, CpalBackend, DeviceInfo, DirectionInfo};

fn print_direction(label: &str, info: Option<&DirectionInfo>) {
    let Some(info) = info else { return };
    let mark = if info.is_default { "（既定）" } else { "" };
    println!("    {label}{mark}");
    match &info.configs {
        Ok(configs) => {
            for config in configs {
                println!(
                    "      {}ch {} {}-{}Hz",
                    config.channels,
                    config.sample_kind,
                    config.min_sample_rate,
                    config.max_sample_rate
                );
            }
        }
        Err(error) => println!("      取得できません: {error}"),
    }
}

fn print_device(device: &DeviceInfo) {
    println!("  [{}] {} ({})", device.host, device.name, device.id);
    print_direction("入力", device.input.as_ref());
    print_direction("出力", device.output.as_ref());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let devices = CpalBackend.devices()?;
    println!("{} 台のデバイス", devices.len());
    for device in &devices {
        print_device(device);
    }
    Ok(())
}
