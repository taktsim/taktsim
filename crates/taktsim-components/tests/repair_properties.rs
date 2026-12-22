//! Generated loops with repair beside the line (ADR-0053): several Inspections, benches
//! of their own or shared, rework to a welder of a pool, parts entering in the middle
//! of the loop, splits back and forward. No line comes to a standstill, every invariant
//! holds at every event, and a run repeats byte for byte.

mod support;

use proptest::prelude::*;
use support::{check_inspections, check_records, load, registry, run_model};
use taktsim_components::Flow;
use taktsim_core::{EngineConfig, NoTrace, RunLimits, RunOutcome};
use taktsim_trace::Record;

/// Where an Inspection sends its rework.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    /// The first station of the line.
    Cut,
    /// A bench both Inspections may name.
    Bench,
    /// One welder of the pool.
    Welder,
    /// A bench of two steps.
    Steps,
}

/// How the shared bench gives its units back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Back {
    /// To the first test, or the Buffer before it.
    First,
    /// To the second test.
    Second,
    /// To either, by a split that goes forward.
    Either,
}

/// Where a second Source sends its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Enters {
    Nowhere,
    First,
    Welder,
    Second,
    Bench,
}

#[derive(Debug, Clone)]
struct Line {
    gap: u32,
    buffer: Option<u32>,
    first: (To, usize),
    second: (To, usize),
    back: Back,
    enters: Enters,
    split_back: bool,
    failing: bool,
    varied: bool,
    seed: u64,
}

/// The rates of an Inspection, certain and uncertain, some per variant.
const RATES: [&str; 6] = [
    "scrap_rate: 2%, rework_rate: 8%",
    "rework_rate: 40%, retest: {scrap_rate: 10%, rework_rate: 20%}",
    "rework_rate: 100%, max_reworks: 2",
    "rework_rate: 100%, retest: {scrap_rate: 0%, rework_rate: 0%}",
    "scrap_rate: 0%, scrap_rate_by_variant: {b: 30%}, rework_rate: 0%, rework_rate_by_variant: {a: 50%}",
    "rework_rate: 5%, rework_rate_by_variant: {b: 100%}, max_reworks: 1, inspection_time_by_variant: {b: 5s}",
];

fn lines() -> impl Strategy<Value = Line> {
    let to = || {
        prop_oneof![
            Just(To::Cut),
            Just(To::Bench),
            Just(To::Bench),
            Just(To::Welder),
            Just(To::Steps),
        ]
    };
    (
        (30_u32..120, prop::option::of(1_u32..4)),
        // The first test stands before the pool, so it may name no welder unless a
        // way leads back, which `rework_line` sees to.
        (to(), 0..RATES.len()),
        (to(), 0..RATES.len()),
        prop_oneof![Just(Back::First), Just(Back::Second), Just(Back::Either)],
        prop_oneof![
            Just(Enters::Nowhere),
            Just(Enters::First),
            Just(Enters::Welder),
            Just(Enters::Second),
            Just(Enters::Bench),
        ],
        (any::<bool>(), any::<bool>(), any::<bool>()),
        any::<u64>(),
    )
        .prop_map(
            |((gap, buffer), first, second, back, enters, flags, seed)| Line {
                gap,
                buffer,
                first,
                second,
                back,
                enters,
                split_back: flags.0,
                failing: flags.1,
                varied: flags.2,
                seed,
            },
        )
}

/// `cut`, a Buffer or none, `t1`, a pool of two welders, `t2`, the Sink, with the
/// benches the tests name.
fn yaml(line: &Line) -> String {
    // Nothing leads from a welder back to `t1`, and from `bench` only where it goes.
    let first = match line.first.0 {
        To::Welder => To::Cut,
        To::Bench if line.back == Back::Second => To::Cut,
        to @ (To::Cut | To::Bench | To::Steps) => to,
    };
    let second = line.second.0;
    let id = |to: To| match to {
        To::Cut => "cut",
        To::Bench => "bench",
        To::Welder => "w1",
        To::Steps => "strip",
    };
    let uses = |to: To| first == to || second == to;
    let failures = if line.failing {
        ", mtbf: {dist: exponential, mean: 20min}, mttr: 1min"
    } else {
        ""
    };
    let time = |seconds: u32| {
        if line.varied {
            format!("{{dist: exponential, mean: {seconds}s}}")
        } else {
            format!("{seconds}s")
        }
    };
    let source = |name: &str, gap: u32| {
        format!(
            "  - {{id: {name}, type: Source, interarrival: {{dist: exponential, mean: {gap}s}}, variants: {{a: 50%, b: 50%}}}}"
        )
    };
    let machine = |name: &str, s: u32| {
        format!(
            "  - {{id: {name}, type: Machine, cycle_time: {}{failures}}}",
            time(s)
        )
    };
    let test = |name: &str, to: To, rates: usize| {
        format!(
            "  - {{id: {name}, type: Inspection, inspection_time: {}, {}, rework_to: {}}}",
            time(10),
            RATES[rates],
            id(to)
        )
    };
    let entry = if line.buffer.is_some() { "buf" } else { "t1" };
    let mut components = vec![source("source", line.gap), machine("cut", 12)];
    let mut flow = vec![
        "  - [source, cut]".to_owned(),
        format!("  - [cut, {entry}]"),
    ];
    if let Some(room) = line.buffer {
        components.push(format!(
            "  - {{id: buf, type: Buffer, capacity: {room} parts}}"
        ));
        flow.push("  - [buf, t1]".to_owned());
    }
    components.extend([
        test("t1", first, line.first.1),
        machine("w1", 25),
        machine("w2", 25),
        test("t2", second, line.second.1),
        "  - {id: sink, type: Sink}".to_owned(),
    ]);
    flow.push("  - {from: t1, to: [w1, w2]}".to_owned());
    flow.push("  - {from: [w1, w2], to: t2}".to_owned());
    if line.split_back {
        flow.push("  - {from: t2, split: {w2: 10%, sink: 90%}}".to_owned());
    } else {
        flow.push("  - [t2, sink]".to_owned());
    }
    if uses(To::Bench) {
        components.push(machine("bench", 40));
        flow.push(match line.back {
            Back::First => format!("  - [bench, {entry}]"),
            Back::Second => "  - [bench, t2]".to_owned(),
            Back::Either => format!("  - {{from: bench, split: {{{entry}: 50%, t2: 50%}}}}"),
        });
    }
    if uses(To::Steps) {
        components.push(machine("strip", 15));
        components.push(machine("refit", 15));
        flow.push(format!("  - [strip, refit, {entry}]"));
    }
    let enters = match line.enters {
        Enters::First => Some(entry),
        Enters::Welder => Some("w1"),
        Enters::Second => Some("t2"),
        Enters::Bench if uses(To::Bench) => Some("bench"),
        Enters::Nowhere | Enters::Bench => None,
    };
    if let Some(at) = enters {
        components.push(source("other", 2 * line.gap));
        flow.push(format!("  - [other, {at}]"));
    }
    support::document("2h", &components.join("\n"), &flow.join("\n"))
}

fn check(line: &Line) -> Result<(), TestCaseError> {
    let text = yaml(line);
    let model = load(&text);
    let r = run_model(&model, line.seed);
    check_records(&r);
    let decided = check_inspections(&r);
    let (t1, t2) = (r.outcomes("t1"), r.outcomes("t2"));
    prop_assert_eq!(
        decided as u64,
        t1.iter().sum::<u64>() + t2.iter().sum::<u64>()
    );
    let c = r.report.items;
    prop_assert_eq!(c.scrapped.get(), t1[2] + t2[2]);
    prop_assert_eq!(
        c.created.get(),
        c.held.get() + c.in_transit.get() + c.delivered.get() + c.scrapped.get() + c.consumed.get()
    );
    prop_assert_eq!(c.in_transit.get(), 0);
    prop_assert_eq!(r.report.summary.outcome, RunOutcome::Horizon);
    // No standstill: both tests still decide outcomes in the last quarter of the run.
    for test in ["t1", "t2"] {
        let id = r.id(test);
        let last = r
            .records
            .iter()
            .filter(|record| matches!(record, Record::Decision { by, .. } if *by == id))
            .map(Record::time)
            .next_back();
        // `t2` gets nothing where `t1` scraps every part; `t1` never does.
        prop_assert!(
            last.is_some_and(|time| time > support::t("90min")) || (test == "t2" && t1[0] == 0),
            "{} last decided at {:?} in\n{}",
            test,
            last,
            text
        );
    }
    in_full(&text, line.seed)?;
    let again = run_model(&model, line.seed);
    prop_assert!(r.bytes == again.bytes);
    Ok(())
}

/// Conservation recounted from every component at every event, not from the ledger.
fn in_full(text: &str, seed: u64) -> Result<(), TestCaseError> {
    let registry: taktsim_components::Registry<Flow> = registry();
    let model = load(text);
    let mut engine = registry
        .build(model.document(), EngineConfig::new(seed))
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    engine.check_in_full();
    let limits = RunLimits::until(support::t("20min")).max_events(20_000_000);
    engine
        .run(limits, &mut NoTrace)
        .map(|_| ())
        .map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 96,
        rng_seed: proptest::test_runner::RngSeed::Fixed(53),
        ..ProptestConfig::default()
    })]

    #[test]
    fn generated_loops_never_stand_still(line in lines()) {
        check(&line)?;
    }
}

/// The generator gives what the property is about: lanes at each kind of station, and
/// parts that enter beside every lane.
#[test]
fn the_generator_covers_every_kind_of_way_back() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    use std::collections::BTreeMap;
    use taktsim_components::FlowMessage;
    let mut runner = TestRunner::deterministic();
    let mut lanes: BTreeMap<String, usize> = BTreeMap::new();
    for _ in 0..60 {
        let line = lines().new_tree(&mut runner).unwrap().current();
        let r = run_model(&load(&yaml(&line)), line.seed);
        for name in &r.names {
            let used = !r
                .delivered_to(name, |m| matches!(m, FlowMessage::Return(_)))
                .is_empty();
            *lanes.entry(name.clone()).or_default() += usize::from(used);
        }
    }
    for name in ["cut", "bench", "strip", "w1", "w2"] {
        assert!(lanes[name] >= 5, "{name}: {lanes:?}");
    }
    for name in ["t1", "t2", "refit"] {
        assert_eq!(lanes.get(name).copied().unwrap_or(0), 0, "{lanes:?}");
    }
}
