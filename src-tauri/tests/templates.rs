//! 画面の移動テンプレートが作る軌跡（Issue #113）。fixture は `src/templates.test.ts` と共有する。

use trajectory::Trajectory;

/// 10 秒の軌跡の `seconds` の方位角。
fn azimuth(json: &str, seconds: f64) -> f32 {
    Trajectory::parse(json)
        .expect("軌跡 schema v1 として読める")
        .position_at(seconds)
        .azimuth_deg
}

fn assert_azimuths(json: &str, expected: &[(f64, f32)]) {
    for &(seconds, degrees) in expected {
        let actual = azimuth(json, seconds);
        assert!((actual - degrees).abs() < 1e-3, "{seconds} 秒: {actual}");
    }
}

#[test]
fn one_way_templates_pass_in_front_of_the_head() {
    let right = include_str!("fixtures/ipc/templates/left_to_right.json");
    assert_azimuths(
        right,
        &[(0.0, -90.0), (2.5, -45.0), (5.0, 0.0), (10.0, 90.0)],
    );
    let left = include_str!("fixtures/ipc/templates/right_to_left.json");
    assert_azimuths(left, &[(0.0, 90.0), (2.5, 45.0), (5.0, 0.0), (10.0, -90.0)]);
}

#[test]
fn the_orbit_turns_right_all_the_way_round() {
    let orbit = include_str!("fixtures/ipc/templates/orbit.json");
    assert_azimuths(
        orbit,
        &[
            (1.25, 45.0),
            (3.75, 135.0),
            (6.25, -135.0),
            (8.75, -45.0),
            (10.0, 0.0),
        ],
    );
}

#[test]
fn the_ear_round_trip_stays_close_and_returns() {
    let ears = include_str!("fixtures/ipc/templates/ear_round_trip.json");
    assert_azimuths(
        ears,
        &[
            (0.0, -90.0),
            (2.5, 0.0),
            (5.0, 90.0),
            (7.5, 0.0),
            (10.0, -90.0),
        ],
    );
    let trajectory = Trajectory::parse(ears).expect("読める");
    let distance = trajectory.position_at(3.0).distance_m;
    assert!((distance - 0.2).abs() < 1e-6, "耳元の距離: {distance}");
}
