//! The orders in a result (ADR-0056 §3 to §5): when an order is complete, which are on
//! time, late, open or not due, the experiment's rows, and the what-if on them. Models
//! with constant times draw nothing, so their timelines are counted by hand in the
//! comment by each test.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;

use proptest::prelude::*;
use rstest::rstest;
use support::{TempDir, run_text};
use taktsim_components::{FlowMessage, standard};
use taktsim_core::Disposal;
use taktsim_core::random::{Stream, StreamKey};
use taktsim_model::{Encode, Format};
use taktsim_run::text::{self, Detail};
use taktsim_run::{
    AccuracyKind, Metric, MetricValue, ResultDocument, RunRequest, RunResponse, Store, StoredId,
    WhatIfRequest, WhatIfResponse, parse_what_if_args, what_if,
};
use taktsim_stats::{ConfidenceInterval, ConfidenceLevel};
use taktsim_trace::{Record, TraceReader};

/// Monday 2 March 2026 at 06:00 in UTC, over `horizon`.
fn model(horizon: &str, orders: &[&str], rest: &str) -> String {
    let list: Vec<String> = orders.iter().map(|o| format!("  - {{{o}}}\n")).collect();
    let list = list.concat();
    format!(
        "format: \"1.0\"\nmodel: {{name: orders, seed: 1}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00Z\", horizon: {horizon}}}\n\
         orders:\n{list}{rest}"
    )
}

/// One machine of 10 min after a Source of orders.
const LINE: &str = "components:\n\
    \x20 - {id: source, type: Source, releases: orders}\n\
    \x20 - {id: weld, type: Machine, cycle_time: 10min}\n\
    \x20 - {id: sink, type: Sink}\n\
    flow: [[source, weld, sink]]\n";

#[allow(clippy::panic)] // Test helper.
fn response(yaml: &str, seeds: &[u64], store: &Store) -> RunResponse {
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    run_text(yaml, &request, store).unwrap_or_else(|failure| panic!("{failure:?}\n{yaml}"))
}

fn result(yaml: &str, seeds: &[u64]) -> ResultDocument {
    let dir = TempDir::new();
    response(yaml, seeds, &dir.store()).result
}

/// The rows of a metric: the label after its key (`mean`, `W10-1`, `late`), `""` for the
/// one without labels.
fn rows(metrics: &[Metric], name: &str) -> Vec<(String, f64)> {
    metrics
        .iter()
        .filter(|m| m.name == name)
        .flat_map(|m| &m.values)
        .map(|v| (word(v), v.value.as_f64().unwrap_or(f64::NAN)))
        .collect()
}

fn word(value: &MetricValue) -> String {
    let labels = value.labels.iter().flatten();
    labels.map(|(_, word)| word.as_str()).collect()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn row<'a>(metrics: &'a [Metric], name: &str, wanted: &str) -> &'a MetricValue {
    let mut values = metrics
        .iter()
        .filter(|m| m.name == name)
        .flat_map(|m| &m.values);
    values.find(|v| word(v) == wanted).unwrap()
}

/// The units a row says are left, if it says so.
fn left(value: &MetricValue) -> Option<f64> {
    value.accuracy.iter().find_map(|a| match &a.kind {
        AccuracyKind::Censored { units_inside, .. } => Some(*units_inside),
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Binomial { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    })
}

fn named(rows: &[(&str, f64)]) -> Vec<(String, f64)> {
    rows.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect()
}

/// `a`: 3 parts from midnight, done at 06:30, due 06:20: 600 s late. `b`: 2 parts from
/// 07:00, done at 07:20, due 07:30: 600 s early. `c`: 1 part from 08:00, done at 08:10,
/// due that day, so at midnight, 15 h 50 min early. `d`: 1 part from 09:00, done at
/// 09:10, due the day after the end of the run.
const FOUR: [&str; 4] = [
    "id: a, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-02T06:20\"",
    "id: b, quantity: 2 parts, release: \"2026-03-02T07:00\", due: \"2026-03-02T07:30\"",
    "id: c, quantity: 1 parts, release: \"2026-03-02T08:00\", due: \"2026-03-02\"",
    "id: d, quantity: 1 parts, release: \"2026-03-02T09:00\", due: \"2026-03-03\"",
];

#[test]
fn every_metric_of_the_orders_by_hand() {
    let result = result(&model("24h", &FOUR, LINE), &[]);
    let m = &result.metrics;
    assert_eq!(
        rows(m, "order_status()"),
        named(&[
            ("on_time", 2.0),
            ("late", 1.0),
            ("open", 0.0),
            ("not_due", 1.0)
        ])
    );
    assert_eq!(
        rows(m, "order_on_time()"),
        named(&[("", 2.0 / 3.0), ("a", 0.0), ("b", 1.0), ("c", 1.0)])
    );
    // (600 − 600 − 57,000) / 3.
    assert_eq!(
        rows(m, "order_lateness()"),
        named(&[
            ("mean", -19_000.0),
            ("max", 600.0),
            ("a", 600.0),
            ("b", -600.0),
            ("c", -57_000.0),
        ])
    );
    assert_eq!(
        rows(m, "order_completion()"),
        named(&[
            ("max", 11_400.0),
            ("a", 1_800.0),
            ("b", 4_800.0),
            ("c", 7_800.0),
            ("d", 11_400.0),
        ])
    );
    // From the release date, which for `a` is 6 h before the start.
    assert_eq!(
        rows(m, "order_lead_time()"),
        named(&[
            ("mean", (23_400.0 + 1_200.0 + 600.0 + 600.0) / 4.0),
            ("max", 23_400.0),
            ("a", 23_400.0),
            ("b", 1_200.0),
            ("c", 600.0),
            ("d", 600.0),
        ])
    );
    assert_eq!(rows(m, "order_scrapped()"), named(&[("", 0.0)]));
    for name in [
        "order_lateness()",
        "order_lead_time()",
        "order_completion()",
    ] {
        assert_eq!(
            left(&m.iter().find(|x| x.name == name).unwrap().values[0]),
            None
        );
    }
}

#[test]
fn an_order_on_its_due_date_is_on_time_and_one_due_at_the_end_is_judged() {
    // Done at 06:30 and at 07:00, the end of the run.
    let orders = [
        "id: a, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-02T06:30\"",
        "id: b, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-02T07:00\"",
        "id: c, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-02T07:01\"",
    ];
    let result = result(&model("1h", &orders, LINE), &[]);
    assert_eq!(
        rows(&result.metrics, "order_on_time()"),
        named(&[("", 1.0), ("a", 1.0), ("b", 1.0)])
    );
    assert_eq!(
        rows(&result.metrics, "order_status()")[3],
        ("not_due".to_owned(), 1.0)
    );
}

#[test]
fn an_open_order_is_late_up_to_the_end_and_says_what_is_left() {
    // At 06:55, 5 of `a`'s 10 are done, one is in the machine and 4 are not released.
    // `b` is due and waits behind it, whole.
    let orders = [
        "id: a, quantity: 10 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T06:30\"",
        "id: b, quantity: 2 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T06:50\"",
        "id: c, quantity: 7 parts, release: \"2026-03-02T08:00\", due: \"2026-03-02T09:00\"",
    ];
    let dir = TempDir::new();
    let response = response(&model("55min", &orders, LINE), &[], &dir.store());
    let m = &response.result.metrics;
    assert_eq!(
        rows(m, "order_status()"),
        named(&[
            ("on_time", 0.0),
            ("late", 0.0),
            ("open", 2.0),
            ("not_due", 1.0)
        ])
    );
    assert_eq!(
        rows(m, "order_lateness()"),
        named(&[
            ("mean", 900.0),
            ("max", 1_500.0),
            ("a", 1_500.0),
            ("b", 300.0)
        ])
    );
    let units = |word: &str| left(row(m, "order_lateness()", word));
    assert_eq!(
        (units("a"), units("b"), units("mean"), units("max")),
        (Some(5.0), Some(2.0), Some(7.0), Some(7.0))
    );
    // On time is exactly 0, whatever comes after the end.
    assert_eq!(left(row(m, "order_on_time()", "a")), None);
    // Nothing is complete, so these two have no rows.
    assert_eq!(rows(m, "order_completion()"), []);
    assert_eq!(rows(m, "order_lead_time()"), []);

    let registry = standard().unwrap();
    let text = text::run(&response, &registry, Detail::Plain);
    for line in [
        "Orders on time  0 of the 2 due (0 %); 1 more due after the end",
        "a           25 min so far, 5 parts left",
        "b           5 min so far, 2 parts left",
        "2 orders due were not finished at the end: they count as not on time, and are later than \
         shown.",
    ] {
        assert!(text.contains(line), "no `{line}` in\n{text}");
    }
}

#[test]
fn an_order_not_finished_and_not_due_is_said_to_be_left_out() {
    // `huge` is under way at the end and due next week: no value is about it alone.
    let orders = [
        "id: quick, quantity: 5 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T07:00\"",
        "id: huge, quantity: 5000 parts, release: \"2026-03-02T06:00\", due: \"2026-03-09\"",
    ];
    let dir = TempDir::new();
    let one = response(&model("10h", &orders, LINE), &[], &dir.store());
    let registry = standard().unwrap();
    for detail in [Detail::Plain, Detail::Full] {
        let text = text::run(&one, &registry, detail);
        let note = "The time from release to finish leaves out the orders that were released and \
                    not finished at the end.";
        assert!(text.contains(note), "{text}");
        assert!(!text.contains("due were not finished"), "{text}");
    }
    let details = text::run(&one, &registry, Detail::Full);
    assert!(
        details.contains("and 1 more, due after the end and not finished"),
        "{details}"
    );
}

#[test]
fn a_run_before_every_due_date_judges_none() {
    let orders = ["id: a, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-04\""];
    let dir = TempDir::new();
    let response = response(&model("1h", &orders, LINE), &[], &dir.store());
    let m = &response.result.metrics;
    assert_eq!(rows(m, "order_on_time()"), []);
    assert_eq!(rows(m, "order_lateness()"), []);
    assert_eq!(rows(m, "order_completion()").len(), 2);
    let text = text::run(&response, &standard().unwrap(), Detail::Plain);
    assert!(text.contains("none is due before the end"), "{text}");
}

/// Cartons of 4 bottles and a lid: the bottles come by order, the lids whenever the
/// packer takes one.
const PACK: &str = "materials:\n\
    \x20 - {id: bottle, unit: parts}\n\
    \x20 - {id: lid, unit: parts}\n\
    products:\n\
    \x20 - {id: carton, bom: [{material: bottle, qty: 4 parts}, {material: lid, qty: 1 parts}]}\n\
    components:\n\
    \x20 - {id: bottles, type: Source, material: bottle, releases: orders}\n\
    \x20 - {id: lids, type: Source, material: lid}\n\
    \x20 - {id: pack, type: Assembly, produces: carton, cycle_time: 10min}\n\
    \x20 - {id: sink, type: Sink}\n\
    flow: [[bottles, pack, sink], [lids, pack]]\n";

#[test]
fn a_unit_of_two_orders_belongs_to_both() {
    // 6 bottles of `a` and 6 of `b`, which name the bottle: cartons of 4 `a`, of 2 `a`
    // and 2 `b`, and of 4 `b`, done at 06:10, 06:20 and 06:30. `a` is complete with the
    // second, `b` with the third.
    let orders = [
        "id: a, product: bottle, quantity: 6 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T06:15\"",
        "id: b, product: bottle, quantity: 6 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T06:45\"",
    ];
    let dir = TempDir::new();
    let response = response(&model("1h", &orders, PACK), &[], &dir.store());
    let m = &response.result.metrics;
    assert_eq!(
        rows(m, "order_completion()"),
        named(&[("max", 1_800.0), ("a", 1_200.0), ("b", 1_800.0)])
    );
    // A fourth carton has its lid and no bottles: the line is at rest, and that is a
    // whole result.
    let result = &response.result;
    assert!(result.complete);
    assert_eq!(result.runs[0].stop_reason, "standstill");
    let text = text::run(&response, &standard().unwrap(), Detail::Plain);
    assert!(
        text.contains("The line came to rest with 1 part left in it: nothing more could move."),
        "{text}"
    );
}

#[test]
fn a_carton_that_never_fills_leaves_its_order_open() {
    // 7 bottles: one carton, and 3 that wait for a fourth.
    let orders = [
        "id: a, product: bottle, quantity: 7 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T06:30\"",
    ];
    let result = result(&model("2h", &orders, PACK), &[]);
    assert_eq!(result.runs[0].stop_reason, "standstill");
    let m = &result.metrics;
    assert_eq!(rows(m, "order_status()")[2], ("open".to_owned(), 1.0));
    assert_eq!(rows(m, "order_lateness()")[2], ("a".to_owned(), 5_400.0));
    assert_eq!(left(row(m, "order_lateness()", "a")), Some(3.0));
}

/// D8: both orders are finished at 06:55 and 07:45, before they are due, but one part of
/// `a` was scrapped (the seed was chosen for that): on time, and not in full.
#[test]
fn an_order_delivered_short_is_on_time_and_not_in_full() {
    let orders = [
        "id: a, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02T08:00\"",
        "id: b, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02T08:00\"",
        "id: c, quantity: 1 parts, release: \"2026-03-02T09:00\", due: \"2026-03-04\"",
    ];
    let rest = LINE.replace(
        "flow: [[source, weld, sink]]",
        "  - {id: check, type: Inspection, inspection_time: 5min, scrap_rate: 10%}\nflow: [[source, weld, check, sink]]",
    );
    let dir = TempDir::new();
    let response = response(&model("24h", &orders, &rest), &[SHORT], &dir.store());
    let m = &response.result.metrics;
    assert_eq!(rows(m, "order_scrapped()"), named(&[("", 1.0), ("a", 1.0)]));
    assert_eq!(
        rows(m, "order_on_time()"),
        named(&[("", 1.0), ("a", 1.0), ("b", 1.0)])
    );
    assert_eq!(
        rows(m, "order_on_time_in_full()"),
        named(&[("", 0.5), ("a", 0.0), ("b", 1.0)])
    );
    let plain = text::run(&response, &standard().unwrap(), Detail::Plain);
    assert!(plain.contains("2 of the 2 due (100 %)"), "{plain}");
    let line = plain
        .lines()
        .find(|line| line.starts_with("On time and in full"))
        .unwrap();
    assert!(line.ends_with("1 of the 2 due (50 %)"), "{line}");
    let full = text::run(&response, &standard().unwrap(), Detail::Full);
    let row = |id: &str| -> Vec<&str> {
        let row = full.lines().find(|line| line.starts_with(id)).unwrap();
        row.split_whitespace().take(3).collect()
    };
    assert_eq!(row("a  "), ["a", "yes", "no"], "{full}");
    assert_eq!(row("b  "), ["b", "yes", "yes"], "{full}");
    assert_eq!(row("c  "), ["c", "not", "due"], "{full}");
}

/// A seed with which the inspection above scraps one part of `a` and none of `b`.
const SHORT: u64 = 5;

/// A result that 0.3 stored has the old names: it is read under the new ones, compares
/// with a new one and stays as it is on disk.
#[test]
fn a_result_stored_under_the_old_names_reads_as_a_new_one() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&drawing("16min"), &seeds(5), &store);
    let faster = stored(&drawing("8min"), &seeds(5), &store);
    let metrics = ["order_on_time()", "order_completion()[order=o1]"];
    let targets = ["order_lateness()[order=o3] <= 0s"];
    let new = ask(&store, [&base, &faster], &metrics, &targets).result;

    let StoredId::Experiment(id) = &base else {
        unreachable!("an experiment")
    };
    let mut files = Vec::new();
    find(store.root(), "result.json", &mut files);
    let path = files
        .into_iter()
        .find(|path| path.to_string_lossy().contains(&id.to_string()))
        .unwrap();
    let mut old = std::fs::read_to_string(&path).unwrap();
    for (before, now) in taktsim_components::RENAMED_KPIS {
        assert!(old.contains(&format!("\"{now}()\"")));
        old = old.replace(&format!("\"{now}()\""), &format!("\"{before}()\""));
    }
    std::fs::write(&path, &old).unwrap();
    assert_eq!(
        ask(&store, [&base, &faster], &metrics, &targets).result,
        new
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), old);

    // Nor did 0.3 have the share in full: asked for it, a what-if suggests no other.
    let in_full = "\"order_on_time_in_full()\"";
    assert!(old.contains(in_full));
    std::fs::write(&path, old.replace(in_full, "\"another()\"")).unwrap();
    let (metrics, _) = parse_what_if_args::<_, &str>(&["order_on_time_in_full()"], &[]).unwrap();
    let request = WhatIfRequest {
        base: &base,
        other: Some(&faster),
        metrics: &metrics,
        targets: &[],
    };
    let failure = what_if(&standard().unwrap(), &store, &request).unwrap_err();
    let line = &failure.diagnostics[0];
    assert!(
        line.message.contains("run its model again"),
        "{}",
        line.message
    );
    assert_eq!(line.example, None);
}

/// The files called `name` below `dir`.
#[allow(clippy::unwrap_used)] // Test helper.
fn find(dir: &std::path::Path, name: &str, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find(&path, name, found);
        } else if path.ends_with(name) {
            found.push(path);
        }
    }
}

#[test]
fn a_what_if_asked_for_an_old_name_says_the_new_one() {
    let dir = TempDir::new();
    let store = dir.store();
    let run = stored(&drawing("16min"), &seeds(3), &store);
    let (metrics, targets) = parse_what_if_args(
        &["lateness()[order=o3]", "completion()"],
        &["on_time() >= 95%"],
    )
    .unwrap();
    let request = WhatIfRequest {
        base: &run,
        other: Some(&run),
        metrics: &metrics,
        targets: &targets,
    };
    let failure = what_if(&standard().unwrap(), &store, &request).unwrap_err();
    let examples: Vec<Option<&str>> = failure
        .diagnostics
        .iter()
        .map(|line| line.example.as_deref())
        .collect();
    for new in [
        "order_lateness()[order=o3]",
        "order_completion()",
        "order_on_time()",
    ] {
        assert!(examples.contains(&Some(new)), "{examples:?}");
    }
}

#[test]
fn a_model_without_orders_has_no_row_of_them() {
    let text = "format: \"1.0\"\nmodel: {name: plain}\nexperiment: {type: terminating, horizon: 1h}\n\
        components:\n  - {id: source, type: Source, interarrival: 10min}\n  - {id: sink, type: Sink}\n\
        flow: [[source, sink]]\n";
    let names = [
        "order_status()",
        "order_on_time()",
        "order_lateness()",
        "order_completion()",
    ];
    let result = result(text, &[]);
    assert!(
        result
            .metrics
            .iter()
            .all(|m| !names.contains(&m.name.as_str()) && !m.name.starts_with("order_"))
    );
}

/// A line that draws, with a station that scraps and a shift: twelve orders over a day.
fn drawing(mean: &str) -> String {
    let orders: Vec<String> = (0..12)
        .map(|i| {
            format!(
                "id: o{i}, quantity: 4 parts, release: \"2026-03-02T{:02}:00\", due: \"2026-03-02T{:02}:30\"",
                6 + i,
                7 + i
            )
        })
        .collect();
    let orders: Vec<&str> = orders.iter().map(String::as_str).collect();
    model(
        "13h",
        &orders,
        &format!(
            "components:\n\
             \x20 - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon], from: \"06:00\", to: \"20:00\"}}]}}\n\
             \x20 - {{id: source, type: Source, releases: orders}}\n\
             \x20 - {{id: weld, type: Machine, cycle_time: {{dist: exponential, mean: {mean}}}}}\n\
             \x20 - {{id: check, type: Inspection, inspection_time: 1min, scrap_rate: 10%}}\n\
             \x20 - {{id: sink, type: Sink}}\n\
             flow: [[source, weld, check, sink]]\n\
             shifts: [{{calendar: day, applies_to: [weld], work: pause}}]\n"
        ),
    )
}

fn seeds(n: u64) -> Vec<u64> {
    (1..=n).collect()
}

#[test]
fn an_experiment_gives_the_share_of_runs_with_its_interval() {
    let runs = 12;
    let yaml = drawing("14min");
    let all = result(&yaml, &seeds(runs));
    let single: Vec<ResultDocument> = (1..=runs).map(|seed| result(&yaml, &[seed])).collect();
    let of_runs = |name: &str, word: &str| -> Vec<Option<f64>> {
        single
            .iter()
            .map(|r| {
                rows(&r.metrics, name)
                    .into_iter()
                    .find(|(w, _)| w == word)
                    .map(|(_, v)| v)
            })
            .collect()
    };
    #[allow(clippy::cast_precision_loss)]
    let mean = |values: &[Option<f64>]| {
        let values: Vec<f64> = values.iter().flatten().copied().collect();
        values.iter().sum::<f64>() / values.len() as f64
    };
    for name in [
        "order_status()",
        "order_on_time()",
        "order_on_time_in_full()",
        "order_lateness()",
        "order_lead_time()",
    ] {
        for (word, value) in rows(&all.metrics, name) {
            let expected = mean(&of_runs(name, &word));
            assert!(
                (value - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                "{name} {word}: {value}, not {expected}"
            );
        }
    }
    // Per order the share has the interval of a share; over the list, of a mean.
    let mut between = 0;
    for i in 0..12 {
        let value = row(&all.metrics, "order_on_time()", &format!("o{i}"));
        let share = value.value.as_f64().unwrap();
        assert_eq!(value.accuracy.len(), 1);
        let AccuracyKind::Binomial { interval, stopping } = &value.accuracy[0].kind else {
            unreachable!("{:?}", value.accuracy);
        };
        assert!(interval.lower <= share && share <= interval.upper);
        assert!(interval.lower < interval.upper && stopping.is_none());
        between += usize::from(share > 0.0 && share < 1.0);
    }
    assert!(between > 3, "the runs differ on {between} orders");
    assert!(matches!(
        row(&all.metrics, "order_on_time()", "").accuracy[0].kind,
        AccuracyKind::Sampling(_)
    ));
    // The units left are the mean over the runs, 0 where the orders were complete.
    #[allow(clippy::cast_precision_loss)]
    for word in ["mean", "o10", "o11"] {
        let units: Vec<Option<f64>> = single
            .iter()
            .map(|r| left(row(&r.metrics, "order_lateness()", word)))
            .collect();
        let expected = units
            .iter()
            .any(Option::is_some)
            .then(|| units.iter().flatten().sum::<f64>() / runs as f64);
        let found = left(row(&all.metrics, "order_lateness()", word));
        assert_eq!(found.is_some(), expected.is_some(), "{word}");
        if let (Some(found), Some(expected)) = (found, expected) {
            assert!((found - expected).abs() < 1e-12, "{word}");
        }
    }
    // A shift has no rows of the orders, and the run has.
    let shifts = all.shifts.as_ref().unwrap();
    assert!(
        shifts
            .iter()
            .flat_map(|s| &s.metrics)
            .all(|m| m.name != "order_on_time()")
    );
}

#[test]
fn the_view_names_the_late_orders_worst_first() {
    let dir = TempDir::new();
    let response = response(&drawing("16min"), &seeds(8), &dir.store());
    let registry = standard().unwrap();
    let plain = text::run(&response, &registry, Detail::Plain);
    let late: Vec<&str> = plain
        .lines()
        .skip_while(|line| !line.starts_with("Late order"))
        .skip(1)
        .take_while(|line| line.starts_with('o'))
        .collect();
    let times: Vec<usize> = late
        .iter()
        .map(|line| line.split_whitespace().nth(1).unwrap().parse().unwrap())
        .collect();
    assert!(!times.is_empty() && times.len() <= 10, "{plain}");
    assert!(times.windows(2).all(|pair| pair[0] >= pair[1]), "{plain}");
    let full = text::run(&response, &registry, Detail::Full);
    let every = full
        .lines()
        .skip_while(|line| !line.starts_with("Order  "))
        .skip(1)
        .take_while(|line| line.starts_with('o'))
        .count();
    assert_eq!(every, 12, "{full}");
}

#[allow(clippy::unwrap_used)] // Test helper.
fn stored(yaml: &str, seeds: &[u64], store: &Store) -> StoredId {
    StoredId::Experiment(response(yaml, seeds, store).result.experiment_id.unwrap())
}

#[allow(clippy::unwrap_used)] // Test helper.
fn ask(store: &Store, ids: [&StoredId; 2], metrics: &[&str], targets: &[&str]) -> WhatIfResponse {
    let (metrics, targets) = parse_what_if_args(metrics, targets).unwrap();
    let request = WhatIfRequest {
        base: ids[0],
        other: Some(ids[1]),
        metrics: &metrics,
        targets: &targets,
    };
    what_if(&standard().unwrap(), store, &request).unwrap()
}

#[test]
fn a_what_if_judges_the_share_on_time_only_where_the_runs_are_paired() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&drawing("16min"), &seeds(20), &store);
    let faster = stored(&drawing("8min"), &seeds(20), &store);
    let asked = [
        "order_on_time()",
        "order_lateness()[statistic=mean]",
        "order_on_time()[order=o11]",
    ];
    let targets = ["order_on_time() >= 95%", "order_lateness()[order=o3] <= 0s"];
    let paired = ask(&store, [&base, &faster], &asked, &targets);
    let document = &paired.result;
    // Without an order's name, the share over the list and no row per order.
    let found: Vec<(String, &str, &str, Option<&str>)> = document
        .values
        .iter()
        .map(|v| {
            (
                v.labels.0.values().cloned().collect::<String>(),
                v.verdict.as_str(),
                v.claim.as_str(),
                v.claim_reason.as_deref(),
            )
        })
        .collect();
    let share = Some("share_of_orders");
    assert_eq!(
        found,
        [
            ("mean".to_owned(), "lower", "covered", None),
            (String::new(), "higher", "nominal", share),
            ("o11".to_owned(), "higher", "nominal", share),
        ]
    );
    assert_eq!(document.targets.len(), 2);
    let assumes = &document.error_rate.assumes;
    assert!(
        assumes.iter().any(|a| a.contains("orders on time")),
        "{assumes:?}"
    );
    let view = text::what_if(&paired, Detail::Plain);
    assert!(
        view.contains("Higher with the change: orders on time, "),
        "{view}"
    );
    assert!(view.contains("order o11 on time"), "{view}");
    assert!(view.contains("average lateness of an order, "), "{view}");
    // A share of orders is nominal however long the runs are, so nothing is said of long ones.
    let less_sure = "95 % sure is what the method aims for, not what it is shown to give, so they may be less sure than they say";
    assert!(view.contains(less_sure), "{view}");
    let counted = ask(
        &store,
        [&base, &faster],
        &["order_status()[status=late]"],
        &[],
    );
    let view = text::what_if(&counted, Detail::Plain);
    let answer = "number of orders finished late, 4 → 0, by 4.0 ± 1.2.";
    assert!(view.contains(answer), "{view}");

    let others: Vec<u64> = (101..=120).collect();
    let elsewhere = stored(&drawing("8min"), &others, &store);
    let unpaired = ask(&store, [&base, &elsewhere], &asked, &[]);
    for value in &unpaired.result.values {
        let judged = value.metric != "order_on_time()";
        assert_eq!(value.verdict != "not_judged", judged, "{}", value.metric);
    }
    let view = text::what_if(&unpaired, Detail::Plain);
    assert!(view.contains("without the same seeds in both"), "{view}");
}

/// What the trace alone says of each order: its units released, scrapped and delivered,
/// and when its last unit left, by a second count beside the engine's own.
#[derive(Debug, Default, Clone)]
struct Seen {
    released: u64,
    scrapped: u64,
    delivered: u64,
    last: u64,
}

#[allow(clippy::unwrap_used)] // Test helper.
fn seen(response: &RunResponse, store: &Store, orders: usize) -> Vec<Seen> {
    let trace = response.result.runs[0].trace.as_ref().unwrap();
    let file = File::open(store.root().join(&trace.path)).unwrap();
    let reader = TraceReader::<_, FlowMessage>::new(BufReader::new(file)).unwrap();
    let mut of = BTreeMap::new();
    let mut all = vec![Seen::default(); orders];
    for record in reader {
        match record.unwrap() {
            Record::Note {
                message: FlowMessage::Released { item, order },
                ..
            } => {
                all[order as usize].released += 1;
                of.insert(item, order as usize);
            }
            Record::ItemDisposed {
                time, item, how, ..
            } => {
                let order = &mut all[of[&item]];
                order.last = time.as_nanos();
                match how {
                    Disposal::Delivered => order.delivered += 1,
                    Disposal::Scrapped => order.scrapped += 1,
                    Disposal::Consumed => unreachable!("no assembly"),
                }
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    all
}

fn clock(minutes: u64) -> String {
    let minutes = minutes + 360;
    format!(
        "2026-03-{:02}T{:02}:{:02}",
        2 + minutes / 1440,
        minutes / 60 % 24,
        minutes % 60
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever the list, the line and the scrap: every number agrees with a second count
    /// of the trace, and each order is exactly one of on time, late, open and not due.
    #[test]
    fn the_orders_agree_with_a_count_of_the_trace(
        list in proptest::collection::vec((1_u64..6, 0_u64..600, 0_u64..400), 1..12),
        horizon in 60_u64..900,
        seed in 0_u64..1000,
    ) {
        let lines: Vec<String> = list
            .iter()
            .enumerate()
            .map(|(i, (quantity, release, slack))| format!(
                "id: \"{i}\", quantity: {quantity} parts, release: \"{}\", due: \"{}\"",
                clock(*release),
                clock(release + slack)
            ))
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let rest = "components:\n\
            \x20 - {id: source, type: Source, releases: orders}\n\
            \x20 - {id: queue, type: Buffer, capacity: 3 parts}\n\
            \x20 - {id: weld, type: Machine, cycle_time: {dist: exponential, mean: 15min}, capacity: 2 parts}\n\
            \x20 - {id: check, type: Inspection, inspection_time: 1min, scrap_rate: 40%}\n\
            \x20 - {id: sink, type: Sink}\n\
            flow: [[source, queue, weld, check, sink]]\n";
        let dir = TempDir::new();
        let store = dir.store();
        let response = response(&model(&format!("{horizon}min"), &lines, rest), &[seed], &store);
        let orders = seen(&response, &store, list.len());
        let m = &response.result.metrics;
        let row = |name: &str, i: usize| {
            rows(m, name).into_iter().find(|(w, _)| *w == i.to_string()).map(|(_, v)| v)
        };
        #[allow(clippy::cast_precision_loss)]
        let seconds = |nanos: u64| nanos as f64 / 1e9;
        #[allow(clippy::cast_precision_loss)]
        let minutes = |m: u64| (m * 60) as f64;
        let mut counts = [0.0; 4];
        let mut in_full = 0.0;
        for (i, ((quantity, release, slack), order)) in list.iter().zip(&orders).enumerate() {
            let due = release + slack;
            let gone = order.scrapped + order.delivered;
            prop_assert!(order.released <= *quantity);
            let done = (gone == *quantity && order.delivered > 0).then_some(order.last);
            let took = done.map(|at| seconds(at - release * 60_000_000_000));
            let done = done.map(seconds);
            prop_assert_eq!(row("order_completion()", i), done);
            prop_assert_eq!(row("order_lead_time()", i), took);
            #[allow(clippy::cast_precision_loss)]
            let scrapped = (order.scrapped > 0).then_some(order.scrapped as f64);
            prop_assert_eq!(row("order_scrapped()", i), scrapped);
            let status = if due > horizon {
                prop_assert_eq!(row("order_on_time()", i), None);
                prop_assert_eq!(row("order_on_time_in_full()", i), None);
                prop_assert_eq!(row("order_lateness()", i), None);
                3
            } else {
                let status = match done {
                    Some(at) if at <= minutes(due) => 0,
                    Some(_) => 1,
                    None => 2,
                };
                prop_assert_eq!(row("order_on_time()", i), Some(if status == 0 { 1.0 } else { 0.0 }));
                let full = status == 0 && order.delivered == *quantity;
                in_full += f64::from(u8::from(full));
                let found = row("order_on_time_in_full()", i);
                prop_assert_eq!(found, Some(if full { 1.0 } else { 0.0 }));
                let late = done.unwrap_or(minutes(horizon)) - minutes(due);
                let found = row("order_lateness()", i).unwrap();
                prop_assert!((found - late).abs() < 1e-6, "{} is not {}", found, late);
                status
            };
            counts[status] += 1.0;
        }
        let statuses: Vec<f64> = rows(m, "order_status()").into_iter().map(|(_, v)| v).collect();
        prop_assert_eq!(statuses, counts);
        let judged: f64 = counts[..3].iter().sum();
        let share = rows(m, "order_on_time()").first().map(|(_, v)| *v);
        prop_assert_eq!(share, (judged > 0.0).then(|| counts[0] / judged));
        let share = rows(m, "order_on_time_in_full()").first().map(|(_, v)| *v);
        prop_assert_eq!(share, (judged > 0.0).then(|| in_full / judged));
        // Every row names an order of the list, once.
        let names: Vec<String> = rows(m, "order_lateness()").into_iter().skip(2).map(|(w, _)| w).collect();
        prop_assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
    }
}

/// `minutes` after Monday 2 March 2026 at 00:00, as a local date and time.
fn date(minutes: u64) -> String {
    let mut day = 1 + minutes / 1440 + 31 + 28;
    let mut year = 2026;
    let lengths = |year: u64| {
        let february = if year.is_multiple_of(4) { 29 } else { 28 };
        [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    while day >= lengths(year).iter().sum() {
        day -= lengths(year).iter().sum::<u64>();
        year += 1;
    }
    let mut month = 0;
    while day >= lengths(year)[month] {
        day -= lengths(year)[month];
        month += 1;
    }
    format!(
        "{year}-{:02}-{:02}T{:02}:{:02}",
        month + 1,
        day + 1,
        minutes / 60 % 24,
        minutes % 60
    )
}

/// M/M/1 with one unit per order: an order due `allowance` after its release is late
/// exactly if its unit stays longer, and the time in an M/M/1 queue is exponential with
/// rate μ − λ, so the share on time is 1 − e^(−(μ−λ)·allowance). The arrivals are a
/// Poisson stream drawn here and rounded to the minute of a date, small beside the mean
/// service of an hour. Seeds fixed on 2026-12-22.
#[rstest]
#[case::rho50(0.5, 120)]
#[case::rho70(0.7, 240)]
#[case::rho80(0.8, 600)]
fn the_share_on_time_of_an_mm1_queue_is_the_theory(#[case] rho: f64, #[case] allowance: u64) {
    const ORDERS: usize = 2_500;
    let shares: Vec<f64> = (1..=24_u64)
        .map(|seed| {
            let key = StreamKey::new("test", "arrivals");
            let mut stream = Stream::new(seed, key);
            let mut at = 1_440.0;
            let lines: Vec<String> = (0..ORDERS)
                .map(|i| {
                    at -= libm::log(stream.next_open01()) * 60.0 / rho;
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let release = at as u64;
                    let (from, due) = (date(release), date(release + allowance));
                    format!("id: o{i}, quantity: 1 parts, release: \"{from}\", due: \"{due}\"")
                })
                .collect();
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            let queue = "components:\n\
                \x20 - {id: source, type: Source, releases: orders}\n\
                \x20 - {id: queue, type: Buffer, capacity: 2500 parts}\n\
                \x20 - {id: serve, type: Machine, cycle_time: {dist: exponential, mean: 1h}}\n\
                \x20 - {id: sink, type: Sink}\n\
                flow: [[source, queue, serve, sink]]\n";
            let result = result(&model("400d", &lines, queue), &[seed]);
            assert_eq!(rows(&result.metrics, "order_status()")[3].1, 0.0);
            rows(&result.metrics, "order_on_time()")[0].1
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let theory = 1.0 - libm::exp(-(1.0 - rho) * allowance as f64 / 60.0);
    let level = ConfidenceLevel::new(0.99).unwrap();
    let interval = ConfidenceInterval::from_values(&shares, level).unwrap();
    assert!(interval.half_width() < 0.035, "{interval:?}");
    assert!(
        interval.lower() <= theory && theory <= interval.upper(),
        "{theory} is not in {interval:?}"
    );
}

#[test]
fn a_date_counts_the_days_of_each_month() {
    assert_eq!(date(0), "2026-03-02T00:00");
    assert_eq!(date(29 * 1440 + 61), "2026-03-31T01:01");
    assert_eq!(date(30 * 1440), "2026-04-01T00:00");
    assert_eq!(date(304 * 1440 + 1439), "2026-12-31T23:59");
    assert_eq!(date(305 * 1440), "2027-01-01T00:00");
}

#[test]
fn a_file_of_orders_gives_the_run_of_the_same_list_in_the_model() {
    let dir = TempDir::new();
    let csv = "id,quantity,release,due\n\
        a,3,2026-03-02,2026-03-02T06:20\n\
        b,2,2026-03-02T07:00,2026-03-02T07:30\n\
        c,1,2026-03-02T08:00,2026-03-02\n\
        d,1,2026-03-02T09:00,2026-03-03\n";
    std::fs::write(dir.path().join("week.csv"), csv).unwrap();
    let inline = model("24h", &FOUR, LINE);
    let head = inline.find("orders:\n").unwrap();
    let rest = inline.find("components:").unwrap();
    let text = format!(
        "{}orders: {{from: week.csv}}\n{}",
        &inline[..head],
        &inline[rest..]
    );
    let main = dir.path().join("line.yaml");
    std::fs::write(&main, text).unwrap();
    let store = dir.store();
    let of_file = taktsim_run::run(
        &standard().unwrap(),
        taktsim_run::ModelSource::Path(&main),
        &RunRequest::new(),
        &store,
    )
    .unwrap()
    .result;
    let of_text = taktsim_run::run(
        &standard().unwrap(),
        taktsim_run::ModelSource::Text(&inline, Format::Yaml),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    assert!(
        of_text.reused,
        "the model hash holds the list, not where it was read"
    );
    assert_eq!(of_file.metrics, of_text.result.metrics);
}

/// Issue #219: the memory estimate counts the model's orders, so fewer replications run at
/// once. In 40 MiB fit two runs of 16 MiB, but
/// only one with 600 orders, which take 9 MiB more.
#[test]
fn a_model_with_many_orders_runs_fewer_at_once() {
    let at_once = |orders: usize| {
        let list: Vec<String> = (0..orders)
            .map(|i| format!("id: o{i}, quantity: 1 parts, release: \"2026-03-02T06:00\", due: \"2026-03-02T07:00\""))
            .collect();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        let text = model(
            "1h",
            &list,
            "components:\n\
             \x20 - {id: source, type: Source, releases: orders}\n\
             \x20 - {id: weld, type: Machine, cycle_time: {dist: exponential, mean: 5min}}\n\
             \x20 - {id: sink, type: Sink}\n\
             flow: [[source, weld, sink]]\n",
        );
        let dir = TempDir::new();
        let request = RunRequest {
            seeds: &seeds(3),
            max_memory_mib: std::num::NonZeroU64::new(40),
            ..RunRequest::new()
        };
        let response = run_text(&text, &request, &dir.store()).unwrap();
        response.progress.unwrap().at_once.unwrap().get()
    };
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    assert_eq!(at_once(1), cores.min(2));
    assert_eq!(at_once(600), 1);
}

/// The columns of a shift table can be told apart: a row per variant names its variant
/// (they all said "dispatch parts per hour" up to 0.3.0).
#[test]
fn no_two_columns_of_a_shift_table_have_the_same_heading() {
    let dir = TempDir::new();
    let yaml = include_str!("../../../benchmarks/models/order_week.yaml");
    let response = run_text(yaml, &RunRequest::new(), &dir.store()).unwrap();
    for detail in [Detail::Plain, Detail::Full] {
        let text = text::run(&response, &standard().unwrap(), detail);
        let mut lines = text.lines().skip_while(|l| !l.starts_with("Shifts of"));
        let heads: Vec<&str> = lines
            .nth(1)
            .unwrap()
            .split("  ")
            .map(str::trim)
            .filter(|head| !head.is_empty())
            .collect();
        assert_eq!(heads.len(), 7, "{heads:?}");
        assert_eq!(heads.iter().collect::<BTreeSet<_>>().len(), 7, "{heads:?}");
    }
    let plain = text::run(&response, &standard().unwrap(), Detail::Plain);
    assert!(plain.contains("dispatch parts per hour, still"), "{plain}");
}

/// Issue #219: an experiment keeps only the numbers of a counted run, and each of its rows
/// has the values and the units left of its runs' own results, in the shifts too.
#[test]
fn an_experiment_has_every_row_of_its_runs() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = include_str!("../../../benchmarks/models/order_week.yaml");
    let experiment = response(yaml, &seeds(4), &store).result;
    let runs: Vec<ResultDocument> = seeds(4)
        .iter()
        .map(|seed| response(yaml, &[*seed], &store).result)
        .collect();
    let metrics: Vec<&[Metric]> = runs.iter().map(|run| run.metrics.as_slice()).collect();
    let mut compared = rows_of_runs(&experiment.metrics, &metrics);
    for (position, shift) in experiment.shifts.unwrap().iter().enumerate() {
        let metrics: Vec<&[Metric]> = runs
            .iter()
            .map(|run| run.shifts.as_ref().unwrap()[position].metrics.as_slice())
            .collect();
        compared += rows_of_runs(&shift.metrics, &metrics);
    }
    assert!(compared > 500, "{compared} values");
}

/// Checks each row of `experiment` against the same row of `runs`, and that it lacks none
/// of theirs; how many values it compared.
#[allow(clippy::unwrap_used)] // Test helper.
fn rows_of_runs(experiment: &[Metric], runs: &[&[Metric]]) -> usize {
    fn find<'a>(metrics: &'a [Metric], name: &str, like: &MetricValue) -> Option<&'a MetricValue> {
        let metric = metrics.iter().find(|m| m.name == name)?;
        metric.values.iter().find(|v| v.labels == like.labels)
    }
    let mut compared = 0;
    for metric in experiment {
        for value in &metric.values {
            let each = value.per_replication.as_ref().unwrap();
            assert_eq!(each.values.len(), runs.len());
            let mut units = Vec::new();
            for (run, got) in runs.iter().zip(&each.values) {
                let got = got.and_then(taktsim_run::Scalar::as_f64);
                let Some(own) = find(run, &metric.name, value) else {
                    assert!(got.is_none_or(|v| v.to_bits() == 0), "{}", metric.name);
                    continue;
                };
                assert_eq!(got, own.value.as_f64(), "{} {:?}", metric.name, own.labels);
                units.push(left(own));
                compared += 1;
            }
            if metric.name.starts_with("order_") {
                let sum: f64 = units.iter().flatten().sum();
                let mean = sum / f64::from(u32::try_from(units.len()).unwrap());
                let mean = units.iter().any(Option::is_some).then_some(mean);
                assert_eq!(left(value), mean, "{} {:?}", metric.name, value.labels);
            }
        }
    }
    for run in runs {
        for metric in *run {
            for value in &metric.values {
                assert!(find(experiment, &metric.name, value).is_some());
            }
        }
    }
    compared
}

/// Issue #219: a result is written one row at a time, and its text is that of the whole
/// document's JSON value.
#[test]
fn a_result_written_row_by_row_is_the_text_of_its_json() {
    let same = |result: &ResultDocument| {
        let whole = result.encode().to_pretty() + "\n";
        assert!(result.to_text() == whole, "{whole}");
    };
    let yaml = include_str!("../../../benchmarks/models/order_week.yaml");
    same(&result(yaml, &[]));
    let mut experiment = result(yaml, &seeds(3));
    assert!(experiment.shifts.as_ref().is_some_and(|s| !s.is_empty()));
    same(&experiment);
    // Text that has to be escaped, and lists that are empty.
    experiment.stop_reason = "a \"word\",\n  \"metrics\": [] and \u{1}é".to_owned();
    experiment.metrics[0].name = "line\nend \\".to_owned();
    experiment.metrics[1].values.clear();
    experiment.shifts.as_mut().unwrap()[0].metrics.clear();
    same(&experiment);
    experiment.shifts = Some(Vec::new());
    experiment.metrics.clear();
    same(&experiment);
    experiment.shifts = None;
    same(&experiment);
}
