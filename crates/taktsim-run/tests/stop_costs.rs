//! What each stop of a day cost (ADR-0077), on lines whose answers follow by hand: no
//! chance in them, one part per minute and no buffer, so a minute lost is a part lost.

use std::fmt::Write as _;
use std::sync::atomic::AtomicBool;

use taktsim_model::{Format, decode_str};
use taktsim_run::{
    DayOfStops, FailureClass, ModelSource, ObservationSource, StopCost, StopCostsDocument,
    StopCostsRequest, stop_costs, text,
};

/// Saw and weld in a row; `weld` and `saw` are more keys of each.
fn line(people: &str, saw: &str, weld: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: by-hand}}\n\
         experiment: {{type: terminating, horizon: 1h, start: \"2026-03-02T00:00:00Z\"}}\n\
         components:\n{people}\
         - {{id: source, type: Source}}\n\
         - {{id: saw, type: Machine, cycle_time: 1min{saw}}}\n\
         - {{id: weld, type: Machine, cycle_time: 1min{weld}}}\n\
         - {{id: sink, type: Sink}}\n\
         flow: [[source, saw, weld, sink]]\n"
    )
}

const JAM: &str = ", stops: [{stop: jam, every: {cycles: 50}, duration: 5min}]";
const JAM_BY: &str = ", stops: [{stop: jam, every: {cycles: 50}, duration: 5min, by: fitters}]";
const FITTER: &str = "- {id: fitters, type: Operator, people: 1}\n";

const CHECKS: &str = "format: taktsim-checks/1\n\
    periods: {every: 1h, count: 12}\n\
    checks:\n\
    - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 10%}}\n\
    - {metric: \"stops(saw)[stop=jam]\", data: {entity: Saw, signal: jam, kind: events}, threshold: {relative: 50%}}\n\
    - {metric: stops(weld), data: {entity: Weld, signal: [jam, odd], kind: events}, threshold: {relative: 50%}}\n\
    - {metric: \"stops(weld)[stop=jam]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n";

/// Twelve hours, each a day. The first starts empty. In each after it the line makes 2 or
/// 4 parts less than the model's 60; in the last one it makes `made`, with `stops`.
fn data(made: u32, stops: &[(&str, &str, u32, u32)]) -> String {
    let mut csv = "timestamp,entity,signal,value,unit\n".to_owned();
    let mut rows = Vec::new();
    for hour in 0..11 {
        rows.push((
            hour,
            59,
            format!("Line,good,{},parts", if hour % 2 == 0 { 58 } else { 56 }),
        ));
    }
    rows.push((11, 59, format!("Line,good,{made},parts")));
    for (entity, reason, minute, lasts) in stops {
        rows.push((11, *minute, format!("{entity},{reason},{lasts},min")));
    }
    rows.sort();
    for (hour, minute, rest) in rows {
        let _ = writeln!(csv, "2026-03-02T{hour:02}:{minute:02}:30Z,{rest}");
    }
    csv
}

fn ask<'a>(
    model: &'a str,
    csv: &'a str,
    more: impl FnOnce(&mut StopCostsRequest<'a>),
) -> Result<StopCostsDocument, String> {
    asked(model, csv, CHECKS, more)
}

#[allow(clippy::unwrap_used)] // Test helper.
fn asked<'a>(
    model: &'a str,
    csv: &'a str,
    checks: &'a str,
    more: impl FnOnce(&mut StopCostsRequest<'a>),
) -> Result<StopCostsDocument, String> {
    let registry = taktsim_components::standard().unwrap();
    let mut request = StopCostsRequest::new(
        ModelSource::Text(model, Format::Yaml),
        ObservationSource::Text(csv),
        ModelSource::Text(checks, Format::Yaml),
    );
    more(&mut request);
    stop_costs(&registry, &request).map_err(|failure| {
        assert_eq!(failure.class, FailureClass::Invalid, "{failure:?}");
        let first = &failure.diagnostics[0];
        assert!(first.allowed.is_some() && first.path.is_some(), "{first:?}");
        first.type_name.clone()
    })
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

#[allow(clippy::unwrap_used)] // Test helper.
fn stop(document: &StopCostsDocument, number: u32) -> &StopCost {
    document
        .stops
        .iter()
        .find(|stop| stop.number == number)
        .unwrap()
}

/// The saw and the weld stand at the same time: without one of them the other still holds
/// the line, without both it makes ten parts more.
#[test]
fn a_stop_that_hides_another() {
    let csv = data(47, &[("Saw", "jam", 10, 10), ("Weld", "jam", 10, 10)]);
    let found = ask(&line("", JAM, JAM), &csv, |_| {}).unwrap();
    assert_eq!(found.answer, "explained");
    near(found.replayed.parts.unwrap(), 50.0);
    let all = found.all_together.as_ref().unwrap();
    near(all.parts.value, 10.0);
    let one_by_one: f64 = found
        .stops
        .iter()
        .map(|s| s.cost.as_ref().unwrap().value)
        .sum();
    near(all.one_by_one.unwrap(), one_by_one);
    assert!(one_by_one <= 1.0, "{one_by_one}");
    assert_eq!(stop(&found, 1).no_if_waiting.as_deref(), Some("no_people"));
    // Nothing is drawn, so each number is exact for the model, and says why it has no interval.
    assert_eq!(all.parts.reason.as_deref(), Some("no_random_draws"));
    assert!(text::stop_costs(&found).contains("one stop hid behind another"));
}

/// One fitter: the weld stands from minute 12 to 30, of which 8 minutes it waited until the
/// saw was done at minute 20. Without the saw's stop, the fitter comes at once.
#[test]
fn two_stops_for_one_fitter() {
    let csv = data(37, &[("Saw", "jam", 10, 10), ("Weld", "jam", 12, 18)]);
    let found = ask(&line(FITTER, JAM_BY, JAM_BY), &csv, |_| {}).unwrap();
    near(found.replayed.parts.unwrap(), 40.0);
    let saw = stop(&found, 1);
    near(saw.cost.as_ref().unwrap().value, 2.0);
    let waiting = saw.if_waiting.as_ref().unwrap();
    near(waiting.parts.value, 10.0);
    assert_eq!(waiting.waited, [2]);
    let weld = stop(&found, 2);
    near(weld.cost.as_ref().unwrap().value, 10.0);
    assert_eq!(weld.no_if_waiting.as_deref(), Some("nobody_waited"));
    near(found.all_together.as_ref().unwrap().parts.value, 20.0);
    let said = text::stop_costs(&found);
    assert!(
        said.contains("Stop 1: 2 parts, or 10 if stop 2 was waiting for its people"),
        "{said}"
    );
}

/// The gaps are 2 and 4 in turn: usually 3, and one more day strays by
/// t(9) · √(10/9) · √(1 + 1/10) = 2.262 · 1.0541 · 1.0488 = 2.501.
#[test]
fn what_is_missing_beside_the_stops() {
    let model = line("", JAM, JAM);
    let of = |made| ask(&model, &data(made, &[("Weld", "jam", 10, 10)]), |_| {}).unwrap();
    let found = of(37);
    let missing = found.missing.as_ref().unwrap();
    near(missing.value, 50.0 - 37.0 - 3.0);
    assert!(
        (missing.upper.unwrap() - missing.value - 2.501).abs() < 1e-3,
        "{missing:?}"
    );
    let usual = found.usual_gap.as_ref().unwrap();
    near(usual.parts, 3.0);
    near(usual.per_planned_hour, 3.0);
    assert_eq!(usual.varies, None);
    assert_eq!(
        (found.answer.as_str(), found.ordinary_days.days.len()),
        ("missing", 10)
    );
    assert_eq!(of(45).answer, "explained");
    assert_eq!(of(50).answer, "more_than_explained");
    let said = text::stop_costs(&found);
    assert!(
        said.contains("10 parts are missing beside these stops"),
        "{said}"
    );
}

/// The first day starts empty, so eleven days before the one asked for are ten ordinary
/// ones, and ten are too few: no cost is said, but the stops are listed.
#[test]
fn nothing_without_ten_ordinary_days() {
    let csv = data(47, &[("Weld", "jam", 10, 10)]);
    let at = |day| ask(&line("", JAM, JAM), &csv, |request| request.day = Some(day)).unwrap();
    let found = at("2026-03-02T10:30:00Z");
    assert!(!found.has_an_answer());
    assert_eq!(found.reason.as_deref(), Some("too_few_days"));
    assert_eq!((found.ordinary_days.days.len(), found.stops.len()), (9, 0));
    assert!(found.missing.is_none() && found.all_together.is_none());
    assert!(at("2026-03-02T11:00:00Z").has_an_answer());
    // Every hour is on the one date.
    let several = ask(&line("", JAM, JAM), &csv, |r| r.day = Some("2026-03-02"));
    assert_eq!(several.unwrap_err(), "stop_costs.several_days");
}

/// A model that is a tenth too fast says nothing of a day, whatever the day was.
#[test]
fn a_model_that_is_not_right_says_nothing() {
    let model = line("", JAM, JAM).replace("cycle_time: 1min", "cycle_time: 50s");
    let found = ask(&model, &data(47, &[("Weld", "jam", 10, 10)]), |_| {}).unwrap();
    assert_eq!(found.reason.as_deref(), Some("differs"));
    assert!(found.stops.iter().all(|stop| stop.cost.is_none()));
    assert_eq!(found.not_tried[0].reason, "cannot_tell_yet");
    let said = text::stop_costs(&found);
    assert!(said.contains("`throughput(sink)`"), "{said}");
}

/// A reason that only the check of all stops names is a stop of no kind: it stands all the
/// same, and its cost is as large.
#[test]
fn a_stop_of_no_kind_has_a_cost() {
    let found = ask(
        &line("", JAM, JAM),
        &data(47, &[("Weld", "odd", 10, 10)]),
        |_| {},
    )
    .unwrap();
    let odd = stop(&found, 1);
    assert_eq!((odd.stop.as_deref(), odd.reason.as_str()), (None, "odd"));
    near(odd.cost.as_ref().unwrap().value, 10.0);
}

#[test]
fn stops_are_left_out_together_and_sorted_by_the_larger_cost() {
    let stops = [
        ("Saw", "jam", 5, 3),
        ("Weld", "jam", 20, 10),
        ("Saw", "jam", 40, 5),
    ];
    let csv = data(39, &stops);
    let found = ask(&line("", JAM, JAM), &csv, |r| r.without = &[3, 1]).unwrap();
    assert_eq!(
        found.stops.iter().map(|s| s.number).collect::<Vec<_>>(),
        [2, 3, 1]
    );
    let without = found.without.as_ref().unwrap();
    assert_eq!(without.stops, [1, 3]);
    near(without.parts.value, 8.0);
    near(without.one_by_one.unwrap(), 8.0);
    near(found.all_together.as_ref().unwrap().parts.value, 18.0);
    // Only the longest: the others are named.
    let one = ask(&line("", JAM, JAM), &csv, |r| r.max_stops = 1).unwrap();
    assert_eq!(one.stops[0].number, 2);
    assert_eq!(
        (
            one.not_tried[0].reason.as_str(),
            one.not_tried[0].stops.len()
        ),
        ("max_stops", 2)
    );
    assert!(one.complete && one.all_together.as_ref().unwrap().one_by_one.is_none());
}

/// What a page does: the day is played once, and then without other stops as often as asked.
#[test]
fn a_day_is_played_again_without_any_of_its_stops() {
    let stops = [
        ("Saw", "jam", 5, 3),
        ("Weld", "jam", 20, 10),
        ("Saw", "jam", 40, 5),
    ];
    let (model, csv) = (line("", JAM, JAM), data(39, &stops));
    let registry = taktsim_components::standard().unwrap();
    let request = StopCostsRequest::new(
        ModelSource::Text(&model, Format::Yaml),
        ObservationSource::Text(&csv),
        ModelSource::Text(CHECKS, Format::Yaml),
    );
    let day = DayOfStops::play(&registry, &request).unwrap();
    assert_eq!(day.document(), &ask(&model, &csv, |_| {}).unwrap());
    near(day.begins().as_secs_f64(), 11.0 * 3600.0);
    // The order and a number that comes twice change nothing.
    let asked = ask(&model, &csv, |r| r.without = &[1, 3]).unwrap();
    assert_eq!(
        day.without(&registry, &[3, 1, 3], None).unwrap(),
        asked.without
    );
    assert_eq!(day.without(&registry, &[], None).unwrap(), None);
    let cancel = AtomicBool::new(true);
    let cut = day.without(&registry, &[3, 1], Some(&cancel));
    assert_eq!(cut.unwrap(), None);
    assert!(day.model(&registry, &[2]).is_ok());
    for refused in [
        day.without(&registry, &[4], None).unwrap_err(),
        day.model(&registry, &[0]).unwrap_err(),
    ] {
        assert_eq!(refused.diagnostics[0].type_name, "stop_costs.without");
    }
}

#[test]
fn time_that_runs_out_is_said() {
    let csv = data(47, &[("Weld", "jam", 10, 10)]);
    let found = ask(&line("", JAM, JAM), &csv, |r| {
        r.max_seconds = Some(std::time::Duration::ZERO);
    });
    let found = found.unwrap();
    assert!(!found.complete);
    assert_eq!(found.stop_reason, "budget_exhausted");
    assert_eq!(found.reason.as_deref(), Some("max_seconds"));
}

/// What the plant never lists stays drawn, and the answer names it; a kind with rows cannot.
#[test]
fn a_kind_that_is_not_listed_stays_drawn() {
    let csv = data(47, &[("Saw", "jam", 10, 10)]);
    let model = line("", JAM, JAM);
    let drawn = ["weld.jam".to_owned()];
    let found = ask(&model, &csv, |r| r.drawn = &drawn).unwrap();
    assert_eq!(
        (
            found.still_drawn[0].station.as_str(),
            &found.still_drawn[0].stops[..]
        ),
        ("weld", &["jam".to_owned()][..])
    );
    for (name, error) in [
        ("saw.jam", "stop_costs.drawn"),
        ("saw.tool", "stop_costs.drawn"),
        ("saw", "stop_costs.drawn"),
    ] {
        let drawn = [name.to_owned()];
        assert_eq!(
            ask(&model, &csv, |r| r.drawn = &drawn).unwrap_err(),
            error,
            "{name}"
        );
    }
}

#[test]
fn what_cannot_be_asked_is_refused() {
    let csv = data(47, &[("Weld", "jam", 10, 10)]);
    let model = line("", JAM, JAM);
    let refused = |model: &str, checks: &str| asked(model, &csv, checks, |_| {}).unwrap_err();
    let no_start = model.replace(", start: \"2026-03-02T00:00:00Z\"", "");
    assert_eq!(refused(&no_start, CHECKS), "stop_costs.no_start");
    let own = format!("{model}recorded: [{{at: weld, times: []}}]\n");
    assert_eq!(refused(&own, CHECKS), "stop_costs.recorded");
    let lines = |keep: fn(&str) -> bool| -> String {
        let kept = CHECKS
            .lines()
            .filter(|line| !line.starts_with("- ") || keep(line));
        kept.fold(String::new(), |text, line| text + line + "\n")
    };
    let only_count = lines(|line| line.contains("throughput"));
    assert_eq!(refused(&model, &only_count), "stop_costs.no_stops");
    let only_stops = lines(|line| line.contains("stops("));
    assert_eq!(refused(&model, &only_stops), "stop_costs.metric");
    let twice = CHECKS.replace("entity: Saw,", "entity: Weld,");
    assert_eq!(refused(&model, &twice), "stop_costs.reason_twice");
    let ask = |more: fn(&mut StopCostsRequest<'_>)| ask(&model, &csv, more).unwrap_err();
    assert_eq!(
        ask(|r| r.metric = Some("throughput(x)")),
        "stop_costs.metric"
    );
    assert_eq!(ask(|r| r.day = Some("2026-03-09")), "stop_costs.no_day");
    assert_eq!(ask(|r| r.day = Some("Tuesday")), "stop_costs.day");
    assert_eq!(ask(|r| r.without = &[2]), "stop_costs.without");
}

/// Two days of a calendar, whose shifts go on beyond the model's horizon as far as the data do.
#[test]
fn the_days_go_on_as_far_as_the_data() {
    let model = line("", JAM, JAM)
        .replace("components:\n", "components:\n- {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"07:00\"}]}\n")
        .replace("horizon: 1h", "horizon: 1d")
        + "shifts: [{calendar: day, applies_to: [saw, weld], work: pause, repairs: pause}]\n";
    let checks = CHECKS.replace("{every: 1h, count: 12}", "{calendar: day, except: [3]}");
    let mut csv = "timestamp,entity,signal,value,unit\n".to_owned();
    // Two weeks and a Monday: eleven shifts, the fourth left out.
    for day in [2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 16, 17] {
        let _ = writeln!(
            csv,
            "2026-03-{day:02}T06:59:00Z,Line,good,{},parts",
            56 + day % 2
        );
    }
    csv.push_str("2026-03-17T06:10:00Z,Weld,jam,10,min\n");
    let lines: Vec<&str> = csv.lines().collect();
    let found = asked(&model, &lines.join("\n"), &checks, |_| {}).unwrap();
    assert_eq!(
        (found.day.as_str(), found.planned_hours),
        ("2026-03-17", 1.0)
    );
    // Not the first and not the one left out: nine.
    assert_eq!(found.ordinary_days.days.len(), 9);
    assert_eq!(found.reason.as_deref(), Some("too_few_days"));
    assert_eq!(found.stops.len(), 1);
}

/// The document reads back as it was written.
#[test]
fn the_document_reads_back() {
    let csv = data(37, &[("Saw", "jam", 10, 10), ("Weld", "jam", 12, 18)]);
    let found = ask(&line(FITTER, JAM_BY, JAM_BY), &csv, |r| r.without = &[1]).unwrap();
    let read = decode_str::<StopCostsDocument>(&found.to_text(), Format::Json).unwrap();
    assert_eq!(read, found);
}

/// The welder goes at half past on the last day and the saw stays: the line has its usual
/// hour, so the usual gap is that of a whole one, and the answer names the welder.
#[test]
fn a_station_that_ends_early_is_named() {
    let calendar = |id: &str| {
        format!(
            "- {{id: {id}, type: ShiftCalendar, pattern: [{{shift: s, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"07:00\"}}]}}\n"
        )
    };
    let model = line("", JAM, JAM).replace(
        "components:\n",
        &format!("components:\n{}{}", calendar("of-saw"), calendar("of-weld")),
    ) + "shifts:\n- {calendar: of-saw, applies_to: [saw], work: pause, repairs: pause}\n\
           - {calendar: of-weld, applies_to: [weld], work: pause, repairs: pause}\n";
    let checks = CHECKS.replace("{every: 1h, count: 12}", "{calendar: of-saw}");
    let mut csv = "timestamp,entity,signal,value,unit\n".to_owned();
    for day in [2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 16, 17] {
        let _ = writeln!(
            csv,
            "2026-03-{day:02}T06:59:00Z,Line,good,{},parts",
            56 + day % 2
        );
    }
    let of = |model: &str| {
        let found = asked(model, &csv, &checks, |_| {}).unwrap();
        assert!(found.has_an_answer(), "{:?}", found.reason);
        let warnings = found
            .warnings
            .iter()
            .map(|w| (w.type_name.clone(), w.found.clone()));
        (found.planned_hours, warnings.collect::<Vec<_>>())
    };
    assert_eq!(of(&model), (1.0, vec![]));
    let early = model
        + "exceptions: [{date: \"2026-03-17\", calendar: of-weld, shift: s, to: \"06:30\"}]\n";
    let (hours, warnings) = of(&early);
    near(hours, 1.0);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].0, "stop_costs.uneven_hours");
    assert_eq!(
        warnings[0].1.as_deref(),
        Some("`weld` 50 % instead of 100 %")
    );
}

/// A row without a length is left out of the runs, and named.
#[test]
fn a_stop_without_a_length_is_named() {
    let csv = data(50, &[("Weld", "jam", 10, 10), ("Saw", "jam", 30, 0)]);
    let found = ask(&line("", JAM, JAM), &csv, |_| {}).unwrap();
    assert_eq!(found.stops.len(), 1);
    assert_eq!(found.warnings[0].type_name, "stop_costs.no_length");
}

/// The clocks go forward at 02:00, three hours in: a stop is said in the local time it had.
#[test]
fn a_stop_after_a_clock_change_keeps_its_local_time() {
    let model = line("", JAM, JAM).replace(
        "start: \"2026-03-02T00:00:00Z\"",
        "start: \"2026-03-29T01:00:00+01:00\", offset_changes: [\"2026-03-29T03:00:00+02:00\"]",
    );
    let csv = data(47, &[("Weld", "jam", 10, 10)]).replace("2026-03-02T", "2026-03-29T");
    let found = ask(&model, &csv, |_| {}).unwrap();
    assert_eq!(found.from, "2026-03-29T13:00:00+02:00");
    assert_eq!(found.stops[0].from, "2026-03-29T13:10:30+02:00");
}

/// Ten ordinary days of an hour, with gaps of 2 and 4 in turn, before a Saturday of `hours`.
#[allow(clippy::unwrap_used)] // Test helper.
fn saturday(to: &str, made: u32) -> StopCostsDocument {
    let model = line("", JAM, JAM)
        .replace("start: \"2026-03-02", "start: \"2026-02-27")
        .replace("components:\n", &format!("components:\n- {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"07:00\"}}, {{shift: short, days: [sat], from: \"06:00\", to: \"{to}\"}}]}}\n"))
        + "shifts: [{calendar: day, applies_to: [saw, weld], work: pause, repairs: pause}]\n\
           exceptions: [{date: \"2026-02-28\", calendar: day, closed: true}]\n";
    let checks = CHECKS.replace("{every: 1h, count: 12}", "{calendar: day}");
    let mut csv =
        "timestamp,entity,signal,value,unit\n2026-02-27T06:20:00Z,Line,good,57,parts\n".to_owned();
    for (at, day) in [2, 3, 4, 5, 6, 9, 10, 11, 12, 13].into_iter().enumerate() {
        let made = if at % 2 == 0 { 58 } else { 56 };
        let _ = writeln!(csv, "2026-03-{day:02}T06:20:00Z,Line,good,{made},parts");
    }
    let _ = writeln!(csv, "2026-03-14T06:20:00Z,Line,good,{made},parts");
    asked(&model, &csv, &checks, |_| {}).unwrap()
}

/// The usual gap is 3 in an hour. What a day strays, 2.501 in an hour, counts twice in two
/// hours, and by the root of a half in half an hour.
#[test]
fn a_longer_and_a_shorter_day_have_their_own_usual_gap() {
    for (to, made, hours, half) in [
        ("08:00", 114, 2.0, 2.501 * 2.0),
        ("06:30", 28, 0.5, 2.501 * 0.5_f64.sqrt()),
    ] {
        let found = saturday(to, made);
        assert_eq!(found.ordinary_days.days.len(), 10);
        near(found.planned_hours, hours);
        near(found.usual_gap.as_ref().unwrap().parts, 3.0 * hours);
        let missing = found.missing.as_ref().unwrap();
        let found = missing.upper.unwrap() - missing.value;
        assert!((found - half).abs() < 2e-3, "{found} is not {half}");
    }
}

/// The model's own runs stray by less than a part, and the line by three in turn.
#[test]
fn days_that_stray_more_than_the_runs_are_warned_of() {
    let model = line("", JAM, JAM).replace(
        "id: weld, type: Machine, cycle_time: 1min",
        "id: weld, type: Machine, cycle_time: {dist: lognormal, mean: 1min, sigma: 0.05}",
    );
    let even = data(50, &[("Weld", "jam", 10, 10)]);
    let uneven = even
        .replace("good,58", "good,61")
        .replace("good,56", "good,55");
    let found = ask(&model, &uneven, |_| {}).unwrap();
    let usual = found.usual_gap.as_ref().unwrap();
    assert!(usual.varies.unwrap() > usual.varies_above, "{usual:?}");
    assert_eq!(found.warnings[0].type_name, "stop_costs.uneven_days");
}

/// Why the second cost is not said, for the stops of `saw` and `weld` by one fitter, of
/// which the later would else have waited.
#[test]
fn a_second_cost_only_where_the_queue_can_be_told() {
    let calendar = |breaks: &str| {
        format!(
            "{FITTER}- {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon], from: \"00:00\", to: \"12:00\"{breaks}}}]}}\n"
        )
    };
    let shifts = "shifts: [{calendar: day, applies_to: [fitters], work: pause}]\n";
    let whole_day = line(&calendar(""), JAM_BY, JAM_BY) + shifts;
    let with_break = line(
        &calendar(", breaks: [{from: \"11:15\", to: \"11:16\"}]"),
        JAM_BY,
        JAM_BY,
    ) + shifts;
    let sick = whole_day.replace("people: 1}", "people: 1, missing: 5%}");
    let loads = line(FITTER, JAM_BY, JAM_BY).replace(
        "id: saw, type: Machine, cycle_time: 1min",
        "id: saw, type: Machine, cycle_time: 59s, load: {time: 1s, by: fitters}",
    );
    let csv = data(37, &[("Saw", "jam", 10, 10), ("Weld", "jam", 12, 18)]);
    for (model, why_not) in [
        (&whole_day, None),
        (&with_break, Some("time_off")),
        (&sick, Some("time_off")),
        (&loads, Some("other_tasks")),
    ] {
        let found = ask(model, &csv, |_| {}).unwrap();
        let saw = stop(&found, 1);
        assert_eq!(saw.no_if_waiting.as_deref(), why_not, "{model}");
        assert_eq!(saw.if_waiting.is_none(), why_not.is_some());
    }
    let at_once = data(37, &[("Saw", "jam", 10, 10), ("Weld", "jam", 10, 18)]);
    let found = ask(&line(FITTER, JAM_BY, JAM_BY), &at_once, |_| {}).unwrap();
    for number in [1, 2] {
        let why_not = stop(&found, number).no_if_waiting.as_deref();
        assert_eq!(why_not, Some("same_start"));
    }
}

/// How long the weld is down is given by its list, not by the model: a log of states that
/// says something else there does not make the model wrong.
#[test]
fn the_states_of_a_station_with_a_list_are_not_judged() {
    let checks = CHECKS.to_owned()
        + "- {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": busy, \"5\": down}, threshold: {relative: 60%}}\n";
    let mut csv = data(47, &[("Weld", "jam", 10, 10)]);
    for hour in 0..12 {
        for (minute, state) in [(0, 1), (40 + hour % 2, 5)] {
            let _ = writeln!(
                csv,
                "2026-03-02T{hour:02}:{minute:02}:00Z,Weld,state,{state},1"
            );
        }
    }
    let found = asked(&line("", JAM, JAM), &csv, &checks, |_| {}).unwrap();
    assert!(found.has_an_answer(), "{:?}", found.ordinary_days.checks);
}

/// The line with shifts from 06:00 to 08:00 on weekdays, and its checks; `more` goes into the
/// calendar.
fn in_shifts(people: &str, jam: &str, more: &str) -> (String, String) {
    let calendar = format!(
        "- {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"08:00\"{more}}}]}}\n"
    );
    let works = if people.is_empty() {
        "saw, weld"
    } else {
        "saw, weld, fitters"
    };
    let model = line(people, jam, jam)
        .replace("components:\n", &format!("components:\n{calendar}"))
        + &format!(
            "shifts: [{{calendar: day, applies_to: [{works}], work: pause, repairs: pause}}]\n"
        );
    let checks = CHECKS.replace("{every: 1h, count: 12}", "{calendar: day}");
    (model, checks)
}

/// Twelve shifts to Tuesday the 17th, each with its count, and `rows` of stops.
fn of_shifts(rows: &str) -> String {
    let mut csv = "timestamp,entity,signal,value,unit\n".to_owned();
    for day in [2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 16, 17] {
        let made = 116 + day % 2;
        let _ = writeln!(csv, "2026-03-{day:02}T07:59:00Z,Line,good,{made},parts");
    }
    csv + rows
}

/// It began at 07:50 on the evening before and lasts 40 minutes: 30 of them are this day's.
#[test]
fn a_stop_from_the_day_before_is_named() {
    let (model, checks) = in_shifts("", JAM, "");
    let csv = of_shifts("2026-03-16T07:50:00Z,Weld,jam,40,min\n");
    let found = asked(&model, &csv, &checks, |_| {}).unwrap();
    // The part that was in the weld is done within the next minute.
    let made = found.replayed.parts.unwrap();
    assert!((89.0..=90.0).contains(&made), "{made}");
    assert!(found.stops.is_empty() && found.all_together.is_none());
    let [carried] = found.from_before.as_slice() else {
        panic!("{:?}", found.from_before);
    };
    assert_eq!((carried.row, carried.station.as_str()), (14, "weld"));
    assert_eq!(carried.from, "2026-03-16T07:50:00Z");
    near(carried.lasts, 2400.0);
    let said = text::stop_costs(&found);
    assert!(!said.contains("no stop is recorded"), "{said}");
    assert!(
        said.contains("`jam` of `weld` began before this day, at 2026-03-16 07:50, and went on into it (row 14 of the data)"),
        "{said}"
    );
    // On the day before it is a stop like any other.
    let before = asked(&model, &csv, &checks, |r| r.day = Some("2026-03-16")).unwrap();
    assert_eq!((before.stops.len(), before.from_before.len()), (1, 0));
}

/// Logged two minutes before the shift, it is the first stop of the day, and has a cost.
#[test]
fn a_stop_logged_in_time_off_is_of_the_next_day() {
    let (model, checks) = in_shifts("", JAM, "");
    let csv = of_shifts(
        "2026-03-17T05:58:00Z,Weld,jam,10,min\n2026-03-17T07:00:00Z,Weld,jam,20,min\n2026-03-17T09:00:00Z,Weld,jam,5,min\n",
    );
    let found = asked(&model, &csv, &checks, |r| r.without = &[1]).unwrap();
    near(found.replayed.parts.unwrap(), 90.0);
    assert_eq!((found.stops.len(), found.from_before.len()), (2, 0));
    let first = stop(&found, 1);
    assert_eq!(first.from, "2026-03-17T05:58:00Z");
    near(first.cost.as_ref().unwrap().value, 10.0);
    near(stop(&found, 2).cost.as_ref().unwrap().value, 20.0);
    near(found.without.as_ref().unwrap().parts.value, 10.0);
    let all = found.all_together.as_ref().unwrap();
    assert_eq!(all.stops, [1, 2]);
    near(all.parts.value, 30.0);
    // The evening before ends without it.
    let before = asked(&model, &csv, &checks, |r| r.day = Some("2026-03-16")).unwrap();
    assert!(before.stops.is_empty() && before.from_before.is_empty());
}

/// The fitter is at the saw from 06:10 for 5 minutes, and a planned stop of 10 from 06:13
/// keeps them there until 06:25: the weld's stop at 06:24 waited, and the list cannot say so.
#[test]
fn a_planned_stop_is_time_off_for_a_queue() {
    let planned = ", planned_stops: [{stop: clean, window: {from: \"06:13\", to: \"06:24\"}, after: 0s, duration: 10min}]";
    let csv =
        of_shifts("2026-03-17T06:10:00Z,Saw,jam,5,min\n2026-03-17T06:24:00Z,Weld,jam,11,min\n");
    let why_not = |more: &str| {
        let (model, checks) = in_shifts(FITTER, JAM_BY, more);
        let found = asked(&model, &csv, &checks, |_| {}).unwrap();
        stop(&found, 1).no_if_waiting.clone()
    };
    assert_eq!(why_not(planned).as_deref(), Some("time_off"));
    assert_eq!(why_not("").as_deref(), Some("nobody_waited"));
    // One that comes after the queue changes nothing.
    assert_eq!(
        why_not(&planned.replace("06:13", "06:40").replace("06:24", "06:51")).as_deref(),
        Some("nobody_waited")
    );
}

/// Stops one looks for on a day and that have no cost are named with their rows, and why.
#[test]
fn stops_of_no_day_are_named() {
    let (model, checks) = in_shifts("", JAM, "");
    let asked = |model: &str, rows: &str, day: &str| -> (usize, Vec<String>) {
        let csv = of_shifts(rows);
        let found = asked(model, &csv, &checks, |r| r.day = Some(day)).unwrap();
        if !found.warnings.is_empty() && found.stops.is_empty() {
            let said = text::stop_costs(&found);
            assert!(
                said.contains("no stop is recorded in its working time"),
                "{said}"
            );
        }
        let named = found.warnings.into_iter().map(|one| {
            assert_eq!(one.type_name, "stop_costs.outside_day");
            one.message
        });
        (found.stops.len(), named.collect())
    };
    // The data end before the next shift, and the run begins after the first two.
    let rows = "2026-03-17T09:00:00Z,Weld,jam,5,min\n2026-03-01T07:00:00Z,Weld,jam,5,min\n2026-03-01T07:30:00Z,Saw,jam,5,min\n";
    assert_eq!(
        asked(&model, rows, "2026-03-17"),
        (0, vec!["no cost is given for 1 stop after the last day of `periods`: `jam` of `weld` (row 14)".to_owned()])
    );
    assert_eq!(asked(&model, rows, "2026-03-16"), (0, vec![]));
    assert_eq!(
        asked(&model, rows, "2026-03-02"),
        (0, vec!["no cost is given for 2 stops logged before `experiment.start`: `jam` of `weld` (row 15), `jam` of `saw` (row 16)".to_owned()])
    );
    // The saw works through the night, and its stop is over before the shift. One of the
    // evening before is of that day, and one that goes on into the shift is named as such.
    let alone = model.replace("applies_to: [saw, weld]", "applies_to: [weld]");
    let rows = "2026-03-17T05:00:00Z,Saw,jam,10,min\n2026-03-17T05:30:00Z,Saw,jam,40,min\n";
    assert_eq!(
        asked(&alone, rows, "2026-03-17"),
        (
            0,
            vec![
                "no cost is given for 1 stop over before the working time of the day: `jam` of `saw` (row 14)"
                    .to_owned()
            ]
        )
    );
    // The weld ends an hour before the saw: a stop after that is of its next day.
    let early = model
        .replace("applies_to: [saw, weld]", "applies_to: [saw]")
        .replace("shifts: [", "shifts: [{calendar: short, applies_to: [weld], work: pause, repairs: pause}, ")
        .replace(
            "components:\n",
            "components:\n- {id: short, type: ShiftCalendar, pattern: [{shift: day, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"07:00\"}]}\n",
        );
    let rows = "2026-03-16T07:30:00Z,Weld,jam,10,min\n2026-03-17T07:30:00Z,Weld,jam,10,min\n";
    assert_eq!(asked(&early, rows, "2026-03-16"), (0, vec![]));
    assert_eq!(
        asked(&early, rows, "2026-03-17"),
        (1, vec!["no cost is given for 1 stop whose station does not work again up to the last day of `periods`: `jam` of `weld` (row 15)".to_owned()])
    );
    // At the very end of a shift a stop is of the next one, and at its start of that one.
    let rows = "2026-03-16T08:00:00Z,Weld,jam,10,min\n2026-03-17T06:00:00Z,Saw,jam,10,min\n2026-03-17T08:00:00Z,Weld,jam,10,min\n";
    assert_eq!(asked(&model, rows, "2026-03-16"), (0, vec![]));
    assert_eq!(
        asked(&model, rows, "2026-03-17"),
        (2, vec!["no cost is given for 1 stop after the last day of `periods`: `jam` of `weld` (row 16)".to_owned()])
    );
}

/// With only some shifts or days in `periods`, a stop outside them is named as what it is:
/// not at all in a shift left out on purpose, else as after the last day.
#[test]
fn stops_outside_the_days_of_the_checks_are_told_apart() {
    let (model, checks) = in_shifts(
        "",
        JAM,
        "}, {shift: late, days: [mon, tue, wed, thu, fri], from: \"08:00\", to: \"10:00\"",
    );
    let messages = |model: &str, checks: &str, rows: &str, day: &str| -> Vec<String> {
        let csv = of_shifts(rows);
        let found = asked(model, &csv, checks, |r| r.day = Some(day)).unwrap();
        let of_it = |one: &taktsim_run::Diagnostic| one.type_name == "stop_costs.outside_day";
        let warnings = found.warnings.into_iter().filter(of_it);
        warnings.map(|one| one.message).collect()
    };
    let early = checks.replace("{calendar: day}", "{calendar: day, shifts: [day]}");
    let rows = "2026-03-16T09:00:00Z,Weld,jam,5,min\n2026-03-17T09:00:00Z,Weld,jam,5,min\n";
    for day in ["2026-03-16", "2026-03-17"] {
        assert_eq!(messages(&model, &early, rows, day), [""; 0]);
    }
    // The saw works round the clock: what comes after the late shift is of no day.
    let alone = model.replace("applies_to: [saw, weld]", "applies_to: [weld]");
    let rows = "2026-03-17T09:00:00Z,Saw,jam,5,min\n2026-03-17T11:00:00Z,Saw,jam,5,min\n";
    assert_eq!(
        messages(&alone, &early, rows, "2026-03-17"),
        ["no cost is given for 1 stop after the last day of `periods`: `jam` of `saw` (row 15)"]
    );
    // Eleven periods, and a row of a twelfth.
    let csv = data(57, &[("Weld", "jam", 20, 5)]);
    let checks = CHECKS.replace("count: 12", "count: 11");
    let found = asked(&line("", JAM, JAM), &csv, &checks, |_| {}).unwrap();
    assert_eq!(
        found.warnings[0].message,
        "no cost is given for 1 stop after the last day of `periods`: `jam` of `weld` (row 13)"
    );
}

/// A year that was typed wrong is named with its row, unless `--day` says which day is meant.
#[test]
fn a_row_long_after_the_others_is_refused() {
    let (model, checks) = in_shifts("", JAM, "");
    for year in ["2027", "2062", "2250"] {
        let csv = of_shifts(&format!("{year}-03-17T06:30:00Z,Weld,jam,10,min\n"));
        assert_eq!(
            asked(&model, &csv, &checks, |_| {}).unwrap_err(),
            "stop_costs.far_row"
        );
        let found = asked(&model, &csv, &checks, |r| r.day = Some("2026-03-17")).unwrap();
        assert_eq!(found.day, "2026-03-17");
        assert_eq!(found.stops, []);
    }
    let csv = of_shifts("2250-03-17T06:30:00Z,Weld,jam,10,min\n");
    let far = asked(&model, &csv, &checks, |r| r.day = Some("2250-03-17"));
    assert_eq!(far.unwrap_err(), "stop_costs.far_row");
}

/// Orders for the first `days` shifts: after the last of them nothing is made, and no cost is.
#[test]
fn orders_that_run_out_are_named() {
    let (model, checks) = in_shifts("", JAM, "");
    let of = |parts: u32, more: &str, csv: &str| {
        let model = model.replace(
            "components:\n",
            &format!("orders: [{{id: A, quantity: {parts} parts, release: \"2026-03-02\", due: \"2026-03-17\"}}{more}]\ncomponents:\n"),
        );
        let model = model.replace("type: Source", "type: Source, releases: orders");
        asked(&model, csv, &checks, |_| {}).unwrap()
    };
    let csv = of_shifts("2026-03-17T06:30:00Z,Weld,jam,10,min\n");
    let asked = |parts: u32, more: &str| of(parts, more, &csv);
    let names = |found: &StopCostsDocument| -> Vec<String> {
        let warnings = found.warnings.iter();
        warnings.map(|one| one.type_name.clone()).collect()
    };
    // Eleven shifts of 120 parts and an hour of the twelfth.
    let within = asked(1380, "");
    assert_eq!(names(&within), ["stop_costs.orders_done"]);
    assert!(within.has_an_answer(), "{:?}", within.reason);
    let before = asked(1310, "");
    assert_eq!(before.reason.as_deref(), Some("no_orders"));
    assert_eq!(names(&before), ["stop_costs.orders_done"]);
    assert!(before.stops.iter().all(|stop| stop.cost.is_none()));
    assert!(text::stop_costs(&before).contains("complete before it"));
    let enough = asked(2000, "");
    assert_eq!(names(&enough), [""; 0]);
    // A later order does not fill the gap.
    let later = ", {id: B, quantity: 9 parts, release: \"2026-03-20\", due: \"2026-03-21\"}";
    let gap = asked(1310, later);
    assert_eq!(gap.reason.as_deref(), Some("no_orders"));
    assert_eq!(names(&gap), ["stop_costs.orders_done"]);
    assert!(gap.stops.iter().all(|stop| stop.cost.is_none()));
    assert_eq!(
        gap.warnings[0].message,
        "from 2026-03-16T07:51:00Z to the end of the day the model had no order, and what it makes without one is not what the line made; the next, `B`, is released at 2026-03-20T00:00:00Z"
    );
    assert!(asked(1380, later).has_an_answer());
    assert_eq!(names(&asked(1380, later)), ["stop_costs.orders_done"]);
    // Planned day by day and done a little early, the model makes what the line made.
    let planned = of(1438, later, &of_shifts(""));
    assert_eq!(planned.answer, "explained", "{:?}", planned.missing);
    assert_eq!(
        planned.warnings[0].message,
        "from 2026-03-17T07:59:00Z to the end of the day the model had no order; the next, `B`, is released at 2026-03-20T00:00:00Z"
    );
    // On a day without an order the line made nothing either.
    let idle = of(
        1310,
        "",
        &of_shifts("").replace("59:00Z,Line,good,117", "59:00Z,Line,good,0"),
    );
    assert_eq!(idle.reason.as_deref(), Some("no_orders"));
    assert!(
        !idle.warnings[0]
            .message
            .contains("is not what the line made")
    );
    // Before the first of them there is none either.
    let late = model
        .replace("components:\n", "orders: [{id: A, quantity: 9 parts, release: \"2026-03-20\", due: \"2026-03-21\"}]\ncomponents:\n")
        .replace("type: Source", "type: Source, releases: orders");
    let early = self::asked(&late, &csv, &checks, |_| {}).unwrap();
    assert_eq!(
        early.warnings[0].message,
        "up to the end of the day the model had no order, and what it makes without one is not what the line made; the next, `A`, is released at 2026-03-20T00:00:00Z"
    );
    // One that is released on the day leaves work to do.
    let on_the_day = later
        .replace("20\"", "17T07:00\"")
        .replace("9 parts", "200 parts");
    assert_eq!(names(&asked(1380, &on_the_day)), [""; 0]);
}

/// A stop longer than any run is played to the run's end.
#[test]
fn a_length_beyond_any_run_is_played() {
    let csv = data(40, &[("Weld", "jam", 40, 300_000_000)]);
    let found = ask(&line("", JAM, JAM), &csv, |_| {}).unwrap();
    near(found.replayed.parts.unwrap(), 40.0);
}
