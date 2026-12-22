//! Independent tests of M17's KPIs on whole runs (ADR-0035 §8, B9), written from the
//! ADR and ADR-0025 only. Each model has constant times and certain outcomes, so it
//! draws nothing and its timeline is counted by hand in the comment by each test.

use std::path::PathBuf;

use taktsim_model::Format;
use taktsim_run::{Metric, ModelSource, ResultDocument, RunRequest, Store, run};

#[allow(clippy::expect_used)] // Test helper.
fn store(name: &str) -> Store {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "hand-derived-inspection-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    Store::open(&dir).expect("a store")
}

#[allow(clippy::expect_used, clippy::panic)] // Test helper.
fn result(name: &str, model: &str) -> ResultDocument {
    let registry = taktsim_components::standard().expect("the standard registry");
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &RunRequest::new(),
        &store(name),
    )
    .unwrap_or_else(|failure| panic!("{failure:?}"));
    assert!(response.result.complete);
    response.result
}

#[allow(clippy::panic)] // Test helper.
fn metric<'a>(doc: &'a ResultDocument, name: &str) -> &'a Metric {
    doc.metrics
        .iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| {
            let names: Vec<&str> = doc.metrics.iter().map(|m| m.name.as_str()).collect();
            panic!("no metric {name}; have {names:?}")
        })
}

/// The value of `name` with exactly these labels (none for the row in all).
#[allow(clippy::expect_used, clippy::panic)] // Test helper.
fn value(doc: &ResultDocument, name: &str, labels: &[(&str, &str)]) -> f64 {
    let m = metric(doc, name);
    let row = m
        .values
        .iter()
        .find(|v| match &v.labels {
            None => labels.is_empty(),
            Some(found) => {
                found.len() == labels.len()
                    && labels
                        .iter()
                        .all(|(k, v)| found.get(*k).map(String::as_str) == Some(*v))
            }
        })
        .unwrap_or_else(|| panic!("no row {labels:?} of {name}: {:?}", m.values));
    row.value.as_f64().expect("a number")
}

fn check(doc: &ResultDocument, name: &str, labels: &[(&str, &str)], expected: f64) {
    let found = value(doc, name, labels);
    assert!(
        (found - expected).abs() <= 1e-12 * expected.abs().max(1.0),
        "{name} {labels:?}: found {found}, expected {expected}"
    );
}

/// `inspected(qc)` and `outcome_shares(qc)`: the count in all, then passed, rework and
/// scrap, each against the hand count.
fn outcomes(doc: &ResultDocument, [passed, rework, scrap]: [u32; 3]) {
    let total = passed + rework + scrap;
    check(doc, "inspected(qc)", &[], f64::from(total));
    let rows = [("passed", passed), ("rework", rework), ("scrap", scrap)];
    for (outcome, count) in rows {
        check(
            doc,
            "inspected(qc)",
            &[("outcome", outcome)],
            f64::from(count),
        );
        check(
            doc,
            "outcome_shares(qc)",
            &[("resource", "qc"), ("outcome", outcome)],
            f64::from(count) / f64::from(total),
        );
    }
    let inspected = metric(doc, "inspected(qc)");
    assert_eq!(inspected.unit, "outcomes");
    assert_eq!(inspected.values.len(), 4);
    let shares = metric(doc, "outcome_shares(qc)");
    assert_eq!(shares.unit, "share");
    assert_eq!(shares.values.len(), 3);
}

/// Source every 10 min, weld 1 min, `qc` 1 min, a Sink, with an `observe` block naming
/// the KPIs of the Inspection.
fn line(qc: &str, horizon: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: inspected}}\n\
         experiment: {{type: terminating, horizon: {horizon}}}\n\
         components:\n\
         - {{id: source, type: Source, interarrival: 10min}}\n\
         - {{id: weld, type: Machine, cycle_time: 1min}}\n\
         - {qc}\n\
         - {{id: sink, type: Sink}}\n\
         flow: [[source, weld, qc, sink]]\n"
    )
}

fn state(state: &'static str) -> [(&'static str, &'static str); 2] {
    [("resource", "qc"), ("state", state)]
}

/// `rework_rate: 100%` and a retest of 0 % and 0 %, horizon 55 min.
///
/// p1 is created at 10 min, after the first interval: weld 10–11, qc 11–12 (rework),
/// weld 12–13, qc 13–14 (the retest passes), delivered at 14. p2 to p5 follow at 20, 30,
/// 40 and 50, each 4 min in the line. So qc decides 10 outcomes, 5 passed and 5 rework;
/// it is busy 2 min per part, 10 min of 55, and starved the rest: it waits behind a
/// station from the start (ADR-0022 §5). A scrapped or reworked part passes through
/// `blocked` for zero time, so `blocked` is 0. Welding is busy 10 min too. Each lead time
/// is 4 min.
#[test]
fn kpis_match_hand_counts() {
    let doc = result(
        "twice",
        &line(
            "{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, \
             retest: {scrap_rate: 0%, rework_rate: 0%}}",
            "55min",
        ),
    );
    outcomes(&doc, [5, 5, 0]);
    check(&doc, "delivered(sink)", &[], 5.0);
    check(&doc, "throughput(sink)", &[], 5.0 / 3300.0);
    check(&doc, "utilization(qc)", &[], 10.0 / 55.0);
    check(&doc, "wip(qc)", &[], 10.0 / 55.0);
    check(&doc, "state_shares(qc)", &state("busy"), 10.0 / 55.0);
    check(&doc, "state_shares(qc)", &state("starved"), 45.0 / 55.0);
    for s in ["idle", "blocked", "down"] {
        check(&doc, "state_shares(qc)", &state(s), 0.0);
    }
    // Never `setup`: an Inspection's states are five.
    assert_eq!(metric(&doc, "state_shares(qc)").values.len(), 5);
    check(&doc, "utilization(weld)", &[], 10.0 / 55.0);
    check(&doc, "lead_time(sink)", &[("statistic", "mean")], 240.0);
    check(&doc, "lead_time(sink)", &[("statistic", "max")], 240.0);
}

/// `rework_rate: 100%` with `max_reworks: 2`, horizon 58 min: each part is inspected at
/// 11–12 and 13–14 (rework, rework) and 15–16, where a third rework would pass the
/// limit, so it is scrapped. p1 to p5 end at 16, 26, 36, 46 and 56: 15 outcomes, 10
/// rework and 5 scrap; nothing is delivered. qc is busy 3 min per part, 15 of 58.
#[test]
fn a_limited_rework_is_counted_as_scrap() {
    let doc = result(
        "limited",
        &line(
            "{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, \
             max_reworks: 2}",
            "58min",
        ),
    );
    outcomes(&doc, [0, 10, 5]);
    check(&doc, "scrapped(qc)", &[], 5.0);
    check(&doc, "delivered(sink)", &[], 0.0);
    check(&doc, "utilization(qc)", &[], 15.0 / 58.0);
}

/// `scrap_rate: 100%`, horizon 55 min: p1 to p5 are scrapped at 12, 22, 32, 42 and 52.
#[test]
fn every_part_scrapped_is_one_outcome() {
    let doc = result(
        "scrap",
        &line(
            "{id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 100%}",
            "55min",
        ),
    );
    outcomes(&doc, [0, 0, 5]);
    check(&doc, "scrapped(qc)", &[], 5.0);
    check(&doc, "delivered(sink)", &[], 0.0);
}

/// With nothing inspected, `inspected` has all four rows at 0 and `outcome_shares` is
/// undefined, left out as a lead time with no part is (ADR-0025 §2).
#[test]
fn nothing_inspected_gives_zero_counts_and_no_shares() {
    let doc = result(
        "nothing",
        &line(
            "{id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 100%}",
            "5min",
        ),
    );
    let inspected = metric(&doc, "inspected(qc)");
    assert_eq!(inspected.values.len(), 4);
    for row in &inspected.values {
        assert_eq!(row.value.as_f64(), Some(0.0), "{row:?}");
    }
    assert!(
        doc.metrics
            .iter()
            .all(|m| m.name != "outcome_shares(qc)" || m.values.is_empty())
    );
}

/// Line C's throughput against its closed form. Source every 30 s, weld 45 s, qc 40 s
/// with every part reworked once and passed on its retest: welding is the bottleneck,
/// always busy once the first part is in, and each good part costs it two passes, 90 s.
/// So in 10 h it delivers C × (1 − r) with C = 800 passes and r = ½ of them rework:
/// about 400 parts, less the ones still in the line at the end (at most the two passes
/// in progress and the part waiting at qc).
#[test]
fn line_c_throughput_matches_its_closed_form() {
    let doc = result(
        "line-c",
        "format: \"1.0\"\nmodel: {name: line-c}\n\
         experiment: {type: terminating, horizon: 10h}\n\
         components:\n\
         - {id: source, type: Source, interarrival: 30s}\n\
         - {id: weld, type: Machine, cycle_time: 45s}\n\
         - {id: qc, type: Inspection, inspection_time: 40s, rework_rate: 100%, rework_to: weld, \
         retest: {scrap_rate: 0%, rework_rate: 0%}}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, weld, qc, sink]]\n",
    );
    let delivered = value(&doc, "delivered(sink)", &[]);
    assert!((397.0..=400.0).contains(&delivered), "{delivered}");
    let passes = value(&doc, "inspected(qc)", &[]);
    // Half of qc's outcomes are reworks, within the parts reworked and not yet retested
    // at the end: one at welding, one waiting for it.
    let reworks = value(&doc, "inspected(qc)", &[("outcome", "rework")]);
    assert!((passes - 2.0 * reworks).abs() <= 2.0, "{passes} {reworks}");
    assert!(value(&doc, "utilization(weld)", &[]) > 0.99);
}

/// A repair bench beside the line (ADR-0053), two variants in turn, horizon 55 min.
///
/// `basic` at 10 min: tested 10–11, passes, delivered at 11. `premium` at 20: tested
/// 20–23, fails its first test for certain; at the bench 23–28; tested again 28–31 and
/// passes its retest, delivered at 31. `basic` at 30 waits in the Source from 30 to 31,
/// is tested 31–32 and delivered at 32; the Source's next interval starts at 31.
/// `premium` at 41: 41–44, 44–49, 49–52, delivered at 52. `basic` at 51 waits until 52,
/// tested 52–53, delivered at 53.
///
/// So the test decides 7 outcomes, 5 passed and 2 rework, and is busy 3 × 1 + 4 × 3 =
/// 15 min; the bench is busy 2 × 5 = 10 min and never blocked. A lead time starts when
/// the unit leaves the Source (ADR-0025 §1): 1, 11, 1, 11 and 1 min, 25 in all. In the bench's line is one unit for 10 min.
#[test]
fn a_repair_bench_beside_the_line_matches_hand_counts() {
    let doc = result(
        "bench",
        "format: \"1.0\"\nmodel: {name: bench}\n\
         experiment: {type: terminating, horizon: 55min}\n\
         components:\n\
         - {id: source, type: Source, interarrival: 10min, sequence: [basic, premium]}\n\
         - {id: qc, type: Inspection, inspection_time: 1min, inspection_time_by_variant: {premium: 3min}, \
         rework_rate: 0%, rework_rate_by_variant: {premium: 100%}, rework_to: repair, \
         retest: {scrap_rate: 0%, rework_rate: 0%}}\n\
         - {id: repair, type: Machine, cycle_time: 5min}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, qc, sink], [repair, qc]]\n",
    );
    outcomes(&doc, [5, 2, 0]);
    check(&doc, "delivered(sink)", &[], 5.0);
    check(&doc, "utilization(qc)", &[], 15.0 / 55.0);
    check(&doc, "utilization(repair)", &[], 10.0 / 55.0);
    check(&doc, "wip(repair)", &[], 10.0 / 55.0);
    let bench = |state| [("resource", "repair"), ("state", state)];
    check(&doc, "state_shares(repair)", &bench("busy"), 10.0 / 55.0);
    check(&doc, "state_shares(repair)", &bench("blocked"), 0.0);
    check(
        &doc,
        "lead_time(sink)",
        &[("statistic", "mean")],
        60.0 * 25.0 / 5.0,
    );
    check(&doc, "lead_time(sink)", &[("statistic", "max")], 660.0);
}
