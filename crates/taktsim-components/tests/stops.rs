//! Several kinds of stop on one station (ADR-0067), each case worked out by hand from
//! constant times and read back from the trace.

mod support;

use proptest::prelude::*;
use support::{Run, check_records, document, load, run, t, try_load};
use taktsim_components::{FlowMessage, LineState, MachineState, StopStep};
use taktsim_model::{Format, LoadErrorKind, Loader, parse_overrides};
use taktsim_trace::Record;
use taktsim_units::SimTime;

/// A saturated Source into the Machine `cut`, a cycle of 1 min, with `stops`, the text
/// inside the list.
fn cut(horizon: &str, more: &str, stops: &str) -> String {
    document(
        horizon,
        &format!(
            "  - {{id: source, type: Source}}\n  \
             - {{id: cut, type: Machine, cycle_time: 1min{more}, stops: [{stops}]}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, cut, sink]",
    )
}

/// The notes of `station`, with their times.
fn notes(r: &Run, station: &str) -> Vec<(SimTime, FlowMessage)> {
    let id = r.id(station);
    let mut found = Vec::new();
    for record in &r.records {
        if let Record::Note { time, by, message } = record
            && *by == id
        {
            found.push((*time, message.clone()));
        }
    }
    found
}

/// The steps of the stops of `station`, as `time name step`, in order.
fn steps(r: &Run, station: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut steps = Vec::new();
    for (time, message) in notes(r, station) {
        if let FlowMessage::StationStopName { name, .. } = message {
            names.push(name);
        } else if let FlowMessage::StationStop { stop, step } = message {
            let step = match step {
                StopStep::Begins => "begins",
                StopStep::Pauses => "pauses",
                StopStep::GoesOn => "goes on",
                StopStep::Ends => "ends",
            };
            steps.push(format!("{time} {} {step}", names[usize::from(stop)]));
        }
    }
    steps
}

/// The states of `station`, as `time state`; one it leaves at once is left out.
fn states(r: &Run, station: &str) -> Vec<(SimTime, MachineState)> {
    let mut states: Vec<(SimTime, MachineState)> = Vec::new();
    for (time, note) in r.machine_notes(station) {
        states.pop_if(|(at, _)| *at == time);
        if states.last().is_none_or(|(_, last)| *last != note.state) {
            states.push((time, note.state));
        }
    }
    states
}

/// One kind of each count, over an hour. The running time and the cycles are the same
/// clock here, since `cut` always has a unit: the jam is due at 10, 20, 30 and 40 min of
/// work, the tool change after 15 and 30 cycles. The power fails 25 min after time zero,
/// and 25 min after it came back at 26.5 min. At 40.5 min, with 30 min worked, the jam and
/// the tool change fall due together: the jam is written first.
#[test]
fn each_kind_counts_its_own_way() {
    let r = run(
        &cut(
            "1h",
            "",
            "{stop: jam, every: {running_time: 10min}, duration: 2min}, \
             {stop: tool-change, every: {cycles: 15}, duration: 5min, planned: true}, \
             {stop: power, every: {calendar_time: 25min}, duration: 90s}",
        ),
        1,
    );
    assert_eq!(
        steps(&r, "cut"),
        [
            "10min jam begins",
            "12min jam ends",
            "17min tool-change begins",
            "22min tool-change ends",
            "25min power begins",
            "1590s power ends",
            "1710s jam begins",
            "1830s jam ends",
            "2430s jam begins",
            "2550s jam ends",
            "2550s tool-change begins",
            "2850s tool-change ends",
            "3090s power begins",
            "53min power ends",
            "59min jam begins",
        ]
    );
    // 60 min less 7 min of jams, 10 of tool changes and 3 of power: 40 cycles.
    assert_eq!(r.delivered().len(), 40);
    let states = states(&r, "cut");
    let at = |time: &str| states.iter().rfind(|(at, _)| *at <= t(time)).unwrap().1;
    // A breakdown is `down`, a planned stop `stopped`.
    assert_eq!(at("11min"), MachineState::Down);
    assert_eq!(at("18min"), MachineState::Stopped);
    assert_eq!(at("23min"), MachineState::Busy);
    assert_eq!(at("42min"), MachineState::Down);
    assert_eq!(at("43min"), MachineState::Stopped);
}

/// `running_time` stands still while the station waits for a unit. Units come at 3, 6, 9 min
/// and so on, each for a minute of work: 160 s of it are done at 9 min 40 s. After the stop
/// the 20 s left of that unit, two whole units and 20 s of the one of 18 min make 160 again.
#[test]
fn running_time_stands_still_without_work() {
    let stops = "{stop: jam, every: {running_time: 160s}, duration: 2min}";
    let yaml = cut("20min", "", stops).replace("type: Source", "type: Source, interarrival: 3min");
    assert_eq!(
        steps(&run(&yaml, 1), "cut"),
        ["580s jam begins", "700s jam ends", "1100s jam begins"]
    );
}

/// A tool change that falls due while the power is out follows it, and the unit in its
/// cycle keeps the time it has left. Two work places end two cycles a minute, so the
/// fourth cycle ends at 2 min, when the power also fails.
#[test]
fn what_falls_due_during_a_stop_follows_it() {
    let r = run(
        &cut(
            "10min",
            ", capacity: 2 parts",
            "{stop: power, every: {calendar_time: 2min}, duration: 90s}, \
             {stop: clean, every: {calendar_time: 150s}, duration: 30s}, \
             {stop: tool-change, every: {cycles: 4}, duration: 1min, planned: true}",
        ),
        1,
    );
    // Both fall due at 2 min, the power first in the list; cleaning at 2.5 min.
    assert_eq!(
        steps(&r, "cut")[..6],
        [
            "2min power begins",
            "210s power ends",
            "210s tool-change begins",
            "270s tool-change ends",
            "270s clean begins",
            "5min clean ends",
        ]
    );
    // Loaded at 2 min, before the stops of that instant begin. After half a minute of work
    // from 5 min on the power fails again, 2 min after it came back, and then cleaning is
    // due: the other half is done at 7.5 min.
    let done = r.delivered();
    assert_eq!(done[3].0, t("2min"));
    assert_eq!(done[4].0, t("450s"));
}

/// The same station with constant times, once with `mtbf` and `mttr` and once with the
/// same as a kind of stop: the same states at the same times.
#[test]
fn a_kind_in_calendar_time_is_mtbf_and_mttr() {
    let plain = document(
        "8h",
        "  - {id: source, type: Source, interarrival: 61s}\n  \
         - {id: cut, type: Machine, cycle_time: 53s, mtbf: 17min, mttr: 123s}\n  \
         - {id: sink, type: Sink}",
        "  - [source, cut, sink]",
    );
    let kinds = plain.replace(
        "mtbf: 17min, mttr: 123s",
        "stops: [{stop: failure, every: {calendar_time: 17min}, duration: 123s}]",
    );
    let (plain, kinds) = (run(&plain, 1), run(&kinds, 1));
    assert!(states(&plain, "cut").len() > 100);
    assert_eq!(states(&plain, "cut"), states(&kinds, "cut"));
    assert_eq!(plain.delivered(), kinds.delivered());
}

/// `cut` with the stop `power` on a calendar whose working time is `[0, 16 h)`,
/// `[24 h, 40 h)`.
fn on_a_calendar(every: &str, failures: &str, repairs: &str) -> Vec<String> {
    let failures = if failures.is_empty() {
        String::new()
    } else {
        format!(", failures: {failures}")
    };
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: test}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00+01:00\", horizon: 40h}}\n\
         components:\n  - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon, tue], \
         from: \"06:00\", to: \"22:00\"}}]}}\n  - {{id: source, type: Source}}\n  \
         - {{id: cut, type: Machine, cycle_time: 1min, stops: [{{stop: power, every: {every}, \
         duration: 30min}}]}}\n  - {{id: sink, type: Sink}}\n\
         flow: [[source, cut, sink]]\n\
         shifts: [{{calendar: day, applies_to: [cut], work: pause, repairs: {repairs}{failures}}}]\n"
    );
    steps(&run(&yaml, 1), "cut")
}

/// Working time ends at 16 h in a stop that began at 15 h 50 min.
#[test]
fn a_stop_that_working_time_cuts_is_noted_in_its_parts() {
    let every = "{calendar_time: 950min}";
    // It stands still over night, with 20 min left.
    assert_eq!(
        on_a_calendar(every, "continue", "pause"),
        [
            "950min power begins",
            "16h power pauses",
            "1d power goes on",
            "1460min power ends"
        ]
    );
    // It runs on, and ends at 16 h 20 min; the next is due 15 h 50 min later.
    assert_eq!(
        on_a_calendar(every, "continue", "continue"),
        [
            "950min power begins",
            "16h power pauses",
            "980min power ends",
            "1930min power begins",
            "1960min power ends"
        ]
    );
}

/// A stop outside working time is no stop of the station, unless it reaches into it.
#[test]
fn a_stop_outside_working_time_is_not_noted() {
    // Due at 17 h, over at 17.5 h; due again at 34.5 h.
    let every = "{calendar_time: 17h}";
    assert_eq!(
        on_a_calendar(every, "continue", "continue"),
        ["2070min power begins", "35h power ends"]
    );
    // Due at 17 h, it waits for working time.
    assert_eq!(
        on_a_calendar(every, "continue", "pause"),
        ["1d power begins", "1470min power ends"]
    );
    // The clock stands still at night: 16 h of the first day and 1 h of the second.
    assert_eq!(
        on_a_calendar(every, "pause", "pause"),
        ["25h power begins", "1530min power ends"]
    );
    // Due as working time ends, and over before the morning. The clock stands still at
    // night, so the next is due as the run ends.
    let none: [&str; 0] = [];
    assert_eq!(
        on_a_calendar("{calendar_time: 16h}", "pause", "continue"),
        none
    );
    // Over as working time ends: it ends first, so nothing is left for the morning.
    assert_eq!(
        on_a_calendar("{calendar_time: 930min}", "continue", "pause"),
        [
            "930min power begins",
            "16h power ends",
            "1890min power begins",
            "32h power ends"
        ]
    );
    // Running time never counts at night: `failures` has nothing to say.
    assert_eq!(
        on_a_calendar("{running_time: 17h}", "", "pause"),
        ["25h power begins", "1530min power ends"]
    );
}

/// A stop of one station of a paced Line stops the Line; one that is planned makes it
/// `stopped`, a breakdown `down`.
#[test]
fn a_line_stops_with_its_station() {
    let line = |planned: &str| {
        let r = run(
            &document(
                "12min",
                &format!(
                    "  - {{id: source, type: Source}}\n  \
                     - {{id: a, type: Machine, cycle_time: 50s, stops: [{{stop: tool-change, \
                     every: {{cycles: 5}}, duration: 3min{planned}}}]}}\n  \
                     - {{id: b, type: Machine, cycle_time: 50s}}\n  \
                     - {{id: pair, type: Line, stations: [a, b], takt: 1min}}\n  \
                     - {{id: sink, type: Sink}}"
                ),
                "  - [source, a, b, sink]",
            ),
            1,
        );
        let mut states: Vec<LineState> = Vec::new();
        for (_, message) in notes(&r, "pair") {
            if let FlowMessage::LineState(state) = message {
                states.push(state);
            }
        }
        (steps(&r, "a"), states)
    };
    let (steps, states) = line(", planned: true");
    // The fifth cycle ends 50 s into the fifth takt.
    assert_eq!(
        steps[..2],
        ["290s tool-change begins", "470s tool-change ends"]
    );
    assert!(states.contains(&LineState::Stopped), "{states:?}");
    assert!(!states.contains(&LineState::Down), "{states:?}");
    let (steps, states) = line("");
    assert_eq!(steps.len(), 2);
    assert!(states.contains(&LineState::Down), "{states:?}");
    assert!(!states.contains(&LineState::Stopped), "{states:?}");
}

/// Every station takes `stops`.
#[test]
fn every_station_has_them() {
    let stops = "stops: [{stop: jam, every: {cycles: 3}, duration: 1min}]";
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
         materials: [{{id: panel, unit: parts}}, {{id: board, unit: parts}}]\n\
         components:\n  - {{id: source, type: Source, material: panel}}\n  \
         - {{id: cut, type: Split, takes: panel, gives: [{{material: board, qty: 2 parts}}], \
         cycle_time: 1min, {stops}}}\n  \
         - {{id: check, type: Inspection, inspection_time: 20s, {stops}}}\n  \
         - {{id: sink, type: Sink}}\nflow: [[source, cut, check, sink]]\n"
    );
    let r = run(&yaml, 1);
    for station in ["cut", "check"] {
        assert!(steps(&r, station).len() > 4, "{station}");
    }
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
         materials: [{{id: part, unit: parts}}]\n\
         products: [{{id: unit, bom: [{{material: part, qty: 2 parts}}]}}]\n\
         components:\n  - {{id: source, type: Source, material: part}}\n  \
         - {{id: join, type: Assembly, produces: unit, cycle_time: 1min, {stops}}}\n  \
         - {{id: sink, type: Sink}}\nflow: [[source, join, sink]]\n"
    );
    assert_eq!(
        steps(&run(&yaml, 1), "join")[..3],
        ["3min jam begins", "4min jam ends", "7min jam begins"]
    );
}

/// A kind draws from streams with its name: another kind beside it, or its place in the
/// list, changes nothing for it.
#[test]
fn a_kind_draws_from_streams_of_its_own() {
    let jam = "{stop: jam, every: {running_time: {dist: exponential, mean: 9min}}, \
               duration: {dist: exponential, mean: 1min}}";
    let first = |stops: &str| {
        let r = run(&cut("8h", "", stops), 7);
        let steps = steps(&r, "cut");
        let mut jams = steps.into_iter().filter(|step| step.contains("jam"));
        // When it begins and when it ends: a draw from each of its two streams.
        [jams.next().unwrap(), jams.next().unwrap()]
    };
    let rare = "{stop: rare, every: {calendar_time: 7h}, duration: 1min}";
    assert_eq!(first(jam), first(&format!("{jam}, {rare}")));
    assert_eq!(first(jam), first(&format!("{rare}, {jam}")));
}

/// What the page and the results read: the name of a kind once, before anything happens.
#[test]
fn the_names_are_noted_once() {
    let r = run(
        &cut(
            "1h",
            "",
            "{stop: jam, every: {cycles: 3}, duration: 1min, planned: false}, \
             {stop: tool-change, every: {cycles: 5}, duration: 1min, planned: true}",
        ),
        1,
    );
    let mut names = notes(&r, "cut");
    names.retain(|(_, message)| matches!(message, FlowMessage::StationStopName { .. }));
    assert!(names.iter().all(|(time, _)| *time == SimTime::START));
    let names: Vec<FlowMessage> = names.into_iter().map(|(_, message)| message).collect();
    let name = |stop, planned, name: &str| FlowMessage::StationStopName {
        stop,
        planned,
        name: name.to_owned(),
    };
    assert_eq!(names, [name(0, false, "jam"), name(1, true, "tool-change")]);
}

/// `stops` beside `mtbf`: the error names both keys, and its example loads.
#[test]
fn stops_replace_mtbf() {
    let yaml = cut(
        "1h",
        ", mtbf: 1h, mttr: 1min",
        "{stop: jam, every: {cycles: 3}, duration: 1min}",
    );
    let errors = try_load(&yaml).unwrap_err();
    let kinds: Vec<_> = errors.iter().map(taktsim_model::LoadError::kind).collect();
    assert_eq!(kinds.len(), 1, "{errors}");
    assert!(matches!(kinds[0], LoadErrorKind::NotAllowed { .. }));
    assert!(
        errors.to_string().contains("`stops` and `mtbf`"),
        "{errors}"
    );
    let example = kinds[0].example().unwrap();
    let fixed: String = yaml
        .lines()
        .map(|line| {
            if line.contains("id: cut") {
                format!("  - {example}\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    load(
        &fixed
            .replace("source, cut, sink", "source, weld, sink")
            .replace("id: cut", "id: weld"),
    );
}

/// One error says what to do: an Inspection with `stops` and `mttr` alone is not told to
/// add `mtbf` too, and a number of cycles below 1 is told what is allowed.
#[test]
fn a_wrong_kind_of_stop_has_one_error() {
    let jam = "{stop: jam, every: {cycles: 3}, duration: 1min}";
    let inspection = cut("1h", ", mttr: 1min", jam).replace(
        "type: Machine, cycle_time",
        "type: Inspection, inspection_time",
    );
    let machine = cut("1h", ", mttr: 1min", jam);
    let negative = cut("1h", "", &jam.replace("cycles: 3", "cycles: -1"));
    for (yaml, said) in [
        (inspection, "`stops` alone"),
        (machine, "`stops` alone"),
        (negative, "at least 1 cycle between two stops"),
    ] {
        let errors = try_load(&yaml).unwrap_err();
        let allowed: Vec<_> = errors.iter().map(|error| error.kind().allowed()).collect();
        assert_eq!(allowed.len(), 1, "{errors}");
        assert!(allowed[0].as_ref().unwrap().contains(said), "{errors}");
    }
}

/// How a kind counts, with its number.
#[derive(Debug, Clone, Copy)]
enum Every {
    Calendar(u64),
    Running(u64),
    Cycles(u64),
}

fn every() -> impl Strategy<Value = Every> {
    prop_oneof![
        (30_u64..900).prop_map(Every::Calendar),
        (30_u64..900).prop_map(Every::Running),
        (1_u64..20).prop_map(Every::Cycles),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever its kinds: one stop at a time; the station is `down` or `stopped` exactly
    /// while one is under way, as the kind says; between two stops of a kind lies at least
    /// what it counts; and units are neither lost nor made.
    #[test]
    fn stops_take_turns(
        kinds in prop::collection::vec((every(), 1_u64..200, any::<bool>()), 1..5),
        capacity in 1_u32..4,
        arrivals in 20_u64..120,
        seed in 0_u64..1000,
    ) {
        let mut list = Vec::new();
        for (i, (every, lasts, planned)) in kinds.iter().enumerate() {
            let every = match every {
                Every::Calendar(s) => format!("calendar_time: {{dist: uniform, min: {s}s, max: {}s}}", s + 60),
                Every::Running(s) => format!("running_time: {{dist: uniform, min: {s}s, max: {}s}}", s + 60),
                Every::Cycles(n) => format!("cycles: {n}"),
            };
            list.push(format!("{{stop: k{i}, every: {{{every}}}, duration: {lasts}s, planned: {planned}}}"));
        }
        let yaml = document(
            "3h",
            &format!(
                "  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: {arrivals}s}}}}\n  \
                 - {{id: cut, type: Machine, cycle_time: 45s, capacity: {capacity} parts, stops: [{}]}}\n  \
                 - {{id: sink, type: Sink}}",
                list.join(", ")
            ),
            "  - [source, cut, sink]",
        );
        let r = run(&yaml, seed);
        check_records(&r);
        // The state at each instant, against the stop under way.
        let id = r.id("cut");
        let mut under_way: Option<u16> = None;
        let mut ended: Vec<Option<(SimTime, u64)>> = vec![None; kinds.len()];
        let mut cycles = 0;
        for record in &r.records {
            if let Record::Event { target, message: FlowMessage::CycleDone { .. }, .. } = record
                && *target == id
            {
                prop_assert!(under_way.is_none(), "a cycle ends during a stop");
                cycles += 1;
            }
            let Record::Note { time, by, message } = record else {
                continue;
            };
            if *by != id {
                continue;
            }
            if let FlowMessage::StationStop { stop, step: StopStep::Begins } = message {
                prop_assert_eq!(under_way.replace(*stop), None);
                let kind = usize::from(*stop);
                let (since, before) = ended[kind].unwrap_or((SimTime::START, 0));
                let passed = time.checked_duration_since(since).unwrap().as_secs_f64();
                match kinds[kind].0 {
                    #[allow(clippy::cast_precision_loss)] // Seconds of an hour.
                    Every::Calendar(s) | Every::Running(s) => prop_assert!(passed >= s as f64),
                    Every::Cycles(n) => prop_assert_eq!(cycles - before, n),
                }
            } else if let FlowMessage::StationStop { stop, step: StopStep::Ends } = message {
                prop_assert_eq!(under_way.take(), Some(*stop));
                ended[usize::from(*stop)] = Some((*time, cycles));
            } else if let FlowMessage::MachineState(note) = message {
                let expected = under_way.map(|stop| if kinds[usize::from(stop)].2 {
                    MachineState::Stopped
                } else {
                    MachineState::Down
                });
                let found = [MachineState::Stopped, MachineState::Down]
                    .contains(&note.state)
                    .then_some(note.state);
                prop_assert_eq!(found, expected);
            }
        }
    }
}

/// A kind of stop is named by its name in an override, and gives the model that the same
/// edit of the file gives (ADR-0038 §7).
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn an_override_names_a_kind_of_stop_by_its_name() {
    let jam = "{stop: jam, every: {running_time: 10min}, duration: 2min}";
    let tool = "{stop: tool, every: {cycles: 15}, duration: 5min, planned: true}";
    let text = cut("1h", "", &format!("{jam}, {tool}"));
    let set = |set: &str| {
        let overrides = parse_overrides(&[set]).unwrap();
        Loader::new(support::registry().catalog())
            .with_overrides(&overrides)
            .load_str(&text, Format::Yaml)
    };
    for (path, edited) in [
        (
            "components.cut.stops.tool.every.cycles=20",
            text.replace("cycles: 15", "cycles: 20"),
        ),
        (
            "components.cut.stops.jam.planned=true",
            text.replace("duration: 2min", "duration: 2min, planned: true"),
        ),
        (
            "components.cut.stops.jam={stop: block, every: {cycles: 3}, duration: 1min}",
            text.replace(jam, "{stop: block, every: {cycles: 3}, duration: 1min}"),
        ),
    ] {
        assert_eq!(set(path).unwrap().hash(), load(&edited).hash(), "{path}");
    }
    let refused = |path: &str| {
        let errors = set(path).unwrap_err();
        let error = errors.iter().next().unwrap();
        (
            error.kind().name(),
            error.path().to_string(),
            error.kind().allowed(),
            error.kind().example(),
        )
    };
    assert_eq!(
        refused("components.cut.stops.blade.duration=1min"),
        (
            "set.no_such_key",
            "(document)".to_owned(),
            Some("jam, tool".to_owned()),
            Some("components.cut.stops.jam.duration=1min".to_owned())
        )
    );
    // A wrong value is refused at its place in the file.
    assert_eq!(
        refused("components.cut.stops.tool.every.cycles=0").1,
        "components[1].stops[1].every.cycles"
    );
}
