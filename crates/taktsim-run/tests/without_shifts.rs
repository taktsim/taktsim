//! A model without `shifts:` and without a calendar keeps every byte (ADR-0037 §6): its
//! canonical text, model hash, system hash, run id, record count, stream hash and result
//! document, for every reference model and `compare` model in `benchmarks/`.
//! The snapshot was written before M16's code, so any change to it is a change to a model
//! that has no calendar, which ADR-0037 says cannot happen.

mod support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use support::TempDir;
use taktsim_components::standard;
use taktsim_model::Loader;
use taktsim_run::{ModelSource, RunRequest, run};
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
    for dir in ["models", "compare"] {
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

fn sha(bytes: &[u8]) -> String {
    TraceHash::sha256(bytes).to_string()
}

#[test]
#[allow(clippy::unwrap_used)] // A test.
fn models_without_shifts_keep_their_bytes() {
    let registry = standard().unwrap();
    let mut lines = String::new();
    for (name, path) in models() {
        let model = Loader::new(registry.catalog()).load_file(&path).unwrap();
        // The models with a calendar are new with it, and have golden traces of
        // their own.
        if model
            .document()
            .components()
            .iter()
            .any(|c| c.type_name() == "ShiftCalendar")
        {
            continue;
        }
        let dir = TempDir::new();
        let store = dir.store();
        // A model without its own seed runs with seed 1.
        let seeds = if model.document().model().seed().is_some() {
            &[][..]
        } else {
            &[1][..]
        };
        let request = RunRequest {
            seeds,
            ..RunRequest::new()
        };
        let response = run(&registry, ModelSource::Path(&path), &request, &store).unwrap();
        let first = &response.result.runs[0];
        let stream = first
            .trace
            .as_ref()
            .map_or_else(|| "none".to_owned(), |t| t.stream_hash.to_string());
        let run_id = first
            .run_id
            .as_ref()
            .map_or_else(|| "none".to_owned(), ToString::to_string);
        writeln!(
            lines,
            "{name}\n  canonical {}\n  model {}\n  system {}\n  run {run_id}\n  records {}\n  stream {stream}\n  result {}",
            sha(model.canonical_json().as_bytes()),
            model.hash(),
            model.system_hash(),
            first.records,
            sha(response.text.as_bytes()),
        )
        .unwrap();
    }
    insta::assert_snapshot!(lines);
}
