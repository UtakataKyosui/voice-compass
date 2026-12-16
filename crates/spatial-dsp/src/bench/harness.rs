//! `AudioProcessor` を回して block ごとの処理時間を測るループ。
//!
//! - 入力（seed 付き雑音）と方向の列は計測の前に作る。計測区間に入るのは `process` の
//!   呼出しだけで、出力の finite 検査は 1 block ごとに計測区間の外で行う。
//! - 計測ループの中ではメモリを確保しない。block 時間の配列は [`SteadyBuffers`] が事前に確保する。
//! - 計測は止まらずに回す（offline 相当）。live の callback 間隔（cache が冷える）は再現しない。

use core::fmt;
use std::time::{Duration, Instant};

use audio_core::{AudioError, AudioProcessor, Params};

use super::stats::{self, StatsError};

/// 周回条件の 1 周の長さ（秒）。
pub const ORBIT_PERIOD_SECS: u32 = 8;
/// 固定条件の方位角（deg）。右 90 度。
pub const FIXED_AZIMUTH_DEG: f32 = 90.0;
/// 雑音の振幅。
pub const NOISE_AMPLITUDE: f64 = 0.5;

/// 計測のエラー。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BenchError {
    /// 計画が不正（0 block、run 数 0、warm-up が run より長い、fixture との不一致など）。
    InvalidPlan(&'static str),
    /// processor が失敗した。
    Processor(AudioError),
    /// 出力に NaN または無限大があった（block の番号）。
    NonFiniteOutput {
        /// 何番目の block か（0 始まり。warm-up を含まない）。
        block: usize,
    },
    /// 統計の入力が不正。
    Stats(StatsError),
}

impl fmt::Display for BenchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPlan(why) => write!(f, "計測の計画が不正: {why}"),
            Self::Processor(e) => write!(f, "processor のエラー: {e}"),
            Self::NonFiniteOutput { block } => write!(f, "block {block} の出力が finite でない"),
            Self::Stats(e) => write!(f, "統計の入力が不正: {e}"),
        }
    }
}

impl std::error::Error for BenchError {}

impl From<AudioError> for BenchError {
    fn from(e: AudioError) -> Self {
        Self::Processor(e)
    }
}

impl From<StatsError> for BenchError {
    fn from(e: StatsError) -> Self {
        Self::Stats(e)
    }
}

/// 音源の方向の条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trajectory {
    /// 右 90 度に固定。
    FixedRight90,
    /// 水平面を 8 秒で 1 周する（block ごとに方位角を進める）。
    Orbit8s,
}

impl Trajectory {
    /// JSON とレポートでの名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FixedRight90 => "fixed_right_90",
            Self::Orbit8s => "orbit_8s",
        }
    }
}

/// 計測の計画。block の個数は秒数から切り捨てで決める。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteadyPlan {
    /// 1 block の frames。
    pub block_frames: usize,
    /// サンプルレート（Hz）。
    pub sample_rate: u32,
    /// warm-up の block 数（計測しない）。
    pub warmup_blocks: usize,
    /// 1 反復の block 数。
    pub run_blocks: usize,
    /// 反復数。
    pub runs: usize,
    /// 1 反復の音声の長さ（秒）。`run_blocks * block_frames / sample_rate`。
    pub run_audio_secs: f64,
}

impl SteadyPlan {
    /// 秒数から計画を作る。block 数は `秒 * sample_rate / block_frames`（切り捨て）。
    ///
    /// # Errors
    /// `block_frames`、`sample_rate`、`runs`、`run_secs` が 0、warm-up か 1 反復が 0 block、
    /// warm-up が 1 反復より長い、値が `u32` を超えるとき `InvalidPlan`。
    pub fn new(
        block_frames: usize,
        sample_rate: u32,
        warmup_secs: u32,
        run_secs: u32,
        runs: usize,
    ) -> Result<Self, BenchError> {
        let bf = u64::try_from(block_frames).unwrap_or(0);
        if bf == 0 || sample_rate == 0 || runs == 0 || run_secs == 0 || warmup_secs == 0 {
            return Err(BenchError::InvalidPlan(
                "block_frames、sample_rate、runs、warmup_secs、run_secs は 1 以上",
            ));
        }
        let blocks_for =
            |secs: u32| usize::try_from(u64::from(secs) * u64::from(sample_rate) / bf).unwrap_or(0);
        let warmup_blocks = blocks_for(warmup_secs);
        let run_blocks = blocks_for(run_secs);
        if warmup_blocks == 0 || run_blocks == 0 {
            return Err(BenchError::InvalidPlan("0 block の計測になる"));
        }
        if warmup_blocks > run_blocks {
            return Err(BenchError::InvalidPlan("warm-up が 1 反復より長い"));
        }
        let frames = run_blocks
            .checked_mul(block_frames)
            .and_then(|f| u32::try_from(f).ok())
            .ok_or(BenchError::InvalidPlan(
                "1 反復の frames が u32 に収まらない",
            ))?;
        Ok(Self {
            block_frames,
            sample_rate,
            warmup_blocks,
            run_blocks,
            runs,
            run_audio_secs: f64::from(frames) / f64::from(sample_rate),
        })
    }

    /// block の処理時間の予算（秒）。
    ///
    /// # Errors
    /// `block_frames` または `sample_rate` が不正なとき。
    pub fn budget_secs(&self) -> Result<f64, StatsError> {
        stats::block_budget_secs(self.block_frames, self.sample_rate)
    }
}

/// 事前に作る入力と方向の列。
#[derive(Debug, Clone)]
pub struct Fixture {
    /// mono の入力。長さは `run_blocks * block_frames`。
    pub input: Vec<f32>,
    /// block ごとの方向。長さは `run_blocks`。
    pub params: Vec<Params>,
    /// 入力の同一性の確認用（FNV-1a 64 bit。値の bit 列から計算する）。
    pub fingerprint: u64,
}

impl Fixture {
    /// seed 付き雑音と方向の列を作る。同じ引数なら同じ内容になる。
    ///
    /// # Errors
    /// `seed` が 0（xorshift32 が止まる）のとき `InvalidPlan`。
    pub fn new(plan: &SteadyPlan, seed: u32, trajectory: Trajectory) -> Result<Self, BenchError> {
        if seed == 0 {
            return Err(BenchError::InvalidPlan("seed は 0 以外"));
        }
        let input = noise(plan.run_blocks * plan.block_frames, seed, NOISE_AMPLITUDE);
        let period_frames = u64::from(ORBIT_PERIOD_SECS) * u64::from(plan.sample_rate);
        let params = (0..plan.run_blocks)
            .map(|index| {
                let azimuth_deg = match trajectory {
                    Trajectory::FixedRight90 => FIXED_AZIMUTH_DEG,
                    Trajectory::Orbit8s => {
                        let start = (u64::try_from(index).unwrap_or(0)
                            * u64::try_from(plan.block_frames).unwrap_or(0))
                            % period_frames;
                        // 余りは period_frames（384000）未満で u32 に収まる。
                        let phase = f64::from(u32::try_from(start).unwrap_or(0))
                            / f64::from(u32::try_from(period_frames).unwrap_or(u32::MAX));
                        narrow(phase * 360.0)
                    }
                };
                Params {
                    azimuth_deg,
                    elevation_deg: 0.0,
                    distance_m: 1.0,
                }
            })
            .collect();
        let fingerprint = fnv1a64(&input);
        Ok(Self {
            input,
            params,
            fingerprint,
        })
    }

    fn matches(&self, plan: &SteadyPlan) -> bool {
        self.input.len() == plan.run_blocks * plan.block_frames
            && self.params.len() == plan.run_blocks
    }
}

/// `[-amplitude, amplitude]` の seed 付き一様雑音（xorshift32）。`seed` が 0 なら 1 として扱う。
#[must_use]
pub fn noise(frames: usize, seed: u32, amplitude: f64) -> Vec<f32> {
    let mut state = seed.max(1);
    (0..frames)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let unit = f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0;
            narrow(unit * amplitude)
        })
        .collect()
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "f64 から f32 への標準的な変換手段がない。値は [-360, 360] 程度で範囲内"
)]
const fn narrow(x: f64) -> f32 {
    x as f32
}

fn fnv1a64(samples: &[f32]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for sample in samples {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// 計測結果の置き場。計測ループの中で確保しないよう、事前に作る。
#[derive(Debug, Clone)]
pub struct SteadyBuffers {
    left: Vec<f32>,
    right: Vec<f32>,
    /// 反復ごとの block 処理時間（ns）。`run_block_ns[run][block]`。
    pub run_block_ns: Vec<Vec<u64>>,
    /// 反復ごとの、`process` の呼出し時間の合計（ns）。RTF の分子。
    pub run_process_wall_ns: Vec<u64>,
    /// 反復ごとの、ループ全体の壁時計（ns。出力の検査を含む）。参考値。
    pub run_loop_wall_ns: Vec<u64>,
}

impl SteadyBuffers {
    /// 計画に合わせて確保する。
    #[must_use]
    pub fn new(plan: &SteadyPlan) -> Self {
        Self {
            left: vec![0.0; plan.block_frames],
            right: vec![0.0; plan.block_frames],
            run_block_ns: vec![vec![0; plan.run_blocks]; plan.runs],
            run_process_wall_ns: vec![0; plan.runs],
            run_loop_wall_ns: vec![0; plan.runs],
        }
    }
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

fn all_finite(left: &[f32], right: &[f32]) -> bool {
    left.iter().chain(right).all(|v| v.is_finite())
}

/// `prepare` 済みの processor で、warm-up と steady の計測を行う。計測ループは確保しない。
///
/// warm-up は fixture の先頭 `warmup_blocks` block を使い、記録しない。続けて `runs` 回、
/// 各回は fixture の全 block を順に処理して block 時間を記録する。反復の間で `reset` は
/// しない（steady state の連続）。方向は反復の先頭で最初の値に戻る。
///
/// # Errors
/// 計画と fixture や buffer の不一致は `InvalidPlan`、processor の失敗は `Processor`、
/// 出力に非 finite があれば `NonFiniteOutput`。
pub fn run_steady<P: AudioProcessor>(
    processor: &mut P,
    plan: &SteadyPlan,
    fixture: &Fixture,
    buffers: &mut SteadyBuffers,
) -> Result<(), BenchError> {
    if !fixture.matches(plan)
        || buffers.left.len() != plan.block_frames
        || buffers.right.len() != plan.block_frames
        || buffers.run_block_ns.len() != plan.runs
    {
        return Err(BenchError::InvalidPlan(
            "fixture または buffer が計画と一致しない",
        ));
    }
    let bf = plan.block_frames;
    for (chunk, params) in fixture
        .input
        .chunks_exact(bf)
        .zip(&fixture.params)
        .take(plan.warmup_blocks)
    {
        processor.process(chunk, &mut buffers.left, &mut buffers.right, params)?;
    }
    for run in 0..plan.runs {
        let block_ns = buffers
            .run_block_ns
            .get_mut(run)
            .ok_or(BenchError::InvalidPlan("block 時間の配列が足りない"))?;
        if block_ns.len() != plan.run_blocks {
            return Err(BenchError::InvalidPlan("block 時間の配列の長さが違う"));
        }
        let mut process_wall: u64 = 0;
        let loop_start = Instant::now();
        for (index, ((chunk, params), slot)) in fixture
            .input
            .chunks_exact(bf)
            .zip(&fixture.params)
            .zip(block_ns.iter_mut())
            .enumerate()
        {
            let start = Instant::now();
            processor.process(chunk, &mut buffers.left, &mut buffers.right, params)?;
            let elapsed = nanos(start.elapsed());
            *slot = elapsed;
            process_wall = process_wall.saturating_add(elapsed);
            if !all_finite(&buffers.left, &buffers.right) {
                return Err(BenchError::NonFiniteOutput { block: index });
            }
        }
        let loop_wall = nanos(loop_start.elapsed());
        if let Some(slot) = buffers.run_process_wall_ns.get_mut(run) {
            *slot = process_wall;
        }
        if let Some(slot) = buffers.run_loop_wall_ns.get_mut(run) {
            *slot = loop_wall;
        }
    }
    Ok(())
}

/// 初期化 1 回の計測結果（cold）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColdSample {
    /// `prepare` の時間（ns）。processor の生成は含まない。
    pub prepare_ns: u64,
    /// `prepare` 直後の最初の `process` の時間（ns）。
    pub first_block_ns: u64,
}

/// 新しい processor を作り、`prepare` と最初の 1 block の時間を測る。processor は捨てる。
///
/// # Errors
/// `prepare` または `process` の失敗は `Processor`、fixture が計画と合わなければ `InvalidPlan`。
pub fn measure_cold<P: AudioProcessor>(
    make: impl FnOnce() -> P,
    plan: &SteadyPlan,
    fixture: &Fixture,
) -> Result<ColdSample, BenchError> {
    if !fixture.matches(plan) {
        return Err(BenchError::InvalidPlan("fixture が計画と一致しない"));
    }
    let mut left = vec![0.0_f32; plan.block_frames];
    let mut right = vec![0.0_f32; plan.block_frames];
    let (Some(chunk), Some(params)) = (
        fixture.input.chunks_exact(plan.block_frames).next(),
        fixture.params.first(),
    ) else {
        return Err(BenchError::InvalidPlan("fixture が空"));
    };
    let mut processor = make();
    let start = Instant::now();
    processor.prepare(plan.sample_rate, plan.block_frames)?;
    let prepare_ns = nanos(start.elapsed());
    let start = Instant::now();
    processor.process(chunk, &mut left, &mut right, params)?;
    let first_block_ns = nanos(start.elapsed());
    if !all_finite(&left, &right) {
        return Err(BenchError::NonFiniteOutput { block: 0 });
    }
    Ok(ColdSample {
        prepare_ns,
        first_block_ns,
    })
}

#[cfg(test)]
mod tests {
    use audio_core::{ErrorCode, FlushResult, FlushStatus, Timing};

    use super::*;

    /// 検査用の processor。入力を左に、半分を右に出す。`poison` なら NaN を出す。
    #[derive(Debug, Default)]
    struct Fake {
        block_frames: usize,
        calls: usize,
        poison: bool,
        fail_prepare: bool,
    }

    impl AudioProcessor for Fake {
        fn timing(&self) -> Timing {
            Timing {
                latency_frames: 0,
                tail_frames: 0,
            }
        }

        fn prepare(&mut self, _sample_rate: u32, block_frames: usize) -> Result<(), AudioError> {
            if self.fail_prepare {
                return Err(AudioError::new(ErrorCode::BackendFailure));
            }
            self.block_frames = block_frames;
            Ok(())
        }

        fn process(
            &mut self,
            mono: &[f32],
            left: &mut [f32],
            right: &mut [f32],
            _params: &Params,
        ) -> Result<(), AudioError> {
            if mono.len() != self.block_frames {
                return Err(AudioError::new(ErrorCode::BufferLength));
            }
            self.calls += 1;
            left.copy_from_slice(mono);
            for (r, m) in right.iter_mut().zip(mono) {
                *r = if self.poison { f32::NAN } else { m * 0.5 };
            }
            Ok(())
        }

        fn flush(
            &mut self,
            _left: &mut [f32],
            _right: &mut [f32],
        ) -> Result<FlushResult, AudioError> {
            Ok(FlushResult {
                valid_frames: 0,
                status: FlushStatus::Complete,
            })
        }

        fn reset(&mut self) -> Result<(), AudioError> {
            Ok(())
        }
    }

    fn small_plan(runs: usize) -> SteadyPlan {
        SteadyPlan::new(256, 48_000, 1, 2, runs).expect("正常な計画")
    }

    fn prepared_fake(plan: &SteadyPlan) -> Fake {
        let mut fake = Fake::default();
        fake.prepare(plan.sample_rate, plan.block_frames)
            .expect("prepare");
        fake
    }

    #[test]
    fn plan_counts_blocks_from_seconds() {
        let plan = SteadyPlan::new(1024, 48_000, 2, 30, 5).expect("正常な計画");
        assert_eq!(plan.warmup_blocks, 93, "2 秒 = 96000 / 1024 の切り捨て");
        assert_eq!(plan.run_blocks, 1406, "30 秒 = 1440000 / 1024 の切り捨て");
        assert!(
            (plan.run_audio_secs - 1406.0 * 1024.0 / 48_000.0).abs() < 1e-9,
            "音声の長さは block の整数倍"
        );
        let budget = plan.budget_secs().expect("予算");
        assert!((budget - 1024.0 / 48_000.0).abs() < 1e-12, "予算");
    }

    #[test]
    fn plan_rejects_degenerate_inputs() {
        let bad = [
            SteadyPlan::new(0, 48_000, 2, 30, 5),
            SteadyPlan::new(256, 0, 2, 30, 5),
            SteadyPlan::new(256, 48_000, 2, 30, 0),
            SteadyPlan::new(256, 48_000, 2, 0, 5),
            SteadyPlan::new(256, 48_000, 0, 30, 5),
            SteadyPlan::new(1_000_000, 48_000, 2, 30, 5),
            SteadyPlan::new(256, 48_000, 30, 2, 5),
        ];
        for result in bad {
            assert!(
                matches!(result, Err(BenchError::InvalidPlan(_))),
                "不正な計画は拒否する: {result:?}"
            );
        }
    }

    #[test]
    fn fixture_is_deterministic_and_bounded() {
        let plan = small_plan(1);
        let a = Fixture::new(&plan, 7, Trajectory::Orbit8s).expect("fixture");
        let b = Fixture::new(&plan, 7, Trajectory::Orbit8s).expect("fixture");
        let c = Fixture::new(&plan, 8, Trajectory::Orbit8s).expect("fixture");
        assert_eq!(a.fingerprint, b.fingerprint, "同じ seed は同じ入力");
        assert_ne!(a.fingerprint, c.fingerprint, "seed が違えば入力も違う");
        assert_eq!(
            a.input.len(),
            plan.run_blocks * plan.block_frames,
            "入力の長さ"
        );
        assert!(
            a.input.iter().all(|v| v.is_finite() && v.abs() <= 0.5),
            "振幅は 0.5 以内"
        );
        assert_eq!(
            Fixture::new(&plan, 0, Trajectory::Orbit8s).err(),
            Some(BenchError::InvalidPlan("seed は 0 以外")),
            "seed 0 は拒否"
        );
    }

    #[test]
    fn trajectories_follow_the_spec() {
        let plan = SteadyPlan::new(256, 48_000, 1, 10, 1).expect("正常な計画");
        let fixed = Fixture::new(&plan, 1, Trajectory::FixedRight90).expect("fixture");
        assert!(
            fixed
                .params
                .iter()
                .all(|p| p.azimuth_deg.to_bits() == 90.0_f32.to_bits()),
            "固定は常に右 90 度"
        );
        let orbit = Fixture::new(&plan, 1, Trajectory::Orbit8s).expect("fixture");
        let first = orbit.params.first().expect("先頭").azimuth_deg;
        assert!(first.abs() < 1e-6, "周回は 0 度から始まる: {first}");
        // 8 秒 = 384000 frames = 1500 blocks。750 block 目は半周（180 度）。
        let half = orbit.params.get(750).expect("750 block 目").azimuth_deg;
        assert!((half - 180.0).abs() < 1e-3, "半周: {half}");
        let wrapped = orbit.params.get(1500).expect("1500 block 目").azimuth_deg;
        assert!(wrapped.abs() < 1e-3, "1 周で戻る: {wrapped}");
        assert!(
            orbit.params.iter().all(|p| p.validate().is_ok()),
            "全 block の方向が検査を通る"
        );
    }

    #[test]
    fn steady_run_fills_every_slot() {
        let plan = small_plan(3);
        let fixture = Fixture::new(&plan, 1, Trajectory::FixedRight90).expect("fixture");
        let mut fake = prepared_fake(&plan);
        let mut buffers = SteadyBuffers::new(&plan);
        run_steady(&mut fake, &plan, &fixture, &mut buffers).expect("計測");
        assert_eq!(
            fake.calls,
            plan.warmup_blocks + plan.runs * plan.run_blocks,
            "warm-up と全反復を呼ぶ"
        );
        assert_eq!(buffers.run_block_ns.len(), 3, "反復数");
        for run in &buffers.run_block_ns {
            assert_eq!(run.len(), plan.run_blocks, "block 数");
        }
        let sum: u64 = buffers.run_block_ns.first().expect("1 反復目").iter().sum();
        assert_eq!(
            buffers.run_process_wall_ns.first().copied(),
            Some(sum),
            "合計"
        );
        assert!(
            buffers.run_loop_wall_ns.iter().all(|w| *w > 0),
            "ループ全体の時間も記録される"
        );
    }

    #[test]
    fn steady_run_rejects_non_finite_output() {
        let plan = small_plan(1);
        let fixture = Fixture::new(&plan, 1, Trajectory::FixedRight90).expect("fixture");
        let mut fake = prepared_fake(&plan);
        fake.poison = true;
        let mut buffers = SteadyBuffers::new(&plan);
        assert_eq!(
            run_steady(&mut fake, &plan, &fixture, &mut buffers),
            Err(BenchError::NonFiniteOutput { block: 0 }),
            "NaN を出力する processor は失敗する"
        );
    }

    #[test]
    fn steady_run_rejects_mismatched_fixture() {
        let plan = small_plan(1);
        let other = SteadyPlan::new(512, 48_000, 1, 2, 1).expect("別の計画");
        let fixture = Fixture::new(&other, 1, Trajectory::FixedRight90).expect("fixture");
        let mut fake = prepared_fake(&plan);
        let mut buffers = SteadyBuffers::new(&plan);
        assert!(
            matches!(
                run_steady(&mut fake, &plan, &fixture, &mut buffers),
                Err(BenchError::InvalidPlan(_))
            ),
            "block 長の違う fixture は拒否する"
        );
    }

    #[test]
    fn cold_measures_prepare_and_first_block() {
        let plan = small_plan(1);
        let fixture = Fixture::new(&plan, 1, Trajectory::FixedRight90).expect("fixture");
        let sample = measure_cold(Fake::default, &plan, &fixture).expect("cold");
        assert!(
            sample.prepare_ns > 0 && sample.first_block_ns > 0,
            "{sample:?}"
        );
        let failing = measure_cold(
            || Fake {
                fail_prepare: true,
                ..Fake::default()
            },
            &plan,
            &fixture,
        );
        assert_eq!(
            failing,
            Err(BenchError::Processor(AudioError::new(
                ErrorCode::BackendFailure
            ))),
            "prepare の失敗は伝わる"
        );
    }
}
