//! `calibrate` from files to verdict (ADR-0073), on lines small enough to know the answer:
//! what `fit` in a checks file may say, what `compare` then judges, what the search may spend
//! and stores, and the model that comes out.

mod support;

use std::fmt::Write as _;
use std::num::{NonZeroU32, NonZeroU64};

use support::{TempDir, run_text};
use taktsim_components::standard;
use taktsim_model::{Format, Json, Loader};
use taktsim_run::text::{self, Detail};
use taktsim_run::{
    Budget, CalibrateRequest, CalibrateResponse, CompareRequest, ComparisonDocument, Ended,
    Failure, FailureClass, ModelSource, ObservationSource, RunRequest, StoredId, calibrate,
    calibration_schema, compare,
};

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

#[allow(clippy::unwrap_used)] // Test helper.
fn asked(
    dir: &TempDir,
    model: &str,
    csv: &str,
    checks: &str,
    (runs, seconds): (u32, u64),
    out: Option<&str>,
) -> Result<CalibrateResponse, Failure> {
    let out = out.map(|name| dir.path().join(name));
    let request = CalibrateRequest {
        model: ModelSource::Text(model, Format::Yaml),
        observations: ObservationSource::Text(csv),
        checks: ModelSource::Text(checks, Format::Yaml),
        out: out.as_deref(),
        run: RunRequest {
            seeds: &[1, 2, 3, 4, 5],
            budget: Budget {
                max_runs: NonZeroU32::new(runs),
                max_seconds: NonZeroU64::new(seconds),
            },
            ..RunRequest::new()
        },
    };
    calibrate(&standard().unwrap(), &request, &dir.store(), &|_| {})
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
    assert!(value.told && !value.reaches_limit);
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
    assert_eq!(document.runs.search, 5 * document.runs.rounds_of_runs);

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
    let response = asked(
        &dir,
        LINE,
        &days(STEADY),
        &checks(RATE, fit),
        (1_000, 600),
        Some("f.yaml"),
    );
    let response = response.unwrap();
    let document = &response.result;
    assert_eq!(document.reason.as_deref(), Some("not_told_apart"));
    assert_eq!(document.verdict, "cannot_tell_yet");
    assert!(document.values.iter().all(|value| !value.told));
    let metric = document.values[1].would_tell.as_deref().unwrap();
    assert!(
        [
            "stops(cut)",
            "state_shares(cut)",
            "stop_share(cut)",
            "oee(cut)"
        ]
        .contains(&metric),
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

    // That check makes it work.
    let told = fitted(&checks(&format!("{RATE}{STOPS}"), fit)).result;
    assert!(
        told.values.iter().all(|value| value.told),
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
    assert_eq!(document.runs.search, document.runs.rounds_of_runs);
    assert_eq!((document.runs.judging, document.runs.seeds.len()), (1, 0));
    assert!(document.values[0].told);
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
    let held_out = document.held_out.as_ref().unwrap();
    assert_eq!(
        (held_out.fitted, held_out.held_out, held_out.judged.as_str()),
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
        (without.periods.len(), without.held_out.is_none()),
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
