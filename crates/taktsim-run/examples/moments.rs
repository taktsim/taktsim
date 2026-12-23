//! What the page of `taktsim view` must read (ADR-0061 §4, D4): runs each model given and
//! writes its recording, as the page gets it, and beside it what [`Moment`] says between
//! any two instants. `npm run compare` in `viewer/` reads the first with the page's own
//! code and compares it with the second.
//!
//! ```text
//! cargo run --release -p taktsim-run --example moments -- <directory> <model>...
//! ```
//!
//! `<name>.rec` has frames: the length of what follows (`u32`, little-endian), a kind (0 the
//! header, 1 a block), and the bytes. `<name>.jsonl` has a moment per line.

use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use taktsim_components::{Flow, FlowMessage, standard};
use taktsim_core::{ComponentId, ItemId, TraceRecord, TraceSink};
use taktsim_model::{Format, Json, Loader};
use taktsim_run::{
    Moment, Recorder, RecordingRequest, UnitNow, UnstoredRequest, WaitReason, run_unstored,
};
use taktsim_units::SimTime;

/// The events of a run that are compared: most models fill more than one block with them.
const EVENTS: u64 = 20_000;

/// Two instants nearer than this many nanoseconds leave no moment between them that a page,
/// which counts in seconds, can tell from both.
const NEAR: u64 = 20_000;

/// Records a run and writes what holds between its instants.
struct Both<'a> {
    recorder: Recorder<'a, Flow>,
    moment: Moment<Flow>,
    components: usize,
    out: BufWriter<File>,
    failed: Option<Box<dyn Error + Send + Sync>>,
}

fn seconds(time: SimTime) -> Json {
    Json::from(time.as_secs_f64())
}

fn whole(number: usize) -> Json {
    Json::from(u64::try_from(number).unwrap_or(u64::MAX))
}

/// A class or an order as the recording counts it, from 1; 0 for none.
fn from_one(number: Option<u32>) -> Json {
    Json::from(number.map_or(0, |number| u64::from(number) + 1))
}

/// The page's name of a reason.
const fn name_of(reason: WaitReason) -> &'static str {
    match reason {
        WaitReason::Units => "unit",
        WaitReason::Room => "room",
        WaitReason::Advance => "advance",
        WaitReason::LateStation => "lateStation",
        WaitReason::LineEmpty => "lineEmpty",
        WaitReason::LineChangeover => "lineChangeover",
    }
}

impl Both<'_> {
    /// Writes the moment half way to `next`.
    fn write(&mut self, next: SimTime) -> Result<(), Box<dyn Error + Send + Sync>> {
        let now = self.moment.time().as_nanos();
        let gap = next.as_nanos() - now;
        if gap < NEAR {
            return Ok(());
        }
        let at = SimTime::from_nanos(now + gap / 2);
        let components = (0..self.components).map(|index| self.component(index, at));
        let line = Json::object([])
            .with("time", &seconds(at))
            .with("components", &Json::Array(components.collect()));
        writeln!(self.out, "{line}")?;
        Ok(())
    }

    fn component(&self, index: usize, at: SimTime) -> Json {
        let id = ComponentId::from_index(index);
        let Some(now) = self.moment.component(id) else {
            return Json::Null;
        };
        let state = now.state().map_or(Json::Null, |state| {
            Json::object([])
                .with("name", &Json::from(state.name))
                .with("since", &seconds(state.since))
                .with("working", &Json::from(state.in_progress > 0))
        });
        let times = now.times(at).fold(Json::object([]), |times, (name, time)| {
            times.with(name, &Json::from(time.as_secs_f64()))
        });
        let wait = self.moment.waiting(id).map_or(Json::Null, |waiting| {
            let on = waiting
                .on
                .iter()
                .map(|other| whole(other.component.index()));
            Json::object([])
                .with("reason", &Json::from(name_of(waiting.reason)))
                .with("on", &Json::Array(on.collect()))
        });
        let units = self.moment.units_at(id);
        Json::object([])
            .with("state", &state)
            .with("times", &times)
            .with("wait", &wait)
            .with("delivered", &Json::from(now.delivered()))
            .with("scrapped", &Json::from(now.scrapped()))
            .with("takt", &now.takt_started().map_or(Json::Null, seconds))
            .with(
                "units",
                &Json::Array(units.map(|unit| self.unit(unit, at)).collect()),
            )
    }

    fn unit(&self, (_, unit): (ItemId, &UnitNow), at: SimTime) -> Json {
        let class = |dimension| from_one(self.moment.class(unit, dimension).map(u32::from));
        let orders = unit.groups().iter().map(|order| from_one(Some(*order)));
        let cycle = self.moment.cycle(unit, at).map_or(Json::Null, |cycle| {
            let work = cycle
                .work
                .map_or(Json::Null, |w| Json::from(w.as_secs_f64()));
            Json::object([])
                .with("started", &seconds(cycle.started))
                .with("work", &work)
                .with("done", &Json::from(cycle.done.as_secs_f64()))
        });
        Json::object([])
            .with("arrived", &seconds(unit.arrived()))
            .with(
                "from",
                &unit.before().map_or(Json::Null, |id| whole(id.index())),
            )
            .with("material", &class("material"))
            .with("variant", &class("variant"))
            .with("orders", &Json::Array(orders.collect()))
            .with("cycle", &cycle)
    }

    fn follow(
        &mut self,
        record: &TraceRecord<'_, FlowMessage>,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        if let TraceRecord::Event { time, .. } = record
            && *time > self.moment.time()
        {
            self.write(*time)?;
        }
        self.moment
            .push(record)
            .map_err(|failure| format!("{failure:?}").into())
    }
}

impl TraceSink<FlowMessage> for Both<'_> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        self.recorder.record(record);
        if self.failed.is_none() {
            self.failed = self.follow(record).err();
        }
    }
}

fn frame(kind: u8, bytes: &[u8], out: &mut Vec<u8>) {
    let length = u32::try_from(bytes.len() + 1).unwrap_or(u32::MAX);
    out.extend(length.to_le_bytes());
    out.push(kind);
    out.extend(bytes);
}

fn write(directory: &Path, path: &Path) -> Result<(), Box<dyn Error + Send + Sync>> {
    let registry = standard()?;
    let text = std::fs::read_to_string(path)?;
    let model = Loader::new(registry.catalog()).load_str(&text, Format::Yaml)?;
    let name = path.file_stem().ok_or("a model file has a name")?;
    let file = |extension| directory.join(name).with_extension(extension);

    let (blocks, given) = std::sync::mpsc::channel();
    // The receiver is there until the end, so no block is lost.
    let give = Box::new(move |block: Vec<u8>| drop(blocks.send(block)));
    let recorder = Recorder::new(&registry, &model, &RecordingRequest::default(), give);
    let mut frames = Vec::new();
    frame(0, recorder.header(), &mut frames);
    let mut both = Both {
        recorder,
        moment: Moment::new(&registry, model.document()),
        components: model.document().components().len(),
        out: BufWriter::new(File::create(file("jsonl"))?),
        failed: None,
    };
    let request = UnstoredRequest {
        // Not every model has a seed of its own.
        seed: Some(1),
        max_events: Some(EVENTS),
        cancel: None,
    };
    let outcome = run_unstored(&registry, &model, &request, &mut both);
    let Both {
        recorder,
        mut out,
        failed,
        ..
    } = both;
    if let Some(error) = failed {
        return Err(error);
    }
    out.flush()?;
    // It gives the last block; what else ends a recording is not compared.
    drop(recorder.finish(outcome.as_ref()));
    outcome.map_err(|failure| format!("{failure:?}"))?;
    for block in given {
        frame(1, &block, &mut frames);
    }
    std::fs::write(file("rec"), frames)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut arguments = std::env::args_os().skip(1);
    let directory = arguments.next().ok_or("give a directory and the models")?;
    for path in arguments {
        write(Path::new(&directory), Path::new(&path))
            .map_err(|error| format!("{}: {error}", Path::new(&path).display()))?;
    }
    Ok(())
}
