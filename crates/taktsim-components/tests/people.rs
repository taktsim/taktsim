//! People who end stops, repair and change over (ADR-0068), each case worked out by hand
//! from constant times and read back from the trace.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use support::{Run, check_records, run, t, try_load};
use taktsim_components::{FlowMessage, MachineState, PersonState, standard};
use taktsim_trace::Record;
use taktsim_units::{SimDuration, SimTime};

/// Machines that always have work, each with a Source and a Sink of its own, as `id: keys`,
/// with `people`, the other components, and `shifts`.
fn line(horizon: &str, machines: &[(&str, &str)], people: &[&str], shifts: &str) -> String {
    let mut components = Vec::new();
    let mut flow = Vec::new();
    for (id, keys) in machines {
        components.push(format!("{{id: {id}-in, type: Source}}"));
        components.push(format!(
            "{{id: {id}, type: Machine, cycle_time: 1min, {keys}}}"
        ));
        components.push(format!("{{id: {id}-out, type: Sink}}"));
        flow.push(format!("[{id}-in, {id}, {id}-out]"));
    }
    components.extend(people.iter().map(|entry| format!("{{{entry}}}")));
    let list = |entries: &[String]| format!("  - {}\n", entries.join("\n  - "));
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, horizon: \
         {horizon}, start: \"2026-03-02T06:00:00+01:00\"}}\ncomponents:\n{}flow:\n{}{shifts}",
        list(&components),
        list(&flow)
    )
}

/// A stop of 3 min that falls due once, after `at`.
fn jam(at: &str, by: &str) -> String {
    format!("stops: [{{stop: jam, every: {{calendar_time: {at}}}, duration: 3min, by: {by}}}]")
}

/// `day`, a shift from 06:00, when the run starts, to `to`, with `more` keys.
fn shift(id: &str, from: &str, to: &str, more: &str) -> String {
    format!(
        "id: {id}, type: ShiftCalendar, pattern: [{{shift: {id}, days: [mon], from: \"{from}\", \
         to: \"{to}\"{more}}}]"
    )
}

/// What `station` is from when on, as `minutes state`; a state of no length is left out.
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

/// What each person of `group` does from when on, as `time number state station`: twice the
/// same for two tasks in a row at one station; what
/// takes no time is left out.
fn people(r: &Run, group: &str) -> Vec<String> {
    let id = r.id(group);
    let mut notes: Vec<(SimTime, u16, String)> = Vec::new();
    for record in &r.records {
        let Record::Note {
            time,
            by,
            message: FlowMessage::PersonState(note),
        } = record
        else {
            continue;
        };
        if *by != id {
            continue;
        }
        let at = note.at.map_or(String::new(), |(station, _)| {
            format!(" {}", r.name(station))
        });
        notes.retain(|(when, person, _)| (when, *person) != (time, note.person));
        notes.push((*time, note.person, format!("{}{at}", note.state.as_str())));
    }
    notes
        .into_iter()
        .map(|(time, person, what)| format!("{time} {person} {what}"))
        .collect()
}

const FITTER: &str = "id: fitters, type: Operator, people: 1, walking_time: 1min";

/// `a` jams at 10 min, `b` at 11, and the fitter who shares them
/// walks 1 min. `a` waits 1 min and `b` 4.
#[test]
fn two_machines_share_one_person() {
    let machines = [
        ("a", &*jam("10min", "fitters")),
        ("b", &jam("11min", "fitters")),
    ];
    let r = run(&line("20min", &machines, &[FITTER], ""), 1);
    assert_eq!(
        states(&r, "a"),
        ["0s busy", "10min unattended", "11min down", "14min busy"]
    );
    assert_eq!(
        states(&r, "b"),
        ["0s busy", "11min unattended", "15min down", "18min busy"]
    );
    assert_eq!(
        people(&r, "fitters"),
        [
            "0s 0 free",
            "10min 0 walking a",
            "11min 0 busy a",
            "14min 0 walking b",
            "15min 0 busy b",
            "18min 0 free",
        ]
    );
    // 20 min less the 4 and 7 min they stood.
    assert_eq!(
        (r.arrivals("a-out").len(), r.arrivals("b-out").len()),
        (16, 13)
    );
}

/// `c` jams at 10 min, `b` at 11 and `a` at 12. The fitter, back from `c` at 14 min, goes to
/// `b`, which has waited longer than `a`, though `a` is written first.
#[test]
fn the_longest_wait_goes_before_the_order_of_the_stations() {
    let machines = [
        ("a", &*jam("12min", "fitters")),
        ("b", &jam("11min", "fitters")),
        ("c", &jam("10min", "fitters")),
    ];
    let r = run(&line("23min", &machines, &[FITTER], ""), 1);
    assert_eq!(
        people(&r, "fitters")[1..],
        [
            "10min 0 walking c",
            "11min 0 busy c",
            "14min 0 walking b",
            "15min 0 busy b",
            "18min 0 walking a",
            "19min 0 busy a",
            "22min 0 free",
        ]
    );
}

/// Both jam at one instant: the machine written first is served first, wherever the group
/// is written.
#[test]
fn of_one_instant_the_station_written_first_goes_first() {
    let machines = [
        ("b", &*jam("10min", "fitters")),
        ("a", &jam("10min", "fitters")),
    ];
    let r = run(&line("20min", &machines, &[FITTER], ""), 1);
    assert_eq!(
        states(&r, "b")[1..],
        ["10min unattended", "11min down", "14min busy"]
    );
    assert_eq!(
        states(&r, "a")[1..],
        ["10min unattended", "15min down", "18min busy"]
    );
}

/// Without a walk a person is there at once: the station is never seen `unattended`.
#[test]
fn without_a_walk_the_task_starts_at_once() {
    let machines = [("a", &*jam("10min", "fitters"))];
    let r = run(
        &line(
            "20min",
            &machines,
            &["id: fitters, type: Operator, people: 1"],
            "",
        ),
        1,
    );
    assert_eq!(states(&r, "a"), ["0s busy", "10min down", "13min busy"]);
}

/// The group that is preferred goes if it can, and the second covers for it.
#[test]
fn a_list_is_an_order_of_preference() {
    let by = "[setter, fitters]";
    let machines = [
        ("a", &*jam("10min", by)),
        ("b", &jam("11min", by)),
        ("c", &jam("15min", by)),
    ];
    let groups = [
        "id: fitters, type: Operator, people: 1",
        "id: setter, type: Operator, people: 1",
    ];
    let r = run(&line("20min", &machines, &groups, ""), 1);
    let setter = [
        "0s 0 free",
        "10min 0 busy a",
        "13min 0 free",
        "15min 0 busy c",
        "18min 0 free",
    ];
    assert_eq!(people(&r, "setter"), setter);
    assert_eq!(
        people(&r, "fitters"),
        ["0s 0 free", "11min 0 busy b", "14min 0 free"]
    );
}

/// `b` needs both fitters at 11 min, while one is at `a` until 14 min. `c` jams at 12 min
/// and needs only one, but the free one is kept for `b`, which has waited longer. So `b`
/// starts at 15 min, and `c` after it at 19.
#[test]
fn a_task_for_two_is_not_overtaken() {
    let machines = [
        ("a", &*jam("10min", "fitters")),
        ("b", &jam("11min", "{people: 2, of: fitters}")),
        ("c", &jam("12min", "fitters")),
    ];
    let group = FITTER.replace("people: 1", "people: 2");
    let r = run(&line("23min", &machines, &[&group], ""), 1);
    assert_eq!(
        states(&r, "a")[1..],
        ["10min unattended", "11min down", "14min busy"]
    );
    assert_eq!(
        states(&r, "b")[1..],
        ["11min unattended", "15min down", "18min busy"]
    );
    assert_eq!(
        states(&r, "c")[1..],
        ["12min unattended", "19min down", "22min busy"]
    );
    assert_eq!(
        people(&r, "fitters")[2..6],
        [
            "10min 0 walking a",
            "11min 0 busy a",
            "14min 0 walking b",
            "14min 1 walking b",
        ]
    );
}

/// A task that needs a second person who is not at work keeps nobody from the others. `a`
/// needs the fitter and the setter, whose shift begins at 06:20.
#[test]
fn a_task_nobody_can_do_yet_holds_nobody() {
    let machines = [
        ("a", &*jam("10min", "{people: 2, of: [setter, fitters]}")),
        ("b", &jam("11min", "fitters")),
    ];
    let late = shift("late", "06:20", "07:00", "");
    let groups = ["id: setter, type: Operator, people: 1", FITTER, &late];
    let shifts = "shifts:\n  - {calendar: late, applies_to: [setter], work: pause}\n";
    let r = run(&line("30min", &machines, &groups, shifts), 1);
    // The fitter walks 1 min to `b`, and at 20 min to `a`, where the setter is at once.
    assert_eq!(
        states(&r, "b")[1..4],
        ["11min unattended", "12min down", "15min busy"]
    );
    assert_eq!(
        states(&r, "a")[1..4],
        ["10min unattended", "21min down", "24min busy"]
    );
    assert_eq!(
        people(&r, "setter"),
        ["0s 0 off", "20min 0 busy a", "24min 0 free"]
    );
}

/// The shift of the first fitter ends at 12 min, when 2 of the 3 min of the jam are left,
/// and one who covers begins. With `finish` the first ends the task at 14 min; with
/// `pause` the second walks there and ends it at 15 min.
#[test]
fn a_shift_that_ends_hands_the_task_over() {
    let day = shift("day", "06:00", "06:12", "");
    let next = shift("next", "06:12", "07:00", "");
    let groups = [
        FITTER,
        "id: cover, type: Operator, people: 1, walking_time: 1min",
        &day,
        &next,
    ];
    let machines = [("a", &*jam("10min", "[fitters, cover]"))];
    let of = |work: &str| {
        let shifts = format!(
            "shifts:\n  - {{calendar: day, applies_to: [fitters], work: {work}}}\n  \
             - {{calendar: next, applies_to: [cover], work: {work}}}\n"
        );
        run(&line("20min", &machines, &groups, &shifts), 1)
    };
    let pause = of("pause");
    assert_eq!(
        states(&pause, "a"),
        [
            "0s busy",
            "10min unattended",
            "11min down",
            "12min unattended",
            "13min down",
            "15min busy",
        ]
    );
    assert_eq!(people(&pause, "fitters").last().unwrap(), "12min 0 off");
    assert_eq!(
        people(&pause, "cover"),
        [
            "0s 0 off",
            "12min 0 walking a",
            "13min 0 busy a",
            "15min 0 free"
        ]
    );
    let finish = of("finish");
    assert_eq!(
        states(&finish, "a")[1..],
        ["10min unattended", "11min down", "14min busy"]
    );
    assert_eq!(people(&finish, "fitters").last().unwrap(), "14min 0 off");
    assert_eq!(people(&finish, "cover"), ["0s 0 off", "12min 0 free"]);
}

/// Alone in a break from 12 to 20 min, the fitter comes back to the same task, which keeps
/// its place before the one that began to wait at 11 min. A planned stop that counts as a
/// loss is a break to people too.
#[test]
fn a_task_left_in_a_break_keeps_its_place() {
    let machines = [
        ("a", &*jam("10min", "fitters")),
        ("b", &jam("11min", "fitters")),
    ];
    for more in [
        ", breaks: [{from: \"06:12\", to: \"06:20\"}]",
        ", planned_stops: [{stop: talk, window: {from: \"06:12\", to: \"06:20\"}, after: 0s, duration: 8min, counts_as: loss}]",
    ] {
        let day = shift("day", "06:00", "07:00", more);
        let shifts = "shifts:\n  - {calendar: day, applies_to: [fitters], work: pause}\n";
        let r = run(&line("30min", &machines, &[FITTER, &day], shifts), 1);
        assert_eq!(
            states(&r, "a")[1..6],
            [
                "10min unattended",
                "11min down",
                "12min unattended",
                "21min down",
                "23min busy"
            ]
        );
        assert_eq!(
            states(&r, "b")[1..4],
            ["11min unattended", "24min down", "27min busy"]
        );
        assert_eq!(
            people(&r, "fitters")[3..5],
            ["12min 0 off", "20min 0 walking a"]
        );
    }
}

/// On both sides of the shift's end: a jam that ends at the instant of it has ended, and
/// one that falls due at that instant waits for the next shift.
#[test]
fn at_the_instant_of_a_shifts_end() {
    let day = shift("day", "06:00", "06:14", "");
    let machines = [
        ("a", &*jam("10min", "fitters")),
        ("b", &jam("14min", "fitters")),
    ];
    for work in ["pause", "finish"] {
        let shifts =
            format!("shifts:\n  - {{calendar: day, applies_to: [fitters], work: {work}}}\n");
        let r = run(&line("20min", &machines, &[FITTER, &day], &shifts), 1);
        assert_eq!(
            states(&r, "a")[1..],
            ["10min unattended", "11min down", "14min busy"]
        );
        assert_eq!(states(&r, "b")[1..], ["14min unattended"]);
        assert_eq!(people(&r, "fitters")[3..], ["14min 0 off"]);
    }
}

/// Someone who is on the way as their shift ends turns round, or goes on.
#[test]
fn who_is_on_the_way_as_the_shift_ends() {
    let day = shift("day", "06:00", "06:12", "");
    let group = FITTER.replace("1min", "3min");
    let machines = [("a", &*jam("10min", "fitters"))];
    let of = |work: &str| {
        let shifts =
            format!("shifts:\n  - {{calendar: day, applies_to: [fitters], work: {work}}}\n");
        run(&line("20min", &machines, &[&group, &day], &shifts), 1)
    };
    assert_eq!(states(&of("pause"), "a")[1..], ["10min unattended"]);
    assert_eq!(people(&of("pause"), "fitters")[2..], ["12min 0 off"]);
    assert_eq!(
        states(&of("finish"), "a")[1..],
        ["10min unattended", "13min down", "16min busy"]
    );
    assert_eq!(
        people(&of("finish"), "fitters")[2..],
        ["13min 0 busy a", "16min 0 off"]
    );
}

/// The station goes off at 12 min and its repair stands still: its people are free for `b`,
/// which has jammed at 11 min, and come back after 06:20, when it asks anew.
#[test]
fn people_leave_a_station_whose_repair_stands_still() {
    let day = shift(
        "day",
        "06:00",
        "07:00",
        ", breaks: [{from: \"06:12\", to: \"06:20\"}]",
    );
    let machines = [
        ("a", &*jam("10min", "fitters")),
        ("b", &jam("11min", "fitters")),
    ];
    let of = |repairs: &str| {
        let shifts = format!(
            "shifts:\n  - {{calendar: day, applies_to: [a], work: pause, repairs: {repairs}, \
             failures: continue}}\n"
        );
        run(&line("30min", &machines, &[FITTER, &day], &shifts), 1)
    };
    let pause = of("pause");
    assert_eq!(
        states(&pause, "a")[1..7],
        [
            "10min unattended",
            "11min down",
            "12min off",
            "20min unattended",
            "21min down",
            "23min busy",
        ]
    );
    assert_eq!(
        states(&pause, "b")[1..4],
        ["11min unattended", "13min down", "16min busy"]
    );
    // One that goes on keeps them, though the station is off: it ends at 14 min.
    let go_on = of("continue");
    assert_eq!(
        states(&go_on, "a")[1..5],
        ["10min unattended", "11min down", "12min off", "20min busy"]
    );
    assert_eq!(
        states(&go_on, "b")[1..4],
        ["11min unattended", "15min down", "18min busy"]
    );
}

/// A repair of `mttr`, and a stop that falls due during another, which its people take over
/// from the same place but walk to all the same: it is a new task.
#[test]
fn each_task_asks_for_its_own_people() {
    let r = run(
        &line(
            "20min",
            &[("a", "mtbf: 10min, mttr: 3min, repair_by: fitters")],
            &[FITTER],
            "",
        ),
        1,
    );
    assert_eq!(
        states(&r, "a")[1..],
        ["10min unattended", "11min down", "14min busy"]
    );
    let two = "stops: [{stop: jam, every: {calendar_time: 10min}, duration: 3min, by: fitters}, \
               {stop: tool, every: {calendar_time: 12min}, duration: 2min, planned: true, by: \
               setter}, {stop: dust, every: {calendar_time: 13min}, duration: 1min}]";
    let setter = "id: setter, type: Operator, people: 1, walking_time: 1min";
    let r = run(&line("20min", &[("a", two)], &[FITTER, setter], ""), 1);
    assert_eq!(
        states(&r, "a")[1..],
        [
            "10min unattended",
            "11min down",
            "14min unattended",
            "15min stopped",
            "17min down",
            "18min busy",
        ]
    );
}

/// A changeover waits for the setter, who is away as the machine breaks down in it. Light 1
/// is made up to 1 min; the setter walks 1 min and works 2 of the 5 min up to 4 min, when
/// the machine fails. The fitter walks and repairs until 7 min; the setter walks again and
/// ends the 3 min that are left at 11 min.
#[test]
fn a_breakdown_sends_the_setter_away() {
    let yaml = "format: \"1.0\"\nmodel: {name: test}\nexperiment: {type: terminating, horizon: 11min}\n\
        components:\n\
        \x20 - {id: source, type: Source, sequence: [light, heavy]}\n\
        \x20 - {id: a, type: Machine, cycle_time: 1min, mtbf: 4min, mttr: 2min, repair_by: fitters, \
        setup: {per_variant: 5min, by: setter}}\n\
        \x20 - {id: sink, type: Sink}\n\
        \x20 - {id: fitters, type: Operator, people: 1, walking_time: 1min}\n\
        \x20 - {id: setter, type: Operator, people: 1, walking_time: 1min}\n\
        flow:\n  - [source, a, sink]\n";
    let r = run(yaml, 1);
    assert_eq!(
        states(&r, "a"),
        [
            "0s busy",
            "1min unattended",
            "2min setup",
            "4min unattended",
            "5min down",
            "7min unattended",
            "8min setup",
            "11min unattended",
        ]
    );
    assert_eq!(
        people(&r, "setter"),
        [
            "0s 0 free",
            "1min 0 walking a",
            "2min 0 busy a",
            "4min 0 free",
            "7min 0 walking a",
            "8min 0 busy a",
            "11min 0 free",
        ]
    );
}

/// The setter's shift ends on both sides of the end of a changeover of 5 min that they
/// began at 2 min: one that ends with the shift, at 7 min, has ended; one that does not is
/// left with what remains.
#[test]
fn a_changeover_that_ends_with_the_shift_has_ended() {
    let of = |to: &str| {
        let day = shift("day", "06:00", to, "");
        let late = shift("late", "06:10", "07:00", "");
        let yaml = line(
            "13min",
            &[("a", "setup: {per_variant: 5min, by: [setter, cover]}")],
            &[
                "id: setter, type: Operator, people: 1, walking_time: 1min",
                "id: cover, type: Operator, people: 1, walking_time: 1min",
                &day,
                &late,
            ],
            "shifts:\n  - {calendar: day, applies_to: [setter], work: pause}\n  \
             - {calendar: late, applies_to: [cover], work: pause}\n",
        )
        .replace("id: a-in, type: Source", "id: a-in, type: Source, sequence: [light, heavy, heavy, heavy, heavy, heavy, heavy, heavy]");
        states(&run(&yaml, 1), "a")
    };
    assert_eq!(
        of("06:07")[1..],
        ["1min unattended", "2min setup", "7min busy"]
    );
    // 1 min is left at 6 min; who covers begins at 10 min and is there at 11.
    assert_eq!(
        of("06:06")[1..],
        [
            "1min unattended",
            "2min setup",
            "6min unattended",
            "11min setup",
            "12min busy"
        ]
    );
}

/// With `finish`, a station works on past its shift while its setter is there, and stops as
/// soon as nobody is.
#[test]
fn a_station_finishes_a_changeover_only_with_its_people() {
    let of = |people_end: &str| {
        let day = shift("day", "06:00", "06:04", "");
        let crew = shift("crew", "06:00", people_end, "");
        let yaml = line(
            "12min",
            &[("a", "setup: {per_variant: 5min, by: setter}")],
            &[
                "id: setter, type: Operator, people: 1, walking_time: 1min",
                &day,
                &crew,
            ],
            "shifts:\n  - {calendar: day, applies_to: [a], work: finish}\n  \
             - {calendar: crew, applies_to: [setter], work: pause}\n",
        )
        .replace(
            "id: a-in, type: Source",
            "id: a-in, type: Source, sequence: [light, heavy]",
        );
        states(&run(&yaml, 1), "a")
    };
    assert_eq!(
        of("07:00")[1..],
        ["1min unattended", "2min setup", "7min off"]
    );
    assert_eq!(
        of("06:05")[1..],
        ["1min unattended", "2min setup", "5min off"]
    );
}

/// The setter walks 1 min and arrives at the instant the station's shift ends. They are there
/// before it ends, so the changeover has begun, and with `finish` it goes on.
#[test]
fn who_arrives_as_the_stations_shift_ends_is_there_in_time() {
    let day = shift("day", "06:00", "06:02", "");
    let yaml = line(
        "12min",
        &[("a", "setup: {per_variant: 5min, by: setter}")],
        &[
            "id: setter, type: Operator, people: 1, walking_time: 1min",
            &day,
        ],
        "shifts:\n  - {calendar: day, applies_to: [a], work: finish}\n",
    )
    .replace(
        "id: a-in, type: Source",
        "id: a-in, type: Source, sequence: [light, heavy]",
    );
    let r = run(&yaml, 1);
    assert_eq!(
        states(&r, "a"),
        ["0s busy", "1min unattended", "2min setup", "7min off"]
    );
    assert_eq!(
        people(&r, "setter")[1..],
        ["1min 0 walking a", "2min 0 busy a", "7min 0 free"]
    );
}

/// At 5 min `a` ends its fifth cycle: the next unit asks for a changeover, and in the same
/// instant the cleaning after five cycles falls due, which needs nobody.
/// People are given out last, when it is known that `a` does not change over yet: the
/// fitter goes there at 7 min only.
#[test]
fn people_go_when_an_instant_is_over() {
    let r = run(
        &line(
            "810s",
            &[
                (
                    "a",
                    "setup: {per_variant: 5min, by: fitters}, stops: [{stop: clean, every: {cycles: 5}, duration: 2min}]",
                ),
            ],
            &[FITTER],
            "",
        )
        .replace(
            "id: a-in, type: Source",
            "id: a-in, type: Source, sequence: [light, light, light, light, light, heavy]",
        ),
        1,
    );
    let sent: Vec<String> = r
        .records
        .iter()
        .filter_map(|record| {
            let Record::Event {
                time,
                message: FlowMessage::PersonGoes { station, .. },
                ..
            } = record
            else {
                return None;
            };
            Some(format!("{time} {}", r.name(*station)))
        })
        .collect();
    assert_eq!(sent, ["7min a"]);
    assert_eq!(
        states(&r, "a"),
        [
            "0s busy",
            "5min down",
            "7min unattended",
            "8min setup",
            "13min busy"
        ]
    );
}

/// A Line that changes over together needs its people at each station. One setter does the
/// 2 min at `one`, then those at `two`, and both start work once `two` is done.
#[test]
fn a_line_changes_over_with_people_at_each_station() {
    let yaml = "format: \"1.0\"\nmodel: {name: test}\nexperiment: {type: terminating, horizon: 30min}\n\
        components:\n\
        \x20 - {id: source, type: Source, sequence: [light, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy, heavy]}\n\
        \x20 - {id: one, type: Machine, cycle_time: 1min}\n\
        \x20 - {id: two, type: Machine, cycle_time: 1min}\n\
        \x20 - {id: sink, type: Sink}\n\
        \x20 - {id: whole, type: Line, stations: [one, two], setup: {per_variant: 2min, by: setter}}\n\
        \x20 - {id: setter, type: Operator, people: 1, walking_time: 1min}\n\
        flow:\n  - [source, one, two, sink]\n";
    let r = run(yaml, 1);
    let (one, two) = (states(&r, "one"), states(&r, "two"));
    // Light 1 leaves `two` at 2 min.
    assert!(
        one.contains(&"2min unattended".to_owned()) && one.contains(&"3min setup".to_owned()),
        "{one:?}"
    );
    assert!(
        two.contains(&"2min unattended".to_owned()) && two.contains(&"6min setup".to_owned()),
        "{two:?}"
    );
    assert!(one.contains(&"8min busy".to_owned()), "{one:?}");
}

/// What the people of a cycle do, in keys.
const HANDLED: &str = "load: {time: 30s, by: fitters}, unload: {time: 15s, by: fitters}";

/// `a` and `b` work 1 min alone, and one person loads them in
/// 30 s and unloads them in 15 s. `b` waits 30 s for its first unit and 15 s at 2 min, while
/// `a` is loaded. From then on they take turns, one unit each in 105 s, and nobody waits.
#[test]
fn one_person_loads_two_machines() {
    let group = "id: fitters, type: Operator, people: 1";
    let r = run(
        &line("10min", &[("a", HANDLED), ("b", HANDLED)], &[group], ""),
        1,
    );
    assert_eq!(states(&r, "a"), ["0s busy"]);
    assert_eq!(
        states(&r, "b"),
        ["0s unattended", "30s busy", "2min unattended", "135s busy"]
    );
    let done = |id: &str| -> Vec<SimTime> { r.arrivals(id).into_iter().map(|d| d.time).collect() };
    assert_eq!(
        done("a-out"),
        [105, 210, 315, 420, 525].map(|s| t(&format!("{s}s")))
    );
    assert_eq!(
        done("b-out"),
        [150, 255, 360, 465, 570].map(|s| t(&format!("{s}s")))
    );
    assert_eq!(
        people(&r, "fitters")[..8],
        [
            "0s 0 busy a",
            "30s 0 busy b",
            "1min 0 free",
            "90s 0 busy a",
            "105s 0 busy a",
            "135s 0 busy b",
            "150s 0 busy b",
            "3min 0 free",
        ]
    );
}

/// Who has just unloaded a machine is there to load it, so walks 10 s only after the time
/// in which it runs alone.
#[test]
fn nobody_walks_to_where_they_are() {
    let group = "id: fitters, type: Operator, people: 1, walking_time: 10s";
    let r = run(&line("4min", &[("a", HANDLED)], &[group], ""), 1);
    assert_eq!(
        people(&r, "fitters"),
        [
            "0s 0 walking a",
            "10s 0 busy a",
            "40s 0 free",
            "100s 0 walking a",
            "110s 0 busy a",
            "125s 0 busy a",
            "155s 0 free",
            "215s 0 walking a",
            "225s 0 busy a",
            "4min 0 busy a",
        ]
    );
    assert_eq!(
        states(&r, "a"),
        [
            "0s unattended",
            "10s busy",
            "100s unattended",
            "110s busy",
            "215s unattended",
            "225s busy"
        ]
    );
}

/// A cycle by hand and a break from 2 to 5 min. With `pause` the second unit is left with
/// 30 s to go; with `finish` it is done first.
#[test]
fn work_by_hand_stands_in_a_break() {
    let group = "id: fitters, type: Operator, people: 1, walking_time: 30s";
    let day = shift(
        "day",
        "06:00",
        "07:00",
        ", breaks: [{from: \"06:02\", to: \"06:05\"}]",
    );
    let of = |work: &str| {
        let shifts =
            format!("shifts:\n  - {{calendar: day, applies_to: [fitters], work: {work}}}\n");
        let machines = [("a", "cycle_by: fitters")];
        let r = run(&line("440s", &machines, &[group, &day], &shifts), 1);
        let done: Vec<String> = r
            .arrivals("a-out")
            .iter()
            .map(|d| d.time.to_string())
            .collect();
        (states(&r, "a"), done)
    };
    let (pause, done) = of("pause");
    assert_eq!(
        pause,
        ["0s unattended", "30s busy", "2min unattended", "330s busy"]
    );
    assert_eq!(done, ["90s", "6min", "7min"]);
    let (finish, done) = of("finish");
    assert_eq!(
        finish,
        ["0s unattended", "30s busy", "150s unattended", "330s busy"]
    );
    assert_eq!(done, ["90s", "150s", "390s"]);
}

/// The machine's own shift ends at 2 min with `finish`: what it does alone goes on until
/// 150 s, and a step that people have begun ends. The next step waits for the next shift.
#[test]
fn a_station_finishes_the_step_it_is_in() {
    let group = "id: fitters, type: Operator, people: 1";
    let day = shift(
        "day",
        "06:00",
        "07:00",
        ", breaks: [{from: \"06:02\", to: \"06:05\"}]",
    );
    let shifts = "shifts:\n  - {calendar: day, applies_to: [a], work: finish}\n";
    let of = |load: &str| {
        let keys =
            format!("load: {{time: {load}, by: fitters}}, unload: {{time: 30s, by: fitters}}");
        let r = run(&line("350s", &[("a", &keys)], &[group, &day], shifts), 1);
        (states(&r, "a"), people(&r, "fitters"))
    };
    let (station, person) = of("90s");
    assert_eq!(station, ["0s busy", "150s off", "5min busy"]);
    assert_eq!(person[..3], ["0s 0 busy a", "90s 0 free", "5min 0 busy a"]);
    let (station, person) = of("130s");
    assert_eq!(station, ["0s busy", "190s off", "5min busy"]);
    assert_eq!(person[..3], ["0s 0 busy a", "130s 0 free", "5min 0 busy a"]);
}

/// A step that ends at the instant its people leave has ended, and the machine goes on
/// alone; the next step waits for them.
#[test]
fn a_step_that_ends_with_the_shift_has_ended() {
    let group = "id: fitters, type: Operator, people: 1";
    let day = shift(
        "day",
        "06:00",
        "07:00",
        ", breaks: [{from: \"06:02\", to: \"06:05\"}]",
    );
    let keys = "load: {time: 2min, by: fitters}, unload: {time: 15s, by: fitters}";
    for (whose, expected) in [
        ("fitters", ["0s busy", "3min unattended", "5min busy"]),
        // Its own shift ends too: it stands, and runs from 5 to 6 min.
        ("a, fitters", ["0s busy", "2min off", "5min busy"]),
    ] {
        let shifts =
            format!("shifts:\n  - {{calendar: day, applies_to: [{whose}], work: pause}}\n");
        let r = run(&line("6min", &[("a", keys)], &[group, &day], &shifts), 1);
        assert_eq!(states(&r, "a")[..3], expected);
    }
}

/// A jam at 2 min, 1 min before the machine is loaded, sends the loader away. At 5 min they
/// are asked anew, and load for the minute that was left.
#[test]
fn a_stop_sends_the_loader_away() {
    let group = "id: fitters, type: Operator, people: 1, walking_time: 10s";
    let keys = "load: {time: 3min, by: fitters}, stops: [{stop: jam, every: {calendar_time: 130s}, \
                duration: 170s}]";
    let r = run(&line("8min", &[("a", keys)], &[group], ""), 1);
    assert_eq!(
        states(&r, "a")[..5],
        [
            "0s unattended",
            "10s busy",
            "130s down",
            "5min unattended",
            "310s busy"
        ]
    );
    // 60 s of loading and 60 s of work after 310 s.
    assert_eq!(
        people(&r, "fitters")[2..5],
        ["130s 0 free", "5min 0 walking a", "310s 0 busy a"]
    );
    assert_eq!(people(&r, "fitters")[5], "370s 0 free");
}

/// `b` keeps the first fitter until 210 s, so the second changes `a` over from 2 min on. As
/// `a` breaks down at 4 min, the second is there and repairs it at once, though the first is
/// free too, and goes on with the changeover without a walk.
#[test]
fn who_is_there_goes_before_the_first_who_is_free() {
    let group = "id: fitters, type: Operator, people: 2, walking_time: 1min";
    let r = run(
        &line(
            "250s",
            &[
                (
                    "a",
                    "mtbf: 4min, mttr: 5s, repair_by: fitters, setup: {per_variant: 5min, by: fitters}",
                ),
                (
                    "b",
                    "stops: [{stop: jam, every: {calendar_time: 50s}, duration: 100s, by: fitters}]",
                ),
            ],
            &[group],
            "",
        )
        .replace(
            "id: a-in, type: Source",
            "id: a-in, type: Source, sequence: [light, heavy]",
        ),
        1,
    );
    assert_eq!(
        states(&r, "a"),
        [
            "0s busy",
            "1min unattended",
            "2min setup",
            "4min down",
            "245s setup"
        ]
    );
    assert_eq!(
        people(&r, "fitters")[2..],
        [
            "50s 0 walking b",
            "1min 1 walking a",
            "110s 0 busy b",
            "2min 1 busy a",
            "210s 0 free",
            "4min 1 busy a",
            "245s 1 busy a",
        ]
    );
}

/// At 5 min person 0 has just unloaded `b` and is needed there again, and `a`, written first,
/// asks too. Person 0 stays, and person 1, who is free, walks to `a`.
#[test]
fn who_is_there_stays_though_another_station_goes_first() {
    let group = "id: hands, type: Operator, people: 2, walking_time: 30s";
    let step = "{time: 1min, by: hands}";
    let r = run(
        &line(
            "7min",
            &[
                ("a", &format!("unload: {step}")),
                ("b", &format!("load: {step}, unload: {step}")),
            ],
            &[group],
            "",
        )
        .replace(
            "id: a, type: Machine, cycle_time: 1min",
            "id: a, type: Machine, cycle_time: 5min",
        )
        .replace(
            "id: b, type: Machine, cycle_time: 1min",
            "id: b, type: Machine, cycle_time: 2min",
        ),
        1,
    );
    assert_eq!(
        people(&r, "hands")[1..],
        [
            "0s 0 walking b",
            "30s 0 busy b",
            "90s 0 free",
            "210s 0 walking b",
            "4min 0 busy b",
            "5min 0 busy b",
            "5min 1 walking a",
            "330s 1 busy a",
            "6min 0 free",
            "390s 1 free",
        ]
    );
}

/// At 190 s person 0 is done at `b` and person 1 at `c`. `a`, written first, and `b` ask: it
/// is person 1, whom `c` no longer needs, who walks to `a`.
#[test]
fn who_is_needed_where_they_are_is_not_sent_elsewhere() {
    let group = "id: hands, type: Operator, people: 2, walking_time: 10s";
    let r = run(
        &line(
            "205s",
            &[
                ("a", &jam("190s", "hands")),
                ("b", "cycle_by: hands"),
                ("c", &jam("1min", "hands").replace("3min", "2min")),
            ],
            &[group],
            "",
        ),
        1,
    );
    let from_190: Vec<String> = people(&r, "hands").split_off(7);
    assert_eq!(
        from_190,
        ["190s 0 busy b", "190s 1 walking a", "200s 1 busy a"]
    );
}

/// At 4 min `x` asks for one of `a`, `w` for one of `b`, and `z` for one of `a`, whose person 0
/// is there. The tasks of a group are settled together, also with another group's in between.
#[test]
fn who_is_there_stays_though_another_group_is_asked_in_between() {
    let r = run(
        &line(
            "7min",
            &[
                ("x", "unload: {time: 1min, by: a}"),
                ("w", "unload: {time: 1min, by: b}"),
                ("z", "cycle_by: a, unload: {time: 1min, by: a}"),
            ],
            &[
                "id: a, type: Operator, people: 2, walking_time: 1min",
                "id: b, type: Operator, people: 1, walking_time: 1min",
            ],
            "",
        )
        .replace(
            "id: x, type: Machine, cycle_time: 1min",
            "id: x, type: Machine, cycle_time: 4min",
        )
        .replace(
            "id: w, type: Machine, cycle_time: 1min",
            "id: w, type: Machine, cycle_time: 4min",
        )
        .replace(
            "id: z, type: Machine, cycle_time: 1min",
            "id: z, type: Machine, cycle_time: 3min",
        ),
        1,
    );
    assert_eq!(states(&r, "z"), ["0s unattended", "1min busy"]);
    let of_a = people(&r, "a");
    for said in ["4min 0 busy z", "4min 1 walking x"] {
        assert!(of_a.contains(&said.to_owned()), "{said}: {of_a:?}");
    }
}

/// Two load `b` until 1 min. Then it needs one of them, and `a`, written first, one too: the
/// first of the two stays, and the other goes, also if nobody walks.
#[test]
fn of_several_who_are_there_the_first_stays() {
    let r = run(
        &line(
            "90s",
            &[
                ("a", &jam("1min", "hands")),
                (
                    "b",
                    "load: {time: 1min, by: {people: 2, of: hands}}, cycle_by: hands",
                ),
            ],
            &["id: hands, type: Operator, people: 2"],
            "",
        ),
        1,
    );
    assert_eq!(
        people(&r, "hands"),
        [
            "0s 0 busy b",
            "0s 1 busy b",
            "1min 0 busy b",
            "1min 1 busy a"
        ]
    );
}

/// Who is still on the way to load `a` as it jams is not there: they walk for the whole
/// minute once more, to clear it.
#[test]
fn who_was_still_on_the_way_is_not_there() {
    let keys = format!(
        "load: {{time: 30s, by: fitters}}, {}",
        jam("30s", "fitters")
    );
    let r = run(&line("290s", &[("a", &keys)], &[FITTER], ""), 1);
    assert_eq!(states(&r, "a"), ["0s unattended", "90s down", "270s busy"]);
}

/// The pause of an Inspection begins at 2 min, as its first unit has been inspected: a unit that
/// may be scrapped leaves at that instant (ADR-0037 §5), one that is still to be unloaded
/// does not.
#[test]
fn the_last_step_of_an_inspection_ends_with_its_shift() {
    let scrapped = |keys: &str| {
        let yaml = line(
            "10min",
            &[("a", "")],
            &[
                "id: hands, type: Operator, people: 1",
                &shift(
                    "day",
                    "06:00",
                    "07:00",
                    ", breaks: [{from: \"06:02\", to: \"06:07\"}]",
                ),
            ],
            "shifts:\n  - {calendar: day, applies_to: [a], work: pause}\n",
        )
        .replace(
            "type: Machine, cycle_time: 1min, ",
            &format!(
                "type: Inspection, inspection_time: 1min, scrap_rate: 100%, \
                 load: {{time: 1min, by: hands}}{keys}"
            ),
        );
        let r = run(&yaml, 1);
        let first = r.records.iter().find_map(|record| match record {
            Record::ItemDisposed { time, .. } => Some(*time),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        });
        first.unwrap()
    };
    assert_eq!(scrapped(""), t("2min"));
    assert_eq!(scrapped(", unload: {time: 15s, by: hands}"), t("435s"));
}

/// A station that waits for people does no work for `lowest_utilization`: `a` waits 8 min
/// for its first loading and has then worked 90 s, less than `b`, so the unit of 12 min goes
/// to `a`.
#[test]
fn waiting_for_people_is_no_work_for_a_rule() {
    let yaml = "format: \"1.0\"\nmodel: {name: test}\n\
        experiment: {type: terminating, horizon: 13min, start: \"2026-03-02T06:00:00+01:00\"}\n\
        components:\n\
        \x20 - {id: source, type: Source, interarrival: 2min}\n\
        \x20 - {id: a, type: Machine, cycle_time: 1min, load: {time: 30s, by: hands}}\n\
        \x20 - {id: b, type: Machine, cycle_time: 1min}\n\
        \x20 - {id: sink, type: Sink}\n\
        \x20 - {id: hands, type: Operator, people: 1}\n\
        \x20 - {id: late, type: ShiftCalendar, pattern: [{shift: late, days: [mon], from: \"06:10\", to: \"08:00\"}]}\n\
        flow:\n  - {from: source, to: [a, b], choose: lowest_utilization}\n  - [a, sink]\n  - [b, sink]\n\
        shifts:\n  - {calendar: late, applies_to: [hands], work: pause}\n";
    let r = run(yaml, 1);
    assert_eq!(
        states(&r, "a"),
        [
            "0s idle",
            "2min unattended",
            "10min busy",
            "690s idle",
            "12min busy"
        ]
    );
}

/// Running time counts while a step goes on, not while it waits for people: 90 s of the
/// first unit, and the jam after 100 s comes 10 s into the loading of the second.
#[test]
fn waiting_for_people_is_no_running_time() {
    let group = "id: fitters, type: Operator, people: 1, walking_time: 30s";
    let keys = "load: {time: 30s, by: fitters}, stops: [{stop: jam, every: {running_time: 100s}, \
                duration: 1h}]";
    let r = run(&line("5min", &[("a", keys)], &[group], ""), 1);
    assert_eq!(
        states(&r, "a"),
        [
            "0s unattended",
            "30s busy",
            "2min unattended",
            "150s busy",
            "160s down"
        ]
    );
}

/// In a Line with a takt of 2 min, `one` is loaded for 30 s and works 1 min, and `two` is
/// worked by hand for 1 min by the same person. Both fit, so units leave every 2 min.
#[test]
fn a_line_keeps_its_takt_with_people() {
    let yaml = "format: \"1.0\"\nmodel: {name: test}\n\
        experiment: {type: terminating, horizon: 15min}\n\
        components:\n\
        \x20 - {id: source, type: Source}\n\
        \x20 - {id: one, type: Machine, cycle_time: 1min, load: {time: 30s, by: hands}}\n\
        \x20 - {id: two, type: Machine, cycle_time: 1min, cycle_by: hands}\n\
        \x20 - {id: sink, type: Sink}\n\
        \x20 - {id: whole, type: Line, stations: [one, two], takt: 2min}\n\
        \x20 - {id: hands, type: Operator, people: 1}\n\
        flow:\n  - [source, one, two, sink]\n";
    let r = run(yaml, 1);
    let left: Vec<SimTime> = r.arrivals("sink").into_iter().map(|d| d.time).collect();
    assert!(left.len() >= 5, "{left:?}");
    for pair in left.windows(2) {
        assert_eq!(pair[1].as_nanos() - pair[0].as_nanos(), 120_000_000_000);
    }
}

/// A heavy part that two people load, of whom one is at `a` until 1 min.
#[test]
fn a_step_can_need_two_people() {
    let group = "id: fitters, type: Operator, people: 2";
    let two = "load: {time: 30s, by: {people: 2, of: fitters}}";
    let r = run(
        &line(
            "80s",
            &[("a", "cycle_by: fitters"), ("b", two)],
            &[group],
            "",
        ),
        1,
    );
    // Of 1 min the older wait goes first, so `a` waits for one of the two until 90 s.
    assert_eq!(states(&r, "b"), ["0s unattended", "1min busy"]);
    assert_eq!(states(&r, "a"), ["0s busy", "1min unattended"]);
}

/// Every type of station takes them; an Inspection says `inspect_by`.
#[test]
fn every_station_takes_work_by_hand() {
    let yaml = "format: \"1.0\"\nmodel: {name: test}\n\
        experiment: {type: terminating, horizon: 330s}\n\
        materials: [{id: panel, unit: parts}, {id: board, unit: parts}, {id: bolt, unit: parts}]\n\
        products: [{id: kit, bom: [{material: board, qty: 1 part}, {material: bolt, qty: 1 part}]}]\n\
        components:\n\
        \x20 - {id: panels, type: Source, material: panel}\n\
        \x20 - {id: bolts, type: Source, material: bolt}\n\
        \x20 - {id: cut, type: Split, takes: panel, gives: [{material: board, qty: 1 part}], cycle_time: 1min, load: {time: 30s, by: hands}}\n\
        \x20 - {id: put, type: Assembly, produces: kit, cycle_time: 1min, unload: {time: 30s, by: hands}}\n\
        \x20 - {id: look, type: Inspection, inspection_time: 1min, inspect_by: hands, load: {time: 30s, by: hands}}\n\
        \x20 - {id: sink, type: Sink}\n\
        \x20 - {id: hands, type: Operator, people: 3}\n\
        flow:\n  - [panels, cut, put, look, sink]\n  - [bolts, put]\n";
    let r = run(yaml, 1);
    check_records(&r);
    assert_eq!(states(&r, "put"), ["0s starved", "90s busy"]);
    assert_eq!(states(&r, "look"), ["0s starved", "3min busy"]);
    assert_eq!(r.arrivals("sink")[0].time, t("270s"));
}

/// The mean time of a unit is that of loading, work and unloading together, 105 s here, and
/// an ideal time may be as long, also one of a variant: 165 s for a cycle of 2 min.
#[test]
fn an_ideal_time_may_be_as_long_as_all_steps() {
    let station = |keys: &str| {
        format!(
            "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
             components:\n\
             \x20 - {{id: source, type: Source, sequence: [light, heavy]}}\n\
             \x20 - {{id: a, load: {{time: 30s, by: hands}}, unload: {{time: 15s, by: hands}}, {keys}}}\n\
             \x20 - {{id: sink, type: Sink}}\n\
             \x20 - {{id: hands, type: Operator, people: 1}}\n\
             flow:\n  - [source, a, sink]\n"
        )
    };
    for (keys, longest) in [
        ("type: Machine, cycle_time: 1min, ideal_cycle_time: ", 105),
        (
            "type: Inspection, inspection_time: 1min, ideal_inspection_time: ",
            105,
        ),
        (
            "type: Machine, cycle_time: 1min, cycle_time_by_variant: {heavy: 2min}, \
             ideal_cycle_time_by_variant: {heavy: ",
            165,
        ),
        (
            "type: Inspection, inspection_time: 1min, inspection_time_by_variant: {heavy: 2min}, \
             ideal_inspection_time_by_variant: {heavy: ",
            165,
        ),
    ] {
        let close = if keys.contains(": {heavy: 2min}") {
            "}"
        } else {
            ""
        };
        let with = |seconds: u32| try_load(&station(&format!("{keys}{seconds}s{close}")));
        assert!(
            with(longest).is_ok(),
            "{keys}{longest}s: {:?}",
            with(longest).err()
        );
        assert!(with(longest + 1).is_err(), "{keys}{}s", longest + 1);
    }
}

/// The mean time of a unit includes a loading, and an unloading, that comes alone.
#[test]
fn an_ideal_time_includes_either_step_alone() {
    for step in ["load", "unload"] {
        let with = |seconds: u32| {
            let keys = format!("{step}: {{time: 30s, by: fitters}}, ideal_cycle_time: {seconds}s");
            try_load(&line("1h", &[("a", &keys)], &[FITTER], ""))
        };
        assert!(with(90).is_ok(), "{step}: {:?}", with(90).err());
        assert!(with(91).is_err(), "{step}");
    }
}

/// The mean time of a variant includes loading as that of the others does: light 90 s and
/// heavy 110 s, so `shortest_processing_time` takes the light unit first.
#[test]
fn a_rule_that_compares_times_counts_loading_for_every_variant() {
    let yaml = "format: \"1.0\"\nmodel: {name: test}\n\
        experiment: {type: terminating, horizon: 1h}\n\
        components:\n\
        \x20 - {id: heavies, type: Source, variants: {heavy: 100%}}\n\
        \x20 - {id: lights, type: Source, variants: {light: 100%}}\n\
        \x20 - {id: a, type: Machine, cycle_time: 1min, cycle_time_by_variant: {heavy: 80s}, load: {time: 30s, by: hands}}\n\
        \x20 - {id: sink, type: Sink}\n\
        \x20 - {id: hands, type: Operator, people: 1}\n\
        flow:\n  - {from: [heavies, lights], to: a}\n  - [a, sink]\n\
        control:\n  dispatch: {a: shortest_processing_time}\n";
    let r = run(yaml, 1);
    let lights = r.id("lights");
    let mut chosen_over = 0;
    for (_, _, record) in r.dispatches() {
        for c in &record.candidates {
            let mean = if c.from == lights { "90s" } else { "110s" };
            assert_eq!(c.key, t(mean).as_nanos(), "{record:?}");
        }
        if record.candidates.len() == 2 {
            assert_eq!(record.candidates[0].from, lights, "{record:?}");
            chosen_over += 1;
        }
    }
    assert!(chosen_over > 20, "{chosen_over}");
}

/// The time an error offers for a variant without one fits its ideal time: 80 s is less than
/// 1 min and 30 s of loading, so 1 min is offered.
#[test]
fn the_time_offered_for_a_variant_counts_loading() {
    let offered = |load: &str| {
        let yaml = line("1h", &[("a", "")], &[FITTER], "")
            .replace("type: Source", "type: Source, sequence: [light, heavy]")
            .replace(
                "cycle_time: 1min, ",
                &format!(
                    "cycle_time_by_variant: {{light: 1min}}, ideal_cycle_time_by_variant: {{heavy: 80s}}{load}"
                ),
            );
        let errors = try_load(&yaml).unwrap_err();
        errors.first().kind().example().unwrap()
    };
    let e = offered(", load: {time: 30s, by: fitters}");
    assert!(e.contains(r#""heavy":"1min""#), "{e}");
    let e = offered("");
    assert!(e.contains(r#""heavy":"80s""#), "{e}");
}

/// A model whose only drawn time is that of loading draws random numbers, and so do its
/// Inspection's.
#[test]
fn a_time_of_people_alone_makes_a_model_random() {
    for (station, step) in [
        ("type: Machine, cycle_time: 1min", "load"),
        ("type: Machine, cycle_time: 1min", "unload"),
        ("type: Inspection, inspection_time: 1min", "load"),
        ("type: Inspection, inspection_time: 1min", "unload"),
    ] {
        let of = |time: &str| {
            let yaml = line(
                "1h",
                &[("a", "")],
                &["id: hands, type: Operator, people: 1"],
                "",
            )
            .replace(
                "type: Machine, cycle_time: 1min, ",
                &format!("{station}, {step}: {{time: {time}, by: hands}}"),
            );
            let model = try_load(&yaml).unwrap();
            let draws = standard().unwrap().draws_random(model.document());
            let left = |seed| {
                let arrivals = run(&yaml, seed).arrivals("a-out");
                arrivals.into_iter().map(|d| d.time).collect::<Vec<_>>()
            };
            (draws, left(1) == left(2))
        };
        assert_eq!(of("30s"), (false, true), "{station}, {step}");
        assert_eq!(
            of("{dist: exponential, mean: 30s}"),
            (true, false),
            "{station}, {step}"
        );
    }
}

/// While the station waits for people, no unit is in work there, though one is in it.
#[test]
fn a_unit_that_waits_for_people_is_not_in_work() {
    let keys = "unload: {time: 15s, by: fitters}";
    let r = run(
        &line(
            "2min",
            &[("a", keys)],
            &[&FITTER.replace("1min", "10s")],
            "",
        ),
        1,
    );
    let said: Vec<String> = r
        .machine_notes("a")
        .into_iter()
        .map(|(time, note)| format!("{time} {} {}", note.state.as_str(), note.units_in_cycle))
        .collect();
    assert!(said.contains(&"1min unattended 0".to_owned()), "{said:?}");
    assert!(said.contains(&"70s busy 1".to_owned()), "{said:?}");
}

/// The states of a group and of a station, and the keys refused where they mean nothing.
#[test]
fn what_is_refused_says_what_to_do() {
    let machine = |keys: &str| line("1h", &[("a", keys)], &[FITTER], "");
    for (yaml, path, said) in [
        (
            machine("repair_by: fitters"),
            "components[1]",
            "beside `mtbf` and `mttr`",
        ),
        (
            machine(&format!("{}, repair_by: fitters", jam("10min", "fitters"))),
            "components[1]",
            "a `by` of its own",
        ),
        (
            machine("mtbf: 1h, mttr: 1min, repair_by: a-in"),
            "components[1].repair_by",
            "the id of an Operator",
        ),
        (
            machine("mtbf: 1h, mttr: 1min, repair_by: {people: 2, of: fitters}"),
            "components[1].repair_by.people",
            "at most as many as its groups have together, which is 1",
        ),
        (
            machine("mtbf: 1h, mttr: 1min, repair_by: {people: 0, of: fitters}"),
            "components[1].repair_by.people",
            "from 1 to 1000 people",
        ),
        (
            machine("load: {time: 10s, by: fitters}, capacity: 2 parts"),
            "components[1].capacity",
            "write as many stations",
        ),
        (
            machine("cycle_by: a-out"),
            "components[1].cycle_by",
            "the id of an Operator",
        ),
        (
            machine("unload: {time: 0s, by: fitters}"),
            "components[1].unload.time",
            "longer than 0s",
        ),
    ] {
        let errors = try_load(&yaml).unwrap_err();
        let found: Vec<_> = errors
            .iter()
            .map(|e| (e.path().to_string(), e.kind().allowed().unwrap_or_default()))
            .collect();
        assert_eq!(found.len(), 1, "{errors}");
        assert_eq!(found[0].0, path, "{errors}");
        assert!(found[0].1.contains(said), "{errors}");
    }
}

/// One person after another as they are now, by group and number: what they do and where.
type Now = BTreeMap<(usize, u16), (PersonState, Option<usize>)>;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Whatever the machines, groups and shifts: a stop that needs people runs exactly while
    /// as many as it needs are there; nobody starts a task out of their shift; and nobody
    /// who could do a waiting task alone is free.
    #[test]
    fn people_are_where_the_work_is(
        machines in prop::collection::vec((60_u64..900, 1_u64..300, 1_u16..3, 0_usize..3), 1..5),
        sizes in (2_u16..4, 1_u16..3),
        walk in 0_u64..90,
        (pause, breaks, station_too) in any::<(bool, bool, bool)>(),
        seed in 0_u64..1000,
    ) {
        let groups = ["first", "second", "[second, first]"];
        let mut entries = Vec::new();
        let mut needs = BTreeMap::new();
        for (i, (every, lasts, people, by)) in machines.iter().enumerate() {
            let people = if *by == 1 { 1 } else { *people };
            entries.push((
                format!("m{i}"),
                format!(
                    "stops: [{{stop: jam, every: {{calendar_time: {{dist: exponential, mean: {every}s}}}}, \
                     duration: {{dist: exponential, mean: {lasts}s}}, by: {{people: {people}, of: {}}}}}]",
                    groups[*by]
                ),
            ));
            needs.insert(format!("m{i}"), (people, *by));
        }
        let entries: Vec<(&str, &str)> = entries.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let day = shift("day", "06:00", "08:00", if breaks { ", breaks: [{from: \"06:30\", to: \"06:45\"}]" } else { "" });
        let first = format!("id: first, type: Operator, people: {}, walking_time: {walk}s", sizes.0);
        let second = format!("id: second, type: Operator, people: {}", sizes.1);
        let work = if pause { "pause" } else { "finish" };
        let shifts = format!("shifts:\n  - {{calendar: day, applies_to: [first], work: {work}}}\n");
        let of_station = format!("  - {{calendar: late, applies_to: [m0], work: {work}, repairs: pause, failures: pause}}\n");
        let shifts = if station_too { shifts + &of_station } else { shifts };
        let late = shift("late", "06:20", "09:00", "");
        let mut others = vec![first.as_str(), second.as_str(), day.as_str()];
        if station_too {
            others.push(&late);
        }
        let r = run(&line("150min", &entries, &others, &shifts), seed);
        check_records(&r);
        let mut now: Now = BTreeMap::new();
        let mut states: BTreeMap<usize, MachineState> = BTreeMap::new();
        let ids = [r.id("first").index(), r.id("second").index()];
        let settled = |now: &Now, states: &BTreeMap<usize, MachineState>| -> Result<(), TestCaseError> {
            for (name, (people, by)) in &needs {
                let station = r.id(name).index();
                let there = now
                    .values()
                    .filter(|(state, at)| *state == PersonState::Busy && *at == Some(station))
                    .count();
                let coming = now.values().filter(|(_, at)| *at == Some(station)).count();
                match states.get(&station) {
                    Some(MachineState::Down) => prop_assert_eq!(there, usize::from(*people)),
                    Some(MachineState::Unattended) => {
                        prop_assert!(there < usize::from(*people));
                        prop_assert!(coming == 0 || coming == usize::from(*people));
                        if coming == 0 && *people == 1 && needs.values().all(|(p, _)| *p == 1) {
                            let can = |group: &usize| match by {
                                0 => *group == ids[0],
                                1 => *group == ids[1],
                                _ => true,
                            };
                            prop_assert!(!now.iter().any(|((g, _), (s, _))| can(g) && *s == PersonState::Free));
                        }
                    }
                    Some(MachineState::Off) => prop_assert_eq!(coming, 0),
                    _ => prop_assert_eq!(coming, 0),
                }
            }
            Ok(())
        };
        let mut last = SimTime::START;
        for record in &r.records {
            let Record::Note { time, by, message } = record else {
                continue;
            };
            if *time != last {
                settled(&now, &states)?;
                last = *time;
            }
            if let FlowMessage::MachineState(note) = message {
                states.insert(by.index(), note.state);
            } else if let FlowMessage::PersonState(note) = message {
                let at = note.at.map(|(station, _)| station.index());
                let before = now.insert((by.index(), note.person), (note.state, at));
                if note.state == PersonState::Walking {
                    prop_assert_eq!(before.map(|(state, _)| state), Some(PersonState::Free));
                }
            }
        }
        prop_assert!(last <= t("150min"));
    }

    /// Whatever stops, breaks and people do: a cycle takes its whole time in the state
    /// `busy`, and a step that people do goes on only while they are there. With enough
    /// people it is as if the steps were one cycle.
    #[test]
    fn a_cycle_takes_its_time_once(
        machines in prop::collection::vec((0_u64..90, 0_u64..60, any::<bool>(), 60_u64..900), 1..4),
        (people, walk) in (1_u16..3, 0_u64..40),
        (pause, station_too, setup_by) in any::<(bool, bool, bool)>(),
        seed in 0_u64..1000,
    ) {
        let handling = |key: &str, time: u64| match time {
            0 => String::new(),
            time => format!("{key}: {{time: {{dist: exponential, mean: {time}s}}, by: hands}}, "),
        };
        let entries: Vec<(String, String)> = machines
            .iter()
            .enumerate()
            .map(|(i, (load, unload, by_hand, every))| {
                let keys = format!(
                    "{}{}{}stops: [{{stop: jam, every: {{running_time: {{dist: exponential, mean: {every}s}}}}, \
                     duration: 40s{}}}]",
                    handling("load", *load),
                    handling("unload", *unload),
                    if *by_hand { "cycle_by: hands, " } else { "" },
                    if setup_by { ", by: hands" } else { "" },
                );
                (format!("m{i}"), keys)
            })
            .collect();
        let entries: Vec<(&str, &str)> = entries.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let day = shift("day", "06:00", "08:00", ", breaks: [{from: \"06:30\", to: \"06:45\"}]");
        let hands = format!("id: hands, type: Operator, people: {people}, walking_time: {walk}s");
        let work = if pause { "pause" } else { "finish" };
        let repairs = if walk % 2 == 0 { "pause" } else { "continue" };
        let (whose, repairs) = if station_too {
            ("hands, m0", format!(", repairs: {repairs}"))
        } else {
            ("hands", String::new())
        };
        let shifts = format!("shifts:\n  - {{calendar: day, applies_to: [{whose}], work: {work}{repairs}}}\n");
        let r = run(&line("150min", &entries, &[&hands, &day], &shifts), seed);
        check_records(&r);
        for (i, (load, unload, by_hand, _)) in machines.iter().enumerate() {
            let station = r.id(&format!("m{i}"));
            let all_by_hand = *by_hand && *load > 0 && *unload > 0;
            let mut now = (SimTime::START, MachineState::Starved);
            let (mut busy, mut takes) = (0, None);
            let mut there = BTreeSet::new();
            let mut last = SimTime::START;
            for record in &r.records {
                let (Record::Note { time, .. } | Record::Event { time, .. }) = record else {
                    continue;
                };
                if *time != last && all_by_hand {
                    let people = usize::from(now.1 == MachineState::Busy);
                    let counts = matches!(now.1, MachineState::Busy | MachineState::Unattended);
                    prop_assert!(!counts || there.len() == people, "{time}: {:?} at {:?}", there, now.1);
                }
                last = *time;
                let open = if now.1 == MachineState::Busy { time.as_nanos() - now.0.as_nanos() } else { 0 };
                if let Record::Event { target, message: FlowMessage::CycleDone { .. }, .. } = record
                    && *target == station
                {
                    prop_assert_eq!(Some(busy + open), takes);
                }
                let Record::Note { by, message, .. } = record else {
                    continue;
                };
                if let FlowMessage::PersonState(note) = message {
                    let here = note.at.is_some_and(|(at, _)| at == station);
                    let person = (by.index(), note.person);
                    if here && note.state == PersonState::Busy {
                        there.insert(person);
                    } else {
                        there.remove(&person);
                    }
                } else if *by == station
                    && let FlowMessage::MachineState(note) = message
                {
                    busy += open;
                    now = (*time, note.state);
                } else if *by == station
                    && let FlowMessage::CycleStarted { work, .. } = message
                {
                    // One that goes on from the unit before is `busy` without a new note.
                    busy = 0;
                    now.0 = *time;
                    takes = work.map(SimDuration::as_nanos);
                }
            }
        }
    }

    /// With people for everybody and no walk, the steps are one cycle.
    #[test]
    fn with_enough_people_the_steps_are_one_cycle(load in 1_u64..90, unload in 1_u64..60, by_hand: bool) {
        let by = if by_hand { ", cycle_by: hands" } else { "" };
        let keys = format!("load: {{time: {load}s, by: hands}}, unload: {{time: {unload}s, by: hands}}{by}");
        let yaml = line("1h", &[("a", &keys)], &["id: hands, type: Operator, people: 1"], "");
        let whole = line("1h", &[("a", "capacity: 1 part")], &[], "")
            .replace("cycle_time: 1min", &format!("cycle_time: {}s", 60 + load + unload));
        prop_assert_eq!(run(&yaml, 1).arrivals("a-out"), run(&whole, 1).arrivals("a-out"));
    }
}
