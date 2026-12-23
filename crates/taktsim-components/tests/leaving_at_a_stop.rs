//! A cycle that ends at the very instant its station stops: a unit that needs no `Accept`
//! to leave (scrap, rework, a return into a loop, a unit a Split takes apart into nothing)
//! leaves then, and not when the station is back (ADR-0037 §5). Every time is worked out by
//! hand.

mod support;

use support::{Run, check_records, document, run, t, with_lists};
use taktsim_components::{FlowMessage, MachineState};
use taktsim_core::Disposal;
use taktsim_trace::Record;
use taktsim_units::SimTime;

/// The run of a model from Monday, 6:00, whose station `qc` has a break from 2 to 10 min.
fn with_a_break(components: &str, flow: &str, lists: &str) -> Run {
    stopping(
        components,
        flow,
        lists,
        "breaks: [{from: \"06:02\", to: \"06:10\"}]",
    )
}

/// As [`with_a_break`], with the `stop` of the calendar written out.
fn stopping(components: &str, flow: &str, lists: &str, stop: &str) -> Run {
    let text = document(
        "15min",
        &format!(
            "{components}\n  \
             - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon], \
                 from: \"06:00\", to: \"07:00\", {stop}}}]}}\n  \
             - {{id: end, type: Sink}}"
        ),
        &format!("{flow}\nshifts:\n  - {{calendar: day, applies_to: [qc], work: pause}}"),
    )
    .replace(
        "{type: terminating,",
        "{type: terminating, start: \"2026-03-02T06:00:00+01:00\",",
    );
    checked(&with_lists(&text, lists))
}

fn checked(text: &str) -> Run {
    let r = run(text, 1);
    check_records(&r);
    r
}

/// A part is in `weld` from 0 to 1 min and in `qc`, with these keys, from 1 to 2 min.
fn weld_then(qc: &str) -> String {
    format!(
        "  - {{id: src, type: Source}}\n  \
         - {{id: weld, type: Machine, cycle_time: 1min}}\n  - {{id: qc, {qc}}}"
    )
}

const LINE: &str = "  - [src, weld, qc, end]";

/// When the first cycle of `qc` ended.
fn first_done(r: &Run) -> SimTime {
    r.times("qc", |m| matches!(m, FlowMessage::CycleDone { .. }))[0]
}

/// When a unit first came back to `weld`.
fn first_return(r: &Run) -> SimTime {
    r.times("weld", |m| matches!(m, FlowMessage::Return(_)))[0]
}

/// When `qc` first disposed of a unit, as `how`.
fn first_gone(r: &Run, how: Disposal) -> Option<SimTime> {
    let qc = r.id("qc");
    r.records.iter().find_map(|record| match record {
        Record::ItemDisposed {
            time, by, how: as_, ..
        } if *by == qc && *as_ == how => Some(*time),
        Record::Event { .. }
        | Record::ItemCreated { .. }
        | Record::ItemDisposed { .. }
        | Record::Note { .. }
        | Record::Decision { .. } => None,
    })
}

/// The state of `qc` at the end of the instant `at`.
fn state_at(r: &Run, at: &str) -> Option<MachineState> {
    let notes = r.machine_notes("qc").into_iter();
    let last = notes.take_while(|(time, _)| *time <= t(at)).last();
    last.map(|(_, note)| note.state)
}

/// Scrapped at 2 min, as the break starts; the next part starts when it is over. A
/// nanosecond longer, and that is left until then.
#[test]
fn a_part_scrapped_as_a_break_starts_leaves_then() {
    let scrap = |time: &str| {
        let qc = format!("type: Inspection, inspection_time: {time}, scrap_rate: 100%");
        with_a_break(&weld_then(&qc), LINE, "")
    };
    let r = scrap("1min");
    assert_eq!(first_gone(&r, Disposal::Scrapped), Some(t("2min")));
    assert_eq!(state_at(&r, "2min"), Some(MachineState::Off));
    assert_eq!(r.arrivals("qc")[1].time, t("10min"));

    let r = scrap("60.000000001s");
    assert_eq!(
        first_gone(&r, Disposal::Scrapped),
        Some(t("600.000000001s"))
    );
}

#[test]
fn a_part_scrapped_as_a_planned_stop_starts_leaves_then() {
    let r = stopping(
        &weld_then("type: Inspection, inspection_time: 1min, scrap_rate: 100%"),
        LINE,
        "",
        "planned_stops: [{stop: clean, window: {from: \"06:02\", to: \"06:10\"}, \
         after: 0s, duration: 8min, counts_as: loss}]",
    );
    assert_eq!(first_gone(&r, Disposal::Scrapped), Some(t("2min")));
    assert_eq!(state_at(&r, "2min"), Some(MachineState::Stopped));
}

/// `qc` breaks down after 2 min, for 8 min.
#[test]
fn a_part_scrapped_as_a_breakdown_starts_leaves_then() {
    let qc = "type: Inspection, inspection_time: 1min, scrap_rate: 100%, mtbf: 2min, mttr: 8min";
    let text = document(
        "15min",
        &format!("{}\n  - {{id: end, type: Sink}}", weld_then(qc)),
        LINE,
    );
    let r = checked(&text);
    assert_eq!(first_gone(&r, Disposal::Scrapped), Some(t("2min")));
    assert_eq!(state_at(&r, "2min"), Some(MachineState::Down));
    assert_eq!(r.arrivals("qc")[1].time, t("10min"));
}

#[test]
fn a_part_sent_to_rework_as_a_break_starts_leaves_then() {
    let qc = "type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: weld, \
              max_reworks: 1";
    let r = with_a_break(&weld_then(qc), LINE, "");
    assert_eq!(first_return(&r), t("2min"));
}

/// The split sends the first part back.
#[test]
fn a_part_that_returns_into_a_loop_as_a_break_starts_leaves_then() {
    let r = with_a_break(
        &weld_then("type: Machine, cycle_time: 1min"),
        "  - [src, weld, qc]\n  - {from: qc, split: {weld: 99%, end: 1%}}",
        "",
    );
    assert_eq!(first_return(&r), t("2min"));
}

/// A panel of `none` gives no board. The first, of `one`, gives one from 0 to 1 min.
#[test]
fn a_unit_taken_apart_into_nothing_as_a_break_starts_is_gone_then() {
    let split = |first: &str, second: &str| {
        with_a_break(
            &format!(
                "  - {{id: src, type: Source, material: panel, sequence: [{first}, {second}]}}\n  \
                 - {{id: qc, type: Split, takes: panel, cycle_time: 1min, \
                 gives: [{{material: board, qty: 1 parts, qty_by_variant: {{none: 0 parts}}}}]}}"
            ),
            "  - [src, qc, end]",
            "materials: [{id: panel, unit: parts}, {id: board, unit: parts}]",
        )
    };
    let done = |r: &Run| r.times("qc", |m| matches!(m, FlowMessage::CycleDone { .. }))[1];
    assert_eq!(done(&split("one", "none")), t("2min"));
    // One that gives a board keeps its place either way.
    assert_eq!(done(&split("none", "one")), t("10min"));
}

/// Whether a part passes is known only as its inspection ends, so that ends too. The part
/// needs an `Accept`, and waits for the end of the break.
#[test]
fn a_part_that_passes_as_a_break_starts_waits() {
    let qc = "type: Inspection, inspection_time: 1min, scrap_rate: 1%";
    let r = with_a_break(&weld_then(qc), LINE, "");
    assert_eq!(first_done(&r), t("2min"));
    assert_eq!(state_at(&r, "9min"), Some(MachineState::Off));
    assert_eq!(r.delivered()[0].0, t("10min"));
}

/// The same as a breakdown starts: nothing is offered while down.
#[test]
fn a_part_that_passes_as_a_breakdown_starts_waits() {
    let qc = "type: Inspection, inspection_time: 1min, scrap_rate: 1%, mtbf: 2min, mttr: 8min";
    let text = document(
        "15min",
        &format!("{}\n  - {{id: end, type: Sink}}", weld_then(qc)),
        LINE,
    );
    let r = checked(&text);
    assert_eq!(first_done(&r), t("2min"));
    assert_eq!(state_at(&r, "9min"), Some(MachineState::Down));
    assert_eq!(r.delivered()[0].0, t("10min"));
}

/// No unit of these can leave without an `Accept`: the stop comes first, as ADR-0022 §8
/// orders it, and the cycle ends when the station is back.
#[test]
fn a_cycle_whose_unit_needs_an_accept_ends_after_the_break() {
    for qc in [
        "type: Machine, cycle_time: 1min",
        "type: Inspection, inspection_time: 1min",
    ] {
        let r = with_a_break(&weld_then(qc), LINE, "");
        assert_eq!(first_done(&r), t("10min"), "{qc}");
        assert_eq!(r.delivered()[0].0, t("10min"), "{qc}");
    }
}
