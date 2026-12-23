//! schema v1 の読み込みと検証の受け入れ条件（Issue #54）。

use audio_core::Params;
use trajectory::{Keyframe, Reason, Trajectory, seconds_of_frame};

/// Issue #9 の例。
const EXAMPLE: &str = r#"{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":1},{"time_s":4,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}]}"#;

fn key(time_s: f64, azimuth_deg: f32, elevation_deg: f32, distance_m: f32) -> Keyframe {
    Keyframe {
        time_s,
        position: Params {
            azimuth_deg,
            elevation_deg,
            distance_m,
        },
    }
}

/// `keys` を `keyframes` の中身にした JSON。
fn json(keys: &[&str]) -> String {
    format!(r#"{{"schema_version":1,"keyframes":[{}]}}"#, keys.join(","))
}

fn at(time_s: &str) -> String {
    format!(r#"{{"time_s":{time_s},"azimuth_deg":0,"elevation_deg":0,"distance_m":1}}"#)
}

fn rejected(json: &str) -> (String, Reason) {
    let error = Trajectory::parse(json).expect_err(json);
    let text = error.to_string();
    assert!(
        text.contains(&error.field) && text.contains(error.reason.code()),
        "表示に field と理由がある: {text}"
    );
    (error.field, error.reason)
}

fn check(cases: &[(String, &str, Reason)]) {
    for (json, field, reason) in cases {
        assert_eq!(rejected(json), ((*field).to_owned(), *reason), "{json}");
    }
}

#[test]
fn the_example_of_the_epic_is_read() {
    let trajectory = Trajectory::parse(EXAMPLE).expect("読める");
    assert_eq!(
        trajectory.keyframes(),
        [key(0.0, -90.0, 0.0, 1.0), key(4.0, 90.0, 0.0, 1.0)],
        "2 つのキー"
    );
}

#[test]
fn invalid_times_are_rejected_with_the_field() {
    check(&[
        (json(&[]), "keyframes", Reason::Empty),
        (
            json(&[&at("0.5")]),
            "keyframes[0].time_s",
            Reason::FirstTimeNotZero,
        ),
        (
            json(&[&at("-1")]),
            "keyframes[0].time_s",
            Reason::FirstTimeNotZero,
        ),
        (
            json(&[&at("0"), &at("-1")]),
            "keyframes[1].time_s",
            Reason::NotStrictlyIncreasing,
        ),
        (
            json(&[&at("0"), &at("2"), &at("2")]),
            "keyframes[2].time_s",
            Reason::NotStrictlyIncreasing,
        ),
        (
            json(&[&at("0"), &at("4"), &at("2")]),
            "keyframes[2].time_s",
            Reason::NotStrictlyIncreasing,
        ),
    ]);
}

#[test]
fn invalid_positions_are_rejected_with_the_field() {
    let position = |azimuth: &str, elevation: &str, distance: &str| {
        json(&[&format!(
            r#"{{"time_s":0,"azimuth_deg":{azimuth},"elevation_deg":{elevation},"distance_m":{distance}}}"#
        )])
    };
    check(&[
        (
            position("0", "0", "0"),
            "keyframes[0].distance_m",
            Reason::OutOfRange,
        ),
        (
            position("0", "0", "10.01"),
            "keyframes[0].distance_m",
            Reason::OutOfRange,
        ),
        (
            position("0", "90.5", "1"),
            "keyframes[0].elevation_deg",
            Reason::OutOfRange,
        ),
        // f32 に収まらない大きさは非有限になる。
        (
            position("1e39", "0", "1"),
            "keyframes[0].azimuth_deg",
            Reason::NotFinite,
        ),
        (
            position("0", "0", "1e39"),
            "keyframes[0].distance_m",
            Reason::NotFinite,
        ),
        (
            position("\"east\"", "0", "1"),
            "keyframes[0].azimuth_deg",
            Reason::InvalidType,
        ),
        (
            position("0", "null", "1"),
            "keyframes[0].elevation_deg",
            Reason::InvalidType,
        ),
    ]);
}

#[test]
fn non_finite_values_built_in_code_are_rejected_with_the_field() {
    let cases = [
        (key(f64::NAN, 0.0, 0.0, 1.0), "keyframes[0].time_s"),
        (key(0.0, f32::NAN, 0.0, 1.0), "keyframes[0].azimuth_deg"),
        (
            key(0.0, 0.0, f32::INFINITY, 1.0),
            "keyframes[0].elevation_deg",
        ),
        (
            key(0.0, 0.0, 0.0, f32::NEG_INFINITY),
            "keyframes[0].distance_m",
        ),
    ];
    for (keyframe, field) in cases {
        let error = Trajectory::new(vec![keyframe]).expect_err(field);
        assert_eq!(
            (error.field.as_str(), error.reason),
            (field, Reason::NotFinite),
            "{keyframe:?}"
        );
    }
}

#[test]
fn numbers_that_are_not_json_are_rejected() {
    for bad in ["NaN", "Infinity", "1e999"] {
        assert_eq!(
            rejected(&json(&[&at(bad)])),
            ("$".to_owned(), Reason::InvalidJson),
            "{bad}"
        );
    }
}

#[test]
fn schema_violations_are_rejected_with_the_field() {
    let zero = at("0");
    check(&[
        (
            format!(r#"{{"schema_version":2,"keyframes":[{zero}],"loop":true}}"#),
            "schema_version",
            Reason::UnsupportedSchemaVersion,
        ),
        (
            format!(r#"{{"schema_version":"1","keyframes":[{zero}]}}"#),
            "schema_version",
            Reason::InvalidType,
        ),
        (
            format!(r#"{{"keyframes":[{zero}]}}"#),
            "schema_version",
            Reason::MissingField,
        ),
        (
            r#"{"schema_version":1}"#.to_owned(),
            "keyframes",
            Reason::MissingField,
        ),
        (
            r#"{"schema_version":1,"keyframes":{}}"#.to_owned(),
            "keyframes",
            Reason::InvalidType,
        ),
        (
            format!(r#"{{"schema_version":1,"keyframes":[{zero}],"loop":true}}"#),
            "loop",
            Reason::UnknownField,
        ),
        (
            json(&[r#"{"time_s":0,"azimuth_deg":0,"elevation_deg":0}"#]),
            "keyframes[0].distance_m",
            Reason::MissingField,
        ),
        (
            json(&[r#"{"time_s":0,"azimuth_deg":0,"elevation_deg":0,"distance_m":1,"ease":"in"}"#]),
            "keyframes[0].ease",
            Reason::UnknownField,
        ),
        (
            json(&[
                r#"{"time_s":0,"azimuth_deg":0,"elevation_deg":0,"distance_m":1,"distance_m":2}"#,
            ]),
            "keyframes[0].distance_m",
            Reason::DuplicateField,
        ),
        (json(&["1"]), "keyframes[0]", Reason::InvalidType),
        ("[]".to_owned(), "$", Reason::InvalidType),
        (format!("{EXAMPLE}{{}}"), "$", Reason::InvalidJson),
    ]);
}

#[test]
fn the_order_of_keys_is_never_changed() {
    // 順不同は、並べ替えれば通る内容でも拒否する。
    let keys = vec![
        key(0.0, 0.0, 0.0, 1.0),
        key(4.0, 90.0, 0.0, 1.0),
        key(2.0, 45.0, 0.0, 1.0),
    ];
    let error = Trajectory::new(keys).expect_err("順不同");
    assert_eq!(
        (error.field.as_str(), error.reason),
        ("keyframes[2].time_s", Reason::NotStrictlyIncreasing),
        "最初に順序が崩れたキー"
    );
}

#[test]
fn keys_after_the_end_of_the_input_are_rejected() {
    let trajectory = Trajectory::parse(EXAMPLE).expect("読める");
    // 終端ちょうど（4 秒 = 192000 frames）は受け付ける。
    trajectory.ensure_within(192_000).expect("4 秒の入力");
    for frames in [191_999, 144_000] {
        let error = trajectory.ensure_within(frames).expect_err("終端を越える");
        assert_eq!(
            (error.field.as_str(), error.reason),
            ("keyframes[1].time_s", Reason::BeyondEndOfInput),
            "{frames} frames"
        );
    }
}

#[test]
fn frame_numbers_convert_to_seconds() {
    for (frame, seconds) in [
        (0_u64, 0.0_f64),
        (1024, 1024.0 / 48_000.0),
        (48_000, 1.0),
        (48_000 << 32, 4_294_967_296.0),
    ] {
        assert_eq!(
            seconds_of_frame(frame).to_bits(),
            seconds.to_bits(),
            "{frame}"
        );
    }
}
