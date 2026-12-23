//! Steady-state experiments in the run layer (ADR-0026 §3 to §5, ADR-0030): a run leaves
//! out its own warm-up, an experiment the warm-up of its pilot (ten runs it does not
//! count), the KPIs' windows start where it ends and M7's counters still cover the
//! whole run.

mod support;

use std::num::{NonZeroU32, NonZeroU64};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use proptest::prelude::*;
use support::{TempDir, run_text};
use taktsim_components::standard;
use taktsim_model::{Format, Loader};
use taktsim_run::text::run_ended;
use taktsim_run::{
    Budget, Metric, Over, ResultDocument, RunRequest, Store, WarmUpReport, detect_warm_up,
    metrics_of_trace,
};
use taktsim_units::SimDuration;

/// The line of `benchmarks/models/fill_steady_state.yaml` with another experiment: its
/// buffer is full after 4 h (ADR-0026 §7).
fn fill(experiment: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: fill, seed: 1}}\nexperiment: {experiment}\n\
         components:\n\
         \x20 - {{id: source, type: Source, interarrival: 1min}}\n\
         \x20 - {{id: buffer, type: Buffer, capacity: 120 parts}}\n\
         \x20 - {{id: press, type: Machine, cycle_time: {{dist: lognormal, mean: 2min, sigma: 0.3}}}}\n\
         \x20 - {{id: queue, type: Buffer, capacity: 1000 parts}}\n\
         \x20 - {{id: pack, type: Machine, cycle_time: {{dist: exponential, mean: 1min}}}}\n\
         \x20 - {{id: sink, type: Sink}}\n\
         flow:\n  - [source, buffer, press, queue, pack, sink]\n"
    )
}

const MSER5: &str = "{type: steady_state, horizon: 24h, warm_up: {detect: mser5}}";

/// The pilot of an experiment whose first seed is `first` and which counts none of
/// its seeds: `first + 2^52` to `first + 2^52 + 9` (ADR-0030), worked out here apart
/// from the library's derivation.
fn pilot_of(first: u64) -> Vec<u64> {
    (0..10).map(|j| first + 4_503_599_627_370_496 + j).collect()
}

fn minutes(n: u64) -> SimDuration {
    SimDuration::from_nanos(n * 60_000_000_000)
}

#[allow(clippy::unwrap_used)] // Test helper.
fn run(yaml: &str, request: &RunRequest<'_>, store: &Store) -> ResultDocument {
    run_text(yaml, request, store).unwrap().result
}

/// The KPIs start at `from`; M7's counters cover `[0, end]`.
fn windows_start_at(result: &ResultDocument, from: SimDuration) {
    let kpi = |m: &Metric| !m.name.starts_with("created(") && !m.name.starts_with("delivered(");
    for metric in &result.metrics {
        match metric.over {
            Over::Window { from: start, .. } if kpi(metric) => {
                assert_eq!(start, from, "{}", metric.name);
            }
            Over::Window { from: start, .. } => {
                assert_eq!(start, SimDuration::ZERO, "{}", metric.name);
            }
            Over::At { .. } => assert_eq!(metric.name, "items_alive"),
        }
    }
}

fn value(result: &ResultDocument, name: &str) -> f64 {
    result
        .metrics
        .iter()
        .find(|m| m.name == name)
        .and_then(|m| m.values[0].value.as_f64())
        .unwrap_or(f64::NAN)
}

#[allow(clippy::unwrap_used)] // Test helper.
fn trace_path(store: &Store, result: &ResultDocument, index: usize) -> PathBuf {
    store
        .root()
        .join(&result.runs[index].trace.as_ref().unwrap().path)
}

/// One run states its own warm-up, found in its own WIP, and the library path over its
/// stored trace says the same.
#[test]
fn a_run_leaves_out_its_own_warm_up() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = fill(MSER5);
    let result = run(&yaml, &RunRequest::new(), &store);
    let warm_up = result.warm_up.clone().unwrap();
    assert_eq!(warm_up.rule, "mser5");
    let mser5 = warm_up.mser5.clone().unwrap();
    // A run on its own has no spare runs: it reads its own WIP (ADR-0030).
    assert_eq!(mser5.replications, 1);
    assert_eq!(mser5.pilot_seeds, None);
    assert_eq!((mser5.observations, mser5.batches), (1000, 200));
    assert_eq!(mser5.interval.to_string(), "86.4s");
    assert_eq!(mser5.series, "wip()");
    assert!(
        (minutes(216)..=minutes(480)).contains(&warm_up.length),
        "{}",
        warm_up.length
    );
    windows_start_at(&result, warm_up.length);
    // After the warm-up the line runs at the press's rate, 30 parts an hour.
    let per_hour = value(&result, "throughput(sink)") * 3600.0;
    assert!((per_hour - 30.0).abs() < 1.5, "{per_hour}");

    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(&yaml, Format::Yaml)
        .unwrap();
    let bytes = std::fs::read(trace_path(&store, &result, 0)).unwrap();
    let (metrics, unreported) = metrics_of_trace(&registry, &model, bytes.as_slice()).unwrap();
    assert_eq!(metrics, result.metrics);
    assert_eq!(unreported, result.unreported);
    let detected = detect_warm_up(&registry, &model, [bytes.as_slice()]).unwrap();
    assert_eq!(detected, warm_up);
}

/// A fixed warm-up is every run's, and the experiment's, with no series.
#[test]
fn a_fixed_warm_up_starts_every_kpi_window() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = fill("{type: steady_state, horizon: 24h, warm_up: 5h}");
    let seeds = [1, 2, 3];
    let request = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    let result = run(&yaml, &request, &store);
    let expected = WarmUpReport {
        rule: "fixed".to_owned(),
        length: minutes(300),
        mser5: None,
    };
    assert_eq!(result.warm_up.as_ref(), Some(&expected));
    windows_start_at(&result, minutes(300));
    for &seed in &seeds {
        let one = run(
            &yaml,
            &RunRequest {
                seeds: &[seed],
                ..RunRequest::new()
            },
            &store,
        );
        assert_eq!(one.warm_up.as_ref(), Some(&expected));
        windows_start_at(&one, minutes(300));
    }
    // A buffer full from 4 h on: after 5 h it holds its 120 parts all the time.
    assert!((value(&result, "wip(buffer)") - 120.0).abs() < 0.01);
}

/// The trace of the run of `yaml` with `seed`, from the store: run on its own, it is
/// reused if an experiment stored it.
#[allow(clippy::unwrap_used)] // Test helper.
fn trace_of_seed(yaml: &str, seed: u64, store: &Store) -> Vec<u8> {
    let request = RunRequest {
        seeds: &[seed],
        ..RunRequest::new()
    };
    let one = run(yaml, &request, store);
    std::fs::read(trace_path(store, &one, 0)).unwrap()
}

/// An experiment's MSER-5 reads the mean WIP of its pilot, ten runs with seeds from
/// its first seed + 2^52 that it does not count, and every counted run's KPIs move to
/// the warm-up found there (ADR-0030).
#[test]
fn a_list_reads_the_mean_of_its_pilot() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = fill(MSER5);
    let seeds: Vec<u64> = (1..=12).collect();
    let request = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    let result = run(&yaml, &request, &store);
    let warm_up = result.warm_up.clone().unwrap();
    let mser5 = warm_up.mser5.clone().unwrap();
    assert_eq!(mser5.replications, 10);
    assert_eq!(mser5.pilot_seeds.as_deref(), Some(pilot_of(1).as_slice()));
    // The counted runs are the list, and only the list.
    assert_eq!(result.provenance.seeds, seeds);
    let counted: Vec<u64> = result.runs.iter().filter_map(|r| r.seed).collect();
    assert_eq!(counted, seeds);
    windows_start_at(&result, warm_up.length);

    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(&yaml, Format::Yaml)
        .unwrap();
    // The pilot's runs are in the store, and their mean WIP gives the warm-up.
    let traces: Vec<Vec<u8>> = pilot_of(1)
        .iter()
        .map(|&seed| trace_of_seed(&yaml, seed, &store))
        .collect();
    let detected = detect_warm_up(&registry, &model, traces.iter().map(Vec::as_slice)).unwrap();
    assert_eq!(detected.length, warm_up.length);
    let mut without_seeds = mser5.clone();
    without_seeds.pilot_seeds = None;
    assert_eq!(detected.mser5, Some(without_seeds));

    // Every counted run's KPIs are moved to that warm-up: the experiment's numbers
    // are those of the same list with a fixed warm-up of that length.
    let fixed = fill(&format!(
        "{{type: steady_state, horizon: 24h, warm_up: {}}}",
        warm_up.length
    ));
    let same = run(&fixed, &request, &store);
    assert_eq!(same.metrics, result.metrics);
    assert_eq!(same.unreported, result.unreported);

    // Three runs: the pilot is still ten runs, the same ten, so the same warm-up.
    let few = run(
        &yaml,
        &RunRequest {
            seeds: &seeds[..3],
            ..RunRequest::new()
        },
        &store,
    );
    let few = few.warm_up.unwrap();
    assert_eq!(few.length, warm_up.length);
    assert_eq!(few.mser5.unwrap().replications, 10);
}

/// A list that names seeds of its own pilot counts them, and the pilot skips them, so
/// no run is both read for the warm-up and counted (ADR-0030).
#[test]
fn a_pilot_skips_the_seeds_a_list_counts() {
    let dir = TempDir::new();
    let store = dir.store();
    let offset = 4_503_599_627_370_496_u64;
    let seeds = [5, offset + 6, offset + 8];
    let request = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    // Six hours keep the runs short; the buffer is still filling, which is no matter.
    let yaml = fill("{type: steady_state, horizon: 6h, warm_up: {detect: mser5}}");
    let result = run(&yaml, &request, &store);
    let pilot = result.warm_up.unwrap().mser5.unwrap().pilot_seeds.unwrap();
    let expected: Vec<u64> = [5, 7, 9, 10, 11, 12, 13, 14, 15, 16]
        .iter()
        .map(|j| offset + j)
        .collect();
    assert_eq!(pilot, expected);
    assert_eq!(result.provenance.seeds, seeds);
}

/// A precision target needs the warm-up before its stop rule reads a value: its pilot
/// runs first, and it states the pilot's warm-up, which is the warm-up of a list from
/// the same first seed, since both read the same pilot.
#[test]
fn a_precision_target_runs_a_pilot_first() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = fill(
        "{type: steady_state, horizon: 24h, warm_up: {detect: mser5}, precision: {throughput(sink): 1%}}",
    );
    let request = RunRequest {
        budget: Budget {
            max_runs: NonZeroU32::new(40),
            max_seconds: NonZeroU64::new(3600),
        },
        ..RunRequest::new()
    };
    let result = run(&yaml, &request, &store);
    assert_eq!(result.stop_reason, "precision_reached");
    assert!(result.runs.len() >= 10);
    assert_eq!(result.runs[0].seed, Some(1));
    let warm_up = result.warm_up.clone().unwrap();
    let mser5 = warm_up.mser5.as_ref().unwrap();
    assert_eq!(mser5.replications, 10);
    assert_eq!(mser5.pilot_seeds.as_deref(), Some(pilot_of(1).as_slice()));
    windows_start_at(&result, warm_up.length);

    let seeds: Vec<u64> = (1..=10).collect();
    let list = run(
        &fill(MSER5),
        &RunRequest {
            seeds: &seeds,
            ..RunRequest::new()
        },
        &dir.store(),
    );
    assert_eq!(list.warm_up, Some(warm_up));
}

/// An experiment cut inside its pilot counted none of its own seeds: what is left is
/// the pilot's lowest run, cut, and it says so (ADR-0030).
#[test]
fn an_experiment_cut_inside_its_pilot_says_so() {
    let dir = TempDir::new();
    let seeds = [1, 2, 3];
    let request = RunRequest {
        seeds: &seeds,
        max_events: Some(200),
        reuse: false,
        ..RunRequest::new()
    };
    let result = run(&fill(MSER5), &request, &dir.store());
    assert!(!result.complete);
    assert_eq!(result.runs.len(), 1);
    assert_eq!(result.runs[0].seed, Some(pilot_of(1)[0]));
    assert_eq!(result.stop_reason, "event_limit");
}

/// The runs a pilot finished before the event limit are not the experiment's: it says
/// that none of its four counted, not nine of four (issue #287).
#[test]
fn an_event_limit_inside_the_pilot_counts_none_of_the_seeds() {
    let dir = TempDir::new();
    let yaml = fill("{type: steady_state, horizon: 6h, warm_up: {detect: mser5}}");
    // How many events each run of the pilot takes, to cut only its longest.
    let events = |seed: u64| {
        let request = RunRequest {
            seeds: &[seed],
            ..RunRequest::new()
        };
        run(&yaml, &request, &dir.store()).runs[0].events
    };
    let longest = pilot_of(1).into_iter().map(events).max().unwrap();
    let request = RunRequest {
        seeds: &[1, 2, 3, 4],
        max_events: Some(longest - 1),
        reuse: false,
        ..RunRequest::new()
    };
    let cut = run_text(&yaml, &request, &dir.store()).unwrap();
    let finished = &cut.result.runs;
    assert!(finished.len() > 1 && finished.iter().all(|run| run.complete));
    assert_eq!(
        run_ended(&cut),
        "0 of 4 runs counted; a run reached --max-events"
    );
}

/// A signal inside the pilot: the experiment counted none of its own seeds, and what
/// the pilot finished is its document, over the pilot's seeds, incomplete and not
/// filed under an experiment id in the store (ADR-0030).
#[test]
fn a_signal_inside_the_pilot_keeps_what_the_pilot_finished() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = fill("{type: steady_state, horizon: 6h, warm_up: {detect: mser5}}");
    let seeds = [1, 2, 3];
    let request = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    // The whole experiment once, so the pilot's runs are in the store.
    let whole = run(&yaml, &request, &store);
    assert!(whole.complete);
    let cancel = AtomicBool::new(true);
    let cut = run_text(
        &yaml,
        &RunRequest {
            cancel: Some(&cancel),
            ..request
        },
        &store,
    )
    .unwrap();
    assert_eq!(
        run_ended(&cut),
        "0 of 3 runs counted; interrupted; only finished runs count"
    );
    // The pilot's first run was in the store, so it is the one run of the document.
    let result = cut.result;
    assert!(!result.complete);
    assert_eq!(result.stop_reason, "cancelled");
    assert_eq!(result.provenance.seeds, [pilot_of(1)[0]]);
    let warm_up = result.warm_up.unwrap();
    let mser5 = warm_up.mser5.unwrap();
    assert_eq!((mser5.replications, mser5.pilot_seeds), (1, None));
    let id = result.experiment_id.unwrap();
    assert!(!store.root().join("experiments").join(id.as_str()).exists());
}

/// A run cut before MSER-5 has 15 observations has a warm-up of the whole run, so no
/// KPI has a value, and says why.
#[test]
fn a_run_too_short_for_mser5_reports_no_kpi() {
    let dir = TempDir::new();
    let request = RunRequest {
        max_events: Some(200),
        reuse: false,
        ..RunRequest::new()
    };
    let result = run(&fill(MSER5), &request, &dir.store());
    assert!(!result.complete);
    let warm_up = result.warm_up.unwrap();
    assert_eq!(warm_up.length, result.runs[0].end_time);
    let mser5 = warm_up.mser5.unwrap();
    assert!(mser5.observations < 15, "{}", mser5.observations);
    assert_eq!((mser5.deleted_batches, mser5.at_search_limit), (None, None));
    assert!(
        result.metrics.iter().all(|m| !m.name.starts_with("wip")),
        "no time-weighted row over an empty window"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 8, ..ProptestConfig::default() })]

    /// A warm-up of zero is the terminating experiment's numbers: every metric, row and
    /// window the same, with the rule stated.
    #[test]
    fn a_zero_warm_up_gives_the_terminating_numbers(seed in 1_u64..1_000, hours in 1_u64..12) {
        let dir = TempDir::new();
        let store = dir.store();
        let terminating = fill(&format!("{{type: terminating, horizon: {hours}h}}"));
        let steady = fill(&format!("{{type: steady_state, horizon: {hours}h, warm_up: 0s}}"));
        let request = RunRequest { seeds: &[seed], ..RunRequest::new() };
        let a = run(&terminating, &request, &store);
        let b = run(&steady, &request, &store);
        prop_assert_eq!(&a.metrics, &b.metrics);
        prop_assert_eq!(&a.unreported, &b.unreported);
        prop_assert_eq!(a.warm_up, None);
        prop_assert_eq!(b.warm_up.map(|w| (w.rule, w.length)), Some(("fixed".to_owned(), SimDuration::ZERO)));
    }

    /// A detected warm-up never exceeds half the run, the end of MSER-5's search, and
    /// lies on a batch boundary.
    #[test]
    fn a_detected_warm_up_stays_in_the_first_half(seed in 1_u64..1_000, hours in 2_u64..30) {
        let dir = TempDir::new();
        let yaml = fill(&format!("{{type: steady_state, horizon: {hours}h, warm_up: {{detect: mser5}}}}"));
        let result = run(&yaml, &RunRequest { seeds: &[seed], ..RunRequest::new() }, &dir.store());
        let warm_up = result.warm_up.clone().unwrap();
        let mser5 = warm_up.mser5.unwrap();
        let end = result.runs[0].end_time.as_nanos();
        let batch = 5 * mser5.interval.as_nanos();
        prop_assert!(warm_up.length.as_nanos() <= end / 2);
        prop_assert_eq!(warm_up.length.as_nanos() % batch, 0);
        prop_assert_eq!(warm_up.length.as_nanos() / batch, mser5.deleted_batches.unwrap());
        windows_start_at(&result, warm_up.length);
    }
}

/// For a steady-state experiment, each entry of `per_replication` is that run's
/// refold over the experiment's window, the warm-up its pilot found (ADR-0033 §4),
/// not the run's own detection.
#[test]
fn each_replication_equals_its_refold() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = fill(MSER5);
    let seeds = [1, 2, 3];
    let request = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    let result = run(&yaml, &request, &store);
    let length = result.warm_up.as_ref().unwrap().length;
    let registry = standard().unwrap();
    let fixed = Loader::new(registry.catalog())
        .load_str(
            &fill(&format!(
                "{{type: steady_state, horizon: 24h, warm_up: {length}}}"
            )),
            Format::Yaml,
        )
        .unwrap();
    let refolds: Vec<Vec<Metric>> = (0..result.runs.len())
        .map(|index| {
            let bytes = std::fs::read(trace_path(&store, &result, index)).unwrap();
            metrics_of_trace(&registry, &fixed, bytes.as_slice())
                .unwrap()
                .0
        })
        .collect();
    let mut compared = 0;
    for metric in &result.metrics {
        for value in &metric.values {
            let per = value.per_replication.as_ref().unwrap();
            assert_eq!(per.values.len(), seeds.len());
            for (entry, refold) in per.values.iter().zip(&refolds) {
                let refolded = refold
                    .iter()
                    .find(|m| m.name == metric.name)
                    .and_then(|m| m.values.iter().find(|v| v.labels == value.labels))
                    .and_then(|v| v.value.as_f64());
                let entry = entry.and_then(taktsim_run::Scalar::as_f64);
                match refolded {
                    Some(refolded) => {
                        assert_eq!(
                            entry.map(f64::to_bits),
                            Some(refolded.to_bits()),
                            "{}",
                            metric.name
                        );
                        compared += 1;
                    }
                    None => assert!(entry.is_none() || entry == Some(0.0), "{}", metric.name),
                }
            }
        }
    }
    assert!(compared > 30, "{compared}");
}
