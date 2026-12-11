//! B5 (ADR-0036 §7, §14): over 1,000 seeded cases, `compare` fails a model against
//! data made from that same model no more often than its stated error rate; it fails
//! a model with one wrong parameter and names the metric. Runs in the `statistics`
//! job, in release (`ci/statistics-filter.sh`).

mod support;

use std::path::PathBuf;

use support::TempDir;
use support::observations::{LINE, observations_csv};
use taktsim_components::{Flow, Registry};
use taktsim_model::Format;
use taktsim_run::{
    CompareRequest, ComparisonDocument, ModelSource, ObservationSource, RunRequest, Store,
    StoredId, compare, run,
};
use taktsim_units::SimDuration;
use taktsim_units::instant::{SourceOffset, Timestamp, UtcOffset};

#[allow(clippy::unwrap_used)] // Test helper.
fn benchmark(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/compare")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

/// Runs `model` with `seeds` into `store`.
#[allow(clippy::unwrap_used)] // Test helper.
fn ran(
    registry: &Registry<Flow>,
    store: &Store,
    model: &str,
    seeds: &[u64],
) -> taktsim_run::RunResponse {
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    run(
        registry,
        ModelSource::Text(model, Format::Yaml),
        &request,
        store,
    )
    .unwrap()
}

/// One case: the experiment of `simulated` seeds of `model`, against `measured` runs of
/// the benchmark line made into a CSV, one a day.
#[allow(clippy::unwrap_used)] // Test helper.
fn case(
    registry: &Registry<Flow>,
    model: &str,
    simulated: &[u64],
    measured: &[u64],
) -> ComparisonDocument {
    let line = benchmark("line.yaml");
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = ran(registry, &store, model, simulated)
        .result
        .experiment_id
        .unwrap();
    let runs: Vec<_> = measured
        .iter()
        .map(|&seed| {
            ran(registry, &store, &line, &[seed]).result.runs[0]
                .run_id
                .clone()
                .unwrap()
        })
        .collect();
    let offset = UtcOffset::from_minutes(60).unwrap();
    let start: Timestamp = "2026-03-02T05:00:00Z".parse().unwrap();
    let csv = observations_csv(
        registry,
        &store,
        &runs,
        start,
        "24h".parse::<SimDuration>().unwrap(),
        SourceOffset::Known(offset),
        &LINE,
    );
    let checks =
        benchmark("line.checks.yaml").replace("count: 5", &format!("count: {}", measured.len()));
    let id = StoredId::Experiment(experiment);
    compare(
        registry,
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&csv),
            checks: ModelSource::Text(&checks, Format::Yaml),
        },
    )
    .unwrap()
    .result
}

/// Failed comparisons in a block of `cases`, and of those the ones with a value not
/// judged.
#[allow(clippy::unwrap_used)] // Test helper.
fn block(p: u64, cases: u64) -> (u32, u32) {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("line.yaml");
    let (mut failed, mut not_judged) = (0, 0);
    for i in 0..cases {
        let simulated: Vec<u64> = (1..=10).map(|j| 4_000_000 + 100 * i + j).collect();
        let measured: Vec<u64> = (1..=p).map(|j| 5_000_000 + 10 * i + j).collect();
        let document = case(&registry, &line, &simulated, &measured);
        // Every failed comparison counts, whether a value differs or was not judged.
        if !document.passed {
            failed += 1;
            if document.counts.not_judged > 0 {
                not_judged += 1;
            }
        }
    }
    (failed, not_judged)
}

/// Each block passes with at most 39 failed of 500 (5 % plus three standard errors),
/// the whole with at most 70 of 1,000 (ADR-0036 §14).
#[test]
fn b5_false_failures_stay_within_the_error_rate() {
    let (welch, welch_not_judged) = block(5, 500);
    let (prediction, prediction_not_judged) = block(1, 500);
    println!(
        "B5: p = 5 (Welch) {welch} of 500 failed ({welch_not_judged} with a value not judged); \
         p = 1 (prediction) {prediction} of 500 failed ({prediction_not_judged} not judged)"
    );
    assert!(welch <= 39, "p = 5: {welch} of 500");
    assert!(prediction <= 39, "p = 1: {prediction} of 500");
    assert!(welch + prediction <= 70, "{} of 1000", welch + prediction);
}

/// The model's weld cycle time 20 % longer than the data's, over 20 measured periods
/// (four weeks of shifts): at least 95 of 100 cases fail, each naming
/// `throughput(sink)` or a state share of `weld` among the values that differ. Over
/// 5 periods this rule finds it in 65 of 100 (ADR-0036 §14).
#[test]
fn b5_a_wrong_cycle_time_is_found() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("line.yaml");
    let wrong = line.replace(
        "{id: weld, type: Machine, cycle_time: {dist: lognormal, mean: 45s,",
        "{id: weld, type: Machine, cycle_time: {dist: lognormal, mean: 54s,",
    );
    assert_ne!(wrong, line);
    let mut found = 0;
    for i in 0..100 {
        let simulated: Vec<u64> = (1..=10).map(|j| 6_000_000 + 100 * i + j).collect();
        let measured: Vec<u64> = (1..=20).map(|j| 6_000_000 + 100 * i + 50 + j).collect();
        let document = case(&registry, &wrong, &simulated, &measured);
        let named = document.checks.iter().any(|c| {
            c.verdict == "differs"
                && (c.metric == "throughput(sink)" || c.metric == "state_shares(weld)")
        });
        if !document.passed && named {
            found += 1;
        }
    }
    println!("B5: the wrong cycle time was found in {found} of 100 cases");
    assert!(found >= 95, "{found} of 100");
}

/// One case of the first block, in the ordinary test job: the helper's data give every
/// check a value in every period, and nothing is left unread but what has a reason.
#[test]
fn one_case_reads_every_check() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("line.yaml");
    let simulated: Vec<u64> = (1..=10).map(|j| 4_000_000 + j).collect();
    let measured: Vec<u64> = (1..=5).map(|j| 5_000_000 + j).collect();
    let document = case(&registry, &line, &simulated, &measured);
    println!(
        "{}",
        taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full)
    );
    assert_eq!(document.counts.not_judged, 0);
    for check in &document.checks {
        assert!(
            check.measured.values.iter().all(Option::is_some),
            "{}",
            check.metric
        );
    }
    let o = &document.against.observations;
    assert_eq!(o.rows, o.used + o.unused);
}
