//! デバイスの情報と、開始前の対応判定。backend に依存しない純粋なロジックにする。

use std::fmt;

use crate::error::LiveError;
use crate::{OUTPUT_CHANNELS, SAMPLE_RATE_HZ};

/// 入力か出力か。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// 入力（マイク）。
    Input,
    /// 出力（ヘッドホン）。
    Output,
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Input => "入力",
            Self::Output => "出力",
        })
    }
}

/// このクレートが扱える sample 型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleType {
    /// 32bit 浮動小数点。
    F32,
    /// 符号付き 16bit 整数。
    I16,
    /// 符号なし 16bit 整数。
    U16,
}

/// デバイスが申告する sample 型。扱えない型は名前だけを持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SampleKind {
    /// 扱える型。
    Supported(SampleType),
    /// 扱えない型（`i32` など）。
    Other(String),
}

impl fmt::Display for SampleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Supported(SampleType::F32) => f.write_str("f32"),
            Self::Supported(SampleType::I16) => f.write_str("i16"),
            Self::Supported(SampleType::U16) => f.write_str("u16"),
            Self::Other(name) => f.write_str(name),
        }
    }
}

/// デバイスが対応する設定の 1 範囲。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRange {
    /// チャネル数。
    pub channels: u16,
    /// 最小サンプルレート（Hz）。
    pub min_sample_rate: u32,
    /// 最大サンプルレート（Hz）。
    pub max_sample_rate: u32,
    /// sample 型。
    pub sample_kind: SampleKind,
}

impl ConfigRange {
    /// 48kHz を含むか。
    #[must_use]
    pub fn supports_rate(&self) -> bool {
        (self.min_sample_rate..=self.max_sample_rate).contains(&SAMPLE_RATE_HZ)
    }
}

/// デバイスの片方の向き（入力または出力）の情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectionInfo {
    /// 対応する設定。問い合わせに失敗したときは理由を持つ（権限拒否など）。
    pub configs: Result<Vec<ConfigRange>, LiveError>,
    /// OS の既定設定のチャネル数。取得できなければ `None`。
    pub default_channels: Option<u16>,
    /// host の既定デバイスか（列挙した時点の値）。
    pub is_default: bool,
}

/// 列挙した 1 つのデバイス。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// 再列挙や再起動をまたいで同じデバイスを指す ID。
    pub id: String,
    /// 表示名。
    pub name: String,
    /// host（`ALSA`、`CoreAudio` など）の名前。
    pub host: String,
    /// 入力に対応しないときは `None`。
    pub input: Option<DirectionInfo>,
    /// 出力に対応しないときは `None`。
    pub output: Option<DirectionInfo>,
}

impl DeviceInfo {
    /// 指定した向きの情報。
    #[must_use]
    pub fn direction(&self, direction: Direction) -> Option<&DirectionInfo> {
        match direction {
            Direction::Input => self.input.as_ref(),
            Direction::Output => self.output.as_ref(),
        }
    }
}

/// 入力チャネルの番号（1 始まり）。既定は ch1。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputChannel(u16);

impl InputChannel {
    /// 1 始まりの番号から作る。0 は `None`。
    #[must_use]
    pub fn new(number: u16) -> Option<Self> {
        (number > 0).then_some(Self(number))
    }

    /// 1 始まりの番号。
    #[must_use]
    pub fn number(self) -> u16 {
        self.0
    }
}

impl Default for InputChannel {
    fn default() -> Self {
        Self(1)
    }
}

/// stream を開く設定。サンプルレートは常に [`SAMPLE_RATE_HZ`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamSpec {
    /// デバイス側のチャネル数。
    pub channels: u16,
    /// デバイス側の sample 型。
    pub sample_type: SampleType,
}

/// 既知の仮想ループバックデバイスの ID（cpal の `<host>:<id>`）。
///
/// `BlackHole` の公式のインストーラーが作るチャネル数（2、16、64、128、256）の `CoreAudio` の UID
/// （`BlackHole<ch>ch_UID`。v0.7.1 の `BlackHole.c` と `create_installer.sh`）。実機では未確認。
pub const KNOWN_LOOPBACK_DEVICE_IDS: [&str; 5] = [
    "coreaudio:BlackHole2ch_UID",
    "coreaudio:BlackHole16ch_UID",
    "coreaudio:BlackHole64ch_UID",
    "coreaudio:BlackHole128ch_UID",
    "coreaudio:BlackHole256ch_UID",
];

/// 入力と出力が、同じ [`KNOWN_LOOPBACK_DEVICE_IDS`] のデバイスなら拒否する（Issue #99、
/// e06-record-routing の D9）。名前では判定しない。
///
/// 検知できるのはこの場合だけである。一覧にない仮想デバイス、独自にビルドした `BlackHole`、
/// Aggregate Device や Multi-Output Device を通す経路、別の ID の組（OBS のモニタ、配線）で
/// できるループは検知できない。物理の全二重インターフェースは、ID が同じでも拒否しない。
///
/// # Errors
///
/// 拒否するとき [`LiveError::OutputLoop`]。
pub fn check_output_loop(input_id: &str, output_id: &str) -> Result<(), LiveError> {
    if input_id == output_id && KNOWN_LOOPBACK_DEVICE_IDS.contains(&input_id) {
        return Err(LiveError::OutputLoop {
            id: output_id.to_owned(),
        });
    }
    Ok(())
}

/// 指定したデバイスか、ID の指定がなければ一覧の先頭の既定デバイスを選ぶ。
///
/// # Errors
///
/// ID が一覧にないか、既定デバイスがないとき。
pub fn select_device<'a>(
    devices: &'a [DeviceInfo],
    id: Option<&str>,
    direction: Direction,
) -> Result<&'a DeviceInfo, LiveError> {
    match id {
        Some(id) => devices
            .iter()
            .find(|device| device.id == id)
            .ok_or_else(|| LiveError::DeviceNotFound { id: id.to_owned() }),
        None => devices
            .iter()
            .find(|device| {
                device
                    .direction(direction)
                    .is_some_and(|info| info.is_default)
            })
            .ok_or(LiveError::NoDefaultDevice { direction }),
    }
}

/// 48kHz かつ扱える sample 型の設定。
type Usable<'a> = Vec<(&'a ConfigRange, SampleType)>;

/// 48kHz かつ f32/i16/u16 の設定だけを残す。どちらかが尽きた時点の理由を返す。
fn usable_ranges(
    device: &DeviceInfo,
    direction: Direction,
) -> Result<(&DirectionInfo, Usable<'_>), LiveError> {
    let info = device
        .direction(direction)
        .ok_or(LiveError::DirectionNotSupported { direction })?;
    let configs = info.configs.as_ref().map_err(Clone::clone)?;
    let at_rate: Vec<&ConfigRange> = configs.iter().filter(|c| c.supports_rate()).collect();
    if at_rate.is_empty() {
        let mut supported: Vec<(u32, u32)> = configs
            .iter()
            .map(|c| (c.min_sample_rate, c.max_sample_rate))
            .collect();
        supported.sort_unstable();
        supported.dedup();
        return Err(LiveError::UnsupportedRate { supported });
    }
    let usable: Usable<'_> = at_rate
        .iter()
        .filter_map(|c| match c.sample_kind {
            SampleKind::Supported(sample_type) => Some((*c, sample_type)),
            SampleKind::Other(_) => None,
        })
        .collect();
    if usable.is_empty() {
        let mut offered: Vec<SampleKind> = Vec::new();
        for config in at_rate {
            if !offered.contains(&config.sample_kind) {
                offered.push(config.sample_kind.clone());
            }
        }
        return Err(LiveError::UnsupportedSampleFormat { offered });
    }
    Ok((info, usable))
}

/// 開始前の判定が受け付ける設定（48kHz かつ扱える sample 型）。この向きが使えないときは空。
///
/// ほかのサンプルレートだけの ch 数を UI が選ばせないために使う。
#[must_use]
pub fn usable_configs(device: &DeviceInfo, direction: Direction) -> Vec<&ConfigRange> {
    usable_ranges(device, direction)
        .map(|(_, usable)| usable.into_iter().map(|(config, _)| config).collect())
        .unwrap_or_default()
}

/// 変換の少ない順（f32、i16、u16）。
fn preference(sample_type: SampleType) -> u8 {
    match sample_type {
        SampleType::F32 => 0,
        SampleType::I16 => 1,
        SampleType::U16 => 2,
    }
}

fn best_sample_type(usable: &[(&ConfigRange, SampleType)], channels: u16) -> Option<SampleType> {
    usable
        .iter()
        .filter(|(config, _)| config.channels == channels)
        .map(|(_, sample_type)| *sample_type)
        .min_by_key(|sample_type| preference(*sample_type))
}

/// 入力 stream の設定を決める。stream は開かない。
///
/// チャネル数は、選んだ ch を含むなら OS の既定のチャネル数、含まないなら候補の最大にする。
/// 少ないチャネル数を頼むと OS 側で混ぜられることがあるため、最小は選ばない。
///
/// # Errors
///
/// 48kHz や sample 型が対応外のとき、選んだ ch がないとき。
pub fn negotiate_input(
    device: &DeviceInfo,
    channel: InputChannel,
) -> Result<StreamSpec, LiveError> {
    let (info, usable) = usable_ranges(device, Direction::Input)?;
    let max = usable.iter().map(|(c, _)| c.channels).max().unwrap_or(0);
    let channels = info
        .default_channels
        .filter(|&count| count >= channel.number())
        .filter(|&count| usable.iter().any(|(c, _)| c.channels == count))
        .unwrap_or(max);
    if channels < channel.number() {
        return Err(LiveError::InvalidChannel {
            requested: channel.number(),
            available: max,
        });
    }
    let sample_type = best_sample_type(&usable, channels).ok_or(LiveError::InvalidChannel {
        requested: channel.number(),
        available: max,
    })?;
    Ok(StreamSpec {
        channels,
        sample_type,
    })
}

/// 出力 stream の設定（2ch）を決める。stream は開かない。
///
/// # Errors
///
/// 48kHz、sample 型、2ch のいずれかが対応外のとき。
pub fn negotiate_output(device: &DeviceInfo) -> Result<StreamSpec, LiveError> {
    let (_, usable) = usable_ranges(device, Direction::Output)?;
    let sample_type = best_sample_type(&usable, OUTPUT_CHANNELS).ok_or_else(|| {
        let mut offered: Vec<u16> = usable.iter().map(|(c, _)| c.channels).collect();
        offered.sort_unstable();
        offered.dedup();
        LiveError::UnsupportedChannels { offered }
    })?;
    Ok(StreamSpec {
        channels: OUTPUT_CHANNELS,
        sample_type,
    })
}
