//! Settings の診断（e05-desktop-ui の D34、Issue #93）。
//!
//! HRTF エンジンは link 時に読み込むので、`libphonon` がないアプリは起動できない。ここで分かるのは、
//! HRTF のないビルドと、起動した後のエンジンの初期化の失敗である。

use offline_render::engine::{self, EngineError, TestEnginePolicy};
use serde_json::json;

use crate::dto::{Diagnostics, SCHEMA_VERSION};
use crate::error::{ErrorCode, IpcError};

/// HRTF エンジンを 1 つ用意して、すぐ捨てる。失敗は診断コードにする。
#[must_use]
pub fn diagnose() -> Diagnostics {
    Diagnostics {
        schema_version: SCHEMA_VERSION,
        hrtf: engine::create(TestEnginePolicy::Deny).err().map(hrtf_error),
    }
}

fn hrtf_error(error: EngineError) -> IpcError {
    let message = error.to_string();
    match error {
        EngineError::HrtfUnavailable => IpcError::new(
            ErrorCode::HrtfUnavailable,
            "このビルドには HRTF エンジン（Steam Audio）が入っていません。変換はできません",
        ),
        EngineError::Prepare(source) => IpcError::new(ErrorCode::HrtfUnavailable, message)
            .with_details(json!({
                "audio_code": format!("{:?}", source.code),
                "backend_code": source.backend_code,
            })),
    }
}

#[cfg(test)]
mod tests {
    use audio_core::{AudioError, ErrorCode as AudioCode};
    use offline_render::engine::EngineError;

    use super::hrtf_error;
    use crate::error::ErrorCode;

    #[test]
    fn a_failed_prepare_keeps_the_sdk_code() {
        let mut source = AudioError::new(AudioCode::BackendFailure);
        source.backend_code = Some(3);
        let error = hrtf_error(EngineError::Prepare(source));
        assert_eq!(error.code, ErrorCode::HrtfUnavailable);
        assert_eq!(
            error.details["backend_code"].as_i64(),
            Some(3),
            "SDK の番号"
        );
    }

    #[cfg(not(feature = "steam-audio"))]
    #[test]
    fn a_build_without_hrtf_has_a_diagnostic_code() {
        let error = super::diagnose().hrtf.expect("診断コード");
        assert_eq!(error.code, ErrorCode::HrtfUnavailable);
    }

    #[cfg(feature = "steam-audio")]
    #[test]
    fn a_build_with_hrtf_reports_no_problem() {
        assert_eq!(super::diagnose().hrtf, None);
    }
}
