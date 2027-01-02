//! `what-if` (ADR-0038) and `--set` in the run layer: pairing by seed, targets,
//! changes, the stored results it refuses, determinism, nothing written, and run ids
//! that `--set` leaves as they were.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use proptest::prelude::*;
use support::TempDir;
use taktsim_model::{Format, Json, Loader, parse_overrides};
use taktsim_run::{
    Failure, FailureClass, ModelSource, RunId, RunIdInputs, RunRequest, Store, StoredId,
    ValueEntry, WhatIfDocument, WhatIfRequest, WhatIfResponse, parse_what_if_args, run,
    validate_with, what_if,
};
use taktsim_units::SimDuration;

/// A line that draws: exponential arrivals, a machine with a normal cycle, one hour.
const LINE: &str = "format: \"1.0\"\nmodel: {name: line, seed: 1}\n\
    experiment: {type: terminating, horizon: 1h}\n\
    components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, \
    {id: buffer, type: Buffer, capacity: 2 parts}, \
    {id: weld, type: Machine, cycle_time: {dist: normal, mean: 50s, sd: 10s}}, {id: sink, type: Sink}]\n\
    flow: [[source, buffer, weld, sink]]\n";

/// The same line drawing nothing.
const EXACT: &str = "format: \"1.0\"\nmodel: {name: line}\n\
    experiment: {type: terminating, horizon: 1h}\n\
    components: [{id: source, type: Source, interarrival: 1min}, \
    {id: buffer, type: Buffer, capacity: 2 parts}, \
    {id: weld, type: Machine, cycle_time: 50s}, {id: sink, type: Sink}]\n\
    flow: [[source, buffer, weld, sink]]\n";

/// Runs `model` with these seeds and overrides into `store`: the experiment's id, or
/// the run's for one seed or none.
#[allow(clippy::unwrap_used)] // Test helper.
fn stored_with(store: &Store, model: &str, seeds: &[u64], sets: &[&str]) -> StoredId {
    let registry = taktsim_components::standard().unwrap();
    let overrides = parse_overrides(sets).unwrap();
    let request = RunRequest {
        seeds,
        overrides: &overrides,
        ..RunRequest::new()
    };
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &request,
        store,
    )
    .unwrap();
    // One run is stored as a run (ADR-0033): its id is the run's.
    match (response.result.runs.len(), response.result.experiment_id) {
        (2.., Some(id)) => StoredId::Experiment(id),
        _ => StoredId::Run(response.result.runs[0].run_id.clone().unwrap()),
    }
}

fn stored(store: &Store, model: &str, seeds: &[u64]) -> StoredId {
    stored_with(store, model, seeds, &[])
}

#[allow(clippy::unwrap_used)] // Test helper.
fn ask(
    store: &Store,
    base: &StoredId,
    other: Option<&StoredId>,
    metrics: &[&str],
    targets: &[&str],
) -> Result<WhatIfResponse, Failure> {
    let registry = taktsim_components::standard().unwrap();
    let (metrics, targets) = parse_what_if_args(metrics, targets).unwrap();
    what_if(
        &registry,
        store,
        &WhatIfRequest {
            base,
            other,
            metrics: &metrics,
            targets: &targets,
        },
    )
}

#[allow(clippy::unwrap_used)] // Test helper.
fn compared(store: &Store, base: &StoredId, other: &StoredId, metrics: &[&str]) -> WhatIfDocument {
    ask(store, base, Some(other), metrics, &[]).unwrap().result
}

#[allow(clippy::unwrap_used)] // Test helper.
fn value<'d>(document: &'d WhatIfDocument, metric: &str) -> &'d ValueEntry {
    document
        .values
        .iter()
        .find(|v| v.metric == metric && v.labels.0.is_empty())
        .unwrap()
}

fn seeds(range: std::ops::RangeInclusive<u64>) -> Vec<u64> {
    range.collect()
}

#[test]
fn equal_seed_lists_pair_over_all_of_them() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=5));
    let other = stored_with(
        &store,
        LINE,
        &seeds(1..=5),
        &["components.buffer.capacity=8 parts"],
    );
    let document = compared(&store, &base, &other, &["throughput(sink)"]);
    let pairing = document.pairing.as_ref().unwrap();
    assert!(pairing.paired);
    assert_eq!(pairing.seeds, seeds(1..=5));
    assert_eq!(
        (pairing.left_out.base.len(), pairing.left_out.other.len()),
        (0, 0)
    );
    let throughput = value(&document, "throughput(sink)");
    assert_eq!(throughput.difference.values.as_ref().unwrap().len(), 5);
    assert_eq!(throughput.difference.accuracy[0].kind, "paired");
    // The difference is the mean of the pairs' differences, other − base.
    let pairs: Vec<f64> = throughput
        .base
        .values
        .iter()
        .zip(&throughput.other.values)
        .map(|(b, o)| o.unwrap() - b.unwrap())
        .collect();
    let mean = pairs.iter().sum::<f64>() / 5.0;
    assert!((throughput.difference.value.unwrap() - mean).abs() < 1e-12);
}

#[test]
fn a_prefix_pairs_over_the_shorter_list_and_lists_the_rest() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=12));
    let other = stored_with(
        &store,
        LINE,
        &seeds(1..=15),
        &["components.buffer.capacity=8 parts"],
    );
    let document = compared(&store, &base, &other, &["throughput(sink)"]);
    let pairing = document.pairing.as_ref().unwrap();
    assert!(pairing.paired);
    assert_eq!(pairing.seeds, seeds(1..=12));
    assert_eq!(pairing.left_out.base, Vec::<u64>::new());
    assert_eq!(pairing.left_out.other, vec![13, 14, 15]);
    let throughput = value(&document, "throughput(sink)");
    assert_eq!(throughput.difference.values.as_ref().unwrap().len(), 12);
    assert_eq!(
        throughput.other.values.len(),
        15,
        "each side keeps its own values"
    );
}

#[test]
fn one_common_seed_is_left_out_of_both_and_the_rest_is_unpaired() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &[1, 2, 3]);
    let other = stored_with(
        &store,
        LINE,
        &[3, 4, 5],
        &["components.buffer.capacity=8 parts"],
    );
    let document = compared(&store, &base, &other, &["throughput(sink)"]);
    let pairing = document.pairing.as_ref().unwrap();
    assert!(!pairing.paired);
    assert_eq!(pairing.reason.as_deref(), Some("one_common_seed"));
    assert_eq!(pairing.left_out.base, vec![3]);
    assert_eq!(pairing.left_out.other, vec![3]);
    let throughput = value(&document, "throughput(sink)");
    assert_eq!(throughput.difference.accuracy[0].kind, "welch");
    assert_eq!(throughput.difference.values, None);
    // ȳ − x̄ over seeds 1, 2 and 4, 5.
    let mean = |v: &[Option<f64>]| f64::midpoint(v[0].unwrap(), v[1].unwrap());
    let expected = mean(&throughput.other.values[1..]) - mean(&throughput.base.values[..2]);
    assert!((throughput.difference.value.unwrap() - expected).abs() < 1e-12);
}

#[test]
fn no_common_seed_is_unpaired() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &[1, 2, 3]);
    let other = stored(&store, LINE, &[4, 5, 6]);
    let document = compared(&store, &base, &other, &["throughput(sink)"]);
    let pairing = document.pairing.as_ref().unwrap();
    assert!(!pairing.paired);
    assert_eq!(pairing.reason.as_deref(), Some("no_common_seeds"));
    assert_eq!(
        value(&document, "throughput(sink)").difference.accuracy[0].kind,
        "welch"
    );
    assert_eq!(document.changes.as_deref(), Some(&[][..]), "one model");
}

#[test]
fn a_side_that_draws_nothing_is_exact() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, EXACT, &[]);
    let other = stored(&store, LINE, &seeds(1..=5));
    let document = compared(&store, &base, &other, &["throughput(sink)"]);
    let pairing = document.pairing.as_ref().unwrap();
    assert_eq!(pairing.reason.as_deref(), Some("no_random_draws"));
    let throughput = value(&document, "throughput(sink)");
    assert_eq!(throughput.difference.accuracy[0].kind, "one_side_exact");
    assert_eq!(throughput.base.values.len(), 1);
    // Both exact: the difference is exact, and judged by its sign.
    let slower = stored_with(&store, EXACT, &[], &["components.weld.cycle_time=70s"]);
    let document = compared(&store, &base, &slower, &["throughput(sink)"]);
    let throughput = value(&document, "throughput(sink)");
    assert_eq!(throughput.difference.accuracy[0].kind, "none");
    assert_eq!(
        throughput.difference.accuracy[0]
            .reason
            .as_ref()
            .map(taktsim_run::NoIntervalReason::as_str),
        Some("no_random_draws")
    );
    assert_eq!(throughput.verdict, "lower");
    assert_eq!(document.error_rate.judged, 0);
}

/// A line that often delivers nothing in its half hour, so its lead time is often
/// undefined.
const RARE: &str = "format: \"1.0\"\nmodel: {name: rare, seed: 1}\n\
    experiment: {type: terminating, horizon: 30min}\n\
    components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 40min}}, \
    {id: weld, type: Machine, cycle_time: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
    flow: [[source, weld, sink]]\n";

#[test]
fn undefined_pairs_are_dropped_and_counted() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, RARE, &seeds(1..=20));
    let other = stored_with(
        &store,
        RARE,
        &seeds(1..=20),
        &["components.weld.cycle_time={dist: exponential, mean: 2min}"],
    );
    let document = compared(&store, &base, &other, &["lead_time(sink)[statistic=mean]"]);
    let lead = &document.values[0];
    let undefined = lead
        .base
        .values
        .iter()
        .zip(&lead.other.values)
        .filter(|(b, o)| b.is_none() || o.is_none())
        .count();
    assert!(
        undefined > 0 && undefined < 19,
        "the model leaves some undefined: {undefined}"
    );
    assert_eq!(
        lead.difference.values.as_ref().unwrap().len(),
        20 - undefined
    );
    let note = lead
        .difference
        .accuracy
        .iter()
        .find(|a| a.kind == "partly_undefined" && a.side.is_none())
        .unwrap();
    assert_eq!(note.undefined, Some(u32::try_from(undefined).unwrap()));
    assert_eq!(note.of, Some(20));
}

#[test]
fn targets_count_replications_that_reach_them() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=10));
    let response = ask(
        &store,
        &base,
        None,
        &[],
        &["delivered(sink) >= 55 parts", "delivered(sink) <= 55 parts"],
    )
    .unwrap();
    let document = &response.result;
    assert!(document.other.is_none() && document.changes.is_none() && document.values.is_empty());
    let delivered = document.targets[0].base.of;
    assert_eq!(delivered, 10);
    let at_least = &document.targets[0];
    let at_most = &document.targets[1];
    assert_eq!(at_least.operator, "at_least");
    assert_eq!(at_most.operator, "at_most");
    assert_eq!(at_least.value, 55.0);
    assert_eq!(at_least.unit, "items");
    // Equal to the target reaches both; so the two counts add up to at least 10.
    assert!(at_least.base.reached + at_most.base.reached >= 10);
    let interval = at_least.base.accuracy[0].interval.as_ref().unwrap();
    assert_eq!(
        at_least.base.accuracy[0].method.as_deref(),
        Some("clopper_pearson")
    );
    let share = at_least.base.value.unwrap();
    assert!(interval.lower <= share && share <= interval.upper);
}

#[test]
fn a_target_that_equals_the_value_is_reached() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, EXACT, &[]);
    let delivered = {
        let response = ask(&store, &base, None, &[], &["delivered(sink) >= 0 parts"]).unwrap();
        assert_eq!(response.result.targets[0].base.reached, 1);
        assert_eq!(response.result.targets[0].base.of, 1);
        let accuracy = &response.result.targets[0].base.accuracy[0];
        assert_eq!(accuracy.kind, "none");
        assert_eq!(
            accuracy
                .reason
                .as_ref()
                .map(taktsim_run::NoIntervalReason::as_str),
            Some("no_random_draws")
        );
        // An exact model's one value: the hour delivers this many.
        exact_delivered(&store, &base)
    };
    let reach = |text: &str| {
        ask(&store, &base, None, &[], &[text])
            .unwrap()
            .result
            .targets[0]
            .base
            .reached
    };
    assert_eq!(reach(&format!("delivered(sink) >= {delivered} parts")), 1);
    assert_eq!(reach(&format!("delivered(sink) <= {delivered} parts")), 1);
    assert_eq!(
        reach(&format!("delivered(sink) >= {} parts", delivered + 1)),
        0
    );
    assert_eq!(
        reach(&format!("delivered(sink) <= {} parts", delivered - 1)),
        0
    );
}

#[allow(clippy::unwrap_used)] // Test helper.
fn exact_delivered(store: &Store, id: &StoredId) -> u64 {
    let text = taktsim_run::show_stored(store, id).unwrap();
    let json = taktsim_model::parse(&text.text, Format::Json)
        .unwrap()
        .to_json();
    let metrics = json["metrics"].as_array().unwrap();
    let delivered = metrics
        .iter()
        .find(|m| m["name"] == "delivered(sink)")
        .unwrap();
    let x = delivered["values"][0]["value"].as_f64().unwrap();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A small count.
    let n = x as u64;
    n
}

#[test]
fn an_undefined_replication_is_left_out_of_a_target() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, RARE, &seeds(1..=20));
    let document = ask(
        &store,
        &base,
        None,
        &[],
        &["lead_time(sink)[statistic=mean] <= 10h"],
    )
    .unwrap()
    .result;
    let side = &document.targets[0].base;
    assert!(side.undefined > 0);
    assert_eq!(side.of + side.undefined, 20);
    assert_eq!(
        side.reached, side.of,
        "every defined lead time is below 10 h"
    );
}

#[test]
fn targets_in_other_dimensions_are_converted_or_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=3));
    let document = ask(
        &store,
        &base,
        None,
        &[],
        &[
            "throughput(sink) >= 54 parts/h",
            "utilization(weld) <= 90%",
            "lead_time(sink)[statistic=mean] <= 2min",
        ],
    )
    .unwrap()
    .result;
    assert!((document.targets[0].value - 0.015).abs() < 1e-15);
    assert!((document.targets[1].value - 0.9).abs() < 1e-15);
    assert_eq!(document.targets[2].value, 120.0);
    let failure = ask(&store, &base, None, &[], &["throughput(sink) >= 4s"]).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "what_if.target_unit");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--target[0]"));
    let failure = ask(&store, &base, None, &[], &["state_shares(weld) <= 10%"]).unwrap_err();
    assert_eq!(failure.diagnostics.len(), 1);
    assert_eq!(failure.diagnostics[0].type_name, "what_if.target_rows");
}

#[test]
fn selectors_name_rows_or_are_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=3));
    let other = stored_with(
        &store,
        LINE,
        &seeds(1..=3),
        &["components.buffer.capacity=8 parts"],
    );
    let document = compared(&store, &base, &other, &["state_shares(weld)[state=busy]"]);
    assert_eq!(document.values.len(), 1);
    let document = compared(&store, &base, &other, &["state_shares(weld)"]);
    assert_eq!(document.values.len(), 6);
    let failure = ask(&store, &base, Some(&other), &["throughput(snk)"], &[]).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "what_if.unknown_metric");
    assert_eq!(
        failure.diagnostics[0].example.as_deref(),
        Some("throughput(sink)")
    );
    // A part of a name is enough, and "did you mean" is only said of a close one.
    let hint = |selector: &str| {
        let failure = ask(&store, &base, Some(&other), &[selector], &[]).unwrap_err();
        let line = &failure.diagnostics[0];
        let example = line.example.clone().unwrap();
        (
            line.message.contains(&format!("did you mean `{example}`?")),
            example,
        )
    };
    for (asked, meant) in [
        ("throughput", "throughput(sink)"),
        ("tput(sink)", "throughput(sink)"),
        ("output(sink)", "throughput(sink)"),
        ("lead_time", "lead_time(sink)"),
        ("lead(sink)", "lead_time(sink)"),
        ("delivered", "delivered(sink)"),
        ("wip", "wip()"),
        (
            "state_shares(weld)[state=block]",
            "state_shares(weld)[state=blocked]",
        ),
        (
            "state_shares(weld)[state=star]",
            "state_shares(weld)[state=starved]",
        ),
    ] {
        assert_eq!(hint(asked), (true, meant.to_owned()), "{asked}");
    }
    assert!(!hint("cost").0);
    assert!(!hint("state_shares(weld)[state=x]").0);
    let failure = ask(
        &store,
        &base,
        Some(&other),
        &["state_shares(weld)[state=stup]"],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        failure.diagnostics[0].example.as_deref(),
        Some("state_shares(weld)[state=setup]")
    );
    let failure = ask(&store, &base, None, &[], &[]).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "args.nothing_asked");
    let failure = ask(
        &store,
        &base,
        None,
        &["throughput(sink)"],
        &["delivered(sink) >= 1 parts"],
    )
    .unwrap_err();
    assert_eq!(
        failure.diagnostics[0].type_name,
        "args.metric_without_other"
    );
}

#[test]
fn without_metric_every_target_row_in_both_is_judged_and_the_rest_listed() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=3));
    let other = stored_with(
        &store,
        LINE,
        &seeds(1..=3),
        &["components.buffer.capacity=8 parts"],
    );
    let document = compared(&store, &base, &other, &[]);
    let names: Vec<&str> = document.values.iter().map(|v| v.metric.as_str()).collect();
    assert!(names.contains(&"throughput(sink)"));
    assert!(names.contains(&"lead_time(sink)"));
    assert!(
        !names.contains(&"created(source)"),
        "a counter is no target row"
    );
    assert!(
        document
            .values
            .iter()
            .filter(|v| v.metric == "lead_time(sink)")
            .all(|v| v.labels.0.get("statistic").map(String::as_str) == Some("mean"))
    );
    assert_eq!(document.not_compared, []);
    let k = document.error_rate.judged;
    assert_eq!(
        k,
        u32::try_from(
            document
                .values
                .iter()
                .filter(|v| v.verdict_interval.is_some())
                .count()
        )
        .unwrap()
    );
    for v in &document.values {
        if let Some(interval) = &v.verdict_interval {
            assert!((interval.level - (1.0 - 0.05 / f64::from(k))).abs() < 1e-12);
        }
    }
    // A component in one model only: its rows are not compared, and its id shares no
    // stream.
    let renamed = stored(&store, &LINE.replace("weld", "press"), &seeds(1..=3));
    let document = compared(&store, &base, &renamed, &[]);
    assert!(
        document
            .not_compared
            .iter()
            .any(|n| n.metric == "utilization(weld)" && n.reason == "only_in_base")
    );
    assert!(
        document
            .not_compared
            .iter()
            .any(|n| n.metric == "utilization(press)" && n.reason == "only_in_other")
    );
    assert_eq!(
        document.streams.not_shared,
        vec!["press".to_owned(), "weld".to_owned()]
    );
}

#[test]
fn changes_list_every_difference_of_the_two_models() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=3));
    let other = stored_with(
        &store,
        LINE,
        &seeds(1..=3),
        &[
            "components.buffer.capacity=8 parts",
            "components.weld.cycle_time.sd=5s",
        ],
    );
    let changes = compared(&store, &base, &other, &["throughput(sink)"])
        .changes
        .unwrap();
    let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "components.buffer.capacity",
            "components.weld.cycle_time.sd"
        ]
    );
    assert_eq!(changes[0].base, Some(Json::from("2 parts")));
    assert_eq!(changes[0].other, Some(Json::from("8 parts")));
    let renamed = stored(&store, &LINE.replace("weld", "press"), &seeds(1..=3));
    let changes = compared(&store, &base, &renamed, &["throughput(sink)"])
        .changes
        .unwrap();
    let paths: Vec<(&str, Option<&str>)> = changes
        .iter()
        .map(|c| (c.path.as_str(), c.only_in.as_deref()))
        .collect();
    assert!(paths.contains(&("components.press", Some("other"))));
    assert!(paths.contains(&("components.weld", Some("base"))));
    assert!(paths.contains(&("flow", None)));
}

#[test]
fn the_same_inputs_give_the_same_bytes_and_a_what_if_writes_nothing() {
    let mut texts = Vec::new();
    for _ in 0..2 {
        let dir = TempDir::new();
        let store = dir.store();
        let base = stored(&store, LINE, &seeds(1..=4));
        let other = stored_with(
            &store,
            LINE,
            &seeds(1..=4),
            &["components.buffer.capacity=8 parts"],
        );
        let before = files(dir.path());
        let response = ask(
            &store,
            &base,
            Some(&other),
            &[],
            &["delivered(sink) >= 55 parts"],
        )
        .unwrap();
        assert_eq!(files(dir.path()), before, "what-if wrote nothing");
        texts.push(response.text);
    }
    assert_eq!(texts[0], texts[1]);
}

/// Every file below `dir` with its bytes.
#[allow(clippy::unwrap_used)] // Test helper.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(path.display().to_string(), std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

/// The value of `key` in an object, to change.
fn field<'j>(json: &'j mut Json, key: &str) -> Option<&'j mut Json> {
    match json {
        Json::Object(map) => map.get_mut(key),
        Json::Null
        | Json::Bool(_)
        | Json::Integer(_)
        | Json::Float(_)
        | Json::String(_)
        | Json::Array(_) => None,
    }
}

/// The stored document of `id`.
fn document_path(dir: &TempDir, id: &StoredId) -> PathBuf {
    let root = dir.path().join("store");
    match id {
        StoredId::Run(id) => root.join("runs").join(id.as_str()).join("result.json"),
        StoredId::Experiment(id) => root
            .join("experiments")
            .join(id.as_str())
            .join("result.json"),
    }
}

/// A what-if of two experiments after `edit` of the other's stored document.
#[allow(clippy::unwrap_used)] // Test helper.
fn refused(seeds_of: &[u64], edit: impl Fn(&str) -> String) -> Failure {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, seeds_of);
    let other = stored_with(
        &store,
        LINE,
        seeds_of,
        &["components.buffer.capacity=8 parts"],
    );
    let path = document_path(&dir, &other);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, edit(&text)).unwrap();
    ask(&store, &base, Some(&other), &["throughput(sink)"], &[]).unwrap_err()
}

#[test]
fn a_result_without_provenance_is_refused_at_its_argument() {
    let failure = refused(&[], |text| {
        let mut json = taktsim_model::parse(text, Format::Json).unwrap().to_json();
        if let Json::Object(map) = &mut json {
            map.remove("provenance");
        }
        json.to_pretty()
    });
    assert_eq!(failure.class, FailureClass::Invalid);
    assert_eq!(failure.diagnostics[0].type_name, "what_if.provenance");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("<OTHER>"));
}

#[test]
fn a_stored_result_that_is_not_its_run_exits_2() {
    let failure = refused(&[], |text| {
        let at = text.find("\"model_hash\": \"").unwrap() + "\"model_hash\": \"".len();
        let digit = if &text[at..=at] == "0" { "1" } else { "0" };
        format!("{}{digit}{}", &text[..at], &text[at + 1..])
    });
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
}

#[test]
fn an_experiment_without_replication_values_is_refused_with_the_fix() {
    let failure = refused(&seeds(1..=3), |text| {
        let mut json = taktsim_model::parse(text, Format::Json).unwrap().to_json();
        if let Some(Json::Array(metrics)) = field(&mut json, "metrics") {
            for metric in metrics {
                if let Some(Json::Array(values)) = field(metric, "values") {
                    for value in values {
                        if let Json::Object(map) = value {
                            map.remove("per_replication");
                        }
                    }
                }
            }
        }
        json.to_pretty()
    });
    assert_eq!(
        failure.diagnostics[0].type_name,
        "what_if.no_replication_values"
    );
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("<OTHER>"));
    let message = &failure.diagnostics[0].message;
    assert!(message.contains("run the same command again"), "{message}");
    // Issue #172: in plain words, without the record's number.
    assert!(!message.contains("ADR-"), "{message}");
}

#[test]
fn an_unknown_id_is_refused_at_its_argument() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &seeds(1..=2));
    let unknown: StoredId = format!("exp-{}", "a".repeat(64)).parse().unwrap();
    let failure = ask(&store, &base, Some(&unknown), &[], &[]).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "store.unknown_id");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("<OTHER>"));
}

#[test]
fn a_value_not_judged_warns() {
    let dir = TempDir::new();
    let store = dir.store();
    let base = stored(&store, LINE, &[1]);
    let other = stored_with(&store, LINE, &[1], &["components.buffer.capacity=8 parts"]);
    let response = ask(&store, &base, Some(&other), &["throughput(sink)"], &[]).unwrap();
    assert_eq!(response.result.values[0].verdict, "not_judged");
    assert_eq!(response.warnings.len(), 1);
    assert_eq!(response.warnings[0].type_name, "what_if.not_judged");
    assert!(
        response.warnings[0]
            .message
            .contains("run both with the same --seed list of at least 2 seeds")
    );
}

/// The M/M/3 reference model, steady state with MSER-5 on its pilot.
#[allow(clippy::unwrap_used)] // Test helper.
fn mm3() -> String {
    std::fs::read_to_string(reference("mm3_rho50")).unwrap()
}

/// The service design of B11's mm3 case: a faster server, the same arrivals.
const FASTER: &str = "components.server.cycle_time={dist: exponential, mean: 12s}";

/// A steady-state experiment of `model` stored with `seeds` and `sets`, without its
/// traces when `no_traces`: its id and the warm-up it cut.
#[allow(clippy::unwrap_used)] // Test helper.
fn stored_steady(
    store: &Store,
    model: &str,
    seeds: &[u64],
    sets: &[&str],
    no_traces: bool,
) -> (StoredId, String) {
    let registry = taktsim_components::standard().unwrap();
    let overrides = parse_overrides(sets).unwrap();
    let request = RunRequest {
        seeds,
        overrides: &overrides,
        no_traces,
        ..RunRequest::new()
    };
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &request,
        store,
    )
    .unwrap();
    let warm_up = response.result.warm_up.as_ref().unwrap().length.to_string();
    (
        StoredId::Experiment(response.result.experiment_id.unwrap()),
        warm_up,
    )
}

/// `document`'s differences are those of `reference`, value for value.
fn same_differences(document: &WhatIfDocument, reference: &WhatIfDocument) {
    assert_eq!(document.values.len(), reference.values.len());
    for (got, want) in document.values.iter().zip(&reference.values) {
        assert_eq!(got.metric, want.metric);
        assert_eq!(
            got.difference.values, want.difference.values,
            "{}",
            got.metric
        );
        assert_eq!(got.verdict, want.verdict, "{}", got.metric);
    }
}

/// PR #120's fix (ADR-0038 §3 as amended): when two paired steady-state experiments cut
/// different warm-ups, every paired difference is over one window, from the later cut
/// (here past a tenth of the horizon): exactly the differences of the same two designs
/// run with that warm-up fixed. The side that cut earlier is folded again from its
/// traces, and the document says so.
#[test]
#[allow(clippy::unwrap_used)]
fn a_paired_what_if_uses_one_window() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = mm3();
    let tenth: SimDuration = "5min".parse().unwrap();
    // Found by trying lists of ten from 80,000,001 on: the first whose cuts differ with
    // the later one past a tenth of the horizon.
    let list = seeds(80_000_271..=80_000_280);
    let (base, base_cut) = stored_steady(&store, &model, &list, &[], false);
    let (other, faster_cut) = stored_steady(&store, &model, &list, &[FASTER], false);
    let (base_cut, faster_cut): (SimDuration, SimDuration) =
        (base_cut.parse().unwrap(), faster_cut.parse().unwrap());
    assert!(base_cut != faster_cut && base_cut.max(faster_cut) > tenth);
    let asked = ["throughput(sink)", "wip()", "utilization(server)"];
    let document = compared(&store, &base, &other, &asked);
    let window = document.pairing.as_ref().unwrap().window.clone().unwrap();
    assert_eq!(window.base_warm_up, base_cut);
    assert_eq!(window.other_warm_up, faster_cut);
    assert_eq!(window.floor, tenth);
    assert_eq!(window.from, base_cut.max(faster_cut));
    let earlier = if base_cut < faster_cut {
        "base"
    } else {
        "other"
    };
    assert_eq!(window.refolded, [earlier]);
    assert_eq!(window.not_applied, None);

    // The same designs and seeds with the later warm-up given: the same differences.
    let fixed = format!("experiment.warm_up={}", window.from);
    let (fixed_base, _) = stored_steady(&store, &model, &list, &[&fixed], false);
    let (fixed_other, _) = stored_steady(&store, &model, &list, &[FASTER, &fixed], false);
    let reference = compared(&store, &fixed_base, &fixed_other, &asked);
    assert_eq!(
        reference
            .pairing
            .as_ref()
            .unwrap()
            .window
            .as_ref()
            .unwrap()
            .refolded,
        Vec::<String>::new()
    );
    same_differences(&document, &reference);
    // Each side's own value stays as stored, over its own window.
    let stored_side = compared(&store, &base, &base, &asked);
    assert_eq!(
        value(&document, "throughput(sink)").base.value,
        value(&stored_side, "throughput(sink)").base.value
    );
}

/// The case behind B11's long-run finding (ADR-0038 §14): mm3 at 800 min, where MSER-5
/// cuts no warm-up on either pilot. Over a window from 0 a throughput difference keeps
/// the WIP the two designs fill up to; so both sides are folded again from a tenth of
/// the horizon, 80 min, exactly as the same designs run with that warm-up fixed.
#[test]
#[allow(clippy::unwrap_used)]
fn when_both_pilots_cut_nothing_the_pair_starts_at_a_tenth_of_the_horizon() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = mm3();
    let long = "experiment.horizon=800min";
    // The first list of three from 80,000,001 on, as the long block of B11 meets it in
    // most of mm3's experiments.
    let list = seeds(80_000_001..=80_000_003);
    let (base, base_cut) = stored_steady(&store, &model, &list, &[long], false);
    let (other, other_cut) = stored_steady(&store, &model, &list, &[long, FASTER], false);
    assert_eq!((base_cut.as_str(), other_cut.as_str()), ("0s", "0s"));
    let asked = ["throughput(sink)", "wip()"];
    let document = compared(&store, &base, &other, &asked);
    let window = document.pairing.as_ref().unwrap().window.clone().unwrap();
    assert_eq!(window.from.to_string(), "80min");
    assert_eq!(window.floor.to_string(), "80min");
    assert_eq!(window.refolded, ["base", "other"]);

    let fixed = "experiment.warm_up=80min";
    let (fixed_base, _) = stored_steady(&store, &model, &list, &[long, fixed], false);
    let (fixed_other, _) = stored_steady(&store, &model, &list, &[long, FASTER, fixed], false);
    same_differences(
        &document,
        &compared(&store, &fixed_base, &fixed_other, &asked),
    );
    // The stored values stay over each side's own window, from 0.
    let own = compared(&store, &base, &base, &asked);
    assert_eq!(
        value(&document, "throughput(sink)").other.value,
        value(
            &compared(&store, &other, &other, &asked),
            "throughput(sink)"
        )
        .base
        .value
    );
    assert_eq!(
        value(&document, "wip()").base.value,
        value(&own, "wip()").base.value
    );
}

/// Without the earlier side's traces the window cannot be applied: the differences
/// stay over the two windows, judged at a nominal level, with a warning that gives the
/// fix. Only a fixed warm-up can be run without traces (MSER-5 reads them), so both
/// sides fix theirs here.
#[test]
#[allow(clippy::unwrap_used)]
fn without_traces_the_window_is_not_applied_and_said() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = mm3();
    let list = seeds(1..=10);
    let (base, _) = stored_steady(&store, &model, &list, &["experiment.warm_up=1min"], true);
    let (other, _) = stored_steady(
        &store,
        &model,
        &list,
        &[FASTER, "experiment.warm_up=5min"],
        true,
    );
    let response = ask(&store, &base, Some(&other), &["throughput(sink)"], &[]).unwrap();
    let window = response.result.pairing.unwrap().window.unwrap();
    assert_eq!(window.not_applied.as_deref(), Some("traces_not_kept"));
    assert_eq!(window.refolded, Vec::<String>::new());
    assert_eq!(response.result.values[0].claim, "nominal");
    assert_eq!(
        response.result.values[0].claim_reason.as_deref(),
        Some("windows_differ")
    );
    let warning = &response.warnings[0];
    assert_eq!(warning.type_name, "what_if.windows_differ");
    assert!(
        warning
            .example
            .as_deref()
            .unwrap()
            .ends_with(&format!("--set experiment.warm_up={}", window.from))
    );
}

/// Issue #181, finding 14, on `what-if`: the side the warning names states a precision
/// target, so its example runs a seed list with the target taken away, as `run`
/// accepts on that model (ADR-0025 §4).
#[test]
#[allow(clippy::unwrap_used)]
fn the_window_example_takes_a_precision_target_away() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = mm3();
    let registry = taktsim_components::standard().unwrap();
    let overrides = parse_overrides(&[
        "experiment.warm_up=1min",
        "experiment.precision={\"throughput(sink)\": 50%}",
    ])
    .unwrap();
    let request = RunRequest {
        overrides: &overrides,
        no_traces: true,
        budget: taktsim_run::Budget {
            max_runs: std::num::NonZeroU32::new(10),
            max_seconds: std::num::NonZeroU64::new(600),
        },
        ..RunRequest::new()
    };
    let response = run(
        &registry,
        ModelSource::Text(&model, Format::Yaml),
        &request,
        &store,
    )
    .unwrap();
    let base = StoredId::Experiment(response.result.experiment_id.unwrap());
    let list = seeds(1..=10);
    let (other, _) = stored_steady(
        &store,
        &model,
        &list,
        &[FASTER, "experiment.warm_up=5min"],
        true,
    );
    let response = ask(&store, &base, Some(&other), &["throughput(sink)"], &[]).unwrap();
    let warning = &response.warnings[0];
    assert_eq!(warning.type_name, "what_if.windows_differ");
    assert_eq!(warning.path.as_deref(), Some("<BASE>"));
    let example = warning.example.as_deref().unwrap();
    assert!(
        example.starts_with("taktsim run <MODEL> --seed 1..20 --set experiment.precision={} --set experiment.warm_up="),
        "{example}"
    );
}

/// The second pass of PR #120's review: equal warm-ups without traces are one window,
/// only too early. They are said as such, `floor_not_applied`, never as windows that
/// differ.
#[test]
#[allow(clippy::unwrap_used)]
fn equal_warm_ups_without_traces_say_the_floor_was_not_applied() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = mm3();
    let list = seeds(1..=10);
    let two = "experiment.warm_up=2min";
    let (base, _) = stored_steady(&store, &model, &list, &[two], true);
    let (other, _) = stored_steady(&store, &model, &list, &[FASTER, two], true);
    let response = ask(&store, &base, Some(&other), &["throughput(sink)"], &[]).unwrap();
    let window = response.result.pairing.unwrap().window.unwrap();
    assert_eq!(window.not_applied.as_deref(), Some("traces_not_kept"));
    assert_eq!(
        (window.base_warm_up.to_string(), window.from.to_string()),
        ("2min".to_owned(), "5min".to_owned())
    );
    assert_eq!(response.result.values[0].claim, "nominal");
    assert_eq!(
        response.result.values[0].claim_reason.as_deref(),
        Some("floor_not_applied")
    );
    assert!(
        response
            .result
            .error_rate
            .assumes
            .iter()
            .any(|a| a.contains("could not be moved there")),
        "{:?}",
        response.result.error_rate.assumes
    );
    assert_eq!(response.warnings.len(), 1);
    let warning = &response.warnings[0];
    assert_eq!(warning.type_name, "what_if.floor_not_applied");
    assert!(warning.message.starts_with(
        "the pair's window could not start at a tenth of the horizon (5min) because a side kept no traces"
    ));
    assert!(!warning.message.contains("own windows"));
}

/// The version the pinned run ids were computed under (b4f897d).
const PINNED_VERSION: &str = "0.1.0";

/// The message format they were computed under; ADR-0061 §7 moved it on.
const PINNED_MESSAGES: &str = "taktsim-components/3";

/// The run id of `model` with `request`, as it was under [`PINNED_VERSION`]: the id
/// of the same inputs (formats, model hash, seed) with the engine's and the
/// package's version set to it, and the message format to [`PINNED_MESSAGES`]. A
/// release changes the version in every run id, and a new format the format, and nothing
/// else in them; the inputs that `--set` could change are all still compared. First checks that the run reports the id of its own inputs.
#[allow(clippy::unwrap_used)] // Test helper.
fn run_id(model: &Path, request: &RunRequest<'_>) -> String {
    let dir = TempDir::new();
    let registry = taktsim_components::standard().unwrap();
    let response = run(&registry, ModelSource::Path(model), request, &dir.store()).unwrap();
    let provenance = &response.result.provenance;
    let entry = &response.result.runs[0];
    let trace = entry.trace.as_ref().unwrap();
    let inputs = RunIdInputs {
        engine: &provenance.engine,
        engine_version: &provenance.engine_version,
        record_format: &trace.record_format,
        package: &provenance.package,
        package_version: &provenance.package_version,
        message_format: &trace.message_format,
        model_hash: provenance.model_hash,
        seed: entry.seed,
    };
    assert_eq!(entry.run_id.as_ref(), Some(&RunId::of(&inputs).unwrap()));
    let pinned = RunIdInputs {
        engine_version: PINNED_VERSION,
        package_version: PINNED_VERSION,
        message_format: PINNED_MESSAGES,
        ..inputs
    };
    RunId::of(&pinned).unwrap().as_str().to_owned()
}

fn reference(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("benchmarks")
        .join("models")
        .join(format!("{name}.yaml"))
}

/// The run ids of reference models, with and without `--horizon 2h`, computed by
/// `taktsim run` built from the commit before `--set` was added (b4f897d), at version
/// 0.1.0, and pinned here: `--set` changes no existing run id (ADR-0038 §7). The
/// test compares them under that version ([`run_id`]), so a release leaves them as
/// they are, as the golden traces fix their header's version.
const PINNED_RUN_IDS: [(&str, &str, &str); 7] = [
    (
        "chain",
        "taktsim-core-82be998126201cebf4f2ed811781c6e6e001c91fbdb7eb87bd764b7b17ed336f",
        "taktsim-core-a12fbd85a768ceeceba6a8b68892806fe779cc19d798b5fbc8f78a78b73445d7",
    ),
    (
        "chain_failures",
        "taktsim-core-acc54216c4167830106656742c31b225e167a1be41a3d7001e7d4223968b5308",
        "taktsim-core-86a4c500664b9e12627925da251991db531284c6a584eb510867198ea83ea4b8",
    ),
    (
        "fill_steady_state",
        "taktsim-core-8cd29b8727063f555024d88581de34013ef39e8efa77c7de99d74628b4456b72",
        "taktsim-core-4235e168293d0ff747ece97e5fa5f5d3434e7eceea83762047f81c702f3f720d",
    ),
    (
        "line_c",
        "taktsim-core-0c087e09655a05bddf08f8701cd03f88d4f1ba31ac7d15ebc68451ada2bdcde3",
        "taktsim-core-d36b995ec55fd5f16b0c1867b2b7414828d08049446db794a8d2d367f66e413e",
    ),
    (
        "mm1",
        "taktsim-core-854330f87af8ac06683b3269c792977588b8c24bdd6d5b6483f7e11a4c098ad6",
        "taktsim-core-a1e1167633812ebf688fc3d8dc1e9d32247194366d24ed3d2280569d12b07614",
    ),
    (
        "mm3_rho80",
        "taktsim-core-402aa8df31d9e2dded8bb5b1831246876b6f299c7793e8b2b7d10267000612a1",
        "taktsim-core-76ea5662740f2c9facb8d42c51920f1a02739be71f610b9de69f96d53489624c",
    ),
    (
        "tandem_rho50",
        "taktsim-core-8fa04a3613c737e796d786a706dc7f365ac11d84bff33fdd55db66b1bb9862ee",
        "taktsim-core-888eac0891cf336ec28cf3b25ebe8092d5001373ccbdf033c1700fd3d52c7aa5",
    ),
];

#[test]
fn existing_run_ids_do_not_change() {
    let two_hours = "2h".parse().unwrap();
    for (name, plain, with_horizon) in PINNED_RUN_IDS {
        let model = reference(name);
        assert_eq!(run_id(&model, &RunRequest::new()), plain, "{name}");
        let request = RunRequest {
            horizon: Some(two_hours),
            ..RunRequest::new()
        };
        assert_eq!(
            run_id(&model, &request),
            with_horizon,
            "{name} --horizon 2h"
        );
    }
}

#[test]
fn horizon_and_set_experiment_horizon_are_one_override() {
    let model = reference("mm1");
    let sets = parse_overrides(&["experiment.horizon=2h"]).unwrap();
    let by_set = RunRequest {
        overrides: &sets,
        ..RunRequest::new()
    };
    assert_eq!(run_id(&model, &by_set), PINNED_RUN_IDS[4].2);
    let both = RunRequest {
        overrides: &sets,
        horizon: Some("2h".parse().unwrap()),
        ..RunRequest::new()
    };
    let dir = TempDir::new();
    let registry = taktsim_components::standard().unwrap();
    let failure = run(&registry, ModelSource::Path(&model), &both, &dir.store()).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "set.overlap");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--set[0]"));
}

#[test]
fn validate_returns_the_new_version() {
    let registry = taktsim_components::standard().unwrap();
    let sets = parse_overrides(&["components.buffer.capacity=40 parts"]).unwrap();
    let report = validate_with(&registry, ModelSource::Text(LINE, Format::Yaml), &sets);
    assert!(report.valid);
    let model = report.model.unwrap();
    assert_eq!(model["components"][1]["capacity"], Json::from("40 parts"));
    let text = model.to_pretty();
    let back = taktsim_run::validate(&registry, ModelSource::Text(&text, Format::Json));
    assert_eq!(back.model_hash, report.model_hash);
    assert_eq!(back.system_hash, report.system_hash);
    assert_eq!(back.model, None, "no `model` without --set");
    let refused = validate_with(
        &registry,
        ModelSource::Text(LINE, Format::Yaml),
        &parse_overrides(&["components.buffer.capacity=-3 parts"]).unwrap(),
    );
    assert!(!refused.valid);
    assert_eq!(refused.model, None);
    assert_eq!(refused.errors[0].file.as_deref(), Some("--set[0]"));
    assert_eq!(
        refused.errors[0].path.as_deref(),
        Some("components[1].capacity")
    );
}

#[test]
fn the_same_change_by_set_and_by_file_reuses_one_run() {
    let dir = TempDir::new();
    let store = dir.store();
    let by_set = stored_with(&store, LINE, &[], &["components.buffer.capacity=8 parts"]);
    let by_file = stored(
        &store,
        &LINE.replace("capacity: 2 parts", "capacity: 8 parts"),
        &[],
    );
    assert_eq!(by_set, by_file);
}

/// The lowercase words that start with a letter and that YAML does not read as text:
/// the booleans of YAML 1.1 that the loader refuses as ambiguous, `true` and `false`,
/// and `null`. `name` in [`change`] leaves them out (issue #129).
const NOT_TEXT: [&str; 9] = ["y", "n", "yes", "no", "on", "off", "true", "false", "null"];

/// Issue #129: `--set model.name=n` is not the edit `name: "n"`, since a bare `n` is an
/// ambiguous YAML boolean, refused with its path; quoted, it is text, and gives the
/// model that the edit gives. The property test above drew `n` once; each word it now
/// leaves out is refused bare here, and equals the edit quoted.
#[test]
fn a_name_yaml_reads_as_no_text_is_refused_bare_and_equal_quoted() {
    let registry = taktsim_components::standard().unwrap();
    let loader = Loader::new(registry.catalog());
    let (name, _, _) = PINNED_RUN_IDS[0];
    let original = loader.load_file(&reference(name)).unwrap();
    for word in NOT_TEXT {
        let bare = format!("model.name={word}");
        let refused = parse_overrides(&[bare.as_str()])
            .map_err(|_| ())
            .and_then(|sets| {
                loader
                    .with_overrides(&sets)
                    .load_file(&reference(name))
                    .map_err(|_| ())
            });
        assert!(refused.is_err(), "{bare} is accepted");
        let quoted = format!("model.name=\"{word}\"");
        let sets = parse_overrides(&[quoted.as_str()]).unwrap();
        let by_set = loader
            .with_overrides(&sets)
            .load_file(&reference(name))
            .unwrap();
        let mut edited = original.normalized_json();
        edit(
            &mut edited,
            Place::Section("model", "name"),
            Json::from(word),
        )
        .unwrap();
        let by_file = loader.load_str(&edited.to_pretty(), Format::Json).unwrap();
        assert_eq!(
            by_set.canonical_json(),
            by_file.canonical_json(),
            "{quoted}"
        );
        assert_eq!(by_set.hash(), by_file.hash(), "{quoted}");
    }
}

/// Where a change goes: a key of a component (the Source for `interarrival`, the
/// first Buffer for `capacity`), or a key of `model` or `experiment`.
#[derive(Debug, Clone, Copy)]
enum Place {
    Component(&'static str),
    Section(&'static str, &'static str),
}

/// A change to a reference model: which model, where, and the value, as `--set` writes
/// it and as JSON.
fn change() -> impl Strategy<Value = (usize, Place, String, Json)> {
    let time = prop_oneof![
        (1_u32..600).prop_map(|s| (format!("{s}s"), Json::from(format!("{s}s")))),
        (1_u32..600).prop_map(|s| {
            (
                format!("{{dist: exponential, mean: {s}s}}"),
                Json::object([
                    ("dist", Json::from("exponential")),
                    ("mean", Json::from(format!("{s}s"))),
                ]),
            )
        }),
    ];
    let parts =
        (1_u32..2000).prop_map(|n| (format!("{n} parts"), Json::from(format!("{n} parts"))));
    let horizon = (1_u32..48).prop_map(|h| (format!("{h}h"), Json::from(format!("{h}h"))));
    let seed = (0_u64..1_000_000).prop_map(|n| (n.to_string(), Json::from(n)));
    // A name that `--set` reads as text: not a word YAML reads as something else
    // (issue #129).
    let name = "[a-z][a-z0-9-]{0,11}"
        .prop_filter("a word YAML does not read as text", |n| {
            !NOT_TEXT.contains(&n.as_str())
        })
        .prop_map(|n| (n.clone(), Json::from(n)));
    let model = 0_usize..PINNED_RUN_IDS.len();
    prop_oneof![
        (model.clone(), time).prop_map(|(m, (t, j))| (m, Place::Component("interarrival"), t, j)),
        (model.clone(), parts).prop_map(|(m, (t, j))| (m, Place::Component("capacity"), t, j)),
        (model.clone(), horizon).prop_map(|(m, (t, j))| (
            m,
            Place::Section("experiment", "horizon"),
            t,
            j
        )),
        (model.clone(), seed).prop_map(|(m, (t, j))| (m, Place::Section("model", "seed"), t, j)),
        (model, name).prop_map(|(m, (t, j))| (m, Place::Section("model", "name"), t, j)),
    ]
}

/// `edited` with `json` written where `place` says, and the `--set` path of that place;
/// `None` for a model without the component.
fn edit(edited: &mut Json, place: Place, json: Json) -> Option<String> {
    let (section, at, key) = match place {
        Place::Component(key) => {
            let components = edited["components"].as_array()?;
            let kind = if key == "interarrival" {
                "Source"
            } else {
                "Buffer"
            };
            let at = components.iter().position(|c| c["type"] == kind)?;
            (
                format!("components.{}", components[at]["id"].as_str()?),
                Some(at),
                key,
            )
        }
        Place::Section(section, key) => (section.to_owned(), None, key),
    };
    let target = match at {
        Some(at) => match field(edited, "components") {
            Some(Json::Array(list)) => list.get_mut(at),
            _ => None,
        },
        None => field(edited, &section),
    };
    if let Some(Json::Object(fields)) = target {
        fields.insert(key.to_owned(), json);
    }
    Some(format!("{section}.{key}"))
}

/// A model whose components are in an include, and the include.
const MAIN: &str = "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 8h}\n\
                    include: [lib/line.yaml]\ncomponents: [{id: sink, type: Sink}]\n";
const PART: &str = "components:\n  - {id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}\n  \
                    - {id: weld, type: Machine, cycle_time: 42s}\nflow: [[source, weld, sink]]\n";

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `--set` gives the model that editing the file the same way gives: the same
    /// canonical text and both hashes (ADR-0038 §7), for a component's key, `model.`
    /// and `experiment.`. The edit is made in the model's normalized form, itself a
    /// valid model of the same hash (ADR-0020 §7).
    #[test]
    fn an_override_equals_the_same_edit_in_the_file((model, place, text, json) in change()) {
        let (name, _, _) = PINNED_RUN_IDS[model];
        let registry = taktsim_components::standard().unwrap();
        let loader = Loader::new(registry.catalog());
        let original = loader.load_file(&reference(name)).unwrap();
        let mut edited = original.normalized_json();
        let path = edit(&mut edited, place, json);
        prop_assume!(path.is_some(), "{} has no such component", name);
        let set = format!("{}={text}", path.unwrap_or_default());
        let sets = parse_overrides(&[set.as_str()]).unwrap();
        let by_set = loader.with_overrides(&sets).load_file(&reference(name));
        let by_file = Loader::new(registry.catalog()).load_str(&edited.to_pretty(), Format::Json);
        match (by_set, by_file) {
            (Ok(a), Ok(b)) => {
                prop_assert_eq!(a.canonical_json(), b.canonical_json());
                prop_assert_eq!(a.hash(), b.hash());
                prop_assert_eq!(a.system_hash(), b.system_hash());
            }
            (Err(a), Err(b)) => {
                // Refused the same way, at the same model path.
                prop_assert_eq!(a.first().kind().name(), b.first().kind().name());
                prop_assert_eq!(a.first().path().to_string(), b.first().path().to_string());
            }
            (a, b) => prop_assert!(false, "{set}: {:?} against {:?}", a.err(), b.err()),
        }
    }

    /// An override of a component in an include gives the model that editing the
    /// include gives (ADR-0038 §7: overrides apply per file tree); the include's own
    /// bytes, and so its hash, stay as they are.
    #[test]
    fn an_override_in_an_include_equals_the_same_edit_there(
        cycle in 1_u32..600,
        mean in 1_u32..600,
        weld in any::<bool>(),
    ) {
        let registry = taktsim_components::standard().unwrap();
        let (set, part) = if weld {
            (
                format!("components.weld.cycle_time={cycle}s"),
                PART.replace("cycle_time: 42s", &format!("cycle_time: {cycle}s")),
            )
        } else {
            (
                format!("components.source.interarrival={{dist: exponential, mean: {mean}s}}"),
                PART.replace("mean: 1min", &format!("mean: {mean}s")),
            )
        };
        let load = |part: &str, sets: &[&str]| {
            let files = BTreeMap::from([("lib/line.yaml".to_owned(), part.to_owned())]);
            let overrides = parse_overrides(sets).unwrap();
            Loader::new(registry.catalog())
                .with_resolver(&files)
                .with_overrides(&overrides)
                .load_str(MAIN, Format::Yaml)
                .unwrap()
        };
        let by_set = load(PART, &[set.as_str()]);
        let by_file = load(&part, &[]);
        let unchanged = load(PART, &[]);
        prop_assert_eq!(by_set.canonical_json(), by_file.canonical_json());
        prop_assert_eq!(
            by_set.includes()[0].sha256(),
            unchanged.includes()[0].sha256()
        );
    }
}
