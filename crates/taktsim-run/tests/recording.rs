//! The recording of a run (ADR-0061 §2, §3), read here as a page reads it: its blocks
//! say at every event what a [`Moment`] of the same run says, join, and are bounded.

#![allow(clippy::unwrap_used, clippy::panic)]
// Helpers of tests.
// The times of blocks are floats that hold whole numbers, as a page reads them.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use support::plants::{drawn, entrance, with_people};
use taktsim_components::{Flow, FlowMessage, MaterialId, StationTask, standard};
use taktsim_core::{ComponentId, Disposal, ItemId, NoTrace, TraceRecord, TraceSink};
use taktsim_model::{Format, Json, Loader, Model};
use taktsim_run::{
    Failure, FailureClass, Moment, Recorder, RecordingRequest, UnitNow, UnstoredRequest,
    WaitReason, run_unstored,
};
use taktsim_units::SimTime;

/// Reads the bytes of a block in order.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (first, rest) = self.0.split_first_chunk().unwrap();
        self.0 = rest;
        *first
    }

    fn u32(&mut self) -> usize {
        u32::from_le_bytes(self.take()) as usize
    }

    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take())
    }

    /// A column with its length before it.
    fn sized_column(&mut self) -> Vec<u64> {
        let length = self.u32();
        self.column(length)
    }

    /// A column of `length` bytes.
    fn column(&mut self, length: usize) -> Vec<u64> {
        let (column, rest) = self.0.split_at(length);
        self.0 = rest;
        let mut values = Vec::new();
        let (mut value, mut shift) = (0, 0);
        for byte in column {
            value |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                values.push(value);
                (value, shift) = (0, 0);
            }
        }
        assert_eq!(shift, 0, "a number without its end");
        values
    }

    fn columns(&mut self, count: usize) -> Vec<Vec<u64>> {
        let lengths: Vec<usize> = (0..count).map(|_| self.u32()).collect();
        lengths.into_iter().map(|l| self.column(l)).collect()
    }

    /// A table: its rows, the event as a position and a unit's number whole.
    /// The seven tables that follow the events.
    fn tables(&mut self) -> Vec<Vec<Vec<u64>>> {
        [
            (5, false),
            (3, true),
            (5, true),
            (3, true),
            (2, true),
            (3, true),
            (2, false),
        ]
        .into_iter()
        .map(|(columns, unit)| self.table(columns, unit))
        .collect()
    }

    /// The last table, whose last column has a list per row.
    fn waits(&mut self) -> Vec<Vec<u64>> {
        let rows = self.u32();
        let mut columns = self.columns(5);
        let mut lists = columns.pop().unwrap().into_iter();
        assert!(columns.iter().all(|column| column.len() == rows));
        sum(&mut columns[0]);
        let rows = (0..rows)
            .map(|row| {
                let mut numbers = columns[2..].iter().map(|c| c[row]).chain(&mut lists);
                let mut found = vec![columns[0][row], columns[1][row]];
                found.append(&mut wait(&mut numbers));
                found
            })
            .collect();
        assert_eq!(lists.next(), None);
        rows
    }

    fn table(&mut self, count: usize, unit: bool) -> Vec<Vec<u64>> {
        let rows = self.u32();
        let mut columns = self.columns(count);
        assert!(columns.iter().all(|column| column.len() == rows));
        sum(&mut columns[0]);
        if unit {
            whole(&mut columns[1]);
        }
        (0..rows)
            .map(|row| columns.iter().map(|column| column[row]).collect())
            .collect()
    }
}

/// Reads a list of reasons: before each its number and how many components follow.
fn wait(numbers: &mut impl Iterator<Item = u64>) -> Vec<u64> {
    let (reason, count) = (numbers.next().unwrap(), numbers.next().unwrap());
    let mut wait = vec![reason];
    wait.extend(numbers.take(usize::try_from(count).unwrap()));
    assert_eq!(wait.len() as u64, count + 1);
    wait
}

fn sum(column: &mut [u64]) {
    let mut last = 0;
    for value in column {
        last += *value;
        *value = last;
    }
}

/// Undoes zigzag and differences.
fn whole(column: &mut [u64]) {
    let mut last = 0_u64;
    for value in column {
        last = if *value % 2 == 0 {
            last + *value / 2
        } else {
            last - (*value).div_ceil(2)
        };
        *value = last;
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Cycle {
    started: u64,
    work: u64,
    done: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct Unit {
    arrived: u64,
    from: u64,
    /// Variant, material and the orders.
    classes: Vec<u64>,
    cycle: Option<Cycle>,
}

/// How far a station is from one unit that is ready to the next, and how long that way was to
/// take when it began.
#[derive(Debug, Clone)]
struct Way {
    far: f64,
    lasts: u64,
}

impl PartialEq for Way {
    /// A block tells it to a billionth.
    fn eq(&self, other: &Self) -> bool {
        (self.far - other.far).abs() < 1e-6 && self.lasts == other.lasts
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Component {
    state: usize,
    since: u64,
    work: u64,
    to: u64,
    delivered: u64,
    scrapped: u64,
    takt: Option<u64>,
    times: Vec<u64>,
    way: Way,
    shift: u64,
    /// The number of the reason it waits for, 0 if it does not, and those it waits on.
    wait: Vec<u64>,
    /// In the order they came.
    units: Vec<(u64, Unit)>,
    /// Of a group of people: what each does from 1, since when, the station from 1 and the
    /// task.
    people: Vec<[u64; 4]>,
}

impl Component {
    /// The work that is left of the cycle that is over first.
    fn left(&self) -> Option<u64> {
        let cycles = self
            .units
            .iter()
            .filter_map(|(_, unit)| unit.cycle.as_ref());
        cycles.map(|cycle| cycle.work - cycle.done).min()
    }

    /// Something else is ready next, at the start of a way if `whole`.
    fn head_on(&mut self, whole: bool) {
        if whole {
            self.way.far = 0.0;
        }
        if self.way.far == 0.0 {
            self.way.lasts = self.left().unwrap_or(0);
        }
    }
}

/// A block, with its state as it is at `at`, which `play` moves on.
struct Block {
    index: usize,
    first: u64,
    last: u64,
    before: u64,
    at: u64,
    components: Vec<Component>,
    /// The time and the number of each event that changed something.
    events: Vec<(u64, u64)>,
    /// Per event its changes: the table and the row.
    changes: Vec<Vec<(usize, Vec<u64>)>>,
    /// The changes it needs to end.
    enough: usize,
    /// How many of the events are played.
    played: usize,
    size: usize,
}

/// What each of so many people does, since when, and at which station for which task.
fn persons(count: usize, first: u64, numbers: &mut impl Iterator<Item = u64>) -> Vec<[u64; 4]> {
    let mut person = |_| {
        let [does, ago, station, task] = [(); 4].map(|()| numbers.next().unwrap());
        [does, first - ago, station, task]
    };
    (0..count).map(&mut person).collect()
}

impl Block {
    fn read(bytes: &[u8], sizes: &[(usize, usize)]) -> Self {
        let size = bytes.len();
        let mut bytes = Bytes(bytes);
        let index = bytes.u32();
        let as_float = f64::from_le_bytes(bytes.take());
        let first = bytes.u64();
        assert_eq!(as_float, first as f64);
        let before = bytes.u64();
        let units = bytes.u32();
        let length = bytes.u32();
        let rest = bytes.0.len();
        let mut s = bytes.columns(19);
        assert_eq!(rest - bytes.0.len(), length);
        whole(&mut s[11]);
        assert_eq!(s[11].len(), units);
        let last = f64::from_le_bytes(bytes.take()) as u64;
        let count = bytes.u32();
        let lengths = [bytes.u32(), bytes.u32()];
        let [mut times, mut numbers] = lengths.map(|length| bytes.column(length));
        assert_eq!((times.len(), numbers.len()), (count, count));
        sum(&mut times);
        sum(&mut numbers);
        let events = times
            .iter()
            .zip(&numbers)
            .map(|(time, number)| (first + time, before + number))
            .collect();
        let mut tables = bytes.tables();
        let shifts = bytes.sized_column();
        tables.push(bytes.table(3, false));
        let orders = bytes.sized_column();
        tables.push(bytes.table(3, true));
        let mut waits = bytes.sized_column().into_iter();
        tables.push(bytes.waits());
        let mut people = bytes.sized_column().into_iter();
        tables.push(bytes.table(6, false));
        assert!(bytes.0.is_empty(), "{} bytes left", bytes.0.len());

        let mut changes = vec![Vec::new(); count];
        // Within an event: where units are, what they are, their orders, cycles, states, takts, shifts,
        // people, and last the units that leave.
        for table in [1, 2, 8, 4, 3, 0, 6, 7, 10, 5, 9] {
            for row in &tables[table] {
                changes[usize::try_from(row[0]).unwrap()].push((table, row[1..].to_vec()));
            }
        }
        let mut times = s[7].iter().copied();
        let (mut unit, mut cycles) = (0, s[18].iter().copied());
        let components = (0..sizes.len())
            .map(|i| Component {
                state: usize::try_from(s[0][i]).unwrap(),
                since: first - s[1][i],
                work: s[2][i],
                to: s[3][i],
                delivered: s[4][i],
                scrapped: s[5][i],
                takt: s[6][i].checked_sub(1).map(|ago| first - ago),
                times: times.by_ref().take(sizes[i].0).collect(),
                way: Way {
                    far: s[9][i] as f64 / 1e9,
                    lasts: s[10][i],
                },
                shift: shifts[i],
                wait: wait(&mut waits),
                units: (0..s[8][i])
                    .map(|_| {
                        let cycle = (s[17][unit] == 1).then(|| Cycle {
                            started: first - cycles.next().unwrap(),
                            work: cycles.next().unwrap(),
                            done: cycles.next().unwrap(),
                        });
                        let read = Unit {
                            arrived: first - s[12][unit],
                            from: s[13][unit],
                            classes: s[14..17].iter().map(|c| c[unit]).collect(),
                            cycle,
                        };
                        unit += 1;
                        (s[11][unit - 1], read)
                    })
                    .collect(),
                people: persons(sizes[i].1, first, &mut people),
            })
            .collect();
        assert_eq!((waits.next(), people.next()), (None, None));
        assert_eq!((times.next(), cycles.next(), unit), (None, None, units));
        let mut block = Self {
            index,
            first,
            last,
            before,
            at: first,
            components,
            events,
            changes,
            enough: 16_384
                .max(units + 4 * sizes.len() + sizes.iter().map(|(_, n)| n).sum::<usize>()),
            played: 0,
            size,
        };
        let further = |order: &[u64]| block.unit(order[0]).classes.push(order[1]);
        orders.chunks(2).for_each(further);
        block
    }

    fn unit(&mut self, number: u64) -> &mut Unit {
        let mut units = self.components.iter_mut().flat_map(|c| &mut c.units);
        &mut units.find(|(unit, _)| *unit == number).unwrap().1
    }

    fn take(&mut self, number: u64) -> Option<(usize, Unit)> {
        for (place, component) in self.components.iter_mut().enumerate() {
            if let Some(at) = component.units.iter().position(|(u, _)| *u == number) {
                let unit = component.units.remove(at).1;
                if unit.cycle.is_some() {
                    component.head_on(true);
                }
                return Some((place, unit));
            }
        }
        None
    }

    /// Where the unit `number` is.
    fn at_unit(&mut self, number: u64) -> &mut Component {
        let mut components = self.components.iter_mut();
        let holds = |component: &&mut Component| component.units.iter().any(|(u, _)| *u == number);
        components.find(holds).unwrap()
    }

    /// Time goes on to `time`.
    fn go_on(&mut self, time: u64) {
        let passed = time - self.at;
        for component in &mut self.components {
            if component.people.is_empty()
                && let Some(total) = component.times.get_mut(component.state)
            {
                *total += passed;
            }
            for [does, ..] in &component.people {
                if let Some(at) = does.checked_sub(1) {
                    component.times[usize::try_from(at).unwrap()] += passed;
                }
            }
            if component.work > 0 {
                if let Some(left) = component.left().filter(|left| *left > 0) {
                    component.way.far += (1.0 - component.way.far) * passed as f64 / left as f64;
                }
                for (_, unit) in &mut component.units {
                    if let Some(cycle) = &mut unit.cycle {
                        cycle.done += passed;
                    }
                }
            }
        }
        self.at = time;
    }

    /// Plays every event up to this number.
    fn play_to(&mut self, number: u64) {
        while let Some((time, _)) = self.events.get(self.played).filter(|e| e.1 <= number) {
            self.go_on(*time);
            for (table, row) in self.changes[self.played].clone() {
                self.change(table, &row);
            }
            self.played += 1;
        }
    }

    /// Plays every event up to `time`, and lets time go on to there.
    fn play_until(&mut self, time: u64) {
        let events = &self.events[self.played..];
        if let Some((_, number)) = events.iter().take_while(|event| event.0 <= time).last() {
            self.play_to(*number);
        }
        self.go_on(time);
    }

    /// Plays the whole block.
    fn play(&mut self) {
        self.play_to(u64::MAX);
        self.go_on(self.last);
    }

    fn change(&mut self, table: usize, row: &[u64]) {
        let now = self.at;
        let index = |value: u64| usize::try_from(value).unwrap();
        match (table, row) {
            (0, &[place, state, work, to]) => {
                let component = &mut self.components[index(place)];
                if component.state != index(state) {
                    component.state = index(state);
                    component.since = now;
                }
                component.work = work;
                component.to = to;
            }
            (1, &[number, place]) => {
                let unit = match self.take(number) {
                    Some((from, unit)) => Unit {
                        from: from as u64 + 1,
                        arrived: now,
                        cycle: None,
                        ..unit
                    },
                    None => Unit {
                        arrived: now,
                        from: 0,
                        classes: vec![0; 3],
                        cycle: None,
                    },
                };
                self.components[index(place)].units.push((number, unit));
            }
            (2, &[number, ..]) => {
                let classes = &mut self.unit(number).classes;
                classes.splice(..3, row[1..].iter().copied());
            }
            (8, &[number, order]) => self.unit(number).classes.push(order),
            (3, &[number, work]) => {
                self.unit(number).cycle = Some(Cycle {
                    started: now,
                    work,
                    done: 0,
                });
                self.at_unit(number).head_on(false);
            }
            (4, &[number]) => {
                let cycle = self.unit(number).cycle.take().unwrap();
                assert_eq!(cycle.done, cycle.work, "unit {number} at {now}");
                self.at_unit(number).head_on(true);
            }
            (5, &[number, how]) => {
                let (place, _) = self.take(number).unwrap();
                let component = &mut self.components[place];
                match how {
                    0 => {}
                    1 => component.delivered += 1,
                    2 => component.scrapped += 1,
                    other => panic!("a unit left as {other}"),
                }
            }
            (6, &[place]) => self.components[index(place)].takt = Some(now),
            (7, &[place, shift]) => self.components[index(place)].shift = shift,
            (10, &[place, person, does, station, task]) => {
                let people = &mut self.components[index(place)].people;
                people[index(person)] = [does, now, station, task];
            }
            (9, [place, wait @ ..]) => wait.clone_into(&mut self.components[index(*place)].wait),
            other => panic!("{other:?}"),
        }
    }
}

fn load(text: &str) -> Model {
    Loader::new(standard().unwrap().catalog())
        .load_str(text, Format::Yaml)
        .unwrap()
}

struct Recorded {
    header: Json,
    blocks: Vec<Vec<u8>>,
    end: Json,
}

fn json(bytes: &[u8]) -> Json {
    let text = std::str::from_utf8(bytes).unwrap();
    taktsim_model::parse(text, Format::Json).unwrap().to_json()
}

fn record(model: &Model, seed: u64, max_events: Option<u64>) -> Recorded {
    let registry = standard().unwrap();
    let request = RecordingRequest {
        number: 7,
        file: Some("line.yaml"),
        seed: Some(seed),
    };
    let mut blocks = Vec::new();
    let give = Box::new(|block| blocks.push(block));
    let mut recorder = Recorder::new(&registry, model, &request, give);
    let header = json(recorder.header());
    let request = UnstoredRequest {
        seed: Some(seed),
        max_events,
        cancel: None,
    };
    let outcome = run_unstored(&registry, model, &request, &mut recorder);
    let end = json(&recorder.finish(outcome.as_ref()));
    Recorded {
        header,
        blocks,
        end,
    }
}

/// How many states and how many people, or pieces of equipment, each component has.
fn sizes_of(recorded: &Recorded) -> Vec<(usize, usize)> {
    let states = recorded.header["states"].as_array().unwrap().iter();
    let components = recorded.header["doc"]["components"].as_array().unwrap();
    states
        .zip(components)
        .map(|(states, component)| {
            let people = &component["people"];
            // The pieces of an Equipment stand like people.
            let people = people.as_f64().or_else(|| component["count"].as_f64());
            let people = people.unwrap_or(0.0);
            let states = states.as_array().unwrap().len();
            (states, people as usize)
        })
        .collect()
}

/// A task as the blocks count them.
fn task_of(task: StationTask) -> u64 {
    match task {
        StationTask::Repair => 1,
        StationTask::Setup => 2,
        StationTask::Load => 3,
        StationTask::Cycle => 4,
        StationTask::Unload => 5,
        StationTask::Stop(stop) => 6 + u64::from(stop),
    }
}

/// The names in the header under `key`.
fn names(header: &Json, key: &str) -> Vec<String> {
    let names = header[key].as_array().unwrap().iter();
    names.map(|n| n.as_str().unwrap().to_owned()).collect()
}

/// Follows the run a second time and compares, after each event, what its blocks say with
/// a [`Moment`], which the recorder does not see.
struct Follow<'a> {
    name: &'a str,
    recorded: &'a Recorded,
    states: Vec<Vec<String>>,
    /// The kinds of stop of each component, in the order of the model.
    stops: Vec<Vec<String>>,
    variants: Vec<String>,
    materials: Vec<String>,
    orders: Vec<String>,
    /// The orders of the model.
    asked: Vec<String>,
    moment: Moment<Flow>,
    /// The number of the last event.
    event: u64,
    block: Block,
}

impl<'a> Follow<'a> {
    fn new(name: &'a str, model: &Model, recorded: &'a Recorded) -> Self {
        let header = &recorded.header;
        let states = header["states"].as_array().unwrap().iter();
        Self {
            name,
            recorded,
            states: states
                .map(|of| {
                    let of = of.as_array().unwrap().iter();
                    of.map(|n| n.as_str().unwrap().to_owned()).collect()
                })
                .collect(),
            variants: names(header, "variants"),
            stops: header["doc"]["components"]
                .as_array()
                .unwrap()
                .iter()
                .map(|component| {
                    let kinds = component["stops"].as_array().unwrap_or_default();
                    let name = |kind: &Json| kind["stop"].as_str().unwrap().to_owned();
                    kinds.iter().map(name).collect()
                })
                .collect(),
            materials: names(header, "materials"),
            orders: names(header, "orders"),
            asked: model
                .document()
                .orders()
                .iter()
                .map(|o| o.id().to_string())
                .collect(),
            moment: Moment::new(&standard().unwrap(), model.document()),
            event: 0,
            block: Block::read(&recorded.blocks[0], &sizes_of(recorded)),
        }
    }

    /// After the last event: also at the join, where one block ends and the next begins.
    fn compare(&mut self) {
        self.block.play_to(self.event);
        self.block.go_on(self.moment.time().as_nanos());
        self.agree();
        if let Some(next) = self.recorded.blocks.get(self.block.index + 1) {
            // How many events came before it, without reading all of it.
            let before = u64::from_le_bytes(next[20..28].try_into().unwrap());
            if before == self.event {
                assert_eq!(self.block.played, self.block.events.len(), "{}", self.name);
                let next = Block::read(next, &sizes_of(self.recorded));
                let ways = |block: &Block| -> Vec<Way> {
                    block.components.iter().map(|c| c.way.clone()).collect()
                };
                assert_eq!(ways(&next), ways(&self.block), "{}", self.name);
                self.block = next;
                self.agree();
            }
        }
    }

    /// Between two instants the blocks say why each component waits.
    fn agree_on_waits(&self) {
        for (index, read) in self.block.components.iter().enumerate() {
            let held = self.moment.waiting(ComponentId::from_index(index));
            let held = held.map_or(vec![0], |waiting| {
                let reason = match waiting.reason {
                    WaitReason::Units => 1,
                    WaitReason::Room => 2,
                    WaitReason::Advance => 3,
                    WaitReason::LateStation => 4,
                    WaitReason::LineEmpty => 5,
                    WaitReason::LineChangeover => 6,
                    WaitReason::People => 7,
                    WaitReason::Equipment => 8,
                };
                let on = waiting
                    .on
                    .iter()
                    .map(|other| other.component.index() as u64);
                std::iter::once(reason).chain(on).collect()
            });
            let at = || format!("{}, component {index}, event {}", self.name, self.event);
            assert_eq!(read.wait, held, "{}", at());
        }
    }

    fn agree(&self) {
        let now = self.moment.time();
        for (index, read) in self.block.components.iter().enumerate() {
            let at = || format!("{}, component {index}, event {}", self.name, self.event);
            let id = ComponentId::from_index(index);
            let held = self.moment.component(id).unwrap();
            if let Some(state) = held.state() {
                assert_eq!(self.states[index][read.state], state.name, "{}", at());
                assert_eq!(read.since, held.held_since().as_nanos(), "{}", at());
                assert_eq!(read.work, u64::from(state.in_progress), "{}", at());
            }
            if held.state().is_some_and(|state| state.name == "unattended") {
                assert_eq!(read.to, held.wants().map_or(0, task_of), "{}", at());
            } else if let Some(stop) = self.moment.stopped_by(id) {
                // The place of its own stop, where the state is about one (ADR-0067).
                let kinds = &self.stops[index];
                assert_eq!(
                    name_of(kinds, read.to),
                    Some(stop.name.as_str()),
                    "{}",
                    at()
                );
            } else {
                let to = self.moment.changing_to(id);
                let to =
                    to.map(|(dimension, class)| self.moment.class_name(dimension, class).unwrap());
                assert_eq!(name_of(&self.variants, read.to), to, "{}", at());
            }
            assert_eq!(read.delivered, held.delivered(), "{}", at());
            assert_eq!(read.scrapped, held.scrapped(), "{}", at());
            assert_eq!(
                read.takt,
                held.takt_started().map(SimTime::as_nanos),
                "{}",
                at()
            );
            assert_eq!(
                read.shift,
                held.shift().map_or(0, |n| u64::from(n) + 1),
                "{}",
                at()
            );
            let people = held.people().iter().map(|person| {
                let of_group = |name: &str| self.states[index].iter().position(|n| n == name);
                let does = person
                    .state
                    .map_or(0, |name| of_group(name).unwrap() as u64 + 1);
                // Of a piece, in the station's place: the unit that has it.
                let (station, task) = match (person.at, person.unit) {
                    (Some((station, task)), _) => (station.index() as u64 + 1, task_of(task)),
                    (None, Some(unit)) => (unit + 1, 0),
                    (None, None) => (0, 0),
                };
                [does, person.since.as_nanos(), station, task]
            });
            assert!(people.eq(read.people.iter().copied()), "{}", at());
            let times = held.times(now).map(|(_, time)| time.as_nanos());
            assert!(times.eq(read.times.iter().copied()), "{}", at());
            let mut units = self.moment.units_at(id);
            for (number, unit) in &read.units {
                let (item, held) = units.next().unwrap();
                assert_eq!(*number, item.as_u64(), "{}", at());
                self.agree_on(unit, held, &at);
            }
            assert!(units.next().is_none(), "{}: a unit is missing", at());
        }
    }

    fn agree_on(&self, read: &Unit, held: &UnitNow, at: &dyn Fn() -> String) {
        assert_eq!(read.arrived, held.arrived().as_nanos(), "{}", at());
        let from = held.before().map_or(0, |id| id.index() as u64 + 1);
        assert_eq!(read.from, from, "{}", at());
        let class = |dimension| {
            let class = self.moment.class(held, dimension)?;
            self.moment.class_name(dimension, class)
        };
        assert_eq!(
            name_of(&self.variants, read.classes[0]),
            class("variant"),
            "{}",
            at()
        );
        assert_eq!(
            name_of(&self.materials, read.classes[1]),
            class("material"),
            "{}",
            at()
        );
        let orders = read.classes[2..].iter();
        let orders = orders.filter_map(|order| name_of(&self.orders, *order));
        let groups = held.groups().iter();
        assert!(
            orders.eq(groups.map(|group| self.asked[*group as usize].as_str())),
            "{}",
            at()
        );
        let cycle = self
            .moment
            .cycle(held, self.moment.time())
            .map(|cycle| Cycle {
                started: cycle.started.as_nanos(),
                work: cycle.work.unwrap().as_nanos(),
                done: cycle.done.as_nanos(),
            });
        assert_eq!(read.cycle, cycle, "{}", at());
    }
}

/// The name a block means by `number`, which counts from 1.
fn name_of(names: &[String], number: u64) -> Option<&str> {
    let index = usize::try_from(number).unwrap().checked_sub(1)?;
    Some(&names[index])
}

impl TraceSink<FlowMessage> for Follow<'_> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event { time, .. } = record {
            self.compare();
            if *time > self.moment.time() {
                self.agree_on_waits();
            }
            self.event += 1;
        }
        self.moment.push(record).unwrap();
    }
}

/// Reads and plays every block; each must end in the state in which the next begins.
fn joined(name: &str, recorded: &Recorded) -> Vec<Block> {
    let sizes = sizes_of(recorded);
    let mut played: Vec<Block> = Vec::new();
    for (index, bytes) in recorded.blocks.iter().enumerate() {
        let mut block = Block::read(bytes, &sizes);
        assert_eq!(block.index, index, "{name}");
        if let Some(before) = played.last() {
            assert_eq!(block.first, before.last, "{name}, block {index}");
            assert!(before.events.last().is_none_or(|(_, n)| *n <= block.before));
            for (place, (starts, ended)) in
                block.components.iter().zip(&before.components).enumerate()
            {
                assert_eq!(starts, ended, "{name}, block {index}, component {place}");
            }
        } else {
            assert_eq!((block.first, block.before), (0, 0), "{name}");
        }
        block.play();
        played.push(block);
    }
    played
}

/// For every reference model, to the end of its run: after each event the blocks say what a
/// moment of the run says. 19 of the models give more than one block, and theirs join.
#[test]
fn the_blocks_of_every_reference_model_say_what_happens() {
    let models = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models");
    let mut paths: Vec<_> = std::fs::read_dir(models)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"))
        .collect();
    paths.sort();
    assert!(paths.len() > 20);
    let joins: usize = std::thread::scope(|scope| {
        let threads: Vec<_> = paths
            .iter()
            .map(|path| {
                scope.spawn(move || {
                    let name = path.display().to_string();
                    let model = load(&std::fs::read_to_string(path).unwrap());
                    let recorded = record(&model, 5, None);
                    let mut follow = Follow::new(&name, &model, &recorded);
                    let request = UnstoredRequest {
                        seed: Some(5),
                        max_events: None,
                        cancel: None,
                    };
                    run_unstored(&standard().unwrap(), &model, &request, &mut follow).unwrap();
                    follow.compare();
                    // The last instant too, after which no event comes.
                    follow.agree_on_waits();
                    assert_eq!(follow.block.index + 1, recorded.blocks.len(), "{name}");
                    let blocks = joined(&name, &recorded);
                    let last = blocks.last().unwrap();
                    assert_eq!(recorded.end["blocks"], Json::from(blocks.len() as u64));
                    let time = recorded.end["time"].as_f64().unwrap();
                    assert!((last.last as f64 / 1e9 - time).abs() < 1e-6, "{name}");
                    let delivered: u64 = last.components.iter().map(|c| c.delivered).sum();
                    let stated = recorded.end["result"]["metrics"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|m| m["name"].as_str().unwrap().starts_with("delivered("))
                        .filter_map(|m| m["values"][0]["value"].as_f64())
                        .sum::<f64>();
                    assert_eq!(delivered as f64, stated, "{name}");
                    let bounded = blocks[..blocks.len() - 1]
                        .iter()
                        .all(|block| block.size < 1_000_000);
                    assert!(bounded, "{name}");
                    let sized = blocks[..blocks.len() - 1].iter().all(is_full);
                    assert!(sized, "{name}");
                    blocks.len() - 1
                })
            })
            .collect();
        let joins: Vec<usize> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(joins.iter().filter(|joins| **joins > 0).count(), 20);
        joins.iter().sum()
    });
    assert!(joins > 20, "only {joins} joins");
}

/// The same in plants no one has drawn up by hand: what a change at one station means for
/// the reasons of the others.
#[test]
fn the_blocks_of_drawn_plants_say_what_happens() {
    for seed in 0..180 {
        let name = format!("plant {seed}");
        let model = load(&match seed {
            0..60 => drawn(seed),
            60..120 => entrance(seed),
            _ => with_people(&drawn(seed), 1 + seed % 2),
        });
        let recorded = record(&model, seed, Some(4_000));
        let mut follow = Follow::new(&name, &model, &recorded);
        let request = UnstoredRequest {
            seed: Some(seed),
            max_events: Some(4_000),
            cancel: None,
        };
        run_unstored(&standard().unwrap(), &model, &request, &mut follow).unwrap();
        follow.compare();
        follow.agree_on_waits();
    }
}

/// Lines that have units when their run starts (ADR-0076): in Buffers and stations, beside an
/// Assembly in a Line with a takt, and on pallets.
#[test]
fn the_blocks_of_filled_lines_say_what_happens() {
    const PACED: &str = "format: \"1.0\"
model: {name: paced}
experiment: {type: terminating, horizon: 20min}
materials: [{id: frame, unit: parts}, {id: bolt, unit: parts}]
products: [{id: car, bom: [{material: frame, qty: 1 parts}, {material: bolt, qty: 4 parts}]}]
components:
  - {id: frames, type: Source, material: frame}
  - {id: bolts, type: Source, material: bolt, interarrival: 20s}
  - {id: front, type: Machine, cycle_time: 50s}
  - {id: asm, type: Assembly, produces: car, cycle_time: 40s}
  - {id: end, type: Machine, cycle_time: 60s}
  - {id: line, type: Line, stations: [front, asm, end], takt: 1min}
  - {id: sink, type: Sink}
flow: [[frames, front, asm, end, sink], [bolts, asm]]
fill:
  - {at: end, material: car, left: 10s}
  - {at: asm, material: frame}
  - {at: asm, material: bolt, quantity: 3 parts}
  - {at: front, material: frame}
";
    const PALLETS: &str = "format: \"1.0\"
model: {name: pallets}
experiment: {type: terminating, horizon: 20min}
components:
  - {id: source, type: Source}
  - {id: fitters, type: Operator, people: 1}
  - {id: pallets, type: Equipment, count: 3, return_time: 30s}
  - {id: load, type: Machine, cycle_time: 50s, load: {time: 10s, by: fitters}, attaches: pallets}
  - {id: buf, type: Buffer, capacity: 2 parts}
  - {id: mill, type: Machine, cycle_time: 70s, releases: pallets}
  - {id: sink, type: Sink}
flow: [[source, load, buf, mill, sink]]
fill:
  - {at: load, left: 0s}
  - {at: buf}
  - {at: mill, left: 20s}
";
    let monday = include_str!("../../../benchmarks/try-it/monday/line.yaml");
    for (name, yaml) in [("monday", monday), ("paced", PACED), ("pallets", PALLETS)] {
        let model = load(yaml);
        let recorded = record(&model, 1, None);
        let mut follow = Follow::new(name, &model, &recorded);
        let request = UnstoredRequest {
            seed: Some(1),
            max_events: None,
            cancel: None,
        };
        run_unstored(&standard().unwrap(), &model, &request, &mut follow).unwrap();
        follow.compare();
        follow.agree_on_waits();
    }
}

/// 2 h of a Line with a takt of 60 s and cycle times from 20 to 70 s, so that it is late at
/// every takt: four times the stations make at most about four times the bytes.
#[test]
fn a_recording_grows_with_a_line_and_not_with_its_square() {
    let size = |stations: usize| -> usize {
        let ids: Vec<_> = (0..stations).map(|at| format!("s{at}")).collect();
        let ids = ids.join(", ");
        let machine = |at: usize| {
            let time = 20 + (at * 17) % 51;
            format!("- {{id: s{at}, type: Machine, cycle_time: {time}s}}")
        };
        let machines: Vec<_> = (0..stations).map(machine).collect();
        let machines = machines.join("\n");
        let model = load(&format!(
            "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: 2h}}\ncomponents:\n\
             - {{id: source, type: Source}}\n{machines}\n- {{id: line, type: Line, stations: [{ids}], takt: 60s}}\n\
             - {{id: sink, type: Sink}}\nflow: [[source, {ids}, sink]]\n"
        ));
        record(&model, 1, None).blocks.iter().map(Vec::len).sum()
    };
    let (short, long) = (size(25), size(100));
    assert!(long < 5 * short, "{short} bytes, then {long}");
}

#[test]
fn the_header_names_what_the_blocks_number() {
    let models = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models");
    let text = std::fs::read_to_string(models.join("order_week.yaml")).unwrap();
    let recorded = record(&load(&text), 5, Some(50));
    let header = &recorded.header;
    let names = |key| names(header, key);
    assert_eq!(header["run"], Json::from(7_u32));
    assert_eq!(header["file"], Json::from("line.yaml"));
    assert_eq!(header["seed"], Json::from(5_u32));
    assert_eq!(header["horizon"].as_f64(), Some(102.0 * 3600.0));
    assert_eq!(header["doc"]["model"]["name"], Json::from("order-week"));
    assert_eq!(names("materials"), ["bottle", "carton", "sheet"]);
    assert_eq!(names("variants"), ["default", "sparkling", "still"]);
    assert_eq!(names("orders").len(), 8);
    assert_eq!(names("orders")[0], "W10-1");
    // The orders alternate: `still` for the odd ones, `sparkling` for the even ones.
    let block = joined("order_week", &recorded).remove(0);
    let units = block.components.iter().flat_map(|c| &c.units);
    let of_orders: Vec<_> = units.filter(|(_, unit)| unit.classes[2] != 0).collect();
    assert_ne!(of_orders.len(), 0);
    for (number, unit) in of_orders {
        let [variant, material, order] = unit.classes[..] else {
            panic!("unit {number} has no three classes");
        };
        assert_eq!(variant, if order % 2 == 1 { 3 } else { 2 }, "unit {number}");
        assert_eq!(material, 1, "unit {number}");
    }
    assert_eq!(recorded.end["complete"], Json::from(false));
    assert_eq!(recorded.end["errors"], Json::Array(Vec::new()));
}

/// Five cartons of the week are made of bottles of two orders. The first, unit 846, has a
/// main part of `W10-1` and bottles of `W10-2`: its further order is the second.
#[test]
fn a_unit_of_two_orders_has_both() {
    let models = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models");
    let text = std::fs::read_to_string(models.join("order_week.yaml")).unwrap();
    let recorded = record(&load(&text), 1, None);
    joined("order_week", &recorded);
    let sizes = sizes_of(&recorded);
    let mut further = Vec::new();
    for bytes in &recorded.blocks {
        let block = Block::read(bytes, &sizes);
        for (table, row) in block.changes.iter().flatten() {
            if *table == 8 {
                further.push((row[0], row[1]));
            }
        }
    }
    assert_eq!(further.len(), 5);
    assert_eq!(further[0], (846, 2));
}

/// Gives a recorder so many events that change nothing, before one of the run's, that a block
/// ends there.
struct Stuffed<'a> {
    recorder: Recorder<'a, Flow>,
    /// How many events of the run come before.
    before: u32,
}

impl TraceSink<FlowMessage> for Stuffed<'_> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event { time, target, .. } = *record {
            let more = if self.before == 0 { 8 * 16_384 } else { 0 };
            self.before = self.before.wrapping_sub(1);
            for _ in 0..more {
                self.recorder.record(&TraceRecord::Event {
                    seq: 0,
                    time,
                    target,
                    from: target,
                    message: &FlowMessage::Pick,
                    item: None,
                });
            }
        }
        self.recorder.record(record);
    }
}

/// The page reads these bytes in a test of its own (`viewer/test/recorded.test.ts`), and must
/// find in them what is found here: how far a machine with two units and breakdowns is on its
/// way, also where the second block begins. Set `TAKTSIM_RECORD=1` to write the file again
/// after an intended change.
#[test]
fn the_page_reads_the_same_blocks() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 400s}\n\
         components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: {dist: uniform, min: 10s, max: 40s}, capacity: 2 parts, mtbf: 90s, mttr: 15s}, {id: sink, type: Sink}]\n\
         flow: [[source, cut, sink]]\n",
    );
    let registry = standard().unwrap();
    let request = RecordingRequest {
        number: 1,
        file: Some("line.yaml"),
        seed: Some(3),
    };
    let mut blocks = Vec::new();
    let (header, end) = {
        let give = Box::new(|block| blocks.push(block));
        let mut stuffed = Stuffed {
            recorder: Recorder::new(&registry, &model, &request, give),
            before: 42,
        };
        let request = UnstoredRequest {
            seed: Some(3),
            ..UnstoredRequest::default()
        };
        let outcome = run_unstored(&registry, &model, &request, &mut stuffed);
        let header = json(stuffed.recorder.header());
        let end = json(&stuffed.recorder.finish(outcome.as_ref()));
        (header, end)
    };
    let recorded = Recorded {
        header,
        blocks,
        end,
    };
    let played = joined("two at once", &recorded);
    assert_eq!(played.len(), 2);
    assert_eq!(recorded.end["complete"], Json::from(true));

    let sizes = sizes_of(&recorded);
    let mut seen = BTreeMap::new();
    for bytes in &recorded.blocks {
        let mut block = Block::read(bytes, &sizes);
        let way = &block.components[1].way;
        if block.index == 1 {
            assert_eq!(block.components[1].units.len(), 2);
            assert!((0.2..0.8).contains(&way.far), "{way:?}");
        }
        for second in block.first.div_ceil(1_000_000_000)..=block.last / 1_000_000_000 {
            let time = second * 1_000_000_000;
            block.play_until(time);
            let cut = &block.components[1];
            let read = vec![
                Json::from(second),
                Json::from(states_named(&recorded, 1)[cut.state].as_str()),
                Json::from((cut.way.far * 1e6).round() / 1e6),
                Json::from(cut.way.lasts),
            ];
            // Where the blocks meet, the second one has all that happens then.
            seen.insert(second, Json::Array(read));
        }
    }
    let hex = |bytes: &Vec<u8>| {
        let digits = bytes.iter().flat_map(|b| [b >> 4, b & 15]);
        let digits = digits.map(|digit| char::from_digit(u32::from(digit), 16).unwrap());
        digits.collect::<String>()
    };
    let blocks = recorded.blocks.iter().map(|bytes| Json::from(hex(bytes)));
    // All but the version of taktsim.
    let header = [
        "run",
        "file",
        "seed",
        "horizon",
        "doc",
        "states",
        "variants",
        "materials",
        "orders",
    ];
    let header = header.map(|key| (key, recorded.header[key].clone()));
    let text = Json::object([
        ("header", Json::object(header)),
        ("blocks", Json::Array(blocks.collect())),
        ("cut", Json::Array(seen.into_values().collect())),
    ])
    .to_string();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/two_at_once.json");
    if std::env::var_os("TAKTSIM_RECORD").is_some() {
        std::fs::write(&path, text + "\n").unwrap();
        return;
    }
    assert!(
        std::fs::read_to_string(&path).unwrap() == text + "\n",
        "the recording has changed; to write it again:\n\
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-run --test recording -E 'test(the_page)'"
    );
}

/// The names of the states of one component.
fn states_named(recorded: &Recorded, component: usize) -> Vec<String> {
    let states = recorded.header["states"][component].as_array().unwrap();
    let states = states.iter();
    states.map(|n| n.as_str().unwrap().to_owned()).collect()
}

/// Whether a block has as many changes as it needs to end.
fn is_full(block: &Block) -> bool {
    changes_of(block) >= block.enough
}

fn changes_of(block: &Block) -> usize {
    block.changes.iter().map(Vec::len).sum()
}

/// More units wait than the fewest changes a block has, so a block needs as many changes
/// as units, and four for each of the four components.
#[test]
fn a_block_of_many_units_has_as_many_changes() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 60000s}\n\
         components: [{id: source, type: Source, interarrival: 1s}, {id: heap, type: Buffer, capacity: 100000 parts}, {id: cut, type: Machine, cycle_time: 10h}, {id: sink, type: Sink}]\n\
         flow: [[source, heap, cut, sink]]\n",
    );
    let recorded = record(&model, 5, None);
    let blocks: Vec<_> = recorded
        .blocks
        .iter()
        .map(|bytes| Block::read(bytes, &sizes_of(&recorded)))
        .collect();
    let (_, whole) = blocks.split_last().unwrap();
    assert!(whole.iter().any(|block| block.enough > 40_000));
    for block in whole {
        let units: usize = block.components.iter().map(|c| c.units.len()).sum();
        assert_eq!(block.enough, 16_384.max(units + 16));
        // It ends before the next event, which has a few changes.
        let changes = changes_of(block);
        assert!(
            (block.enough..block.enough + 10).contains(&changes),
            "{changes}"
        );
    }
}

/// Records written by hand: a box of orders `b` and `a`, then events that change nothing.
/// The block still ends, after eight times as many events as the changes it needs, and
/// the next one has both orders from its start.
#[test]
fn a_block_without_changes_ends_too() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\n\
         experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00+01:00\"}\n\
         materials: [{id: bar, unit: parts}]\n\
         products: [{id: box, bom: [{material: bar, qty: 2 parts}]}]\n\
         orders:\n\
         - {id: a, product: box, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"}\n\
         - {id: b, product: box, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"}\n\
         components: [{id: bars, type: Source, material: bar, releases: orders}, {id: pack, type: Assembly, produces: box, cycle_time: 1min}, {id: sink, type: Sink}]\n\
         flow: [[bars, pack, sink]]\n",
    );
    let registry = standard().unwrap();
    let mut blocks = Vec::new();
    let give = Box::new(|block| blocks.push(block));
    let mut recorder = Recorder::new(&registry, &model, &RecordingRequest::default(), give);
    let time = SimTime::from_nanos(7);
    let by = ComponentId::from_index(1);
    let item = ItemId::from_raw;
    let made = |number| TraceRecord::ItemCreated {
        time,
        item: item(number),
        by,
    };
    let consumed = |number| TraceRecord::ItemDisposed {
        time,
        item: item(number),
        by,
        how: Disposal::Consumed,
    };
    let of = |number, order| FlowMessage::Released {
        item: item(number),
        order,
    };
    let assembled = FlowMessage::Assembled {
        item: item(2),
        main: item(0),
        material: MaterialId::new(1),
    };
    let note = |message| TraceRecord::Note { time, by, message };
    let nothing = TraceRecord::Event {
        seq: 0,
        time,
        target: by,
        from: by,
        message: &FlowMessage::Pick,
        item: None,
    };
    for record in [
        made(0),
        note(&of(0, 1)),
        made(1),
        note(&of(1, 0)),
        made(2),
        note(&assembled),
        consumed(0),
        consumed(1),
    ] {
        recorder.record(&record);
    }
    let most = 8 * 16_384;
    for _ in 0..=most {
        recorder.record(&nothing);
    }
    let header = json(recorder.header());
    let stalled = Failure {
        class: FailureClass::RunFailed,
        diagnostics: Vec::new(),
    };
    let end = json(&recorder.finish(Err(&stalled)));
    assert_eq!(end["blocks"], Json::from(2_u32));
    let sizes: Vec<(usize, usize)> = header["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|of| (of.as_array().unwrap().len(), 0))
        .collect();
    let next = Block::read(&blocks[1], &sizes);
    assert_eq!(next.before, most);
    let (number, unit) = &next.components[1].units[0];
    assert_eq!((*number, &unit.classes[1..]), (2, &[2, 2, 1][..]));
}

/// A run that fails has an end that says why, with no result.
#[test]
fn a_run_that_fails_says_why() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
         components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
         flow: [[source, sink]]\n",
    );
    let registry = standard().unwrap();
    let mut blocks = 0;
    let give = Box::new(|_| blocks += 1);
    let mut recorder = Recorder::new(&registry, &model, &RecordingRequest::default(), give);
    let request = UnstoredRequest::default();
    let outcome = run_unstored(&registry, &model, &request, &mut recorder);
    let end = json(&recorder.finish(outcome.as_ref()));
    assert_eq!(blocks, 1);
    assert_eq!(end["complete"], Json::from(false));
    assert_eq!(end["result"], Json::Null);
    assert_eq!(end["errors"][0]["type"], Json::from("run.no_seed"));
}

/// A record the recorder cannot follow ends the recording: it is not complete, even if the
/// run it is given the result of was.
#[test]
fn a_recording_that_failed_is_not_complete() {
    let model = load(
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
         components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
         flow: [[source, sink]]\n",
    );
    let registry = standard().unwrap();
    let request = UnstoredRequest::default();
    let result = run_unstored(&registry, &model, &request, &mut NoTrace).unwrap();
    assert!(result.complete);
    let give = Box::new(|_| ());
    let mut recorder = Recorder::new(&registry, &model, &RecordingRequest::default(), give);
    recorder.record(&TraceRecord::ItemDisposed {
        time: SimTime::START,
        item: ItemId::from_raw(3),
        by: ComponentId::from_index(1),
        how: Disposal::Delivered,
    });
    let end = json(&recorder.finish(Ok(&result)));
    assert_eq!(end["complete"], Json::from(false));
    assert_eq!(end["errors"][0]["type"], Json::from("run.kpi_conservation"));
}
