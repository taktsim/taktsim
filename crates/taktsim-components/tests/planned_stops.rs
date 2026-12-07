//! Planned stops at varying times (ADR-0041), each case worked out by hand from
//! constant times, or from the streams the stops draw from, and read back from the
//! trace.
//!
//! Unless a case says otherwise, the calendar `day` has one shift, 06:00 to 22:00, every
//! day, and the run starts on Monday 2 March 2026 at 06:00 (+01:00, no offset change).
//! Working time is then [0, 16 h), [24 h, 40 h) and so on, and a stop whose window starts
//! at 10:00 with `after: 0s` begins 4 h into its shift.

mod support;

use support::{Run, load, registry, run, t};
use taktsim_components::{CalendarState, Domain, Flow, FlowMessage, MachineState, SourceState};
use taktsim_core::random::{DurationDistribution, Stream, StreamKey};
use taktsim_trace::Record;
use taktsim_units::{SimDuration, SimTime};

/// Monday 2 March 2026, 06:00 at +01:00.
const MONDAY: &str = "2026-03-02T06:00:00+01:00";

/// The calendar `day` with `breaks` and `stops` (the text inside each list).
fn day(breaks: &str, stops: &str) -> String {
    let breaks = if breaks.is_empty() {
        String::new()
    } else {
        format!(", breaks: [{breaks}]")
    };
    format!(
        "  - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, \
         days: [mon, tue, wed, thu, fri, sat, sun], from: \"06:00\", to: \"22:00\"{breaks}, \
         planned_stops: [{stops}]}}]}}"
    )
}

/// A model from `start` over `horizon`, with `offsets` (the text of `offset_changes`,
/// or empty), its components, flow and `shifts` entries.
fn model(
    start: &str,
    offsets: &str,
    horizon: &str,
    components: &str,
    flow: &str,
    shifts: &str,
) -> String {
    let offsets = if offsets.is_empty() {
        String::new()
    } else {
        format!(", offset_changes: [{offsets}]")
    };
    let shifts = if shifts.is_empty() {
        String::new()
    } else {
        format!("shifts:\n{shifts}\n")
    };
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\n\
         experiment: {{type: terminating, start: \"{start}\"{offsets}, horizon: {horizon}}}\n\
         components:\n{components}\nflow:\n{flow}\n{shifts}"
    )
}

/// `calendar`, a saturated Source into `m` (cycle 1 min) into a Sink, `m` following
/// the calendar under `work: pause`, from Monday over `horizon`.
fn line(calendar: &str, horizon: &str) -> String {
    model(
        MONDAY,
        "",
        horizon,
        &format!(
            "{calendar}\n  - {{id: source, type: Source}}\n  \
             - {{id: m, type: Machine, cycle_time: 1min}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, m, sink]",
        "  - {calendar: day, applies_to: [m], work: pause}",
    )
}

fn h(hours: f64) -> SimTime {
    t(&format!("{hours}h"))
}

/// The state at the end of each instant, from notes in order, each with the time it
/// began; a state that goes on is left out.
fn at_ends<S: PartialEq + Copy>(notes: impl Iterator<Item = (SimTime, S)>) -> Vec<(SimTime, S)> {
    let mut ends: Vec<(SimTime, S)> = Vec::new();
    for (time, state) in notes {
        match ends.last_mut() {
            Some(last) if last.0 == time => last.1 = state,
            Some(_) | None => ends.push((time, state)),
        }
    }
    let mut states: Vec<(SimTime, S)> = Vec::new();
    for (time, state) in ends {
        if states.last().is_none_or(|(_, last)| *last != state) {
            states.push((time, state));
        }
    }
    states
}

fn machine_states(r: &Run, name: &str) -> Vec<(SimTime, MachineState)> {
    at_ends(
        r.machine_notes(name)
            .into_iter()
            .map(|(time, n)| (time, n.state)),
    )
}

/// A calendar's note: when, its state, and its shift as (entry, number).
type CalendarNote = (SimTime, CalendarState, Option<(u16, u32)>);

/// Each `CalendarState` note of the calendar `name`.
fn calendar_notes(r: &Run, name: &str) -> Vec<CalendarNote> {
    let id = r.id(name);
    r.records
        .iter()
        .filter_map(|record| match record {
            Record::Note {
                time,
                by,
                message: FlowMessage::CalendarState(note),
            } if *by == id => Some((
                *time,
                note.state(),
                note.shift().map(|s| (s.entry, s.number)),
            )),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect()
}

/// A planned stop's edge: when, its entry, its position, and whether it begins.
type Edge = (SimTime, u16, u16, bool);

/// Each `PlannedStopEdge` note of the calendar `name`, in trace order.
fn edges(r: &Run, name: &str) -> Vec<Edge> {
    let id = r.id(name);
    r.records
        .iter()
        .filter_map(|record| match record {
            Record::Note {
                time,
                by,
                message:
                    FlowMessage::PlannedStopEdge {
                        entry,
                        stop,
                        begins,
                    },
            } if *by == id => Some((*time, *entry, *stop, *begins)),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect()
}

/// What the calendar told `name`: when, and which of the four messages.
fn told(r: &Run, name: &str) -> Vec<(SimTime, &'static str)> {
    r.events()
        .into_iter()
        .filter(|e| e.to == name)
        .filter_map(|e| {
            let word = <Flow as Domain>::message_name(&e.message);
            ["off_begins", "off_ends", "stop_begins", "stop_ends"]
                .contains(&word)
                .then_some((e.time, word))
        })
        .collect()
}

/// A stop of the calendar `day` beginning at local `from`, `after` later, for `duration`,
/// counting as `counts`; its window is an hour long.
#[allow(clippy::unwrap_used)] // Test helper.
fn stop(name: &str, from: &str, after: &str, duration: &str, counts: &str) -> String {
    let (hours, minutes) = from.split_once(':').unwrap();
    let to = format!("{:02}:{minutes}", hours.parse::<u32>().unwrap() + 1);
    format!(
        "{{stop: {name}, window: {{from: \"{from}\", to: \"{to}\"}}, after: {after}, \
         duration: {duration}, counts_as: {counts}}}"
    )
}

/// ADR-0041 §2, §6: a stop that runs past its shift's end is cut there. `late` begins at
/// 21:50 (15 h 50 min) for 30 min and ends with the shift at 16 h; `m` gets one
/// `OffBegins`, at the stop's start.
#[test]
fn a_stop_is_cut_at_its_shift_end() {
    use CalendarState::{Off, PlannedStop, Working};
    let calendar = day(
        "",
        &stop("late", "21:00", "50min", "30min", "planned_downtime"),
    );
    let r = run(&line(&calendar, "17h"), 1);
    let shift = Some((0, 0));
    assert_eq!(
        calendar_notes(&r, "day"),
        [
            (h(0.0), Working, shift),
            (t("950min"), PlannedStop, shift),
            (h(16.0), Off, None)
        ]
    );
    assert_eq!(
        edges(&r, "day"),
        [(t("950min"), 0, 0, true), (h(16.0), 0, 0, false)]
    );
    assert_eq!(told(&r, "m"), [(t("950min"), "off_begins")]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), MachineState::Busy),
            (t("950min"), MachineState::Off)
        ]
    );
}

/// ADR-0041 §4: a break wins over a stop, and the stop runs on through it. The stop
/// runs 11:50 to 12:50 (5 h 50 min to 6 h 50 min) across the break 12:00 to 12:30.
///
/// As planned downtime, `m` is `off` throughout: one `OffBegins` and one `OffEnds`. As a
/// loss, it is `stopped`, then `off` in the break, then `stopped` again.
#[test]
fn a_break_wins_and_a_stop_runs_through_it() {
    use CalendarState::{Break, Off, PlannedStop, Working};
    use MachineState::{Busy, Off as MOff, Stopped};
    let shift = Some((0, 0));
    let expected = [
        (h(0.0), Working, shift),
        (t("350min"), PlannedStop, shift),
        (h(6.0), Break, shift),
        (h(6.5), PlannedStop, shift),
        (t("410min"), Working, shift),
        (h(16.0), Off, None),
    ];
    let breaks = "{from: \"12:00\", to: \"12:30\"}";
    let edges_expected = [(t("350min"), 0, 0, true), (t("410min"), 0, 0, false)];

    let downtime = day(
        breaks,
        &stop("clean", "11:00", "50min", "1h", "planned_downtime"),
    );
    let r = run(&line(&downtime, "17h"), 1);
    assert_eq!(calendar_notes(&r, "day"), expected);
    assert_eq!(edges(&r, "day"), edges_expected);
    assert_eq!(
        told(&r, "m"),
        [
            (t("350min"), "off_begins"),
            (t("410min"), "off_ends"),
            (h(16.0), "off_begins")
        ]
    );
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (t("350min"), MOff),
            (t("410min"), Busy),
            (h(16.0), MOff)
        ]
    );

    let loss = day(breaks, &stop("clean", "11:00", "50min", "1h", "loss"));
    let r = run(&line(&loss, "17h"), 1);
    assert_eq!(calendar_notes(&r, "day"), expected);
    assert_eq!(edges(&r, "day"), edges_expected);
    assert_eq!(
        told(&r, "m"),
        [
            (t("350min"), "stop_begins"),
            (h(6.0), "off_begins"),
            (h(6.5), "stop_begins"),
            (t("410min"), "stop_ends"),
            (h(16.0), "off_begins")
        ]
    );
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (t("350min"), Stopped),
            (h(6.0), MOff),
            (h(6.5), Stopped),
            (t("410min"), Busy),
            (h(16.0), MOff)
        ]
    );
}

/// ADR-0041 §4: two stops that overlap are one stretch of `planned_stop`, 4 h to
/// 5 h 30 min; each writes its own edges, and the calendar one note each way.
#[test]
fn overlapping_stops_are_one_stretch() {
    use CalendarState::{Off, PlannedStop, Working};
    let stops = format!(
        "{}, {}",
        stop("a", "10:00", "0s", "1h", "planned_downtime"),
        stop("b", "10:30", "0s", "1h", "planned_downtime")
    );
    let r = run(&line(&day("", &stops), "17h"), 1);
    let shift = Some((0, 0));
    assert_eq!(
        calendar_notes(&r, "day"),
        [
            (h(0.0), Working, shift),
            (h(4.0), PlannedStop, shift),
            (h(5.5), Working, shift),
            (h(16.0), Off, None)
        ]
    );
    assert_eq!(
        edges(&r, "day"),
        [
            (h(4.0), 0, 0, true),
            (h(4.5), 0, 1, true),
            (h(5.0), 0, 0, false),
            (h(5.5), 0, 1, false)
        ]
    );
    assert_eq!(
        told(&r, "m"),
        [
            (h(4.0), "off_begins"),
            (h(5.5), "off_ends"),
            (h(16.0), "off_begins")
        ]
    );
}

/// ADR-0041 §4's table: a loss stop from 4 h to 6 h, a downtime stop inside it from
/// 4 h 30 min to 5 h, and a break from 5 h 15 min to 5 h 30 min. `m` is `stopped`, `off`,
/// `stopped`, `off` in the break, `stopped`, then working; it never gets `OffEnds` while
/// `stopped`, and `StopEnds` once, at 6 h.
#[test]
fn a_loss_stop_overlapping_a_downtime_stop() {
    use CalendarState::{Break, Off, PlannedStop, Working};
    use MachineState::{Busy, Off as MOff, Stopped};
    let stops = format!(
        "{}, {}",
        stop("long", "10:00", "0s", "2h", "loss"),
        stop("short", "10:30", "0s", "30min", "planned_downtime")
    );
    let calendar = day("{from: \"11:15\", to: \"11:30\"}", &stops);
    let r = run(&line(&calendar, "17h"), 1);
    let shift = Some((0, 0));
    assert_eq!(
        calendar_notes(&r, "day"),
        [
            (h(0.0), Working, shift),
            (h(4.0), PlannedStop, shift),
            (h(5.25), Break, shift),
            (h(5.5), PlannedStop, shift),
            (h(6.0), Working, shift),
            (h(16.0), Off, None)
        ]
    );
    assert_eq!(
        told(&r, "m"),
        [
            (h(4.0), "stop_begins"),
            (h(4.5), "off_begins"),
            (h(5.0), "stop_begins"),
            (h(5.25), "off_begins"),
            (h(5.5), "stop_begins"),
            (h(6.0), "stop_ends"),
            (h(16.0), "off_begins")
        ]
    );
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (h(4.0), Stopped),
            (h(4.5), MOff),
            (h(5.0), Stopped),
            (h(5.25), MOff),
            (h(5.5), Stopped),
            (h(6.0), Busy),
            (h(16.0), MOff)
        ]
    );
}

/// ADR-0041 §3, §6: on Monday the stop would begin at time zero, so it is not taken; on
/// Tuesday it begins as the shift does, at 24 h, and `m` goes from the night's `off` to
/// the stop's `off` with no message between, then gets `OffEnds` at 24 h 30 min.
#[test]
fn a_stop_at_the_shift_start_sends_nothing() {
    use CalendarState::{Off, PlannedStop, Working};
    let calendar = day(
        "",
        &stop("start", "06:00", "0s", "30min", "planned_downtime"),
    );
    let r = run(&line(&calendar, "41h"), 1);
    assert_eq!(
        calendar_notes(&r, "day"),
        [
            (h(0.0), Working, Some((0, 0))),
            (h(16.0), Off, None),
            (h(24.0), PlannedStop, Some((0, 1))),
            (h(24.5), Working, Some((0, 1))),
            (h(40.0), Off, None)
        ]
    );
    assert_eq!(
        edges(&r, "day"),
        [(h(24.0), 0, 0, true), (h(24.5), 0, 0, false)]
    );
    assert_eq!(
        told(&r, "m"),
        [
            (h(16.0), "off_begins"),
            (h(24.5), "off_ends"),
            (h(40.0), "off_begins")
        ]
    );
}

/// ADR-0041 §3: a stop at or before time zero is not taken, and the draws go on as
/// without the rule. Started at 08:00, inside Monday's shift, a stop drawn in 06:00 to
/// 07:00 has begun before the run: no note and no `off`. Tuesday's stop is where a run
/// started at 05:00, which takes Monday's, puts it: three hours later on its clock.
#[test]
fn a_stop_at_time_zero_is_not_taken() {
    let stops = "{stop: early, window: {from: \"06:00\", to: \"07:00\"}, duration: 10min}";
    let at = |start: &str, horizon: &str| {
        run(
            &model(
                start,
                "",
                horizon,
                &format!(
                    "{}\n  - {{id: source, type: Source}}\n  \
             - {{id: m, type: Machine, cycle_time: 1min}}\n  - {{id: sink, type: Sink}}",
                    day("", stops)
                ),
                "  - [source, m, sink]",
                "  - {calendar: day, applies_to: [m], work: pause}",
            ),
            5,
        )
    };
    let late = at("2026-03-02T08:00:00+01:00", "30h");
    let early = at("2026-03-02T05:00:00+01:00", "33h");
    let late_edges = edges(&late, "day");
    assert_eq!(late_edges.len(), 2, "{late_edges:?}");
    assert!(late_edges.iter().all(|e| e.0 >= h(22.0)), "{late_edges:?}");
    assert!(
        late.machine_notes("m")
            .iter()
            .all(|(time, n)| n.state != MachineState::Off || *time >= h(14.0)),
        "no `off` before Monday's shift ends"
    );
    let early_edges = edges(&early, "day");
    assert_eq!(early_edges.len(), 4, "{early_edges:?}");
    let three = SimDuration::from_nanos(3 * 3_600_000_000_000);
    let shifted: Vec<Edge> = late_edges
        .iter()
        .map(|&(time, entry, stop, begins)| (time.checked_add(three).unwrap(), entry, stop, begins))
        .collect();
    assert_eq!(early_edges[2..], shifted[..]);
}

/// Europe's spring change, Sunday 29 March 2026 at 01:00 UTC. A shift on Sunday from
/// 00:00 (+01:00, Saturday 23:00 UTC, 12 h from Saturday 12:00) to 06:00 (+02:00, 04:00
/// UTC, 17 h). A stop with window 01:30 to 02:30 and `after: 40min` would begin at
/// 02:10, which the clock skips: by G1 it begins at the change, 01:00 UTC, 14 h.
#[test]
fn the_spring_change_moves_a_start() {
    use CalendarState::{Off, PlannedStop, Working};
    let r = calendar_only(
        "{shift: night, days: [sun], from: \"00:00\", to: \"06:00\", planned_stops: \
         [{stop: s, window: {from: \"01:30\", to: \"02:30\"}, after: 40min, duration: 10min}]}",
    );
    let shift = Some((0, 0));
    assert_eq!(
        calendar_notes(&r, "cal"),
        [
            (h(0.0), Off, None),
            (h(12.0), Working, shift),
            (h(14.0), PlannedStop, shift),
            (t("850min"), Working, shift),
            (h(17.0), Off, None)
        ]
    );
}

/// ADR-0041 §3, §6: the same spring Sunday, a shift from 00:00 to 03:00, which ends at
/// the change (01:00 UTC, 14 h). A stop drawn at 02:10 begins by G1 at the change, its
/// shift's end, and is not taken: no edge, no `planned_stop`.
#[test]
fn a_stop_at_its_shift_end_is_not_taken() {
    use CalendarState::{Off, Working};
    let r = calendar_only(
        "{shift: night, days: [sun], from: \"00:00\", to: \"03:00\", planned_stops: \
         [{stop: s, window: {from: \"01:30\", to: \"03:00\"}, after: 40min, duration: 10min}]}",
    );
    assert_eq!(
        calendar_notes(&r, "cal"),
        [
            (h(0.0), Off, None),
            (h(12.0), Working, Some((0, 0))),
            (h(14.0), Off, None)
        ]
    );
    assert_eq!(edges(&r, "cal"), []);
}

/// One Source into a Sink, and a calendar no resource follows, from Saturday 28 March
/// 2026 at 12:00 (+01:00) over a day, across the spring change.
fn calendar_only(pattern: &str) -> Run {
    let yaml = model(
        "2026-03-28T12:00:00+01:00",
        "\"2026-03-29T03:00:00+02:00\"",
        "1d",
        &format!(
            "  - {{id: cal, type: ShiftCalendar, pattern: [{pattern}]}}\n  \
             - {{id: source, type: Source, interarrival: 1h}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, sink]",
        "",
    );
    support::run_model(&load(&yaml), 1)
}

/// ADR-0041 §3: a holiday draws nothing. With Tuesday a holiday, Monday's and
/// Wednesday's stops are those of a calendar that has no Tuesday shift at all.
#[test]
fn a_holiday_draws_nothing() {
    let pattern = |days: &str, holidays: &str| {
        format!(
            "  - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [{days}], \
             from: \"06:00\", to: \"22:00\", planned_stops: [{{stop: clean, \
             window: {{from: \"10:00\", to: \"14:00\"}}, \
             duration: {{dist: exponential, mean: 20min}}, chance: 80%}}]}}]{holidays}}}"
        )
    };
    let at = |calendar: String| run(&line(&calendar, "64h"), 7);
    let holiday = at(pattern("mon, tue, wed", ", holidays: [\"2026-03-03\"]"));
    let without = at(pattern("mon, wed", ""));
    let a = edges(&holiday, "day");
    assert_ne!(a, []);
    assert_eq!(a, edges(&without, "day"));
}

/// ADR-0041 §4: `work: finish` acts at a stop as at a break. `m` (cycle 5 h, capacity 1,
/// a part every 2 h) runs its second part from 7 h to 12 h; the loss stop from 11 h
/// (17:00) to 13 h lets it finish, then `m` is `stopped` with the part until 13 h, when
/// the part leaves and the next, held since, starts.
#[test]
fn finish_runs_into_a_planned_stop() {
    use MachineState::{Busy, Idle, Stopped};
    let yaml = model(
        MONDAY,
        "",
        "14h",
        &format!(
            "{}\n  - {{id: source, type: Source, interarrival: 2h}}\n  \
             - {{id: m, type: Machine, cycle_time: 5h}}\n  - {{id: sink, type: Sink}}",
            day("", &stop("clean", "17:00", "0s", "2h", "loss"))
        ),
        "  - [source, m, sink]",
        "  - {calendar: day, applies_to: [m], work: finish}",
    );
    let r = run(&yaml, 1);
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(delivered, [h(7.0), h(13.0)]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Idle),
            (h(2.0), Busy),
            (h(12.0), Stopped),
            (h(13.0), Busy)
        ]
    );
}

/// ADR-0041 §4: `failures: pause` stops the up-time clock in a planned stop as at night.
/// Up 4 h, then a stop from 4 h to 6 h: the failure after 10 h of up time comes at 12 h;
/// under `continue`, at 10 h.
#[test]
fn failures_pause_in_a_planned_stop() {
    let yaml = |failures: &str| {
        model(
            MONDAY,
            "",
            "17h",
            &format!(
                "{}\n  - {{id: source, type: Source}}\n  \
                 - {{id: m, type: Machine, cycle_time: 1min, mtbf: 10h, mttr: 1h}}\n  \
                 - {{id: sink, type: Sink}}",
                day("", &stop("clean", "10:00", "0s", "2h", "planned_downtime"))
            ),
            "  - [source, m, sink]",
            &format!(
                "  - {{calendar: day, applies_to: [m], work: pause, repairs: pause, \
                 failures: {failures}}}"
            ),
        )
    };
    let failure = |m: &FlowMessage| matches!(m, FlowMessage::Failure);
    assert_eq!(run(&yaml("pause"), 1).times("m", failure), [h(12.0)]);
    assert_eq!(run(&yaml("continue"), 1).times("m", failure), [h(10.0)]);
}

/// A Source on a calendar with a loss stop is `stopped` in it, and its interval stands
/// still as while `off` (ADR-0041 §5, §7). Parts every 5 h; a stop from 4 h to 6 h: the
/// first part comes at 7 h.
#[test]
fn a_source_is_stopped_in_a_loss_stop() {
    let yaml = model(
        MONDAY,
        "",
        "8h",
        &format!(
            "{}\n  - {{id: source, type: Source, interarrival: 5h}}\n  - {{id: sink, type: Sink}}",
            day("", &stop("clean", "10:00", "0s", "2h", "loss"))
        ),
        "  - [source, sink]",
        "  - {calendar: day, applies_to: [source]}",
    );
    let r = run(&yaml, 1);
    let states = at_ends(
        r.source_notes("source")
            .into_iter()
            .map(|(time, n)| (time, n.state)),
    );
    assert_eq!(
        states,
        [
            (h(0.0), SourceState::Waiting),
            (h(4.0), SourceState::Stopped),
            (h(6.0), SourceState::Waiting)
        ]
    );
    let arrivals: Vec<SimTime> = r.arrivals("sink").iter().map(|e| e.time).collect();
    assert_eq!(arrivals, [h(7.0)]);
}

/// The streams of a planned stop (ADR-0041 §3): `planned_stop/<name>/chance`, `after`
/// and `duration` under the calendar's id, drawn once each at every shift's start, in
/// that order, whether or not the stop happens. Computed here from the streams alone.
#[test]
fn planned_stops_follow_their_streams() {
    let seed = 2041;
    let calendar = "  - {id: one-shift, type: ShiftCalendar, pattern: [{shift: day, \
                    days: [mon, tue, wed, thu, fri, sat, sun], from: \"06:00\", to: \"22:00\", \
                    planned_stops: [{stop: clean, window: {from: \"12:00\", to: \"21:00\"}, \
                    after: {dist: triangular, min: 0s, mode: 2h, max: 9h}, \
                    duration: {dist: lognormal, mean: 2h, sigma: 0.8}, chance: 70%}]}]}";
    let yaml = model(
        MONDAY,
        "",
        "20d",
        &format!(
            "{calendar}\n  - {{id: source, type: Source}}\n  \
             - {{id: m, type: Machine, cycle_time: 1min}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, m, sink]",
        "  - {calendar: one-shift, applies_to: [m], work: pause}",
    );
    let r = run(&yaml, seed);
    let stream = |purpose: &str| {
        Stream::new(
            seed,
            StreamKey::new("one-shift", &format!("planned_stop/clean/{purpose}")),
        )
    };
    let (mut chance, mut after, mut duration) =
        (stream("chance"), stream("after"), stream("duration"));
    let min = |m: u64| SimDuration::from_nanos(m * 60_000_000_000);
    let triangular = DurationDistribution::triangular(min(0), min(120), min(540)).unwrap();
    let lognormal = DurationDistribution::lognormal(min(120), 0.8).unwrap();
    let mut expected = Vec::new();
    for day in 0..20_u64 {
        let happens = chance.next_open01() < 0.7;
        let start = triangular.sample(&mut after).unwrap();
        let length = lognormal.sample(&mut duration).unwrap();
        if !happens {
            continue;
        }
        let shift = SimTime::from_nanos(day * 24 * 3_600_000_000_000);
        let begin = shift
            .checked_add(min(6 * 60))
            .unwrap()
            .checked_add(start)
            .unwrap();
        let end = begin
            .checked_add(length)
            .unwrap()
            .min(shift.checked_add(min(16 * 60)).unwrap());
        expected.push((begin, 0, 0, true));
        expected.push((end, 0, 0, false));
    }
    let mut found = edges(&r, "one-shift");
    // At one instant end notes come first; sort the expected the same way.
    expected.sort_by_key(|&(time, _, _, begins)| (time, begins));
    found.sort_by_key(|&(time, _, _, begins)| (time, begins));
    assert!(expected.len() >= 20, "{}", expected.len());
    assert_eq!(found, expected);
}

/// Changing one stop moves no other draw (ADR-0041 §3): with `clean`'s duration changed,
/// `purge`'s edges, `clean`'s starts, a line on no calendar, and the follower's first
/// cycles keep their places.
#[test]
fn changing_one_stop_moves_no_other_draw() {
    let yaml = |mean: &str| {
        let calendar = day(
            "",
            &format!(
                "{{stop: clean, window: {{from: \"08:00\", to: \"12:00\"}}, \
                 duration: {{dist: exponential, mean: {mean}}}, chance: 60%}}, \
                 {{stop: purge, window: {{from: \"14:00\", to: \"18:00\"}}, \
                 duration: {{dist: exponential, mean: 30min}}, chance: 50%}}"
            ),
        );
        model(
            MONDAY,
            "",
            "10d",
            &format!(
                "{calendar}\n  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 5min}}}}\n  \
                 - {{id: m, type: Machine, cycle_time: {{dist: exponential, mean: 1min}}, \
                 mtbf: {{dist: exponential, mean: 3h}}, mttr: {{dist: exponential, mean: 10min}}}}\n  \
                 - {{id: sink, type: Sink}}\n  \
                 - {{id: feed, type: Source, interarrival: {{dist: exponential, mean: 5min}}}}\n  \
                 - {{id: free, type: Machine, cycle_time: {{dist: exponential, mean: 1min}}}}\n  \
                 - {{id: other, type: Sink}}"
            ),
            "  - [source, m, sink]\n  - [feed, free, other]",
            "  - {calendar: day, applies_to: [m], work: pause, repairs: pause, failures: pause}",
        )
    };
    let a = run(&yaml("20min"), 3);
    let b = run(&yaml("45min"), 3);
    let of = |r: &Run, stop: u16| -> Vec<Edge> {
        edges(r, "day")
            .into_iter()
            .filter(|e| e.2 == stop)
            .collect()
    };
    assert_eq!(of(&a, 1), of(&b, 1));
    let begins =
        |r: &Run| -> Vec<SimTime> { of(r, 0).into_iter().filter(|e| e.3).map(|e| e.0).collect() };
    assert_ne!(begins(&a), []);
    assert_eq!(begins(&a), begins(&b));
    assert_ne!(of(&a, 0), of(&b, 0), "clean's ends move");
    // The line on no calendar keeps its times (its items' numbers move, as they are
    // counted across the model), and the follower draws the same cycles.
    let free = |r: &Run| {
        r.events()
            .into_iter()
            .filter(|e| e.to == "free" || e.from == "free")
            .map(|e| e.time)
            .collect::<Vec<_>>()
    };
    assert_eq!(free(&a), free(&b));
    let cycles = |r: &Run| -> Vec<u64> {
        let notes = r.machine_notes("m");
        notes
            .windows(2)
            .filter(|w| w[0].1.state == MachineState::Busy)
            .map(|w| w[1].0.as_nanos() - w[0].0.as_nanos())
            .take(5)
            .collect()
    };
    assert_eq!(cycles(&a), cycles(&b));
}

/// A model whose stops are all constant with no chance below 100 % draws nothing
/// (ADR-0041 §3): it claims so, and runs alike on two seeds.
#[test]
fn constant_stops_draw_nothing() {
    let calendar = day(
        "",
        &format!(
            "{}, {{stop: b, window: {{from: \"12:00\", to: \"13:00\"}}, after: 10min, \
             duration: 20min, chance: 100%}}",
            stop("a", "08:00", "0s", "1h", "loss")
        ),
    );
    let yaml = line(&calendar, "3d");
    let model = load(&yaml);
    assert!(!registry().draws_random(model.document()));
    let one = support::run_model(&model, 1);
    let two = support::run_model(&model, 2);
    assert_eq!(one.records, two.records);
    // A random duration makes it draw.
    let random = line(
        &day(
            "",
            &stop("a", "08:00", "0s", "{dist: exponential, mean: 1h}", "loss"),
        ),
        "3d",
    );
    assert!(registry().draws_random(load(&random).document()));
}

/// A name constant in one entry draws nothing there (ADR-0041 §3): `clean` is constant on
/// Saturdays and random on weekdays, and the weekday stops are those of a model without
/// the Saturday entry.
#[test]
fn a_constant_entry_draws_nothing_from_a_shared_name() {
    let calendar = |saturday: bool| {
        let weekday = "{shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", \
                       to: \"22:00\", planned_stops: [{stop: clean, \
                       window: {from: \"10:00\", to: \"14:00\"}, \
                       duration: {dist: exponential, mean: 20min}, chance: 50%}]}";
        let sat = ", {shift: sat, days: [sat], from: \"06:00\", to: \"12:00\", \
                   planned_stops: [{stop: clean, window: {from: \"08:00\", to: \"09:00\"}, \
                   after: 0s, duration: 30min}]}";
        format!(
            "  - {{id: day, type: ShiftCalendar, pattern: [{weekday}{}]}}",
            if saturday { sat } else { "" }
        )
    };
    let with = run(&line(&calendar(true), "14d"), 9);
    let without = run(&line(&calendar(false), "14d"), 9);
    let weekday = |r: &Run| -> Vec<SimTime> {
        edges(r, "day")
            .into_iter()
            .filter(|e| e.1 == 0)
            .map(|e| e.0)
            .collect()
    };
    assert_ne!(weekday(&with), []);
    assert_eq!(weekday(&with), weekday(&without));
    // The Saturday stop is taken each Saturday, at 08:00.
    let saturdays: Vec<SimTime> = edges(&with, "day")
        .into_iter()
        .filter(|e| e.1 == 1 && e.3)
        .map(|e| e.0)
        .collect();
    assert_eq!(saturdays, [h(5.0 * 24.0 + 2.0), h(12.0 * 24.0 + 2.0)]);
}

/// Stops that all count as planned downtime change no follower record (ADR-0041 §6): the
/// follower's records are those of a calendar with breaks at the same times, and the
/// trace holds no `StopBegins` or `StopEnds`.
#[test]
fn a_model_without_loss_stops_keeps_its_follower_bytes() {
    let stops = day(
        "",
        &format!(
            "{}, {}",
            stop("a", "10:00", "0s", "30min", "planned_downtime"),
            stop("b", "15:00", "20min", "40min", "planned_downtime")
        ),
    );
    let breaks = "  - {id: day, type: ShiftCalendar, pattern: [{shift: day, \
                  days: [mon, tue, wed, thu, fri, sat, sun], from: \"06:00\", to: \"22:00\", \
                  breaks: [{from: \"10:00\", to: \"10:30\"}, {from: \"15:20\", to: \"16:00\"}]}]}";
    let a = run(&line(&stops, "3d"), 1);
    let b = run(&line(breaks, "3d"), 1);
    let not_the_calendar = |r: &Run| -> Vec<Record<FlowMessage>> {
        let calendar = r.id("day");
        r.records
            .iter()
            .filter(|record| match record {
                Record::Note { by, .. } => *by != calendar,
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Decision { .. } => true,
            })
            .cloned()
            .collect()
    };
    assert_eq!(not_the_calendar(&a), not_the_calendar(&b));
    assert!(a.records.iter().all(|record| !matches!(
        record,
        Record::Event {
            message: FlowMessage::StopBegins | FlowMessage::StopEnds,
            ..
        }
    )));
}

/// The names of the stops are noted at start, after the shift names, in written order
/// (ADR-0041 §6).
#[test]
fn stop_names_are_noted_at_start() {
    let stops = format!(
        "{}, {}",
        stop("zeta", "10:00", "0s", "30min", "loss"),
        stop("alpha", "15:00", "0s", "30min", "loss")
    );
    let r = run(&line(&day("", &stops), "1h"), 1);
    let id = r.id("day");
    let notes: Vec<String> = r
        .records
        .iter()
        .filter_map(|record| match record {
            Record::Note {
                time,
                by,
                message: FlowMessage::ShiftName { entry, name },
            } if *by == id && *time == SimTime::START => Some(format!("shift {entry} {name}")),
            Record::Note {
                time,
                by,
                message: FlowMessage::PlannedStopName { entry, stop, name },
            } if *by == id && *time == SimTime::START => {
                Some(format!("stop {entry} {stop} {name}"))
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect();
    assert_eq!(notes, ["shift 0 day", "stop 0 0 zeta", "stop 0 1 alpha"]);
}

/// ADR-0041 §3, said beforehand: over 10,000 shifts with `chance: 30%`, seed 11,000,001,
/// the number of stops lies within 3,000 ± 4 standard errors (√(10,000 × 0.3 × 0.7) ≈
/// 45.8): 2,817 to 3,183. If it does not, the draw rule is wrong, and the seed and limits
/// stay.
#[test]
fn chance_is_the_share_of_shifts() {
    // Three shifts a day, each with the stop: 3,334 days give 10,002 shifts; the run
    // stops at 10,000.
    let calendar = "  - {id: cal, type: ShiftCalendar, pattern: [\
                    {shift: early, days: [mon, tue, wed, thu, fri, sat, sun], from: \"06:00\", to: \"14:00\", \
                    planned_stops: [{stop: s, window: {from: \"08:00\", to: \"09:00\"}, after: 0s, duration: 1min, chance: 30%}]}, \
                    {shift: late, days: [mon, tue, wed, thu, fri, sat, sun], from: \"14:00\", to: \"22:00\", \
                    planned_stops: [{stop: s, window: {from: \"16:00\", to: \"17:00\"}, after: 0s, duration: 1min, chance: 30%}]}, \
                    {shift: night, days: [mon, tue, wed, thu, fri, sat, sun], from: \"22:00\", to: \"06:00\", \
                    planned_stops: [{stop: s, window: {from: \"00:00\", to: \"01:00\"}, after: 0s, duration: 1min, chance: 30%}]}]}";
    // 10,000 shifts of 8 h from 06:00: 80,000 h.
    let yaml = model(
        MONDAY,
        "",
        "80000h",
        &format!(
            "{calendar}\n  - {{id: source, type: Source, interarrival: 1000h}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, sink]",
        "",
    );
    let r = run(&yaml, 11_000_001);
    let stops = edges(&r, "cal").iter().filter(|e| e.3).count();
    assert!(
        (2_817..=3_183).contains(&stops),
        "{stops} stops in 10,000 shifts"
    );
}

/// ADR-0041 §5's table: `states_of` drops names, not the last one. A follower on no
/// calendar has neither `off` nor `stopped`; one on a calendar without a loss stop has
/// `off` and not `stopped`; one on a calendar with a loss stop has both. A calendar
/// without planned stops has no `planned_stop`.
#[test]
fn states_of_drops_by_name() {
    let registry = registry();
    let roles = registry.roles();
    let states = |yaml: &str, id: &str| -> Vec<&'static str> {
        let model = load(yaml);
        let document = model.document();
        let entry = document.components().iter().find(|c| c.id() == id).unwrap();
        roles.states_of(document, entry)
    };
    let machine = ["idle", "busy", "blocked", "starved", "down", "setup"];
    let with = |extra: &[&'static str]| -> Vec<&'static str> {
        machine
            .iter()
            .copied()
            .chain(extra.iter().copied())
            .collect()
    };
    let downtime = line(
        &day("", &stop("a", "10:00", "0s", "1h", "planned_downtime")),
        "1d",
    );
    assert_eq!(states(&downtime, "m"), with(&["off"]));
    assert_eq!(
        states(&downtime, "day"),
        ["working", "break", "planned_stop", "off"]
    );
    assert_eq!(states(&downtime, "source"), ["waiting", "blocked"]);
    let loss = line(&day("", &stop("a", "10:00", "0s", "1h", "loss")), "1d");
    assert_eq!(states(&loss, "m"), with(&["stopped", "off"]));
    let plain = line(
        "  - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon], \
         from: \"06:00\", to: \"22:00\"}]}",
        "1d",
    );
    assert_eq!(states(&plain, "m"), with(&["off"]));
    assert_eq!(states(&plain, "day"), ["working", "break", "off"]);
    // A Source and an Inspection on a calendar with a loss stop.
    let both = model(
        MONDAY,
        "",
        "1d",
        &format!(
            "{}\n  - {{id: source, type: Source}}\n  \
             - {{id: qc, type: Inspection, inspection_time: 1min}}\n  - {{id: sink, type: Sink}}",
            day("", &stop("a", "10:00", "0s", "1h", "loss"))
        ),
        "  - [source, qc, sink]",
        "  - {calendar: day, applies_to: [source, qc], work: pause}",
    );
    assert_eq!(
        states(&both, "source"),
        ["waiting", "blocked", "stopped", "off"]
    );
    assert_eq!(
        states(&both, "qc"),
        [
            "idle", "busy", "blocked", "starved", "down", "stopped", "off"
        ]
    );
}

/// A type that follows a calendar, ends its states with `off` and has no `stopped`
/// registers, loads on a calendar whose stops are planned downtime, and is refused on
/// one with a loss stop (ADR-0041 §5, §11).
#[test]
fn a_type_without_stopped_is_refused_with_a_loss_stop() {
    use taktsim_components::{ComponentType, Creation, Flow};
    #[derive(Debug)]
    struct Kiln;
    impl taktsim_model::Encode for Kiln {
        fn encode(&self) -> taktsim_model::Json {
            taktsim_model::Json::object([])
        }
    }
    impl taktsim_model::ComponentParams for Kiln {
        const TYPE: &'static str = "Kiln";
        const EXAMPLE: &'static str = "{id: kiln, type: Kiln}";
        fn decode(_: &mut taktsim_model::Fields<'_, '_>) -> Option<Self> {
            Some(Self)
        }
    }
    impl ComponentType<Flow> for Kiln {
        const STATES: &'static [&'static str] = &["firing", "off"];
        const CREATION: Creation = Creation::Never;
        const FOLLOWS_CALENDAR: bool = true;
        fn places(&self) -> u32 {
            1
        }
        fn build(
            &self,
            _: &taktsim_components::Wiring<'_, taktsim_components::FlowShared>,
        ) -> Result<Box<dyn taktsim_core::Component<FlowMessage>>, taktsim_components::BuildError>
        {
            Err(taktsim_components::BuildError::UnknownVariant {
                path: taktsim_model::FieldPath::default(),
                name: "never".to_owned(),
                declared: Vec::new(),
            })
        }
    }
    let registry = taktsim_components::standard()
        .unwrap()
        .with::<Kiln>()
        .unwrap();
    let loader = taktsim_model::Loader::new(registry.catalog());
    let yaml = |counts: &str| {
        model(
            MONDAY,
            "",
            "1d",
            &format!(
                "{}\n  - {{id: source, type: Source, interarrival: 1h}}\n  - {{id: kiln, type: Kiln}}\n  \
                 - {{id: sink, type: Sink}}",
                day("", &stop("a", "10:00", "0s", "1h", counts))
            ),
            "  - [source, kiln, sink]",
            "  - {calendar: day, applies_to: [kiln]}",
        )
    };
    let load = |text: &str| loader.load_str(text, taktsim_model::Format::Yaml);
    if let Err(e) = load(&yaml("planned_downtime")) {
        panic!("{e}");
    }
    let errors = load(&yaml("loss")).unwrap_err();
    let e = errors.first();
    assert_eq!(e.path().to_string(), "shifts[0].applies_to[0]", "{errors}");
    assert!(e.to_string().contains("has no state `stopped`"), "{errors}");
    assert_eq!(
        e.kind().example().as_deref(),
        Some("counts_as: planned_downtime")
    );
}

/// `planned_stops` keeps its written order (ADR-0041 §12): two stops swapped are another
/// model, with another hash, and their positions in the trace follow the text.
#[test]
fn planned_stops_keep_their_order() {
    let a = stop("a", "10:00", "0s", "30min", "loss");
    let b = stop("b", "15:00", "0s", "30min", "loss");
    let first = load(&line(&day("", &format!("{a}, {b}")), "1d"));
    let second = load(&line(&day("", &format!("{b}, {a}")), "1d"));
    assert_ne!(first.hash(), second.hash());
    assert_ne!(first.system_hash(), second.system_hash());
    let canonical = first.canonical_json();
    let at = |name: &str| canonical.find(&format!("\"stop\":\"{name}\"")).unwrap();
    assert!(at("a") < at("b"), "{canonical}");
    let begins = |model| -> Vec<(SimTime, u16)> {
        edges(&support::run_model(model, 1), "day")
            .into_iter()
            .filter(|e| e.3)
            .map(|e| (e.0, e.2))
            .collect()
    };
    assert_eq!(begins(&first), [(h(4.0), 0), (h(9.0), 1)]);
    assert_eq!(begins(&second), [(h(4.0), 1), (h(9.0), 0)]);
}
