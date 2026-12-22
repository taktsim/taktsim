//! Repair beside the line, and inspection per variant (ADR-0053): `test`, a bench, and
//! `test` again; which loops load; the lane without a bound; the four keys per variant.
//! Cases with constant times and certain outcomes are counted by hand in the comment by
//! each test.

mod support;

use std::collections::BTreeMap;

use support::{
    Run, arrive_attrs, check_inspections, check_records, d, document, load, registry, run, try_load,
};
use taktsim_components::{
    FlowMessage, MachineState, Outcome, OutcomeBounds, QualityState, RunOptions,
};
use taktsim_core::random::{DurationDistribution, Stream, StreamKey};
use taktsim_core::{ItemId, RunOutcome};
use taktsim_model::{DispatchRule, Format, Loader};
use taktsim_trace::{Record, TraceReader};
use taktsim_units::{Ratio, SimTime};

fn minutes(list: &[u64]) -> Vec<SimTime> {
    list.iter()
        .map(|m| SimTime::from_nanos(m * 60_000_000_000))
        .collect()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn ratio(text: &str) -> Ratio {
    text.parse().unwrap()
}

fn draws_random(yaml: &str) -> bool {
    registry().draws_random(load(yaml).document())
}

/// The records, the Inspections' trace facts, conservation and the horizon; the
/// inspections checked.
fn checked(r: &Run) -> usize {
    check_records(r);
    let c = r.report.items;
    assert_eq!(
        c.created.get(),
        c.held.get() + c.in_transit.get() + c.delivered.get() + c.scrapped.get() + c.consumed.get()
    );
    assert_eq!(r.report.summary.outcome, RunOutcome::Horizon);
    check_inspections(r)
}

/// How often a part went back into the lane of `name`.
fn returns(r: &Run, name: &str) -> usize {
    r.delivered_to(name, |m| matches!(m, FlowMessage::Return(_)))
        .len()
}

/// The model of ADR-0053's context, with `test`'s keys and the bench's time.
fn bench(source: &str, test: &str, repair: &str, horizon: &str) -> String {
    document(
        horizon,
        &format!(
            "  - {{id: source, type: Source, {source}}}\n  \
             - {{id: test, type: Inspection, {test}, rework_to: repair}}\n  \
             - {{id: repair, type: Machine, cycle_time: {repair}}}\n  \
             - {{id: pack, type: Sink}}"
        ),
        "  - [source, test, pack]\n  - [repair, test]",
    )
}

/// Every unit fails its first test and passes the second.
///
/// p1 is created at 10 min: tested 10–11, at the bench 11–13, tested 13–14, delivered at
/// 14. p2 to p5 follow at 20, 30, 40 and 50. The horizon, 55 min, comes before p6.
#[test]
fn a_unit_goes_to_the_bench_and_back_to_the_test() {
    let yaml = bench(
        "interarrival: 10min",
        "inspection_time: 1min, rework_rate: 100%, retest: {scrap_rate: 0%, rework_rate: 0%}",
        "2min",
        "55min",
    );
    assert!(!draws_random(&yaml));
    let r = run(&yaml, 1);
    assert_eq!(checked(&r), 10);
    assert_eq!(r.outcomes("test"), [5, 5, 0]);
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(delivered, minutes(&[14, 24, 34, 44, 54]));
    // The bench has the lane; the test has none.
    assert_eq!((returns(&r, "repair"), returns(&r, "test")), (5, 0));
    // Only units sent to rework were at the bench, and nothing entered it otherwise.
    assert_eq!(r.arrivals("repair").len(), 0);
}

/// A repaired unit is offered to the test like any part, and has no lane there
/// (ADR-0053 §2): it arrives as they do, and waits at the bench until it is taken.
#[test]
fn a_repaired_unit_waits_like_any_part() {
    let yaml = bench(
        "interarrival: {dist: exponential, mean: 4min}",
        "inspection_time: 1min, rework_rate: 50%",
        "90s",
        "8h",
    );
    let r = run(&yaml, 11);
    checked(&r);
    let repaired = r
        .arrivals("test")
        .iter()
        .filter(|e| arrive_attrs(e).is_some_and(|a| a.quality.state() == QualityState::Rework))
        .count();
    assert!(repaired > 40, "{repaired}");
    assert_eq!(returns(&r, "test"), 0);
    // Some waited at the bench for the test: the bench was blocked for a while.
    let blocked = r.state_shares("repair")[usize::from(MachineState::Blocked.code())];
    assert!(blocked > 0.01, "{blocked}");
}

/// The bench may be a target of a split instead of a `rework_to`: flow alone leads from
/// it back to the gate, so it is the way back.
#[test]
fn a_bench_reached_by_a_split() {
    let yaml = document(
        "8h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 2min}}\n  \
         - {id: test, type: Machine, cycle_time: 1min}\n  \
         - {id: repair, type: Machine, cycle_time: 5min}\n  - {id: pack, type: Sink}",
        "  - [source, test]\n  - [repair, test]\n  - {from: test, split: {repair: 10%, pack: 90%}}",
    );
    let r = run(&yaml, 3);
    checked(&r);
    assert!(returns(&r, "repair") > 10);
    assert_eq!(r.arrivals("repair").len(), 0);
}

const STATIONS: &str = "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 100s}}\n  \
     - {id: cut, type: Machine, cycle_time: 30s}\n  \
     - {id: weld-1, type: Machine, cycle_time: 70s}\n  \
     - {id: weld-2, type: Machine, cycle_time: 70s}\n  \
     - {id: bench-1, type: Machine, cycle_time: 2min}\n  \
     - {id: bench-2, type: Machine, cycle_time: 2min}\n  \
     - {id: pack, type: Sink}\n";

/// The loops the old rule refused and every real line has: each loads, runs 20 h with
/// its invariants checked at every event, and delivers to the end.
#[test]
fn the_loops_real_lines_have() {
    let test = |id: &str, to: &str| {
        format!(
            "  - {{id: {id}, type: Inspection, inspection_time: 30s, scrap_rate: 1%, rework_rate: 10%, rework_to: {to}}}\n"
        )
    };
    // Each: what it is, the tests, the flow, and the stations with a lane in use. A
    // station the case leaves out of the flow is left out of the model.
    let cases: [(&str, String, &str, &[&str]); 7] = [
        (
            "two tests in a row send rework to one station",
            test("t1", "cut") + &test("t2", "cut"),
            "  - [source, cut, t1, t2, pack]",
            &["cut"],
        ),
        (
            "two tests, each with its own bench",
            test("t1", "bench-1") + &test("t2", "bench-2"),
            "  - [source, cut, t1, weld-1, t2, pack]\n  - [bench-1, t1]\n  - [bench-2, t2]",
            &["bench-1", "bench-2"],
        ),
        (
            "one bench for two tests, back to the first",
            test("t1", "bench-1") + &test("t2", "bench-1"),
            "  - [source, cut, t1, weld-1, t2, pack]\n  - [bench-1, t1]",
            &["bench-1"],
        ),
        (
            "rework to one of two parallel welders",
            test("t1", "weld-1"),
            "  - {from: source, to: [weld-1, weld-2]}\n  - {from: [weld-1, weld-2], to: t1}\n  - [t1, pack]",
            &["weld-1"],
        ),
        (
            "two tests that send rework to nested stations",
            test("t1", "weld-1") + &test("t2", "cut"),
            "  - [source, cut, weld-1, t1, t2, pack]",
            &["cut", "weld-1"],
        ),
        (
            "a bench of two steps",
            test("t1", "bench-1"),
            "  - [source, cut, t1, pack]\n  - [bench-1, bench-2, t1]",
            &["bench-1"],
        ),
        (
            "an Inspection whose flow edges stay in the loop",
            test("t1", "cut") + &test("t2", "cut"),
            "  - [source, cut, t1, weld-1, t2, pack]",
            &["cut"],
        ),
    ];
    for (what, tests, flow, lanes) in cases {
        let named = |line: &str| {
            let id = line.trim_start_matches("  - {id: ");
            flow.contains(id.split(',').next().unwrap_or_default())
        };
        let mut lines: Vec<&str> = STATIONS.lines().filter(|line| named(line)).collect();
        lines.push(tests.trim_end());
        let yaml = document("20h", &lines.join("\n"), flow);
        let r = run(&yaml, 7);
        checked(&r);
        let last = r.delivered().last().map(|(time, _)| *time);
        assert!(last > Some(support::t("19h")), "{what}: {last:?}");
        for station in ["cut", "weld-1", "weld-2", "bench-1", "bench-2"] {
            let used = r.names.iter().any(|name| name == station) && returns(&r, station) > 0;
            assert_eq!(used, lanes.contains(&station), "{what}: {station}");
        }
    }
}

/// What stays refused: a `rework_to` from which nothing leads back, a bench nothing
/// leaves, a Buffer as a bench, and two splits that close one cycle between them.
#[test]
fn what_stays_refused() {
    let first = |components: &str, flow: &str| {
        let errors = try_load(&document("1h", components, flow)).unwrap_err();
        errors
            .iter()
            .map(|e| e.path().to_string())
            .collect::<Vec<_>>()
    };
    let test = "  - {id: source, type: Source}\n  \
         - {id: test, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: repair}\n  \
         - {id: pack, type: Sink}\n";
    let machine = "  - {id: repair, type: Machine, cycle_time: 5min}";
    let to_pack = first(
        &format!("{test}{machine}"),
        "  - [source, test, pack]\n  - [repair, pack]",
    );
    assert_eq!(to_pack, ["components[1].rework_to"]);
    let left_by_nothing = first(&format!("{test}{machine}"), "  - [source, test, pack]");
    assert!(
        left_by_nothing.contains(&"components[3]".to_owned()),
        "{left_by_nothing:?}"
    );
    let buffer = first(
        &format!("{test}  - {{id: repair, type: Buffer, capacity: 5 parts}}"),
        "  - [source, test, pack]\n  - [repair, test]",
    );
    assert_eq!(buffer, ["components[1].rework_to"]);
    // `a` to `b` and `b` to `a`, each a split: neither is plainly the way back.
    let two = first(
        "  - {id: source, type: Source}\n  - {id: other, type: Source}\n  \
         - {id: a, type: Machine, cycle_time: 1min}\n  \
         - {id: b, type: Machine, cycle_time: 1min}\n  - {id: pack, type: Sink}",
        "  - [source, a]\n  - [other, b]\n  \
         - {from: a, split: {b: 50%, pack: 50%}}\n  - {from: b, split: {a: 50%, pack: 50%}}",
    );
    assert!(!two.is_empty() && two[0].starts_with("flow["), "{two:?}");
}

/// A split that goes forward stays an edge like any other, also inside a loop that a
/// `rework_to` closes: units wait for a place there, and take no lane.
///
/// `sort` sends half of its units forward to `audit`, a test of 10 min that sends rework
/// to `cut`. `audit` cannot keep up, so `sort` is blocked most of the day.
#[test]
fn a_split_that_goes_forward_waits() {
    let yaml = document(
        "20h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: cut, type: Machine, cycle_time: 20s}\n  \
         - {id: sort, type: Machine, cycle_time: 10s}\n  \
         - {id: audit, type: Inspection, inspection_time: 10min, rework_rate: 1%, rework_to: cut}\n  \
         - {id: pack, type: Sink}",
        "  - [source, cut, sort]\n  - {from: sort, split: {audit: 50%, pack: 50%}}\n  - [audit, pack]",
    );
    let r = run(&yaml, 5);
    checked(&r);
    assert_eq!(returns(&r, "audit"), 0);
    assert!(r.arrivals("audit").len() < 125);
    // 20 h at one unit in 10 min through `audit`, half of all: about 240 units, not the
    // 1,200 that arrive.
    let through = r.delivered().len();
    assert!((180..320).contains(&through), "{through}");
}

/// Two gates of one loop, one a split back and one a `rework_to`, with a forward split
/// between: it loaded before ADR-0053 and runs the same way.
#[test]
fn a_loop_with_a_split_back_beside_a_rework() {
    let yaml = document(
        "100h",
        "  - {id: source, type: Source, interarrival: 100s}\n  \
         - {id: cut, type: Machine, cycle_time: 40s}\n  \
         - {id: triage, type: Machine, cycle_time: 10s}\n  \
         - {id: weld, type: Machine, cycle_time: 60s}\n  \
         - {id: check, type: Machine, cycle_time: 20s}\n  \
         - {id: special, type: Machine, cycle_time: 90s}\n  \
         - {id: qc, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: cut}\n  \
         - {id: pack, type: Sink}",
        "  - [source, cut, triage]\n  - {from: triage, split: {weld: 90%, special: 10%}}\n  \
         - [weld, check]\n  - {from: check, split: {cut: 5%, pack: 95%}}\n  - [special, qc, pack]",
    );
    let r = run(&yaml, 1);
    checked(&r);
    assert_eq!((returns(&r, "weld"), returns(&r, "special")), (0, 0));
    assert!(returns(&r, "cut") > 150);
}

/// Issue #210: rework to a station after the Inspection, from which a split leads back,
/// loaded and then failed on its lane's bound. The lane has no bound there.
#[test]
fn rework_to_a_later_station_runs() {
    let yaml = document(
        "100h",
        "  - {id: source, type: Source, interarrival: 100s}\n  \
         - {id: cut, type: Machine, cycle_time: 40s}\n  \
         - {id: qc, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: weld}\n  \
         - {id: weld, type: Machine, cycle_time: 60s}\n  \
         - {id: check, type: Machine, cycle_time: 20s}\n  - {id: pack, type: Sink}",
        "  - [source, cut, qc, weld, check]\n  - {from: check, split: {cut: 5%, pack: 95%}}",
    );
    let r = run(&yaml, 1);
    checked(&r);
    assert!(returns(&r, "weld") > 100 && returns(&r, "cut") > 100);
}

/// A bench too slow for its rework gets a growing pile, and the test goes on
/// (ADR-0053 §3): it never waits for the bench.
///
/// A unit a minute, tested in 30 s, all of them to a bench of an hour a unit: at 10 h
/// (600 min) the bench has received the units created at 1 to 599 min and finished
/// nine: received at 1.5 min, it ends one at 61.5, 121.5, ..., 541.5 min.
#[test]
fn a_bench_too_slow_gets_a_pile() {
    let yaml = bench(
        "interarrival: 1min",
        "inspection_time: 30s, rework_rate: 100%, retest: {scrap_rate: 0%, rework_rate: 0%}",
        "1h",
        "10h",
    );
    let r = run(&yaml, 1);
    checked(&r);
    assert_eq!(returns(&r, "repair"), 599);
    assert_eq!(r.outcomes("test"), [9, 599, 0]);
    assert_eq!(r.delivered().len(), 9);
}

/// Two variants in turn, each with a time and a certain outcome of its own.
///
/// `a` at 10 min: welded 10–11, inspected 11–12, passes. `b` at 20: welded 20–21,
/// inspected 21–24, scrapped at 24. And so on: `a` at 30 and 50, `b` at 40.
#[test]
fn a_variant_has_its_own_time_and_rates() {
    let yaml = document(
        "55min",
        "  - {id: source, type: Source, interarrival: 10min, sequence: [a, b]}\n  \
         - {id: weld, type: Machine, cycle_time: 1min}\n  \
         - {id: qc, type: Inspection, inspection_time: 1min, inspection_time_by_variant: {b: 3min}, \
         scrap_rate: 0%, scrap_rate_by_variant: {b: 100%}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    assert!(!draws_random(&yaml));
    let r = run(&yaml, 1);
    assert_eq!(checked(&r), 5);
    let outcomes: Vec<(SimTime, Outcome)> = r
        .inspections()
        .iter()
        .map(|(time, _, record)| (*time, record.outcome))
        .collect();
    let expected: Vec<(SimTime, Outcome)> = minutes(&[12, 24, 32, 44, 52])
        .into_iter()
        .zip([
            Outcome::Pass,
            Outcome::Scrap,
            Outcome::Pass,
            Outcome::Scrap,
            Outcome::Pass,
        ])
        .collect();
    assert_eq!(outcomes, expected);
}

/// The variant of each item, as its first arrival at `at` states it.
#[allow(clippy::expect_used)] // Test helper.
fn variants(r: &Run, at: &str) -> BTreeMap<ItemId, String> {
    r.arrivals(at)
        .iter()
        .filter_map(|e| {
            let attrs = arrive_attrs(e)?;
            Some((e.item?, r.variant_name(attrs.variant).expect("a name")))
        })
        .collect()
}

/// Each inspection uses its variant's rates, the general one where it has none of its
/// own, and `retest`'s for a part back from rework whatever its variant.
#[test]
fn each_inspection_records_its_variants_bounds() {
    let model = |retest: &str| {
        document(
            "40h",
            &format!(
                "  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 2min}}, variants: {{a: 40%, b: 30%, c: 30%}}}}\n  \
                 - {{id: weld, type: Machine, cycle_time: 30s}}\n  \
                 - {{id: qc, type: Inspection, inspection_time: 20s, scrap_rate: 10%, scrap_rate_by_variant: {{b: 20%}}, \
                 rework_rate: 5%, rework_rate_by_variant: {{b: 30%, c: 0%}}, rework_to: weld{retest}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, weld, qc, sink]",
        )
    };
    let first = BTreeMap::from([
        ("a", OutcomeBounds::from_rates(ratio("10%"), ratio("5%"))),
        ("b", OutcomeBounds::from_rates(ratio("20%"), ratio("30%"))),
        ("c", OutcomeBounds::from_rates(ratio("10%"), ratio("0%"))),
    ]);
    let again = OutcomeBounds::from_rates(ratio("1%"), ratio("2%"));
    for (retest, own) in [
        ("", None),
        (", retest: {scrap_rate: 1%, rework_rate: 2%}", Some(again)),
    ] {
        let r = run(&model(retest), 9);
        checked(&r);
        let of = variants(&r, "qc");
        let mut seen = BTreeMap::new();
        for (_, _, record) in r.inspections() {
            let variant = of[&record.item].as_str();
            let bounds = own.filter(|_| record.retest).unwrap_or(first[variant]);
            assert_eq!(record.bounds, bounds, "{variant}: {record:?}");
            *seen.entry((variant, record.retest)).or_insert(0) += 1;
        }
        assert!(seen[&("b", false)] > 200, "{seen:?}");
        assert_eq!(seen.contains_key(&("b", true)), own.is_some(), "{seen:?}");
        assert!(!seen.contains_key(&("c", true)), "{seen:?}");
    }
}

/// A fixed seed, about 200,000 inspections of two variants: each share within 5 standard
/// deviations of its variant's rate. A false failure is about one in 1.7 million a
/// share.
#[test]
fn shares_converge_to_each_variants_rates() {
    let yaml = document(
        "112h",
        "  - {id: source, type: Source, interarrival: 2s, sequence: [a, b]}\n  \
         - {id: weld, type: Machine, cycle_time: 1s}\n  \
         - {id: qc, type: Inspection, inspection_time: 500ms, scrap_rate: 2%, scrap_rate_by_variant: {b: 7%}, \
         rework_rate: 0%, rework_rate_by_variant: {b: 12%}, rework_to: weld, retest: {scrap_rate: 0%, rework_rate: 0%}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    let model = load(&yaml);
    let (bytes, _) = registry()
        .prepare(&model, RunOptions::new().seed(53).without_checks())
        .unwrap()
        .run_traced(Vec::new())
        .unwrap();
    let mut reader = TraceReader::<_, FlowMessage>::new(bytes.as_slice()).unwrap();
    // The items alternate, `a` first, in the order of creation.
    let mut order: BTreeMap<ItemId, usize> = BTreeMap::new();
    let mut counts = [[0_u32; 3]; 2];
    while let Some(record) = reader.next_record().unwrap() {
        match record {
            Record::ItemCreated { item, .. } => {
                let n = order.len();
                order.insert(item, n % 2);
            }
            Record::Decision {
                message: FlowMessage::InspectionDecision(d),
                ..
            } if !d.retest => counts[order[&d.item]][usize::from(d.outcome.code())] += 1,
            Record::Event { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    for (counts, (scrap_rate, rework_rate)) in counts.into_iter().zip([(0.02, 0.0), (0.07, 0.12)]) {
        let [_, rework, scrap] = counts;
        let n = f64::from(counts.iter().sum::<u32>());
        // A Source whose part waits starts its next interval later, so a few fewer
        // than the 100,800 its interval gives.
        assert!(n > 95_000.0, "{counts:?}");
        for (count, p) in [(scrap, scrap_rate), (rework, rework_rate)] {
            let p: f64 = p;
            let share = f64::from(count) / n;
            let sigma = (p * (1.0 - p) / n).sqrt();
            assert!(
                (share - p).abs() <= 5.0 * sigma,
                "{share} for {p}: {counts:?}"
            );
        }
    }
}

/// The variants' times come from the one stream `inspection_time`, in the order the
/// inspections start.
#[test]
fn a_variants_time_comes_from_the_same_stream() {
    let seed = 2026;
    let yaml = document(
        "8h",
        "  - {id: source, type: Source, interarrival: 5min, sequence: [a, b]}\n  \
         - {id: qc, type: Inspection, inspection_time: {dist: exponential, mean: 20s}, \
         inspection_time_by_variant: {b: {dist: exponential, mean: 50s}}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, qc, sink]",
    );
    let r = run(&yaml, seed);
    let mut stream = Stream::new(seed, StreamKey::new("qc", "inspection_time"));
    let means = ["20s", "50s"].map(|m| DurationDistribution::exponential(d(m)).unwrap());
    let done = r.times("qc", |m| matches!(m, FlowMessage::CycleDone { .. }));
    let started = r.arrivals("qc");
    assert!(done.len() > 90, "{}", done.len());
    for (i, (start, end)) in started.iter().zip(done).enumerate() {
        let expected = means[i % 2].sample(&mut stream).unwrap();
        assert_eq!(
            end.checked_duration_since(start.time).unwrap(),
            expected,
            "{i}"
        );
    }
}

/// An entry per variant equal to the general key changes nothing the run does, and one
/// that differs moves no draw of another component.
#[test]
fn an_entry_moves_no_other_draw() {
    let model = |keys: &str| {
        document(
            "8h",
            &format!(
                "  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 3min}}, variants: {{a: 50%, b: 50%}}}}\n  \
                 - {{id: queue, type: Buffer, capacity: 1000 parts}}\n  \
                 - {{id: weld, type: Machine, cycle_time: {{dist: exponential, mean: 1min}}}}\n  \
                 - {{id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 5%, rework_rate: 0%, rework_to: weld{keys}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, queue, weld, qc, sink]",
        )
    };
    let plain = run(&model(""), 17);
    let same = run(
        &model(
            ", inspection_time_by_variant: {b: 40s}, scrap_rate_by_variant: {b: 5%}, rework_rate_by_variant: {a: 0%}",
        ),
        17,
    );
    assert_eq!(
        format!("{:?}", plain.records),
        format!("{:?}", same.records)
    );
    let other = run(
        &model(", inspection_time_by_variant: {b: 30s}, scrap_rate_by_variant: {b: 50%}"),
        17,
    );
    assert_ne!(plain.outcomes("qc"), other.outcomes("qc"));
    let created = |r: &Run| -> Vec<SimTime> {
        r.records
            .iter()
            .filter_map(|record| match record {
                Record::ItemCreated { time, .. } => Some(*time),
                Record::Event { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    };
    assert_eq!(created(&plain), created(&other));
}

/// Certain rates per variant draw nothing; one uncertain rate, or a distribution, for a
/// variant makes the model draw.
#[test]
fn a_variants_entry_counts_when_a_model_draws() {
    let model = |keys: &str| {
        document(
            "1h",
            &format!(
                "  - {{id: source, type: Source, interarrival: 1min, sequence: [a, b]}}\n  \
                 - {{id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 0%, {keys}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, qc, sink]",
        )
    };
    for (keys, draws) in [
        ("scrap_rate_by_variant: {b: 100%}", false),
        ("scrap_rate_by_variant: {b: 3%}", true),
        ("inspection_time_by_variant: {b: 20s}", false),
        (
            "inspection_time_by_variant: {b: {dist: exponential, mean: 20s}}",
            true,
        ),
    ] {
        let yaml = model(keys);
        assert_eq!(draws_random(&yaml), draws, "{keys}");
        run(&yaml, 2);
    }
}

/// The mean time per variant reaches the dispatching rules: `shortest_processing_time`
/// at an Inspection takes the variant it tests faster.
#[test]
fn shortest_processing_time_reads_the_times_per_variant() {
    let yaml = document(
        "8h",
        "  - {id: source-a, type: Source, interarrival: {dist: exponential, mean: 100s}, variants: {a: 100%}}\n  \
         - {id: source-b, type: Source, interarrival: {dist: exponential, mean: 100s}, variants: {b: 100%}}\n  \
         - {id: qc, type: Inspection, inspection_time: 60s, inspection_time_by_variant: {b: 20s}}\n  \
         - {id: sink, type: Sink}",
        "  - {from: [source-a, source-b], to: qc}\n  - [qc, sink]\n\
         control:\n  dispatch: {qc: shortest_processing_time}",
    );
    let r = run(&yaml, 4);
    checked(&r);
    let (a, b) = (r.id("source-a"), r.id("source-b"));
    let mut chosen_over = 0;
    for (_, _, record) in r.dispatches() {
        assert_eq!(record.rule, DispatchRule::ShortestProcessingTime);
        for c in &record.candidates {
            let mean = if c.from == b { "20s" } else { "60s" };
            assert!(c.from == a || c.from == b);
            assert_eq!(c.key, d(mean).as_nanos(), "{record:?}");
        }
        if record.candidates.len() == 2 {
            assert_eq!(record.candidates[0].from, b, "{record:?}");
            chosen_over += 1;
        }
    }
    assert!(chosen_over > 20, "{chosen_over}");
}

/// The four keys are written back as read, whatever the order of the variants, and the
/// model keeps one hash.
#[test]
fn every_spelling_has_one_hash() {
    let model = |time: &str, scrap: &str| {
        load(&document(
            "1h",
            &format!(
                "  - {{id: source, type: Source, variants: {{a: 50%, b: 50%}}}}\n  \
                 - {{id: weld, type: Machine, cycle_time: 1min}}\n  \
                 - {{id: qc, type: Inspection, inspection_time: 60s, inspection_time_by_variant: {time}, \
                 scrap_rate: 0%, scrap_rate_by_variant: {scrap}, rework_rate: 0%, rework_rate_by_variant: {{b: 8%}}, \
                 rework_to: weld, ideal_inspection_time: 30s, ideal_inspection_time_by_variant: {{b: 60s}}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, weld, qc, sink]",
        ))
    };
    let one = model("{a: 90s, b: 2min}", "{a: 1%, b: 4%}");
    let other = model("{b: 120s, a: 1.5min}", "{b: 4%, a: 1%}");
    assert_eq!(one.system_hash(), other.system_hash());
    // The normalized model loads and is itself.
    let again = Loader::new(registry().catalog())
        .load_str(one.canonical_json(), Format::Json)
        .unwrap();
    assert_eq!(again.system_hash(), one.system_hash());
}
