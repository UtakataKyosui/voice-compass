//! 資源の記録（Issue #103）。実機を使わない。

use std::time::Duration;

use live_audio::resource::{
    Environment, Judgement, RSS_GROWTH_LIMIT_KIB, ResourceSummary, RssGrowth, SOAK_DURATION,
    Sample, SoakFailure, SoakResult, Usage, parse_ps, read_usage,
};
use live_audio::{LiveState, Metrics, RingStats};

fn usage(rss_kib: u64, cpu_ms: u64) -> Usage {
    Usage {
        rss_kib,
        cpu_time: Duration::from_millis(cpu_ms),
    }
}

#[test]
fn ps_output_of_linux_and_macos_is_read() {
    // Linux は hh:mm:ss と dd-hh:mm:ss、macOS は分が 60 を超える m:ss.ff。
    for (text, rss, cpu_ms) in [
        ("  3528 00:00:00\n", 3_528, 0),
        ("40960 01:02:03", 40_960, 3_723_000),
        ("40960 2-00:00:01", 40_960, 172_801_000),
        (" 12000   0:01.50", 12_000, 1_500),
        ("12000 75:00.25", 12_000, 4_500_250),
    ] {
        assert_eq!(parse_ps(text), Some(usage(rss, cpu_ms)), "{text}");
    }
    for text in ["", "3528", "x 00:00:01", "1 2:xx", "1 0:01 extra"] {
        assert_eq!(parse_ps(text), None, "{text}");
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_resident_memory_of_this_process_can_be_read() {
    let usage = read_usage().expect("ps");
    assert!(usage.rss_kib > 0, "{usage:?}");
}

fn sample(seconds: u64, rss_kib: u64, cpu_ms: u64, depth: usize, underflows: u64) -> Sample {
    Sample {
        elapsed: Duration::from_secs(seconds),
        usage: usage(rss_kib, cpu_ms),
        metrics: Metrics {
            input_depth: depth,
            output_depth: depth * 2,
            output_ring: RingStats {
                underflow_events: underflows,
                ..RingStats::default()
            },
            worst_block_time: Duration::from_micros(1_600),
            ..Metrics::default()
        },
    }
}

fn samples() -> [Sample; 4] {
    [
        // warm-up の中の値は集計しない。
        sample(0, 90_000, 0, 4_000, 0),
        sample(60, 10_000, 1_000, 100, 3),
        sample(120, 14_000, 4_000, 300, 3),
        sample(180, 12_000, 7_000, 200, 5),
    ]
}

#[test]
fn the_summary_covers_only_the_samples_after_the_warm_up() {
    let summary = ResourceSummary::after(&samples(), Duration::from_secs(60)).expect("3 個");
    assert_eq!(summary.span, Duration::from_secs(120));
    assert!((summary.cpu_percent - 5.0).abs() < 1e-9, "{summary:?}");
    assert_eq!(
        (
            summary.rss_first_kib,
            summary.rss_last_kib,
            summary.rss_peak_kib
        ),
        (10_000, 12_000, 14_000)
    );
    assert!((summary.input_depth.max - 300.0).abs() < f64::EPSILON);
    assert!((summary.output_depth.min - 200.0).abs() < f64::EPSILON);
    assert_eq!(summary.dropouts, 2);
    // 256 frames は 5.333ms。1.6ms なら余裕は 70%。
    assert!((summary.headroom(256) - 0.7).abs() < 1e-9);
    assert!(summary.headroom(64) < 0.0, "block の時間を超えたら負");

    assert!(ResourceSummary::after(&samples(), Duration::from_secs(180)).is_none());
    assert!(ResourceSummary::after(&samples(), Duration::from_secs(600)).is_none());
}

#[test]
fn the_record_names_the_machine_the_devices_and_the_commit() {
    let environment = Environment {
        os: "os-x".to_owned(),
        cpu: "cpu-x".to_owned(),
        ram: "ram-x".to_owned(),
        input_device: "mic-x".to_owned(),
        output_device: "phones-x".to_owned(),
        commit: "commit-x".to_owned(),
    };
    let summary = ResourceSummary::after(&samples(), Duration::from_secs(60)).expect("3 個");
    let text = summary.to_markdown(&environment, 256);
    for expected in [
        "| OS | os-x |",
        "| CPU | cpu-x |",
        "| RAM | ram-x |",
        "| 入力の機器 | mic-x |",
        "| 出力の機器 | phones-x |",
        "| commit | commit-x |",
        "| CPU 使用率（1 core = 100%） | 5.0% |",
        "| RSS（最初 / 最後 / 最大） | 10000 / 12000 / 14000 KiB |",
        "| 最悪 block 時間 / headroom | 1.600 ms / 70.0% |",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    // 取れない項目は空欄にしない。
    let collected = Environment::collect("in", "out");
    for value in [
        &collected.os,
        &collected.cpu,
        &collected.ram,
        &collected.commit,
    ] {
        assert_ne!(value.as_str(), "");
    }
}

/// 60 分の実行。`rss` は (経過秒, KiB)。
fn soak(rss: &[(u64, u64)], underflows: &[(u64, u64)]) -> SoakResult {
    let samples = rss
        .iter()
        .map(|&(seconds, kib)| {
            let events = underflows
                .iter()
                .filter(|(at, _)| *at <= seconds)
                .map(|(_, n)| n)
                .sum();
            sample(seconds, kib, seconds, 100, events)
        })
        .collect();
    SoakResult {
        elapsed: SOAK_DURATION,
        state: LiveState::Running,
        dropout_warm_up: Duration::from_secs(60),
        samples,
    }
}

const STEADY: [(u64, u64); 5] = [
    (0, 1_000),
    (60, 30_000),
    (300, 40_000),
    (1_800, 41_000),
    (3_600, 40_500),
];

#[test]
fn a_soak_passes_only_after_60_minutes_without_stop_or_dropout() {
    // warm-up の中のドロップアウトは数えない。
    let passed = soak(&STEADY, &[(0, 4)]);
    assert_eq!(passed.dropouts(), Some(0));
    assert_eq!(passed.judge(), Judgement::Pass);

    let short = SoakResult {
        elapsed: SOAK_DURATION
            .checked_sub(Duration::from_secs(1))
            .expect("1 秒より長い"),
        ..passed.clone()
    };
    assert_eq!(
        short.judge(),
        Judgement::NotJudged,
        "短い実行は合格にしない"
    );

    let dropped = soak(&STEADY, &[(1_800, 1)]);
    assert_eq!(
        dropped.judge(),
        Judgement::Fail(vec![SoakFailure::Dropouts])
    );

    for state in [LiveState::Faulted, LiveState::Stopped] {
        // 早く停止して読み取りがなくても失敗にする。
        let stopped = SoakResult {
            elapsed: Duration::from_secs(3),
            state,
            samples: Vec::new(),
            ..passed.clone()
        };
        assert_eq!(
            stopped.judge(),
            Judgement::Fail(vec![SoakFailure::Stopped]),
            "{state:?}"
        );
    }
}

#[test]
fn rss_growth_is_judged_from_5_minutes_and_separates_transient_growth() {
    let limit = RSS_GROWTH_LIMIT_KIB;
    assert_eq!(limit, 20_480);
    // 5 分より前の増加は含めない。上限ちょうどは合格。
    let at_limit = soak(&[(0, 0), (300, 40_000), (3_600, 40_000 + limit)], &[]);
    assert_eq!(at_limit.judge(), Judgement::Pass);
    let leaked = soak(&[(0, 0), (300, 40_000), (3_600, 40_001 + limit)], &[]);
    assert_eq!(
        leaked.judge(),
        Judgement::Fail(vec![SoakFailure::RssGrowth])
    );

    // 一時的に増えて戻った分は、残った増加と分ける。
    let spiked = soak(&[(300, 40_000), (900, 90_000), (3_600, 41_000)], &[]);
    let growth = spiked.rss_growth().expect("5 分より後がある");
    assert_eq!(
        growth,
        RssGrowth {
            baseline_kib: 40_000,
            end_kib: 41_000,
            peak_kib: 90_000
        }
    );
    assert_eq!(
        (growth.retained_kib(), growth.transient_kib()),
        (1_000, 49_000)
    );
    assert_eq!(spiked.judge(), Judgement::Pass);

    let too_short = soak(&[(0, 1), (240, 2)], &[]);
    assert_eq!(too_short.rss_growth(), None);
}

#[test]
fn the_soak_record_keeps_the_rss_trend_and_the_judgement() {
    let text = soak(&STEADY, &[]).to_markdown();
    for expected in [
        "| 実行した時間 | 3600 秒 |",
        "| 60 秒より後のドロップアウト | 0 |",
        "起点 40000 / 終了 40500 / 最大 41000 KiB、残った増加 500 KiB、戻った増加 500 KiB",
        "| 判定 | 合格（クラッシュは別に確かめる） |",
        "| 0 | 1000 |",
        "| 300 | 40000 |",
        "| 1800 | 41000 |",
        "| 3600 | 40500 |",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    // 5 分ごとに 1 行。60 秒の読み取りは省く。
    assert!(!text.contains("| 60 | 30000 |"), "{text}");
}
