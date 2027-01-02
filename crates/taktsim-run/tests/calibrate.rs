//! `calibrate` from files to verdict (ADR-0073), on lines small enough to know the answer:
//! what `fit` in a checks file may say, what `compare` then judges, what the search may spend
//! and stores, and the model that comes out.

mod support;

#[path = "../../taktsim-model/tests/support/schema_checker.rs"]
mod schema_checker;

use std::fmt::Write as _;
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use schema_checker::Checker;
use support::{TempDir, run_text};
use taktsim_components::standard;
use taktsim_model::{Format, Json, Loader, decode_str};
use taktsim_run::text::{self, Detail};
use taktsim_run::{
    Budget, CalibrateRequest, CalibrateResponse, CalibrationDocument, Certificate, CompareRequest,
    ComparisonDocument, Diagnostic, Ended, Failure, FailureClass, ModelSource, ObservationSource,
    RunRequest, StoredId, calibrate, calibration_schema, certificate_says, certificate_schema,
    compare,
};
use taktsim_units::instant::Date;

/// Two stations; the comment and the odd spaces have to survive a fit.
const LINE: &str = "format: \"1.0\"\nmodel: {name: line, seed: 1}\n\
    experiment: {type: terminating, horizon: 2h, start: \"2026-03-02T06:00:00Z\"}\n\
    components:\n  - {id: source, type: Source}\n  \
    - id: cut   # the slow one\n    type: Machine\n    \
    cycle_time: {dist: normal, mean: 60s, sd:   3s}\n    stops:\n      \
    - {stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.5}}\n  \
    - {id: sink, type: Sink}\nflow:\n  - [source, cut, sink]\n";

const RATE: &str = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 20%}}\n";
const STOPS: &str = "  - {metric: \"stops(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 50%}}\n  \
    - {metric: \"stop_length(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 50%}}\n";

fn checks(list: &str, fit: &str) -> String {
    format!(
        "format: taktsim-checks/1\nperiods: {{every: 24h, count: 8}}\nchecks:\n{list}fit: {fit}\n"
    )
}

/// Eight days of two hours: good parts every ten minutes, `parts` an hour, give or take one,
/// and six jams a day whose lengths spread as a lognormal with sigma 1 around 3 min.
#[allow(clippy::unwrap_used)] // Test helper.
fn days(parts: [u32; 8]) -> String {
    let mut csv = String::from("timestamp,entity,signal,value,unit\n");
    for (day, parts) in parts.into_iter().enumerate() {
        for (tick, minute) in (5..120).step_by(10).enumerate() {
            // So that the whole day has twice `parts`.
            let share = (2 * parts * (u32::try_from(tick).unwrap() + 1)) / 12
                - (2 * parts * u32::try_from(tick).unwrap()) / 12;
            let at = format!(
                "2026-03-{:02}T{:02}:{:02}:00Z",
                2 + day,
                6 + minute / 60,
                minute % 60
            );
            writeln!(csv, "{at},Line,good,{share},parts").unwrap();
        }
        for (i, z) in [-1.3, -0.6, -0.2, 0.2, 0.6, 1.3].into_iter().enumerate() {
            let day_to_day = [0.9, 1.1][day % 2];
            let length = 110.0 * day_to_day * libm::exp(z * 1.15);
            writeln!(
                csv,
                "2026-03-{:02}T06:{:02}:30Z,Cut,jam,{length:.1},s",
                2 + day,
                9 * i + 1
            )
            .unwrap();
        }
    }
    csv
}

const STEADY: [u32; 8] = [70, 72, 71, 73, 71, 72, 70, 73];

fn asked(
    dir: &TempDir,
    model: &str,
    csv: &str,
    checks: &str,
    budget: (u32, u64),
    out: Option<&str>,
) -> Result<CalibrateResponse, Failure> {
    let run = RunRequest {
        seeds: &[1, 2, 3, 4, 5],
        ..within(budget)
    };
    asked_with(dir, model, csv, checks, (run, out), &|_| {})
}

fn within((runs, seconds): (u32, u64)) -> RunRequest<'static> {
    RunRequest {
        budget: Budget {
            max_runs: NonZeroU32::new(runs),
            max_seconds: NonZeroU64::new(seconds),
        },
        ..RunRequest::new()
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn asked_with(
    dir: &TempDir,
    model: &str,
    csv: &str,
    checks: &str,
    (run, out): (RunRequest<'_>, Option<&str>),
    say: &dyn Fn(&Diagnostic),
) -> Result<CalibrateResponse, Failure> {
    let out = out.map(|name| dir.path().join(name));
    let request = CalibrateRequest {
        model: ModelSource::Text(model, Format::Yaml),
        observations: ObservationSource::Text(csv),
        checks: ModelSource::Text(checks, Format::Yaml),
        out: out.as_deref(),
        date: Date::from_days_since_epoch(20_000),
        run,
    };
    calibrate(&standard().unwrap(), &request, &dir.store(), say)
}

#[allow(clippy::unwrap_used)] // Test helper.
fn fitted(checks: &str) -> CalibrateResponse {
    asked(
        &TempDir::new(),
        LINE,
        &days(STEADY),
        checks,
        (1_000, 600),
        None,
    )
    .unwrap()
}

/// The first error's name and path.
#[allow(clippy::unwrap_used)] // Test helper.
fn refused(result: Result<CalibrateResponse, Failure>) -> (String, String) {
    let failure = result.unwrap_err();
    let first = &failure.diagnostics[0];
    assert_eq!(failure.class, FailureClass::Invalid, "{first:?}");
    assert!(
        first.found.is_some() && first.allowed.is_some(),
        "{first:?}"
    );
    (first.type_name.clone(), first.path.clone().unwrap())
}

const CYCLE: &str = "{held_out: 3, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}";

#[test]
fn a_cycle_time_is_found_and_only_its_numbers_change() {
    let dir = TempDir::new();
    let list = format!("{RATE}{STOPS}");
    let csv = days(STEADY);
    let response = asked(
        &dir,
        LINE,
        &csv,
        &checks(&list, CYCLE),
        (1_000, 600),
        Some("f.yaml"),
    );
    let response = response.unwrap();
    let document = &response.result;
    assert!(document.passed(), "{}", document.to_text());
    let value = &document.values[0];
    assert!(value.told == Some(true) && !value.reaches_limit);
    // 71.4 parts an hour, and about a tenth of the time the station is down.
    let size = value.places[0].size.as_ref().unwrap();
    let seconds: f64 = size.after.trim_end_matches('s').parse().unwrap();
    assert!((43.0..48.0).contains(&seconds), "{seconds}");
    assert_eq!(size.before, "1min");
    assert!(document.score_after.unwrap() < document.score_before.unwrap() / 3.0);

    // The file is the one that was given, but for the mean and the standard deviation.
    let written = std::fs::read_to_string(dir.path().join("f.yaml")).unwrap();
    assert_eq!(response.model.as_deref(), Some(written.as_str()));
    assert_eq!(
        response.written.as_deref(),
        Some(dir.path().join("f.yaml").as_path())
    );
    let (start, rest) = written.split_once("mean: ").unwrap();
    assert!(LINE.starts_with(start));
    assert!(
        rest.starts_with(&format!("{}, sd:   ", size.after)),
        "{rest}"
    );
    assert!(written.contains("# the slow one"));
    assert_eq!(written.lines().count(), LINE.lines().count());

    // It is the model that was judged, with 200 new seeds, and the store has only its runs.
    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(&written, Format::Yaml)
        .unwrap();
    let hash = model.system_hash().to_string();
    assert_eq!(document.inputs.fitted_system_hash.as_ref(), Some(&hash));
    assert_eq!(
        (document.runs.judging, document.runs.first_judging_seed),
        (200, Some(6))
    );
    let runs = std::fs::read_dir(dir.store().root().join("runs")).unwrap();
    assert_eq!(runs.count(), 200);
    assert_eq!(document.runs.search, 5 * document.runs.sets_of_values);

    // `compare` of the stored experiment says the same of the periods held out.
    let id: StoredId = document.experiment.as_ref().unwrap().parse().unwrap();
    let again = compare(
        &registry,
        &dir.store(),
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&csv),
            checks: ModelSource::Text(&checks(&list, CYCLE), Format::Yaml),
        },
    );
    assert_eq!(
        Some(&again.unwrap().result),
        document.held_out_periods.as_ref()
    );

    // A second call writes nothing over it.
    let again = asked(
        &dir,
        LINE,
        &csv,
        &checks(&list, CYCLE),
        (1_000, 600),
        Some("f.yaml"),
    );
    assert_eq!(refused(again), ("calibrate.out".into(), "--out".into()));
}

/// The same inputs give the same document and the same model, byte for byte.
#[test]
fn it_is_deterministic() {
    let [a, b] = [(); 2].map(|()| fitted(&checks(RATE, CYCLE)));
    assert_eq!((a.text, a.model), (b.text, b.model));
}

#[test]
fn the_document_is_of_its_schema() {
    let response = fitted(&checks(RATE, CYCLE));
    let schema = calibration_schema();
    let document: Json = taktsim_model::parse(&response.text, Format::Json)
        .unwrap()
        .to_json();
    for required in schema["required"].as_array().unwrap() {
        let key = required.as_str().unwrap();
        assert!(document.as_object().unwrap().contains_key(key), "{key}");
    }
    let read: taktsim_run::CalibrationDocument =
        taktsim_model::decode_str(&response.text, Format::Json).unwrap();
    assert_eq!(read, response.result);
}

/// The days held out are of another plant: the fit is good, and its judge says no. The model is
/// written all the same, for somebody to look at.
#[test]
fn days_held_out_that_differ_reject_the_model() {
    let dir = TempDir::new();
    let changed = [71, 72, 70, 71, 72, 40, 41, 40];
    let response = asked(
        &dir,
        LINE,
        &days(changed),
        &checks(RATE, CYCLE),
        (1_000, 600),
        Some("f.json"),
    );
    let response = response.unwrap();
    let document = &response.result;
    assert_eq!(
        (document.verdict.as_str(), document.reason.as_deref()),
        ("rejected", Some("differs"))
    );
    assert!(document.fitted_periods.as_ref().unwrap().passed);
    assert!(!document.held_out_periods.as_ref().unwrap().passed);
    // Another format is the whole model.
    let registry = standard().unwrap();
    let text = std::fs::read_to_string(dir.path().join("f.json")).unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(&text, Format::Json)
        .unwrap();
    let hash = model.system_hash().to_string();
    assert_eq!(document.inputs.fitted_system_hash.as_ref(), Some(&hash));
}

/// Only the parts are counted, and a longer cycle or more stops explain them as well: nothing
/// is judged or written, and the answer names what would tell them apart.
#[test]
fn values_that_are_not_told_apart_give_no_model() {
    let dir = TempDir::new();
    let fit = "{held_out: 3, values: [{value: components.cut.cycle_time, within: [0.5, 2]}, \
        {value: components.cut.stops.jam.every, within: [0.1, 10]}]}";
    let seeds: Vec<u64> = (1..=20).collect();
    let run = RunRequest {
        seeds: &seeds,
        ..within((2_000, 600))
    };
    let ask = |list: &str| {
        let out = (run, Some("f.yaml"));
        asked_with(&dir, LINE, &days(STEADY), &checks(list, fit), out, &|_| {}).unwrap()
    };
    let response = ask(RATE);
    let document = &response.result;
    assert_eq!(document.reason.as_deref(), Some("not_told_apart"));
    assert_eq!(document.verdict, "cannot_tell_yet");
    assert!(
        document
            .values
            .iter()
            .all(|value| value.told == Some(false))
    );
    let metric = document.values[1].would_tell.as_deref().unwrap();
    // The lengths of the stops do not change with how often they come.
    assert!(
        ["stops(cut)", "stops(cut)[stop=jam]", "state_shares(cut)"].contains(&metric),
        "{metric}"
    );
    assert!(
        document.experiment.is_none() && response.model.is_none() && response.written.is_none()
    );
    assert!(!dir.path().join("f.yaml").exists());
    assert!(!dir.store().root().join("experiments").join("x").exists());
    let said = text::calibrate(&response, Detail::Full);
    assert!(said.starts_with("No fitted model: the data do not tell cut's cycle time and cut's work between two of jam"), "{said}");
    assert!(
        said.contains(&format!("A check of `{metric}` would tell")),
        "{said}"
    );
    // One line for a check that helps both.
    let advised = document.values.iter().filter_map(|v| v.would_tell.as_ref());
    let advised: std::collections::BTreeSet<&String> = advised.collect();
    assert_eq!(
        said.matches("A check of `").count(),
        advised.len(),
        "{said}"
    );

    // That check makes it work.
    let told = ask(&format!("{RATE}{STOPS}")).result;
    assert!(
        told.values.iter().all(|value| value.told == Some(true)),
        "{}",
        told.to_text()
    );
}

/// A shape comes from the lengths of the stops, before the search, and goes into the one
/// override that the fitted duration needs.
#[test]
fn a_shape_is_read_from_the_stops() {
    let fit = "{held_out: 3, values: [{value: components.cut.stops.jam.duration, within: [0.3, 3]}, \
        {value: components.cut.stops.jam.duration.sigma, within: [0.5, 4]}]}";
    let response = fitted(&checks(&format!("{RATE}{STOPS}"), fit));
    let document = &response.result;
    let [duration, sigma] = document.values.as_slice() else {
        panic!()
    };
    assert_eq!(sigma.from_lengths, Some(5 * 6));
    // √mean(z²) · 1.15 = 0.97, with what the days differ on top.
    let after: f64 = sigma.places[0].after.parse().unwrap();
    assert!((0.95..1.0).contains(&after), "{after}");
    assert!(
        duration.places[0]
            .after
            .contains(&format!("\"sigma\":{after}"))
    );
    assert!(
        response
            .model
            .as_ref()
            .unwrap()
            .contains(&format!("sigma: {after}}}"))
    );
    let interval = sigma.interval.as_ref().unwrap();
    // e^(1.96 / √60)
    assert!((interval[1] / sigma.factor - 1.288).abs() < 0.001);

    let few = checks(&format!("{RATE}{STOPS}"), fit);
    let csv: String = days(STEADY)
        .lines()
        .filter(|row| !row.contains("jam") || row.contains("06:01"))
        .fold(String::new(), |all, row| all + row + "\n");
    let result = asked(&TempDir::new(), LINE, &csv, &few, (1_000, 600), None);
    assert_eq!(refused(result).0, "calibrate.too_few_stops");
}

/// A model that draws nothing is run once per set of values, and judged by that one run.
#[test]
fn a_model_without_chance_is_run_once() {
    let plain = LINE
        .replace("{dist: normal, mean: 60s, sd:   3s}", "60s")
        .replace("{dist: exponential, mean: 20min}", "20min")
        .replace("{dist: lognormal, mean: 2min, sigma: 0.5}", "2min");
    let response = asked(
        &TempDir::new(),
        &plain,
        &days(STEADY),
        &checks(RATE, CYCLE),
        (30, 600),
        None,
    );
    let document = response.unwrap().result;
    assert_eq!(document.runs.search, document.runs.sets_of_values);
    assert_eq!((document.runs.judging, document.runs.seeds.len()), (1, 0));
    assert_eq!(document.values[0].told, Some(true));
}

#[test]
fn what_cannot_start_is_refused_before_any_run() {
    let ask = |model: &str, csv: &str, checks: &str, budget| {
        let dir = TempDir::new();
        let result = refused(asked(&dir, model, csv, checks, budget, None));
        assert!(!dir.store().root().join("experiments").join("any").exists());
        result
    };
    let (csv, good, budget) = (days(STEADY), checks(RATE, CYCLE), (1_000, 600));
    let name = |found: (String, String)| found.0;
    assert_eq!(name(ask(LINE, &csv, &good, (0, 600))), "run.no_budget");
    assert_eq!(ask(LINE, &csv, &good, (1_000, 0)).1, "--max-seconds");
    assert_eq!(
        name(ask(LINE, &csv, &good, (214, 600))),
        "calibrate.budget_too_small"
    );
    let without = good.replace(&format!("fit: {CYCLE}\n"), "");
    assert_eq!(name(ask(LINE, &csv, &without, budget)), "calibrate.no_fit");
    let detected = LINE.replace(
        "type: terminating",
        "type: steady_state, warm_up: {detect: mser5}",
    );
    assert_eq!(
        name(ask(&detected, &csv, &good, budget)),
        "calibrate.warm_up_detected"
    );
    let precise = LINE.replace(
        "horizon: 2h",
        "horizon: 2h, precision: {throughput(sink): 1%}",
    );
    assert_eq!(
        name(ask(&precise, &csv, &good, budget)),
        "calibrate.precision"
    );
    let recorded = format!("{LINE}recorded: [{{at: cut, times: []}}]\n");
    assert_eq!(
        ask(&recorded, &csv, &good, budget),
        ("calibrate.recorded".into(), "recorded".into())
    );
    // A seventh of the counted rows has no value.
    let holes = csv.replace("good,12,", "good,,");
    assert_eq!(
        ask(LINE, &holes, &good, budget),
        ("calibrate.data_quality".into(), "fit.quality".into())
    );
}

/// The limit is the checks file's, where it states one.
#[test]
fn a_lower_quality_lets_poor_data_in() {
    let holes = days(STEADY).replacen("good,12,", "good,,", 8);
    let fit = CYCLE.replace("held_out: 3", "held_out: 3, quality: 50%");
    let response = asked(
        &TempDir::new(),
        LINE,
        &holes,
        &checks(RATE, &fit),
        (1_000, 600),
        None,
    );
    let data = response.unwrap().result.data;
    assert!(
        data.score < 1.0 && (data.wanted - 0.5).abs() < 1e-12,
        "{data:?}"
    );
}

/// A budget that ends the search leaves no verdict, no model and nothing in the store.
#[test]
fn a_budget_that_runs_out_says_so() {
    let dir = TempDir::new();
    let response = asked(
        &dir,
        LINE,
        &days(STEADY),
        &checks(RATE, CYCLE),
        (220, 600),
        Some("f.yaml"),
    );
    let response = response.unwrap();
    assert_eq!(response.ended, Ended::BudgetExhausted);
    assert_eq!(response.result.reason.as_deref(), Some("budget"));
    assert!(response.result.runs.search <= 20);
    assert!(response.written.is_none() && !dir.path().join("f.yaml").exists());
}

/// What is wrong with `fit` is said with its place, all at once.
#[test]
fn a_wrong_fit_is_refused() {
    let wrong = |list: &str, fit: &str| {
        let result = asked(
            &TempDir::new(),
            LINE,
            &days(STEADY),
            &checks(list, fit),
            (1_000, 600),
            None,
        );
        refused(result)
    };
    let value = |value: &str, within: &str| {
        wrong(
            RATE,
            &format!("{{held_out: 3, values: [{{value: {value}, within: {within}}}]}}"),
        )
    };
    let named = (
        "checks.fit_value".to_owned(),
        "fit.values[0].value".to_owned(),
    );
    for path in [
        "components.cut.speed",
        "components.cat.cycle_time",
        "experiment.horizon",
        "nothing",
        "[components.cut.cycle_time, components.cut.cycle_time]",
        "components.cut.stops.jam.duration.sigma",
    ] {
        assert_eq!(value(path, "[0.5, 2]"), named, "{path}");
    }
    for within in [
        "[0.5]",
        "[1.1, 2]",
        "[0.5, 0.9]",
        "[0, 2]",
        "[1, 1]",
        "[0.5, 1, 2]",
    ] {
        assert_eq!(
            value("components.cut.cycle_time", within).0,
            "checks.fit_within",
            "{within}"
        );
    }
    for held_out in [0, 1, 7, 8, 99] {
        let fit = CYCLE.replace("held_out: 3", &format!("held_out: {held_out}"));
        assert_eq!(
            wrong(RATE, &fit),
            ("checks.fit_periods".into(), "fit.held_out".into())
        );
    }
    // A shape is no search by itself.
    let only = "{held_out: 3, values: [{value: components.cut.stops.jam.duration.sigma, within: [0.5, 2]}]}";
    assert_eq!(wrong(STOPS, only).1, "fit.values");
}

/// With `fit` in the checks file `compare` judges the periods held out, and only those: the
/// model as it is misses the first five days here, and matches the last three.
#[test]
fn compare_judges_the_periods_held_out() {
    let dir = TempDir::new();
    let store = dir.store();
    let seeds: Vec<u64> = (1..=10).collect();
    let run = RunRequest {
        seeds: &seeds,
        ..RunRequest::new()
    };
    let stored = run_text(LINE, &run, &store).unwrap().result;
    let id = StoredId::Experiment(stored.experiment_id.unwrap());
    let judged = |checks: &str| -> ComparisonDocument {
        let request = CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&days([150, 151, 152, 150, 151, 54, 55, 54])),
            checks: ModelSource::Text(checks, Format::Yaml),
        };
        compare(&standard().unwrap(), &store, &request)
            .unwrap()
            .result
    };
    let with = checks(RATE, CYCLE);
    let document = judged(&with);
    assert!(document.passed, "{:?}", document.failed_because);
    assert_eq!(document.periods.len(), 3);
    let periods = document.fit_periods.as_ref().unwrap();
    assert_eq!(
        (periods.fitted, periods.held_out, periods.judged.as_str()),
        (5, 3, "held_out")
    );
    let fitted = document
        .unused
        .iter()
        .find(|group| group.reason == "fitted_period");
    assert_eq!(fitted.unwrap().count, 5 * 12);
    let said = text::comparison(&document, Detail::Plain);
    assert!(said.contains("Compared with the last 3 periods only: the checks file keeps them back from a fit to the other 5."), "{said}");

    let without = judged(&with.replace(&format!("fit: {CYCLE}\n"), ""));
    assert_eq!(
        (without.periods.len(), without.fit_periods.is_none()),
        (8, true)
    );
    assert_eq!(
        [&document, &without].map(|d| d.checks[0].verdict.as_str()),
        ["agrees", "cannot_tell_yet"]
    );
}

/// Orders are finished once: a file with their check has no periods to fit.
#[test]
fn orders_and_a_fit_do_not_go_together() {
    let model = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00Z\"}\n\
        orders: [{id: W1, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02\"}]\n\
        components: [{id: release, type: Source, releases: orders}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
        flow: [[release, cut, sink]]\n";
    let list = "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 30min}}\n";
    let checks = checks(list, CYCLE).replace("periods: {every: 24h, count: 8}\n", "");
    let csv = "timestamp,entity,signal,value,unit\n2026-03-02T06:05:00Z,W1,finished,5,parts\n";
    let result = asked(&TempDir::new(), model, csv, &checks, (1_000, 600), None);
    let failure = result.unwrap_err();
    let line = &failure.diagnostics[0];
    assert_eq!(
        (line.type_name.as_str(), line.path.as_deref()),
        ("checks.fit_orders", Some("fit")),
        "{failure:?}"
    );
    assert!(line.message.contains("cannot be in one file"));
}

/// `LINE` for five days of two shifts, six hours early and six late; the early one has a break of
/// two hours, so it makes fewer parts for its length in the model and in the plant.
fn on_a_calendar() -> String {
    LINE.replace("horizon: 2h", "horizon: 5d")
        .replace(
            "components:\n",
            "components:\n  - {id: plan, type: ShiftCalendar, pattern: [\
             {shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"12:00\", breaks: [{from: \"08:00\", to: \"10:00\"}]}, \
             {shift: late, days: [mon, tue, wed, thu, fri], from: \"12:00\", to: \"18:00\"}]}\n",
        )
        .replace("mean: 20min", "mean: 60min")
        + "shifts: [{calendar: plan, applies_to: [cut], work: pause, repairs: pause}]\n"
}

/// Ten shifts of the plant: 66 parts for each hour that is no break, give or take a few, and in
/// each shift two jams, but for the shifts in `without`.
#[allow(clippy::unwrap_used)] // Test helper.
fn shifts(without: &[u32]) -> String {
    let mut csv = String::from("timestamp,entity,signal,value,unit\n");
    for shift in 0..10 {
        let (day, late) = (2 + shift / 2, shift % 2 == 1);
        for hour in 0..6 {
            let hour = if late { 12 + hour } else { 6 + hour };
            let parts = if [8, 9].contains(&hour) {
                0
            } else {
                66 + [0, 3, -2, 1, -3][usize::try_from(shift).unwrap() % 5]
            };
            writeln!(
                csv,
                "2026-03-{day:02}T{hour:02}:40:00Z,Line,good,{parts},parts"
            )
            .unwrap();
        }
        let first = if late { 13 } else { 6 };
        for (hour, length) in [(first, 90 + 9 * shift), (first + 4, 190 - 7 * shift)] {
            if !without.contains(&shift) {
                writeln!(csv, "2026-03-{day:02}T{hour:02}:20:30Z,Cut,jam,{length},s").unwrap();
            }
        }
    }
    csv
}

fn by_shift(list: &str, rest: &str) -> String {
    format!("format: taktsim-checks/1\nperiods: {{calendar: plan{rest}}}\nchecks:\n{list}")
}

/// Shifts without a stop keep their place, the numbers before the fit are those of `compare` to
/// the last digit, and what differs between an early and a late shift in the model too is no
/// doubt about the cycle time.
#[test]
fn shifts_of_a_calendar_are_fitted() {
    let (dir, model) = (TempDir::new(), on_a_calendar());
    let (csv, list) = (shifts(&[1, 4, 9]), format!("{RATE}{STOPS}"));
    let with = by_shift(&list, "") + &format!("fit: {CYCLE}\n");
    let response = asked(&dir, &model, &csv, &with, (1_000, 600), None).unwrap();
    let document = &response.result;
    assert_eq!(document.checks.len(), 3);
    let value = &document.values[0];
    assert_eq!(value.told, Some(true));
    let interval = value.interval.as_ref().unwrap();
    assert!(interval[1] / interval[0] < 1.1, "{interval:?}");

    let store = dir.store();
    let run = RunRequest {
        seeds: &[1, 2, 3, 4, 5],
        ..RunRequest::new()
    };
    let stored = run_text(&model, &run, &store).unwrap().result;
    let id = StoredId::Experiment(stored.experiment_id.unwrap());
    let request = CompareRequest {
        id: &id,
        observations: ObservationSource::Text(&csv),
        checks: ModelSource::Text(&by_shift(&list, ", except: [7, 8, 9]"), Format::Yaml),
    };
    let compared = compare(&standard().unwrap(), &store, &request).unwrap();
    assert!(document.score_before.unwrap() > 2.0);
    assert_eq!(document.score_before, compared.result.score);
    for (fitted, compared) in document.checks.iter().zip(&compared.result.checks) {
        assert_eq!(fitted.score_before, compared.score, "{}", fitted.metric);
    }
}

/// A stop so rare that no run of the model has one in every shift: its check says nothing, and
/// the others are fitted all the same.
#[test]
fn a_shift_without_a_value_in_the_runs() {
    let model = on_a_calendar().replace("mean: 60min", "mean: 20h");
    let with = by_shift(&format!("{RATE}{STOPS}"), "") + &format!("fit: {CYCLE}\n");
    let response = asked(
        &TempDir::new(),
        &model,
        &shifts(&[]),
        &with,
        (1_000, 600),
        None,
    );
    let document = response.unwrap().result;
    let named: Vec<&str> = document
        .checks
        .iter()
        .map(|check| check.metric.as_str())
        .collect();
    assert_eq!(named, ["throughput(sink)", "stops(cut)"]);
    assert_eq!(document.values[0].told, Some(true));
}

/// The model is read once. What somebody saves in its file while the search runs is neither
/// fitted nor written.
#[test]
fn a_model_saved_during_the_search_is_not_read() {
    let dir = TempDir::new();
    let (path, out) = (dir.path().join("line.yaml"), dir.path().join("f.yaml"));
    std::fs::write(&path, LINE).unwrap();
    let registry = standard().unwrap();
    let before = Loader::new(registry.catalog())
        .load_str(LINE, Format::Yaml)
        .unwrap();
    let checks = checks(RATE, CYCLE);
    let request = CalibrateRequest {
        model: ModelSource::Path(&path),
        observations: ObservationSource::Text(&days(STEADY)),
        checks: ModelSource::Text(&checks, Format::Yaml),
        out: Some(&out),
        date: Date::from_days_since_epoch(20_000),
        run: RunRequest {
            seeds: &[1, 2, 3, 4, 5],
            ..within((1_000, 600))
        },
    };
    let say = |_: &Diagnostic| {
        std::fs::write(&path, LINE.replace("name: line", "name: other")).unwrap();
    };
    let response = calibrate(&registry, &request, &dir.store(), &say).unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(
        written.contains("# the slow one") && written.contains("name: line"),
        "{written}"
    );
    let inputs = &response.result.inputs;
    assert_eq!(inputs.system_hash, before.system_hash().to_string());
    let after = Loader::new(registry.catalog()).load_file(&out).unwrap();
    assert_eq!(
        inputs.fitted_system_hash,
        Some(after.system_hash().to_string())
    );
    assert_eq!(response.warnings, []);
}

/// Who stops the command while the fitted model is judged has the search, and no verdict.
#[test]
fn a_judgement_that_is_stopped_is_no_verdict() {
    let (cancel, lines) = (AtomicBool::new(false), AtomicU32::new(0));
    let ask = |last: u32| {
        lines.store(0, Ordering::Relaxed);
        let say = |_: &Diagnostic| {
            let line = lines.fetch_add(1, Ordering::Relaxed) + 1;
            cancel.store(line == last, Ordering::Relaxed);
        };
        let run = RunRequest {
            seeds: &[1, 2, 3, 4, 5],
            cancel: Some(&cancel),
            ..within((1_000, 600))
        };
        let (dir, out) = (TempDir::new(), (run, Some("f.yaml")));
        let asked = asked_with(&dir, LINE, &days(STEADY), &checks(RATE, CYCLE), out, &say);
        assert_eq!(dir.path().join("f.yaml").exists(), last == 0);
        asked.unwrap()
    };
    let whole = ask(0);
    assert_eq!(whole.ended, Ended::Complete);
    let stopped = ask(lines.load(Ordering::Relaxed));
    let document = &stopped.result;
    assert_eq!(
        (stopped.ended, document.reason.as_deref()),
        (Ended::Cancelled, Some("cancelled"))
    );
    assert_eq!(document.verdict, "cannot_tell_yet");
    assert_eq!(document.runs.search, whole.result.runs.search);
    assert_eq!(document.runs.judging, 0);
    assert!(stopped.model.is_none() && document.experiment.is_none());
}

/// 23 hours of parts every millisecond: one run takes far more than a second.
fn slow_to_run() -> String {
    LINE.replace("mean: 60s, sd:   3s", "mean: 1ms, sd: 0.05ms")
        .replace("mean: 20min", "mean: 20h")
        .replace("horizon: 2h", "horizon: 23h")
}

/// Who stops the command while runs are under way, not between two sets, has stopped it, and
/// not run out of time.
#[test]
fn a_search_stopped_during_its_runs_is_cancelled() {
    let cancel = AtomicBool::new(false);
    let run = RunRequest {
        seeds: &[1, 2, 3, 4, 5],
        cancel: Some(&cancel),
        ..within((1_000, 600))
    };
    let (dir, model, checks) = (TempDir::new(), slow_to_run(), checks(RATE, CYCLE));
    let response = std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            cancel.store(true, Ordering::Relaxed);
        });
        let out = (run, Some("f.yaml"));
        asked_with(&dir, &model, &days(STEADY), &checks, out, &|_| {}).unwrap()
    });
    let document = &response.result;
    assert_eq!(
        (response.ended, document.runs.search),
        (Ended::Cancelled, 0)
    );
    assert_eq!(document.reason.as_deref(), Some("cancelled"));
    assert!(document.budget_spent.is_none());
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.contains("No verdict: it was stopped before the first set of runs was done."),
        "{said}"
    );
}

/// Who stops the command, and when the time ends, also in the first set of runs: it says so,
/// and nothing about values that only the unfinished search left open.
#[test]
fn a_search_that_is_stopped_says_nothing_of_the_values() {
    let cancel = AtomicBool::new(true);
    let ask = |model: &str, run: RunRequest<'_>, say: &dyn Fn(&Diagnostic)| {
        let run = RunRequest {
            seeds: &[1, 2, 3, 4, 5],
            ..run
        };
        let (dir, out) = (TempDir::new(), (run, Some("f.yaml")));
        let asked = asked_with(&dir, model, &days(STEADY), &checks(RATE, CYCLE), out, say);
        let response = asked.unwrap();
        let (document, said) = (&response.result, text::calibrate(&response, Detail::Full));
        assert_eq!(document.values[0].told, None);
        assert!(said.contains("not known yet"), "{said}");
        for advice in ["a guess", "No check reacts", "leave it out", "would tell"] {
            assert!(!said.contains(advice), "{said}");
        }
        assert!(response.model.is_none() && !dir.path().join("f.yaml").exists());
        let read: CalibrationDocument =
            taktsim_model::decode_str(&response.text, Format::Json).unwrap();
        assert_eq!(read, *document);
        (response.ended, document.clone(), said)
    };
    let with_flag = RunRequest {
        cancel: Some(&cancel),
        ..within((1_000, 600))
    };
    let (ended, document, _) = ask(LINE, with_flag, &|_| {});
    assert_eq!((ended, document.runs.search), (Ended::Cancelled, 0));
    assert_eq!(document.reason.as_deref(), Some("cancelled"));
    assert!(document.checks.is_empty() && document.budget_spent.is_none());

    cancel.store(false, Ordering::Relaxed);
    let stop = |_: &Diagnostic| cancel.store(true, Ordering::Relaxed);
    let (ended, document, _) = ask(LINE, with_flag, &stop);
    assert_eq!(
        (ended, document.search_ended.as_str()),
        (Ended::Cancelled, "cancelled")
    );
    assert_eq!((document.runs.search, document.checks.len()), (5, 1));

    let (ended, document, said) = ask(LINE, within((220, 600)), &|_| {});
    assert_eq!(ended, Ended::BudgetExhausted);
    assert_eq!(document.budget_spent.as_deref(), Some("runs"));
    assert!(
        said.contains("when the runs of `--max-runs` ran out, after 20 runs."),
        "{said}"
    );

    let (ended, document, said) = ask(&slow_to_run(), within((1_000, 1)), &|_| {});
    assert_eq!((ended, document.runs.search), (Ended::BudgetExhausted, 0));
    assert_eq!(document.reason.as_deref(), Some("budget"));
    assert_eq!(document.budget_spent.as_deref(), Some("seconds"));
    assert!(
        said.contains(
            "when the time of `--max-seconds` ran out, before the first set of runs was done."
        ),
        "{said}"
    );
}

/// A cycle time that would have to be a little shorter than `within` allows: nothing differs
/// by more than the threshold, and the answer says what to do.
#[test]
fn a_value_at_its_limit_is_only_partially_calibrated() {
    let fit = CYCLE.replace("[0.5, 2]", "[0.85, 2]");
    let response = fitted(&checks(RATE, &fit));
    let document = &response.result;
    assert_eq!(document.verdict, "partially_calibrated");
    assert_eq!(document.reason.as_deref(), Some("reaches_limit"));
    assert!(document.values[0].reaches_limit);
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.contains("the interval of cut's cycle time reaches a limit of `within`, so it can still be off. To be sure, add a check of that station, or widen `within`."),
        "{said}"
    );
    // Far beyond the limit the model is wrong, and the limit is named first.
    let fit = CYCLE.replace("[0.5, 2]", "[0.99, 2]");
    let near = checks(&RATE.replace("20%", "2%"), &fit);
    let response = fitted(&near);
    assert_eq!(response.result.reason.as_deref(), Some("differs"));
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.contains("cut's cycle time stopped at the limit of `within`. Widen it if"),
        "{said}"
    );
}

/// Both parts judge: here twice as many jams as the model can have came on the fitted days
/// only, which a cycle time cannot explain.
#[test]
fn fitted_days_that_differ_reject_the_model_too() {
    let mut csv = days(STEADY);
    for day in 2..7 {
        for minute in 0..30 {
            writeln!(csv, "2026-03-{day:02}T07:{minute:02}:10Z,Cut,jam,5,s").unwrap();
        }
    }
    let stops = STOPS.lines().next().unwrap().to_owned() + "\n";
    let with = checks(&format!("{RATE}{stops}"), CYCLE);
    let response = asked(&TempDir::new(), LINE, &csv, &with, (1_000, 600), None).unwrap();
    let document = &response.result;
    let held_out = document.held_out_periods.as_ref().unwrap();
    assert!(!held_out.failed_because.contains(&"differs".to_owned()));
    assert_eq!(document.verdict, "rejected");
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.starts_with("The fitted model does not match the data"),
        "{said}"
    );
}

/// A file that somebody makes while the search runs stays as it is, and the fit is not lost.
#[test]
fn a_file_that_appears_is_not_replaced() {
    let dir = TempDir::new();
    let out = dir.path().join("f.yaml");
    let run = RunRequest {
        seeds: &[1, 2, 3, 4, 5],
        ..within((1_000, 600))
    };
    let say = |_: &Diagnostic| std::fs::write(&out, "mine").unwrap();
    let (csv, with) = (days(STEADY), checks(RATE, CYCLE));
    let asked = asked_with(&dir, LINE, &csv, &with, (run, Some("f.yaml")), &say);
    let response = asked.unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "mine");
    assert!(response.written.is_none() && response.model.is_some());
    let why = response.not_written.as_ref().unwrap();
    assert_eq!(why.diagnostics[0].type_name, "calibrate.out");
    assert_eq!(why.diagnostics[0].path.as_deref(), Some("--out"));
    let said = text::calibrate(&response, Detail::Plain);
    assert!(said.contains("could not be written"), "{said}");
}

/// So does a certificate: the model is written, and the answer says what is missing.
#[test]
fn a_certificate_that_appears_is_not_replaced() {
    let dir = TempDir::new();
    let file = dir.path().join("f.certificate.json");
    let run = RunRequest {
        seeds: &[1, 2, 3, 4, 5],
        ..within((1_000, 600))
    };
    let say = |_: &Diagnostic| std::fs::write(&file, "mine").unwrap();
    let (csv, with) = (days(STEADY), checks(RATE, CYCLE));
    let asked = asked_with(&dir, LINE, &csv, &with, (run, Some("f.yaml")), &say);
    let response = asked.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
    assert!(response.written.is_some() && response.certificate_written.is_none());
    assert!(response.certificate.is_some());
    let why = &response.not_written.as_ref().unwrap().diagnostics[0];
    assert_eq!(why.type_name, "calibrate.out");
    assert!(
        why.found
            .as_deref()
            .unwrap()
            .ends_with("f.certificate.json")
    );
}

/// A model in two files is written as one, which loads from anywhere.
#[test]
fn the_file_is_the_model_that_was_judged() {
    let dir = TempDir::new();
    let sink = "  - {id: sink, type: Sink}\n";
    let main = LINE
        .replace(sink, "")
        .replace("components:\n", "include: [rest.yaml]\ncomponents:\n");
    std::fs::write(dir.path().join("line.yaml"), main).unwrap();
    std::fs::write(dir.path().join("rest.yaml"), format!("components:\n{sink}")).unwrap();
    let (out, checks_text) = (dir.path().join("elsewhere"), checks(RATE, CYCLE));
    std::fs::create_dir(&out).unwrap();
    let out = out.join("one.yaml");
    let registry = standard().unwrap();
    let request = CalibrateRequest {
        model: ModelSource::Path(&dir.path().join("line.yaml")),
        observations: ObservationSource::Text(&days(STEADY)),
        checks: ModelSource::Text(&checks_text, Format::Yaml),
        out: Some(&out),
        date: Date::from_days_since_epoch(20_000),
        run: RunRequest {
            seeds: &[1, 2, 3, 4, 5],
            ..within((1_000, 600))
        },
    };
    let response = calibrate(&registry, &request, &dir.store(), &|_| {}).unwrap();
    let model = Loader::new(registry.catalog()).load_file(&out).unwrap();
    assert_eq!(
        response.result.inputs.fitted_system_hash,
        Some(model.system_hash().to_string())
    );
    assert_eq!(response.warnings[0].type_name, "calibrate.written_anew");
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.contains("The whole model was written anew, as JSON and without comments: the one given is in several files."),
        "{said}"
    );
}

/// A stop of no length says nothing of the shape: the clock of the plant was too coarse.
#[test]
fn stops_of_no_length_have_no_shape() {
    let fit = "{held_out: 3, values: [{value: components.cut.cycle_time, within: [0.3, 3]}, \
        {value: components.cut.stops.jam.duration.sigma, within: [0.5, 4]}]}";
    let with = checks(&format!("{RATE}{STOPS}"), fit);
    let mut csv = days(STEADY);
    let sigma = |csv: &str| {
        let response = asked(&TempDir::new(), LINE, csv, &with, (1_000, 600), None).unwrap();
        response.result.values[1].clone()
    };
    let before = sigma(&csv);
    writeln!(csv, "2026-03-03T07:30:00Z,Cut,jam,0,s").unwrap();
    let after = sigma(&csv);
    assert_eq!(before.from_lengths, after.from_lengths);
    assert_eq!(before.factor.to_bits(), after.factor.to_bits());
}

/// A stop after every third part, and the plant has one after every sixth: a tenth more than 3
/// is still 3, so the search has to try 4.
#[test]
fn a_few_cycles_are_fitted_upwards() {
    let model = LINE
        .replace(
            "{running_time: {dist: exponential, mean: 20min}}",
            "{cycles: 3}",
        )
        .replace("mean: 2min, sigma: 0.5", "mean: 1min, sigma: 0.5");
    let mut csv = String::from("timestamp,entity,signal,value,unit\n");
    for day in 2..10 {
        for stop in 0..17 + day % 2 {
            let (hour, minute) = (6 + 6 * stop / 60, 6 * stop % 60);
            writeln!(
                csv,
                "2026-03-{day:02}T{hour:02}:{minute:02}:30Z,Cut,jam,60,s"
            )
            .unwrap();
        }
        writeln!(csv, "2026-03-{day:02}T07:30:00Z,Line,good,100,parts").unwrap();
    }
    let fit = "{held_out: 3, values: [{value: components.cut.stops.jam.every, within: [0.3, 4]}]}";
    let stops = STOPS.lines().next().unwrap().to_owned() + "\n";
    let with = checks(&stops, fit);
    let response = asked(&TempDir::new(), &model, &csv, &with, (1_000, 600), None).unwrap();
    let value = &response.result.values[0];
    assert_eq!(
        (value.told, value.places[0].after.as_str()),
        (Some(true), "{\"cycles\":6}")
    );
}

/// The plant makes the same every day and the model draws nothing: the gap has no measure, and
/// that is what the answer says, not that the check does not react.
#[test]
fn a_gap_without_any_spread_is_named() {
    let plain = LINE
        .replace("{dist: normal, mean: 60s, sd:   3s}", "60s")
        .replace("{dist: exponential, mean: 20min}", "20min")
        .replace("{dist: lognormal, mean: 2min, sigma: 0.5}", "2min");
    let (csv, with) = (days([70; 8]), checks(RATE, CYCLE));
    let response = asked(&TempDir::new(), &plain, &csv, &with, (1_000, 600), None).unwrap();
    assert_eq!(response.result.values[0].told, Some(false));
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.contains("Neither the model nor the data vary in `throughput(sink)`"),
        "{said}"
    );
    assert!(!said.contains("No check reacts"), "{said}");
}

/// What can be seen before the search is refused before it: seeds that leave none to judge with.
#[test]
fn seeds_near_the_largest_are_refused_first() {
    let largest = (1_u64 << 53) - 1;
    let run = RunRequest {
        seeds: &[largest - 100, largest - 99],
        ..within((1_000, 600))
    };
    let (csv, with) = (days(STEADY), checks(RATE, CYCLE));
    let said = std::cell::Cell::new(0);
    let say = |_: &Diagnostic| said.set(said.get() + 1);
    let asked = asked_with(&TempDir::new(), LINE, &csv, &with, (run, None), &say);
    assert_eq!(refused(asked).0, "run.seed_out_of_range");
    assert_eq!(said.get(), 0);
    let run = RunRequest {
        seeds: &[1, 2],
        ..within((1_000, 600))
    };
    let all = checks(
        RATE,
        &CYCLE.replace("held_out: 3", "held_out: 3, quality: 200%"),
    );
    let asked = asked_with(&TempDir::new(), LINE, &csv, &all, (run, None), &say);
    assert_eq!(
        refused(asked),
        ("checks.fit_quality".into(), "fit.quality".into())
    );
}

/// A list that holds only the stops, and a fitted day without one: `compare` would leave the day
/// out like a holiday. With the day's parts beside it, it is a day without a stop.
#[test]
fn a_day_without_a_row_is_no_day_without_a_stop() {
    let quiet = |row: &&str| !(row.starts_with("2026-03-04") && row.contains("jam"));
    let all = days(STEADY);
    let lines = |keep: &dyn Fn(&&str) -> bool| -> String {
        all.lines()
            .filter(keep)
            .fold(String::new(), |text, row| text + row + "\n")
    };
    let only_stops = lines(&|row| quiet(row) && !row.contains("good"));
    let stops = STOPS.lines().next().unwrap().to_owned() + "\n";
    let fit = "{held_out: 3, values: [{value: components.cut.stops.jam.every, within: [0.1, 10]}]}";
    let ask = |csv: &str, with: &str| asked(&TempDir::new(), LINE, csv, with, (1_000, 600), None);
    let failure = ask(&only_stops, &checks(&stops, fit)).unwrap_err();
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "calibrate.quiet_periods");
    assert!(
        line.message
            .contains("in period 2 (from 2026-03-04T06:00:00"),
        "{}",
        line.message
    );
    assert_eq!(line.example.as_deref(), Some("except: [2]"));
    assert!(line.allowed.as_deref().unwrap().contains("did not run"));
    // A holiday that the list leaves out already stays in the line to copy.
    let holiday = checks(&stops, fit).replace("count: 8}", "count: 8, except: [1]}");
    let failure = ask(&only_stops, &holiday).unwrap_err();
    let example = failure.diagnostics[0].example.as_deref();
    assert_eq!(example, Some("except: [1, 2]"));

    let without = checks(&stops, fit).replace("count: 8}", "count: 8, except: [2]}");
    assert!(ask(&only_stops, &without).is_ok());
    let with_parts = ask(&lines(&quiet), &checks(&format!("{RATE}{stops}"), fit)).unwrap();
    let measured = with_parts
        .result
        .checks
        .iter()
        .find(|check| check.metric == "stops(cut)");
    // Four of the five fitted days have six.
    assert!((measured.unwrap().measured - 4.8).abs() < 1e-9);
    // The lengths alone do not say how many stops there were.
    let lengths = STOPS.lines().nth(1).unwrap().to_owned() + "\n";
    let fit = fit.replace("every", "duration");
    assert!(ask(&only_stops, &checks(&lengths, &fit)).is_ok());
}

/// An empty length is still a stop, and the answer says that the average may be too short.
#[test]
fn a_length_that_is_missing_is_said() {
    let csv = days(STEADY).replacen(",jam,", ",jam,,s\n2026-03-02T07:59:59Z,Cut,jam,", 1);
    let with = checks(&format!("{RATE}{STOPS}"), CYCLE);
    let response = asked(&TempDir::new(), LINE, &csv, &with, (1_000, 600), None).unwrap();
    let said = text::calibrate(&response, Detail::Plain);
    assert!(
        said.contains("1 of 49 stops of Cut jam have no length: if those were the long stops, the average is too short."),
        "{said}"
    );
    let stops = response
        .result
        .checks
        .iter()
        .find(|check| check.metric == "stops(cut)");
    assert!((stops.unwrap().measured - 6.2).abs() < 1e-9);
}

/// A share just below what is wanted is not shown as enough.
#[test]
fn a_share_just_too_small_reads_so() {
    let mut csv = days(STEADY);
    // 96 rows of parts, and 53 more: 3 of 149 are 2.01 %.
    for second in 0..53 {
        writeln!(csv, "2026-03-02T07:58:{second:02}Z,Line,good,0,parts").unwrap();
    }
    let csv = csv
        .replacen("07:58:00Z,Line,good,0,", "07:58:00Z,Line,good,,", 1)
        .replacen("07:58:01Z,Line,good,0,", "07:58:01Z,Line,good,,", 1)
        .replacen("07:58:02Z,Line,good,0,", "07:58:02Z,Line,good,,", 1);
    let asked = asked(
        &TempDir::new(),
        LINE,
        &csv,
        &checks(RATE, CYCLE),
        (1_000, 600),
        None,
    );
    let message = asked.unwrap_err().diagnostics[0].message.clone();
    assert!(
        message.starts_with(
            "only 97.99 % of the data of throughput(sink) can be used, and 98 % is needed"
        ),
        "{message}"
    );
}

#[allow(clippy::unwrap_used)] // Test helper.
fn asked_on(
    date: &str,
    dir: &TempDir,
    model: ModelSource<'_>,
    (csv, checks): (&str, &str),
    out: Option<&str>,
) -> CalibrateResponse {
    let out = out.map(|name| dir.path().join(name));
    let request = CalibrateRequest {
        model,
        observations: ObservationSource::Text(csv),
        checks: ModelSource::Text(checks, Format::Yaml),
        out: out.as_deref(),
        date: Date::parse(date).unwrap(),
        run: RunRequest {
            seeds: &[1, 2, 3, 4, 5],
            ..within((1_000, 600))
        },
    };
    calibrate(&standard().unwrap(), &request, &dir.store(), &|_| {}).unwrap()
}

/// A fitted model in `f.yaml` with its certificate.
#[allow(clippy::unwrap_used)] // Test helper.
fn certified(dir: &TempDir, date: &str) -> CalibrateResponse {
    let source = ModelSource::Text(LINE, Format::Yaml);
    let (csv, checks) = (days(STEADY), checks(RATE, CYCLE));
    asked_on(date, dir, source, (&csv, &checks), Some("f.yaml"))
}

/// The certificate is beside the model, says what the calibration says, and two fits differ
/// in the day only.
#[test]
fn the_certificate_lies_beside_the_model() {
    let (dir, other) = (TempDir::new(), TempDir::new());
    let response = certified(&dir, "2026-04-01");
    let file = dir.path().join("f.certificate.json");
    assert_eq!(
        response.certificate_written.as_deref(),
        Some(file.as_path())
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let certificate = response.certificate.unwrap();
    assert_eq!(text, certificate.to_text());
    let read: Certificate = decode_str(&text, Format::Json).unwrap();
    assert_eq!(read, certificate);
    let value = taktsim_model::parse(&text, Format::Json).unwrap().to_json();
    let schema = certificate_schema();
    assert!(Checker { root: &schema }.valid(&schema, &value));

    assert_eq!(certificate.verdict, response.result.verdict);
    assert_eq!(certificate.values, response.result.values);
    let held_out = response.result.held_out_periods.unwrap();
    let certified_gaps = certificate.checks.iter().map(|check| check.gap);
    let gaps = held_out.checks.iter().map(|check| check.gap.as_ref());
    let gaps: Vec<Option<f64>> = gaps.map(|gap| gap.map(|gap| gap.value)).collect();
    assert_eq!(certified_gaps.collect::<Vec<_>>(), gaps);
    let fitted = response.result.fitted_periods.unwrap();
    assert_ne!(gaps[0], fitted.checks[0].gap.as_ref().map(|gap| gap.value));
    let inputs = &response.result.inputs;
    assert_eq!(certificate.observations, inputs.observations);
    assert_eq!(certificate.checks_file, inputs.checks_file);
    assert_ne!(certificate.observations, certificate.checks_file);
    assert_eq!(certificate.experiment, response.result.experiment.unwrap());

    let later = certified(&other, "2026-04-02")
        .certificate
        .unwrap()
        .to_text();
    assert_ne!(later, text);
    assert_eq!(later.replace("2026-04-02", "2026-04-01"), text);
}

/// What `run` says: the verdict, whether `--set` changed the model, and when the certificate
/// no longer holds.
#[test]
fn a_run_says_what_the_certificate_says() {
    let dir = TempDir::new();
    let (model, file) = (
        dir.path().join("f.yaml"),
        dir.path().join("f.certificate.json"),
    );
    let certificate = certified(&dir, "2026-04-01").certificate.unwrap();
    let registry = standard().unwrap();
    let says = |sets: &[&str]| {
        let sets: Vec<String> = sets.iter().map(ToString::to_string).collect();
        let sets = taktsim_run::parse_sets(&sets).unwrap();
        let line = certificate_says(&registry, ModelSource::Path(&model), &sets).unwrap();
        (line.type_name, line.message)
    };
    let (name, message) = says(&[]);
    assert_eq!(name, "run.certificate");
    assert!(
        message.contains("calibrated") && message.contains("(fitted on 2026-04-01)"),
        "{message}"
    );
    assert!(!message.contains("--set"));
    // How long the run is does not change the system.
    assert_eq!(says(&["experiment.horizon=3h"]), says(&[]));
    let (name, message) = says(&["components.cut.cycle_time=50s"]);
    assert_eq!(name, "run.certificate");
    assert!(message.contains("`--set` changed the model"), "{message}");

    // Another version of the program, as a release makes one.
    let text = std::fs::read_to_string(&file).unwrap();
    let version = format!(
        "\"package_version\": \"{}\"",
        certificate.versions.package_version
    );
    assert!(text.contains(&version));
    std::fs::write(
        &file,
        text.replace(&version, "\"package_version\": \"0.0.1\""),
    )
    .unwrap();
    let (name, message) = says(&[]);
    assert_eq!(name, "run.certificate_stale");
    assert!(message.contains("0.0.1"), "{message}");

    std::fs::write(&file, &text).unwrap();
    let fitted = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, fitted.replace("mean: 20min", "mean: 30min")).unwrap();
    let (name, message) = says(&[]);
    assert_eq!(name, "run.certificate_stale");
    assert!(
        message.contains("not the model that was fitted"),
        "{message}"
    );

    // What is not of `calibrate` is not repeated.
    let verdict = format!("\"verdict\": \"{}\"", certificate.verdict);
    for (found, other) in [
        (verdict.as_str(), "\"verdict\": \"rejected\""),
        ("2026-04-01", "\\u001b[2J"),
        (version.as_str(), "\"package_version\": \"\\u0007\""),
        ("taktsim-certificate/1", "\\u001b[2J"),
    ] {
        assert!(text.contains(found), "{found}");
        std::fs::write(&file, text.replace(found, other)).unwrap();
        let (name, message) = says(&[]);
        assert_eq!(name, "run.certificate_unreadable", "{message}");
        assert!(!message.contains(char::is_control), "{message:?}");
    }
    std::fs::write(&file, "{").unwrap();
    assert_eq!(says(&[]).0, "run.certificate_unreadable");
    std::fs::write(&file, " ".repeat(16 * 1024 * 1024) + &text).unwrap();
    assert!(says(&[]).1.contains("larger than any certificate"));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(says(&[]).0, "run.no_certificate");
    std::fs::create_dir(&file).unwrap();
    assert_eq!(says(&[]).0, "run.certificate_unreadable");
}

/// A model that the days held out reject gets no certificate, and one that exists is found
/// before any run.
#[test]
fn a_certificate_is_for_a_model_that_passed_and_replaces_none() {
    let dir = TempDir::new();
    let slower = days([70, 72, 71, 73, 71, 52, 50, 53]);
    let strict = checks(&RATE.replace("20%", "10%"), CYCLE);
    let source = ModelSource::Text(LINE, Format::Yaml);
    let response = asked_on(
        "2026-04-01",
        &dir,
        source,
        (&slower, &strict),
        Some("f.yaml"),
    );
    assert_eq!(response.result.verdict, "rejected");
    assert!(response.certificate.is_none() && response.certificate_written.is_none());
    assert!(!dir.path().join("f.certificate.json").exists());

    std::fs::write(dir.path().join("g.certificate.json"), "{}").unwrap();
    let runs = AtomicU32::new(0);
    let run = RunRequest {
        seeds: &[1, 2, 3, 4, 5],
        ..within((1_000, 600))
    };
    let refused = asked_with(
        &dir,
        LINE,
        &days(STEADY),
        &checks(RATE, CYCLE),
        (run, Some("g.yaml")),
        &|_| {
            runs.fetch_add(1, Ordering::Relaxed);
        },
    );
    let failure = refused.unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "calibrate.out");
    let found = failure.diagnostics[0].found.as_deref().unwrap();
    assert!(found.ends_with("g.certificate.json"), "{found}");
    assert_eq!(runs.load(Ordering::Relaxed), 0);
}

/// A fitted model is fitted again, months later: the same plant drifts nowhere, a slower or a
/// faster one does, unless the checks file allows as much.
#[test]
fn a_value_that_drifted_is_named() {
    let dir = TempDir::new();
    certified(&dir, "2026-04-01");
    let model = dir.path().join("f.yaml");
    let again = |parts: [u32; 8], fit: &str| {
        let source = ModelSource::Path(&model);
        let (csv, checks) = (days(parts), checks(RATE, fit));
        asked_on("2026-07-01", &dir, source, (&csv, &checks), None).warnings
    };
    assert_eq!(again(STEADY, CYCLE), []);
    let slower = STEADY.map(|parts| parts - 15);
    let warnings = again(slower, CYCLE);
    let [drifted] = warnings.as_slice() else {
        panic!("one value drifted: {warnings:?}");
    };
    assert_eq!(drifted.type_name, "calibrate.drifted");
    assert_eq!(drifted.path.as_deref(), Some("components.cut.cycle_time"));
    assert!(drifted.message.contains("2026-04-01"), "{drifted:?}");
    let faster = again(STEADY.map(|parts| parts + 20), CYCLE);
    assert_eq!(faster.len(), 1, "{faster:?}");
    assert_eq!(faster[0].type_name, "calibrate.drifted");
    let patient = CYCLE.replace("held_out: 3", "held_out: 3, drift: 50%");
    assert_eq!(again(slower, &patient), []);

    // A model that was changed since has other values than its certificate.
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, text.replace("mean: 20min", "mean: 21min")).unwrap();
    assert_eq!(again(slower, CYCLE), []);
}

/// A fit that stopped at a limit of `within` did not say where the value is: with a wider one
/// the same data find it, and nothing has drifted.
#[test]
fn a_value_found_beyond_an_old_limit_has_not_drifted() {
    let dir = TempDir::new();
    let (csv, narrow) = (days(STEADY), CYCLE.replace("[0.5, 2]", "[0.95, 2]"));
    let rate = RATE.replace("20%", "60%");
    let (first, second) = (checks(&rate, &narrow), checks(&rate, CYCLE));
    let source = ModelSource::Text(LINE, Format::Yaml);
    let stopped = asked_on("2026-04-01", &dir, source, (&csv, &first), Some("f.yaml"));
    assert!(stopped.result.values[0].reaches_limit);
    let interval = stopped.result.values[0].interval.clone().unwrap();
    assert!(stopped.certificate_written.is_some());
    let model = dir.path().join("f.yaml");
    let source = ModelSource::Path(&model);
    let found = asked_on("2026-04-02", &dir, source, (&csv, &second), None);
    // The case it is about: the two intervals are more than 10 % apart.
    let value = &found.result.values[0];
    let most = value.interval.as_ref().unwrap()[1] * stopped.result.values[0].factor;
    assert!(interval[0] / most > 1.1, "{interval:?} {most}");
    assert_eq!(found.warnings, []);
}
