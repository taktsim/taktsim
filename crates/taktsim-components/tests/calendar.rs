//! Shift calendars at run time (ADR-0037 §3, §5), each case worked out by hand from
//! constant times and read back from the trace.
//!
//! Unless a case says otherwise, the calendar is `day`: one shift, 06:00 to 22:00,
//! every day, and the run starts on Monday 2 March 2026 at 06:00 (+01:00, no offset
//! change). Working time is then [0, 16 h), [24 h, 40 h), [48 h, 64 h) and so on.

mod support;

use support::{Run, load, run, t};
use taktsim_components::{CalendarState, FlowMessage, MachineState, SourceState};
use taktsim_core::ItemId;
use taktsim_trace::Record;
use taktsim_units::SimTime;

/// The calendar `day`.
const DAY: &str = "  - {id: day, type: ShiftCalendar, pattern: [{shift: day, \
                   days: [mon, tue, wed, thu, fri, sat, sun], from: \"06:00\", to: \"22:00\"}]}";

/// Monday 2 March 2026, 06:00 at +01:00.
const MONDAY: &str = "2026-03-02T06:00:00+01:00";

/// A model from `start` over `horizon`, with `offsets` (the text of
/// `offset_changes`, or empty), its components, flow and `shifts` entries.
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

fn h(hours: f64) -> SimTime {
    t(&format!("{hours}h"))
}

fn arrive(m: &FlowMessage) -> bool {
    matches!(m, FlowMessage::Arrive(_))
}

fn failure(m: &FlowMessage) -> bool {
    matches!(m, FlowMessage::Failure)
}

fn repaired(m: &FlowMessage) -> bool {
    matches!(m, FlowMessage::Repaired)
}

fn returned(m: &FlowMessage) -> bool {
    matches!(m, FlowMessage::Return(_))
}

/// The state at the end of each instant, from notes in order, each with the time
/// it began; a state that goes on is left out.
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

/// `name`'s machine states at the ends of instants.
fn machine_states(r: &Run, name: &str) -> Vec<(SimTime, MachineState)> {
    at_ends(
        r.machine_notes(name)
            .into_iter()
            .map(|(time, n)| (time, n.state)),
    )
}

/// `name`'s Source states at the ends of instants.
fn source_states(r: &Run, name: &str) -> Vec<(SimTime, SourceState)> {
    at_ends(
        r.source_notes(name)
            .into_iter()
            .map(|(time, n)| (time, n.state)),
    )
}

/// A calendar's note: when, its state, and its shift as (entry, number).
type CalendarNote = (SimTime, CalendarState, Option<(u16, u32)>);

/// Each note of the calendar `name`: when, its state, and its shift as (entry,
/// number).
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

/// When `by` created a part.
fn created_by(r: &Run, name: &str) -> Vec<SimTime> {
    let id = r.id(name);
    r.records
        .iter()
        .filter_map(|record| match record {
            Record::ItemCreated { time, by, .. } if *by == id => Some(*time),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect()
}

/// Whether `record` belongs to the calendar's boundaries: its tick, the messages
/// it sends, its notes, the state notes of the resources that follow it, and the
/// withdrawal of an offer as working time ends.
fn of_a_boundary(record: &Record<FlowMessage>) -> bool {
    match record {
        Record::Event { message, .. } => matches!(
            message,
            FlowMessage::CalendarTick
                | FlowMessage::OffBegins
                | FlowMessage::OffEnds
                | FlowMessage::Withdraw
        ),
        Record::Note { message, .. } => matches!(
            message,
            FlowMessage::CalendarState(_)
                | FlowMessage::MachineState(_)
                | FlowMessage::SourceState(_)
        ),
        Record::ItemCreated { .. } | Record::ItemDisposed { .. } | Record::Decision { .. } => false,
    }
}

/// The time of a record.
fn time_of(record: &Record<FlowMessage>) -> SimTime {
    match record {
        Record::Event { time, .. }
        | Record::ItemCreated { time, .. }
        | Record::ItemDisposed { time, .. }
        | Record::Note { time, .. }
        | Record::Decision { time, .. } => *time,
    }
}

/// Parts in the line at `time`, its events included: created less disposed.
fn wip(r: &Run, time: SimTime) -> usize {
    let mut alive = 0_usize;
    for record in &r.records {
        match record {
            Record::ItemCreated { time: at, .. } if *at <= time => alive += 1,
            Record::ItemDisposed { time: at, .. } if *at <= time => alive -= 1,
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    alive
}

/// A saturated Source, `a` with a cycle of 1 min, a buffer of three, `b` with a cycle
/// of 5 h, both on `day` under `pause`.
///
/// `b` takes the first part at 1 min and ends a cycle every 5 h: at 5 h 1 min,
/// 10 h 1 min and 15 h 1 min. The buffer fills by 4 min and `a` holds a finished part
/// from 5 min, so `a` is `blocked` and `b` `busy` when working time ends at 16 h, with
/// `b`'s fourth cycle 59 min in and 4 h 1 min to go. Nothing happens overnight. At
/// 06:00 (24 h) `a` is `blocked` and `b` `busy` again, and `b`'s fourth cycle ends at
/// 28 h 1 min.
#[test]
fn a_line_left_overnight_starts_where_it_stopped() {
    let yaml = model(
        MONDAY,
        "",
        "29h",
        &format!(
            "{DAY}\n  - {{id: source, type: Source}}\n  \
             - {{id: a, type: Machine, cycle_time: 1min}}\n  \
             - {{id: buf, type: Buffer, capacity: 3 parts}}\n  \
             - {{id: b, type: Machine, cycle_time: 5h}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, a, buf, b, sink]",
        "  - {calendar: day, applies_to: [a, b], work: pause}",
    );
    let r = run(&yaml, 1);
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(
        delivered,
        [t("301min"), t("601min"), t("901min"), t("1681min")]
    );
    // From the end of working time to its start, only the calendar speaks.
    for record in &r.records {
        let time = time_of(record);
        if time >= h(16.0) && time < h(24.0) {
            assert!(of_a_boundary(record), "{record:?}");
        }
    }
    // The line at 22:00 is the line at 06:00: its parts, and each machine's state.
    assert_eq!(wip(&r, h(16.0)), wip(&r, h(24.0)));
    for name in ["a", "b"] {
        let notes = r.machine_notes(name);
        let before = notes.iter().rfind(|(time, _)| *time < h(16.0)).unwrap().1;
        let after = notes.iter().rfind(|(time, _)| *time <= h(24.0)).unwrap().1;
        assert_eq!(before, after, "{name}");
        let night: Vec<MachineState> = notes
            .iter()
            .filter(|(time, _)| *time >= h(16.0) && *time < h(24.0))
            .map(|(_, note)| note.state)
            .collect();
        assert_eq!(night, [MachineState::Off], "{name}");
    }
    assert_eq!(
        r.machine_notes("a")
            .iter()
            .rfind(|(time, _)| *time <= h(24.0))
            .unwrap()
            .1
            .state,
        MachineState::Blocked
    );
    let b = r
        .machine_notes("b")
        .iter()
        .rfind(|(time, _)| *time <= h(24.0))
        .unwrap()
        .1;
    assert_eq!((b.state, b.units_in_cycle), (MachineState::Busy, 1));
}

/// A saturated Source and a machine `m` with a cycle of 1 min, constant failures and
/// repairs, on `day`, under `repairs: continue, failures: pause`, and the same with
/// `repairs: pause` beside it.
///
/// `continue`: up 15 h, it fails at 15 h, and the 3 h repair runs through the evening
/// to 18 h; `m` is `off` from 16 h and stays so until 24 h. Its up time stands still
/// while off, so it counts from 24 h and the next failure is at 39 h; the repair runs
/// on past 40 h to 42 h.
///
/// `pause`: the repair stands still from 16 h with 2 h to go and ends at 26 h; up 14 h
/// to 40 h and 1 h from 48 h, it fails at 49 h.
#[test]
fn repairs_continue_at_night() {
    use MachineState::{Busy, Down, Off};
    let yaml = |repairs: &str| {
        model(
            MONDAY,
            "",
            "50h",
            &format!(
                "{DAY}\n  - {{id: source, type: Source}}\n  \
                 - {{id: m, type: Machine, cycle_time: 1min, mtbf: 15h, mttr: 3h}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, m, sink]",
            &format!(
                "  - {{calendar: day, applies_to: [m], work: pause, repairs: {repairs}, \
                 failures: pause}}"
            ),
        )
    };
    let r = run(&yaml("continue"), 1);
    assert_eq!(r.times("m", failure), [h(15.0), h(39.0)]);
    assert_eq!(r.times("m", repaired), [h(18.0), h(42.0)]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (h(15.0), Down),
            (h(16.0), Off),
            (h(24.0), Busy),
            (h(39.0), Down),
            (h(40.0), Off),
            (h(48.0), Busy),
        ]
    );

    let r = run(&yaml("pause"), 1);
    assert_eq!(r.times("m", failure), [h(15.0), h(49.0)]);
    assert_eq!(r.times("m", repaired), [h(26.0)]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (h(15.0), Down),
            (h(16.0), Off),
            (h(24.0), Down),
            (h(26.0), Busy),
            (h(40.0), Off),
            (h(48.0), Busy),
            (h(49.0), Down),
        ]
    );
}

/// As `repairs_continue_at_night`, with `mtbf: 20h, mttr: 1h`, under
/// `failures: continue, repairs: pause`, and `failures: pause` beside it.
///
/// `continue`: the up time runs through the night, so `m` fails at 20 h (02:00) while
/// off and shows it at 24 h: `down`, the repair from 24 h to 25 h. Up 20 h again, it
/// fails at 45 h, off, and is repaired from 48 h to 49 h.
///
/// `pause`: up 16 h to the evening and 4 h from 24 h, it fails at 28 h and is repaired
/// at 29 h; up 11 h to 40 h, it would need 9 h more, past the horizon.
#[test]
fn failures_continue_at_night() {
    use MachineState::{Busy, Down, Off};
    let yaml = |failures: &str| {
        model(
            MONDAY,
            "",
            "50h",
            &format!(
                "{DAY}\n  - {{id: source, type: Source}}\n  \
                 - {{id: m, type: Machine, cycle_time: 1min, mtbf: 20h, mttr: 1h}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, m, sink]",
            &format!(
                "  - {{calendar: day, applies_to: [m], work: pause, repairs: pause, \
                 failures: {failures}}}"
            ),
        )
    };
    let r = run(&yaml("continue"), 1);
    assert_eq!(r.times("m", failure), [h(20.0), h(45.0)]);
    assert_eq!(r.times("m", repaired), [h(25.0), h(49.0)]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (h(16.0), Off),
            (h(24.0), Down),
            (h(25.0), Busy),
            (h(40.0), Off),
            (h(48.0), Down),
            (h(49.0), Busy),
        ]
    );

    let r = run(&yaml("pause"), 1);
    assert_eq!(r.times("m", failure), [h(28.0)]);
    assert_eq!(r.times("m", repaired), [h(29.0)]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Busy),
            (h(16.0), Off),
            (h(24.0), Busy),
            (h(28.0), Down),
            (h(29.0), Busy),
            (h(40.0), Off),
            (h(48.0), Busy),
        ]
    );
}

/// A Source with an interval of 5 h on `day`, into a Sink. Parts at 5, 10 and 15 h;
/// the next interval is 1 h in at 16 h and resumes at 24 h with 4 h to go: 28, 33 and
/// 38 h; then 2 h in at 40 h, 3 h from 48 h: 51 h.
///
/// Started at midnight instead, the Source is off until 06:00 (6 h) with its first
/// interval drawn and paused: the first part comes at 11 h.
#[test]
fn a_source_on_a_calendar_holds_its_interval() {
    use SourceState::{Off, Waiting};
    let yaml = |start: &str, horizon: &str| {
        model(
            start,
            "",
            horizon,
            &format!(
                "{DAY}\n  - {{id: source, type: Source, interarrival: 5h}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, sink]",
            "  - {calendar: day, applies_to: [source]}",
        )
    };
    let r = run(&yaml(MONDAY, "52h"), 1);
    assert_eq!(
        created_by(&r, "source"),
        [5.0, 10.0, 15.0, 28.0, 33.0, 38.0, 51.0].map(h)
    );
    assert_eq!(
        source_states(&r, "source"),
        [
            (h(0.0), Waiting),
            (h(16.0), Off),
            (h(24.0), Waiting),
            (h(40.0), Off),
            (h(48.0), Waiting),
        ]
    );

    let r = run(&yaml("2026-03-02T00:00:00+01:00", "12h"), 1);
    assert_eq!(created_by(&r, "source"), [h(11.0)]);
    assert_eq!(
        source_states(&r, "source"),
        [(h(0.0), Off), (h(6.0), Waiting)]
    );
}

/// A Source with an interval of 10 min chooses between `a`, on `day`, and `b`, on no
/// calendar, each with a cycle of 8 min, so whichever is chosen is free at the next
/// part. Each rule chooses `a`, first in the list, in working time, and `b` while `a`
/// is off: at 16 h `a` goes off before the part of that instant comes. Parts come
/// every 10 min from 10 min: 95 before 16 h, 48 from 16 h to 24 h, 36 from 24 h to
/// the horizon.
///
/// At 24 h `a` is on before the part of that instant comes, but under a status rule
/// the Source knows it from `a`'s `Status`, which crosses the offer it makes to `b`
/// at that instant (ADR-0023 §5, as after a repair): that one part may go to `b`.
#[test]
fn routing_skips_an_off_target() {
    for rule in ["first_free", "shortest_queue", "preferred"] {
        let yaml = model(
            MONDAY,
            "",
            "1795min",
            &format!(
                "{DAY}\n  - {{id: source, type: Source, interarrival: 10min}}\n  \
                 - {{id: a, type: Machine, cycle_time: 8min}}\n  \
                 - {{id: b, type: Machine, cycle_time: 8min}}\n  - {{id: sink, type: Sink}}"
            ),
            &format!(
                "  - {{from: source, to: [a, b], choose: {rule}}}\n  - {{from: [a, b], to: sink}}"
            ),
            "  - {calendar: day, applies_to: [a], work: pause}",
        );
        let r = run(&yaml, 1);
        let at_a = r.times("a", arrive);
        let at_b = r.times("b", arrive);
        let night = |time: &SimTime| *time >= h(16.0) && *time < h(24.0);
        assert!(at_a.iter().all(|time| !night(time)), "{rule}: {at_a:?}");
        let (by_night, at_dawn): (Vec<SimTime>, Vec<SimTime>) =
            at_b.iter().partition(|time| night(time));
        let expected: Vec<SimTime> = (96..=143).map(|k| t(&format!("{}min", 10 * k))).collect();
        assert_eq!(by_night, expected, "{rule}");
        assert!(
            at_dawn.iter().all(|time| *time == h(24.0)),
            "{rule}: {at_dawn:?}"
        );
        assert_eq!(at_a.len() + at_dawn.len(), 95 + 36, "{rule}");
    }
}

/// A part sent back to an off machine lands in its return lane, and starts first.
///
/// A Source makes a part every 7 h 15 min; `weld`, on `day` under `pause`, takes 1 h;
/// `qc`, on no calendar, inspects for 1 h, sends every part back once and passes it
/// the second time. p1 (7.25 h) is back at 9.25 h and delivered at 11.25 h. p2
/// (14.5 h) is welded to 15.5 h, inspected to 16.5 h (22:30) and sent back at once to
/// `weld`, which is off: it lands and waits. p3 comes at 21.75 h and its Source holds
/// it. At 24 h `weld` welds p2 first, to 25 h, and only then takes p3.
#[test]
fn a_return_lands_in_an_off_lane() {
    let yaml = model(
        MONDAY,
        "",
        "28.5h",
        &format!(
            "{DAY}\n  - {{id: source, type: Source, interarrival: 7.25h}}\n  \
             - {{id: weld, type: Machine, cycle_time: 1h}}\n  \
             - {{id: qc, type: Inspection, inspection_time: 1h, rework_rate: 100%, \
             rework_to: weld, retest: {{scrap_rate: 0%, rework_rate: 0%}}}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, weld, qc, sink]",
        "  - {calendar: day, applies_to: [weld], work: pause}",
    );
    let r = run(&yaml, 1);
    let returns = r.delivered_to("weld", returned);
    let times: Vec<SimTime> = returns.iter().map(|e| e.time).collect();
    assert_eq!(times, [h(9.25), h(16.5), h(27.0)]);
    let p2 = returns[1].item.unwrap();
    // `weld` is off when p2 comes back.
    let weld = r.machine_notes("weld");
    let then = weld.iter().rfind(|(time, _)| *time <= h(16.5)).unwrap().1;
    assert_eq!(then.state, MachineState::Off);
    // At 06:00 it welds p2, ahead of p3, which waited at the Source.
    let out_of_weld: Vec<(SimTime, ItemId)> = r
        .arrivals("qc")
        .iter()
        .map(|e| (e.time, e.item.unwrap()))
        .filter(|(time, _)| *time > h(24.0))
        .collect();
    assert_eq!(out_of_weld[0], (h(25.0), p2));
    assert_eq!(created_by(&r, "source"), [7.25, 14.5, 21.75].map(h));
    let into_weld: Vec<SimTime> = r.times("weld", arrive);
    assert_eq!(into_weld, [7.25, 14.5, 25.0].map(h));
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(delivered, [h(11.25), h(26.0)]);
}

/// A Machine finishing a cycle in overtime whose route goes back into the loop sends
/// its part at once.
///
/// `weld`, on no calendar, takes 1 h; `back`, on `day` under `finish`, takes 3 h and
/// splits its parts, 99 % back to `weld` and 1 % to the Sink. A single part, made at
/// 14 h, is welded to 15 h; `back` runs from then to 18 h, in overtime from 16 h, and
/// draws its route as the cycle ends. Sent back, it leaves at once, while `back` is
/// outside working time, and `back` goes `off`; `weld` welds it again to 19 h and keeps
/// it, since `back` takes no part while off. Sent to the Sink, which needs an `Accept`,
/// it stays in `back`, `off`, past the horizon. The test reads which from the route
/// record, so it holds for either draw.
#[test]
fn a_machine_finishing_in_overtime_sends_a_return_at_once() {
    use MachineState::{Blocked, Busy, Off, Starved};
    let yaml = model(
        MONDAY,
        "",
        "20h",
        &format!(
            "{DAY}\n  - {{id: source, type: Source, interarrival: 14h}}\n  \
             - {{id: weld, type: Machine, cycle_time: 1h}}\n  \
             - {{id: back, type: Machine, cycle_time: 3h}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, weld, back]\n  - {from: back, split: {weld: 99%, sink: 1%}}",
        "  - {calendar: day, applies_to: [back], work: finish}",
    );
    let r = run(&yaml, 1);
    let back: Vec<SimTime> = r
        .delivered_to("weld", returned)
        .iter()
        .map(|e| e.time)
        .collect();
    assert_eq!(
        machine_states(&r, "back"),
        [(h(0.0), Starved), (h(15.0), Busy), (h(18.0), Off)]
    );
    let routes = r.routes();
    let [(time, by, route)] = routes.as_slice() else {
        panic!("{routes:?}")
    };
    assert_eq!((*time, r.name(*by)), (h(18.0), "back"));
    let chosen = r.names[route.candidates[usize::from(route.chosen)].id as usize].as_str();
    let weld = machine_states(&r, "weld");
    if chosen == "weld" {
        assert_eq!(back, [h(18.0)]);
        // Through `blocked` for zero time, as inside working time.
        assert_eq!(notes_at(&r, "back", h(18.0)), [Blocked, Off]);
        assert_eq!(weld.last(), Some(&(h(19.0), Blocked)), "{weld:?}");
    } else {
        assert_eq!((back.as_slice(), chosen), ([].as_slice(), "sink"));
    }
    assert_eq!(r.delivered(), []);
}

/// The states `name` notes at `time`, in order, each one.
fn notes_at(r: &Run, name: &str, time: SimTime) -> Vec<MachineState> {
    r.machine_notes(name)
        .into_iter()
        .filter(|(at, _)| *at == time)
        .map(|(_, note)| note.state)
        .collect()
}

/// A Source with an interval of 2 h into `m`, on `day` under `finish` with a cycle of
/// 5 h and capacity 1 or 2, into a Sink.
///
/// Capacity 1: p1 (2 h) runs 2 to 7 h, p2 7 to 12 h, p3 12 to 17 h, in overtime from
/// 16 h. Its part stays in `m`, which is `busy` to 17 h and `off` from then, and leaves
/// at 24 h, when p4, held by the Source since 16 h, starts.
///
/// Capacity 2: p1 runs 2 to 7 h, p2 4 to 9 h, p3 7 to 12 h, p4 9 to 14 h, p5 12 to
/// 17 h and p6 14 to 19 h. At 16 h p5 and p6 run on; p5's part, finished at 17 h,
/// stays while p6 runs, and `m` is `busy` until p6 ends at 19 h, then `off`. Both
/// leave at 24 h, p5 first. Nothing enters `m` from 16 h to 24 h.
#[test]
fn finish_runs_into_the_night() {
    use MachineState::{Busy, Idle, Off};
    let yaml = |capacity: u32| {
        model(
            MONDAY,
            "",
            "25h",
            &format!(
                "{DAY}\n  - {{id: source, type: Source, interarrival: 2h}}\n  \
                 - {{id: m, type: Machine, cycle_time: 5h, capacity: {capacity} parts}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, m, sink]",
            "  - {calendar: day, applies_to: [m], work: finish}",
        )
    };
    let r = run(&yaml(1), 1);
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(delivered, [h(7.0), h(12.0), h(24.0)]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Idle),
            (h(2.0), Busy),
            (h(17.0), Off),
            (h(24.0), Busy)
        ]
    );
    let into_m = r.times("m", arrive);
    assert_eq!(into_m, [2.0, 7.0, 12.0, 24.0].map(h));

    let r = run(&yaml(2), 1);
    let delivered: Vec<(SimTime, ItemId)> = r.delivered();
    let created: Vec<ItemId> = r
        .records
        .iter()
        .filter_map(|record| match record {
            Record::ItemCreated { item, .. } => Some(*item),
            Record::Event { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect();
    let times: Vec<SimTime> = delivered.iter().map(|(time, _)| *time).collect();
    assert_eq!(times, [7.0, 9.0, 12.0, 14.0, 24.0, 24.0].map(h));
    // p5 and p6, in that order.
    assert_eq!(delivered[4].1, created[4]);
    assert_eq!(delivered[5].1, created[5]);
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), Idle),
            (h(2.0), Busy),
            (h(19.0), Off),
            (h(24.0), Busy)
        ]
    );
    // p5 ends in overtime with p6 still running: one unit in its cycle from 17 h.
    let at_17 = r
        .machine_notes("m")
        .into_iter()
        .rfind(|(time, _)| *time == h(17.0))
        .unwrap()
        .1;
    assert_eq!((at_17.state, at_17.units_in_cycle), (Busy, 1));
    let into_m = r.times("m", arrive);
    assert!(
        into_m
            .iter()
            .all(|time| *time < h(16.0) || *time >= h(24.0)),
        "{into_m:?}"
    );
}

/// An `Accept` that crosses the end of working time is declined, and the part waits
/// for 06:00.
///
/// `m`, on `day` under `finish`, has a cycle of 5 h and a saturated Source; `b`, on no
/// calendar, has a cycle of 1 min and fails, while empty, at 14 h for 2 h. `m`'s third
/// part is finished at 15 h and waits, offered to `b`, which is down. At 16 h `b` is
/// repaired first (a repair comes before the calendar) and accepts; `m` goes off next,
/// withdraws its offer and declines the `Accept` when it comes. The part leaves at
/// 24 h, and `m` starts its next cycle.
#[test]
fn an_accept_across_the_end_of_working_time_is_declined() {
    let yaml = model(
        MONDAY,
        "",
        "25h",
        &format!(
            "{DAY}\n  - {{id: source, type: Source}}\n  \
             - {{id: m, type: Machine, cycle_time: 5h}}\n  \
             - {{id: b, type: Machine, cycle_time: 1min, mtbf: 14h, mttr: 2h}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, m, b, sink]",
        "  - {calendar: day, applies_to: [m], work: finish}",
    );
    let r = run(&yaml, 1);
    let at_16: Vec<(String, String, String)> = r
        .events()
        .into_iter()
        .filter(|e| e.time == h(16.0))
        .map(|e| {
            let name = format!("{:?}", e.message);
            let word = name
                .split(['(', ' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            (e.from, e.to, word)
        })
        .collect();
    let position = |from: &str, to: &str, word: &str| {
        at_16
            .iter()
            .position(|(f, t, w)| f == from && t == to && w == word)
            .unwrap_or_else(|| panic!("{from} -> {to} {word}: {at_16:?}"))
    };
    let repaired = position("b", "b", "Repaired");
    let off = position("day", "m", "OffBegins");
    let accept = position("b", "m", "Accept");
    let decline = position("m", "b", "Decline");
    assert!(
        repaired < off && off < accept && accept < decline,
        "{at_16:?}"
    );
    assert_eq!(r.times("b", arrive), [5.0, 10.0, 24.0].map(h));
    assert_eq!(
        machine_states(&r, "m"),
        [
            (h(0.0), MachineState::Busy),
            (h(15.0), MachineState::Blocked),
            (h(16.0), MachineState::Off),
            (h(24.0), MachineState::Busy)
        ]
    );
}

/// An Inspection on `day` under `finish`, inspecting for 5 h a part made every 2 h:
/// p3's inspection runs 12 to 17 h, into overtime. Scrapped, the part leaves at once
/// and the Inspection passes through `blocked` for zero time to `off`. Passed, the part
/// stays, and the Inspection goes from `busy` to `off`; the part leaves at 24 h.
#[test]
fn an_inspection_ending_in_overtime_scraps_at_once_and_keeps_a_pass() {
    use MachineState::{Blocked, Busy, Off};
    let yaml = |rate: &str| {
        model(
            MONDAY,
            "",
            "25h",
            &format!(
                "{DAY}\n  - {{id: source, type: Source, interarrival: 2h}}\n  \
                 - {{id: qc, type: Inspection, inspection_time: 5h, scrap_rate: {rate}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, qc, sink]",
            "  - {calendar: day, applies_to: [qc], work: finish}",
        )
    };
    let r = run(&yaml("100%"), 1);
    assert_eq!(notes_at(&r, "qc", h(17.0)), [Blocked, Off]);
    assert_eq!(r.report.items.scrapped.get(), 3);
    let scrapped_at: Vec<SimTime> = r
        .records
        .iter()
        .filter_map(|record| match record {
            Record::ItemDisposed { time, how, .. } if *how == taktsim_core::Disposal::Scrapped => {
                Some(*time)
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect();
    assert_eq!(scrapped_at, [7.0, 12.0, 17.0].map(h));
    let states = machine_states(&r, "qc");
    assert!(
        states.contains(&(h(2.0), Busy)) && states.contains(&(h(17.0), Off)),
        "{states:?}"
    );

    let r = run(&yaml("0%"), 1);
    assert_eq!(notes_at(&r, "qc", h(17.0)), [Off]);
    let delivered: Vec<SimTime> = r.delivered().iter().map(|(time, _)| *time).collect();
    assert_eq!(delivered, [h(7.0), h(12.0), h(24.0)]);
}

/// One Source into a Sink, and a calendar no resource follows: only its notes matter.
fn calendar_only(start: &str, offsets: &str, horizon: &str, pattern: &str) -> Run {
    let yaml = model(
        start,
        offsets,
        horizon,
        &format!(
            "  - {{id: cal, type: ShiftCalendar, pattern: [{pattern}]}}\n  \
             - {{id: source, type: Source, interarrival: 1h}}\n  - {{id: sink, type: Sink}}"
        ),
        "  - [source, sink]",
        "",
    );
    support::run_model(&load(&yaml), 1)
}

/// Europe's spring change, Sunday 29 March 2026 at 01:00 UTC: a night shift from
/// Saturday 22:00 (+01:00, 21:00 UTC) to Sunday 06:00 (+02:00, 04:00 UTC) lasts 7 h.
/// From Saturday 12:00 (11:00 UTC), it begins at 10 h and ends at 17 h.
#[test]
fn the_spring_night_shift_lasts_seven_hours() {
    use CalendarState::{Off, Working};
    let r = calendar_only(
        "2026-03-28T12:00:00+01:00",
        "\"2026-03-29T03:00:00+02:00\"",
        "1d",
        "{shift: night, days: [sat], from: \"22:00\", to: \"06:00\"}",
    );
    assert_eq!(
        calendar_notes(&r, "cal"),
        [
            (h(0.0), Off, None),
            (h(10.0), Working, Some((0, 0))),
            (h(17.0), Off, None)
        ]
    );
}

/// Europe's autumn change, Sunday 25 October 2026 at 01:00 UTC: the night shift from
/// Saturday 22:00 (+02:00, 20:00 UTC) to Sunday 06:00 (+01:00, 05:00 UTC) lasts 9 h.
/// From Saturday 12:00 (10:00 UTC), it begins at 10 h and ends at 19 h.
#[test]
fn the_autumn_one_nine() {
    use CalendarState::{Off, Working};
    let r = calendar_only(
        "2026-10-24T12:00:00+02:00",
        "\"2026-10-25T02:00:00+01:00\"",
        "1d",
        "{shift: night, days: [sat], from: \"22:00\", to: \"06:00\"}",
    );
    assert_eq!(
        calendar_notes(&r, "cal"),
        [
            (h(0.0), Off, None),
            (h(10.0), Working, Some((0, 0))),
            (h(19.0), Off, None)
        ]
    );
}

/// On the autumn Sunday the clock shows 02:30 twice, at 00:30 UTC (+02:00) and at
/// 01:30 UTC (+01:00). A shift from 02:30 to 05:00 begins at the first, 14.5 h from
/// Saturday 12:00 (10:00 UTC), and ends at 04:00 UTC, 18 h: 3.5 h long. A break from
/// 02:40 to 02:50 is also at its first occurrence, 14 h 40 min to 14 h 50 min.
#[test]
fn the_repeated_hour_takes_the_first() {
    use CalendarState::{Break, Off, Working};
    let r = calendar_only(
        "2026-10-24T12:00:00+02:00",
        "\"2026-10-25T02:00:00+01:00\"",
        "1d",
        "{shift: odd, days: [sun], from: \"02:30\", to: \"05:00\", \
         breaks: [{from: \"02:40\", to: \"02:50\"}]}",
    );
    assert_eq!(
        calendar_notes(&r, "cal"),
        [
            (h(0.0), Off, None),
            (h(14.5), Working, Some((0, 0))),
            (t("880min"), Break, Some((0, 0))),
            (t("890min"), Working, Some((0, 0))),
            (h(18.0), Off, None)
        ]
    );
}

/// On the spring Sunday the clock skips from 02:00 to 03:00: a shift from 02:00 to
/// 03:00 shrinks to nothing at 01:00 UTC and is dropped. It gets no number and writes
/// no note, so the early shift of that Sunday, 06:00 (+02:00, 04:00 UTC, 17 h from
/// Saturday 12:00 at +01:00) to 14:00, is shift 0, of entry 1.
#[test]
fn a_span_the_change_removes_is_dropped() {
    use CalendarState::{Off, Working};
    let r = calendar_only(
        "2026-03-28T12:00:00+01:00",
        "\"2026-03-29T03:00:00+02:00\"",
        "1d",
        "{shift: gone, days: [sun], from: \"02:00\", to: \"03:00\"}, \
         {shift: early, days: [sun], from: \"06:00\", to: \"14:00\"}",
    );
    assert_eq!(
        calendar_notes(&r, "cal"),
        [(h(0.0), Off, None), (h(17.0), Working, Some((1, 0)))]
    );
}
