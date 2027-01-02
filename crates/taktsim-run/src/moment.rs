//! What is happening in a run at one moment (ADR-0061 §4): where each unit is, what each
//! component does and has done. It is made from what the KPIs are made from
//! ([`Reading`]), so no client reads the messages of a trace a second way.

use std::collections::BTreeMap;
use std::marker::PhantomData;

use taktsim_components::{Domain, OwnStop, Registry, StationTask};
use taktsim_core::{ComponentId, Disposal, ItemId, TraceRecord};
use taktsim_model::Document;
use taktsim_stats::{Fact, GroupChange, ItemGroups, StopStep};
use taktsim_units::{SimDuration, SimTime};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::facts::{BridgeError, Places, Reading, Stated};
use crate::metrics::bridge_type;
use crate::waiting::{Links, View, Waiting};

/// The state of a run after the records it has been given, one at a time, in their
/// order: from a run that goes on, as its trace sink gets them, or from a stored trace.
///
/// Components go by their position in the model, as in a trace. Between two events it is
/// what holds after the first; in the middle of an event's records it may be on its way.
/// A unit that one event hands on and a later one of the same instant receives is, in
/// between, still where it was, though that component no longer holds it.
///
/// ```
/// use taktsim_components::{Flow, FlowMessage, RunOptions, standard};
/// use taktsim_core::{ComponentId, TraceRecord, TraceSink};
/// use taktsim_model::{Format, Loader};
/// use taktsim_run::Moment;
///
/// /// Reads a run as it goes on.
/// struct Watching(Moment<Flow>);
/// impl TraceSink<FlowMessage> for Watching {
///     fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
///         self.0.push(record).unwrap();
///     }
/// }
///
/// let registry = standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 150s}\n\
///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///      flow: [[source, cut, sink]]\n",
///     Format::Yaml,
/// )?;
/// let mut watching = Watching(Moment::new(&registry, model.document()));
/// registry.prepare(&model, RunOptions::new())?.run(&mut watching)?;
///
/// // After two and a half minutes the third unit is in the machine, since minute two.
/// let moment = watching.0;
/// let cut = ComponentId::from_index(1);
/// let state = moment.component(cut).and_then(|c| c.state()).ok_or("a state")?;
/// assert_eq!((state.name, state.in_progress), ("busy", 1));
/// let (_, unit) = moment.units_at(cut).next().ok_or("a unit")?;
/// assert_eq!(unit.arrived().to_string(), "2min");
/// assert_eq!(unit.before(), Some(ComponentId::from_index(0)));
/// assert_eq!(moment.component(ComponentId::from_index(2)).map(|c| c.delivered()), Some(2));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Moment<D> {
    places: Places,
    reading: Reading,
    now: Now,
    names: BTreeMap<(u16, u16), String>,
    links: Links,
    domain: PhantomData<fn() -> D>,
}

/// What holds now, by position.
#[derive(Debug)]
struct Now {
    time: SimTime,
    components: Vec<ComponentNow>,
    units: BTreeMap<u64, UnitNow>,
    /// Per component its units, by the number of their arrival.
    here: Vec<BTreeMap<u64, u64>>,
    /// Arrivals so far.
    arrivals: u64,
    /// Which groups each unit is of, by the rule the KPIs of the orders take.
    groups: ItemGroups,
    /// The groups that units joined with the record under way.
    joined: Vec<Changed>,
}

/// One component at a moment.
///
/// ```
/// use taktsim_run::ComponentNow;
///
/// fn yield_so_far(component: &ComponentNow) -> (u64, u64) {
///     (component.delivered(), component.scrapped())
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentNow {
    names: Vec<&'static str>,
    state: Option<StateNow>,
    /// The time in each state, in the order of `names`, up to `state.since`.
    times: Vec<SimDuration>,
    /// The position of the state in which it changes over.
    changeover: Option<usize>,
    /// What its last changeover was, or is, to: a dimension and a class.
    last_change: Option<(u16, u16)>,
    delivered: u64,
    scrapped: u64,
    shift: Option<u32>,
    /// The time in which work went on at it, up to `works_since`.
    worked: SimDuration,
    /// Since when work goes on, while it does.
    works_since: Option<SimTime>,
    takt_started: Option<SimTime>,
    /// Whether a unit waits to come into its Line here.
    entry: bool,
    /// The stop of its own that holds it up now: its kind, and since when.
    stop: Option<(u16, SimTime)>,
    /// Its people, for a group of them.
    people: Vec<PersonNow>,
    /// The task for which it needs people now.
    wants: Option<StationTask>,
    /// Since when it needs them for that task, or nobody.
    wants_since: SimTime,
    /// The state in which it waits for them, if its type has one.
    unattended: Option<&'static str>,
}

/// One person of a group at a moment (ADR-0068 §6), or one piece of equipment (ADR-0069
/// §6).
///
/// ```
/// use taktsim_run::PersonNow;
///
/// fn is_at_a_station(person: &PersonNow) -> bool {
///     person.state == Some("busy")
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonNow {
    /// What they do: `busy`, `walking`, `free`, `off` or `missing`; of a piece, `held`, `returning` or
    /// `free`. `None` before the run says it, in the first events.
    pub state: Option<&'static str>,
    /// Since when they do it, there.
    pub since: SimTime,
    /// The station they walk to or are at, and its task.
    pub at: Option<(ComponentId, StationTask)>,
    /// The unit that has it, for a piece of equipment: it is where that unit is.
    pub unit: Option<u64>,
}

/// The state a component is in.
///
/// ```
/// use taktsim_run::StateNow;
/// use taktsim_units::SimTime;
///
/// let state = StateNow { name: "busy", since: SimTime::START, in_progress: 2 };
/// assert_eq!(state.in_progress, 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateNow {
    /// Its name, one of those its type declares.
    pub name: &'static str,
    /// Since when the component is in it.
    pub since: SimTime,
    /// The units on which work goes on: 0 while a cycle is paused.
    pub in_progress: u32,
}

/// One unit at a moment.
///
/// ```
/// use taktsim_run::UnitNow;
///
/// fn has_moved(unit: &UnitNow) -> bool {
///     unit.before().is_some()
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitNow {
    component: ComponentId,
    before: Option<ComponentId>,
    arrived: SimTime,
    /// The number of its arrival here among all arrivals.
    arrival: u64,
    /// In the order it joined them.
    groups: Vec<u32>,
    /// Its class in each dimension in which it has one.
    classes: Vec<(u16, u16)>,
    cycle: Option<Cycle>,
    /// Whether a cycle of it has ended here.
    done: bool,
}

/// A cycle that has begun and not ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cycle {
    started: SimTime,
    work: Option<SimDuration>,
    /// What its component had worked as it began.
    before: SimDuration,
}

/// The cycle of a unit that is worked on, at a moment.
///
/// ```
/// use taktsim_run::CycleNow;
/// use taktsim_units::{SimDuration, SimTime};
///
/// let work = Some(SimDuration::from_nanos(60));
/// let cycle = CycleNow { started: SimTime::START, work, done: SimDuration::from_nanos(15) };
/// assert!(cycle.done < SimDuration::from_nanos(60));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleNow {
    /// When it began.
    pub started: SimTime,
    /// The working time it takes, without its pauses; `None` if it lasts past the end of
    /// the clock, about 584 years.
    pub work: Option<SimDuration>,
    /// How much of that is done.
    pub done: SimDuration,
}

/// What a record changed: the rest is in the state after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Changed {
    /// The state of a component, its units in work, what it changes over to or which of its
    /// stops holds it up.
    State(u32),
    /// The shift of a calendar.
    Shift(u32),
    /// A component began a takt.
    Takt(u32),
    /// Whether a unit waits to come into a Line at this station: only why it waits.
    Entry(u32),
    /// The task for which a station needs people, while it does not wait for them.
    Wants(u32),
    /// What a person of a group does, or where.
    Person(u32, u16),
    /// A unit was made, or came to another component.
    Place(u64),
    /// The variant, the material or the first order of a unit.
    Classes(u64),
    /// A unit is of one more order.
    Order(u64, u32),
    /// A unit's cycle began.
    Started(u64),
    /// A unit's cycle ended.
    Finished(u64),
    /// A unit left the model, at this component.
    Left(u64, Disposal, u32),
}

impl ComponentNow {
    /// The state it is in: `None` for a type without states, such as a Buffer.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    ///
    /// fn is_down(component: &ComponentNow) -> bool {
    ///     component.state().is_some_and(|state| state.name == "down")
    /// }
    /// ```
    #[must_use]
    pub const fn state(&self) -> Option<&StateNow> {
        self.state.as_ref()
    }

    /// The time spent in each of its states from the start of the run to `at`, which is
    /// not before the last record: in the order its type declares them, none left out. For a
    /// group of people it is the time of all of them together.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    /// use taktsim_units::{SimDuration, SimTime};
    ///
    /// fn time_down(component: &ComponentNow, now: SimTime) -> Option<SimDuration> {
    ///     component.times(now).find(|(name, _)| *name == "down").map(|(_, time)| time)
    /// }
    /// ```
    pub fn times(&self, at: SimTime) -> impl Iterator<Item = (&'static str, SimDuration)> + '_ {
        self.names.iter().zip(&self.times).map(move |(name, time)| {
            let state = self.state.map(|state| (state.name, state.since));
            let people = self.people.iter();
            let people = people.filter_map(|person| Some((person.state?, person.since)));
            let open = state
                .into_iter()
                .chain(people)
                .filter(|(state, _)| state == name)
                .map(|(_, since)| at.as_nanos().saturating_sub(since.as_nanos()))
                .fold(0, u64::saturating_add);
            let time = SimDuration::from_nanos(time.as_nanos().saturating_add(open));
            (*name, time)
        })
    }

    /// The units it has delivered: how many good units left the model here.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    ///
    /// fn delivered(sinks: &[&ComponentNow]) -> u64 {
    ///     sinks.iter().map(|sink| sink.delivered()).sum()
    /// }
    /// ```
    #[must_use]
    pub const fn delivered(&self) -> u64 {
        self.delivered
    }

    /// The units it has scrapped.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    ///
    /// fn scrapped(checks: &[&ComponentNow]) -> u64 {
    ///     checks.iter().map(|check| check.scrapped()).sum()
    /// }
    /// ```
    #[must_use]
    pub const fn scrapped(&self) -> u64 {
        self.scrapped
    }

    /// For a calendar, the shift it is in, by its number in the run; `None` between
    /// shifts, and for every other component.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    ///
    /// fn between_shifts(calendar: &ComponentNow) -> bool {
    ///     calendar.shift().is_none()
    /// }
    /// ```
    #[must_use]
    pub const fn shift(&self) -> Option<u32> {
        self.shift
    }

    /// Its people, by their place in the group, or its pieces, for equipment; none for every
    /// other component.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    ///
    /// fn free(group: &ComponentNow) -> usize {
    ///     group.people().iter().filter(|person| person.state == Some("free")).count()
    /// }
    /// ```
    #[must_use]
    pub fn people(&self) -> &[PersonNow] {
        &self.people
    }

    /// The task for which it needs people now, whether they are there, on the way or missing;
    /// `None` while it needs none.
    ///
    /// ```
    /// use taktsim_components::StationTask;
    /// use taktsim_run::ComponentNow;
    ///
    /// fn needs_a_fitter(station: &ComponentNow) -> bool {
    ///     station.wants() == Some(StationTask::Repair)
    /// }
    /// ```
    #[must_use]
    pub const fn wants(&self) -> Option<StationTask> {
        self.wants
    }

    /// When its last takt began: for a Line with a takt, when its units last moved on
    /// together or, if later, when a unit entered it empty or its changeover ended. `None`
    /// before the first, and for every other component.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    /// use taktsim_units::SimTime;
    ///
    /// fn has_begun(line: &ComponentNow) -> bool {
    ///     line.takt_started().is_some()
    /// }
    /// ```
    #[must_use]
    pub const fn takt_started(&self) -> Option<SimTime> {
        self.takt_started
    }

    /// Since when it is in its state; with a stop of its own, since that one holds it up,
    /// and while it waits for people, since it needs them for this task. Either may have
    /// followed another without a change of state.
    ///
    /// ```
    /// use taktsim_run::ComponentNow;
    /// use taktsim_units::SimTime;
    ///
    /// fn has_lasted(station: &ComponentNow, now: SimTime) -> f64 {
    ///     now.as_secs_f64() - station.held_since().as_secs_f64()
    /// }
    /// ```
    #[must_use]
    pub fn held_since(&self) -> SimTime {
        let state = self.state.map_or(SimTime::START, |state| state.since);
        let stop = self.stop.map_or(state, |(_, since)| since.max(state));
        if self.waits_for_people() {
            stop.max(self.wants_since)
        } else {
            stop
        }
    }

    /// Whether it stands still because its people are not there.
    pub(crate) fn waits_for_people(&self) -> bool {
        self.unattended.is_some() && self.unattended == self.state.map(|state| state.name)
    }

    /// Whether a unit waits to come into its Line here, a station whose Line moves its
    /// units on together.
    pub(crate) const fn has_entry_waiting(&self) -> bool {
        self.entry
    }

    /// The time in which work went on at it up to `at`, which is not before the last
    /// record. All its cycles run while it does, and pause while it does not.
    pub(crate) fn worked(&self, at: SimTime) -> SimDuration {
        let open = self
            .works_since
            .map_or(0, |since| at.as_nanos().saturating_sub(since.as_nanos()));
        SimDuration::from_nanos(self.worked.as_nanos().saturating_add(open))
    }

    /// The person at `person` does what is at `position` in the names from now on.
    fn person_does(&mut self, person: u16, position: usize, time: SimTime) -> bool {
        let name = self.names.get(position).copied();
        let Some(person) = self.people.get_mut(usize::from(person)) else {
            return false;
        };
        let spent = time.as_nanos().saturating_sub(person.since.as_nanos());
        let left = self.names.iter().position(|n| Some(*n) == person.state);
        if let Some(total) = left.and_then(|left| self.times.get_mut(left)) {
            *total = SimDuration::from_nanos(total.as_nanos().saturating_add(spent));
        }
        person.state = name;
        person.since = time;
        true
    }

    /// Moves on to `state`, the one at `position`.
    fn enter(&mut self, position: usize, time: SimTime, in_progress: u32) {
        self.worked = self.worked(time);
        self.works_since = (in_progress > 0).then_some(time);
        let Some(name) = self.names.get(position).copied() else {
            return;
        };
        if let Some(state) = self.state.as_mut()
            && state.name == name
        {
            state.in_progress = in_progress;
            return;
        }
        if let Some(before) = self.state {
            let spent = time.as_nanos().saturating_sub(before.since.as_nanos());
            let left = self.names.iter().position(|known| *known == before.name);
            if let Some(total) = left.and_then(|left| self.times.get_mut(left)) {
                *total = SimDuration::from_nanos(total.as_nanos().saturating_add(spent));
            }
        }
        self.state = Some(StateNow {
            name,
            since: time,
            in_progress,
        });
    }

    /// What it changes over to, while it does.
    fn changing_to(&self) -> Option<(u16, u16)> {
        let changing = self.names.get(self.changeover?)?;
        self.state
            .filter(|state| state.name == *changing)
            .and(self.last_change)
    }

    /// The position of its state in what its type declares, 0 for a type without states.
    pub(crate) fn state_position(&self) -> usize {
        self.state
            .and_then(|state| self.names.iter().position(|name| *name == state.name))
            .unwrap_or(0)
    }
}

impl UnitNow {
    /// Whether a station works on it, or waits with it for what the work needs.
    pub(crate) const fn is_in_a_cycle(&self) -> bool {
        self.cycle.is_some()
    }

    /// The component that holds it. Between two events of one instant it may have been
    /// handed on already, and is on its way from here to the next.
    ///
    /// ```
    /// use taktsim_core::ComponentId;
    /// use taktsim_run::UnitNow;
    ///
    /// fn is_at(unit: &UnitNow, component: ComponentId) -> bool {
    ///     unit.component() == component
    /// }
    /// ```
    #[must_use]
    pub const fn component(&self) -> ComponentId {
        self.component
    }

    /// The component it came from; `None` where it was made.
    ///
    /// ```
    /// use taktsim_run::UnitNow;
    ///
    /// fn was_made_here(unit: &UnitNow) -> bool {
    ///     unit.before().is_none()
    /// }
    /// ```
    #[must_use]
    pub const fn before(&self) -> Option<ComponentId> {
        self.before
    }

    /// When it came to its component, or was made there.
    ///
    /// ```
    /// use taktsim_run::UnitNow;
    /// use taktsim_units::SimTime;
    ///
    /// fn waits_since_the_start(unit: &UnitNow) -> bool {
    ///     unit.arrived() == SimTime::START
    /// }
    /// ```
    #[must_use]
    pub const fn arrived(&self) -> SimTime {
        self.arrived
    }

    /// Its groups, such as its orders, by their positions in the model's list. A unit
    /// made from others is of the groups of all of them (ADR-0056 §3): first those of the
    /// main part, then what each further part adds.
    ///
    /// ```
    /// use taktsim_run::UnitNow;
    ///
    /// fn is_of(unit: &UnitNow, order: u32) -> bool {
    ///     unit.groups().contains(&order)
    /// }
    /// ```
    #[must_use]
    pub fn groups(&self) -> &[u32] {
        &self.groups
    }

    /// Its class in the dimension at `position`.
    pub(crate) fn class_at(&self, position: u16) -> Option<u16> {
        let (_, class) = self.classes.iter().find(|(d, _)| *d == position)?;
        Some(*class)
    }

    /// Whether a cycle of it has ended where it is.
    pub(crate) const fn is_done(&self) -> bool {
        self.done
    }

    fn classify(&mut self, dimension: u16, class: u16) {
        match self.classes.iter_mut().find(|(d, _)| *d == dimension) {
            Some((_, known)) => *known = class,
            None => self.classes.push((dimension, class)),
        }
    }
}

impl<D: Domain> Moment<D> {
    /// The start of a run of `document`, before its first record.
    ///
    /// ```
    /// use taktsim_model::{Format, Loader};
    /// use taktsim_run::Moment;
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\nflow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// assert_eq!(Moment::new(&registry, model.document()).units().count(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn new(registry: &Registry<D>, document: &Document) -> Self {
        let places = Places::of(registry, document);
        let components = (0..places.len())
            .map(|index| ComponentNow {
                names: places.states(index).to_vec(),
                state: None,
                times: vec![SimDuration::ZERO; places.states(index).len()],
                changeover: places.changeover(index),
                last_change: None,
                delivered: 0,
                scrapped: 0,
                shift: None,
                worked: SimDuration::ZERO,
                works_since: None,
                takt_started: None,
                entry: false,
                stop: None,
                people: vec![
                    PersonNow {
                        state: None,
                        since: SimTime::START,
                        at: None,
                        unit: None,
                    };
                    places.people(index)
                ],
                wants: None,
                wants_since: SimTime::START,
                unattended: places.unattended(index),
            })
            .collect();
        Self {
            now: Now {
                time: SimTime::START,
                components,
                units: BTreeMap::new(),
                here: vec![BTreeMap::new(); places.len()],
                arrivals: 0,
                groups: ItemGroups::new(),
                joined: Vec::new(),
            },
            reading: Reading::new(&places),
            names: BTreeMap::new(),
            links: Links::of(registry, document, &places),
            places,
            domain: PhantomData,
        }
    }

    /// Goes on by one record.
    ///
    /// # Errors
    ///
    /// A [`Failure`] of class `RunFailed` if the record cannot follow the ones before it
    /// (`run.kpi_conservation`) or states what its component's type does not declare
    /// (`run.kpi_undeclared_state`). The moment is of no use after that.
    ///
    /// ```
    /// use taktsim_components::FlowMessage;
    /// use taktsim_core::{ComponentId, Disposal, ItemId, TraceRecord};
    /// use taktsim_model::{Format, Loader};
    /// use taktsim_run::Moment;
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\nflow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let mut moment = Moment::new(&registry, model.document());
    /// let (item, by) = (ItemId::from_raw(0), ComponentId::from_index(0));
    /// let time = "1s".parse()?;
    /// moment.push(&TraceRecord::<FlowMessage>::ItemCreated { time, item, by })?;
    /// assert_eq!(moment.unit(item).map(|unit| unit.component()), Some(by));
    /// moment.push(&TraceRecord::ItemDisposed { time, item, by, how: Disposal::Scrapped })?;
    /// assert!(moment.unit(item).is_none());
    /// // It cannot leave twice.
    /// assert!(moment.push(&TraceRecord::ItemDisposed { time, item, by, how: Disposal::Scrapped }).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn push(&mut self, record: &TraceRecord<'_, D::Message>) -> Result<(), Failure> {
        self.step(record, &mut |_| {})
    }

    /// [`push`](Self::push), which also tells `changed` what the record changed, in its
    /// order.
    pub(crate) fn step(
        &mut self,
        record: &TraceRecord<'_, D::Message>,
        changed: &mut dyn FnMut(Changed),
    ) -> Result<(), Failure> {
        let Self {
            places,
            reading,
            now,
            names,
            links: _,
            domain: _,
        } = self;
        now.time = match record {
            TraceRecord::Event { time, .. }
            | TraceRecord::ItemCreated { time, .. }
            | TraceRecord::ItemDisposed { time, .. }
            | TraceRecord::Note { time, .. }
            | TraceRecord::Decision { time, .. } => *time,
        };
        reading
            .record::<D>(places, record, &mut |stated| {
                let change = now.change(&stated);
                match stated {
                    Stated::Fact(fact) => now.fact(fact)?,
                    Stated::ClassName {
                        dimension,
                        class,
                        name,
                    } => {
                        names.insert((dimension, class), name.to_owned());
                    }
                    Stated::Grouped { item, group } => {
                        now.unit(item)?;
                        now.join(item, group);
                    }
                    Stated::Started {
                        resource,
                        item,
                        work,
                    } => now.start(resource, item, work)?,
                    Stated::TaktStarted { resource } => {
                        let started = now.time;
                        now.component(resource)?.takt_started = Some(started);
                    }
                    Stated::Entry { station, waits } => now.component(station)?.entry = waits,
                    Stated::Person { group, person, at } => now.place_person(group, person, at)?,
                    Stated::Piece {
                        equipment,
                        piece,
                        item,
                    } => now.place_piece(equipment, piece, item)?,
                    Stated::Wants { station, task } => {
                        let time = now.time;
                        let station = now.component(station)?;
                        (station.wants, station.wants_since) = (task, time);
                    }
                    Stated::Shift { calendar, number } => now.component(calendar)?.shift = number,
                }
                if let Some(change) = change {
                    changed(change);
                }
                now.joined.drain(..).for_each(&mut *changed);
                Ok(())
            })
            .map_err(|error| {
                Failure::one(
                    FailureClass::RunFailed,
                    Diagnostic::error(bridge_type(&error), error.to_string()).at_time(now.time),
                )
            })
    }

    /// The time of the last record.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::Moment;
    /// use taktsim_units::SimTime;
    ///
    /// fn has_begun(moment: &Moment<Flow>) -> bool {
    ///     moment.time() > SimTime::START
    /// }
    /// ```
    #[must_use]
    pub const fn time(&self) -> SimTime {
        self.now.time
    }

    /// The component `id`; `None` for one the model does not have.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_core::ComponentId;
    /// use taktsim_run::Moment;
    ///
    /// fn state(moment: &Moment<Flow>, id: ComponentId) -> Option<&'static str> {
    ///     Some(moment.component(id)?.state()?.name)
    /// }
    /// ```
    #[must_use]
    pub fn component(&self, id: ComponentId) -> Option<&ComponentNow> {
        self.now.components.get(id.index())
    }

    /// The class that the component `id` changes over to, such as a variant, while it
    /// does: the dimension and the class.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_core::ComponentId;
    /// use taktsim_run::Moment;
    ///
    /// fn next_variant(moment: &Moment<Flow>, id: ComponentId) -> Option<&str> {
    ///     let (dimension, class) = moment.changing_to(id)?;
    ///     moment.class_name(dimension, class)
    /// }
    /// ```
    #[must_use]
    pub fn changing_to(&self, id: ComponentId) -> Option<(&'static str, u16)> {
        let (dimension, class) = self.component(id)?.changing_to()?;
        let dimension = self.reading.dimensions.get(usize::from(dimension))?;
        Some((dimension, class))
    }

    /// The stop of its own that holds the component `id` up, such as a jam or a tool
    /// change: `None` while none does, also while it is out of working time.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_core::ComponentId;
    /// use taktsim_run::Moment;
    ///
    /// fn reason(moment: &Moment<Flow>, id: ComponentId) -> Option<&str> {
    ///     moment.stopped_by(id).map(|stop| stop.name.as_str())
    /// }
    /// ```
    #[must_use]
    pub fn stopped_by(&self, id: ComponentId) -> Option<&OwnStop> {
        let (kind, _) = self.component(id)?.stop?;
        let mut stops = self.places.stops(id.index()).iter();
        stops.find(|stop| stop.place == kind)
    }

    /// The position of that stop among the component's.
    pub(crate) fn stop_position(&self, id: ComponentId) -> Option<u16> {
        self.component(id)?.stop.map(|(kind, _)| kind)
    }

    /// The unit `id`; `None` once it has left the model, and before it is made.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_core::ItemId;
    /// use taktsim_run::Moment;
    ///
    /// fn is_in_the_model(moment: &Moment<Flow>, id: ItemId) -> bool {
    ///     moment.unit(id).is_some()
    /// }
    /// ```
    #[must_use]
    pub fn unit(&self, id: ItemId) -> Option<&UnitNow> {
        self.now.units.get(&id.as_u64())
    }

    /// Every unit in the model, in the order they were made.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::Moment;
    ///
    /// fn of_no_order(moment: &Moment<Flow>) -> usize {
    ///     moment.units().filter(|(_, unit)| unit.groups().is_empty()).count()
    /// }
    /// ```
    pub fn units(&self) -> impl Iterator<Item = (ItemId, &UnitNow)> {
        self.now
            .units
            .iter()
            .map(|(id, unit)| (ItemId::from_raw(*id), unit))
    }

    /// The units the component `id` holds, in the order they came, with those on their way
    /// from it to the next within this instant.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_core::ComponentId;
    /// use taktsim_run::Moment;
    ///
    /// fn fill(moment: &Moment<Flow>, buffer: ComponentId) -> usize {
    ///     moment.units_at(buffer).count()
    /// }
    /// ```
    pub fn units_at(&self, id: ComponentId) -> impl Iterator<Item = (ItemId, &UnitNow)> {
        self.now
            .here
            .get(id.index())
            .into_iter()
            .flat_map(BTreeMap::values)
            .filter_map(|id| Some((ItemId::from_raw(*id), self.now.units.get(id)?)))
    }

    /// The cycle of `unit` at `at`, which is not before the last record: `None` while it
    /// is not worked on, as before its cycle and between its end and its next move.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::{Moment, UnitNow};
    /// use taktsim_units::SimTime;
    ///
    /// fn progress(moment: &Moment<Flow>, unit: &UnitNow, at: SimTime) -> Option<f64> {
    ///     let cycle = moment.cycle(unit, at)?;
    ///     Some(cycle.done.as_secs_f64() / cycle.work?.as_secs_f64())
    /// }
    /// ```
    #[must_use]
    pub fn cycle(&self, unit: &UnitNow, at: SimTime) -> Option<CycleNow> {
        let Cycle {
            started,
            work,
            before,
        } = unit.cycle?;
        let worked = self.component(unit.component)?.worked(at);
        let done = worked.as_nanos().saturating_sub(before.as_nanos());
        Some(CycleNow {
            started,
            work,
            done: SimDuration::from_nanos(done),
        })
    }

    /// What the component `id` waits for, and on which others; `None` while it does not
    /// wait: it works, is down, changes over or is out of working time. It names only what
    /// holds now, by the state of the model, not how it came to be. That a Line is down has
    /// no reason either: the state of one of its stations says it.
    ///
    /// Ask it between two events: in the middle of an instant, units are on their way.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_core::ComponentId;
    /// use taktsim_run::{Moment, WaitReason};
    ///
    /// /// Whether what `id` has finished cannot go on.
    /// fn is_stuck(moment: &Moment<Flow>, id: ComponentId) -> bool {
    ///     moment.waiting(id).is_some_and(|waiting| waiting.reason == WaitReason::Room)
    /// }
    /// ```
    #[must_use]
    pub fn waiting(&self, id: ComponentId) -> Option<Waiting> {
        self.view().waiting(id.index())
    }

    /// Per component, by position, those whose waiting can change when it does.
    pub(crate) fn readers(&self) -> Vec<Vec<usize>> {
        self.links.readers()
    }

    /// What decides who waits for what.
    pub(crate) fn view(&self) -> View<'_> {
        View {
            links: &self.links,
            components: &self.now.components,
            units: &self.now.units,
            here: &self.now.here,
            dimensions: &self.reading.dimensions,
        }
    }

    /// The components of the run, in the model's order.
    pub(crate) fn components(&self) -> &[ComponentNow] {
        &self.now.components
    }

    /// The states that the component at `index` can be in.
    pub(crate) fn states(&self, index: usize) -> &[&'static str] {
        self.places.states(index)
    }

    /// The names the model gives the classes of `dimension`, and its groups.
    pub(crate) fn names_of(&self, dimension: &str) -> Vec<String> {
        (0..=u16::MAX)
            .map_while(|class| self.places.class_name(dimension, class))
            .map(str::to_owned)
            .collect()
    }

    /// The names of the groups, such as orders, in the model's order.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &str> {
        self.places.orders()
    }

    /// The class of `unit` in `dimension`, such as `variant` or `material`; `None` if it
    /// has none there, or none is known yet: a part that a Source still holds has its
    /// classes from its first move on.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::{Moment, UnitNow};
    ///
    /// fn material<'a>(moment: &'a Moment<Flow>, unit: &UnitNow) -> Option<&'a str> {
    ///     moment.class_name("material", moment.class(unit, "material")?)
    /// }
    /// ```
    #[must_use]
    pub fn class(&self, unit: &UnitNow, dimension: &str) -> Option<u16> {
        unit.class_at(self.dimension(dimension)?)
    }

    /// The name of `class` in `dimension`.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::Moment;
    ///
    /// fn first_variant(moment: &Moment<Flow>) -> Option<&str> {
    ///     moment.class_name("variant", 0)
    /// }
    /// ```
    #[must_use]
    pub fn class_name(&self, dimension: &str, class: u16) -> Option<&str> {
        self.places.class_name(dimension, class).or_else(|| {
            let position = self.dimension(dimension)?;
            self.names.get(&(position, class)).map(String::as_str)
        })
    }

    fn dimension(&self, name: &str) -> Option<u16> {
        let position = self.reading.dimensions.iter().position(|d| *d == name)?;
        u16::try_from(position).ok()
    }
}

impl Now {
    /// What `stated`, not yet applied, changes; `None` if nothing, as when a unit's class
    /// is stated again.
    fn change(&self, stated: &Stated<'_>) -> Option<Changed> {
        Some(match *stated {
            Stated::Fact(fact) => match fact {
                Fact::Created { item, .. }
                | Fact::AtStart { item, .. }
                | Fact::Moved { item, .. } => Changed::Place(item),
                Fact::Delivered { item, by, .. } => Changed::Left(item, Disposal::Delivered, by),
                Fact::Removed { item, by, .. } => Changed::Left(item, Disposal::Scrapped, by),
                Fact::Consumed { item, by, .. } => Changed::Left(item, Disposal::Consumed, by),
                Fact::State {
                    resource,
                    state,
                    in_progress,
                    ..
                } => {
                    let known = self.known(resource)?;
                    let same = known.state.is_some_and(|now| {
                        known.names.get(usize::from(state)) == Some(&now.name)
                            && now.in_progress == in_progress
                    });
                    if same {
                        return None;
                    }
                    Changed::State(resource)
                }
                // Before its changeover, whose state then says it.
                Fact::Change { resource, .. } => {
                    let known = self.known(resource)?;
                    let changeover = known.changeover?;
                    let changes = known.state.is_some() && known.state_position() == changeover;
                    if !changes {
                        return None;
                    }
                    Changed::State(resource)
                }
                Fact::Class {
                    item,
                    dimension,
                    class,
                } => {
                    let known = self.units.get(&item)?;
                    if known.classes.contains(&(dimension, class)) {
                        return None;
                    }
                    Changed::Classes(item)
                }
                Fact::Assembled { item, .. } => Changed::Classes(item),
                Fact::Finished { item, .. } => Changed::Finished(item),
                // Also without a change of state: a stop can follow another.
                Fact::Stop { resource, .. } => {
                    self.known(resource)?.state?;
                    Changed::State(resource)
                }
                Fact::Person {
                    resource, person, ..
                } => Changed::Person(resource, person),
                Fact::Outcome { .. } | Fact::HeldUp { .. } => return None,
            },
            // Where units join groups says what changes, and what a person does follows.
            Stated::ClassName { .. }
            | Stated::Grouped { .. }
            | Stated::Person { .. }
            | Stated::Piece { .. } => {
                return None;
            }
            Stated::Started { item, .. } => Changed::Started(item),
            Stated::TaktStarted { resource } => Changed::Takt(resource),
            Stated::Entry { station, waits } => {
                if self.known(station)?.entry == waits {
                    return None;
                }
                Changed::Entry(station)
            }
            Stated::Wants { station, task } => {
                let known = self.known(station)?;
                if known.wants == task {
                    return None;
                }
                // A station that waits for people says for which task.
                if known.waits_for_people() {
                    Changed::State(station)
                } else {
                    Changed::Wants(station)
                }
            }
            Stated::Shift { calendar, .. } => Changed::Shift(calendar),
        })
    }

    fn unknown(&self, what: &'static str, number: u64) -> BridgeError {
        BridgeError::Unknown {
            what,
            number,
            time: self.time,
        }
    }

    fn known(&self, place: u32) -> Option<&ComponentNow> {
        self.components.get(usize::try_from(place).ok()?)
    }

    fn component(&mut self, place: u32) -> Result<&mut ComponentNow, BridgeError> {
        let unknown = self.unknown("component", place.into());
        usize::try_from(place)
            .ok()
            .and_then(|index| self.components.get_mut(index))
            .ok_or(unknown)
    }

    fn unit(&mut self, item: u64) -> Result<&mut UnitNow, BridgeError> {
        let unknown = self.unknown("unit", item);
        self.units.get_mut(&item).ok_or(unknown)
    }

    /// Gives `item` the next place in the row of `place`.
    fn arrive(&mut self, item: u64, place: u32) -> Result<(ComponentId, u64), BridgeError> {
        let unknown = self.unknown("component", place.into());
        let arrival = self.arrivals;
        let index = usize::try_from(place).unwrap_or(usize::MAX);
        let here = self.here.get_mut(index).ok_or(unknown)?;
        here.insert(arrival, item);
        self.arrivals += 1;
        Ok((ComponentId::from_index(index), arrival))
    }

    /// Takes `item` out of the row it stands in, which must be that of `place`.
    fn leave(&mut self, item: u64, place: u32) -> Result<(), BridgeError> {
        let unknown = self.unknown("unit", item);
        let unit = self.units.get(&item).ok_or(unknown.clone())?;
        if u32::try_from(unit.component.index()) != Ok(place) {
            return Err(unknown);
        }
        if let Some(here) = self.here.get_mut(unit.component.index()) {
            here.remove(&unit.arrival);
        }
        Ok(())
    }

    /// `item`, just made, was released for `group`.
    fn join(&mut self, item: u64, group: u32) {
        let (units, out) = (&mut self.units, &mut self.joined);
        self.groups
            .join(item, group, |change| joined(units, change, out));
    }

    /// A cycle of `item` begins at `place`, which must hold it.
    fn start(
        &mut self,
        place: u32,
        item: u64,
        work: Option<SimDuration>,
    ) -> Result<(), BridgeError> {
        let started = self.time;
        let unknown = self.unknown("unit", item);
        let before = self.component(place)?.worked(started);
        let unit = self.unit(item)?;
        if u32::try_from(unit.component.index()) != Ok(place) {
            return Err(unknown);
        }
        unit.cycle = Some(Cycle {
            started,
            work,
            before,
        });
        unit.done = false;
        Ok(())
    }

    fn fact(&mut self, fact: Fact) -> Result<(), BridgeError> {
        self.apply(fact)?;
        let (units, out) = (&mut self.units, &mut self.joined);
        self.groups.push(&fact, |change| joined(units, change, out));
        Ok(())
    }

    /// All that a fact changes but the groups.
    fn apply(&mut self, fact: Fact) -> Result<(), BridgeError> {
        match fact {
            Fact::Created { time, item, by } | Fact::AtStart { time, item, at: by } => {
                self.created(time, item, by)?;
            }
            Fact::Moved {
                time,
                item,
                from,
                to,
            } => self.moved(time, item, (from, to))?,
            Fact::Delivered { item, by, .. } => {
                self.end(item, by)?;
                self.component(by)?.delivered += 1;
            }
            Fact::Removed { item, by, .. } => {
                self.end(item, by)?;
                self.component(by)?.scrapped += 1;
            }
            Fact::Consumed { item, by, .. } => self.end(item, by)?,
            Fact::State {
                time,
                resource,
                state,
                in_progress,
            } => self
                .component(resource)?
                .enter(usize::from(state), time, in_progress),
            Fact::Change {
                resource,
                dimension,
                to,
                ..
            } => self.component(resource)?.last_change = Some((dimension, to)),
            Fact::Class {
                item,
                dimension,
                class,
            } => self.unit(item)?.classify(dimension, class),
            Fact::Assembled {
                item,
                main,
                dimension,
                class,
                ..
            } => {
                let classes = self.unit(main)?.classes.clone();
                let unit = self.unit(item)?;
                unit.classes = classes;
                unit.classify(dimension, class);
            }
            Fact::Finished { item, .. } => {
                let unit = self.unit(item)?;
                unit.cycle = None;
                unit.done = true;
            }
            Fact::Stop {
                time,
                resource,
                stop,
                step,
            } => {
                self.component(resource)?.stop = match step {
                    StopStep::Begins | StopStep::GoesOn => Some((stop, time)),
                    StopStep::Pauses | StopStep::Ends => None,
                };
            }
            Fact::Person {
                time,
                resource,
                person,
                state,
            } => {
                let unknown = self.unknown("person", person.into());
                let group = self.component(resource)?;
                if !group.person_does(person, usize::from(state), time) {
                    return Err(unknown);
                }
            }
            // What they decide shows in the states and the units.
            Fact::Outcome { .. } | Fact::HeldUp { .. } => {}
        }
        Ok(())
    }

    fn created(&mut self, time: SimTime, item: u64, by: u32) -> Result<(), BridgeError> {
        if self.units.contains_key(&item) {
            return Err(self.unknown("unit", item));
        }
        let (component, arrival) = self.arrive(item, by)?;
        let unit = UnitNow {
            component,
            before: None,
            arrived: time,
            arrival,
            groups: Vec::new(),
            classes: Vec::new(),
            cycle: None,
            done: false,
        };
        self.units.insert(item, unit);
        Ok(())
    }

    fn moved(
        &mut self,
        time: SimTime,
        item: u64,
        (from, to): (u32, u32),
    ) -> Result<(), BridgeError> {
        self.leave(item, from)?;
        let (component, arrival) = self.arrive(item, to)?;
        let unit = self.unit(item)?;
        unit.before = Some(unit.component);
        unit.component = component;
        unit.arrived = time;
        unit.arrival = arrival;
        unit.cycle = None;
        unit.done = false;
        Ok(())
    }

    /// The person of `group` is at this task from now on, or at none.
    fn place_person(
        &mut self,
        group: u32,
        person: u16,
        at: Option<(u32, StationTask)>,
    ) -> Result<(), BridgeError> {
        let unknown = self.unknown("person", person.into());
        let people = &mut self.component(group)?.people;
        let person = people.get_mut(usize::from(person)).ok_or(unknown)?;
        person.at = at.map(|(station, task)| {
            let station = usize::try_from(station).unwrap_or(usize::MAX);
            (ComponentId::from_index(station), task)
        });
        Ok(())
    }

    /// The unit `item` has the piece of `equipment` from now on, or none has it.
    fn place_piece(
        &mut self,
        equipment: u32,
        piece: u16,
        item: Option<u64>,
    ) -> Result<(), BridgeError> {
        let unknown = self.unknown("piece", piece.into());
        let pieces = &mut self.component(equipment)?.people;
        pieces.get_mut(usize::from(piece)).ok_or(unknown)?.unit = item;
        Ok(())
    }

    /// `item` leaves the model at `place`.
    fn end(&mut self, item: u64, place: u32) -> Result<(), BridgeError> {
        self.leave(item, place)?;
        self.units.remove(&item);
        Ok(())
    }
}

/// Writes to a unit the group it joined. One that left a group has left the model.
fn joined(units: &mut BTreeMap<u64, UnitNow>, change: GroupChange, out: &mut Vec<Changed>) {
    match change {
        GroupChange::Joined { item, group } => {
            if let Some(unit) = units.get_mut(&item) {
                out.push(if unit.groups.is_empty() {
                    Changed::Classes(item)
                } else {
                    Changed::Order(item, group)
                });
                unit.groups.push(group);
            }
        }
        GroupChange::Left { .. } => {}
    }
}
