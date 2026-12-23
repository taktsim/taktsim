//! [`run_unstored`] (ADR-0061 §4): the result of [`run`] without a store, and the records
//! of the run to a sink of the caller.

#![allow(clippy::unwrap_used)] // Helpers of tests.

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use support::{TempDir, model, run_with, test_registry};
use taktsim_components::{FlowMessage, standard};
use taktsim_core::{NoTrace, RunSummary, TraceRecord, TraceSink};
use taktsim_model::{Format, Loader, Model};
use taktsim_run::{
    FailureClass, ModelSource, ResultDocument, RunRequest, Scalar, UnstoredRequest, run,
    run_unstored,
};
use taktsim_trace::TraceWriter;
use taktsim_units::SimTime;

fn load(text: &str) -> Model {
    Loader::new(standard().unwrap().catalog())
        .load_str(text, Format::Yaml)
        .unwrap()
}

/// The result without what only a run that is kept has.
fn unkept(mut result: ResultDocument) -> ResultDocument {
    result.experiment_id = None;
    for run in &mut result.runs {
        run.run_id = None;
        run.trace = None;
    }
    result
}

/// Both results of `text`, which must be the same but for what only a kept run has.
fn same_as_run(name: &str, text: &str, seed: Option<u64>, max_events: Option<u64>) {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let mut request = RunRequest::new();
    request.max_events = max_events;
    let seeds: Vec<u64> = seed.into_iter().collect();
    request.seeds = &seeds;
    let source = ModelSource::Text(text, Format::Yaml);
    let stored = run(&registry, source, &request, &dir.store())
        .unwrap()
        .result;
    let request = UnstoredRequest {
        seed,
        max_events,
        cancel: None,
    };
    let mut trace = NoTrace;
    let result = run_unstored(&registry, &load(text), &request, &mut trace).unwrap();
    assert_eq!(
        result.to_text(),
        unkept(result.clone()).to_text(),
        "{name} has an id"
    );
    assert_eq!(result.to_text(), unkept(stored).to_text(), "{name}");
}

/// Every reference model, short enough or cut: with MSER-5, a fixed warm-up, none, with a
/// seed and without.
#[test]
fn the_result_is_the_one_run_gives() {
    let models = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models");
    let mut paths: Vec<_> = std::fs::read_dir(models)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"))
        .collect();
    paths.sort();
    assert!(paths.len() > 20);
    std::thread::scope(|scope| {
        for path in &paths {
            scope.spawn(move || {
                let name = path.display().to_string();
                let text = std::fs::read_to_string(path).unwrap();
                let model = load(&text);
                let drawn = standard().unwrap().draws_random(model.document());
                same_as_run(&name, &text, drawn.then_some(5), Some(40_000));
            });
        }
    });
}

/// A line whose Machine and Source are given, and its experiment.
fn line(experiment: &str, arrivals: &str, machine: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{{experiment}}}\n\
         components: [{{id: source, type: Source{arrivals}}}, {{id: cut, type: Machine, {machine}}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, cut, sink]]\n"
    )
}

const DRAWN: &str = ", interarrival: {dist: exponential, mean: 1min}";

#[test]
fn whole_runs_give_the_same_result_too() {
    let terminating = "type: terminating, horizon: 8h";
    let mser5 = "type: steady_state, horizon: 100h, warm_up: {detect: mser5}";
    let fixed = "type: steady_state, horizon: 10h, warm_up: 2h";
    for experiment in [terminating, mser5, fixed] {
        for (arrivals, seed) in [(DRAWN, Some(3)), ("", None)] {
            let text = line(experiment, arrivals, "cycle_time: 50s");
            same_as_run(experiment, &text, seed, None);
        }
    }
    // Cut inside its warm-up, which then takes the whole run.
    let text = line(fixed, DRAWN, "cycle_time: 50s");
    same_as_run("cut in its warm-up", &text, Some(3), Some(100));
}

/// The sink gets the records of one run, from its start to its end, whatever the result
/// takes: here a warm-up that MSER-5 finds, and a check that nothing is drawn.
#[test]
fn the_sink_gets_one_run() {
    let registry = standard().unwrap();
    let mser5 = "type: steady_state, horizon: 100h, warm_up: {detect: mser5}";
    for (arrivals, seed) in [(DRAWN, Some(3)), ("", None)] {
        // The backlog grows, so MSER-5 leaves something out.
        let model = load(&line(mser5, arrivals, "cycle_time: 70s"));
        let mut options = taktsim_components::RunOptions::new();
        options = match seed {
            Some(seed) => options.seed(seed),
            None => options.no_seed(),
        };
        let prepared = registry.prepare(&model, options).unwrap();
        let mut writer = TraceWriter::new(Vec::new(), prepared.header()).unwrap();
        let request = UnstoredRequest {
            seed,
            ..UnstoredRequest::default()
        };
        let result = run_unstored(&registry, &model, &request, &mut writer).unwrap();
        let (expected, _) = prepared.run_traced(Vec::new()).unwrap();
        // All but the end marker, which only the one that ran it writes.
        let (written, _) = {
            writer.run_ended(&RunSummary {
                outcome: taktsim_core::RunOutcome::Horizon,
                events: result.runs[0].events,
                now: "100h".parse().unwrap(),
            });
            writer.finish().unwrap()
        };
        assert_eq!(written, expected);
    }
}

/// Counts events, and stops the run at one of them. Keeps when each unit was delivered.
struct StopAt<'a>(u64, &'a AtomicBool, Vec<SimTime>);

impl TraceSink<FlowMessage> for StopAt<'_> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if matches!(record, TraceRecord::Event { .. }) {
            self.0 -= 1;
            if self.0 == 0 {
                self.1.store(true, Ordering::Relaxed);
            }
        } else if let TraceRecord::ItemDisposed { time, .. } = record {
            self.2.push(*time);
        }
    }
}

/// A cancelled run is partial, and its result is that of the events it had, for each
/// warm-up rule too: the second fold of it stops where the first did.
#[test]
fn a_cancelled_run_is_partial_and_whole_up_to_there() {
    let registry = standard().unwrap();
    for experiment in [
        "type: terminating, horizon: 100h",
        "type: steady_state, horizon: 100h, warm_up: 2h",
        "type: steady_state, horizon: 100h, warm_up: {detect: mser5}",
    ] {
        let model = load(&line(experiment, DRAWN, "cycle_time: 70s"));
        for events in [30, 9_000] {
            let cancel = AtomicBool::new(false);
            let request = UnstoredRequest {
                seed: Some(1),
                max_events: None,
                cancel: Some(&cancel),
            };
            let mut stop = StopAt(events, &cancel, Vec::new());
            let cancelled = run_unstored(&registry, &model, &request, &mut stop).unwrap();
            assert!(!cancelled.complete);
            assert_eq!(cancelled.stop_reason, "cancelled");
            assert_eq!(cancelled.runs[0].events, events);
            let request = UnstoredRequest {
                seed: Some(1),
                max_events: Some(events),
                cancel: None,
            };
            let mut limited = run_unstored(&registry, &model, &request, &mut NoTrace).unwrap();
            assert_eq!(limited.stop_reason, "event_limit");
            limited.stop_reason.clone_from(&cancelled.stop_reason);
            limited.runs[0]
                .stop_reason
                .clone_from(&cancelled.stop_reason);
            assert_eq!(limited.to_text(), cancelled.to_text(), "{experiment}");
        }
    }
}

/// One cancelled in its last event before the horizon: the second run made for its warm-up
/// has no more events either, and goes on to the horizon. Its KPIs still end where the
/// first stopped, as those of the cancelled run that is kept.
#[test]
fn a_run_cancelled_in_its_last_event_ends_there() {
    let registry = standard().unwrap();
    let mser5 = "type: steady_state, horizon: 100h, warm_up: {detect: mser5}";
    let hourly = ", interarrival: {dist: exponential, mean: 1h}";
    let model = load(&line(mser5, hourly, "cycle_time: 110min"));
    let request = UnstoredRequest {
        seed: Some(1),
        ..UnstoredRequest::default()
    };
    let whole = run_unstored(&registry, &model, &request, &mut NoTrace).unwrap();
    let events = whole.runs[0].events;
    let cancel = AtomicBool::new(false);
    let request = UnstoredRequest {
        cancel: Some(&cancel),
        ..request
    };
    let mut stop = StopAt(events, &cancel, Vec::new());
    let cancelled = run_unstored(&registry, &model, &request, &mut stop).unwrap();
    assert_eq!(cancelled.stop_reason, "cancelled");
    assert_eq!(cancelled.runs[0].events, events);
    let end = cancelled.runs[0].end_time;
    assert!(end < whole.runs[0].end_time);
    // The units delivered after the warm-up, per second of the time up to where it stopped.
    let warm_up = cancelled.warm_up.as_ref().unwrap().length;
    let start = SimTime::from_nanos(warm_up.as_nanos());
    let delivered = stop.2.iter().filter(|time| **time > start).count();
    let window = end.as_secs_f64() - warm_up.as_secs_f64();
    let expected = f64::from(u32::try_from(delivered).unwrap()) / window;
    let mut metrics = cancelled.metrics.iter();
    let throughput = metrics.find(|m| m.name == "throughput(sink)").unwrap();
    let Scalar::Number(throughput) = throughput.values[0].value else {
        panic!("{throughput:?}");
    };
    assert!(
        (throughput / expected - 1.0).abs() < 1e-12,
        "{throughput}, {expected}"
    );
}

/// A seed no run id and no JSON reader states exactly is refused, as `run` refuses it.
#[test]
fn a_seed_out_of_range_is_refused() {
    let registry = standard().unwrap();
    let text = line("type: terminating, horizon: 1h", DRAWN, "cycle_time: 50s");
    let largest = (1 << 53) - 1;
    let with = |seed| {
        let request = UnstoredRequest {
            seed: Some(seed),
            ..UnstoredRequest::default()
        };
        run_unstored(&registry, &load(&text), &request, &mut NoTrace)
    };
    assert_eq!(with(largest).unwrap().provenance.seeds, [largest]);
    for seed in [largest + 1, u64::MAX] {
        let failure = with(seed).unwrap_err();
        assert_eq!(failure.class, FailureClass::Invalid);
        assert_eq!(failure.diagnostics[0].type_name, "run.seed_out_of_range");
        assert_eq!(failure.diagnostics[0].found, Some(seed.to_string()));
    }
}

/// The seed is the request's, else the model's; a model that draws needs one, and one
/// that does not has none.
#[test]
fn the_seed_is_the_requests_or_the_models() {
    let registry = standard().unwrap();
    let terminating = "type: terminating, horizon: 1h";
    let seeds = |text: &str, seed| {
        let request = UnstoredRequest {
            seed,
            ..UnstoredRequest::default()
        };
        run_unstored(&registry, &load(text), &request, &mut NoTrace)
            .map(|result| result.provenance.seeds)
    };
    let drawn = line(terminating, DRAWN, "cycle_time: 50s");
    let seeded = drawn.replace("{name: m}", "{name: m, seed: 4}");
    assert_eq!(seeds(&seeded, None).unwrap(), [4]);
    assert_eq!(seeds(&seeded, Some(9)).unwrap(), [9]);
    let refused = seeds(&drawn, None).unwrap_err();
    assert_eq!(refused.class, FailureClass::Invalid);
    let exact = line(terminating, "", "cycle_time: 50s");
    assert_eq!(seeds(&exact, Some(9)).unwrap(), []);
}

/// A run that fails says so as `run` does: a claim of drawing nothing that is false, a
/// stall, an invariant that is broken.
#[test]
fn what_run_refuses_is_refused() {
    let registry = test_registry();
    let burst = "  - {id: burst, type: Burst, count: 3}\n  - {id: keep, type: Keep, how: hold}";
    let liar = "  - {id: liar, type: Liar}\n  - {id: keep, type: Keep, how: delivered}";
    let faulty = "  - {id: burst, type: Burst, count: 3}\n  - {id: keep, type: Keep, how: delivered}\n\
                  \x20 - {id: faulty, type: Faulty, how: invariant}";
    for (components, flow, expected) in [
        (liar, "  - [liar, keep]", "run.no_draw_claim_false"),
        (burst, "  - [burst, keep]", "run.stalled"),
        (faulty, "  - [burst, keep]", "run.invariant_violated"),
    ] {
        let text = model("", components, flow);
        let dir = TempDir::new();
        let stored = run_with(&registry, &text, &RunRequest::new(), &dir.store()).unwrap_err();
        let loaded = Loader::new(registry.catalog())
            .load_str(&text, Format::Yaml)
            .unwrap();
        let request = UnstoredRequest::default();
        let failure = run_unstored(&registry, &loaded, &request, &mut NoTrace).unwrap_err();
        assert_eq!(failure.class, stored.class);
        let (line, stored) = (&failure.diagnostics[0], &stored.diagnostics[0]);
        assert_eq!(line.type_name, expected);
        assert_eq!(line.type_name, stored.type_name);
        assert_eq!(line.time, stored.time);
        assert_eq!(line.items_alive, stored.items_alive);
    }
}
