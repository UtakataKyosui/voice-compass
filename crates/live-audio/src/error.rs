//! ライブ経路のエラー。開始前の拒否理由は、呼び出し側へそのまま表示できる文にする。

use std::fmt;

use crate::device::{Direction, SampleKind};
use crate::{OUTPUT_CHANNELS, SAMPLE_RATE_HZ};

/// ライブ経路のエラー。
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LiveError {
    /// 指定した ID のデバイスがない。
    DeviceNotFound { id: String },
    /// 既定のデバイスがない。
    NoDefaultDevice { direction: Direction },
    /// 入力と同じ既知の仮想ループバックデバイスを出力に選んだ。IPC の error code は `output_loop`。
    OutputLoop { id: String },
    /// デバイスがその向き（入力または出力）を持たない。
    DirectionNotSupported { direction: Direction },
    /// 48kHz に対応しない。`supported` は対応レート（Hz）の範囲。
    UnsupportedRate { supported: Vec<(u32, u32)> },
    /// 48kHz で使える sample 型が f32/i16/u16 にない。
    UnsupportedSampleFormat { offered: Vec<SampleKind> },
    /// 出力が 2ch に対応しない。
    UnsupportedChannels { offered: Vec<u16> },
    /// 左右の往復の確認に使う入力が 2ch で開けない。
    NotStereoInput { channels: u16 },
    /// 存在しない入力チャネル（1 始まり）。
    InvalidChannel { requested: u16, available: u16 },
    /// OS が権限を拒否した。
    PermissionDenied,
    /// デバイスが切断されたか、使えなくなった。
    DeviceLost,
    /// 他が使用中などで、一時的に使えない。
    DeviceBusy,
    /// 非同期リサンプラーの初期化か処理に失敗した。
    Resampler,
    /// いまの状態ではできない操作。
    InvalidState,
    /// DSP の準備か処理に失敗した。
    Dsp(audio_core::AudioError),
    /// その他の backend のエラー。
    Backend { message: String },
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceNotFound { id } => write!(f, "デバイスが見つかりません: {id}"),
            Self::NoDefaultDevice { direction } => {
                write!(f, "既定の{direction}デバイスがありません")
            }
            Self::OutputLoop { id } => write!(
                f,
                "入力と出力に同じ仮想ループバックデバイスは選べません（音が戻り続けます）: {id}"
            ),
            Self::DirectionNotSupported { direction } => {
                write!(f, "このデバイスは{direction}に対応していません")
            }
            Self::UnsupportedRate { supported } => {
                write!(f, "{SAMPLE_RATE_HZ}Hz に対応していません（対応レート Hz: ")?;
                for (index, (min, max)) in supported.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    if min == max {
                        write!(f, "{min}")?;
                    } else {
                        write!(f, "{min}-{max}")?;
                    }
                }
                f.write_str("）")
            }
            Self::UnsupportedSampleFormat { offered } => {
                f.write_str(
                    "対応していない sample 型です（使えるのは f32/i16/u16。デバイスの型: ",
                )?;
                for (index, kind) in offered.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{kind}")?;
                }
                f.write_str("）")
            }
            Self::UnsupportedChannels { offered } => write!(
                f,
                "{OUTPUT_CHANNELS}ch の出力に対応していません（対応 ch 数: {offered:?}）"
            ),
            Self::NotStereoInput { channels } => write!(
                f,
                "左右の往復の確認には 2ch の入力が要ります（このデバイスは {channels}ch で開きます）"
            ),
            Self::InvalidChannel {
                requested,
                available,
            } => write!(
                f,
                "入力 ch{requested} は存在しません（このデバイスは {available}ch）"
            ),
            Self::PermissionDenied => f.write_str("OS が音声デバイスの権限を拒否しました"),
            Self::DeviceLost => f.write_str("音声デバイスが切断されたか、使えなくなりました"),
            Self::DeviceBusy => f.write_str("音声デバイスが使用中です"),
            Self::Resampler => f.write_str("リサンプラーの処理に失敗しました"),
            Self::InvalidState => f.write_str("いまの状態ではその操作はできません"),
            Self::Dsp(error) => write!(f, "DSP の処理に失敗しました: {error}"),
            Self::Backend { message } => write!(f, "音声 backend のエラー: {message}"),
        }
    }
}

impl std::error::Error for LiveError {}

impl From<audio_core::AudioError> for LiveError {
    fn from(error: audio_core::AudioError) -> Self {
        Self::Dsp(error)
    }
}
