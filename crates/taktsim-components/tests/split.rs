//! Split, and pieces grouped into loads (ADR-0055): cases with constant times, counted by
//! hand in the comment by each test, and generated lines.

mod support;

use std::collections::BTreeMap;

use proptest::prelude::*;
use support::{Run, check_materials, check_records, document, load, run_model, t, with_lists};
use taktsim_components::{FlowMessage, MachineState, RunOptions};
use taktsim_core::RunOutcome;
use taktsim_trace::Record;
use taktsim_units::SimTime;

const PANELS: &str = "materials:
  - {id: panel, unit: parts}
  - {id: board, unit: parts}
  - {id: frame, unit: parts}";

/// `cut` with these keys, fed by a Source with these; `after` leads on from it.
fn panels(horizon: &str, source: &str, cut: &str, more: &str, flow: &str) -> String {
    let yaml = document(
        horizon,
        &format!(
            "  - {{id: panels, type: Source, material: panel{source}}}\n  \
             - {{id: cut, type: Split, takes: panel, {cut}}}\n{more}  \
             - {{id: sink, type: Sink}}"
        ),
        &format!("  - [panels, cut]\n{flow}"),
    );
    with_lists(&yaml, PANELS)
}

/// The run, with its trace checked, and the pieces of each material.
fn checked(yaml: &str, seed: u64) -> (Run, BTreeMap<String, u64>) {
    let model = load(yaml);
    let r = run_model(&model, seed);
    check_records(&r);
    let made = check_materials(&r, &model);
    assert_eq!(r.report.summary.outcome, RunOutcome::Horizon);
    (r, made)
}

fn delivered(r: &Run) -> Vec<u64> {
    let times = r.delivered().into_iter();
    times
        .map(|(time, _)| time.as_nanos() / 1_000_000_000)
        .collect()
}

fn share(r: &Run, id: &str, state: MachineState) -> f64 {
    r.state_shares(id)[usize::from(state.code())]
}

/// How many pieces each unit gave, by the material's position in the sorted ids.
fn yields(r: &Run) -> Vec<(u16, u32)> {
    let notes = r.records.iter().filter_map(|record| match record {
        Record::Note {
            message: FlowMessage::Pieces {
                count, material, ..
            },
            ..
        } => Some((material.get(), *count)),
        Record::Event { .. }
        | Record::Note { .. }
        | Record::Decision { .. }
        | Record::ItemCreated { .. }
        | Record::ItemDisposed { .. } => None,
    });
    notes.collect()
}

/// A cut of 60 s, then a sander of 10 s for each of three boards. The boards of the first
/// panel leave at 60, 70 and 80 s, and the next cut begins as the last has left: the place
/// is held until then. So a panel every 80 s, and the sander gives a board every 10 s of
/// 30 in it.
#[test]
fn the_place_is_free_when_the_last_piece_has_left() {
    let (r, made) = checked(
        &panels(
            "290s",
            "",
            "gives: [{material: board, qty: 3 parts}], cycle_time: 60s",
            "  - {id: sand, type: Machine, cycle_time: 10s}\n",
            "  - [cut, sand, sink]",
        ),
        1,
    );
    assert_eq!(delivered(&r), [70, 80, 90, 150, 160, 170, 230, 240, 250]);
    assert_eq!(made["board"], 9);
    assert_eq!(r.report.items.consumed.get(), 3);
    // Blocked for the 20 s after each cut, at 60, 140 and 220 s.
    let blocked = share(&r, "cut", MachineState::Blocked);
    assert!((blocked - 60.0 / 290.0).abs() < 1e-9, "{blocked}");
}

/// With two work places the boards of one panel take one of them: the other goes on.
/// Both panels are cut at 60 s, and six boards leave one every 30 s: at 60, 90, 120 the
/// first panel's, so the next cut begins at 120 s; at 150, 180, 210 the second's.
#[test]
fn all_pieces_of_a_unit_hold_one_place() {
    let (r, _) = checked(
        &panels(
            "215s",
            "",
            "gives: [{material: board, qty: 3 parts}], cycle_time: 60s, capacity: 2 parts",
            "  - {id: sand, type: Machine, cycle_time: 30s}\n",
            "  - [cut, sand, sink]",
        ),
        1,
    );
    assert_eq!(delivered(&r), [90, 120, 150, 180, 210]);
    let taken: Vec<u64> = r
        .arrivals("cut")
        .iter()
        .map(|e| e.time.as_nanos() / 1_000_000_000)
        .collect();
    assert_eq!(taken, [0, 0, 120, 210]);
}

/// A rule that reads the queue counts a cut panel once, however many boards wait there.
/// `cut-1` is done with a panel after 5 s and then holds its boards for good, `cut-2` holds
/// panels: they take turns, from 10 s on, the first where both have as many.
#[test]
fn the_pieces_of_a_unit_count_as_one_in_a_queue() {
    let yaml = with_lists(
        &document(
            "55s",
            "  - {id: panels, type: Source, material: panel, interarrival: 10s}\n  \
             - {id: cut-1, type: Split, takes: panel, gives: [{material: board, qty: 4 parts}], \
             cycle_time: 5s, capacity: 3 parts}\n  \
             - {id: cut-2, type: Split, takes: panel, gives: [{material: board, qty: 4 parts}], \
             cycle_time: 1000s, capacity: 3 parts}\n  \
             - {id: sand, type: Machine, cycle_time: 1000s}\n  \
             - {id: sink, type: Sink}",
            "  - {from: panels, to: [cut-1, cut-2], choose: shortest_queue}\n  \
             - [cut-1, sand, sink]\n  - [cut-2, sink]",
        ),
        PANELS,
    );
    let (r, _) = checked(&yaml, 1);
    let taken = |id: &str| -> Vec<u64> {
        let arrivals = r.arrivals(id);
        let times = arrivals.iter().map(|e| e.time.as_nanos());
        times.map(|t| t / 1_000_000_000).collect()
    };
    assert_eq!(taken("cut-1"), [10, 30, 50]);
    assert_eq!(taken("cut-2"), [20, 40]);
}

/// A Split whose own edge sends some of its pieces back: they leave it too, so its place
/// is free. A panel becomes a board, and a board two panels, of which 30 % go round again.
#[test]
fn a_split_sends_pieces_back_itself() {
    let yaml = with_lists(
        &document(
            "8h",
            "  - {id: panels, type: Source, material: panel}\n  \
             - {id: wash, type: Machine, cycle_time: 5s}\n  \
             - {id: cut, type: Split, takes: panel, gives: [{material: board, qty: 1 parts}], \
             cycle_time: 5s}\n  \
             - {id: trim, type: Split, takes: board, gives: [{material: panel, qty: 2 parts}], \
             cycle_time: 10s}\n  \
             - {id: sink, type: Sink}",
            "  - [panels, wash, cut, trim]\n  - {from: trim, split: {wash: 30%, sink: 70%}}",
        ),
        PANELS,
    );
    let (r, _) = checked(&yaml, 1);
    // `trim` takes a board every 10 s all the time: no place is lost to pieces sent back.
    assert!(r.arrivals("trim").len() > 2_800);
    let back = |m: &FlowMessage| matches!(m, FlowMessage::Return(_));
    assert!(r.times("wash", back).len() > 1_000);
}

/// A sampled yield is all this line draws, so a result has to say that a seed matters.
#[test]
fn a_mix_draws_random_numbers() {
    let yaml = |amount: &str| {
        let cut = format!("gives: [{{material: board, {amount}}}], cycle_time: 60s");
        load(&panels("1h", "", &cut, "", "  - [cut, sink]"))
    };
    let draws = |amount: &str| support::registry().draws_random(yaml(amount).document());
    assert!(!draws("qty: 2 parts"));
    assert!(draws(
        "qty_mix: [{qty: 2 parts, share: 50%}, {qty: 1 parts, share: 50%}]"
    ));
}

/// Boards and frames each go their own way, in the order of the list, and a variant with
/// its own number gives that many.
#[test]
fn each_material_goes_its_own_way_and_a_variant_has_its_number() {
    let (r, made) = checked(
        &panels(
            "250s",
            ", sequence: [slim, wide]",
            "gives: [{material: frame, qty: 2 parts, qty_by_variant: {wide: 0 parts}}, \
             {material: board, qty: 1 parts, qty_by_variant: {wide: 4 parts}}], cycle_time: 60s",
            "  - {id: frames, type: Sink}\n",
            "  - {from: cut, when: \"material == 'frame'\", to: frames}\n  - {from: cut, to: sink}",
        ),
        1,
    );
    // Sorted: board 0, frame 1, panel 2.
    assert_eq!(yields(&r), [(1, 2), (0, 1), (0, 4), (1, 2), (0, 1), (0, 4)]);
    assert_eq!((made["frame"], made["board"]), (4, 10));
    assert_eq!(r.arrivals("frames").len(), 4);
    assert_eq!(
        r.arrival_variants("sink"),
        [
            "slim", "wide", "wide", "wide", "wide", "slim", "wide", "wide", "wide", "wide"
        ]
    );
}

/// A unit that gives nothing frees its place at once, and the machine passes through
/// `blocked` for zero time.
#[test]
fn a_unit_may_give_nothing() {
    let (r, made) = checked(
        &panels(
            "250s",
            ", sequence: [bad, good]",
            "gives: [{material: board, qty: 1 parts, qty_by_variant: {bad: 0 parts}}], \
             cycle_time: 60s",
            "",
            "  - [cut, sink]",
        ),
        1,
    );
    assert_eq!(delivered(&r), [120, 240]);
    assert_eq!((made["board"], r.report.items.consumed.get()), (2, 4));
    assert!(share(&r, "cut", MachineState::Blocked).abs() < 1e-12);
    let states: Vec<_> = r
        .machine_notes("cut")
        .iter()
        .map(|(_, n)| n.state)
        .collect();
    assert_eq!(
        states[..3],
        [
            MachineState::Idle,
            MachineState::Busy,
            MachineState::Blocked
        ]
    );
}

/// A sampled yield: the shares are those stated, within four standard errors, and every
/// unit gives one of the counts. The seed was fixed when the test was written.
#[test]
fn a_mix_draws_each_count_by_its_share() {
    let (r, _) = checked(
        &panels(
            "100h",
            "",
            "gives: [{material: board, qty_mix: [{qty: 8 parts, share: 70%}, \
             {qty: 0 parts, share: 10%}, {qty: 7 parts, share: 20%}]}, \
             {material: frame, qty: 1 parts}], cycle_time: 30s",
            "",
            "  - [cut, sink]",
        ),
        55,
    );
    let units = r.report.items.consumed.get();
    assert_eq!(units, 12_000);
    let notes = yields(&r);
    let of = |count: u32| notes.iter().filter(|(m, n)| (*m, *n) == (0, count)).count();
    assert_eq!(notes.iter().filter(|(m, _)| *m == 1).count(), 12_000);
    let none = 12_000 - of(8) - of(7);
    for (found, share) in [(of(8), 0.7_f64), (of(7), 0.2), (none, 0.1)] {
        let error = (12_000.0 * share * (1.0 - share)).sqrt();
        #[allow(clippy::cast_precision_loss)] // At most 12,000.
        let off = found as f64 - 12_000.0 * share;
        assert!(off.abs() < 4.0 * error, "{found} at {share}");
    }
}

/// Six bricks to a load, by an Assembly, and back by a Split that says no number.
const LOADS: &str = "materials:
  - {id: brick, unit: parts}
products:
  - {id: load, bom: [{material: brick, qty: 6 parts}]}";

/// Bricks every 10 s, loads set in 5 s, fired for 100 s with room for two, and unloaded in
/// 20 s: a load is there every 60 s, its last brick at 60, 120 … s, set at 65, fired at
/// 165, unloaded at 185. The bricks leave as old as the first of the load, 175 s.
#[test]
fn a_load_gives_back_what_went_in() {
    let yaml = document(
        "400s",
        "  - {id: press, type: Source, material: brick, interarrival: 10s}\n  \
         - {id: set, type: Assembly, produces: load, cycle_time: 5s}\n  \
         - {id: kiln, type: Machine, cycle_time: 100s, capacity: 2 parts}\n  \
         - {id: unload, type: Split, takes: load, cycle_time: 20s}\n  \
         - {id: sink, type: Sink}",
        "  - [press, set, kiln, unload, sink]",
    );
    let (r, made) = checked(&with_lists(&yaml, LOADS), 1);
    let at = |k: u64| 185 + 60 * k;
    let expected: Vec<u64> = (0..4).flat_map(|k| [at(k); 6]).collect();
    assert_eq!(delivered(&r), expected);
    assert_eq!((made["load"], made["brick"]), (6, 24));
    // Six loads took 36 bricks, and four loads were taken apart.
    assert_eq!(r.report.items.consumed.get(), 36 + 4);
}

/// Bricks that fail the last test go back to the press, through the kiln once more. In a
/// lane no bound can be put on, since a load brings back six at once: 1 s a test, 10 s a
/// press.
#[test]
fn a_loop_through_a_split_has_a_lane_without_a_bound() {
    let yaml = |rework: &str| {
        let yaml = document(
            "8h",
            &format!(
                "  - {{id: green, type: Source, material: brick}}\n  \
                 - {{id: press, type: Machine, cycle_time: 10s}}\n  \
                 - {{id: set, type: Assembly, produces: load, cycle_time: 5s}}\n  \
                 - {{id: kiln, type: Machine, cycle_time: 100s, capacity: 2 parts}}\n  \
                 - {{id: unload, type: Split, takes: load, cycle_time: 20s}}\n  \
                 - {{id: check, type: Inspection, inspection_time: 1s, {rework}, rework_to: press}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [green, press, set, kiln, unload, check, sink]",
        );
        let lists = LOADS.replace("6 parts", "40 parts");
        with_lists(&yaml, &lists)
    };
    let (r, made) = checked(&yaml("rework_rate: 20%"), 3);
    support::check_inspections(&r);
    let [passed, reworked, _] = r.outcomes("check");
    assert!(passed > 1_000 && reworked > 200, "{passed} {reworked}");
    assert!(made["brick"] >= passed + reworked);
    // Eight or so come back within 40 s, and the lane holds more than C would allow: the
    // places of the loop are 1 + 1 + 2 + 1 + 1.
    let mut lane = 0_i64;
    let mut most = 0;
    let press = r.id("press");
    for record in &r.records {
        if let Record::Event {
            target, message, ..
        } = record
            && *target == press
        {
            if matches!(message, FlowMessage::Return(_)) {
                lane += 1;
            } else if matches!(message, FlowMessage::CycleDone { .. }) {
                lane = (lane - 1).max(0);
            }
            most = most.max(lane);
        }
    }
    assert!(most > 6, "{most} on the lane");
}

/// The Assembly keeps what a variant of the pieces can ask for: they are `x` like the
/// panels they came from, which take two bolts, not the 50 of other variants.
#[test]
fn an_assembly_knows_the_variants_of_the_pieces_it_joins() {
    let yaml = with_lists(
        &document(
            "20min",
            "  - {id: panels, type: Source, material: panel, sequence: [x]}\n  \
             - {id: cut, type: Split, takes: panel, gives: [{material: board, qty: 4 parts}], \
             cycle_time: 5s}\n  \
             - {id: bolts, type: Source, material: bolt}\n  \
             - {id: join, type: Assembly, produces: shelf, cycle_time: 20s}\n  \
             - {id: sink, type: Sink}",
            "  - [panels, cut, join, sink]\n  - [bolts, join]",
        ),
        "materials: [{id: panel, unit: parts}, {id: board, unit: parts}, {id: bolt, unit: parts}]\n\
         products:\n  - {id: shelf, bom: [{material: board, qty: 1 parts}, \
         {material: bolt, qty: 50 parts, qty_by_variant: {x: 2 parts}}]}",
    );
    let (r, made) = checked(&yaml, 1);
    assert!(made["shelf"] >= 50, "{made:?}");
    // A shelf in work, two bolts and the boards beside it, those still at `cut`, a panel.
    let held = r.report.items.held.get();
    assert!(held <= 12, "{held}");
}

/// A limit on reworks is fine where a Split only lies beside the way back: what `mill`
/// sends to `cut` never comes to the test.
#[test]
fn a_split_beside_the_way_back_leaves_the_limit() {
    let yaml = with_lists(
        &document(
            "2h",
            "  - {id: panels, type: Source, material: panel, variants: {x: 50%, z: 50%}}\n  \
             - {id: mill, type: Machine, cycle_time: 10s}\n  \
             - {id: cut, type: Split, takes: panel, gives: [{material: board, qty: 2 parts}], \
             cycle_time: 5s}\n  \
             - {id: check, type: Inspection, inspection_time: 5s, rework_rate: 50%, \
             max_reworks: 1, rework_to: mill}\n  \
             - {id: sink, type: Sink}",
            "  - [panels, mill]\n  - {from: mill, to: cut, when: \"variant == 'x'\"}\n  \
             - {from: mill, to: check}\n  - {from: [cut, check], to: sink}",
        ),
        PANELS,
    );
    let (r, _) = checked(&yaml, 1);
    let [_, reworked, scrapped] = r.outcomes("check");
    assert!(reworked > 50 && scrapped > 10, "{reworked} {scrapped}");
}

/// A limit on reworks still holds where the way back passes no Split: the loads are
/// inspected before the kiln, and the bricks after.
#[test]
fn a_limit_on_reworks_before_the_split_holds() {
    let yaml = document(
        "8h",
        "  - {id: press, type: Source, material: brick}\n  \
         - {id: set, type: Assembly, produces: load, cycle_time: 50s}\n  \
         - {id: load-check, type: Inspection, inspection_time: 5s, rework_rate: 60%, rework_to: set, max_reworks: 2}\n  \
         - {id: kiln, type: Machine, cycle_time: 100s, capacity: 2 parts}\n  \
         - {id: unload, type: Split, takes: load, cycle_time: 20s}\n  \
         - {id: check, type: Inspection, inspection_time: 1s, scrap_rate: 5%}\n  \
         - {id: sink, type: Sink}",
        "  - [press, set, load-check, kiln, unload, check, sink]",
    );
    let (r, _) = checked(&with_lists(&yaml, LOADS), 3);
    support::check_inspections(&r);
    let [passed, reworked, scrapped] = r.outcomes("load-check");
    assert!(passed > 100 && reworked > 100 && scrapped > 10);
}

/// A Split pauses for a failure, follows a shift, and changes over like a Machine: down
/// from 90 to 100 s, so the second panel, begun at 60, ends at 130 s.
#[test]
fn a_failure_pauses_the_cut() {
    let (r, _) = checked(
        &panels(
            "180s",
            "",
            "gives: [{material: board, qty: 2 parts}], cycle_time: 60s, mtbf: 90s, mttr: 10s",
            "",
            "  - [cut, sink]",
        ),
        1,
    );
    assert_eq!(delivered(&r), [60, 60, 130, 130]);
}

/// A changeover of 30 s before each panel but the first, of another variant.
#[test]
fn a_changeover_by_the_variant_of_the_unit() {
    let (r, _) = checked(
        &panels(
            "250s",
            ", sequence: [slim, wide]",
            "gives: [{material: board, qty: 1 parts}], cycle_time: 60s, setup: {per_variant: 30s}",
            "",
            "  - [cut, sink]",
        ),
        1,
    );
    assert_eq!(delivered(&r), [60, 150, 240]);
}

/// One generated line: a Split after a Source or a load, its pieces to one place or two.
#[derive(Debug, Clone)]
struct Line {
    /// Per material given: the count for `a`, the count for `b`, or a mix of two.
    gives: Vec<Given>,
    /// The panels come in loads of this many, set by an Assembly, or alone.
    load: Option<u32>,
    cycle: u32,
    capacity: u32,
    /// More keys of the Split: a changeover, failures.
    keys: String,
    /// The time of the station after it, and its room before that.
    after: (u32, u32),
    /// The first material goes its own way.
    ways: bool,
    /// What inspects the pieces at the end.
    test: Option<&'static str>,
    /// Two Splits side by side.
    pair: bool,
    /// The Source's `interarrival`, if it has one.
    gap: &'static str,
    seed: u64,
}

#[derive(Debug, Clone, Copy)]
enum Given {
    Stated(u32, Option<u32>),
    Mix(u32, u32),
}

const SETUP: &str = ", setup: {per_variant: 8s}";
const FAILING: &str =
    ", mtbf: {dist: exponential, mean: 5min}, mttr: {dist: exponential, mean: 30s}";
const GAP: &str = ", interarrival: {dist: exponential, mean: 12s}";

fn line() -> impl Strategy<Value = Line> {
    let given = prop_oneof![
        (1_u32..9, prop::option::of(0_u32..9)).prop_map(|(a, b)| Given::Stated(a, b)),
        (0_u32..5, 5_u32..12).prop_map(|(few, many)| Given::Mix(few, many)),
    ];
    let tests = [
        "scrap_rate: 20%",
        "rework_rate: 30%, rework_to: next",
        "scrap_rate: 5%, rework_rate: 20%, rework_to: next, max_reworks: 2",
    ];
    (
        prop::collection::vec(given, 1..4),
        prop::option::of(1_u32..7),
        (5_u32..60, 1_u32..4),
        any::<[bool; 5]>(),
        (1_u32..20, 1_u32..10),
        prop::option::of(prop::sample::select(tests.to_vec())),
        any::<u64>(),
    )
        .prop_map(|(gives, load, cycle, flags, after, test, seed)| Line {
            gives,
            load,
            cycle: cycle.0,
            capacity: cycle.1,
            keys: [(flags[0], SETUP), (flags[1], FAILING)]
                .into_iter()
                .filter_map(|(on, keys)| on.then_some(keys))
                .collect(),
            after,
            ways: flags[2],
            test,
            pair: flags[3],
            gap: if flags[4] { GAP } else { "" },
            seed,
        })
}

fn entries(list: &[String]) -> String {
    let lines: Vec<String> = list.iter().map(|line| format!("  - {line}")).collect();
    lines.join("\n")
}

fn yaml(line: &Line) -> String {
    let mut lists = vec!["materials:\n  - {id: panel, unit: parts}".to_owned()];
    let mut gives = Vec::new();
    for (i, given) in line.gives.iter().enumerate() {
        lists.push(format!("  - {{id: g{i}, unit: parts}}"));
        gives.push(match given {
            Given::Stated(a, None) => format!("{{material: g{i}, qty: {a} parts}}"),
            Given::Stated(a, Some(b)) => format!(
                "{{material: g{i}, qty: {a} parts, qty_by_variant: {{b: {b} parts}}}}"
            ),
            Given::Mix(few, many) => format!(
                "{{material: g{i}, qty_mix: [{{qty: {many} parts, share: 60%}}, {{qty: {few} parts, share: 40%}}]}}"
            ),
        });
    }
    let mut components = vec![format!(
        "{{id: panels, type: Source, material: panel, variants: {{a: 60%, b: 40%}}{}}}",
        line.gap
    )];
    let mut flow = Vec::new();
    let cuts = if line.pair { "[cut-1, cut-2]" } else { "cut-1" };
    if let Some(load) = line.load {
        lists.push(format!(
            "products:\n  - {{id: pack, bom: [{{material: panel, qty: {load} parts}}]}}"
        ));
        components.push("{id: pack, type: Assembly, produces: pack, cycle_time: 3s}".to_owned());
        components.push("{id: unpack, type: Split, takes: pack, cycle_time: 4s}".to_owned());
        flow.push("[panels, pack, unpack]".to_owned());
        flow.push(format!("{{from: unpack, to: {cuts}}}"));
    } else {
        flow.push(format!("{{from: panels, to: {cuts}}}"));
    }
    for id in if line.pair {
        &["cut-1", "cut-2"][..]
    } else {
        &["cut-1"]
    } {
        components.push(format!(
            "{{id: {id}, type: Split, takes: panel, gives: [{}], cycle_time: {}s, capacity: {} parts{}}}",
            gives.join(", "),
            line.cycle,
            line.capacity,
            line.keys,
        ));
        if line.ways {
            flow.push(format!(
                "{{from: {id}, when: \"material == 'g0'\", to: side}}"
            ));
        }
        flow.push(format!("{{from: {id}, to: room}}"));
    }
    components.push(format!(
        "{{id: room, type: Buffer, capacity: {} parts}}",
        line.after.1
    ));
    components.push(format!(
        "{{id: next, type: Machine, cycle_time: {}s}}",
        line.after.0
    ));
    if line.ways {
        components.push("{id: side, type: Sink}".to_owned());
    }
    if let Some(rates) = line.test {
        components.push(format!(
            "{{id: check, type: Inspection, inspection_time: 1s, {rates}}}"
        ));
        flow.push("[room, next, check, sink]".to_owned());
    } else {
        flow.push("[room, next, sink]".to_owned());
    }
    components.push("{id: sink, type: Sink}".to_owned());
    with_lists(
        &document("1h", &entries(&components), &entries(&flow)),
        &lists.join("\n"),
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

fn check(line: &Line) -> Result<(), TestCaseError> {
    let text = yaml(line);
    let model = load(&text);
    let r = run_model(&model, line.seed);
    check_records(&r);
    support::check_inspections(&r);
    let made = check_materials(&r, &model);
    prop_assert_eq!(r.report.summary.outcome, RunOutcome::Horizon);
    // Each count is one the line can give.
    let ids = model.document().material_ids();
    for (material, count) in yields(&r) {
        let name = ids[usize::from(material)];
        let Some(i) = name.strip_prefix('g').and_then(|n| n.parse::<usize>().ok()) else {
            continue;
        };
        let fits = match line.gives[i] {
            Given::Stated(a, b) => count == a || Some(count) == b,
            Given::Mix(few, many) => count == few || count == many,
        };
        prop_assert!(fits, "{} of {}", count, name);
    }
    // No standstill: pieces still reach the end in the last quarter of the run.
    prop_assert!(!made.is_empty());
    let last = r.delivered().last().map(|(time, _)| *time);
    prop_assert!(last > Some(t("45min")), "{:?} in\n{}", last, text);
    in_full(&text, line.seed)?;
    let again = run_model(&model, line.seed);
    prop_assert!(r.bytes == again.bytes);
    // The checks change nothing.
    let unchecked = support::registry()
        .prepare(&model, RunOptions::new().seed(line.seed).without_checks())
        .and_then(|run| run.run(&mut taktsim_core::NoTrace))
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    prop_assert_eq!(unchecked.items, r.report.items);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 40,
        rng_seed: proptest::test_runner::RngSeed::Fixed(55),
        ..ProptestConfig::default()
    })]

    #[test]
    fn generated_lines_with_a_split_give_what_they_say(line in line()) {
        check(&line)?;
    }
}

/// A piece is as old as its unit's release, and carries its priority and due date.
#[test]
fn a_piece_takes_over_from_its_unit() {
    let source = ", interarrival: {dist: exponential, mean: 1min}, priority_mix: [{priority: 1, \
                  share: 50%}, {priority: 3, share: 50%}], due_in: {dist: uniform, min: 1h, max: 3h}";
    // `check_materials` compares each piece with its unit.
    let (r, made) = checked(
        &panels(
            "8h",
            source,
            "gives: [{material: board, qty: 4 parts}], cycle_time: 30s",
            "",
            "  - [cut, sink]",
        ),
        5,
    );
    assert!(made["board"] > 1_500);
    let priorities = r.arrivals("sink");
    let high = priorities
        .iter()
        .filter(|e| support::arrive_attrs(e).is_some_and(|a| a.priority == 3))
        .count();
    assert!(high > 400 && priorities.len() - high > 400);
    assert!(r.delivered().iter().all(|(time, _)| *time > SimTime::START));
}
