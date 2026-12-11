//! ADR-0037 §10's rule over shifts, as B5 (ADR-0036 §14) for periods: over 500 seeded
//! cases, `compare` with calendar periods fails a model against a week made from that
//! same model no more often than its stated error rate; it fails a model with one wrong
//! parameter and names the metric. Runs in the `statistics` job, in release
//! (`ci/statistics-filter.sh`). The seeds, limits and model were fixed in ADR-0037's
//! "Tests" before the first run; a miss is a finding, never a reason to change them.

mod support;

use std::path::PathBuf;

use support::TempDir;
use support::observations::{TWO_SHIFTS, observations_csv};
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

/// One case: the experiment of `simulated` seeds of `model`, against one week of the
/// benchmark line, run with `measured`, made into a CSV.
fn case(
    registry: &Registry<Flow>,
    model: &str,
    simulated: &[u64],
    measured: u64,
) -> ComparisonDocument {
    let line = benchmark("two_shifts.yaml");
    let checks = benchmark("two_shifts.checks.yaml");
    case_with(registry, model, simulated, &line, measured, &checks)
}

/// One case: the experiment of `simulated` seeds of `model`, against one week of
/// `line`, run with `measured`, made into a CSV, under `checks`.
#[allow(clippy::unwrap_used)] // Test helper.
fn case_with(
    registry: &Registry<Flow>,
    model: &str,
    simulated: &[u64],
    line: &str,
    measured: u64,
    checks: &str,
) -> ComparisonDocument {
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = ran(registry, &store, model, simulated)
        .result
        .experiment_id
        .unwrap();
    let week = ran(registry, &store, line, &[measured]).result.runs[0]
        .run_id
        .clone()
        .unwrap();
    let start: Timestamp = "2026-03-23T05:00:00Z".parse().unwrap();
    let csv = observations_csv(
        registry,
        &store,
        &[week],
        start,
        "7d".parse::<SimDuration>().unwrap(),
        SourceOffset::Known(UtcOffset::from_minutes(60).unwrap()),
        &TWO_SHIFTS,
    );
    let id = StoredId::Experiment(experiment);
    compare(
        registry,
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&csv),
            checks: ModelSource::Text(checks, Format::Yaml),
        },
    )
    .unwrap()
    .result
}

/// The 500 cases of ADR-0037's "Tests": case i simulates seeds 7,000,000 + 100·i + 1
/// to + 10 and measures seed 8,000,000 + i. At most 39 fail (5 % plus three standard
/// errors), whether a value differs or was not judged.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn calendar_periods_keep_the_error_rate() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("two_shifts.yaml");
    let (mut failed, mut not_judged) = (0, 0);
    for i in 0..500 {
        let simulated: Vec<u64> = (1..=10).map(|j| 7_000_000 + 100 * i + j).collect();
        let document = case(&registry, &line, &simulated, 8_000_000 + i);
        if !document.passed {
            failed += 1;
            if document.counts.not_judged > 0 {
                not_judged += 1;
            }
        }
    }
    println!(
        "ADR-0037 §10: {failed} of 500 comparisons over shifts failed ({not_judged} with a value not judged)"
    );
    assert!(failed <= 39, "{failed} of 500");
}

/// The model's weld cycle 20 % longer than the data's (54 s for 45 s), 100 cases from
/// seed 9,000,000 + 100·i: case i simulates + 1 to + 10 and measures + 50, past its
/// simulated seeds as B5's measured seeds are (+ 51 on); ADR-0037 §10, "Tests", names
/// the base only. At least 90 fail, each naming
/// `throughput(sink)` or a state share of `weld` among the values that differ.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn calendar_periods_find_a_wrong_cycle_time() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("two_shifts.yaml");
    let wrong = line.replace(
        "{id: weld, type: Machine, cycle_time: 45s}",
        "{id: weld, type: Machine, cycle_time: 54s}",
    );
    assert_ne!(wrong, line);
    let mut found = 0;
    for i in 0..100 {
        let simulated: Vec<u64> = (1..=10).map(|j| 9_000_000 + 100 * i + j).collect();
        let document = case(&registry, &wrong, &simulated, 9_000_000 + 100 * i + 50);
        let named = document.checks.iter().any(|c| {
            c.verdict == "differs"
                && (c.metric == "throughput(sink)" || c.metric == "state_shares(weld)")
        });
        if !document.passed && named {
            found += 1;
        }
    }
    println!("ADR-0037 §10: the wrong cycle time was found in {found} of 100 cases");
    assert!(found >= 90, "{found} of 100");
}

/// One case, in the ordinary test job: every check has a value over the compared shifts,
/// each value lists its shifts, judged by a prediction interval (ADR-0037 §10's, or
/// with both spreads, ADR-0042 §2), and nothing is left unread but what has a reason.
/// The seeds are the first case's.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn one_calendar_case_reads_every_check() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("two_shifts.yaml");
    let simulated: Vec<u64> = (1..=10).map(|j| 7_000_000 + j).collect();
    let document = case(&registry, &line, &simulated, 8_000_000);
    println!(
        "{}",
        taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full)
    );
    // Monday to Friday, two shifts a day; the first is left out and Monday 30 March's
    // early shift is cut by the run's end.
    let numbers: Vec<u32> = document.periods.iter().map(|p| p.index).collect();
    assert_eq!(numbers, (1..10).collect::<Vec<u32>>());
    assert_eq!(document.counts.not_judged, 0);
    for check in &document.checks {
        assert_eq!(check.measured.values.len(), 1, "{}", check.metric);
        assert!(check.measured.value.is_some(), "{}", check.metric);
        assert_eq!(check.simulated.values.len(), 10, "{}", check.metric);
        assert_eq!(
            check.per_shift.as_ref().map(Vec::len),
            Some(9),
            "{}",
            check.metric
        );
        let method = check.gap.as_ref().and_then(|g| g.method.as_deref());
        if check.verdict != "agrees" || check.gap.as_ref().is_some_and(|g| g.half_width.is_some()) {
            assert!(
                matches!(
                    method,
                    Some("prediction_from_simulated" | "prediction_both_spreads")
                ),
                "{}: {method:?}",
                check.metric
            );
        }
    }
    let o = &document.against.observations;
    assert_eq!(o.rows, o.used + o.unused);
    assert!(
        document
            .unused
            .iter()
            .all(|g| ["unmapped", "excepted_period", "outside_shifts"].contains(&g.reason.as_str())),
        "{:?}",
        document.unused
    );
}

/// ADR-0042 §4, "Tests": the two-shift line, whose breaks are fixed, against a week
/// whose early breaks are 30 minutes longer on Tuesday and Thursday. The weld's `off`
/// share is the same in every replication, so it is judged on the plant's spread,
/// `measured_only`, not `no_spread`; the comparison gives `compare.measured_varies_more`
/// for it, in the document's `warnings` too, and states its assumption.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn a_fixed_break_against_a_varying_plant_is_judged() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("two_shifts.yaml");
    let early = "      - shift: early\n        days: [mon, tue, wed, thu, fri]\n";
    assert!(line.contains(early));
    let varying = line.replace(
        early,
        "      - shift: early-long\n        days: [tue, thu]\n        from: \"06:00\"\n        to: \"14:00\"\n        breaks: [{from: \"09:00\", to: \"09:45\"}, {from: \"11:45\", to: \"12:15\"}]\n      - shift: early\n        days: [mon, wed, fri]\n",
    );
    let simulated: Vec<u64> = (1..=10).map(|j| 7_000_000 + j).collect();
    let checks = benchmark("two_shifts.checks.yaml");
    let document = case_with(&registry, &line, &simulated, &varying, 8_000_000, &checks);
    let view = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full);
    println!("{view}");
    // As text, the warning names what fired: the model holds the value constant.
    assert!(
        view.contains("weld, planned time off: the model holds this value the same in every run while the plant's shifts vary, so it is judged on the plant's spread alone;"),
        "{view}"
    );
    let off = document
        .checks
        .iter()
        .find(|c| c.metric == "state_shares(weld)" && c.row.code == Some(6))
        .unwrap();
    assert_ne!(off.verdict, "not_judged", "{off:?}");
    let gap = off.gap.as_ref().unwrap();
    assert_eq!(gap.method.as_deref(), Some("measured_only"));
    assert_eq!(gap.degrees_of_freedom, Some(8));
    assert_eq!(gap.spread_ratio, None);
    let warning = document
        .warnings
        .iter()
        .find(|w| {
            w.type_name == "compare.measured_varies_more" && w.path.as_deref() == Some("checks[2]")
        })
        .unwrap_or_else(|| panic!("{:?}", document.warnings));
    assert!(
        warning
            .message
            .starts_with("state_shares(weld) code 6 (off): the model holds this value constant"),
        "{}",
        warning.message
    );
    assert!(
        document
            .error_rate
            .assumes
            .iter()
            .any(|a| a.contains("state_shares(weld) code 6 (off)")
                && a.contains("the model holds this value constant")
                && a.contains("with 9 shifts")),
        "{:?}",
        document.error_rate.assumes
    );
    let text = document.to_text();
    assert!(text.contains("\"compare.measured_varies_more\""), "{text}");
    // The document reads back as itself, its warnings included (ADR-0042 §6).
    let read: ComparisonDocument = taktsim_model::decode_str(&text, Format::Json).unwrap();
    assert_eq!(read, document);
}

/// ADR-0042 §5, "Tests": the two-shift checks with the weld's code 6 under
/// `ignore_codes` leave the plant's planned stops out of its shares while the model's
/// `off` still holds time: `compare.unequal_totals` names `off`. With code 6 under
/// `states`, as the benchmark has it, no such warning.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn ignored_off_time_warns_of_unequal_totals() {
    let registry = taktsim_components::standard().unwrap();
    let line = benchmark("two_shifts.yaml");
    let checks = benchmark("two_shifts.checks.yaml");
    let weld =
        "    states: {\"1\": busy, \"2\": idle, \"3\": starved, \"4\": blocked, \"6\": \"off\"}\n";
    assert!(checks.contains(weld));
    let ignoring = checks.replace(
        weld,
        "    states: {\"1\": busy, \"2\": idle, \"3\": starved, \"4\": blocked}\n    ignore_codes: {\"6\": planned stop}\n",
    );
    let simulated: Vec<u64> = (1..=10).map(|j| 7_000_000 + j).collect();
    let document = case_with(&registry, &line, &simulated, &line, 8_000_000, &ignoring);
    // As text: what differs, that the stated error rate does not cover it, and the fix.
    let view = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Plain);
    assert!(
        view.contains("weld: the data leave out the time of the codes under `ignore_codes`, while the model counts it, so its shares are compared over different totals, which the stated error rate does not cover. If an ignored code is the plant's record of `off` (planned time off), map it under `states` instead.\n"),
        "{view}"
    );
    let unequal: Vec<_> = document
        .warnings
        .iter()
        .filter(|w| w.type_name == "compare.unequal_totals")
        .collect();
    assert_eq!(unequal.len(), 1, "{:?}", document.warnings);
    assert_eq!(unequal[0].path.as_deref(), Some("checks[2].ignore_codes"));
    assert!(
        unequal[0].message.contains("`off`"),
        "{}",
        unequal[0].message
    );
    assert!(
        unequal[0].message.contains("6: planned stop"),
        "{}",
        unequal[0].message
    );
    let mapped = case_with(&registry, &line, &simulated, &line, 8_000_000, &checks);
    assert!(
        mapped
            .warnings
            .iter()
            .all(|w| w.type_name != "compare.unequal_totals"),
        "{:?}",
        mapped.warnings
    );
}
