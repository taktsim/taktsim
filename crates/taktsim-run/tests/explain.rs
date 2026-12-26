//! `explain` (ADR-0071): each change is the run that `run` makes with it, the first is the
//! one that brings most, and what cannot be told apart is said to be so.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // Helpers of tests.

mod support;

use std::cell::RefCell;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use support::TempDir;
use taktsim_model::{Format, decode_str, parse_overrides};
use taktsim_run::{
    Budget, Ended, ExplainChange, ExplainDocument, ExplainRequest, ExplainResponse, Failure,
    ModelSource, RunRequest, Store, StoredId, WhatIfRequest, explain, parse_what_if_args, run,
    what_if,
};

/// A line without chance: of two stations the second is the slower one.
const EXACT: &str = "format: \"1.0\"\nmodel: {name: exact}\n\
    experiment: {type: terminating, horizon: 10h}\n\
    components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 50s}, \
    {id: weld, type: Machine, cycle_time: 60s}, {id: sink, type: Sink}]\n\
    flow: [[source, cut, weld, sink]]\n";

/// Two stations alike, so that neither can be told from the other, and one that is quick.
const ALIKE: &str = "format: \"1.0\"\nmodel: {name: alike}\n\
    experiment: {type: terminating, horizon: 8h}\n\
    components: [{id: source, type: Source}, \
    {id: one, type: Machine, cycle_time: {dist: normal, mean: 60s, sd: 20s}}, \
    {id: two, type: Machine, cycle_time: {dist: normal, mean: 60s, sd: 20s}}, \
    {id: quick, type: Machine, cycle_time: 5s}, {id: sink, type: Sink}]\n\
    flow: [[source, one, two, quick, sink]]\n";

/// One person works at two stations, one minute at each: a unit every two minutes. With two
/// people it is a unit every minute.
const ONE_PERSON: &str = "format: \"1.0\"\nmodel: {name: one-person}\n\
    experiment: {type: terminating, horizon: 10h}\n\
    components: [{id: people, type: Operator, people: 1}, {id: source, type: Source}, \
    {id: fit, type: Machine, cycle_time: 1min, cycle_by: people}, \
    {id: pack, type: Machine, cycle_time: 1min, cycle_by: people}, {id: sink, type: Sink}]\n\
    flow: [[source, fit, pack, sink]]\n";

/// One pallet goes round through two stations of a minute each and two minutes back: a unit
/// every four minutes, and every two with a second pallet.
const ONE_PALLET: &str = "format: \"1.0\"\nmodel: {name: one-pallet}\n\
    experiment: {type: terminating, horizon: 10h}\n\
    components: [{id: pallets, type: Equipment, count: 1, return_time: 2min}, \
    {id: source, type: Source}, \
    {id: load, type: Machine, cycle_time: 1min, attaches: pallets}, \
    {id: unload, type: Machine, cycle_time: 1min, releases: pallets}, {id: sink, type: Sink}]\n\
    flow: [[source, load, unload, sink]]\n";

fn source(model: &str) -> ModelSource<'_> {
    ModelSource::Text(model, Format::Yaml)
}

/// Runs `model` with `seeds` and gives its id.
fn base(store: &Store, model: ModelSource<'_>, seeds: &[u64]) -> StoredId {
    let registry = taktsim_components::standard().unwrap();
    let request = RunRequest {
        seeds,
        no_traces: true,
        ..RunRequest::new()
    };
    let result = run(&registry, model, &request, store).unwrap().result;
    result.experiment_id.map_or_else(
        || StoredId::Run(result.runs[0].run_id.clone().unwrap()),
        StoredId::Experiment,
    )
}

struct Ask<'a> {
    metric: Option<&'a str>,
    most: u32,
    run: RunRequest<'a>,
}

impl Default for Ask<'_> {
    fn default() -> Self {
        Self {
            metric: None,
            most: 50,
            run: RunRequest {
                no_traces: true,
                ..RunRequest::new()
            },
        }
    }
}

fn ask(store: &Store, id: &StoredId, ask: &Ask<'_>) -> Result<ExplainResponse, Failure> {
    let registry = taktsim_components::standard().unwrap();
    let (metrics, _) = parse_what_if_args::<_, &str>(ask.metric.as_slice(), &[]).unwrap();
    let request = ExplainRequest {
        base: id,
        metric: metrics.first(),
        max_changes: NonZeroU32::new(ask.most),
        run: ask.run,
    };
    explain(&registry, &request, store, &|_| {})
}

fn first_of(model: &str, seeds: &[u64]) -> ExplainDocument {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let id = base(&store, source(model), seeds);
    ask(&store, &id, &Ask::default()).unwrap().result
}

fn name(change: &ExplainChange) -> String {
    let of = change.of.as_ref();
    let of = of.map_or_else(String::new, |of| format!(" {of}"));
    format!("{} {}{of}", change.component, change.what)
}

fn gain(change: &ExplainChange) -> f64 {
    change.gain.as_ref().unwrap().value.unwrap()
}

fn verdict(change: &ExplainChange) -> &str {
    &change.gain.as_ref().unwrap().verdict
}

fn not_tried<'d>(document: &'d ExplainDocument, reason: &str) -> &'d [String] {
    let mut all = document.not_tried.iter();
    all.find(|one| one.reason == reason)
        .map_or(&[], |one| &one.changes)
}

fn error(failure: &Failure) -> (&str, &str) {
    let line = &failure.diagnostics[0];
    (&line.type_name, line.path.as_deref().unwrap_or_default())
}

/// In 10 h the slow station gives 599 units, and with 54 s 665: the first is done after 110 s
/// or 104 s. The quicker station gains nothing by getting quicker still.
#[test]
fn of_two_stations_the_slow_one_is_changed_first() {
    let answer = first_of(EXACT, &[]);
    assert_eq!(answer.answer, "one");
    let names: Vec<String> = answer.changes.iter().map(name).collect();
    assert_eq!(names, ["weld cycle_time", "cut cycle_time"]);
    let first = &answer.changes[0];
    assert_eq!(
        (first.values[0].from.as_str(), first.values[0].to.as_str()),
        ("1min", "54s")
    );
    let units = f64::from(665 - 599);
    assert!((gain(first) * 36_000.0 - units).abs() < 1e-6, "{first:?}");
    assert_eq!(
        (verdict(first), first.standing.as_str()),
        ("better", "leading")
    );
    let second = &answer.changes[1];
    assert!(gain(second).abs() * 36_000.0 < 1.5, "{second:?}");
    assert_eq!(
        (second.standing.as_str(), &second.behind[..]),
        ("behind", &[0][..])
    );
    // Nothing is drawn, so nothing can be wrong by chance.
    assert_eq!(
        (answer.error_rate.judged, answer.error_rate.per_difference),
        (0, None)
    );
    // What the run shows: the slow one always works.
    let shown = &first.evidence[0];
    assert_eq!(shown.metric, "state_shares(weld)");
    assert!(shown.value.unwrap() > 0.99);
}

/// What holds the line back need not be a station (roadmap, M38).
#[test]
fn it_can_be_a_person_or_a_pallet() {
    for (model, first) in [(ONE_PERSON, "people people"), (ONE_PALLET, "pallets count")] {
        let answer = first_of(model, &[]);
        let best = &answer.changes[0];
        assert_eq!(
            (answer.answer.as_str(), name(best).as_str()),
            ("one", first)
        );
        // Twice as many units, but for the one on its way at the end.
        let now = answer.value.unwrap();
        assert!((gain(best) / now - 1.0).abs() < 0.01, "{best:?}");
    }
}

/// Each change is an ordinary run: `run` with its values gives the same id, and `what-if` the
/// same gain.
#[test]
fn a_change_is_the_run_that_run_makes_with_it() {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let registry = taktsim_components::standard().unwrap();
    let path = reference("shared_equipment");
    let seeds = [1, 2, 3];
    let id = base(&store, ModelSource::Path(&path), &seeds);
    let answer = ask(&store, &id, &Ask::default()).unwrap().result;
    assert!(answer.changes.len() > 10);
    let fresh = TempDir::new();
    let other = Store::open(fresh.path()).unwrap();
    for change in answer.changes.iter().step_by(4) {
        let sets: Vec<String> = change
            .values
            .iter()
            .map(|v| format!("{}={}", v.path, v.to))
            .collect();
        let overrides = parse_overrides(&sets).unwrap();
        let request = RunRequest {
            seeds: &seeds,
            overrides: &overrides,
            no_traces: true,
            ..RunRequest::new()
        };
        let own = run(&registry, ModelSource::Path(&path), &request, &other).unwrap();
        assert_eq!(own.result.experiment_id.map(|id| id.to_string()), change.id);

        let with: StoredId = change.id.as_ref().unwrap().parse().unwrap();
        let request = WhatIfRequest {
            base: &id,
            other: Some(&with),
            metrics: &parse_what_if_args::<_, &str>(&["throughput(sink)"], &[])
                .unwrap()
                .0,
            targets: &[],
        };
        let what_if = what_if(&registry, &store, &request).unwrap().result;
        let difference = &what_if.values[0].difference;
        let gain = change.gain.as_ref().unwrap();
        assert_eq!(
            (difference.value, &difference.accuracy),
            (gain.value, &gain.accuracy)
        );
    }
}

/// Two stations alike cannot be told apart, and the answer names both and not a third.
#[test]
fn what_cannot_be_told_apart_is_said() {
    let answer = first_of(ALIKE, &(1..=20).collect::<Vec<_>>());
    assert_eq!(answer.answer, "several");
    let leading: Vec<String> = answer
        .changes
        .iter()
        .filter(|change| change.standing == "leading")
        .map(name)
        .collect();
    assert_eq!(leading.len(), 2, "{leading:?}");
    assert!(leading.iter().all(|n| !n.starts_with("quick")));
    // Three gains, and the best of the three with the two others.
    assert_eq!(answer.error_rate.judged, 5);
    assert_eq!(answer.error_rate.per_difference, Some(0.05 / 5.0));
}

/// No entry contradicts another: the leading ones are behind none, the others name who is
/// better, and `behind` points at entries as they stand in the list.
#[test]
fn the_order_agrees_with_every_verdict() {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let path = reference("worked_by_hand");
    let id = base(&store, ModelSource::Path(&path), &[1, 2, 3, 4, 5, 6]);
    for metric in [
        "throughput(sink)",
        "lead_time(sink)",
        "wip()",
        "scrapped(look)",
    ] {
        let asked = Ask {
            metric: Some(metric),
            ..Ask::default()
        };
        let answer = ask(&store, &id, &asked).unwrap().result;
        let sign = if answer.better == "higher" { 1.0 } else { -1.0 };
        for (at, change) in answer.changes.iter().enumerate() {
            assert_eq!(change.standing == "leading", change.behind.is_empty());
            for better in &change.behind {
                let better = usize::try_from(*better).unwrap();
                assert_ne!(better, at);
                // The runs have the same seeds, so the gains say the same.
                assert!(sign * (gain(&answer.changes[better]) - gain(change)) > 0.0);
            }
            let good = sign * gain(change);
            match verdict(change) {
                "better" => assert!(good > 0.0),
                "worse" => assert!(good < 0.0),
                "no_significant_difference" | "not_judged" => {}
                other => panic!("{other}"),
            }
        }
        let first = sign * gain(&answer.changes[0]);
        let most = answer.changes.iter().map(|c| sign * gain(c));
        assert!(
            (most.fold(f64::MIN, f64::max) - first).abs() < 1e-12,
            "{metric}"
        );
        assert_eq!(
            decode_str::<ExplainDocument>(&answer.to_text(), Format::Json).unwrap(),
            answer
        );
    }
}

fn reference(model: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.join("../../benchmarks/models")
        .join(format!("{model}.yaml"))
}

/// What `explain` says of a reference model with ten seeds: the answer and the first change.
fn of_reference(model: &str, metric: Option<&str>) -> (String, String) {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let seeds: Vec<u64> = (1..=10).collect();
    let id = base(&store, ModelSource::Path(&reference(model)), &seeds);
    let asked = Ask {
        metric,
        ..Ask::default()
    };
    let answer = ask(&store, &id, &asked).unwrap().result;
    (answer.answer, name(&answer.changes[0]))
}

fn check_references(expected: &[(&str, Option<&str>, &str, &str)]) {
    for (model, metric, answer, first) in expected {
        let said = of_reference(model, *metric);
        assert_eq!(
            (said.0.as_str(), said.1.as_str()),
            (*answer, *first),
            "{model}"
        );
    }
}

/// What to change first in the reference models (roadmap, M38). Every change is tried here, so
/// the first is the one that brings most: a station, a piece of equipment, the takt.
#[test]
fn the_reference_models_of_stops_people_and_equipment() {
    check_references(&[
        ("kinds_of_stop", None, "one", "cut cycle_time"),
        ("paced_line", None, "one", "final takt"),
        ("shared_equipment", None, "one", "gripper count"),
        ("shared_people", None, "one", "cut cycle_time"),
        ("worked_by_hand", None, "one", "mill cycle_time"),
    ]);
}

/// Where a line has less work than it could do, more of it brings most.
#[test]
fn the_other_reference_models() {
    check_references(&[
        ("brick_line_calendar", None, "one", "extruder cycle_time"),
        ("chain", None, "one", "source interarrival"),
        ("chain_failures", None, "one", "weld cycle_time"),
        ("line_c", None, "one", "weld cycle_time"),
        ("mm1", None, "one", "source interarrival"),
        ("mm1", Some("lead_time(sink)"), "one", "server cycle_time"),
        ("order_week", None, "none", "check scrap_rate"),
        ("three_level_assembly", None, "several", "marry cycle_time"),
        ("two_shifts_with_breaks", None, "one", "source interarrival"),
    ]);
}

/// One run of a model that draws random numbers says nothing for sure.
#[test]
fn one_run_judges_nothing() {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let id = base(&store, source(ALIKE), &[7]);
    let response = ask(&store, &id, &Ask::default()).unwrap();
    assert_eq!(response.result.answer, "not_judged");
    assert!(
        response
            .result
            .changes
            .iter()
            .all(|c| c.standing == "not_judged")
    );
    assert_eq!(response.warnings[0].type_name, "explain.not_judged");
    assert_eq!(response.ended, Ended::Complete);
}

/// Where the run shows that nothing is lost, nothing is tried; the changes with the largest
/// share of time go first, and what is left out is said.
#[test]
fn what_is_not_tried_is_said() {
    let model = EXACT
        .replace(
            "{id: weld",
            "{id: rack, type: Buffer, capacity: 2000 parts}, {id: weld",
        )
        .replace("cut, weld", "cut, rack, weld")
        .replace(
            "cycle_time: 50s",
            "cycle_time: 50s, setup: {per_variant: 5min}",
        );
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let id = base(&store, source(&model), &[]);
    let asked = Ask {
        most: 1,
        ..Ask::default()
    };
    let answer = ask(&store, &id, &asked).unwrap().result;
    // No changeover ever came, and the rack was never full.
    assert_eq!(
        not_tried(&answer, "no_time_lost"),
        ["cut setup", "rack capacity"]
    );
    assert_eq!(answer.changes.len(), 1);
    assert_eq!(not_tried(&answer, "budget").len(), 1);
    assert!(answer.complete);
}

/// A change that the model does not allow is left out, not an error.
#[test]
fn a_change_that_is_not_allowed_is_left_out() {
    let model = EXACT.replace("cycle_time: 60s", "cycle_time: 60s, capacity: 65535 parts");
    let answer = first_of(&model, &[]);
    assert_eq!(not_tried(&answer, "not_allowed"), ["weld capacity"]);
}

/// What was asked for has to be one number of which one way is better.
#[test]
fn a_metric_that_cannot_get_better_is_refused() {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let id = base(&store, source(EXACT), &[]);
    let refused = |metric| {
        let asked = Ask {
            metric: Some(metric),
            ..Ask::default()
        };
        ask(&store, &id, &asked).unwrap_err()
    };
    for (metric, name) in [
        ("throughput(weld)", "what_if.unknown_metric"),
        ("state_shares(weld)", "explain.metric_rows"),
        ("state_shares(weld)[state=busy]", "explain.no_direction"),
        ("utilization(weld)", "explain.no_direction"),
        ("created(source)", "explain.no_direction"),
    ] {
        assert_eq!(error(&refused(metric)), (name, "--metric"), "{metric}");
    }

    let two = EXACT
        .replace("{id: sink, type: Sink}", "{id: sink, type: Sink}, {id: other, type: Sink}, {id: check, type: Inspection, inspection_time: 1s, scrap_rate: 0%, rework_rate: 0%, rework_to: weld}")
        .replace("[[source, cut, weld, sink]]", "[[source, cut, weld], {from: weld, split: {sink: 50%, other: 50%}}]")
        .replace(", {id: check, type: Inspection, inspection_time: 1s, scrap_rate: 0%, rework_rate: 0%, rework_to: weld}", "");
    let id = base(&store, source(&two), &[1, 2]);
    let failure = ask(&store, &id, &Ask::default()).unwrap_err();
    assert_eq!(error(&failure), ("explain.which_metric", "--metric"));
    let example = failure.diagnostics[0].example.clone().unwrap();
    let asked = Ask {
        metric: Some(&example),
        ..Ask::default()
    };
    assert!(ask(&store, &id, &asked).is_ok());

    let unknown: StoredId = format!("exp-{}", "0".repeat(64)).parse().unwrap();
    let failure = ask(&store, &unknown, &Ask::default()).unwrap_err();
    assert_eq!(error(&failure), ("store.unknown_id", "<id>"));
}

/// A signal ends it with what was tried so far.
#[test]
fn it_ends_early_with_what_it_has() {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let id = base(&store, source(ALIKE), &[1, 2, 3]);
    let cancel = AtomicBool::new(true);
    let run = RunRequest {
        cancel: Some(&cancel),
        ..Ask::default().run
    };
    let response = ask(
        &store,
        &id,
        &Ask {
            run,
            ..Ask::default()
        },
    )
    .unwrap();
    assert_eq!(response.ended, Ended::Cancelled);
    let answer = response.result;
    assert_eq!(
        (answer.complete, answer.stop_reason.as_str()),
        (false, "cancelled")
    );
    assert_eq!(
        (answer.changes.len(), not_tried(&answer, "budget").len()),
        (0, 3)
    );
    assert_eq!(answer.answer, "none");
}

/// A line that stands still for good with a change has no use for it; the others go on.
#[test]
fn a_change_whose_run_fails_comes_last() {
    let model = "format: \"1.0\"\nmodel: {name: box}\n\
        experiment: {type: terminating, horizon: 8h}\n\
        materials: [{id: body, unit: parts}, {id: lid, unit: parts}]\n\
        products: [{id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 1 parts}]}]\n\
        components: [{id: in-body, type: Source, material: body}, \
        {id: in-lid, type: Source, material: lid, interarrival: 10min}, \
        {id: fixtures, type: Equipment, count: 4}, \
        {id: fix-body, type: Machine, cycle_time: 1min, attaches: fixtures}, \
        {id: fix-lid, type: Machine, cycle_time: 1min, attaches: fixtures}, \
        {id: bodies, type: Buffer, capacity: 1 parts}, \
        {id: join, type: Assembly, cycle_time: 1min, produces: box}, \
        {id: clear, type: Machine, cycle_time: 1min, releases: fixtures}, {id: sink, type: Sink}]\n\
        flow: [[in-body, fix-body, bodies, join], [in-lid, fix-lid, join], [join, clear, sink]]\n";
    let answer = first_of(model, &[]);
    let last = answer.changes.last().unwrap();
    assert_eq!(name(last), "bodies capacity");
    assert_eq!(last.failed.as_ref().unwrap().error, "run.standstill");
    assert_eq!(
        (last.standing.as_str(), last.gain.is_none()),
        ("failed", true)
    );
    assert_eq!(name(&answer.changes[0]), "in-lid interarrival");
}

/// Under a precision target each change has a sequence of its own from the same first seed.
#[test]
fn a_run_to_a_precision_is_explained_too() {
    let model = ALIKE.replace(
        "horizon: 8h}",
        "horizon: 8h, precision: {\"throughput(sink)\": 3%}}",
    );
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let registry = taktsim_components::standard().unwrap();
    let budget = Budget {
        max_runs: NonZeroU32::new(200),
        max_seconds: NonZeroU64::new(600),
    };
    let request = RunRequest {
        seeds: &[1],
        budget,
        no_traces: true,
        ..RunRequest::new()
    };
    let done = run(&registry, source(&model), &request, &store)
        .unwrap()
        .result;
    let id = StoredId::Experiment(done.experiment_id.unwrap());
    let failure = ask(&store, &id, &Ask::default()).unwrap_err();
    assert_eq!(error(&failure), ("run.no_budget", "--max-seconds"));
    let run = RunRequest {
        budget: Budget {
            max_runs: None,
            ..budget
        },
        ..Ask::default().run
    };
    let answer = ask(
        &store,
        &id,
        &Ask {
            run,
            ..Ask::default()
        },
    )
    .unwrap()
    .result;
    let gain = answer.changes[0].gain.as_ref().unwrap();
    assert_eq!(
        (gain.claim.as_str(), gain.claim_reason.as_deref()),
        ("nominal", Some("sequential_stopping"))
    );
}

/// Whoever waits hears of each change.
#[test]
fn each_change_is_a_line_of_progress() {
    let dir = TempDir::new();
    let store = Store::open(dir.path()).unwrap();
    let registry = taktsim_components::standard().unwrap();
    let id = base(&store, source(EXACT), &[]);
    let said = RefCell::new(Vec::new());
    let request = ExplainRequest {
        base: &id,
        metric: None,
        max_changes: None,
        run: RunRequest::new(),
    };
    let say = |line: &taktsim_run::Diagnostic| {
        said.borrow_mut()
            .push((line.type_name.clone(), line.message.clone()));
    };
    explain(&registry, &request, &store, &say).unwrap();
    let said = said.into_inner();
    assert_eq!(said.len(), 2);
    assert_eq!(
        said[1],
        (
            "explain.change".to_owned(),
            "cut cycle_time: 1 run (2 of 2)".to_owned()
        )
    );
}
