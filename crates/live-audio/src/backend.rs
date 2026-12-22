//! 音声デバイスの抽象。実機は cpal、試験は fake を使う。
//!
//! callback には device の型のままの interleaved なバッファを渡し、変換は [`crate::input`] と
//! [`crate::output`] で行う。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::device::{DeviceInfo, StreamSpec};
use crate::error::LiveError;

/// 入力 callback が受け取る interleaved なサンプル。
#[derive(Debug, Clone, Copy)]
pub enum InputSamples<'a> {
    /// f32 のデバイス。
    F32(&'a [f32]),
    /// i16 のデバイス。
    I16(&'a [i16]),
    /// u16 のデバイス。
    U16(&'a [u16]),
}

/// 出力 callback が埋める interleaved なサンプル。
#[derive(Debug)]
pub enum OutputSamples<'a> {
    /// f32 のデバイス。
    F32(&'a mut [f32]),
    /// i16 のデバイス。
    I16(&'a mut [i16]),
    /// u16 のデバイス。
    U16(&'a mut [u16]),
}

/// stream の実行中に backend が報告する異常の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamErrorKind {
    /// デバイスが切断されたか、使えなくなった。
    DeviceLost,
    /// OS が別のデバイスへ経路を切り替えた。
    DeviceChanged,
    /// サンプルレートなどの構成が変わり、stream を作り直す必要がある。
    Invalidated,
    /// OS が権限を拒否した。
    PermissionDenied,
    /// OS がバッファの不足か超過を報告した。
    Xrun,
    /// リアルタイム優先度を得られなかった。
    RealtimeDenied,
    /// その他。
    Other,
}

impl StreamErrorKind {
    /// すべての種類。
    pub const ALL: [Self; 7] = [
        Self::DeviceLost,
        Self::DeviceChanged,
        Self::Invalidated,
        Self::PermissionDenied,
        Self::Xrun,
        Self::RealtimeDenied,
        Self::Other,
    ];

    fn bit(self) -> u32 {
        match self {
            Self::DeviceLost => 1,
            Self::DeviceChanged => 1 << 1,
            Self::Invalidated => 1 << 2,
            Self::PermissionDenied => 1 << 3,
            Self::Xrun => 1 << 4,
            Self::RealtimeDenied => 1 << 5,
            Self::Other => 1 << 6,
        }
    }
}

/// error callback から制御側へ異常を伝える。どちらの側も確保もロックもしない。
#[derive(Debug, Default)]
pub struct StreamErrors {
    pending: AtomicU32,
    total: AtomicU64,
}

impl StreamErrors {
    /// 異常を記録する。
    pub fn record(&self, kind: StreamErrorKind) {
        self.total.fetch_add(1, Ordering::Relaxed);
        self.pending.fetch_or(kind.bit(), Ordering::Release);
    }

    /// 前回の呼び出し以降に起きた種類を取り出して消す。同じ種類は 1 件にまとめる。
    pub fn take(&self) -> Vec<StreamErrorKind> {
        let bits = self.pending.swap(0, Ordering::Acquire);
        StreamErrorKind::ALL
            .into_iter()
            .filter(|kind| bits & kind.bit() != 0)
            .collect()
    }

    /// 起きた回数の累計。
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }
}

/// 記録先を持つ error callback を作る。
pub(crate) fn error_callback(errors: &Arc<StreamErrors>) -> ErrorCallback {
    let errors = Arc::clone(errors);
    Box::new(move |kind| errors.record(kind))
}

/// 入力の data callback。
pub type InputCallback = Box<dyn FnMut(InputSamples<'_>) + Send>;

/// 出力の data callback。
pub type OutputCallback = Box<dyn FnMut(OutputSamples<'_>) + Send>;

/// error callback。
pub type ErrorCallback = Box<dyn FnMut(StreamErrorKind) + Send>;

/// 開いた stream。drop すると閉じる。開いた直後は止まっている。
pub trait StreamHandle: std::fmt::Debug {
    /// callback の呼び出しを始める。
    ///
    /// # Errors
    ///
    /// デバイスが切断されたときなど。
    fn start(&mut self) -> Result<(), LiveError>;

    /// callback の呼び出しを止める。
    ///
    /// # Errors
    ///
    /// backend が停止に失敗したとき。
    fn stop(&mut self) -> Result<(), LiveError>;
}

/// 音声デバイスを扱う backend。
pub trait AudioBackend {
    /// 全 host の入力と出力のデバイスを列挙する。結果はキャッシュしないので、
    /// 呼び直すと接続と既定デバイスの変化が反映される。既定の host のデバイスが先に並ぶ。
    ///
    /// # Errors
    ///
    /// どの host の一覧も取得できないとき。
    fn devices(&self) -> Result<Vec<DeviceInfo>, LiveError>;

    /// 入力 stream を [`crate::SAMPLE_RATE_HZ`] で開く。
    ///
    /// # Errors
    ///
    /// デバイスがない、権限がない、構成が使えないとき。
    fn open_input(
        &self,
        device_id: &str,
        spec: StreamSpec,
        data: InputCallback,
        error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError>;

    /// 出力 stream を [`crate::SAMPLE_RATE_HZ`] で開く。
    ///
    /// # Errors
    ///
    /// デバイスがない、権限がない、構成が使えないとき。
    fn open_output(
        &self,
        device_id: &str,
        spec: StreamSpec,
        data: OutputCallback,
        error: ErrorCallback,
    ) -> Result<Box<dyn StreamHandle>, LiveError>;
}
