//! People who end stops, repair and change over (ADR-0068), each case worked out by hand
//! from constant times and read back from the trace.

mod support;

use std::collections::BTreeMap;

use proptest::prelude::*;
use support::{Run, check_records, run, t, try_load};
use taktsim_components::{FlowMessage, MachineState, PersonState};
use taktsim_trace::Record;
use taktsim_units::SimTime;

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

/// What each person of `group` does from when on, as `time number state station`; what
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

/// The case of ADR-0068: `a` jams at 10 min, `b` at 11, and the fitter who shares them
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
}
