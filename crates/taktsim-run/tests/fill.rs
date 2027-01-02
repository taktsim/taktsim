//! A run that starts with units in the line (ADR-0076): what its result says of them, and
//! what it leaves out. Every number is worked out by hand.

mod support;

use support::{TempDir, run_text};
use taktsim_components::{Flow, standard};
use taktsim_core::{TraceRecord, TraceSink};
use taktsim_model::{Format, Loader};
use taktsim_run::{Moment, Over, ResultDocument, RunRequest, UnstoredRequest, run_unstored};
use taktsim_units::SimDuration;

/// Units every 20 s through a Buffer and a station of 10 s, over 1 min, with what `fill` has.
fn line(warm_up: &str, fill: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{{warm_up}horizon: 1min}}\n\
         components:\n  - {{id: source, type: Source, interarrival: 20s}}\n  \
         - {{id: buf, type: Buffer, capacity: 5 parts}}\n  \
         - {{id: m, type: Machine, cycle_time: 10s}}\n  - {{id: sink, type: Sink}}\n\
         flow: [[source, buf, m, sink]]\n{fill}"
    )
}

const THREE: &str = "fill:\n  - {at: buf, quantity: 2 parts}\n  - {at: m, left: 4s}\n";

#[allow(clippy::unwrap_used)] // Test helper.
fn result(yaml: &str, seeds: &[u64]) -> ResultDocument {
    let dir = TempDir::new();
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    run_text(yaml, &request, &dir.store()).unwrap().result
}

/// The first value of a metric without labels.
fn value(result: &ResultDocument, name: &str) -> Option<f64> {
    let metric = result.metrics.iter().find(|m| m.name == name)?;
    metric.values.first()?.value.as_f64()
}

/// Three units leave at 4, 14 and 24 s. Those of the Source come at 20, 40 and 60 s, and
/// two of them leave, at 34 and 50 s, after 14 and 10 s: 12 s on average.
#[test]
fn units_of_the_start_count_and_have_no_lead_time() {
    let r = result(&line("type: terminating, ", THREE), &[]);
    assert_eq!(value(&r, "items_at_start"), Some(3.0));
    let over = &r.metrics.iter().find(|m| m.name == "items_at_start");
    assert_eq!(
        over.unwrap().over,
        Over::At {
            at: SimDuration::ZERO
        }
    );
    assert_eq!(value(&r, "delivered(sink)"), Some(5.0));
    // Nobody made them: only the Source's own are created.
    assert_eq!(value(&r, "created(source)"), Some(3.0));
    assert_eq!(value(&r, "created(buf)"), None);
    let lead_time = r.metrics.iter().find(|m| m.name == "lead_time(sink)");
    let mean = lead_time.unwrap().values.iter().find(|v| {
        let labels = v.labels.as_ref().unwrap();
        labels.iter().any(|(_, value)| value == "mean")
    });
    assert_eq!(mean.unwrap().value.as_f64(), Some(12.0));
    // The Buffer: 2 until 4 s, 1 until 14 s, and one from 20 to 24 s: 22 s of 60.
    assert_eq!(value(&r, "wip(buf)"), Some(22.0 / 60.0));
    // An empty line says nothing of a start.
    let empty = result(&line("type: terminating, ", ""), &[]);
    assert_eq!(value(&empty, "items_at_start"), None);
}

/// A warm-up leaves out the first 15 s with what leaves in them, two of the three units;
/// what the run started with is still said.
#[test]
fn a_warm_up_leaves_out_the_beginning_as_ever() {
    let r = result(&line("type: steady_state, warm_up: 15s, ", THREE), &[]);
    assert_eq!(value(&r, "items_at_start"), Some(3.0));
    assert_eq!(value(&r, "throughput(sink)"), Some(3.0 / 45.0));
}

/// Several runs start alike, and say so.
#[test]
fn every_run_of_an_experiment_starts_with_them() {
    let yaml = line("type: terminating, ", THREE).replace(
        "interarrival: 20s",
        "interarrival: {dist: exponential, mean: 20s}",
    );
    let r = result(&yaml, &[1, 2, 3]);
    let metric = r.metrics.iter().find(|m| m.name == "items_at_start");
    let value = &metric.unwrap().values[0];
    assert_eq!(value.value.as_f64(), Some(3.0));
    let runs = &value.per_replication.as_ref().unwrap().values;
    assert_eq!(runs.len(), 3);
}

/// What the line holds before its first event.
struct First {
    moment: Moment<Flow>,
    /// Where the units are, once the first event has come.
    units: Option<Vec<usize>>,
}

impl TraceSink<taktsim_components::FlowMessage> for First {
    #[allow(clippy::unwrap_used)] // Test helper.
    fn record(&mut self, record: &TraceRecord<'_, taktsim_components::FlowMessage>) {
        if matches!(record, TraceRecord::Event { .. }) && self.units.is_none() {
            let at = self
                .moment
                .units()
                .map(|(_, unit)| unit.component().index());
            self.units = Some(at.collect());
        }
        self.moment.push(record).unwrap();
    }
}

/// In the state that the viewer shows, the units are there at time zero.
#[test]
fn the_units_are_there_at_time_zero() {
    let registry = standard().unwrap();
    let yaml = line("type: terminating, ", THREE);
    let model = Loader::new(registry.catalog())
        .load_str(&yaml, Format::Yaml)
        .unwrap();
    let mut first = First {
        moment: Moment::new(&registry, model.document()),
        units: None,
    };
    let request = UnstoredRequest {
        seed: None,
        max_events: None,
        cancel: None,
    };
    run_unstored(&registry, &model, &request, &mut first).unwrap();
    // Components in the order of the model: the Buffer is 1, the station 2.
    assert_eq!(first.units.unwrap(), [1, 1, 2]);
}

/// What is made of units of the start has no lead time either: a vehicle on a frame that
/// lay beside the Assembly, and the boards of a panel. Those of a later frame and panel
/// have one: the frame comes at 3 min and its vehicle leaves at 5 min, the panel comes at
/// 1 min and its two boards leave at 80 s.
#[test]
fn what_is_made_of_them_has_no_lead_time_either() {
    let assembly = "format: \"1.0\"\nmodel: {name: test}\n\
        experiment: {type: terminating, horizon: 5min}\n\
        materials: [{id: frame, unit: parts}, {id: bolt, unit: parts}]\n\
        products: [{id: car, bom: [{material: frame, qty: 1 parts}, {material: bolt, qty: 2 parts}]}]\n\
        components:\n  - {id: frames, type: Source, material: frame, interarrival: 3min}\n  \
        - {id: bolts, type: Source, material: bolt}\n  \
        - {id: asm, type: Assembly, produces: car, cycle_time: 2min}\n  - {id: sink, type: Sink}\n\
        flow: [[frames, asm, sink], [bolts, asm]]\n\
        fill:\n  - {at: asm, material: car, left: 30s}\n  - {at: asm, material: frame}\n";
    let split = "format: \"1.0\"\nmodel: {name: test}\n\
        experiment: {type: terminating, horizon: 90s}\n\
        materials: [{id: panel, unit: parts}, {id: board, unit: parts}]\n\
        components:\n  - {id: panels, type: Source, material: panel, interarrival: 1min}\n  \
        - {id: cut, type: Split, takes: panel, gives: [{material: board, qty: 2 parts}], cycle_time: 20s}\n  \
        - {id: sink, type: Sink}\n\
        flow: [[panels, cut, sink]]\n\
        fill:\n  - {at: cut, material: panel, left: 5s}\n";
    for (yaml, delivered, seconds) in [(assembly, 3.0, 120.0), (split, 4.0, 20.0)] {
        let r = result(yaml, &[]);
        assert_eq!(value(&r, "delivered(sink)"), Some(delivered));
        let lead_time = r.metrics.iter().find(|m| m.name == "lead_time(sink)");
        // Every row is of the units that came during the run, which are alike.
        for row in &lead_time.unwrap().values {
            assert_eq!(row.value.as_f64(), Some(seconds), "{:?}", row.labels);
        }
    }
}
