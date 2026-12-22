//! schema v1 の JSON をキーの列にする。field の位置を報告するため、型へ直接は読まない。

use std::fmt;

use audio_core::Params;
use serde::Deserialize;
use serde::de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use crate::{Keyframe, Reason, TrajectoryError};

const SCHEMA_VERSION: u64 = 1;
const TOP_FIELDS: [&str; 2] = ["schema_version", "keyframes"];
const KEY_FIELDS: [&str; 4] = ["time_s", "azimuth_deg", "elevation_deg", "distance_m"];

/// 同じ field の重複を拒否しながら [`Value`] を作る。`serde_json` の既定は後の値で上書きする。
struct Strict<'a> {
    path: &'a str,
    duplicate: &'a mut Option<String>,
}

impl<'de> DeserializeSeed<'de> for Strict<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

/// `parent` の下の field の位置。
fn join(parent: &str, field: &str) -> String {
    if parent == "$" {
        field.to_owned()
    } else {
        format!("{parent}.{field}")
    }
}

impl<'de> Visitor<'de> for Strict<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON の値")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(Number::from_f64(v).map_or(Value::Null, Value::Number))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        loop {
            let path = format!("{}[{}]", self.path, items.len());
            let seed = Strict {
                path: &path,
                duplicate: &mut *self.duplicate,
            };
            match seq.next_element_seed(seed)? {
                Some(item) => items.push(item),
                None => return Ok(Value::Array(items)),
            }
        }
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Value, A::Error> {
        let mut object = Map::new();
        while let Some(field) = access.next_key::<String>()? {
            let path = join(self.path, &field);
            if object.contains_key(&field) {
                *self.duplicate = Some(path);
                return Err(A::Error::custom("duplicate field"));
            }
            let seed = Strict {
                path: &path,
                duplicate: &mut *self.duplicate,
            };
            let value = access.next_value_seed(seed)?;
            object.insert(field, value);
        }
        Ok(Value::Object(object))
    }
}

fn document(json: &str) -> Result<Value, TrajectoryError> {
    let mut duplicate = None;
    let mut deserializer = serde_json::Deserializer::from_str(json);
    let seed = Strict {
        path: "$",
        duplicate: &mut duplicate,
    };
    seed.deserialize(&mut deserializer)
        .and_then(|value| deserializer.end().map(|()| value))
        .map_err(|error| match duplicate {
            Some(path) => TrajectoryError::new(path, Reason::DuplicateField),
            None => TrajectoryError {
                detail: Some(error.to_string()),
                ..TrajectoryError::new("$", Reason::InvalidJson)
            },
        })
}

fn object<'a>(
    value: &'a Value,
    path: &str,
    known: &[&str],
) -> Result<&'a Map<String, Value>, TrajectoryError> {
    let object = value
        .as_object()
        .ok_or_else(|| TrajectoryError::new(path, Reason::InvalidType))?;
    match object.keys().find(|key| !known.contains(&key.as_str())) {
        None => Ok(object),
        Some(unknown) => Err(TrajectoryError::new(
            join(path, unknown),
            Reason::UnknownField,
        )),
    }
}

fn field<'a>(
    object: &'a Map<String, Value>,
    path: &str,
    name: &str,
) -> Result<&'a Value, TrajectoryError> {
    object
        .get(name)
        .ok_or_else(|| TrajectoryError::new(join(path, name), Reason::MissingField))
}

/// 数値の field を読む。`f32` に収まらない大きさは Inf になり、後の検査で拒否する。
fn number<'a, T: Deserialize<'a>>(
    object: &'a Map<String, Value>,
    path: &str,
    name: &str,
) -> Result<T, TrajectoryError> {
    T::deserialize(field(object, path, name)?)
        .map_err(|_| TrajectoryError::new(join(path, name), Reason::InvalidType))
}

pub(crate) fn keyframes(json: &str) -> Result<Vec<Keyframe>, TrajectoryError> {
    let document = document(json)?;
    let top = document
        .as_object()
        .ok_or_else(|| TrajectoryError::new("$", Reason::InvalidType))?;
    // 新しい版の field を「未知の field」と報告しないように、版を先に確かめる。
    let version = field(top, "$", "schema_version")?
        .as_u64()
        .ok_or_else(|| TrajectoryError::new("schema_version", Reason::InvalidType))?;
    if version != SCHEMA_VERSION {
        return Err(TrajectoryError::new(
            "schema_version",
            Reason::UnsupportedSchemaVersion,
        ));
    }
    object(&document, "$", &TOP_FIELDS)?;
    let keys = field(top, "$", "keyframes")?
        .as_array()
        .ok_or_else(|| TrajectoryError::new("keyframes", Reason::InvalidType))?;
    keys.iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("keyframes[{index}]");
            let key = object(value, &path, &KEY_FIELDS)?;
            Ok(Keyframe {
                time_s: number(key, &path, "time_s")?,
                position: Params {
                    azimuth_deg: number(key, &path, "azimuth_deg")?,
                    elevation_deg: number(key, &path, "elevation_deg")?,
                    distance_m: number(key, &path, "distance_m")?,
                },
            })
        })
        .collect()
}
