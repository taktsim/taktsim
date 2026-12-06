//! The Inspection (ADR-0035): its outcomes, the quality a part carries, the loop
//! through `rework_to`, its states and its streams. Cases with constant times and
//! certain outcomes are counted by hand in the comment by each test.

mod support;

use std::collections::BTreeSet;

use support::{Run, check_inspections, check_records, document, load, registry, run, t, try_load};
use taktsim_components::{
    FlowMessage, MachineState, Outcome, OutcomeBounds, QualityState, RunOptions,
};
use taktsim_core::random::{DurationDistribution, Stream, StreamKey};
use taktsim_core::{Disposal, ItemId};
use taktsim_trace::{Record, TraceReader};
use taktsim_units::{Ratio, SimDuration, SimTime};

/// Source every 10 min, weld 1 min, the Inspection `qc` 1 min, a Sink: one part in the
/// line at a time, so each timeline is counted by hand.
fn line(qc: &str, horizon: &str) -> String {
    document(
        horizon,
        &format!(
            "  - {{id: source, type: Source, interarrival: 10min}}\n  \
             - {{id: weld, type: Machine, cycle_time: 1min}}\n  - {qc}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, weld, qc, sink]",
    )
}

#[allow(clippy::unwrap_used)] // Test helper.
fn ratio(text: &str) -> Ratio {
    text.parse().unwrap()
}

fn minutes(list: &[u64]) -> Vec<SimTime> {
    list.iter()
        .map(|m| SimTime::from_nanos(m * 60_000_000_000))
        .collect()
}

fn draws_random(yaml: &str) -> bool {
    registry().draws_random(load(yaml).document())
}

/// What `run` checks, and the Inspection's trace facts; the records it checked.
fn checked(r: &Run) -> usize {
    check_records(r);
    check_inspections(r)
}

/// `rework_rate: 100%` with a retest of 0 % and 0 %: every part is inspected twice.
///
/// p1 is created at 10 min (the first part after the first interval), welded 10–11,
/// inspected 11–12 and sent back; welded 12–13, inspected 13–14 under the retest's
/// rates, passes, and is delivered at 14. p2 to p5 follow at 20, 30, 40 and 50, each
/// delivered 4 min later. The horizon, 55 min, comes before p6.
#[test]
fn every_part_is_inspected_twice_after_a_certain_rework() {
    let yaml = line(
        "{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, \
         retest: {scrap_rate: 0%, rework_rate: 0%}}",
        "55min",
    );
    assert!(!draws_random(&yaml));
    let r = run(&yaml, 1);
    assert_eq!(checked(&r), 10);
    assert_eq!(r.outcomes("qc"), [5, 5, 0]);
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(delivered, minutes(&[14, 24, 34, 44, 54]));
    assert_eq!(r.report.items.scrapped.get(), 0);
    for (time, _, record) in r.inspections() {
        // The first inspection of each part reworks; the second is the retest.
        let first = (time.as_nanos() / 60_000_000_000) % 10 == 2;
        assert_eq!(record.retest, !first, "{record:?}");
        assert_eq!(record.reworks, u32::from(!first), "{record:?}");
        assert_eq!(record.draw, None, "{record:?}");
    }
    // Every part delivered was reworked once, and has passed.
    for e in r.arrivals("sink") {
        let FlowMessage::Arrive(attrs) = e.message else {
            panic!("{e:?}")
        };
        assert_eq!(attrs.quality.state(), QualityState::Passed);
        assert_eq!(attrs.quality.reworks(), 1);
    }
}

/// `rework_rate: 100%` with `max_reworks: 2`: three inspections, then scrap.
///
/// p1 at 10: inspected 11–12 (rework 1), 13–14 (rework 2), 15–16: a third rework would
/// pass the limit, so it is scrapped at 16. Each part takes 6 min; p1 to p5 are all
/// scrapped by 56, and nothing is delivered before the horizon at 58.
#[test]
fn max_reworks_counts_the_part_s_life() {
    let yaml = line(
        "{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, \
         max_reworks: 2}",
        "58min",
    );
    assert!(!draws_random(&yaml));
    let r = run(&yaml, 1);
    assert_eq!(checked(&r), 15);
    assert_eq!(r.outcomes("qc"), [0, 10, 5]);
    assert_eq!(r.delivered(), []);
    assert_eq!(r.report.items.scrapped.get(), 5);
    let limited: Vec<(SimTime, u32)> = r
        .inspections()
        .iter()
        .filter(|(_, _, record)| record.limited)
        .map(|(time, _, record)| (*time, record.reworks))
        .collect();
    assert_eq!(
        limited,
        minutes(&[16, 26, 36, 46, 56])
            .into_iter()
            .map(|time| (time, 2))
            .collect::<Vec<_>>()
    );
    let scrapped: Vec<SimTime> = r
        .records
        .iter()
        .filter_map(|record| match record {
            Record::ItemDisposed {
                time,
                how: Disposal::Scrapped,
                ..
            } => Some(*time),
            Record::ItemDisposed { .. }
            | Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect();
    assert_eq!(scrapped, minutes(&[16, 26, 36, 46, 56]));
}

/// The limit counts every rework of the part's life, at any Inspection: a part
/// reworked once at `qc1` comes to `qc2`, whose `max_reworks: 1` it has reached, so
/// `qc2`'s certain rework turns into scrap at the first inspection there.
#[test]
fn max_reworks_counts_reworks_at_other_inspections() {
    let yaml = document(
        "55min",
        "  - {id: source, type: Source, interarrival: 10min}\n  \
         - {id: weld, type: Machine, cycle_time: 1min}\n  \
         - {id: qc1, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, retest: {scrap_rate: 0%, rework_rate: 0%}}\n  \
         - {id: paint, type: Machine, cycle_time: 1min}\n  \
         - {id: qc2, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: paint, max_reworks: 1}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc1, paint, qc2, sink]",
    );
    let r = run(&yaml, 1);
    checked(&r);
    // p1: weld 10–11, qc1 11–12 back, weld 12–13, qc1 13–14 passes, paint 14–15, qc2
    // 15–16 scraps. Five parts by 56; the fifth ends at 56, after the horizon.
    assert_eq!(r.outcomes("qc1"), [5, 5, 0]);
    assert_eq!(r.outcomes("qc2"), [0, 0, 4]);
    for (_, by, record) in r.inspections() {
        if by == r.id("qc2") {
            assert!(record.limited && record.reworks == 1, "{record:?}");
        }
    }
}

/// `scrap_rate: 100%`: every part is scrapped at its first inspection, at 12, 22, 32,
/// 42 and 52 min.
#[test]
fn scrap_rate_100_scraps_every_part() {
    let yaml = line(
        "{id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 100%}",
        "55min",
    );
    assert!(!draws_random(&yaml));
    let r = run(&yaml, 1);
    assert_eq!(checked(&r), 5);
    assert_eq!(r.outcomes("qc"), [0, 0, 5]);
    assert_eq!(r.delivered(), []);
    assert_eq!(r.report.items.scrapped.get(), 5);
}

/// A part back from rework is inspected under the retest's rates, here certain passes,
/// so it draws nothing; a new part draws under the first rates.
#[test]
fn retest_applies_to_a_part_back_from_rework() {
    let yaml = document(
        "8h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 3min}}\n  \
         - {id: weld, type: Machine, cycle_time: {dist: exponential, mean: 1min}}\n  \
         - {id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 10%, rework_rate: 40%, rework_to: weld, retest: {scrap_rate: 0%, rework_rate: 0%}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    let r = run(&yaml, 5);
    checked(&r);
    let records = r.inspections();
    let (retests, firsts): (Vec<_>, Vec<_>) = records.iter().partition(|(_, _, d)| d.retest);
    assert!(
        firsts.len() > 100 && retests.len() > 30,
        "{} {}",
        firsts.len(),
        retests.len()
    );
    for (_, _, d) in &retests {
        assert_eq!(
            (d.outcome, d.draw, d.reworks),
            (Outcome::Pass, None, 1),
            "{d:?}"
        );
    }
    for (_, _, d) in &firsts {
        assert!(d.draw.is_some() && d.reworks == 0, "{d:?}");
    }
    let reworked = firsts
        .iter()
        .filter(|(_, _, d)| d.outcome == Outcome::Rework)
        .count();
    // At most the parts still going round at the end are not retested yet.
    assert!(
        reworked - retests.len() <= 2,
        "{reworked} {}",
        retests.len()
    );
}

/// An Inspection uses the Machine's states and never `setup`, even with variants; a
/// part it scraps or sends back passes through `blocked` for zero time.
#[test]
fn inspection_never_enters_setup() {
    let yaml = document(
        "4h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 2min}, variants: {a: 50%, b: 50%}}\n  \
         - {id: weld, type: Machine, cycle_time: 1min, setup: {per_variant: 20s}}\n  \
         - {id: qc, type: Inspection, inspection_time: {dist: exponential, mean: 40s}, scrap_rate: 10%, rework_rate: 20%, rework_to: weld, mtbf: {dist: exponential, mean: 30min}, mttr: 2min}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    let r = run(&yaml, 8);
    checked(&r);
    let notes = r.machine_notes("qc");
    assert!(notes.iter().all(|(_, n)| n.state != MachineState::Setup));
    assert!(notes.iter().any(|(_, n)| n.state == MachineState::Down));
    // The weld does change over, so the variants were there.
    assert!(
        r.machine_notes("weld")
            .iter()
            .any(|(_, n)| n.state == MachineState::Setup)
    );
    let qc = r.id("qc");
    let mut leaving = 0;
    for (time, by, d) in r.inspections() {
        if by != qc || d.outcome == Outcome::Pass {
            continue;
        }
        leaving += 1;
        let at: Vec<MachineState> = notes
            .iter()
            .filter(|(when, _)| *when == time)
            .map(|(_, n)| n.state)
            .collect();
        let blocked = at.iter().position(|s| *s == MachineState::Blocked);
        assert!(
            blocked.is_some_and(|i| i + 1 < at.len()),
            "at {time}: {at:?} after {d:?}"
        );
    }
    assert!(leaving > 20, "{leaving}");
}

/// `quality` routes as written: the parts back from rework leave welding for `recheck`,
/// the new ones for `qc`.
#[test]
fn conditions_read_the_quality_state() {
    let yaml = document(
        "8h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 3min}}\n  \
         - {id: weld, type: Machine, cycle_time: 1min}\n  \
         - {id: qc, type: Inspection, inspection_time: 1min, rework_rate: 20%, rework_to: weld}\n  \
         - {id: recheck, type: Inspection, inspection_time: 30s}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld]\n  \
         - {from: weld, to: recheck, when: \"quality == 'rework'\"}\n  \
         - {from: weld, to: qc}\n  - [qc, sink]\n  - [recheck, sink]",
    );
    let r = run(&yaml, 13);
    checked(&r);
    let reworked = r.outcomes("qc")[1];
    let rechecked = r.arrivals("recheck");
    assert!(reworked > 30, "{reworked}");
    assert!(reworked - rechecked.len() as u64 <= 2);
    for e in &rechecked {
        let FlowMessage::Arrive(attrs) = e.message else {
            panic!("{e:?}")
        };
        assert_eq!(attrs.quality.state(), QualityState::Rework);
    }
    for e in r.arrivals("qc") {
        let FlowMessage::Arrive(attrs) = e.message else {
            panic!("{e:?}")
        };
        assert_eq!(attrs.quality.state(), QualityState::Unchecked);
    }
    // `recheck` decides nothing uncertain: no rate, every part passes.
    assert_eq!(r.outcomes("recheck")[0], rechecked.len() as u64);
}

/// `reworks > 0` on an Inspection's edge sends exactly the repaired parts.
#[test]
fn reworks_on_an_edge_sends_exactly_the_repaired_parts() {
    let yaml = document(
        "8h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 3min}}\n  \
         - {id: weld, type: Machine, cycle_time: 1min}\n  \
         - {id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 5%, rework_rate: 25%, rework_to: weld}\n  \
         - {id: repaired, type: Sink}\n  - {id: sink, type: Sink}",
        "  - [source, weld, qc]\n  \
         - {from: qc, to: repaired, when: \"reworks > 0\"}\n  - [qc, sink]",
    );
    let r = run(&yaml, 21);
    checked(&r);
    let qc = r.id("qc");
    let mut reworked = BTreeSet::new();
    let mut passed = BTreeSet::new();
    for (_, by, d) in r.inspections() {
        assert_eq!(by, qc);
        match d.outcome {
            Outcome::Rework => {
                reworked.insert(d.item);
            }
            Outcome::Pass => {
                passed.insert(d.item);
            }
            Outcome::Scrap => {}
        }
    }
    let at = |sink: &str| -> BTreeSet<ItemId> {
        r.arrivals(sink).iter().filter_map(|e| e.item).collect()
    };
    let repaired: BTreeSet<ItemId> = reworked.intersection(&passed).copied().collect();
    assert!(repaired.len() > 30, "{}", repaired.len());
    assert_eq!(at("repaired"), repaired);
    assert_eq!(
        at("sink"),
        passed
            .difference(&reworked)
            .copied()
            .collect::<BTreeSet<_>>()
    );
}

/// `reworks` counts every rework of the part's life: reworked once at each of two
/// Inspections, every part reads 2 when it leaves the second.
#[test]
fn reworks_counts_every_rework() {
    let certain = "rework_rate: 100%, retest: {scrap_rate: 0%, rework_rate: 0%}";
    let yaml = document(
        "2h",
        &format!(
            "  - {{id: source, type: Source, interarrival: 10min}}\n  \
             - {{id: weld, type: Machine, cycle_time: 1min}}\n  \
             - {{id: qc1, type: Inspection, inspection_time: 1min, rework_to: weld, {certain}}}\n  \
             - {{id: paint, type: Machine, cycle_time: 1min}}\n  \
             - {{id: qc2, type: Inspection, inspection_time: 1min, rework_to: paint, {certain}}}\n  \
             - {{id: twice, type: Sink}}\n  - {{id: other, type: Sink}}"
        ),
        "  - [source, weld, qc1, paint, qc2]\n  \
         - {from: qc2, to: twice, when: \"reworks == 2 and quality == 'passed'\"}\n  - [qc2, other]",
    );
    let r = run(&yaml, 1);
    checked(&r);
    // Each part takes 8 min, from 10, 20, ..., 110: 11 parts by 118.
    assert_eq!(r.arrivals("twice").len(), 11);
    assert_eq!(r.arrivals("other").len(), 0);
}

/// The loop rule reads `rework_to` (ADR-0035 §4): it must lead back to the Inspection
/// along flow.
#[test]
fn rework_to_must_lead_back() {
    let errors = try_load(&document(
        "1h",
        "  - {id: source, type: Source}\n  - {id: qc, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: pack}\n  \
         - {id: pack, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, qc, pack, sink]",
    ))
    .unwrap_err();
    let error = errors.iter().next().unwrap();
    assert_eq!(error.path().to_string(), "components[1].rework_to");
    assert!(
        error.to_string().contains("does not lead back to `qc`"),
        "{error}"
    );
    // No station comes before `qc`, so the fix says to add one.
    assert!(error.to_string().contains("this model has none"), "{error}");
    assert_eq!(error.kind().example().as_deref(), Some("weld"));
}

/// `rework_to` is the loop's return target: a split back into the same loop must go to
/// the same station, and every rework goes there into its lane.
#[test]
fn rework_to_is_the_return_target() {
    let model = |back: &str| {
        document(
            "4h",
            "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 2min}}\n  \
             - {id: cut, type: Machine, cycle_time: 30s}\n  \
             - {id: weld, type: Machine, cycle_time: 1min}\n  \
             - {id: qc, type: Inspection, inspection_time: 40s, rework_rate: 10%, rework_to: weld}\n  \
             - {id: sink, type: Sink}",
            &format!(
                "  - [source, cut, weld, qc]\n  - {{from: qc, split: {{{back}: 5%, sink: 95%}}}}"
            ),
        )
    };
    let errors = try_load(&model("cut")).unwrap_err();
    let error = errors.iter().next().unwrap();
    assert_eq!(error.path().to_string(), "components[3].rework_to");
    assert_eq!(error.kind().example().as_deref(), Some("cut"));
    let r = run(&model("weld"), 4);
    checked(&r);
    let returns = r
        .events()
        .into_iter()
        .filter(|e| matches!(e.message, FlowMessage::Return(_)))
        .collect::<Vec<_>>();
    assert!(returns.len() > 10, "{}", returns.len());
    assert!(returns.iter().all(|e| e.to == "weld"), "{returns:?}");
}

/// The outcome bounds when the rates fill 100 %: rework takes what rounding leaves.
#[test]
fn rework_takes_what_rounding_leaves() {
    for (scrap, rework) in [("30%", "70%"), ("7.7%", "92.3%"), ("0%", "100%")] {
        let (s, rr) = (ratio(scrap), ratio(rework));
        let bounds = OutcomeBounds::from_rates(s, rr);
        assert_eq!(
            bounds.rework().to_bits(),
            1.0_f64.to_bits(),
            "{scrap} {rework}"
        );
        assert_eq!(bounds.scrap().to_bits(), s.as_fraction().to_bits());
        // No draw passes, not even the largest below 1.
        assert_ne!(bounds.of(1.0 - f64::EPSILON / 2.0), Outcome::Pass);
    }
    // 7.7 % and 92.3 % fall short of 1 in binary64; the bounds do not.
    let short = ratio("7.7%").as_fraction() + ratio("92.3%").as_fraction();
    assert!(short < 1.0);
}

/// With no rework rate, scrap takes what rounding leaves, and never gives a rework.
#[test]
fn scrap_takes_what_rounding_leaves() {
    let bounds = OutcomeBounds::from_rates(ratio("99.9999999995%"), ratio("0%"));
    assert_eq!(bounds.certain(), Some(Outcome::Scrap));
    assert_eq!(bounds.of(0.999_999_999_999), Outcome::Scrap);
    assert_eq!(bounds.of(1.0 - f64::EPSILON / 2.0), Outcome::Scrap);
}

/// Certain bounds draw nothing, and the type says so; uncertain ones draw.
#[test]
fn certain_bounds_draw_nothing() {
    let certain = [
        "{id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 99.9999999995%}",
        "{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, max_reworks: 2}",
        "{id: qc, type: Inspection, inspection_time: 1min}",
    ];
    for qc in certain {
        let yaml = line(qc, "55min");
        assert!(!draws_random(&yaml), "{qc}");
        let r = run(&yaml, 3);
        assert!(
            r.inspections().iter().all(|(_, _, d)| d.draw.is_none()),
            "{qc}"
        );
    }
    let yaml = line(
        "{id: qc, type: Inspection, inspection_time: 1min, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}",
        "55min",
    );
    assert!(draws_random(&yaml));
    assert!(
        run(&yaml, 3)
            .inspections()
            .iter()
            .all(|(_, _, d)| d.draw.is_some())
    );
}

/// A fixed seed, 200,000 first inspections at 2 % scrap and 5 % rework: each share
/// within 5 standard deviations of its rate, and the retest's shares over the reworked
/// parts likewise. A false failure is about one in 1.7 million.
#[test]
fn shares_converge_to_the_declared_rates() {
    let yaml = document(
        "115h",
        "  - {id: source, type: Source, interarrival: 2s}\n  \
         - {id: weld, type: Machine, cycle_time: 1s}\n  \
         - {id: qc, type: Inspection, inspection_time: 500ms, scrap_rate: 2%, rework_rate: 5%, rework_to: weld, retest: {scrap_rate: 10%, rework_rate: 20%}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    let model = load(&yaml);
    let (bytes, _) = registry()
        .prepare(&model, RunOptions::new().seed(2026).without_checks())
        .unwrap()
        .run_traced(Vec::new())
        .unwrap();
    let mut reader = TraceReader::<_, FlowMessage>::new(bytes.as_slice()).unwrap();
    let (mut first, mut retest) = ([0_u64; 3], [0_u64; 3]);
    while let Some(record) = reader.next_record().unwrap() {
        if let Record::Decision {
            message: FlowMessage::InspectionDecision(d),
            ..
        } = record
        {
            let counts = if d.retest { &mut retest } else { &mut first };
            counts[usize::from(d.outcome.code())] += 1;
        }
    }
    let within = |counts: [u64; 3], scrap: f64, rework: f64, what: &str| {
        #[allow(clippy::cast_precision_loss)] // Counts far below 2^52.
        let n = counts.iter().sum::<u64>() as f64;
        for (count, p) in [(counts[2], scrap), (counts[1], rework)] {
            #[allow(clippy::cast_precision_loss)] // As above.
            let share = count as f64 / n;
            let sigma = (p * (1.0 - p) / n).sqrt();
            assert!(
                (share - p).abs() <= 5.0 * sigma,
                "{what}: {share} for {p} over {n} inspections"
            );
        }
    };
    assert!(first.iter().sum::<u64>() >= 200_000, "{first:?}");
    assert!(retest.iter().sum::<u64>() >= 10_000, "{retest:?}");
    within(first, 0.02, 0.05, "first inspections");
    within(retest, 0.10, 0.20, "retests");
}

fn stream(seed: u64, component: &str, purpose: &str) -> Stream {
    Stream::new(seed, StreamKey::new(component, purpose))
}

#[allow(clippy::unwrap_used)] // Test helper.
fn exponential(mean: &str) -> DurationDistribution {
    DurationDistribution::exponential(support::d(mean)).unwrap()
}

/// The time of each inspection of `qc`, from the part's arrival to its cycle's end, in
/// order: `qc` has one place and no failures, so it starts at once.
#[allow(clippy::unwrap_used)] // Test helper.
fn inspection_times(r: &Run) -> Vec<SimDuration> {
    let started = r.arrivals("qc");
    let done = r.times("qc", |m| matches!(m, FlowMessage::CycleDone { .. }));
    started
        .iter()
        .zip(done)
        .map(|(start, end)| end.checked_duration_since(start.time).unwrap())
        .collect()
}

/// Streams `inspection_time` and `outcome`: the first inspection lasts the first draw
/// of the one, the first outcome uses the first draw of the other.
#[test]
fn the_streams_of_an_inspection_are_pinned() {
    let seed = 2026;
    let yaml = document(
        "4h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 3min}}\n  \
         - {id: weld, type: Machine, cycle_time: 1min}\n  \
         - {id: qc, type: Inspection, inspection_time: {dist: exponential, mean: 40s}, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    let r = run(&yaml, seed);
    let mut time = stream(seed, "qc", "inspection_time");
    let first = exponential("40s").sample(&mut time).unwrap();
    assert_eq!(inspection_times(&r)[0], first);
    let mut outcome = stream(seed, "qc", "outcome");
    let records = r.inspections();
    for (_, _, d) in records.iter().take(50) {
        assert_eq!(
            d.draw.map(f64::to_bits),
            Some(outcome.next_open01().to_bits())
        );
    }
}

/// Changing a rate keeps every time draw: the inspections take the stream's draws in
/// the order they start, whatever their outcomes.
#[test]
fn changing_a_rate_keeps_every_time_draw() {
    let model = |scrap: &str, rework: &str| {
        document(
            "8h",
            &format!(
                "  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 3min}}}}\n  \
                 - {{id: weld, type: Machine, cycle_time: 1min}}\n  \
                 - {{id: qc, type: Inspection, inspection_time: {{dist: exponential, mean: 40s}}, scrap_rate: {scrap}, rework_rate: {rework}, rework_to: weld}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, weld, qc, sink]",
        )
    };
    let a = inspection_times(&run(&model("2%", "5%"), 17));
    let b = inspection_times(&run(&model("10%", "30%"), 17));
    let n = a.len().min(b.len());
    assert!(n > 100, "{n}");
    assert_eq!(a[..n], b[..n]);
    let mut time = stream(17, "qc", "inspection_time");
    for got in &a[..n] {
        assert_eq!(*got, exponential("40s").sample(&mut time).unwrap());
    }
}

/// The page 12 example, with `2%` and `5%`, loads and runs; its scrap shows in the
/// engine's own counts.
#[test]
fn the_page_12_example_runs() {
    let yaml = document(
        "8h",
        "  - {id: source, type: Source}\n  \
         - {id: weld, type: Machine, cycle_time: 45s}\n  \
         - id: qc\n    type: Inspection\n    inspection_time: 40s\n    scrap_rate: 0.02\n    rework_rate: 0.05\n    rework_to: weld\n  \
         - {id: sink, type: Sink}",
        "  - [source, weld, qc, sink]",
    );
    // As the page wrote it before M17: bare numbers are refused, with the fix.
    let errors = try_load(&yaml).unwrap_err();
    assert_eq!(errors.iter().count(), 2);
    let fixed = yaml
        .replace("scrap_rate: 0.02", "scrap_rate: 2%")
        .replace("rework_rate: 0.05", "rework_rate: 5%");
    let r = run(&fixed, 42);
    checked(&r);
    assert!(r.report.items.scrapped.get() > 0);
    assert_eq!(r.end, t("8h"));
}
