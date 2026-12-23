//! 補間と block 先頭での評価の受け入れ条件（Issue #55）。

use audio_core::Params;
use trajectory::{Keyframe, Trajectory};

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

fn trajectory(keys: &[Keyframe]) -> Trajectory {
    Trajectory::new(keys.to_vec()).expect("検査を通る")
}

fn close(got: f32, expected: f32) -> bool {
    (got - expected).abs() < 1e-4
}

#[test]
fn azimuth_crosses_the_back_the_short_way() {
    let t = trajectory(&[key(0.0, 170.0, 0.0, 1.0), key(2.0, -170.0, 0.0, 1.0)]);
    for (time, azimuth) in [(0.0, 170.0), (0.5, 175.0), (1.0, -180.0), (1.5, -175.0)] {
        let got = t.position_at(time).azimuth_deg;
        assert!(close(got, azimuth), "{time} s: {got}（期待 {azimuth}）");
    }
}

#[test]
fn a_half_turn_goes_the_positive_way() {
    let t = trajectory(&[key(0.0, 0.0, 0.0, 1.0), key(2.0, 180.0, 0.0, 1.0)]);
    assert!(close(t.position_at(1.0).azimuth_deg, 90.0), "中間は 90");
}

#[test]
fn keys_every_quarter_turn_make_one_positive_revolution() {
    let keys: Vec<Keyframe> = [0.0_f32, 90.0, 180.0, 270.0, 360.0]
        .iter()
        .enumerate()
        .map(|(i, &azimuth)| {
            let seconds = f64::from(u8::try_from(i).expect("5 個")) * 2.0;
            key(seconds, azimuth, 0.0, 1.0)
        })
        .collect();
    let t = trajectory(&keys);
    let mut previous = t.position_at(0.0).azimuth_deg;
    let mut turned = 0.0_f32;
    for step in 1..=800_u16 {
        let now = t.position_at(f64::from(step) * 0.01).azimuth_deg;
        let delta = (now - previous).rem_euclid(360.0);
        assert!(delta < 180.0, "{step}: 逆回りしない（{previous} -> {now}）");
        turned += delta;
        previous = now;
    }
    assert!((turned - 360.0).abs() < 0.01, "8 秒で 1 周: {turned}");
}

#[test]
fn zero_and_360_alone_do_not_rotate() {
    let t = trajectory(&[key(0.0, 0.0, 0.0, 1.0), key(8.0, 360.0, 0.0, 1.0)]);
    for time in [0.0, 2.0, 4.0, 6.0, 8.0] {
        assert!(close(t.position_at(time).azimuth_deg, 0.0), "{time} s");
    }
}

#[test]
fn elevation_and_distance_are_linear_and_the_last_key_is_held() {
    let t = trajectory(&[key(0.0, 0.0, -30.0, 1.0), key(2.0, 0.0, 30.0, 3.0)]);
    let middle = t.position_at(1.0);
    assert!(close(middle.distance_m, 2.0), "{middle:?}");
    assert!(close(middle.elevation_deg, 0.0), "{middle:?}");
    for time in [2.0, 6.0, 1e9] {
        assert_eq!(
            t.position_at(time),
            key(0.0, 0.0, 30.0, 3.0).position,
            "{time} s は最後の位置"
        );
    }
}

#[test]
fn a_single_key_is_a_static_source_with_a_normalized_azimuth() {
    let t = trajectory(&[key(0.0, 270.0, 10.0, 2.0)]);
    for time in [-1.0, 0.0, 3.0, f64::NAN] {
        assert_eq!(
            t.position_at(time),
            key(0.0, -90.0, 10.0, 2.0).position,
            "{time} s"
        );
    }
}

#[test]
fn a_block_is_evaluated_at_its_first_frame() {
    let t = trajectory(&[key(0.0, 0.0, 0.0, 1.0), key(1.0, 90.0, 0.0, 1.0)]);
    // block 長 1024 の index 1 は 1024 / 48000 秒。
    assert_eq!(
        t.position_at_frame(1024),
        t.position_at(1024.0 / 48_000.0),
        "block の先頭の時刻"
    );
    let expected = 90.0 * 1024.0 / 48_000.0;
    assert!(
        close(t.position_at_frame(1024).azimuth_deg, expected),
        "{expected}"
    );
}

/// オフラインの評価は軌跡の値そのもので、20ms の ramp による遅れがない（Issue #57）。
#[test]
fn offline_evaluation_has_no_ramp_delay() {
    // block 1 の先頭（1024 frames）でキーを打つと、その block から新しい位置になる。
    let step = 1024.0 / 48_000.0;
    let t = trajectory(&[
        key(0.0, -90.0, 0.0, 1.0),
        key(step - 1e-6, -90.0, 0.0, 1.0),
        key(step, 90.0, 0.0, 1.0),
    ]);
    assert_eq!(
        t.position_at_frame(0).azimuth_deg.to_bits(),
        (-90.0_f32).to_bits(),
        "block 0"
    );
    assert_eq!(
        t.position_at_frame(1024).azimuth_deg.to_bits(),
        90.0_f32.to_bits(),
        "block 1 から新しい位置"
    );
}
