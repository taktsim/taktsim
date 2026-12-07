//! KPIs per shift (ADR-0037 §8), worked out by hand from constant times, and the
//! limit on shifts at load and at the flag.
//!
//! The line of every case here: a Source that makes a part every 30 s and holds it
//! until `cut` takes it, `cut` with a cycle of 1 min, and a Sink. `cut` follows the
//! vocabulary's two-shift calendar under `work: pause`, so it is busy through all
//! working time and off through every break and night, and a cycle under way when
//! working time ends finishes when it begins again.

mod support;

use support::{TempDir, run_text};
use taktsim_run::{AccuracyKind, Over, ResultDocument, RunRequest, ShiftEntry};
use taktsim_units::SimDuration;

/// The vocabulary's calendar, without holidays.
const CALENDAR: &str = "\x20 - id: two-shift\n\
     \x20   type: ShiftCalendar\n\
     \x20   pattern:\n\
     \x20     - {shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\", breaks: [{from: \"09:00\", to: \"09:15\"}, {from: \"11:45\", to: \"12:15\"}]}\n\
     \x20     - {shift: late, days: [mon, tue, wed, thu, fri], from: \"14:00\", to: \"22:00\", breaks: [{from: \"18:00\", to: \"18:30\"}]}\n";

/// The line, from `start` over `experiment`'s other keys.
fn line(start: &str, experiment: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: shifts}}\n\
         experiment: {{type: terminating, start: \"{start}\", {experiment}}}\n\
         components:\n{CALENDAR}\
         \x20 - {{id: source, type: Source, interarrival: 30s}}\n\
         \x20 - {{id: cut, type: Machine, cycle_time: 1min}}\n\
         \x20 - {{id: sink, type: Sink}}\n\
         flow:\n  - [source, cut, sink]\n\
         shifts:\n  - {{calendar: two-shift, applies_to: [cut], work: pause}}\n"
    )
}

#[allow(clippy::unwrap_used)] // Test helper.
fn run(yaml: &str, request: &RunRequest<'_>) -> ResultDocument {
    let dir = TempDir::new();
    run_text(yaml, request, &dir.store()).unwrap().result
}

fn hours(n: u64) -> SimDuration {
    SimDuration::from_nanos(n * 3_600_000_000_000)
}

/// The value of `name`'s row whose labels hold `label`, or its only row.
#[allow(clippy::unwrap_used)] // Test helper.
fn value(metrics: &[taktsim_run::Metric], name: &str, label: Option<&str>) -> f64 {
    let metric = metrics.iter().find(|m| m.name == name).unwrap();
    let row = match label {
        Some(word) => metric
            .values
            .iter()
            .find(|v| v.labels.iter().flatten().any(|(_, w)| w == word))
            .unwrap(),
        None => &metric.values[0],
    };
    row.value.as_f64().unwrap()
}

fn close(found: f64, expected: f64) -> bool {
    (found - expected).abs() <= 1e-12
}

/// Over Monday 00:00 to Monday 00:00, with no holiday: per day 16 h of shifts with
/// 45 + 30 min of breaks, so 5 × 14.75 h = 73.75 h working, 5 × 1.25 h = 6.25 h of
/// breaks and 168 − 80 = 88 h off. `cut` is busy exactly while the calendar works,
/// and off the rest: 6.25 + 88 = 94.25 h.
#[test]
fn a_week_of_state_shares_by_hand() {
    let result = run(
        &line("2026-03-23T00:00:00+01:00", "horizon: 7d"),
        &RunRequest::new(),
    );
    let week = 168.0;
    let calendar = "state_shares(two-shift)";
    assert!(close(
        value(&result.metrics, calendar, Some("working")),
        73.75 / week
    ));
    assert!(close(
        value(&result.metrics, calendar, Some("break")),
        6.25 / week
    ));
    assert!(close(
        value(&result.metrics, calendar, Some("off")),
        88.0 / week
    ));
    let cut = "state_shares(cut)";
    assert!(close(
        value(&result.metrics, cut, Some("busy")),
        73.75 / week
    ));
    assert!(close(
        value(&result.metrics, cut, Some("off")),
        94.25 / week
    ));
    assert!(close(value(&result.metrics, cut, Some("idle")), 0.0));
}

/// From Monday 06:00 over two days: four shifts, each 8 h.
///
/// - Early, 06:00 to 14:00: 8 h less 45 min of breaks is 435 working minutes. The
///   first part comes at 06:00:30, so `cut` is idle for 30 s and then busy, and the
///   k-th cycle ends 30 s after the k-th working minute: the 434th at 13:59:30, the
///   435th at 14:00:30, in the late shift. The early one delivers 434. A cycle under
///   way when a break begins has 30 s left, and ends 30 s after the break.
/// - Late, 14:00 to 22:00: 450 working minutes, cycles 435 to 884; the 885th has
///   30 s left at 22:00 and ends at 06:00:30 the next morning.
/// - Tuesday early: cycles 885 to 1,319, 435; Tuesday late: 450. The 1,770th has
///   30 s left at 22:00 and would end after the horizon, Wednesday 06:00, so every
///   delivery of the run is in a shift.
///
/// Throughput is per second of the shift: 434 / 28,800 s. `cut` is busy 7.25 h less
/// 30 s of Monday's early shift and idle those 30 s, busy 7.25 h of Tuesday's and
/// 7.5 h of each late one, off the rest; the calendar's working and break shares
/// sum to one in each.
#[test]
fn kpis_per_shift_by_hand() {
    let result = run(
        &line("2026-03-23T06:00:00+01:00", "horizon: 2d"),
        &RunRequest::new(),
    );
    let shifts = result.shifts.as_ref().unwrap();
    let listed: Vec<(u32, &str, &str, &str, &str)> = shifts
        .iter()
        .map(|s| {
            (
                s.number,
                s.shift.as_str(),
                s.date.as_str(),
                s.from.as_str(),
                s.to.as_str(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (
                0,
                "early",
                "2026-03-23",
                "2026-03-23T06:00:00+01:00",
                "2026-03-23T14:00:00+01:00"
            ),
            (
                1,
                "late",
                "2026-03-23",
                "2026-03-23T14:00:00+01:00",
                "2026-03-23T22:00:00+01:00"
            ),
            (
                2,
                "early",
                "2026-03-24",
                "2026-03-24T06:00:00+01:00",
                "2026-03-24T14:00:00+01:00"
            ),
            (
                3,
                "late",
                "2026-03-24",
                "2026-03-24T14:00:00+01:00",
                "2026-03-24T22:00:00+01:00"
            ),
        ]
    );
    let windows: Vec<Over> = shifts.iter().map(|s| s.over).collect();
    let window = |from, to| Over::Window {
        from: hours(from),
        to: hours(to),
    };
    assert_eq!(
        windows,
        [window(0, 8), window(8, 16), window(24, 32), window(32, 40)]
    );
    assert!(shifts.iter().all(|s| s.whole && s.calendar == "two-shift"));

    let delivered: Vec<f64> = shifts
        .iter()
        .map(|s| value(&s.metrics, "delivered(sink)", None))
        .collect();
    assert_eq!(delivered, [434.0, 450.0, 435.0, 450.0]);
    for (shift, count) in shifts.iter().zip(&delivered) {
        assert!(close(
            value(&shift.metrics, "throughput(sink)", None),
            count / 28_800.0
        ));
        let working_hours = if shift.shift == "early" { 7.25 } else { 7.5 };
        let idle = if shift.number == 0 {
            30.0 / 3_600.0
        } else {
            0.0
        };
        let share = |state| value(&shift.metrics, "state_shares(cut)", Some(state));
        assert!(
            close(share("busy"), (working_hours - idle) / 8.0),
            "{}",
            shift.number
        );
        assert!(close(share("idle"), idle / 8.0), "{}", shift.number);
        assert!(
            close(share("off"), (8.0 - working_hours) / 8.0),
            "{}",
            shift.number
        );
        let working = value(&shift.metrics, "state_shares(two-shift)", Some("working"));
        let pause = value(&shift.metrics, "state_shares(two-shift)", Some("break"));
        assert!(close(working + pause, 1.0));
    }
    // The shifts' deliveries and those outside every shift add up to the run's;
    // here none is outside.
    let run_delivered = value(&result.metrics, "delivered(sink)", None);
    assert!(close(run_delivered, delivered.iter().sum()));
}

/// Monday's early shift under `work: finish` (ADR-0037 §5). The first part comes at
/// 06:00:30, so cycles end at half minutes; the one under way at 09:00 runs on into
/// the break and ends at 09:00:30, and `cut` is off only from then. Its part stays
/// in `cut` until 09:15, and the next cycle starts then, so cycles end on the minute
/// after it: the one ending at 11:45, as the next break begins, ends there and waits
/// until 12:15. Busy: 06:00:30 to 09:00:30, 09:15 to 11:45 and 12:15 to 14:00, 435
/// minutes, 7.25 h; idle 30 s; off 45 min less 30 s. The deliveries are the same as
/// under `pause`: 180 + 150 + 104 = 434.
#[test]
fn finish_runs_into_the_break() {
    let result = run(
        &line("2026-03-23T06:00:00+01:00", "horizon: 1d").replace("work: pause", "work: finish"),
        &RunRequest::new(),
    );
    let early = &result.shifts.as_ref().unwrap()[0];
    assert_eq!((early.number, early.shift.as_str()), (0, "early"));
    assert!(close(value(&early.metrics, "delivered(sink)", None), 434.0));
    let half_minute = 30.0 / 3_600.0;
    let share = |state| value(&early.metrics, "state_shares(cut)", Some(state));
    assert!(close(share("busy"), 7.25 / 8.0));
    assert!(close(share("idle"), half_minute / 8.0));
    assert!(close(share("off"), (0.75 - half_minute) / 8.0));
}

/// A warm-up that covers a shift leaves it out, keeping the numbers of the rest; a
/// horizon inside a shift cuts it, and says so.
#[test]
fn cut_shifts_say_so_and_numbers_count_from_time_zero() {
    let result = run(
        &line("2026-03-23T06:00:00+01:00", "horizon: 12h"),
        &RunRequest::new(),
    );
    let shifts = result.shifts.as_ref().unwrap();
    let cut: Vec<(u32, bool, Over)> = shifts.iter().map(|s| (s.number, s.whole, s.over)).collect();
    assert_eq!(
        cut,
        [
            (
                0,
                true,
                Over::Window {
                    from: hours(0),
                    to: hours(8)
                }
            ),
            (
                1,
                false,
                Over::Window {
                    from: hours(8),
                    to: hours(12)
                }
            ),
        ]
    );
    let steady = line("2026-03-23T06:00:00+01:00", "horizon: 2d")
        .replace("type: terminating", "type: steady_state, warm_up: 8h");
    let result = run(&steady, &RunRequest::new());
    let numbers: Vec<u32> = result
        .shifts
        .as_ref()
        .unwrap()
        .iter()
        .map(|s| s.number)
        .collect();
    assert_eq!(numbers, [1, 2, 3]);
}

/// A model without a calendar has no `shifts` key at all.
#[test]
fn no_calendar_no_shifts() {
    let yaml = "format: \"1.0\"\nmodel: {name: plain}\n\
                experiment: {type: terminating, horizon: 1h}\n\
                components:\n  - {id: source, type: Source, interarrival: 30s}\n\
                \x20 - {id: cut, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}\n\
                flow:\n  - [source, cut, sink]\n";
    let result = run(yaml, &RunRequest::new());
    assert_eq!(result.shifts, None);
    assert!(!result.to_text().contains("\"shifts\""));
}

/// The rows of one shift across replications.
fn per_replication(shift: &ShiftEntry, name: &str) -> Option<usize> {
    shift
        .metrics
        .iter()
        .find(|m| m.name == name)?
        .values
        .first()?
        .per_replication
        .as_ref()
        .map(|p| p.values.len())
}

/// §8's accuracy: a single run's shift values say they come from one replication,
/// and never an interval over the shifts of that run; across replications each shift
/// has its own column and interval.
#[test]
fn one_run_has_no_interval_over_its_shifts_and_replications_give_one() {
    let random = line("2026-03-23T06:00:00+01:00", "horizon: 2d").replace(
        "cycle_time: 1min",
        "cycle_time: {dist: exponential, mean: 1min}",
    );
    let one = run(
        &random,
        &RunRequest {
            seeds: &[1],
            ..RunRequest::new()
        },
    );
    for shift in one.shifts.as_ref().unwrap() {
        for metric in &shift.metrics {
            for row in &metric.values {
                let AccuracyKind::None { reason, .. } = &row.accuracy[0].kind else {
                    panic!("{:?}", row.accuracy[0]);
                };
                assert_eq!(reason, "single_replication", "{}", metric.name);
                assert!(row.per_replication.is_none());
            }
        }
    }
    let three = run(
        &random,
        &RunRequest {
            seeds: &[1, 2, 3],
            ..RunRequest::new()
        },
    );
    let shifts = three.shifts.as_ref().unwrap();
    assert_eq!(shifts.len(), 4);
    for shift in shifts {
        assert_eq!(per_replication(shift, "delivered(sink)"), Some(3));
        assert_eq!(per_replication(shift, "throughput(sink)"), Some(3));
    }
    // A model that draws nothing: its shifts carry the run's statement, as its
    // whole-run rows do (the slip recorded in ADR-0037 §8).
    let exact = run(
        &line("2026-03-23T06:00:00+01:00", "horizon: 2d"),
        &RunRequest::new(),
    );
    for shift in exact.shifts.as_ref().unwrap() {
        for metric in &shift.metrics {
            for row in &metric.values {
                let AccuracyKind::None { reason, .. } = &row.accuracy[0].kind else {
                    panic!("{:?}", row.accuracy[0]);
                };
                assert_eq!(reason, "no_random_draws", "{}", metric.name);
            }
        }
    }
}

/// §8's limit: at most 10,000 shifts of one calendar meet a run, refused at load at
/// `experiment.horizon` and, for another horizon, at the flag.
#[test]
fn too_many_shifts_is_refused_at_load_and_at_the_flag() {
    let dir = TempDir::new();
    let store = dir.store();
    // Ten shifts a week: 1,001 weeks hold 10,010.
    let long = line("2026-03-23T06:00:00+01:00", "horizon: 7007d");
    let refused = run_text(&long, &RunRequest::new(), &store).unwrap_err();
    let line_of = |failure: &taktsim_run::Failure| {
        let first = &failure.diagnostics[0];
        (first.type_name.clone(), first.path.clone())
    };
    assert_eq!(
        line_of(&refused),
        (
            "model.too_many_shifts".to_owned(),
            Some("experiment.horizon".to_owned())
        )
    );
    let short = line("2026-03-23T06:00:00+01:00", "horizon: 2d");
    let request = RunRequest {
        horizon: Some(hours(7007 * 24)),
        ..RunRequest::new()
    };
    let refused = run_text(&short, &request, &store).unwrap_err();
    assert_eq!(
        line_of(&refused),
        (
            "model.too_many_shifts".to_owned(),
            Some("--horizon".to_owned())
        )
    );
}

/// Planned stops per shift (ADR-0041 §8), from Monday 06:00 over a day. The early shift,
/// 06:00 to 14:00, has its break 09:00 to 09:15, `clean` 10:00 to 10:30 counting as a
/// loss, and `meeting` 13:00 to 13:20 as planned downtime; the late shift, 14:00 to
/// 22:00, has `wash` drawn at 21:40 for 30 min, cut at 22:00 to 20 min.
///
/// - Early: the calendar works 480 − 15 − 30 − 20 = 415 min, rests 15 and is in
///   `planned_stop` 50, which sum to 480. `cut` is `off` in the break and the meeting,
///   35 min, `stopped` in `clean`, 30 min, idle 30 s for its first part and busy
///   414.5 min; cycle k ends when it has been busy k min, so 414 end in the shift.
/// - Late: the calendar works 460 min and is in `planned_stop` 20; `cut` is busy 460
///   and `off` 20; cycles 415 to 874 end in it, 460.
#[test]
fn kpis_per_shift_with_planned_stops_by_hand() {
    let yaml = "format: \"1.0\"\nmodel: {name: shifts}\n\
                experiment: {type: terminating, start: \"2026-03-23T06:00:00+01:00\", horizon: 1d}\n\
                components:\n\
                \x20 - id: day\n\
                \x20   type: ShiftCalendar\n\
                \x20   pattern:\n\
                \x20     - {shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\", \
                breaks: [{from: \"09:00\", to: \"09:15\"}], planned_stops: [\
                {stop: clean, window: {from: \"10:00\", to: \"11:00\"}, after: 0s, duration: 30min, counts_as: loss}, \
                {stop: meeting, window: {from: \"13:00\", to: \"14:00\"}, after: 0s, duration: 20min}]}\n\
                \x20     - {shift: late, days: [mon, tue, wed, thu, fri], from: \"14:00\", to: \"22:00\", \
                planned_stops: [{stop: wash, window: {from: \"21:00\", to: \"22:00\"}, after: 40min, duration: 30min}]}\n\
                \x20 - {id: source, type: Source, interarrival: 30s}\n\
                \x20 - {id: cut, type: Machine, cycle_time: 1min}\n\
                \x20 - {id: sink, type: Sink}\n\
                flow:\n  - [source, cut, sink]\n\
                shifts:\n  - {calendar: day, applies_to: [cut], work: pause}\n";
    let result = run(yaml, &RunRequest::new());
    let shifts = result.shifts.as_ref().unwrap();
    assert_eq!(shifts.len(), 2);
    let delivered: Vec<f64> = shifts
        .iter()
        .map(|s| value(&s.metrics, "delivered(sink)", None))
        .collect();
    assert_eq!(delivered, [414.0, 460.0]);
    let minutes = |m: f64| m / 480.0;
    // working, break, planned_stop of the calendar; busy, idle, off, stopped of `cut`.
    let by_hand = [
        ([415.0, 15.0, 50.0], [414.5, 0.5, 35.0, 30.0]),
        ([460.0, 0.0, 20.0], [460.0, 0.0, 20.0, 0.0]),
    ];
    for (shift, (calendar, cut)) in shifts.iter().zip(by_hand) {
        let of = |name: &str, state: &str| value(&shift.metrics, name, Some(state));
        let mut sum = 0.0;
        for (state, m) in ["working", "break", "planned_stop"]
            .into_iter()
            .zip(calendar)
        {
            let found = of("state_shares(day)", state);
            assert!(
                close(found, minutes(m)),
                "{} {state}: {found}",
                shift.number
            );
            sum += found;
        }
        assert!(close(sum, 1.0), "{}", shift.number);
        for (state, m) in ["busy", "idle", "off", "stopped"].into_iter().zip(cut) {
            let found = of("state_shares(cut)", state);
            assert!(
                close(found, minutes(m)),
                "{} {state}: {found}",
                shift.number
            );
        }
    }
}
