//! Exceptions on single dates (ADR-0074), each case worked out by hand and read back from
//! the trace: the hours of a shift, and how many people of a group are there.

mod support;

use std::collections::BTreeMap;

use proptest::prelude::*;
use support::{Run, check_records, load, run, try_load};
use taktsim_components::{FlowMessage, MachineState, PersonState};
use taktsim_core::RunOutcome;
use taktsim_trace::Record;
use taktsim_units::SimTime;

const WEEKDAYS: &str = "days: [mon, tue, wed, thu, fri]";

/// Hours from the start, to the minute below: `30`, `7.5`.
fn hours(time: SimTime) -> f64 {
    let minutes = time.as_nanos() / 60_000_000_000;
    f64::from(u32::try_from(minutes).unwrap_or(u32::MAX)) / 60.0
}

/// The entries of `exceptions`, each on a line of its own.
fn list(entries: &[impl AsRef<str>]) -> String {
    let lines = entries.iter().map(AsRef::as_ref);
    let lines: Vec<&str> = lines.collect();
    format!("  - {{{}}}\n", lines.join("}\n  - {"))
}

/// A calendar `cal` that nothing follows, from `start` over `horizon` with one offset
/// change or none.
fn model(experiment: &str, pattern: &str, exceptions: &[&str]) -> String {
    let exceptions = list(exceptions);
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, \
         {experiment}}}\ncomponents:\n  - {{id: cal, type: ShiftCalendar, {pattern}}}\n  \
         - {{id: source, type: Source, interarrival: 1d}}\n  - {{id: sink, type: Sink}}\n\
         flow: [[source, sink]]\nexceptions:\n{exceptions}"
    )
}

/// What `cal` is from when on, in hours after the start, with the place of its shift in
/// the pattern; the last of each instant.
fn calendar(yaml: &str) -> Vec<String> {
    let r = run(yaml, 1);
    let id = r.id("cal");
    let mut notes: Vec<(SimTime, String)> = Vec::new();
    for record in &r.records {
        let Record::Note {
            time,
            by,
            message: FlowMessage::CalendarState(note),
        } = record
        else {
            continue;
        };
        if *by == id {
            notes.pop_if(|(at, _)| at == time);
            let shift = note.shift().map_or(String::new(), |s| s.entry.to_string());
            notes.push((*time, format!("{} {shift}", note.state().as_str())));
        }
    }
    notes
        .into_iter()
        .map(|(time, what)| format!("{} {}", hours(time), what.trim_end()))
        .collect()
}

/// Two shifts on weekdays, the early one with two breaks, and a holiday on Thursday.
fn two_shifts() -> String {
    format!(
        "holidays: [\"2026-03-05\"], pattern: [{{shift: early, {WEEKDAYS}, from: \"06:00\", \
         to: \"14:00\", breaks: [{{from: \"09:00\", to: \"09:15\"}}, {{from: \"12:00\", to: \
         \"12:30\"}}]}}, {{shift: late, {WEEKDAYS}, from: \"14:00\", to: \"22:00\"}}]"
    )
}

/// The day from midnight to midnight, `date` of March 2026.
fn day(date: u32, exceptions: &[&str]) -> Vec<String> {
    let experiment = format!("start: \"2026-03-{date:02}T00:00:00+01:00\", horizon: 1d");
    calendar(&model(&experiment, &two_shifts(), exceptions))
}

/// Friday 6 March 2026 as usual, and "closed from 12:00": the early shift ends at 12:00, so
/// it has no second break, and the late one does not take place.
#[test]
fn closed_from_noon() {
    assert_eq!(
        day(6, &["date: \"2026-03-13\", calendar: cal, closed: true"]),
        [
            "0 off",
            "6 working 0",
            "9 break 0",
            "9.25 working 0",
            "12 break 0",
            "12.5 working 0",
            "14 working 1",
            "22 off"
        ]
    );
    let noon = [
        "date: \"2026-03-06\", calendar: cal, shift: early, to: \"12:00\"",
        "date: \"2026-03-06\", calendar: cal, shift: late, closed: true",
    ];
    assert_eq!(
        day(6, &noon),
        [
            "0 off",
            "6 working 0",
            "9 break 0",
            "9.25 working 0",
            "12 off"
        ]
    );
}

/// The early shift begins within its first break, which is cut to what is left of it, and
/// the late one ends after midnight.
#[test]
fn a_shift_begins_later_and_one_ends_later() {
    assert_eq!(
        day(
            6,
            &[
                "date: \"2026-03-06\", calendar: cal, shift: early, from: \"09:05\"",
                "date: \"2026-03-05\", calendar: cal, shift: late, extra: true, to: \"01:30\"",
            ]
        ),
        [
            "0 working 1",
            "1.5 off",
            // Five minutes after nine, to a quarter past: 9.0833 to 9.25 h.
            "9.083333333333334 break 0",
            "9.25 working 0",
            "12 break 0",
            "12.5 working 0",
            "14 working 1",
            "22 off"
        ]
    );
}

/// Breaks that are written are all of them, and an empty list is none.
#[test]
fn other_breaks_replace_the_usual() {
    let breaks = |list: &str| {
        format!("date: \"2026-03-06\", calendar: cal, shift: early, to: \"13:00\", breaks: {list}")
    };
    let late = "date: \"2026-03-06\", calendar: cal, shift: late, closed: true";
    assert_eq!(
        day(6, &[&breaks("[{from: \"10:00\", to: \"11:00\"}]"), late]),
        [
            "0 off",
            "6 working 0",
            "10 break 0",
            "11 working 0",
            "13 off"
        ]
    );
    assert_eq!(
        day(6, &[&breaks("[]"), late]),
        ["0 off", "6 working 0", "13 off"]
    );
}

/// An extra shift on a Saturday and on a holiday, and a whole date closed.
#[test]
fn extra_shifts_and_a_closed_date() {
    assert_eq!(
        day(
            7,
            &["date: \"2026-03-07\", calendar: cal, shift: early, extra: true, breaks: []"]
        ),
        ["0 off", "6 working 0", "14 off"]
    );
    assert_eq!(
        day(
            5,
            &[
                "date: \"2026-03-05\", calendar: cal, shift: late, extra: true, from: \
                 \"15:00\", to: \"18:00\""
            ]
        ),
        ["0 off", "15 working 1", "18 off"]
    );
    assert_eq!(
        day(6, &["date: \"2026-03-06\", calendar: cal, closed: true"]),
        ["0 off"]
    );
}

/// The night shift of Friday, 22:00 to 06:00, belongs to Friday also where it begins after
/// midnight or ends before it.
#[test]
fn a_night_shift_belongs_to_the_date_it_usually_starts_on() {
    let friday = |keys: &str| {
        calendar(&model(
            "start: \"2026-03-06T12:00:00+01:00\", horizon: 1d",
            "pattern: [{shift: night, days: [fri], from: \"22:00\", to: \"06:00\"}]",
            &[&format!(
                "date: \"2026-03-06\", calendar: cal, shift: night, {keys}"
            )],
        ))
    };
    assert_eq!(
        friday("from: \"01:00\""),
        ["0 off", "13 working 0", "18 off"]
    );
    assert_eq!(
        friday("from: \"20:00\", to: \"23:30\""),
        ["0 off", "8 working 0", "11.5 off"]
    );
    assert_eq!(
        friday("from: \"00:30\", to: \"07:00\", breaks: [{from: \"02:00\", to: \"02:30\"}]"),
        [
            "0 off",
            "12.5 working 0",
            "14 break 0",
            "14.5 working 0",
            "19 off"
        ]
    );
}

/// Friday's night shift moved as far as it goes: it begins on Saturday at 05:00 and ends on
/// Sunday at 04:00, two dates after its own. A run that starts on Sunday is still in it.
#[test]
fn a_shift_can_end_two_dates_after_its_own() {
    let from = |start: &str| {
        calendar(&model(
            &format!("start: \"{start}:00+01:00\", horizon: 2d"),
            "pattern: [{shift: night, days: [fri], from: \"22:00\", to: \"06:00\"}]",
            &["date: \"2026-03-06\", calendar: cal, shift: night, from: \"05:00\", to: \"04:00\""],
        ))
    };
    assert_eq!(
        from("2026-03-06T12:00"),
        ["0 off", "17 working 0", "40 off"]
    );
    assert_eq!(from("2026-03-08T00:00"), ["0 working 0", "4 off"]);
}

/// Europe's spring change, Sunday 29 March 2026: the clock skips from 02:00 to 03:00. From
/// Saturday 12:00 (+01:00), 01:00 is 13 h away, the change 14 h and 06:00 17 h. A shift that
/// would begin in the skipped hour begins at the change, as the pattern's would
/// (ADR-0037 §3).
#[test]
fn an_exception_on_the_night_the_clock_changes() {
    let night = |keys: &str| {
        calendar(&model(
            "start: \"2026-03-28T12:00:00+01:00\", offset_changes: \
             [\"2026-03-29T03:00:00+02:00\"], horizon: 1d",
            "pattern: [{shift: night, days: [sat], from: \"22:00\", to: \"06:00\"}]",
            &[&format!(
                "date: \"2026-03-28\", calendar: cal, shift: night, {keys}"
            )],
        ))
    };
    assert_eq!(
        night("from: \"01:00\", to: \"03:30\""),
        ["0 off", "13 working 0", "14.5 off"]
    );
    assert_eq!(
        night("from: \"02:30\""),
        ["0 off", "14 working 0", "17 off"]
    );
}

/// What the machine `name` is from when on, in hours after the start.
fn machine_states(r: &Run, name: &str) -> Vec<(f64, MachineState)> {
    let mut states: Vec<(SimTime, MachineState)> = Vec::new();
    for (time, note) in r.machine_notes(name) {
        states.pop_if(|(at, _)| *at == time);
        if states.last().is_none_or(|(_, last)| *last != note.state) {
            states.push((time, note.state));
        }
    }
    states
        .into_iter()
        .map(|(time, state)| (hours(time), state))
        .collect()
}

/// A machine follows the calendar with its exceptions: always with work, under `work:
/// pause` it is busy all through working time. A planned stop keeps its usual window, and
/// takes place only if that begins within the shift's other hours.
#[test]
fn a_station_is_off_as_the_calendar_says() {
    let busy = |exceptions: &str| -> f64 {
        let yaml = format!(
            "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, start: \
             \"2026-03-06T00:00:00+01:00\", horizon: 1d}}\ncomponents:\n  - {{id: cal, type: \
             ShiftCalendar, pattern: [{{shift: day, days: [fri], from: \"06:00\", to: \
             \"16:00\", planned_stops: [{{stop: meeting, window: {{from: \"13:00\", to: \
             \"14:00\"}}, duration: 30min, counts_as: loss}}]}}]}}\n  - {{id: source, type: \
             Source}}\n  - {{id: m, type: Machine, cycle_time: 1min}}\n  - {{id: sink, type: \
             Sink}}\nflow: [[source, m, sink]]\nshifts: [{{calendar: cal, applies_to: [m], \
             work: pause}}]\n{exceptions}"
        );
        let states = machine_states(&run(&yaml, 1), "m");
        let ends = states.iter().skip(1).map(|(from, _)| *from);
        states
            .iter()
            .zip(ends)
            .filter(|((_, state), _)| *state == MachineState::Busy)
            .map(|((from, _), to)| to - from)
            .sum()
    };
    let one = |keys: &str| {
        busy(&format!(
            "exceptions: [{{date: \"2026-03-06\", calendar: cal, shift: day, {keys}}}]\n"
        ))
    };
    // Ten hours less half an hour of the meeting.
    for (found, hours) in [
        (busy(""), 9.5),
        (one("to: \"12:00\""), 6.0),
        (one("from: \"13:30\""), 2.5),
        (one("from: \"12:30\""), 3.0),
        (one("closed: true"), 0.0),
    ] {
        assert!((found - hours).abs() < 1e-9, "{found} h, not {hours}");
    }
}

/// `a` and `b`, machines that always have work, each with one stop, `fitters` of `people`,
/// and two touching shifts on each day that the group follows if `work` says how.
fn fitters(people: u16, work: Option<&str>, stops: [&str; 2], exceptions: &[String]) -> String {
    let shifts = work.map_or(String::new(), |work| {
        format!("shifts: [{{calendar: two, applies_to: [fitters], work: {work}}}]\n")
    });
    let exceptions = list(exceptions);
    let days = "days: [mon, tue, wed, thu, fri, sat, sun]";
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, start: \
         \"2026-03-02T06:00:00+01:00\", horizon: 3d}}\ncomponents:\n  - {{id: fitters, type: \
         Operator, people: {people}}}\n  - {{id: two, type: ShiftCalendar, pattern: [{{shift: \
         early, {days}, from: \"06:00\", to: \"14:00\"}}, {{shift: late, {days}, from: \
         \"14:00\", to: \"22:00\"}}]}}\n  - {{id: as, type: Source}}\n  - {{id: a, type: \
         Machine, cycle_time: 1min, stops: [{{stop: jam, by: fitters, {}}}]}}\n  - {{id: ak, \
         type: Sink}}\n  - {{id: bs, type: Source}}\n  - {{id: b, type: Machine, cycle_time: \
         1min, stops: [{{stop: jam, by: fitters, {}}}]}}\n  - {{id: bk, type: Sink}}\nflow: \
         [[as, a, ak], [bs, b, bk]]\n{shifts}exceptions:\n{exceptions}",
        stops[0], stops[1]
    )
}

/// A stop that does not fall due in the run.
const NEVER: &str = "every: {calendar_time: 200h}, duration: 1min";

fn missing(date: u32, shift: &str, people: u16) -> String {
    let shift = if shift.is_empty() {
        String::new()
    } else {
        format!(", shift: {shift}")
    };
    format!("date: \"2026-03-{date:02}\", group: fitters{shift}, missing: {people}")
}

/// What each person does from when on, in hours after the start, as `time number state`.
fn people(r: &Run) -> Vec<String> {
    let id = r.id("fitters");
    let mut notes: Vec<(SimTime, u16, PersonState)> = Vec::new();
    for record in &r.records {
        if let Record::Note {
            time,
            by,
            message: FlowMessage::PersonState(note),
        } = record
            && *by == id
        {
            notes.retain(|(at, person, _)| (at, person) != (time, &note.person));
            notes.push((*time, note.person, note.state));
        }
    }
    notes.sort_by_key(|(at, person, _)| (*at, *person));
    notes
        .into_iter()
        .map(|(time, person, state)| format!("{} {person} {}", hours(time), state.as_str()))
        .collect()
}

/// Three people: one is missing in Monday's early shift and two on the whole of Tuesday.
/// Outside working time everybody is off. The run starts on Monday at 06:00, and a day is
/// 24 h: Monday's shifts change at 8 h and end at 16 h, Tuesday's begin at 24 h; the run ends
/// as Thursday's begin.
#[test]
fn people_are_missing_from_a_shift_to_the_next() {
    let yaml = fitters(
        3,
        Some("finish"),
        [NEVER, NEVER],
        &[missing(2, "early", 1), missing(3, "", 2)],
    );
    assert_eq!(
        people(&run(&yaml, 1)),
        [
            "0 0 free",
            "0 1 free",
            "0 2 missing",
            "8 2 free",
            "16 0 off",
            "16 1 off",
            "16 2 off",
            "24 0 free",
            "24 1 missing",
            "24 2 missing",
            "40 0 off",
            "40 1 off",
            "40 2 off",
            "48 0 free",
            "48 1 free",
            "48 2 free",
            "64 0 off",
            "64 1 off",
            "64 2 off",
            "72 0 free",
            "72 1 free",
            "72 2 free",
        ]
    );
}

/// The run ends at 72 h, just as Thursday's early shift begins. Who is missing only until then
/// is back at that instant.
#[test]
fn a_run_can_end_as_a_shift_begins() {
    let last = |exceptions: &[String]| {
        let yaml = fitters(1, Some("finish"), [NEVER, NEVER], exceptions);
        people(&run(&yaml, 1)).split_off(4)
    };
    assert_eq!(
        last(&[missing(4, "", 1)]),
        ["48 0 missing", "64 0 off", "72 0 free"]
    );
    assert_eq!(
        last(&[missing(4, "", 1), missing(5, "early", 1)]),
        ["48 0 missing", "64 0 off", "72 0 missing"]
    );
}

/// Shifts on Mondays only, and an extra one on Tuesday, in which one of two is missing: from
/// 24 h to 32 h. Nobody can be missing in a shift of that date which does not take place.
#[test]
fn people_are_missing_in_an_extra_shift() {
    let yaml = |shift: &str| {
        let extra = "date: \"2026-03-03\", calendar: two, shift: early, extra: true".to_owned();
        let yaml = fitters(
            2,
            Some("finish"),
            [NEVER, NEVER],
            &[extra, missing(3, shift, 1)],
        );
        yaml.replace("[mon, tue, wed, thu, fri, sat, sun]", "[mon]")
    };
    for shift in ["early", ""] {
        assert_eq!(
            people(&run(&yaml(shift), 1)),
            [
                "0 0 free",
                "0 1 free",
                "16 0 off",
                "16 1 off",
                "24 0 free",
                "24 1 missing",
                "32 0 off",
                "32 1 off",
            ]
        );
    }
    assert!(try_load(&yaml("late")).is_err());
}

/// Without a calendar a date is from midnight to midnight, 18 h to 42 h for Tuesday; of two
/// dates in a row with as many missing nothing is noted in between.
#[test]
fn without_a_calendar_people_are_missing_from_midnight_to_midnight() {
    let yaml = |exceptions: &[String]| fitters(1, None, [NEVER, NEVER], exceptions);
    assert_eq!(
        people(&run(&yaml(&[missing(3, "", 1)]), 1)),
        ["0 0 free", "18 0 missing", "42 0 free"]
    );
    assert_eq!(
        people(&run(&yaml(&[missing(2, "", 1), missing(3, "", 1)]), 1)),
        ["0 0 missing", "42 0 free"]
    );
}

/// The states of `station`, in hours after the start.
fn station(r: &Run, name: &str) -> Vec<String> {
    machine_states(r, name)
        .into_iter()
        .map(|(time, state)| format!("{time} {}", state.as_str()))
        .collect()
}

/// Two fitters are at a stop each as the shift changes at 8 h, `a` from 7.5 to 8.5 h and `b`
/// from 7.75 to 9.25, and one of them is missing in the late shift. Under `finish` both
/// finish, and whoever is done first is missing. Under `pause` the task that came last, `b`,
/// loses its fitter, and its other 1.25 h follow once `a` is done.
#[test]
fn a_task_over_the_change_of_shift() {
    let stops = [
        "every: {calendar_time: 7.5h}, duration: 1h",
        "every: {calendar_time: 7.75h}, duration: 1.5h",
    ];
    // Each stops once in Monday's shifts: the next ones are due 7.5 h and 7.75 h after.
    let until_noon = |lines: Vec<String>| -> Vec<String> {
        lines
            .into_iter()
            .filter(|line| line.split(' ').next().unwrap().parse::<f64>().unwrap() < 12.0)
            .collect()
    };
    let of = |work: &str| {
        let yaml = fitters(2, Some(work), stops, &[missing(2, "late", 1)]);
        let r = run(&yaml, 1);
        check_records(&r);
        (until_noon(people(&r)), until_noon(station(&r, "b")))
    };
    let (who, b) = of("finish");
    assert_eq!(
        who,
        [
            "0 0 free",
            "0 1 free",
            "7.5 0 busy",
            "7.75 1 busy",
            "8.5 0 missing",
            "9.25 1 free"
        ]
    );
    assert_eq!(b, ["0 busy", "7.75 down", "9.25 busy"]);
    let (who, b) = of("pause");
    assert_eq!(
        who,
        [
            "0 0 free",
            "0 1 free",
            "7.5 0 busy",
            "7.75 1 busy",
            "8 1 missing",
            "8.5 0 busy",
            "9.75 0 free"
        ]
    );
    assert_eq!(
        b,
        [
            "0 busy",
            "7.75 down",
            "8 unattended",
            "8.5 down",
            "9.75 busy"
        ]
    );
}

/// Two fitters, one of them missing in Monday's early shift. The stop of `a` at 1 h needs
/// both, so it waits until the late shift begins at 8 h. It does not hold back the one who
/// is there: the stop of `b` at 2 h is served at once.
#[test]
fn a_task_that_waits_for_the_missing_holds_back_nobody() {
    let stops = [
        "every: {calendar_time: 1h}, duration: 1h",
        "every: {calendar_time: 2h}, duration: 1h",
    ];
    let yaml = fitters(2, Some("finish"), stops, &[missing(2, "early", 1)]).replacen(
        "by: fitters",
        "by: {people: 2, of: fitters}",
        1,
    );
    let r = run(&yaml, 1);
    check_records(&r);
    let first = |name: &str, n: usize| station(&r, name)[..n].to_vec();
    assert_eq!(
        first("a", 4),
        ["0 busy", "1 unattended", "8 down", "9 busy"]
    );
    assert_eq!(first("b", 3), ["0 busy", "2 down", "3 busy"]);
}

/// A planned stop that is due as the run starts, at 10:00, is left out of the run and named;
/// if an exception lets that date's shift begin at noon, it is not due at all.
#[test]
fn a_stop_before_the_changed_hours_is_not_due_at_the_start() {
    let day = "pattern: [{shift: day, days: [mon], from: \"06:00\", to: \"16:00\", \
               planned_stops: [{stop: handover, window: {from: \"10:00\", to: \"11:00\"}, \
               after: 0s, duration: 5min}]}]";
    let experiment = "start: \"2026-03-02T10:00:00+01:00\", horizon: 8h";
    for (change, named) in [("to: \"15:00\"", 1), ("from: \"12:00\"", 0)] {
        let exception = format!("date: \"2026-03-02\", calendar: cal, shift: day, {change}");
        let model = load(&model(experiment, day, &[&exception]));
        let skipped = taktsim_components::stops_due_at_the_start(model.document());
        assert_eq!(skipped.len(), named, "{change}");
    }
}

/// The order of the entries does not change the model. An exception changes the model, and
/// not the system: another week is not another line (ADR-0020 §8).
#[test]
fn an_exception_is_of_the_model_and_not_of_the_system() {
    let experiment = "start: \"2026-03-02T00:00:00+01:00\", horizon: 7d";
    let hashes = |exceptions: &[&str]| {
        let model = load(&model(experiment, &two_shifts(), exceptions));
        (model.hash(), model.system_hash())
    };
    let one = "date: \"2026-03-06\", calendar: cal, shift: early, to: \"12:00\"";
    let two = "date: \"2026-03-06\", calendar: cal, shift: late, closed: true";
    let three = "date: \"2026-03-04\", calendar: cal, closed: true";
    let all = hashes(&[one, two, three]);
    assert_eq!(all, hashes(&[three, two, one]));
    let fewer = hashes(&[one, two]);
    assert_ne!(all.0, fewer.0);
    assert_eq!(all.1, fewer.1);
    // The normalized form loads as the same model.
    let model = load(&model(experiment, &two_shifts(), &[one, two, three]));
    let again = load(&model.normalized_json().to_string());
    assert_eq!(again.hash(), model.hash());
}

/// What is refused: the path, and what the message says is allowed. The keys that do not go
/// together, and what the calendars and groups say to an entry.
#[test]
fn what_is_refused_says_what_to_do() {
    let of = "date: \"2026-03-06\", calendar: cal";
    for (entry, path, said) in [
        // Keys.
        (of.to_owned(), "", "`from`, `to` or `breaks`"),
        (
            format!("{of}, to: \"12:00\""),
            "",
            "the name of the `shift`",
        ),
        (
            format!("{of}, closed: true, to: \"12:00\""),
            "",
            "`closed` alone",
        ),
        (
            format!("{of}, shift: early, missing: 1"),
            "",
            "beside `group`",
        ),
        (format!("{of}, closed: false"), ".closed", "leave it out"),
        (
            "date: \"2026-03-06\", closed: true".to_owned(),
            "",
            "the `calendar`",
        ),
        (
            "date: \"2026-03-06\", group: source".to_owned(),
            "",
            "`missing`",
        ),
        // Hours.
        (
            format!("{of}, shift: early, from: \"14:00\""),
            ".from",
            "ends after it begins",
        ),
        (
            format!("{of}, shift: early, to: \"06:00\""),
            ".to",
            "ends after it begins",
        ),
        (
            format!("{of}, shift: late, to: \"14:00\""),
            ".to",
            "ends after it begins",
        ),
        (
            format!(
                "{of}, shift: early, to: \"12:00\", breaks: [{{from: \"12:00\", to: \"12:30\"}}]"
            ),
            ".breaks[0]",
            "",
        ),
        // Dates and shifts.
        (format!("{of}, shift: nigth, closed: true"), ".shift", ""),
        (
            "date: \"2026-03-07\", calendar: cal, shift: early, to: \"12:00\"".to_owned(),
            ".date",
            "`extra: true`",
        ),
        (
            "date: \"2026-03-05\", calendar: cal, closed: true".to_owned(),
            ".date",
            "a date on which",
        ),
        (
            format!("{of}, shift: early, extra: true"),
            "",
            "without `extra`",
        ),
        (format!("{of}, shift: early, to: \"15:00\""), "", ""),
        // What it is about.
        (
            "date: \"2026-03-06\", calendar: source, closed: true".to_owned(),
            ".calendar",
            "a ShiftCalendar",
        ),
        (
            "date: \"2026-03-06\", group: cal, missing: 1".to_owned(),
            ".group",
            "an Operator",
        ),
    ] {
        let yaml = model(
            "start: \"2026-03-02T00:00:00+01:00\", horizon: 7d",
            &two_shifts(),
            &[&entry],
        );
        let errors = try_load(&yaml).unwrap_err();
        assert_eq!(errors.iter().count(), 1, "{entry}: {errors}");
        let e = errors.first();
        assert_eq!(
            e.path().to_string(),
            format!("exceptions[0]{path}"),
            "{errors}"
        );
        let allowed = e.kind().allowed().unwrap_or_default();
        assert!(allowed.contains(said), "{entry}: {errors}");
    }
}

/// A group is not short of more people than it has, and only in shifts of its calendar.
#[test]
fn more_than_there_are_cannot_be_missing() {
    for (people, entry, said) in [
        (2, missing(3, "", 3), "which is 2"),
        (2, missing(3, "night", 1), "early"),
    ] {
        let errors = try_load(&fitters(people, Some("pause"), [NEVER, NEVER], &[entry]));
        let errors = errors.unwrap_err();
        assert!(errors.to_string().contains(said), "{errors}");
    }
    let errors = try_load(&fitters(2, None, [NEVER, NEVER], &[missing(3, "early", 1)]));
    let errors = errors.unwrap_err();
    assert!(
        errors.to_string().contains("follows no calendar"),
        "{errors}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Whoever is missing when, and whatever the machines need: nobody starts a task while
    /// as many are on one as are there; under `pause` never more are on tasks than are
    /// there; and as many are marked missing as the entries say, but for those who finish
    /// a task. The run ends just as Thursday's early shift begins, and never stalls.
    #[test]
    fn never_more_are_at_work_than_are_there(
        size in 1_u16..4,
        pause: bool,
        every in (10_u32..300, 10_u32..300),
        lasts in (5_u32..200, 5_u32..200),
        list in prop::collection::btree_map((2_u32..6, any::<bool>()), 0_u16..4, 0..8),
        seed in 0_u64..1000,
    ) {
        let stop = |every: u32, lasts: u32| format!(
            "every: {{calendar_time: {{dist: exponential, mean: {every}min}}}}, \
             duration: {{dist: exponential, mean: {lasts}min}}"
        );
        let entries: Vec<String> = list
            .iter()
            .map(|(&(date, late), &people)| {
                missing(date, if late { "late" } else { "early" }, people.min(size))
            })
            .collect();
        // Two exceptions of nobody are still a list.
        let entries = if entries.is_empty() { vec![missing(2, "", 0)] } else { entries };
        let (a, b) = (stop(every.0, lasts.0), stop(every.1, lasts.1));
        let work = if pause { "pause" } else { "finish" };
        let r = run(&fitters(size, Some(work), [&a, &b], &entries), seed);
        check_records(&r);
        let idle = r.report.summary.outcome == RunOutcome::Idle;
        prop_assert!(!idle || r.report.wait_never_ends, "{:?}", r.report.items);
        // The shifts of the run: every day from 0 h and from 8 h, off from 16 h.
        let there = |time: SimTime| -> Option<u16> {
            let hour = time.as_nanos() / 3_600_000_000_000;
            let (date, hour) = (2 + u32::try_from(hour / 24).unwrap(), hour % 24);
            let away = list.get(&(date, hour >= 8)).map_or(0, |people| (*people).min(size));
            (hour < 16).then_some(size - away)
        };
        let id = r.id("fitters");
        let mut now: BTreeMap<u16, PersonState> = BTreeMap::new();
        let on_task = |now: &BTreeMap<u16, PersonState>| {
            now.values().filter(|s| **s == PersonState::Busy).count()
        };
        let mut last = SimTime::START;
        let mut before = 0;
        for record in &r.records {
            let Record::Note { time, by, message: FlowMessage::PersonState(note) } = record else {
                continue;
            };
            if *by != id {
                continue;
            }
            if *time != last {
                let busy = on_task(&now);
                if let Some(there) = there(last) {
                    let there = usize::from(there);
                    prop_assert!(busy <= there.max(before), "{busy} of {there} at {last}");
                    prop_assert!(!pause || busy <= there, "{busy} of {there} at {last}");
                    let away = now.values().filter(|s| **s == PersonState::Missing).count();
                    let size = usize::from(size);
                    prop_assert_eq!(away, (size - there).min(size - busy), "at {}", last);
                }
                last = *time;
                before = busy;
            }
            now.insert(note.person, note.state);
        }
    }
}
