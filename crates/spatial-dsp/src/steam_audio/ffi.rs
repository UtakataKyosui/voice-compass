//! Steam Audio の C API を呼ぶ、この crate で唯一の unsafe module。
//!
//! 公開するのは [`Engine`] だけで、context、HRTF、binaural effect、2 つの audio buffer を
//! 所有する。`Engine` の外へ SDK のハンドルやポインタは出さない。
//!
//! # 所有権と解放順
//!
//! - 各 SDK object は module 内に閉じた guard 型が持ち、`Drop` で解放する。
//! - `Engine::new` は guard を作成順に変数へ束ねる。途中で失敗して `?` で戻ると、変数は
//!   宣言の逆順に drop されるので、作成済みの object が逆順で解放される。
//! - 完成した `Engine` は、field を作成の逆順（出力 buffer、入力 buffer、effect、HRTF、
//!   context）に並べて、同じ順序で drop する。
//! - ハンドルは生ポインタなので `Engine` は自動的に `!Send` / `!Sync` になる。`unsafe impl` で
//!   上書きしない。作成、`apply`、解放は同じ worker thread の中で行う。
//!
//! # buffer とポインタの生存期間
//!
//! SDK へ渡す audio buffer は `iplAudioBufferAllocate` が確保した staging buffer（SDK が
//! SIMD 向けに aligned する）で、呼出し側の slice とは `copy_from_slice` で受け渡す。
//! 呼出し側の slice のポインタを SDK に渡さないので、SDK がポインタを保持しても
//! 呼出し側の寿命とは無関係になる。staging buffer は `Engine` が生きている間だけ有効で、
//! `Engine` の drop で解放する。`iplBinauralEffectApply` に渡す `IPLAudioBuffer` と
//! `IPLBinauralEffectParams` は呼出しごとにスタック上で作り、呼出しが戻ったら使わない。

use core::ptr;

use audio_core::{AudioError, ErrorCode};
use steam_audio_sys as sys;

/// SDK の状態コード（`IPLerror`）を `BackendFailure` に変換する。
fn backend_failure(status: sys::IPLerror) -> AudioError {
    AudioError::new(ErrorCode::BackendFailure).with_backend_code(status)
}

/// SDK が `SUCCESS` 以外を返したときのエラーに変換する。
fn check(status: sys::IPLerror) -> Result<(), AudioError> {
    if status == sys::IPL_STATUS_SUCCESS {
        Ok(())
    } else {
        Err(backend_failure(status))
    }
}

/// 初期化の各段階での失敗の注入（テストだけが有効化する）と、生存中の SDK object の計数。
///
/// 状態は thread ごとに持つ。SDK object は作成した thread で解放する契約なので、
/// テストを並列に走らせても互いの計数に影響しない。
pub(super) mod probe {
    use std::cell::Cell;

    /// 失敗を注入できる初期化の段階。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Stage {
        Context,
        Hrtf,
        Effect,
        InputBuffer,
        OutputBuffer,
    }

    thread_local! {
        static FAIL_AT: Cell<Option<Stage>> = const { Cell::new(None) };
        static LIVE: Cell<isize> = const { Cell::new(0) };
    }

    pub(super) fn should_fail(stage: Stage) -> bool {
        FAIL_AT.with(Cell::get) == Some(stage)
    }

    pub(super) fn created() {
        LIVE.with(|c| c.set(c.get() + 1));
    }

    pub(super) fn released() {
        LIVE.with(|c| c.set(c.get() - 1));
    }

    /// 次に `stage` を作るときに SDK を呼ばずに失敗させる（この thread だけ）。
    #[cfg(test)]
    pub(crate) fn fail_at(stage: Option<Stage>) {
        FAIL_AT.with(|c| c.set(stage));
    }

    /// この thread で作成済みかつ未解放の SDK object の数。
    #[cfg(test)]
    pub(crate) fn live_objects() -> isize {
        LIVE.with(Cell::get)
    }
}

use probe::Stage;

/// `stage` に失敗が注入されていれば `BackendFailure` を返す。注入はテストだけが設定する。
fn injected(stage: Stage) -> Result<(), AudioError> {
    if probe::should_fail(stage) {
        Err(backend_failure(sys::IPL_STATUS_FAILURE))
    } else {
        Ok(())
    }
}

/// `IPLContext` の所有権 wrapper。
#[derive(Debug)]
struct ContextGuard(sys::IPLContext);

impl ContextGuard {
    fn create() -> Result<Self, AudioError> {
        injected(Stage::Context)?;
        let mut settings = sys::IPLContextSettings {
            version: sys::STEAMAUDIO_VERSION,
            log_callback: None,
            allocate_callback: None,
            free_callback: None,
            // 使える最大の SIMD を上限にせず、AVX2 までに固定して機種差を小さくする。
            simd_level: sys::IPL_SIMDLEVEL_AVX2,
            flags: 0,
        };
        let mut raw: sys::IPLContext = ptr::null_mut();
        // SAFETY: settings と raw は有効なローカル変数を指す。成功時だけ raw に有効なハンドルが入る。
        let status = unsafe { sys::iplContextCreate(&raw mut settings, &raw mut raw) };
        check(status)?;
        probe::created();
        Ok(Self(raw))
    }
}

impl Drop for ContextGuard {
    fn drop(&mut self) {
        // SAFETY: self.0 は iplContextCreate が成功して返した、まだ解放していないハンドル。
        unsafe { sys::iplContextRelease(&raw mut self.0) };
        probe::released();
    }
}

/// `IPLHRTF`（内蔵 HRTF）の所有権 wrapper。
#[derive(Debug)]
struct HrtfGuard(sys::IPLHRTF);

impl HrtfGuard {
    fn create(
        context: &ContextGuard,
        audio: &mut sys::IPLAudioSettings,
    ) -> Result<Self, AudioError> {
        injected(Stage::Hrtf)?;
        let mut settings = sys::IPLHRTFSettings {
            type_: sys::IPL_HRTFTYPE_DEFAULT,
            sofa_file_name: ptr::null(),
            sofa_data: ptr::null(),
            sofa_data_size: 0,
            volume: 1.0,
            norm_type: sys::IPL_HRTFNORMTYPE_NONE,
        };
        let mut raw: sys::IPLHRTF = ptr::null_mut();
        // SAFETY: context.0 は有効な context。audio、settings、raw は有効なローカル変数を指す。
        let status =
            unsafe { sys::iplHRTFCreate(context.0, audio, &raw mut settings, &raw mut raw) };
        check(status)?;
        probe::created();
        Ok(Self(raw))
    }
}

impl Drop for HrtfGuard {
    fn drop(&mut self) {
        // SAFETY: self.0 は iplHRTFCreate が成功して返した、まだ解放していないハンドル。
        unsafe { sys::iplHRTFRelease(&raw mut self.0) };
        probe::released();
    }
}

/// `IPLBinauralEffect` の所有権 wrapper。
#[derive(Debug)]
struct EffectGuard(sys::IPLBinauralEffect);

impl EffectGuard {
    fn create(
        context: &ContextGuard,
        hrtf: &HrtfGuard,
        audio: &mut sys::IPLAudioSettings,
    ) -> Result<Self, AudioError> {
        injected(Stage::Effect)?;
        let mut settings = sys::IPLBinauralEffectSettings { hrtf: hrtf.0 };
        let mut raw: sys::IPLBinauralEffect = ptr::null_mut();
        // SAFETY: context.0 と hrtf.0 は有効なハンドル。audio、settings、raw は有効なローカル変数を指す。
        let status = unsafe {
            sys::iplBinauralEffectCreate(context.0, audio, &raw mut settings, &raw mut raw)
        };
        check(status)?;
        probe::created();
        Ok(Self(raw))
    }
}

impl Drop for EffectGuard {
    fn drop(&mut self) {
        // SAFETY: self.0 は iplBinauralEffectCreate が成功して返した、まだ解放していないハンドル。
        unsafe { sys::iplBinauralEffectRelease(&raw mut self.0) };
        probe::released();
    }
}

/// SDK が確保した planar の audio buffer の所有権 wrapper。
#[derive(Debug)]
struct BufferGuard {
    context: sys::IPLContext,
    raw: sys::IPLAudioBuffer,
}

impl BufferGuard {
    fn allocate(
        context: &ContextGuard,
        channels: i32,
        frames: i32,
        stage: Stage,
    ) -> Result<Self, AudioError> {
        injected(stage)?;
        let mut raw = sys::IPLAudioBuffer {
            num_channels: 0,
            num_samples: 0,
            data: ptr::null_mut(),
        };
        // SAFETY: context.0 は有効な context。raw は有効なローカル変数を指す。
        let status =
            unsafe { sys::iplAudioBufferAllocate(context.0, channels, frames, &raw mut raw) };
        check(status)?;
        probe::created();
        Ok(Self {
            context: context.0,
            raw,
        })
    }

    /// チャンネル `index` の可変 slice。`index` が範囲外なら `None`。
    fn channel_mut(&mut self, index: usize) -> Option<&mut [f32]> {
        let channels = usize::try_from(self.raw.num_channels).ok()?;
        let frames = usize::try_from(self.raw.num_samples).ok()?;
        if index >= channels {
            return None;
        }
        // SAFETY: allocate が成功しているので data は num_channels 個のポインタの配列を指し、
        // index はその範囲内（上で検査済み）。
        let slot = unsafe { self.raw.data.add(index) };
        // SAFETY: slot は上の配列の要素を指すので、読み出せる。
        let channel_ptr = unsafe { *slot };
        // SAFETY: channel_ptr は num_samples 個の f32 を持つ、SDK が確保した領域を指す。
        // 領域は self が生きている間有効で、&mut self により他の参照と重ならない。
        Some(unsafe { core::slice::from_raw_parts_mut(channel_ptr, frames) })
    }
}

impl Drop for BufferGuard {
    fn drop(&mut self) {
        // SAFETY: raw は iplAudioBufferAllocate が成功して埋めた buffer。context は
        // Engine の field 順により、この buffer より後に解放される。
        unsafe { sys::iplAudioBufferFree(self.context, &raw mut self.raw) };
        probe::released();
    }
}

/// HRTF の補間方式。全プラットフォームで NEAREST（最も近い測定点の HRTF をそのまま使う）にする。
///
/// 4.8.1 は arm64 で BILINEAR の位相が失われ、耳間時間差（ITD）が 0 になる。
/// `core/src/core/neon_float4.h` の `round` が ±0.5 を足すだけで丸めないため
/// （上流 Issue: ValveSoftware/steam-audio #581）。NEAREST は `spatial_blend` が 1.0 なら
/// この経路を通らない。arm64 だけを変えると、Linux の CI が製品と違う経路を試すので揃える。
/// 代わりに、方向を動かすと HRTF は測定点の単位で切り替わる。
///
/// BILINEAR へ戻す条件: 上流が直った SDK に上げ、BILINEAR にしても ITD の試験
/// （`engine_left_and_right_differ_with_correct_ild_and_itd_sign`）が arm64 で通ること。
/// 戻すときは、NEAREST を前提にする `engine_uses_the_nearest_measured_direction` も見直す。
const HRTF_INTERPOLATION: sys::IPLHRTFInterpolation = sys::IPL_HRTFINTERPOLATION_NEAREST;

/// context、内蔵 HRTF、binaural effect、入出力の staging buffer を所有する。
///
/// field の宣言順は、drop 順（作成の逆順）を決めるので入れ替えない。
#[derive(Debug)]
pub(crate) struct Engine {
    output: BufferGuard,
    input: BufferGuard,
    effect: EffectGuard,
    hrtf: HrtfGuard,
    _context: ContextGuard,
    frames: usize,
}

impl Engine {
    /// 48 kHz 想定のサンプルレートと frame 長で、必要な SDK object を全部作る。
    ///
    /// 途中で失敗したら、作成済みの object を逆順に解放してから `BackendFailure` を返す。
    pub(crate) fn new(sample_rate: u32, frames: usize) -> Result<Self, AudioError> {
        let to_i32 =
            |v: u64| i32::try_from(v).map_err(|_| AudioError::new(ErrorCode::InvalidParameter));
        let frames_i32 = to_i32(
            u64::try_from(frames).map_err(|_| AudioError::new(ErrorCode::InvalidParameter))?,
        )?;
        let mut audio = sys::IPLAudioSettings {
            sampling_rate: to_i32(u64::from(sample_rate))?,
            frame_size: frames_i32,
        };

        let context = ContextGuard::create()?;
        let hrtf = HrtfGuard::create(&context, &mut audio)?;
        let effect = EffectGuard::create(&context, &hrtf, &mut audio)?;
        let input = BufferGuard::allocate(&context, 1, frames_i32, Stage::InputBuffer)?;
        let output = BufferGuard::allocate(&context, 2, frames_i32, Stage::OutputBuffer)?;
        Ok(Self {
            output,
            input,
            effect,
            hrtf,
            _context: context,
            frames,
        })
    }

    /// 1 frame 長の mono を、方向 `direction`（listener から音源への単位ベクトル）で
    /// 双線形補間、100% wet の binaural effect にかけ、`left` と `right` に書く。
    ///
    /// 3 つの slice の長さが `new` の frame 長と違うときは `BufferLength`。
    pub(crate) fn apply(
        &mut self,
        mono: &[f32],
        direction: [f32; 3],
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<(), AudioError> {
        if mono.len() != self.frames || left.len() != self.frames || right.len() != self.frames {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        self.input
            .channel_mut(0)
            .ok_or(AudioError::new(ErrorCode::BackendFailure))?
            .copy_from_slice(mono);

        let mut params = sys::IPLBinauralEffectParams {
            direction: sys::IPLVector3 {
                x: direction[0],
                y: direction[1],
                z: direction[2],
            },
            interpolation: HRTF_INTERPOLATION,
            spatial_blend: 1.0,
            hrtf: self.hrtf.0,
            peak_delays: ptr::null_mut(),
        };
        // SAFETY: effect と hrtf は有効なハンドル。input と output は別々の staging buffer で、
        // 呼出しの間だけ SDK に借りる（SDK は呼出し後にポインタを保持しない契約）。
        // Apply は in-place 不可だが、入出力は別の領域。
        // 戻り値の tail 状態は使わない。flush は tail 長を `tail_size` で決める。
        let _state = unsafe {
            sys::iplBinauralEffectApply(
                self.effect.0,
                &raw mut params,
                &raw mut self.input.raw,
                &raw mut self.output.raw,
            )
        };
        self.copy_output(left, right)
    }

    /// 内部 buffer に残る tail のサンプル数（frames）。
    pub(crate) fn tail_size(&self) -> usize {
        // SAFETY: effect は有効なハンドル。
        let size = unsafe { sys::iplBinauralEffectGetTailSize(self.effect.0) };
        usize::try_from(size).unwrap_or(0)
    }

    /// SDK の `iplBinauralEffectGetTail` で tail を 1 frame 分（frame 長）取り出す。
    /// 戻り値は「tail が残っていない」とき true。
    ///
    /// 4.8.1 の `GetTail` は、最後に処理した block の末尾 `frame 長 / 4` frames の入力に対する
    /// 応答を欠く（PoC の記録を参照）。そのため processor の flush では使わず、
    /// 特性の記録用にテストだけが呼ぶ。
    #[cfg(test)]
    pub(crate) fn get_tail(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<bool, AudioError> {
        if left.len() != self.frames || right.len() != self.frames {
            return Err(AudioError::new(ErrorCode::BufferLength));
        }
        // SAFETY: effect は有効なハンドル。output は 2ch、frame 長の staging buffer。
        let state =
            unsafe { sys::iplBinauralEffectGetTail(self.effect.0, &raw mut self.output.raw) };
        self.copy_output(left, right)?;
        Ok(state == sys::IPL_AUDIOEFFECTSTATE_TAILCOMPLETE)
    }

    /// effect の履歴と tail を消去する。
    pub(crate) fn reset(&mut self) {
        // SAFETY: effect は有効なハンドル。
        unsafe { sys::iplBinauralEffectReset(self.effect.0) };
    }

    fn copy_output(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), AudioError> {
        let l = self
            .output
            .channel_mut(0)
            .ok_or(AudioError::new(ErrorCode::BackendFailure))?;
        left.copy_from_slice(l);
        let r = self
            .output
            .channel_mut(1)
            .ok_or(AudioError::new(ErrorCode::BackendFailure))?;
        right.copy_from_slice(r);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::probe::{self, Stage};
    use super::*;

    const B: usize = 1024;

    #[test]
    fn create_and_drop_release_every_object() {
        let before = probe::live_objects();
        let engine = Engine::new(48_000, B).expect("SDK が使える環境では作成できる");
        assert_eq!(
            probe::live_objects() - before,
            5,
            "context、HRTF、effect、入力 buffer、出力 buffer の 5 つ"
        );
        drop(engine);
        assert_eq!(probe::live_objects(), before, "drop で全部解放する");
    }

    #[test]
    fn failure_at_every_stage_releases_created_objects() {
        for stage in [
            Stage::Context,
            Stage::Hrtf,
            Stage::Effect,
            Stage::InputBuffer,
            Stage::OutputBuffer,
        ] {
            let before = probe::live_objects();
            probe::fail_at(Some(stage));
            let result = Engine::new(48_000, B);
            probe::fail_at(None);
            let err = result.expect_err("注入した段階で失敗する");
            assert_eq!(err.code, ErrorCode::BackendFailure, "{stage:?}");
            assert_eq!(
                probe::live_objects(),
                before,
                "{stage:?} の失敗後に作成済みの object が残らない"
            );
        }
    }

    #[test]
    fn real_sdk_error_is_reported_without_leak() {
        // サンプルレート 0 は SDK が HRTF の作成で拒否する（実エンジンのエラー）。
        let before = probe::live_objects();
        let err = Engine::new(0, B).expect_err("レート 0 は SDK が拒否する");
        assert_eq!(
            err.code,
            ErrorCode::BackendFailure,
            "SDK のエラーは BackendFailure"
        );
        assert!(err.backend_code.is_some(), "SDK のコードが付く");
        assert_eq!(probe::live_objects(), before, "実エラーでも解放する");
    }

    #[test]
    fn apply_rejects_length_mismatch_without_calling_sdk() {
        let mut engine = Engine::new(48_000, B).expect("作成できる");
        let mono = vec![0.0_f32; B];
        let (mut l, mut r) = (vec![0.0_f32; B], vec![0.0_f32; B]);
        let dir = [0.0, 0.0, -1.0];
        for (m, ll, rr) in [(B - 1, B, B), (B, B + 1, B), (B, B, 0)] {
            let mut lbuf = vec![0.0_f32; ll];
            let mut rbuf = vec![0.0_f32; rr];
            let err = engine
                .apply(&mono[..m.min(B)], dir, &mut lbuf, &mut rbuf)
                .expect_err("長さの不一致は拒否する");
            assert_eq!(err.code, ErrorCode::BufferLength, "{m} {ll} {rr}");
        }
        engine
            .apply(&mono, dir, &mut l, &mut r)
            .expect("正しい長さは通る");
    }

    #[test]
    fn unaligned_slices_are_accepted() {
        // staging buffer 経由なので、呼出し側の slice の alignment（f32 の 4 byte だけ）で足りる。
        let mut engine = Engine::new(48_000, B).expect("作成できる");
        let mut storage = vec![0.0_f32; B + 3];
        storage[1] = 0.5;
        let mut out_l = vec![0.0_f32; B + 3];
        let mut out_r = vec![0.0_f32; B + 3];
        engine
            .apply(
                &storage[1..=B],
                [1.0, 0.0, 0.0],
                &mut out_l[3..B + 3],
                &mut out_r[1..=B],
            )
            .expect("alignment が 16 byte でない slice でも処理できる");
        assert!(
            out_l.iter().chain(&out_r).all(|v| v.is_finite()),
            "出力は finite"
        );
        assert!(
            out_l[3..B + 3].iter().any(|v| v.abs() > 1e-3),
            "非無音の入力は出力に現れる"
        );
    }

    /// `GetTail` の特性の記録。最後の block の入力位置 `pos` のインパルスについて、
    /// `GetTail` の出力と、無音を `Apply` した出力（基準）を比べる。
    /// SDK 4.8.1 では `pos` が block 末尾の `B / 4` frames に入ると応答が欠ける。
    /// processor の flush はこのため `GetTail` を使わない。SDK を更新したら測り直す。
    #[test]
    fn get_tail_loses_the_response_of_the_last_quarter_block() {
        let dir = [0.5, 0.2, -0.8];
        let zeros = vec![0.0_f32; B];
        let mut by_apply = Engine::new(48_000, B).expect("作成できる");
        let mut by_tail = Engine::new(48_000, B).expect("作成できる");
        let (mut l, mut r) = (vec![0.0_f32; B], vec![0.0_f32; B]);
        let (mut tl, mut tr) = (vec![0.0_f32; B], vec![0.0_f32; B]);
        let mut first_mismatch = None;
        let mut worst_loss = 0.0_f32;
        for pos in 0..B {
            let mut x = vec![0.0_f32; B];
            x[pos] = 1.0;
            by_apply.reset();
            by_tail.reset();
            by_apply.apply(&x, dir, &mut l, &mut r).expect("apply");
            by_tail.apply(&x, dir, &mut tl, &mut tr).expect("apply");
            // 基準: 続けて無音を処理した 1 block 目。
            by_apply.apply(&zeros, dir, &mut l, &mut r).expect("apply");
            let complete = by_tail.get_tail(&mut tl, &mut tr).expect("get_tail");
            assert!(complete, "tail は 1 frame（{B} frames）で完了する");
            let diff = l
                .iter()
                .zip(&tl)
                .chain(r.iter().zip(&tr))
                .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
            if diff > 1e-5 && first_mismatch.is_none() {
                first_mismatch = Some(pos);
            }
            worst_loss = worst_loss.max(diff);
            if pos < 3 * B / 4 {
                assert!(
                    diff <= 1e-5,
                    "pos {pos}: 先頭 3/4 の入力では GetTail は基準と一致する（差 {diff}）"
                );
            }
        }
        println!(
            "METRIC GetTail: 基準との差が 1e-5 を超える最初の入力位置 = {first_mismatch:?}, 最大差 = {worst_loss:.4}"
        );
        assert!(
            first_mismatch.is_some(),
            "末尾の入力で差が出ること（出なくなったら flush の方式を見直せる）"
        );
    }
}
