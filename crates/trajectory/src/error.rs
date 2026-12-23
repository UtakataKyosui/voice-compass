//! 軌跡の検査のエラー。

use std::fmt;

/// 拒否した理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// JSON として読めない。`NaN` や `1e999` のような数値もここに入る。
    InvalidJson,
    /// 値の型が違う。
    InvalidType,
    /// 必須の field がない。
    MissingField,
    /// schema v1 にない field がある。
    UnknownField,
    /// 同じ object に同じ field が 2 回ある。
    DuplicateField,
    /// `schema_version` が 1 でない。
    UnsupportedSchemaVersion,
    /// `keyframes` が空。
    Empty,
    /// 先頭のキーの時刻が 0 でない。
    FirstTimeNotZero,
    /// 時刻が厳密昇順でない（負の時刻、重複、順不同）。
    NotStrictlyIncreasing,
    /// 非有限値。
    NotFinite,
    /// 仰角か距離が範囲外。
    OutOfRange,
    /// 入力の終端より後の時刻。
    BeyondEndOfInput,
}

impl Reason {
    /// 機械で判別するための名前。
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidJson => "invalid_json",
            Self::InvalidType => "invalid_type",
            Self::MissingField => "missing_field",
            Self::UnknownField => "unknown_field",
            Self::DuplicateField => "duplicate_field",
            Self::UnsupportedSchemaVersion => "unsupported_schema_version",
            Self::Empty => "empty_keyframes",
            Self::FirstTimeNotZero => "first_time_not_zero",
            Self::NotStrictlyIncreasing => "not_strictly_increasing",
            Self::NotFinite => "not_finite",
            Self::OutOfRange => "out_of_range",
            Self::BeyondEndOfInput => "beyond_end_of_input",
        }
    }

    const fn explanation(self) -> &'static str {
        match self {
            Self::InvalidJson => "JSON として読めません",
            Self::InvalidType => "値の型が違います",
            Self::MissingField => "必須の field がありません",
            Self::UnknownField => "schema v1 にない field です",
            Self::DuplicateField => "同じ field が 2 回あります",
            Self::UnsupportedSchemaVersion => "schema_version は 1 だけに対応します",
            Self::Empty => "キーが 1 つ以上必要です",
            Self::FirstTimeNotZero => "先頭の time_s は 0 にしてください",
            Self::NotStrictlyIncreasing => "時刻は厳密昇順にしてください（並べ替えません）",
            Self::NotFinite => "有限の数値にしてください",
            Self::OutOfRange => "範囲外です（仰角 -90〜90、距離 0.1〜10 m）",
            Self::BeyondEndOfInput => "入力の終端より後の時刻です",
        }
    }
}

/// 軌跡を拒否した場所と理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrajectoryError {
    /// JSON の中の位置（例: `keyframes[2].time_s`）。全体を指すときは `$`。
    pub field: String,
    /// 理由。
    pub reason: Reason,
    /// JSON の構文エラーの行と列などの補足。
    pub detail: Option<String>,
}

impl TrajectoryError {
    pub(crate) fn new(field: impl Into<String>, reason: Reason) -> Self {
        Self {
            field: field.into(),
            reason,
            detail: None,
        }
    }

    pub(crate) fn in_key(index: usize, field: &str, reason: Reason) -> Self {
        Self::new(format!("keyframes[{index}].{field}"), reason)
    }
}

impl fmt::Display for TrajectoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}（{}）",
            self.field,
            self.reason.explanation(),
            self.reason.code()
        )?;
        if let Some(detail) = &self.detail {
            write!(f, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for TrajectoryError {}
