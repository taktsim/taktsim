//! What a station finishes at the very instant a shift ends or starts (ADR-0037 §8, issue
//! #282): it counts in the shift before, in which the station did the work. Every count is
//! worked out by hand, from constant times that divide the shifts.

mod support;

use support::{TempDir, run_text};
use taktsim_run::{ResultDocument, RunRequest};

/// Two shifts of an hour with an hour between them.
const GAP: &[(&str, &str)] = &[("06:00", "07:00"), ("08:00", "09:00")];
/// Two shifts that touch.
const TOUCH: &[(&str, &str)] = &[("06:00", "07:00"), ("07:00", "08:00")];
/// Two that touch, a gap, and a third.
const BOTH: &[(&str, &str)] = &[("06:00", "07:00"), ("07:00", "08:00"), ("10:00", "11:00")];

/// A calendar `id` with these shifts, from Monday on.
fn calendar(id: &str, shifts: &[(&str, &str)]) -> String {
    let entries: Vec<String> = shifts
        .iter()
        .enumerate()
        .map(|(i, (from, to))| {
            format!("{{shift: s{i}, days: [mon], from: \"{from}\", to: \"{to}\"}}")
        })
        .collect();
    format!(
        "  - {{id: {id}, type: ShiftCalendar, pattern: [{}]}}\n",
        entries.join(", ")
    )
}

/// The result of a model from Monday 06:00 over `experiment`'s other keys, with `rest` from
/// the components on.
#[allow(clippy::unwrap_used)] // Test helper.
fn run(experiment: &str, lists: &str, components: &str, rest: &str) -> ResultDocument {
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: bounds}}\n\
         experiment: {{start: \"2026-03-02T06:00:00+01:00\", {experiment}}}\n\
         {lists}components:\n{components}  - {{id: sink, type: Sink}}\n{rest}"
    );
    let dir = TempDir::new();
    run_text(&yaml, &RunRequest::new(), &dir.store())
        .unwrap()
        .result
}

/// A line of one station that is fed at once, over `shifts` and six hours.
fn one_station(station: &str, shifts: &[(&str, &str)], work: &str) -> ResultDocument {
    run(
        "type: terminating, horizon: 6h",
        "",
        &format!(
            "{}  - {{id: source, type: Source}}\n  - {{id: w, {station}}}\n",
            calendar("day", shifts)
        ),
        &format!(
            "flow:\n  - [source, w, sink]\n\
             shifts:\n  - {{calendar: day, applies_to: [w], work: {work}}}\n"
        ),
    )
}

/// The total of `name`, or its `factor` row, in each shift of `calendar`; 0 for no row.
#[allow(clippy::unwrap_used)] // Test helper.
fn per_shift(
    result: &ResultDocument,
    calendar: &str,
    name: &str,
    factor: Option<&str>,
) -> Vec<f64> {
    let shifts = result.shifts.as_ref().unwrap().iter();
    shifts
        .filter(|shift| shift.calendar == calendar)
        .map(|shift| {
            let metric = shift.metrics.iter().find(|m| m.name == name);
            let mut rows = metric.iter().flat_map(|m| &m.values);
            let row = rows.find(|row| {
                let mut labels = row.labels.iter().flatten();
                match factor {
                    Some(factor) => labels.any(|(_, value)| value == factor),
                    None => labels.next().is_none(),
                }
            });
            row.map_or(0.0, |row| row.value.as_f64().unwrap())
        })
        .collect()
}

fn performance(result: &ResultDocument) -> Vec<f64> {
    per_shift(result, "day", "oee(w)", Some("performance"))
}

const SCRAPS: &str = "type: Inspection, inspection_time: 1min, scrap_rate: 100%";

/// Issue #282. A scrap at each full minute, so 60 in each hour, whether a gap follows the
/// shift, another shift, or both in turn; under `pause` an inspection that can scrap ends
/// at the bound too (§5). None is counted twice, and none is lost.
#[test]
fn each_shift_has_the_last_scrap_of_its_own() {
    for work in ["finish", "pause"] {
        for shifts in [GAP, TOUCH, BOTH] {
            let result = one_station(SCRAPS, shifts, work);
            let scrapped = per_shift(&result, "day", "scrapped(w)", None);
            assert_eq!(scrapped, vec![60.0; shifts.len()], "{work} {shifts:?}");
            assert_eq!(performance(&result), vec![1.0; shifts.len()], "{work}");
        }
    }
}

/// Under `pause`, the 60th cycle of a Machine has no time left as a shift ends before a gap,
/// and ends as the station is back (§5). The work was done in the shift before, so the cycle
/// counts there; in the shift that starts then, it would be the 61st if another shift
/// followed at once, as in the second line. The last shift's own 60th waits for a shift that
/// does not come. The Sink follows no calendar: the unit arrives as the next shift starts.
#[test]
fn a_cycle_held_over_a_gap_is_the_shift_s_before() {
    let line = "type: Machine, cycle_time: 1min";
    let result = one_station(line, BOTH, "pause");
    assert_eq!(performance(&result), [1.0, 1.0, 59.0 / 60.0]);
    let delivered = per_shift(&result, "day", "delivered(sink)", None);
    assert_eq!(delivered, [59.0, 60.0, 60.0]);

    let night_first = &[("06:00", "07:00"), ("08:00", "09:00"), ("09:00", "10:00")];
    let result = one_station(line, night_first, "pause");
    assert_eq!(performance(&result), [1.0, 1.0, 59.0 / 60.0]);
}

/// A station that is never without work performs at 100 % where its cycle divides the shift,
/// and never above: the fault of counting both ends of a window.
#[test]
fn no_shift_performs_above_its_time() {
    for time in ["1min", "5min", "30min", "1h"] {
        for station in [
            format!("type: Machine, cycle_time: {time}"),
            format!("type: Inspection, inspection_time: {time}"),
        ] {
            for shifts in [GAP, TOUCH, BOTH] {
                let whole = performance(&one_station(&station, shifts, "finish"));
                assert_eq!(whole, vec![1.0; shifts.len()], "{station} {shifts:?}");
                let paused = performance(&one_station(&station, shifts, "pause"));
                assert!(
                    paused.iter().all(|p| *p <= 1.0),
                    "{station} {shifts:?} {paused:?}"
                );
            }
        }
    }
}

/// Two calendars, 06:00 to 08:00 and 06:00 to 10:00, each with a station of its own that
/// scraps a unit a minute. A shift counts at its end only what its own station finishes: the
/// other one works on, so its scrap at 08:00 is outside, as a unit made there by a Source on no
/// calendar is.
#[test]
fn a_shift_s_end_is_for_the_stations_of_its_calendar() {
    let result = run(
        "type: terminating, horizon: 6h",
        "",
        &format!(
            "{}{}  - {{id: s1, type: Source}}\n  - {{id: s2, type: Source}}\n\
             \x20 - {{id: free, type: Source, interarrival: 1min}}\n\
             \x20 - {{id: w, {SCRAPS}}}\n  - {{id: v, {SCRAPS}}}\n",
            calendar("short", &[("06:00", "08:00")]),
            calendar("long", &[("06:00", "10:00")])
        ),
        "flow:\n  - [s1, w, sink]\n  - [s2, v, sink]\n  - [free, sink]\n\
         shifts:\n  - {calendar: short, applies_to: [w], work: finish}\n\
         \x20 - {calendar: long, applies_to: [v], work: finish}\n",
    );
    let of = |calendar, name| per_shift(&result, calendar, name, None);
    assert_eq!(of("short", "scrapped(w)"), [120.0]);
    assert_eq!(of("short", "scrapped(v)"), [119.0]);
    assert_eq!(of("short", "created(free)"), [119.0]);
    assert_eq!(of("long", "scrapped(w)"), [120.0]);
    assert_eq!(of("long", "scrapped(v)"), [240.0]);
}

/// What is finished as the warm-up ends was done in it. The run counts it, as it always did:
/// 121 from minute 60 to 180, both included. No shift does.
#[test]
fn the_end_of_the_warm_up_is_no_shift_s() {
    let result = run(
        "type: steady_state, warm_up: 1h, horizon: 3h",
        "",
        &format!(
            "{}  - {{id: source, type: Source}}\n  - {{id: w, {SCRAPS}}}\n",
            calendar("day", &[("06:00", "07:00"), ("07:00", "09:00")])
        ),
        "flow:\n  - [source, w, sink]\n\
         shifts:\n  - {calendar: day, applies_to: [w], work: finish}\n",
    );
    let inspected = result.metrics.iter().find(|m| m.name == "inspected(w)");
    let whole = inspected.and_then(|m| m.values.first()?.value.as_f64());
    assert_eq!(whole, Some(121.0));
    assert_eq!(per_shift(&result, "day", "inspected(w)", None), [120.0]);
}

const LISTS: &str = "materials:\n  - {id: panel, unit: parts}\n  - {id: bolt, unit: parts}\n\
     \x20 - {id: board, unit: parts}\n\
     products:\n  - {id: frame, bom: [{material: panel, qty: 1 parts}, {material: bolt, qty: 2 parts}]}\n";

/// An Assembly makes its unit and consumes the parts as a cycle begins: at 07:00, for the
/// second shift. The cycle that ends then is the first one's. Each has 60 of both.
#[test]
fn an_assembly_begins_in_the_shift_that_starts() {
    for shifts in [GAP, TOUCH, BOTH] {
        let result = run(
            "type: terminating, horizon: 6h",
            LISTS,
            &format!(
                "{}  - {{id: panels, type: Source, material: panel}}\n\
                 \x20 - {{id: bolts, type: Source, material: bolt}}\n\
                 \x20 - {{id: w, type: Assembly, produces: frame, cycle_time: 1min}}\n",
                calendar("day", shifts)
            ),
            "flow:\n  - [panels, w, sink]\n  - [bolts, w]\n\
             shifts:\n  - {calendar: day, applies_to: [w], work: finish}\n",
        );
        let of = |name| per_shift(&result, "day", name, None);
        let each = |count| vec![count; shifts.len()];
        assert_eq!(performance(&result), each(1.0), "{shifts:?}");
        assert_eq!(of("created(w)"), each(60.0), "{shifts:?}");
        assert_eq!(of("consumed(w)"), each(180.0), "{shifts:?}");
    }
}

/// A Split takes its unit apart as the cycle ends, so the last one of a shift, and its four
/// boards, are that shift's.
#[test]
fn a_split_s_last_pieces_are_the_shift_s() {
    for shifts in [GAP, TOUCH, BOTH] {
        let result = run(
            "type: terminating, horizon: 6h",
            LISTS,
            &format!(
                "{}  - {{id: panels, type: Source, material: panel}}\n\
                 \x20 - {{id: w, type: Split, takes: panel, gives: [{{material: board, qty: 4 parts}}], cycle_time: 1min}}\n",
                calendar("day", shifts)
            ),
            "flow:\n  - [panels, w, sink]\n\
             shifts:\n  - {calendar: day, applies_to: [w], work: finish}\n",
        );
        let of = |name| per_shift(&result, "day", name, None);
        let each = |count| vec![count; shifts.len()];
        assert_eq!(performance(&result), each(1.0), "{shifts:?}");
        assert_eq!(of("consumed(w)"), each(60.0), "{shifts:?}");
        assert_eq!(of("created(w)"), each(240.0), "{shifts:?}");
    }
}
