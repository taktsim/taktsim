//! Recorded stops (ADR-0077 §1), each case worked out by hand from constant times and read
//! back from the trace.

mod support;

use proptest::prelude::*;
use support::{Run, check_records, run, try_load};
use taktsim_components::{FlowMessage, MachineState, StopStep};
use taktsim_model::LoadErrorKind;
use taktsim_trace::Record;
use taktsim_units::SimTime;

const KINDS: &str = "stops: [{stop: jam, every: {cycles: 7}, duration: 2min}, \
    {stop: tool, every: {cycles: 15}, duration: 5min, planned: true}]";

/// A saturated Source into the Machine `cut`, a cycle of 1 min, for an hour from 06:00;
/// `more` is what else the Machine says, `rest` the sections after the flow.
fn cut(more: &str, rest: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\n\
         experiment: {{type: terminating, horizon: 1h, start: \"2026-03-17T06:00:00+01:00\"}}\n\
         components:\n- {{id: source, type: Source}}\n\
         - {{id: cut, type: Machine, cycle_time: 1min, {more}}}\n\
         - {{id: sink, type: Sink}}\nflow: [[source, cut, sink]]\n{rest}"
    )
}

/// `{from, lasts}` of a stop from `minute` past 06:00, or before it.
fn stop(minute: i32, lasts: &str) -> String {
    let clock = 360 + minute;
    format!(
        "{{from: \"2026-03-17T{:02}:{:02}:00+01:00\", lasts: {lasts}}}",
        clock / 60,
        clock % 60
    )
}

/// The steps of the stops of `station`, as `seconds kind step`, in order; `-` is no kind.
fn steps(r: &Run, station: &str) -> Vec<String> {
    let id = r.id(station);
    let mut steps = Vec::new();
    for record in &r.records {
        let Record::Note { time, by, message } = record else {
            continue;
        };
        if let (true, FlowMessage::StationStop { stop, step }) = (*by == id, message) {
            let step = match step {
                StopStep::Begins => "begins",
                StopStep::Pauses => "pauses",
                StopStep::GoesOn => "goes on",
                StopStep::Ends => "ends",
            };
            let kind = match *stop {
                u16::MAX => "-".to_owned(),
                kind => kind.to_string(),
            };
            steps.push(format!("{} {kind} {step}", time.as_nanos() / 1_000_000_000));
        }
    }
    steps
}

/// The states of `station`, as `seconds state`; one it leaves at once is left out.
fn states(r: &Run, station: &str) -> Vec<(u64, MachineState)> {
    let mut states: Vec<(SimTime, MachineState)> = Vec::new();
    for (time, note) in r.machine_notes(station) {
        states.pop_if(|(at, _)| *at == time);
        if states.last().is_none_or(|(_, last)| *last != note.state) {
            states.push((time, note.state));
        }
    }
    let seconds = |at: SimTime| at.as_nanos() / 1_000_000_000;
    states.into_iter().map(|(at, s)| (seconds(at), s)).collect()
}

/// The station has the stops of the list and no other: none of the 8 jams that `every`
/// would give. 60 min less 4, 3 and 6 min are 47 cycles.
#[test]
fn a_named_station_has_the_stops_of_the_list_alone() {
    let recorded = format!(
        "recorded:\n- {{at: cut, stop: tool, times: [{}]}}\n- {{at: cut, times: [{}]}}\n\
         - {{at: cut, stop: jam, times: [{}]}}\n",
        stop(40, "6min"),
        stop(20, "3min"),
        stop(10, "4min")
    );
    let r = run(&cut(KINDS, &recorded), 1);
    check_records(&r);
    assert_eq!(
        steps(&r, "cut"),
        [
            "600 0 begins",
            "840 0 ends",
            "1200 65535 begins",
            "1380 65535 ends",
            "2400 1 begins",
            "2760 1 ends",
        ]
        .map(|step| step.replace("65535", "-"))
    );
    assert_eq!(r.delivered().len(), 47);
    let states = states(&r, "cut");
    let at = |time: u64| states.iter().rfind(|(at, _)| *at <= time).unwrap().1;
    // A stop of no kind is a breakdown.
    assert_eq!(
        [at(660), at(1260), at(2460), at(2800)],
        [
            MachineState::Down,
            MachineState::Down,
            MachineState::Stopped,
            MachineState::Busy
        ]
    );
}

/// `drawn: true` leaves one kind as the model has it: jams after every 7 cycles, beside a
/// listed tool change.
#[test]
fn one_kind_can_still_be_drawn() {
    let recorded = format!(
        "recorded: [{{at: cut, stop: jam, drawn: true}}, {{at: cut, stop: tool, times: [{}]}}]\n",
        stop(10, "4min")
    );
    let r = run(&cut(KINDS, &recorded), 1);
    // 7 cycles; 1 more until the tool change, which takes 4 min; 6 more.
    assert_eq!(
        steps(&r, "cut")[..6],
        [
            "420 0 begins",
            "540 0 ends",
            "600 1 begins",
            "840 1 ends",
            "1200 0 begins",
            "1320 0 ends"
        ]
    );
}

/// Of two stops that overlap, the second goes on from the end of the first to its own end;
/// one inside another changes nothing.
#[test]
fn stops_that_overlap_take_no_longer_than_both_together() {
    let recorded = format!(
        "recorded: [{{at: cut, stop: jam, times: [{}, {}]}}, {{at: cut, times: [{}]}}]\n",
        stop(10, "10min"),
        stop(12, "3min"),
        stop(15, "9min")
    );
    let r = run(&cut(KINDS, &recorded), 1);
    assert_eq!(
        steps(&r, "cut"),
        [
            "600 0 begins",
            "1200 0 ends",
            "1200 - begins",
            "1440 - ends"
        ]
    );
    assert_eq!(r.delivered().len(), 46);
}

/// The time off of the station does not count for `lasts`, and a stop written in it begins
/// after it. The shift has a break from 06:10 to 06:20.
#[test]
fn time_off_does_not_count() {
    let calendar = "- {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [tue], \
        from: \"06:00\", to: \"06:50\", breaks: [{from: \"06:10\", to: \"06:20\"}]}]}\n\
        - {id: sink, type: Sink}";
    let hours = "shifts: [{calendar: day, applies_to: [cut], work: pause, repairs: pause}]\n";
    let case = |times: &str| {
        let recorded = format!("{hours}recorded: [{{at: cut, times: [{times}]}}]\n");
        let yaml = cut(KINDS, &recorded).replace("- {id: sink, type: Sink}", calendar);
        let r = run(&yaml, 1);
        (steps(&r, "cut"), r.delivered().len())
    };
    // From 06:08 for 5 min: 2 before the break and 3 after it. 40 min less 5,
    // and the unit that would end as the shift does waits for the next one.
    let (found, made) = case(&stop(8, "5min"));
    assert_eq!(
        found,
        [
            "480 - begins",
            "600 - pauses",
            "1200 - goes on",
            "1380 - ends"
        ]
    );
    assert_eq!(made, 34);
    // Written at 06:15, it begins at 06:20.
    let (found, made) = case(&stop(15, "5min"));
    assert_eq!(found, ["1200 - begins", "1500 - ends"]);
    assert_eq!(made, 34);
}

/// A station of `mtbf` and `mttr` plays the list instead, and its people of `repair_by` come
/// to a stop that nobody gave a kind, which does not wait for them.
#[test]
fn a_station_with_mtbf_plays_the_list() {
    let yaml = |times: &str| {
        cut(
            "mtbf: 9min, mttr: 2min, repair_by: fitter",
            &format!("recorded: [{{at: cut, times: [{times}]}}]\n"),
        )
        .replace(
            "- {id: sink",
            "- {id: other, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {cycles: 12}, duration: 8min, by: fitter}]}\n\
             - {id: fitter, type: Operator, people: 1}\n- {id: sink",
        )
        .replace("[source, cut, sink]", "[source, cut, other, sink]")
    };
    let none = run(&yaml(""), 1);
    assert_eq!(steps(&none, "cut"), Vec::<String>::new());
    // The fitter is at `other` from 13 to 21 min; `cut` is down from 15 to 18 all the same.
    let r = run(&yaml(&stop(15, "3min")), 1);
    assert_eq!(steps(&r, "cut"), ["900 - begins", "1080 - ends"]);
    assert_eq!(steps(&r, "other")[..2], ["780 0 begins", "1260 0 ends"]);
}

/// A recorded stop holds the one person of its `by`, so another station waits for them.
#[test]
fn a_recorded_stop_holds_its_people() {
    let by = "stops: [{stop: jam, every: {cycles: 1000}, duration: 1min, by: fitter}]";
    let case = |times: &str| {
        let yaml = cut(
            by,
            &format!("recorded: [{{at: cut, stop: jam, times: [{times}]}}]\n"),
        )
        .replace(
            "- {id: sink",
            "- {id: other, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {cycles: 12}, duration: 2min, by: fitter}]}\n\
             - {id: fitter, type: Operator, people: 1}\n- {id: sink",
        )
        .replace("[source, cut, sink]", "[source, cut, other, sink]");
        steps(&run(&yaml, 1), "other")[..2].to_vec()
    };
    // `other` ends its twelfth cycle at 13 min.
    assert_eq!(case(""), ["780 0 begins", "900 0 ends"]);
    let waits = case(&stop(12, "9min"));
    assert_eq!(waits[1], "1380 0 ends", "{waits:?}");
}

/// A stop before the run, and one at or after its end, is not played.
#[test]
fn stops_outside_the_run_are_not_played() {
    let times = [stop(-10, "30min"), stop(60, "5min"), stop(0, "1min")].join(", ");
    let r = run(
        &cut(
            KINDS,
            &format!("recorded: [{{at: cut, times: [{times}]}}]\n"),
        ),
        1,
    );
    assert_eq!(steps(&r, "cut"), ["0 - begins", "60 - ends"]);
}

/// Each thing that `recorded` refuses, with what its message must say.
#[test]
fn what_is_refused_names_what_is_allowed() {
    let plain = "capacity: 1 parts";
    for (more, entry, path, said) in [
        (KINDS, "{at: sink, times: []}", "recorded[0].at", "station"),
        (
            KINDS,
            "{at: cut, stop: jamm, times: []}",
            "recorded[0].stop",
            "jam",
        ),
        (
            plain,
            "{at: cut, stop: jam, times: []}",
            "recorded[0]",
            "no `stop`",
        ),
        (
            KINDS,
            "{at: cut, times: [{from: \"2026-03-17T06:10:00+01:00\", lasts: 0s}]}",
            "recorded[0].times[0].lasts",
            "",
        ),
        (
            KINDS,
            "{at: cut, stop: jam, times: []}, {at: cut, stop: jam, drawn: true}",
            "recorded[1]",
            "",
        ),
        (KINDS, "{at: gone, times: []}", "recorded[0].at", ""),
    ] {
        let errors = try_load(&cut(more, &format!("recorded: [{entry}]\n"))).unwrap_err();
        let errors: Vec<_> = errors.iter().collect();
        assert_eq!(errors.len(), 1, "{entry}: {errors:?}");
        assert!(
            errors[0].path().to_string().starts_with(path),
            "{entry}: {errors:?}"
        );
        let allowed = errors[0].kind().allowed().unwrap_or_default();
        let message = format!("{} {allowed}", errors[0]);
        assert!(message.contains(said), "{entry}: {message}");
    }
    let without_start = cut(KINDS, "recorded: [{at: cut, times: []}]\n")
        .replace(", start: \"2026-03-17T06:00:00+01:00\"", "");
    let errors = try_load(&without_start).unwrap_err();
    let first = errors.iter().next().unwrap();
    assert!(
        matches!(first.kind(), LoadErrorKind::MissingField { .. }),
        "{errors}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever the list: the station is down exactly in the union of the times listed, one
    /// stop at a time, and with a constant cycle it makes what the rest of the hour holds.
    #[test]
    fn a_station_is_down_in_the_union_of_its_stops(
        times in prop::collection::vec((0_i32..60, 1_i32..25), 0..6),
        seed in 0_u64..1000,
    ) {
        let list: Vec<String> = times.iter().map(|(at, long)| stop(*at, &format!("{long}min"))).collect();
        let yaml = cut(KINDS, &format!("recorded: [{{at: cut, times: [{}]}}]\n", list.join(", ")));
        let r = run(&yaml, seed);
        check_records(&r);
        let down = (0..60).filter(|minute| times.iter().any(|(at, long)| at <= minute && *minute < at + long)).count();
        prop_assert_eq!(r.delivered().len(), 60 - down);
        // No seed changes it: nothing in it is drawn.
        prop_assert_eq!(steps(&r, "cut"), steps(&run(&yaml, seed + 1), "cut"));
    }
}
