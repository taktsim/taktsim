//! Why a component waits ([`Moment::waiting`], ADR-0061 §4): lines worked out by hand, and
//! what must hold between any two instants of every reference model.

#![allow(clippy::unwrap_used)] // Helpers of tests.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use support::plants::{drawn, entrance};
use taktsim_components::{Flow, FlowMessage, standard};
use taktsim_core::{ComponentId, TraceRecord, TraceSink};
use taktsim_model::{Format, Loader, Model};
use taktsim_run::{Moment, UnstoredRequest, WaitReason, Waiting, run_unstored};
use taktsim_units::SimTime;

fn load(text: &str) -> Model {
    Loader::new(standard().unwrap().catalog())
        .load_str(text, Format::Yaml)
        .unwrap()
}

/// Calls `look` with the moment between any two instants of a run, and at its end.
struct Watch<'a, F: FnMut(&Moment<Flow>)> {
    moment: Moment<Flow>,
    look: &'a mut F,
}

impl<F: FnMut(&Moment<Flow>)> TraceSink<FlowMessage> for Watch<'_, F> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event { time, .. } = record
            && *time > self.moment.time()
        {
            (self.look)(&self.moment);
        }
        self.moment.push(record).unwrap();
    }
}

fn watch(model: &Model, max_events: Option<u64>, mut look: impl FnMut(&Moment<Flow>)) {
    let request = UnstoredRequest {
        // Not every model has a seed of its own.
        seed: Some(1),
        max_events,
        cancel: None,
    };
    let registry = standard().unwrap();
    let mut watch = Watch {
        moment: Moment::new(&registry, model.document()),
        look: &mut look,
    };
    run_unstored(&registry, model, &request, &mut watch).unwrap();
    // A run that its number of events ends can end in the middle of an instant.
    if max_events.is_none() {
        (watch.look)(&watch.moment);
    }
}

fn position(model: &Model, id: &str) -> ComponentId {
    let mut components = model.document().components().iter();
    ComponentId::from_index(components.position(|c| c.id() == id).unwrap())
}

/// The reason of `id`, then each it waits on as `id state` or `id units/capacity`.
fn told(model: &Model, waiting: Option<Waiting>) -> String {
    let Some(waiting) = waiting else {
        return "does not wait".to_owned();
    };
    let on = waiting.on.iter().map(|other| {
        let id = model.document().components()[other.component.index()].id();
        match (other.state, other.capacity) {
            (Some(state), _) => format!("{id} {state}"),
            (None, Some(capacity)) => format!("{id} {}/{capacity}", other.units),
            (None, None) => id.to_owned(),
        }
    });
    let mut parts = vec![format!("{} {:?}", waiting.state, waiting.reason)];
    parts.extend(on);
    parts.join(", ")
}

/// What `id` waits for `at` seconds into a run of a model with these components and flow.
fn at(at: u64, id: &str, sections: &str) -> String {
    let model = load(&format!(
        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: {at}s}}\n{sections}"
    ));
    let mut last = String::new();
    let id = position(&model, id);
    watch(&model, None, |moment| {
        last = told(&model, moment.waiting(id));
    });
    last
}

/// `cut` takes 10 s and fails after 25 s of the run, for an hour; `weld` takes 5 s, `paint`
/// 60 s. So `cut` has given two units, at 10 and 20 s. `weld` has finished them at 15 and
/// 25 s, `paint` works on the first until 75 s, and the second waits in `rack`.
#[test]
fn past_an_empty_or_full_buffer_the_next_station_is_named() {
    let sections = "components:\n\
         - {id: source, type: Source}\n\
         - {id: cut, type: Machine, cycle_time: 10s, mtbf: 25s, mttr: 1h}\n\
         - {id: queue, type: Buffer, capacity: 3 parts}\n\
         - {id: weld, type: Machine, cycle_time: 5s}\n\
         - {id: rack, type: Buffer, capacity: 1 parts}\n\
         - {id: paint, type: Machine, cycle_time: 60s}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, cut, queue, weld, rack, paint, sink]]\n";
    assert_eq!(at(12, "weld", sections), "does not wait");
    assert_eq!(
        at(17, "weld", sections),
        "starved Units, queue 0/3, cut busy"
    );
    assert_eq!(
        at(30, "weld", sections),
        "starved Units, queue 0/3, cut down"
    );
    assert_eq!(at(30, "cut", sections), "does not wait");
    // The rack is empty again from 75 s on, and all that is left has gone by 135 s.
    let end = "starved Units, rack 0/1, weld starved";
    assert_eq!(at(140, "paint", sections), end);

    // Without the breakdown `weld` finishes its third unit at 35 s, and the rack is full.
    let sections = sections.replace(", mtbf: 25s, mttr: 1h", "");
    let full = "blocked Room, rack 1/1, paint busy";
    assert_eq!(at(37, "weld", &sections), full);
    // Four more come until the queue is full, and `cut` waits for what `weld` waits for.
    let full = "blocked Room, queue 3/3, weld blocked";
    assert_eq!(at(74, "cut", &sections), full);
    // A Source that makes units at its own pace waits too.
    let sections = sections.replace("type: Source", "type: Source, interarrival: 2s");
    let full = "blocked Room, cut blocked";
    assert_eq!(at(74, "source", &sections), full);
}

/// One supplier, two targets: `a` takes the units of variant `a` alone, 100 s each, and none
/// of the other comes. What is not in the way is not named.
#[test]
fn what_could_serve_it_is_left_out() {
    let sections = "components:\n\
         - {id: source, type: Source, sequence: [{variant: a, count: 5 parts}, {variant: b, count: 1 parts}]}\n\
         - {id: cut, type: Machine, cycle_time: 10s}\n\
         - {id: a, type: Machine, cycle_time: 100s}\n\
         - {id: b, type: Machine, cycle_time: 100s}\n\
         - {id: sink, type: Sink}\n\
         flow:\n\
         - [source, cut]\n\
         - {from: cut, to: a, when: \"variant == 'a'\"}\n\
         - {from: cut, to: b}\n\
         - [a, sink]\n\
         - [b, sink]\n";
    assert_eq!(at(50, "cut", sections), "blocked Room, a busy");
    // `cut` holds a unit, but not one for `b`.
    assert_eq!(at(50, "b", sections), "starved Units, cut blocked");
}

/// A door takes a frame and two hinges. Frames are there at once, hinges every 30 s: with
/// one there, it is the hinges it waits for, not another frame.
#[test]
fn an_assembly_waits_for_the_part_that_is_missing() {
    let sections = "materials: [{id: frame, unit: parts}, {id: hinge, unit: parts}]\n\
         products: [{id: door, bom: [{material: frame, qty: 1 parts}, {material: hinge, qty: 2 parts}]}]\n\
         components:\n\
         - {id: frames, type: Source, material: frame, interarrival: 10min}\n\
         - {id: saw, type: Machine, cycle_time: 5s}\n\
         - {id: rack, type: Buffer, capacity: 4 parts}\n\
         - {id: hinges, type: Source, material: hinge, interarrival: 30s}\n\
         - {id: box, type: Buffer, capacity: 9 parts}\n\
         - {id: hang, type: Assembly, produces: door, cycle_time: 1min}\n\
         - {id: sink, type: Sink}\n\
         flow: [[frames, saw, rack, hang, sink], [hinges, box, hang]]\n";
    // Before the first frame at 605 s its two hinges are there, and more in the box.
    assert_eq!(
        at(300, "hang", sections),
        "starved Units, rack 0/4, saw idle"
    );
    let sections = sections
        .replace("interarrival: 10min", "interarrival: 20s")
        .replace("interarrival: 30s", "interarrival: 100s");
    // A frame at 25 s, one hinge at 100 s: another frame waits in the rack.
    assert_eq!(
        at(150, "hang", &sections),
        "starved Units, box 0/9, hinges waiting"
    );
    // The next frame is short of room only because the Assembly has one.
    assert_eq!(
        at(150, "saw", &sections),
        "blocked Room, rack 4/4, hang starved"
    );
}

/// A Line with a takt of 60 s: `one` takes 20 s, `two` 90 s, `three` 10 s.
const PACED: &str = "components:\n\
     - {id: source, type: Source}\n\
     - {id: one, type: Machine, cycle_time: 20s}\n\
     - {id: two, type: Machine, cycle_time: 90s}\n\
     - {id: three, type: Machine, cycle_time: 10s}\n\
     - {id: line, type: Line, stations: [one, two, three], takt: 60s}\n\
     - {id: after, type: Machine, cycle_time: 5min}\n\
     - {id: sink, type: Sink}\n\
     flow: [[source, one, two, three, after, sink]]\n";

/// The units move on at 60 s, at 150 s (`two` is late since 120 s) and at 240 s. The third
/// of them, done at 160 s, goes to `after`, which then works for 5 min from 240 s; the next
/// is done at 250 s, and from 330 s on the Line waits for `after`.
#[test]
fn a_station_of_a_line_with_a_takt_waits_for_its_advance() {
    // The takt is not over: nothing is late.
    assert_eq!(at(30, "one", PACED), "blocked Advance, line running");
    // `two` is to get the unit that `one` has ready.
    assert_eq!(at(30, "two", PACED), "starved Advance, line running");
    assert_eq!(at(30, "three", PACED), "starved Units, two starved");
    assert_eq!(at(10, "two", PACED), "starved Units, one busy");
    assert_eq!(at(130, "one", PACED), "blocked Advance, line overrun");
    assert_eq!(at(130, "line", PACED), "overrun LateStation, two busy");
    assert_eq!(at(170, "three", PACED), "blocked Advance, line running");
    // All are done, and what comes after the Line is full.
    assert_eq!(at(340, "three", PACED), "blocked Room, after busy");
    assert_eq!(at(340, "line", PACED), "blocked Room, after busy");
    assert_eq!(at(340, "one", PACED), "blocked Advance, line blocked");
}

/// A station that is down stops them all, whether or not it holds a unit.
#[test]
fn a_line_waits_for_a_station_that_is_down() {
    let sections = PACED.replace("90s}", "30s, mtbf: 70s, mttr: 1h}");
    assert_eq!(at(130, "one", &sections), "blocked Advance, line down");
    assert_eq!(at(130, "two", &sections), "does not wait");
}

/// `cut` sends `a` to a Line with a takt of 60 s and all else to `pb`, which takes 10 min.
/// The one `a` enters the Line at 10 s and has left it by 190 s. `pb` has the first `b`
/// from 20 s on, and `cut` holds the next from 30 s on: no unit is there for the Line.
#[test]
fn a_unit_before_a_line_can_be_meant_for_another_way() {
    let sections = "components:\n\
         - {id: source, type: Source, sequence: [{variant: a, count: 1 parts}, {variant: b, count: 99 parts}]}\n\
         - {id: cut, type: Machine, cycle_time: 10s}\n\
         - {id: one, type: Machine, cycle_time: 20s}\n\
         - {id: two, type: Machine, cycle_time: 20s}\n\
         - {id: line, type: Line, stations: [one, two], takt: 60s}\n\
         - {id: pb, type: Machine, cycle_time: 10min}\n\
         - {id: sink, type: Sink}\n\
         flow:\n\
         - [source, cut]\n\
         - {from: cut, to: one, when: \"variant == 'a'\"}\n\
         - {from: cut, to: pb}\n\
         - [one, two, sink]\n\
         - [pb, sink]\n";
    for time in [100, 170, 250] {
        assert_eq!(at(time, "one", sections), "starved Units, cut blocked");
        assert_eq!(at(time, "cut", sections), "blocked Room, pb busy");
    }
    assert_eq!(at(250, "line", sections), "empty Units, cut blocked");
}

/// The first unit enters the Line at 80 s and moves on at 140 s. The second is done in
/// `prep` at 150 s and waits for the advance at 200 s, but `prep` breaks down with it at
/// 160 s: from then on `one` waits for `prep`, since the advance would bring it nothing.
#[test]
fn a_unit_in_a_machine_that_is_down_does_not_come_with_the_advance() {
    let sections = "components:\n\
         - {id: source, type: Source, interarrival: 70s}\n\
         - {id: prep, type: Machine, cycle_time: 10s, mtbf: 160s, mttr: 1h}\n\
         - {id: one, type: Machine, cycle_time: 20s}\n\
         - {id: two, type: Machine, cycle_time: 20s}\n\
         - {id: line, type: Line, stations: [one, two], takt: 60s}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, prep, one, two, sink]]\n";
    assert_eq!(at(155, "one", sections), "starved Advance, line running");
    assert_eq!(at(170, "one", sections), "starved Units, prep down");

    // A unit that `test` sent back is at `one` from 205 s on. It comes in with the advance
    // at 260 s, whatever `prep` does.
    let back = sections
        .replace(
            "- {id: sink",
            "- {id: test, type: Inspection, inspection_time: 5s, rework_rate: 100%, max_reworks: 1, rework_to: one}\n\
             - {id: sink",
        )
        .replace("two, sink", "two, test, sink");
    assert_eq!(at(230, "one", &back), "starved Advance, line empty");

    // So does a unit of another supplier, finished at 155 s: a machine that is stuck with it,
    // one with a second place that works on, or a Buffer.
    let more = |arrivals: &str, supplier: &str| {
        sections
            .replace(
                "- {id: sink",
                &format!(
                    "- {{id: more, type: Source, {arrivals}}}\n- {{id: other, {supplier}}}\n- {{id: sink"
                ),
            )
            .replace("two, sink]]", "two, sink], [more, other, one]]")
    };
    for (arrivals, supplier) in [
        ("interarrival: 145s", "type: Machine, cycle_time: 10s"),
        (
            "interarrival: 72500ms",
            "type: Machine, cycle_time: 82500ms, capacity: 2 parts",
        ),
        ("interarrival: 155s", "type: Buffer, capacity: 9 parts"),
    ] {
        let sections = more(arrivals, supplier);
        let told = at(170, "one", &sections);
        assert!(
            told.ends_with(" Advance, line running"),
            "{supplier}: {told}"
        );
    }
    // While the other still works on its unit, both keep `one` waiting.
    let sections = more("interarrival: 145s", "type: Machine, cycle_time: 40s");
    let told = at(170, "one", &sections);
    assert_eq!(told, "starved Units, prep down, other busy");
}

/// `a` jams at 10 min and `b` at 11 min, and one fitter walks 1 min (ADR-0068): `a` waits for
/// one minute, `b` for four.
#[test]
fn a_station_without_its_people_waits_for_their_groups() {
    let sections = "components:\n\
         - {id: fitter, type: Operator, people: 1, walking_time: 1min}\n\
         - {id: setter, type: Operator, people: 1}\n\
         - {id: s1, type: Source}\n\
         - {id: a, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 10min}, duration: 3min, by: fitter}]}\n\
         - {id: s2, type: Source}\n\
         - {id: b, type: Machine, cycle_time: 1min, mtbf: 11min, mttr: 3min, repair_by: fitter}\n\
         - {id: sink, type: Sink}\n\
         flow: [[s1, a, sink], [s2, b, sink]]\n";
    let waits = "unattended People, fitter";
    assert_eq!(at(630, "a", sections), waits);
    assert_eq!(at(700, "a", sections), "does not wait");
    assert_eq!(at(700, "b", sections), waits);
    assert_eq!(at(870, "b", sections), waits);
    assert_eq!(at(930, "b", sections), "does not wait");
    // Both groups that could come, the preferred one first: the setter is there at once, and
    // `b` alone waits for one of them.
    let both = sections.replace("repair_by: fitter", "repair_by: [setter, fitter]");
    assert_eq!(at(700, "b", &both), "does not wait");
    let both = both.replace(
        "duration: 3min, by: fitter",
        "duration: 3min, by: {people: 2, of: [setter, fitter]}",
    );
    assert_eq!(at(700, "b", &both), "unattended People, setter, fitter");
}

/// The first station of a Line that changes over as one is down, with units before it: the
/// empty Line waits for that station, not for a unit. `one` has worked 20 s when its third
/// unit has come and two are through.
#[test]
fn an_empty_line_waits_for_its_first_station_that_is_down() {
    let sections = "components:\n\
         - {id: source, type: Source, interarrival: 60s}\n\
         - {id: rack, type: Buffer, capacity: 9 parts}\n\
         - {id: one, type: Machine, cycle_time: 10s, mtbf: 100s, mttr: 1h}\n\
         - {id: two, type: Machine, cycle_time: 10s}\n\
         - {id: line, type: Line, stations: [one, two], setup: {per_variant: 5min}}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, rack, one, two, sink]]\n";
    assert_eq!(
        at(50, "line", sections),
        "empty Units, rack 0/9, source waiting"
    );
    assert_eq!(at(400, "one", sections), "does not wait");
    assert_eq!(at(400, "line", sections), "empty LateStation, one down");
}

/// `pa` for `a` has two places and `pb` for `b` one. `pb` is full, `pa` holds one unit:
/// `cut` has a `b` and waits for `pb` alone.
#[test]
fn a_station_with_a_free_place_is_not_in_the_way() {
    let sections = "components:\n\
         - {id: source, type: Source, sequence: [{variant: a, count: 1 parts}, {variant: b, count: 9 parts}]}\n\
         - {id: cut, type: Machine, cycle_time: 10s}\n\
         - {id: pa, type: Machine, cycle_time: 10min, capacity: 2 parts}\n\
         - {id: pb, type: Machine, cycle_time: 10min}\n\
         - {id: sink, type: Sink}\n\
         flow:\n\
         - [source, cut]\n\
         - {from: cut, to: pa, when: \"variant == 'a'\"}\n\
         - {from: cut, to: pb}\n\
         - [pa, sink]\n\
         - [pb, sink]\n";
    assert_eq!(at(50, "cut", sections), "blocked Room, pb busy");
    // With its only place taken it could be the one, for all its fill says.
    let sections = sections.replace(", capacity: 2 parts", "");
    assert_eq!(at(50, "cut", &sections), "blocked Room, pa busy, pb busy");
}

/// A Line without a takt whose stations change over as one (ADR-0058 §3): `one` takes 10 s,
/// `two` 60 s, the changeover 5 min. Two units of `a`, then `b`: `one` has the first `b` from
/// 70 s on, when the second `a` leaves it. That is done at 120 s; the Line is empty.
#[test]
fn a_new_unit_waits_for_the_line_to_run_empty_and_change_over() {
    let sections = "components:\n\
         - {id: source, type: Source, sequence: [{variant: a, count: 2 parts}, {variant: b, count: 9 parts}]}\n\
         - {id: one, type: Machine, cycle_time: 10s}\n\
         - {id: shelf, type: Buffer, capacity: 1 parts}\n\
         - {id: two, type: Machine, cycle_time: 60s, mtbf: 200s, mttr: 1h}\n\
         - {id: line, type: Line, stations: [one, shelf, two], setup: {per_variant: 5min}}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, one, shelf, two, sink]]\n";
    let whole = sections.replace(", mtbf: 200s, mttr: 1h", "");
    // The second is on the shelf while `two` works on the first, until 70 s.
    assert_eq!(
        at(40, "one", &whole),
        "blocked LineEmpty, line running, shelf 1/1, two busy"
    );
    // The shelf, right after it, is empty.
    assert_eq!(
        at(100, "one", &whole),
        "blocked LineEmpty, line running, two busy"
    );
    assert_eq!(at(135, "one", &whole), "does not wait");
    // From 130 s all change over. With a breakdown at 200 s, `two` is still at it long after
    // `one` is done, at 430 s.
    assert_eq!(at(135, "one", sections), "does not wait");
    assert_eq!(
        at(500, "one", sections),
        "blocked LineChangeover, line setup, two down"
    );
    // Work done on a unit before the Line is none at `one`: it waits as before.
    let after = whole
        .replace(
            "- {id: one,",
            "- {id: prep, type: Machine, cycle_time: 1s}\n- {id: one,",
        )
        .replace("[source, one,", "[source, prep, one,");
    assert_eq!(
        at(100, "one", &after),
        "blocked LineEmpty, line running, two busy"
    );
    // In a Line that does not change over as one, a full shelf is all it can wait for.
    let line =
        "- {id: line, type: Line, stations: [one, shelf, two], setup: {per_variant: 5min}}\n";
    let alone = whole.replace(line, "");
    assert_ne!(alone, whole);
    assert_eq!(at(40, "one", &alone), "blocked Room, shelf 1/1, two busy");
}

/// A cell that puts screws into a plate: one for `s`, three for `l`, with trays of three.
/// The plate comes from `saw`, the screws from `box`. Nothing is there yet that is needed.
const CELL: &str = "materials: [{id: plate, unit: parts}, {id: screw, unit: parts}]\n\
     products: [{id: door, bom: [{material: plate, qty: 1 parts}, {material: screw, qty: 1 parts, qty_by_variant: {l: 3 parts}}]}]\n\
     components:\n\
     - {id: plates, type: Source, material: plate, interarrival: 10s, sequence: [{variant: l, count: 1 parts}, {variant: s, count: 99 parts}]}\n\
     - {id: saw, type: Machine, cycle_time: 5s}\n\
     - {id: screws, type: Source, material: screw, interarrival: 30s}\n\
     - {id: box, type: Buffer, capacity: 9 parts}\n\
     - {id: hang, type: Assembly, produces: door, cycle_time: 1min}\n\
     - {id: sink, type: Sink}\n\
     flow: [[plates, saw, hang, sink], [screws, box, hang]]\n";

/// The number of parts it needs is that of the plate's variant, and only what brings the
/// missing part is named, though nothing else could serve it either.
#[test]
fn an_assembly_needs_the_parts_of_its_variant() {
    // The plate for `l` is there at 15 s, and screws at 30, 60 and 90 s: two are too few.
    let screws = "starved Units, box 0/9, screws waiting";
    assert_eq!(at(70, "hang", CELL), screws);
    assert_eq!(at(100, "hang", CELL), "does not wait");
    // With one for each, the first screw is enough.
    let one = CELL.replace(", qty_by_variant: {l: 3 parts}", "");
    assert_eq!(at(70, "hang", &one), "does not wait");
    // The screw of 30 s is there and the box empty: it waits for the plate alone.
    let late = one.replace("interarrival: 10s", "interarrival: 45s");
    assert_eq!(at(40, "hang", &late), "starved Units, saw idle");
}

/// `cut` holds a screw, for which `hang` has no room, and `store` is full of what it does
/// not hold; with a free place for screws, `hang` is not in the way.
#[test]
fn an_assembly_with_room_for_the_part_is_not_in_the_way() {
    let sections = "materials: [{id: plate, unit: parts}, {id: screw, unit: parts}]\n\
         products: [{id: door, bom: [{material: plate, qty: 1 parts}, {material: screw, qty: 2 parts}]}]\n\
         components:\n\
         - {id: plates, type: Source, material: plate, interarrival: 1h}\n\
         - {id: screws, type: Source, material: screw, sequence: [{variant: a, count: 1 parts}, {variant: b, count: 99 parts}]}\n\
         - {id: wash, type: Machine, cycle_time: 10s}\n\
         - {id: hang, type: Assembly, produces: door, cycle_time: 1min}\n\
         - {id: pack, type: Machine, cycle_time: 10min}\n\
         - {id: sink, type: Sink}\n\
         flow:\n\
         - [plates, hang, sink]\n\
         - [screws, wash]\n\
         - {from: wash, to: hang, when: \"variant == 'a'\"}\n\
         - {from: wash, to: pack}\n\
         - [pack, sink]\n";
    // One screw beside `hang`, which keeps two; `pack` has the first `b`.
    assert_eq!(at(50, "wash", sections), "blocked Room, pack busy");
    let sections = sections.replace("qty: 2 parts", "qty: 1 parts");
    let both = "blocked Room, hang starved, pack busy";
    assert_eq!(at(50, "wash", &sections), both);
}

/// The first station of a Line that changes over as one has finished a unit and the shelf
/// after it is full: no changeover is due, it waits for room.
#[test]
fn a_finished_unit_at_the_first_station_waits_for_room() {
    let sections = "components:\n\
         - {id: source, type: Source}\n\
         - {id: one, type: Machine, cycle_time: 10s}\n\
         - {id: shelf, type: Buffer, capacity: 1 parts}\n\
         - {id: two, type: Machine, cycle_time: 10min}\n\
         - {id: line, type: Line, stations: [one, shelf, two], setup: {per_variant: 5min}}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, one, shelf, two, sink]]\n";
    let full = "blocked Room, shelf 1/1, two busy";
    assert_eq!(at(100, "one", sections), full);
}

/// As [`a_new_unit_waits_for_the_line_to_run_empty_and_change_over`], with an Assembly that
/// fails in its changeover: the screws beside it are no unit of the Line, which is empty.
#[test]
fn parts_beside_an_assembly_are_no_unit_of_the_line() {
    let sections = "materials: [{id: plate, unit: parts}, {id: screw, unit: parts}]\n\
         products: [{id: door, bom: [{material: plate, qty: 1 parts}, {material: screw, qty: 1 parts}]}]\n\
         components:\n\
         - {id: plates, type: Source, material: plate, sequence: [{variant: a, count: 1 parts}, {variant: b, count: 9 parts}]}\n\
         - {id: screws, type: Source, material: screw}\n\
         - {id: one, type: Machine, cycle_time: 10s}\n\
         - {id: hang, type: Assembly, produces: door, cycle_time: 60s, mtbf: 100s, mttr: 1h}\n\
         - {id: line, type: Line, stations: [one, hang], setup: {per_variant: 5min}}\n\
         - {id: sink, type: Sink}\n\
         flow: [[plates, one, hang, sink], [screws, hang]]\n";
    // `hang` works from 10 to 70 s, then both change over until 370 s, but `hang` fails.
    let runs_empty = "blocked LineEmpty, line running, hang busy";
    assert_eq!(at(40, "one", sections), runs_empty);
    let changes_over = "blocked LineChangeover, line setup, hang down";
    assert_eq!(at(500, "one", sections), changes_over);
}

/// `check` sends every unit back to `cut`, which gets others from `source` too: that a unit
/// may come back is not named.
#[test]
fn rework_is_named_only_where_nothing_else_comes() {
    let sections = "components:\n\
         - {id: source, type: Source, interarrival: 10min}\n\
         - {id: cut, type: Machine, cycle_time: 10s}\n\
         - {id: check, type: Inspection, inspection_time: 60s, rework_rate: 100%, rework_to: cut, max_reworks: 1}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, cut, check, sink]]\n";
    // In `cut` from 600 to 610 s, in `check` until 670 s.
    assert_eq!(at(640, "check", sections), "does not wait");
    assert_eq!(at(640, "cut", sections), "idle Units, source waiting");
}

fn reference_models() -> Vec<(String, Model)> {
    let benchmarks = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks");
    let mut found: Vec<_> = std::fs::read_dir(benchmarks.join("models"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"))
        .collect();
    found.push(benchmarks.join("reality-check").join("heavy_clay.yaml"));
    found.push(benchmarks.join("try-it/joint-changeover").join("line.yaml"));
    found.sort();
    found
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, load(&std::fs::read_to_string(path).unwrap()))
        })
        .collect()
}

/// Checks one reason against the states and units of the others, which the tests of `Moment`
/// check against the engine.
fn holds(name: &str, now: SimTime, id: &str, waiting: &Waiting, conditions: bool) {
    let what = || format!("{name}, {id} at {now}: {waiting:?}");
    assert!(!waiting.on.is_empty(), "{}", what());
    let seen: BTreeSet<_> = waiting.on.iter().map(|other| other.component).collect();
    assert_eq!(seen.len(), waiting.on.len(), "{}", what());
    let any = |of: &[&str]| {
        let mut states = waiting.on.iter().filter_map(|other| other.state);
        states.any(|state| of.contains(&state))
    };
    match waiting.reason {
        // Without conditions on edges, a unit in a Buffer is for whoever comes for it.
        WaitReason::Units if !conditions => {
            let empty = |units| units == 0;
            assert!(
                waiting
                    .on
                    .iter()
                    .all(|o| o.capacity.is_none() || empty(o.units)),
                "{}",
                what()
            );
        }
        WaitReason::Room if !conditions => {
            assert!(
                waiting
                    .on
                    .iter()
                    .all(|o| o.capacity.is_none_or(|most| o.units == most)),
                "{}",
                what()
            );
        }
        WaitReason::LateStation => {
            assert!(!any(&["blocked"]), "{}", what());
        }
        WaitReason::LineEmpty => {
            assert!(waiting.on[1..].iter().any(|o| o.units > 0), "{}", what());
        }
        WaitReason::LineChangeover => {
            assert!(any(&["setup"]), "{}", what());
        }
        WaitReason::People => {
            assert_eq!(waiting.state, "unattended", "{}", what());
            let a_group = |o: &taktsim_run::WaitsOn| o.state.is_none() && o.capacity.is_none();
            assert!(waiting.on.iter().all(a_group), "{}", what());
        }
        WaitReason::Equipment => {
            assert_eq!(waiting.state, "unequipped", "{}", what());
            assert!(waiting.on[0].capacity.is_none(), "{}", what());
        }
        WaitReason::Units | WaitReason::Room | WaitReason::Advance => {}
    }
}

/// Follows a run and holds each reason against what the engine does next: a unit that comes
/// to who waits for one comes from a component it names, one that waits for room goes to
/// one it names, and one that waits for the advance moves as a takt begins.
struct Ahead<'a> {
    name: &'a str,
    model: &'a Model,
    moment: Moment<Flow>,
    /// Per component why it waited before this instant.
    waited: Vec<Option<Waiting>>,
    /// The units that stood finished before this instant.
    finished: BTreeSet<u64>,
    /// The moves of this instant, and the Lines that began a takt in it.
    moves: Vec<(u64, usize, usize)>,
    takts: BTreeSet<usize>,
    done: BTreeSet<u64>,
    /// How many reasons came true.
    held: usize,
}

impl<'a> Ahead<'a> {
    fn new(name: &'a str, model: &'a Model) -> Self {
        Self {
            name,
            model,
            moment: Moment::new(&standard().unwrap(), model.document()),
            waited: vec![None; model.document().components().len()],
            finished: BTreeSet::new(),
            moves: Vec::new(),
            takts: BTreeSet::new(),
            done: BTreeSet::new(),
            held: 0,
        }
    }

    fn id(&self, at: usize) -> &str {
        self.model.document().components()[at].id()
    }

    /// Whether `from` sends units back to `to`, which is not named by design.
    fn is_rework(&self, from: usize, to: usize) -> bool {
        let edges = self.model.document().flow();
        !edges.iter().any(|edge| {
            edge.from().iter().any(|e| e.id() == self.id(from))
                && edge.to().iter().any(|e| e.id() == self.id(to))
        })
    }

    fn end_instant(&mut self) {
        let mut held = 0;
        let moves = std::mem::take(&mut self.moves);
        for (item, from, to) in moves.iter().copied() {
            let names = |waiting: &Waiting, other: usize| {
                waiting.on.iter().any(|o| o.component.index() == other)
            };
            let what = || {
                let (from, to) = (self.id(from), self.id(to));
                format!("{}, {from} to {to} at {}", self.name, self.moment.time())
            };
            if let Some(waiting) = &self.waited[to]
                && waiting.reason == WaitReason::Units
                && !self.is_rework(from, to)
            {
                // As it begins, an Assembly also takes parts it did not wait for.
                let begins = self.model.document().components()[to].type_name() == "Assembly"
                    && moves
                        .iter()
                        .any(|(_, giver, at)| *at == to && names(waiting, *giver));
                assert!(begins || names(waiting, from), "{}: {waiting:?}", what());
                held += 1;
            }
            let Some(waiting) = self.waited[from]
                .as_ref()
                .filter(|_| self.finished.contains(&item))
            else {
                continue;
            };
            match waiting.reason {
                WaitReason::Room => {
                    assert!(names(waiting, to), "{}: {waiting:?}", what());
                    held += 1;
                }
                WaitReason::Advance => {
                    let line = waiting.on[0].component.index();
                    assert_eq!(waiting.on.len(), 1, "{}", what());
                    assert!(self.takts.contains(&line), "{}: {waiting:?}", what());
                    held += 1;
                }
                // It gives away a unit that it has beside the one it waits for, or that it
                // had finished before its stop.
                WaitReason::Units | WaitReason::People | WaitReason::Equipment => {}
                // No finished unit waits for one of these.
                WaitReason::LateStation | WaitReason::LineEmpty | WaitReason::LineChangeover => {
                    assert_eq!(None, Some(waiting), "{}", what());
                }
            }
        }
        self.held += held;
        self.takts.clear();
        self.finished.clone_from(&self.done);
        for (index, waited) in self.waited.iter_mut().enumerate() {
            *waited = self.moment.waiting(ComponentId::from_index(index));
        }
    }
}

impl TraceSink<FlowMessage> for Ahead<'_> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        match record {
            TraceRecord::Event {
                time,
                target,
                from,
                item,
                ..
            } => {
                if *time > self.moment.time() {
                    self.end_instant();
                }
                if let Some(item) = item.filter(|_| from != target) {
                    self.done.remove(&item.as_u64());
                    self.moves
                        .push((item.as_u64(), from.index(), target.index()));
                }
            }
            TraceRecord::Note { by, message, .. } => {
                if matches!(message, FlowMessage::TaktStarted) {
                    self.takts.insert(by.index());
                }
            }
            TraceRecord::ItemCreated { .. }
            | TraceRecord::ItemDisposed { .. }
            | TraceRecord::Decision { .. } => {}
        }
        if let TraceRecord::Event { message, .. } | TraceRecord::Note { message, .. } = record
            && let FlowMessage::CycleDone { item } = message
        {
            self.done.insert(item.as_u64());
        }
        self.moment.push(record).unwrap();
    }
}

/// How many reasons of a run came true; none may fail to.
fn look_ahead(name: &str, model: &Model, max_events: u64) -> usize {
    let mut ahead = Ahead::new(name, model);
    let request = UnstoredRequest {
        seed: Some(1),
        max_events: Some(max_events),
        cancel: None,
    };
    run_unstored(&standard().unwrap(), model, &request, &mut ahead).unwrap();
    ahead.held
}

#[test]
fn the_reasons_of_every_reference_model_say_what_comes_next() {
    let held: usize = std::thread::scope(|scope| {
        let runs: Vec<_> = reference_models()
            .into_iter()
            .map(|(name, model)| scope.spawn(move || look_ahead(&name, &model, 20_000)))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).sum()
    });
    assert!(held > 15_000, "{held}");
}

#[test]
fn the_reasons_of_drawn_plants_say_what_comes_next() {
    let held: usize = (0..120)
        .map(|seed| look_ahead(&format!("plant {seed}"), &load(&drawn(seed)), 4_000))
        .sum();
    assert!(held > 50_000, "{held}");
}

/// Whether the first station of a Line with a takt begins a unit when the Line moves on, set
/// against the reason it gave until then.
struct Entrance {
    moment: Moment<Flow>,
    one: ComponentId,
    two: ComponentId,
    line: ComponentId,
    /// Why `one` waited before this instant.
    waited: Option<Waiting>,
    /// What happened in this instant: the Line moved on, `one` began a unit, and something
    /// that sends it units, a supplier or the Inspection, finished one, made one or was
    /// repaired, for which it could not know.
    moved_on: bool,
    began: bool,
    news: bool,
    /// How often each reason came true.
    held: BTreeMap<WaitReason, usize>,
    wrong: Vec<String>,
}

impl Entrance {
    /// Whether `at` is no station of the Line: what ends there is no news of a unit to come.
    fn is_outside(&self, at: ComponentId) -> bool {
        at != self.one && at != self.two
    }

    fn end_instant(&mut self) {
        if let Some(waiting) = self.waited.as_ref().filter(|_| self.moved_on) {
            let agrees = match waiting.reason {
                WaitReason::Advance => self.began,
                WaitReason::Units => !self.began || self.news,
                WaitReason::Room
                | WaitReason::LateStation
                | WaitReason::LineEmpty
                | WaitReason::LineChangeover
                | WaitReason::People
                | WaitReason::Equipment => true,
            };
            if agrees {
                *self.held.entry(waiting.reason).or_default() += 1;
            } else {
                self.wrong
                    .push(format!("{}: {waiting:?}", self.moment.time()));
            }
        }
        (self.moved_on, self.began, self.news) = (false, false, false);
        self.waited = self.moment.waiting(self.one);
        // Its own unit that waits to go on says nothing of the next.
        self.waited = self
            .waited
            .take()
            .filter(|w| w.state == "starved" || w.state == "idle");
    }
}

impl TraceSink<FlowMessage> for Entrance {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event { time, .. } = record
            && *time > self.moment.time()
        {
            self.end_instant();
        }
        match record {
            TraceRecord::Note { by, message, .. } => {
                self.moved_on |= matches!(message, FlowMessage::TaktStarted) && *by == self.line;
                self.began |=
                    matches!(message, FlowMessage::CycleStarted { .. }) && *by == self.one;
                self.news |=
                    matches!(message, FlowMessage::CycleDone { .. }) && self.is_outside(*by);
            }
            TraceRecord::Event {
                message, target, ..
            } => {
                self.news |= self.is_outside(*target)
                    && matches!(
                        message,
                        FlowMessage::CycleDone { .. }
                            | FlowMessage::Repaired
                            | FlowMessage::NextArrival
                    );
            }
            TraceRecord::ItemCreated { .. }
            | TraceRecord::ItemDisposed { .. }
            | TraceRecord::Decision { .. } => {}
        }
        self.moment.push(record).unwrap();
    }
}

/// When a Line with a takt moves on, its first station begins a unit if it said that it
/// waits for that, and none if it said that it waits for a unit: with breakdowns before it,
/// several suppliers, units sent back to it, and an Assembly there.
#[test]
fn the_advance_brings_what_the_first_station_says() {
    let mut held = BTreeMap::new();
    let mut wrong = Vec::new();
    for seed in 0..240 {
        let model = load(&entrance(seed));
        let mut look = Entrance {
            moment: Moment::new(&standard().unwrap(), model.document()),
            one: position(&model, "one"),
            two: position(&model, "two"),
            line: position(&model, "line"),
            waited: None,
            moved_on: false,
            began: false,
            news: false,
            held: BTreeMap::new(),
            wrong: Vec::new(),
        };
        let request = UnstoredRequest {
            seed: Some(1),
            max_events: Some(6_000),
            cancel: None,
        };
        run_unstored(&standard().unwrap(), &model, &request, &mut look).unwrap();
        for (reason, times) in look.held {
            *held.entry(reason).or_insert(0) += times;
        }
        wrong.extend(look.wrong.iter().map(|w| format!("plant {seed}, {w}")));
    }
    assert_eq!(wrong.first(), None, "{} wrong", wrong.len());
    // Both came true often.
    assert!(held.values().all(|times| *times > 5_000), "{held:?}");
}

/// In every reference model, between any two instants: who is in a state in which it waits
/// has a reason that agrees with what the others hold, and nobody else has one.
#[test]
fn every_wait_of_a_reference_model_has_a_reason_that_holds() {
    let mut reasons = BTreeSet::new();
    std::thread::scope(|scope| {
        let runs: Vec<_> = reference_models()
            .into_iter()
            .map(|(name, model)| {
                scope.spawn(move || {
                    let mut reasons = BTreeSet::new();
                    let components = model.document().components();
                    let conditions = model.document().flow().iter().any(|e| e.when().is_some());
                    watch(&model, Some(40_000), |moment| {
                        for (index, component) in components.iter().enumerate() {
                            let at = ComponentId::from_index(index);
                            let state = moment.component(at).unwrap().state().map(|s| s.name);
                            let line = component.type_name() == "Line";
                            let waits = state.is_some_and(|state| match state {
                                "blocked" | "idle" | "starved" | "unattended" | "unequipped" => {
                                    true
                                }
                                "empty" | "overrun" => line,
                                _ => false,
                            });
                            let waiting = moment.waiting(at);
                            assert_eq!(waiting.is_some(), waits, "{name}, {}", component.id());
                            if let Some(waiting) = waiting {
                                assert_eq!(Some(waiting.state), state);
                                holds(&name, moment.time(), component.id(), &waiting, conditions);
                                reasons.insert(waiting.reason);
                            }
                        }
                    });
                    reasons
                })
            })
            .collect();
        for run in runs {
            reasons.extend(run.join().unwrap());
        }
    });
    // None goes untested.
    assert_eq!(reasons.len(), 8, "{reasons:?}");
}
