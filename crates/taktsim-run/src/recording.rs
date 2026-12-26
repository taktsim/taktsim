//! The recording a page plays (ADR-0061): what the drawing needs of a run, in blocks, each
//! a stretch of the run that can be read on its own. It is internal: page and program
//! carry the same build, and the bytes can change in any release.
//!
//! A block is, in little-endian order: its number (`u32`), its first moment (`f64` and
//! `u64`, ns), how many events came before (`u64`), how many units it starts with (`u32`);
//! then the state at that moment: the length of all its columns (`u32`), of each
//! ([`START_COLUMNS`] times `u32`), and the columns; then its last moment (`f64`, ns), and
//! its events: how many, the lengths of two columns (`u32` each), their times from the
//! first moment and their numbers; then the tables of changes, each its rows, the length
//! of each column (`u32`) and the columns. Then come the shifts: the length of a column
//! with the shift of each component (`u32`), that column, and one more table. Last come
//! the further orders of units made from parts of several, in the same way: a column with
//! a unit's number and one order for each, and a table.
//!
//! After them comes why components wait ([`Moment::waiting`]): a column with three kinds of
//! numbers per component and a table with the same after event and component. They are what
//! it waits for (0 if it does not wait, 1 a unit, 2 room, 3 the advance of its Line, 4 a
//! late station, 5 that its Line runs empty, 6 the changeover of its Line, 7 people, 8
//! equipment), how many
//! components it waits on, and in the last column of the table, or here right after, each
//! of these. A row belongs to the last event of its instant: in the middle of one, units
//! are on their way.
//!
//! The very last is where the people of each group are (ADR-0068 §6): a column with four
//! numbers for each person of each group, in the model's order: what they do by its
//! position in the group's states plus 1, for how long, the station they walk to or are at
//! plus 1, and its task ([`task_number`]). Equipment is there in the same way, each piece
//! as a person, with the number of the unit that has it plus 1 for the station, and no task
//! (ADR-0069 §6). Then a table with event, group, person, and the
//! same without the time.
//!
//! What the rows of each table say is at [`Tables`]. A reader applies the changes of one
//! event in this order: places, classes, further orders, cycles that finished, cycles that
//! started, states, takts, shifts, people, and last the units that left.
//!
//! A block ends between two events, once it has as many changes as its first state has
//! entries (one per unit and person, four per component), and at least [`CHANGES`]; or, where little
//! changes, after [`EVENTS_PER_CHANGE`] times as many events.
//!
//! The number of the recording is in the header alone. What carries it to the page keeps
//! recordings apart, such as a stream in which each header begins a new one.
//!
//! A column holds unsigned numbers of 7 bits per byte, the lowest first. The first of a
//! table is its event's position in the block, as the difference to the row before; the
//! number of a unit is the zigzag difference to the row before.

use std::fmt;

use taktsim_components::{Domain, Registry, StationTask};
use taktsim_core::{ComponentId, Disposal, ENGINE_VERSION, ItemId, TraceRecord, TraceSink};
use taktsim_model::{Encode, Json, Model};
use taktsim_units::{SimDuration, SimTime};

use crate::diagnostic::Failure;
use crate::moment::{Changed, ComponentNow, Moment, PersonNow, UnitNow};
use crate::result::ResultDocument;
use crate::waiting::WaitReason;
use crate::way::Ways;

/// The fewest changes a block holds, unless the run ends.
const CHANGES: usize = 16_384;

/// How many events a block may hold per change it must reach: a stretch in which nothing
/// drawn changes ends too.
const EVENTS_PER_CHANGE: usize = 8;

/// The columns of the state at the start of a block. Per component: the state, how long it
/// has held, the units in work, what the state is about ([`Recorder::about`]), delivered, scrapped, how
/// long its takt runs plus 1; the time in each state; how many units it holds; how far it is
/// from one unit that is ready to the next, in billionths, and how long that way was to take
/// when it began. Per unit: its number, how long it has been here, where from, variant,
/// material, order, and whether it is worked on; then, if so, how long, the working time,
/// and how much is done.
const START_COLUMNS: usize = 19;

/// The working time of a cycle that never ends: the largest whole number a page can hold.
const NEVER: u64 = (1 << 53) - 1;

/// What a recording is made of, beside the model.
///
/// ```
/// use taktsim_run::RecordingRequest;
///
/// let request = RecordingRequest { number: 3, file: Some("line.yaml"), seed: None };
/// assert_eq!(request.number, 3);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct RecordingRequest<'a> {
    /// The number of the recording, so that a page never mixes two.
    pub number: u32,
    /// The name of the model's file, to show.
    pub file: Option<&'a str>,
    /// The seed the run is asked for; `None` for the model's. It must be the one in
    /// [`UnstoredRequest`](crate::UnstoredRequest), or the header names a wrong one.
    pub seed: Option<u64>,
}

/// Who gets each block as it is finished.
type Block<'a> = Box<dyn FnMut(Vec<u8>) + Send + 'a>;

/// Turns the records of a run into a recording while the run goes on: the trace sink of
/// [`run_unstored`](crate::run_unstored).
///
/// ```
/// use taktsim_model::{Format, Loader};
/// use taktsim_run::{Recorder, RecordingRequest, UnstoredRequest, run_unstored};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///      flow: [[source, cut, sink]]\n",
///     Format::Yaml,
/// )?;
/// let mut blocks = Vec::new();
/// let give = Box::new(|block: Vec<u8>| blocks.push(block));
/// let mut recorder = Recorder::new(&registry, &model, &RecordingRequest::default(), give);
/// assert!(recorder.header().starts_with(b"{"));
///
/// let outcome = run_unstored(&registry, &model, &UnstoredRequest::default(), &mut recorder);
/// let end = recorder.finish(outcome.as_ref());
/// assert!(String::from_utf8(end)?.contains("\"blocks\":1"));
/// assert_eq!(blocks.len(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Recorder<'a, D> {
    moment: Moment<D>,
    header: Vec<u8>,
    block: Block<'a>,
    /// The number of the block being written.
    index: u32,
    /// Its bytes up to its last moment.
    start: Vec<u8>,
    /// The shift of each component at its first moment.
    shifts: Column,
    /// Each further order of a unit at its first moment: the unit and the order.
    orders: Column,
    /// Why each component waits at its first moment.
    waiting: Column,
    /// Where each person is at its first moment.
    people: Column,
    /// The events of the run so far.
    events: u64,
    /// The events of this block so far, whether or not they changed anything.
    events_here: usize,
    listed: Listed,
    tables: Tables,
    changes: usize,
    /// The changes at which it may end.
    enough: usize,
    changed: Vec<Changed>,
    waits: Waits,
    ways: Ways,
    failed: Option<Failure>,
}

impl<D> fmt::Debug for Recorder<'_, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorder")
            .field("index", &self.index)
            .field("events", &self.events)
            .field("changes", &self.changes)
            .finish_non_exhaustive()
    }
}

/// The events of a block that changed something.
#[derive(Default)]
struct Listed {
    count: u64,
    times: Column,
    numbers: Column,
    last_time: u64,
    last_number: u64,
    /// The event under way is listed.
    open: bool,
}

/// The changes of a block, by kind.
struct Tables {
    /// Component, state, units in work, what the state is about.
    states: Table<5>,
    /// Unit, component.
    places: Table<3>,
    /// Unit, variant, material, order.
    classes: Table<5>,
    /// Unit, working time.
    started: Table<3>,
    /// Unit.
    finished: Table<2>,
    /// Unit, how: 0 consumed, 1 delivered, 2 scrapped.
    left: Table<3>,
    /// Component.
    takts: Table<2>,
    /// Component, shift.
    shifts: Table<3>,
    /// Unit, one more order.
    orders: Table<3>,
    /// Component, reason, how many it waits on, and that many components.
    waits: Table<5>,
    /// Group, person, what they do, where, and for which task.
    people: Table<6>,
}

/// What a component waits for and on which others.
type Wait = Option<(WaitReason, Vec<usize>)>;

/// Why each component waits, as last written.
struct Waits {
    known: Vec<Wait>,
    /// Per component those whose waiting can change when it does.
    readers: Vec<Vec<usize>>,
    /// Those whose waiting can have changed since, each once, and which they are.
    open: Vec<usize>,
    is_open: Vec<bool>,
}

impl Waits {
    fn new(readers: Vec<Vec<usize>>) -> Self {
        Self {
            known: vec![None; readers.len()],
            is_open: vec![false; readers.len()],
            readers,
            open: Vec::new(),
        }
    }

    /// Something changed at the component at `index`.
    fn touch(&mut self, index: usize) {
        for reader in self.readers.get(index).into_iter().flatten() {
            if let Some(open) = self.is_open.get_mut(*reader)
                && !std::mem::replace(open, true)
            {
                self.open.push(*reader);
            }
        }
    }
}

/// The two numbers of a wait before its list.
fn wait_numbers(wait: &Wait) -> [u64; 2] {
    let numbers = wait.as_ref();
    numbers.map_or([0, 0], |(reason, on)| [reason.code(), position(on.len())])
}

impl Tables {
    const fn new() -> Self {
        Self {
            states: Table::new(),
            places: Table::new(),
            classes: Table::new(),
            started: Table::new(),
            finished: Table::new(),
            left: Table::new(),
            takts: Table::new(),
            shifts: Table::new(),
            orders: Table::new(),
            waits: Table::new(),
            people: Table::new(),
        }
    }
}

/// Numbers of 7 bits per byte.
#[derive(Default, Clone)]
struct Column(Vec<u8>);

impl Column {
    fn push(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.0.push(value.to_le_bytes()[0] | 0x80);
            value >>= 7;
        }
        self.0.push(value.to_le_bytes()[0]);
    }

    /// The difference to `last`, which becomes `value`: 0, -1, 1, -2, … as 0, 1, 2, 3, ….
    fn push_near(&mut self, value: u64, last: &mut u64) {
        self.push(if value >= *last {
            (value - *last) << 1
        } else {
            ((*last - value) << 1) - 1
        });
        *last = value;
    }

    fn put_length(&self, out: &mut Vec<u8>) {
        put_u32(self.0.len(), out);
    }
}

fn put_u32(value: usize, out: &mut Vec<u8>) {
    // A block is far smaller than 4 GiB: its changes are bounded.
    out.extend(u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
}

/// A table whose first column is the event.
struct Table<const N: usize> {
    rows: usize,
    columns: [Column; N],
    last_event: u64,
    last_unit: u64,
}

impl<const N: usize> Table<N> {
    const fn new() -> Self {
        Self {
            rows: 0,
            columns: [const { Column(Vec::new()) }; N],
            last_event: 0,
            last_unit: 0,
        }
    }

    fn row(&mut self, event: u64, values: &[u64]) {
        debug_assert_eq!(values.len() + 1, N);
        self.add(event, values);
    }

    fn add(&mut self, event: u64, values: &[u64]) {
        let first = event - self.last_event;
        self.last_event = event;
        let values = std::iter::once(first).chain(values.iter().copied());
        for (column, value) in self.columns.iter_mut().zip(values) {
            column.push(value);
        }
        self.rows += 1;
    }

    /// A row whose last column has a list, whose length is the last of `values`.
    fn row_with(&mut self, event: u64, values: &[u64], list: impl Iterator<Item = u64>) {
        debug_assert_eq!(values.len() + 2, N);
        self.add(event, values);
        if let Some(column) = self.columns.last_mut() {
            list.for_each(|value| column.push(value));
        }
    }

    /// A unit's number as the difference to the one in the row before.
    const fn unit(&mut self, unit: u64) -> u64 {
        let last = self.last_unit;
        self.last_unit = unit;
        if unit >= last {
            (unit - last) << 1
        } else {
            ((last - unit) << 1) - 1
        }
    }

    /// Writes it and starts it again.
    fn put(&mut self, out: &mut Vec<u8>) {
        put_u32(self.rows, out);
        for column in &self.columns {
            column.put_length(out);
        }
        for column in &mut self.columns {
            out.append(&mut column.0);
        }
        self.rows = 0;
        self.last_event = 0;
        self.last_unit = 0;
    }
}

impl<'a, D: Domain> Recorder<'a, D> {
    /// A recording of a run of `model`. `block` gets each block once it is finished, while
    /// the run goes on, on the thread of the run: a slow one holds up the run. It cannot
    /// say that the page has gone; to end the run then, set
    /// [`UnstoredRequest::cancel`](crate::UnstoredRequest).
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry};
    /// use taktsim_model::Model;
    /// use taktsim_run::{Recorder, RecordingRequest};
    ///
    /// fn counting<'a>(registry: &Registry<Flow>, model: &Model, bytes: &'a mut usize) -> Recorder<'a, Flow> {
    ///     let give = Box::new(|block: Vec<u8>| *bytes += block.len());
    ///     Recorder::new(registry, model, &RecordingRequest::default(), give)
    /// }
    /// ```
    #[must_use]
    pub fn new(
        registry: &Registry<D>,
        model: &Model,
        request: &RecordingRequest<'_>,
        block: Box<dyn FnMut(Vec<u8>) + Send + 'a>,
    ) -> Self {
        let moment = Moment::new(registry, model.document());
        let header = header(registry, model, request, &moment);
        let waits = Waits::new(moment.readers());
        let ways = Ways::new(moment.components().len());
        let mut recorder = Self {
            moment,
            header,
            block,
            index: 0,
            start: Vec::new(),
            shifts: Column::default(),
            orders: Column::default(),
            waiting: Column::default(),
            people: Column::default(),
            events: 0,
            events_here: 0,
            listed: Listed::default(),
            tables: Tables::new(),
            changes: 0,
            enough: CHANGES,
            changed: Vec::new(),
            waits,
            ways,
            failed: None,
        };
        recorder.begin();
        recorder
    }

    /// What a page needs before the first block, as JSON: the run's number (`run`), the
    /// build, the file, the seed, the horizon in seconds, the model (`doc`), the states of
    /// each component by number, and the names of the variants, materials and orders, which
    /// blocks count from 1.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::Recorder;
    ///
    /// fn send(recorder: &Recorder<'_, Flow>, out: &mut Vec<u8>) {
    ///     out.extend_from_slice(recorder.header());
    /// }
    /// ```
    #[must_use]
    pub fn header(&self) -> &[u8] {
        &self.header
    }

    /// Gives the last block, up to the end of the run, and returns the end of the
    /// recording as JSON: how many blocks there are, its last moment in seconds, whether
    /// the run and the recording are complete, and its result, or the errors it failed
    /// with. `outcome` is what [`run_unstored`](crate::run_unstored) returned.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::{Failure, Recorder, ResultDocument};
    ///
    /// fn end(recorder: Recorder<'_, Flow>, outcome: &Result<ResultDocument, Failure>) -> Vec<u8> {
    ///     recorder.finish(outcome.as_ref())
    /// }
    /// ```
    #[must_use]
    pub fn finish(mut self, outcome: Result<&ResultDocument, &Failure>) -> Vec<u8> {
        let end = outcome
            .ok()
            .and_then(|result| result.runs.first())
            .map_or(self.moment.time(), |run| {
                SimTime::from_nanos(run.end_time.as_nanos())
            });
        self.settle();
        self.end_block(end.max(self.moment.time()));
        let mut errors = outcome
            .err()
            .map_or_else(Vec::new, |failure| failure.diagnostics.clone());
        let followed = self.failed.is_none();
        if errors.is_empty()
            && let Some(failure) = self.failed
        {
            errors = failure.diagnostics;
        }
        Json::object([])
            .with("blocks", &self.index)
            .with("time", &Json::from(end.as_secs_f64()))
            .with(
                "complete",
                &(followed && outcome.is_ok_and(|result| result.complete)),
            )
            .with("result", &outcome.map_or(Json::Null, Encode::encode))
            .with("errors", &errors)
            .to_string()
            .into_bytes()
    }

    /// Writes the state now, with which the next block starts.
    fn begin(&mut self) {
        let now = self.moment.time();
        let since = |time: SimTime| now.as_nanos().saturating_sub(time.as_nanos());
        let mut columns: [Column; START_COLUMNS] = std::array::from_fn(|_| Column::default());
        let [
            state,
            held,
            work,
            to,
            delivered,
            scrapped,
            takt,
            times,
            count,
            far,
            lasts,
            unit @ ..,
        ] = &mut columns;
        let (mut units, mut people) = (0, 0);
        let mut last = 0;
        for (index, component) in self.moment.components().iter().enumerate() {
            let id = ComponentId::from_index(index);
            state.push(position(component.state_position()));
            held.push(since(component.held_since()));
            work.push(component.state().map_or(0, |s| s.in_progress.into()));
            to.push(self.about(id));
            delivered.push(component.delivered());
            scrapped.push(component.scrapped());
            takt.push(component.takt_started().map_or(0, |time| since(time) + 1));
            for (_, time) in component.times(now) {
                times.push(time.as_nanos());
            }
            let mut here = 0;
            for (item, held) in self.moment.units_at(id) {
                here += 1;
                self.put_unit((item, held), now, unit, &mut last);
                for order in held.groups().iter().skip(1) {
                    self.orders.push(item.as_u64());
                    self.orders.push(u64::from(*order) + 1);
                }
            }
            count.push(here);
            let way = self.ways.at(index, component.worked(now).as_nanos());
            for (column, value) in [&mut *far, &mut *lasts].into_iter().zip(way) {
                column.push(value);
            }
            if let Some(wait) = self.waits.known.get(index) {
                let numbers = wait_numbers(wait).into_iter();
                let on = wait.iter().flat_map(|(_, on)| on);
                let on = on.map(|other| position(*other));
                numbers
                    .chain(on)
                    .for_each(|number| self.waiting.push(number));
            }
            self.shifts.push(shift_of(Some(component)));
            for person in component.people() {
                people += 1;
                let [state, station, task] = person_numbers(component, person);
                for number in [state, since(person.since), station, task] {
                    self.people.push(number);
                }
            }
            units += here;
        }
        let units = usize::try_from(units).unwrap_or(usize::MAX);
        self.start.clear();
        let out = &mut self.start;
        out.extend(self.index.to_le_bytes());
        out.extend(as_f64(now).to_le_bytes());
        out.extend(now.as_nanos().to_le_bytes());
        out.extend(self.events.to_le_bytes());
        put_u32(units, out);
        put_u32(
            4 * START_COLUMNS + columns.iter().map(|c| c.0.len()).sum::<usize>(),
            out,
        );
        for column in &columns {
            column.put_length(out);
        }
        for column in &mut columns {
            out.append(&mut column.0);
        }
        self.listed = Listed {
            last_time: now.as_nanos(),
            last_number: self.events,
            ..Listed::default()
        };
        self.events_here = 0;
        self.changes = 0;
        // Never fewer changes than its state has entries: so all states together are never
        // more than all changes.
        self.enough = CHANGES.max(units + people + 4 * self.moment.components().len());
    }

    /// The columns of one unit in the state at the start.
    fn put_unit(
        &self,
        (item, held): (ItemId, &UnitNow),
        now: SimTime,
        columns: &mut [Column],
        last: &mut u64,
    ) {
        let since = |time: SimTime| now.as_nanos().saturating_sub(time.as_nanos());
        let [
            number,
            arrived,
            from,
            variant,
            material,
            order,
            worked,
            cycle,
        ] = columns
        else {
            return;
        };
        number.push_near(item.as_u64(), last);
        arrived.push(since(held.arrived()));
        from.push(held.before().map_or(0, |id| position(id.index()) + 1));
        for (column, value) in [variant, material, order]
            .into_iter()
            .zip(self.classes(held))
        {
            column.push(value);
        }
        let under_way = self.moment.cycle(held, now);
        worked.push(u64::from(under_way.is_some()));
        if let Some(under_way) = under_way {
            cycle.push(since(under_way.started));
            cycle.push(under_way.work.map_or(NEVER, SimDuration::as_nanos));
            cycle.push(under_way.done.as_nanos());
        }
    }

    /// Variant, material and first order of a unit, from 1; 0 for none.
    fn classes(&self, unit: &UnitNow) -> [u64; 3] {
        let class = |dimension| {
            let class = self.moment.class(unit, dimension);
            class.map_or(0, |class| u64::from(class) + 1)
        };
        let order = unit
            .groups()
            .first()
            .map_or(0, |order| u64::from(*order) + 1);
        [class("variant"), class("material"), order]
    }

    /// What the state of a component is about, from 1; 0 for nothing: the stop of its own
    /// that holds it up, by its position in the model, or else the variant it changes over
    /// to; the task ([`task_number`]) while it waits for people. The state says which: a stop
    /// holds up a station that is `down` or `stopped`.
    fn about(&self, id: ComponentId) -> u64 {
        let component = self.moment.component(id);
        if let Some(station) = component.filter(|component| component.waits_for_people()) {
            return station.wants().map_or(0, task_number);
        }
        let stop = self.moment.stop_position(id);
        let to = || self.moment.changing_to(id).map(|(_, class)| class);
        stop.or_else(to).map_or(0, |number| u64::from(number) + 1)
    }

    /// Ends the block at `last` and gives it away.
    fn end_block(&mut self, last: SimTime) {
        let mut out = std::mem::take(&mut self.start);
        out.extend(as_f64(last).to_le_bytes());
        put_u32(
            usize::try_from(self.listed.count).unwrap_or(usize::MAX),
            &mut out,
        );
        self.listed.times.put_length(&mut out);
        self.listed.numbers.put_length(&mut out);
        out.append(&mut self.listed.times.0);
        out.append(&mut self.listed.numbers.0);
        let Tables {
            states,
            places,
            classes,
            started,
            finished,
            left,
            takts,
            shifts,
            orders,
            waits,
            people,
        } = &mut self.tables;
        states.put(&mut out);
        places.put(&mut out);
        classes.put(&mut out);
        started.put(&mut out);
        finished.put(&mut out);
        left.put(&mut out);
        takts.put(&mut out);
        self.shifts.put_length(&mut out);
        out.append(&mut self.shifts.0);
        shifts.put(&mut out);
        self.orders.put_length(&mut out);
        out.append(&mut self.orders.0);
        orders.put(&mut out);
        self.waiting.put_length(&mut out);
        out.append(&mut self.waiting.0);
        waits.put(&mut out);
        self.people.put_length(&mut out);
        out.append(&mut self.people.0);
        people.put(&mut out);
        (self.block)(out);
        self.index += 1;
    }

    /// The position of the event under way in the block, which lists it at its first
    /// change.
    fn event(&mut self) -> u64 {
        let listed = &mut self.listed;
        if !listed.open {
            let now = self.moment.time().as_nanos();
            listed.times.push(now - listed.last_time);
            listed.numbers.push(self.events - listed.last_number);
            listed.last_time = now;
            listed.last_number = self.events;
            listed.count += 1;
            listed.open = true;
        }
        self.changes += 1;
        listed.count - 1
    }

    /// Adds a row for each component whose waiting is not what it was after the last instant.
    fn settle(&mut self) {
        let mut open = std::mem::take(&mut self.waits.open);
        open.sort_unstable();
        for index in open.drain(..) {
            if let Some(open) = self.waits.is_open.get_mut(index) {
                *open = false;
            }
            let now = self.moment.view().waits(index);
            let Some(known) = self
                .waits
                .known
                .get_mut(index)
                .filter(|known| **known != now)
            else {
                continue;
            };
            known.clone_from(&now);
            let event = self.event();
            let [reason, count] = wait_numbers(&now);
            let on = now.iter().flat_map(|(_, on)| on);
            let on = on.map(|other| position(*other));
            let row = [position(index), reason, count];
            self.tables.waits.row_with(event, &row, on);
        }
        // Its memory serves the next instant.
        self.waits.open = open;
    }

    /// Notes whose waiting a change can touch: `settle` then looks at them.
    fn touch(&mut self, change: Changed) {
        let of_component = |place: u32| usize::try_from(place).ok();
        let (first, second) = match change {
            Changed::State(place)
            | Changed::Entry(place)
            | Changed::Wants(place)
            // A piece of equipment that comes free is no longer what a station lacks.
            | Changed::Person(place, _)
            | Changed::Left(_, _, place) => (of_component(place), None),
            Changed::Place(item)
            | Changed::Classes(item)
            | Changed::Started(item)
            | Changed::Finished(item) => {
                let unit = self.moment.unit(ItemId::from_raw(item));
                let before = unit.and_then(UnitNow::before);
                (
                    unit.map(|unit| unit.component().index()),
                    before.map(ComponentId::index),
                )
            }
            Changed::Shift(_) | Changed::Takt(_) | Changed::Order(..) => (None, None),
        };
        for index in first.into_iter().chain(second) {
            self.waits.touch(index);
        }
    }

    /// Follows how far the stations are: the cycles that begin, and those that are over or
    /// whose unit goes away.
    fn follow(&mut self, change: Changed) {
        let now = self.moment.time();
        let clock = |station: usize| {
            let component = self.moment.components().get(station);
            component.map_or(0, |component| component.worked(now).as_nanos())
        };
        match change {
            Changed::Started(item) => {
                let Some(unit) = self.moment.unit(ItemId::from_raw(item)) else {
                    return;
                };
                let work = self.moment.cycle(unit, now).and_then(|cycle| cycle.work);
                let work = work.map_or(NEVER, SimDuration::as_nanos);
                let station = unit.component().index();
                self.ways.start(station, item, clock(station), work);
            }
            Changed::Finished(item) | Changed::Left(item, ..) | Changed::Place(item) => {
                if let Some(station) = self.ways.station_of(item) {
                    self.ways.finish(item, clock(station));
                }
            }
            Changed::State(_)
            | Changed::Shift(_)
            | Changed::Takt(_)
            | Changed::Entry(_)
            | Changed::Wants(_)
            | Changed::Person(..)
            | Changed::Classes(_)
            | Changed::Order(..) => {}
        }
    }

    /// Adds the row of one change, from the state after its record.
    fn change(&mut self, change: Changed) {
        let event = self.event();
        let component = |place: u32| ComponentId::from_index(usize::try_from(place).unwrap_or(0));
        match change {
            Changed::State(place) => {
                let about = self.about(component(place));
                let Some(now) = self.moment.component(component(place)) else {
                    return;
                };
                let work = now.state().map_or(0, |state| state.in_progress.into());
                let state = position(now.state_position());
                let row = [place.into(), state, work, about];
                self.tables.states.row(event, &row);
            }
            Changed::Shift(place) => {
                let now = self.moment.component(component(place));
                let shift = shift_of(now);
                self.tables.shifts.row(event, &[place.into(), shift]);
            }
            Changed::Entry(_) | Changed::Wants(_) => {}
            Changed::Person(place, number) => {
                let Some(group) = self.moment.component(component(place)) else {
                    return;
                };
                if let Some(person) = group.people().get(usize::from(number)) {
                    let [state, station, task] = person_numbers(group, person);
                    let row = [place.into(), number.into(), state, station, task];
                    self.tables.people.row(event, &row);
                }
            }
            Changed::Takt(place) => self.tables.takts.row(event, &[place.into()]),
            Changed::Place(item) => {
                if let Some(unit) = self.moment.unit(ItemId::from_raw(item)) {
                    let place = position(unit.component().index());
                    let unit = self.tables.places.unit(item);
                    self.tables.places.row(event, &[unit, place]);
                }
            }
            Changed::Classes(item) => {
                if let Some(unit) = self.moment.unit(ItemId::from_raw(item)) {
                    let [variant, material, order] = self.classes(unit);
                    let unit = self.tables.classes.unit(item);
                    let row = [unit, variant, material, order];
                    self.tables.classes.row(event, &row);
                }
            }
            Changed::Order(item, order) => {
                let unit = self.tables.orders.unit(item);
                let row = [unit, u64::from(order) + 1];
                self.tables.orders.row(event, &row);
            }
            Changed::Started(item) => {
                let time = self.moment.time();
                let unit = self.moment.unit(ItemId::from_raw(item));
                if let Some(cycle) = unit.and_then(|unit| self.moment.cycle(unit, time)) {
                    let work = cycle.work.map_or(NEVER, SimDuration::as_nanos);
                    let unit = self.tables.started.unit(item);
                    self.tables.started.row(event, &[unit, work]);
                }
            }
            Changed::Finished(item) => {
                let unit = self.tables.finished.unit(item);
                self.tables.finished.row(event, &[unit]);
            }
            Changed::Left(item, how, _) => {
                let how = match how {
                    Disposal::Consumed => 0,
                    Disposal::Delivered => 1,
                    Disposal::Scrapped => 2,
                };
                let unit = self.tables.left.unit(item);
                self.tables.left.row(event, &[unit, how]);
            }
        }
    }
}

impl<D: Domain> TraceSink<D::Message> for Recorder<'_, D> {
    /// Adds what the record changes. A block ends before an event, never in one.
    fn record(&mut self, record: &TraceRecord<'_, D::Message>) {
        if self.failed.is_some() {
            return;
        }
        if let TraceRecord::Event { time, .. } = record {
            if *time > self.moment.time() {
                self.settle();
            }
            let full = self.changes >= self.enough
                || self.events_here >= self.enough.saturating_mul(EVENTS_PER_CHANGE);
            if full {
                self.end_block(self.moment.time());
                self.begin();
            }
            self.listed.open = false;
            self.events += 1;
            self.events_here += 1;
        }
        let mut changed = std::mem::take(&mut self.changed);
        let stepped = self.moment.step(record, &mut |change| changed.push(change));
        match stepped {
            Ok(()) => {
                for change in &changed {
                    self.touch(*change);
                    self.follow(*change);
                    // Recorded only through what the station then waits for.
                    if !matches!(change, Changed::Entry(_) | Changed::Wants(_)) {
                        self.change(*change);
                    }
                }
            }
            // `finish` says so: the recording is not complete, even if the run is.
            Err(failure) => self.failed = Some(failure),
        }
        changed.clear();
        self.changed = changed;
    }
}

/// A task that people do, as a page counts them: 1 the repair, 2 the changeover, 3 to 5 the
/// steps of a cycle, and from 6 on the station's kinds of stop, in the model's order.
fn task_number(task: StationTask) -> u64 {
    match task {
        StationTask::Repair => 1,
        StationTask::Setup => 2,
        StationTask::Load => 3,
        StationTask::Cycle => 4,
        StationTask::Unload => 5,
        StationTask::Stop(stop) => u64::from(stop) + 6,
    }
}

/// What a person of `group` does, the station they are for, or the unit that has the piece,
/// and the task there: from 1, and 0 for none.
fn person_numbers(group: &ComponentNow, person: &PersonNow) -> [u64; 3] {
    let state = person.state.map_or(0, |name| {
        let state = group
            .times(person.since)
            .position(|(known, _)| known == name);
        state.map_or(0, |state| position(state) + 1)
    });
    let at = person.at;
    [
        state,
        // One is where a station is, the other where its unit is: no component has both.
        person.unit.map_or_else(
            || at.map_or(0, |(station, _)| position(station.index()) + 1),
            |unit| unit.saturating_add(1),
        ),
        at.map_or(0, |(_, task)| task_number(task)),
    ]
}

/// A component's shift, from 1; 0 for none.
fn shift_of(component: Option<&ComponentNow>) -> u64 {
    let shift = component.and_then(ComponentNow::shift);
    shift.map_or(0, |shift| u64::from(shift) + 1)
}

fn position(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX)
}

/// A time in whole nanoseconds as the number a page calculates with: exact up to 104 days.
#[allow(clippy::cast_precision_loss)] // Past that, to a few nanoseconds: it is only drawn.
fn as_f64(time: SimTime) -> f64 {
    time.as_nanos() as f64
}

fn header<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    request: &RecordingRequest<'_>,
    moment: &Moment<D>,
) -> Vec<u8> {
    let document = model.document();
    let seed = registry
        .draws_random(document)
        .then(|| request.seed.or_else(|| document.model().seed()))
        .flatten();
    let names = |names: Vec<String>| Json::Array(names.into_iter().map(Json::from).collect());
    let states = (0..moment.components().len())
        .map(|index| {
            let states = moment.states(index).iter();
            names(states.map(|state| (*state).to_owned()).collect())
        })
        .collect();
    Json::object([])
        .with("run", &request.number)
        .with("build", &Json::from(ENGINE_VERSION))
        .with("file", &request.file.map_or(Json::Null, Json::from))
        .with("seed", &seed.map_or(Json::Null, Json::from))
        .with(
            "horizon",
            &Json::from(document.experiment().horizon().as_secs_f64()),
        )
        .with("doc", &model.normalized_json())
        .with("states", &Json::Array(states))
        .with("variants", &names(moment.names_of("variant")))
        .with("materials", &names(moment.names_of("material")))
        .with(
            "orders",
            &names(moment.groups().map(str::to_owned).collect()),
        )
        .to_string()
        .into_bytes()
}
