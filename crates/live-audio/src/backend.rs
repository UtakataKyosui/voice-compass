//! 音声デバイスの抽象。実機は cpal、試験は fake を使う。

use crate::device::DeviceInfo;
use crate::error::LiveError;

/// 音声デバイスを扱う backend。
pub trait AudioBackend {
    /// 全 host の入力と出力のデバイスを列挙する。結果はキャッシュしないので、
    /// 呼び直すと接続と既定デバイスの変化が反映される。既定の host のデバイスが先に並ぶ。
    ///
    /// # Errors
    ///
    /// どの host の一覧も取得できないとき。
    fn devices(&self) -> Result<Vec<DeviceInfo>, LiveError>;
}
