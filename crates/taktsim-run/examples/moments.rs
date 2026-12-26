//! What the page of `taktsim view` must read (ADR-0061 §4, D4): runs a model and writes, to
//! the standard output, its recording as the page gets it and what [`Moment`] says between
//! any two instants. `npm run compare` in `viewer/` reads the first with the page's own
//! code and compares it with the second. Both come while the run goes on, so that a run of
//! any length needs little memory.
//!
//! ```text
//! cargo run --release -p taktsim-run --example moments -- <model> [<most events>]
//! ```
//!
//! The output has frames: the length of what follows (`u32`, little-endian), a kind, and the
//! bytes. The kinds are 0 the header, 1 a block, 2 a moment and, last, 3 the counts. A moment
//! is JSON: its time; `put`, what holds from then on at the components where that is not what
//! the moment before said; `times`, the time in each state of each component; `done`, how
//! much of each open cycle is done; and `gone`, the visits that ended since the moment
//! before, each with its component, its time, how it ended and where the unit went.

use std::error::Error;
use std::fmt::Write as _;
use std::io::{BufWriter, Stdout, Write};
use std::path::Path;
use std::sync::mpsc::Receiver;

use taktsim_components::{Flow, FlowMessage, StationTask, standard};
use taktsim_core::{ComponentId, Disposal, ItemId, TraceRecord, TraceSink};
use taktsim_model::{Format, Loader};
use taktsim_run::{
    Moment, Recorder, RecordingRequest, UnitNow, UnstoredRequest, WaitReason, run_unstored,
};
use taktsim_units::SimTime;

/// Two instants nearer than this many nanoseconds leave no moment between them that a page,
/// which counts in seconds, can tell from both.
const NEAR: u64 = 20_000;

type Failed = Box<dyn Error + Send + Sync>;

/// The kinds of frames.
#[derive(Clone, Copy)]
enum Kind {
    Header,
    Block,
    Moment,
    Counts,
}

/// Records a run and writes what holds between its instants.
struct Both<'a> {
    recorder: Recorder<'a, Flow>,
    blocks: Receiver<Vec<u8>>,
    moment: Moment<Flow>,
    /// What was last said of each component.
    said: Vec<String>,
    /// The visits that ended since the last moment.
    gone: String,
    events: u64,
    moments: u64,
    /// The time of the last event.
    last: SimTime,
    /// Pairs of instants too near each other for a moment between them.
    skipped: u64,
    out: BufWriter<Stdout>,
    failed: Option<Failed>,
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
        WaitReason::People => "people",
        WaitReason::Equipment => "equipment",
    }
}

/// The page's name of how a visit ended.
const fn end_of(how: Disposal) -> &'static str {
    match how {
        Disposal::Delivered => "delivered",
        Disposal::Scrapped => "scrapped",
        Disposal::Consumed => "consumed",
    }
}

/// A task as the recording counts them: 1 the repair, 2 the changeover, then the stops.
fn number_of(task: StationTask) -> u32 {
    match task {
        StationTask::Repair => 1,
        StationTask::Setup => 2,
        StationTask::Load => 3,
        StationTask::Cycle => 4,
        StationTask::Unload => 5,
        StationTask::Stop(stop) => u32::from(stop) + 6,
    }
}

/// Adds one entry to a list whose first entry has no comma before it.
fn list<T>(
    text: &mut String,
    entries: impl IntoIterator<Item = T>,
    mut entry: impl FnMut(&mut String, T) -> std::fmt::Result,
) -> std::fmt::Result {
    text.push('[');
    for (nth, value) in entries.into_iter().enumerate() {
        if nth > 0 {
            text.push(',');
        }
        entry(text, value)?;
    }
    text.push(']');
    Ok(())
}

fn frame(out: &mut impl Write, kind: Kind, bytes: &[u8]) -> Result<(), Failed> {
    out.write_all(&u32::try_from(bytes.len() + 1)?.to_le_bytes())?;
    out.write_all(&[kind as u8])?;
    out.write_all(bytes)?;
    Ok(())
}

impl Both<'_> {
    /// Writes the blocks that are finished.
    fn pass_on(&mut self) -> Result<(), Failed> {
        while let Ok(block) = self.blocks.try_recv() {
            frame(&mut self.out, Kind::Block, &block)?;
        }
        Ok(())
    }

    /// Writes the moment half way to `next`.
    fn write(&mut self, next: SimTime) -> Result<(), Failed> {
        let now = self.moment.time().as_nanos();
        let gap = next.as_nanos().saturating_sub(now);
        if gap < NEAR {
            self.skipped += u64::from(gap > 0);
            return Ok(());
        }
        let at = SimTime::from_nanos(now + gap / 2);
        let mut text = format!("{{\"time\":{},\"put\":", at.as_secs_f64());
        let mut put = Vec::new();
        for index in 0..self.said.len() {
            let mut says = String::new();
            self.component(index, at, &mut says)?;
            if self.said[index] != says {
                self.said[index] = says;
                put.push(index);
            }
        }
        list(&mut text, put, |text, index| {
            write!(text, "[{index},{}]", self.said[index])
        })?;
        text.push_str(",\"times\":");
        let components = (0..self.said.len()).map(ComponentId::from_index);
        let times = components
            .clone()
            .filter_map(|id| self.moment.component(id))
            .flat_map(|component| component.times(at));
        list(&mut text, times, |text, (_, time)| {
            write!(text, "{}", time.as_secs_f64())
        })?;
        text.push_str(",\"done\":");
        let units = components.flat_map(|id| self.moment.units_at(id));
        let cycles = units.filter_map(|(_, unit)| self.moment.cycle(unit, at));
        list(&mut text, cycles, |text, cycle| {
            write!(text, "{}", cycle.done.as_secs_f64())
        })?;
        write!(text, ",\"gone\":[{}]}}", self.gone.trim_end_matches(','))?;
        self.gone.clear();
        self.moments += 1;
        frame(&mut self.out, Kind::Moment, text.as_bytes())
    }

    /// What holds at a component until something happens there.
    fn component(&self, index: usize, at: SimTime, text: &mut String) -> Result<(), Failed> {
        let id = ComponentId::from_index(index);
        let now = self.moment.component(id).ok_or("a component is missing")?;
        text.push_str("{\"state\":");
        match now.state() {
            Some(state) => write!(
                text,
                "{{\"name\":\"{}\",\"since\":{},\"working\":{},\"stop\":{}}}",
                state.name,
                now.held_since().as_secs_f64(),
                state.in_progress > 0,
                // A name has the form of an id: nothing in it to escape.
                self.moment
                    .stopped_by(id)
                    .map_or_else(|| "null".to_owned(), |stop| format!("\"{}\"", stop.name))
            )?,
            None => text.push_str("null"),
        }
        text.push_str(",\"wait\":");
        match self.moment.waiting(id) {
            Some(waiting) => {
                write!(text, "{{\"reason\":\"{}\",\"on\":", name_of(waiting.reason))?;
                list(text, &waiting.on, |text, other| {
                    write!(text, "{}", other.component.index())
                })?;
                text.push('}');
            }
            None => text.push_str("null"),
        }
        write!(
            text,
            ",\"delivered\":{},\"scrapped\":{},\"takt\":",
            now.delivered(),
            now.scrapped()
        )?;
        match now.takt_started() {
            Some(began) => write!(text, "{}", began.as_secs_f64())?,
            None => text.push_str("null"),
        }
        text.push_str(",\"units\":");
        list(text, self.moment.units_at(id), |text, (_, unit)| {
            self.unit(unit, at, text)
        })?;
        text.push_str(",\"people\":");
        list(text, now.people(), |text, person| {
            let state = person.state.unwrap_or("");
            let since = person.since.as_secs_f64();
            // A piece of equipment is where the unit is that has it.
            let unit = person
                .unit
                .and_then(|unit| self.moment.unit(ItemId::from_raw(unit)));
            let station = person
                .at
                .map(|(station, _)| station)
                .or(unit.map(UnitNow::component));
            let station = station.map_or(-1, |id| i64::try_from(id.index()).unwrap_or(-1));
            let task = person.at.map_or(0, |(_, task)| number_of(task));
            write!(
                text,
                "{{\"state\":\"{state}\",\"since\":{since},\"station\":{station},\"task\":{task}}}"
            )
        })?;
        let wants = now.wants().map_or(0, number_of);
        write!(text, ",\"wants\":{wants}}}")?;
        Ok(())
    }

    /// Classes and orders are counted as in the recording, from 1; 0 for none.
    fn unit(&self, unit: &UnitNow, at: SimTime, text: &mut String) -> std::fmt::Result {
        let class = |dimension| {
            let class = self.moment.class(unit, dimension);
            class.map_or(0, |number| u32::from(number) + 1)
        };
        write!(
            text,
            "{{\"arrived\":{},\"material\":{},\"variant\":{},\"from\":",
            unit.arrived().as_secs_f64(),
            class("material"),
            class("variant")
        )?;
        match unit.before() {
            Some(id) => write!(text, "{}", id.index())?,
            None => text.push_str("null"),
        }
        text.push_str(",\"orders\":");
        list(text, unit.groups(), |text, order| {
            write!(text, "{}", u64::from(*order) + 1)
        })?;
        text.push_str(",\"cycle\":");
        match self.moment.cycle(unit, at) {
            Some(cycle) => {
                write!(
                    text,
                    "{{\"started\":{},\"work\":",
                    cycle.started.as_secs_f64()
                )?;
                match cycle.work {
                    Some(work) => write!(text, "{}", work.as_secs_f64())?,
                    None => text.push_str("null"),
                }
                text.push('}');
            }
            None => text.push_str("null"),
        }
        text.push('}');
        Ok(())
    }

    /// Notes the visits that end with a record: read from the trace itself, not from
    /// [`Moment`].
    fn note_end(&mut self, record: &TraceRecord<'_, FlowMessage>) -> std::fmt::Result {
        match record {
            TraceRecord::Event {
                time,
                target,
                from,
                item: Some(_),
                ..
            } if from != target => {
                let (time, to) = (time.as_secs_f64(), target.index());
                write!(self.gone, "[{},{time},\"moved\",{to}],", from.index())
            }
            TraceRecord::ItemDisposed { time, by, how, .. } => {
                let (time, how) = (time.as_secs_f64(), end_of(*how));
                write!(self.gone, "[{},{time},\"{how}\",-1],", by.index())
            }
            TraceRecord::Event { .. }
            | TraceRecord::ItemCreated { .. }
            | TraceRecord::Note { .. }
            | TraceRecord::Decision { .. } => Ok(()),
        }
    }

    fn follow(&mut self, record: &TraceRecord<'_, FlowMessage>) -> Result<(), Failed> {
        if let TraceRecord::Event { time, .. } = record {
            self.events += 1;
            self.last = *time;
            if *time > self.moment.time() {
                self.write(*time)?;
            }
        }
        self.pass_on()?;
        self.note_end(record)?;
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

fn write(path: &Path, max_events: Option<u64>) -> Result<(), Failed> {
    let registry = standard()?;
    let text = std::fs::read_to_string(path)?;
    let model = Loader::new(registry.catalog()).load_str(&text, Format::Yaml)?;
    let (give, blocks) = std::sync::mpsc::channel();
    // The receiver is there until the end, so no block is lost.
    let give = Box::new(move |block: Vec<u8>| drop(give.send(block)));
    let recorder = Recorder::new(&registry, &model, &RecordingRequest::default(), give);
    let header = recorder.header().to_vec();
    let mut both = Both {
        recorder,
        blocks,
        moment: Moment::new(&registry, model.document()),
        said: vec![String::new(); model.document().components().len()],
        gone: String::new(),
        events: 0,
        moments: 0,
        last: SimTime::from_nanos(0),
        skipped: 0,
        out: BufWriter::new(std::io::stdout()),
        failed: None,
    };
    frame(&mut both.out, Kind::Header, &header)?;
    let request = UnstoredRequest {
        // Not every model has a seed of its own.
        seed: Some(1),
        max_events,
        cancel: None,
    };
    let outcome = run_unstored(&registry, &model, &request, &mut both);
    if let Some(error) = both.failed.take() {
        return Err(error);
    }
    let outcome = outcome.map_err(|failure| format!("{failure:?}"))?;
    let run = outcome.runs.first().ok_or("a run has a result")?;
    // From the last event to the end of the run.
    both.write(SimTime::from_nanos(run.end_time.as_nanos()))?;
    let counts = format!(
        "{{\"events\":{},\"moments\":{},\"skipped\":{},\"last\":{},\"end\":{},\"stopped\":\"{}\"}}",
        both.events,
        both.moments,
        both.skipped,
        both.last.as_secs_f64(),
        run.end_time.as_secs_f64(),
        run.stop_reason
    );
    let Both {
        recorder,
        blocks,
        mut out,
        ..
    } = both;
    // It gives the last block; what else ends a recording is not compared.
    drop(recorder.finish(Ok(&outcome)));
    for block in blocks {
        frame(&mut out, Kind::Block, &block)?;
    }
    frame(&mut out, Kind::Counts, counts.as_bytes())?;
    out.flush()?;
    Ok(())
}

fn main() -> Result<(), Failed> {
    let mut arguments = std::env::args_os().skip(1);
    let path = arguments.next().ok_or("give a model")?;
    let most = arguments.next();
    let most = most
        .map(|events| events.to_string_lossy().parse())
        .transpose()?;
    write(Path::new(&path), most)
        .map_err(|error| format!("{}: {error}", Path::new(&path).display()))?;
    Ok(())
}
