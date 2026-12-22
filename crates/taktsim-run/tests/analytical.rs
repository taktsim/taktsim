//! The analytical reference suite (ADR-0027; acceptance criteria A1 and A2): M/M/1,
//! M/M/3 and a 3-station serial line in steady state, each against its closed form.
//!
//! **A1.** Each case of the table runs as a steady-state experiment: MSER-5 on the
//! mean WIP of its pilot, ten runs it does not count, finds the warm-up, and every
//! run's KPIs leave it out (ADR-0026, ADR-0030). Throughput, WIP, lead time and utilization are compared with
//! theory: theory must lie inside the interval over the runs at level 1 − 0.05/k,
//! where k = [`K`] counts every comparison of the suite (Bonferroni, ADR-0007). The
//! same intervals must reject wrong theories that a broken engine would give, and
//! must be narrow enough to do so.
//!
//! **A2.** 1,000 experiments of ten runs each on the three cases at ρ = 0.5: the 95 %
//! interval of the throughput covers theory in 930 to 970 of them (ADR-0007,
//! ADR-0025 §7). WIP, lead time and utilization are held to a floor of 900: on these
//! short runs their pooled coverage was 94.4 % (utilization), 93.4 % (WIP) and 92.2 %
//! (lead time) with the warm-up found on the counted runs, the finding of ADR-0027 §6,
//! and is measured again with the pilot in ADR-0030.
//!
//! The models, seeds, counts and windows are fixed in ADR-0027 and never change. A
//! result outside its window is a finding to report, not a reason to change a seed.
//! The runs go through `prepare`, `run_traced` to memory, `detect_warm_up` and the
//! fold (`metrics_of_trace` with the warm-up found), so no store directories are
//! created; `the_store_path_gives_the_same_numbers` requires the store path to agree.

mod support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use rstest::rstest;
use support::TempDir;
use taktsim_components::{Flow, Registry, RunOptions, standard};
use taktsim_model::{Format, Loader, Model};
use taktsim_run::{
    Accuracy, AccuracyKind, AccuracyPlan, Metric, ModelSource, RunRequest, detect_warm_up,
    metrics_of_trace, run,
};
use taktsim_stats::{ConfidenceInterval, ConfidenceLevel};
use taktsim_units::SimDuration;

/// The mean gap between arrivals in every case, s: λ = 0.1 items/s.
const GAP: f64 = 10.0;
/// Comparisons in the suite: four per M/M/1 and M/M/3 case (throughput, WIP, lead
/// time, utilization), six per serial line (one utilization per station).
const K: u32 = 46;
/// Runs of the pilot that finds an experiment's warm-up (ADR-0026 §3, ADR-0030).
const PILOT: usize = 10;
/// How far a pilot's seeds lie from the experiment's first seed: 2^52 (ADR-0030).
const PILOT_OFFSET: u64 = 1 << 52;
/// The widest half-width allowed, as a share of theory: WIP and lead time.
const WIDEST_QUEUE: f64 = 0.20;
/// The same for throughput and utilization.
const WIDEST_RATE: f64 = 0.05;

/// A line of the suite.
#[derive(Debug, Clone, Copy)]
enum Line {
    /// `servers` exponential servers of mean `service` s sharing one queue, as one
    /// machine of that capacity, or as a pool of single machines when `pool`.
    Queue {
        servers: u32,
        service: f64,
        pool: bool,
    },
    /// Three exponential stations in series of these means, s, with a buffer before
    /// each that never fills.
    Tandem([f64; 3]),
}

/// M/M/c: the mean number in the system (Erlang C), for offered load `a` = λ·s.
fn erlang_c_wip(servers: u32, a: f64) -> f64 {
    let c = f64::from(servers);
    let rho = a / c;
    let mut term = 1.0; // aⁿ/n!
    let mut below = 0.0; // Σ_{n<c} aⁿ/n!
    for n in 0..servers {
        below += term;
        term *= a / f64::from(n + 1);
    }
    // `term` is now a^c/c!.
    let p0 = 1.0 / (below + term / (1.0 - rho));
    let queue = p0 * term * rho / ((1.0 - rho) * (1.0 - rho));
    queue + a
}

impl Line {
    /// The utilization of each station: one value, or one per station of the line,
    /// with every service `slower` times its mean.
    fn utilizations(self, slower: f64) -> Vec<f64> {
        match self {
            Self::Queue {
                servers, service, ..
            } => vec![service * slower / GAP / f64::from(servers)],
            Self::Tandem(means) => means.iter().map(|s| s * slower / GAP).collect(),
        }
    }

    /// The mean number in the system, with every service `slower` times its mean.
    fn wip(self, slower: f64) -> f64 {
        match self {
            Self::Queue {
                servers, service, ..
            } => erlang_c_wip(servers, service * slower / GAP),
            Self::Tandem(_) => self
                .utilizations(slower)
                .iter()
                .map(|rho| rho / (1.0 - rho))
                .sum(),
        }
    }

    /// Closed-form values, one per comparison, in the order of [`Line::names`].
    fn theory(self, slower: f64) -> Vec<f64> {
        let wip = self.wip(slower);
        let mut values = vec![1.0 / GAP, wip, wip * GAP];
        values.extend(self.utilizations(slower));
        values
    }

    /// What each comparison reads.
    fn names(self) -> Vec<String> {
        let mut names = vec![
            "throughput(sink)".to_owned(),
            "wip()".to_owned(),
            "lead_time(sink) mean".to_owned(),
        ];
        match self {
            Self::Queue { pool: false, .. } => names.push("utilization(server)".to_owned()),
            Self::Queue { pool: true, .. } => {
                names.push("utilization(m1, m2, m3) mean".to_owned());
            }
            Self::Tandem(_) => {
                names.extend(["s1", "s2", "s3"].map(|s| format!("utilization({s})")));
            }
        }
        names
    }

    /// The component lines its model file must have, so the file is this line.
    fn components(self) -> Vec<String> {
        let exponential = |mean: f64| format!("{{dist: exponential, mean: {mean}s}}");
        let mut lines = vec![format!(
            "- {{id: source, type: Source, interarrival: {}}}",
            exponential(GAP)
        )];
        match self {
            Self::Queue {
                servers: 1,
                service,
                pool: false,
            } => lines.push(format!(
                "- {{id: server, type: Machine, cycle_time: {}}}",
                exponential(service)
            )),
            Self::Queue {
                servers,
                service,
                pool: false,
            } => lines.push(format!(
                "- {{id: server, type: Machine, capacity: {servers} parts, cycle_time: {}}}",
                exponential(service)
            )),
            Self::Queue {
                servers,
                service,
                pool: true,
            } => {
                for i in 1..=servers {
                    lines.push(format!(
                        "- {{id: m{i}, type: Machine, cycle_time: {}}}",
                        exponential(service)
                    ));
                }
            }
            Self::Tandem(means) => {
                for (i, mean) in means.iter().enumerate() {
                    lines.push(format!(
                        "- {{id: s{}, type: Machine, cycle_time: {}}}",
                        i + 1,
                        exponential(*mean)
                    ));
                }
            }
        }
        lines
    }
}

/// A case of the suite: its model file, the line it states, its runs and the first
/// of its seeds.
#[derive(Debug, Clone, Copy)]
struct Case {
    stem: &'static str,
    line: Line,
    runs: u64,
    first_seed: u64,
}

const fn queue(stem: &'static str, servers: u32, service: f64, runs: u64, c: u64) -> Case {
    Case {
        stem,
        line: Line::Queue {
            servers,
            service,
            pool: false,
        },
        runs,
        first_seed: 1000 * c + 1,
    }
}

const MM1_RHO50: Case = queue("mm1_rho50", 1, 5.0, 100, 1);
const MM1_RHO80: Case = queue("mm1_rho80", 1, 8.0, 30, 2);
const MM1_RHO90: Case = queue("mm1_rho90", 1, 9.0, 20, 3);
const MM3_RHO50: Case = queue("mm3_rho50", 3, 15.0, 100, 4);
const MM3_RHO80: Case = queue("mm3_rho80", 3, 24.0, 30, 5);
const MM3_RHO90: Case = queue("mm3_rho90", 3, 27.0, 20, 6);
const MM3_POOL_RHO80: Case = Case {
    stem: "mm3_pool_rho80",
    line: Line::Queue {
        servers: 3,
        service: 24.0,
        pool: true,
    },
    runs: 30,
    first_seed: 7001,
};
const TANDEM_RHO50: Case = Case {
    stem: "tandem_rho50",
    line: Line::Tandem([4.0, 5.0, 3.0]),
    runs: 100,
    first_seed: 8001,
};
const TANDEM_RHO80: Case = Case {
    stem: "tandem_rho80",
    line: Line::Tandem([6.0, 8.0, 7.0]),
    runs: 30,
    first_seed: 9001,
};
const TANDEM_RHO90: Case = Case {
    stem: "tandem_rho90",
    line: Line::Tandem([7.0, 9.0, 8.0]),
    runs: 20,
    first_seed: 10_001,
};

/// Every case, in the order of the table below.
const SUITE: [Case; 10] = [
    MM1_RHO50,
    MM1_RHO80,
    MM1_RHO90,
    MM3_RHO50,
    MM3_RHO80,
    MM3_RHO90,
    MM3_POOL_RHO80,
    TANDEM_RHO50,
    TANDEM_RHO80,
    TANDEM_RHO90,
];

fn model_path(stem: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/models")
        .join(format!("{stem}.yaml"))
}

#[allow(clippy::unwrap_used)] // Test helper.
fn text_of(stem: &str) -> String {
    std::fs::read_to_string(model_path(stem)).unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn load(registry: &Registry<Flow>, text: &str) -> Model {
    Loader::new(registry.catalog())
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

#[allow(clippy::unwrap_used)] // Test helper.
fn first_value(metrics: &[Metric], name: &str) -> f64 {
    let metric = metrics.iter().find(|m| m.name == name).unwrap();
    metric.values[0].value.as_f64().unwrap()
}

/// The values a run gives for each comparison of `line`, from its metrics.
#[allow(clippy::unwrap_used)] // Test helper.
fn row(line: Line, metrics: &[Metric]) -> Vec<f64> {
    let lead_time = metrics
        .iter()
        .find(|m| m.name == "lead_time(sink)")
        .unwrap()
        .values
        .iter()
        .find(|v| {
            v.labels
                .as_ref()
                .is_some_and(|l| l.get("statistic").is_some_and(|s| s == "mean"))
        })
        .unwrap()
        .value
        .as_f64()
        .unwrap();
    let mut values = vec![
        first_value(metrics, "throughput(sink)"),
        first_value(metrics, "wip()"),
        lead_time,
    ];
    match line {
        Line::Queue { pool: false, .. } => values.push(first_value(metrics, "utilization(server)")),
        Line::Queue { pool: true, .. } => {
            let sum: f64 = ["m1", "m2", "m3"]
                .iter()
                .map(|m| first_value(metrics, &format!("utilization({m})")))
                .sum();
            values.push(sum / 3.0);
        }
        Line::Tandem(_) => {
            for s in ["s1", "s2", "s3"] {
                values.push(first_value(metrics, &format!("utilization({s})")));
            }
        }
    }
    values
}

/// Where an experiment's warm-up comes from.
#[derive(Debug, Clone, Copy)]
enum Rule<'a> {
    /// MSER-5 on the mean WIP of its pilot, the ten runs with seeds from its first seed
    /// + 2^52, which it does not count: what taktsim does (ADR-0030).
    Detect,
    /// MSER-5 on the mean WIP of its own first ten runs, which it counts: what taktsim
    /// did before ADR-0030 (ADR-0026 §3), a measurement only (ADR-0027 §6).
    DetectOnCounted,
    /// MSER-5 on the mean WIP of runs with these seeds, which are not counted: a
    /// measurement only (ADR-0027 §6).
    DetectOn(&'a [u64]),
    /// A length fixed in advance: a measurement only (ADR-0027 §6).
    Fixed(SimDuration),
}

/// The pilot of an experiment over the sorted `seeds` (ADR-0030): the ten seeds from
/// the first + 2^52, skipping any the experiment counts. No seed of these tests is
/// near 2^52, so nothing is skipped here; the library's own test covers skipping.
fn pilot_seeds(seeds: &[u64]) -> Vec<u64> {
    let first = seeds[0] + PILOT_OFFSET;
    (first..)
        .filter(|seed| !seeds.contains(seed))
        .take(PILOT)
        .collect()
}

/// A steady-state experiment over `seeds`, as `taktsim run --seed` runs one with
/// [`Rule::Detect`]: MSER-5 on the mean WIP of the experiment's pilot, ten runs it
/// does not count, then every counted run's KPIs from that warm-up on. The warm-up,
/// and one row per counted run in seed order.
#[allow(clippy::unwrap_used)] // Test helper.
fn experiment(
    registry: &Registry<Flow>,
    text: &str,
    line: Line,
    seeds: &[u64],
    rule: Rule<'_>,
) -> (SimDuration, Vec<Vec<f64>>) {
    let model = load(registry, text);
    // The counted runs MSER-5 reads under the rule before ADR-0030, kept to fold below.
    let pilot: Vec<Vec<u8>> = match rule {
        Rule::DetectOnCounted => seeds[..PILOT.min(seeds.len())]
            .par_iter()
            .map(|&seed| trace(registry, &model, seed))
            .collect(),
        Rule::Detect | Rule::DetectOn(_) | Rule::Fixed(_) => Vec::new(),
    };
    let detect_on = |others: &[u64]| {
        let traces: Vec<Vec<u8>> = others
            .par_iter()
            .map(|&seed| trace(registry, &model, seed))
            .collect();
        detect_warm_up(registry, &model, traces.iter().map(Vec::as_slice))
            .unwrap()
            .length
    };
    let warm_up = match rule {
        Rule::Detect => detect_on(&pilot_seeds(seeds)),
        Rule::DetectOnCounted => {
            detect_warm_up(registry, &model, pilot.iter().map(Vec::as_slice))
                .unwrap()
                .length
        }
        Rule::DetectOn(others) => detect_on(others),
        Rule::Fixed(length) => length,
    };
    // The experiment folds every run from the warm-up it found: a fixed warm-up of
    // that length gives the same windows.
    let fixed = text.replace("warm_up: {detect: mser5}", &format!("warm_up: {warm_up}"));
    assert_ne!(fixed, text, "a model of the suite detects its warm-up");
    let fixed = load(registry, &fixed);
    let rows = seeds
        .par_iter()
        .enumerate()
        .map(|(i, &seed)| {
            let owned;
            let bytes = if let Some(trace) = pilot.get(i) {
                trace
            } else {
                owned = trace(registry, &model, seed);
                &owned
            };
            let (metrics, _) = metrics_of_trace(registry, &fixed, bytes.as_slice()).unwrap();
            row(line, &metrics)
        })
        .collect();
    (warm_up, rows)
}

/// The values of comparison `j` over the runs.
fn column(rows: &[Vec<f64>], j: usize) -> Vec<f64> {
    rows.iter().map(|r| r[j]).collect()
}

/// A1, one case: theory inside every interval at level 1 − 0.05/k; every interval
/// narrow enough; and the wrong theories a broken engine would give rejected.
#[allow(clippy::unwrap_used, clippy::print_stderr)] // A test, and its report.
#[rstest]
#[case::mm1_rho50(MM1_RHO50)]
#[case::mm1_rho80(MM1_RHO80)]
#[case::mm1_rho90(MM1_RHO90)]
#[case::mm3_rho50(MM3_RHO50)]
#[case::mm3_rho80(MM3_RHO80)]
#[case::mm3_rho90(MM3_RHO90)]
#[case::mm3_pool_rho80(MM3_POOL_RHO80)]
#[case::tandem_rho50(TANDEM_RHO50)]
#[case::tandem_rho80(TANDEM_RHO80)]
#[case::tandem_rho90(TANDEM_RHO90)]
fn a1_theory_lies_in_the_simulated_interval(#[case] case: Case) {
    assert!(
        SUITE.iter().any(|c| c.stem == case.stem),
        "{} is in SUITE, which fixes k",
        case.stem
    );
    let text = text_of(case.stem);
    for component in case.line.components() {
        assert!(text.contains(&component), "{}: {component}", case.stem);
    }
    let registry = standard().unwrap();
    let seeds: Vec<u64> = (case.first_seed..case.first_seed + case.runs).collect();
    let (warm_up, rows) = experiment(&registry, &text, case.line, &seeds, Rule::Detect);
    let level = ConfidenceLevel::DEFAULT.bonferroni(K).unwrap();
    let theory = case.line.theory(1.0);
    let intervals: Vec<ConfidenceInterval> = (0..theory.len())
        .map(|j| ConfidenceInterval::from_values(&column(&rows, j), level).unwrap())
        .collect();

    let mut report = format!(
        "A1 {}: {} runs, seeds {}..={}, warm-up {warm_up}",
        case.stem,
        case.runs,
        seeds[0],
        seeds[seeds.len() - 1]
    );
    for ((name, ci), value) in case.line.names().iter().zip(&intervals).zip(&theory) {
        write!(
            report,
            "\n  {name}: {:.6} ± {:.6} ({:.2} %), theory {value:.6}",
            ci.mean(),
            ci.half_width(),
            100.0 * ci.half_width() / value
        )
        .unwrap();
    }
    eprintln!("{report}");

    for ((name, ci), value) in case.line.names().iter().zip(&intervals).zip(&theory) {
        assert!(
            ci.contains(*value),
            "{}: {name} misses theory\n{report}",
            case.stem
        );
        let widest = if name.starts_with("throughput") || name.starts_with("utilization") {
            WIDEST_RATE
        } else {
            WIDEST_QUEUE
        };
        assert!(
            ci.half_width() <= widest * value,
            "{}: {name} too wide to tell\n{report}",
            case.stem
        );
    }

    // Every service 10 % slower, as an engine that drew long would run: rejected.
    let slower = case.line.theory(1.1);
    assert!(
        intervals
            .iter()
            .zip(&slower)
            .any(|(ci, v)| !ci.contains(*v)),
        "{}: services 10 % slower not told apart\n{report}",
        case.stem
    );
    // A WIP each wrong model would give: rejected.
    let wip = &intervals[1];
    let wrong = match case.line {
        // Constant service times (M/D/1, Pollaczek-Khinchine): the draw matters.
        Line::Queue { servers: 1, .. } => {
            let rho = case.line.utilizations(1.0)[0];
            rho + rho * rho / (2.0 * (1.0 - rho))
        }
        // Three queues of their own, each fed a third of the parts: the queue is shared.
        Line::Queue { servers, .. } => {
            let rho = case.line.utilizations(1.0)[0];
            f64::from(servers) * rho / (1.0 - rho)
        }
        // Only the bottleneck: every station holds work.
        Line::Tandem(_) => {
            let rho = case.line.utilizations(1.0)[1];
            rho / (1.0 - rho)
        }
    };
    assert!(
        !wip.contains(wrong),
        "{}: WIP of a wrong model, {wrong}, not told apart\n{report}",
        case.stem
    );
}

/// k is the count of comparisons over every case.
#[test]
fn k_counts_every_comparison_of_the_suite() {
    let count: usize = SUITE.iter().map(|c| c.line.names().len()).sum();
    assert_eq!(count, K as usize);
    for case in &SUITE {
        assert_eq!(case.line.names().len(), case.line.theory(1.0).len());
    }
    // The seed blocks do not overlap.
    for (i, a) in SUITE.iter().enumerate() {
        for b in &SUITE[i + 1..] {
            assert!(
                a.first_seed + a.runs <= b.first_seed,
                "{} {}",
                a.stem,
                b.stem
            );
        }
    }
}

/// The closed forms against values worked out by hand in the model files.
#[test]
fn the_closed_forms_give_the_values_the_models_state() {
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b.abs();
    assert!(close(MM1_RHO50.line.wip(1.0), 1.0));
    assert!(close(MM1_RHO80.line.wip(1.0), 4.0));
    assert!(close(MM1_RHO90.line.wip(1.0), 9.0));
    assert!(close(MM3_RHO50.line.wip(1.0), 33.0 / 19.0));
    assert!(close(MM3_RHO80.line.wip(1.0), 444.0 / 89.0));
    assert!(close(MM3_RHO90.line.wip(1.0), 8073.0 / 803.0));
    assert!(close(MM3_POOL_RHO80.line.wip(1.0), 444.0 / 89.0));
    assert!(close(TANDEM_RHO50.line.wip(1.0), 44.0 / 21.0));
    assert!(close(TANDEM_RHO80.line.wip(1.0), 47.0 / 6.0));
    assert!(close(TANDEM_RHO90.line.wip(1.0), 46.0 / 3.0));
    // M/M/c with one server is M/M/1.
    assert!(close(erlang_c_wip(1, 0.8), 4.0));
}

/// Experiments of A2.
const A2_EXPERIMENTS: u64 = 1_000;
/// Runs per experiment of A2: fixed n, the pilot of every one.
const A2_RUNS: u64 = 10;
/// The KPIs whose coverage is counted: the first four comparisons of every case.
const COUNTED: [&str; 4] = [
    "throughput",
    "WIP",
    "lead time",
    "utilization (first station)",
];

/// The 95 % interval over the runs, as a result document states it.
#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn interval95(values: &[f64]) -> (f64, f64) {
    let values: Vec<Option<f64>> = values.iter().copied().map(Some).collect();
    let row = Accuracy::from_replications(&values, &AccuracyPlan::fixed())
        .unwrap()
        .unwrap();
    match &row.accuracy[0].kind {
        AccuracyKind::Sampling(interval) => (interval.mean, interval.half_width),
        other @ (AccuracyKind::Binomial { .. }
        | AccuracyKind::None { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. }) => panic!("no interval: {other:?}"),
    }
}

/// `text` with another horizon.
#[allow(clippy::unwrap_used)] // Test helper.
fn with_horizon(text: &str, horizon: &str) -> String {
    let from = text.find("horizon: ").unwrap() + "horizon: ".len();
    let to = from + text[from..].find(',').unwrap();
    format!("{}{horizon}{}", &text[..from], &text[to..])
}

/// For experiments `range` of `case` (with this model text), each of ten runs with
/// seeds `first + 10·i + 1` to `first + 10·i + 10`: whether the 95 % interval of each
/// counted KPI covers theory. With `other` and [`Rule::DetectOnCounted`], the warm-up
/// is detected on ten more runs from `other + 10·i + 1`, which are not counted.
#[allow(clippy::unwrap_used)] // Test helper.
fn coverage(
    registry: &Registry<Flow>,
    case: Case,
    text: &str,
    range: std::ops::Range<u64>,
    first: u64,
    rule: Rule<'_>,
    other: Option<u64>,
) -> Vec<[bool; 4]> {
    let theory = case.line.theory(1.0);
    range
        .into_par_iter()
        .map(|i| {
            let seeds: Vec<u64> = (1..=A2_RUNS).map(|j| first + 10 * i + j).collect();
            let others: Vec<u64> = other
                .map(|o| (1..=A2_RUNS).map(|j| o + 10 * i + j).collect())
                .unwrap_or_default();
            let rule = match (rule, other) {
                (Rule::DetectOnCounted, Some(_)) => Rule::DetectOn(&others),
                (rule, _) => rule,
            };
            let (_, rows) = experiment(registry, text, case.line, &seeds, rule);
            let mut each = [false; 4];
            for (j, slot) in each.iter_mut().enumerate() {
                let (mean, half_width) = interval95(&column(&rows, j));
                *slot = (mean - theory[j]).abs() <= half_width;
            }
            each
        })
        .collect()
}

/// How many experiments' intervals of KPI `j` cover theory.
fn covered(each: &[[bool; 4]], j: usize) -> usize {
    each.iter().filter(|e| e[j]).count()
}

/// A2 on the analytical cases (ADR-0027 §6): 1,000 steady-state experiments of ten
/// runs, as taktsim runs them (MSER-5 on their pilot, ten more runs they do not count,
/// ADR-0030), a third each on
/// `mm1_rho50` (334), `mm3_rho50` (333) and `tandem_rho50` (333); experiment `i`
/// with seeds 1,000,000 + 10·i + 1 to 1,000,000 + 10·i + 10. The 95 % interval of
/// the throughput, the KPI of A2 since M8 (ADR-0025 §7), covers theory in
/// [930, 970] of them, and in at least 90 % of each case's. WIP, lead time and
/// utilization are counted too and held to a floor of 900, which says that coverage
/// must not collapse; a count above it is no A2 claim (ADR-0027 §6: pooled over
/// 6,000 experiments, lead time covered about 92 % with the warm-up found on the
/// counted runs, about 93 % with the pilot, ADR-0030, so a block can fall near the
/// floor; the seeds are fixed, so a count under it means the code changed).
#[allow(clippy::unwrap_used, clippy::print_stderr)] // A test, and its report.
#[test]
fn a2_coverage_on_the_analytical_cases() {
    let registry = standard().unwrap();
    let blocks = [
        (MM1_RHO50, 0..334),
        (MM3_RHO50, 334..667),
        (TANDEM_RHO50, 667..A2_EXPERIMENTS),
    ];
    let each: Vec<Vec<[bool; 4]>> = blocks
        .iter()
        .map(|(case, range)| {
            let text = text_of(case.stem);
            coverage(
                &registry,
                *case,
                &text,
                range.clone(),
                1_000_000,
                Rule::Detect,
                None,
            )
        })
        .collect();
    let all: Vec<[bool; 4]> = each.concat();
    assert_eq!(all.len(), 1_000);
    let mut report = String::from("A2 on the analytical cases (covered of experiments):");
    for (j, name) in COUNTED.iter().enumerate() {
        write!(
            report,
            "\n  {name}: {} of {A2_EXPERIMENTS} (mm1_rho50 {} of 334, mm3_rho50 {} of 333, tandem_rho50 {} of 333)",
            covered(&all, j),
            covered(&each[0], j),
            covered(&each[1], j),
            covered(&each[2], j),
        )
        .unwrap();
    }
    eprintln!("{report}");
    let throughput = covered(&all, 0);
    assert!(
        (930..=970).contains(&throughput),
        "A2 coverage of throughput: {throughput}\n{report}"
    );
    for block in &each {
        assert!(
            10 * covered(block, 0) >= 9 * block.len(),
            "a case below 90 %\n{report}"
        );
    }
    for (j, name) in COUNTED.iter().enumerate().skip(1) {
        assert!(covered(&all, j) >= 900, "{name}\n{report}");
    }
}

/// The measurements of ADR-0027 §6, which separate the causes of the finding: on
/// each case at ρ = 0.5, 2,000 experiments of ten runs with seeds 5,000,000 +
/// 10·i + 1 to + 10, for each horizon, with the warm-up found by MSER-5 on the
/// counted runs (as taktsim did before ADR-0030), on ten other runs from 9,000,000 +
/// 10·i + 1, or
/// fixed at a tenth of the horizon (or 0 s); and every case at 800 min with
/// MSER-5, the long runs of ADR-0027 question 1 (d). Not in CI: minutes even in release.
/// Run with `cargo test --release -p taktsim-run --test analytical -- --ignored`.
#[allow(clippy::unwrap_used, clippy::print_stderr)] // A measurement, and its report.
#[test]
#[ignore = "the measurement of ADR-0027 §6; minutes in release, run by hand"]
fn measure_what_lowers_steady_state_coverage() {
    let registry = standard().unwrap();
    let minutes = |m: u64| SimDuration::from_nanos(m * 60_000_000_000);
    let mut grid: Vec<(Case, &str, &str)> = Vec::new();
    for case in [MM1_RHO50, MM3_RHO50, TANDEM_RHO50] {
        for horizon in ["50min", "100min"] {
            for rule in ["mser5", "mser5-other", "tenth"] {
                grid.push((case, horizon, rule));
            }
        }
    }
    for horizon in ["200min", "800min"] {
        for rule in ["mser5", "tenth"] {
            grid.push((MM1_RHO50, horizon, rule));
        }
    }
    grid.push((MM1_RHO50, "50min", "0s"));
    for case in [MM3_RHO50, TANDEM_RHO50] {
        grid.push((case, "800min", "mser5"));
    }
    for (case, horizon, rule) in grid {
        let text = with_horizon(&text_of(case.stem), horizon);
        let tenth = minutes(horizon.trim_end_matches("min").parse::<u64>().unwrap() / 10);
        let (rule_of, other) = match rule {
            "mser5" => (Rule::DetectOnCounted, None),
            "mser5-other" => (Rule::DetectOnCounted, Some(9_000_000)),
            "tenth" => (Rule::Fixed(tenth), None),
            _ => (Rule::Fixed(SimDuration::ZERO), None),
        };
        let each = coverage(&registry, case, &text, 0..2_000, 5_000_000, rule_of, other);
        eprintln!(
            "{} {horizon} {rule}: covered of 2000: throughput {}, WIP {}, lead time {}, utilization {}",
            case.stem,
            covered(&each, 0),
            covered(&each, 1),
            covered(&each, 2),
            covered(&each, 3)
        );
    }
}

/// The measurement of ADR-0030: the gain from detecting the warm-up on runs that are
/// not counted, with taktsim's rule (the pilot, seeds from the first + 2^52), on the
/// counted seeds of ADR-0027 §6's measurement (2,000 experiments a case, seeds
/// 5,000,000 + 10·i + 1 to + 10), so each row pairs with that measurement's row for
/// MSER-5 on the counted runs. Seeds apart from every test's (A1 below 10,100; A2
/// from 1,000,001; the long-run check from 20,000,001). Not in CI: minutes in release.
/// Run with `cargo test --release -p taktsim-run --test analytical --
/// --ignored measure_warm_up_on_uncounted_runs`.
#[allow(clippy::unwrap_used, clippy::print_stderr)] // A measurement, and its report.
#[test]
#[ignore = "the measurement of ADR-0030; minutes in release, run by hand"]
fn measure_warm_up_on_uncounted_runs() {
    let registry = standard().unwrap();
    for horizon in ["50min", "100min"] {
        for case in [MM1_RHO50, MM3_RHO50, TANDEM_RHO50] {
            let text = with_horizon(&text_of(case.stem), horizon);
            let each = coverage(
                &registry,
                case,
                &text,
                0..2_000,
                5_000_000,
                Rule::Detect,
                None,
            );
            eprintln!(
                "{} {horizon} mser5-pilot: covered of 2000: throughput {}, WIP {}, lead time {}, utilization {}",
                case.stem,
                covered(&each, 0),
                covered(&each, 1),
                covered(&each, 2),
                covered(&each, 3)
            );
        }
    }
}

/// Experiments per case of the long-run A2 check.
const LONG_RUN_EXPERIMENTS: u64 = 1_000;
/// The first seed block of the long-run A2 check: apart from every other test's seeds
/// (A1 below 10,100; A2 from 1,000,001 to 1,010,000; the measurement from 5,000,001
/// to 5,020,000 and 9,000,001 to 9,020,000).
const LONG_RUN_FIRST: u64 = 20_000_000;

/// A2 for every KPI on long runs (ADR-0027 question 1, option (d), the owner's
/// answer of 2026-12-05), checked by the nightly workflow, not on every pull request.
///
/// 1,000 steady-state experiments of ten runs of 800 min on each of `mm1_rho50`,
/// `mm3_rho50` and `tandem_rho50` (3,000 in all), with taktsim's own warm-up rule
/// (MSER-5 on the pilot, ADR-0030); experiment `i` (0 to 999 on `mm1_rho50`,
/// 1,000 to 1,999 on `mm3_rho50`, 2,000 to 2,999 on `tandem_rho50`) with seeds
/// 20,000,000 + 10·i + 1 to + 10. The 95 % interval of every counted KPI
/// (throughput, WIP, lead time, utilization of the first station) covers theory in
/// [93 %, 97 %] of the 3,000 (2,790 to 2,910), and in at least 90 % of each case's.
/// Since ADR-0030 taktsim's rule reads a pilot of ten more runs, which are not
/// counted; the sizing below is ADR-0027's, measured with the rule before.
///
/// Sizing: ADR-0027 §6 measured, on 6,000 such experiments, pooled coverage of 94.8 %
/// (WIP) to 95.4 % (throughput). A count of 3,000 at p = 0.95 has a standard error of
/// 0.40 points; with the measurement's own error (0.29) the nearest edge is 1.6 points
/// (95.4 % to 97 %) or 1.8 points (94.8 % to 93 %) away, more than three standard
/// errors. One case's 1,000 has a standard error of 0.7 points and measured 94.2 % at
/// worst, too close to 93 % to hold each case to the window; the per-case floor of
/// 90 % (as in [`a2_coverage_on_the_analytical_cases`]) says no case collapses.
///
/// The seeds, counts and window are fixed now and never change; the run is
/// deterministic, so a failure means the code changed: a finding to report, not a
/// reason to change a seed. Run with
/// `cargo nextest run --release -p taktsim-run --run-ignored ignored-only -E
/// 'test(a2_every_kpi_on_long_runs)'`.
#[allow(clippy::unwrap_used, clippy::print_stderr)] // A test, and its report.
#[test]
#[ignore = "nightly: long-run A2 (ADR-0027 question 1, option d); about 30 CPU-minutes in release"]
fn a2_every_kpi_on_long_runs() {
    let registry = standard().unwrap();
    let n = LONG_RUN_EXPERIMENTS;
    let blocks = [
        (MM1_RHO50, 0..n),
        (MM3_RHO50, n..2 * n),
        (TANDEM_RHO50, 2 * n..3 * n),
    ];
    let each: Vec<Vec<[bool; 4]>> = blocks
        .iter()
        .map(|(case, range)| {
            let text = with_horizon(&text_of(case.stem), "800min");
            coverage(
                &registry,
                *case,
                &text,
                range.clone(),
                LONG_RUN_FIRST,
                Rule::Detect,
                None,
            )
        })
        .collect();
    let all: Vec<[bool; 4]> = each.concat();
    let total = all.len();
    assert_eq!(total, 3_000);
    let mut report = String::from("A2 on long runs, 800 min (covered of experiments):");
    for (j, name) in COUNTED.iter().enumerate() {
        write!(
            report,
            "\n  {name}: {} of {total} (mm1_rho50 {} of {n}, mm3_rho50 {} of {n}, tandem_rho50 {} of {n})",
            covered(&all, j),
            covered(&each[0], j),
            covered(&each[1], j),
            covered(&each[2], j),
        )
        .unwrap();
    }
    eprintln!("{report}");
    for (j, name) in COUNTED.iter().enumerate() {
        let count = covered(&all, j);
        assert!(
            (93 * total..=97 * total).contains(&(100 * count)),
            "A2 on long runs, {name}: {count} of {total} outside [93 %, 97 %]\n{report}"
        );
        for block in &each {
            assert!(
                10 * covered(block, j) >= 9 * block.len(),
                "A2 on long runs, {name}: a case below 90 %\n{report}"
            );
        }
    }
}

/// The store path, `taktsim_run::run` with a seed list, gives the numbers of the
/// in-memory path: the same warm-up, the same per-run values, the same interval.
#[allow(clippy::unwrap_used, clippy::panic)] // A test.
#[test]
fn the_store_path_gives_the_same_numbers() {
    let registry = standard().unwrap();
    let case = MM1_RHO50;
    let text = text_of(case.stem);
    let seeds: Vec<u64> = (1..=12).collect();
    let (warm_up, rows) = experiment(&registry, &text, case.line, &seeds, Rule::Detect);
    let dir = TempDir::new();
    let request = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    let stored = run(
        &registry,
        ModelSource::Text(&text, Format::Yaml),
        &request,
        &dir.store(),
    )
    .unwrap()
    .result;
    assert_eq!(stored.warm_up.as_ref().unwrap().length, warm_up);
    let metric = stored.metrics.iter().find(|m| m.name == "wip()").unwrap();
    let value = &metric.values[0];
    let (mean, half_width) = interval95(&column(&rows, 1));
    assert_eq!(value.value.as_f64().unwrap(), mean);
    match &value.accuracy[0].kind {
        AccuracyKind::Sampling(interval) => {
            assert_eq!((interval.mean, interval.half_width), (mean, half_width));
        }
        other @ (AccuracyKind::Binomial { .. }
        | AccuracyKind::None { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. }) => panic!("no interval: {other:?}"),
    }
}
