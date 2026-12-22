//! WAV 入出力のエラーと、その分類。

use std::fmt;
use std::io;

/// エラーの分類。CLI はこれだけを見て終了コードを決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavErrorKind {
    /// 入力の仕様や使い方の誤り。
    Input,
    /// ファイルの読み書きの失敗と、出力の大きさの上限。
    Io,
}

/// WAV 入出力のエラー。
#[derive(Debug)]
pub enum WavError {
    /// RIFF/WAVE として解釈できない header。
    InvalidHeader(&'static str),
    /// RF64（BW64）形式。
    Rf64,
    /// PCM と IEEE float 以外の符号化や、読めないコンテナ。
    UnsupportedEncoding,
    /// チャンネル数が 1 でない。
    UnsupportedChannels(u16),
    /// サンプルレートが 48,000 Hz でない。
    UnsupportedSampleRate(u32),
    /// PCM16 でも float32 でもない。
    UnsupportedSampleFormat {
        /// 1 sample の有効 bit 数。
        bits: u16,
        /// IEEE float なら true。
        float: bool,
    },
    /// data chunk が 0 frames。
    Empty,
    /// data chunk が header の示す長さより短い。
    Truncated {
        /// 読めなかった最初の frame（0 始まり）。
        frame: u64,
    },
    /// NaN か Inf の sample。
    NonFiniteSample {
        /// frame 番号（0 始まり）。
        frame: u64,
    },
    /// 絶対値が 1 を超える sample。
    SampleOutOfRange {
        /// frame 番号（0 始まり）。
        frame: u64,
    },
    /// OS の読み書きの失敗。
    Io(io::Error),
}

impl WavError {
    /// エラーの分類。
    #[must_use]
    pub const fn kind(&self) -> WavErrorKind {
        match self {
            Self::InvalidHeader(_)
            | Self::Rf64
            | Self::UnsupportedEncoding
            | Self::UnsupportedChannels(_)
            | Self::UnsupportedSampleRate(_)
            | Self::UnsupportedSampleFormat { .. }
            | Self::Empty
            | Self::Truncated { .. }
            | Self::NonFiniteSample { .. }
            | Self::SampleOutOfRange { .. } => WavErrorKind::Input,
            Self::Io(_) => WavErrorKind::Io,
        }
    }
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader(reason) => write!(f, "WAV の header が不正です（{reason}）"),
            Self::Rf64 => f.write_str("RF64 形式には対応していません"),
            Self::UnsupportedEncoding => {
                f.write_str("対応していない符号化です。PCM16 か float32 の WAV を指定してください")
            }
            Self::UnsupportedChannels(channels) => {
                write!(
                    f,
                    "{channels}ch には対応していません。mono（1ch）を指定してください"
                )
            }
            Self::UnsupportedSampleRate(rate) => write!(
                f,
                "サンプルレート {rate}Hz には対応していません。48000Hz を指定してください"
            ),
            Self::UnsupportedSampleFormat { bits, float } => {
                let name = if *float { "float" } else { "PCM" };
                write!(
                    f,
                    "{bits}bit {name} には対応していません。PCM16 か float32 を指定してください"
                )
            }
            Self::Empty => f.write_str("入力が空（0 frames）です"),
            Self::Truncated { frame } => write!(
                f,
                "data chunk が header の示す長さより短く、frame {frame} 以降を読めません"
            ),
            Self::NonFiniteSample { frame } => {
                write!(f, "frame {frame} の sample が NaN か Inf です")
            }
            Self::SampleOutOfRange { frame } => {
                write!(f, "frame {frame} の sample の絶対値が 1 を超えています")
            }
            Self::Io(error) => write!(f, "ファイルの読み書きに失敗しました: {error}"),
        }
    }
}

impl std::error::Error for WavError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for WavError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
