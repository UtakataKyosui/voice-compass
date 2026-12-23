//! mono の shelf EQ（Issue #75、e04-asmr-dsp の D4）。
//!
//! low shelf 200Hz と high shelf 4kHz の biquad を直列につなぐ。係数は Audio EQ Cookbook
//! （RBJ）の式で、slope は S=1。内部は f64 で計算する。処理は確保もロックもしない。

use core::f64::consts::{PI, SQRT_2};

use audio_core::{AudioError, ErrorCode};

use crate::gain::SMOOTHING_FRAMES;

/// shelf のゲインの下限（dB）。
pub const MIN_EQ_DB: f32 = -6.0;
/// shelf のゲインの上限（dB）。
pub const MAX_EQ_DB: f32 = 6.0;
/// low shelf の周波数（Hz）。
const LOW_SHELF_HZ: f64 = 200.0;
/// high shelf の周波数（Hz）。
const HIGH_SHELF_HZ: f64 = 4_000.0;
/// サンプルレート（Hz）。
const SAMPLE_RATE_HZ: f64 = 48_000.0;
/// 平坦でない EQ の tail（frames）。
///
/// 入力（絶対値 1 以下）が終わった後の応答は、この frames より後のインパルス応答の絶対値の和を
/// 超えない。全設定の範囲で、その和が 1e-7（音声の回帰テストの無音の基準）以下になる最短の長さで、
/// 最長になるのは low +6dB のとき。係数を変えたら `eq/tests.rs` の検査で決め直す。
pub(crate) const EQ_TAIL_FRAMES: usize = 1_044;

/// 範囲を検査した EQ の設定。既定は両 shelf とも 0dB。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EqSettings {
    low_db: f32,
    high_db: f32,
}

impl EqSettings {
    /// low shelf と high shelf のゲイン（dB）。どちらも `-6..=6`。
    ///
    /// # Errors
    /// 範囲外と非有限値は `InvalidParameter`（clamp しない）。
    pub fn new(low_db: f32, high_db: f32) -> Result<Self, AudioError> {
        let range = MIN_EQ_DB..=MAX_EQ_DB;
        if range.contains(&low_db) && range.contains(&high_db) {
            Ok(Self { low_db, high_db })
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }

    /// low shelf（200Hz）のゲイン（dB）。
    #[must_use]
    pub const fn low_db(self) -> f32 {
        self.low_db
    }

    /// high shelf（4kHz）のゲイン（dB）。
    #[must_use]
    pub const fn high_db(self) -> f32 {
        self.high_db
    }
}

/// `a0` で正規化した biquad の係数。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coefficients {
    b: [f64; 3],
    a: [f64; 2],
}

impl Coefficients {
    /// 非有限の係数と不安定な極を拒否する。
    fn checked(b: [f64; 3], a: [f64; 3]) -> Result<Self, AudioError> {
        let [a0, a1, a2] = a;
        let b = b.map(|v| v / a0);
        let (a1, a2) = (a1 / a0, a2 / a0);
        let finite = b.iter().chain([&a1, &a2]).all(|v| v.is_finite());
        // 2 次の分母の極が単位円の内側にある条件。
        let stable = a2.abs() < 1.0 && a1.abs() < 1.0 + a2;
        if finite && stable {
            Ok(Self { b, a: [a1, a2] })
        } else {
            Err(AudioError::new(ErrorCode::InvalidParameter))
        }
    }

    /// low shelf と high shelf の式は、cos の項と 1 次の係数の符号だけが入れ替わる。
    fn shelf(kind: Shelf, gain_db: f32) -> Result<Self, AudioError> {
        let (frequency, side) = match kind {
            Shelf::Low => (LOW_SHELF_HZ, 1.0),
            Shelf::High => (HIGH_SHELF_HZ, -1.0),
        };
        let amplitude = 10.0_f64.powf(f64::from(gain_db) / 40.0);
        let w0 = 2.0 * PI * frequency / SAMPLE_RATE_HZ;
        let (sin, cos) = w0.sin_cos();
        // S=1 の alpha は sin(w0)/2 * sqrt(2)。
        let beta = 2.0 * amplitude.sqrt() * (sin / 2.0 * SQRT_2);
        let (plus, minus) = (amplitude + 1.0, (amplitude - 1.0) * side);
        Self::checked(
            [
                amplitude * (plus - minus * cos + beta),
                side * 2.0 * amplitude * ((amplitude - 1.0) - side * plus * cos),
                amplitude * (plus - minus * cos - beta),
            ],
            [
                plus + minus * cos + beta,
                side * -2.0 * ((amplitude - 1.0) + side * plus * cos),
                plus + minus * cos - beta,
            ],
        )
    }
}

#[derive(Debug, Clone, Copy)]
enum Shelf {
    Low,
    High,
}

/// Direct Form I の biquad。履歴は入出力の値なので、係数を替えても引き継げる。
#[derive(Debug, Clone, Copy)]
struct Biquad {
    coefficients: Coefficients,
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn step(&mut self, input: f64) -> f64 {
        let Coefficients { b, a } = self.coefficients;
        let output = b[0] * input + b[1] * self.x[0] + b[2] * self.x[1]
            - a[0] * self.y[0]
            - a[1] * self.y[1];
        self.x = [input, self.x[0]];
        self.y = [output, self.y[0]];
        output
    }
}

/// low shelf と high shelf の直列。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shelves {
    low: Biquad,
    high: Biquad,
}

impl Shelves {
    /// 履歴が 0 の状態で作る。
    pub(crate) fn new(settings: EqSettings) -> Result<Self, AudioError> {
        let section = |kind, db| {
            Coefficients::shelf(kind, db).map(|coefficients| Biquad {
                coefficients,
                x: [0.0; 2],
                y: [0.0; 2],
            })
        };
        Ok(Self {
            low: section(Shelf::Low, settings.low_db)?,
            high: section(Shelf::High, settings.high_db)?,
        })
    }

    /// 係数だけを `settings` にして、履歴を引き継ぐ。
    pub(crate) fn retuned(mut self, settings: EqSettings) -> Result<Self, AudioError> {
        let next = Self::new(settings)?;
        self.low.coefficients = next.low.coefficients;
        self.high.coefficients = next.high.coefficients;
        Ok(self)
    }

    pub(crate) fn step(&mut self, input: f32) -> f32 {
        narrow(self.high.step(self.low.step(f64::from(input))))
    }
}

/// EQ の段。設定の変更は、旧/新フィルタの出力を [`SMOOTHING_FRAMES`] かけて混ぜ替える。
#[derive(Debug, Clone, Copy)]
pub(crate) struct EqStage {
    active: Shelves,
    /// 移行先の filter と、混ぜ始めてからの frames。
    fading: Option<(Shelves, u16)>,
    /// 最後に受け取った設定。
    requested: EqSettings,
    /// `active` か、移行中なら移行先の設定。
    applied: EqSettings,
}

impl EqStage {
    pub(crate) fn new(settings: EqSettings) -> Result<Self, AudioError> {
        Ok(Self {
            active: Shelves::new(settings)?,
            fading: None,
            requested: settings,
            applied: settings,
        })
    }

    /// 設定を受け取る。移行中の場合は、終わってから次の移行を始める。
    pub(crate) fn set(&mut self, settings: EqSettings) -> Result<(), AudioError> {
        // 係数を検査できない設定は受け取らない。
        Shelves::new(settings)?;
        self.requested = settings;
        self.start_fade();
        Ok(())
    }

    fn start_fade(&mut self) {
        if self.fading.is_none()
            && self.requested != self.applied
            && let Ok(next) = self.active.retuned(self.requested)
        {
            self.fading = Some((next, 0));
            self.applied = self.requested;
        }
    }

    /// 履歴を消して、最後に受け取った設定にする。
    pub(crate) fn reset(&mut self) {
        if let Ok(next) = Self::new(self.requested) {
            *self = next;
        }
    }

    pub(crate) fn step(&mut self, input: f32) -> f32 {
        let old = self.active.step(input);
        let Some((next, position)) = self.fading.as_mut() else {
            return old;
        };
        let new = next.step(input);
        *position += 1;
        let weight = f32::from(*position) / f32::from(SMOOTHING_FRAMES);
        if *position >= SMOOTHING_FRAMES {
            self.active = *next;
            self.fading = None;
            self.start_fade();
        }
        old + (new - old) * weight
    }
}

fn narrow(value: f64) -> f32 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "f64 から f32 への TryFrom はない。丸めるだけである"
    )]
    let narrowed = value as f32;
    narrowed
}

#[cfg(test)]
mod tests;
