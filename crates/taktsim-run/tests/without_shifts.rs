//! A model without `shifts:` and without a calendar keeps every byte (ADR-0037 §6): its
//! canonical text, model hash, system hash, experiment id, and for every run its run id,
//! record count and stream hash, and the result document, for every reference model,
//! reference experiment and `compare` model in `benchmarks/`. The result is hashed with
//! `provenance.platform` set to one word, the only field that differs across targets.
//! The snapshot was written by this test run on the code before M16's, so any change to
//! it is a change to a model that has no calendar, which ADR-0037 says cannot happen.

mod support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use support::TempDir;
use taktsim_components::standard;
use taktsim_model::Loader;
use taktsim_run::{Budget, ModelSource, RunRequest, SeedSpec, expand_seeds, run};
use taktsim_trace::TraceHash;

fn repo(parts: &[&str]) -> PathBuf {
    parts.iter().fold(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        |p, q| p.join(q),
    )
}

/// The model files of these directories of `benchmarks/`, sorted, `.checks.` files left
/// out.
#[allow(clippy::unwrap_used)] // Test helper.
fn models() -> Vec<(String, PathBuf)> {
    let mut models = Vec::new();
    for dir in ["models", "experiments", "compare"] {
        for entry in std::fs::read_dir(repo(&["benchmarks", dir])).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            if path.extension().is_some_and(|e| e == "yaml") && !name.contains(".checks.") {
                models.push((format!("{dir}/{name}"), path));
            }
        }
    }
    models.sort();
    models
}

/// The seeds and budget of a reference experiment's `# run:` line, as
/// `reference_experiments.rs` reads them; none for a file without one.
#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn flags(text: &str) -> (Vec<SeedSpec>, Budget) {
    let mut seeds = Vec::new();
    let mut budget = Budget::none();
    let Some(line) = text.lines().find_map(|line| line.strip_prefix("# run:")) else {
        return (seeds, budget);
    };
    let words: Vec<&str> = line.split_whitespace().collect();
    for pair in words.chunks(2) {
        match pair {
            ["--seed", value] => seeds.push(value.parse().unwrap()),
            ["--max-runs", value] => budget.max_runs = Some(value.parse().unwrap()),
            ["--max-seconds", value] => budget.max_seconds = Some(value.parse().unwrap()),
            other => panic!("not a flag of a reference experiment: {other:?}"),
        }
    }
    (seeds, budget)
}

fn sha(bytes: &[u8]) -> String {
    TraceHash::sha256(bytes).to_string()
}

/// Whether `model` has a calendar.
fn has_calendar(model: &taktsim_model::Model) -> bool {
    model
        .document()
        .components()
        .iter()
        .any(|c| c.type_name() == "ShiftCalendar")
}

#[test]
fn models_without_shifts_keep_their_bytes() {
    // The models with a calendar are new with it, and have golden traces of their own.
    insta::assert_snapshot!(lines(|model, _| !has_calendar(model)));
}

/// A model with a calendar and no planned stops keeps every byte (ADR-0041 §6): the
/// same hashes as above, for the reference models with a calendar, from a snapshot
/// written by this test on the code before ADR-0041's.
#[test]
fn models_without_planned_stops_keep_their_bytes() {
    // The models with orders and with kinds of stop are new with them, and have golden
    // traces of their own.
    let picked = lines(|model, text| {
        has_calendar(model) && !text.contains("stops:") && !text.contains("releases: orders")
    });
    assert!(picked.contains("two_shifts_with_breaks"), "{picked}");
    insta::assert_snapshot!(picked);
}

/// The hashes of every model of `benchmarks/` that `keep` picks, from its model and its
/// text.
#[allow(clippy::unwrap_used)] // Test helper.
fn lines(keep: impl Fn(&taktsim_model::Model, &str) -> bool) -> String {
    let registry = standard().unwrap();
    let mut lines = String::new();
    for (name, path) in models() {
        let model = Loader::new(registry.catalog()).load_file(&path).unwrap();
        if !keep(&model, &std::fs::read_to_string(&path).unwrap()) {
            continue;
        }
        let dir = TempDir::new();
        let store = dir.store();
        let (specs, budget) = flags(&std::fs::read_to_string(&path).unwrap());
        // A model without its own seed or a `# run:` line runs with seed 1.
        let seeds = if !specs.is_empty() {
            expand_seeds(&specs, budget).unwrap()
        } else if model.document().model().seed().is_some() {
            Vec::new()
        } else {
            vec![1]
        };
        let request = RunRequest {
            seeds: &seeds,
            budget,
            ..RunRequest::new()
        };
        let response = run(&registry, ModelSource::Path(&path), &request, &store).unwrap();
        let mut result = response.result.clone();
        "<platform>".clone_into(&mut result.provenance.platform);
        let experiment = result
            .experiment_id
            .as_ref()
            .map_or_else(|| "none".to_owned(), ToString::to_string);
        writeln!(
            lines,
            "{name}\n  canonical {}\n  model {}\n  system {}\n  experiment {experiment}\n  result {}",
            sha(model.canonical_json().as_bytes()),
            model.hash(),
            model.system_hash(),
            sha(result.to_text().as_bytes()),
        )
        .unwrap();
        for each in &response.result.runs {
            let stream = each
                .trace
                .as_ref()
                .map_or_else(|| "none".to_owned(), |t| t.stream_hash.to_string());
            let run_id = each
                .run_id
                .as_ref()
                .map_or_else(|| "none".to_owned(), ToString::to_string);
            writeln!(
                lines,
                "  run {run_id}\n    records {}\n    stream {stream}",
                each.records
            )
            .unwrap();
        }
    }
    lines
}
