//! People who are missing by chance (ADR-0074 §6): against draws made here from the same
//! streams, shift by shift, and against the stated share over many shifts.

mod support;

use std::collections::BTreeMap;

use proptest::prelude::*;
use support::{Run, check_records, run};
use taktsim_components::{FlowMessage, PersonState};
use taktsim_core::random::{Stream, StreamKey};
use taktsim_trace::Record;
use taktsim_units::SimTime;

const HOUR: u64 = 3_600_000_000_000;

/// `fitters` on a shift from 06:00 to 14:00 every day, from midnight of Monday 2 March 2026
/// over `days`, and two machines that always have work, each with a stop of `stop`.
fn line(days: u64, group: &str, work: &str, stop: &str, exceptions: &str) -> String {
    let machine = |id: &str| {
        format!(
            "  - {{id: {id}-in, type: Source}}\n  - {{id: {id}, type: Machine, cycle_time: \
             1h, stops: [{{stop: jam, by: fitters, {stop}}}]}}\n  - {{id: {id}-out, type: \
             Sink}}\n"
        )
    };
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, start: \
         \"2026-03-02T00:00:00+01:00\", horizon: {days}d}}\ncomponents:\n  - {{id: fitters, \
         type: Operator, {group}}}\n  - {{id: day, type: ShiftCalendar, pattern: [{{shift: \
         early, days: [mon, tue, wed, thu, fri, sat, sun], from: \"06:00\", to: \
         \"14:00\"}}]}}\n{}{}flow: [[a-in, a, a-out], [b-in, b, b-out]]\nshifts: \
         [{{calendar: day, applies_to: [fitters], work: {work}}}]\n{exceptions}",
        machine("a"),
        machine("b")
    )
}

const NEVER: &str = "every: {calendar_time: 20000h}, duration: 1min";

/// Who of `people` is missing in each of `days` shifts, drawn here: one draw per person and
/// shift, from a stream of their own. Without a length each shift is drawn alone; with one,
/// somebody away comes back with one in `length`, and as many leave.
fn drawn(seed: u64, people: u16, days: u64, share: f64, length: Option<f64>) -> Vec<Vec<bool>> {
    let mut shifts = vec![Vec::new(); usize::try_from(days).unwrap_or(0)];
    for person in 1..=people {
        let key = StreamKey::new("fitters", &format!("missing/{person}"));
        let mut stream = Stream::new(seed, key);
        let mut away = None;
        for shift in &mut shifts {
            let chance = match (away, length) {
                (None, _) | (_, None) => share,
                (Some(true), Some(length)) => 1.0 - 1.0 / length,
                (Some(false), Some(length)) => share / (length * (1.0 - share)),
            };
            let now = stream.next_open01() < chance;
            shift.push(now);
            away = Some(now);
        }
    }
    shifts
}

fn count(shift: &[bool]) -> usize {
    shift.iter().filter(|away| **away).count()
}

/// How many of `fitters` are in each state at the end of each instant.
fn states(r: &Run) -> Vec<(SimTime, BTreeMap<PersonState, usize>)> {
    let id = r.id("fitters");
    let mut now: BTreeMap<u16, PersonState> = BTreeMap::new();
    let mut all: Vec<(SimTime, BTreeMap<PersonState, usize>)> = Vec::new();
    for record in &r.records {
        if let Record::Note {
            time,
            by,
            message: FlowMessage::PersonState(note),
        } = record
            && *by == id
        {
            now.insert(note.person, note.state);
            let mut counts = BTreeMap::new();
            for state in now.values() {
                *counts.entry(*state).or_insert(0) += 1;
            }
            all.pop_if(|(at, _)| at == time);
            all.push((*time, counts));
        }
    }
    all
}

/// How many are missing an hour into each shift of `days`, when nobody has a task.
fn missing(r: &Run, days: u64) -> Vec<usize> {
    let states = states(r);
    (0..days)
        .map(|day| {
            let at = SimTime::from_nanos((day * 24 + 7) * HOUR);
            let now = states.iter().rfind(|(time, _)| *time <= at);
            now.map_or(0, |(_, counts)| {
                counts.get(&PersonState::Missing).copied().unwrap_or(0)
            })
        })
        .collect()
}

/// The run draws as this file does, and a number that `exceptions` state holds on its date
/// without changing the draws of any other.
#[test]
fn who_is_missing_follows_the_draws() {
    let few = "people: 4, missing: 30%";
    let long = "people: 4, missing: {share: 30%, shifts: 4}";
    for (group, length) in [(few, None), (long, Some(4.0))] {
        let by_hand: Vec<usize> = drawn(11, 4, 40, 0.3, length)
            .iter()
            .map(|shift| count(shift))
            .collect();
        assert!(by_hand.iter().any(|missing| *missing > 1), "{by_hand:?}");
        let r = run(&line(40, group, "pause", NEVER, ""), 11);
        check_records(&r);
        assert_eq!(missing(&r, 40), by_hand, "{group}");
        let stated = "exceptions: [{date: \"2026-03-04\", group: fitters, missing: 0}, {date: \
                      \"2026-03-06\", group: fitters, missing: 4}]\n";
        let mut by_hand = by_hand;
        (by_hand[2], by_hand[4]) = (0, 4);
        let r = run(&line(40, group, "pause", NEVER, stated), 11);
        assert_eq!(missing(&r, 40), by_hand, "{group}");
    }
}

/// A run that starts in an extra shift, before any usual one: those of the first usual shift
/// are missing in it, so that the share holds there too.
#[test]
fn an_extra_shift_before_the_first_has_its_draw() {
    let entry = "exceptions: [{date: \"2026-03-02\", calendar: day, shift: early, extra: true}]\n";
    for seed in 1..20 {
        let yaml = line(3, "people: 4, missing: 50%", "pause", NEVER, entry);
        let r = run(&yaml.replace("days: [mon, ", "days: ["), seed);
        let drawn: Vec<usize> = drawn(seed, 4, 2, 0.5, None)
            .iter()
            .map(|s| count(s))
            .collect();
        assert_eq!(missing(&r, 3), [drawn[0], drawn[0], drawn[1]]);
    }
}

/// A share of 0 % is as if it were not written.
#[test]
fn nobody_is_missing_at_zero() {
    let stop = "every: {calendar_time: {dist: exponential, mean: 3h}}, duration: 1h";
    let notes = |group: &str| states(&run(&line(20, group, "pause", stop, ""), 5));
    assert_eq!(notes("people: 1, missing: 0%"), notes("people: 1"));
}

/// The mean of `values` and the half-width of its 95 % interval over 40 of them (Student's
/// t with 39 degrees of freedom).
fn interval(values: &[f64]) -> (f64, f64) {
    assert_eq!(values.len(), 40);
    let mean = values.iter().sum::<f64>() / 40.0;
    let squares: f64 = values.iter().map(|v| (v - mean) * (v - mean)).sum();
    (mean, 2.0227 * (squares / 39.0 / 40.0).sqrt())
}

/// The acceptance criterion of v0.6: over many shifts the share missing agrees with the
/// stated one within its confidence interval. 5 people in 300 shifts, seeds 1 to 40, drawn
/// shift by shift and for 3 shifts on average; then also the time they stay away does.
#[test]
fn the_share_and_the_length_agree_with_the_stated_ones() {
    let share = |group: &str| -> (f64, f64) {
        let of = |seed: u64| -> f64 {
            let missing = missing(&run(&line(300, group, "finish", NEVER, ""), seed), 300);
            let all: usize = missing.iter().sum();
            f64::from(u32::try_from(all).unwrap_or(u32::MAX)) / 1_500.0
        };
        interval(&(1..=40).map(of).collect::<Vec<_>>())
    };
    for group in [
        "people: 5, missing: 6%",
        "people: 5, missing: {share: 6%, shifts: 3}",
    ] {
        let (mean, half) = share(group);
        assert!(half < 0.006, "{group}: ± {half}");
        assert!((mean - 0.06).abs() <= half, "{group}: {mean} ± {half}");
    }
    // One person alone: the lengths of the absences that began and ended in the run.
    let length = |seed: u64| -> f64 {
        let group = "people: 1, missing: {share: 20%, shifts: 3}";
        let shifts = missing(&run(&line(600, group, "finish", NEVER, ""), seed), 600);
        let mut lengths: Vec<u32> = Vec::new();
        for pair in shifts.windows(2) {
            match pair {
                [0, 1] => lengths.push(1),
                [1, 1] => {
                    if let Some(last) = lengths.last_mut() {
                        *last += 1;
                    }
                }
                _ => {}
            }
        }
        let number = f64::from(u32::try_from(lengths.len()).unwrap_or(u32::MAX));
        f64::from(lengths.iter().sum::<u32>()) / number
    };
    let (mean, half) = interval(&(1..=40).map(length).collect::<Vec<_>>());
    assert!(half < 0.3, "± {half}");
    assert!((mean - 3.0).abs() <= half, "{mean} ± {half}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// No exception changes who is missing in another shift. Shifts from Monday to Saturday, and
    /// for each day one exception or none: closed, ending at 10:00, beginning at 06:30, or a
    /// stated number; on a Sunday an extra shift, in which those of Saturday are missing.
    #[test]
    fn an_exception_changes_no_other_shift(
        kinds in prop::collection::vec(0_u8..5, 21),
        long: bool,
        seed in 0_u64..10_000,
    ) {
        let mut entries = String::new();
        let mut usual = drawn(seed, 4, 18, 0.4, long.then_some(3.0)).into_iter();
        let mut expected = Vec::new();
        let mut before = 0;
        for (day, kind) in kinds.iter().enumerate() {
            let sunday = day % 7 == 6;
            if !sunday {
                before = count(&usual.next().unwrap());
            }
            let (what, missing) = match (sunday, kind) {
                (true, 0..3) => ("calendar: day, shift: early, extra: true", before),
                (true, _) => ("", 0),
                (false, 1) => ("calendar: day, closed: true", 0),
                (false, 2) => ("calendar: day, shift: early, to: \"10:00\"", before),
                (false, 3) => ("calendar: day, shift: early, from: \"06:30\"", before),
                (false, 4) => ("group: fitters, missing: 4", 4),
                (false, _) => ("", before),
            };
            expected.push(missing);
            if !what.is_empty() {
                entries += "- {date: \"2026-03-";
                entries += &(day + 102).to_string()[1..];
                entries += "\", ";
                entries += what;
                entries += "}\n";
            }
        }
        if !entries.is_empty() {
            entries.insert_str(0, "exceptions:\n");
        }
        let group = if long { "{share: 40%, shifts: 3}" } else { "40%" };
        let yaml = line(21, &format!("people: 4, missing: {group}"), "pause", NEVER, &entries);
        let r = run(&yaml.replace("sat, sun]", "sat]"), seed);
        check_records(&r);
        prop_assert_eq!(missing(&r, 21), expected);
    }

    /// Whatever the group and its work: in each shift never more are on a task than the draws
    /// leave there, but for those who finish one; and all others are marked missing.
    #[test]
    fn never_more_are_at_work_than_are_there(
        people in 1_u16..5,
        percent in 1_u32..60,
        length in proptest::option::of(2_u32..6),
        pause: bool,
        every in 30_u32..400,
        lasts in 10_u32..300,
        seed in 0_u64..10_000,
    ) {
        let share = f64::from(percent) / 100.0;
        let group = match length {
            Some(length) => {
                format!("people: {people}, missing: {{share: {percent}%, shifts: {length}}}")
            }
            None => format!("people: {people}, missing: {percent}%"),
        };
        let stop = format!(
            "every: {{calendar_time: {{dist: exponential, mean: {every}min}}}}, duration: \
             {{dist: exponential, mean: {lasts}min}}"
        );
        let work = if pause { "pause" } else { "finish" };
        let r = run(&line(6, &group, work, &stop, ""), seed);
        check_records(&r);
        let shifts = drawn(seed, people, 6, share, length.map(f64::from));
        let people = usize::from(people);
        let mut before = 0;
        for (time, counts) in states(&r) {
            let of = |state| counts.get(&state).copied().unwrap_or(0);
            let busy = of(PersonState::Busy) + of(PersonState::Walking);
            let (day, hour) = (time.as_nanos() / (24 * HOUR), time.as_nanos() / HOUR % 24);
            let shift = usize::try_from(day).ok().and_then(|day| shifts.get(day));
            if let (Some(shift), true) = (shift, (6..14).contains(&hour)) {
                let there = people - count(shift);
                prop_assert!(busy <= there.max(before), "{busy} of {there} at {time}");
                prop_assert!(!pause || busy <= there, "{busy} of {there} at {time}");
                prop_assert_eq!(
                    of(PersonState::Missing),
                    (people - there).min(people - busy),
                    "at {}",
                    time
                );
            }
            before = busy;
        }
    }
}
