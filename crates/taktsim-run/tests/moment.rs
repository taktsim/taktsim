//! [`Moment`], the state read from a run's records (ADR-0061 §4), checked against what
//! does not read them the same way: what the components themselves hold, the notes of the
//! domain read here directly, the engine's own counts, the KPIs of the result, and cases
//! computed by hand.

#![allow(clippy::unwrap_used)] // Helpers of tests.
#![allow(clippy::cast_precision_loss)] // How many people a group has.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use taktsim_components::{EquipmentMessage, Flow, FlowMessage, MaterialId, RunOptions, standard};
use taktsim_core::{
    ComponentId, Disposal, EngineConfig, ItemId, NoTrace, RunLimits, RunOutcome, TraceRecord,
    TraceSink,
};
use taktsim_model::{Format, Loader, Model};
use taktsim_run::{FailureClass, Moment, ResultDocument, Scalar, UnstoredRequest, run_unstored};
use taktsim_units::{SimDuration, SimTime};

/// The events of a model that are compared one by one.
const EVENTS: u64 = 6_000;

fn load(text: &str) -> Model {
    Loader::new(standard().unwrap().catalog())
        .load_str(text, Format::Yaml)
        .unwrap()
}

/// Every reference model and a few more, by file name.
fn reference_models() -> Vec<(String, Model)> {
    let benchmarks = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks");
    let mut found: Vec<_> = std::fs::read_dir(benchmarks.join("models"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"))
        .collect();
    found.push(benchmarks.join("reality-check").join("heavy_clay.yaml"));
    // A Line that changes over as a whole, which no reference model has.
    found.push(benchmarks.join("try-it/joint-changeover").join("line.yaml"));
    // A line that has units when its run starts, which no reference model has.
    found.push(benchmarks.join("try-it/monday").join("line.yaml"));
    found.sort();
    let models: Vec<_> = found
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, load(&std::fs::read_to_string(path).unwrap()))
        })
        .collect();
    assert!(models.len() > 20, "only {} models", models.len());
    models
}

/// What a person or a piece does, since when, at which station, and with which unit.
type Person = (&'static str, SimTime, Option<ComponentId>, Option<u64>);

/// What the notes of the domain say, read here without the bridge.
#[derive(Default)]
struct Notes {
    /// Per component: its state, since when, its units in work and the variant it is
    /// being set up for.
    states: BTreeMap<usize, (&'static str, SimTime, u32, Option<u16>)>,
    /// The time in each state that is over.
    times: BTreeMap<(usize, &'static str), u64>,
    /// What each person of a group does, since when, and where; of a piece of equipment,
    /// with the unit that has it.
    people: BTreeMap<(usize, u16), Person>,
    shifts: BTreeMap<usize, Option<u32>>,
    /// What each component last changed over to.
    changes: BTreeMap<usize, u16>,
    /// The end of each unit, by component and kind.
    ends: BTreeMap<(usize, &'static str), u64>,
}

impl Notes {
    fn note(&mut self, by: usize, time: SimTime, state: &'static str, busy: u32, to: Option<u16>) {
        let since = match self.states.get(&by) {
            Some((before, since, ..)) if *before == state => *since,
            Some((before, since, ..)) => {
                *self.times.entry((by, *before)).or_default() += time.as_nanos() - since.as_nanos();
                time
            }
            None => time,
        };
        self.states.insert(by, (state, since, busy, to));
    }

    fn person(&mut self, who: (usize, u16), now: Person) {
        if let Some((before, since, ..)) = self.people.insert(who, now) {
            *self.times.entry((who.0, before)).or_default() += now.1.as_nanos() - since.as_nanos();
        }
    }

    fn read(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        match record {
            TraceRecord::Note { time, by, message } => {
                let by = by.index();
                if let FlowMessage::MachineState(note) = message {
                    let to = note.setup_variant.map(taktsim_components::VariantId::get);
                    self.note(by, *time, note.state.as_str(), note.units_in_cycle, to);
                } else if let FlowMessage::PersonState(note) = message {
                    let at = note.at.map(|(station, _)| station);
                    let now = (note.state.as_str(), *time, at, None);
                    self.person((by, note.person), now);
                } else if let FlowMessage::Equipment(EquipmentMessage::State(note)) = message {
                    let unit = note.unit.map(ItemId::as_u64);
                    let now = (note.state.as_str(), *time, None, unit);
                    self.person((by, note.piece), now);
                } else if let FlowMessage::SourceState(note) = message {
                    self.note(by, *time, note.state.as_str(), 0, None);
                } else if let FlowMessage::LineState(state) = message {
                    let to = (state.as_str() == "setup").then(|| self.changes[&by]);
                    self.note(by, *time, state.as_str(), 0, to);
                } else if let FlowMessage::Changeover { to, .. } = message {
                    self.changes.insert(by, to.get());
                } else if let FlowMessage::CalendarState(note) = message {
                    self.note(by, *time, note.state().as_str(), 0, None);
                    let shift = note.shift().map(|shift| shift.number);
                    self.shifts.insert(by, shift);
                }
            }
            TraceRecord::ItemDisposed { by, how, .. } => {
                let how = match how {
                    Disposal::Delivered => "delivered",
                    Disposal::Scrapped => "scrapped",
                    Disposal::Consumed => "consumed",
                };
                *self.ends.entry((by.index(), how)).or_default() += 1;
            }
            TraceRecord::Event { .. }
            | TraceRecord::ItemCreated { .. }
            | TraceRecord::Decision { .. } => {}
        }
    }

    fn time(&self, by: usize, state: &'static str, now: SimTime) -> u64 {
        let over = self.times.get(&(by, state)).copied().unwrap_or_default();
        let people = self.people.iter().filter(|((of, _), _)| *of == by);
        let own = self.states.get(&by).map(|(open, since, ..)| (open, since));
        people
            .map(|(_, (open, since, ..))| (open, since))
            .chain(own)
            .filter(|(open, _)| **open == state)
            .fold(over, |all, (_, since)| {
                all + now.as_nanos() - since.as_nanos()
            })
    }
}

/// Reads a run both ways as it goes on.
struct Both {
    moment: Moment<Flow>,
    notes: Notes,
    /// The cycles under way: their start and working time, as noted.
    cycles: BTreeMap<u64, (SimTime, Option<SimDuration>)>,
    /// How many cycles ended.
    ended: u64,
    /// Units that moved in the last event, with where from.
    moved: Vec<(u64, usize)>,
}

impl TraceSink<FlowMessage> for Both {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event {
            item: Some(item),
            from,
            ..
        } = record
        {
            self.moved.push((item.as_u64(), from.index()));
        }
        // As a cycle ends, exactly its working time is done, however often it paused.
        if let TraceRecord::Event {
            time,
            message: FlowMessage::CycleDone { item },
            ..
        } = record
        {
            let (started, work) = self.cycles.remove(&item.as_u64()).unwrap();
            let unit = self.moment.unit(*item).unwrap();
            let cycle = self.moment.cycle(unit, *time).unwrap();
            assert_eq!((cycle.started, cycle.work), (started, work));
            assert_eq!(Some(cycle.done), work, "{item:?} at {time}");
            self.ended += 1;
        }
        if let TraceRecord::Note {
            time,
            message: FlowMessage::CycleStarted { item, work },
            ..
        } = record
        {
            let again = self.cycles.insert(item.as_u64(), (*time, *work));
            assert_eq!(again, None, "{item:?} at {time}");
        }
        self.moment.push(record).unwrap();
        self.notes.read(record);
        if let TraceRecord::Event { time, .. } = record {
            let under_way = self
                .moment
                .units()
                .filter_map(|(id, unit)| Some((id.as_u64(), self.moment.cycle(unit, *time)?)))
                .map(|(id, cycle)| (id, (cycle.started, cycle.work)))
                .collect::<BTreeMap<_, _>>();
            assert_eq!(under_way, self.cycles, "at {time}");
        }
    }
}

fn both(model: &Model) -> Both {
    Both {
        moment: Moment::new(&standard().unwrap(), model.document()),
        notes: Notes::default(),
        cycles: BTreeMap::new(),
        ended: 0,
        moved: Vec::new(),
    }
}

/// The state of every component, against the notes.
fn states_agree(name: &str, both: &Both, components: usize, now: SimTime) {
    let Both { moment, notes, .. } = both;
    for index in 0..components {
        let id = ComponentId::from_index(index);
        let component = moment.component(id).unwrap();
        let read = component.state().map(|state| {
            let to = moment.changing_to(id).map(|(dimension, class)| {
                assert_eq!(dimension, "variant", "{name}");
                class
            });
            (state.name, state.since, state.in_progress, to)
        });
        assert_eq!(
            read.as_ref(),
            notes.states.get(&index),
            "{name}, {index} at {now}"
        );
        for (state, time) in component.times(now) {
            assert_eq!(
                time.as_nanos(),
                notes.time(index, state, now),
                "{name}, {index} in {state} at {now}"
            );
        }
        for (person, now) in component.people().iter().enumerate() {
            let person = u16::try_from(person).unwrap();
            let read = now.state.map(|state| {
                let at = now.at.map(|(station, _)| station);
                (state, now.since, at, now.unit)
            });
            assert_eq!(
                read.as_ref(),
                notes.people.get(&(index, person)),
                "{name}, {person} of {index}"
            );
        }
        assert_eq!(
            component.shift(),
            notes.shifts.get(&index).copied().flatten(),
            "{name}, {index} at {now}"
        );
        let ends = |how| notes.ends.get(&(index, how)).copied().unwrap_or_default();
        assert_eq!(component.delivered(), ends("delivered"), "{name}, {index}");
        assert_eq!(component.scrapped(), ends("scrapped"), "{name}, {index}");
    }
}

/// At every event of every reference model, up to [`EVENTS`]: where each unit is, in the
/// order they came to a Buffer, is what the components hold, and what each component does
/// is what it noted.
///
/// A unit on its way is in neither's hold while the state still has it where it left:
/// it arrives within the same instant, from there.
#[test]
fn what_is_read_is_what_the_components_hold() {
    let registry = standard().unwrap();
    std::thread::scope(|scope| {
        for (name, model) in reference_models() {
            let registry = &registry;
            scope.spawn(move || {
                let document = model.document();
                let config = EngineConfig::new(document.model().seed().unwrap_or(1));
                let mut engine = registry.build(document, config).unwrap();
                let components = document.components();
                let horizon = SimTime::from_nanos(document.experiment().horizon().as_nanos());
                let mut both = both(&model);
                // The units on their way, and where the state still has them.
                let mut away: BTreeMap<u64, usize> = BTreeMap::new();
                let mut before = SimTime::START;
                let mut seen_away = 0;
                for event in 0..EVENTS {
                    both.moved.clear();
                    let limits = RunLimits::until(horizon).max_events(u64::from(event > 0));
                    let summary = engine.run(limits, &mut both).unwrap();
                    // The clock may go on to the horizon after the last event.
                    let now = both.moment.time();
                    if now > before {
                        assert!(away.is_empty(), "{name}: {away:?} left before {before}");
                        before = now;
                    }
                    for (item, from) in &both.moved {
                        assert_eq!(away.remove(item), Some(*from), "{name}, {item}");
                    }
                    let known = std::mem::take(&mut away);
                    let mut alive = 0;
                    for (index, component) in components.iter().enumerate() {
                        let id = ComponentId::from_index(index);
                        let mut held = Vec::new();
                        engine.held_items(id, &mut |item| held.push(item));
                        let mut read: Vec<ItemId> = Vec::new();
                        for (item, unit) in both.moment.units_at(id) {
                            assert_eq!(unit.component(), id);
                            alive += 1;
                            if held.contains(&item) {
                                read.push(item);
                            } else {
                                away.insert(item.as_u64(), index);
                            }
                        }
                        if component.type_name() != "Buffer" {
                            held.sort_unstable();
                            read.sort_unstable();
                        }
                        assert_eq!(read, held, "{name}, {} at {}", component.id(), now);
                    }
                    assert_eq!(both.moment.units().count(), alive, "{name}");
                    for (item, from) in &known {
                        assert_eq!(away.get(item), Some(from), "{name}: {item} came unnoticed");
                    }
                    seen_away += away.len();
                    states_agree(&name, &both, components.len(), now);
                    if summary.outcome != RunOutcome::EventLimit {
                        break;
                    }
                }
                assert!(seen_away > 0, "{name}: no unit was ever on its way");
            });
        }
    });
}

/// The value of `metric` whose label `state` is `state`, or its only one.
fn value(result: &ResultDocument, metric: &str, state: Option<&str>) -> Option<Scalar> {
    let metric = result.metrics.iter().find(|m| m.name == metric)?;
    let row = metric.values.iter().find(|row| {
        let label = row.labels.as_ref().and_then(|labels| labels.get("state"));
        label.map(String::as_str) == state
    })?;
    Some(row.value)
}

/// At the end of every reference model, or after [`LIMIT`] events of a long one: times,
/// deliveries and scrap against the result's KPIs, which another fold made, and against
/// the engine's counts.
#[test]
fn the_end_agrees_with_the_kpis_and_the_engine() {
    const LIMIT: u64 = 60_000;
    let registry = standard().unwrap();
    std::thread::scope(|scope| {
        for (name, model) in reference_models() {
            let registry = &registry;
            scope.spawn(move || {
                let document = model.document();
                let mut read = both(&model);
                let request = UnstoredRequest {
                    seed: Some(document.model().seed().unwrap_or(1)),
                    max_events: Some(LIMIT),
                    ..UnstoredRequest::default()
                };
                let result = run_unstored(registry, &model, &request, &mut read).unwrap();
                let end = SimTime::from_nanos(result.runs[0].end_time.as_nanos());
                let components = document.components();
                states_agree(&name, &read, components.len(), end);
                // A steady state's shares are of the time after its warm-up.
                let whole = document.experiment().warm_up().is_none();
                let mut shares = 0;
                let (mut delivered, mut scrapped) = (0, 0);
                for (index, entry) in components.iter().enumerate() {
                    let now = read
                        .moment
                        .component(ComponentId::from_index(index))
                        .unwrap();
                    delivered += now.delivered();
                    scrapped += now.scrapped();
                    for (kpi, read) in
                        [("delivered", now.delivered()), ("scrapped", now.scrapped())]
                    {
                        match value(&result, &format!("{kpi}({})", entry.id()), None) {
                            Some(stated) => assert_eq!(stated, Scalar::Integer(read), "{name}"),
                            None => assert_eq!(read, 0, "{name}: {kpi}({})", entry.id()),
                        }
                    }
                    for (state, time) in now.times(end).filter(|_| whole) {
                        let shares_of = format!("state_shares({})", entry.id());
                        let stated = match value(&result, &shares_of, Some(state)) {
                            Some(Scalar::Integer(0)) => 0.0,
                            Some(Scalar::Integer(1)) => 1.0,
                            Some(Scalar::Number(share)) => share,
                            Some(other) => panic!("{name}: {other:?}"),
                            None => continue,
                        };
                        // Of a group, the time of all its people.
                        let people = now.people().len().max(1) as f64;
                        let share = time.as_secs_f64() / end.as_secs_f64() / people;
                        assert!((share - stated).abs() < 1e-9, "{name}: {share}, {stated}");
                        shares += 1;
                    }
                }
                assert!(!whole || shares > 0, "{name}: no share was compared");
                let works = components
                    .iter()
                    .any(|entry| entry.type_name() == "Machine");
                assert!(!works || read.ended > 0, "{name}: no cycle ended");
                let options = match result.runs[0].seed {
                    Some(seed) => RunOptions::new().seed(seed),
                    None => RunOptions::new().no_seed(),
                };
                let report = registry
                    .prepare(&model, options.max_events(LIMIT))
                    .unwrap()
                    .run(&mut NoTrace)
                    .unwrap();
                assert_eq!(delivered, report.items.delivered.get(), "{name}");
                assert_eq!(scrapped, report.items.scrapped.get(), "{name}");
            });
        }
    });
}

/// The moment of a run of `text`, whose engine stops at `horizon`.
fn at_the_end(text: &str) -> Moment<Flow> {
    let model = load(text);
    let mut both = both(&model);
    let request = UnstoredRequest::default();
    run_unstored(&standard().unwrap(), &model, &request, &mut both).unwrap();
    both.moment
}

/// A unit's orders, variant, material, the component before and its arrival.
type Described = (Vec<u32>, String, String, Option<ComponentId>, SimTime);

/// Computed by hand. Orders `one` (2 `a`) and `two` (3 `b`) are released at the start, at
/// 06:00. `cut` takes 1 min and needs 5 min to change over; its first unit needs no
/// change. So units leave it at 1 and 2 min, it changes over from 2 to 7 min, and more
/// leave at 8 and 9 min. `pack` works an hour on the first, with the part for its next
/// unit beside it; the belt holds the others.
#[test]
fn units_carry_their_order_variant_and_way() {
    let model = |horizon: &str| {
        format!(
            "format: \"1.0\"\nmodel: {{name: m}}\n\
             experiment: {{type: terminating, horizon: {horizon}, start: \"2026-03-02T06:00:00+01:00\"}}\n\
             materials: [{{id: bar, unit: parts}}]\n\
             products: [{{id: part, bom: [{{material: bar, qty: 1 parts}}]}}]\n\
             orders:\n\
             - {{id: one, product: part, variant: a, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-03\"}}\n\
             - {{id: two, product: part, variant: b, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-03\"}}\n\
             components:\n\
             - {{id: bars, type: Source, material: bar, releases: orders, variants: [a, b]}}\n\
             - {{id: cut, type: Machine, cycle_time: 1min, setup: {{per_variant: 5min}}}}\n\
             - {{id: belt, type: Buffer, capacity: 10 parts}}\n\
             - {{id: pack, type: Assembly, produces: part, cycle_time: 1h}}\n\
             - {{id: out, type: Sink}}\n\
             flow: [[bars, cut, belt, pack, out]]\n"
        )
    };
    let [bars, cut, belt, pack] = [0, 1, 2, 3].map(ComponentId::from_index);
    let minutes = |n: u64| SimTime::from_nanos(n * 60_000_000_000);

    // At 4 min: it changes over to `b`, with the third unit waiting inside.
    let moment = at_the_end(&model("4min"));
    let state = *moment.component(cut).unwrap().state().unwrap();
    assert_eq!((state.name, state.since), ("setup", minutes(2)));
    let (dimension, class) = moment.changing_to(cut).unwrap();
    assert_eq!(moment.class_name(dimension, class), Some("b"));
    let spent: BTreeMap<_, _> = moment.component(cut).unwrap().times(minutes(4)).collect();
    assert_eq!(spent["busy"].to_string(), "2min");
    assert_eq!(spent["setup"].to_string(), "2min");
    assert_eq!(spent["idle"].to_string(), "0s");

    // At 9 min 30 s, with the fifth being cut.
    let moment = at_the_end(&model("570s"));
    assert_eq!(moment.changing_to(cut), None);
    let describe = |id| -> Vec<Described> {
        moment
            .units_at(id)
            .map(|(_, unit)| {
                let class = |dimension| {
                    let class = moment.class(unit, dimension).unwrap();
                    moment.class_name(dimension, class).unwrap().to_owned()
                };
                let (variant, material) = (class("variant"), class("material"));
                (
                    unit.groups().to_vec(),
                    variant,
                    material,
                    unit.before(),
                    unit.arrived(),
                )
            })
            .collect()
    };
    let unit = |group, variant: &str, material: &str, before, arrived| {
        (
            vec![group],
            variant.to_owned(),
            material.to_owned(),
            before,
            arrived,
        )
    };
    assert_eq!(describe(bars), []);
    assert_eq!(describe(cut), [unit(1, "b", "bar", Some(bars), minutes(9))]);
    // Half of its minute is done. Of the packing hour, begun at 1 min, 8.5 min are; the
    // part beside it is not worked on.
    let now = SimTime::from_nanos(570_000_000_000);
    let cycles = |id| -> Vec<Option<(SimTime, Option<String>, String)>> {
        moment
            .units_at(id)
            .map(|(_, unit)| {
                let cycle = moment.cycle(unit, now)?;
                let work = cycle.work.map(|work| work.to_string());
                Some((cycle.started, work, cycle.done.to_string()))
            })
            .collect()
    };
    let cycle = |started, work: &str, done: &str| {
        Some((minutes(started), Some(work.to_owned()), done.to_owned()))
    };
    assert_eq!(cycles(cut), [cycle(9, "1min", "30s")]);
    assert_eq!(cycles(belt), [None, None]);
    assert_eq!(cycles(pack), [cycle(1, "1h", "510s"), None]);
    let from_cut = |minute| unit(1, "b", "bar", Some(cut), minutes(minute));
    assert_eq!(describe(belt), [from_cut(8), from_cut(9)]);
    // What it makes takes over the order and variant of its main part, and is a `part`.
    let made = unit(0, "a", "part", None, minutes(1));
    let next = unit(0, "a", "bar", Some(belt), minutes(2));
    assert_eq!(describe(pack), [made, next]);
}

/// Computed by hand. Unit 0 is of order 2, unit 1 of order 0, unit 2 of order 2 and unit 3
/// of none. An Assembly makes box 4 of all four, with unit 0 as its main part: it is of
/// orders 2 and 0. Unit 5, of order 1, comes from another component a minute later: what the
/// Assembly takes then does not go into the box. A Split cuts the box into units 6
/// and 7: each is of both orders.
#[test]
fn what_is_made_of_units_is_of_the_orders_of_all_of_them() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
         components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
         flow: [[source, cut, sink]]\n",
    );
    let mut moment = both(&model).moment;
    let [source, by] = [0, 1].map(ComponentId::from_index);
    let unit = ItemId::from_raw;
    let material = MaterialId::new(0);
    let mut push = |minute: u64, records: &[Step]| {
        let time = SimTime::from_nanos(minute * 60_000_000_000);
        for step in records {
            let record = match step {
                Step::Made(item) => TraceRecord::ItemCreated {
                    time,
                    item: unit(*item),
                    by,
                },
                Step::MadeBefore(item) => TraceRecord::ItemCreated {
                    time,
                    item: unit(*item),
                    by: source,
                },
                Step::Came(item) => TraceRecord::Event {
                    seq: 0,
                    time,
                    target: by,
                    from: source,
                    message: &FlowMessage::Pick,
                    item: Some(unit(*item)),
                },
                Step::Consumed(item) => TraceRecord::ItemDisposed {
                    time,
                    item: unit(*item),
                    by,
                    how: Disposal::Consumed,
                },
                Step::Note(message) => TraceRecord::Note { time, by, message },
            };
            moment.push(&record).unwrap();
        }
        moment
            .units()
            .map(|(id, unit)| (id.as_u64(), unit.groups().to_vec()))
            .collect::<Vec<_>>()
    };
    let released = |item, order| {
        let item = unit(item);
        Step::Note(FlowMessage::Released { item, order })
    };
    let parts = push(
        1,
        &[
            Step::Made(0),
            released(0, 2),
            Step::Made(1),
            released(1, 0),
            Step::Made(2),
            released(2, 2),
            Step::Made(3),
        ],
    );
    let of = |item, orders: &[u32]| (item, orders.to_vec());
    assert_eq!(parts, [of(0, &[2]), of(1, &[0]), of(2, &[2]), of(3, &[])]);
    let boxed = Step::Note(FlowMessage::Assembled {
        item: unit(4),
        main: unit(0),
        material,
    });
    let made = push(
        2,
        &[
            Step::Made(4),
            boxed,
            Step::Consumed(0),
            Step::Consumed(1),
            Step::Consumed(2),
            Step::Consumed(3),
        ],
    );
    assert_eq!(made, [of(4, &[2, 0])]);
    push(2, &[Step::MadeBefore(5), released(5, 1)]);
    let later = push(3, &[Step::Came(5), Step::Consumed(5)]);
    assert_eq!(later, [of(4, &[2, 0])]);
    let pieces = Step::Note(FlowMessage::Pieces {
        first: unit(6),
        count: 2,
        from: unit(4),
        material,
    });
    let cut = push(
        4,
        &[Step::Made(6), Step::Made(7), pieces, Step::Consumed(4)],
    );
    assert_eq!(cut, [of(6, &[0, 2]), of(7, &[0, 2])]);
}

/// One record of a run written by hand.
enum Step {
    /// Made by the Machine.
    Made(u64),
    /// Made by the Source.
    MadeBefore(u64),
    /// Moved from the Source to the Machine.
    Came(u64),
    Consumed(u64),
    Note(FlowMessage),
}

/// When the last unit of each order of `order_week` left, and how many were scrapped, as
/// read from the units while they are there, against the KPIs of the orders. Five cartons
/// are of two orders, and one is the last of the order that is not its main part's.
#[test]
fn the_orders_of_units_are_those_the_kpis_count() {
    let models = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models");
    let model = load(&std::fs::read_to_string(models.join("order_week.yaml")).unwrap());
    let mut ends = OrderEnds {
        moment: both(&model).moment,
        last: BTreeMap::new(),
        scrapped: BTreeMap::new(),
        mixed: BTreeSet::new(),
    };
    let request = UnstoredRequest::default();
    let result = run_unstored(&standard().unwrap(), &model, &request, &mut ends).unwrap();
    assert_eq!(ends.mixed.len(), 5);
    assert!(ends.mixed.contains(&846), "{:?}", ends.mixed);
    let stated = |metric: &str| -> BTreeMap<String, f64> {
        let metric = result.metrics.iter().find(|m| m.name == metric).unwrap();
        let of_orders = metric.values.iter().filter_map(|row| {
            let order = row.labels.as_ref()?.get("order")?.clone();
            let value = match row.value {
                Scalar::Integer(value) => f64::from(u32::try_from(value).unwrap()),
                Scalar::Number(value) => value,
                Scalar::Flag(_) => panic!("{order} has a flag"),
            };
            Some((order, value))
        });
        of_orders.collect()
    };
    let named = |order: &u32| format!("W10-{}", order + 1);
    // The last order is still being made at the end.
    let inside = |order| {
        let mut units = ends.moment.units();
        units.any(|(_, unit)| unit.groups().contains(order))
    };
    let last: BTreeMap<_, _> = ends
        .last
        .iter()
        .filter(|(order, _)| !inside(order))
        .map(|(order, time)| (named(order), time.as_secs_f64()))
        .collect();
    assert_eq!(last.len(), 6);
    assert_eq!(last, stated("order_completion()"));
    let scrapped: BTreeMap<_, _> = ends
        .scrapped
        .iter()
        .map(|(order, count)| (named(order), f64::from(*count)))
        .collect();
    assert_eq!(scrapped, stated("order_scrapped()"));
}

/// What becomes of the units of each order, by the orders the moment gives them.
struct OrderEnds {
    moment: Moment<Flow>,
    last: BTreeMap<u32, SimTime>,
    scrapped: BTreeMap<u32, u32>,
    /// The units that left and were of more than one order.
    mixed: BTreeSet<u64>,
}

impl TraceSink<FlowMessage> for OrderEnds {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::ItemDisposed {
            time, item, how, ..
        } = record
            && *how != Disposal::Consumed
        {
            let orders = self.moment.unit(*item).unwrap().groups();
            for order in orders {
                self.last.insert(*order, *time);
                if *how == Disposal::Scrapped {
                    *self.scrapped.entry(*order).or_default() += 1;
                }
            }
            if orders.len() > 1 {
                self.mixed.insert(item.as_u64());
            }
        }
        self.moment.push(record).unwrap();
    }
}

/// Records that cannot follow the ones before them, and a state that a type does not
/// declare, are refused as they are for the KPIs.
#[test]
fn impossible_records_are_refused() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
         components: [{id: source, type: Source}, {id: belt, type: Buffer, capacity: 1 parts}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
         flow: [[source, belt, cut, sink]]\n",
    );
    let time = SimTime::from_nanos(7);
    let item = ItemId::from_raw(0);
    let [source, belt, cut, nowhere] = [0, 1, 2, 9].map(ComponentId::from_index);
    let created = |by| TraceRecord::<FlowMessage>::ItemCreated { time, item, by };
    let moved = |from, target| TraceRecord::Event {
        seq: 0,
        time,
        target,
        from,
        message: &FlowMessage::Pick,
        item: Some(item),
    };
    let left = |by| TraceRecord::ItemDisposed {
        time,
        item,
        by,
        how: Disposal::Scrapped,
    };
    let blocked = FlowMessage::SourceState(taktsim_components::SourceStateNote {
        state: taktsim_components::SourceState::Blocked,
        held: 0,
    });
    let note = |by| TraceRecord::Note {
        time,
        by,
        message: &blocked,
    };
    let conservation = "run.kpi_conservation";
    for (records, expected) in [
        (vec![created(source), created(source)], conservation),
        (vec![created(nowhere)], conservation),
        (vec![moved(source, belt)], conservation),
        (vec![created(source), moved(belt, cut)], conservation),
        (vec![created(source), moved(source, nowhere)], conservation),
        (vec![created(source), left(belt)], conservation),
        (
            vec![created(source), left(source), left(source)],
            conservation,
        ),
        (vec![note(belt)], "run.kpi_undeclared_state"),
    ] {
        let mut moment = both(&model).moment;
        let (last, before) = records.split_last().unwrap();
        for record in before {
            moment.push(record).unwrap();
        }
        let failure = moment.push(last).unwrap_err();
        assert_eq!(failure.class, FailureClass::RunFailed);
        assert_eq!(failure.diagnostics[0].type_name, expected, "{last:?}");
        assert_eq!(failure.diagnostics[0].time.unwrap().as_nanos(), 7);
    }
}

/// The shift a calendar is in, and none between two.
#[test]
fn a_calendar_says_its_shift() {
    let model = |horizon: &str| {
        format!(
            "format: \"1.0\"\nmodel: {{name: m}}\n\
             experiment: {{type: terminating, horizon: {horizon}, start: \"2026-03-02T06:00:00+01:00\"}}\n\
             components:\n\
             - {{id: day, type: ShiftCalendar, pattern: [{{shift: day, days: [mon, tue], from: \"06:00\", to: \"14:00\", breaks: [{{from: \"09:00\", to: \"10:00\"}}]}}]}}\n\
             - {{id: source, type: Source}}\n\
             - {{id: cut, type: Machine, cycle_time: 1h}}\n\
             - {{id: sink, type: Sink}}\n\
             flow: [[source, cut, sink]]\n\
             shifts: [{{calendar: day, applies_to: [cut], work: pause}}]\n"
        )
    };
    let day = ComponentId::from_index(0);
    let shift = |horizon: &str| at_the_end(&model(horizon)).component(day).unwrap().shift();
    // Monday 07:00, in its break, after it, and Tuesday 07:00.
    assert_eq!(shift("1h"), Some(0));
    assert_eq!(shift("210min"), Some(0));
    assert_eq!(shift("9h"), None);
    assert_eq!(shift("25h"), Some(1));
}

/// Computed by hand. `weld` takes 40 s and `test` 90 s, in a Line with a takt of 1 min. The
/// first unit enters at 0 and moves on at 60 s, as the second enters. `test` needs longer
/// than the takt, so they move on at 150 s, and the second leaves at 240 s. The next is of
/// another variant: the Line is empty, so instead of moving on it changes over, for 5 min,
/// and its next takt begins at 540 s (ADR-0058 §3).
#[test]
fn a_line_says_when_its_last_takt_began() {
    let model = |horizon: u64| {
        format!(
            "format: \"1.0\"\nmodel: {{name: m}}\n\
             experiment: {{type: terminating, horizon: {horizon}s}}\n\
             components:\n\
             - {{id: source, type: Source, sequence: [{{variant: a, count: 2 parts}}, {{variant: b, count: 5 parts}}]}}\n\
             - {{id: weld, type: Machine, cycle_time: 40s}}\n\
             - {{id: test, type: Machine, cycle_time: 90s}}\n\
             - {{id: line, type: Line, stations: [weld, test], takt: 1min, setup: {{per_variant: 5min}}}}\n\
             - {{id: sink, type: Sink}}\n\
             flow: [[source, weld, test, sink]]\n"
        )
    };
    for (at, began) in [(59, 0), (149, 60), (239, 150), (539, 150), (599, 540)] {
        let moment = at_the_end(&model(at));
        let began_at = |index| {
            let component = moment.component(ComponentId::from_index(index)).unwrap();
            component.takt_started()
        };
        let expected = SimTime::from_nanos(began * 1_000_000_000);
        assert_eq!(began_at(3), Some(expected), "at {at} s");
        assert_eq!(began_at(1), None);
    }
}

/// As above, but `test` is down from 300 to 400 s and so changes over until 640 s, when
/// `weld`, which is done since 540 s, is down from 600 to 800 s. The changeover ends, and
/// the next takt begins, while that station stands still.
#[test]
fn a_takt_that_begins_while_a_station_is_down_is_noted() {
    let model = |horizon: u64| {
        format!(
            "format: \"1.0\"\nmodel: {{name: m}}\n\
             experiment: {{type: terminating, horizon: {horizon}s}}\n\
             components:\n\
             - {{id: source, type: Source, sequence: [{{variant: a, count: 2 parts}}, {{variant: b, count: 5 parts}}]}}\n\
             - {{id: weld, type: Machine, cycle_time: 40s, mtbf: 600s, mttr: 200s}}\n\
             - {{id: test, type: Machine, cycle_time: 90s, mtbf: 300s, mttr: 100s}}\n\
             - {{id: line, type: Line, stations: [weld, test], takt: 1min, setup: {{per_variant: 5min}}}}\n\
             - {{id: sink, type: Sink}}\n\
             flow: [[source, weld, test, sink]]\n"
        )
    };
    for (at, began) in [(639, 150), (650, 640)] {
        let moment = at_the_end(&model(at));
        let line = moment.component(ComponentId::from_index(3)).unwrap();
        let expected = SimTime::from_nanos(began * 1_000_000_000);
        assert_eq!(line.takt_started(), Some(expected), "at {at} s");
        let weld = moment.component(ComponentId::from_index(1)).unwrap();
        assert_eq!(weld.state().unwrap().name, "down");
    }
}
