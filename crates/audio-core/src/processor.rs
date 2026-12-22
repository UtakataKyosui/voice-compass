//! `AudioProcessor` の契約。`docs/AUDIO_PIPELINE.md`（Issue #17）の 2〜6 節に対応する。
//!
//! この module は型と検査だけを持ち、HRTF や SDK には依存しない。実装は `spatial-dsp` など
//! 別 crate に置く。型の名前は #8 で最終化してよいが、長さ・エラー・状態の契約は変えない。

use core::fmt;

/// 標準エラーの分類。診断の詳細文字列は非リアルタイム側で組み立てる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// サンプルレートやチャンネル数が MVP の規約外。
    UnsupportedFormat,
    /// 空入力、範囲外のパラメータ、`block_frames == 0` など。
    InvalidParameter,
    /// `prepare` 前の呼出し、flush 開始後の `process` など。
    InvalidState,
    /// slice の長さが `block_frames` と一致しない。
    BufferLength,
    /// 入力が NaN、Inf、または絶対値が 1 を超える。
    NonFiniteSample,
    /// SDK のエラー。`AudioError::backend_code` に SDK のコードを入れる。
    BackendFailure,
}

/// DSP のエラー。panic の代わりに `Result` で返す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioError {
    /// エラーの分類。
    pub code: ErrorCode,
    /// 位置付きエラー用の frame 番号。processor は block 内の index を入れ、
    /// offline の renderer が block の開始位置を足して入力 timeline 上の位置にする。
    pub frame: Option<u64>,
    /// SDK 由来のコード。診断用。
    pub backend_code: Option<i32>,
}

impl AudioError {
    /// 位置も SDK コードも持たないエラーを作る。
    #[must_use]
    pub const fn new(code: ErrorCode) -> Self {
        Self {
            code,
            frame: None,
            backend_code: None,
        }
    }

    /// frame 番号（単位は frames、0 始まり）を付ける。
    #[must_use]
    pub const fn with_frame(mut self, frame: u64) -> Self {
        self.frame = Some(frame);
        self
    }

    /// SDK のエラーコードを付ける。
    #[must_use]
    pub const fn with_backend_code(mut self, backend_code: i32) -> Self {
        self.backend_code = Some(backend_code);
        self
    }
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.code)?;
        if let Some(frame) = self.frame {
            write!(f, " (frame {frame})")?;
        }
        if let Some(code) = self.backend_code {
            write!(f, " (backend code {code})")?;
        }
        Ok(())
    }
}

impl std::error::Error for AudioError {}

/// 受け付ける距離の下限（m）。
pub const MIN_DISTANCE_M: f32 = 0.1;
/// 受け付ける距離の上限（m）。
pub const MAX_DISTANCE_M: f32 = 10.0;

/// block 先頭でスナップショットして適用するパラメータ。座標は #9（+X 右、+Y 上、-Z 正面。
/// 方位は正面 0 deg、右 +90 deg、左 -90 deg）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// 方位角（deg）。finite なら任意の値を受け、`normalized_azimuth_deg` で正規化する。
    pub azimuth_deg: f32,
    /// 仰角（deg）。範囲は `[-90, 90]`。+ が上。
    pub elevation_deg: f32,
    /// 距離（m）。範囲は `[MIN_DISTANCE_M, MAX_DISTANCE_M]`。
    pub distance_m: f32,
}

impl Params {
    /// 検査する。全 field が finite、`elevation_deg` が `[-90, 90]`、`distance_m` が
    /// `[MIN_DISTANCE_M, MAX_DISTANCE_M]`（`[0.1, 10]` m）であること。違反は `InvalidParameter`（黙って clamp しない）。
    ///
    /// # Errors
    /// 範囲外または非 finite の field があるとき `InvalidParameter`。
    pub fn validate(&self) -> Result<(), AudioError> {
        let ok = self.azimuth_deg.is_finite()
            && self.elevation_deg.is_finite()
            && (-90.0..=90.0).contains(&self.elevation_deg)
            // NaN と Inf は範囲に含まれない。
            && (MIN_DISTANCE_M..=MAX_DISTANCE_M).contains(&self.distance_m);
        if ok {
            Ok(())
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }

    /// `self` から `to` へ割合 `t`（0 で `self`、1 で `to`）だけ進んだ位置。
    ///
    /// 方位は最短の向きで、差がちょうど 180 deg のときは正方向（方位が増える向き）。結果の方位は
    /// `[-180, 180)`。仰角と距離は線形で、両端の値の範囲から出ない。
    /// 検査はしない（呼出し側が両端の `validate` を済ませ、`t` を `[0, 1]` にする）。
    #[must_use]
    pub fn interpolate(&self, to: &Self, t: f32) -> Self {
        let from_azimuth = self.normalized_azimuth_deg();
        let mut delta = wrap_deg(to.normalized_azimuth_deg() - from_azimuth);
        // f32 の丸めで 180 deg の差が -180 の側に落ちても、正方向にする。
        if delta <= -180.0 + HALF_TURN_TOLERANCE_DEG {
            delta += 360.0;
        }
        let lerp = |a: f32, b: f32| (a + (b - a) * t).clamp(a.min(b), a.max(b));
        Self {
            azimuth_deg: wrap_deg(from_azimuth + delta * t),
            elevation_deg: lerp(self.elevation_deg, to.elevation_deg),
            distance_m: lerp(self.distance_m, to.distance_m),
        }
    }

    /// 方位角を `[-180, 180)` deg に正規化した値。finite でない入力は NaN を返す。
    #[must_use]
    pub fn normalized_azimuth_deg(&self) -> f32 {
        wrap_deg(self.azimuth_deg)
    }
}

/// 180 deg の差とみなす幅（deg）。360 付近の f32 の刻み（約 3e-5）より大きくする。
const HALF_TURN_TOLERANCE_DEG: f32 = 1e-4;

/// 角度（deg）を `[-180, 180)` にする。
fn wrap_deg(deg: f32) -> f32 {
    // 先に剰余を取る。大きな値に 180 を足すと f32 の丸めで消えるため。
    let r = deg.rem_euclid(360.0);
    if r >= 180.0 { r - 360.0 } else { r }
}

/// `flush` の完了状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlushStatus {
    /// processor の出力が `L + P + T` frames に達した。
    Complete,
    /// まだ出力が残っている。
    Remaining,
}

/// `flush` の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlushResult {
    /// 先頭から有効な frames 数（`0..=block_frames`）。残りは未定義なので読まない。
    pub valid_frames: usize,
    /// 完了状態。
    pub status: FlushStatus,
}

/// 補償可能な遅延と tail。単位はどちらも frames。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// 純粋遅延 L。出力ストリームの先頭 L frames は捨てる。
    pub latency_frames: usize,
    /// 論理入力終端の後に続く有効な応答 T。
    pub tail_frames: usize,
}

/// mono から stereo への変換器。契約の全文は `docs/AUDIO_PIPELINE.md` の 2〜6 節。
///
/// 状態は `Created`、`Prepared`、`Running`、`Flushed`、`Faulted`。状態に合わない呼出しは
/// `InvalidState` を返す。`process` と `flush` の slice は planar で、長さは `block_frames`。
pub trait AudioProcessor {
    /// L と T。`prepare` の後に確定する。`prepare` 前は 0 を返す。
    fn timing(&self) -> Timing;

    /// 確保と初期化。`Created` からだけ呼べる。
    ///
    /// # Errors
    /// `sample_rate != 48000` は `UnsupportedFormat`、`block_frames == 0` は
    /// `InvalidParameter`、`Created` 以外は `InvalidState`、SDK の失敗は `BackendFailure`。
    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError>;

    /// `mono.len() == left.len() == right.len() == block_frames`。成功時は `block_frames`
    /// frames を left と right に書く。入力は finite かつ `[-1, 1]`。
    ///
    /// # Errors
    /// 長さの不一致は `BufferLength`、不正な入力は `NonFiniteSample`、不正な `params` は
    /// `InvalidParameter`、状態違反は `InvalidState`（いずれも SDK 呼出し前）。
    /// SDK の失敗は `BackendFailure` で、`Faulted` になる。
    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError>;

    /// 最大 `block_frames` frames を left と right に書く。
    ///
    /// # Errors
    /// 長さの不一致は `BufferLength`、状態違反は `InvalidState`、SDK の失敗は `BackendFailure`。
    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError>;

    /// 履歴と tail を消去して `Prepared` に戻る。レートと block は維持する。
    ///
    /// # Errors
    /// `prepare` 前は `InvalidState`。
    fn reset(&mut self) -> Result<(), AudioError>;
}

#[cfg(test)]
mod tests {
    use super::{AudioError, ErrorCode, Params};

    fn params(azimuth_deg: f32, elevation_deg: f32, distance_m: f32) -> Params {
        Params {
            azimuth_deg,
            elevation_deg,
            distance_m,
        }
    }

    #[test]
    fn valid_params_are_accepted() {
        assert!(params(0.0, 0.0, 1.0).validate().is_ok(), "正面");
        assert!(
            params(720.0, 90.0, 0.1).validate().is_ok(),
            "方位は任意、仰角は端を含む"
        );
        assert!(
            params(-33.0, -90.0, 10.0).validate().is_ok(),
            "仰角 -90 は有効"
        );
    }

    #[test]
    fn invalid_params_are_rejected_with_invalid_parameter() {
        let invalid = [
            params(f32::NAN, 0.0, 1.0),
            params(f32::INFINITY, 0.0, 1.0),
            params(0.0, f32::NAN, 1.0),
            params(0.0, 90.5, 1.0),
            params(0.0, -90.5, 1.0),
            params(0.0, 0.0, 0.0),
            params(0.0, 0.0, -1.0),
            params(0.0, 0.0, f32::NAN),
            params(0.0, 0.0, f32::INFINITY),
            params(0.0, 0.0, f32::NEG_INFINITY),
            params(0.0, 0.0, 0.09),
            params(0.0, 0.0, 10.01),
        ];
        for p in invalid {
            assert_eq!(
                p.validate(),
                Err(AudioError::new(ErrorCode::InvalidParameter)),
                "{p:?} は拒否する"
            );
        }
    }

    #[test]
    fn interpolation_takes_the_shortest_way_and_the_positive_half_turn() {
        // (始点, 終点, 中間の方位)
        let cases = [
            (170.0, -170.0, -180.0),
            (-170.0, 170.0, -180.0),
            (0.0, 180.0, 90.0),
            (-90.0, 90.0, 0.0),
            (90.0, -90.0, -180.0),
            (0.1, 180.1, 90.1),
            (0.0, 360.0, 0.0),
            (10.0, 350.0, 0.0),
        ];
        for (from, to, middle) in cases {
            let got = params(from, 0.0, 1.0)
                .interpolate(&params(to, 0.0, 1.0), 0.5)
                .azimuth_deg;
            assert!(
                (got - middle).abs() < 1e-3,
                "{from} -> {to}: {got}（期待 {middle}）"
            );
        }
    }

    #[test]
    fn interpolation_stays_valid_between_the_range_limits() {
        let (from, to) = (params(0.0, -90.0, 0.1), params(0.0, 90.0, 10.0));
        for step in 0..=1000_u16 {
            let got = from.interpolate(&to, f32::from(step) / 1000.0);
            assert!(got.validate().is_ok(), "{step}: {got:?}");
        }
    }

    #[test]
    fn azimuth_wraps_into_half_open_range() {
        let cases = [
            (0.0, 0.0),
            (90.0, 90.0),
            (-90.0, -90.0),
            (180.0, -180.0),
            (-180.0, -180.0),
            (190.0, -170.0),
            (-190.0, 170.0),
            (540.0, -180.0),
            (360.0, 0.0),
            // 180 を先に足すと f32 の丸めで消える大きさ。1e10 ≡ 280 (mod 360)。
            (10_000_000_000.0, -80.0),
            (-10_000_000_000.0, 80.0),
            (-1e-8, 0.0),
        ];
        for (input, expected) in cases {
            let got = params(input, 0.0, 1.0).normalized_azimuth_deg();
            assert!(
                (got - expected).abs() < 1e-4,
                "{input} -> {got}（期待 {expected}）"
            );
        }
    }

    #[test]
    fn error_display_includes_position_and_backend_code() {
        let e = AudioError::new(ErrorCode::BackendFailure)
            .with_frame(7)
            .with_backend_code(3);
        let text = e.to_string();
        assert!(
            text.contains("BackendFailure") && text.contains('7') && text.contains('3'),
            "{text}"
        );
    }
}
