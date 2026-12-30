//! Equipment that stations share (ADR-0069), each case worked out by hand from constant
//! times and read back from the trace.

mod support;

use std::collections::BTreeMap;

use proptest::prelude::*;
use support::{Run, check_records, run, try_load};
use taktsim_components::{EquipmentMessage, FlowMessage, MachineState, PieceState};
use taktsim_core::{Disposal, ItemId};
use taktsim_trace::Record;
use taktsim_units::SimTime;

/// A model of `components`, each `id: …, type: …, keys`, and `flow`.
fn model(horizon: &str, components: &[&str], flow: &[&str], shifts: &str) -> String {
    let list = |entries: &[&str]| format!("  - {}\n", entries.join("\n  - "));
    let components: Vec<String> = components.iter().map(|c| format!("{{{c}}}")).collect();
    let components: Vec<&str> = components.iter().map(String::as_str).collect();
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, horizon: \
         {horizon}, start: \"2026-03-02T06:00:00+01:00\"}}\ncomponents:\n{}flow:\n{}{shifts}",
        list(&components),
        list(flow)
    )
}

/// What `station` is from when on, as `time state`; a state of no length is left out.
fn states(r: &Run, station: &str) -> Vec<String> {
    let mut states: Vec<(SimTime, MachineState)> = Vec::new();
    for (time, note) in r.machine_notes(station) {
        states.pop_if(|(at, _)| *at == time);
        if states.last().is_none_or(|(_, last)| *last != note.state) {
            states.push((time, note.state));
        }
    }
    states
        .into_iter()
        .map(|(time, state)| format!("{time} {}", state.as_str()))
        .collect()
}

/// What each piece of `equipment` does from when on, as `time number state`; what takes no
/// time is left out.
fn pieces(r: &Run, equipment: &str) -> Vec<String> {
    let id = r.id(equipment);
    let mut notes: Vec<(SimTime, u16, PieceState, Option<ItemId>)> = Vec::new();
    for record in &r.records {
        let Record::Note {
            time,
            by,
            message: FlowMessage::Equipment(EquipmentMessage::State(note)),
        } = record
        else {
            continue;
        };
        assert_eq!(note.unit.is_some(), note.state == PieceState::Held);
        if *by == id {
            notes.retain(|(when, piece, ..)| (when, *piece) != (time, note.piece));
            let unit = note.unit;
            notes.push((*time, note.piece, note.state, unit));
        }
    }
    let mut last = BTreeMap::new();
    notes.retain(|(_, piece, state, unit)| {
        last.insert(*piece, (*state, *unit)) != Some((*state, *unit))
    });
    notes
        .into_iter()
        .map(|(time, piece, state, _)| format!("{time} {piece} {}", state.as_str()))
        .collect()
}

/// When units reach a Sink.
fn delivered(r: &Run) -> Vec<String> {
    r.delivered()
        .iter()
        .map(|(time, _)| time.to_string())
        .collect()
}

/// Three stations of one unit each, 1, 3 and 2 min, through which each unit goes on a pallet
/// that is back after 1 min.
fn round(count: u32) -> String {
    model(
        "24min",
        &[
            "id: source, type: Source",
            &format!("id: pallets, type: Equipment, count: {count}, return_time: 1min"),
            "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
            "id: mill, type: Machine, cycle_time: 3min",
            "id: drill, type: Machine, cycle_time: 2min, releases: pallets",
            "id: sink, type: Sink",
        ],
        &["[source, load, mill, drill, sink]"],
        "",
    )
}

/// A pallet is 1 + 3 + 2 + 1 = 7 min on its way, so one of them carries a unit every 7 min,
/// two of them two, and with three the mill sets the pace, every 3 min.
#[test]
fn fewer_pallets_than_places_set_the_pace() {
    let one = run(&round(1), 1);
    assert_eq!(delivered(&one), ["6min", "13min", "20min"]);
    assert_eq!(
        states(&one, "load"),
        [
            "0s busy",
            "1min unequipped",
            "7min busy",
            "8min unequipped",
            "14min busy",
            "15min unequipped",
            "21min busy",
            "22min unequipped"
        ]
    );
    assert_eq!(
        pieces(&one, "pallets")[..4],
        [
            "0s 0 held",
            "6min 0 returning",
            "7min 0 held",
            "13min 0 returning"
        ]
    );
    let two = run(&round(2), 1);
    assert_eq!(
        delivered(&two),
        ["6min", "9min", "13min", "16min", "20min", "23min"]
    );
    let three = run(&round(3), 1);
    assert_eq!(
        delivered(&three),
        ["6min", "9min", "12min", "15min", "18min", "21min", "24min"]
    );
}

const GRIPPER: &str = "id: gripper, type: Equipment, count: 1";

/// `a` and `b` always have work of 2 and 3 min and share a gripper: it goes to who has waited
/// longer, so in turn.
#[test]
fn a_gripper_goes_to_who_waits_longest() {
    let r = run(
        &model(
            "12min",
            &[
                "id: in-a, type: Source",
                "id: in-b, type: Source",
                GRIPPER,
                "id: b, type: Machine, cycle_time: 3min, uses: gripper",
                "id: a, type: Machine, cycle_time: 2min, uses: gripper",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "",
        ),
        1,
    );
    // Both ask at once at the start: `b` is written first.
    assert_eq!(
        states(&r, "b"),
        [
            "0s busy",
            "3min unequipped",
            "5min busy",
            "8min unequipped",
            "10min busy"
        ]
    );
    assert_eq!(
        states(&r, "a"),
        [
            "0s unequipped",
            "3min busy",
            "5min unequipped",
            "8min busy",
            "10min unequipped"
        ]
    );
}

/// `big` needs both kinds and gets both or none: `long` has the crane for 5 min at a time and
/// `small` the gripper for 2, so that both are first free at once at 10 min. Until then `big`
/// keeps neither from the others.
#[test]
fn a_station_gets_all_it_needs_or_nothing() {
    let r = run(
        &model(
            "12min",
            &[
                "id: in-1, type: Source",
                "id: in-2, type: Source",
                "id: in-3, type: Source",
                "id: crane, type: Equipment, count: 1",
                GRIPPER,
                "id: long, type: Machine, cycle_time: 5min, uses: crane",
                "id: small, type: Machine, cycle_time: 2min, uses: gripper",
                "id: big, type: Machine, cycle_time: 1min, uses: gripper, attaches: crane",
                "id: clear, type: Machine, cycle_time: 1min, releases: crane",
                "id: out, type: Sink",
            ],
            &[
                "[in-1, long, out]",
                "[in-2, small, out]",
                "[in-3, big, clear, out]",
            ],
            "",
        ),
        1,
    );
    assert_eq!(
        states(&r, "big"),
        ["0s unequipped", "10min busy", "11min unequipped"]
    );
    // The gripper is back with the cycle of `big`, the crane with that of `clear`.
    assert_eq!(
        states(&r, "small"),
        ["0s busy", "10min unequipped", "11min busy"]
    );
    assert_eq!(
        states(&r, "long"),
        ["0s busy", "10min unequipped", "12min busy"]
    );
}

/// Who stops while it waits asks anew; who has the gripper keeps it through a stop.
#[test]
fn a_stop_keeps_the_gripper_and_ends_a_wait() {
    let jam = |at: &str| {
        format!("stops: [{{stop: jam, every: {{calendar_time: {at}}}, duration: 4min}}]")
    };
    let r = run(
        &model(
            "18min",
            &[
                "id: in-a, type: Source",
                "id: in-b, type: Source",
                GRIPPER,
                &format!(
                    "id: a, type: Machine, cycle_time: 5min, uses: gripper, {}",
                    jam("3min")
                ),
                "id: b, type: Machine, cycle_time: 1min, uses: gripper",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "",
        ),
        1,
    );
    // `a` works 3 min, stands 4 and works 2 more; it stands again at 10 min, 3 min of calendar
    // time after its last stop, while it waits for `b`, which then has the gripper for four
    // cycles until `a` asks again at 14 min.
    assert_eq!(
        states(&r, "a"),
        [
            "0s busy",
            "3min down",
            "7min busy",
            "9min unequipped",
            "10min down",
            "14min busy",
            "17min down"
        ]
    );
    assert_eq!(
        states(&r, "b"),
        ["0s unequipped", "9min busy", "14min unequipped"]
    );
}

/// `a` and `b` have the gripper in turn, 2 min each. The 3 min of running time to the stop of
/// `a` are its cycle and half of the next, without the wait between them.
#[test]
fn a_wait_for_the_gripper_is_no_running_time() {
    let r = run(
        &model(
            "9min",
            &[
                "id: in-a, type: Source",
                "id: in-b, type: Source",
                GRIPPER,
                "id: a, type: Machine, cycle_time: 2min, uses: gripper, stops: [{stop: jam, \
                 every: {running_time: 3min}, duration: 1min}]",
                "id: b, type: Machine, cycle_time: 2min, uses: gripper",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "",
        ),
        1,
    );
    assert_eq!(
        states(&r, "a"),
        [
            "0s busy",
            "2min unequipped",
            "4min busy",
            "5min down",
            "6min busy",
            "7min unequipped",
            "9min busy"
        ]
    );
}

/// With `work: finish` a cycle that has begun ends after the shift. One that waits for its
/// gripper has not begun, so `a` goes home, and asks anew the next time.
#[test]
fn who_still_waits_as_the_shift_ends_finishes_nothing() {
    let r = run(
        &model(
            "16min",
            &[
                "id: day, type: ShiftCalendar, pattern: [{shift: s, days: [mon], from: \"06:00\", \
                 to: \"06:03\"}, {shift: t, days: [mon], from: \"06:08\", to: \"07:00\"}]",
                "id: in-a, type: Source",
                "id: in-b, type: Source",
                GRIPPER,
                "id: b, type: Machine, cycle_time: 5min, uses: gripper",
                "id: a, type: Machine, cycle_time: 1min, uses: gripper",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "shifts:\n  - {calendar: day, applies_to: [a], work: finish}\n",
        ),
        1,
    );
    assert_eq!(
        states(&r, "a"),
        [
            "0s unequipped",
            "3min off",
            "8min unequipped",
            "10min busy",
            "11min unequipped",
            "16min busy"
        ]
    );
}

/// A station asks for the gripper once it has changed over: until then `b` has it.
#[test]
fn a_changeover_needs_no_equipment_yet() {
    let r = run(
        &model(
            "8min",
            &[
                "id: in-a, type: Source, sequence: [red, blue]",
                "id: in-b, type: Source",
                GRIPPER,
                "id: a, type: Machine, cycle_time: 1min, uses: gripper, setup: {per_variant: 3min}",
                "id: b, type: Machine, cycle_time: 2min, uses: gripper",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "",
        ),
        1,
    );
    assert_eq!(
        states(&r, "a"),
        [
            "0s busy",
            "1min setup",
            "4min unequipped",
            "5min busy",
            "6min setup"
        ]
    );
    assert_eq!(
        states(&r, "b"),
        ["0s unequipped", "1min busy", "5min unequipped", "6min busy"]
    );
}

/// The shift of `a` ends in its cycle: the gripper stays with its unit until it goes on.
#[test]
fn a_shift_that_ends_keeps_the_gripper_with_the_unit() {
    let r = run(
        &model(
            "20min",
            &[
                "id: day, type: ShiftCalendar, pattern: [{shift: s, days: [mon], from: \"06:00\", \
                 to: \"06:03\"}, {shift: t, days: [mon], from: \"06:10\", to: \"07:00\"}]",
                "id: in-a, type: Source",
                "id: in-b, type: Source",
                GRIPPER,
                "id: a, type: Machine, cycle_time: 5min, uses: gripper",
                "id: b, type: Machine, cycle_time: 1min, uses: gripper",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "shifts:\n  - {calendar: day, applies_to: [a], work: pause}\n",
        ),
        1,
    );
    assert_eq!(states(&r, "a")[..3], ["0s busy", "3min off", "10min busy"]);
    assert_eq!(states(&r, "b")[..2], ["0s unequipped", "12min busy"]);
    assert_eq!(pieces(&r, "gripper")[..2], ["0s 0 held", "12min 0 held"]);
}

/// Equipment comes before people: the fitter is only asked for once the gripper is there.
#[test]
fn people_are_called_once_the_equipment_is_there() {
    let r = run(
        &model(
            "10min",
            &[
                "id: in-a, type: Source",
                "id: in-b, type: Source",
                GRIPPER,
                "id: worker, type: Operator, people: 1",
                "id: a, type: Machine, cycle_time: 4min, uses: gripper",
                "id: b, type: Machine, cycle_time: 1min, uses: gripper, cycle_by: worker",
                "id: out, type: Sink",
            ],
            &["[in-a, a, out]", "[in-b, b, out]"],
            "",
        ),
        1,
    );
    assert_eq!(
        states(&r, "b")[..3],
        ["0s unequipped", "4min busy", "5min unequipped"]
    );
    let first = r.records.iter().find_map(|record| match record {
        Record::Note {
            time,
            message: FlowMessage::PersonState(note),
            ..
        } if note.at.is_some() => Some(time.to_string()),
        Record::Event { .. }
        | Record::ItemCreated { .. }
        | Record::ItemDisposed { .. }
        | Record::Note { .. }
        | Record::Decision { .. } => None,
    });
    assert_eq!(first.as_deref(), Some("4min"));
}

/// A unit sent back over the station that attached its pallet keeps it, and a scrapped unit
/// gives it back at once.
#[test]
fn rework_keeps_the_pallet_and_scrap_gives_it_back() {
    let keys = |source: &str, rest: &str| {
        run(
            &model(
                "10min",
                &[
                    &format!("id: source, type: Source{source}"),
                    "id: pallets, type: Equipment, count: 1",
                    "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
                    &format!("id: test, type: Inspection, inspection_time: 1min, {rest}"),
                    "id: free, type: Machine, cycle_time: 1min, releases: pallets",
                    "id: sink, type: Sink",
                ],
                &["[source, load, test, free, sink]"],
                "",
            ),
            1,
        )
    };
    let scrap = keys("", "scrap_rate: 100%");
    let gone = scrap.records.iter().filter_map(|r| match r {
        Record::ItemDisposed {
            time,
            how: Disposal::Scrapped,
            ..
        } => Some(time.to_string()),
        Record::Event { .. }
        | Record::ItemCreated { .. }
        | Record::ItemDisposed { .. }
        | Record::Note { .. }
        | Record::Decision { .. } => None,
    });
    assert_eq!(
        gone.collect::<Vec<_>>(),
        ["2min", "4min", "6min", "8min", "10min"]
    );
    // Each unit goes round once and needs no second pallet for it: 2 + 2 + 1 min.
    let rework = keys(
        ", interarrival: 5min",
        "rework_rate: 100%, rework_to: load, retest: {scrap_rate: 0%, rework_rate: 0%}",
    );
    assert_eq!(delivered(&rework), ["10min"]);
    assert_eq!(
        pieces(&rework, "pallets"),
        ["0s 0 free", "5min 0 held", "10min 0 held"]
    );
}

/// An Assembly's unit has the fixtures of its parts, and a Split gives back what the unit it
/// takes apart has.
#[test]
fn a_new_unit_has_what_its_parts_had_and_a_split_gives_it_back() {
    let r = run(
        &model(
            "9min",
            &[
                "id: in-body, type: Source, material: body",
                "id: in-lid, type: Source, material: lid",
                "id: fixtures, type: Equipment, count: 2",
                "id: fix-body, type: Machine, cycle_time: 1min, attaches: fixtures",
                "id: fix-lid, type: Machine, cycle_time: 1min, attaches: fixtures",
                "id: join, type: Assembly, cycle_time: 1min, produces: box",
                "id: cut, type: Split, cycle_time: 1min, takes: box, gives: [{material: half, qty: 2 parts}]",
                "id: sink, type: Sink",
            ],
            &[
                "[in-body, fix-body, join]",
                "[in-lid, fix-lid, join]",
                "[join, cut, sink]",
            ],
            "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\n  - {id: \
             half, unit: parts}\nproducts:\n  - {id: box, bom: [{material: body, qty: 1 parts}, \
             {material: lid, qty: 1 parts}]}\n",
        ),
        1,
    );
    // Both fixtures are away from 0 to 3 min: 1 min each to fix, join and cut.
    assert_eq!(
        delivered(&r),
        ["3min", "3min", "6min", "6min", "9min", "9min"]
    );
    assert_eq!(
        states(&r, "fix-lid")[..3],
        ["0s busy", "1min unequipped", "3min busy"]
    );
}

/// A box of one body and two lids has three fixtures: with two it could never be joined, with
/// three `clear` gives all of them back at once. The clamp of the body stays with the box
/// beside them until `loosen`.
#[test]
fn an_assembly_needs_a_fixture_for_each_of_its_parts() {
    let text = |count: u32| {
        model(
            "6min",
            &[
                "id: in-body, type: Source, material: body",
                "id: in-lid, type: Source, material: lid",
                &format!("id: fixtures, type: Equipment, count: {count}"),
                "id: fix-lid, type: Machine, cycle_time: 1min, attaches: fixtures",
                "id: fix-body, type: Machine, cycle_time: 1min, attaches: fixtures",
                "id: clamps, type: Equipment, count: 1",
                "id: clamp, type: Machine, cycle_time: 1min, attaches: clamps",
                "id: join, type: Assembly, cycle_time: 1min, produces: box",
                "id: clear, type: Machine, cycle_time: 1min, releases: fixtures",
                "id: loosen, type: Machine, cycle_time: 1min, releases: clamps",
                "id: sink, type: Sink",
            ],
            &[
                "[in-body, fix-body, clamp, join]",
                "[in-lid, fix-lid, join]",
                "[join, clear, loosen, sink]",
            ],
            "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\nproducts:\n  - \
             {id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 2 parts}]}\n",
        )
    };
    let Err(errors) = try_load(&text(2)) else {
        panic!("two fixtures are too few");
    };
    assert!(errors.to_string().contains("needs 3 at once"), "{errors}");
    let r = run(&text(3), 1);
    // One fixture goes to a body and one to a lid, then to the second lid the third.
    assert_eq!(delivered(&r), ["5min"]);
    // At 4 min all three are free, and the two with the lowest numbers go out again.
    assert_eq!(
        pieces(&r, "fixtures")[7..10],
        ["4min 2 free", "4min 0 held", "4min 1 held"]
    );
    assert_eq!(
        pieces(&r, "clamps")[..4],
        ["0s 0 free", "1min 0 held", "2min 0 held", "5min 0 held"]
    );
}

/// Only the body has a fixture. The lids pass two stations and get none at either, so one
/// fixture is enough for a box.
#[test]
fn parts_without_a_fixture_need_none_however_many_stations_they_pass() {
    let text = model(
        "6min",
        &[
            "id: in-body, type: Source, material: body",
            "id: in-lid, type: Source, material: lid",
            "id: fixtures, type: Equipment, count: 1",
            "id: fix, type: Machine, cycle_time: 1min, attaches: fixtures",
            "id: cut, type: Machine, cycle_time: 1min",
            "id: wash, type: Machine, cycle_time: 1min",
            "id: join, type: Assembly, cycle_time: 1min, produces: box",
            "id: clear, type: Machine, cycle_time: 1min, releases: fixtures",
            "id: sink, type: Sink",
        ],
        &[
            "[in-body, fix, join]",
            "[in-lid, cut, wash, join]",
            "[join, clear, sink]",
        ],
        "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\nproducts:\n  - \
         {id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 2 parts}]}\n",
    );
    // The second lid is washed at 3 min; then 1 min to join and 1 to clear.
    assert_eq!(delivered(&run(&text, 1)), ["5min"]);
}

/// `check` stands before the station that gives the pallets, but units come back to it with
/// one: what it scraps gives it back.
#[test]
fn a_unit_that_is_scrapped_on_its_way_back_gives_its_pallet_back() {
    let r = run(
        &model(
            "13min",
            &[
                "id: source, type: Source, interarrival: 5min",
                "id: pallets, type: Equipment, count: 1",
                "id: prepare, type: Machine, cycle_time: 1min",
                "id: check, type: Inspection, inspection_time: 1min, scrap_rate: 0%, rework_rate: \
                 0%, rework_to: prepare, retest: {scrap_rate: 100%, rework_rate: 0%}",
                "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
                "id: test, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: \
                 prepare, retest: {scrap_rate: 0%, rework_rate: 0%}",
                "id: clear, type: Machine, cycle_time: 1min, releases: pallets",
                "id: sink, type: Sink",
            ],
            &["[source, prepare, check, load, test, clear, sink]"],
            "",
        ),
        1,
    );
    assert_eq!(
        pieces(&r, "pallets"),
        ["0s 0 free", "7min 0 held", "11min 0 free", "12min 0 held"]
    );
}

/// What the loader refuses names the key, what holds and what to do.
#[test]
fn what_cannot_work_is_refused_as_it_is_loaded() {
    let with = |load: &str, end: &str| {
        let text = model(
            "10min",
            &[
                "id: source, type: Source",
                "id: pallets, type: Equipment, count: 1",
                &format!("id: load, type: Machine, cycle_time: 1min{load}"),
                &format!("id: end, type: Machine, cycle_time: 1min{end}"),
                "id: sink, type: Sink",
            ],
            &["[source, load, end, sink]"],
            "",
        );
        match try_load(&text) {
            Ok(_) => String::new(),
            Err(errors) => errors.to_string(),
        }
    };
    for (load, end, path, says) in [
        (
            ", attaches: pallets",
            "",
            "components[2].attaches",
            "lost one by one",
        ),
        (
            "",
            ", releases: pallets",
            "components[3].releases",
            "no unit that comes here has",
        ),
        (", uses: end", "", "components[2].uses", "a Machine"),
        (", uses: pallet", "", "components[2].uses", "pallets"),
        (
            ", uses: pallets, attaches: pallets",
            ", releases: pallets",
            "components[2].attaches",
            "in `uses` and `attaches`",
        ),
        (
            ", uses: pallets, capacity: 2 parts",
            "",
            "components[2].capacity",
            "2 parts",
        ),
        (", uses: [pallets]", "", "components[2].uses", "a list"),
    ] {
        let errors = with(load, end);
        assert!(
            errors.contains(path) && errors.contains(says),
            "{load}{end}: {errors}"
        );
    }
    assert_eq!(
        with(
            ", attaches: pallets",
            ", releases: pallets, capacity: 2 parts"
        ),
        ""
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// In any run every piece is held, free or on its way back, a station that needs one
    /// works only while its unit has it, and none is given back twice.
    #[test]
    fn every_piece_is_somewhere_and_no_station_works_without(
        count in 1_u32..5,
        back in 0_u32..3,
        times in proptest::array::uniform4(1_u32..6),
        scrap in 0_u32..5,
        seed in 0_u64..1000,
    ) {
        let [a, b, c, d] = times;
        let r = run(&model(
            "3h",
            &[
                "id: source, type: Source",
                &format!("id: pallets, type: Equipment, count: {count}, return_time: {{dist: exponential, mean: {}s}}", back * 60 + 1),
                GRIPPER,
                &format!("id: load, type: Machine, cycle_time: {{dist: exponential, mean: {a}min}}, attaches: pallets, uses: gripper"),
                &format!("id: mill, type: Machine, cycle_time: {b}min, mtbf: 20min, mttr: 5min"),
                &format!("id: test, type: Inspection, inspection_time: {c}min, uses: gripper, scrap_rate: {scrap}0%"),
                &format!("id: free, type: Machine, cycle_time: {d}min, releases: pallets"),
                "id: sink, type: Sink",
            ],
            &["[source, load, mill, test, free, sink]"],
            "",
        ), seed);
        check_records(&r);
        let gripper = r.id("gripper");
        let mut has: BTreeMap<_, (PieceState, Option<ItemId>)> = BTreeMap::new();
        let mut works: BTreeMap<_, bool> = BTreeMap::new();
        let mut now = SimTime::START;
        for record in &r.records {
            let Record::Note { time, by, message } = record else { continue };
            if *time != now {
                now = *time;
                // Who works with the gripper as an instant ends has it, alone.
                let at_work = ["load", "test"].iter().filter(|id| works.get(&r.id(id)) == Some(&true));
                let held = has.get(&(gripper, 0)).is_some_and(|(state, _)| *state == PieceState::Held);
                prop_assert!(at_work.count() <= usize::from(held), "at {}", time);
            }
            if let FlowMessage::Equipment(EquipmentMessage::State(note)) = message {
                has.insert((*by, note.piece), (note.state, note.unit));
            }
            if let FlowMessage::MachineState(note) = message {
                works.insert(*by, note.state == MachineState::Busy);
            }
        }
        // One entry per piece, each in exactly one of the three states.
        prop_assert_eq!(has.len(), usize::try_from(count).unwrap() + 1);
    }
}
