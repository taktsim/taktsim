//! The fold's verdicts on facts written by hand (ADR-0039 §4, §8): a verdict that
//! comes after its shift closed, a unit consumed or scrapped without an outcome, and
//! cycles censored per window. Two of these paths no v0.2 component writes, so no run
//! reaches them; the expected counts are worked out in the comment by each test.

use taktsim_stats::{Creation, Fact, Ideal, KpiFold, KpiReport, PlaceSpec};
use taktsim_units::SimTime;

const SOURCE: u32 = 0;
const MACHINE: u32 = 1;
const QC: u32 = 2;
const SINK: u32 = 3;
const ASSEMBLY: u32 = 4;
const SCRAP: u32 = 5;
const BUF: u32 = 6;

fn t(seconds: u64) -> SimTime {
    SimTime::from_nanos(seconds * 1_000_000_000)
}

/// A source, a machine whose cycles an inspection may judge later (ideal time 1 s),
/// the inspection (passed, rework, scrap), a sink, a place that consumes units and
/// one that removes them, and a buffer.
fn places() -> Vec<PlaceSpec> {
    let mut machine = PlaceSpec::new(0, Creation::Never, 0);
    machine.ideal = Some(Ideal {
        dimension: 0,
        default: 1_000_000_000,
        by_class: Vec::new(),
    });
    machine.judged_later = true;
    let mut qc = PlaceSpec::new(0, Creation::Never, 3);
    qc.decides = true;
    vec![
        PlaceSpec::new(0, Creation::InSystem, 0),
        machine,
        qc,
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
    ]
}

/// `item` created at `at`, moved to the machine and its cycle ended a second later,
/// then moved to `next`.
fn machined(at: u64, item: u64, next: u32) -> [Fact; 4] {
    [
        Fact::Created {
            time: t(at),
            item,
            by: SOURCE,
        },
        Fact::Moved {
            time: t(at),
            item,
            from: SOURCE,
            to: MACHINE,
        },
        Fact::Finished {
            time: t(at + 1),
            item,
            resource: MACHINE,
        },
        Fact::Moved {
            time: t(at + 1),
            item,
            from: MACHINE,
            to: next,
        },
    ]
}

fn outcome(at: u64, item: u64, outcome: u16) -> Fact {
    Fact::Outcome {
        time: t(at),
        item,
        resource: QC,
        outcome,
    }
}

/// The run's report over [0, `end`) with shift windows [0, 10) and [10, 20).
#[allow(clippy::unwrap_used)] // Test helper.
fn folded(facts: &[Fact], end: u64) -> KpiReport {
    let mut fold = KpiFold::new(&places(), t(0))
        .with_windows(&[(t(0), t(10)), (t(10), t(20))])
        .unwrap();
    for fact in facts {
        fold.push(*fact).unwrap();
    }
    fold.finish(t(end)).unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn machine(report: &KpiReport) -> &taktsim_stats::PlaceKpis {
    report.place(MACHINE as usize).unwrap()
}

/// Item 1's cycle ends at 2 s, in the first shift; it passes at 15 s, in the second.
/// Item 2's ends at 6 s and is sent to rework at 12 s. Both verdicts count in the first
/// shift, where the cycles ended: judged 2, good 1. The second shift ended no cycle and
/// judged nothing of its own; the run counts as the first shift.
#[test]
fn a_verdict_after_its_shift_counts_in_the_shift_of_the_cycle() {
    let mut facts = Vec::new();
    facts.extend(machined(1, 1, QC));
    facts.extend(machined(5, 2, QC));
    facts.push(outcome(12, 2, 1));
    facts.push(outcome(15, 1, 0));
    let report = folded(&facts, 20);
    let [first, second] = report.windows() else {
        panic!("two windows");
    };
    assert_eq!(machine(first).judged(), (2, 1));
    assert_eq!(machine(first).cycles(), 2);
    assert_eq!(machine(first).ideal_nanos(), 2_000_000_000);
    assert_eq!(machine(second).judged(), (0, 0));
    assert_eq!(machine(second).cycles(), 0);
    assert_eq!(machine(&report).judged(), (2, 1));
    // Nothing is left awaiting a verdict.
    assert_eq!(machine(&report).censored(), (0, 0));
    assert_eq!(machine(first).censored(), (0, 0));
}

/// Item 1 leaves by an assembly that consumes it, with no inspection after its cycle:
/// good. Item 2 is removed without an outcome: not good. So judged 2, good 1.
#[test]
fn consumed_is_good_and_scrap_without_an_outcome_is_not() {
    let mut facts = Vec::new();
    facts.extend(machined(1, 1, ASSEMBLY));
    facts.push(Fact::Consumed {
        time: t(3),
        item: 1,
        by: ASSEMBLY,
    });
    facts.extend(machined(4, 2, SCRAP));
    facts.push(Fact::Removed {
        time: t(6),
        item: 2,
        by: SCRAP,
    });
    let report = folded(&facts, 20);
    assert_eq!(machine(&report).judged(), (2, 1));
    assert_eq!(machine(&report.windows()[0]).judged(), (2, 1));
    assert_eq!(machine(&report).censored(), (0, 0));
    // A delivery after another inspection's pass is good too, and judged once.
    let mut facts = Vec::new();
    facts.extend(machined(1, 1, QC));
    facts.push(outcome(3, 1, 0));
    facts.push(Fact::Moved {
        time: t(3),
        item: 1,
        from: QC,
        to: SINK,
    });
    facts.push(Fact::Delivered {
        time: t(3),
        item: 1,
        by: SINK,
    });
    assert_eq!(machine(&folded(&facts, 20)).judged(), (1, 1));
}

/// Item 1's cycle ends at 2 s (first shift), item 2's at 12 s (second shift); item 2
/// goes through a buffer and back to the machine without an inspection, ending a second cycle at 14 s.
/// Both are still ahead of the inspection at 20 s: the first shift has one cycle on
/// one unit censored, the second two cycles on one unit, and the run three cycles on
/// two units. Nothing is judged.
#[test]
fn censored_cycles_count_per_window() {
    let mut facts = Vec::new();
    facts.extend(machined(1, 1, QC));
    facts.extend(machined(11, 2, BUF));
    facts.push(Fact::Moved {
        time: t(13),
        item: 2,
        from: BUF,
        to: MACHINE,
    });
    facts.push(Fact::Finished {
        time: t(14),
        item: 2,
        resource: MACHINE,
    });
    facts.push(Fact::Moved {
        time: t(14),
        item: 2,
        from: MACHINE,
        to: QC,
    });
    let report = folded(&facts, 20);
    let [first, second] = report.windows() else {
        panic!("two windows");
    };
    assert_eq!(machine(first).censored(), (1, 1));
    assert_eq!(machine(second).censored(), (2, 1));
    assert_eq!(machine(&report).censored(), (3, 2));
    for r in [first, second, &report] {
        assert_eq!(machine(r).judged(), (0, 0));
    }
}
