//! Materials, parts lists and Assembly (ADR-0054): cases with constant times, counted by
//! hand in the comment by each test, and generated parts lists.

mod support;

use proptest::prelude::*;
use support::{Run, check_materials, check_records, document, load, run_model, t, with_lists};
use taktsim_components::{Assembly, MachineState, RunOptions};
use taktsim_core::RunOutcome;
use taktsim_units::SimTime;

/// A frame and six bolts, eight for a heavy one.
const FRAMES: &str = "materials:
  - {id: frame, unit: parts}
  - {id: bolt, unit: parts}
products:
  - id: vehicle
    bom:
      - {material: frame, qty: 1 parts}
      - {material: bolt, qty: 6 parts, qty_by_variant: {heavy: 8 parts}}";

const BY_VARIANT: &str = ", qty_by_variant: {heavy: 8 parts}";

/// `asm` with these keys, fed by a Source of frames and one of bolts with these.
fn frames(horizon: &str, asm: &str, of_frames: &str, of_bolts: &str) -> String {
    let yaml = document(
        horizon,
        &format!(
            "  - {{id: s-frame, type: Source, material: frame, {of_frames}}}\n  \
             - {{id: s-bolt, type: Source, material: bolt{of_bolts}}}\n  \
             - {{id: asm, type: Assembly, produces: vehicle, {asm}}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [s-frame, asm, sink]\n  - [s-bolt, asm]",
    );
    // A variant that no Source gives cannot be in a parts list.
    let lists = if of_frames.contains("heavy") {
        FRAMES.to_owned()
    } else {
        FRAMES.replace(BY_VARIANT, "")
    };
    with_lists(&yaml, &lists)
}

/// The run, with its trace checked; how many units each product made is up to the test.
fn checked(yaml: &str, seed: u64) -> Run {
    let model = load(yaml);
    let r = run_model(&model, seed);
    check_records(&r);
    check_materials(&r, &model);
    assert_eq!(r.report.summary.outcome, RunOutcome::Horizon);
    r
}

fn delivered(r: &Run) -> Vec<SimTime> {
    r.delivered().iter().map(|(time, _)| *time).collect()
}

fn seconds(list: impl IntoIterator<Item = u64>) -> Vec<SimTime> {
    list.into_iter()
        .map(|s| SimTime::from_nanos(s * 1_000_000_000))
        .collect()
}

const LIGHT: &str = "variants: {light: 50%, heavy: 50%}, ";

/// Bolts come every 10 s, so six are there every 60 s, and frames wait: throughput is the
/// lowest supply rate divided by its quantity. Starts at 60, 120 … s, each 45 s long.
#[test]
fn the_scarcest_material_sets_the_pace() {
    let yaml = frames(
        "1h",
        "cycle_time: 45s",
        "interarrival: 30s, sequence: [light]",
        ", interarrival: 10s",
    );
    let r = checked(&yaml, 1);
    assert_eq!(delivered(&r), seconds((1..=59).map(|k| 60 * k + 45)));
    // The start at 3,600 s took its seven parts too.
    assert_eq!(r.report.items.consumed.get(), 60 * 7);
}

/// A cycle of 75 s is slower than the bolts: starts at 60, 135, 210 … s.
#[test]
fn the_cycle_time_caps_the_pace() {
    let yaml = frames(
        "1h",
        "cycle_time: 75s",
        "interarrival: 30s, sequence: [light]",
        ", interarrival: 10s",
    );
    let r = checked(&yaml, 1);
    assert_eq!(delivered(&r), seconds((0..47).map(|j| 135 + 75 * j)));
}

/// Light and heavy by turns, six bolts and then eight, one every 10 s: the 6th at 60 s,
/// the 14th at 140, the 20th at 200, the 28th at 280.
#[test]
fn a_variant_takes_its_own_quantity() {
    let r = checked(
        &frames(
            "300s",
            "cycle_time: 5s",
            "sequence: [light, heavy]",
            ", interarrival: 10s",
        ),
        1,
    );
    assert_eq!(delivered(&r), seconds([65, 145, 205, 285]));
    assert_eq!(
        r.arrival_variants("sink"),
        ["light", "heavy", "light", "heavy"]
    );
}

/// Everything is there at once. A changeover of 1 min before each unit but the first, a
/// cycle of 2 min: units end at 2, 5, 8 … min. With two work places a changeover still
/// waits until no unit is in a cycle; two lights run together.
#[test]
fn a_changeover_by_the_variant_of_the_new_unit() {
    let setup = "cycle_time: 2min, setup: {per_variant: 1min}";
    let r = checked(&frames("15min", setup, "sequence: [light, heavy]", ""), 1);
    assert_eq!(delivered(&r), seconds((0..5).map(|k| 120 + 180 * k)));
    let two = format!("{setup}, capacity: 2 parts");
    let r = checked(
        &frames("9min", &two, "sequence: [light, light, heavy, heavy]", ""),
        1,
    );
    assert_eq!(delivered(&r), seconds([120, 120, 300, 300, 480, 480]));
}

/// Down from 5 to 7 min (ADR-0022 §6): the third unit, begun at 4 min, ends at 8.
#[test]
fn a_failure_pauses_the_unit() {
    let r = checked(
        &frames(
            "9min",
            "cycle_time: 2min, mtbf: 5min, mttr: 2min",
            "sequence: [light]",
            "",
        ),
        1,
    );
    assert_eq!(delivered(&r), seconds([120, 240, 480]));
    let down = r.state_shares("asm")[usize::from(MachineState::Down.code())];
    assert!((down - 2.0 / 9.0).abs() < 1e-9, "{down}");
}

/// Every unit fails its first test and passes the second. asm works 2 min, the test 1.
///
/// Unit 1 is made 0–2 and fails at 3, unit 2 2–4 and fails at 5. Unit 1 goes first at 4:
/// 4–6, passed at 7; unit 2 6–8, passed at 9. Units 3 and 4 follow 8 min later. A
/// returned unit takes no parts.
#[test]
fn a_returned_unit_takes_no_parts_and_goes_first() {
    let yaml = frames("23min", "cycle_time: 2min", "sequence: [light]", "")
        .replace(
            "  - {id: sink, type: Sink}",
            "  - {id: test, type: Inspection, inspection_time: 1min, rework_rate: 100%, \
             rework_to: asm, retest: {scrap_rate: 0%, rework_rate: 0%}}\n  - {id: sink, type: Sink}",
        )
        .replace("asm, sink]", "asm, test, sink]");
    let r = checked(&yaml, 1);
    support::check_inspections(&r);
    let minutes = [7, 9, 15, 17, 23];
    assert_eq!(delivered(&r), seconds(minutes.map(|m| m * 60)));
    assert_eq!(r.report.items.consumed.get(), 6 * 7);
}

/// The work place set up for a new unit stays its own while a returned unit comes back.
///
/// Light 1 is made 0-10 and fails at 40; from 10 to 70 `asm` is set up for heavy 1, which
/// is made 70-80, so light 1 waits. It needs its own setup, 80-140, and is made 140-150;
/// heavy 1, back since 110, is set up until 210 and made until 220. Each takes 30 s more
/// at the test.
#[test]
fn a_changeover_that_has_begun_keeps_its_work_place() {
    let setup = "cycle_time: 10s, setup: {per_variant: 1min}";
    let yaml = frames("255s", setup, "sequence: [light, heavy]", "")
        .replace(
            "  - {id: sink, type: Sink}",
            "  - {id: test, type: Inspection, inspection_time: 30s, rework_rate: 100%, \
             rework_to: asm, retest: {scrap_rate: 0%, rework_rate: 0%}}\n  - {id: sink, type: Sink}",
        )
        .replace("asm, sink]", "asm, test, sink]");
    let r = checked(&yaml, 1);
    assert_eq!(delivered(&r), seconds([180, 250]));
}

/// It keeps the parts for the largest unit it can be asked for: every main part is `x`,
/// which takes one bolt, so the 100 of the other variants are never kept.
#[test]
fn only_quantities_a_main_part_can_ask_for_are_kept() {
    let yaml = with_lists(
        &document(
            "10min",
            "  - {id: sa, type: Source, material: a, sequence: [x]}\n  \
             - {id: sb, type: Source, material: b}\n  \
             - {id: asm, type: Assembly, produces: p, cycle_time: 20s}\n  \
             - {id: sink, type: Sink}",
            "  - [sa, asm, sink]\n  - [sb, asm]",
        ),
        "materials:\n  - {id: a, unit: parts}\n  - {id: b, unit: parts}\nproducts:\n  \
         - {id: p, bom: [{material: a, qty: 1 parts}, \
         {material: b, qty: 100 parts, qty_by_variant: {x: 1 parts}}]}",
    );
    let r = checked(&yaml, 1);
    assert_eq!(r.report.items.consumed.get(), 2 * 31);
    // One of each beside the unit in work, and what the two Sources hold ready.
    assert!(r.report.items.held.get() <= 5, "{:?}", r.report.items);
}

/// A station that both materials pass sends each its own way: behind an edge whose
/// condition surely holds for `a`, the next edge brings only `b`.
#[test]
fn an_edge_that_surely_takes_a_material_ends_its_way() {
    let yaml = with_lists(
        &document(
            "1h",
            "  - {id: sa, type: Source, material: a, interarrival: 1min}\n  \
             - {id: sb, type: Source, material: b, interarrival: 1min}\n  \
             - {id: wash, type: Machine, cycle_time: 5s}\n  \
             - {id: asm-1, type: Assembly, produces: p, cycle_time: 20s}\n  \
             - {id: asm-2, type: Assembly, produces: q, cycle_time: 20s}\n  \
             - {id: sink, type: Sink}",
            "  - {from: [sa, sb], to: wash}\n  \
             - {from: wash, to: asm-1, when: \"material == 'a'\"}\n  \
             - {from: wash, to: asm-2}\n  - {from: [asm-1, asm-2], to: sink}",
        ),
        "materials:\n  - {id: a, unit: parts}\n  - {id: b, unit: parts}\nproducts:\n  \
         - {id: p, bom: [{material: a, qty: 2 parts}]}\n  \
         - {id: q, bom: [{material: b, qty: 3 parts}]}",
    );
    let r = checked(&yaml, 1);
    assert!(delivered(&r).len() >= 45);
}

/// Bottles go into cartons of one or six, and cartons come back past the Assembly to the
/// label they share with the bottles: by a rework, or by a gate's split. The bottles kept
/// for a big carton become several small ones, which may all come back at once, so that
/// lane has no bound (ADR-0053 §3).
#[test]
fn cartons_come_back_past_the_assembly_that_packs_them() {
    let lists = "materials: [{id: bottle, unit: parts}]\nproducts:\n  - {id: carton, bom: \
                 [{material: bottle, qty: 1 parts, qty_by_variant: {big: 6 parts}}]}";
    let few = format!("sequence: [big{}]", ", small".repeat(13));
    let slow = "{big: 1h}";
    let some = "variants: {big: 5%, small: 95%}";
    let varying = "{big: {dist: exponential, mean: 5min}}";
    let rework = |rate: &str| {
        (
            format!(
                "\n  - {{id: qc, type: Inspection, inspection_time: 1s, rework_rate: {rate}, \
                 rework_to: label, retest: {{scrap_rate: 0%, rework_rate: 0%}}}}"
            ),
            "  - {from: label, to: qc}\n  - [pack, qc, sink]",
        )
    };
    let split = (
        String::new(),
        "  - {from: label, to: sink}\n  - {from: pack, split: {label: 98%, sink: 2%}}",
    );
    for (variants, big, (more, back)) in [
        (few.as_str(), slow, rework("100%")),
        (some, varying, rework("50%")),
        (some, varying, split),
    ] {
        let yaml = with_lists(
            &document(
                "12h",
                &format!(
                    "  - {{id: bottles, type: Source, material: bottle, {variants}}}\n  \
                     - {{id: label, type: Machine, cycle_time: 1min}}\n  \
                     - {{id: pack, type: Assembly, produces: carton, cycle_time: 1s, \
                     cycle_time_by_variant: {big}}}\n  - {{id: sink, type: Sink}}{more}"
                ),
                &format!(
                    "  - [bottles, label]\n  \
                     - {{from: label, to: pack, when: \"material == 'bottle'\"}}\n{back}"
                ),
            ),
            lists,
        );
        for seed in 1..=3 {
            let r = checked(&yaml, seed);
            assert!(delivered(&r).len() > 20, "{}", delivered(&r).len());
        }
    }
}

/// Two Assemblies of one product with one supply: each start takes its own parts, and
/// both work all the time.
#[test]
fn parallel_assemblies_share_a_supply() {
    let yaml = document(
        "10min",
        "  - {id: s-frame, type: Source, material: frame, sequence: [light]}\n  \
         - {id: s-bolt, type: Source, material: bolt}\n  \
         - {id: a1, type: Assembly, produces: vehicle, cycle_time: 2min}\n  \
         - {id: a2, type: Assembly, produces: vehicle, cycle_time: 2min}\n  \
         - {id: sink, type: Sink}",
        "  - {from: s-frame, to: [a1, a2]}\n  - {from: s-bolt, to: [a1, a2]}\n  \
         - {from: [a1, a2], to: sink}",
    );
    let yaml = with_lists(&yaml, &FRAMES.replace(BY_VARIANT, ""));
    let r = checked(&yaml, 1);
    assert_eq!(
        delivered(&r),
        seconds([120, 120, 240, 240, 360, 360, 480, 480, 600, 600])
    );
}

/// Short of a part, it is `idle` if Sources alone stand before it, `starved` if a
/// material comes from a station (ADR-0054 §3). Bolts every 10 s, a cycle of 30 s.
#[test]
fn it_waits_idle_or_starved() {
    let share = |r: &Run, state: MachineState| r.state_shares("asm")[usize::from(state.code())];
    let direct = frames(
        "10min",
        "cycle_time: 30s",
        "sequence: [light]",
        ", interarrival: 10s",
    );
    let r = checked(&direct, 1);
    assert!(share(&r, MachineState::Idle) > 0.4);
    assert!(share(&r, MachineState::Starved).abs() < 1e-12);
    let washed = direct
        .replace(
            "  - {id: sink, type: Sink}",
            "  - {id: wash, type: Machine, cycle_time: 1s}\n  - {id: sink, type: Sink}",
        )
        .replace("[s-bolt, asm]", "[s-bolt, wash, asm]");
    let r = checked(&washed, 1);
    assert!(share(&r, MachineState::Starved) > 0.4);
    assert!(share(&r, MachineState::Idle).abs() < 1e-12);
}

/// The new unit is what its main part was: its variant, its priority and its due date.
/// `check_materials` reads them; here they differ from unit to unit.
#[test]
fn a_new_unit_takes_over_from_its_main_part() {
    let of_frames = format!(
        "{LIGHT}priority_mix: [{{priority: 1, share: 50%}}, {{priority: 3, share: 50%}}], \
         due_in: {{dist: uniform, min: 1h, max: 3h}}, interarrival: {{dist: exponential, mean: 1min}}"
    );
    let r = checked(
        &frames("8h", "cycle_time: 30s", &of_frames, ", priority: 7"),
        5,
    );
    let units = r.arrivals("sink");
    assert!(units.len() > 300);
    let of = |priority| {
        units
            .iter()
            .filter(|e| support::arrive_attrs(e).is_some_and(|a| a.priority == priority))
            .count()
    };
    assert!(of(1) > 100 && of(3) > 100);
    assert_eq!(of(1) + of(3), units.len());
}

/// C6: conservation per material, recounted from the trace at every record, on a
/// three-level parts list with scrap and rework.
#[test]
fn three_levels_with_scrap_and_rework() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/models/three_level_assembly.yaml");
    let model = load(&std::fs::read_to_string(path).unwrap());
    let r = run_model(&model, 3);
    support::check_inspections(&r);
    let made = check_materials(&r, &model);
    let scrapped = r.outcomes("check")[2];
    assert!(scrapped > 10 && r.outcomes("check")[1] > 20 && r.outcomes("test")[1] > 10);
    let c = r.report.items;
    assert_eq!(c.scrapped.get(), scrapped);
    assert_eq!(
        c.consumed.get(),
        6 * made["module"] + 4 * made["vehicle"] + 2 * made["shipment"]
    );
    assert!(made["shipment"] > 150, "{made:?}");
    assert!(made["module"] >= 3 * made["vehicle"] + scrapped);
}

/// A generated product: how it is fed and what it is made of.
#[derive(Debug, Clone)]
struct Level {
    /// Per line: quantity, quantity for variant `b`, and how it comes.
    lines: Vec<(u32, Option<u32>, Way)>,
    cycle: u32,
    capacity: u32,
    setup: bool,
    failing: bool,
    /// Two Assemblies side by side.
    pair: bool,
    /// What inspects its product, if anything does.
    test: Option<&'static str>,
}

/// How a material comes to an Assembly.
#[derive(Debug, Clone, Copy)]
enum Way {
    Direct,
    Buffer(u32),
    Machine(u32),
    Welders,
    Tested,
}

const TESTS: [&str; 4] = [
    "rework_rate: 30%",
    "scrap_rate: 20%",
    "scrap_rate: 5%, rework_rate: 20%, max_reworks: 2",
    "rework_rate: 100%, retest: {scrap_rate: 10%, rework_rate: 0%}",
];

fn level() -> impl Strategy<Value = Level> {
    let way = prop_oneof![
        Just(Way::Direct),
        (1_u32..5).prop_map(Way::Buffer),
        (2_u32..20).prop_map(Way::Machine),
        Just(Way::Welders),
        Just(Way::Tested),
    ];
    let line = (1_u32..6, prop::option::of(0_u32..6), way);
    (
        prop::collection::vec(line, 1..4),
        (5_u32..60, 1_u32..4),
        (any::<bool>(), any::<bool>(), any::<bool>()),
        prop::option::of(prop::sample::select(&TESTS[..])),
    )
        .prop_map(|(lines, (cycle, capacity), flags, test)| Level {
            lines,
            cycle,
            capacity,
            setup: flags.0,
            failing: flags.1,
            // A returned unit goes to one Assembly, which a pair does not share.
            pair: flags.2 && test.is_none(),
            test,
        })
}

/// Products `p0`, `p1` …, each also made of the one before it: as its main part, or as
/// its last line.
#[derive(Debug, Clone)]
struct Lists {
    levels: Vec<Level>,
    main_first: bool,
    random: bool,
    seed: u64,
}

fn lists() -> impl Strategy<Value = Lists> {
    (
        prop::collection::vec(level(), 1..4),
        any::<bool>(),
        any::<bool>(),
        any::<u64>(),
    )
        .prop_map(|(levels, main_first, random, seed)| Lists {
            levels,
            main_first,
            random,
            seed,
        })
}

/// The entries and the edges for one material from `from` to the Assemblies `to`.
fn way(from: &str, to: &str, way: Way, (components, flow): (&mut Vec<String>, &mut Vec<String>)) {
    let name = format!("w-{from}");
    match way {
        Way::Direct => {
            flow.push(format!("{{from: {from}, to: {to}}}"));
            return;
        }
        Way::Buffer(room) => components.push(format!(
            "{{id: {name}, type: Buffer, capacity: {room} parts}}"
        )),
        Way::Machine(time) => components.push(format!(
            "{{id: {name}, type: Machine, cycle_time: {{dist: exponential, mean: {time}s}}, setup: {{per_variant: 3s}}}}"
        )),
        Way::Welders => {
            for n in [1, 2] {
                components.push(format!(
                    "{{id: {name}-{n}, type: Machine, cycle_time: 9s, mtbf: {{dist: exponential, mean: 10min}}, mttr: 1min}}"
                ));
            }
            let pool = format!("[{name}-1, {name}-2]");
            flow.push(format!("{{from: {from}, to: {pool}}}"));
            flow.push(format!("{{from: {pool}, to: {to}}}"));
            return;
        }
        Way::Tested => {
            components.push(format!("{{id: m-{from}, type: Machine, cycle_time: 5s}}"));
            components.push(format!(
                "{{id: {name}, type: Inspection, inspection_time: 3s, scrap_rate: 5%, rework_rate: 20%, rework_to: m-{from}}}"
            ));
            flow.push(format!("[{from}, m-{from}, {name}]"));
            flow.push(format!("{{from: {name}, to: {to}}}"));
            return;
        }
    }
    flow.push(format!("[{from}, {name}]"));
    flow.push(format!("{{from: {name}, to: {to}}}"));
}

fn entries(list: Vec<String>) -> String {
    let lines: Vec<String> = list.into_iter().map(|line| format!("  - {line}")).collect();
    lines.join("\n")
}

fn yaml(lists: &Lists) -> String {
    let (mut materials, mut products) = (Vec::new(), Vec::new());
    let (mut components, mut flow) = (Vec::new(), Vec::new());
    let mut before: Option<String> = None;
    for (n, level) in lists.levels.iter().enumerate() {
        let to = if level.pair {
            format!("[a{n}-1, a{n}-2]")
        } else {
            format!("a{n}")
        };
        let mut bom = Vec::new();
        for (i, (qty, for_b, kind)) in level.lines.iter().enumerate() {
            let name = format!("m{n}-{i}");
            materials.push(format!("{{id: {name}, unit: parts}}"));
            // The main part is never 0.
            let for_b = for_b.map(|b| if i == 0 { b.max(1) } else { b });
            let by_variant = for_b.map_or(String::new(), |b| {
                format!(", qty_by_variant: {{b: {b} parts}}")
            });
            bom.push(format!(
                "{{material: {name}, qty: {qty} parts{by_variant}}}"
            ));
            let gap = if lists.random && i % 2 == 0 {
                format!(
                    ", interarrival: {{dist: exponential, mean: {}s}}",
                    6 / qty.min(&6) + 1
                )
            } else {
                String::new()
            };
            components.push(format!(
                "{{id: s{n}-{i}, type: Source, material: {name}, variants: {{a: 60%, b: 40%}}{gap}}}"
            ));
            way(
                &format!("s{n}-{i}"),
                &to,
                *kind,
                (&mut components, &mut flow),
            );
        }
        if let Some(before) = before {
            let line = format!("{{material: p{}, qty: 1 parts}}", n - 1);
            if lists.main_first {
                bom.insert(0, line);
            } else {
                bom.push(line);
            }
            flow.push(format!("{{from: {before}, to: {to}}}"));
        }
        products.push(format!("{{id: p{n}, bom: [{}]}}", bom.join(", ")));
        let setup = if level.setup {
            ", setup: {per_variant: 8s}"
        } else {
            ""
        };
        let failing = if level.failing {
            ", mtbf: {dist: exponential, mean: 15min}, mttr: {dist: exponential, mean: 1min}"
        } else {
            ""
        };
        let asm = |id: &str| {
            format!(
                "{{id: {id}, type: Assembly, produces: p{n}, cycle_time: {}s, capacity: {} parts{setup}{failing}}}",
                level.cycle, level.capacity
            )
        };
        if level.pair {
            components.extend([asm(&format!("a{n}-1")), asm(&format!("a{n}-2"))]);
        } else {
            components.push(asm(&format!("a{n}")));
        }
        before = Some(if let Some(rates) = level.test {
            let to = if rates.contains("rework") {
                format!(", rework_to: a{n}")
            } else {
                String::new()
            };
            components.push(format!(
                "{{id: t{n}, type: Inspection, inspection_time: 4s, {rates}{to}}}"
            ));
            flow.push(format!("[a{n}, t{n}]"));
            format!("t{n}")
        } else {
            to
        });
    }
    components.push("{id: sink, type: Sink}".to_owned());
    flow.push(format!(
        "{{from: {}, to: sink}}",
        before.unwrap_or_default()
    ));
    with_lists(
        &document("1h", &entries(components), &entries(flow)),
        &format!(
            "materials:\n{}\nproducts:\n{}",
            entries(materials),
            entries(products)
        ),
    )
}

/// Conservation recounted from every component at every event, not from the ledger.
fn in_full(text: &str, seed: u64) -> Result<(), TestCaseError> {
    use taktsim_core::{EngineConfig, NoTrace, RunLimits};
    let mut engine = support::registry()
        .build(load(text).document(), EngineConfig::new(seed))
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    engine.check_in_full();
    let limits = RunLimits::until(t("10min")).max_events(20_000_000);
    engine
        .run(limits, &mut NoTrace)
        .map(|_| ())
        .map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))
}

fn check(lists: &Lists) -> Result<(), TestCaseError> {
    let text = yaml(lists);
    let model = load(&text);
    let r = run_model(&model, lists.seed);
    check_records(&r);
    support::check_inspections(&r);
    let made = check_materials(&r, &model);
    prop_assert_eq!(r.report.summary.outcome, RunOutcome::Horizon);
    prop_assert_eq!(made.len(), lists.levels.len(), "{}", text);
    // No standstill: every product is still made in the last quarter of the run.
    for component in model.document().components() {
        let id = r.id(component.id());
        if component.params::<Assembly>().is_none() {
            continue;
        }
        let last = r
            .records
            .iter()
            .filter(|record| {
                matches!(record, taktsim_trace::Record::ItemCreated { by, .. } if *by == id)
            })
            .map(taktsim_trace::Record::time)
            .next_back();
        // The second of a pair may never be needed.
        prop_assert!(
            last.is_some_and(|time| time > t("45min")) || component.id().ends_with("-2"),
            "{} last started a unit at {:?} in\n{}",
            component.id(),
            last,
            text
        );
    }
    in_full(&text, lists.seed)?;
    let again = run_model(&model, lists.seed);
    prop_assert!(r.bytes == again.bytes);
    // The checks change nothing.
    let unchecked = support::registry()
        .prepare(&model, RunOptions::new().seed(lists.seed).without_checks())
        .and_then(|run| run.run(&mut taktsim_core::NoTrace))
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    prop_assert_eq!(unchecked.items, r.report.items);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 40,
        rng_seed: proptest::test_runner::RngSeed::Fixed(54),
        ..ProptestConfig::default()
    })]

    #[test]
    fn generated_parts_lists_are_built_exactly(lists in lists()) {
        check(&lists)?;
    }
}
