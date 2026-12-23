//! A Line whose stations change over together (ADR-0058). Every time is worked out by hand.

use std::fmt::Write as _;

use proptest::prelude::*;
use taktsim_components::{FlowMessage, LineState, MachineState};
use taktsim_core::ComponentId;
use taktsim_trace::Record;
use taktsim_units::SimTime;

use crate::support::{Run, document, run};
use crate::{arrived, states, stops};

/// Two units of `plain` and one of `rush`, over and over, through `p` and `q`, whose line
/// changes over in 60 s; `line` adds to its keys, `q` to those of the second station.
fn two(horizon: &str, p: &str, q: &str, line: &str) -> String {
    document(
        horizon,
        &format!(
            "  - {{id: src, type: Source, sequence: [plain, plain, rush]}}\n  \
             - {{id: p, type: Machine, {p}}}\n  - {{id: q, type: Machine, {q}}}\n  \
             - {{id: line, type: Line, stations: [p, q], setup: {{per_variant: 1min}}{line}}}\n  \
             - {{id: end, type: Sink}}"
        ),
        "  - [src, p, q, end]",
    )
}

/// The states of the Machine `name`, as `time state`, in order, without those it leaves
/// at the instant it enters them.
fn machine_states(r: &Run, name: &str) -> Vec<String> {
    let id = r.id(name);
    let mut notes: Vec<(SimTime, MachineState)> = Vec::new();
    for record in &r.records {
        if let Record::Note {
            time,
            by,
            message: FlowMessage::MachineState(note),
        } = record
            && *by == id
        {
            notes.pop_if(|(at, _)| at == time);
            if notes.last().is_none_or(|(_, last)| *last != note.state) {
                notes.push((*time, note.state));
            }
        }
    }
    let text = |(time, state): (SimTime, MachineState)| format!("{time} {}", state.as_str());
    notes.into_iter().map(text).collect()
}

/// When each component noted a changeover, as `time name from to`.
fn changeovers(r: &Run) -> Vec<String> {
    let mut all = Vec::new();
    for record in &r.records {
        if let Record::Note {
            time,
            by,
            message: FlowMessage::Changeover { from, to },
        } = record
        {
            all.push(format!(
                "{time} {} {} {}",
                r.name(*by),
                from.get(),
                to.get()
            ));
        }
    }
    all
}

/// `p` takes `a` at 5 s and is free at 9 s, when `b` waits since 6 s and `c` since 7 s. The
/// line's cheap change to `c` goes first; by the times of `p`, which has none, `b` would.
#[test]
fn minimum_setup_at_the_first_station_ranks_by_the_line() {
    let text = format!(
        "{}control:\n  dispatch: {{p: minimum_setup}}\n",
        document(
            "10s",
            "  - {id: a, type: Source, interarrival: 5s, variants: {a: 100%}}\n  \
             - {id: b, type: Source, interarrival: 6s, variants: {b: 100%}}\n  \
             - {id: c, type: Source, interarrival: 7s, variants: {c: 100%}}\n  \
             - {id: p, type: Machine, cycle_time: 4s}\n  \
             - {id: q, type: Machine, cycle_time: 1s}\n  \
             - {id: line, type: Line, stations: [p, q], setup: {per_variant: 5min, matrix: [{from: a, to: c, time: 1s}]}}\n  \
             - {id: end, type: Sink}",
            "  - {from: [a, b, c], to: p}\n  - [p, q, end]",
        )
    );
    let r = run(&text, 1);
    let from: Vec<_> = r.arrivals("p").iter().map(|e| e.from.clone()).collect();
    assert_eq!(from, ["a", "c"]);
}

/// The rush unit is in p at 30 and waits for the second plain one to leave q at 50. Both
/// change over until 110. The next plain unit waits from 120 to 140.
#[test]
fn the_line_runs_empty_then_changes_over_as_one() {
    let r = run(&two("245s", "cycle_time: 10s", "cycle_time: 20s", ""), 1);
    assert_eq!(
        arrived(&r, "p"),
        ["0s", "10s", "30s", "2min", "210s", "230s"]
    );
    assert_eq!(arrived(&r, "q"), ["10s", "30s", "2min", "210s", "230s"]);
    assert_eq!(arrived(&r, "end"), ["30s", "50s", "140s", "230s"]);
    assert_eq!(
        states(&r, "line"),
        [
            "0s running",
            "50s setup",
            "110s running",
            "140s setup",
            "200s running"
        ]
    );
    assert_eq!(
        machine_states(&r, "p")[..7],
        [
            "0s busy",
            "20s blocked",
            "50s setup",
            "110s busy",
            "2min blocked",
            "140s setup",
            "200s busy"
        ]
    );
    assert_eq!(
        machine_states(&r, "q")[..5],
        [
            "0s starved",
            "10s busy",
            "50s setup",
            "110s starved",
            "2min busy"
        ]
    );
    assert_eq!(
        changeovers(&r),
        [
            "50s line 0 1",
            "50s p 0 1",
            "50s q 0 1",
            "140s line 1 0",
            "140s p 1 0",
            "140s q 1 0"
        ]
    );
    assert_eq!(stops(&r, "line"), [""; 0]);
}

/// On a takt of 30 s the rush unit is in p at 60. The last plain one leaves at 90, and the
/// takt counts from the end of the changeover, at 150. The waiting unit is no overrun.
#[test]
fn a_paced_line_advances_while_it_runs_empty() {
    let r = run(
        &two("5min", "cycle_time: 20s", "cycle_time: 20s", ", takt: 30s"),
        1,
    );
    assert_eq!(arrived(&r, "p"), ["0s", "30s", "1min", "3min", "5min"]);
    assert_eq!(arrived(&r, "end"), ["1min", "90s", "210s"]);
    assert_eq!(
        states(&r, "line"),
        [
            "0s running",
            "90s setup",
            "150s running",
            "210s setup",
            "270s running"
        ]
    );
    assert_eq!(stops(&r, "line"), [""; 0]);
}

/// p is down from 45 to 75, as the line begins to change over: q is done at 110. p begins
/// at 75, is down again from 120 to 150, and is done at 165, when work starts.
#[test]
fn a_breakdown_holds_the_changeover_of_its_station_only() {
    let p = "cycle_time: 10s, mtbf: 45s, mttr: 30s";
    let r = run(&two("170s", p, "cycle_time: 20s", ""), 1);
    assert_eq!(
        machine_states(&r, "p"),
        [
            "0s busy",
            "20s blocked",
            "45s down",
            "75s setup",
            "2min down",
            "150s setup",
            "165s busy"
        ]
    );
    assert_eq!(machine_states(&r, "q")[2..], ["50s setup", "110s starved"]);
    // Without a takt a breakdown is not the line's.
    assert_eq!(
        states(&r, "line"),
        ["0s running", "50s setup", "165s running"]
    );

    // With one it is, and it holds the new takt too: p is down at 90, and at 165 when q
    // has been done for 15 s.
    let p = "cycle_time: 20s, mtbf: 80s, mttr: 30s";
    let r = run(&two("240s", p, "cycle_time: 20s", ", takt: 30s"), 1);
    // The takt of 60 stands still from 80 to 110 and is over at 120.
    assert_eq!(arrived(&r, "end")[..2], ["1min", "2min"]);
    assert_eq!(
        states(&r, "line"),
        [
            "0s running",
            "80s down",
            "110s running",
            "2min setup",
            "3min running",
            "190s down",
            "220s running",
        ]
    );
    assert_eq!(stops(&r, "line"), ["p 80s 110s", "p 190s 220s"]);
    assert_eq!(arrived(&r, "q").last().map(String::as_str), Some("4min"));
}

/// Two units of `plain` and one of `rush` on a line that changes over; `line` is the
/// rest of its keys, and the station `resting` has a break from 3 to 10 min.
fn with_a_break(resting: &str, line: &str) -> Run {
    let text = document(
        "15min",
        &format!(
            "  - {{id: src, type: Source, sequence: [plain, plain, rush]}}\n  \
             - {{id: p, type: Machine, cycle_time: 20s}}\n  \
             - {{id: q, type: Machine, cycle_time: 20s}}\n  \
             - {{id: line, type: Line, stations: [p, q], {line}}}\n  \
             - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon], \
                 from: \"06:00\", to: \"07:20\", breaks: [{{from: \"06:03\", to: \"06:10\"}}]}}]}}\n  \
             - {{id: end, type: Sink}}"
        ),
        &format!(
            "  - [src, p, q, end]\nshifts:\n  \
             - {{calendar: day, applies_to: [{resting}], work: pause}}"
        ),
    )
    .replace(
        "{type: terminating,",
        "{type: terminating, start: \"2026-03-02T06:00:00+01:00\",",
    );
    run(&text, 1)
}

/// The states of the Machine `name` from its first changeover on, three at most.
fn from_the_changeover(r: &Run, name: &str) -> Vec<String> {
    let states = machine_states(r, name).into_iter();
    states
        .skip_while(|state| !state.ends_with(" setup"))
        .take(3)
        .collect()
}

/// The changeover runs from 90 to 180, when the break of `q` starts: it is done, and `p`
/// works from 180. A nanosecond longer, and that is left until the break is over.
#[test]
fn a_changeover_that_ends_as_a_break_starts_is_done() {
    let r = with_a_break("q", "setup: {per_variant: 90s}, takt: 30s");
    assert_eq!(
        from_the_changeover(&r, "p"),
        ["90s setup", "3min busy", "200s blocked"]
    );
    assert_eq!(
        from_the_changeover(&r, "q"),
        ["90s setup", "3min off", "10min starved"]
    );
    let r = with_a_break("q", "setup: {per_variant: 90.000000001s}, takt: 30s");
    assert_eq!(
        from_the_changeover(&r, "p"),
        ["90s setup", "180.000000001s blocked", "600.000000001s busy"]
    );

    // Without a takt the line is empty at 60 s.
    let r = with_a_break("q", "setup: {per_variant: 2min}");
    assert_eq!(
        from_the_changeover(&r, "p"),
        ["1min setup", "3min busy", "200s blocked"]
    );
}

/// `p`, or both stations, start their break at 180 as the changeover ends: the unit starts
/// at 600, when the break is over, with nothing left to change over.
#[test]
fn the_first_station_starts_after_its_own_break() {
    for resting in ["p", "p, q"] {
        let r = with_a_break(resting, "setup: {per_variant: 90s}, takt: 30s");
        assert_eq!(
            from_the_changeover(&r, "p"),
            ["90s setup", "3min off", "10min busy"],
            "{resting}"
        );
    }
}

/// `q` breaks down at 110, as its changeover ends: `p` starts at once.
#[test]
fn a_changeover_that_ends_as_a_breakdown_starts_is_done() {
    let q = "cycle_time: 20s, mtbf: 110s, mttr: 30s";
    let r = run(&two("125s", "cycle_time: 10s", q, ""), 1);
    assert_eq!(
        from_the_changeover(&r, "p"),
        ["50s setup", "110s busy", "2min blocked"]
    );
    assert_eq!(from_the_changeover(&r, "q"), ["50s setup", "110s down"]);
}

/// The Inspection scraps the plain unit at 180, as its break starts: the line is empty, and
/// `p` changes over for the rush unit at once, not at 600 when the break is over. The issue
/// is #254.
#[test]
fn a_unit_scrapped_as_a_break_starts_leaves_the_line_empty() {
    let text = document(
        "15min",
        "  - {id: src, type: Source, sequence: [plain, rush]}\n  \
         - {id: p, type: Machine, cycle_time: 20s}\n  \
         - {id: i, type: Inspection, inspection_time: 160s, scrap_rate: 100%}\n  \
         - {id: line, type: Line, stations: [p, i], setup: {per_variant: 90s}}\n  \
         - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon], \
             from: \"06:00\", to: \"07:20\", breaks: [{from: \"06:03\", to: \"06:10\"}]}]}\n  \
         - {id: end, type: Sink}",
        "  - [src, p, i, end]\nshifts:\n  - {calendar: day, applies_to: [i], work: pause}",
    )
    .replace(
        "{type: terminating,",
        "{type: terminating, start: \"2026-03-02T06:00:00+01:00\",",
    );
    let r = run(&text, 1);
    assert_eq!(
        from_the_changeover(&r, "p"),
        ["3min setup", "270s busy", "290s blocked"]
    );
}

/// Two units of the new variant wait together in a station with room for both, and one
/// changeover serves them.
#[test]
fn units_behind_the_waiting_one_wait_too() {
    let yaml = two(
        "2min",
        "cycle_time: 10s, capacity: 2 parts",
        "cycle_time: 20s, capacity: 2 parts",
        "",
    )
    .replace("[plain, plain, rush]", "[plain, rush, rush]");
    let r = run(&yaml, 1);
    // plain: p to 10, q to 30. Two rush units: p from 90 to 100, q to 120.
    assert_eq!(arrived(&r, "q"), ["10s", "100s", "100s"]);
    assert_eq!(arrived(&r, "end"), ["30s", "2min", "2min"]);
    assert_eq!(states(&r, "line")[1..3], ["30s setup", "90s running"]);
}

/// A change that costs nothing is none: the matrix lists `rush` to `plain` with 0 s, so
/// that unit starts at once behind the last of the old variant.
#[test]
fn a_change_of_0s_does_not_empty_the_line() {
    let yaml = two("200s", "cycle_time: 10s", "cycle_time: 20s", "").replace(
        "per_variant: 1min",
        "per_variant: 1min, matrix: [{from: rush, to: plain, time: 0s}]",
    );
    let r = run(&yaml, 1);
    // As above to 120, where the next plain unit begins at once.
    assert_eq!(arrived(&r, "q"), ["10s", "30s", "2min", "140s", "160s"]);
    assert_eq!(
        changeovers(&r)[..3],
        ["50s line 0 1", "50s p 0 1", "50s q 0 1"]
    );
}

/// What stands at one place of a generated line.
#[derive(Debug, Clone)]
enum Place {
    /// A Machine, or an Assembly if the part it joins comes every so many seconds.
    Station {
        joins: Option<u32>,
    },
    Buffer,
    /// An Inspection, which sends units back to the first station if it `reworks`.
    Inspection {
        reworks: bool,
    },
}

#[derive(Debug, Clone)]
struct Member {
    place: Place,
    cycle: String,
    capacity: u32,
    failures: Option<(u32, u32)>,
    rests: bool,
}

#[derive(Debug, Clone)]
struct Joint {
    members: Vec<Member>,
    takt: Option<u32>,
    setup: u32,
    every: Option<u32>,
    behind: Option<u32>,
}

impl Joint {
    /// The generated line within the rules: a takt takes stations with room for one, and a
    /// unit that is sent back must not have been joined on the way.
    fn within_the_rules(mut members: Vec<Member>, takt: Option<u32>) -> Vec<Member> {
        let mut reworks = false;
        for (n, member) in members.iter_mut().enumerate() {
            let is_station = matches!(member.place, Place::Station { .. });
            if (n == 0 || takt.is_some()) && !is_station {
                member.place = Place::Station { joins: None };
            }
            if takt.is_some() {
                member.capacity = 1;
            }
            reworks |= matches!(member.place, Place::Inspection { reworks: true });
        }
        for member in members.iter_mut().skip(1).filter(|_| reworks) {
            if let Place::Station { joins } = &mut member.place {
                *joins = None;
            }
        }
        members
    }

    fn yaml(&self) -> String {
        let names: Vec<String> = (0..self.members.len()).map(|n| format!("m{n}")).collect();
        let joins: Vec<usize> = (0..names.len())
            .filter(|n| matches!(self.members[*n].place, Place::Station { joins: Some(_) }))
            .collect();
        let mut lists = String::new();
        let mut material = "";
        if !joins.is_empty() {
            material = ", material: body";
            lists.push_str(
                "materials:\n  - {id: body, unit: parts}\n  - {id: part, unit: parts}\nproducts:\n",
            );
            let mut main = "body".to_owned();
            for n in joins {
                let _ = writeln!(
                    lists,
                    "  - {{id: u-m{n}, bom: [{{material: {main}, qty: 1 parts}}, \
                     {{material: part, qty: 1 parts}}]}}"
                );
                main = format!("u-m{n}");
            }
        }
        let every = self.every.map_or(String::new(), |mean| {
            format!(", interarrival: {{dist: exponential, mean: {mean}s}}")
        });
        let mut components = format!(
            "  - {{id: src, type: Source, variants: {{plain: 80%, rush: 20%}}{every}{material}}}\n"
        );
        let mut supplies = String::new();
        for (id, m) in names.iter().zip(&self.members) {
            let failures = m.failures.map_or(String::new(), |(up, down)| {
                format!(
                    ", mtbf: {{dist: exponential, mean: {up}s}}, \
                     mttr: {{dist: exponential, mean: {down}s}}"
                )
            });
            let capacity = format!("capacity: {} parts", m.capacity);
            let entry = match &m.place {
                Place::Buffer => format!("Buffer, {capacity}"),
                Place::Inspection { reworks } => {
                    let back = if *reworks {
                        ", rework_rate: 20%, rework_to: m0"
                    } else {
                        ""
                    };
                    format!(
                        "Inspection, inspection_time: {}, {capacity}, scrap_rate: 10%{back}{failures}",
                        m.cycle
                    )
                }
                Place::Station { joins: None } => {
                    format!("Machine, cycle_time: {}, {capacity}{failures}", m.cycle)
                }
                Place::Station { joins: Some(every) } => {
                    let _ = writeln!(
                        components,
                        "  - {{id: for-{id}, type: Source, material: part, interarrival: {every}s}}"
                    );
                    let _ = writeln!(supplies, "  - [for-{id}, {id}]");
                    format!(
                        "Assembly, produces: u-{id}, cycle_time: {}, {capacity}{failures}",
                        m.cycle
                    )
                }
            };
            let _ = writeln!(components, "  - {{id: {id}, type: {entry}}}");
        }
        let takt = self.takt.map_or(String::new(), |t| format!(", takt: {t}s"));
        let _ = writeln!(
            components,
            "  - {{id: line, type: Line, stations: [{}], setup: {{per_variant: {}s}}{takt}}}",
            names.join(", "),
            self.setup
        );
        let mut exit = "end";
        if let Some(cycle) = self.behind {
            let _ = writeln!(
                components,
                "  - {{id: behind, type: Machine, cycle_time: {cycle}s}}"
            );
            exit = "behind, end";
        }
        let (calendar, shifts) = self.shifts(&names);
        components.push_str(calendar);
        format!(
            "format: \"1.0\"\nmodel: {{name: test}}\n\
             experiment: {{type: terminating, start: \"2026-03-02T06:00:00+01:00\", horizon: 2h}}\n\
             {lists}components:\n{components}  - {{id: end, type: Sink}}\n\
             flow:\n  - [src, {}, {exit}]\n{supplies}{shifts}",
            names.join(", ")
        )
    }

    /// The calendar and the shifts of the stations that rest.
    fn shifts(&self, names: &[String]) -> (&'static str, String) {
        let resting = |fails: bool| -> Vec<&str> {
            let rests = |m: &Member| {
                m.rests && !matches!(m.place, Place::Buffer) && m.failures.is_some() == fails
            };
            let chosen = names.iter().zip(&self.members).filter(|(_, m)| rests(m));
            chosen.map(|(id, _)| id.as_str()).collect()
        };
        let mut shifts = String::new();
        for (fails, keys) in [(false, ""), (true, ", failures: pause, repairs: continue")] {
            let ids = resting(fails);
            if !ids.is_empty() {
                let _ = writeln!(
                    shifts,
                    "  - {{calendar: day, applies_to: [{}], work: pause{keys}}}",
                    ids.join(", ")
                );
            }
        }
        if shifts.is_empty() {
            return ("", shifts);
        }
        shifts.insert_str(0, "shifts:\n");
        (
            "  - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon], \
                 from: \"06:05\", to: \"07:20\", breaks: [{from: \"06:20\", to: \"06:30\"}], \
                 planned_stops: [{stop: clean, window: {from: \"06:40\", to: \"07:10\"}, \
                 duration: 7min, counts_as: loss}]}]}\n",
            shifts,
        )
    }
}

prop_compose! {
    fn member()(
        place in prop_oneof![
            3 => proptest::option::weighted(0.3, 10_u32..100).prop_map(|joins| Place::Station { joins }),
            1 => Just(Place::Buffer),
            1 => any::<bool>().prop_map(|reworks| Place::Inspection { reworks }),
        ],
        mean in 5_u32..60,
        kind in 0..3,
        capacity in 1_u32..4,
        failures in proptest::option::weighted(0.3, (100_u32..2000, 1_u32..300)),
        rests in proptest::bool::weighted(0.3),
    ) -> Member {
        let cycle = match kind {
            0 => format!("{mean}s"),
            1 => format!("{{dist: exponential, mean: {mean}s}}"),
            _ => "{dist: uniform, min: 0s, max: 0.000000001s}".to_owned(),
        };
        Member { place, cycle, capacity, failures, rests }
    }
}

prop_compose! {
    fn joint()(
        members in proptest::collection::vec(member(), 2..6),
        takt in proptest::option::weighted(0.4, 20_u32..80),
        setup in 1_u32..200,
        every in proptest::option::of(20_u32..200),
        behind in proptest::option::of(20_u32..100),
    ) -> Joint {
        Joint { members: Joint::within_the_rules(members, takt), takt, setup, every, behind }
    }
}

/// Counts in `units` what each station holds, and in `worked` the variant of each unit the
/// first one passed on.
fn count_units(
    r: &Run,
    record: &Record<FlowMessage>,
    position: impl Fn(ComponentId) -> Option<usize>,
    units: &mut [u32],
    worked: &mut Vec<u16>,
) {
    match record {
        Record::Event {
            from,
            target,
            message: message @ (FlowMessage::Arrive(attrs) | FlowMessage::Return(attrs)),
            ..
        } if !r.name(*from).starts_with("for-") => {
            if let Some(from) = position(*from) {
                units[from] = units[from].saturating_sub(1);
                if from == 0 {
                    worked.push(attrs.variant.get());
                }
            }
            if let Some(to) = position(*target)
                && matches!(message, FlowMessage::Arrive(_))
            {
                units[to] += 1;
            }
        }
        Record::ItemDisposed {
            by, how: disposal, ..
        } => {
            if let Some(n) = position(*by)
                && *disposal == taktsim_core::Disposal::Scrapped
            {
                units[n] -= 1;
            }
        }
        Record::Event { .. }
        | Record::ItemCreated { .. }
        | Record::Note { .. }
        | Record::Decision { .. } => {}
    }
}

/// Recounts the changeovers of a line from its trace: each begins as soon as the first
/// station waits and no unit is behind it; every station takes the whole time, but for its
/// own breaks and breakdowns; none works before the last is done, and then the first does
/// at once; and there is one for each change of variant.
fn check(r: &Run, joint: &Joint) {
    let count = joint.members.len();
    let position = |id: ComponentId| {
        let n: usize = r.name(id).strip_prefix('m')?.parse().ok()?;
        (n < count).then_some(n)
    };
    let changes = |n: usize| matches!(joint.members[n].place, Place::Station { .. });
    let line = r.id("line");
    let time = u64::from(joint.setup) * 1_000_000_000;
    let mut units = vec![0_u32; count];
    let mut at_work = vec![MachineState::Idle; count];
    // What each station still has to do of the changeover under way.
    let mut left: Option<Vec<u64>> = None;
    let mut wanted = false;
    let mut noted = LineState::Empty;
    let (mut pairs, mut worked) = (Vec::new(), Vec::new());
    let mut before = SimTime::START;
    for instant in r.records.chunk_by(|a, b| a.time() == b.time()) {
        let now = instant[0].time();
        if let Some(left) = &mut left {
            for (left, state) in left.iter_mut().zip(&at_work) {
                if *state == MachineState::Setup {
                    *left -= now.as_nanos() - before.as_nanos();
                }
            }
        }
        before = now;
        let over = left
            .as_ref()
            .is_some_and(|left| left.iter().all(|n| *n == 0));
        if over {
            left = None;
            wanted = false;
        }
        let mut first_worked = false;
        for record in instant {
            count_units(r, record, position, &mut units, &mut worked);
            match record {
                Record::Event {
                    from,
                    message: FlowMessage::SetupWanted { .. },
                    ..
                } => {
                    assert_eq!(position(*from), Some(0));
                    wanted = true;
                }
                Record::Note { by, message, .. } => match (message, position(*by)) {
                    (FlowMessage::MachineState(note), Some(n)) => {
                        let busy = note.state == MachineState::Busy;
                        first_worked |= n == 0 && busy;
                        assert!(left.is_none() || !busy, "{now}: m{n} works");
                        at_work[n] = note.state;
                    }
                    (FlowMessage::Changeover { from, to }, None) if *by == line => {
                        assert!(left.is_none() && wanted, "{now}");
                        assert_eq!(units[1..].iter().sum::<u32>(), 0, "{now}: {units:?}");
                        assert_ne!(at_work[0], MachineState::Busy, "{now}");
                        left = Some((0..count).map(|n| u64::from(changes(n)) * time).collect());
                        pairs.push((from.get(), to.get()));
                    }
                    (FlowMessage::LineState(state), None) => noted = *state,
                    _ => {}
                },
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Decision { .. } => {}
            }
        }
        let others: u32 = units[1..].iter().sum();
        assert!(
            left.is_some() || !wanted || others > 0,
            "{now}: a changeover is due"
        );
        if over && !at_rest(at_work[0]) {
            assert!(first_worked, "{now}: the first station starts");
        }
        let shown = matches!(noted, LineState::Setup);
        let hidden = matches!(noted, LineState::Off | LineState::Stopped | LineState::Down);
        assert!(shown == left.is_some() || hidden, "{now}: {noted:?}");
        assert!(noted != LineState::Empty || others == 0, "{now}: {units:?}");
    }
    worked.dedup();
    let expected: Vec<(u16, u16)> = worked.windows(2).map(|w| (w[0], w[1])).collect();
    assert!(pairs.starts_with(&expected), "{pairs:?} for {expected:?}");
    assert!(
        pairs.len() <= expected.len() + 1,
        "{pairs:?} for {expected:?}"
    );
}

fn at_rest(state: MachineState) -> bool {
    use MachineState::{Down, Off, Stopped};
    matches!(state, Down | Off | Stopped)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn every_change_of_variant_is_one_changeover_of_an_empty_line(
        joint in joint(),
        seed in any::<u64>(),
    ) {
        check(&run(&joint.yaml(), seed), &joint);
    }
}
