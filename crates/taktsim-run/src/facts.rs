//! The bridge from a domain's records to the neutral facts of the KPI fold (ADR-0025
//! §1). It matches `Record` and `Disposal` exhaustively, and a domain's messages answer
//! through `read_message`, so a new record or message cannot miscount.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_components::{
    CalendarShifts, ClassesAt, Creation as ComponentCreation, Domain, EquipmentNeed, IdealTime,
    ItemGroup, MakesAt, MessageFact, OwnStop, PlaceClasses, Registry, StationTask, StopStep,
    TaskOfPeople, TimeRoles,
};
use taktsim_core::{ComponentId, Disposal, TraceRecord};
use taktsim_model::Document;
use taktsim_stats::{
    Creation, Fact, GroupFold, GroupKpis, Ideal, KpiFold, KpiReport, PlaceKpis, PlaceSpec,
    StateRoles, StatsError,
};
use taktsim_units::{SimDuration, SimTime};

use crate::metrics::Window;

/// What the bridge knows about one component.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    type_name: String,
    states: Vec<&'static str>,
    creation: Creation,
    outcomes: &'static [&'static str],
    roles: TimeRoles,
    ideal: Option<IdealTime>,
    /// Whether a component that decides outcomes can be reached from it along the
    /// flow (ADR-0039 §4).
    judged_later: bool,
    /// The components it is made of, by id and position: what can hold it up (ADR-0057
    /// §6).
    members: Vec<(String, u32)>,
    /// The kinds of stop it has of its own, by position (ADR-0067 §6).
    stops: Vec<OwnStop>,
    /// The state in which it waits for people, if it can.
    unattended: Option<&'static str>,
    /// How many people it has, for a group of people (ADR-0068 §1), or how many pieces,
    /// for equipment (ADR-0069 §1): each has a state of its own.
    people: Option<u32>,
    /// The equipment it needs for each cycle.
    equipment: Vec<EquipmentNeed>,
    /// Its tasks that need people.
    tasks: Vec<TaskOfPeople>,
    /// The calendar it follows, by its id, if it is a station that follows one.
    calendar: Option<String>,
    /// Whether it makes and consumes items as its cycle ends (ADR-0037 §8).
    makes_at_end: bool,
}

/// The components of a model, in document order: a record's ids are positions here;
/// the shifts of its calendars, whose windows the KPIs are also folded over
/// (ADR-0037 §8); the classes of each dimension, by name; which of them can be
/// where, in a dimension with levels of its own (ADR-0054 §7); the groups of items it
/// asks for, its orders (ADR-0056 §5); and what is there when the run starts.
#[derive(Debug, Clone)]
pub(crate) struct Places(
    Vec<Place>,
    Vec<CalendarShifts>,
    Vec<(&'static str, Vec<String>)>,
    Option<ClassesAt>,
    Vec<ItemGroup>,
    Filling,
    /// Whether what ends at a shift's bound counts before it for every component.
    bool,
);

/// How many units of the start of the run each component still puts in its place, by its
/// position (ADR-0076): the first that it creates are these. None for a model without a
/// `fill`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Filling(Vec<u64>);

impl Filling {
    fn of(document: &Document) -> Self {
        if document.fill().is_empty() {
            return Self::default();
        }
        let positions: BTreeMap<&str, usize> = document
            .components()
            .iter()
            .enumerate()
            .map(|(position, entry)| (entry.id(), position))
            .collect();
        let mut units = vec![0_u64; positions.len()];
        for entry in document.fill() {
            let position = positions.get(entry.at().id());
            if let Some(here) = position.and_then(|position| units.get_mut(*position)) {
                *here += u64::from(entry.quantity());
            }
        }
        Self(units)
    }

    /// Whether the unit that the component at `index` has just created is one of them.
    pub(crate) fn takes(&mut self, index: usize) -> bool {
        let left = self.0.get_mut(index).filter(|left| **left > 0);
        left.map(|left| *left -= 1).is_some()
    }
}

impl Places {
    /// The components of `document`, with what their types declare.
    pub(crate) fn of<D: Domain>(registry: &Registry<D>, document: &Document) -> Self {
        let roles = registry.roles();
        let deciders: BTreeSet<&str> = document
            .components()
            .iter()
            .filter(|entry| !roles.outcomes(entry.type_name()).is_empty())
            .map(taktsim_model::Component::id)
            .collect();
        let judged = judged_later(document, &deciders);
        Self(
            document
                .components()
                .iter()
                .map(|entry| Place {
                    type_name: entry.type_name().to_owned(),
                    states: roles.states_of(document, entry),
                    creation: roles
                        .creation(entry.type_name())
                        .map_or(Creation::Never, creation),
                    outcomes: roles.outcomes(entry.type_name()),
                    roles: roles.time_roles(entry.type_name()),
                    ideal: registry.ideal_time(entry),
                    judged_later: judged.contains(entry.id()),
                    members: members::<D>(document, entry),
                    stops: D::own_stops(document, entry),
                    unattended: roles.wait_roles(entry.type_name()).people,
                    people: D::people(entry).or_else(|| D::pieces(entry)),
                    equipment: D::equipment(entry),
                    tasks: D::tasks(document, entry),
                    calendar: roles
                        .is_station(entry.type_name())
                        .then(|| calendar_of(document, entry.id()))
                        .flatten(),
                    makes_at_end: roles.makes_at(entry.type_name()) == Some(MakesAt::CycleEnd),
                })
                .collect(),
            D::calendars(document),
            D::classes(document),
            // One dimension, a material, has levels of its own so far.
            D::classes_at(document, roles).into_iter().next(),
            D::groups(document),
            Filling::of(document),
            false,
        )
    }

    /// The same components, with the windows of `days` in place of the model's calendars.
    /// If a day `holds_its_end`, what happens at the end of one counts in it, as a period
    /// of `every` has it (ADR-0036 §5).
    pub(crate) fn over_days(mut self, days: CalendarShifts, holds_its_end: bool) -> Self {
        self.1 = vec![days];
        self.6 = holds_its_end;
        self
    }

    /// Whether some variant of the component at `index` takes its mean time as its
    /// ideal time, since no key states one (ADR-0039 §6).
    pub(crate) fn ideal_not_stated(&self, index: usize) -> bool {
        let Some(ideal) = self.0.get(index).and_then(|place| place.ideal.as_ref()) else {
            return false;
        };
        let variants = self
            .2
            .iter()
            .find(|(dimension, _)| *dimension == "variant")
            .map_or(&[][..], |(_, names)| names.as_slice());
        variants.is_empty() || variants.iter().any(|name| !ideal.stated_for(name))
    }

    /// The components that the one at `index` is made of, by id and position.
    pub(crate) fn members(&self, index: usize) -> &[(String, u32)] {
        self.0.get(index).map_or(&[], |place| &place.members)
    }

    /// The kinds of stop that the component at `index` has of its own.
    pub(crate) fn stops(&self, index: usize) -> &[OwnStop] {
        self.0.get(index).map_or(&[], |place| &place.stops)
    }

    /// The state in which the component at `index` waits for people.
    pub(crate) fn unattended(&self, index: usize) -> Option<&'static str> {
        self.0.get(index).and_then(|place| place.unattended)
    }

    /// The equipment that the component at `index` needs for each cycle.
    pub(crate) fn equipment(&self, index: usize) -> &[EquipmentNeed] {
        self.0.get(index).map_or(&[], |place| &place.equipment)
    }

    /// How many people the component at `index` has, or pieces: 0 for one that is neither a
    /// group of people nor equipment.
    pub(crate) fn people(&self, index: usize) -> usize {
        let people = self.0.get(index).and_then(|place| place.people);
        people.map_or(0, |people| usize::try_from(people).unwrap_or(usize::MAX))
    }

    /// The tasks of the component at `index` that need people.
    pub(crate) fn tasks(&self, index: usize) -> &[TaskOfPeople] {
        self.0.get(index).map_or(&[], |place| &place.tasks)
    }

    /// The units of the start that are still to be put in their places, before the first
    /// record.
    pub(crate) fn filling(&self) -> Filling {
        self.5.clone()
    }

    /// The orders by name, in the order of their list.
    pub(crate) fn orders(&self) -> impl Iterator<Item = &str> {
        self.4.iter().map(|group| group.name.as_str())
    }

    /// The shifts of each calendar, in model order; empty for a model with none.
    pub(crate) fn calendars(&self) -> &[CalendarShifts] {
        &self.1
    }

    /// For each calendar, the shifts that meet the window from `start`, by their
    /// position in its list, with that window cut to start no earlier: a shift wholly
    /// before it (in a warm-up) is not one (ADR-0037 §8).
    pub(crate) fn shift_windows(&self, start: SimTime) -> Vec<Vec<(usize, (SimTime, SimTime))>> {
        let from = i128::from(start.as_nanos());
        let time =
            |nanos: i128| SimTime::from_nanos(u64::try_from(nanos.max(0)).unwrap_or(u64::MAX));
        self.1
            .iter()
            .map(|calendar| {
                calendar
                    .shifts
                    .iter()
                    .enumerate()
                    .filter(|(_, shift)| shift.end > from)
                    .map(|(index, shift)| (index, (time(shift.start.max(from)), time(shift.end))))
                    .collect()
            })
            .collect()
    }

    /// Whether the component at `index` is a station that follows the calendar at `calendar`
    /// in [`Places::calendars`]: what it finishes at a shift's bound counts in the shift
    /// before it (ADR-0037 §8).
    pub(crate) fn follows(&self, index: usize, calendar: usize) -> bool {
        if self.6 {
            return true;
        }
        let followed = self.0.get(index).and_then(|place| place.calendar.as_ref());
        followed.is_some_and(|id| self.1.get(calendar).is_some_and(|c| c.calendar == *id))
    }

    /// Whether the component at `index` makes and consumes items as its cycle ends.
    pub(crate) fn makes_at_end(&self, index: usize) -> bool {
        self.0.get(index).is_some_and(|place| place.makes_at_end)
    }

    /// What the fold is told about them.
    pub(crate) fn specs(&self) -> Vec<PlaceSpec> {
        self.0
            .iter()
            .map(|place| {
                let position = |name: Option<&'static str>| {
                    name.and_then(|name| place.states.iter().position(|known| *known == name))
                        .and_then(|position| u16::try_from(position).ok())
                };
                PlaceSpec {
                    states: u16::try_from(place.states.len()).unwrap_or(u16::MAX),
                    people: place
                        .people
                        .map(|people| u16::try_from(people).unwrap_or(u16::MAX)),
                    creation: place.creation,
                    outcomes: u16::try_from(place.outcomes.len()).unwrap_or(u16::MAX),
                    roles: StateRoles {
                        productive: position(place.roles.productive),
                        changeover: position(place.roles.changeover),
                        off: position(place.roles.off),
                    },
                    ideal: place.ideal.as_ref().map(|ideal| self.ideal_nanos(ideal)),
                    decides: !place.outcomes.is_empty(),
                    judged_later: place.judged_later,
                    makes_at_end: place.makes_at_end,
                }
            })
            .collect()
    }

    /// An ideal time as the fold takes it: by the class ids of the variant dimension,
    /// which the bridge places first among the dimensions the model names.
    fn ideal_nanos(&self, ideal: &IdealTime) -> Ideal {
        let (dimension, names) = self
            .2
            .iter()
            .enumerate()
            .find(|(_, (dimension, _))| *dimension == "variant")
            .map_or((0, &[][..]), |(position, (_, names))| {
                (position, names.as_slice())
            });
        Ideal {
            dimension: u16::try_from(dimension).unwrap_or(u16::MAX),
            default: ideal.times.default.as_nanos(),
            by_class: names
                .iter()
                .enumerate()
                .filter_map(|(class, name)| {
                    let time = ideal.times.by_variant.get(name)?;
                    Some((u16::try_from(class).ok()?, time.as_nanos()))
                })
                .collect(),
        }
    }

    /// The dimensions the model names, in order.
    fn dimensions(&self) -> Vec<&'static str> {
        self.2.iter().map(|(dimension, _)| *dimension).collect()
    }
}

/// The calendar that `shifts` makes the component `id` follow, if any.
fn calendar_of(document: &Document, id: &str) -> Option<String> {
    let mut rules = document.shifts().iter();
    let rule = rules.find(|rule| rule.applies_to().iter().any(|r| r.id() == id))?;
    Some(rule.calendar().id().to_owned())
}

/// The components that `entry` is made of, by id and position in `document`.
fn members<D: Domain>(document: &Document, entry: &taktsim_model::Component) -> Vec<(String, u32)> {
    D::members(document, entry)
        .into_iter()
        .filter_map(|id| {
            let mut components = document.components().iter();
            let position = components.position(|c| c.id() == id)?;
            Some((id, u32::try_from(position).ok()?))
        })
        .collect()
}

/// The components from which one of `deciders` can be reached along the flow, through
/// any edge whatever its condition (ADR-0039 §4).
fn judged_later<'a>(document: &'a Document, deciders: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in document.flow() {
        for from in edge.from() {
            for to in edge.to() {
                next.entry(from.id()).or_default().push(to.id());
            }
        }
    }
    let mut judged = BTreeSet::new();
    for entry in document.components() {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut stack: Vec<&str> = next.get(entry.id()).cloned().unwrap_or_default();
        while let Some(id) = stack.pop() {
            if deciders.contains(id) {
                judged.insert(entry.id());
                break;
            }
            if seen.insert(id) {
                stack.extend(next.get(id).into_iter().flatten().copied());
            }
        }
    }
    judged
}

/// The stats crate's word for a component type's. Neither crate depends on the other.
const fn creation(creation: ComponentCreation) -> Creation {
    match creation {
        ComponentCreation::Never => Creation::Never,
        ComponentCreation::HeldUntilFirstMove => Creation::HeldUntilFirstMove,
        ComponentCreation::InSystem => Creation::InSystem,
    }
}

/// Why the records of a run cannot be folded.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub(crate) enum BridgeError {
    /// The fold refused a fact.
    #[error("{0}")]
    Stats(#[from] StatsError),
    /// A record names a unit that is not in the system, or a component the model does not
    /// have.
    #[error("the record at {time} names {what} {number}, which the run does not have there")]
    Unknown {
        /// `unit`, `component` or `person`.
        what: &'static str,
        /// Its number.
        number: u64,
        /// When.
        time: SimTime,
    },
    /// A note states a state, or a decision an outcome, its component's type does not
    /// declare.
    #[error(
        "component {place} of type `{type_name}` stated the {kind} `{name}` at {time}, which its type does not declare; declared: {declared}"
    )]
    UndeclaredState {
        /// `state` or `outcome`.
        kind: &'static str,
        /// The position of the component.
        place: usize,
        /// Its type.
        type_name: String,
        /// The state.
        name: String,
        /// When.
        time: SimTime,
        /// What it declares.
        declared: String,
    },
}

/// The position of a component as the fold takes it. One beyond `u32` is refused by
/// the fold as a place it does not know.
fn place(id: ComponentId) -> u32 {
    u32::try_from(id.index()).unwrap_or(u32::MAX)
}

/// What a record states, by positions: the one reading of a trace, which the KPIs and
/// the state at a moment (`moment.rs`, ADR-0061 §4) are both made from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stated<'m> {
    /// A fact the KPI fold takes.
    Fact(Fact),
    /// The name of a class of a dimension.
    ClassName {
        /// The dimension's position.
        dimension: u16,
        /// The class.
        class: u16,
        /// Its name.
        name: &'m str,
    },
    /// `item`, just created, belongs to this group.
    Grouped {
        /// The item.
        item: u64,
        /// The group.
        group: u32,
    },
    /// `resource` begins a cycle of `item`, which takes `work` without its pauses.
    Started {
        /// The resource.
        resource: u32,
        /// The item.
        item: u64,
        /// The working time; `None` past the end of the clock.
        work: Option<SimDuration>,
    },
    /// A resource begins a takt.
    TaktStarted {
        /// The resource.
        resource: u32,
    },
    /// Whether an item waits to come into its line at `station`.
    Entry {
        /// The station.
        station: u32,
        /// Whether one waits.
        waits: bool,
    },
    /// Where a person is from now on, before the fact of what they do.
    Person {
        /// The group.
        group: u32,
        /// Which one of it.
        person: u16,
        /// The station they walk to or are at, and its task.
        at: Option<(u32, StationTask)>,
    },
    /// Which unit has a piece of equipment from now on, before the fact of what it does.
    Piece {
        /// The equipment.
        equipment: u32,
        /// Which piece of it.
        piece: u16,
        /// The unit, if one has it.
        item: Option<u64>,
    },
    /// The task for which a station needs people from now on, or none.
    Wants {
        /// The station.
        station: u32,
        /// The task.
        task: Option<StationTask>,
    },
    /// A calendar is in this shift from now on, or in none.
    Shift {
        /// The calendar.
        calendar: u32,
        /// The shift's number in the run.
        number: Option<u32>,
    },
}

/// Who gets what a record states.
type Out<'o> = dyn FnMut(Stated<'_>) -> Result<(), BridgeError> + 'o;

/// Reads the records of one run.
#[derive(Debug, Clone)]
pub(crate) struct Reading {
    /// The dimensions, by position: those the model names, then others as they come.
    pub(crate) dimensions: Vec<&'static str>,
    /// The units of the start that are still to come.
    filling: Filling,
}

/// Where and when a message was sent or written, and the item it carries.
#[derive(Clone, Copy)]
struct Source {
    time: SimTime,
    resource: ComponentId,
    from: ComponentId,
    item: Option<u64>,
}

impl Reading {
    /// Of a run of the model that `places` is of.
    pub(crate) fn new(places: &Places) -> Self {
        Self {
            dimensions: places.dimensions(),
            filling: places.filling(),
        }
    }

    /// The position of `dimension`, added at its first use.
    fn dimension(&mut self, dimension: &'static str) -> u16 {
        let position = self
            .dimensions
            .iter()
            .position(|known| *known == dimension)
            .unwrap_or_else(|| {
                self.dimensions.push(dimension);
                self.dimensions.len() - 1
            });
        u16::try_from(position).unwrap_or(u16::MAX)
    }

    /// Tells `out` what one record states.
    pub(crate) fn record<D: Domain>(
        &mut self,
        places: &Places,
        record: &TraceRecord<'_, D::Message>,
        out: &mut Out<'_>,
    ) -> Result<(), BridgeError> {
        match record {
            TraceRecord::Event {
                time,
                target,
                from,
                message,
                item,
                ..
            } => {
                let carried = item.map(taktsim_core::ItemId::as_u64);
                let source = Source {
                    time: *time,
                    resource: *target,
                    from: *from,
                    item: carried,
                };
                self.message::<D>(places, message, source, out)?;
                if let Some(item) = carried
                    && from != target
                {
                    out(Stated::Fact(Fact::Moved {
                        time: *time,
                        item,
                        from: place(*from),
                        to: place(*target),
                    }))?;
                }
            }
            TraceRecord::ItemCreated { time, item, by } => {
                let (time, item) = (*time, item.as_u64());
                out(Stated::Fact(if self.filling.takes(by.index()) {
                    Fact::AtStart {
                        time,
                        item,
                        at: place(*by),
                    }
                } else {
                    Fact::Created {
                        time,
                        item,
                        by: place(*by),
                    }
                }))?;
            }
            TraceRecord::ItemDisposed {
                time,
                item,
                by,
                how,
            } => {
                let (time, item, by) = (*time, item.as_u64(), place(*by));
                out(Stated::Fact(match how {
                    Disposal::Delivered => Fact::Delivered { time, item, by },
                    Disposal::Scrapped => Fact::Removed { time, item, by },
                    Disposal::Consumed => Fact::Consumed { time, item, by },
                }))?;
            }
            // A decision (ADR-0023 §9) is read like a note: the domain says what its
            // message states, which for Flow's route and dispatch decisions is
            // nothing, since a decision moves no unit, and for an inspection's its
            // outcome, with the item it names (ADR-0035 §8).
            TraceRecord::Note { time, by, message }
            | TraceRecord::Decision { time, by, message } => {
                let source = Source {
                    time: *time,
                    resource: *by,
                    from: *by,
                    item: None,
                };
                self.message::<D>(places, message, source, out)?;
            }
        }
        Ok(())
    }

    /// What a message states, about its resource and the item it carries.
    fn message<D: Domain>(
        &mut self,
        places: &Places,
        message: &D::Message,
        source: Source,
        out: &mut Out<'_>,
    ) -> Result<(), BridgeError> {
        let mut result = Ok(());
        D::read_message(message, &mut |fact: MessageFact<'_>| {
            if result.is_ok() {
                result = self.message_fact(places, fact, source, out);
            }
        });
        result
    }

    /// That an item is of this class of a dimension.
    fn class(&mut self, (dimension, class): (&'static str, u16)) -> impl Fn(u64) -> Fact + use<> {
        let dimension = self.dimension(dimension);
        move |item| Fact::Class {
            item,
            dimension,
            class,
        }
    }

    fn message_fact(
        &mut self,
        places: &Places,
        fact: MessageFact<'_>,
        source: Source,
        out: &mut Out<'_>,
    ) -> Result<(), BridgeError> {
        let Source {
            time,
            resource,
            from: sender,
            item,
        } = source;
        let stated = match fact {
            MessageFact::State { name, in_progress } => Fact::State {
                time,
                resource: place(resource),
                state: places.declared(Declared::State, name, source)?,
                in_progress,
            },
            MessageFact::Class { dimension, value } => {
                let class = self.class((dimension, value));
                let Some(item) = item else {
                    return Ok(());
                };
                class(item)
            }
            MessageFact::ClassOf {
                item,
                dimension,
                value,
            } => self.class((dimension, value))(item),
            MessageFact::ClassName {
                dimension,
                value,
                name,
            } => {
                return out(Stated::ClassName {
                    dimension: self.dimension(dimension),
                    class: value,
                    name,
                });
            }
            MessageFact::Outcome { name, item } => Fact::Outcome {
                time,
                item,
                resource: place(resource),
                outcome: places.declared(Declared::Outcome, name, source)?,
            },
            MessageFact::Assembled {
                item,
                main,
                dimension,
                value,
            } => Fact::Assembled {
                time,
                item,
                main,
                dimension: self.dimension(dimension),
                class: value,
            },
            // The names are the model's (`Places`).
            // Nothing follows from what a message is only about.
            MessageFact::GroupName { .. } | MessageFact::About { .. } => return Ok(()),
            MessageFact::Grouped { item, group } => return out(Stated::Grouped { item, group }),
            MessageFact::Started { item, work } => return out(started(resource, item, work)),
            MessageFact::TaktStarted => return out(takt_started(resource)),
            MessageFact::Shift { number } => return out(shift(resource, number)),
            MessageFact::Entry { waits } => return out(entry(sender, waits)),
            MessageFact::Finished { item } => Fact::Finished {
                time,
                item,
                resource: place(resource),
            },
            MessageFact::Change {
                dimension,
                from,
                to,
            } => Fact::Change {
                time,
                resource: place(resource),
                dimension: self.dimension(dimension),
                from,
                to,
            },
            MessageFact::HeldUp { by, begins } => Fact::HeldUp {
                time,
                resource: place(resource),
                by,
                begins,
            },
            MessageFact::Stop { stop, step } => Fact::Stop {
                time,
                resource: place(resource),
                stop,
                step: step_of(step),
            },
            MessageFact::Person { person, state, at } => {
                out(person_at(resource, person, at))?;
                one_of(places, (person, state), source)?
            }
            // To the KPIs a piece is one of a group, as a person is (ADR-0069 §7).
            MessageFact::Piece { piece, state, item } => {
                out(piece_of(resource, piece, item))?;
                one_of(places, (piece, state), source)?
            }
            MessageFact::Wants { task } => return out(wants(sender, task)),
        };
        out(Stated::Fact(stated))
    }
}

/// What one person of a group, or one piece of equipment, does now.
fn one_of(
    places: &Places,
    (person, state): (u16, &str),
    source: Source,
) -> Result<Fact, BridgeError> {
    Ok(Fact::Person {
        time: source.time,
        resource: place(source.resource),
        person,
        state: places.declared(Declared::State, state, source)?,
    })
}

fn person_at(group: ComponentId, person: u16, at: Option<(u32, StationTask)>) -> Stated<'static> {
    let group = place(group);
    Stated::Person { group, person, at }
}

fn piece_of(equipment: ComponentId, piece: u16, item: Option<u64>) -> Stated<'static> {
    let equipment = place(equipment);
    Stated::Piece {
        equipment,
        piece,
        item,
    }
}

fn wants(station: ComponentId, task: Option<StationTask>) -> Stated<'static> {
    let station = place(station);
    Stated::Wants { station, task }
}

fn shift(calendar: ComponentId, number: Option<u32>) -> Stated<'static> {
    let calendar = place(calendar);
    Stated::Shift { calendar, number }
}

fn started(resource: ComponentId, item: u64, work: Option<SimDuration>) -> Stated<'static> {
    Stated::Started {
        resource: place(resource),
        item,
        work,
    }
}

fn takt_started(line: ComponentId) -> Stated<'static> {
    let resource = place(line);
    Stated::TaktStarted { resource }
}

/// The step of a stop, as the statistics know it.
const fn step_of(step: StopStep) -> taktsim_stats::StopStep {
    match step {
        StopStep::Begins => taktsim_stats::StopStep::Begins,
        StopStep::Pauses => taktsim_stats::StopStep::Pauses,
        StopStep::GoesOn => taktsim_stats::StopStep::GoesOn,
        StopStep::Ends => taktsim_stats::StopStep::Ends,
    }
}

/// What a station says of the unit that waits to come in there.
fn entry(station: ComponentId, waits: bool) -> Stated<'static> {
    let station = place(station);
    Stated::Entry { station, waits }
}

/// What a component's type declares by name.
#[derive(Debug, Clone, Copy)]
enum Declared {
    State,
    Outcome,
}

impl Places {
    /// The position of `name` among the states or outcomes that the type of the source's
    /// resource declares.
    fn declared(&self, kind: Declared, name: &str, source: Source) -> Result<u16, BridgeError> {
        let at = self.0.get(source.resource.index());
        let (kind, names) = match kind {
            Declared::State => ("state", at.map_or(&[][..], |at| at.states.as_slice())),
            Declared::Outcome => ("outcome", at.map_or(&[][..], |at| at.outcomes)),
        };
        let position = names.iter().position(|known| *known == name);
        position
            .map(|position| u16::try_from(position).unwrap_or(u16::MAX))
            .ok_or_else(|| BridgeError::UndeclaredState {
                kind,
                place: source.resource.index(),
                type_name: at.map_or_else(String::new, |at| at.type_name.clone()),
                name: name.to_owned(),
                time: source.time,
                declared: names.join(", "),
            })
    }

    /// The states the component at `index` can be in, in the order of its positions.
    pub(crate) fn states(&self, index: usize) -> &[&'static str] {
        self.0.get(index).map_or(&[], |place| &place.states)
    }

    /// The position of the state in which the component at `index` changes over.
    pub(crate) fn changeover(&self, index: usize) -> Option<usize> {
        let place = self.0.get(index)?;
        let name = place.roles.changeover?;
        place.states.iter().position(|known| *known == name)
    }

    /// The classes of `dimension` that can be at the component at `index`.
    pub(crate) fn classes_there(&self, index: usize, dimension: &str) -> &[u16] {
        self.3
            .as_ref()
            .filter(|there| there.dimension == dimension)
            .and_then(|there| there.places.get(index))
            .map_or(&[], |place| &place.present)
    }

    /// How many components there are.
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// The name of the class at `class` of the dimension `dimension`, as the model has it.
    pub(crate) fn class_name(&self, dimension: &str, class: u16) -> Option<&str> {
        let (_, names) = self.2.iter().find(|(name, _)| *name == dimension)?;
        names.get(usize::from(class)).map(String::as_str)
    }
}

/// One pass over the records of a run.
#[derive(Debug)]
pub(crate) struct Bridge<'a> {
    places: &'a Places,
    reading: Reading,
    fold: KpiFold,
    /// One fold per calendar, over the windows of its shifts.
    shift_folds: Vec<KpiFold>,
    /// What becomes of the orders, over the whole run.
    groups: GroupFold,
    names: BTreeMap<(u16, u16), String>,
}

impl<'a> Bridge<'a> {
    /// A pass whose KPI window starts at `window.start`, sampling the system WIP if
    /// the window asks for it (ADR-0026 §3).
    pub(crate) fn new(places: &'a Places, window: Window) -> Result<Self, BridgeError> {
        let specs = places.specs();
        let reading = Reading::new(places);
        let leveled = places
            .3
            .as_ref()
            .and_then(|there| {
                reading
                    .dimensions
                    .iter()
                    .position(|d| *d == there.dimension)
            })
            .and_then(|position| u16::try_from(position).ok());
        let new = || {
            let fold = KpiFold::new(&specs, window.start);
            match leveled {
                Some(dimension) => fold.by_class(dimension),
                None => fold,
            }
        };
        let mut fold = new();
        if let Some(interval) = window.sample {
            fold = fold.sample_wip(interval)?;
        }
        let shift_folds = places
            .shift_windows(window.start)
            .iter()
            .enumerate()
            .map(|(calendar, shifts)| {
                let windows: Vec<(SimTime, SimTime)> =
                    shifts.iter().map(|(_, window)| *window).collect();
                let followers: Vec<u32> = (0..places.len())
                    .filter(|index| places.follows(*index, calendar))
                    .filter_map(|index| u32::try_from(index).ok())
                    .collect();
                Ok(new().with_windows(&windows)?.with_ends_of(&followers))
            })
            .collect::<Result<_, StatsError>>()?;
        Ok(Self {
            places,
            reading,
            fold,
            shift_folds,
            groups: GroupFold::new(places.4.len()),
            names: BTreeMap::new(),
        })
    }

    /// Folds one record.
    pub(crate) fn push<D: Domain>(
        &mut self,
        record: &TraceRecord<'_, D::Message>,
    ) -> Result<(), BridgeError> {
        let Self {
            places,
            reading,
            fold,
            shift_folds,
            groups,
            names,
        } = self;
        reading.record::<D>(places, record, &mut |stated| {
            match stated {
                Stated::Fact(fact) => {
                    fold.push(fact)?;
                    for fold in shift_folds.iter_mut() {
                        fold.push(fact)?;
                    }
                    if !places.4.is_empty() {
                        groups.push(&fact);
                    }
                }
                Stated::ClassName {
                    dimension,
                    class,
                    name,
                } => {
                    names.insert((dimension, class), name.to_owned());
                }
                Stated::Grouped { item, group } => groups.join(item, group)?,
                // The KPIs count the end of a cycle; the shift folds have the shifts'
                // windows from the model.
                Stated::Started { .. }
                | Stated::TaktStarted { .. }
                | Stated::Entry { .. }
                | Stated::Person { .. }
                | Stated::Piece { .. }
                | Stated::Wants { .. }
                | Stated::Shift { .. } => {}
            }
            Ok(())
        })
    }

    /// What the run's records say, over the window from its start to `end`.
    pub(crate) fn finish(self, end: SimTime) -> Result<KpiFacts, BridgeError> {
        let shifts = self
            .shift_folds
            .into_iter()
            .map(|fold| Ok(fold.finish(end)?.windows().to_vec()))
            .collect::<Result<_, StatsError>>()?;
        Ok(KpiFacts {
            report: self.fold.finish(end)?,
            dimensions: self.reading.dimensions,
            names: self.names,
            there: self.places.3.clone(),
            shifts,
            groups_removed: self.groups.removed(),
            groups: self
                .places
                .4
                .iter()
                .cloned()
                .zip(self.groups.finish())
                .collect(),
        })
    }
}

/// The report of a run, with the names its classes go by.
#[derive(Debug, Clone)]
pub(crate) struct KpiFacts {
    pub(crate) report: KpiReport,
    dimensions: Vec<&'static str>,
    names: BTreeMap<(u16, u16), String>,
    /// Which classes of the dimension with levels of its own can be where.
    there: Option<ClassesAt>,
    /// Per calendar, the report of each shift window, in the order of
    /// [`Places::shift_windows`].
    pub(crate) shifts: Vec<Vec<KpiReport>>,
    /// The orders, and what became of each; empty over a shift, which has none of its
    /// own (ADR-0056 §5).
    pub(crate) groups: Vec<(ItemGroup, GroupKpis)>,
    /// Units of any order that were scrapped, each once.
    pub(crate) groups_removed: u64,
}

/// One class: its dimension's name, its own name, and what `place` delivered of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClassRow {
    pub(crate) dimension: &'static str,
    pub(crate) name: String,
    pub(crate) delivered: u64,
}

impl KpiFacts {
    /// The same facts over one shift's window: its report, and the run's names.
    pub(crate) fn over(&self, report: &KpiReport) -> Self {
        Self {
            report: report.clone(),
            dimensions: self.dimensions.clone(),
            names: self.names.clone(),
            there: self.there.clone(),
            shifts: Vec::new(),
            groups: Vec::new(),
            groups_removed: 0,
        }
    }

    /// Whether an item of `class` can be at the place at `index`: in a dimension that
    /// does not say, every class can.
    fn can_be_at(&self, index: usize, dimension: &str, class: u16) -> bool {
        self.there
            .as_ref()
            .filter(|there| there.dimension == dimension)
            .and_then(|there| there.places.get(index))
            .is_none_or(|place| place.present.contains(&class))
    }

    /// The name of `class` in `dimension`: as named, or its number.
    pub(crate) fn class_name(&self, dimension: u16, class: u16) -> String {
        self.names
            .get(&(dimension, class))
            .cloned()
            .unwrap_or_else(|| class.to_string())
    }

    /// The classes, with their names, of the dimension with levels of its own that can be
    /// at the place at `index` and those consumed there, or for `None` anywhere; sorted by
    /// name. Empty where a model has no such dimension.
    fn classes_there(
        &self,
        index: Option<usize>,
        which: fn(&PlaceClasses) -> &[u16],
    ) -> Vec<(&'static str, String, u16)> {
        let Some(there) = &self.there else {
            return Vec::new();
        };
        let dimension = self.dimensions.iter().position(|d| *d == there.dimension);
        let dimension = dimension
            .and_then(|d| u16::try_from(d).ok())
            .unwrap_or(u16::MAX);
        let places = match index {
            Some(index) => there
                .places
                .get(index)
                .map_or(&[][..], std::slice::from_ref),
            None => &there.places,
        };
        let classes: BTreeSet<u16> = places
            .iter()
            .flat_map(|p| which(p).iter().copied())
            .collect();
        let mut rows: Vec<_> = classes
            .into_iter()
            .map(|class| (there.dimension, self.class_name(dimension, class), class))
            .collect();
        rows.sort_by(|a, b| a.1.cmp(&b.1));
        rows
    }

    /// The mean level of each class at a place that consumes some, or in the system,
    /// where two or more can be (ADR-0054 §7).
    pub(crate) fn level_rows(&self, index: Option<usize>) -> Vec<(&'static str, String, f64)> {
        // One that makes one thing of another: only there do units of several materials
        // stand side by side by design (ADR-0054 §7, ADR-0055 §6).
        let turns = |index| {
            let classes = |which: fn(&PlaceClasses) -> &[u16]| self.classes_there(index, which);
            !classes(|p| &p.consumed).is_empty() || !classes(|p| &p.given).is_empty()
        };
        if index.is_some_and(|index| !turns(Some(index))) {
            return Vec::new();
        }
        let classes = self.classes_there(index, |p| &p.present);
        if classes.len() < 2 {
            return Vec::new();
        }
        let report = &self.report;
        classes
            .into_iter()
            .filter_map(|(dimension, name, class)| {
                let mean = match index {
                    Some(index) => report.place(index)?.mean_level_of(report, class),
                    None => report.mean_wip_of(class),
                };
                Some((dimension, name, mean?))
            })
            .collect()
    }

    /// What the place at `index` consumed of each class it consumes.
    pub(crate) fn consumed_rows(&self, index: usize) -> Vec<(&'static str, String, u64)> {
        let counts = self.report.place(index).map(PlaceKpis::consumed_by_class);
        self.count_rows(index, |p| &p.consumed, counts)
    }

    /// What the place at `index` made of each class it gives (ADR-0055 §6).
    pub(crate) fn given_rows(&self, index: usize) -> Vec<(&'static str, String, u64)> {
        let counts = self.report.place(index).map(PlaceKpis::made_by_class);
        self.count_rows(index, |p| &p.given, counts)
    }

    fn count_rows(
        &self,
        index: usize,
        which: fn(&PlaceClasses) -> &[u16],
        counts: Option<&BTreeMap<u16, u64>>,
    ) -> Vec<(&'static str, String, u64)> {
        self.classes_there(Some(index), which)
            .into_iter()
            .map(|(dimension, name, class)| {
                let count = counts.and_then(|map| map.get(&class).copied());
                (dimension, name, count.unwrap_or(0))
            })
            .collect()
    }

    /// The class rows of the place at `index`: per dimension with two or more classes
    /// named or seen that can be there, sorted by dimension and name. A class named at the start and not
    /// delivered is a row with 0, so runs of one model have the same rows.
    pub(crate) fn class_rows(&self, index: usize) -> Vec<ClassRow> {
        let delivered = self
            .report
            .place(index)
            .map(taktsim_stats::PlaceKpis::delivered_by_class);
        let seen = delivered.iter().flat_map(|map| map.keys().copied());
        let classes: BTreeSet<(u16, u16)> = self.names.keys().copied().chain(seen).collect();
        let mut rows = Vec::new();
        for (position, dimension) in self.dimensions.iter().enumerate() {
            let position = u16::try_from(position).unwrap_or(u16::MAX);
            let of_this: Vec<(u16, u16)> = classes
                .iter()
                .copied()
                .filter(|(d, class)| *d == position && self.can_be_at(index, dimension, *class))
                .collect();
            if of_this.len() >= 2 {
                rows.extend(of_this.into_iter().map(|key| {
                    ClassRow {
                        dimension,
                        name: self
                            .names
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(|| key.1.to_string()),
                        delivered: delivered
                            .and_then(|map| map.get(&key).copied())
                            .unwrap_or(0),
                    }
                }));
            }
        }
        rows.sort_by(|a, b| (a.dimension, &a.name).cmp(&(b.dimension, &b.name)));
        rows
    }
}
