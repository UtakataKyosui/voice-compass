//! preset schema v1 の読み書きと検証（Issue #81）。

use preset::{Preset, Reason};

const VALID: &str = r#"{
  "schema_version": 1,
  "id": "test.one",
  "name": "試験用",
  "position": {"azimuth_deg": 30.0, "elevation_deg": -10.0, "distance_m": 0.5},
  "trajectory": null,
  "eq": {"low_db": 2.0, "high_db": -1.5},
  "reverb": {"wet": 0.05},
  "master_gain_db": -12.0
}"#;

fn rejected(json: &str) -> (String, Reason) {
    let error = Preset::parse(json).expect_err("拒否する");
    (error.field, error.reason)
}

/// `VALID` の `from` を `to` に置き換える。
fn with(from: &str, to: &str) -> String {
    assert!(VALID.contains(from), "置き換える対象がある: {from}");
    VALID.replace(from, to)
}

#[test]
fn round_trip_keeps_every_setting() {
    let original = Preset::parse(VALID).expect("読める");
    let settings = original.chain_settings();
    assert_eq!(
        (original.id(), original.name()),
        ("test.one", "試験用"),
        "id"
    );
    assert_eq!(
        original.position().distance_m.to_bits(),
        0.5_f32.to_bits(),
        "位置"
    );
    assert_eq!(
        (settings.eq.low_db(), settings.eq.high_db()),
        (2.0, -1.5),
        "EQ"
    );
    assert_eq!(
        settings.reverb.value().to_bits(),
        0.05_f32.to_bits(),
        "reverb"
    );
    assert_eq!(
        settings.master_gain.db().to_bits(),
        (-12.0_f32).to_bits(),
        "master"
    );

    let json = original.to_json().expect("書ける");
    assert_eq!(Preset::parse(&json).expect("読める"), original, "往復");
}

#[test]
fn trajectory_may_be_omitted() {
    let json = with("\"trajectory\": null,", "");
    assert!(Preset::parse(&json).is_ok(), "省略できる");
}

const TRAJECTORY: &str = r#"{"schema_version": 1, "keyframes": [
    {"time_s": 0, "azimuth_deg": -90, "elevation_deg": 0, "distance_m": 1},
    {"time_s": 0.3, "azimuth_deg": 12.3, "elevation_deg": -4.5, "distance_m": 0.1},
    {"time_s": 4, "azimuth_deg": 90, "elevation_deg": 0, "distance_m": 10}
]}"#;

/// `VALID` の軌跡を `trajectory` にする。
fn with_trajectory(trajectory: &str) -> String {
    with(
        "\"trajectory\": null",
        &format!("\"trajectory\": {trajectory}"),
    )
}

#[test]
fn a_trajectory_is_read_and_survives_a_round_trip() {
    let original = Preset::parse(&with_trajectory(TRAJECTORY)).expect("読める");
    let expected = trajectory::Trajectory::parse(TRAJECTORY).expect("軌跡として読める");
    assert_eq!(original.trajectory(), Some(&expected), "E-02 と同じ軌跡");

    let json = original.to_json().expect("書ける");
    assert_eq!(Preset::parse(&json).expect("読める"), original, "往復");
    let alone = original
        .trajectory_json()
        .expect("書ける")
        .expect("軌跡がある");
    assert_eq!(
        trajectory::Trajectory::parse(&alone).expect("軌跡として読める"),
        expected,
        "軌跡だけの JSON"
    );
}

/// 短く書けない時刻（f64）も、書いて読み直して変わらない。
#[test]
fn keyframe_times_survive_a_round_trip_exactly() {
    let base = Preset::parse(&with_trajectory(TRAJECTORY)).expect("読める");
    let mut keys = base.trajectory().expect("軌跡がある").keyframes().to_vec();
    keys[1].time_s = 0.997_147_825_384_615_3;
    let original = base.with_trajectory(trajectory::Trajectory::new(keys).expect("検査を通る"));
    let json = original.to_json().expect("書ける");
    assert_eq!(Preset::parse(&json).expect("読める"), original, "往復");
}

#[test]
fn trajectory_errors_name_the_field_inside_the_preset() {
    use trajectory::Reason as Cause;

    let cases = [
        (
            "\"schema_version\": 1,",
            "\"schema_version\": 2,",
            "schema_version",
            Cause::UnsupportedSchemaVersion,
        ),
        (
            "\"time_s\": 4",
            "\"time_s\": 0.1",
            "keyframes[2].time_s",
            Cause::NotStrictlyIncreasing,
        ),
        (
            "\"time_s\": 0,",
            "\"time_s\": 0, \"ease\": 1,",
            "keyframes[0].ease",
            Cause::UnknownField,
        ),
        (
            "\"distance_m\": 10",
            "\"distance_m\": 10, \"distance_m\": 1",
            "keyframes[2].distance_m",
            Cause::DuplicateField,
        ),
    ];
    for (from, to, field, cause) in cases {
        assert!(TRAJECTORY.contains(from), "置き換える対象がある: {from}");
        let json = with_trajectory(&TRAJECTORY.replacen(from, to, 1));
        let error = Preset::parse(&json).expect_err("拒否する");
        let field = format!("trajectory.{field}");
        assert_eq!(error.field, field, "{to}");
        assert!(
            matches!(&error.reason, Reason::Trajectory(inner) if inner.reason == cause),
            "{to}: {error}"
        );
        assert!(
            error.to_string().starts_with(&format!("{field}: ")),
            "{error}"
        );
    }
    let error = Preset::parse(&with_trajectory("5")).expect_err("拒否する");
    assert_eq!(error.field, "trajectory", "軌跡の全体");
}

/// 距離の範囲 [0.1, 10] m は、固定の位置にも軌跡のキーにも効く。
#[test]
fn the_distance_range_applies_to_the_position_and_the_trajectory() {
    for (distance, accepted) in [
        ("0.1", true),
        ("10", true),
        ("0.09", false),
        ("10.1", false),
    ] {
        let position = with(
            "\"distance_m\": 0.5",
            &format!("\"distance_m\": {distance}"),
        );
        let key = with_trajectory(&TRAJECTORY.replace(
            "\"distance_m\": 10}",
            &format!("\"distance_m\": {distance}}}"),
        ));
        for (json, field) in [
            (position, "position.distance_m"),
            (key, "trajectory.keyframes[2].distance_m"),
        ] {
            let result = Preset::parse(&json);
            assert_eq!(result.is_ok(), accepted, "{field} = {distance}");
            if let Err(error) = result {
                assert_eq!(error.field, field, "{distance}");
            }
        }
    }
}

#[test]
fn unknown_versions_are_rejected_first() {
    for version in ["2", "0", "1.5", "\"1\""] {
        let json = with(
            "\"schema_version\": 1",
            &format!("\"schema_version\": {version}"),
        );
        assert_eq!(
            rejected(&json),
            ("schema_version".to_owned(), Reason::UnsupportedVersion),
            "{version}"
        );
    }
    assert_eq!(
        rejected(r#"{"schema_version": 2, "new_field": 1}"#).1,
        Reason::UnsupportedVersion,
        "版を先に見る"
    );
}

#[test]
fn out_of_range_and_non_finite_values_name_the_field() {
    let cases = [
        ("\"low_db\": 2.0", "\"low_db\": 7.0", "eq.low_db"),
        ("\"high_db\": -1.5", "\"high_db\": -6.5", "eq.high_db"),
        ("\"wet\": 0.05", "\"wet\": 0.2", "reverb.wet"),
        (
            "\"master_gain_db\": -12.0",
            "\"master_gain_db\": 1.0",
            "master_gain_db",
        ),
        (
            "\"elevation_deg\": -10.0",
            "\"elevation_deg\": 91.0",
            "position.elevation_deg",
        ),
        (
            "\"distance_m\": 0.5",
            "\"distance_m\": 0.0",
            "position.distance_m",
        ),
    ];
    for (from, to, field) in cases {
        assert_eq!(
            rejected(&with(from, to)),
            (field.to_owned(), Reason::OutOfRange),
            "{to}"
        );
    }
    assert_eq!(
        rejected(&with("\"azimuth_deg\": 30.0", "\"azimuth_deg\": 1e39")),
        ("position.azimuth_deg".to_owned(), Reason::NotFinite),
        "f32 で無限大になる値"
    );
}

#[test]
fn recording_paths_and_device_ids_are_not_part_of_the_schema() {
    for extra in ["input_path", "device_id"] {
        let json = with("\"name\"", &format!("\"{extra}\": \"x\", \"name\""));
        assert_eq!(
            rejected(&json),
            (extra.to_owned(), Reason::UnknownField),
            "{extra}"
        );
    }
    let json = with("\"wet\": 0.05", "\"wet\": 0.05, \"ir\": \"a.wav\"");
    assert_eq!(rejected(&json).0, "reverb.ir", "入れ子も拒否する");
}

#[test]
fn missing_wrong_type_and_empty_fields_are_rejected() {
    assert_eq!(
        rejected(&with("\"master_gain_db\": -12.0", "\"trajectory\": null")),
        ("master_gain_db".to_owned(), Reason::Missing),
        "欠落"
    );
    assert_eq!(
        rejected(&with("\"low_db\": 2.0", "\"low_db\": \"2\"")),
        ("eq.low_db".to_owned(), Reason::WrongType),
        "型"
    );
    assert_eq!(
        rejected(&with("\"test.one\"", "\"\"")),
        ("id".to_owned(), Reason::Empty),
        "空の id"
    );
    assert_eq!(rejected("[]").1, Reason::NotAnObject, "配列");
    assert!(matches!(rejected("{").1, Reason::Json(_)), "壊れた JSON");
    assert!(
        matches!(
            rejected(&with("\"wet\": 0.05", "\"wet\": NaN")).1,
            Reason::Json(_)
        ),
        "NaN は JSON でない"
    );
}

#[test]
fn bundled_presets_have_the_specified_values_and_round_trip() {
    let expected = [
        ("builtin.whisper.v1", "Whisper", (2.0, -1.0), 0.0),
        ("builtin.tapping.v1", "Tapping", (0.0, 0.0), 0.0),
        ("builtin.brushing.v1", "Brushing", (0.0, -2.0), 0.05_f32),
        ("builtin.orbit.v1", "Orbit", (0.0, 0.0), 0.0),
    ];
    let presets = preset::bundled().expect("読める");
    assert_eq!(presets.len(), expected.len(), "数");
    for (preset, (id, name, eq, wet)) in presets.iter().zip(expected) {
        let settings = preset.chain_settings();
        assert_eq!((preset.id(), preset.name()), (id, name), "id");
        assert_eq!((settings.eq.low_db(), settings.eq.high_db()), eq, "{id}");
        assert_eq!(settings.reverb.value().to_bits(), wet.to_bits(), "{id}");
        assert_eq!(
            settings.master_gain.db().to_bits(),
            (-12.0_f32).to_bits(),
            "{id}"
        );
        let json = preset.to_json().expect("書ける");
        assert_eq!(&Preset::parse(&json).expect("読める"), preset, "{id}: 往復");
    }
}

/// Orbit は仰角 0°、距離 1m で、正面、右、後ろ、左の順（時計回り）に 8 秒で 1 周する。
/// ほかの 3 つは動かない。
#[test]
fn the_orbit_preset_goes_around_once_clockwise_in_8_s() {
    let presets = preset::bundled().expect("読める");
    let (orbit, fixed) = presets.split_last().expect("4 つ");
    assert!(fixed.iter().all(|p| p.trajectory().is_none()), "固定の位置");
    let trajectory = orbit.trajectory().expect("軌跡がある");
    let last = trajectory.keyframes().last().expect("キーがある");
    assert_eq!(last.time_s.to_bits(), 8.0_f64.to_bits(), "8 秒");
    // 0.5 秒ごとに 22.5° ずつ正方向（右回り）に進む。方位は [-180, 180)。
    let mut azimuth = 0.0_f32;
    for step in 0..=16_u8 {
        let position = trajectory.position_at(f64::from(step) * 0.5);
        let difference = (position.azimuth_deg - azimuth).rem_euclid(360.0);
        assert!(
            difference.min(360.0 - difference) <= 1e-3,
            "{step}: {} != {azimuth}",
            position.azimuth_deg
        );
        assert_eq!(position.elevation_deg.to_bits(), 0.0_f32.to_bits(), "仰角");
        assert_eq!(position.distance_m.to_bits(), 1.0_f32.to_bits(), "距離");
        azimuth += 22.5;
    }
}
