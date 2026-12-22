//! 変換に使う processor の選択（Issue #45）。
//!
//! HRTF の実装は feature `steam-audio` の Steam Audio だけである（`docs/adr/0001-hrtf-engine.md`）。
//! feature なしのビルドには HRTF がないので、呼び出し側が試験用の代替を明示的に許可しない限り
//! 失敗する。代替の出力を HRTF の結果と取り違えさせないためである（Issue #14）。

use std::fmt;

use audio_core::{AudioError, AudioProcessor};

/// 試験用の代替 processor を使ってよいか。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TestEnginePolicy {
    /// HRTF がなければ失敗する。
    #[default]
    Deny,
    /// HRTF がなければ代替を使う。HRTF がある場合は、この指定に関係なく HRTF を使う。
    Allow,
}

/// processor の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// HRTF で空間化する。
    Hrtf,
    /// HRTF でない試験用の代替。
    Test,
}

/// `prepare` 済みの processor と、その名前。
pub struct Engine {
    /// [`crate::convert::BLOCK_FRAMES`] で `prepare` した processor。
    pub processor: Box<dyn AudioProcessor>,
    /// レポートに書く名前。
    pub name: &'static str,
    /// HRTF か、試験用の代替か。
    pub kind: EngineKind,
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// processor を用意できない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineError {
    /// このビルドに HRTF がなく、代替も許可されていない。
    HrtfUnavailable,
    /// processor の初期化に失敗した。
    Prepare(AudioError),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HrtfUnavailable => f.write_str(
                "このビルドには HRTF エンジンがありません。feature steam-audio を有効にして\
                 ビルドしてください（開発と CI の確認だけなら --allow-test-engine。HRTF ではありません）",
            ),
            Self::Prepare(error) => write!(f, "HRTF エンジンの初期化に失敗しました: {error}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// HRTF（か代替）の processor を包んでから `prepare` する関数。
type Wrap<'a> = &'a dyn Fn(Box<dyn AudioProcessor>) -> Box<dyn AudioProcessor>;

fn prepared(
    processor: Box<dyn AudioProcessor>,
    wrap: Wrap<'_>,
    name: &'static str,
    kind: EngineKind,
) -> Result<Engine, EngineError> {
    let mut processor = wrap(processor);
    processor
        .prepare(audio_io::SAMPLE_RATE_HZ, crate::convert::BLOCK_FRAMES)
        .map_err(EngineError::Prepare)?;
    Ok(Engine {
        processor,
        name,
        kind,
    })
}

/// このビルドで使える processor を作って `prepare` する。
///
/// # Errors
/// HRTF がなく `policy` が `Deny` の場合と、初期化に失敗した場合。
pub fn create(policy: TestEnginePolicy) -> Result<Engine, EngineError> {
    create_with(policy, &|processor| processor)
}

/// [`create`] と同じ。`wrap` が返した processor を `prepare` して使う。
///
/// # Errors
/// [`create`] と同じ。
#[cfg(feature = "steam-audio")]
pub fn create_with(policy: TestEnginePolicy, wrap: Wrap<'_>) -> Result<Engine, EngineError> {
    // HRTF があるので、代替の指定は結果に影響しない。
    let _ = policy;
    prepared(
        Box::new(spatial_dsp::steam_audio::SteamAudioProcessor::new()),
        wrap,
        "steam-audio-4.8.1",
        EngineKind::Hrtf,
    )
}

/// [`create`] と同じ。`wrap` が返した processor を `prepare` して使う。
///
/// # Errors
/// [`create`] と同じ。
#[cfg(not(feature = "steam-audio"))]
pub fn create_with(policy: TestEnginePolicy, wrap: Wrap<'_>) -> Result<Engine, EngineError> {
    match policy {
        TestEnginePolicy::Deny => Err(EngineError::HrtfUnavailable),
        TestEnginePolicy::Allow => prepared(
            Box::new(crate::test_pan::TestPanProcessor::new()),
            wrap,
            "test-pan-not-hrtf",
            EngineKind::Test,
        ),
    }
}
