//! `AudioProcessor` の契約と、実エンジン（feature `steam-audio`）の検証。
//!
//! - `mock` は SDK なしの契約テスト専用の processor で、`suite`（契約の検査）自体が
//!   正しいことを確かめるために使う。HRTF の合格判定には使わない。
//! - `engine` は Steam Audio 4.8.1 の実エンジンでだけ走る。
//!   `STEAM_AUDIO_SDK_DIR=... LD_LIBRARY_PATH=.../lib/linux-x64 \
//!    cargo test -p spatial-dsp --features steam-audio`

mod mock;
mod renderer;
mod signals;
mod suite;

#[cfg(feature = "steam-audio")]
mod engine;

use audio_core::Params;

/// 正面の `Params`。
pub(crate) const FRONT: Params = Params {
    azimuth_deg: 0.0,
    elevation_deg: 0.0,
    distance_m: 1.0,
};

/// 左（方位 -90 deg）の `Params`。
#[cfg(feature = "steam-audio")]
pub(crate) const LEFT: Params = Params {
    azimuth_deg: -90.0,
    elevation_deg: 0.0,
    distance_m: 1.0,
};

/// 右（方位 +90 deg）の `Params`。
#[cfg(feature = "steam-audio")]
pub(crate) const RIGHT: Params = Params {
    azimuth_deg: 90.0,
    elevation_deg: 0.0,
    distance_m: 1.0,
};

mod mock_contract {
    use crate::mock::MockProcessor;
    use crate::suite;

    #[test]
    fn mock_lifecycle_errors() {
        suite::lifecycle_errors(MockProcessor::new, 8);
    }

    #[test]
    fn mock_input_validation_and_fault() {
        suite::input_validation_and_fault(MockProcessor::new, 8);
    }

    #[test]
    fn mock_flush_contract_for_boundary_lengths() {
        // flush が複数回に分かれる小さい block と、1 回で足りる block の両方。
        suite::flush_contract(MockProcessor::new, 4);
        suite::flush_contract(MockProcessor::new, 8);
        suite::flush_contract(MockProcessor::new, 64);
    }

    #[test]
    fn mock_reset_reproduces_output() {
        suite::reset_reproduces_output(MockProcessor::new, 8);
    }
}
