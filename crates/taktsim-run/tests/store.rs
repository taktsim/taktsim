//! The run store (ADR-0024 §8): atomic, reused, compared, never overwritten.

mod support;

use std::collections::BTreeSet;
use std::path::Path;

use support::{TempDir, drawing_model, exact_model, run_text};
use taktsim_components::standard;
use taktsim_model::ModelHash;
use taktsim_run::{
    FailureClass, ModelSource, Removal, RemoveRequest, Removed, ResultDocument, RunId, RunRequest,
    Scalar, Store, StoreListing, StoredId, Unreported, list_store, remove_from_store,
    remove_selected, replay_stored, run, show_stored,
};

#[allow(clippy::unwrap_used)] // Test helper.
fn listing(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn store_layout_is_pinned() {
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let root = store.root();
    assert_eq!(
        listing(root),
        set(&[".gitignore", "runs", "store.json", "tmp"])
    );
    assert_eq!(
        std::fs::read_to_string(root.join(".gitignore")).unwrap(),
        "*\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("store.json")).unwrap(),
        "{\"store_format\": 1}\n"
    );
    assert_eq!(listing(&root.join("runs")), set(&[id.as_str()]));
    let run_dir = root.join("runs").join(id.as_str());
    assert_eq!(
        listing(&run_dir),
        set(&["model.json", "result.json", "trace.takt"])
    );
    assert_eq!(listing(&root.join("tmp")).len(), 0, "no run in progress");
    let trace = response.result.runs[0].trace.as_ref().unwrap();
    assert_eq!(trace.path, format!("runs/{id}/trace.takt"));
    assert_eq!(
        trace.bytes,
        std::fs::metadata(run_dir.join("trace.takt")).unwrap().len()
    );
    assert_eq!(trace.trace_format, 3);
    assert_eq!(trace.record_format, "taktsim-core/3");
    assert_eq!(trace.message_format, "taktsim-components/4");
    // The document printed and the document stored are the same bytes.
    assert_eq!(
        std::fs::read_to_string(run_dir.join("result.json")).unwrap(),
        response.result.to_text()
    );
    assert!(!response.result.to_text().contains('\r'));
}

#[test]
fn model_json_hashes_to_the_model_hash() {
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let bytes = std::fs::read(
        store
            .root()
            .join("runs")
            .join(id.as_str())
            .join("model.json"),
    )
    .unwrap();
    assert_eq!(ModelHash::of(&bytes), response.result.provenance.model_hash);
}

#[test]
fn second_run_is_reused() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    assert!(!first.reused);
    let second = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    assert!(second.reused);
    assert_eq!(second.result, first.result);
    // Another spelling of the same model is the same run.
    let json_like = yaml.replace("mean: 1min", "mean: 60s");
    let third = run_text(&json_like, &RunRequest::new(), &store).unwrap();
    assert!(third.reused);
    // Reuse wins over a limit: nothing runs, so no limit is reached.
    let limited = RunRequest {
        max_events: Some(1),
        ..RunRequest::new()
    };
    let fourth = run_text(&yaml, &limited, &store).unwrap();
    assert!(fourth.reused);
    assert!(fourth.result.complete);
}

#[test]
fn no_reuse_runs_again_and_finds_the_same_trace() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let request = RunRequest {
        reuse: false,
        ..RunRequest::new()
    };
    let again = run_text(&yaml, &request, &store).unwrap();
    assert!(!again.reused);
    assert_eq!(again.result, first.result);
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
}

#[test]
fn no_reuse_detects_a_different_trace() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    // What an engine that changed its behaviour would find.
    let id = first.result.runs[0].run_id.clone().unwrap();
    let path = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let hash = first.result.runs[0]
        .trace
        .as_ref()
        .unwrap()
        .stream_hash
        .to_string();
    let altered = std::fs::read_to_string(&path)
        .unwrap()
        .replace(&hash, &"0".repeat(64));
    std::fs::write(&path, &altered).unwrap();
    let request = RunRequest {
        reuse: false,
        ..RunRequest::new()
    };
    let failure = run_text(&yaml, &request, &store).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(failure.diagnostics[0].type_name, "run.store_differs");
    assert_eq!(failure.diagnostics[0].found.as_deref(), Some(hash.as_str()));
    // Never overwritten.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), altered);
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
}

/// A shorter stream says nothing about the engine: a limited `--no-reuse` run
/// compares nothing and is partial (exit code 3 in the CLI).
#[test]
fn truncated_no_reuse_exits_3_without_comparing() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    // A stored hash that nothing could match: a comparison would fail.
    let id = first.result.runs[0].run_id.clone().unwrap();
    let path = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let hash = first.result.runs[0]
        .trace
        .as_ref()
        .unwrap()
        .stream_hash
        .to_string();
    let altered = std::fs::read_to_string(&path)
        .unwrap()
        .replace(&hash, &"0".repeat(64));
    std::fs::write(&path, altered).unwrap();
    let request = RunRequest {
        reuse: false,
        max_events: Some(2),
        ..RunRequest::new()
    };
    let response = run_text(&yaml, &request, &store).unwrap();
    assert!(!response.result.complete);
    assert_eq!(response.result.stop_reason, "event_limit");
    assert_eq!(response.result.runs[0].run_id, None);
}

#[test]
fn partial_run_is_not_kept() {
    let dir = TempDir::new();
    let store = dir.store();
    let request = RunRequest {
        max_events: Some(2),
        ..RunRequest::new()
    };
    let response = run_text(&drawing_model(", seed: 1"), &request, &store).unwrap();
    assert!(!response.result.complete);
    assert_eq!(listing(&store.root().join("runs")).len(), 0);
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
    // So the next run without the limit really runs.
    let full = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    assert!(!full.reused);
    assert!(full.result.complete);
}

#[test]
fn unknown_store_format_is_refused() {
    let dir = TempDir::new();
    let root = dir.path().join("store");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("store.json"), "{\"store_format\": 99}").unwrap();
    let failure = Store::open(&root).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "store.format");
    assert_eq!(failure.diagnostics[0].example, None);
    std::fs::write(root.join("store.json"), "not json").unwrap();
    assert_eq!(Store::open(&root).unwrap_err().class, FailureClass::Io);
    // A later key beside the format is fine: the file is open.
    std::fs::write(
        root.join("store.json"),
        "{\"store_format\": 1, \"later\": true}",
    )
    .unwrap();
    assert!(Store::open(&root).is_ok());
}

#[test]
fn a_store_that_cannot_be_written_is_an_io_failure() {
    let dir = TempDir::new();
    let file = dir.path().join("a-file");
    std::fs::write(&file, "x").unwrap();
    // Refused on opening where a file has no children, on writing elsewhere.
    let failure = Store::open(&file)
        .and_then(|store| run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store))
        .unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert!(failure.diagnostics[0].type_name.starts_with("store."));
    assert_eq!(failure.diagnostics[0].example, None);
}

/// A file where the store has a directory is `store.read`, not a missing run, on every
/// target: Windows reports it as not found, Unix as not a directory.
#[test]
fn a_file_in_place_of_a_store_directory_is_a_read_failure() {
    let yaml = drawing_model(", seed: 1");
    // `runs` itself, before any run.
    let dir = TempDir::new();
    let store = dir.store();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join("runs"), "x").unwrap();
    let failure = run_text(&yaml, &RunRequest::new(), &store).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "store.read");
    assert_eq!(
        failure.diagnostics[0].found.as_deref(),
        Some("not a directory")
    );
    // The directory of one stored run.
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let id = first.result.runs[0].run_id.clone().unwrap();
    let run_dir = store.root().join("runs").join(id.as_str());
    std::fs::remove_dir_all(&run_dir).unwrap();
    std::fs::write(&run_dir, "x").unwrap();
    let failure = run_text(&yaml, &RunRequest::new(), &store).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "store.read");
    assert_eq!(
        failure.diagnostics[0].found.as_deref(),
        Some("not a directory")
    );
}

#[test]
fn a_stored_result_that_does_not_read_is_an_io_failure() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let id = first.result.runs[0].run_id.clone().unwrap();
    std::fs::write(
        store
            .root()
            .join("runs")
            .join(id.as_str())
            .join("result.json"),
        "{}",
    )
    .unwrap();
    let failure = run_text(&yaml, &RunRequest::new(), &store).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "store.result");
}

#[test]
fn replay_of_a_stored_run_checks_what_it_replays() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let replayed = replay_stored(&registry, &store, &id).unwrap();
    assert_eq!(
        Some(replayed.stream_hash),
        response.result.runs[0]
            .trace
            .as_ref()
            .map(|t| t.stream_hash)
    );

    // A run with no seed is replayed under another internal seed.
    let exact = run_text(&exact_model(""), &RunRequest::new(), &store).unwrap();
    let exact_id = exact.result.runs[0].run_id.clone().unwrap();
    assert!(replay_stored(&registry, &store, &exact_id).unwrap().events > 0);

    // An id that is not in the store is invalid input.
    let unknown = format!("taktsim-core-{}", "0".repeat(64)).parse().unwrap();
    let failure = replay_stored(&registry, &store, &unknown).unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    assert_eq!(failure.diagnostics[0].type_name, "store.unknown_id");
    // Its example is a valid id, not a command (ADR-0047 §4).
    let example = failure.diagnostics[0].example.as_deref().unwrap();
    assert!(example.parse::<RunId>().is_ok(), "{example}");

    // A stored model that is not the one the result states.
    let run_dir = store.root().join("runs").join(id.as_str());
    let model = std::fs::read_to_string(run_dir.join("model.json")).unwrap();
    std::fs::write(run_dir.join("model.json"), model.replace("1h", "2h")).unwrap();
    let failure = replay_stored(&registry, &store, &id).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
    std::fs::write(run_dir.join("model.json"), &model).unwrap();

    // A result of another package version.
    let result = std::fs::read_to_string(run_dir.join("result.json")).unwrap();
    let other = result.replace(
        &format!("\"package_version\": \"{}\"", env!("CARGO_PKG_VERSION")),
        "\"package_version\": \"999.0.0\"",
    );
    assert_ne!(other, result);
    std::fs::write(run_dir.join("result.json"), other).unwrap();
    let failure = replay_stored(&registry, &store, &id).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
    assert!(failure.diagnostics[0].message.contains("999.0.0"));
    std::fs::write(run_dir.join("result.json"), result).unwrap();

    // A trace that was changed.
    let path = run_dir.join("trace.takt");
    let mut trace = std::fs::read(&path).unwrap();
    let last = trace.len() - 1;
    trace[last] ^= 1;
    std::fs::write(&path, trace).unwrap();
    assert!(replay_stored(&registry, &store, &id).is_err());
}

#[test]
fn a_model_file_that_cannot_be_read_is_an_io_failure() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let missing = dir.path().join("missing.yaml");
    let failure = run(
        &registry,
        ModelSource::Path(&missing),
        &RunRequest::new(),
        &dir.store(),
    )
    .unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "model.io");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("<model>"));
    assert_eq!(failure.diagnostics[0].example, None);
}

/// An included file that cannot be read is at its `include` entry, where the fix
/// goes, not at `<model>`: the model argument was read (ADR-0024 §9).
#[test]
fn an_included_file_that_cannot_be_read_is_at_its_entry() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let model = dir.path().join("inc.yaml");
    std::fs::write(
        &model,
        drawing_model(", seed: 1").replace("experiment:", "include: [missing.yaml]\nexperiment:"),
    )
    .unwrap();
    let failure = run(
        &registry,
        ModelSource::Path(&model),
        &RunRequest::new(),
        &dir.store(),
    )
    .unwrap_err();
    let report = taktsim_run::validate(&registry, ModelSource::Path(&model));
    for line in [&failure.diagnostics[0], &report.errors[0]] {
        assert_eq!(line.type_name, "model.io");
        assert_eq!(line.path.as_deref(), Some("include[0]"));
        assert_eq!(line.file.as_deref(), Some("missing.yaml"));
    }
    assert_eq!(failure.class, FailureClass::Io);
}

#[test]
fn a_zero_horizon_is_invalid_with_its_path() {
    let dir = TempDir::new();
    let request = RunRequest {
        horizon: Some("0s".parse().unwrap()),
        ..RunRequest::new()
    };
    let failure = run_text(&drawing_model(", seed: 1"), &request, &dir.store()).unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--horizon"));
    assert_eq!(failure.diagnostics[0].example.as_deref(), Some("8h"));
}

#[test]
fn discover_finds_the_nearest_store_upward() {
    let dir = TempDir::new();
    let below = dir.path().join("a").join("b");
    std::fs::create_dir_all(&below).unwrap();
    std::fs::create_dir_all(dir.path().join(".taktsim")).unwrap();
    std::fs::create_dir_all(dir.path().join("a").join(".taktsim")).unwrap();
    assert_eq!(
        Store::discover(&below).unwrap().root(),
        dir.path().join("a").join(".taktsim")
    );
}

/// A file that states a zero horizon is wrong itself: that stays at the file's path, even
/// with a flag that would have replaced it.
#[test]
fn a_zero_horizon_in_the_file_is_at_the_files_path() {
    let dir = TempDir::new();
    let text = drawing_model(", seed: 1").replace("1h", "0s");
    let request = RunRequest {
        horizon: Some("1h".parse().unwrap()),
        ..RunRequest::new()
    };
    let failure = run_text(&text, &request, &dir.store()).unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    assert_eq!(
        failure.diagnostics[0].path.as_deref(),
        Some("experiment.horizon")
    );
}

/// Run ids are computed, so a result that belongs to another run is refused where it would
/// be returned as this one: on reuse and after a `--no-reuse` run.
#[test]
fn a_result_filed_under_another_run_is_not_returned() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let second = run_text(&drawing_model(", seed: 2"), &RunRequest::new(), &store).unwrap();
    let second_id = second.result.runs[0].run_id.as_ref().unwrap();
    let file = store
        .root()
        .join("runs")
        .join(second_id.as_str())
        .join("result.json");
    std::fs::write(&file, &first.text).unwrap();
    let no_reuse = RunRequest {
        reuse: false,
        ..RunRequest::new()
    };
    for request in [RunRequest::new(), no_reuse] {
        let failure = run_text(&drawing_model(", seed: 2"), &request, &store).unwrap_err();
        assert_eq!(failure.class, FailureClass::RunFailed);
        assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
    }
    // The first run's own result is still its own.
    let again = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    assert!(again.reused);
}

/// A trace whose header names another model, another system or another seed, is
/// not that run's trace, even when its records are the same, as they are for two
/// models that differ only in their name (ADR-0024 §1). Replay compares records, so
/// only the header tells these apart.
#[test]
fn replay_refuses_a_trace_whose_header_names_another_run() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let a = run_text(&drawing_model("a, seed: 1"), &RunRequest::new(), &store).unwrap();
    let b = run_text(&drawing_model("b, seed: 1"), &RunRequest::new(), &store).unwrap();
    let a_id = a.result.runs[0].run_id.clone().unwrap();
    let b_id = b.result.runs[0].run_id.clone().unwrap();
    assert_ne!(a_id, b_id);
    assert_ne!(
        a.result.provenance.model_hash,
        b.result.provenance.model_hash
    );
    let trace_of = |id: &taktsim_run::RunId| {
        store
            .root()
            .join("runs")
            .join(id.as_str())
            .join("trace.takt")
    };
    let a_trace = std::fs::read(trace_of(&a_id)).unwrap();
    let b_trace = std::fs::read(trace_of(&b_id)).unwrap();
    assert_ne!(a_trace, b_trace, "the headers name other model hashes");

    // Run A's trace filed as run B's.
    std::fs::write(trace_of(&b_id), &a_trace).unwrap();
    let failure = replay_stored(&registry, &store, &b_id).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "run.stored_run_differs");
    assert!(line.message.contains("model hash"), "{}", line.message);
    assert_eq!(
        line.found.as_deref(),
        Some(a.result.provenance.model_hash.to_string().as_str())
    );
    assert_eq!(
        line.allowed.as_deref(),
        Some(b.result.provenance.model_hash.to_string().as_str())
    );

    // Run B's own records, under a header with one field changed. The writer computes
    // the header's CRC, so only the check of that field can refuse it.
    let model = taktsim_model::Loader::new(registry.catalog())
        .load_str(&drawing_model("b, seed: 1"), taktsim_model::Format::Yaml)
        .unwrap();
    let with_header = |edit: &dyn Fn(&mut taktsim_trace::Header)| {
        let mut engine = registry
            .build(model.document(), taktsim_core::EngineConfig::new(1))
            .unwrap();
        let mut header = taktsim_trace::Header::for_engine(
            &engine,
            taktsim_trace::ModelHash::from_bytes(*model.hash().as_bytes()),
            taktsim_trace::SystemHash::from_bytes(*model.system_hash().as_bytes()),
        );
        edit(&mut header);
        let mut writer = taktsim_trace::TraceWriter::<_, taktsim_components::FlowMessage>::new(
            Vec::new(),
            &header,
        )
        .unwrap();
        let horizon = model.document().experiment().horizon().as_nanos();
        let summary = engine
            .run(
                taktsim_core::RunLimits::until(taktsim_units::SimTime::from_nanos(horizon)),
                &mut writer,
            )
            .unwrap();
        writer.run_ended(&summary);
        writer.finish().unwrap().0
    };
    assert_eq!(with_header(&|_| {}), b_trace, "the same run, rebuilt");

    // Another system hash, the model hash and the seed kept (ADR-0024 §1: both
    // hashes of the header are checked).
    let other_system = taktsim_trace::SystemHash::from_bytes([7; 32]);
    let resystemed = with_header(&|header| header.system_hash = other_system);
    assert_ne!(resystemed, b_trace);
    std::fs::write(trace_of(&b_id), &resystemed).unwrap();
    let failure = replay_stored(&registry, &store, &b_id).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "run.stored_run_differs");
    assert!(line.message.contains("system hash"), "{}", line.message);
    assert_eq!(
        line.found.as_deref(),
        Some(other_system.to_string().as_str())
    );
    assert_eq!(
        line.allowed.as_deref(),
        Some(b.result.provenance.system_hash.to_string().as_str())
    );

    // No seed: replay checks a seed only where the header states one, and the
    // records do not show it.
    let unseeded = with_header(&|header| header.seed = None);
    assert_ne!(unseeded, b_trace);
    std::fs::write(trace_of(&b_id), &unseeded).unwrap();
    let failure = replay_stored(&registry, &store, &b_id).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    let line = &failure.diagnostics[0];
    assert!(line.message.contains("seed"), "{}", line.message);
    assert_eq!(line.found.as_deref(), Some("no seed"));
    assert_eq!(line.allowed.as_deref(), Some("1"));

    // Its own trace replays.
    std::fs::write(trace_of(&b_id), &b_trace).unwrap();
    assert!(replay_stored(&registry, &store, &b_id).is_ok());
}

/// The stored result `text` of `response` with one field forged, by name.
#[allow(clippy::unwrap_used)] // Test helper.
fn forged_results(response: &taktsim_run::RunResponse, text: &str) -> Vec<(&'static str, String)> {
    let id = response.result.runs[0].run_id.as_ref().unwrap();
    let other_id = format!("taktsim-core-{}", "a".repeat(64));
    let experiment = response.result.experiment_id.clone().unwrap();
    let provenance = &response.result.provenance;
    let trace = response.result.runs[0].trace.as_ref().unwrap();
    let complete = "\"complete\": true";
    let last = text.rfind(complete).unwrap();
    assert_ne!(text.find(complete), Some(last), "the document and its run");
    vec![
        (
            "document's complete",
            text.replacen(complete, "\"complete\": false", 1),
        ),
        (
            "run's complete",
            format!(
                "{}\"complete\": false{}",
                &text[..last],
                &text[last + complete.len()..]
            ),
        ),
        (
            "experiment id",
            text.replace(experiment.as_str(), &format!("exp-{}", "0".repeat(64))),
        ),
        (
            "run id",
            text.replace(
                &format!("\"run_id\": \"{id}\""),
                &format!("\"run_id\": \"{other_id}\""),
            ),
        ),
        (
            "seeds",
            text.replace(
                "\"seeds\": [\n      1\n    ]",
                "\"seeds\": [\n      43\n    ]",
            ),
        ),
        // Each input of the run id the result states, alone.
        (
            "engine",
            text.replace(
                &format!("\"engine\": \"{}\"", provenance.engine),
                "\"engine\": \"other-core\"",
            ),
        ),
        (
            "engine version",
            text.replace(
                &format!("\"engine_version\": \"{}\"", provenance.engine_version),
                "\"engine_version\": \"9.9.9\"",
            ),
        ),
        (
            "record format",
            text.replace(
                &format!("\"record_format\": \"{}\"", trace.record_format),
                "\"record_format\": \"taktsim-core/1\"",
            ),
        ),
        (
            "message format",
            text.replace(
                &format!("\"message_format\": \"{}\"", trace.message_format),
                "\"message_format\": \"taktsim-components/9\"",
            ),
        ),
        // What the loaded model fixes: its hashes.
        (
            "system hash",
            text.replace(&provenance.system_hash.to_string(), &"0".repeat(64)),
        ),
        (
            "model hash",
            text.replace(&provenance.model_hash.to_string(), &"0".repeat(64)),
        ),
        // The trace filed with it, and no other.
        (
            "trace path",
            text.replace(&trace.path, "runs/other/trace.takt"),
        ),
        ("no trace", {
            let mut document = response.result.clone();
            document.runs[0].trace = None;
            document.to_text()
        }),
        // One run, which its experiment id is over.
        ("second run", {
            let mut document = response.result.clone();
            let mut extra = document.runs[0].clone();
            extra.run_id = None;
            extra.trace = None;
            document.runs.push(extra);
            document.to_text()
        }),
    ]
}

/// A result whose stated run id alone, or whose `provenance.seeds` alone, disagrees
/// is not the run it is filed under, though its other fields still compute to that
/// id: neither reuse nor replay accepts it (ADR-0024 §6). Nor one that says it is
/// partial, since a partial run is never stored (§8), or states an experiment id
/// other than the one over its run alone. Nor one where any one input of the run id
/// is forged, which then computes to another id; nor one that states hashes the
/// model does not have, names no trace or another run's, or holds a second run that
/// its experiment id is not over (§3).
#[test]
fn a_result_that_disagrees_with_itself_in_one_field_is_refused() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let response = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let file = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let cases = forged_results(&response, &text);
    for (name, forged) in cases {
        assert_ne!(forged, text, "{name}");
        std::fs::write(&file, &forged).unwrap();
        let reused = run_text(&yaml, &RunRequest::new(), &store);
        let replayed = replay_stored(&registry, &store, &id);
        std::fs::write(&file, &text).unwrap();
        for (how, outcome) in [
            ("reuse", reused.map(|_| ())),
            ("replay", replayed.map(|_| ())),
        ] {
            let failure = outcome.expect_err(&format!("{how} accepted a forged {name}"));
            assert_eq!(failure.class, FailureClass::RunFailed, "{how} {name}");
            assert_eq!(
                failure.diagnostics[0].type_name, "run.stored_run_differs",
                "{how} {name}"
            );
        }
    }
    assert!(run_text(&yaml, &RunRequest::new(), &store).unwrap().reused);
}

/// The result states the records and events of its trace, as it states its hash.
#[test]
fn replay_refuses_a_result_with_other_counts_than_its_trace() {
    let dir = TempDir::new();
    let store = dir.store();
    let registry = standard().unwrap();
    let response = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let file = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let run = &response.result.runs[0];
    for (key, count) in [("events", run.events), ("records", run.records)] {
        let forged = response.text.replace(
            &format!("\"{key}\": {count},"),
            &format!("\"{key}\": {},", count + 1),
        );
        assert_ne!(forged, response.text, "{key}");
        std::fs::write(&file, forged).unwrap();
        let failure = replay_stored(&registry, &store, &id).unwrap_err();
        assert_eq!(failure.class, FailureClass::RunFailed, "{key}");
        assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
    }
    std::fs::write(&file, &response.text).unwrap();
    assert!(replay_stored(&registry, &store, &id).is_ok());
}

/// A kept run's text is the stored file, and a partial run's is its only copy.
#[test]
fn the_text_of_a_response_is_the_document() {
    let dir = TempDir::new();
    let store = dir.store();
    let kept = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    assert_eq!(kept.text, kept.result.to_text());
    let id = kept.result.runs[0].run_id.as_ref().unwrap();
    let stored = std::fs::read_to_string(
        store
            .root()
            .join("runs")
            .join(id.as_str())
            .join("result.json"),
    )
    .unwrap();
    assert_eq!(kept.text, stored);
    let limited = RunRequest {
        seeds: &[2],
        max_events: Some(1),
        ..RunRequest::new()
    };
    let partial = run_text(&drawing_model(", seed: 1"), &limited, &store).unwrap();
    assert!(!partial.result.complete);
    assert_eq!(partial.text, partial.result.to_text());
}

/// A stored trace that cannot be read, cut to nothing or in half, is a file that
/// failed (exit code 7), as it is in the check run, not a replay that diverged
/// (exit code 2): `replay_stored`'s doc says `Io` for a stored file that cannot be read.
#[test]
fn replay_of_a_trace_that_cannot_be_read_is_an_io_failure() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let path = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("trace.takt");
    let trace = std::fs::read(&path).unwrap();
    // Cut to nothing, the header does not read; cut in half, a record does not.
    for cut in [0, trace.len() / 2] {
        std::fs::write(&path, &trace[..cut]).unwrap();
        let failure = replay_stored(&registry, &store, &id).unwrap_err();
        assert_eq!(failure.class, FailureClass::Io, "cut at {cut}");
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "store.read", "cut at {cut}");
        assert_eq!(line.path.as_deref(), Some("--store"));
        assert_eq!(line.file, Some(path.display().to_string()));
    }
    std::fs::write(&path, &trace).unwrap();
    assert!(replay_stored(&registry, &store, &id).is_ok());
}

/// A stored `model.json` that does not load is a stored file that cannot be read
/// (exit code 7), named as the file, not invalid input at a path inside a file the
/// caller never gave (exit code 1).
#[test]
fn replay_of_a_stored_model_that_does_not_load_is_an_io_failure() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let path = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("model.json");
    let model = std::fs::read_to_string(&path).unwrap();
    for broken in ["{}", "{\"format\": \"1.0\""] {
        std::fs::write(&path, broken).unwrap();
        let failure = replay_stored(&registry, &store, &id).unwrap_err();
        assert_eq!(failure.class, FailureClass::Io, "{broken}");
        assert_eq!(failure.diagnostics.len(), 1, "{broken}");
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "store.read", "{broken}");
        assert_eq!(line.path.as_deref(), Some("--store"));
        assert_eq!(line.file, Some(path.display().to_string()));
        assert!(line.found.as_deref().is_some_and(|f| !f.is_empty()));
    }
    std::fs::write(&path, &model).unwrap();
    assert!(replay_stored(&registry, &store, &id).is_ok());
}

/// A `store.json` that exists but cannot be read, here a directory, which is one on
/// every target, is refused when the store is opened, before anything is written
/// into it: only a missing one means a store not made yet.
#[test]
fn a_store_json_that_cannot_be_read_is_refused_on_opening() {
    let dir = TempDir::new();
    let root = dir.path().join("store");
    let file = root.join("store.json");
    std::fs::create_dir_all(&file).unwrap();
    let failure = Store::open(&root).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "store.read");
    assert_eq!(
        failure.diagnostics[0].file,
        Some(file.display().to_string())
    );
    assert_eq!(listing(&root), set(&["store.json"]));
}

/// A stored `result.json` that exists but cannot be read, here a directory, is a
/// store that failed (exit code 7), for replay and for a run with or without reuse:
/// only a missing one means the run is not in the store.
#[test]
fn a_stored_result_that_cannot_be_opened_is_an_io_failure() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let response = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let file = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let no_reuse = RunRequest {
        reuse: false,
        ..RunRequest::new()
    };
    for (how, outcome) in [
        ("replay", replay_stored(&registry, &store, &id).map(|_| ())),
        (
            "reuse",
            run_text(&yaml, &RunRequest::new(), &store).map(|_| ()),
        ),
    ] {
        let failure = outcome.expect_err(how);
        assert_eq!(failure.class, FailureClass::Io, "{how}");
        assert_eq!(failure.diagnostics[0].type_name, "store.read", "{how}");
        assert_eq!(
            failure.diagnostics[0].file,
            Some(file.display().to_string()),
            "{how}"
        );
    }
    // Without reuse it runs, and cannot put the run in place: its directory is there
    // without a result that reads, and a stored run is never overwritten.
    let failure = run_text(&yaml, &no_reuse, &store).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    assert_eq!(failure.diagnostics[0].type_name, "store.write");
    assert!(file.is_dir(), "nothing was written over it");
}

/// A `tmp/` that cannot be written is a store that failed (exit code 7), not a
/// directory to retry in forever: only a directory that is there already is skipped.
/// Where the mode binds; a privileged user writes through it, and the run goes
/// through.
#[cfg(unix)]
#[test]
fn a_tmp_that_cannot_be_written_is_an_io_failure() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let store = dir.store();
    run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let tmp = store.root().join("tmp");
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe = tmp.join("probe");
    let mode_binds = std::fs::create_dir(&probe).is_err();
    let _ = std::fs::remove_dir(&probe);
    let outcome = run_text(&drawing_model(", seed: 2"), &RunRequest::new(), &store);
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    if mode_binds {
        let failure = outcome.unwrap_err();
        assert_eq!(failure.class, FailureClass::Io);
        assert_eq!(failure.diagnostics[0].type_name, "store.write");
    } else {
        assert!(outcome.unwrap().result.complete);
    }
}

/// A model and a trace from another run, filed together as this run's: the trace's
/// header names the swapped model, and the two models differ only in their name, so
/// their system hashes and records are the same. Only the result's model hash tells
/// the stored model is not this run's (ADR-0024 §1).
#[test]
fn replay_refuses_the_model_and_trace_of_another_run_filed_together() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let a = run_text(&drawing_model("a, seed: 1"), &RunRequest::new(), &store).unwrap();
    let b = run_text(&drawing_model("b, seed: 1"), &RunRequest::new(), &store).unwrap();
    assert_eq!(
        a.result.provenance.system_hash, b.result.provenance.system_hash,
        "the names are outside the system"
    );
    let a_id = a.result.runs[0].run_id.clone().unwrap();
    let b_id = b.result.runs[0].run_id.clone().unwrap();
    let run_dir = |id: &taktsim_run::RunId| store.root().join("runs").join(id.as_str());
    for name in ["model.json", "trace.takt"] {
        std::fs::copy(run_dir(&a_id).join(name), run_dir(&b_id).join(name)).unwrap();
    }
    let failure = replay_stored(&registry, &store, &b_id).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
    assert!(
        failure.diagnostics[0].message.contains("hashes"),
        "{}",
        failure.diagnostics[0].message
    );
    assert!(replay_stored(&registry, &store, &a_id).is_ok());
}

/// A change to a stored result.
type Edit<'a> = dyn Fn(&mut ResultDocument) + 'a;

/// `--no-reuse` is how a stored run is checked (ADR-0024 §8): the run it makes must
/// give the stored result, not only the stored stream. A stored result whose numbers
/// are not what the run gives, with its stream hash left alone, is exit 2 and is
/// never overwritten.
#[test]
fn no_reuse_compares_the_whole_stored_result() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let id = first.result.runs[0].run_id.clone().unwrap();
    let file = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let no_reuse = RunRequest {
        reuse: false,
        ..RunRequest::new()
    };
    let delivered = first
        .result
        .metrics
        .iter()
        .position(|m| m.name == "delivered(sink)")
        .unwrap();
    let edits: [(&str, &Edit<'_>); 4] = [
        ("metrics", &|d| {
            d.metrics[delivered].values[0].value = Scalar::Integer(5);
        }),
        ("runs", &|d| d.runs[0].events = 1),
        ("runs", &|d| d.runs[0].end_time = "3h".parse().unwrap()),
        ("unreported", &|d| {
            d.unreported.push(Unreported {
                observable: "throughput(sink)".to_owned(),
                reason: "not_computed".to_owned(),
            });
        }),
    ];
    for (key, edit) in edits {
        let mut forged = first.result.clone();
        edit(&mut forged);
        std::fs::write(&file, forged.to_text()).unwrap();
        let failure = run_text(&yaml, &no_reuse, &store).unwrap_err();
        assert_eq!(failure.class, FailureClass::RunFailed, "{key}");
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "run.store_differs", "{key}");
        assert!(
            line.message.contains(&format!("`{key}`")),
            "{}",
            line.message
        );
        assert_eq!(line.path.as_deref(), Some("--no-reuse"));
        assert_ne!(line.found, line.allowed, "{key}");
        // Never overwritten.
        assert_eq!(std::fs::read_to_string(&file).unwrap(), forged.to_text());
        assert_eq!(listing(&store.root().join("tmp")).len(), 0);
    }
    std::fs::write(&file, &first.text).unwrap();
    assert_eq!(run_text(&yaml, &no_reuse, &store).unwrap().text, first.text);
}

/// A `--no-reuse` run that matches the stored run returns the stored bytes, as reuse
/// does: a key this build does not read is kept, and the platform the run was stored
/// on is the only field that may differ (ADR-0024 §3, §8).
#[test]
fn no_reuse_returns_the_stored_bytes() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model(", seed: 1");
    let first = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    let id = first.result.runs[0].run_id.clone().unwrap();
    let file = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let platform = format!("\"platform\": \"{}\"", first.result.provenance.platform);
    let other = if first.result.provenance.platform == "aarch64-macos" {
        "x86_64-windows"
    } else {
        "aarch64-macos"
    };
    let stored = first
        .text
        .replace(&platform, &format!("\"platform\": \"{other}\""))
        .replacen("{\n", "{\n  \"later\": 1,\n", 1);
    assert_ne!(stored, first.text);
    std::fs::write(&file, &stored).unwrap();
    let no_reuse = RunRequest {
        reuse: false,
        ..RunRequest::new()
    };
    let again = run_text(&yaml, &no_reuse, &store).unwrap();
    assert!(!again.reused);
    assert_eq!(again.text, stored);
    assert_eq!(again.result.provenance.platform, other);
}

/// A store is created only where its own files can do no harm: its `.gitignore` of
/// `*` in a directory of models would hide them from version control (principle 1),
/// and beside a `.gitignore` already there its runs would not be ignored. A directory
/// that is neither new, empty, nor a store is refused, exit 7, and left as it was.
#[test]
fn a_directory_that_is_not_a_store_is_not_made_one() {
    let dir = TempDir::new();
    let yaml = drawing_model(", seed: 1");
    for (name, files) in [
        ("models", &["m.yaml"][..]),
        ("ignores", &[".gitignore"][..]),
        ("both", &[".gitignore", "m.yaml"][..]),
    ] {
        let root = dir.path().join(name);
        std::fs::create_dir_all(&root).unwrap();
        for file in files {
            std::fs::write(root.join(file), "kept\n").unwrap();
        }
        let failure =
            run_text(&yaml, &RunRequest::new(), &Store::open(&root).unwrap()).expect_err(name);
        assert_eq!(failure.class, FailureClass::Io, "{name}");
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "store.not_a_store", "{name}");
        assert_eq!(line.path.as_deref(), Some("--store"));
        assert!(line.found.as_deref().unwrap().contains(files[0]), "{name}");
        assert_eq!(line.example, None, "exit 7 has no example");
        assert_eq!(listing(&root), set(files), "{name}: nothing written");
        for file in files {
            assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), "kept\n");
        }
    }
    // A new directory, an empty one, and one an interrupted first write left.
    let interrupted = dir.path().join("interrupted");
    std::fs::create_dir_all(interrupted.join("runs")).unwrap();
    std::fs::create_dir_all(interrupted.join("tmp")).unwrap();
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    for root in [dir.path().join("new"), empty, interrupted] {
        let store = Store::open(&root).unwrap();
        run_text(&yaml, &RunRequest::new(), &store).unwrap();
        assert_eq!(
            listing(&root),
            set(&[".gitignore", "runs", "store.json", "tmp"])
        );
        // A store with files of its own and of a person's stays a store.
        std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
        assert!(run_text(&yaml, &RunRequest::new(), &store).unwrap().reused);
        let other = drawing_model(", seed: 2");
        assert!(!run_text(&other, &RunRequest::new(), &store).unwrap().reused);
    }
}

/// The store's own files are written on the first write and never again: a person
/// may change them, say to keep runs under version control, and a later run leaves
/// that alone (ADR-0024 §8).
#[test]
fn a_store_writes_its_own_files_once() {
    let dir = TempDir::new();
    let store = dir.store();
    run_text(&drawing_model(", seed: 1"), &RunRequest::new(), &store).unwrap();
    let root = store.root();
    let ignore = "*\n!runs/\n";
    let format = "{\"store_format\": 1, \"later\": true}\n";
    std::fs::write(root.join(".gitignore"), ignore).unwrap();
    std::fs::write(root.join("store.json"), format).unwrap();
    let store = Store::open(root).unwrap();
    run_text(&drawing_model(", seed: 2"), &RunRequest::new(), &store).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join(".gitignore")).unwrap(),
        ignore
    );
    assert_eq!(
        std::fs::read_to_string(root.join("store.json")).unwrap(),
        format
    );
}

// M14b: listing, removing and running without traces (ADR-0033 §6, §7).

/// A terminating model whose seed 6 delivers nothing and ends with one unit inside,
/// while seeds 1 and 2 deliver their one unit each (the model of
/// `censored_counts_the_units_inside_a_run_that_delivered_nothing`).
const RARE: &str = "format: \"1.0\"\nmodel: {name: rare}\nexperiment: {type: terminating, horizon: 30min}\n\
                    components:\n\
                    - {id: source, type: Source, interarrival: {dist: exponential, mean: 30min}}\n\
                    - {id: cut, type: Machine, cycle_time: 10min}\n\
                    - {id: sink, type: Sink}\n\
                    flow: [[source, cut, sink]]\nobserve: [\"lead_time(sink)\"]\n";

/// A line whose buffer fills, with this experiment (ADR-0026 §7).
fn fill(experiment: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: fill, seed: 1}}\nexperiment: {experiment}\n\
         components:\n\
         \x20 - {{id: source, type: Source, interarrival: 1min}}\n\
         \x20 - {{id: buffer, type: Buffer, capacity: 120 parts}}\n\
         \x20 - {{id: press, type: Machine, cycle_time: {{dist: lognormal, mean: 2min, sigma: 0.3}}}}\n\
         \x20 - {{id: sink, type: Sink}}\n\
         flow:\n  - [source, buffer, press, sink]\n"
    )
}

const MSER5: &str = "{type: steady_state, horizon: 12h, warm_up: {detect: mser5}}";
const FIXED: &str = "{type: steady_state, horizon: 8h, warm_up: 2h}";

#[allow(clippy::unwrap_used)] // Test helper.
fn run_seeds(yaml: &str, seeds: &[u64], store: &Store) -> taktsim_run::RunResponse {
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    run_text(yaml, &request, store).unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn run_without_traces(
    yaml: &str,
    seeds: &[u64],
    reuse: bool,
    store: &Store,
) -> taktsim_run::RunResponse {
    let request = RunRequest {
        seeds,
        reuse,
        no_traces: true,
        ..RunRequest::new()
    };
    run_text(yaml, &request, store).unwrap()
}

fn run_ids(response: &taktsim_run::RunResponse) -> Vec<RunId> {
    response
        .result
        .runs
        .iter()
        .filter_map(|run| run.run_id.clone())
        .collect()
}

fn trace_file(store: &Store, id: &RunId) -> std::path::PathBuf {
    store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("trace.takt")
}

#[allow(clippy::unwrap_used)] // Test helper.
fn experiment_of(response: &taktsim_run::RunResponse) -> StoredId {
    StoredId::Experiment(response.result.experiment_id.clone().unwrap())
}

#[allow(clippy::unwrap_used)] // Test helper.
fn types(failure: &taktsim_run::Failure) -> Vec<&str> {
    failure
        .diagnostics
        .iter()
        .map(|line| line.type_name.as_str())
        .collect()
}

/// A run's id is a function of its model, seed and versions, and the store only
/// caches: a removed run is computed again, to the same bytes (ADR-0033 §6).
#[test]
fn a_removed_run_runs_again_to_the_same_bytes() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_seeds(&drawing_model(""), &[3], &store);
    let [id] = run_ids(&first).try_into().unwrap();
    let run_dir = store.root().join("runs").join(id.as_str());
    let result = std::fs::read(run_dir.join("result.json")).unwrap();
    let trace = std::fs::read(run_dir.join("trace.takt")).unwrap();
    let model = std::fs::read(run_dir.join("model.json")).unwrap();
    let removal = remove_from_store(&store, &[StoredId::Run(id.clone())]).unwrap();
    assert_eq!(removal.removal.removed.runs, std::slice::from_ref(&id));
    assert_eq!(
        removal.removal.bytes,
        u64::try_from(result.len() + trace.len() + model.len()).unwrap()
    );
    assert!(!run_dir.exists());
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
    let again = run_seeds(&drawing_model(""), &[3], &store);
    assert!(!again.reused);
    assert_eq!(std::fs::read(run_dir.join("result.json")).unwrap(), result);
    assert_eq!(std::fs::read(run_dir.join("trace.takt")).unwrap(), trace);
    // Removing it twice: the second time it is unknown.
    remove_from_store(&store, &[StoredId::Run(id.clone())]).unwrap();
    let twice = remove_from_store(&store, &[StoredId::Run(id)]).unwrap_err();
    assert_eq!(twice.class, FailureClass::Invalid);
    assert_eq!(types(&twice), ["store.unknown_id"]);
    // No example: following an id the store holds would remove a run nobody named
    // (ADR-0052 §3).
    assert_eq!(twice.diagnostics[0].example, None);
}

/// R1: a run an experiment counts is refused, naming the experiment, and stays.
#[test]
fn a_run_in_an_experiment_is_not_removed() {
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = run_seeds(&drawing_model(""), &[1, 2], &store);
    let ids = run_ids(&experiment);
    let refused = remove_from_store(&store, &[StoredId::Run(ids[0].clone())]).unwrap_err();
    assert_eq!(refused.class, FailureClass::Invalid);
    assert_eq!(types(&refused), ["store.run_in_experiment"]);
    let line = &refused.diagnostics[0];
    assert_eq!(line.path.as_deref(), Some("<id>"));
    let exp = experiment_of(&experiment).to_string();
    assert!(line.message.contains(&exp), "{}", line.message);
    assert_eq!(
        line.example.as_deref(),
        Some(format!("taktsim store remove {exp}").as_str())
    );
    assert!(store.root().join("runs").join(ids[0].as_str()).is_dir());
    // Named together with its experiment, it goes with it.
    let both = remove_from_store(
        &store,
        &[StoredId::Run(ids[0].clone()), experiment_of(&experiment)],
    )
    .unwrap();
    assert_eq!(both.removal.removed.runs.len(), 2);
    assert_eq!(list_store(&store).unwrap().runs, []);
}

/// The ten runs of an MSER-5 pilot belong to their experiment (ADR-0030): listed on
/// its entry, refused alone, and removed with it.
#[test]
fn a_pilot_run_belongs_to_its_experiment() {
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = run_seeds(&fill(MSER5), &[1, 2], &store);
    assert_eq!(listing(&store.root().join("runs")).len(), 12);
    let listed = list_store(&store).unwrap();
    assert_eq!(listed.runs, []);
    let [entry] = listed.experiments.as_slice() else {
        panic!("one experiment: {listed:?}")
    };
    assert_eq!(
        (entry.runs, entry.pilot_runs, entry.traces_kept),
        (2, 10, 2)
    );
    let counted: BTreeSet<String> = run_ids(&experiment)
        .iter()
        .map(ToString::to_string)
        .collect();
    let pilot = listing(&store.root().join("runs"))
        .into_iter()
        .find(|name| !counted.contains(name))
        .unwrap();
    let refused = remove_from_store(&store, &[StoredId::Run(pilot.parse().unwrap())]).unwrap_err();
    assert_eq!(types(&refused), ["store.run_in_experiment"]);
    let removed = remove_from_store(&store, &[experiment_of(&experiment)]).unwrap();
    assert_eq!(removed.removal.removed.runs.len(), 12);
    assert_eq!(removed.removal.bytes, entry.bytes);
    assert_eq!(listing(&store.root().join("runs")).len(), 0);
}

/// Two experiments that share a run: removing one keeps the shared run, and says so.
#[test]
fn removing_an_experiment_keeps_shared_runs() {
    let dir = TempDir::new();
    let store = dir.store();
    let a = run_seeds(&drawing_model(""), &[1, 2], &store);
    let b = run_seeds(&drawing_model(""), &[2, 3], &store);
    let (a_ids, b_ids) = (run_ids(&a), run_ids(&b));
    assert_eq!(a_ids[1], b_ids[0]);
    let before = list_store(&store).unwrap();
    let a_entry = before
        .experiments
        .iter()
        .find(|e| Some(&e.experiment_id) == a.result.experiment_id.as_ref())
        .unwrap();
    let removal = remove_from_store(&store, &[experiment_of(&a)])
        .unwrap()
        .removal;
    assert_eq!(removal.removed.runs, [a_ids[0].clone()]);
    assert_eq!(removal.removed.experiments.len(), 1);
    assert_eq!(removal.kept.len(), 1);
    assert_eq!(removal.kept[0].run_id, a_ids[1]);
    assert_eq!(
        removal.kept[0].experiments,
        [b.result.experiment_id.clone().unwrap()]
    );
    assert_eq!(removal.bytes, a_entry.bytes);
    assert!(
        removal
            .to_text()
            .contains("\"reason\": \"belongs_to_experiment\"")
    );
    let after = list_store(&store).unwrap();
    assert_eq!(after.experiments.len(), 1);
    assert!(store.root().join("runs").join(a_ids[1].as_str()).is_dir());
    // `store show` gives the remaining document byte for byte.
    let shown = show_stored(&store, &experiment_of(&b)).unwrap();
    assert_eq!(shown.text, b.text);
}

/// One seed is one run (ADR-0025 §4), and its result carries the experiment id over
/// that one run (ADR-0024 §8). `store show` and `store remove` take that id as the
/// run, as they take the run id (issue #181, finding 25): before, both refused it
/// with `store.unknown_id`, blaming "an experiment cut short".
#[test]
fn a_one_seed_runs_experiment_id_names_its_run() {
    let dir = TempDir::new();
    let store = dir.store();
    let one = run_seeds(&drawing_model(""), &[3], &store);
    let [id] = run_ids(&one).try_into().unwrap();
    let experiment = experiment_of(&one);
    // Shown byte for byte, as `run` printed it and as its run id shows it.
    let shown = show_stored(&store, &experiment).unwrap();
    assert_eq!(shown.text, one.text);
    assert_eq!(
        shown,
        show_stored(&store, &StoredId::Run(id.clone())).unwrap()
    );
    // No experiment document is written for it: the store holds the run only.
    assert!(!store.root().join("experiments").exists());
    assert_eq!(list_store(&store).unwrap().experiments.len(), 0);
    // The run in an experiment of two seeds is refused through this id too, as through
    // its run id.
    let two = run_seeds(&drawing_model(""), &[3, 4], &store);
    let refused = remove_from_store(&store, std::slice::from_ref(&experiment)).unwrap_err();
    assert_eq!(types(&refused), ["store.run_in_experiment"]);
    // It names the id as typed, and the run it names.
    let line = &refused.diagnostics[0];
    assert_eq!(line.found.as_deref(), Some(experiment.to_string().as_str()));
    assert!(
        line.message
            .contains(&format!("run {id}, which {experiment} names, belongs")),
        "{}",
        line.message
    );
    remove_from_store(&store, &[experiment_of(&two)]).unwrap();
    // Removed through it: the run goes, listed as a run, and no experiment is named.
    let _ = run_seeds(&drawing_model(""), &[3], &store);
    let removal = remove_from_store(&store, std::slice::from_ref(&experiment)).unwrap();
    assert_eq!(removal.removal.removed.runs, std::slice::from_ref(&id));
    assert_eq!(removal.removal.removed.experiments, []);
    assert!(!store.root().join("runs").join(id.as_str()).exists());
    // Once the run is gone, the id names nothing.
    let gone = show_stored(&store, &experiment).unwrap_err();
    assert_eq!(types(&gone), ["store.unknown_id"]);
}

/// A model that draws nothing is one run whatever it states (ADR-0025 §4), so no
/// experiment document can be filed under its one-run id even with a precision target:
/// `store show` takes that id as the run (issue #181, finding 25; review of #188).
#[test]
fn a_one_run_id_of_a_model_that_draws_nothing_names_its_run_despite_a_target() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = exact_model("").replacen(
        "horizon: 1h}",
        "horizon: 1h, precision: {\"throughput(sink)\": 2%}}",
        1,
    );
    assert!(yaml.contains("precision"));
    let one = run_text(&yaml, &RunRequest::new(), &store).unwrap();
    assert_eq!(one.result.runs.len(), 1);
    let experiment = experiment_of(&one);
    assert_eq!(show_stored(&store, &experiment).unwrap().text, one.text);
}

/// A run two experiments share, named with only one of them, is refused: the other
/// experiment still counts it.
#[test]
fn a_shared_run_named_with_one_experiment_is_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    let a = run_seeds(&drawing_model(""), &[1, 2], &store);
    let b = run_seeds(&drawing_model(""), &[2, 3], &store);
    let shared = run_ids(&a)[1].clone();
    let before = list_store(&store).unwrap();
    let refused =
        remove_from_store(&store, &[StoredId::Run(shared.clone()), experiment_of(&a)]).unwrap_err();
    assert_eq!(types(&refused), ["store.run_in_experiment"]);
    let b_id = experiment_of(&b).to_string();
    assert!(
        refused.diagnostics[0].message.contains(&b_id),
        "{}",
        refused.diagnostics[0].message
    );
    assert!(
        !refused.diagnostics[0]
            .message
            .contains(&experiment_of(&a).to_string())
    );
    assert_eq!(list_store(&store).unwrap(), before);
}

/// Every id is checked before anything moves: one unknown or refused id, and nothing
/// is removed; each is reported.
#[test]
fn nothing_is_removed_if_one_id_is_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    let lone = run_seeds(&drawing_model(""), &[9], &store);
    let experiment = run_seeds(&drawing_model(""), &[1, 2], &store);
    let unknown: StoredId = format!("taktsim-core-{}", "0".repeat(64)).parse().unwrap();
    let before = list_store(&store).unwrap();
    let failure = remove_from_store(
        &store,
        &[
            StoredId::Run(run_ids(&lone)[0].clone()),
            StoredId::Run(run_ids(&experiment)[0].clone()),
            unknown,
        ],
    )
    .unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    let mut found = types(&failure);
    found.sort_unstable();
    assert_eq!(found, ["store.run_in_experiment", "store.unknown_id"]);
    assert_eq!(list_store(&store).unwrap(), before);
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
}

fn select(loose: bool, model_hash: Option<ModelHash>) -> RemoveRequest<'static> {
    RemoveRequest {
        ids: &[],
        loose,
        model_hash,
        dry_run: false,
    }
}

/// `loose` takes every run that belongs to no experiment and no other, `model_hash` the
/// experiments and runs of one model, both together that model's loose runs; a dry run
/// says the same and removes nothing (issue #181, finding 27).
#[test]
fn a_removal_by_selection_takes_what_the_listing_shows() {
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = run_seeds(&drawing_model(""), &[1, 2], &store);
    let loose = run_seeds(&drawing_model(""), &[7], &store);
    let exact = run_seeds(&exact_model(""), &[], &store);
    let hash = experiment.result.provenance.model_hash;
    let other = exact.result.provenance.model_hash;
    let before = list_store(&store).unwrap();
    let removed = |request: &RemoveRequest<'_>| {
        let dry = RemoveRequest {
            dry_run: true,
            ..*request
        };
        let removal = remove_selected(&store, &dry).unwrap().removal;
        assert!(removal.dry_run);
        assert_eq!(list_store(&store).unwrap(), before, "a dry run");
        removal
    };

    let both = removed(&select(true, None));
    let mut lone = [run_ids(&loose), run_ids(&exact)].concat();
    lone.sort();
    assert_eq!(both.removed.runs, lone);
    assert_eq!(both.removed.experiments, []);
    assert_eq!(both.store, store.root().display().to_string());
    let one = removed(&select(true, Some(hash)));
    assert_eq!(one.removed.runs, run_ids(&loose));
    assert_eq!(one.removed.experiments, []);
    let model = removed(&select(false, Some(hash)));
    assert_eq!(
        model.removed.experiments,
        [experiment.result.experiment_id.clone().unwrap()]
    );
    let mut all = [run_ids(&experiment), run_ids(&loose)].concat();
    all.sort();
    assert_eq!(model.removed.runs, all);
    // An id named beside a selection goes too, once.
    let ids = [
        experiment_of(&experiment),
        StoredId::Run(run_ids(&loose)[0].clone()),
    ];
    let named = removed(&RemoveRequest {
        ids: &ids,
        ..select(true, None)
    });
    assert_eq!(named.removed.experiments.len(), 1);
    assert_eq!(named.removed.runs.len(), 4);

    // The same request, done: the bytes it said, and only what it said.
    let response = remove_selected(&store, &select(false, Some(hash))).unwrap();
    assert_eq!(
        response.removal,
        Removal {
            dry_run: false,
            ..model
        }
    );
    let after = list_store(&store).unwrap();
    assert_eq!(after.experiments, []);
    assert_eq!(after.runs.len(), 1);
    assert_eq!(after.runs[0].model_hash, other);
    // Nothing left to select is no error.
    let again = remove_selected(&store, &select(false, Some(hash))).unwrap();
    assert_eq!(again.removal.removed, Removed::default());
    assert_eq!(again.warnings, []);
}

/// An experiment whose document does not read may own any run that looks loose, so a
/// selection refuses, whichever it is, and an id still works. A stray directory that is
/// no experiment's owns nothing.
#[test]
fn a_selection_refuses_a_store_with_an_unreadable_experiment() {
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = run_seeds(&drawing_model(""), &[1, 2], &store);
    std::fs::create_dir_all(store.root().join("experiments").join("stray")).unwrap();
    let hash = experiment.result.provenance.model_hash;
    let none = remove_selected(&store, &select(true, None)).unwrap();
    assert_eq!(none.removal.removed, Removed::default());
    let id = experiment_of(&experiment);
    let document = store
        .root()
        .join("experiments")
        .join(id.to_string())
        .join("result.json");
    std::fs::write(&document, "{").unwrap();
    let before = list_store(&store).unwrap();
    assert_eq!(before.runs.len(), 2, "its runs look loose");
    for request in [
        select(true, None),
        select(false, Some(hash)),
        select(true, Some(hash)),
    ] {
        let refused = remove_selected(&store, &request).unwrap_err();
        assert_eq!(refused.class, FailureClass::Io);
        assert_eq!(types(&refused), ["store.unreadable_experiment"]);
        assert!(refused.diagnostics[0].message.contains(&id.to_string()));
        assert_eq!(list_store(&store).unwrap(), before);
    }
    remove_from_store(&store, &[id]).unwrap();
    let removal = remove_selected(&store, &select(true, None))
        .unwrap()
        .removal;
    assert_eq!(removal.removed.runs.len(), 2);
}

/// A selection in a directory with no store finds nothing, says there is none, and
/// makes none.
#[test]
fn a_selection_where_there_is_no_store_warns_and_makes_none() {
    let dir = TempDir::new();
    let store = Store::open(&dir.path().join("none")).unwrap();
    let response = remove_selected(&store, &select(true, None)).unwrap();
    assert_eq!(response.removal.removed, Removed::default());
    assert_eq!(response.warnings[0].type_name, "store.none_here");
    assert!(!store.root().exists());
}

/// A run whose directory was deleted by hand is counted as missing in the listing of the
/// experiment that counts it (issue #181, finding 32), and the same request runs it again.
#[test]
fn a_run_deleted_by_hand_is_missing_in_the_listing() {
    let dir = TempDir::new();
    let store = dir.store();
    let experiment = run_seeds(&drawing_model(""), &[1, 2, 3], &store);
    assert_eq!(list_store(&store).unwrap().experiments[0].runs_missing, 0);
    let gone = store
        .root()
        .join("runs")
        .join(run_ids(&experiment)[1].as_str());
    std::fs::remove_dir_all(&gone).unwrap();
    let listed = list_store(&store).unwrap().experiments[0].clone();
    assert_eq!(
        (listed.runs, listed.runs_missing, listed.traces_kept),
        (3, 1, 2)
    );
    let again = run_seeds(&drawing_model(""), &[1, 2, 3], &store);
    assert_eq!(
        (again.runs_reused, again.runs_kept, again.reused),
        (2, 3, false)
    );
    assert_eq!(list_store(&store).unwrap().experiments[0].runs_missing, 0);
}

/// How many runs of a result were reused and how many the store keeps (issue #181,
/// findings 29 and 31).
#[test]
fn a_response_counts_the_runs_reused_and_kept() {
    let dir = TempDir::new();
    let store = dir.store();
    let counts = |r: &taktsim_run::RunResponse| (r.runs_reused, r.runs_kept, r.reused);
    let yaml = drawing_model("");
    assert_eq!(counts(&run_seeds(&yaml, &[1], &store)), (0, 1, false));
    assert_eq!(counts(&run_seeds(&yaml, &[1], &store)), (1, 1, true));
    assert_eq!(counts(&run_seeds(&yaml, &[1, 2, 3], &store)), (1, 3, false));
    assert_eq!(counts(&run_seeds(&yaml, &[1, 2, 3], &store)), (3, 3, true));
    // A limit stops each of these before its end, so nothing is kept.
    for seeds in [&[8][..], &[8, 9]] {
        let request = RunRequest {
            seeds,
            max_events: Some(3),
            ..RunRequest::new()
        };
        let partial = run_text(&yaml, &request, &store).unwrap();
        assert_eq!(counts(&partial), (0, 0, false), "{seeds:?}");
    }
}

/// A result names each run's trace file; where the store does not hold one, `show_stored`
/// and the response of a run say how many (issue #181, finding 28).
#[test]
fn a_result_whose_traces_are_not_in_the_store_says_so() {
    let dir = TempDir::new();
    let store = dir.store();
    let yaml = drawing_model("");
    let bare = run_without_traces(&yaml, &[1, 2], true, &store);
    assert_eq!(bare.traces_missing, 2);
    // Reused without the option, they are missing all the same.
    let mixed = run_seeds(&yaml, &[1, 2, 3], &store);
    assert_eq!(mixed.traces_missing, 2);
    let shown = show_stored(&store, &experiment_of(&mixed)).unwrap();
    assert_eq!(shown.text, mixed.text);
    let [warning] = shown.warnings.as_slice() else {
        panic!("one warning: {:?}", shown.warnings);
    };
    assert_eq!(warning.type_name, "store.traces_missing");
    assert!(
        warning.message.contains("2 of the 3 runs"),
        "{}",
        warning.message
    );
    // What the warning says to do puts them back.
    let request = RunRequest {
        seeds: &[1, 2, 3],
        reuse: false,
        ..RunRequest::new()
    };
    assert_eq!(run_text(&yaml, &request, &store).unwrap().traces_missing, 0);
    assert_eq!(
        show_stored(&store, &experiment_of(&mixed))
            .unwrap()
            .warnings,
        []
    );
}

/// An id asked of a store that holds nothing has no example to offer: `allowed` says so,
/// and the line names the store (ADR-0052 §3; issue #181, finding 26).
#[test]
fn an_unknown_id_in_an_empty_store_offers_no_id() {
    let dir = TempDir::new();
    let store = Store::open(&dir.path().join("none")).unwrap();
    for id in [
        format!("taktsim-core-{}", "0".repeat(64)),
        format!("exp-{}", "0".repeat(64)),
    ] {
        let id: StoredId = id.parse().unwrap();
        for failure in [
            show_stored(&store, &id).unwrap_err(),
            remove_from_store(&store, std::slice::from_ref(&id)).unwrap_err(),
        ] {
            let line = &failure.diagnostics[0];
            assert_eq!(line.type_name, "store.unknown_id");
            assert_eq!(line.example, None);
            let allowed = line.allowed.as_deref().unwrap();
            assert!(allowed.ends_with("this store holds none, so run a model first"));
            assert_eq!(line.store, Some(store.root().display().to_string()));
        }
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The store keeps no time, and a listing reads none: a copy of a store, whose files
/// all have other times, lists the same but for where it is (ADR-0033 §6).
#[test]
fn a_listing_has_no_time() {
    let dir = TempDir::new();
    let store = dir.store();
    run_seeds(&drawing_model(""), &[1, 2], &store);
    run_seeds(&exact_model(""), &[], &store);
    run_without_traces(&drawing_model(""), &[7], true, &store);
    let copy = dir.path().join("copy");
    copy_dir(store.root(), &copy);
    let listed = list_store(&store).unwrap();
    let of_copy = list_store(&Store::open(&copy).unwrap()).unwrap();
    assert_eq!(of_copy.store, copy.display().to_string());
    let text = listed.to_text();
    let same = StoreListing {
        store: listed.store,
        ..of_copy
    };
    assert_eq!(same.to_text(), text);
    for word in ["time\"", "modified", "created", "date"] {
        let keys: Vec<&str> = text
            .lines()
            .filter(|line| line.contains(word) && !line.contains("\"end_time\""))
            .collect();
        assert_eq!(keys, [] as [&str; 0], "{word}");
    }
    // A store that does not exist lists as empty, says so, and is not made.
    let missing = Store::open(&dir.path().join("none")).unwrap();
    let nothing = list_store(&missing).unwrap();
    assert_eq!(
        nothing,
        StoreListing {
            store: dir.path().join("none").display().to_string(),
            ..StoreListing::default()
        }
    );
    assert!(!nothing.exists);
    assert_eq!(nothing.warnings()[0].type_name, "store.none_here");
    assert_eq!(nothing.warnings()[0].store, Some(nothing.store.clone()));
    assert!(!dir.path().join("none").exists());
}

/// Entries are ordered by model name, model hash, seed (runs) and id, which is
/// unique, so no two tie and the listing is a function of the store.
#[test]
fn listing_order_ends_with_the_id() {
    let dir = TempDir::new();
    let store = dir.store();
    for seed in [5, 3, 4] {
        run_seeds(&drawing_model(""), &[seed], &store);
    }
    run_seeds(&exact_model(""), &[], &store);
    run_seeds(&exact_model(", seed: 1"), &[], &store);
    run_seeds(
        &drawing_model(", seed: 1").replace("name: test", "name: another"),
        &[2],
        &store,
    );
    run_seeds(&drawing_model(""), &[11, 12], &store);
    run_seeds(
        &drawing_model("").replace("name: test", "name: another"),
        &[7, 8],
        &store,
    );
    std::fs::create_dir_all(store.root().join("runs").join("not-an-id")).unwrap();
    let listed = list_store(&store).unwrap();
    assert_eq!(listed.runs.len(), 6);
    let keys: Vec<_> = listed
        .runs
        .iter()
        .map(|r| {
            (
                r.model_name.clone(),
                r.model_hash.to_string(),
                r.seed,
                r.run_id.clone(),
            )
        })
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(keys, sorted);
    assert_eq!(listed.runs[0].model_name, "another");
    let seeds: Vec<Option<u64>> = listed
        .runs
        .iter()
        .filter(|r| r.model_name == "test" && r.seed.is_some())
        .map(|r| r.seed)
        .collect();
    assert_eq!(seeds, [Some(3), Some(4), Some(5)]);
    let experiments: Vec<_> = listed
        .experiments
        .iter()
        .map(|e| {
            (
                e.model_name.clone(),
                e.model_hash.to_string(),
                e.experiment_id.clone(),
            )
        })
        .collect();
    let mut sorted = experiments.clone();
    sorted.sort();
    assert_eq!(experiments, sorted);
    assert_eq!(experiments.len(), 2);
    assert_eq!(listed.unreadable.len(), 1);
    assert_eq!(listed.unreadable[0].path, "runs/not-an-id");
    // Read back, it is the same listing.
    let text = listed.to_text();
    let read: StoreListing = taktsim_model::decode_str(&text, taktsim_model::Format::Json).unwrap();
    assert_eq!(read, listed);
}

/// `runs[].trace` describes the trace whether or not the store holds it, so the
/// flag changes no byte of a result and no id: one run, a terminating experiment and
/// a fixed-warm-up one (ADR-0033 §7).
#[test]
fn no_traces_gives_the_same_result_bytes() {
    for (yaml, seeds) in [
        (drawing_model(""), vec![4]),
        (drawing_model(""), vec![1, 2, 3]),
        (fill(FIXED), vec![1, 2]),
    ] {
        let dir = TempDir::new();
        let with = dir.store();
        let without = Store::open(&dir.path().join("without")).unwrap();
        let kept = run_seeds(&yaml, &seeds, &with);
        let bare = run_without_traces(&yaml, &seeds, true, &without);
        assert_eq!(bare.text, kept.text, "{seeds:?}");
        assert_eq!(bare.traces_kept_anyway, 0);
        for id in run_ids(&bare) {
            assert!(trace_file(&with, &id).is_file());
            assert!(!trace_file(&without, &id).exists());
            let stored = |store: &Store| {
                std::fs::read(
                    store
                        .root()
                        .join("runs")
                        .join(id.as_str())
                        .join("result.json"),
                )
                .unwrap()
            };
            assert_eq!(stored(&without), stored(&with));
        }
    }
}

/// `--no-reuse` runs again, compares, and puts the missing trace in place; with
/// `--no-traces` too, it does not.
#[test]
fn no_reuse_gives_the_trace_back() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_without_traces(&drawing_model(""), &[5], true, &store);
    let [id] = run_ids(&first).try_into().unwrap();
    assert!(!trace_file(&store, &id).exists());
    // Reused, it stays without.
    let reused = run_seeds(&drawing_model(""), &[5], &store);
    assert!(reused.reused);
    assert!(!trace_file(&store, &id).exists());
    run_without_traces(&drawing_model(""), &[5], false, &store);
    assert!(!trace_file(&store, &id).exists());
    let request = RunRequest {
        seeds: &[5],
        reuse: false,
        ..RunRequest::new()
    };
    let back = run_text(&drawing_model(""), &request, &store).unwrap();
    assert_eq!(back.text, first.text);
    assert!(trace_file(&store, &id).is_file());
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
    let listed = list_store(&store).unwrap();
    assert!(listed.runs[0].trace_kept);
}

/// A trace given back is the file the run first wrote, byte for byte.
#[test]
fn a_trace_given_back_has_the_same_file_hash() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_seeds(&drawing_model(""), &[6], &store);
    let [id] = run_ids(&first).try_into().unwrap();
    let path = trace_file(&store, &id);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let request = RunRequest {
        seeds: &[6],
        reuse: false,
        ..RunRequest::new()
    };
    run_text(&drawing_model(""), &request, &store).unwrap();
    assert_eq!(
        ModelHash::of(&std::fs::read(&path).unwrap()),
        ModelHash::of(&bytes)
    );
    assert!(replay_stored(&standard().unwrap(), &store, &id).is_ok());
}

/// A stored run whose result is not what the run gives gets no trace back from
/// `--no-reuse`: the comparison fails first, and the trace stays out of the store.
#[test]
fn a_run_that_differs_gets_no_trace_back() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_without_traces(&drawing_model(""), &[8], true, &store);
    let [id] = run_ids(&first).try_into().unwrap();
    let result = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    let text = std::fs::read_to_string(&result).unwrap();
    let changed = text.replacen(
        "\"stop_reason\": \"horizon\"",
        "\"stop_reason\": \"idle\"",
        1,
    );
    assert_ne!(changed, text);
    std::fs::write(&result, changed).unwrap();
    let request = RunRequest {
        seeds: &[8],
        reuse: false,
        ..RunRequest::new()
    };
    let failure = run_text(&drawing_model(""), &request, &store).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(types(&failure), ["run.store_differs"]);
    assert!(!trace_file(&store, &id).exists());
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);
}

/// Only `store remove` removes: `--no-traces` leaves a trace already stored, reused
/// or run again.
#[test]
fn no_traces_never_removes_a_kept_trace() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_seeds(&drawing_model(""), &[1, 2], &store);
    for reuse in [true, false] {
        run_without_traces(&drawing_model(""), &[1, 2], reuse, &store);
        for id in run_ids(&first) {
            assert!(trace_file(&store, &id).is_file(), "reuse {reuse}");
        }
    }
}

/// W1: a warm-up MSER-5 detects reads every run's trace, so `--no-traces` is refused
/// at the flag before anything runs (ADR-0033 §7).
#[test]
fn no_traces_with_a_detected_warm_up_is_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    for seeds in [vec![1], vec![1, 2]] {
        let request = RunRequest {
            seeds: &seeds,
            no_traces: true,
            ..RunRequest::new()
        };
        let failure = run_text(&fill(MSER5), &request, &store).unwrap_err();
        assert_eq!(failure.class, FailureClass::Invalid);
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "run.no_traces_with_detected_warm_up");
        assert_eq!(line.path.as_deref(), Some("--no-traces"));
        assert_eq!(line.example.as_deref(), Some("warm_up: 2h"));
        assert!(line.message.contains("warm_up.length"), "{}", line.message);
    }
    // Nothing ran: the store was not even made.
    assert!(!store.root().exists());
    // The example is a warm-up the flag takes.
    let fixed = fill(MSER5).replace("{detect: mser5}", "2h");
    let request = RunRequest {
        seeds: &[1, 2],
        no_traces: true,
        ..RunRequest::new()
    };
    assert!(run_text(&fixed, &request, &store).is_ok());
}

/// Every run stored without its trace has a lead time row or nothing for the units
/// inside to read, so the same experiment runs again from the store alone.
#[test]
fn an_experiment_without_traces_runs_again_without_rerunning() {
    for (yaml, seeds) in [
        (drawing_model(""), vec![1, 2, 3]),
        (fill(FIXED), vec![1, 2]),
        (RARE.to_owned(), vec![1, 2, 6]),
    ] {
        let dir = TempDir::new();
        let store = dir.store();
        let first = run_without_traces(&yaml, &seeds, true, &store);
        let again = run_without_traces(&yaml, &seeds, true, &store);
        assert!(again.reused, "{seeds:?}");
        assert_eq!(again.text, first.text);
        let plain = run_seeds(&yaml, &seeds, &store);
        assert!(plain.reused);
        assert_eq!(plain.text, first.text);
    }
}

/// A run that delivered nothing and ended with units inside has no lead time row to
/// state them; an experiment reads them from its trace, so it keeps it even under
/// `--no-traces`, and the response counts it.
#[test]
fn a_run_that_delivered_nothing_keeps_its_trace() {
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_without_traces(RARE, &[1, 2, 6], true, &store);
    assert_eq!(response.traces_kept_anyway, 1);
    let ids = run_ids(&response);
    let kept: Vec<bool> = ids
        .iter()
        .map(|id| trace_file(&store, id).is_file())
        .collect();
    assert_eq!(kept, [false, false, true]);
    // Run alone, it keeps it too: the same run, which an experiment may need.
    let dir = TempDir::new();
    let store = dir.store();
    let alone = run_without_traces(RARE, &[6], true, &store);
    assert_eq!(alone.traces_kept_anyway, 1);
    assert!(trace_file(&store, &run_ids(&alone)[0]).is_file());
}

/// Issue #181: a run folder that lost its result blocked its seed ("Directory not
/// empty"). The run is computed again and completes the folder; a folder with
/// anything a run does not write is left alone.
#[test]
fn a_run_folder_without_its_result_does_not_block_its_seed() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_seeds(&drawing_model(""), &[7], &store);
    let [id] = run_ids(&first).try_into().unwrap();
    let folder = store.root().join("runs").join(id.as_str());
    let result = folder.join("result.json");
    std::fs::remove_file(&result).unwrap();
    let again = run_seeds(&drawing_model(""), &[7], &store);
    assert_eq!(again.text, first.text);
    assert!(!again.reused && result.is_file() && trace_file(&store, &id).is_file());
    assert_eq!(listing(&store.root().join("tmp")).len(), 0);

    std::fs::remove_file(&result).unwrap();
    std::fs::write(folder.join("notes.txt"), "mine").unwrap();
    let request = RunRequest {
        seeds: &[7],
        ..RunRequest::new()
    };
    let failure = run_text(&drawing_model(""), &request, &store).unwrap_err();
    assert_eq!(types(&failure), ["store.write"]);
    assert!(folder.join("notes.txt").is_file());
}

/// Several callers may find the same run folder without its result at once. Each gets the
/// result, and none deletes what another has stored.
#[test]
fn many_callers_at_once_complete_a_folder_without_its_result() {
    let dir = TempDir::new();
    let store = dir.store();
    let first = run_seeds(&drawing_model(""), &[7], &store);
    let [id] = run_ids(&first).try_into().unwrap();
    let result = store
        .root()
        .join("runs")
        .join(id.as_str())
        .join("result.json");
    for round in 0..20 {
        std::fs::remove_file(&result).unwrap();
        let start = std::sync::Barrier::new(6);
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    start.wait();
                    let response = run_seeds(&drawing_model(""), &[7], &store);
                    assert_eq!(response.text, first.text, "round {round}");
                });
            }
        });
        assert!(result.is_file(), "round {round}");
        assert_eq!(listing(&store.root().join("tmp")).len(), 0);
    }
}
