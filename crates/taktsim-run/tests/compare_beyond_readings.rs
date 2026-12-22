//! `compare.beyond_readings` (ADR-0051): `compare` says when the readings of the data
//! fall short of the time compared, and only then. The cases the decision reasons
//! about: a weekend stop, nights off on a calendar, a quiet signal; a table of edges;
//! and a property against a count minute by minute.

#![allow(clippy::unwrap_used)] // Tests.

mod support;

use std::fmt::Write as _;

use proptest::prelude::*;
use support::TempDir;
use taktsim_model::Format;
use taktsim_run::text::{self, Detail};
use taktsim_run::{
    CompareRequest, ComparisonDocument, Coverage, ModelSource, ObservationSource, RunRequest,
    StoredId, compare, run,
};

const HEADER: &str = "timestamp,entity,signal,value,unit\n";

/// A line that draws nothing, `horizon` long from Monday 2 March 2026, 06:00 UTC, with
/// `extra` components and model keys.
fn line(horizon: &str, calendar: &str, shifts: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\n\
         experiment: {{type: terminating, horizon: {horizon}, start: \"2026-03-02T06:00:00Z\"}}\n\
         components: [{calendar}{{id: source, type: Source, interarrival: 1min}}, \
         {{id: weld, type: Machine, cycle_time: 30s}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, weld, sink]]\n{shifts}"
    )
}

const THROUGHPUT: &str = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";

fn checks(periods: &str, entries: &str) -> String {
    format!("format: taktsim-checks/1\n{periods}checks:\n{entries}")
}

/// The comparison of `csv` (without its header) under `checks` against a run of `model`.
fn compared(model: &str, csv: &str, checks: &str) -> ComparisonDocument {
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    let id = StoredId::Run(response.result.runs[0].run_id.clone().unwrap());
    let response = compare(
        &registry,
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&format!("{HEADER}{csv}")),
            checks: ModelSource::Text(checks, Format::Yaml),
        },
    )
    .unwrap();
    assert_eq!(response.warnings, response.result.warnings);
    response.result
}

/// The coverage of the document's `compare.beyond_readings`, if it has one; it has at
/// most one, with its facts as fields.
fn beyond(document: &ComparisonDocument) -> Option<&Coverage> {
    let mut found = document
        .warnings
        .iter()
        .filter(|w| w.type_name == "compare.beyond_readings");
    let warning = found.next()?;
    assert!(found.next().is_none(), "{:?}", document.warnings);
    assert_eq!(warning.path.as_deref(), Some("observations"));
    assert!(warning.found.is_some() && warning.allowed.is_some());
    let coverage = warning.coverage.as_ref().unwrap();
    assert_eq!(
        warning.example.as_deref(),
        Some(
            format!(
                "readings from {} to {}",
                coverage.wanted.from, coverage.wanted.to
            )
            .as_str()
        )
    );
    Some(coverage)
}

/// One event row of `entity` at `day` (0 is Monday 2 March) and `minute` of the day.
fn event(csv: &mut String, entity: &str, day: u32, minute: u32) {
    let _ = writeln!(
        csv,
        "2026-03-{:02}T{:02}:{:02}:00Z,{entity},good,1,parts",
        2 + day,
        minute / 60,
        minute % 60
    );
}

/// Events every half hour from 06:15 to 21:45 on each of `days`.
fn working_days(days: std::ops::Range<u32>) -> String {
    let mut csv = String::new();
    for day in days {
        for k in 0..32 {
            event(&mut csv, "Line", day, 6 * 60 + 15 + 30 * k);
        }
    }
    csv
}

/// A line that stops for the weekend, compared day by day: Saturday's and Sunday's
/// periods have no reading and are left out (`no_rows`, as before), so nothing is read
/// beyond the readings; Friday's last half hour is no longer than the half hours
/// between readings. Nothing is said.
#[test]
fn a_weekend_stop_compared_day_by_day_is_left_out_not_read() {
    let document = compared(
        &line("16h", "", ""),
        &working_days(0..5),
        &checks("periods: {every: 24h, count: 7}\n", THROUGHPUT),
    );
    let undefined: Vec<(u32, &str)> = document.checks[0]
        .measured
        .undefined
        .iter()
        .flatten()
        .map(|u| (u.period, u.reason.as_str()))
        .collect();
    assert_eq!(undefined, [(5, "no_rows"), (6, "no_rows")]);
    assert_eq!(beyond(&document), None, "{:?}", document.warnings);
}

/// A line that stops for the weekend inside one week-long period: with a reading after
/// the week (Monday's next export), the weekend lies between two readings and nothing
/// is said. When the file ends at Friday's stop, the file cannot tell a stopped line
/// from an export that ended: 56 h 15 min of the week come after the last reading, longer
/// than the nights, and that is said, with the facts.
#[test]
fn a_weekend_stop_inside_one_period_is_said_only_at_the_files_end() {
    let model = line("168h", "", "");
    let week = checks("", THROUGHPUT);
    let mut reaching = working_days(0..5);
    event(&mut reaching, "Line", 7, 6 * 60 + 15);
    let document = compared(&model, &reaching, &week);
    assert_eq!(beyond(&document), None, "{:?}", document.warnings);

    let document = compared(&model, &working_days(0..5), &week);
    let coverage = beyond(&document).unwrap();
    assert_eq!(coverage.first, "2026-03-02T06:15:00Z");
    assert_eq!(coverage.last, "2026-03-06T21:45:00Z");
    assert_eq!(coverage.readings, 5 * 32);
    assert_eq!(coverage.time_compared, 168.0 * 3600.0);
    assert_eq!(coverage.before_first, 15.0 * 60.0);
    assert_eq!(coverage.after_last, 56.25 * 3600.0);
    assert_eq!(coverage.longest_between, 8.5 * 3600.0);
    assert_eq!(coverage.periods_compared, 1);
    assert_eq!(coverage.periods_without_readings, [] as [u32; 0]);
    let checks: Vec<(u64, &str, &str)> = coverage
        .checks_affected
        .iter()
        .map(|c| (c.index, c.metric.as_str(), c.data.kind.as_str()))
        .collect();
    assert_eq!(checks, [(0, "throughput(sink)", "events")]);
    assert_eq!(
        (coverage.wanted.from.as_str(), coverage.wanted.to.as_str()),
        ("2026-03-02T06:00:00Z", "2026-03-09T06:00:00Z")
    );
    // Said once, after the answer, in plain words.
    let text = text::comparison(&document, Detail::Plain);
    let statement = "\n\nThe data cover only part of the time compared: their readings run from 2026-03-02 06:15 to 2026-03-06 21:45, the comparison from 2026-03-02 06:00 to 2026-03-09 06:00. Of the 168 h compared, 15 min come before the first reading and 56 h 15 min after the last. That is more than twice the longest time between two readings, 8 h 30 min, so the period is left out.\n\n";
    assert!(text.contains(statement), "{text}");
    assert_eq!(text.matches("cover only part").count(), 1);
}

/// A calendar with nights off, Monday and Tuesday from 06:00 to 22:00, compared shift by
/// shift: the nights are not compared time, so the night between two readings is no
/// silence, and data that reach the end of the last shift say nothing. Data that stop
/// at noon on Tuesday leave ten hours of the last shift beyond them, and that is said.
#[test]
fn nights_off_on_a_calendar_are_no_silence() {
    let model = line(
        "40h",
        "{id: plan, type: ShiftCalendar, pattern: [{shift: day, days: [mon, tue], from: \"06:00\", to: \"22:00\"}]}, ",
        "shifts: [{calendar: plan, applies_to: [weld], work: pause}]\n",
    );
    let by_shift = checks("periods: {calendar: plan}\n", THROUGHPUT);
    let document = compared(&model, &working_days(0..2), &by_shift);
    assert_eq!(document.periods.len(), 2);
    assert_eq!(beyond(&document), None, "{:?}", document.warnings);

    let mut until_noon = working_days(0..1);
    for k in 0..12 {
        event(&mut until_noon, "Line", 1, 6 * 60 + 15 + 30 * k);
    }
    let document = compared(&model, &until_noon, &by_shift);
    let coverage = beyond(&document).unwrap();
    assert_eq!(coverage.last, "2026-03-03T11:45:00Z");
    assert_eq!(coverage.after_last, 10.25 * 3600.0);
    assert_eq!(coverage.longest_between, 1800.0);
    assert_eq!(
        (coverage.wanted.from.as_str(), coverage.wanted.to.as_str()),
        ("2026-03-02T06:00:00Z", "2026-03-03T22:00:00Z")
    );
    let text = text::comparison(&document, Detail::Plain);
    assert!(
        text.contains(" Of the 32 h compared, 15 min come before the first reading and 10 h 15 min after the last. That is more than twice the longest time between two readings, 30 min, so 1 of the 2 shifts is left out.\n"),
        "{text}"
    );
}

/// A signal that has no event for hours: beside a busy signal of the same file, its
/// silence lies between the file's readings, and nothing is said; on its own, its
/// silences at the edges are no longer than those between its readings, and nothing
/// is said either. Only a single reading, which shows no silence at all, is said.
#[test]
fn a_quiet_signal_is_not_called_short() {
    let model = line("8h", "", "");
    let quiet_check = "  - {metric: throughput(sink), data: {entity: Line 2, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    let busy_check = "  - {metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 20%}}\n";
    let mut quiet = String::new();
    for minute in [7 * 60, 10 * 60 + 30, 12 * 60] {
        event(&mut quiet, "Line 2", 0, minute);
    }
    let mut busy = String::new();
    for k in 0..240 {
        let minute = 6 * 60 + 1 + 2 * k;
        let _ = writeln!(
            busy,
            "2026-03-02T{:02}:{:02}:00Z,Line,lead_time,90,s",
            minute / 60,
            minute % 60
        );
    }
    let both = compared(
        &model,
        &format!("{busy}{quiet}"),
        &checks("", &format!("{busy_check}{quiet_check}")),
    );
    assert_eq!(beyond(&both), None, "{:?}", both.warnings);

    let alone = compared(&model, &quiet, &checks("", quiet_check));
    assert_eq!(beyond(&alone), None, "{:?}", alone.warnings);

    let mut one = String::new();
    event(&mut one, "Line 2", 0, 12 * 60);
    let single = compared(&model, &one, &checks("", quiet_check));
    let coverage = beyond(&single).unwrap();
    assert_eq!(
        (
            coverage.before_first,
            coverage.after_last,
            coverage.longest_between
        ),
        (6.0 * 3600.0, 2.0 * 3600.0, 0.0)
    );
}

/// The kinds that need a reading where they read (a counter at each bound, interval
/// counts that tile the window, a reported value per period) are never said: their
/// rule already leaves a period without its readings undefined. A held state is.
#[test]
fn only_events_and_held_values_read_beyond_the_readings() {
    let model = line("8h", "", "");
    let counter = "  - {metric: throughput(sink), data: {entity: Line, signal: count, kind: counter}, threshold: {relative: 5%}}\n";
    let csv = "2026-03-02T06:00:00Z,Line,count,0,parts\n2026-03-02T06:05:00Z,Line,count,5,parts\n";
    let document = compared(&model, csv, &checks("", counter));
    assert_eq!(beyond(&document), None, "{:?}", document.warnings);

    let held = "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, \
        states: {\"1\": busy, \"2\": idle, \"3\": starved, \"4\": blocked}, threshold: {absolute: 5%}}\n";
    let csv = "2026-03-02T06:00:00Z,Weld,state,3,1\n2026-03-02T06:01:00Z,Weld,state,1,1\n";
    let document = compared(&model, csv, &checks("", held));
    let coverage = beyond(&document).unwrap();
    assert_eq!(coverage.after_last, 8.0 * 3600.0 - 60.0);
    assert_eq!(coverage.checks_affected[0].data.kind, "held");
    assert!(
        text::comparison(&document, Detail::Plain).contains(", so the period is left out.\n"),
        "{}",
        text::comparison(&document, Detail::Plain)
    );
}

/// Only rows of the checked entities and signals, with a plausible value, are readings
/// (ADR-0051 §1): an unchecked signal logged every five minutes to the end, and an
/// implausible count at 13:55, do not make three minutes of checked data reach across
/// the shift.
#[test]
fn rows_of_other_signals_are_not_readings() {
    let model = line("8h", "", "");
    let held = "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, \
        states: {\"1\": busy, \"2\": idle, \"3\": starved, \"4\": blocked}, threshold: {absolute: 5%}}\n";
    let mut csv = String::from(
        "2026-03-02T06:00:00Z,Weld,state,3,1\n2026-03-02T06:01:00Z,Weld,state,1,1\n\
         2026-03-02T06:02:00Z,Line,good,1,parts\n2026-03-02T13:55:00Z,Line,good,-1,parts\n",
    );
    for k in 0..=96 {
        let minute = 6 * 60 + 5 * k;
        let _ = writeln!(
            csv,
            "2026-03-02T{:02}:{:02}:00Z,Weld,temperature,20,1",
            minute / 60,
            minute % 60
        );
    }
    let document = compared(&model, &csv, &checks("", &format!("{THROUGHPUT}{held}")));
    let coverage = beyond(&document).unwrap();
    assert_eq!(coverage.readings, 3);
    assert_eq!(coverage.last, "2026-03-02T06:02:00Z");
    assert_eq!(coverage.after_last, 8.0 * 3600.0 - 120.0);
}

/// Only checks of `events` and `held` data read time without a row (ADR-0051 §1). An
/// interval count of the whole shift and the plant's reported OEE, each one row stamped
/// at the shift's end, are defined and cover the shift by their own rule: nothing lies
/// beyond the readings, though their only instant is 14:00.
#[test]
fn kinds_that_need_their_readings_do_not_count_as_read_beyond() {
    let model = line("8h", "", "");
    let entries = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: interval_counts, interval: 8h, stamped: end}, threshold: {relative: 5%}}\n  \
        - {metric: oee(weld), data: {entity: Weld, signal: oee, kind: reported, interval: 8h, stamped: end}, threshold: {absolute: 2%}}\n";
    let csv = "2026-03-02T14:00:00Z,Line,good,470,parts\n2026-03-02T14:00:00Z,Weld,oee,64.6,%\n";
    let document = compared(&model, csv, &checks("", entries));
    for check in &document.checks {
        assert!(check.measured.value.is_some(), "{check:?}");
    }
    assert_eq!(beyond(&document), None, "{:?}", document.warnings);
    // Beside them, a lead time read from one event at 14:00 reads the whole shift as
    // events, so the 8 h before its only reading are said, as one reading.
    let lead_time = "  - {metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 20%}}\n";
    let document = compared(
        &model,
        &format!("{csv}2026-03-02T14:00:00Z,Line,lead_time,90,s\n"),
        &checks("", &format!("{entries}{lead_time}")),
    );
    let coverage = beyond(&document).unwrap();
    let affected: Vec<&str> = coverage
        .checks_affected
        .iter()
        .map(|c| c.metric.as_str())
        .collect();
    assert_eq!(affected, ["lead_time(sink)"]);
    let text = text::comparison(&document, Detail::Plain);
    assert!(
        text.contains("their only reading is at 2026-03-02 14:00; the comparison runs from 2026-03-02 06:00 to 14:00. Of the 8 h compared, 8 h come before it, so the period is left out for the values read from single events and states.\n"),
        "{text}"
    );
}

/// Present or absent, case by case, over one hour from 06:00: readings at minutes of
/// the hour (negative before it, above 60 after it).
#[test]
fn the_statement_is_absent_exactly_when_the_readings_reach_across() {
    let model = line("1h", "", "");
    let cases: &[(&str, &[i32], bool)] = &[
        ("a reading at each end", &[0, 60], false),
        (
            "the last silence as long as the longest",
            &[0, 20, 40],
            false,
        ),
        ("the last silence a minute longer", &[0, 20, 39], true),
        ("the first silence longer", &[21, 40, 60], true),
        ("a single reading", &[30], true),
        ("readings around the hour", &[-60, 30, 120], false),
        (
            "no reading in the hour: left out, nothing read",
            &[-60, 120],
            false,
        ),
    ];
    for (name, minutes, said) in cases {
        let mut csv = String::new();
        for m in *minutes {
            let t = 6 * 60 + m;
            let _ = writeln!(
                csv,
                "2026-03-02T{:02}:{:02}:00Z,Line,good,1,parts",
                t / 60,
                t % 60
            );
        }
        let document = compared(&model, &csv, &checks("", THROUGHPUT));
        assert_eq!(beyond(&document).is_some(), *said, "{name}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Over two periods of an hour, two hours apart, with readings at random minutes: the
    /// warning is there exactly when, counted minute by minute in the periods with a
    /// reading, the time before the first or after the last reading is longer than any
    /// between two readings, and its numbers are those counts.
    #[test]
    fn said_exactly_when_an_edge_is_longer_than_every_silence(
        minutes in prop::collection::btree_set(-30_i32..300, 1..10),
    ) {
        let model = line("1h", "", "");
        let mut csv = String::new();
        for m in &minutes {
            let t = 6 * 60 + m;
            let _ = writeln!(csv, "2026-03-02T{:02}:{:02}:00Z,Line,good,1,parts", t / 60, t % 60);
        }
        let document = compared(&model, &csv, &checks("periods: {every: 2h, count: 2}\n", THROUGHPUT));
        // Windows [0, 60] and [120, 180] in minutes from 06:00, closed; one with a
        // reading in it is compared, as a minute `m` with `a <= m < b`.
        let windows: Vec<(i32, i32)> = [(0, 60), (120, 180)]
            .into_iter()
            .filter(|&(a, b)| minutes.iter().any(|m| (a..=b).contains(m)))
            .collect();
        let count = |lo: i32, hi: i32| -> i32 {
            let n = (lo..hi).filter(|t| windows.iter().any(|&(a, b)| a <= *t && *t < b)).count();
            i32::try_from(n).unwrap()
        };
        let list: Vec<i32> = minutes.iter().copied().collect();
        let (first, last) = (list[0], list[list.len() - 1]);
        let before = count(-100, first);
        let after = count(last, 400);
        let between = list.windows(2).map(|w| count(w[0], w[1])).max().unwrap_or(0);
        let said = before > between || after > between;
        match beyond(&document) {
            Some(c) => {
                prop_assert!(said);
                // Whole minutes are exact in seconds.
                prop_assert_eq!(
                    (c.before_first, c.after_last, c.longest_between, c.time_compared),
                    (
                        f64::from(before * 60),
                        f64::from(after * 60),
                        f64::from(between * 60),
                        f64::from(count(-100, 400) * 60),
                    )
                );
            }
            None => prop_assert!(!said),
        }
    }
}

/// Readings only outside the time compared, before the start or after the end: no period
/// has a value, so no time is compared and the warning has nothing to say; the text says
/// instead that the data have no value in any period and that no row was used.
#[test]
fn readings_only_outside_the_compared_time_leave_nothing_compared() {
    let model = line("8h", "", "");
    let csv = "2026-03-02T05:00:00Z,Line,good,1,parts\n2026-03-02T15:00:00Z,Line,good,1,parts\n";
    let document = compared(&model, csv, &checks("", THROUGHPUT));
    assert_eq!(beyond(&document), None);
    let text = text::comparison(&document, Detail::Plain);
    assert!(
        text.contains("the data have no value in any period"),
        "{text}"
    );
    assert!(
        text.contains("2 of 2 rows of the data were not used."),
        "{text}"
    );
}
