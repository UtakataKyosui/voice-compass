//! ASMR preset schema v1（e04-asmr-dsp の asmr-preset、Issue #81）。
//!
//! preset は 1 つの JSON で、位置、EQ、reverb、master gain を持つ。録音パスとデバイス ID は
//! 持たない（未知のフィールドは拒否する）。File IO はしない。値の範囲は DSP chain（`effects`）の
//! 型と `Params::validate` に合わせる。
//!
//! `trajectory` は `null`、省略、または E-02（#9）の軌跡 schema v1 の object。検証は `trajectory`
//! crate に任せる。

mod error;
mod parse;

use audio_core::Params;
use effects::{ChainSettings, EqSettings, GainDb, ReverbWet};
use serde::Serialize;
use trajectory::{Keyframe, Trajectory};

pub use error::{PresetError, Reason};

/// 読み書きする `schema_version`。
pub const SCHEMA_VERSION: u64 = 1;

/// 同梱 preset の JSON。
const BUNDLED: [&str; 4] = [
    include_str!("../presets/whisper.json"),
    include_str!("../presets/tapping.json"),
    include_str!("../presets/brushing.json"),
    include_str!("../presets/orbit.json"),
];

/// 同梱 preset（Whisper、Tapping、Brushing、Orbit の順）。すべて master -12dB で、chain の limiter は
/// 常に有効。Orbit は 8 秒で 1 周する軌跡を持つので、8 秒以上の入力が要る。
///
/// # Errors
/// 同梱の JSON が検査を通らない場合（テストで確かめている）。
pub fn bundled() -> Result<Vec<Preset>, PresetError> {
    BUNDLED.iter().map(|json| Preset::parse(json)).collect()
}

/// 検査を通った preset。
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    id: String,
    name: String,
    position: Params,
    eq: EqSettings,
    reverb: ReverbWet,
    master_gain: GainDb,
    trajectory: Option<Trajectory>,
}

#[derive(Serialize)]
struct Document<'a> {
    schema_version: u64,
    id: &'a str,
    name: &'a str,
    position: Position,
    trajectory: Option<TrajectoryDocument>,
    eq: Eq,
    reverb: Reverb,
    master_gain_db: f32,
}

/// 軌跡 schema v1 の書き出しの形。読み込みと検証は `Trajectory::parse` だけが行う。
#[derive(Serialize)]
struct TrajectoryDocument {
    schema_version: u64,
    keyframes: Vec<KeyframeDocument>,
}

#[derive(Serialize)]
struct KeyframeDocument {
    time_s: f64,
    azimuth_deg: f32,
    elevation_deg: f32,
    distance_m: f32,
}

impl From<&Trajectory> for TrajectoryDocument {
    fn from(trajectory: &Trajectory) -> Self {
        let keyframes = trajectory
            .keyframes()
            .iter()
            .map(|&Keyframe { time_s, position }| KeyframeDocument {
                time_s,
                azimuth_deg: position.azimuth_deg,
                elevation_deg: position.elevation_deg,
                distance_m: position.distance_m,
            })
            .collect();
        Self {
            schema_version: 1,
            keyframes,
        }
    }
}

#[derive(Serialize)]
struct Position {
    azimuth_deg: f32,
    elevation_deg: f32,
    distance_m: f32,
}

#[derive(Serialize)]
struct Eq {
    low_db: f32,
    high_db: f32,
}

#[derive(Serialize)]
struct Reverb {
    wet: f32,
}

impl Preset {
    /// 値を検査して preset を作る。EQ、reverb、master gain は型が範囲を保証する。軌跡はなしで、
    /// 必要なら [`Preset::with_trajectory`] で足す。
    ///
    /// # Errors
    /// `id` か `name` が空、`position` が非有限か範囲外の場合。
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        position: Params,
        eq: EqSettings,
        reverb: ReverbWet,
        master_gain: GainDb,
    ) -> Result<Self, PresetError> {
        let (id, name) = (id.into(), name.into());
        for (field, value) in [("id", &id), ("name", &name)] {
            if value.is_empty() {
                return Err(PresetError::new(field, Reason::Empty));
            }
        }
        parse::check_position(position)?;
        Ok(Self {
            id,
            name,
            position,
            eq,
            reverb,
            master_gain,
            trajectory: None,
        })
    }

    /// 検証済みの軌跡を持たせる。
    #[must_use]
    pub fn with_trajectory(mut self, trajectory: Trajectory) -> Self {
        self.trajectory = Some(trajectory);
        self
    }

    /// 音源の軌跡。ある場合、音源の位置はこれに従い、[`Preset::position`] は使わない。
    #[must_use]
    pub const fn trajectory(&self) -> Option<&Trajectory> {
        self.trajectory.as_ref()
    }

    /// 軌跡だけを軌跡 schema v1 の JSON にする。軌跡がなければ `None`。
    ///
    /// # Errors
    /// JSON にできない場合（検査を通った値では起きない）。
    pub fn trajectory_json(&self) -> Result<Option<String>, PresetError> {
        self.trajectory
            .as_ref()
            .map(|trajectory| pretty(&TrajectoryDocument::from(trajectory)))
            .transpose()
    }

    /// 識別子。
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// 表示名。
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 音源の位置。軌跡がない場合に使う。
    #[must_use]
    pub const fn position(&self) -> Params {
        self.position
    }

    /// DSP chain の設定。input gain は 0dB。
    #[must_use]
    pub fn chain_settings(&self) -> ChainSettings {
        ChainSettings {
            input_gain: GainDb::UNITY,
            eq: self.eq,
            reverb: self.reverb,
            master_gain: self.master_gain,
        }
    }

    /// schema v1 の JSON にする。
    ///
    /// # Errors
    /// JSON にできない場合（検査を通った値では起きない）。
    pub fn to_json(&self) -> Result<String, PresetError> {
        let document = Document {
            schema_version: SCHEMA_VERSION,
            id: &self.id,
            name: &self.name,
            position: Position {
                azimuth_deg: self.position.azimuth_deg,
                elevation_deg: self.position.elevation_deg,
                distance_m: self.position.distance_m,
            },
            trajectory: self.trajectory.as_ref().map(TrajectoryDocument::from),
            eq: Eq {
                low_db: self.eq.low_db(),
                high_db: self.eq.high_db(),
            },
            reverb: Reverb {
                wet: self.reverb.value(),
            },
            master_gain_db: self.master_gain.db(),
        };
        pretty(&document)
    }

    /// schema v1 の JSON を読む。
    ///
    /// # Errors
    /// JSON でない、`schema_version` が 1 でない、フィールドの欠落、未知のフィールド、型の違い、
    /// 非有限値、範囲外の値、軌跡 schema v1 に合わない軌跡。フィールドと理由を返す。
    pub fn parse(json: &str) -> Result<Self, PresetError> {
        parse::preset(json)
    }
}

fn pretty(document: &impl Serialize) -> Result<String, PresetError> {
    serde_json::to_string_pretty(document)
        .map_err(|error| PresetError::new("", Reason::Json(error.to_string())))
}
