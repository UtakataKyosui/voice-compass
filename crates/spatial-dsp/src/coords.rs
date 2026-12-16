//! アプリ座標（#9）から方向ベクトルへの変換。
//!
//! アプリ座標は右手系で、+X が右、+Y が上、-Z が正面。方位は正面 0 deg、右 +90 deg、
//! 左 -90 deg、仰角は + が上。Steam Audio の座標系（+X 右、+Y 上、-Z 正面）と同じ向きなので、
//! 変換後のベクトルをそのまま SDK の `direction` に渡せる。SDK の型への詰め替えは
//! `steam_audio` module（FFI adapter）の中だけで行う。

use audio_core::Params;

/// listener から音源へ向かう単位ベクトル（アプリ座標）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Direction {
    /// +X が右。
    pub x: f32,
    /// +Y が上。
    pub y: f32,
    /// -Z が正面。
    pub z: f32,
}

/// 方位角と仰角（deg）から単位方向ベクトル `(cos(e) sin(a), sin(e), -cos(e) cos(a))` を作る。
///
/// 距離は方向に影響しない。仰角が ±90 deg のときは方位角によらず真上か真下になる。
/// 入力の検査はしない（呼出し側が `Params::validate` を済ませる）。
#[must_use]
pub fn direction_from_angles(azimuth_deg: f32, elevation_deg: f32) -> Direction {
    let a = azimuth_deg.to_radians();
    let e = elevation_deg.to_radians();
    let (sin_a, cos_a) = a.sin_cos();
    let (sin_e, cos_e) = e.sin_cos();
    Direction {
        x: cos_e * sin_a,
        y: sin_e,
        z: -(cos_e * cos_a),
    }
}

/// `Params` の方位角と仰角から方向ベクトルを作る。方位角は先に `[-180, 180)` に正規化する。
#[must_use]
pub fn direction_from_params(params: &Params) -> Direction {
    direction_from_angles(params.normalized_azimuth_deg(), params.elevation_deg)
}

#[cfg(test)]
mod tests {
    use super::{Direction, direction_from_angles, direction_from_params};
    use audio_core::Params;

    const EPS: f32 = 1e-6;

    fn assert_dir(got: Direction, expected: [f32; 3], label: &str) {
        assert!(
            (got.x - expected[0]).abs() < EPS
                && (got.y - expected[1]).abs() < EPS
                && (got.z - expected[2]).abs() < EPS,
            "{label}: {got:?} は {expected:?} と一致しない"
        );
    }

    #[test]
    fn six_cardinal_directions() {
        assert_dir(
            direction_from_angles(0.0, 0.0),
            [0.0, 0.0, -1.0],
            "正面は -Z",
        );
        assert_dir(direction_from_angles(90.0, 0.0), [1.0, 0.0, 0.0], "右は +X");
        assert_dir(
            direction_from_angles(-90.0, 0.0),
            [-1.0, 0.0, 0.0],
            "左は -X",
        );
        assert_dir(
            direction_from_angles(180.0, 0.0),
            [0.0, 0.0, 1.0],
            "背面は +Z",
        );
        assert_dir(direction_from_angles(0.0, 90.0), [0.0, 1.0, 0.0], "上は +Y");
        assert_dir(
            direction_from_angles(0.0, -90.0),
            [0.0, -1.0, 0.0],
            "下は -Y",
        );
    }

    #[test]
    fn results_are_unit_vectors() {
        for a in [-180.0_f32, -135.0, -45.0, 0.0, 30.0, 90.0, 179.0] {
            for e in [-90.0_f32, -45.0, 0.0, 10.0, 60.0, 90.0] {
                let d = direction_from_angles(a, e);
                let norm = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
                assert!((norm - 1.0).abs() < 1e-6, "({a}, {e}) のノルム {norm}");
            }
        }
    }

    #[test]
    fn poles_ignore_azimuth() {
        let up_front = direction_from_angles(0.0, 90.0);
        let up_right = direction_from_angles(90.0, 90.0);
        let down_back = direction_from_angles(180.0, -90.0);
        assert_dir(
            up_right,
            [up_front.x, up_front.y, up_front.z],
            "真上は方位によらない",
        );
        assert_dir(down_back, [0.0, -1.0, 0.0], "真下は方位によらない");
    }

    #[test]
    fn azimuth_wrap_gives_same_direction() {
        let params = |azimuth_deg| Params {
            azimuth_deg,
            elevation_deg: 0.0,
            distance_m: 1.0,
        };
        let back_pos = direction_from_params(&params(180.0));
        let back_neg = direction_from_params(&params(-180.0));
        assert_dir(
            back_pos,
            [back_neg.x, back_neg.y, back_neg.z],
            "+180 と -180 は同じ方向",
        );
        let wrapped = direction_from_params(&params(450.0));
        assert_dir(wrapped, [1.0, 0.0, 0.0], "450 deg は右");
        let near = direction_from_params(&params(170.0));
        let across = direction_from_params(&params(-190.0));
        assert_dir(
            across,
            [near.x, near.y, near.z],
            "-190 deg は 170 deg と同じ",
        );
    }

    #[test]
    fn distance_does_not_change_direction() {
        let at = |distance_m| {
            direction_from_params(&Params {
                azimuth_deg: 30.0,
                elevation_deg: 20.0,
                distance_m,
            })
        };
        assert_eq!(at(0.1), at(10.0), "距離は方向に影響しない");
    }
}
