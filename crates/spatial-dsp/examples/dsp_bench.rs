//! 実エンジン（Steam Audio 4.8.1）の処理時間ベンチマーク（Issue #22）。
//!
//! ```sh
//! STEAM_AUDIO_SDK_DIR=<SDK> LD_LIBRARY_PATH=<SDK>/lib/linux-x64 \
//!   cargo run --release -p spatial-dsp --features steam-audio --example dsp_bench -- \
//!   --blocks 128,256,512,1024 --runs 5 --output benchmark.json
//! ```
//!
//! 48 kHz の mono から stereo。seed 付き雑音を事前に作り、固定右 90 度と 8 秒周回の 2 条件を、
//! block 長ごとに測る。初期化（cold）と steady state は別に測り、Rust の allocation 数は
//! 別の試行で数える。1 block ごとの標準出力はなく、file IO と JSON の組み立ては計測区間の外。
//! 結果の JSON には環境、commit、SDK、入力の識別子、block 時間の生データを入れる。
//! 取得できない項目は null と理由（`<key>_unavailable_reason`）で残す。
//!
//! 性能の合否は CI では判定しない（基準実機のレポートで判定する）。この example は
//! 実行、finite、frames の検査にだけ失敗する。

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use audio_core::AudioProcessor;
use spatial_dsp::bench::harness::{
    BenchError, ColdSample, Fixture, NOISE_AMPLITUDE, ORBIT_PERIOD_SECS, SteadyBuffers, SteadyPlan,
    Trajectory, measure_cold, run_steady,
};
use spatial_dsp::bench::json::Json;
use spatial_dsp::bench::stats::{self, BlockTimingStats};
use spatial_dsp::bench::time::format_rfc3339_utc;
use spatial_dsp::steam_audio::{MAX_BLOCK_FRAMES, MIN_BLOCK_FRAMES, SteamAudioProcessor};

const SAMPLE_RATE_HZ: u32 = 48_000;
const HRTF_DATASET: &str =
    "Steam Audio 4.8.1 内蔵の既定 HRTF（IPL_HRTFTYPE_DEFAULT、補間 bilinear、100% wet）";
const NOISE_GENERATOR: &str = "xorshift32（13/17/5）、一様、[-0.5, 0.5]";
const SCHEMA_VERSION: u64 = 1;

// ---- Rust allocator の計数 ------------------------------------------------------------

/// `System` に委ねつつ、確保と解放の回数を数える global allocator。
/// C の SDK が `malloc` で確保する分（libphonon の内部）は通らないので数えられない。
struct CountingAllocator;

static ALLOC_CALLS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static DEALLOC_CALLS: AtomicU64 = AtomicU64::new(0);

// SAFETY: 確保と解放の実体は `System` にそのまま委ねる。ここで足すのは atomic の加算だけで、
// layout やポインタの契約には触れない。`alloc_zeroed` と `realloc` は既定の実装が
// `alloc` と `dealloc` を経由するので、同じカウンタに入る。
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(
            u64::try_from(layout.size()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        // SAFETY: 呼出し側が `GlobalAlloc::alloc` の契約（layout は有効で大きさが 0 でない）を守る。
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        DEALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `ptr` は同じ `layout` で `alloc` から得たもので、`alloc` は `System` に委ねている。
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

#[derive(Debug, Clone, Copy)]
struct AllocCounts {
    calls: u64,
    bytes: u64,
    deallocs: u64,
}

fn alloc_snapshot() -> AllocCounts {
    AllocCounts {
        calls: ALLOC_CALLS.load(Ordering::Relaxed),
        bytes: ALLOC_BYTES.load(Ordering::Relaxed),
        deallocs: DEALLOC_CALLS.load(Ordering::Relaxed),
    }
}

fn alloc_delta(from: AllocCounts, to: AllocCounts) -> AllocCounts {
    AllocCounts {
        calls: to.calls.wrapping_sub(from.calls),
        bytes: to.bytes.wrapping_sub(from.bytes),
        deallocs: to.deallocs.wrapping_sub(from.deallocs),
    }
}

fn alloc_json(c: AllocCounts) -> Json {
    Json::object()
        .with("alloc_calls", Json::UInt(c.calls))
        .with("alloc_bytes", Json::UInt(c.bytes))
        .with("dealloc_calls", Json::UInt(c.deallocs))
}

// ---- 引数 -----------------------------------------------------------------------------

#[derive(Debug)]
struct Args {
    blocks: Vec<usize>,
    runs: usize,
    init_runs: usize,
    warmup_secs: u32,
    run_secs: u32,
    seed: u32,
    output: Option<PathBuf>,
    sdk_zip_sha256: Option<String>,
    load_note: Option<String>,
}

const USAGE: &str = "使い方: dsp_bench [--blocks 128,256,512,1024] [--runs 5] [--init-runs 10]\n\
    \x20 [--warmup-secs 2] [--run-secs 30] [--seed 22] [--output FILE.json]\n\
    \x20 [--sdk-zip-sha256 HEX] [--load-note TEXT]";

fn parse_args(raw_args: &[String]) -> Result<Args, String> {
    let mut cli = Args {
        blocks: vec![128, 256, 512, 1024],
        runs: 5,
        init_runs: 10,
        warmup_secs: 2,
        run_secs: 30,
        seed: 22,
        output: None,
        sdk_zip_sha256: None,
        load_note: None,
    };
    let mut iter = raw_args.iter();
    while let Some(flag) = iter.next() {
        let mut value = || {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{flag} に値がない"))
        };
        match flag.as_str() {
            "--blocks" => {
                cli.blocks = value()?
                    .split(',')
                    .map(|v| {
                        v.trim()
                            .parse::<usize>()
                            .map_err(|e| format!("--blocks: {e}"))
                    })
                    .collect::<Result<_, _>>()?;
            }
            "--runs" => cli.runs = parse_num(&value()?, flag)?,
            "--init-runs" => cli.init_runs = parse_num(&value()?, flag)?,
            "--warmup-secs" => cli.warmup_secs = parse_num(&value()?, flag)?,
            "--run-secs" => cli.run_secs = parse_num(&value()?, flag)?,
            "--seed" => cli.seed = parse_num(&value()?, flag)?,
            "--output" => cli.output = Some(PathBuf::from(value()?)),
            "--sdk-zip-sha256" => cli.sdk_zip_sha256 = Some(value()?),
            "--load-note" => cli.load_note = Some(value()?),
            other => return Err(format!("未知の引数: {other}")),
        }
    }
    if cli.blocks.is_empty() || cli.init_runs == 0 || cli.runs == 0 {
        return Err("--blocks、--runs、--init-runs は 1 以上".to_owned());
    }
    if let Some(bad) = cli
        .blocks
        .iter()
        .find(|b| !(MIN_BLOCK_FRAMES..=MAX_BLOCK_FRAMES).contains(b))
    {
        return Err(format!(
            "block 長 {bad} は対応範囲（{MIN_BLOCK_FRAMES}..={MAX_BLOCK_FRAMES}）の外"
        ));
    }
    Ok(cli)
}

fn parse_num<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String>
where
    T::Err: std::fmt::Display,
{
    text.parse::<T>().map_err(|e| format!("{flag}: {e}"))
}

// ---- 環境情報 -------------------------------------------------------------------------

fn run_command(program: &str, cmd_args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(cmd_args)
        .output()
        .map_err(|e| format!("{program} を実行できない: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} が失敗: {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn read_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_owned())
        .map_err(|e| format!("{path} を読めない: {e}"))
}

fn is_linux() -> bool {
    std::env::consts::OS == "linux"
}

fn is_macos() -> bool {
    std::env::consts::OS == "macos"
}

fn unsupported_os() -> String {
    format!("この OS（{}）の取得方法は未実装", std::env::consts::OS)
}

fn cpu_model() -> Result<String, String> {
    if is_linux() {
        let info = read_file("/proc/cpuinfo")?;
        return info
            .lines()
            .find_map(|l| {
                let (key, value) = l.split_once(':')?;
                matches!(key.trim(), "model name" | "Model" | "Hardware")
                    .then(|| value.trim().to_owned())
            })
            .ok_or_else(|| "/proc/cpuinfo に model name がない".to_owned());
    }
    if is_macos() {
        return run_command("sysctl", &["-n", "machdep.cpu.brand_string"]);
    }
    Err(unsupported_os())
}

fn ram_total_kib() -> Result<u64, String> {
    if is_linux() {
        let info = read_file("/proc/meminfo")?;
        return info
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))
            .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
            .ok_or_else(|| "/proc/meminfo に MemTotal がない".to_owned());
    }
    if is_macos() {
        let bytes: u64 = run_command("sysctl", &["-n", "hw.memsize"])?
            .parse()
            .map_err(|e| format!("hw.memsize: {e}"))?;
        return Ok(bytes / 1024);
    }
    Err(unsupported_os())
}

fn os_description() -> Result<String, String> {
    if is_linux() {
        let release = read_file("/etc/os-release")?;
        let pretty = release
            .lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map(|v| v.trim_matches('"').to_owned())
            .ok_or_else(|| "/etc/os-release に PRETTY_NAME がない".to_owned())?;
        return Ok(pretty);
    }
    if is_macos() {
        return run_command("sw_vers", &["-productVersion"]).map(|v| format!("macOS {v}"));
    }
    Err(unsupported_os())
}

fn kernel_release() -> Result<String, String> {
    if is_linux() {
        return read_file("/proc/sys/kernel/osrelease");
    }
    run_command("uname", &["-r"])
}

fn power_state() -> Result<Json, String> {
    if is_linux() {
        let dir = std::fs::read_dir("/sys/class/power_supply")
            .map_err(|e| format!("/sys/class/power_supply を読めない: {e}"))?;
        let entries: Vec<Json> = dir
            .filter_map(Result::ok)
            .map(|e| {
                let base = e.path();
                let field = |name: &str| read_file(&base.join(name).to_string_lossy()).ok();
                Json::str(format!(
                    "{} type={} online={} status={}",
                    e.file_name().to_string_lossy(),
                    field("type").unwrap_or_default(),
                    field("online").unwrap_or_default(),
                    field("status").unwrap_or_default()
                ))
            })
            .collect();
        if entries.is_empty() {
            return Err(
                "電源デバイスがない（コンテナまたは据置機。AC とバッテリーの状態は不明）"
                    .to_owned(),
            );
        }
        return Ok(Json::Arr(entries));
    }
    if is_macos() {
        return run_command("pmset", &["-g", "batt"]).map(Json::Str);
    }
    Err(unsupported_os())
}

fn cpu_governor() -> Result<String, String> {
    if is_linux() {
        return read_file("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");
    }
    Err("Linux 以外では取得しない（macOS の電源モードは power_state を参照）".to_owned())
}

fn cgroup_cpu_max() -> Result<String, String> {
    if is_linux() {
        return read_file("/sys/fs/cgroup/cpu.max");
    }
    Err("Linux の cgroup 以外では該当なし".to_owned())
}

fn load_average() -> Result<String, String> {
    if is_linux() {
        let text = read_file("/proc/loadavg")?;
        return Ok(text
            .split_whitespace()
            .take(3)
            .collect::<Vec<_>>()
            .join(" "));
    }
    if is_macos() {
        return run_command("sysctl", &["-n", "vm.loadavg"]);
    }
    Err(unsupported_os())
}

fn vm_kib(field: &str) -> Option<u64> {
    if !is_linux() {
        return None;
    }
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|l| l.strip_prefix(field))
        .and_then(|v| {
            v.trim_start_matches(':')
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .ok()
        })
}

fn optional_kib(value: Option<u64>) -> Json {
    value.map_or(Json::Null, Json::UInt)
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let p = path.to_string_lossy();
    let output =
        run_command("sha256sum", &[&p]).or_else(|_| run_command("shasum", &["-a", "256", &p]))?;
    output
        .split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| "sha256 の出力が空".to_owned())
}

fn sdk_info(zip_sha256: Option<&str>) -> Json {
    let dir = std::env::var_os("STEAM_AUDIO_SDK_DIR").map(PathBuf::from);
    let header_define = |dir: &Path, name: &str| -> Result<String, String> {
        let text = read_file(&dir.join("include/phonon_version.h").to_string_lossy())?;
        text.lines()
            .find_map(|l| {
                let mut it = l.split_whitespace();
                (it.next() == Some("#define") && it.next() == Some(name))
                    .then(|| it.next().map(str::to_owned))
                    .flatten()
            })
            .ok_or_else(|| format!("phonon_version.h に {name} がない"))
    };
    let tag = dir
        .as_deref()
        .ok_or_else(|| "STEAM_AUDIO_SDK_DIR が未設定".to_owned())
        .and_then(|d| {
            Ok(format!(
                "{}.{}.{}",
                header_define(d, "STEAMAUDIO_VERSION_MAJOR")?,
                header_define(d, "STEAMAUDIO_VERSION_MINOR")?,
                header_define(d, "STEAMAUDIO_VERSION_PATCH")?
            ))
        });
    let lib_rel = match std::env::consts::OS {
        "linux" => Some("lib/linux-x64/libphonon.so"),
        "macos" => Some("lib/osx/libphonon.dylib"),
        "windows" => Some("lib/windows-x64/phonon.dll"),
        _ => None,
    };
    let lib_hash = match (dir.as_deref(), lib_rel) {
        (Some(d), Some(rel)) => sha256_of(&d.join(rel)),
        (None, _) => Err("STEAM_AUDIO_SDK_DIR が未設定".to_owned()),
        (_, None) => Err(unsupported_os()),
    };
    let header_hash = dir
        .as_deref()
        .ok_or_else(|| "STEAM_AUDIO_SDK_DIR が未設定".to_owned())
        .and_then(|d| sha256_of(&d.join("include/phonon.h")));
    Json::object()
        .with("name", Json::str("Steam Audio"))
        .with_optional("tag", tag.map(Json::Str))
        .with_optional("library", lib_rel.map(Json::str).ok_or_else(unsupported_os))
        .with_optional("library_sha256", lib_hash.map(Json::Str))
        .with_optional("phonon_h_sha256", header_hash.map(Json::Str))
        .with_optional(
            "zip_sha256",
            zip_sha256.map(Json::str).ok_or_else(|| {
                "展開済み SDK からは zip の hash を求められない（--sdk-zip-sha256 で渡す）"
                    .to_owned()
            }),
        )
        .with(
            "simd_level_cap",
            Json::str("IPL_SIMDLEVEL_AVX2（processor が固定。CPU が持つ上位の SIMD は使わない）"),
        )
}

fn environment_info(cli: &Args) -> Json {
    let cores = std::thread::available_parallelism()
        .map(|n| Json::size(n.get()))
        .map_err(|e| e.to_string());
    let commit = run_command("git", &["rev-parse", "HEAD"]);
    let dirty = run_command("git", &["status", "--porcelain"]).map(|s| Json::Bool(!s.is_empty()));
    let rustc = run_command("rustc", &["-V"]);
    Json::object()
        .with_optional("cpu_model", cpu_model().map(Json::Str))
        .with_optional("logical_cores", cores)
        .with_optional("cpu_governor", cpu_governor().map(Json::Str))
        .with_optional("cgroup_cpu_max", cgroup_cpu_max().map(Json::Str))
        .with_optional("ram_total_kib", ram_total_kib().map(Json::UInt))
        .with_optional("os", os_description().map(Json::Str))
        .with_optional("kernel", kernel_release().map(Json::Str))
        .with("arch", Json::str(std::env::consts::ARCH))
        .with_optional("power", power_state())
        .with_optional("load_average_at_start", load_average().map(Json::Str))
        .with_optional(
            "other_app_load_note",
            cli.load_note
                .clone()
                .map(Json::Str)
                .ok_or_else(|| "自動では判定できない。load_average を参照（--load-note で記録できる）".to_owned()),
        )
        .with_optional("commit", commit.map(Json::Str))
        .with_optional("commit_dirty", dirty)
        .with_optional(
            "rustc",
            rustc.map(|v| Json::str(format!("{v}（実行時に PATH の rustc -V。ビルドに使った版と同じとは限らない）"))),
        )
        .with(
            "build_profile",
            Json::object()
                .with("debug_assertions", Json::Bool(cfg!(debug_assertions)))
                .with(
                    "note",
                    Json::str(if cfg!(debug_assertions) {
                        "debug 相当のビルド。結果を性能の判断に使わない"
                    } else {
                        "release 相当（ルート Cargo.toml: opt-level 3、lto、codegen-units 1、panic abort）"
                    }),
                ),
        )
        .with("sdk", sdk_info(cli.sdk_zip_sha256.as_deref()))
}

// ---- 計測 -----------------------------------------------------------------------------

fn stats_json(s: &BlockTimingStats) -> Json {
    Json::object()
        .with("count", Json::size(s.count))
        .with("min_ns", Json::UInt(s.min_ns))
        .with("mean_ns", Json::Num(s.mean_ns))
        .with("p50_ns", Json::UInt(s.p50_ns))
        .with("p95_ns", Json::UInt(s.p95_ns))
        .with("p99_ns", Json::UInt(s.p99_ns))
        .with("max_ns", Json::UInt(s.max_ns))
}

struct AllocTrial {
    prepare: AllocCounts,
    steady: AllocCounts,
    rss_before_prepare_kib: Option<u64>,
    rss_after_prepare_kib: Option<u64>,
    rss_after_steady_kib: Option<u64>,
}

/// Rust の allocation を数える別試行。prepare と、warm-up から 1 反復の steady までを分けて数える。
fn alloc_trial(plan: &SteadyPlan, fixture: &Fixture) -> Result<AllocTrial, BenchError> {
    let one_run = SteadyPlan { runs: 1, ..*plan };
    let mut buffers = SteadyBuffers::new(&one_run);
    let mut processor = SteamAudioProcessor::new();
    let rss_before_prepare_kib = vm_kib("VmRSS");
    let before_prepare = alloc_snapshot();
    processor.prepare(plan.sample_rate, plan.block_frames)?;
    let after_prepare = alloc_snapshot();
    let rss_after_prepare_kib = vm_kib("VmRSS");
    let before_steady = alloc_snapshot();
    run_steady(&mut processor, &one_run, fixture, &mut buffers)?;
    let after_steady = alloc_snapshot();
    let rss_after_steady_kib = vm_kib("VmRSS");
    Ok(AllocTrial {
        prepare: alloc_delta(before_prepare, after_prepare),
        steady: alloc_delta(before_steady, after_steady),
        rss_before_prepare_kib,
        rss_after_prepare_kib,
        rss_after_steady_kib,
    })
}

struct Row {
    block_frames: usize,
    trajectory: Trajectory,
    stats: BlockTimingStats,
    budget_ms: f64,
    ratio: f64,
    rtf: f64,
    over_budget: usize,
    init_median_ms: f64,
    steady_rust_allocs: u64,
}

fn nanos_to_ms(ns: u64) -> f64 {
    std::time::Duration::from_nanos(ns).as_secs_f64() * 1e3
}

struct SteadySection {
    runs_json: Vec<Json>,
    stats: BlockTimingStats,
    rtf: f64,
    ratio: f64,
    headroom: f64,
    over_budget: usize,
}

/// steady state の計測。1 つの processor で warm-up の後に `runs` 回測り、反復ごとと全体の統計を作る。
fn steady_section(
    plan: &SteadyPlan,
    fixture: &Fixture,
    budget: f64,
) -> Result<SteadySection, BenchError> {
    let mut buffers = SteadyBuffers::new(plan);
    let mut processor = SteamAudioProcessor::new();
    processor.prepare(plan.sample_rate, plan.block_frames)?;
    run_steady(&mut processor, plan, fixture, &mut buffers)?;
    drop(processor);

    let mut runs_json = Vec::with_capacity(plan.runs);
    let mut all_ns: Vec<u64> = Vec::with_capacity(plan.runs * plan.run_blocks);
    let mut wall_sum: u64 = 0;
    for run in 0..plan.runs {
        let block_ns = buffers
            .run_block_ns
            .get(run)
            .ok_or(BenchError::InvalidPlan("結果の配列が足りない"))?;
        let process_wall = buffers.run_process_wall_ns.get(run).copied().unwrap_or(0);
        let loop_wall = buffers.run_loop_wall_ns.get(run).copied().unwrap_or(0);
        let rtf = stats::realtime_factor(nanos_to_secs(process_wall), plan.run_audio_secs)?;
        runs_json.push(
            Json::object()
                .with("process_wall_ns", Json::UInt(process_wall))
                .with("loop_wall_ns", Json::UInt(loop_wall))
                .with("audio_secs", Json::Num(plan.run_audio_secs))
                .with("rtf", Json::Num(rtf))
                .with("stats", stats_json(&stats::block_timing_stats(block_ns)?))
                .with(
                    "over_budget_count",
                    Json::size(stats::count_over_budget(block_ns, budget)?),
                )
                .with("block_ns", Json::uints(block_ns)),
        );
        all_ns.extend_from_slice(block_ns);
        wall_sum = wall_sum.saturating_add(process_wall);
    }
    let agg = stats::block_timing_stats(&all_ns)?;
    let total_audio_secs =
        plan.run_audio_secs * f64::from(u32::try_from(plan.runs).unwrap_or(u32::MAX));
    Ok(SteadySection {
        runs_json,
        stats: agg,
        rtf: stats::realtime_factor(nanos_to_secs(wall_sum), total_audio_secs)?,
        ratio: stats::p99_budget_ratio(agg.p99_ns, budget)?,
        headroom: stats::headroom(agg.p99_ns, budget)?,
        over_budget: stats::count_over_budget(&all_ns, budget)?,
    })
}

/// live 準備基準（Issue #22）を判定する block 長。
const LIVE_BLOCK_FRAMES: usize = 256;

fn nanos_to_secs(ns: u64) -> f64 {
    std::time::Duration::from_nanos(ns).as_secs_f64()
}

fn measure_condition(
    cli: &Args,
    block_frames: usize,
    trajectory: Trajectory,
) -> Result<(Json, Row), BenchError> {
    let plan = SteadyPlan::new(
        block_frames,
        SAMPLE_RATE_HZ,
        cli.warmup_secs,
        cli.run_secs,
        cli.runs,
    )?;
    let fixture = Fixture::new(&plan, cli.seed, trajectory)?;
    let budget = plan.budget_secs()?;

    // cold: 初期化を繰り返す（毎回新しい processor。steady とは混ぜない）。
    let mut cold: Vec<ColdSample> = Vec::with_capacity(cli.init_runs);
    for _ in 0..cli.init_runs {
        cold.push(measure_cold(SteamAudioProcessor::new, &plan, &fixture)?);
    }
    let prepare_ns: Vec<u64> = cold.iter().map(|c| c.prepare_ns).collect();
    let first_block_ns: Vec<u64> = cold.iter().map(|c| c.first_block_ns).collect();
    let prepare_stats = stats::block_timing_stats(&prepare_ns)?;
    let first_block_stats = stats::block_timing_stats(&first_block_ns)?;

    let steady = steady_section(&plan, &fixture, budget)?;
    let (agg, rtf, ratio, over_budget) =
        (steady.stats, steady.rtf, steady.ratio, steady.over_budget);

    // allocation: 別の processor と別の試行。
    let trial = alloc_trial(&plan, &fixture)?;

    let json = Json::object()
        .with("block_frames", Json::size(block_frames))
        .with("trajectory", Json::str(trajectory.name()))
        .with("budget_ms", Json::Num(budget * 1e3))
        .with("fixture_fingerprint_fnv1a64", Json::str(format!("{:016x}", fixture.fingerprint)))
        .with(
            "cold",
            Json::object()
                .with("trials", Json::size(cli.init_runs))
                .with("prepare_ns", Json::uints(&prepare_ns))
                .with("prepare_stats", stats_json(&prepare_stats))
                .with("first_block_ns", Json::uints(&first_block_ns))
                .with("first_block_stats", stats_json(&first_block_stats))
                .with(
                    "note",
                    Json::str("同じ process 内の繰り返し。1 回目だけが libphonon の初回ロード後の初期化で、以降は page cache が温まっている"),
                ),
        )
        .with(
            "steady",
            Json::object()
                .with("warmup_blocks", Json::size(plan.warmup_blocks))
                .with("run_blocks", Json::size(plan.run_blocks))
                .with("runs", Json::Arr(steady.runs_json))
                .with(
                    "aggregate",
                    Json::object()
                        .with("stats", stats_json(&agg))
                        .with("rtf", Json::Num(rtf))
                        .with("headroom", Json::Num(steady.headroom))
                        .with("p99_budget_ratio", Json::Num(ratio))
                        .with("over_budget_count", Json::size(over_budget))
                        .with("offline_rtf_lt_1", Json::Bool(stats::meets_offline_target(rtf)))
                        .with(
                            "live_criteria_met",
                            // live 準備基準は 256 frames だけで判定する。他の block 長は null。
                            if block_frames == LIVE_BLOCK_FRAMES {
                                Json::Bool(stats::meets_live_criteria(ratio, over_budget))
                            } else {
                                Json::Null
                            },
                        ),
                ),
        )
        .with(
            "rust_allocation_trial",
            Json::object()
                .with("prepare", alloc_json(trial.prepare))
                .with("warmup_and_one_steady_run", alloc_json(trial.steady))
                .with("rust_allocations_in_steady_are_zero", Json::Bool(trial.steady.calls == 0))
                .with("vm_rss_before_prepare_kib", optional_kib(trial.rss_before_prepare_kib))
                .with("vm_rss_after_prepare_kib", optional_kib(trial.rss_after_prepare_kib))
                .with("vm_rss_after_steady_kib", optional_kib(trial.rss_after_steady_kib)),
        );
    let row = Row {
        block_frames,
        trajectory,
        stats: agg,
        budget_ms: budget * 1e3,
        ratio,
        rtf,
        over_budget,
        init_median_ms: nanos_to_ms(prepare_stats.p50_ns),
        steady_rust_allocs: trial.steady.calls,
    };
    Ok((json, row))
}

fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_rfc3339_utc(secs)
}

fn print_summary(rows: &[Row]) {
    println!(
        "{:>6} {:<15} {:>9} {:>9} {:>9} {:>9} {:>9} {:>8} {:>8} {:>6} {:>9} {:>6}",
        "block",
        "trajectory",
        "p50[us]",
        "p95[us]",
        "p99[us]",
        "max[us]",
        "budget[ms]",
        "p99/bud",
        "RTF",
        "over",
        "init[ms]",
        "allocs"
    );
    for r in rows {
        let us = |ns: u64| nanos_to_ms(ns) * 1e3;
        println!(
            "{:>6} {:<15} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.3} {:>8.4} {:>8.4} {:>6} {:>9.2} {:>6}",
            r.block_frames,
            r.trajectory.name(),
            us(r.stats.p50_ns),
            us(r.stats.p95_ns),
            us(r.stats.p99_ns),
            us(r.stats.max_ns),
            r.budget_ms,
            r.ratio,
            r.rtf,
            r.over_budget,
            r.init_median_ms,
            r.steady_rust_allocs
        );
    }
}

fn run(cli: &Args, raw_args: &[String]) -> Result<(), String> {
    let started = now_rfc3339();
    let environment = environment_info(cli);
    let trajectories = [Trajectory::FixedRight90, Trajectory::Orbit8s];
    let mut results = Vec::new();
    let mut rows = Vec::new();
    for &block_frames in &cli.blocks {
        for trajectory in trajectories {
            eprintln!("測定中: block {block_frames} frames、{}", trajectory.name());
            let (json, row) = measure_condition(cli, block_frames, trajectory)
                .map_err(|e| format!("block {block_frames}、{}: {e}", trajectory.name()))?;
            results.push(json);
            rows.push(row);
        }
    }
    let load_end = load_average();
    let report = Json::object()
        .with("schema_version", Json::UInt(SCHEMA_VERSION))
        .with("tool", Json::str("spatial-dsp example dsp_bench（Issue #22）"))
        .with("timestamp_start_utc", Json::str(started))
        .with("timestamp_end_utc", Json::str(now_rfc3339()))
        .with("command_line", Json::Arr(raw_args.iter().map(Json::str).collect()))
        .with("environment", environment)
        .with_optional("load_average_at_end", load_end.map(Json::Str))
        .with(
            "data",
            Json::object()
                .with("sample_rate_hz", Json::UInt(u64::from(SAMPLE_RATE_HZ)))
                .with("channels", Json::str("mono 入力、stereo 出力"))
                .with("noise_generator", Json::str(NOISE_GENERATOR))
                .with("noise_amplitude", Json::Num(NOISE_AMPLITUDE))
                .with("noise_seed", Json::UInt(u64::from(cli.seed)))
                .with("hrtf_dataset", Json::str(HRTF_DATASET))
                .with(
                    "trajectories",
                    Json::Arr(vec![
                        Json::str("fixed_right_90: 方位 +90 度、仰角 0、距離 1 m"),
                        Json::str(format!(
                            "orbit_8s: 水平面を {ORBIT_PERIOD_SECS} 秒で 1 周（block の先頭で方位を更新）"
                        )),
                    ]),
                ),
        )
        .with(
            "config",
            Json::object()
                .with("blocks", Json::Arr(cli.blocks.iter().map(|b| Json::size(*b)).collect()))
                .with("steady_runs", Json::size(cli.runs))
                .with("cold_trials", Json::size(cli.init_runs))
                .with("warmup_secs", Json::UInt(u64::from(cli.warmup_secs)))
                .with("run_secs", Json::UInt(u64::from(cli.run_secs))),
        )
        .with("results", Json::Arr(results))
        .with(
            "process",
            Json::object()
                .with("vm_hwm_kib_at_end", optional_kib(vm_kib("VmHWM")))
                .with(
                    "rust_allocation_scope",
                    Json::str("この process の Rust global allocator のみ。libphonon が C の malloc で確保する分は数えていないので、C SDK の malloc が 0 とは結論しない"),
                )
                .with(
                    "native_profiling",
                    Json::object()
                        .with("performed", Json::Bool(false))
                        .with("reason", Json::str("この実行では valgrind、perf、ltrace などの native profiling をしていない")),
                ),
        )
        .with(
            "notes",
            Json::Arr(vec![
                Json::str("block は止まらずに連続で処理する（offline 相当）。live の callback 間隔で cache が冷える影響は含まない"),
                Json::str("入出力を含む E2E 遅延は測っていない。DSP の処理時間だけで 30 ms 以下は保証できない（#10）"),
                Json::str("性能の閾値は CI の合否に使わない"),
            ]),
        );
    print_summary(&rows);
    if rows.iter().any(|r| r.steady_rust_allocs != 0) {
        eprintln!(
            "警告: steady の Rust allocation が 0 でない条件がある（JSON の rust_allocation_trial を参照）"
        );
    }
    if let Some(path) = &cli.output {
        let text = report.render().map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("{} に書けない: {e}", path.display()))?;
        eprintln!("JSON を書いた: {}", path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let cli = match parse_args(&raw_args) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&cli, &raw_args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("失敗: {message}");
            ExitCode::FAILURE
        }
    }
}
