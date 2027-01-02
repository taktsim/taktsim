//! `check-data` (ADR-0075): one file for each kind of fault, which the report names with
//! its row, a clean file about which it says nothing, and the score of each on a case
//! worked out by hand.

use taktsim_components::standard;
use taktsim_core::random::{Stream, StreamKey};
use taktsim_model::{Format, decode_str};
use taktsim_run::{
    CheckDataRequest, DataQualityDocument, Failure, ModelSource, ObservationSource, check_data,
    text,
};

/// Four hours of a line, from 06:00 to 10:00.
const MODEL: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: terminating, horizon: 4h, start: \"2026-03-02T06:00:00Z\"}\n\
    components: [{id: source, type: Source, interarrival: 2min}, {id: cut, type: Machine, cycle_time: 1min}, \
    {id: buf, type: Buffer, capacity: 9 parts}, {id: weld, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
    flow: [[source, cut, buf, weld, sink]]\n";

const GOOD: &str = "{metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}";
const LEAD: &str = "{metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 5%}}";
const TOTAL: &str = "{metric: throughput(sink), data: {entity: Line, signal: total, kind: counter}, threshold: {relative: 5%}}";
const HOURLY: &str = "{metric: throughput(sink), data: {entity: Line, signal: hourly, kind: interval_counts, interval: 1h, stamped: end}, threshold: {relative: 5%}}";
const LEVEL: &str = "{metric: wip(buf), data: {entity: Buffer, signal: level, kind: held}, threshold: {absolute: 1 parts}}";
const STATE: &str = "{metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": busy, \"3\": starved, \"5\": down}, threshold: {absolute: 5%}}";
const OEE: &str = "{metric: oee(weld), data: {entity: Weld, signal: oee, kind: reported, interval: 4h, stamped: end}, threshold: {absolute: 5%}}";

/// A row: its second after 06:00, entity, signal, value and unit.
type Row = (u64, &'static str, &'static str, String, &'static str);

fn text_of((t, entity, signal, value, unit): &Row) -> String {
    let (day, h) = (2 + (6 + t / 3600) / 24, (6 + t / 3600) % 24);
    let (min, sec) = (t / 60 % 60, t % 60);
    format!("2026-03-{day:02}T{h:02}:{min:02}:{sec:02}Z,{entity},{signal},{value},{unit}")
}

/// A clean log of `hours`, signal after signal.
///
/// Every signal has its own pace, and no two times between its rows are far apart.
fn clean(hours: u64) -> Vec<Row> {
    let mut rows = Vec::new();
    for k in 0..30 * hours {
        let t = 120 * k + 60 + 7 * k % 13;
        rows.push((t, "Line", "good", "1".to_owned(), "parts"));
    }
    for k in 0..30 * hours {
        let t = 120 * k + 60 + 7 * k % 13;
        let value = (600 + 37 * k % 101).to_string();
        rows.push((t, "Line", "lead_time", value, "s"));
    }
    for k in 0..=6 * hours {
        rows.push((
            600 * k,
            "Line",
            "total",
            (1000 + 5 * k).to_string(),
            "parts",
        ));
    }
    for k in 1..=hours {
        rows.push((
            3600 * k,
            "Line",
            "hourly",
            (29 + k % 2).to_string(),
            "parts",
        ));
    }
    for k in 0..60 * hours {
        rows.push((60 * k, "Buffer", "level", (k % 5).to_string(), "parts"));
    }
    for k in 0..60 * hours {
        let state = if k % 2 == 0 { "1" } else { "3" };
        rows.push((60 * k, "Weld", "state", state.to_owned(), "1"));
    }
    for k in 1..=hours / 4 {
        rows.push((14_400 * k, "Weld", "oee", (60 + k).to_string(), "%"));
    }
    rows
}

/// The place in `rows` of the `n`th row of `signal`, from 0.
#[allow(clippy::unwrap_used)] // Test helper.
fn nth(rows: &[Row], signal: &str, n: usize) -> usize {
    let of_signal = rows.iter().enumerate().filter(|(_, row)| row.2 == signal);
    of_signal.map(|(at, _)| at).nth(n).unwrap()
}

/// The row of the file that `rows[at]` is: the header is row 1.
fn line(at: usize) -> u64 {
    at as u64 + 2
}

fn csv(rows: &[Row]) -> String {
    let mut text = "timestamp,entity,signal,value,unit\n".to_owned();
    for row in rows {
        text.push_str(&text_of(row));
        text.push('\n');
    }
    text
}

#[allow(clippy::unwrap_used)] // Test helper.
fn run(model: &str, csv: &str, checks: &str) -> Result<DataQualityDocument, Failure> {
    let request = CheckDataRequest {
        model: ModelSource::Text(model, Format::Yaml),
        observations: ObservationSource::Text(csv),
        checks: ModelSource::Text(checks, Format::Yaml),
    };
    check_data(&standard().unwrap(), &request)
}

/// The report on `rows` for `checks`, over `count` periods of four hours.
#[allow(clippy::unwrap_used)] // Test helper.
fn report_over(count: u32, rows: &[Row], checks: &[&str]) -> DataQualityDocument {
    let checks = format!(
        "format: taktsim-checks/1\nperiods: {{every: 4h, count: {count}}}\nchecks: [{}]\n",
        checks.join(", ")
    );
    run(MODEL, &csv(rows), &checks).unwrap()
}

fn report(rows: &[Row], checks: &[&str]) -> DataQualityDocument {
    report_over(1, rows, checks)
}

/// The faults as kind, row and other row, 0 for none.
fn faults(report: &DataQualityDocument) -> Vec<(&str, u64, u64)> {
    let faults = report.faults.iter();
    faults
        .map(|fault| {
            (
                fault.kind.as_str(),
                fault.row.unwrap_or(0),
                fault.other_row.unwrap_or(0),
            )
        })
        .collect()
}

#[track_caller]
fn assert_score(report: &DataQualityDocument, expected: f64) {
    let score = report.score;
    assert!((score - expected).abs() < 1e-12, "{score}, not {expected}");
    assert_eq!(report.passed, expected >= 0.98);
}

#[test]
fn a_clean_file_has_no_fault() {
    for (count, hours) in [(1, 4), (2, 8)] {
        let rows = clean(hours);
        for throughput in [GOOD, TOTAL, HOURLY] {
            let report = report_over(count, &rows, &[throughput, LEAD, LEVEL, STATE, OEE]);
            assert_eq!(faults(&report), []);
            assert_eq!(report.counts, []);
            assert_score(&report, 1.0);
        }
    }
    let report = report(&clean(4), &[GOOD]);
    assert_eq!(
        text::data_quality(&report),
        "The data can be used: nothing wrong found in the 120 rows that the checks read.\n"
    );
}

#[test]
fn a_row_without_a_value() {
    let mut rows = clean(4);
    let at = nth(&rows, "good", 30);
    rows[at].3 = String::new();
    let report = report(&rows, &[GOOD, LEVEL]);
    assert_eq!(faults(&report), [("missing_value", line(at), 0)]);
    assert_eq!(report.faults[0].checks, [0]);
    // One of the 120 good parts.
    assert_score(&report, 119.0 / 120.0);
    assert_eq!(
        (report.checks[0].rows, report.checks[0].faulty_rows),
        (120, 1)
    );
}

#[test]
fn a_value_that_cannot_be() {
    let mut rows = clean(4);
    let at = nth(&rows, "level", 50);
    rows[at].3 = "-3".to_owned();
    let report = report(&rows, &[LEVEL]);
    assert_eq!(faults(&report), [("implausible", line(at), 0)]);
    assert_eq!(
        report.faults[0].message,
        "Buffer level is -3 parts, which cannot be"
    );
    assert_score(&report, 239.0 / 240.0);
}

#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_local_time_that_came_twice() {
    // 02:30 came at +02:00 and again at +01:00.
    let model = MODEL.replace(
        "start: \"2026-03-02T06:00:00Z\"",
        "start: \"2026-10-25T00:00:00+02:00\", offset_changes: [\"2026-10-25T02:00:00+01:00\"]",
    );
    let csv = "timestamp,entity,signal,value,unit\n\
        2026-10-25T01:00:00,Line,good,1,parts\n\
        2026-10-25T02:30:00,Line,good,1,parts\n\
        2026-10-25T02:50:00+01:00,Line,good,1,parts\n";
    let checks =
        format!("format: taktsim-checks/1\nobservations: {{naive_offset: run}}\nchecks: [{GOOD}]");
    let report = run(&model, csv, &checks).unwrap();
    assert_eq!(faults(&report), [("ambiguous_local_time", 3, 0)]);
    assert_score(&report, 2.0 / 3.0);
}

#[test]
fn rows_that_are_there_twice() {
    // A reading twice at once; two different readings at once are a change.
    let mut rows = clean(4);
    let at = nth(&rows, "total", 6);
    rows.insert(at + 1, rows[at].clone());
    let counter = report(&rows, &[TOTAL]);
    assert_eq!(faults(&counter), [("repeated_row", line(at + 1), line(at))]);
    // It can be true, so it costs nothing.
    assert!(!counter.faults[0].certain);
    assert_score(&counter, 1.0);

    // Two states in one instant, both there twice; the two alone are two changes.
    let mut rows = clean(4);
    let at = nth(&rows, "state", 7);
    rows.insert(at, (420, "Weld", "state", "5".to_owned(), "1"));
    assert_eq!(faults(&report(&rows, &[STATE])), []);
    let both = [rows[at].clone(), rows[at + 1].clone()];
    rows.splice(at + 2..at + 2, both);
    let states = report(&rows, &[STATE]);
    let twice = [0, 1].map(|n| ("repeated_row", line(at + 2 + n), line(at + n)));
    assert_eq!(faults(&states), twice);
    assert_score(&states, 1.0);

    // A part of a log of events that was written twice: three rows, at the file's end.
    let mut rows = clean(4);
    let (from, end) = (nth(&rows, "good", 10), rows.len());
    rows.extend_from_within(from..from + 3);
    let events = report(&rows, &[GOOD]);
    let twice = [0, 1, 2].map(|n| ("repeated_row", line(end + n), line(from + n)));
    assert_eq!(faults(&events), twice);
    assert_score(&events, 1.0);

    // Two parts finished in one instant are two parts.
    let mut rows = clean(4);
    let (one, other) = (nth(&rows, "good", 10), nth(&rows, "good", 40));
    rows.insert(other, rows[other].clone());
    rows.insert(one, rows[one].clone());
    assert_eq!(faults(&report(&rows, &[GOOD])), []);
}

#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_stop_that_is_there_twice() {
    let model = MODEL.replace(
        "id: cut, type: Machine, cycle_time: 1min",
        "id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 30min}, duration: 2min}]",
    );
    let csv = "timestamp,entity,signal,value,unit\n\
        2026-03-02T06:30:00Z,Cut,jam,120,s\n\
        2026-03-02T07:30:00Z,Cut,jam,150,s\n\
        2026-03-02T07:30:00Z,Cut,jam,150,s\n";
    // One machine has one stop at a time, so one repeated row is a fault, and the two
    // checks that read it share it.
    let checks = "format: taktsim-checks/1\nchecks: [\
        {metric: \"stops(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}}, \
        {metric: \"stop_length(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}}]";
    let report = run(&model, csv, checks).unwrap();
    assert_eq!(faults(&report), [("repeated_row", 4, 3)]);
    assert_eq!(report.faults[0].checks, [0, 1]);
    // In a log kept to the minute, two short stops can look the same.
    assert_score(&report, 1.0);
}

#[test]
fn two_rows_for_one_time() {
    // 07:30 is the end of 06:30 to 07:30, which the rows of 07:00 and 08:00 hold too.
    let mut rows = clean(4);
    let at = nth(&rows, "hourly", 1);
    rows.insert(at, (5400, "Line", "hourly", "30".to_owned(), "parts"));
    let hourly = report(&rows, &[HOURLY]);
    assert_eq!(
        faults(&hourly),
        [("overlapping_interval", line(at), line(at - 1))]
    );
    // The period has no count, so nothing of it is left.
    assert_score(&hourly, 0.0);

    // Two figures for one span; the other period keeps its value.
    let mut rows = clean(8);
    let at = nth(&rows, "oee", 0);
    rows.insert(at + 1, (14_400, "Weld", "oee", "70".to_owned(), "%"));
    let reported = report_over(2, &rows, &[OEE]);
    assert_eq!(
        faults(&reported),
        [("overlapping_interval", line(at + 1), line(at))]
    );
    assert_score(&reported, 0.5);
}

#[test]
fn a_counter_that_falls() {
    let mut rows = clean(8);
    let at = nth(&rows, "total", 9);
    rows[at].3 = "3".to_owned();
    let fallen = report_over(2, &rows, &[TOTAL]);
    assert_eq!(
        faults(&fallen),
        [("counter_decreased", line(at), line(at - 1))]
    );
    assert_eq!(fallen.faults[0].period, Some(0));
    assert_score(&fallen, 0.5);

    // Set back between two periods, as `compare` reads it: no fault.
    let mut rows = clean(8);
    let at = nth(&rows, "total", 24);
    rows.insert(at + 1, (14_400, "Line", "total", "0".to_owned(), "parts"));
    for k in 25..=48 {
        let at = nth(&rows, "total", k + 1);
        rows[at].3 = (5 * k).to_string();
    }
    assert_eq!(faults(&report_over(2, &rows, &[TOTAL])), []);
}

#[test]
fn a_period_without_rows() {
    // A shift of which nothing was written, for every check once.
    let report = report_over(2, &clean(4), &[GOOD, LEVEL, STATE]);
    assert_eq!(faults(&report), [("no_rows", 0, 0)]);
    let fault = &report.faults[0];
    assert_eq!((&fault.checks[..], fault.period), (&[0, 1, 2][..], Some(1)));
    assert_eq!(fault.from.as_deref(), Some("2026-03-02T10:00:00Z"));
    assert_score(&report, 0.5);
}

#[test]
fn a_signal_without_rows() {
    let mut rows = clean(4);
    rows.retain(|row| row.2 != "level");
    let report = report(&rows, &[GOOD, LEVEL]);
    assert_eq!(faults(&report), [("no_rows", 0, 0)]);
    assert_eq!(report.faults[0].checks, [1]);
    assert!((report.checks[0].score - 1.0).abs() < 1e-12);
    assert_score(&report, 0.0);
}

#[test]
fn a_count_that_is_missing() {
    let mut rows = clean(8);
    let at = nth(&rows, "hourly", 2);
    rows.remove(at);
    let report = report_over(2, &rows, &[HOURLY]);
    // The row after the gap is where the removed one was.
    assert_eq!(faults(&report), [("gap", line(at), line(at - 1))]);
    let fault = &report.faults[0];
    assert_eq!(fault.from.as_deref(), Some("2026-03-02T08:00:00Z"));
    assert_eq!(fault.to.as_deref(), Some("2026-03-02T09:00:00Z"));
    assert_score(&report, 0.5);
}

#[test]
fn readings_that_are_missing_at_a_bound() {
    let mut rows = clean(8);
    rows.remove(nth(&rows, "total", 48));
    let counter = report_over(2, &rows, &[TOTAL]);
    assert_eq!(faults(&counter), [("no_reading_at_bound", 0, 0)]);
    assert_eq!(
        counter.faults[0].from.as_deref(),
        Some("2026-03-02T14:00:00Z")
    );
    assert_score(&counter, 0.5);

    let mut rows = clean(8);
    rows.remove(nth(&rows, "oee", 1));
    let reported = report_over(2, &rows, &[OEE, GOOD]);
    assert_eq!(faults(&reported), [("no_reported_value", 0, 0)]);
    assert_score(&reported, 0.5);

    let mut rows = clean(8);
    let at = nth(&rows, "level", 0);
    rows.remove(at);
    let held = report_over(2, &rows, &[LEVEL]);
    assert_eq!(faults(&held), [("unknown_at_start", line(at), 0)]);
    assert_score(&held, 0.5);
}

/// The good parts and the lead times without those of 07:00 to 07:36.
fn with_a_hole() -> Vec<Row> {
    let mut rows = clean(4);
    rows.retain(|row| !["good", "lead_time"].contains(&row.2) || !(3600..5760).contains(&row.0));
    rows
}

#[test]
fn a_time_without_events() {
    let rows = with_a_hole();
    let report = report(&rows, &[GOOD]);
    let after = nth(&rows, "good", 30);
    assert_eq!(faults(&report), [("silence", line(after), line(after - 1))]);
    let fault = &report.faults[0];
    assert!(!fault.certain);
    // The 29th part came at 06:59:08, the 48th at 07:37:11: 2283 of 14 400 s.
    assert_eq!(fault.from.as_deref(), Some("2026-03-02T06:59:08Z"));
    assert_eq!(fault.to.as_deref(), Some("2026-03-02T07:37:11Z"));
    assert!((fault.seconds.unwrap_or(0.0) - 2283.0).abs() < 1e-9);
    // Nothing says that the line worked then, so it costs nothing; the first line names it.
    assert_score(&report, 1.0);
    let said = text::data_quality(&report);
    let first = "The data can be used if nothing is missing in this time: Line good has no usable row from 2026-03-02T06:59:08Z to 2026-03-02T07:37:11Z. taktsim cannot tell, and the percentages leave it out. The checks read 102 rows.\n";
    assert!(said.starts_with(first), "{said}");

    // The states of the station before the sink say that it worked on.
    let report = self::report(&rows, &[GOOD, STATE]);
    assert_eq!(faults(&report), [("silence", line(after), line(after - 1))]);
    let message = &report.faults[0].message;
    assert!(
        message.ends_with("2 min 7 s, and Weld worked on"),
        "{message}"
    );
    assert!(!report.faults[0].certain);
    assert_eq!(report.faults[0].worked_on.as_deref(), Some("Weld"));
    assert_score(&report, 1.0 - 2283.0 / 14_400.0);
}

/// The first line names the longest of several times, and how much is left beside them.
#[test]
fn the_first_line_names_what_may_be_missing() {
    let mut rows = with_a_hole();
    rows[3].3 = String::new();
    rows[4].3 = String::new();
    // The lead times miss ten minutes more.
    rows.retain(|row| row.2 != "lead_time" || !(5760..6360).contains(&row.0));
    let said = text::data_quality(&report(&rows, &[GOOD, LEAD]));
    assert!(
        said.starts_with("The data can be used if nothing is missing in these times: Line lead_time has no usable row from 2026-03-02T06:59:08Z to 2026-03-02T07:47:"),
        "{said}"
    );
    assert!(
        said.contains("Z, and 1 more below. taktsim cannot tell, and the percentages leave it out. Enough is left of every value. The checks read 199 rows.\n"),
        "{said}"
    );
    // A level that stays the same does not change.
    let mut rows = clean(4);
    for row in rows.iter_mut().filter(|row| row.2 == "level") {
        if (3600..7200).contains(&row.0) {
            row.3 = "3".to_owned();
        }
    }
    let said = text::data_quality(&report(&rows, &[LEVEL]));
    assert!(
        said.starts_with("The data can be used if nothing is missing in this time: Buffer level does not change from 2026-03-02T"),
        "{said}"
    );
}

/// Behind a fork a station can work on for the other Sink, so it says nothing of this one:
/// the silence is named, and costs nothing.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_station_before_two_sinks_is_no_witness() {
    let two = MODEL
        .replace(
            "{id: sink, type: Sink}]",
            "{id: sink, type: Sink}, {id: other, type: Sink}]",
        )
        .replace("weld, sink]]", "weld], {from: weld, to: [sink, other]}]");
    let checks = format!("format: taktsim-checks/1\nchecks: [{GOOD}, {STATE}]\n");
    let report = run(&two, &csv(&with_a_hole()), &checks).unwrap();
    assert_eq!(report.counts[0].kind, "silence");
    assert_eq!(report.faults[0].worked_on, None);
    assert_score(&report, 1.0);
}

/// The last state before a time off is old: without rows that go on, a station is no
/// witness, as its logger may have stopped too.
#[test]
fn a_station_whose_rows_stop_too_is_no_witness() {
    let hole = 3600..5760;
    let mut rows = with_a_hole();
    rows.retain(|row| row.2 != "state" || !hole.contains(&row.0));
    // Its last state is "busy": set just before, and then just after the last good part.
    let at = nth(&rows, "state", 59);
    for t in [3540, 3580] {
        rows[at] = (t, "Weld", "state", "1".to_owned(), "1");
        let report = report(&rows, &[GOOD, STATE]);
        let silent = report
            .faults
            .iter()
            .find(|f| f.signal.as_deref() == Some("good"));
        assert!(silent.is_some_and(|fault| fault.worked_on.is_none()));
        assert_score(&report, 1.0);
    }
}

#[test]
fn a_station_that_stood_still_explains_the_time_without_events() {
    let mut rows = with_a_hole();
    rows.retain(|row| row.2 != "state" || !(3600..5760).contains(&row.0));
    let at = nth(&rows, "state", 60);
    rows.insert(at, (3600, "Weld", "state", "5".to_owned(), "1"));
    assert_eq!(faults(&report(&rows, &[GOOD, LEAD, STATE])), []);
    // Two standstills with one part's work between them explain it too.
    let mut two = rows.clone();
    for (n, (t, state)) in [(4600, "1"), (4630, "5")].into_iter().enumerate() {
        two.insert(at + 1 + n, (t, "Weld", "state", state.to_owned(), "1"));
    }
    assert_eq!(faults(&report(&two, &[GOOD, LEAD, STATE])), []);
    // Without its states, nobody knows.
    let kinds = report(&rows, &[GOOD, LEAD]).counts;
    assert_eq!((kinds[0].kind.as_str(), kinds[0].count), ("silence", 2));
}

#[test]
fn a_time_without_readings_and_one_without_a_change() {
    // No level from 07:01 to 07:39 (rows 61 to 99), so row 60 would hold for 40 min.
    let mut rows = clean(4);
    rows.retain(|row| row.2 != "level" || !(3660..6000).contains(&row.0));
    let after = nth(&rows, "level", 61);
    let silent = report(&rows, &[LEVEL]);
    assert_eq!(faults(&silent), [("silence", line(after), line(after - 1))]);
    assert_score(&silent, 1.0);

    // The same time with a reading every minute that does not move.
    let mut rows = clean(4);
    let first = nth(&rows, "level", 60);
    for row in &mut rows[first..first + 40] {
        row.3 = "7".to_owned();
    }
    let stuck = report(&rows, &[LEVEL]);
    assert_eq!(
        faults(&stuck),
        [("unchanged", line(first + 39), line(first))]
    );
    assert!(!stuck.faults[0].certain);
    assert_score(&stuck, 1.0);

    // A counter that stands still while it goes on being read; it has 24 steps of 10 min,
    // and then one of 2 h.
    let mut rows = clean(8);
    for k in 21..33 {
        let at = nth(&rows, "total", k);
        rows[at].3 = "1100".to_owned();
    }
    let (first, last) = (nth(&rows, "total", 20), nth(&rows, "total", 32));
    let counter = report_over(2, &rows, &[TOTAL]);
    assert_eq!(faults(&counter), [("unchanged", line(last), line(first))]);
    assert_score(&counter, 1.0);
    let counter = report_over(2, &rows, &[TOTAL, STATE]);
    assert_eq!(faults(&counter), [("unchanged", line(last), line(first))]);
    assert_score(&counter, 1.0 - 7800.0 / 28_800.0);
}

#[test]
fn a_measured_time_that_is_the_same_every_time() {
    let mut rows = clean(4);
    let first = nth(&rows, "lead_time", 20);
    for row in &mut rows[first..first + 12] {
        row.3 = "615.25".to_owned();
    }
    let report = report(&rows, &[GOOD, LEAD]);
    assert_eq!(
        faults(&report),
        [("unchanged", line(first + 11), line(first))]
    );
    assert_eq!(report.faults[0].checks, [1]);
    assert_score(&report, 1.0);
}

/// The list of a day's orders: four that a model has, the second in two parts.
const ORDERS: &str = "timestamp,entity,signal,value,unit\n\
    2026-03-02T06:30:00Z,A,finished,3,parts\n\
    2026-03-02T06:40:00Z,B,finished,1,parts\n\
    2026-03-02T09:50:00Z,B,finished,1,parts\n\
    2026-03-02T09:55:00Z,C,finished,1,parts\n\
    2026-03-02T11:00:00Z,D,finished,1,parts\n";

/// The report on `csv`, a list of orders, for the check of `metric`.
#[allow(clippy::unwrap_used)] // Test helper.
fn orders(metric: &str, csv: &str) -> DataQualityDocument {
    orders_beside(metric, "", csv)
}

/// The same with more checks.
#[allow(clippy::unwrap_used)] // Test helper.
fn orders_beside(metric: &str, more: &str, csv: &str) -> DataQualityDocument {
    let order = |id| {
        format!("{{id: {id}, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-02\"}}")
    };
    let orders = ["A", "B", "C", "D"].map(order).join(", ");
    let model = MODEL
        .replace("interarrival: 2min", "releases: orders")
        .replace("components:", &format!("orders: [{orders}]\ncomponents:"));
    let check = format!(
        "{{metric: \"{metric}\", data: {{signal: finished, kind: events}}, threshold: {{absolute: 15min}}}}"
    );
    let checks = format!("format: taktsim-checks/1\nchecks: [{check}{more}]");
    run(&model, csv, &checks).unwrap()
}

const EVERY: &str = "order_completion()";
/// What the report says of order D.
const LATE: (&str, u64, u64) = ("order_not_finished", 6, 0);

/// Hours between two orders are no silence, and an order can be delivered in parts. One that
/// was finished after the run (D, at 11:00) is named: `compare` gets no value from it.
#[test]
fn a_clean_list_of_orders_has_no_fault() {
    let in_time = ORDERS.replace("T11:", "T09:");
    assert_eq!(faults(&orders(EVERY, &in_time)), []);
    let report = orders(EVERY, ORDERS);
    assert_eq!(faults(&report), [LATE]);
    assert_eq!(
        report.faults[0].message,
        "order D was finished after the run ends"
    );
    assert_score(&report, 1.0);
    // One check, whatever the number of its orders; D's row lies after the run.
    assert_eq!(report.checks.len(), 1);
    let check = &report.checks[0];
    assert_eq!((check.metric.as_str(), check.rows), (EVERY, 4));
    assert_eq!(check.entity, None);
    let one = orders("order_completion()[order=D]", ORDERS);
    assert_eq!(faults(&one), [LATE]);
    assert_eq!(one.checks[0].metric, "order_completion()[order=D]");
    assert_eq!(one.checks[0].entity.as_deref(), Some("D"));
    // Of a check of this order alone, nothing is left.
    assert_score(&one, 0.0);
    let one = orders("order_completion()[order=B]", ORDERS);
    assert_eq!(faults(&one), []);
    assert_score(&one, 1.0);
    // A row that says no part was finished, and one from before the run.
    for (row, why) in [
        ("06:30:00Z,A,finished,0,", "has no row with parts finished"),
        (
            "05:30:00Z,A,finished,3,",
            "was finished before the run starts",
        ),
    ] {
        let report = orders(EVERY, &in_time.replace("06:30:00Z,A,finished,3,", row));
        assert_eq!(faults(&report), [("order_not_finished", 2, 0)]);
        assert_eq!(report.faults[0].message, format!("order A {why}"));
        assert_score(&report, 1.0);
    }
}

/// An order that only one side has is named, and costs nothing: it can be true.
#[test]
fn an_order_that_only_one_side_has() {
    let report = orders(EVERY, &ORDERS.replace("Z,C,", "Z,X,"));
    assert_eq!(
        faults(&report),
        [
            ("order_without_rows", 0, 0),
            LATE,
            ("order_not_in_model", 5, 0)
        ]
    );
    assert!(report.faults.iter().all(|fault| !fault.certain));
    assert_eq!(
        report.faults[0].message,
        "no row says when order C was finished"
    );
    assert_eq!(report.faults[2].message, "X is no order of the model");
    let said = text::data_quality(&report);
    assert!(said.starts_with("The data can be used. The checks read 3 rows.\n\nLook at"));
    assert_score(&report, 1.0);
}

#[test]
fn a_list_of_orders_with_faults() {
    // The row of C has no value: one of four. C has a row, so it is not missing as well.
    let empty = orders(EVERY, &ORDERS.replace("C,finished,1,", "C,finished,,"));
    assert_eq!(faults(&empty), [("missing_value", 5, 0), LATE]);
    assert_score(&empty, 3.0 / 4.0);

    // The first three rows again at the end of the file, over two orders.
    let rows: Vec<&str> = ORDERS.lines().collect();
    let twice = format!("{ORDERS}{}\n", rows[1..4].join("\n"));
    let twice = orders(EVERY, &twice);
    assert_eq!(
        faults(&twice)[..3],
        [7, 8, 9].map(|row| ("repeated_row", row, row - 5))
    );
    assert_eq!(twice.faults[0].checks, [0]);
    assert_score(&twice, 1.0);
    // Two equal parts of one order in one minute are two.
    let same = format!("{ORDERS}{}\n", rows[2]);
    assert_eq!(faults(&orders(EVERY, &same)), [LATE]);

    // No order of the model at all, and one asked for by its id.
    let none = orders(EVERY, &ORDERS.replace("finished", "done"));
    assert_eq!(faults(&none), [("no_rows", 0, 0)]);
    assert_score(&none, 0.0);
    let others = orders(EVERY, &ORDERS.replace("Z,", "Z,Job "));
    assert_eq!(faults(&others), [("no_rows", 0, 0)]);
    let one = orders(
        "order_completion()[order=C]",
        &ORDERS.replace("Z,C,", "Z,X,"),
    );
    assert_eq!(faults(&one), [("no_rows", 0, 0)]);
    assert_score(&one, 0.0);
}

/// Beside a signal that has rows, a check without an order says which one it misses.
#[test]
fn a_list_without_an_order_beside_other_rows() {
    let good: String = csv(&clean(4))
        .lines()
        .skip(1)
        .map(|row| row.to_owned() + "\n")
        .collect();
    let none = format!("{}{good}", ORDERS.replace("finished", "done"));
    for (metric, entity, whose) in [
        (EVERY, None, "no order of the model is"),
        ("order_completion()[order=C]", Some("C"), "order C is not"),
    ] {
        let report = orders_beside(metric, &format!(", {GOOD}"), &none);
        assert_eq!(faults(&report), [("no_rows", 0, 0)]);
        let fault = &report.faults[0];
        assert_eq!(
            (fault.entity.as_deref(), &fault.checks[..]),
            (entity, &[0][..])
        );
        let said = format!(
            "{whose} finished, with the signal finished, from 2026-03-02T06:00:00Z to 2026-03-02T10:00:00Z"
        );
        assert_eq!(fault.message, said);
        assert_eq!((report.checks[0].score, report.checks[1].score), (0.0, 1.0));
    }
}

/// Breaks and nights are no silence: only the working time of the model's calendar counts.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn time_off_is_no_silence() {
    let model = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 2d, start: \"2026-03-02T00:00:00Z\"}\n\
        components: [{id: days, type: ShiftCalendar, pattern: [{shift: early, days: [mon, tue], from: \"06:00\", to: \"10:00\"}]}, \
        {id: source, type: Source, interarrival: 2min}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
        flow: [[source, cut, sink]]\nshifts: [{calendar: days, applies_to: [cut], work: pause}]\n";
    let own = |(header, rows): (&str, &str)| (header.to_owned(), rows.to_owned());
    let day = |rows: &[Row], day: u32| {
        let (_, rows) = csv(rows)
            .split_once('\n')
            .map_or_else(Default::default, own);
        rows.replace("2026-03-02", &format!("2026-03-0{day}"))
    };
    let header = "timestamp,entity,signal,value,unit\n";
    let rows = clean(4);
    let good = format!("{header}{}{}", day(&rows, 2), day(&rows, 3));
    // The run of one day, laid over both, has its shift in each.
    let one_day = model.replace("horizon: 2d", "horizon: 1d");
    for (model, periods) in [
        (model, ""),
        (model, "periods: {calendar: days}\n"),
        (&one_day, "periods: {every: 24h, count: 2}\n"),
    ] {
        let checks = format!("format: taktsim-checks/1\n{periods}checks: [{GOOD}]");
        let clean = run(model, &good, &checks).unwrap();
        assert_eq!(faults(&clean), [], "{periods}");
        // 8 h of work, not 48 h.
        assert!((clean.checks[0].seconds - 28_800.0).abs() < 1e-9);
        // The second morning starts with the hole.
        let mut late = rows.clone();
        late.retain(|row| row.0 >= 3600);
        let hole = format!("{header}{}{}", day(&rows, 2), day(&late, 3));
        let report = run(model, &hole, &checks).unwrap();
        assert_eq!(report.counts[0].kind, "silence", "{periods}");
        assert_eq!(report.faults.len(), 1);
    }
}

/// At most 100 faults of a kind are listed; the counts have them all.
#[test]
fn a_file_full_of_faults_is_counted_whole() {
    let mut rows = clean(4);
    for row in rows.iter_mut().filter(|row| row.2 == "good") {
        row.3 = "-1".to_owned();
    }
    let report = report(&rows, &[GOOD]);
    let counts = report.counts.iter().map(|c| (c.kind.as_str(), c.count));
    assert_eq!(
        counts.collect::<Vec<_>>(),
        [("implausible", 120), ("no_rows", 1)]
    );
    assert_eq!(report.faults.len(), 101);
    assert_score(&report, 0.0);
    let said = text::data_quality(&report);
    assert!(
        said.starts_with("Too little of the data can be used: of one value only 0 %, and 98 % is needed. The checks read 120 rows.\n"),
        "{said}"
    );
    assert!(said.contains("  and 115 more like these; `--format json` lists up to 100\n"));
}

#[test]
fn the_text_names_each_row_and_what_to_do() {
    let mut rows = with_a_hole();
    rows[3].3 = String::new();
    let said = text::data_quality(&report(&rows, &[GOOD, STATE]));
    assert_eq!(
        said,
        "Too little of the data can be used: of one value only 83 %, and 98 % is needed. The checks read 342 rows.\n  \
         throughput(sink): 83 % can be used, 98 % is needed (16 % of the time cannot be used, 1 of 102 rows cannot be used)\n\
         \nWrong, or missing for a check:\n  \
         row 5: Line good has no value\n    \
         write the value, or take the row out\n\
         \nLook at these; they can be how the plant was:\n  \
         row 32: Line good has no usable row from 2026-03-02T06:59:08Z to 2026-03-02T07:37:11Z, for 38 min 3 s; the next longest such time is 4 min 1 s, and Weld worked on\n    \
         if nobody worked then, such as at night, give the model a ShiftCalendar; if rows are missing, add them, or leave the period out with `periods.except`\n"
    );
}

#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_document_reads_back_and_follows_its_schema() {
    let mut rows = with_a_hole();
    rows[3].3 = String::new();
    let document = report(&rows, &[GOOD, LEVEL]);
    let text = document.to_text();
    let read: DataQualityDocument = decode_str(&text, Format::Json).unwrap();
    assert_eq!(read, document);
    assert_eq!(read.to_text(), text);
}

/// What `check-data` refuses, with the words of `compare` where it has them.
#[test]
fn what_cannot_be_checked_is_refused() {
    let refused = |model: &str, csv: &str, checks: &str| {
        let failure = run(model, csv, checks).err();
        failure.map(|failure| {
            let first = &failure.diagnostics[0];
            (
                first.type_name.clone(),
                first.path.clone().unwrap_or_default(),
            )
        })
    };
    let checks = |check: &str| format!("format: taktsim-checks/1\nchecks: [{check}]");
    let rows = csv(&clean(4));
    let error = |name: &str, path: &str| Some((name.to_owned(), path.to_owned()));
    assert_eq!(
        refused(
            &MODEL.replace(", start: \"2026-03-02T06:00:00Z\"", ""),
            &rows,
            &checks(GOOD)
        ),
        error("check_data.no_start", "experiment.start")
    );
    assert_eq!(
        refused(
            MODEL,
            &rows.replace("good,1,parts", "good,1,s"),
            &checks(GOOD)
        ),
        error("compare.unit_mismatch", "observations[2].unit")
    );
    assert_eq!(
        refused(MODEL, &rows.replace("state,3,", "state,8,"), &checks(STATE)).map(|e| e.0),
        Some("compare.unmapped_state".to_owned())
    );
    assert_eq!(
        refused(MODEL, &rows, &checks(&GOOD.replace("sink", "sank")))
            .map(|e| e.0.starts_with("checks.")),
        Some(true)
    );
}

/// A share just below the limit is shown with a decimal, not as the limit.
#[test]
fn a_share_just_below_the_limit() {
    let mut rows = clean(4);
    for row in rows
        .iter_mut()
        .filter(|row| row.2 == "good")
        .step_by(9)
        .take(4)
    {
        row.3 = String::new();
    }
    let report = report(&rows, &[GOOD]);
    // Without 4 of 120 rows 96.7 % are left; without 5 of 240, 97.9 %.
    assert!(text::data_quality(&report).contains("only 97 %, and 98 % is needed"));
    let mut rows = clean(8);
    for row in rows
        .iter_mut()
        .filter(|row| row.2 == "good")
        .step_by(9)
        .take(5)
    {
        row.3 = String::new();
    }
    let said = text::data_quality(&report_over(2, &rows, &[GOOD]));
    assert!(said.contains("only 97.9 %, and 98 % is needed"), "{said}");
    assert!(
        said.contains("throughput(sink): 97.9 % can be used"),
        "{said}"
    );
}

/// 29 minutes without rows cost the same as 29 minutes of rows without a value.
#[test]
fn rows_without_a_value_count_once() {
    let hole = 3600..5340;
    let mut absent = clean(4);
    absent.retain(|row| row.2 != "good" || !hole.contains(&row.0));
    let mut empty = clean(4);
    for row in &mut empty {
        if row.2 == "good" && hole.contains(&row.0) {
            row.3 = String::new();
        }
    }
    let absent = report(&absent, &[GOOD, STATE]);
    let empty = report(&empty, &[GOOD, STATE]);
    assert_eq!(empty.checks[0].faulty_rows, 0);
    assert_eq!(empty.counts[0].kind, "missing_value");
    assert!(absent.score < 0.98 && !absent.passed);
    assert_score(&empty, absent.score);

    // An empty reading at the end of a period takes the period, and nothing more.
    let mut rows = clean(8);
    let last = nth(&rows, "total", 48);
    rows[last].3 = String::new();
    let counter = report_over(2, &rows, &[TOTAL]);
    assert_eq!(counter.checks[0].faulty_rows, 0);
    assert_score(&counter, 0.5);
}

/// A station that is often starved for a short time has not stood still: three hours without
/// rows are named, and cost their time.
#[test]
fn a_station_that_is_often_starved_hides_no_hole() {
    let mut rows = clean(12);
    rows.retain(|row| row.2 != "state" && (row.2 != "good" || !(10_800..21_600).contains(&row.0)));
    for k in 0..360 {
        // Busy for 40 s of every 2 min.
        rows.push((120 * k, "Weld", "state", "1".to_owned(), "1"));
        rows.push((120 * k + 40, "Weld", "state", "3".to_owned(), "1"));
    }
    let report = report_over(3, &rows, &[GOOD, STATE]);
    let after = nth(&rows, "good", 90);
    assert_eq!(faults(&report), [("silence", line(after), line(after - 1))]);
    assert!(report.faults[0].message.ends_with("Weld worked on"));
    assert!(report.score < 0.76 && !report.passed);
}

/// What looks odd and can be true is at most named, and costs nothing.
#[test]
fn what_can_be_true_costs_nothing() {
    // A state that holds all day, an empty buffer, and a quality of 100 % every time.
    let mut rows = clean(48);
    for row in &mut rows {
        match row.2 {
            "state" => row.3 = "1".to_owned(),
            "level" => row.3 = "0".to_owned(),
            "oee" => row.3 = "100".to_owned(),
            _ => {}
        }
    }
    let constant = report_over(12, &rows, &[STATE, LEVEL, OEE]);
    assert_eq!(faults(&constant), []);
    assert_score(&constant, 1.0);

    // A buffer that is full all the time is named.
    for row in rows.iter_mut().filter(|row| row.2 == "level") {
        row.3 = "9".to_owned();
    }
    let full = report_over(12, &rows, &[LEVEL]);
    assert_eq!(full.counts.len(), 1);
    assert_eq!(faults(&full)[0].0, "unchanged");
    assert_score(&full, 1.0);

    // Two lanes whose parts are finished in the same instants.
    let mut rows = clean(4);
    rows.retain(|row| row.2 == "good");
    let lanes: Vec<Row> = rows
        .iter()
        .flat_map(|row| [row.clone(), row.clone()])
        .collect();
    assert_score(&report(&lanes, &[GOOD]), 1.0);

    // A state that held on through the second period, without a row in it.
    let mut rows = clean(12);
    rows.retain(|row| row.2 == "state" && !(14_400..=28_800).contains(&row.0));
    let held = report_over(3, &rows, &[STATE]);
    assert_eq!(held.counts[0].kind, "quiet_period");
    assert!(held.faults.iter().all(|fault| !fault.certain));
    assert_score(&held, 1.0);
    // Parts that are missing for as long are another matter: `compare` has no value.
    let mut rows = clean(12);
    rows.retain(|row| row.2 == "good" && !(14_400..=28_800).contains(&row.0));
    let parts = report_over(3, &rows, &[GOOD]);
    assert_eq!(parts.faults[0].kind, "no_rows");
    assert_score(&parts, 2.0 / 3.0);
}

const DOWN: &str = "{metric: \"stops(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}}";
const DOWN_FOR: &str = "{metric: \"stop_length(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}}";

/// How a good file can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Good {
    /// Parts at random times, from a line that runs on.
    Steady,
    /// The line stands still once for 30 to 90 min, and the states say so.
    Breakdown,
    /// The same, and no check reads the states.
    UnseenBreakdown,
    /// Three days with a stop or two, all of them written to the minute.
    RareStops,
    /// The station is busy all day.
    AllDay,
    /// Every time is written to the minute, and two lanes end in it together.
    ToTheMinute,
}

/// A good file of eight hours, or of three days with few stops, and its checks.
#[allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // Test helper.
fn good_file(how: Good, seed: u64) -> (Vec<Row>, u32, Vec<&'static str>) {
    let mut stream = Stream::new(seed, StreamKey::new("plant", "log"));
    let mut draw = |from: f64, to: f64| (from + (to - from) * stream.next_open01()) as u64;
    let hours = if how == Good::RareStops { 72 } else { 8 };
    let end = 3600 * hours;
    let breakdown = match how {
        Good::Breakdown | Good::UnseenBreakdown => {
            let from = draw(3600.0, 18_000.0);
            from..from + draw(1800.0, 5400.0)
        }
        Good::Steady | Good::RareStops | Good::AllDay | Good::ToTheMinute => end..end,
    };
    let minute = |t: u64| {
        if how == Good::ToTheMinute {
            t / 60 * 60
        } else {
            t
        }
    };
    let (mut parts, mut states, mut levels, mut stops) = (vec![], vec![], vec![], vec![]);
    states.push((0, "Weld", "state", "1".to_owned(), "1"));
    levels.push((0, "Buffer", "level", "2".to_owned(), "parts"));
    let (mut t, mut level) = (0, 2);
    loop {
        // A cycle with its wait: 40 s busy, and then starved.
        let busy = t + 40;
        t = busy + draw(5.0, 160.0);
        if breakdown.contains(&t) {
            states.push((
                breakdown.start.max(busy),
                "Weld",
                "state",
                "5".to_owned(),
                "1",
            ));
            t = breakdown.end;
        } else if how != Good::AllDay {
            states.push((minute(busy), "Weld", "state", "3".to_owned(), "1"));
        }
        if t >= end {
            break;
        }
        states.push((minute(t), "Weld", "state", "1".to_owned(), "1"));
        let lead = minute(draw(500.0, 900.0)).to_string();
        for _ in 0..if how == Good::ToTheMinute { 2 } else { 1 } {
            parts.push((minute(t), "Line", "good", "1".to_owned(), "parts"));
            parts.push((minute(t), "Line", "lead_time", lead.clone(), "s"));
        }
        level = if level == 0 || (level < 9 && draw(0.0, 2.0) == 0) {
            level + 1
        } else {
            level - 1
        };
        levels.push((minute(t), "Buffer", "level", level.to_string(), "parts"));
    }
    if how == Good::RareStops {
        for _ in 0..draw(1.0, 4.0) {
            let length = (60 * draw(1.0, 4.0)).to_string();
            stops.push((draw(0.0, 4320.0) * 60, "Cut", "jam", length, "s"));
        }
        return (stops, 18, vec![DOWN, DOWN_FOR]);
    }
    let checks = match how {
        Good::UnseenBreakdown => vec![GOOD, LEAD, LEVEL],
        Good::Steady | Good::Breakdown | Good::RareStops | Good::AllDay | Good::ToTheMinute => {
            vec![GOOD, LEAD, LEVEL, STATE]
        }
    };
    ([parts, states, levels].concat(), 2, checks)
}

/// A good file passes: of 120 made in six ways, at most 5 in 100 may fail.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn good_files_pass() {
    let model = MODEL.replace(
        "id: cut, type: Machine, cycle_time: 1min",
        "id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 30min}, duration: 2min}]",
    );
    let mut failed = Vec::new();
    for how in [
        Good::Steady,
        Good::Breakdown,
        Good::UnseenBreakdown,
        Good::RareStops,
        Good::AllDay,
        Good::ToTheMinute,
    ] {
        for seed in 0..20 {
            let (rows, count, checks) = good_file(how, seed);
            let checks = format!(
                "format: taktsim-checks/1\nperiods: {{every: 4h, count: {count}}}\nchecks: [{}]\n",
                checks.join(", ")
            );
            let report = run(&model, &csv(&rows), &checks).unwrap();
            if !report.passed {
                let first = report.faults.first().map(|fault| fault.message.clone());
                failed.push((how, seed, report.score, first));
            }
        }
    }
    assert!(failed.len() <= 6, "{failed:#?}");
}

/// Each check has the limit that a row missing from it deserves, and one that falls short
/// decides, also where another one has the lower score.
#[test]
fn each_check_has_its_own_limit() {
    let mut rows = clean(8);
    let empty = |rows: &mut Vec<Row>, signal: &str, count: usize| {
        let of_signal = rows.iter_mut().filter(|row| row.2 == signal);
        of_signal
            .step_by(9)
            .take(count)
            .for_each(|row| row.3 = String::new());
    };
    let limits = [
        (GOOD, 0.98),
        (STATE, 0.98),
        (LEAD, 0.9),
        (TOTAL, 0.9),
        (HOURLY, 0.9),
        (LEVEL, 0.9),
        (OEE, 0.9),
    ];
    for (check, wanted) in limits {
        let report = report_over(2, &rows, &[check]);
        assert_eq!(
            (report.checks[0].wanted, report.wanted),
            (wanted, wanted),
            "{check}"
        );
    }

    // 20 of 240 lead times: 91.7 % are enough for a mean.
    empty(&mut rows, "lead_time", 20);
    let lead = report_over(2, &rows, &[GOOD, LEAD]);
    assert!(lead.passed);
    assert_eq!((lead.score, lead.wanted), (lead.checks[1].score, 0.9));
    // 6 of 240 parts: 97.5 % are not, and that decides.
    empty(&mut rows, "good", 6);
    let parts = report_over(2, &rows, &[LEAD, GOOD]);
    assert!(!parts.passed && parts.checks[0].score < parts.score);
    assert_eq!((parts.score, parts.wanted), (0.975, 0.98));
}

/// A stop whose length is missing is a stop, here and in `compare`; for the average length it
/// is a row without a value, and somebody has to know that the long ones may be missing.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_stop_without_a_length() {
    let model = MODEL.replace(
        "id: cut, type: Machine, cycle_time: 1min",
        "id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 30min}, duration: 2min}]",
    );
    let csv = "timestamp,entity,signal,value,unit\n\
        2026-03-02T06:30:00Z,Cut,jam,120,s\n\
        2026-03-02T07:30:00Z,Cut,jam,,s\n";
    let checks = "format: taktsim-checks/1\nchecks: [\
        {metric: \"stops(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}}, \
        {metric: \"stop_length(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}}]";
    let report = run(&model, csv, checks).unwrap();
    let scores: Vec<f64> = report.checks.iter().map(|check| check.score).collect();
    assert_eq!(scores, [1.0, 0.5]);
    assert_eq!(
        faults(&report),
        [("missing_value", 3, 0), ("lengths_missing", 0, 0)]
    );
    assert!(report.faults.iter().all(|fault| fault.checks == [1]));
    let said = text::data_quality(&report);
    assert!(
        said.contains("write how long it took, or leave the row: it still counts as a stop"),
        "{said}"
    );
    assert!(said.contains("1 of 2 stops of Cut jam have no length\n    write them in: if those were the long stops, the average is too short"), "{said}");
    // With the stops alone nothing is missing.
    let only = checks.split(", {metric").next().unwrap().to_owned() + "]";
    let report = run(&model, csv, &only).unwrap();
    assert!(report.passed && report.faults.is_empty());
}
