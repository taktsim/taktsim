//! The what-if's statistics against truth (ADR-0038 §14): B11, the paired interval
//! of a difference on the analytical cases, whose true differences are known in closed
//! form; B12, the share of replications that reach a target on a Poisson count; the
//! claim of §5 on a model against itself; and what pairing buys.
//!
//! Seeds are fixed by ADR-0038 §14 and never changed. A count outside its window is a
//! finding to report, never a reason to change a seed, a window or a model.
//!
//! B11 and B12 run thousands of experiments: in release, in the `statistics` job
//! (`ci/statistics-filter.sh`), never in the debug test jobs.
//!
//! For speed, B11 does not go through the store or `what_if`: it reproduces what
//! `run` and a paired `what_if` do (each design's pilot and MSER-5 warm-up, both sides
//! of a pair folded over one window, as a paired what-if chooses it), then calls
//! `paired_difference` and `verdict`. So it tests the statistics, not `what_if`'s
//! pairing or row selection; `tests/what_if.rs` tests those, and
//! `a_paired_what_if_uses_one_window` checks that `what_if` gives exactly the
//! differences of the same window.

mod support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use support::TempDir;
use taktsim_components::{Flow, Registry, RunOptions, standard};
use taktsim_model::{Format, Loader, Model, Override, parse_overrides};
use taktsim_run::{
    ModelSource, RunRequest, Store, StoredId, WhatIfDocument, WhatIfRequest, detect_warm_up,
    metrics_of_trace, parse_what_if_args, run, what_if,
};
use taktsim_stats::{
    ConfidenceLevel, DifferenceVerdict, Probability, clopper_pearson, paired_difference, verdict,
};
use taktsim_units::SimDuration;

/// The mean gap between arrivals of the analytical cases at ρ = 0.5, seconds.
const GAP: f64 = 10.0;
/// The arrival design's gap: λ from 0.1 to 0.08/s.
const SLOWER_GAP: f64 = 12.5;
/// Runs of each design of an experiment.
const RUNS: u64 = 10;
/// The pilot's runs, from the first seed + 2^52 (ADR-0030).
const PILOT: u64 = 10;
const PILOT_OFFSET: u64 = 1 << 52;

/// An analytical case of B11: its model file, its bottleneck and how the service
/// design speeds it up.
#[derive(Debug, Clone, Copy)]
struct Case {
    stem: &'static str,
    /// The station whose utilization is counted.
    bottleneck: &'static str,
    /// Servers at the bottleneck.
    servers: u32,
    /// The mean services of the stations in order, seconds; the bottleneck's is the
    /// one the service design multiplies by 0.8.
    services: &'static [f64],
    /// The index of the bottleneck in `services`.
    at: usize,
}

const MM1: Case = Case {
    stem: "mm1_rho50",
    bottleneck: "server",
    servers: 1,
    services: &[5.0],
    at: 0,
};
const MM3: Case = Case {
    stem: "mm3_rho50",
    bottleneck: "server",
    servers: 3,
    services: &[15.0],
    at: 0,
};
const TANDEM: Case = Case {
    stem: "tandem_rho50",
    bottleneck: "s2",
    servers: 1,
    services: &[4.0, 5.0, 3.0],
    at: 1,
};

/// L of an M/M/c queue with arrival rate `lambda` and mean service `service`.
fn mmc_wip(lambda: f64, service: f64, servers: u32) -> f64 {
    let a = lambda * service;
    let c = f64::from(servers);
    let rho = a / c;
    let mut sum = 0.0;
    let mut term = 1.0;
    for k in 0..servers {
        sum += term;
        term *= a / f64::from(k + 1);
    }
    // `term` is now a^c / c!.
    let p0 = 1.0 / (sum + term / (1.0 - rho));
    let queue = p0 * term * rho / ((1.0 - rho) * (1.0 - rho));
    queue + a
}

impl Case {
    /// Throughput, utilization of the bottleneck, WIP and lead time in steady state,
    /// with this gap and the bottleneck's service × `faster`.
    fn theory(self, gap: f64, faster: f64) -> [f64; 4] {
        let lambda = 1.0 / gap;
        let services: Vec<f64> = self
            .services
            .iter()
            .enumerate()
            .map(|(i, s)| if i == self.at { s * faster } else { *s })
            .collect();
        let wip: f64 = services
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let servers = if i == self.at { self.servers } else { 1 };
                mmc_wip(lambda, *s, servers)
            })
            .sum();
        let utilization = lambda * services[self.at] / f64::from(self.servers);
        [lambda, utilization, wip, wip / lambda]
    }

    /// The true differences other − base of the arrival design and the service design.
    fn differences(self) -> ([f64; 4], [f64; 4]) {
        let base = self.theory(GAP, 1.0);
        let arrival = self.theory(SLOWER_GAP, 1.0);
        let service = self.theory(GAP, 0.8);
        (
            std::array::from_fn(|j| arrival[j] - base[j]),
            std::array::from_fn(|j| service[j] - base[j]),
        )
    }

    /// The overrides of each design: none, the arrival design and the service design.
    fn designs(self) -> [Vec<String>; 3] {
        let service = self.services[self.at] * 0.8;
        [
            Vec::new(),
            vec![format!(
                "components.source.interarrival={{dist: exponential, mean: {SLOWER_GAP}s}}"
            )],
            vec![format!(
                "components.{}.cycle_time={{dist: exponential, mean: {service}s}}",
                self.bottleneck
            )],
        ]
    }
}

/// ADR-0038 §14's table, as written there: throughput, utilization, WIP and lead time
/// of the arrival pair, then of the service pair.
const TABLE: [(&str, [f64; 4], [f64; 4]); 3] = [
    (
        "mm1_rho50",
        [-0.02, -0.1, -1.0 / 3.0, -5.0 / 3.0],
        [0.0, -0.1, -1.0 / 3.0, -10.0 / 3.0],
    ),
    (
        "mm3_rho50",
        [-0.02, -0.1, -0.4427, -1.1920],
        [0.0, -0.1, -0.4427, -4.4272],
    ),
    (
        "tandem_rho50",
        [-0.02, -0.1, -0.6422, -2.7893],
        [0.0, -0.1, -1.0 / 3.0, -10.0 / 3.0],
    ),
];

#[test]
fn the_true_differences_match_the_table() {
    for (case, (stem, arrival, service)) in [MM1, MM3, TANDEM].iter().zip(TABLE) {
        assert_eq!(case.stem, stem);
        let (a, s) = case.differences();
        for j in 0..4 {
            // The table rounds to four decimals.
            assert!(
                (a[j] - arrival[j]).abs() < 6e-5,
                "{stem} arrival {j}: {}",
                a[j]
            );
            assert!(
                (s[j] - service[j]).abs() < 6e-5,
                "{stem} service {j}: {}",
                s[j]
            );
        }
    }
}

fn model_path(stem: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/models")
        .join(format!("{stem}.yaml"))
}

#[allow(clippy::unwrap_used)] // Test helper.
fn text_of(stem: &str) -> String {
    std::fs::read_to_string(model_path(stem)).unwrap()
}

/// `text` loaded with these overrides: the path `--set` takes (ADR-0038 §7).
#[allow(clippy::unwrap_used)] // Test helper.
fn load(registry: &Registry<Flow>, text: &str, sets: &[String]) -> Model {
    let overrides: Vec<Override> = parse_overrides(sets).unwrap();
    Loader::new(registry.catalog())
        .with_overrides(&overrides)
        .load_str(text, Format::Yaml)
        .unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn trace(registry: &Registry<Flow>, model: &Model, seed: u64) -> Vec<u8> {
    registry
        .prepare(model, RunOptions::new().seed(seed))
        .unwrap()
        .run_traced(Vec::new())
        .unwrap()
        .0
}

/// The value of the row of `name`, its `statistic=mean` row for a lead time.
#[allow(clippy::unwrap_used)] // Test helper.
fn value_of(metrics: &[taktsim_run::Metric], name: &str) -> f64 {
    let metric = metrics.iter().find(|m| m.name == name).unwrap();
    let value = metric
        .values
        .iter()
        .find(|v| {
            v.labels
                .as_ref()
                .is_none_or(|l| l.get("statistic").is_none_or(|s| s == "mean"))
        })
        .unwrap();
    value.value.as_f64().unwrap()
}

/// One design of an experiment, as `taktsim run --seed` runs a steady-state model: its
/// overrides, the warm-up MSER-5 finds on its pilot (ten runs from the first seed +
/// 2^52, not counted, ADR-0030), and the trace of each counted run, in seed order.
struct Design {
    sets: Vec<String>,
    horizon: SimDuration,
    warm_up: SimDuration,
    traces: Vec<Vec<u8>>,
}

#[allow(clippy::unwrap_used)] // Test helper.
fn design(registry: &Registry<Flow>, text: &str, sets: Vec<String>, seeds: &[u64]) -> Design {
    let model = load(registry, text, &sets);
    let pilot: Vec<Vec<u8>> = (0..PILOT)
        .map(|j| trace(registry, &model, seeds[0] + PILOT_OFFSET + j))
        .collect();
    let warm_up = detect_warm_up(registry, &model, pilot.iter().map(Vec::as_slice))
        .unwrap()
        .length;
    let traces = seeds
        .iter()
        .map(|&seed| trace(registry, &model, seed))
        .collect();
    Design {
        horizon: model.document().experiment().horizon(),
        sets,
        warm_up,
        traces,
    }
}

/// Per counted run of `design`, in seed order, over the window from `from` (a fixed
/// warm-up of that length gives the window the experiment folds): throughput, the
/// bottleneck's utilization, WIP and lead time.
#[allow(clippy::unwrap_used)] // Test helper.
fn over(
    registry: &Registry<Flow>,
    text: &str,
    design: &Design,
    bottleneck: &str,
    from: SimDuration,
) -> Vec<[f64; 4]> {
    let mut fixed_sets = design.sets.clone();
    fixed_sets.push(format!("experiment.warm_up={from}"));
    let fixed = load(registry, text, &fixed_sets);
    let utilization = format!("utilization({bottleneck})");
    design
        .traces
        .iter()
        .map(|bytes| {
            let (metrics, _) = metrics_of_trace(registry, &fixed, bytes.as_slice()).unwrap();
            [
                value_of(&metrics, "throughput(sink)"),
                value_of(&metrics, &utilization),
                value_of(&metrics, "wip()"),
                value_of(&metrics, "lead_time(sink)"),
            ]
        })
        .collect()
}

/// A pair of designs as a paired what-if compares them: both over one window, from
/// the later of their two warm-ups and no earlier than a tenth
/// of the horizon (ADR-0038 §3 as amended by PR #120; `a_paired_what_if_uses_one_window`
/// checks that `what_if` folds them so).
fn pair_over(
    registry: &Registry<Flow>,
    text: &str,
    (base, other): (&Design, &Design),
    bottleneck: &str,
) -> (Vec<[f64; 4]>, Vec<[f64; 4]>) {
    let tenth = SimDuration::from_nanos(base.horizon.min(other.horizon).as_nanos() / 10);
    let from = base.warm_up.max(other.warm_up).max(tenth);
    (
        over(registry, text, base, bottleneck, from),
        over(registry, text, other, bottleneck, from),
    )
}

/// What one experiment of B11 gives, per counted KPI of each pair: whether the 95 %
/// interval of the paired difference covers the true one; and the verdict on the
/// service pair's throughput, judged alone (k = 1).
struct Outcome {
    /// Throughput, utilization, WIP and lead time of the arrival pair.
    arrival: [bool; 4],
    /// The same of the service pair.
    service: [bool; 4],
    /// The service pair's throughput was called higher or lower.
    wrong_call: bool,
}

/// Whether the paired 95 % interval of `base` against `other` covers `truth`. A pair
/// that never varies has no interval: it covers only an exact truth.
#[allow(clippy::unwrap_used)] // Test helper.
fn covers(base: &[f64], other: &[f64], truth: f64) -> bool {
    let wrap = |v: &[f64]| v.iter().copied().map(Some).collect::<Vec<_>>();
    let d = paired_difference(&wrap(base), &wrap(other)).unwrap();
    match d.half_width(ConfidenceLevel::DEFAULT).unwrap() {
        Some(h) => (d.value().unwrap() - truth).abs() <= h,
        None => d.value() == Some(truth),
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn experiment(registry: &Registry<Flow>, case: Case, text: &str, seeds: &[u64]) -> Outcome {
    let [base, arrival, service] = case
        .designs()
        .map(|sets| design(registry, text, sets, seeds));
    let (base_a, arrival) = pair_over(registry, text, (&base, &arrival), case.bottleneck);
    let (base_s, service) = pair_over(registry, text, (&base, &service), case.bottleneck);
    let (true_arrival, true_service) = case.differences();
    let column = |rows: &[[f64; 4]], j: usize| rows.iter().map(|r| r[j]).collect::<Vec<f64>>();
    let arrival_covers =
        std::array::from_fn(|j| covers(&column(&base_a, j), &column(&arrival, j), true_arrival[j]));
    let service_covers =
        std::array::from_fn(|j| covers(&column(&base_s, j), &column(&service, j), true_service[j]));
    let wrap = |v: Vec<f64>| v.into_iter().map(Some).collect::<Vec<_>>();
    let throughput =
        paired_difference(&wrap(column(&base_s, 0)), &wrap(column(&service, 0))).unwrap();
    let judged = verdict(&throughput, 1, Probability::new(0.05).unwrap()).unwrap();
    Outcome {
        arrival: arrival_covers,
        service: service_covers,
        wrong_call: matches!(
            judged.verdict(),
            DifferenceVerdict::Higher | DifferenceVerdict::Lower
        ),
    }
}

/// B11 over `n` experiments per case (the short block's 334, 333, 333 when `split`),
/// each with seeds `first + 10·i + 1` to `+ 10`, `i` counted over the whole block.
#[allow(clippy::unwrap_used)] // Test helper.
fn b11(horizon: Option<&str>, first: u64, sizes: [u64; 3]) -> Vec<Vec<Outcome>> {
    let registry = standard().unwrap();
    let mut start = 0;
    [MM1, MM3, TANDEM]
        .iter()
        .zip(sizes)
        .map(|(case, size)| {
            let mut text = text_of(case.stem);
            if let Some(horizon) = horizon {
                text = text.replace("horizon: 50min", &format!("horizon: {horizon}"));
            }
            let range = start..start + size;
            start += size;
            range
                .into_par_iter()
                .map(|i| {
                    let seeds: Vec<u64> = (1..=RUNS).map(|j| first + 10 * i + j).collect();
                    experiment(&registry, *case, &text, &seeds)
                })
                .collect()
        })
        .collect()
}

/// A count of B11 and what it counts.
type Pick<'a> = (&'a str, &'a dyn Fn(&Outcome) -> bool);

fn count(outcomes: &[Outcome], pick: impl Fn(&Outcome) -> bool) -> usize {
    outcomes.iter().filter(|o| pick(o)).count()
}

/// The report of a block: per count, the whole and each case.
fn report(title: &str, each: &[Vec<Outcome>], counts: &[Pick<'_>]) -> String {
    let mut text = format!("{title}:");
    for (name, pick) in counts {
        let all: usize = each.iter().map(|c| count(c, pick)).sum();
        let total: usize = each.iter().map(Vec::len).sum();
        let _ = write!(
            text,
            "\n  {name}: {all} of {total} (mm1_rho50 {} of {}, mm3_rho50 {} of {}, tandem_rho50 {} of {})",
            count(&each[0], pick),
            each[0].len(),
            count(&each[1], pick),
            each[1].len(),
            count(&each[2], pick),
            each[2].len(),
        );
    }
    text
}

/// B11, short runs (ADR-0038 §14): 1,000 experiments, 334, 333 and 333 on the three
/// cases, each three designs of ten paired seeds, 30,000,000 + 10·i + 1 to + 10, at the
/// models' 50 min with the pilot warm-up. The throughput difference of the arrival pair
/// and the bottleneck's utilization difference of the service pair: each 95 % interval
/// covers the true difference in [930, 970] of 1,000, and in at least 90 % of each
/// case's. Wrong calls on the service pair's throughput (true difference 0, k = 1): at
/// most 70 of 1,000.
#[allow(clippy::print_stderr)] // Its report.
#[test]
fn b11_paired_coverage_on_the_analytical_cases() {
    let each = b11(None, 30_000_000, [334, 333, 333]);
    let throughput = |o: &Outcome| o.arrival[0];
    let utilization = |o: &Outcome| o.service[1];
    let wrong = |o: &Outcome| o.wrong_call;
    let text = report(
        "B11, short runs (covered of experiments)",
        &each,
        &[
            ("throughput, arrival pair", &throughput),
            ("utilization, service pair", &utilization),
            ("wrong calls, service pair's throughput", &wrong),
        ],
    );
    eprintln!("{text}");
    for (name, pick) in [
        ("throughput", &throughput as &dyn Fn(&Outcome) -> bool),
        ("utilization", &utilization),
    ] {
        let all: usize = each.iter().map(|c| count(c, pick)).sum();
        assert!((930..=970).contains(&all), "B11 {name}: {all}\n{text}");
        for case in &each {
            assert!(
                10 * count(case, pick) >= 9 * case.len(),
                "B11 {name}: a case below 90 %\n{text}"
            );
        }
    }
    let wrong_calls: usize = each.iter().map(|c| count(c, wrong)).sum();
    assert!(wrong_calls <= 70, "B11 wrong calls: {wrong_calls}\n{text}");
}

/// The measurement ADR-0038 §14 asks for beside the fixed block: the same design on
/// three more blocks, 31,000,000, 32,000,000 and 33,000,000 + 10·i + 1 to + 10, recorded
/// in the ADR as the estimate. Not in CI. Run with `cargo nextest run --release -p
/// taktsim-run --test what_if_coverage --run-ignored ignored-only -E
/// 'test(measure_b11_short_blocks)' --no-capture`.
#[allow(clippy::print_stderr)] // Its report.
#[test]
#[ignore = "the measurement of ADR-0038 §14; run by hand in release"]
fn measure_b11_short_blocks() {
    for first in [31_000_000, 32_000_000, 33_000_000] {
        let each = b11(None, first, [334, 333, 333]);
        let throughput = |o: &Outcome| o.arrival[0];
        let utilization = |o: &Outcome| o.service[1];
        let wrong = |o: &Outcome| o.wrong_call;
        eprintln!(
            "{}",
            report(
                &format!("B11 short, block {first}"),
                &each,
                &[
                    ("throughput, arrival pair", &throughput),
                    ("utilization, service pair", &utilization),
                    ("wrong calls, service pair's throughput", &wrong),
                ],
            )
        );
    }
}

/// The long estimate block on which PR #120 chose the pair's window (ADR-0038 §3 and
/// §14), beside the three short ones: the long block's design on seeds 34,000,000 +
/// 10·i + 1 to + 10, fixed before it was run. Not in CI. Run with `cargo nextest run
/// --release -p taktsim-run --test what_if_coverage --run-ignored ignored-only -E
/// 'test(measure_b11_long_block)' --no-capture`.
#[allow(clippy::print_stderr)] // Its report.
#[test]
#[ignore = "the measurement of ADR-0038 §14; run by hand in release"]
fn measure_b11_long_block() {
    let each = b11(Some("800min"), 34_000_000, [1_000, 1_000, 1_000]);
    let picks: [Pick<'_>; 7] = [
        ("throughput, arrival pair", &|o| o.arrival[0]),
        ("WIP, arrival pair", &|o| o.arrival[2]),
        ("lead time, arrival pair", &|o| o.arrival[3]),
        ("utilization, service pair", &|o| o.service[1]),
        ("WIP, service pair", &|o| o.service[2]),
        ("lead time, service pair", &|o| o.service[3]),
        ("wrong calls, service pair's throughput", &|o| o.wrong_call),
    ];
    eprintln!("{}", report("B11 long, block 34000000", &each, &picks));
}

/// B11, long runs, nightly (ADR-0038 §14): 1,000 experiments per case at 800 min, seeds
/// 40,000,000 + 10·i + 1 to + 10. Throughput, WIP and lead time of the arrival pair;
/// utilization, WIP and lead time of the service pair: each in [2,790, 2,910] of 3,000,
/// each case at least 90 %. Wrong calls on the service pair's throughput at most 185.
/// Run with `cargo nextest run --release -p taktsim-run --run-ignored ignored-only -E
/// 'test(b11_every_kpi_on_long_runs)'`.
#[allow(clippy::print_stderr)] // Its report.
#[test]
#[ignore = "nightly: B11 on long runs; about 25 to 50 minutes on the 4-vCPU runner"]
fn b11_every_kpi_on_long_runs() {
    let each = b11(Some("800min"), 40_000_000, [1_000, 1_000, 1_000]);
    let picks: [Pick<'_>; 6] = [
        ("throughput, arrival pair", &|o| o.arrival[0]),
        ("WIP, arrival pair", &|o| o.arrival[2]),
        ("lead time, arrival pair", &|o| o.arrival[3]),
        ("utilization, service pair", &|o| o.service[1]),
        ("WIP, service pair", &|o| o.service[2]),
        ("lead time, service pair", &|o| o.service[3]),
    ];
    let wrong = |o: &Outcome| o.wrong_call;
    let mut all_picks: Vec<Pick<'_>> = picks.to_vec();
    all_picks.push(("wrong calls, service pair's throughput", &wrong));
    let text = report(
        "B11, long runs, 800 min (covered of experiments)",
        &each,
        &all_picks,
    );
    eprintln!("{text}");
    for (name, pick) in picks {
        let all: usize = each.iter().map(|c| count(c, pick)).sum();
        assert!(
            (2_790..=2_910).contains(&all),
            "B11 long {name}: {all}\n{text}"
        );
        for case in &each {
            assert!(
                10 * count(case, pick) >= 9 * case.len(),
                "B11 long {name}: a case below 90 %\n{text}"
            );
        }
    }
    let wrong_calls: usize = each.iter().map(|c| count(c, wrong)).sum();
    assert!(
        wrong_calls <= 185,
        "B11 long wrong calls: {wrong_calls}\n{text}"
    );
}

/// B12 (ADR-0038 §14): `poisson_hour`, whose delivered count is Poisson with mean 60.
/// 1,000 experiments of 20 seeds, 50,000,000 + 100·i + 1 to + 20; the targets
/// `delivered(sink) >= 62 parts` (true share 0.415149) and `>= 70 parts` (0.111790).
/// Each target's Clopper–Pearson 95 % interval contains its true share in at least 930
/// of 1,000 (about 979 and 981 expected).
#[allow(clippy::unwrap_used, clippy::print_stderr)] // A test, and its report.
#[test]
fn b12_share_coverage_on_a_poisson_count() {
    let registry = standard().unwrap();
    let model = load(&registry, &text_of("poisson_hour"), &[]);
    let targets = [(62.0, 0.415_149), (70.0, 0.111_790)];
    let each: Vec<[bool; 2]> = (0..1_000_u64)
        .into_par_iter()
        .map(|i| {
            let counts: Vec<f64> = (1..=20)
                .map(|j| {
                    let bytes = trace(&registry, &model, 50_000_000 + 100 * i + j);
                    let (metrics, _) =
                        metrics_of_trace(&registry, &model, bytes.as_slice()).unwrap();
                    value_of(&metrics, "delivered(sink)")
                })
                .collect();
            targets.map(|(target, truth)| {
                let reached =
                    u32::try_from(counts.iter().filter(|c| **c >= target).count()).unwrap();
                let interval = clopper_pearson(reached, 20, ConfidenceLevel::DEFAULT).unwrap();
                interval.lower() <= truth && truth <= interval.upper()
            })
        })
        .collect();
    let covered = |k: usize| each.iter().filter(|e| e[k]).count();
    let text = format!(
        "B12: >= 62 parts covered in {} of 1000, >= 70 parts in {} of 1000",
        covered(0),
        covered(1)
    );
    eprintln!("{text}");
    assert!(covered(0) >= 930, "{text}");
    assert!(covered(1) >= 930, "{text}");
}

/// Runs `model` into `store` with these seeds and overrides, without traces where
/// allowed: the experiment's id.
#[allow(clippy::unwrap_used)] // Test helper.
fn stored(store: &Store, model: &str, seeds: &[u64], sets: &[&str], no_traces: bool) -> StoredId {
    let registry = standard().unwrap();
    let overrides = parse_overrides(sets).unwrap();
    let request = RunRequest {
        seeds,
        overrides: &overrides,
        no_traces,
        ..RunRequest::new()
    };
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &request,
        store,
    )
    .unwrap();
    StoredId::Experiment(response.result.experiment_id.unwrap())
}

#[allow(clippy::unwrap_used)] // Test helper.
fn compared(store: &Store, base: &StoredId, other: &StoredId, metrics: &[&str]) -> WhatIfDocument {
    let registry = standard().unwrap();
    let (metrics, targets) = parse_what_if_args(metrics, &[] as &[&str]).unwrap();
    what_if(
        &registry,
        store,
        &WhatIfRequest {
            base,
            other: Some(other),
            metrics: &metrics,
            targets: &targets,
        },
    )
    .unwrap()
    .result
}

/// The claim of §5 (ADR-0038 §14): `mm1` against itself with disjoint seeds, so
/// unpaired, every target row judged at once; 400 cases, base seeds from 60,000,000 +
/// 100·i + 1 to 60,000,000 + 100·i + 10, other from + 11 to + 20. At most 33 of 400
/// cases call any value higher or lower.
#[allow(clippy::print_stderr)] // Its report.
#[test]
fn a_model_against_itself_is_rarely_called_different() {
    let text = text_of("mm1");
    let dir = TempDir::new();
    let store = dir.store();
    let called: usize = (0..400_u64)
        .map(|i| {
            let first = 60_000_000 + 100 * i;
            let base_seeds: Vec<u64> = (1..=10).map(|j| first + j).collect();
            let other_seeds: Vec<u64> = (11..=20).map(|j| first + j).collect();
            let base = stored(&store, &text, &base_seeds, &[], true);
            let other = stored(&store, &text, &other_seeds, &[], true);
            let document = compared(&store, &base, &other, &[]);
            assert_eq!(
                document.pairing.as_ref().and_then(|p| p.reason.as_deref()),
                Some("no_common_seeds")
            );
            usize::from(document.counts.higher + document.counts.lower > 0)
        })
        .sum();
    eprintln!(
        "the claim of §5: {called} of 400 cases called a value of mm1 against itself different"
    );
    assert!(called <= 33, "{called} of 400");
}

/// The same id twice, and one model written two ways (the file and its normalized
/// form, one model hash, so one experiment): no change, and every value of no
/// significant difference because it does not vary.
#[test]
fn a_model_against_itself_gives_no_significant_difference() {
    let text = text_of("mm1");
    let dir = TempDir::new();
    let store = dir.store();
    let seeds: Vec<u64> = (1..=5).collect();
    let base = stored(&store, &text, &seeds, &[], true);
    let registry = standard().unwrap();
    let normalized = load(&registry, &text, &[]).normalized_json().to_pretty();
    let same = {
        let overrides = parse_overrides(&[] as &[&str]).unwrap();
        let request = RunRequest {
            seeds: &seeds,
            overrides: &overrides,
            no_traces: true,
            ..RunRequest::new()
        };
        let response = run(
            &registry,
            ModelSource::Text(&normalized, Format::Json),
            &request,
            &store,
        )
        .unwrap();
        StoredId::Experiment(response.result.experiment_id.unwrap())
    };
    assert_eq!(same, base);
    let document = compared(&store, &base, &same, &[]);
    assert_eq!(document.changes.as_deref().map(<[_]>::len), Some(0));
    assert_ne!(document.values, []);
    for value in &document.values {
        assert_eq!(
            value.verdict, "no_significant_difference",
            "{}",
            value.metric
        );
        assert_eq!(
            value.difference.accuracy[0]
                .reason
                .as_ref()
                .map(taktsim_run::NoIntervalReason::as_str),
            Some("no_variation_observed")
        );
    }
    assert_eq!(document.error_rate.judged, 0);
}

/// The 95 % half-widths of utilization, WIP and lead time of `mm1_rho50` against its
/// service design.
#[allow(clippy::unwrap_used)] // Test helper.
fn half_widths(document: &WhatIfDocument) -> [f64; 3] {
    ["utilization(server)", "wip()", "lead_time(sink)"].map(|name| {
        let value = document.values.iter().find(|v| v.metric == name).unwrap();
        value.difference.accuracy[0]
            .interval
            .as_ref()
            .unwrap()
            .half_width
    })
}

/// What pairing buys (ADR-0038 §14): `mm1_rho50` against its service design, paired on
/// seeds 70,000,001 to 70,000,020, against the same with the other's seeds 70,000,021 to
/// 70,000,040: the paired half-width of utilization, WIP and lead time is below the
/// unpaired one.
#[test]
fn the_paired_interval_is_narrower() {
    let text = text_of("mm1_rho50");
    let dir = TempDir::new();
    let store = dir.store();
    let first: Vec<u64> = (70_000_001..=70_000_020).collect();
    let second: Vec<u64> = (70_000_021..=70_000_040).collect();
    let service = ["components.server.cycle_time={dist: exponential, mean: 4s}"];
    let base = stored(&store, &text, &first, &[], false);
    let paired = stored(&store, &text, &first, &service, false);
    let unpaired = stored(&store, &text, &second, &service, false);
    let metrics = [
        "utilization(server)",
        "wip()",
        "lead_time(sink)[statistic=mean]",
    ];
    let with = half_widths(&compared(&store, &base, &paired, &metrics));
    let without = half_widths(&compared(&store, &base, &unpaired, &metrics));
    for j in 0..3 {
        assert!(
            with[j] < without[j],
            "{j}: paired {} against unpaired {}",
            with[j],
            without[j]
        );
    }
}

/// A renamed component shares no stream (ADR-0038 §3): `weld` renamed `press` in a
/// line is listed in `changes` and `streams.not_shared`, and the paired interval of the
/// throughput is wider than for the same change without the rename.
#[test]
fn a_renamed_component_shares_no_stream() {
    let line = "format: \"1.0\"\nmodel: {name: line, seed: 1}\n\
        experiment: {type: terminating, horizon: 8h}\n\
        components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}, \
        {id: buffer, type: Buffer, capacity: 5 parts}, \
        {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}, \
        {id: sink, type: Sink}]\nflow: [[source, buffer, weld, sink]]\n";
    let dir = TempDir::new();
    let store = dir.store();
    let seeds: Vec<u64> = (1..=20).collect();
    let bigger = ["components.buffer.capacity=10 parts"];
    let base = stored(&store, line, &seeds, &[], true);
    let same_names = stored(&store, line, &seeds, &bigger, true);
    let renamed = stored(
        &store,
        &line.replace("weld", "press"),
        &seeds,
        &bigger,
        true,
    );
    let metrics = ["throughput(sink)"];
    let kept = compared(&store, &base, &same_names, &metrics);
    let moved = compared(&store, &base, &renamed, &metrics);
    assert_eq!(
        moved.streams.not_shared,
        vec!["press".to_owned(), "weld".to_owned()]
    );
    assert!(
        moved
            .changes
            .as_ref()
            .unwrap()
            .iter()
            .any(|c| c.path == "components.press")
    );
    let width = |d: &WhatIfDocument| {
        d.values[0].difference.accuracy[0]
            .interval
            .as_ref()
            .unwrap()
            .half_width
    };
    assert!(
        width(&kept) < width(&moved),
        "{} against {}",
        width(&kept),
        width(&moved)
    );
}
