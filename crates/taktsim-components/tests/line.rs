//! A Line: stations that work to one takt and pass their units on together (spec §4,
//! ADR-0057). Every time here is worked out by hand.

#[path = "line/joint.rs"]
mod joint;
mod support;

use std::fmt::Write as _;

use proptest::prelude::*;
use support::{Run, check_materials, d, document, load, run, run_model, with_lists};
use taktsim_components::{FlowMessage, LineState, MachineState};
use taktsim_core::ComponentId;
use taktsim_trace::Record;
use taktsim_units::SimTime;

/// The states of the Line `line`, as `time state`, in order. One it leaves at the instant
/// it enters it is left out: it is `blocked` as its last unit leaves, as a Machine is.
fn states(r: &Run, line: &str) -> Vec<String> {
    let id = r.id(line);
    let mut notes: Vec<(SimTime, LineState)> = Vec::new();
    for record in &r.records {
        if let Record::Note {
            time,
            by,
            message: FlowMessage::LineState(state),
        } = record
            && *by == id
        {
            notes.pop_if(|(at, _)| at == time);
            if notes.last().is_none_or(|(_, last)| last != state) {
                notes.push((*time, *state));
            }
        }
    }
    let text = |(time, state): (SimTime, LineState)| format!("{time} {}", state.as_str());
    notes.into_iter().map(text).collect()
}

/// Who stopped the Line `line`, from when to when, in the order they began; `-` for a
/// stop that has not ended.
fn stops(r: &Run, line: &str) -> Vec<String> {
    let id = r.id(line);
    let mut stops: Vec<(ComponentId, SimTime, Option<SimTime>)> = Vec::new();
    for record in &r.records {
        if let Record::Note {
            time,
            by,
            message: FlowMessage::LineStop { station, begins },
        } = record
            && *by == id
        {
            if *begins {
                stops.push((*station, *time, None));
            } else {
                let open = stops
                    .iter_mut()
                    .find(|(s, _, end)| s == station && end.is_none());
                assert!(open.is_some(), "{time}: a stop ends that has not begun");
                if let Some(stop) = open {
                    stop.2 = Some(*time);
                }
            }
        }
    }
    stops
        .into_iter()
        .map(|(station, from, to)| {
            let to = to.map_or_else(|| "-".to_owned(), |to| to.to_string());
            format!("{} {from} {to}", r.name(station))
        })
        .collect()
}

/// When units arrived at `name`, as text.
fn arrived(r: &Run, name: &str) -> Vec<String> {
    r.arrivals(name)
        .iter()
        .map(|e| e.time.to_string())
        .collect()
}

/// Three stations with a takt of 60 s, `b` and `c` as given.
fn three(horizon: &str, b: &str, c: &str) -> String {
    document(
        horizon,
        &format!(
            "  - {{id: src, type: Source}}\n  - {{id: a, type: Machine, cycle_time: 50s}}\n  \
             - {{id: b, type: Machine, {b}}}\n  - {{id: c, type: Machine, {c}}}\n  \
             - {{id: line, type: Line, stations: [a, b, c], takt: 60s}}\n  \
             - {{id: end, type: Sink}}"
        ),
        "  - [src, a, b, c, end]",
    )
}

#[test]
fn every_unit_moves_on_at_the_takt() {
    let r = run(&three("5min", "cycle_time: 40s", "cycle_time: 60s"), 1);
    // A cycle as long as the takt is finished in time.
    assert_eq!(
        arrived(&r, "a"),
        ["0s", "1min", "2min", "3min", "4min", "5min"]
    );
    assert_eq!(arrived(&r, "b"), ["1min", "2min", "3min", "4min", "5min"]);
    assert_eq!(arrived(&r, "c"), ["2min", "3min", "4min", "5min"]);
    assert_eq!(arrived(&r, "end"), ["3min", "4min", "5min"]);
    assert_eq!(states(&r, "line"), ["0s running"]);
    assert_eq!(stops(&r, "line"), [""; 0]);
}

/// b fails after 90 s up, for 30 s. The takt stands still meanwhile: that from 60 ends at
/// 150. At 210 b fails just as the next is over, so the line does not move before 240.
#[test]
fn a_breakdown_costs_the_line_its_length() {
    let yaml = three(
        "350s",
        "cycle_time: 40s, mtbf: 90s, mttr: 30s",
        "cycle_time: 40s",
    );
    let r = run(&yaml, 1);
    assert_eq!(arrived(&r, "a"), ["0s", "1min", "150s", "4min", "5min"]);
    assert_eq!(arrived(&r, "b"), ["1min", "150s", "4min", "5min"]);
    assert_eq!(arrived(&r, "end"), ["4min", "5min"]);
    assert_eq!(
        states(&r, "line"),
        [
            "0s running",
            "90s down",
            "2min running",
            "210s down",
            "4min running",
            "330s down"
        ]
    );
    assert_eq!(stops(&r, "line"), ["b 90s 2min", "b 210s 4min", "b 330s -"]);
}

/// b needs 70 s, so the line waits 10 s for it each time and the next takt counts from
/// then.
#[test]
fn a_slow_station_makes_the_line_wait() {
    let r = run(&three("5min", "cycle_time: 70s", "cycle_time: 40s"), 1);
    assert_eq!(arrived(&r, "a"), ["0s", "1min", "130s", "200s", "270s"]);
    assert_eq!(arrived(&r, "end"), ["200s", "270s"]);
    assert_eq!(
        states(&r, "line"),
        [
            "0s running",
            "2min overrun",
            "130s running",
            "190s overrun",
            "200s running",
            "260s overrun",
            "270s running"
        ]
    );
    assert_eq!(
        stops(&r, "line"),
        ["b 2min 130s", "b 190s 200s", "b 260s 270s"]
    );
}

/// Two stations late at once stop the line both.
#[test]
fn two_stations_can_stop_the_line_at_once() {
    let r = run(&three("250s", "cycle_time: 70s", "cycle_time: 80s"), 1);
    // The line moves at 60, 130, 210.
    assert_eq!(arrived(&r, "a"), ["0s", "1min", "130s", "210s"]);
    assert_eq!(
        stops(&r, "line"),
        ["b 2min 130s", "b 190s 200s", "c 190s 210s"]
    );
}

/// m behind the line takes 100 s for a unit: it has room at 180, 280 and 380.
#[test]
fn a_full_exit_blocks_the_line() {
    let yaml = three("390s", "cycle_time: 40s", "cycle_time: 40s")
        .replace(
            "  - {id: end,",
            "  - {id: m, type: Machine, cycle_time: 100s}\n  - {id: end,",
        )
        .replace("c, end]", "c, m, end]");
    let r = run(&yaml, 1);
    assert_eq!(arrived(&r, "m"), ["3min", "280s", "380s"]);
    assert_eq!(
        arrived(&r, "a"),
        ["0s", "1min", "2min", "3min", "280s", "380s"]
    );
    assert_eq!(
        states(&r, "line"),
        [
            "0s running",
            "4min blocked",
            "280s running",
            "340s blocked",
            "380s running"
        ]
    );
    assert_eq!(stops(&r, "line"), [""; 0]);
}

/// Units come at 200 and 400 s. The first enters the empty line at once and leaves it empty
/// at 380, by an advance, so the second waits for the takt that began then. The third comes
/// 200 s after the second entered, and waits in the same way.
#[test]
fn an_empty_place_travels_down_the_line() {
    let yaml = three("700s", "cycle_time: 40s", "cycle_time: 40s")
        .replace("type: Source", "type: Source, interarrival: 200s");
    let r = run(&yaml, 1);
    assert_eq!(arrived(&r, "a"), ["200s", "440s", "680s"]);
    assert_eq!(arrived(&r, "end"), ["380s", "620s"]);
    assert_eq!(
        states(&r, "line"),
        [
            "0s empty",
            "200s running",
            "380s empty",
            "440s running",
            "620s empty",
            "680s running"
        ]
    );
}

/// The changeover before a unit is part of a station's work.
#[test]
fn a_changeover_that_outlasts_the_takt_makes_the_line_wait() {
    let yaml = three(
        "4min",
        "cycle_time: 40s, setup: {per_variant: 30s}",
        "cycle_time: 40s",
    )
    .replace("type: Source", "type: Source, sequence: [plain, rush]");
    let r = run(&yaml, 1);
    // `plain` at b from 60 to 100, `rush` from 120: 30 + 40 s, and so each after it.
    assert_eq!(arrived(&r, "b"), ["1min", "2min", "190s"]);
    assert_eq!(stops(&r, "line"), ["b 3min 190s"]);
}

/// Two Lines in a row, in either order in the file. With equal takts they move together;
/// the slower one behind sets the pace of both.
#[test]
fn two_lines_in_a_row() {
    let lines = |second: &str, swap: bool| {
        let mut both = [
            "  - {id: one, type: Line, stations: [a, b], takt: 60s}".to_owned(),
            format!("  - {{id: two, type: Line, stations: [c, e], takt: {second}}}"),
        ];
        if swap {
            both.reverse();
        }
        document(
            "6min",
            &format!(
                "  - {{id: src, type: Source}}\n  - {{id: a, type: Machine, cycle_time: 50s}}\n  \
                 - {{id: b, type: Machine, cycle_time: 50s}}\n  \
                 - {{id: c, type: Machine, cycle_time: 50s}}\n  \
                 - {{id: e, type: Machine, cycle_time: 50s}}\n{}\n  - {{id: end, type: Sink}}",
                both.join("\n")
            ),
            "  - [src, a, b, c, e, end]",
        )
    };
    for swap in [false, true] {
        let r = run(&lines("60s", swap), 1);
        assert_eq!(arrived(&r, "c"), ["2min", "3min", "4min", "5min", "6min"]);
        assert_eq!(arrived(&r, "end"), ["4min", "5min", "6min"]);
        assert_eq!(states(&r, "one"), ["0s running"]);
        let r = run(&lines("70s", swap), 1);
        assert_eq!(arrived(&r, "c"), ["2min", "190s", "260s", "330s"]);
        assert_eq!(arrived(&r, "end"), ["260s", "330s"]);
        assert_eq!(
            states(&r, "one")[..3],
            ["0s running", "3min blocked", "190s running"]
        );
    }
}

/// One Source before two empty Lines: each unit enters one of them, and the other has not
/// begun a takt for nothing, so the next unit enters it at once.
#[test]
fn one_unit_offered_to_two_empty_lines_enters_one() {
    let yaml = document(
        "100s",
        "  - {id: src, type: Source, interarrival: 10s}\n  \
         - {id: a, type: Machine, cycle_time: 50s}\n  - {id: b, type: Machine, cycle_time: 50s}\n  \
         - {id: c, type: Machine, cycle_time: 50s}\n  - {id: e, type: Machine, cycle_time: 50s}\n  \
         - {id: one, type: Line, stations: [a, b], takt: 60s}\n  \
         - {id: two, type: Line, stations: [c, e], takt: 60s}\n  - {id: end, type: Sink}",
        "  - {from: src, to: [a, c]}\n  - [a, b, end]\n  - [c, e, end]",
    );
    let r = run(&yaml, 1);
    assert_eq!(arrived(&r, "a"), ["10s", "70s"]);
    assert_eq!(arrived(&r, "c"), ["20s", "80s"]);
}

/// Two Lines with one takt end before m, which picks the unit of the higher priority
/// whichever Line the file lists first: `Pick` comes after the offers of both.
#[test]
fn a_rule_behind_two_lines_sees_the_units_of_both() {
    let lines = [
        "  - {id: one, type: Line, stations: [a, b], takt: 60s}",
        "  - {id: two, type: Line, stations: [c, e], takt: 60s}",
    ];
    for order in [[0, 1], [1, 0]] {
        let yaml = document(
            "200s",
            &format!(
                "  - {{id: s1, type: Source, sequence: [plain]}}\n  \
                 - {{id: s2, type: Source, sequence: [rush], priority: 5}}\n  \
                 - {{id: a, type: Machine, cycle_time: 50s}}\n  \
                 - {{id: b, type: Machine, cycle_time: 50s}}\n  \
                 - {{id: c, type: Machine, cycle_time: 50s}}\n  \
                 - {{id: e, type: Machine, cycle_time: 50s}}\n{}\n{}\n  \
                 - {{id: m, type: Machine, cycle_time: 10s}}\n  - {{id: end, type: Sink}}",
                lines[order[0]], lines[order[1]]
            ),
            "  - [s1, a, b, m, end]\n  - [s2, c, e, m]\ncontrol:\n  dispatch: {m: priority_class}",
        );
        let r = run(&yaml, 1);
        assert_eq!(arrived(&r, "m"), ["2min", "130s", "3min", "190s"]);
        assert_eq!(r.arrival_variants("m"), ["rush", "plain", "rush", "plain"]);
    }
}

/// The wheels come at 100, 200 … s, a car body whenever one is needed. `wheels` starts
/// at 100 and is done at 140, with a takt that was over at 60; the next is over at 200.
#[test]
fn a_missing_part_makes_the_line_wait() {
    let yaml = with_lists(
        &document(
            "250s",
            "  - {id: bodies, type: Source, material: body}\n  \
             - {id: stock, type: Source, material: wheel, interarrival: 100s}\n  \
             - {id: wheels, type: Assembly, produces: car, cycle_time: 40s}\n  \
             - {id: final, type: Machine, cycle_time: 10s}\n  \
             - {id: line, type: Line, stations: [wheels, final], takt: 60s}\n  \
             - {id: end, type: Sink}",
            "  - [bodies, wheels, final, end]\n  - [stock, wheels]",
        ),
        "materials:\n  - {id: body, unit: parts}\n  - {id: wheel, unit: parts}\nproducts:\n  \
         - {id: car, bom: [{material: body, qty: 1 parts}, {material: wheel, qty: 1 parts}]}",
    );
    let model = load(&yaml);
    let r = run_model(&model, 1);
    check_materials(&r, &model);
    assert_eq!(arrived(&r, "final"), ["140s", "4min"]);
    assert_eq!(arrived(&r, "end"), ["4min"]);
    assert_eq!(stops(&r, "line"), ["wheels 1min 140s", "wheels 200s 4min"]);
}

/// Each station joins a wheel, and its changeover, before every second unit on, is part of
/// its work: 30 + 40 s at the first station, which begins as the main part is there.
#[test]
fn an_assembly_of_a_line_changes_over() {
    let station = |id: &str, makes: &str| {
        format!(
            "  - {{id: {id}, type: Assembly, produces: {makes}, cycle_time: 40s, \
             setup: {{per_variant: 30s}}}}\n  - {{id: for-{id}, type: Source, material: wheel}}\n"
        )
    };
    let yaml = with_lists(
        &document(
            "5min",
            &format!(
                "  - {{id: bodies, type: Source, material: body, sequence: [plain, rush]}}\n\
                 {}{}  - {{id: line, type: Line, stations: [front, rear], takt: 60s}}\n  \
                 - {{id: end, type: Sink}}",
                station("front", "half"),
                station("rear", "car")
            ),
            "  - [bodies, front, rear, end]\n  - [for-front, front]\n  - [for-rear, rear]",
        ),
        "materials:\n  - {id: body, unit: parts}\n  - {id: wheel, unit: parts}\nproducts:\n  \
         - {id: half, bom: [{material: body, qty: 1 parts}, {material: wheel, qty: 1 parts}]}\n  \
         - {id: car, bom: [{material: half, qty: 1 parts}, {material: wheel, qty: 1 parts}]}",
    );
    let model = load(&yaml);
    let r = run_model(&model, 1);
    check_materials(&r, &model);
    assert_eq!(arrived(&r, "end"), ["130s", "200s", "270s"]);
    assert_eq!(
        stops(&r, "line"),
        [
            "front 2min 130s",
            "front 190s 200s",
            "rear 190s 200s",
            "front 260s 270s",
            "rear 260s 270s"
        ]
    );
}

/// Every unit fails its first test behind the line and enters it again, before a new one:
/// tested at 130, it enters at the advance of 180.
#[test]
fn a_returned_unit_enters_at_the_first_station_and_goes_first() {
    let machines = "  - {id: src, type: Source}\n  - {id: a, type: Machine, cycle_time: 50s}\n";
    let yaml = document(
        "310s",
        &format!(
            "{machines}  - {{id: b, type: Machine, cycle_time: 50s}}\n  \
             - {{id: line, type: Line, stations: [a, b], takt: 60s}}\n  \
             - {{id: test, type: Inspection, inspection_time: 10s, rework_rate: 100%, \
             rework_to: a, retest: {{scrap_rate: 0%, rework_rate: 0%}}}}\n  \
             - {{id: end, type: Sink}}"
        ),
        "  - [src, a, b, test, end]",
    );
    let r = run(&yaml, 1);
    // Units 1 to 3 enter new; from 180 on each place goes to a unit that is back.
    assert_eq!(arrived(&r, "a"), ["0s", "1min", "2min"]);
    assert_eq!(arrived(&r, "test"), ["2min", "3min", "4min", "5min"]);
    assert_eq!(arrived(&r, "end"), ["310s"]);
    support::check_inspections(&r);

    // And into a line that begins with an Assembly, which gives it no new parts.
    let yaml = with_lists(
        &yaml
            .replace("type: Source}", "type: Source, material: raw}")
            .replace(
                "id: a, type: Machine",
                "id: a, type: Assembly, produces: unit",
            ),
        "materials:\n  - {id: raw, unit: parts}\nproducts:\n  \
         - {id: unit, bom: [{material: raw, qty: 1 parts}]}",
    );
    let model = load(&yaml);
    let r = run_model(&model, 1);
    check_materials(&r, &model);
    assert_eq!(arrived(&r, "end"), ["310s"]);
    assert_eq!(r.report.items.consumed.get(), 3);
}

/// Three stations on a takt of 1 h, from Monday 06:00, `b` with this calendar.
fn shifted(pattern: &str, work: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00+01:00\", horizon: 5h}}\n\
         components:\n  - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, \
         days: [mon], from: \"06:00\", to: \"22:00\", {pattern}}}]}}\n  \
         - {{id: src, type: Source}}\n  - {{id: a, type: Machine, cycle_time: 50min}}\n  \
         - {{id: b, type: Machine, cycle_time: 50min}}\n  \
         - {{id: line, type: Line, stations: [a, b], takt: 1h}}\n  - {{id: end, type: Sink}}\n\
         flow:\n  - [src, a, b, end]\nshifts:\n  - {{calendar: day, applies_to: [b], work: {work}}}\n"
    )
}

/// While one station rests the takt stands still, also where it finishes its unit in
/// overtime: a break from 08:30 to 09:00 ends the takt of 08:00 at 09:30. A stop that
/// counts as a loss stops the line; a break does not.
#[test]
fn a_break_holds_the_takt() {
    let pause = "breaks: [{from: \"08:30\", to: \"09:00\"}]";
    for work in ["pause", "finish"] {
        let r = run(&shifted(pause, work), 1);
        assert_eq!(arrived(&r, "b"), ["1h", "2h", "210min", "270min"]);
        assert_eq!(
            states(&r, "line"),
            ["0s running", "150min off", "3h running"]
        );
        assert_eq!(stops(&r, "line"), [""; 0]);
    }
    let clean = "planned_stops: [{stop: clean, window: {from: \"08:30\", to: \"09:30\"}, \
                 after: 0s, duration: 30min, counts_as: loss}]";
    let r = run(&shifted(clean, "pause"), 1);
    assert_eq!(arrived(&r, "b"), ["1h", "2h", "210min", "270min"]);
    assert_eq!(states(&r, "line")[1..], ["150min stopped", "3h running"]);
    assert_eq!(stops(&r, "line"), ["b 150min 3h"]);
}

/// A station of a generated line.
#[derive(Debug, Clone)]
struct Station {
    cycle: String,
    failures: Option<(u32, u32)>,
    rests: bool,
    /// Its changeover, in seconds.
    setup: Option<u32>,
    /// It is an Assembly, and the part it joins comes every so many seconds.
    joins: Option<u32>,
}

/// A generated line and what stands around it.
#[derive(Debug, Clone)]
struct Paced {
    stations: Vec<Station>,
    takt: u32,
    /// The Source's `interarrival`, if it does not always have a unit.
    every: Option<u32>,
    /// The cycle time of a Machine behind the line.
    behind: Option<u32>,
    /// Whether the calendar's stop is a loss.
    loss: bool,
}

impl Paced {
    fn yaml(&self) -> String {
        let name = |i: usize| format!("m{i}");
        let names: Vec<String> = (0..self.stations.len()).map(name).collect();
        let lists = self.lists();
        let mut source = ", variants: {plain: 50%, rush: 50%}".to_owned();
        if let Some(mean) = self.every {
            let _ = write!(
                source,
                ", interarrival: {{dist: exponential, mean: {mean}s}}"
            );
        }
        if !lists.is_empty() {
            source.push_str(", material: body");
        }
        let mut components = format!("  - {{id: src, type: Source{source}}}\n");
        let mut supplies = String::new();
        for (id, station) in names.iter().zip(&self.stations) {
            let failures = station.failures.map_or(String::new(), |(up, down)| {
                format!(
                    ", mtbf: {{dist: exponential, mean: {up}s}}, \
                     mttr: {{dist: exponential, mean: {down}s}}"
                )
            });
            let setup = station.setup.map_or(String::new(), |time| {
                format!(", setup: {{per_variant: {time}s}}")
            });
            let kind = match station.joins {
                None => "Machine".to_owned(),
                Some(every) => {
                    let _ = writeln!(
                        components,
                        "  - {{id: for-{id}, type: Source, material: part, \
                         interarrival: {every}s}}"
                    );
                    let _ = writeln!(supplies, "  - [for-{id}, {id}]");
                    format!("Assembly, produces: u-{id}")
                }
            };
            let _ = writeln!(
                components,
                "  - {{id: {id}, type: {kind}, cycle_time: {}{failures}{setup}}}",
                station.cycle
            );
        }
        let _ = writeln!(
            components,
            "  - {{id: line, type: Line, stations: [{}], takt: {}s}}",
            names.join(", "),
            self.takt
        );
        let mut exit = "end";
        if let Some(cycle) = self.behind {
            let _ = writeln!(
                components,
                "  - {{id: behind, type: Machine, cycle_time: {cycle}s}}"
            );
            exit = "behind, end";
        }
        let resting: Vec<&str> = names
            .iter()
            .zip(&self.stations)
            .filter_map(|(id, s)| s.rests.then_some(id.as_str()))
            .collect();
        let mut shifts = String::new();
        if !resting.is_empty() {
            let counts = if self.loss {
                "loss"
            } else {
                "planned_downtime"
            };
            let _ = writeln!(
                components,
                "  - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon], \
                 from: \"06:05\", to: \"07:20\", breaks: [{{from: \"06:20\", to: \"06:30\"}}], \
                 planned_stops: [{{stop: clean, window: {{from: \"06:40\", to: \"07:10\"}}, \
                 duration: 7min, counts_as: {counts}}}]}}]}}"
            );
            let fails = self
                .stations
                .iter()
                .any(|s| s.rests && s.failures.is_some());
            shifts = format!(
                "shifts:\n  - {{calendar: day, applies_to: [{}], work: pause{}}}\n",
                resting.join(", "),
                if fails {
                    ", failures: pause, repairs: continue"
                } else {
                    ""
                }
            );
        }
        format!(
            "format: \"1.0\"\nmodel: {{name: test}}\n\
             experiment: {{type: terminating, start: \"2026-03-02T06:00:00+01:00\", horizon: 2h}}\n\
             {lists}components:\n{components}  - {{id: end, type: Sink}}\n\
             flow:\n  - [src, {}, {exit}]\n{supplies}{shifts}",
            names.join(", ")
        )
    }

    /// The parts lists of its Assemblies: each joins a part to what the one before it
    /// makes.
    fn lists(&self) -> String {
        let mut main = "body".to_owned();
        let mut products = String::new();
        for (n, _) in (0..).zip(&self.stations).filter(|(_, s)| s.joins.is_some()) {
            let _ = writeln!(
                products,
                "  - {{id: u-m{n}, bom: [{{material: {main}, qty: 1 parts}}, \
                 {{material: part, qty: 1 parts}}]}}"
            );
            main = format!("u-m{n}");
        }
        if products.is_empty() {
            return products;
        }
        format!(
            "materials:\n  - {{id: body, unit: parts}}\n  - {{id: part, unit: parts}}\n\
             products:\n{products}"
        )
    }
}

prop_compose! {
    fn station()(
        mean in 5_u32..60,
        kind in 0..3,
        failures in proptest::option::weighted(0.4, (100_u32..2000, 1_u32..300)),
        rests in proptest::bool::weighted(0.3),
        setup in proptest::option::weighted(0.3, 1_u32..40),
        joins in proptest::option::weighted(0.3, 10_u32..100),
    ) -> Station {
        let cycle = match kind {
            0 => format!("{mean}s"),
            1 => format!("{{dist: exponential, mean: {mean}s}}"),
            _ => "{dist: uniform, min: 0s, max: 0.000000001s}".to_owned(),
        };
        Station { cycle, failures, rests, setup, joins }
    }
}

prop_compose! {
    fn paced()(
        stations in proptest::collection::vec(station(), 2..6),
        takt in 20_u32..80,
        every in proptest::option::of(20_u32..200),
        behind in proptest::option::of(20_u32..100),
        loss in any::<bool>(),
    ) -> Paced {
        Paced { stations, takt, every, behind, loss }
    }
}

/// What the trace says a Line's stations hold and do, and since when its takt runs.
struct Seen {
    units: Vec<u32>,
    states: Vec<MachineState>,
    /// The last advance that moved a unit, and the nanoseconds stood still since.
    advanced: Option<(SimTime, u64)>,
}

impl Seen {
    fn stands(&self) -> bool {
        use MachineState::{Down, Off, Stopped};
        self.states
            .iter()
            .any(|s| matches!(s, Down | Off | Stopped))
    }

    /// The state of the Line, by ADR-0057 §5, from what its stations wrote.
    fn state(&self, now: SimTime, takt: u64) -> LineState {
        let any = |state| self.states.contains(&state);
        let ran = self.advanced.map_or(u64::MAX, |(at, stood)| {
            now.as_nanos() - at.as_nanos() - stood
        });
        if any(MachineState::Off) {
            LineState::Off
        } else if any(MachineState::Stopped) {
            LineState::Stopped
        } else if any(MachineState::Down) {
            LineState::Down
        } else if self.units.iter().all(|n| *n == 0) {
            LineState::Empty
        } else if ran < takt {
            LineState::Running
        } else if self
            .units
            .iter()
            .zip(&self.states)
            .any(|(n, s)| *n > 0 && *s != MachineState::Blocked)
        {
            LineState::Overrun
        } else {
            LineState::Blocked
        }
    }
}

/// Recounts a paced line from its trace, without its messages: all units move on at one
/// instant, and only when every station is up and at work, the last takt has run in full
/// and every unit is finished; no advance is missed; and the Line's notes say what holds.
/// Returns the advances.
fn check_line(r: &Run, stations: usize, takt: u64) -> usize {
    let position = |id: ComponentId| {
        let n: usize = r.name(id).strip_prefix('m')?.parse().ok()?;
        (n < stations).then_some(n)
    };
    let line = r.id("line");
    let mut seen = Seen {
        units: vec![0; stations],
        states: vec![MachineState::Idle; stations],
        advanced: None,
    };
    let mut noted = LineState::Empty;
    let mut advances = 0;
    let mut before = SimTime::START;
    for instant in r.records.chunk_by(|a, b| a.time() == b.time()) {
        let now = instant[0].time();
        if seen.stands()
            && let Some((_, stood)) = &mut seen.advanced
        {
            *stood += now.as_nanos() - before.as_nanos();
        }
        before = now;
        let held: u32 = seen.units.iter().sum();
        let (mut moved, mut entered) = (0, 0);
        for record in instant {
            match record {
                Record::Event {
                    from,
                    target,
                    message: FlowMessage::Arrive(_),
                    ..
                } if !r.name(*from).starts_with("for-") => {
                    let (from, to) = (position(*from), position(*target));
                    if let Some(from) = from {
                        moved += 1;
                        seen.units[from] -= 1;
                        assert!(to.is_none_or(|to| to == from + 1));
                    }
                    if let Some(to) = to {
                        seen.units[to] += 1;
                        entered += u32::from(from.is_none());
                    }
                }
                Record::Note {
                    by,
                    message: FlowMessage::MachineState(note),
                    ..
                } => {
                    if let Some(n) = position(*by) {
                        seen.states[n] = note.state;
                    }
                }
                Record::Note {
                    by,
                    message: FlowMessage::LineState(state),
                    ..
                } if *by == line => noted = *state,
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => {}
            }
        }
        assert!(
            seen.units.iter().all(|n| *n <= 1),
            "{now}: {:?}",
            seen.units
        );
        if moved + entered > 0 {
            advances += 1;
            assert_eq!(moved, held, "{now}: all units move on");
            assert!(entered <= 1 && !seen.stands(), "{now}: {:?}", seen.states);
            if let Some((at, stood)) = seen.advanced {
                assert!(now.as_nanos() - at.as_nanos() - stood >= takt, "{now}");
            }
            seen.advanced = Some((now, 0));
        }
        let state = seen.state(now, takt);
        assert_eq!(noted, state, "{now}: {:?} {:?}", seen.units, seen.states);
        assert!(
            state != LineState::Blocked || seen.units[stations - 1] == 1,
            "{now}: a line whose exit is empty stands"
        );
    }
    advances
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_line_moves_as_one(paced in paced(), seed in any::<u64>()) {
        let r = run(&paced.yaml(), seed);
        check_line(&r, paced.stations.len(), u64::from(paced.takt) * 1_000_000_000);
    }
}

/// A station that is up a share A of the time stops the line for the rest, so the line
/// gives the product of the A of its stations in units per takt. Over 2,000 h the share of
/// time that one is up has a standard deviation of √(2λμ / (λ + μ)³ T) = 0.27 points;
/// the product of three has 0.39, and four of those are allowed.
#[test]
fn throughput_is_the_product_of_the_availabilities() {
    let keys = "cycle_time: 9min, mtbf: {dist: exponential, mean: 60min}, \
                mttr: {dist: exponential, mean: 6min}";
    let yaml = three("2000h", keys, keys)
        .replace("cycle_time: 50s", keys)
        .replace("takt: 60s", "takt: 10min");
    let r = run(&yaml, 7);
    let per_takt = d("10min").as_secs_f64() / d("2000h").as_secs_f64();
    let share = f64::from(u32::try_from(r.delivered().len()).unwrap()) * per_takt;
    let up = 60.0 / 66.0;
    let expected = up * up * up;
    assert!((share - expected).abs() < 0.0157, "{share} for {expected}");
}
