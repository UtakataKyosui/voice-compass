//! JSON の読み込みと検査。どのフィールドが原因かを返すため、object を 1 つずつ読む。

use audio_core::Params;
use effects::{EqSettings, GainDb, ReverbWet};
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use trajectory::Trajectory;

use crate::error::{PresetError, Reason};
use crate::{Preset, SCHEMA_VERSION};

/// object と、エラーに付ける位置。
struct Object<'a> {
    map: &'a Map<String, Value>,
    path: &'static str,
}

impl<'a> Object<'a> {
    fn new(value: &'a Value, path: &'static str, fields: &[&str]) -> Result<Self, PresetError> {
        let map = value
            .as_object()
            .ok_or_else(|| PresetError::new(path, Reason::NotAnObject))?;
        let object = Self { map, path };
        match map.keys().find(|key| !fields.contains(&key.as_str())) {
            Some(key) => Err(PresetError::new(object.at(key), Reason::UnknownField)),
            None => Ok(object),
        }
    }

    fn at(&self, name: &str) -> String {
        if self.path.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.path)
        }
    }

    fn get(&self, name: &str) -> Result<&'a Value, PresetError> {
        self.map
            .get(name)
            .ok_or_else(|| PresetError::new(self.at(name), Reason::Missing))
    }

    fn string(&self, name: &str) -> Result<&'a str, PresetError> {
        self.get(name)?
            .as_str()
            .ok_or_else(|| PresetError::new(self.at(name), Reason::WrongType))
    }

    fn number(&self, name: &str) -> Result<f32, PresetError> {
        let number: f32 = serde_json::from_value(self.get(name)?.clone())
            .map_err(|_| PresetError::new(self.at(name), Reason::WrongType))?;
        if number.is_finite() {
            Ok(number)
        } else {
            Err(PresetError::new(self.at(name), Reason::NotFinite))
        }
    }
}

fn out_of_range(field: &str) -> PresetError {
    PresetError::new(field, Reason::OutOfRange)
}

/// 範囲の正本は `Params::validate`。どの field かを知るため、1 つずつ差し替えて検査する。
pub(crate) fn check_position(position: Params) -> Result<(), PresetError> {
    let valid = Params {
        azimuth_deg: 0.0,
        elevation_deg: 0.0,
        distance_m: 1.0,
    };
    let fields = [
        (
            "position.azimuth_deg",
            position.azimuth_deg,
            Params {
                azimuth_deg: position.azimuth_deg,
                ..valid
            },
        ),
        (
            "position.elevation_deg",
            position.elevation_deg,
            Params {
                elevation_deg: position.elevation_deg,
                ..valid
            },
        ),
        (
            "position.distance_m",
            position.distance_m,
            Params {
                distance_m: position.distance_m,
                ..valid
            },
        ),
    ];
    for (field, value, probe) in fields {
        if !value.is_finite() {
            return Err(PresetError::new(field, Reason::NotFinite));
        }
        probe.validate().map_err(|_| out_of_range(field))?;
    }
    Ok(())
}

/// `trajectory` は元の文字列のまま `Trajectory::parse` に渡す。[`Value`] にすると重複した field が
/// 後の値で上書きされ、軌跡 schema v1 の検査が効かなくなる。
#[derive(Deserialize)]
struct Embedded<'a> {
    #[serde(borrow, default)]
    trajectory: Option<&'a RawValue>,
}

/// `null` と省略は軌跡なし。
fn embedded_trajectory(json: &str) -> Result<Option<Trajectory>, PresetError> {
    // 全体は JSON として読めているので、ここで失敗するのは `trajectory` の重複だけである。
    let embedded: Embedded<'_> = serde_json::from_str(json)
        .map_err(|error| PresetError::new("trajectory", Reason::Json(error.to_string())))?;
    embedded
        .trajectory
        .map(|raw| Trajectory::parse(raw.get()).map_err(PresetError::in_trajectory))
        .transpose()
}

pub(crate) fn preset(json: &str) -> Result<Preset, PresetError> {
    let value: Value = serde_json::from_str(json)
        .map_err(|error| PresetError::new("", Reason::Json(error.to_string())))?;
    // 版が違う文書は、他のフィールドが違っても版を理由にする。
    let version = value
        .as_object()
        .ok_or_else(|| PresetError::new("", Reason::NotAnObject))?
        .get("schema_version")
        .ok_or_else(|| PresetError::new("schema_version", Reason::Missing))?;
    if version.as_u64() != Some(SCHEMA_VERSION) {
        return Err(PresetError::new(
            "schema_version",
            Reason::UnsupportedVersion,
        ));
    }
    let root = Object::new(
        &value,
        "",
        &[
            "schema_version",
            "id",
            "name",
            "position",
            "trajectory",
            "eq",
            "reverb",
            "master_gain_db",
        ],
    )?;

    let position = Object::new(
        root.get("position")?,
        "position",
        &["azimuth_deg", "elevation_deg", "distance_m"],
    )?;
    let position = Params {
        azimuth_deg: position.number("azimuth_deg")?,
        elevation_deg: position.number("elevation_deg")?,
        distance_m: position.number("distance_m")?,
    };

    let eq = Object::new(root.get("eq")?, "eq", &["low_db", "high_db"])?;
    let (low, high) = (eq.number("low_db")?, eq.number("high_db")?);
    // 片方ずつ検査して、範囲外のフィールドを特定する。
    EqSettings::new(low, 0.0).map_err(|_| out_of_range("eq.low_db"))?;
    let eq = EqSettings::new(low, high).map_err(|_| out_of_range("eq.high_db"))?;

    let reverb = Object::new(root.get("reverb")?, "reverb", &["wet"])?;
    let reverb = ReverbWet::new(reverb.number("wet")?).map_err(|_| out_of_range("reverb.wet"))?;
    let master =
        GainDb::new(root.number("master_gain_db")?).map_err(|_| out_of_range("master_gain_db"))?;

    let trajectory = embedded_trajectory(json)?;
    let preset = Preset::new(
        root.string("id")?,
        root.string("name")?,
        position,
        eq,
        reverb,
        master,
    )?;
    Ok(match trajectory {
        Some(trajectory) => preset.with_trajectory(trajectory),
        None => preset,
    })
}
