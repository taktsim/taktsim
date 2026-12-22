//! A repair bench beside the line against its closed form (ADR-0053): an open network
//! of two queues with feedback, whose steady state Jackson's theorem gives. As the
//! suite of ADR-0027, whose cases and count of comparisons are fixed, so this one has
//! its own: theory lies inside the interval over the runs at level 1 − 0.05/k, k = 15,
//! and the intervals tell apart the theories of a broken engine.
//!
//! The seeds, counts and windows are fixed; a result outside its interval is a finding
//! to report, not a reason to change a seed.

use std::path::Path;

use rayon::prelude::*;
use rstest::rstest;
use taktsim_components::{RunOptions, standard};
use taktsim_model::{Format, Loader};
use taktsim_run::{Metric, metrics_of_trace};
use taktsim_stats::{ConfidenceInterval, ConfidenceLevel};

/// Arrivals per second.
const RATE: f64 = 0.1;
/// The chance that a test sends its unit to the bench.
const REWORK: f64 = 0.2;
/// Comparisons: five in each of three cases.
const K: u32 = 15;

/// Throughput, WIP, lead time and the utilization of both stations, for these mean
/// times, s.
fn theory(test: f64, repair: f64) -> [f64; 5] {
    let tested = RATE / (1.0 - REWORK);
    let (at_test, at_bench) = (tested * test, tested * REWORK * repair);
    let wip = at_test / (1.0 - at_test) + at_bench / (1.0 - at_bench);
    [RATE, wip, wip / RATE, at_test, at_bench]
}

#[allow(clippy::unwrap_used)] // Test helper.
fn row(metrics: &[Metric]) -> [f64; 5] {
    let first = |name: &str| {
        let metric = metrics.iter().find(|m| m.name == name).unwrap();
        metric.values[0].value.as_f64().unwrap()
    };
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
        .unwrap();
    [
        first("throughput(sink)"),
        first("wip()"),
        lead_time.value.as_f64().unwrap(),
        first("utilization(test)"),
        first("utilization(repair)"),
    ]
}

/// The mean times, the horizon and the warm-up left out of it, and the runs. The
/// warm-up is at least five relaxation times of the slower queue, 1/(μ(1 − √ρ)²).
#[rstest]
#[case::rho50((4.0, 20.0), ("20h", "1h"), 22_001, 30)]
#[case::rho80((6.4, 32.0), ("40h", "5h"), 23_001, 30)]
#[case::rho90((7.2, 36.0), ("80h", "20h"), 24_001, 20)]
fn theory_lies_in_the_simulated_interval(
    #[case] (test, repair): (f64, f64),
    #[case] (horizon, warm_up): (&str, &str),
    #[case] first_seed: u64,
    #[case] runs: u64,
) {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models/repair_rho80.yaml");
    let mut text = std::fs::read_to_string(path).unwrap();
    for (from, to) in [
        ("mean: 6.4s", format!("mean: {test}s")),
        ("mean: 32s", format!("mean: {repair}s")),
        (
            "horizon: 10h, warm_up: {detect: mser5}",
            format!("horizon: {horizon}, warm_up: {warm_up}"),
        ),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        text = text.replace(from, &to);
    }
    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(&text, Format::Yaml)
        .unwrap();
    let rows: Vec<[f64; 5]> = (first_seed..first_seed + runs)
        .into_par_iter()
        .map(|seed| {
            let (bytes, _) = registry
                .prepare(&model, RunOptions::new().seed(seed))
                .unwrap()
                .run_traced(Vec::new())
                .unwrap();
            row(&metrics_of_trace(&registry, &model, bytes.as_slice())
                .unwrap()
                .0)
        })
        .collect();
    let level = ConfidenceLevel::DEFAULT.bonferroni(K).unwrap();
    let expected = theory(test, repair);
    let intervals: Vec<ConfidenceInterval> = (0..expected.len())
        .map(|j| {
            let values: Vec<f64> = rows.iter().map(|r| r[j]).collect();
            ConfidenceInterval::from_values(&values, level).unwrap()
        })
        .collect();
    let names = [
        ("throughput", 0.05),
        ("WIP", 0.20),
        ("lead time", 0.20),
        ("utilization of the test", 0.05),
        ("utilization of the bench", 0.05),
    ];
    for (((name, widest), interval), value) in names.iter().zip(&intervals).zip(&expected) {
        let found = format!(
            "{name}: {} ± {}, theory {value}",
            interval.mean(),
            interval.half_width()
        );
        assert!(interval.contains(*value), "{found}");
        assert!(interval.half_width() <= widest * value, "too wide: {found}");
    }
    // What a broken engine would give: every service 10 % slower, a unit that never
    // comes back to the test, and a bench whose units are not in the line.
    let slower = theory(1.1 * test, 1.1 * repair);
    assert!(!intervals[3].contains(slower[3]) && !intervals[4].contains(slower[4]));
    assert!(!intervals[3].contains(RATE * test));
    assert!(!intervals[1].contains(expected[3] / (1.0 - expected[3])));
}

/// The closed form against the values the model file states.
#[test]
fn the_closed_form_gives_the_values_the_model_states() {
    for (found, stated) in theory(6.4, 32.0)
        .into_iter()
        .zip([0.1, 8.0, 80.0, 0.8, 0.8])
    {
        assert!((found - stated).abs() < 1e-9, "{found} {stated}");
    }
}
