//! 音源の軌跡（`e02-spatial-trajectory` の trajectory、Issue #9）。
//!
//! キーフレームの JSON（schema v1）を読んで検証する。不正な値は clamp や並べ替えをせず、
//! フィールドの位置と理由を返す。WAV の入出力、DSP、CLI、GUI には依存しない。

mod error;
mod json;

pub use error::{Reason, TrajectoryError};

use audio_core::Params;

/// 時刻と frame の換算に使うサンプルレート（Hz）。
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// 軌跡の 1 点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    /// 入力の先頭からの時刻（秒）。
    pub time_s: f64,
    /// その時刻の位置。
    pub position: Params,
}

/// 検証を通った軌跡。キーは 1 つ以上で、時刻は 0 から始まる厳密昇順。
#[derive(Debug, Clone, PartialEq)]
pub struct Trajectory {
    keyframes: Vec<Keyframe>,
}

/// 入力の先頭から `frame` 番目の時刻（秒）。`frame / 48000`。
#[must_use]
pub fn seconds_of_frame(frame: u64) -> f64 {
    // 2^53 未満の frame 番号は、上下 32 bit に分ければ丸めなしで f64 にできる。
    let high = u32::try_from(frame >> 32).unwrap_or(u32::MAX);
    let low = u32::try_from(frame & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    (f64::from(high) * 4_294_967_296.0 + f64::from(low)) / f64::from(SAMPLE_RATE_HZ)
}

impl Trajectory {
    /// 軌跡 JSON schema v1 を読む。
    ///
    /// # Errors
    /// JSON として読めない、schema に合わない、キーが検査を通らない場合。
    pub fn parse(json: &str) -> Result<Self, TrajectoryError> {
        Self::new(json::keyframes(json)?)
    }

    /// キーの列を検査して軌跡にする。順序は変えない。
    ///
    /// # Errors
    /// キーがない、先頭の時刻が 0 でない、時刻が厳密昇順でない、時刻か位置が非有限か範囲外の場合。
    pub fn new(keyframes: Vec<Keyframe>) -> Result<Self, TrajectoryError> {
        if keyframes.is_empty() {
            return Err(TrajectoryError::new("keyframes", Reason::Empty));
        }
        let mut previous = None;
        for (index, key) in keyframes.iter().enumerate() {
            validate_key(index, key, previous)?;
            previous = Some(key.time_s);
        }
        Ok(Self { keyframes })
    }

    /// キーの列（入力の順）。
    #[must_use]
    pub fn keyframes(&self) -> &[Keyframe] {
        &self.keyframes
    }

    /// 時刻 `time_s`（秒）の位置。方位は `[-180, 180)` deg。
    ///
    /// 隣り合うキーの間は `Params::interpolate` で補間し、最終キー以降は最後の位置を保持する。
    /// 0 より前と NaN は先頭の位置にする。確保しない。
    #[must_use]
    pub fn position_at(&self, time_s: f64) -> Params {
        // `new` がキー 1 つ以上を保証する。
        let after = self.keyframes.partition_point(|key| key.time_s <= time_s);
        let from = &self.keyframes[after.saturating_sub(1)];
        let Some(to) = self.keyframes.get(after).filter(|_| after > 0) else {
            return from.position.interpolate(&from.position, 0.0);
        };
        let t = (time_s - from.time_s) / (to.time_s - from.time_s);
        from.position.interpolate(&to.position, narrow(t))
    }

    /// 先頭の入力 frame が `start_frame` の block の位置。時刻 `start_frame / 48000` で評価する。
    #[must_use]
    pub fn position_at_frame(&self, start_frame: u64) -> Params {
        self.position_at(seconds_of_frame(start_frame))
    }

    /// すべてのキーの時刻が、長さ `input_frames` の入力の終端以下かを検査する。
    /// 終端ちょうど（`input_frames / 48000` 秒）は受け付ける。
    ///
    /// # Errors
    /// 終端より後のキーがある場合は、最初のそのキーの `time_s` を返す。
    pub fn ensure_within(&self, input_frames: u64) -> Result<(), TrajectoryError> {
        let end = seconds_of_frame(input_frames);
        match self.keyframes.iter().position(|key| key.time_s > end) {
            None => Ok(()),
            Some(index) => Err(TrajectoryError::in_key(
                index,
                "time_s",
                Reason::BeyondEndOfInput,
            )),
        }
    }
}

/// `[0, 1]` の割合を f32 にする。
fn narrow(t: f64) -> f32 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "f64 から f32 への TryFrom はない。[0, 1] の値で、丸めるだけである"
    )]
    let narrowed = t as f32;
    narrowed
}

/// `previous` は直前のキーの時刻。先頭のキーでは `None`。
fn validate_key(
    index: usize,
    key: &Keyframe,
    previous: Option<f64>,
) -> Result<(), TrajectoryError> {
    let fail = |field, reason| Err(TrajectoryError::in_key(index, field, reason));
    if !key.time_s.is_finite() {
        return fail("time_s", Reason::NotFinite);
    }
    match previous {
        None if key.time_s != 0.0 => return fail("time_s", Reason::FirstTimeNotZero),
        Some(previous) if key.time_s <= previous => {
            return fail("time_s", Reason::NotStrictlyIncreasing);
        }
        _ => {}
    }
    let position = key.position;
    // 範囲の正本は `Params::validate`。どの field かを知るため、1 つずつ差し替えて検査する。
    let valid = Params {
        azimuth_deg: 0.0,
        elevation_deg: 0.0,
        distance_m: 1.0,
    };
    let fields = [
        (
            "azimuth_deg",
            position.azimuth_deg,
            Params {
                azimuth_deg: position.azimuth_deg,
                ..valid
            },
        ),
        (
            "elevation_deg",
            position.elevation_deg,
            Params {
                elevation_deg: position.elevation_deg,
                ..valid
            },
        ),
        (
            "distance_m",
            position.distance_m,
            Params {
                distance_m: position.distance_m,
                ..valid
            },
        ),
    ];
    for (field, value, probe) in fields {
        if !value.is_finite() {
            return fail(field, Reason::NotFinite);
        }
        if probe.validate().is_err() {
            return fail(field, Reason::OutOfRange);
        }
    }
    Ok(())
}
