//! Steam Audio 4.8.1 の C API（`phonon.h`）のうち、binaural effect に必要な部分だけを
//! 手書きで宣言した FFI crate。
//!
//! - bindgen は使わない。宣言するのは context、HRTF、binaural effect、audio buffer の
//!   各関数だけで、構造体のレイアウトは `include/phonon.h` の 4.8.1 に合わせる。
//! - 型の宣言は常にビルドされるが、`extern` 関数の宣言とリンクは feature `steam-audio`
//!   が有効なときだけ行う（既定はオフ）。オフのときは `libphonon` を要求しない。
//! - この crate は unsafe な宣言を並べるだけで、安全性の保証は持たない。safe な API は
//!   `spatial-dsp` が作る。
//! - C の enum は値域外を受け取っても未定義動作にならないように、`c_int` と定数で表す。

use core::ffi::{c_char, c_int, c_void};
use core::marker::{PhantomData, PhantomPinned};

/// この宣言が前提にする SDK の版（`STEAMAUDIO_VERSION` と同じ符号化）。
/// `iplContextCreate` の `version` に渡す。
pub const STEAMAUDIO_VERSION: u32 = (4 << 16) | (8 << 8) | 1;

macro_rules! opaque_handle {
    ($(#[$meta:meta])* $name:ident => $handle:ident) => {
        $(#[$meta])*
        #[repr(C)]
        #[derive(Debug)]
        pub struct $name {
            _data: [u8; 0],
            _marker: PhantomData<(*mut u8, PhantomPinned)>,
        }
        $(#[$meta])*
        pub type $handle = *mut $name;
    };
}

opaque_handle!(
    /// `IPLContext` の指す不透明な実体。
    OpaqueContext => IPLContext
);
opaque_handle!(
    /// `IPLHRTF` の指す不透明な実体。
    OpaqueHrtf => IPLHRTF
);
opaque_handle!(
    /// `IPLBinauralEffect` の指す不透明な実体。
    OpaqueBinauralEffect => IPLBinauralEffect
);

/// `IPLerror`。値は `IPL_STATUS_*` 定数。
pub type IPLerror = c_int;
/// 成功。
pub const IPL_STATUS_SUCCESS: IPLerror = 0;
/// 原因不明の失敗。
pub const IPL_STATUS_FAILURE: IPLerror = 1;
/// メモリ不足。
pub const IPL_STATUS_OUTOFMEMORY: IPLerror = 2;
/// 外部依存の初期化に失敗した。
pub const IPL_STATUS_INITIALIZATION: IPLerror = 3;

/// `IPLAudioEffectState`。値は `IPL_AUDIOEFFECTSTATE_*` 定数。
pub type IPLAudioEffectState = c_int;
/// tail が内部 buffer に残っている。
pub const IPL_AUDIOEFFECTSTATE_TAILREMAINING: IPLAudioEffectState = 0;
/// tail は残っていない。
pub const IPL_AUDIOEFFECTSTATE_TAILCOMPLETE: IPLAudioEffectState = 1;

/// `IPLSIMDLevel`。
pub type IPLSIMDLevel = c_int;
/// SSE2（ARM では NEON）。最も低い水準。
pub const IPL_SIMDLEVEL_SSE2: IPLSIMDLevel = 0;
/// AVX2 以下。
pub const IPL_SIMDLEVEL_AVX2: IPLSIMDLevel = 3;

/// `IPLContextFlags`。
pub type IPLContextFlags = c_int;

/// `IPLHRTFType`。
pub type IPLHRTFType = c_int;
/// 内蔵 HRTF。
pub const IPL_HRTFTYPE_DEFAULT: IPLHRTFType = 0;

/// `IPLHRTFNormType`。
pub type IPLHRTFNormType = c_int;
/// 正規化なし。
pub const IPL_HRTFNORMTYPE_NONE: IPLHRTFNormType = 0;

/// `IPLHRTFInterpolation`。
pub type IPLHRTFInterpolation = c_int;
/// 最近傍。補間しない。
pub const IPL_HRTFINTERPOLATION_NEAREST: IPLHRTFInterpolation = 0;
/// 双線形補間。
pub const IPL_HRTFINTERPOLATION_BILINEAR: IPLHRTFInterpolation = 1;

/// `IPLLogFunction`。
pub type IPLLogFunction = Option<unsafe extern "C" fn(level: c_int, message: *const c_char)>;
/// `IPLAllocateFunction`。
pub type IPLAllocateFunction =
    Option<unsafe extern "C" fn(size: usize, alignment: usize) -> *mut c_void>;
/// `IPLFreeFunction`。
pub type IPLFreeFunction = Option<unsafe extern "C" fn(memory_block: *mut c_void)>;

/// `IPLContextSettings`。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct IPLContextSettings {
    /// 呼出し側が使う API の版。通常は [`STEAMAUDIO_VERSION`]。
    pub version: u32,
    /// ログ callback（省略可）。
    pub log_callback: IPLLogFunction,
    /// 確保 callback（省略可）。
    pub allocate_callback: IPLAllocateFunction,
    /// 解放 callback（省略可）。
    pub free_callback: IPLFreeFunction,
    /// 使ってよい SIMD の上限。
    pub simd_level: IPLSIMDLevel,
    /// 追加の flag（`IPLContextFlags`）。
    pub flags: IPLContextFlags,
}

/// `IPLAudioSettings`。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct IPLAudioSettings {
    /// サンプルレート（Hz）。
    pub sampling_rate: i32,
    /// frame 長（1 チャンネルあたりのサンプル数）。
    pub frame_size: i32,
}

/// `IPLAudioBuffer`。deinterleaved（planar）の buffer を指す。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct IPLAudioBuffer {
    /// チャンネル数。
    pub num_channels: i32,
    /// 1 チャンネルあたりのサンプル数。
    pub num_samples: i32,
    /// チャンネルごとの先頭ポインタの配列。
    pub data: *mut *mut f32,
}

/// `IPLHRTFSettings`。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct IPLHRTFSettings {
    /// HRTF の種類（`IPLHRTFType`）。
    pub type_: IPLHRTFType,
    /// SOFA ファイル名（`IPL_HRTFTYPE_SOFA` のときだけ）。
    pub sofa_file_name: *const c_char,
    /// SOFA データ（`IPL_HRTFTYPE_SOFA` のときだけ）。
    pub sofa_data: *const u8,
    /// `sofa_data` の bytes 数。
    pub sofa_data_size: c_int,
    /// 音量補正係数。1.0 で無補正。
    pub volume: f32,
    /// 正規化方式（`IPLHRTFNormType`）。
    pub norm_type: IPLHRTFNormType,
}

/// `IPLVector3`。右手系で +X が右、+Y が上、-Z が正面。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IPLVector3 {
    /// x 座標。
    pub x: f32,
    /// y 座標。
    pub y: f32,
    /// z 座標。
    pub z: f32,
}

/// `IPLBinauralEffectSettings`。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct IPLBinauralEffectSettings {
    /// 使う HRTF。
    pub hrtf: IPLHRTF,
}

/// `IPLBinauralEffectParams`。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct IPLBinauralEffectParams {
    /// listener から音源へ向かう単位ベクトル。
    pub direction: IPLVector3,
    /// 補間方式（`IPLHRTFInterpolation`）。
    pub interpolation: IPLHRTFInterpolation,
    /// 入力と空間化音のブレンド。1.0 で 100% wet。
    pub spatial_blend: f32,
    /// 使う HRTF。
    pub hrtf: IPLHRTF,
    /// 左右の peak delay の書込み先（省略可）。
    pub peak_delays: *mut f32,
}

#[cfg(feature = "steam-audio")]
#[link(name = "phonon", kind = "dylib")]
unsafe extern "C" {
    /// context を作る。
    pub fn iplContextCreate(
        settings: *mut IPLContextSettings,
        context: *mut IPLContext,
    ) -> IPLerror;
    /// context の参照を 1 つ解放する。成功すると `*context` は null になる。
    pub fn iplContextRelease(context: *mut IPLContext);

    /// SDK が確保する aligned な audio buffer を作る。
    pub fn iplAudioBufferAllocate(
        context: IPLContext,
        num_channels: i32,
        num_samples: i32,
        audio_buffer: *mut IPLAudioBuffer,
    ) -> IPLerror;
    /// `iplAudioBufferAllocate` で確保した buffer を解放する。
    pub fn iplAudioBufferFree(context: IPLContext, audio_buffer: *mut IPLAudioBuffer);

    /// HRTF を作る。
    pub fn iplHRTFCreate(
        context: IPLContext,
        audio_settings: *mut IPLAudioSettings,
        hrtf_settings: *mut IPLHRTFSettings,
        hrtf: *mut IPLHRTF,
    ) -> IPLerror;
    /// HRTF の参照を 1 つ解放する。
    pub fn iplHRTFRelease(hrtf: *mut IPLHRTF);

    /// binaural effect を作る。
    pub fn iplBinauralEffectCreate(
        context: IPLContext,
        audio_settings: *mut IPLAudioSettings,
        effect_settings: *mut IPLBinauralEffectSettings,
        effect: *mut IPLBinauralEffect,
    ) -> IPLerror;
    /// binaural effect の参照を 1 つ解放する。
    pub fn iplBinauralEffectRelease(effect: *mut IPLBinauralEffect);
    /// binaural effect の内部状態（履歴と tail）を消す。
    pub fn iplBinauralEffectReset(effect: IPLBinauralEffect);
    /// binaural effect を 1 frame 適用する。in-place は不可。
    pub fn iplBinauralEffectApply(
        effect: IPLBinauralEffect,
        params: *mut IPLBinauralEffectParams,
        input: *mut IPLAudioBuffer,
        output: *mut IPLAudioBuffer,
    ) -> IPLAudioEffectState;
    /// 内部 buffer に残る tail のサンプル数を返す。
    pub fn iplBinauralEffectGetTailSize(effect: IPLBinauralEffect) -> i32;
    /// tail を 1 frame 取り出す。出力は 2ch。
    pub fn iplBinauralEffectGetTail(
        effect: IPLBinauralEffect,
        output: *mut IPLAudioBuffer,
    ) -> IPLAudioEffectState;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, size_of};

    #[test]
    fn version_matches_4_8_1() {
        assert_eq!(STEAMAUDIO_VERSION, 0x0004_0801, "4.8.1 の符号化");
    }

    /// 64 bit 環境での C のレイアウト（phonon.h 4.8.1）と一致することを確かめる。
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn struct_layouts_match_phonon_h() {
        assert_eq!(size_of::<IPLVector3>(), 12, "IPLVector3");
        assert_eq!(size_of::<IPLAudioSettings>(), 8, "IPLAudioSettings");
        assert_eq!(size_of::<IPLAudioBuffer>(), 16, "IPLAudioBuffer");
        assert_eq!(size_of::<IPLContextSettings>(), 40, "IPLContextSettings");
        assert_eq!(size_of::<IPLHRTFSettings>(), 40, "IPLHRTFSettings");
        assert_eq!(
            size_of::<IPLBinauralEffectSettings>(),
            8,
            "IPLBinauralEffectSettings"
        );
        assert_eq!(
            size_of::<IPLBinauralEffectParams>(),
            40,
            "IPLBinauralEffectParams"
        );
        assert_eq!(
            align_of::<IPLBinauralEffectParams>(),
            8,
            "IPLBinauralEffectParams の align"
        );
    }
}
