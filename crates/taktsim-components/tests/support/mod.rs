//! What the tests of the components share: loading a model, running it into a
//! trace, replaying it, and reading the trace back.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)] // Each test crate uses a part.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use taktsim_components::{
    Assembly, DispatchDecision, Flow, FlowMessage, InspectionDecision, ItemAttrs, MachineStateNote,
    OfferedUnit, Outcome, QualityState, Registry, RouteDecision, RouteRule, RunOptions, RunReport,
    SourceStateNote, Split, TargetStatus, VariantId, standard,
};
use taktsim_core::{ComponentId, Disposal, EngineConfig, ItemId};
use taktsim_model::{BomLine, Format, LoadError, LoadErrors, Loader, Model, Segment};
use taktsim_trace::{Record, TraceReader, replay};
use taktsim_units::{SimDuration, SimTime};

/// The files in `dir` with one of `extensions`, sorted. Anything else, such as
/// the `.DS_Store` that macOS's Finder writes, is not part of a corpus.
pub fn files_with(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| extensions.contains(&e))
        })
        .collect();
    paths.sort();
    paths
}

/// The model files in `dir`, YAML or JSON, sorted.
pub fn model_files(dir: &Path) -> Vec<PathBuf> {
    files_with(dir, &["yaml", "json"])
}

pub fn registry() -> Registry<Flow> {
    standard().unwrap()
}

pub fn t(text: &str) -> SimTime {
    text.parse().unwrap()
}

pub fn d(text: &str) -> SimDuration {
    text.parse().unwrap()
}

/// A model document from the text of its `components` and `flow`.
pub fn document(horizon: &str, components: &str, flow: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, horizon: {horizon}}}\n\
         components:\n{components}\nflow:\n{flow}\n"
    )
}

pub fn try_load(yaml: &str) -> Result<Model, LoadErrors> {
    Loader::new(registry().catalog()).load_str(yaml, Format::Yaml)
}

pub fn load(yaml: &str) -> Model {
    match try_load(yaml) {
        Ok(model) => model,
        Err(errors) => panic!("{yaml}\n{errors}"),
    }
}

/// `text`, a model written in flow style, with the example of `error` written
/// where its path points: over a whole entry (`flow[1]`, `components[2]`), over a
/// whole `split`, or over the id at the error's location.
pub fn with_example(text: &str, error: &LoadError) -> String {
    let example = error.kind().example().unwrap();
    let at = error.location().unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let line = &mut lines[at.line() - 1];
    match error.path().segments() {
        [Segment::Key(_), Segment::Index(_)] => {
            let start = line.find("- ").unwrap() + 2;
            line.replace_range(start.., &example);
        }
        [.., Segment::Key(key)] if key == "split" => {
            let start = line.find("split: ").unwrap() + "split: ".len();
            let end = start + line[start..].find('}').unwrap() + 1;
            line.replace_range(start..end, &example);
        }
        [.., Segment::Key(key)] if key == "to" => {
            let start = line.find("to: ").unwrap() + "to: ".len();
            let end = if line[start..].starts_with('[') {
                start + line[start..].find(']').unwrap() + 1
            } else {
                start + line[start..].find([',', '}']).unwrap()
            };
            line.replace_range(start..end, &example);
        }
        _ => {
            let start = at.column() - 1;
            let end = line[start..]
                .find([',', ']', '}', ':', ' '])
                .map_or(line.len(), |n| start + n);
            line.replace_range(start..end, &example);
        }
    }
    lines.join("\n") + "\n"
}

/// A run, with what its trace says.
pub struct Run {
    pub names: Vec<String>,
    pub records: Vec<Record<FlowMessage>>,
    pub report: RunReport,
    pub bytes: Vec<u8>,
    pub end: SimTime,
    /// Where each component with a `rework_to` sends its reworked parts; filled by
    /// `run_model`, empty after `read`.
    pub rework_to: BTreeMap<ComponentId, ComponentId>,
}

/// An event as it was delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    pub time: SimTime,
    pub from: String,
    pub to: String,
    pub message: FlowMessage,
    pub item: Option<ItemId>,
}

/// Runs `yaml` with `seed` into a trace, checks that it replays, reads it back.
pub fn run(yaml: &str, seed: u64) -> Run {
    let model = load(yaml);
    run_model(&model, seed)
}

pub fn run_model(model: &Model, seed: u64) -> Run {
    let registry = registry();
    // A limit no test comes near, so an instant that never ends fails the test.
    let (bytes, report) = registry
        .prepare(model, RunOptions::new().seed(seed).max_events(20_000_000))
        .unwrap()
        .run_traced(Vec::new())
        .unwrap();
    let mut engine = registry
        .build(model.document(), EngineConfig::new(seed))
        .unwrap();
    replay(TraceReader::new(bytes.as_slice()).unwrap(), &mut engine).unwrap();
    let mut r = read(bytes, report);
    for c in model.document().components() {
        if let Some(to) = registry.roles().facts(c).rework_to {
            r.rework_to.insert(r.id(c.id()), r.id(to.id()));
        }
    }
    r
}

pub fn read(bytes: Vec<u8>, report: RunReport) -> Run {
    let mut reader = TraceReader::<_, FlowMessage>::new(bytes.as_slice()).unwrap();
    let names = reader.header().components.clone();
    let mut records = Vec::new();
    while let Some(record) = reader.next_record().unwrap() {
        records.push(record);
    }
    let end = reader.summary().unwrap().end.unwrap().time;
    Run {
        names,
        records,
        report,
        bytes,
        end,
        rework_to: BTreeMap::new(),
    }
}

impl Run {
    pub fn id(&self, name: &str) -> ComponentId {
        let index = self.names.iter().position(|n| n == name).unwrap();
        ComponentId::from_index(index)
    }

    pub fn name(&self, id: ComponentId) -> &str {
        &self.names[id.index()]
    }

    /// Every delivered event, in order.
    pub fn events(&self) -> Vec<Delivered> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Event {
                    time,
                    target,
                    from,
                    message,
                    item,
                    ..
                } => Some(Delivered {
                    time: *time,
                    from: self.name(*from).to_owned(),
                    to: self.name(*target).to_owned(),
                    message: message.clone(),
                    item: *item,
                }),
                Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// The events delivered to `name` whose message `pick` accepts.
    pub fn delivered_to(&self, name: &str, pick: impl Fn(&FlowMessage) -> bool) -> Vec<Delivered> {
        self.events()
            .into_iter()
            .filter(|e| e.to == name && pick(&e.message))
            .collect()
    }

    /// The parts that arrived at `name`.
    pub fn arrivals(&self, name: &str) -> Vec<Delivered> {
        self.delivered_to(name, |m| matches!(m, FlowMessage::Arrive(_)))
    }

    /// The times of the events delivered to `name` whose message `pick`
    /// accepts.
    pub fn times(&self, name: &str, pick: impl Fn(&FlowMessage) -> bool) -> Vec<SimTime> {
        self.delivered_to(name, pick)
            .into_iter()
            .map(|e| e.time)
            .collect()
    }

    /// Every machine note of `name`, in order.
    pub fn machine_notes(&self, name: &str) -> Vec<(SimTime, MachineStateNote)> {
        let id = self.id(name);
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Note {
                    time,
                    by,
                    message: FlowMessage::MachineState(note),
                } if *by == id => Some((*time, *note)),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// Every Source note of `name`, in order.
    pub fn source_notes(&self, name: &str) -> Vec<(SimTime, SourceStateNote)> {
        let id = self.id(name);
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Note {
                    time,
                    by,
                    message: FlowMessage::SourceState(note),
                } if *by == id => Some((*time, *note)),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// The time and item of each part delivered to a sink, in order.
    pub fn delivered(&self) -> Vec<(SimTime, ItemId)> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::ItemDisposed {
                    time,
                    item,
                    how: Disposal::Delivered,
                    ..
                } => Some((*time, *item)),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// The time-weighted share of `name`'s states, by code, to the stated end.
    pub fn state_shares(&self, name: &str) -> [f64; 6] {
        let notes = self.machine_notes(name);
        let mut time = [0.0; 6];
        for pair in notes.windows(2) {
            time[usize::from(pair[0].1.state.code())] +=
                (pair[1].0.as_secs_f64()) - pair[0].0.as_secs_f64();
        }
        let (last_time, last) = notes.last().unwrap();
        time[usize::from(last.state.code())] += self.end.as_secs_f64() - last_time.as_secs_f64();
        let total = self.end.as_secs_f64();
        time.map(|x| x / total)
    }

    /// The variant names the trace states.
    pub fn variant_name(&self, id: VariantId) -> Option<String> {
        self.records.iter().find_map(|r| match r {
            Record::Note {
                message: FlowMessage::VariantName { id: named, name },
                ..
            } if *named == id => Some(name.clone()),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
    }
}

impl Run {
    /// Every routing record, with its time and who wrote it, in order.
    pub fn routes(&self) -> Vec<(SimTime, ComponentId, RouteDecision)> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Decision {
                    time,
                    by,
                    message: FlowMessage::RouteDecision(record),
                } => Some((*time, *by, (**record).clone())),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// Every inspection's outcome record, with its time and who wrote it, in order.
    pub fn inspections(&self) -> Vec<(SimTime, ComponentId, InspectionDecision)> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Decision {
                    time,
                    by,
                    message: FlowMessage::InspectionDecision(record),
                } => Some((*time, *by, **record)),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// The outcomes `name` decided: passed, rework, scrap.
    pub fn outcomes(&self, name: &str) -> [u64; 3] {
        let id = self.id(name);
        let mut counts = [0; 3];
        for (_, by, record) in self.inspections() {
            if by == id {
                counts[usize::from(record.outcome.code())] += 1;
            }
        }
        counts
    }

    /// Every dispatching record, with its time and who wrote it, in order.
    pub fn dispatches(&self) -> Vec<(SimTime, ComponentId, DispatchDecision)> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Decision {
                    time,
                    by,
                    message: FlowMessage::DispatchDecision(record),
                } => Some((*time, *by, (**record).clone())),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// Every `Status` a holder heard from a target: time, from, to, status.
    pub fn statuses(&self) -> Vec<(SimTime, String, String, TargetStatus)> {
        self.records
            .iter()
            .filter_map(|r| match r {
                Record::Event {
                    time,
                    target,
                    from,
                    message: FlowMessage::Status(status),
                    ..
                } => Some((
                    *time,
                    self.name(*from).to_owned(),
                    self.name(*target).to_owned(),
                    **status,
                )),
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => None,
            })
            .collect()
    }

    /// The time and item of each part sent from `from` to `to`.
    pub fn sent(&self, from: &str, to: &str) -> Vec<(SimTime, ItemId)> {
        self.events()
            .into_iter()
            .filter(|e| {
                e.from == from
                    && e.to == to
                    && matches!(e.message, FlowMessage::Arrive(_) | FlowMessage::Return(_))
            })
            .filter_map(|e| e.item.map(|item| (e.time, item)))
            .collect()
    }

    /// The name of the variant of each part, by its order of arrival at `name`.
    pub fn arrival_variants(&self, name: &str) -> Vec<String> {
        self.arrivals(name)
            .iter()
            .filter_map(|e| arrive_attrs(e).and_then(|attrs| self.variant_name(attrs.variant)))
            .collect()
    }
}

/// Recomputes every record of a run from its own fields (ADR-0023 §9): each gives its
/// own choice, except that `first_free` states and does not explain, and a status rule
/// is exempt where an `Accept` crossed a move, which happens only at that instant.
pub fn check_records(r: &Run) {
    for (time, by, record) in r.routes() {
        let chosen = usize::from(record.chosen);
        assert!(chosen < record.candidates.len(), "{record:?}");
        match record.rule {
            RouteRule::When => {
                assert_eq!(chosen, record.candidates.len() - 1, "{record:?}");
                assert_eq!(
                    u64::from(record.edge),
                    u64::from(record.candidates[chosen].id)
                );
                for (i, c) in record.candidates.iter().enumerate() {
                    assert_eq!(c.id as usize, i, "{record:?}");
                    assert_eq!(c.key, u64::from(i == chosen), "{record:?}");
                    assert_eq!(c.room, None, "{record:?}");
                }
                assert_eq!((record.detail, record.crossed), (0, false), "{record:?}");
            }
            RouteRule::Split => {
                let draw = f64::from_bits(record.detail);
                let mut total = 0.0;
                let mut picked = None;
                for (i, c) in record.candidates.iter().enumerate() {
                    total += f64::from_bits(c.key);
                    if picked.is_none() && draw < total {
                        picked = Some(i);
                    }
                    assert_eq!(c.room, None, "{record:?}");
                }
                assert!(total > 0.999_999 && total < 1.000_001, "{record:?}");
                // The last takes what rounding leaves.
                let picked = picked.unwrap_or(record.candidates.len() - 1);
                assert_eq!(picked, chosen, "{record:?}");
                assert!(!record.crossed, "{record:?}");
            }
            RouteRule::FirstFree => {
                for c in &record.candidates {
                    assert_eq!((c.key, c.room), (0, None), "{record:?}");
                }
                assert_eq!((record.detail, record.crossed), (0, false), "{record:?}");
            }
            RouteRule::Preferred | RouteRule::ShortestQueue | RouteRule::LowestUtilization => {
                if record.rule == RouteRule::Preferred {
                    for (i, c) in record.candidates.iter().enumerate() {
                        assert_eq!(c.key, i as u64, "{record:?}");
                    }
                }
                assert!(record.detail <= time.as_nanos(), "{record:?}");
                if record.crossed {
                    // Only at the instant of a move.
                    assert_eq!(record.detail, time.as_nanos(), "{record:?}");
                } else {
                    let best = record
                        .candidates
                        .iter()
                        .enumerate()
                        .min_by_key(|(i, c)| (c.room != Some(true), c.key, *i))
                        .map(|(i, _)| i);
                    assert_eq!(best, Some(chosen), "by {}: {record:?}", r.name(by));
                }
            }
        }
    }
    for (_, by, record) in r.dispatches() {
        let list = &record.candidates;
        assert!(!list.is_empty() && list.len() <= 1024, "{record:?}");
        assert!(record.total >= list.len() as u64, "{record:?}");
        if record.total <= 1024 {
            assert_eq!(record.total, list.len() as u64, "{record:?}");
        }
        for pair in list.windows(2) {
            assert!(
                (pair[0].key, pair[0].since) <= (pair[1].key, pair[1].since),
                "by {}: {record:?}",
                r.name(by)
            );
        }
        // The chosen unit came, and has an item.
        assert!(list[0].item.is_some(), "{record:?}");
    }
}

/// The trace facts of an Inspection (ADR-0035 §6, §7): each outcome record gives its own
/// outcome; a rework is followed at its instant by the part's `Return` from the
/// Inspection to its `rework_to`, a scrap by its disposal there; a part's `reworks` never falls, and is what
/// each record states before its inspection; quality `rework` is carried only between a
/// rework outcome and the part's next inspection. Returns the records checked.
pub fn check_inspections(r: &Run) -> usize {
    let mut reworks: BTreeMap<ItemId, u32> = BTreeMap::new();
    let mut sent_back: BTreeSet<ItemId> = BTreeSet::new();
    let mut checked = 0;
    for (i, record) in r.records.iter().enumerate() {
        match record {
            Record::Decision {
                time,
                by,
                message: FlowMessage::InspectionDecision(d),
            } => {
                checked += 1;
                assert_eq!(d.recomputed(), Some(d.outcome), "{d:?}");
                assert_eq!(
                    d.reworks,
                    reworks.get(&d.item).copied().unwrap_or(0),
                    "{d:?}"
                );
                let was_sent_back = sent_back.remove(&d.item);
                assert!(!d.retest || was_sent_back, "{d:?}");
                let mut same_instant = r.records[i + 1..]
                    .iter()
                    .take_while(|later| later.time() == *time);
                match d.outcome {
                    Outcome::Pass => {}
                    Outcome::Rework => {
                        let back = r.rework_to.get(by).copied();
                        assert!(back.is_some(), "{} has no rework_to", r.name(*by));
                        assert!(
                            same_instant.any(|later| matches!(
                                later,
                                Record::Event { from, target, item: Some(item), message: FlowMessage::Return(_), .. }
                                    if from == by && Some(*target) == back && *item == d.item
                            )),
                            "no return to its rework_to at {time} after {d:?}"
                        );
                        sent_back.insert(d.item);
                        reworks.insert(d.item, d.reworks + 1);
                    }
                    Outcome::Scrap => assert!(
                        same_instant.any(|later| matches!(
                            later,
                            Record::ItemDisposed { item, by: at, how: Disposal::Scrapped, .. }
                                if at == by && *item == d.item
                        )),
                        "no scrap at {time} after {d:?}"
                    ),
                }
            }
            Record::Event {
                item: Some(item),
                message: FlowMessage::Arrive(attrs) | FlowMessage::Return(attrs),
                ..
            } => {
                let carried = attrs.quality.reworks();
                assert_eq!(
                    carried,
                    reworks.get(item).copied().unwrap_or(0),
                    "{record:?}"
                );
                assert_eq!(
                    attrs.quality.state() == QualityState::Rework,
                    sent_back.contains(item),
                    "{record:?}"
                );
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    checked
}

/// What a part carried, if the event is its arrival.
pub fn arrive_attrs(e: &Delivered) -> Option<ItemAttrs> {
    if let FlowMessage::Arrive(attrs) = e.message {
        Some(attrs)
    } else {
        None
    }
}

/// What an offer says about its unit, if the event is such an offer.
pub fn offered_unit(e: &Delivered) -> Option<OfferedUnit> {
    if let FlowMessage::OfferOf(unit) = &e.message {
        Some(**unit)
    } else {
        None
    }
}

pub fn is_arrive(message: &FlowMessage) -> bool {
    matches!(message, FlowMessage::Arrive(_))
}

/// `yaml` with the sections `materials` and `products` before its `components`.
pub fn with_lists(yaml: &str, lists: &str) -> String {
    yaml.replacen("components:\n", &format!("{lists}\ncomponents:\n"), 1)
}

/// What [`check_materials`] knows of a living item.
struct Unit {
    material: String,
    /// What it last arrived with; `None` before.
    attrs: Option<ItemAttrs>,
    /// Where it is, and as the how-manieth arrival of the run.
    at: (ComponentId, usize),
}

/// What a start at `by` consumes for a main part of `variant`: per line of its list, the
/// oldest that have arrived.
fn consumes(
    bom: &[BomLine],
    variant: Option<&String>,
    by: ComponentId,
    alive: &BTreeMap<ItemId, Unit>,
) -> Vec<(ComponentId, ItemId)> {
    let mut parts = Vec::new();
    for line in bom {
        let mut there: Vec<(usize, ItemId)> = alive
            .iter()
            .filter(|(_, u)| u.at.0 == by && u.attrs.is_some())
            .filter(|(_, u)| u.material == line.material().id())
            .map(|(item, u)| (u.at.1, *item))
            .collect();
        there.sort_unstable();
        let takes = variant.map_or(line.qty(), |variant| line.qty_of(variant));
        let takes = usize::try_from(takes.get()).unwrap();
        assert!(there.len() >= takes, "short of a part of {bom:?}");
        parts.extend(there[..takes].iter().map(|(_, item)| (by, *item)));
    }
    parts
}

/// The components of type Assembly.
fn assemblies(r: &Run, model: &Model) -> BTreeSet<ComponentId> {
    let components = model.document().components().iter();
    components
        .filter(|c| c.params::<Assembly>().is_some())
        .map(|c| r.id(c.id()))
        .collect()
}

/// The components of type Split.
fn splits(r: &Run, model: &Model) -> BTreeSet<ComponentId> {
    let components = model.document().components().iter();
    components
        .filter(|c| c.params::<Split>().is_some())
        .map(|c| r.id(c.id()))
        .collect()
}

/// What each piece of a Split is, and the unit it came from, from the trace alone
/// (ADR-0055 §5): the pieces of a line are numbered in a row and then noted, the lines of
/// one unit come one after the other, and then the unit is consumed; no event between.
fn pieces(r: &Run, model: &Model) -> BTreeMap<ItemId, (String, ItemId)> {
    let ids = model.document().material_ids();
    let splits = splits(r, model);
    let mut pieces = BTreeMap::new();
    let mut unnamed: Vec<ItemId> = Vec::new();
    let mut unit: Option<ItemId> = None;
    for record in &r.records {
        match record {
            Record::ItemCreated { item, by, .. } if splits.contains(by) => unnamed.push(*item),
            Record::Note {
                by,
                message:
                    FlowMessage::Pieces {
                        first,
                        count,
                        from,
                        material,
                    },
                ..
            } => {
                assert!(splits.contains(by) && *count > 0, "{record:?}");
                let row = (0..u64::from(*count)).map(|n| ItemId::from_raw(first.as_u64() + n));
                assert!(unnamed.iter().copied().eq(row), "{record:?}");
                assert_eq!(*unit.get_or_insert(*from), *from, "{record:?}");
                let name = ids[usize::from(material.get())];
                pieces.extend(unnamed.drain(..).map(|p| (p, (name.to_owned(), *from))));
            }
            Record::ItemDisposed { item, by, how, .. } if splits.contains(by) => {
                assert_eq!(*how, Disposal::Consumed);
                assert!(unnamed.is_empty(), "{record:?}");
                assert!(unit.take().is_none_or(|unit| unit == *item), "{record:?}");
            }
            Record::Event { .. } => {
                assert!(unnamed.is_empty() && unit.is_none(), "{record:?}");
            }
            Record::ItemCreated { .. }
            | Record::Note { .. }
            | Record::ItemDisposed { .. }
            | Record::Decision { .. } => {}
        }
    }
    assert!(unnamed.is_empty() && unit.is_none());
    pieces
}

/// The new unit carries what its main part carried, unchecked.
fn check_taken_over(attrs: &ItemAttrs, main: &ItemAttrs) {
    assert_eq!(
        (attrs.variant, attrs.priority, attrs.due()),
        (main.variant, main.priority, main.due())
    );
    assert_eq!(attrs.quality.reworks(), 0);
    assert_ne!(attrs.quality.state(), QualityState::Rework);
}

/// The parts list of `product`.
fn bom<'a>(model: &'a Model, product: &str) -> &'a [BomLine] {
    let products = model.document().products();
    products.iter().find(|p| p.id() == product).unwrap().bom()
}

/// Whether `next` is the note of the new unit `item`.
fn noted(next: Option<&Record<FlowMessage>>, item: ItemId) -> bool {
    matches!(
        next,
        Some(Record::Note { message: FlowMessage::Assembled { item: new, .. }, .. }) if *new == item
    )
}

/// The trace facts of materials (ADR-0054 §3, §5, §6), recounted from the trace alone:
/// per material, created = alive + gone at every record; each unit keeps its material; an
/// Assembly's new unit comes with its note, then exactly its list's quantities for the
/// oldest main part's variant, the oldest that had arrived there; the new unit carries
/// that part's variant, priority and due date, unchecked; and nothing is consumed
/// otherwise, but by a Split, whose pieces carry on what their unit carried ([`pieces`]);
/// how many there are, the test says.
/// Returns the units made of each product, and the pieces of each material.
pub fn check_materials(r: &Run, model: &Model) -> BTreeMap<String, u64> {
    let ids = model.document().material_ids();
    let assemblies = assemblies(r, model);
    let splits = splits(r, model);
    let pieces = pieces(r, model);
    let mut gives: BTreeMap<ComponentId, String> = BTreeMap::new();
    let mut variants: BTreeMap<VariantId, String> = BTreeMap::new();
    let mut alive: BTreeMap<ItemId, Unit> = BTreeMap::new();
    let mut made: BTreeMap<String, u64> = BTreeMap::new();
    let mut takes_over: BTreeMap<ItemId, ItemAttrs> = BTreeMap::new();
    // Parts still to be consumed by the start just noted, in the order of its list.
    let mut due: Vec<(ComponentId, ItemId)> = Vec::new();
    let (mut created, mut gone, mut arrivals) = (0, 0, 0);
    for (i, record) in r.records.iter().enumerate() {
        let consumed =
            matches!(record, Record::ItemDisposed { how, .. } if *how == Disposal::Consumed);
        assert!(due.is_empty() || consumed, "{record:?} before its parts");
        match record {
            Record::Note {
                by,
                message: FlowMessage::MaterialName { id, name },
                ..
            } => {
                assert_eq!(ids[usize::from(id.get())], name);
                let before = gives.insert(*by, name.clone());
                assert!(before.is_none() || splits.contains(by));
            }
            Record::Note {
                message: FlowMessage::VariantName { id, name },
                ..
            } => {
                variants.insert(*id, name.clone());
            }
            Record::Note {
                by,
                message:
                    FlowMessage::Assembled {
                        item,
                        main,
                        material,
                    },
                ..
            } => {
                let product = ids[usize::from(material.get())];
                assert_eq!(gives[by], product);
                assert!(
                    matches!(&r.records[i - 1], Record::ItemCreated { item: new, .. } if new == item)
                );
                let of_main = alive[main].attrs.unwrap();
                let variant = variants.get(&of_main.variant);
                due = consumes(bom(model, product), variant, *by, &alive);
                assert_eq!(due[0].1, *main, "the oldest main part");
                due.reverse();
                takes_over.insert(*item, of_main);
                *made.entry(product.to_owned()).or_default() += 1;
            }
            Record::ItemCreated { item, by, .. } => {
                created += 1;
                let material = if let Some((material, unit)) = pieces.get(item) {
                    takes_over.insert(*item, alive[unit].attrs.unwrap());
                    *made.entry(material.clone()).or_default() += 1;
                    material
                } else {
                    &gives[by]
                };
                let unit = Unit {
                    material: material.clone(),
                    attrs: None,
                    at: (*by, 0),
                };
                assert!(alive.insert(*item, unit).is_none());
                let assembled = noted(r.records.get(i + 1), *item);
                assert_eq!(assembled, assemblies.contains(by), "{record:?}");
            }
            Record::ItemDisposed { item, by, .. } => {
                gone += 1;
                assert!(alive.remove(item).is_some());
                if consumed && !splits.contains(by) {
                    assert_eq!(due.pop(), Some((*by, *item)), "{record:?}");
                }
            }
            Record::Event {
                item: Some(item),
                target,
                message: FlowMessage::Arrive(attrs) | FlowMessage::Return(attrs),
                ..
            } => {
                arrivals += 1;
                let unit = alive.get_mut(item).unwrap();
                let carried = attrs.material.map(|id| ids[usize::from(id.get())]);
                assert_eq!(carried, Some(unit.material.as_str()), "{record:?}");
                if let Some(main) = takes_over.remove(item) {
                    check_taken_over(attrs, &main);
                }
                unit.attrs = Some(*attrs);
                unit.at = (*target, arrivals);
            }
            Record::Event { .. } | Record::Note { .. } | Record::Decision { .. } => {}
        }
        assert_eq!(created, alive.len() + gone);
    }
    made
}
