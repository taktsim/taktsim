//! A stored run played again (ADR-0064 §4): the same recording, block for block, as when
//! the model runs, and its files are checked to belong together first.

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use support::TempDir;
use taktsim_components::{Flow, Registry, standard};
use taktsim_model::{Format, Json, Loader, parse};
use taktsim_run::{
    Failure, FailureClass, ModelSource, Recorder, RecordingRequest, RunId, RunRequest, Store,
    UnstoredRequest, open_stored_run, run, run_unstored,
};

/// Two days: several blocks.
const LINE: &str = "format: \"1.0\"\nmodel: {name: line, seed: 42}\n\
    experiment: {type: terminating, horizon: 2d}\n\
    components:\n\
    - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}\n\
    - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}, mtbf: {dist: exponential, mean: 1h}, mttr: 5min}\n\
    - {id: rack, type: Buffer, capacity: 5 parts}\n\
    - {id: weld, type: Machine, cycle_time: 45s}\n\
    - {id: sink, type: Sink}\n\
    flow: [[source, cut, rack, weld, sink]]\n";

struct Stored {
    _dir: TempDir,
    store: Store,
    registry: Registry<Flow>,
}

#[allow(clippy::unwrap_used)] // Test helper.
impl Stored {
    fn new() -> Self {
        let dir = TempDir::new();
        Self {
            store: dir.store(),
            _dir: dir,
            registry: standard().unwrap(),
        }
    }

    fn run(&self, model: &str) -> RunId {
        let source = ModelSource::Text(model, Format::Yaml);
        let response = run(&self.registry, source, &RunRequest::new(), &self.store).unwrap();
        response.result.runs[0].run_id.clone().unwrap()
    }

    fn trace(&self, id: &RunId) -> PathBuf {
        let runs = self.store.root().join("runs");
        runs.join(id.as_str()).join("trace.takt")
    }

    /// The header, the blocks and the end of its recording.
    fn recording(&self, id: &RunId) -> Result<(Json, Vec<Vec<u8>>, Json), Failure> {
        let stored = open_stored_run(&self.registry, &self.store, id)?;
        let model = stored.model().clone();
        let request = RecordingRequest {
            seed: stored.seed(),
            ..RecordingRequest::default()
        };
        let mut blocks = Vec::new();
        let give = Box::new(|block| blocks.push(block));
        let mut recorder = Recorder::new(&self.registry, &model, &request, give);
        let header = json(recorder.header());
        let result = stored.play(&mut recorder, None);
        let end = json(&recorder.finish(result.as_ref()));
        Ok((header, blocks, end))
    }

    fn refused(&self, id: &RunId) -> (String, FailureClass) {
        let failure = open_stored_run(&self.registry, &self.store, id).unwrap_err();
        (failure.diagnostics[0].type_name.clone(), failure.class)
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn json(bytes: &[u8]) -> Json {
    let text = std::str::from_utf8(bytes).unwrap();
    parse(text, Format::Json).unwrap().to_json()
}

#[test]
fn it_is_recorded_as_when_it_ran() {
    let stored = Stored::new();
    let id = stored.run(LINE);
    let (header, blocks, end) = stored.recording(&id).unwrap();

    let model = Loader::new(stored.registry.catalog())
        .load_str(LINE, Format::Yaml)
        .unwrap();
    let mut again = Vec::new();
    let give = Box::new(|block| again.push(block));
    let request = RecordingRequest::default();
    let mut recorder = Recorder::new(&stored.registry, &model, &request, give);
    let header_again = json(recorder.header());
    let request = UnstoredRequest::default();
    let outcome = run_unstored(&stored.registry, &model, &request, &mut recorder);
    let end_again = json(&recorder.finish(outcome.as_ref()));

    assert_eq!(header, header_again);
    assert_eq!(header["seed"], Json::from(42));
    assert!(blocks.len() > 1);
    assert!(blocks == again, "the blocks differ");
    for part in ["blocks", "time", "complete", "errors"] {
        assert_eq!(end[part], end_again[part], "{part}");
    }
    let opened = open_stored_run(&stored.registry, &stored.store, &id).unwrap();
    assert_eq!(Json::from(opened.lasted().as_secs_f64()), end["time"]);
}

#[test]
fn a_run_that_cannot_be_shown_says_why() {
    let stored = Stored::new();
    let id = stored.run(LINE);
    let unknown: RunId = format!("taktsim-core-{}", "0".repeat(64)).parse().unwrap();
    let invalid = |name: &str| (name.to_owned(), FailureClass::Invalid);
    assert_eq!(stored.refused(&unknown), invalid("store.unknown_id"));

    // The trace of another model's run, then none.
    let other = stored.run(&LINE.replace("name: line", "name: other"));
    std::fs::copy(stored.trace(&other), stored.trace(&id)).unwrap();
    let differs = "run.stored_run_differs".to_owned();
    assert_eq!(stored.refused(&id), (differs, FailureClass::RunFailed));
    std::fs::remove_file(stored.trace(&id)).unwrap();
    assert_eq!(stored.refused(&id), invalid("trace.not_kept"));
}

/// A trace from before a change of the format names the way out.
#[test]
fn a_trace_of_another_version_says_to_run_the_model_again() {
    let stored = Stored::new();
    let id = stored.run(LINE);
    let mut bytes = std::fs::read(stored.trace(&id)).unwrap();
    // The version comes right after the eight bytes that every trace starts with.
    bytes[8..10].copy_from_slice(&3_u16.to_le_bytes());
    std::fs::write(stored.trace(&id), bytes).unwrap();
    let failure = open_stored_run(&stored.registry, &stored.store, &id).unwrap_err();
    assert_eq!(failure.class, FailureClass::Io);
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "trace.format");
    for part in ["trace format version 3", "run its stored model again"] {
        assert!(line.message.contains(part), "{}", line.message);
    }
    let example = line.example.as_deref().unwrap();
    assert!(example.starts_with("taktsim run "), "{example}");
    assert!(example.contains(" --seed 42 --store "), "{example}");
}

/// The second replication of an experiment, and a model that draws nothing.
#[test]
fn a_replication_and_a_run_without_a_seed_are_shown() {
    let stored = Stored::new();
    let request = RunRequest {
        seeds: &[1, 2],
        ..RunRequest::new()
    };
    let source = ModelSource::Text(LINE, Format::Yaml);
    let ran = run(&stored.registry, source, &request, &stored.store).unwrap();
    let second = ran.result.runs[1].run_id.clone().unwrap();
    let (header, _, end) = stored.recording(&second).unwrap();
    assert_eq!(
        (&header["seed"], &end["complete"]),
        (&Json::from(2), &Json::from(true))
    );

    let fixed = "format: \"1.0\"\nmodel: {name: line}\nexperiment: {type: terminating, horizon: 1h}\n\
        components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
        flow: [[source, cut, sink]]\n";
    let (header, _, end) = stored.recording(&stored.run(fixed)).unwrap();
    assert_eq!(
        (&header["seed"], &end["complete"]),
        (&Json::Null, &Json::from(true))
    );
}

/// Damage further on is found when the reader gets there: what was before it is shown.
#[test]
fn a_trace_damaged_further_on_is_shown_up_to_there() {
    let stored = Stored::new();
    let id = stored.run(LINE);
    let whole = stored.recording(&id).unwrap().1;
    let mut bytes = std::fs::read(stored.trace(&id)).unwrap();
    let place = bytes.len() * 2 / 3;
    bytes[place] ^= 0xff;
    std::fs::write(stored.trace(&id), bytes).unwrap();
    let (_, blocks, end) = stored.recording(&id).unwrap();
    assert_eq!(end["complete"], false);
    assert_eq!(end["errors"].as_array().unwrap()[0]["type"], "trace.read");
    assert_eq!(blocks[0], whole[0]);
    assert!(blocks.len() <= whole.len());
}

#[test]
fn it_ends_early_when_asked_to() {
    let stored = Stored::new();
    let id = stored.run(LINE);
    let opened = open_stored_run(&stored.registry, &stored.store, &id).unwrap();
    let model = opened.model().clone();
    let cancel = AtomicBool::new(false);
    let mut blocks = 0;
    let give = Box::new(|_| {
        blocks += 1;
        cancel.store(true, Ordering::Relaxed);
    });
    let request = RecordingRequest::default();
    let mut recorder = Recorder::new(&stored.registry, &model, &request, give);
    opened.play(&mut recorder, Some(&cancel)).unwrap();
    drop(recorder);
    assert_eq!(blocks, 1);
}
