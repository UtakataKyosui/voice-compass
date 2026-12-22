//! preset の検査の失敗。

use std::fmt;

use trajectory::TrajectoryError;

/// 拒否した理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// JSON として読めない。詳細は parser の説明。
    Json(String),
    /// JSON の object でない。
    NotAnObject,
    /// 必須のフィールドがない。
    Missing,
    /// 型が違う。
    WrongType,
    /// schema にないフィールド。
    UnknownField,
    /// 対応していない `schema_version`。
    UnsupportedVersion,
    /// NaN か無限大。
    NotFinite,
    /// 範囲外。
    OutOfRange,
    /// 空の文字列。
    Empty,
    /// 軌跡が軌跡 schema v1 の検証を通らない。`field` は preset の中の位置にしてある。
    Trajectory(TrajectoryError),
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(detail) => write!(f, "JSON として読めません: {detail}"),
            Self::NotAnObject => f.write_str("object ではありません"),
            Self::Missing => f.write_str("必須のフィールドがありません"),
            Self::WrongType => f.write_str("型が違います"),
            Self::UnknownField => f.write_str("schema にないフィールドです"),
            Self::UnsupportedVersion => f.write_str("対応していない schema_version です"),
            Self::NotFinite => f.write_str("有限の数ではありません"),
            Self::OutOfRange => f.write_str("範囲外です"),
            Self::Empty => f.write_str("空にできません"),
            // 位置と理由を持つので、そのまま表示する。
            Self::Trajectory(error) => error.fmt(f),
        }
    }
}

/// どのフィールドが、なぜ拒否されたか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetError {
    /// `eq.low_db` のような位置。文書全体の失敗では空。
    pub field: String,
    /// 理由。
    pub reason: Reason,
}

impl PresetError {
    pub(crate) fn new(field: impl Into<String>, reason: Reason) -> Self {
        Self {
            field: field.into(),
            reason,
        }
    }

    /// 軌跡の中の位置（`keyframes[1].time_s`、全体は `$`）を、preset の中の位置にする。
    pub(crate) fn in_trajectory(mut error: TrajectoryError) -> Self {
        error.field = if error.field == "$" {
            "trajectory".to_owned()
        } else {
            format!("trajectory.{}", error.field)
        };
        Self::new(error.field.clone(), Reason::Trajectory(error))
    }
}

impl fmt::Display for PresetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 軌跡の理由は位置を含むので、重ねて書かない。
        if self.field.is_empty() || matches!(self.reason, Reason::Trajectory(_)) {
            self.reason.fmt(f)
        } else {
            write!(f, "{}: {}", self.field, self.reason)
        }
    }
}

impl std::error::Error for PresetError {}
