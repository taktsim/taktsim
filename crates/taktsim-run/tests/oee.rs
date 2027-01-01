//! OEE, setup share and setups on whole runs (ADR-0039, B9 for M18). The models with
//! constant times draw nothing, so their timelines are counted by hand in the comment
//! by each test; the fractions are written out, never taken from a run of the code.

mod support;

use std::num::{NonZeroU32, NonZeroU64};

use proptest::prelude::*;
use support::{TempDir, run_text};
use taktsim_model::Format;
use taktsim_run::{
    Accuracy, AccuracyKind, Budget, CompareRequest, Metric, MetricValue, ModelSource,
    ObservationSource, ResultDocument, RunRequest, Scalar, StoredId, compare,
};

/// The document of one run of `yaml`, or of an experiment over `seeds`.
#[allow(clippy::panic)] // Test helper.
fn result(yaml: &str, seeds: &[u64]) -> ResultDocument {
    let dir = TempDir::new();
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    run_text(yaml, &request, &dir.store())
        .unwrap_or_else(|failure| panic!("{failure:?}\n{yaml}"))
        .result
}

/// A model with these components and flow, over `horizon`, with `extra` after the
/// flow (a `shifts:` block).
fn model(experiment: &str, components: &[&str], flow: &str, extra: &str) -> String {
    let mut text = format!(
        "format: \"1.0\"\nmodel: {{name: oee, seed: 1}}\nexperiment: {{type: terminating, {experiment}}}\ncomponents:\n"
    );
    for component in components {
        text.push_str("  - ");
        text.push_str(component);
        text.push('\n');
    }
    text.push_str("flow:\n  - [");
    text.push_str(flow);
    text.push_str("]\n");
    text.push_str(extra);
    text
}

#[allow(clippy::panic)] // Test helper.
fn metric<'a>(metrics: &'a [Metric], name: &str) -> &'a Metric {
    metrics.iter().find(|m| m.name == name).unwrap_or_else(|| {
        let names: Vec<&str> = metrics.iter().map(|m| m.name.as_str()).collect();
        panic!("no metric {name}; have {names:?}")
    })
}

/// The row of `name` whose labels include these, if the run defined it.
fn row<'a>(metrics: &'a [Metric], name: &str, labels: &[(&str, &str)]) -> Option<&'a MetricValue> {
    metrics
        .iter()
        .find(|m| m.name == name)?
        .values
        .iter()
        .find(|v| {
            labels.iter().all(|(k, want)| {
                v.labels
                    .as_ref()
                    .and_then(|l| l.get(*k))
                    .is_some_and(|have| have == want)
            })
        })
}

/// A factor of `oee(<resource>)`, if defined.
fn factor(metrics: &[Metric], resource: &str, factor: &str) -> Option<f64> {
    row(
        metrics,
        &format!("oee({resource})"),
        &[("resource", resource), ("factor", factor)],
    )
    .and_then(|v| v.value.as_f64())
}

#[allow(clippy::panic)] // Test helper.
fn defined(metrics: &[Metric], resource: &str, name: &str) -> f64 {
    factor(metrics, resource, name).unwrap_or_else(|| panic!("{name} of {resource} undefined"))
}

fn assert_close(found: f64, expected: f64, what: &str) {
    assert!(
        (found - expected).abs() <= 1e-12 * expected.abs().max(1.0),
        "{what}: found {found}, expected {expected}"
    );
}

/// Each factor against its hand fraction, and `oee` as their product.
fn factors(metrics: &[Metric], resource: &str, [a, p, q]: [f64; 3]) {
    let found = [
        defined(metrics, resource, "availability"),
        defined(metrics, resource, "performance"),
        defined(metrics, resource, "quality"),
    ];
    assert_close(found[0], a, &format!("availability of {resource}"));
    assert_close(found[1], p, &format!("performance of {resource}"));
    assert_close(found[2], q, &format!("quality of {resource}"));
    let oee = defined(metrics, resource, "oee");
    assert_eq!(
        oee.to_bits(),
        (found[0] * found[1] * found[2]).to_bits(),
        "oee of {resource}"
    );
}

/// The `censored` entry's units inside, and its detail.
fn censored(accuracy: &[Accuracy]) -> Option<(f64, String)> {
    accuracy.iter().find_map(|a| match &a.kind {
        AccuracyKind::Censored {
            units_inside,
            detail,
        } => Some((*units_inside, detail.clone())),
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Binomial { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    })
}

fn ideal_not_stated(accuracy: &[Accuracy]) -> bool {
    accuracy
        .iter()
        .any(|a| matches!(a.kind, AccuracyKind::IdealTimeNotStated { .. }))
}

fn partly_undefined(accuracy: &[Accuracy]) -> Option<(u32, u32)> {
    accuracy.iter().find_map(|a| match &a.kind {
        AccuracyKind::PartlyUndefined { undefined, of, .. } => Some((*undefined, *of)),
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Binomial { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    })
}

#[allow(clippy::panic)] // Test helper.
fn interval(accuracy: &[Accuracy]) -> (f64, f64) {
    match &accuracy[0].kind {
        AccuracyKind::Sampling(interval) => (interval.mean, interval.half_width),
        other @ (AccuracyKind::Binomial { .. }
        | AccuracyKind::None { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. }) => panic!("no interval: {other:?}"),
    }
}

/// One Machine `cut` on two shifts, Monday to Friday, over the week from Monday 23 March
/// 2026 at 6:00: early 6:00 to 14:00 with a break 10:00 to 10:30, late 14:00 to 22:00.
/// The Source makes a part every 30 s and is on no calendar, so `cut` never waits once
/// it has its first part; its cycle is 1 min, its ideal time 50 s; it fails after
/// 7 h 30 min of up time (the clock stands still while off) and is repaired in 15 min.
///
/// Up time from 6:00 is 4 h to the break and 3 h 30 min after it, so `cut` fails at
/// 14:00, is up again at 14:15, fails at 21:45 and is repaired at 22:00, each working
/// day the same. Planned time is 15 h 30 min a day, 4,650 min in the week; `down` is
/// 30 min a day. On Monday the first part comes at 6:00:30, so `cut` is starved for
/// 30 s: `busy` is 4,650 − 150 − 0.5 = 4,499.5 min. A cycle under way stands still
/// through the break, the failures and the night, so cycle k ends when `cut` has been
/// busy k min: 4,499 cycles end in the week, one is under way at its end.
///
/// - availability = 4,499.5 ÷ 4,650
/// - performance = 4,499 × 50 s ÷ (4,499.5 × 60 s)
/// - quality = 1: no Inspection can judge a cycle
///
/// Per shift: Monday early is planned 450 min (480 less the break), `busy` 449.5, and
/// 449 cycles end in it; Monday late is planned 480, `busy` 450 (two repairs of 15 min),
/// 450 cycles; Tuesday early is planned 450, `busy` 450, 450 cycles.
#[test]
fn oee_by_hand_on_a_two_shift_week() {
    let yaml = model(
        "horizon: 7d, start: \"2026-03-23T06:00:00+01:00\"",
        &[
            "id: cal\n    type: ShiftCalendar\n    pattern:\n      \
             - {shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\", breaks: [{from: \"10:00\", to: \"10:30\"}]}\n      \
             - {shift: late, days: [mon, tue, wed, thu, fri], from: \"14:00\", to: \"22:00\"}",
            "{id: source, type: Source, interarrival: 30s}",
            "{id: cut, type: Machine, cycle_time: 1min, ideal_cycle_time: 50s, mtbf: 450min, mttr: 15min}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "shifts:\n  - {calendar: cal, applies_to: [cut], work: pause, repairs: pause, failures: pause}\n",
    );
    let doc = result(&yaml, &[]);
    factors(
        &doc.metrics,
        "cut",
        [4_499.5 / 4_650.0, 4_499.0 * 50.0 / (4_499.5 * 60.0), 1.0],
    );
    assert_close(
        row(&doc.metrics, "setup_share(cut)", &[])
            .unwrap()
            .value
            .as_f64()
            .unwrap(),
        0.0,
        "setup share",
    );
    let shifts = doc.shifts.as_ref().unwrap();
    let by_hand = [
        ("early", 449.5 / 450.0, 449.0 * 50.0 / (449.5 * 60.0)),
        ("late", 450.0 / 480.0, 50.0 / 60.0),
        ("early", 1.0, 50.0 / 60.0),
    ];
    for (shift, (name, a, p)) in shifts.iter().zip(by_hand) {
        assert_eq!(shift.shift, name);
        factors(&shift.metrics, "cut", [a, p, 1.0]);
    }
    // Ten shifts in the week, and each has its OEE.
    assert_eq!(shifts.len(), 10);
}

/// ADR-0074: a Friday that ends at 12:00 by its exceptions. The early shift, usually 6:00 to
/// 14:00 with breaks at 10:00 and 13:00, has its first break only, and the late one is
/// closed: planned are 360 − 30 = 330 min. `cut` always has work; it fails once, after 170 min
/// of up time, at 8:50, for 10 min: `busy` 320 min. The last of those 320 cycles has no time
/// left at 12:00 and ends as the next shift starts (ADR-0037 §8), so 319 count. Without the
/// exceptions 420 + 480 min are planned.
#[test]
fn planned_time_follows_the_exceptions() {
    let yaml = |exceptions: &str| {
        model(
            "horizon: 1d, start: \"2026-03-27T00:00:00+01:00\"",
            &[
                "id: cal\n    type: ShiftCalendar\n    pattern:\n      \
                 - {shift: early, days: [fri], from: \"06:00\", to: \"14:00\", breaks: [{from: \"10:00\", to: \"10:30\"}, {from: \"13:00\", to: \"13:30\"}]}\n      \
                 - {shift: late, days: [fri], from: \"14:00\", to: \"22:00\"}",
                "{id: source, type: Source}",
                "{id: cut, type: Machine, cycle_time: 1min, mtbf: 170min, mttr: 10min}",
                "{id: sink, type: Sink}",
            ],
            "source, cut, sink",
            &format!(
                "shifts:\n  - {{calendar: cal, applies_to: [cut], work: pause, repairs: pause, failures: pause}}\n{exceptions}"
            ),
        )
    };
    let off = |doc: &ResultDocument| {
        let share = row(&doc.metrics, "state_shares(cut)", &[("state", "off")]);
        share.unwrap().value.as_f64().unwrap()
    };
    let doc = result(
        &yaml(
            "exceptions:\n  \
             - {date: \"2026-03-27\", calendar: cal, shift: early, to: \"12:00\"}\n  \
             - {date: \"2026-03-27\", calendar: cal, shift: late, closed: true}\n",
        ),
        &[],
    );
    factors(&doc.metrics, "cut", [320.0 / 330.0, 319.0 / 320.0, 1.0]);
    assert_close(off(&doc), 1.0 - 330.0 / 1_440.0, "off");
    let shifts = doc.shifts.as_ref().unwrap();
    assert_eq!(shifts.len(), 1);
    factors(
        &shifts[0].metrics,
        "cut",
        [320.0 / 330.0, 319.0 / 320.0, 1.0],
    );
    let usual = result(&yaml(""), &[]);
    assert_close(off(&usual), 1.0 - 900.0 / 1_440.0, "off as usual");
}

/// `work: finish`, one shift 6:00 to 14:00, horizon 12 h. The Source makes a part a
/// minute from 6:01; `cut`'s cycle is 50 min, so cycles end at 6:51, ..., 13:31, and the
/// tenth, begun at 13:31, runs on past 14:00. Up time from 6:00 reaches 490 min at 14:10:
/// `cut` fails in the overtime and is repaired at 14:15, and the cycle ends at 14:26. It
/// is `off` from 14:26 to 18:00, 214 min, so planned time is 720 − 214 = 506 min: the
/// overtime is planned. `busy` is 506 − 1 (starved until 6:01) − 5 (down) = 500 min.
#[test]
fn overtime_is_planned_time() {
    let yaml = model(
        "horizon: 12h, start: \"2026-03-23T06:00:00+01:00\"",
        &[
            "id: cal\n    type: ShiftCalendar\n    pattern:\n      \
             - {shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\"}",
            "{id: source, type: Source, interarrival: 1min}",
            "{id: cut, type: Machine, cycle_time: 50min, mtbf: 490min, mttr: 5min}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "shifts:\n  - {calendar: cal, applies_to: [cut], work: finish, repairs: pause, failures: pause}\n",
    );
    let doc = result(&yaml, &[]);
    let availability = defined(&doc.metrics, "cut", "availability");
    assert_close(availability, 500.0 / 506.0, "availability");
    assert!(availability <= 1.0);
    // The repair in the overtime is planned time not `busy`: a loss.
    let down = row(&doc.metrics, "state_shares(cut)", &[("state", "down")])
        .unwrap()
        .value
        .as_f64()
        .unwrap();
    assert_close(down, 5.0 / 720.0, "down");
}

/// No calendar: planned time is the window, so availability is `state_shares{busy}` bit
/// for bit. A part every 2 min, a cycle of 1 min, an hour: 29 cycles, 29 min `busy`.
#[test]
fn a_machine_on_no_calendar_is_planned_all_window() {
    let yaml = model(
        "horizon: 1h",
        &[
            "{id: source, type: Source, interarrival: 2min}",
            "{id: cut, type: Machine, cycle_time: 1min}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    let busy = row(&doc.metrics, "state_shares(cut)", &[("state", "busy")])
        .unwrap()
        .value
        .as_f64()
        .unwrap();
    let availability = defined(&doc.metrics, "cut", "availability");
    assert_eq!(availability.to_bits(), busy.to_bits());
    assert_close(availability, 29.0 / 60.0, "availability");
    factors(&doc.metrics, "cut", [29.0 / 60.0, 1.0, 1.0]);
}

/// M/M/1 at ρ = 0.8 (`benchmarks/models/mm1_rho80.yaml`), no ideal time, 50 replications:
/// availability is the server's utilization, ρ; performance is 1 in expectation; with no
/// Inspection quality is exactly 1.
#[test]
fn mm1_oee_is_rho() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../benchmarks/models/mm1_rho80.yaml"
    );
    let yaml = std::fs::read_to_string(path).unwrap();
    let seeds: Vec<u64> = (1..=50).collect();
    let doc = result(&yaml, &seeds);
    let value = |f: &str| {
        row(
            &doc.metrics,
            "oee(server)",
            &[("resource", "server"), ("factor", f)],
        )
        .unwrap()
    };
    let (mean, half) = interval(&value("availability").accuracy);
    assert!((mean - 0.8).abs() <= half, "availability {mean} ± {half}");
    let (mean, half) = interval(&value("performance").accuracy);
    assert!((mean - 1.0).abs() <= half, "performance {mean} ± {half}");
    assert_eq!(value("quality").value.as_f64(), Some(1.0));
}

/// Capacity 2, a part every 10 min, a cycle of 1 min, 55 min: five cycles, each alone,
/// so `busy` is 5 min and Σ PRI is 5 min against 2 × 5: performance 0.5.
#[test]
fn performance_counts_part_load() {
    let yaml = model(
        "horizon: 55min",
        &[
            "{id: source, type: Source, interarrival: 10min}",
            "{id: cut, type: Machine, cycle_time: 1min, capacity: 2 parts}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    factors(&doc.metrics, "cut", [5.0 / 55.0, 0.5, 1.0]);
}

/// Two variants in turn, a part every 10 min from 10 min, 55 min: `a` at 10, 30 and 50,
/// `b` at 20 and 40. `a` takes 2 min (ideal 1 min, its own key), `b` 4 min (ideal 3 min,
/// `ideal_cycle_time`). Σ PRI = 3 × 1 + 2 × 3 = 9 min; `busy` = 3 × 2 + 2 × 4 = 14 min.
#[test]
fn performance_per_variant() {
    let yaml = model(
        "horizon: 55min",
        &[
            "{id: source, type: Source, interarrival: 10min, sequence: [a, b]}",
            "{id: cut, type: Machine, cycle_time: 4min, cycle_time_by_variant: {a: 2min}, \
             ideal_cycle_time: 3min, ideal_cycle_time_by_variant: {a: 1min}}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    factors(&doc.metrics, "cut", [14.0 / 55.0, 9.0 / 14.0, 1.0]);
    // Every variant's ideal time is stated.
    for f in ["performance", "oee"] {
        let value = row(&doc.metrics, "oee(cut)", &[("factor", f)]).unwrap();
        assert!(!ideal_not_stated(&value.accuracy), "{f}");
    }
}

/// The parts of `cut → weld → qc1 → paint → qc2`: a part every 10 min, each step 1 min,
/// `qc2` scraps every part, 60 min: five parts, each scrapped at its 5th minute.
/// `qc1` passed each, so `cut`'s and `weld`'s cycles are good; `paint`'s were judged by
/// `qc2`, and are not.
#[test]
fn a_scrap_counts_against_the_stations_since_the_last_inspection() {
    let yaml = model(
        "horizon: 60min",
        &[
            "{id: source, type: Source, interarrival: 10min}",
            "{id: cut, type: Machine, cycle_time: 1min}",
            "{id: weld, type: Machine, cycle_time: 1min}",
            "{id: qc1, type: Inspection, inspection_time: 1min}",
            "{id: paint, type: Machine, cycle_time: 1min}",
            "{id: qc2, type: Inspection, inspection_time: 1min, scrap_rate: 100%}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, weld, qc1, paint, qc2, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    for (resource, quality) in [
        ("cut", 1.0),
        ("weld", 1.0),
        ("qc1", 1.0),
        ("paint", 0.0),
        ("qc2", 0.0),
    ] {
        factors(&doc.metrics, resource, [5.0 / 60.0, 1.0, quality]);
    }
}

/// A part every 10 min from 10 min, `weld` 1 min, `qc` 1 min sending every part back to
/// `weld` once and passing the retest, 55 min: five parts, each welded twice, so ten
/// cycles at `weld` are judged, five good. `qc` decided ten outcomes, five passed.
#[test]
fn a_rework_pass_counts_twice() {
    let yaml = model(
        "horizon: 55min",
        &[
            "{id: source, type: Source, interarrival: 10min}",
            "{id: weld, type: Machine, cycle_time: 1min}",
            "{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, \
             retest: {scrap_rate: 0%, rework_rate: 0%}}",
            "{id: sink, type: Sink}",
        ],
        "source, weld, qc, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    factors(&doc.metrics, "weld", [10.0 / 55.0, 1.0, 0.5]);
    factors(&doc.metrics, "qc", [10.0 / 55.0, 1.0, 0.5]);
}

/// No Inspection: every cycle is good when it ends, so quality is 1 with no `censored`
/// entry, though parts are inside at the end (a part a minute, a cycle of 2 min).
#[test]
fn quality_without_an_inspection_is_one_and_exact() {
    let yaml = model(
        "horizon: 1h",
        &[
            "{id: source, type: Source, interarrival: 1min}",
            "{id: buf, type: Buffer, capacity: 100 parts}",
            "{id: cut, type: Machine, cycle_time: 2min}",
            "{id: sink, type: Sink}",
        ],
        "source, buf, cut, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    assert!(
        row(&doc.metrics, "items_alive", &[])
            .unwrap()
            .value
            .as_f64()
            > Some(0.0)
    );
    for value in &metric(&doc.metrics, "oee(cut)").values {
        assert!(censored(&value.accuracy).is_none(), "{value:?}");
    }
    assert_eq!(factor(&doc.metrics, "cut", "quality"), Some(1.0));
}

/// A part every 10 min from 10 min, `weld` 1 min, a buffer, `qc` 15 min, 35 min. p1 is
/// welded 10–11 and passes at 26; p2 is welded 20–21 and is in `qc` at the end; p3 is
/// welded 30–31 and waits in the buffer. So one cycle of `weld` is judged, good, and two
/// are censored, on two units.
#[test]
fn unjudged_cycles_are_censored() {
    let yaml = model(
        "horizon: 35min",
        &[
            "{id: source, type: Source, interarrival: 10min}",
            "{id: weld, type: Machine, cycle_time: 1min}",
            "{id: buf, type: Buffer, capacity: 10 parts}",
            "{id: qc, type: Inspection, inspection_time: 15min}",
            "{id: sink, type: Sink}",
        ],
        "source, weld, buf, qc, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    factors(&doc.metrics, "weld", [3.0 / 35.0, 1.0, 1.0]);
    for f in ["quality", "oee"] {
        let value = row(&doc.metrics, "oee(weld)", &[("factor", f)]).unwrap();
        let (units, detail) = censored(&value.accuracy).unwrap();
        assert_eq!(units, 2.0, "{f}");
        assert!(detail.contains('2'), "{detail}");
    }
    for f in ["availability", "performance"] {
        let value = row(&doc.metrics, "oee(weld)", &[("factor", f)]).unwrap();
        assert!(censored(&value.accuracy).is_none(), "{f}");
    }
    // `qc`'s quality is its own outcomes: nothing about it is censored.
    for value in &metric(&doc.metrics, "oee(qc)").values {
        assert!(censored(&value.accuracy).is_none());
    }
}

/// A part every 10 min from 10 min, `weld` 1 min, `qc` 20 min, 15 min: p1's cycle at
/// `weld` ended at 11 and is not judged by the end, so quality is undefined and so is
/// `oee` (ADR-0039 §5's second rule); availability and performance are defined.
#[test]
fn an_undefined_factor_leaves_oee_out() {
    let yaml = model(
        "horizon: 15min",
        &[
            "{id: source, type: Source, interarrival: 10min}",
            "{id: weld, type: Machine, cycle_time: 1min}",
            "{id: qc, type: Inspection, inspection_time: 20min}",
            "{id: sink, type: Sink}",
        ],
        "source, weld, qc, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    assert_close(
        defined(&doc.metrics, "weld", "availability"),
        1.0 / 15.0,
        "availability",
    );
    assert_close(
        defined(&doc.metrics, "weld", "performance"),
        1.0,
        "performance",
    );
    assert_eq!(factor(&doc.metrics, "weld", "quality"), None);
    assert_eq!(factor(&doc.metrics, "weld", "oee"), None);
}

/// Planned time and nothing made: never `busy` (a part every hour, 30 min), or `busy`
/// with the one cycle under way at the end (a part at 10 min, a cycle of 30 min, 20 min).
/// `oee` is 0 in each and quality undefined; performance is undefined in the first and 0
/// in the second.
#[test]
fn nothing_made_is_oee_zero() {
    let line = |horizon: &str, every: &str, cycle: &str| {
        model(
            &format!("horizon: {horizon}"),
            &[
                &format!("{{id: source, type: Source, interarrival: {every}}}"),
                &format!("{{id: cut, type: Machine, cycle_time: {cycle}}}"),
                "{id: sink, type: Sink}",
            ],
            "source, cut, sink",
            "",
        )
    };
    let idle = result(&line("30min", "1h", "1min"), &[]);
    assert_eq!(factor(&idle.metrics, "cut", "availability"), Some(0.0));
    assert_eq!(factor(&idle.metrics, "cut", "performance"), None);
    assert_eq!(factor(&idle.metrics, "cut", "quality"), None);
    assert_eq!(factor(&idle.metrics, "cut", "oee"), Some(0.0));
    let under_way = result(&line("20min", "10min", "30min"), &[]);
    assert_eq!(factor(&under_way.metrics, "cut", "availability"), Some(0.5));
    assert_eq!(factor(&under_way.metrics, "cut", "performance"), Some(0.0));
    assert_eq!(factor(&under_way.metrics, "cut", "quality"), None);
    assert_eq!(factor(&under_way.metrics, "cut", "oee"), Some(0.0));
}

/// `weld → buf → qc → pack`, a part every 10 min from 10 min, `weld` 1 min, `qc` 8 min,
/// `pack` 5 min, 33 min. p1: welded 10–11, passed at 19, packed 19–24. p2: welded 20–21,
/// passed at 29, in `pack` at the end. p3: welded 30–31, in `qc` at the end. No
/// Inspection follows `pack`, so its one ended cycle is good at once: exact. `weld` has
/// two cycles judged good and one censored, on one unit.
#[test]
fn a_machine_after_the_last_inspection_is_exact() {
    let yaml = model(
        "horizon: 33min",
        &[
            "{id: source, type: Source, interarrival: 10min}",
            "{id: weld, type: Machine, cycle_time: 1min}",
            "{id: buf, type: Buffer, capacity: 10 parts}",
            "{id: qc, type: Inspection, inspection_time: 8min}",
            "{id: pack, type: Machine, cycle_time: 5min}",
            "{id: sink, type: Sink}",
        ],
        "source, weld, buf, qc, pack, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    assert_eq!(factor(&doc.metrics, "pack", "quality"), Some(1.0));
    for value in &metric(&doc.metrics, "oee(pack)").values {
        assert!(censored(&value.accuracy).is_none());
    }
    factors(&doc.metrics, "weld", [3.0 / 33.0, 1.0, 1.0]);
    let quality = row(&doc.metrics, "oee(weld)", &[("factor", "quality")]).unwrap();
    assert_eq!(censored(&quality.accuracy).map(|c| c.0), Some(1.0));
}

/// Without `ideal_cycle_time`, `performance` and `oee` say the ideal time is the mean;
/// with it, they do not. `availability` and `quality` never do.
#[test]
fn a_default_ideal_time_is_marked() {
    for (key, marked) in [("", true), (", ideal_cycle_time: 50s", false)] {
        let yaml = model(
            "horizon: 1h",
            &[
                "{id: source, type: Source, interarrival: 2min}",
                &format!("{{id: cut, type: Machine, cycle_time: 1min{key}}}"),
                "{id: sink, type: Sink}",
            ],
            "source, cut, sink",
            "",
        );
        let doc = result(&yaml, &[]);
        for (f, on) in [
            ("availability", false),
            ("performance", marked),
            ("quality", false),
            ("oee", marked),
        ] {
            let value = row(&doc.metrics, "oee(cut)", &[("factor", f)]).unwrap();
            assert_eq!(ideal_not_stated(&value.accuracy), on, "{f}{key}");
        }
    }
}

/// `setup: per_variant 1min` with a `matrix`: `a → b` 3 min, `b → c` 0s (no changeover),
/// `c → a` drawn from 0 to 1 ns, so 0 or 1 ns (a changeover that takes no time is one).
/// The sequence `a, b, c, a, b, c` repeated, a part every 10 min from 10 min, 60 min: the
/// parts are a, b, c, a, b and the machine changes a→b, b→c, c→a, a→b: `a → b` twice,
/// `c → a` once, and `b → c` neither counted nor listed. Three setups.
#[test]
fn setups_count_by_change_of_variant() {
    let yaml = model(
        "horizon: 60min",
        &[
            "{id: source, type: Source, interarrival: 10min, sequence: [a, b, c]}",
            "{id: cut, type: Machine, cycle_time: 1min, setup: {per_variant: 1min, matrix: [\
             {from: a, to: b, time: 3min}, {from: b, to: c, time: 0s}, \
             {from: c, to: a, time: {dist: uniform, min: 0s, max: 0.000000001s}}]}}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "",
    );
    let doc = result(&yaml, &[]);
    let setups = metric(&doc.metrics, "setups(cut)");
    assert_eq!(setups.unit, "setups");
    let rows: Vec<(Option<String>, Option<String>, f64)> = setups
        .values
        .iter()
        .map(|v| {
            let label = |k: &str| v.labels.as_ref().and_then(|l| l.get(k)).cloned();
            (label("from"), label("to"), v.value.as_f64().unwrap())
        })
        .collect();
    let some = |s: &str| Some(s.to_owned());
    assert_eq!(
        rows,
        [
            (None, None, 3.0),
            (some("a"), some("b"), 2.0),
            (some("c"), some("a"), 1.0),
        ]
    );
    // Two changeovers of 3 min and one of at most 1 ns, in 60 min.
    let share = row(&doc.metrics, "setup_share(cut)", &[])
        .unwrap()
        .value
        .as_f64()
        .unwrap();
    assert!((share - 6.0 / 60.0).abs() < 1e-9, "{share}");
}

/// Shares of 2 % `b` against 98 % `a`, over 20 seeds and 30 min: a change to `b` that
/// some runs make and others do not keeps its rows, with 0 in the runs without it.
#[test]
fn setup_rows_come_from_every_run() {
    let yaml = model(
        "horizon: 30min",
        &[
            "{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}, variants: {a: 98%, b: 2%}}",
            "{id: cut, type: Machine, cycle_time: 30s, setup: {per_variant: 10s}}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "",
    );
    let seeds: Vec<u64> = (1..=20).collect();
    let doc = result(&yaml, &seeds);
    let to_b = row(&doc.metrics, "setups(cut)", &[("from", "a"), ("to", "b")]).unwrap();
    let values: Vec<f64> = to_b
        .per_replication
        .as_ref()
        .unwrap()
        .values
        .iter()
        .map(|v| v.and_then(Scalar::as_f64).unwrap())
        .collect();
    assert_eq!(values.len(), 20);
    assert!(values.contains(&0.0), "{values:?}");
    assert!(values.iter().any(|v| *v > 0.0), "{values:?}");
}

/// `precision: {oee(cut): 2%}` runs until the `oee` row's half-width is within 2 % of
/// its mean, and judges no other row.
#[test]
fn precision_on_oee() {
    let yaml = model(
        "horizon: 1h, precision: {\"oee(cut)\": 2%}",
        &[
            "{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}",
            "{id: cut, type: Machine, cycle_time: {dist: exponential, mean: 40s}}",
            "{id: sink, type: Sink}",
        ],
        "source, cut, sink",
        "",
    );
    let dir = TempDir::new();
    let request = RunRequest {
        budget: Budget {
            max_runs: NonZeroU32::new(500),
            max_seconds: NonZeroU64::new(600),
        },
        ..RunRequest::new()
    };
    let doc = run_text(&yaml, &request, &dir.store()).unwrap().result;
    assert_eq!(doc.stop_reason, "precision_reached");
    let oee = row(&doc.metrics, "oee(cut)", &[("factor", "oee")]).unwrap();
    let (mean, half) = interval(&oee.accuracy);
    assert!(half <= 0.02 * mean, "{mean} ± {half}");
    assert_eq!(oee.accuracy[0].reached, Some(true));
    for metric in &doc.metrics {
        for value in &metric.values {
            let targeted = std::ptr::eq(value, oee);
            assert_eq!(
                value.accuracy[0].target.is_some(),
                targeted,
                "{}",
                metric.name
            );
        }
    }
}

/// A run that makes nothing and a run whose ended cycles are all censored, among 30
/// seeds: a part arrives about every 30 min, `weld` takes 1 min, `qc` 20 min, 30 min.
/// No arrival: `weld` is never `busy`, so performance and quality are `null` and `oee`
/// is 0. Arrivals only after 9 min: each cycle ends and none is judged, so quality and
/// `oee` are `null`. Each mean is over the runs that define it.
#[test]
fn partly_undefined_oee() {
    let yaml = model(
        "horizon: 30min",
        &[
            "{id: source, type: Source, interarrival: {dist: exponential, mean: 30min}}",
            "{id: weld, type: Machine, cycle_time: 1min}",
            "{id: qc, type: Inspection, inspection_time: 20min}",
            "{id: sink, type: Sink}",
        ],
        "source, weld, qc, sink",
        "",
    );
    let seeds: Vec<u64> = (1..=30).collect();
    let doc = result(&yaml, &seeds);
    let per_run = |f: &str| -> Vec<Option<f64>> {
        row(&doc.metrics, "oee(weld)", &[("factor", f)])
            .unwrap()
            .per_replication
            .as_ref()
            .unwrap()
            .values
            .iter()
            .map(|v| v.and_then(Scalar::as_f64))
            .collect()
    };
    let [a, p, q, oee] = ["availability", "performance", "quality", "oee"].map(per_run);
    let mut nothing_made = 0;
    let mut all_censored = 0;
    for i in 0..seeds.len() {
        assert!(a[i].is_some());
        if a[i] == Some(0.0) {
            assert_eq!((p[i], q[i], oee[i]), (None, None, Some(0.0)), "run {i}");
            nothing_made += 1;
        } else if p[i] == Some(0.0) {
            // An arrival in the last minute: `busy`, nothing made.
            assert_eq!((q[i], oee[i]), (None, Some(0.0)), "run {i}");
        } else if q[i].is_none() {
            assert!(p[i].is_some());
            assert_eq!(oee[i], None, "run {i}");
            all_censored += 1;
        } else {
            assert!(oee[i].is_some());
        }
    }
    assert!(
        nothing_made > 0 && all_censored > 0,
        "{nothing_made}, {all_censored}"
    );
    for (f, values) in [("performance", &p), ("quality", &q), ("oee", &oee)] {
        let value = row(&doc.metrics, "oee(weld)", &[("factor", f)]).unwrap();
        let undefined = values.iter().filter(|v| v.is_none()).count();
        assert_eq!(
            partly_undefined(&value.accuracy),
            Some((u32::try_from(undefined).unwrap(), 30)),
            "{f}"
        );
        let defined: Vec<f64> = values.iter().flatten().copied().collect();
        #[allow(clippy::cast_precision_loss)] // At most 30 runs.
        let mean = defined.iter().sum::<f64>() / defined.len() as f64;
        assert_close(value.value.as_f64().unwrap(), mean, f);
    }
    // The units not judged are the mean over the runs with a quality: a run that judged every
    // cycle counts as 0 and is not left out (ADR-0039 §6).
    let units: Vec<f64> = seeds
        .iter()
        .filter_map(|&seed| {
            let run = result(&yaml, &[seed]);
            let quality = row(&run.metrics, "oee(weld)", &[("factor", "quality")])?;
            quality.value.as_f64()?;
            Some(censored(&quality.accuracy).map_or(0.0, |(units, _)| units))
        })
        .collect();
    let judged_all = units.iter().filter(|units| **units == 0.0).count();
    assert!(judged_all > 0 && judged_all < units.len(), "{units:?}");
    #[allow(clippy::cast_precision_loss)] // At most 30 runs.
    let mean = units.iter().sum::<f64>() / units.len() as f64;
    let quality = row(&doc.metrics, "oee(weld)", &[("factor", "quality")]).unwrap();
    assert_close(
        censored(&quality.accuracy).unwrap().0,
        mean,
        "units not judged",
    );
}

/// A line drawn from the cases ADR-0039 §5 names: capacity 1 to 3, two variants with
/// setups or none, failures or none, an Inspection or none, a calendar or none.
fn generated_line() -> impl Strategy<Value = String> {
    (
        1u8..=3,
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        0u64..1000,
    )
        .prop_map(|(capacity, variants, failures, inspection, calendar, seed)| {
            let source = if variants {
                "{id: source, type: Source, interarrival: {dist: exponential, mean: 40s}, variants: {a: 60%, b: 40%}}"
            } else {
                "{id: source, type: Source, interarrival: {dist: exponential, mean: 40s}}"
            };
            let setup = if variants { ", setup: {per_variant: 20s}" } else { "" };
            let fails = if failures {
                ", mtbf: {dist: exponential, mean: 40min}, mttr: {dist: exponential, mean: 4min}"
            } else {
                ""
            };
            let cut = format!(
                "{{id: cut, type: Machine, cycle_time: {{dist: exponential, mean: 50s}}, \
                 capacity: {capacity} parts{setup}{fails}}}"
            );
            let qc = "{id: qc, type: Inspection, inspection_time: 20s, scrap_rate: 10%, rework_rate: 10%, rework_to: cut}";
            let mut components = vec![source.to_owned(), "{id: buf, type: Buffer, capacity: 5 parts}".to_owned(), cut];
            let mut flow = "source, buf, cut".to_owned();
            if inspection {
                components.push(qc.to_owned());
                flow.push_str(", qc");
            }
            components.push("{id: sink, type: Sink}".to_owned());
            flow.push_str(", sink");
            let (experiment, shifts) = if calendar {
                components.insert(
                    0,
                    "id: cal\n    type: ShiftCalendar\n    pattern:\n      \
                     - {shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"07:00\", breaks: [{from: \"06:30\", to: \"06:40\"}]}\n      \
                     - {shift: late, days: [mon, tue, wed, thu, fri], from: \"07:00\", to: \"07:30\"}"
                        .to_owned(),
                );
                let applies = if inspection { "[cut, qc]" } else { "[cut]" };
                (
                    "horizon: 2h, start: \"2026-03-23T06:00:00+01:00\"".to_owned(),
                    if failures {
                        format!("shifts:\n  - {{calendar: cal, applies_to: {applies}, work: pause, repairs: pause, failures: pause}}\n")
                    } else {
                        format!("shifts:\n  - {{calendar: cal, applies_to: {applies}, work: pause}}\n")
                    },
                )
            } else {
                ("horizon: 2h".to_owned(), String::new())
            };
            let refs: Vec<&str> = components.iter().map(String::as_str).collect();
            model(&experiment, &refs, &flow, &shifts)
                .replace("seed: 1}", &format!("seed: {seed}}}"))
        })
}

/// The factors and shares of one document's metrics, checked as ADR-0039 §5 and §1 say.
#[allow(clippy::unwrap_used)] // Test helper.
fn check_identities(metrics: &[Metric], resources: &[&str]) {
    for resource in resources {
        if !metrics.iter().any(|m| m.name == format!("oee({resource})")) {
            continue;
        }
        let a = factor(metrics, resource, "availability");
        let p = factor(metrics, resource, "performance");
        let q = factor(metrics, resource, "quality");
        if let (Some(a), Some(p), Some(q)) = (a, p, q) {
            let oee = factor(metrics, resource, "oee").unwrap();
            assert_eq!(oee.to_bits(), (a * p * q).to_bits(), "{resource}");
        }
        for x in [a, q].into_iter().flatten() {
            assert!((0.0..=1.0).contains(&x), "{resource}: {x}");
        }
        let share = |state: &str| {
            row(
                metrics,
                &format!("state_shares({resource})"),
                &[("state", state)],
            )
            .and_then(|v| v.value.as_f64())
        };
        let (Some(busy), Some(a)) = (share("busy"), a) else {
            continue;
        };
        let planned = 1.0 - share("off").unwrap_or(0.0);
        let from_shares = busy / planned;
        assert!(
            (a - from_shares).abs() <= 4.0 * f64::EPSILON * a.max(f64::MIN_POSITIVE),
            "{resource}: availability {a}, from the shares {from_shares}"
        );
        if let (Some(setup), Some(setup_share)) = (
            share("setup"),
            row(metrics, &format!("setup_share({resource})"), &[]).and_then(|v| v.value.as_f64()),
        ) {
            let from_shares = setup / planned;
            assert!(
                (setup_share - from_shares).abs()
                    <= 4.0 * f64::EPSILON * setup_share.max(f64::MIN_POSITIVE),
                "{resource}: setup share {setup_share}, from the shares {from_shares}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// Where all three factors are defined, `oee` is their product bit for bit, in the
    /// run and in every shift; availability and quality lie in [0, 1], and agree with
    /// `state_shares`. Each factor against the fold's integers, within 1 ulp, is
    /// `availability_reads_from_state_shares` in `src/metrics.rs`, which sees them.
    #[test]
    fn oee_is_the_product_of_its_factors(yaml in generated_line()) {
        let doc = result(&yaml, &[]);
        check_identities(&doc.metrics, &["cut", "qc"]);
        for shift in doc.shifts.iter().flatten() {
            check_identities(&shift.metrics, &["cut", "qc"]);
        }
    }

    /// An Inspection's quality is `outcome_shares{passed}`, exactly.
    #[test]
    fn an_inspection_quality_is_its_passed_share(
        scrap in 0u8..40,
        rework in 0u8..40,
        seed in 0u64..1000,
    ) {
        let qc = format!(
            "{{id: qc, type: Inspection, inspection_time: {{dist: exponential, mean: 30s}}, \
             scrap_rate: {scrap}%, rework_rate: {rework}%, rework_to: cut}}"
        );
        let yaml = model(
            "horizon: 2h",
            &[
                "{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}",
                "{id: cut, type: Machine, cycle_time: {dist: exponential, mean: 30s}}",
                &qc,
                "{id: sink, type: Sink}",
            ],
            "source, cut, qc, sink",
            "",
        )
        .replace("seed: 1}", &format!("seed: {seed}}}"));
        let doc = result(&yaml, &[]);
        let passed = row(&doc.metrics, "outcome_shares(qc)", &[("outcome", "passed")])
            .and_then(|v| v.value.as_f64());
        let quality = factor(&doc.metrics, "qc", "quality");
        prop_assert_eq!(quality.map(f64::to_bits), passed.map(f64::to_bits));
    }
}

/// The `assumes` lines of a comparison of `oee(cut)` against a run of `yaml`, with no
/// rows: they come from the model and the checks file alone.
#[allow(clippy::unwrap_used)] // Test helper.
fn oee_assumes(yaml: &str) -> Vec<String> {
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(yaml, &RunRequest::new(), &store).unwrap();
    let id = StoredId::Run(response.result.runs[0].run_id.clone().unwrap());
    let registry = taktsim_components::standard().unwrap();
    let checks = "format: taktsim-checks/1\nchecks:\n  - {metric: oee(cut), data: {entity: Cut, signal: oee, kind: reported, interval: 8h, stamped: end}, threshold: {absolute: 2%}}\n";
    compare(
        &registry,
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text("timestamp,entity,signal,value,unit\n"),
            checks: ModelSource::Text(checks, Format::Yaml),
        },
    )
    .unwrap()
    .result
    .error_rate
    .assumes
}

/// Planned stops count in OEE as declared (ADR-0041 §5, §8). One shift, 06:00 to 14:00
/// on Monday 23 March 2026, horizon 8 h; a part every 30 s from a Source on no calendar;
/// `cut`'s cycle is 1 min, its ideal 50 s. `meeting`, 08:00 to 08:30, is planned
/// downtime; `clean`, 11:00 to 11:20, is a loss, or planned downtime in the second run.
///
/// - Planned time is 480 − 30 = 450 min with `clean` a loss, 430 without. `busy` is
///   450 − 20 − 0.5 = 429.5 min either way (starved 30 s for the first part), so 429
///   cycles end.
/// - As a loss: availability = 429.5 ÷ 450, `stopped` = 20 ÷ 480, `off` = 30 ÷ 480.
/// - As planned downtime: availability = 429.5 ÷ 430, `off` = 50 ÷ 480, and no
///   `stopped` row.
/// - Performance is 429 × 50 s ÷ (429.5 × 60 s) in both; quality 1. Setup share is 0
///   over the same planned time.
/// - An `oee` comparison states it (ADR-0041 §9): planned stops are outside planned
///   time except `clean`, or except none.
#[test]
fn stops_count_in_oee_as_declared() {
    let yaml = |counts: &str| {
        model(
            "horizon: 8h, start: \"2026-03-23T06:00:00+01:00\"",
            &[
                &format!(
                    "id: cal\n    type: ShiftCalendar\n    pattern:\n      \
                     - {{shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\", planned_stops: [\
                     {{stop: meeting, window: {{from: \"08:00\", to: \"09:00\"}}, after: 0s, duration: 30min}}, \
                     {{stop: clean, window: {{from: \"11:00\", to: \"12:00\"}}, after: 0s, duration: 20min, counts_as: {counts}}}]}}"
                ),
                "{id: source, type: Source, interarrival: 30s}",
                "{id: cut, type: Machine, cycle_time: 1min, ideal_cycle_time: 50s}",
                "{id: sink, type: Sink}",
            ],
            "source, cut, sink",
            "shifts:\n  - {calendar: cal, applies_to: [cut], work: pause}\n",
        )
    };
    let performance = 429.0 * 50.0 / (429.5 * 60.0);
    let share = |doc: &ResultDocument, state: &str| {
        row(&doc.metrics, "state_shares(cut)", &[("state", state)]).and_then(|v| v.value.as_f64())
    };
    let doc = result(&yaml("loss"), &[]);
    factors(&doc.metrics, "cut", [429.5 / 450.0, performance, 1.0]);
    assert_close(share(&doc, "stopped").unwrap(), 20.0 / 480.0, "stopped");
    assert_close(share(&doc, "off").unwrap(), 30.0 / 480.0, "off");
    let setup = row(&doc.metrics, "setup_share(cut)", &[])
        .unwrap()
        .value
        .as_f64()
        .unwrap();
    assert_close(setup, 0.0, "setup share");

    let doc = result(&yaml("planned_downtime"), &[]);
    factors(&doc.metrics, "cut", [429.5 / 430.0, performance, 1.0]);
    assert_close(share(&doc, "off").unwrap(), 50.0 / 480.0, "off");
    assert!(share(&doc, "stopped").is_none(), "no `stopped` row");

    for (counts, names) in [("loss", "clean"), ("planned_downtime", "none")] {
        let line = format!(
            "planned stops are outside planned time, except those that count as a loss: {names} (ADR-0041 §5)"
        );
        let assumes = oee_assumes(&yaml(counts));
        assert_eq!(
            assumes.iter().filter(|a| **a == line).count(),
            1,
            "{counts}: {assumes:?}"
        );
    }
}

/// Loading and unloading are part of the time of a unit: a station that does nothing else
/// has a performance of 100 % without an ideal time, also with a time per variant. With an
/// ideal time of 84 s for the 105 s, it has 80 %.
#[test]
fn performance_counts_loading_and_unloading() {
    let steps = "load: {time: 30s, by: hands}, unload: {time: 15s, by: hands}";
    for (keys, performance) in [
        ("type: Machine, cycle_time: 1min", 1.0),
        (
            "type: Machine, cycle_time: 1min, cycle_time_by_variant: {b: 2min}",
            1.0,
        ),
        (
            "type: Machine, cycle_time: 1min, ideal_cycle_time: 84s",
            0.8,
        ),
        ("type: Inspection, inspection_time: 1min", 1.0),
        (
            "type: Inspection, inspection_time: 1min, inspection_time_by_variant: {b: 2min}",
            1.0,
        ),
        (
            "type: Inspection, inspection_time: 1min, ideal_inspection_time: 84s",
            0.8,
        ),
    ] {
        // `a` takes 105 s and `b` 165 s: 10 pairs in 45 min.
        let both = keys.contains("{b: 2min}");
        let horizon = if both {
            "horizon: 45min"
        } else {
            "horizon: 35min"
        };
        let source = if both {
            "{id: source, type: Source, sequence: [a, b]}"
        } else {
            "{id: source, type: Source}"
        };
        let yaml = model(
            horizon,
            &[
                source,
                &format!("{{id: cut, {keys}, {steps}}}"),
                "{id: sink, type: Sink}",
                "{id: hands, type: Operator, people: 1}",
            ],
            "source, cut, sink",
            "",
        );
        let doc = result(&yaml, &[]);
        assert_close(
            defined(&doc.metrics, "cut", "performance"),
            performance,
            keys,
        );
    }
}
