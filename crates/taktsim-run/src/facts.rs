//! The bridge from a domain's records to the neutral facts of the KPI fold (ADR-0025
//! §1). It matches `Record` and `Disposal` exhaustively, and a domain's messages answer
//! through `read_message`, so a new record or message cannot miscount.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_components::{
    CalendarShifts, Creation as ComponentCreation, Domain, MessageFact, Registry,
};
use taktsim_core::{ComponentId, Disposal};
use taktsim_model::Document;
use taktsim_stats::{Creation, Fact, KpiFold, KpiReport, PlaceSpec, StatsError};
use taktsim_trace::Record;
use taktsim_units::SimTime;

use crate::metrics::Window;

/// What the bridge knows about one component.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    type_name: String,
    states: &'static [&'static str],
    creation: Creation,
    outcomes: &'static [&'static str],
}

/// The components of a model, in document order: a record's ids are positions here;
/// and the shifts of its calendars, whose windows the KPIs are also folded over
/// (ADR-0037 §8).
#[derive(Debug, Clone)]
pub(crate) struct Places(Vec<Place>, Vec<CalendarShifts>);

impl Places {
    /// The components of `document`, with what their types declare.
    pub(crate) fn of<D: Domain>(registry: &Registry<D>, document: &Document) -> Self {
        let roles = registry.roles();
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
                })
                .collect(),
            D::calendars(document),
        )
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

    /// What the fold is told about them.
    pub(crate) fn specs(&self) -> Vec<PlaceSpec> {
        self.0
            .iter()
            .map(|place| PlaceSpec {
                states: u16::try_from(place.states.len()).unwrap_or(u16::MAX),
                creation: place.creation,
                outcomes: u16::try_from(place.outcomes.len()).unwrap_or(u16::MAX),
            })
            .collect()
    }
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

/// One pass over the records of a run.
#[derive(Debug)]
pub(crate) struct Bridge<'a> {
    places: &'a Places,
    fold: KpiFold,
    /// One fold per calendar, over the windows of its shifts.
    shift_folds: Vec<KpiFold>,
    dimensions: Vec<&'static str>,
    names: BTreeMap<(u16, u16), String>,
}

impl<'a> Bridge<'a> {
    /// A pass whose KPI window starts at `window.start`, sampling the system WIP if
    /// the window asks for it (ADR-0026 §3).
    pub(crate) fn new(places: &'a Places, window: Window) -> Result<Self, BridgeError> {
        let specs = places.specs();
        let mut fold = KpiFold::new(&specs, window.start);
        if let Some(interval) = window.sample {
            fold = fold.sample_wip(interval)?;
        }
        let shift_folds = places
            .shift_windows(window.start)
            .iter()
            .map(|shifts| {
                let windows: Vec<(SimTime, SimTime)> =
                    shifts.iter().map(|(_, window)| *window).collect();
                KpiFold::new(&specs, window.start).with_windows(&windows)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            places,
            fold,
            shift_folds,
            dimensions: Vec::new(),
            names: BTreeMap::new(),
        })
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

    /// Adds a fact to the run's fold and to each calendar's.
    fn fact(&mut self, fact: Fact) -> Result<(), BridgeError> {
        self.fold.push(fact)?;
        for fold in &mut self.shift_folds {
            fold.push(fact)?;
        }
        Ok(())
    }

    /// What a message states, about `resource` and the item it carries.
    fn message<D: Domain>(
        &mut self,
        message: &D::Message,
        time: SimTime,
        resource: ComponentId,
        item: Option<u64>,
    ) -> Result<(), BridgeError> {
        let mut result = Ok(());
        D::read_message(message, &mut |fact: MessageFact<'_>| {
            if result.is_ok() {
                result = self.message_fact(fact, time, resource, item);
            }
        });
        result
    }

    fn message_fact(
        &mut self,
        fact: MessageFact<'_>,
        time: SimTime,
        resource: ComponentId,
        item: Option<u64>,
    ) -> Result<(), BridgeError> {
        match fact {
            MessageFact::State { name, in_progress } => {
                let at = self.places.0.get(resource.index());
                let state = at.and_then(|at| at.states.iter().position(|known| *known == name));
                let Some(state) = state else {
                    return Err(BridgeError::UndeclaredState {
                        kind: "state",
                        place: resource.index(),
                        type_name: at.map_or_else(String::new, |at| at.type_name.clone()),
                        name: name.to_owned(),
                        time,
                        declared: at.map_or_else(String::new, |at| at.states.join(", ")),
                    });
                };
                self.fact(Fact::State {
                    time,
                    resource: place(resource),
                    state: u16::try_from(state).unwrap_or(u16::MAX),
                    in_progress,
                })?;
            }
            MessageFact::Class { dimension, value } => {
                let dimension = self.dimension(dimension);
                if let Some(item) = item {
                    self.fact(Fact::Class {
                        item,
                        dimension,
                        class: value,
                    })?;
                }
            }
            MessageFact::ClassName {
                dimension,
                value,
                name,
            } => {
                let dimension = self.dimension(dimension);
                self.names.insert((dimension, value), name.to_owned());
            }
            MessageFact::Outcome { name, item } => {
                let at = self.places.0.get(resource.index());
                let outcome = at.and_then(|at| at.outcomes.iter().position(|known| *known == name));
                let Some(outcome) = outcome else {
                    return Err(BridgeError::UndeclaredState {
                        kind: "outcome",
                        place: resource.index(),
                        type_name: at.map_or_else(String::new, |at| at.type_name.clone()),
                        name: name.to_owned(),
                        time,
                        declared: at.map_or_else(String::new, |at| at.outcomes.join(", ")),
                    });
                };
                self.fact(Fact::Outcome {
                    time,
                    item,
                    resource: place(resource),
                    outcome: u16::try_from(outcome).unwrap_or(u16::MAX),
                })?;
            }
        }
        Ok(())
    }

    /// Folds one record.
    pub(crate) fn push<D: Domain>(
        &mut self,
        record: &Record<D::Message>,
    ) -> Result<(), BridgeError> {
        match record {
            Record::Event {
                time,
                target,
                from,
                message,
                item,
                ..
            } => {
                let carried = item.map(taktsim_core::ItemId::as_u64);
                self.message::<D>(message, *time, *target, carried)?;
                if let Some(item) = carried
                    && from != target
                {
                    self.fact(Fact::Moved {
                        time: *time,
                        item,
                        from: place(*from),
                        to: place(*target),
                    })?;
                }
            }
            Record::ItemCreated { time, item, by } => self.fact(Fact::Created {
                time: *time,
                item: item.as_u64(),
                by: place(*by),
            })?,
            Record::ItemDisposed {
                time,
                item,
                by,
                how,
            } => {
                let (time, item, by) = (*time, item.as_u64(), place(*by));
                self.fact(match how {
                    Disposal::Delivered => Fact::Delivered { time, item, by },
                    Disposal::Scrapped | Disposal::Consumed => Fact::Removed { time, item, by },
                })?;
            }
            // A decision (ADR-0023 §9) is read like a note: the domain says what its
            // message states, which for Flow's route and dispatch decisions is
            // nothing, since a decision moves no unit, and for an inspection's its
            // outcome, with the item it names (ADR-0035 §8).
            Record::Note { time, by, message } | Record::Decision { time, by, message } => {
                self.message::<D>(message, *time, *by, None)?;
            }
        }
        Ok(())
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
            dimensions: self.dimensions,
            names: self.names,
            shifts,
        })
    }
}

/// The report of a run, with the names its classes go by.
#[derive(Debug, Clone)]
pub(crate) struct KpiFacts {
    pub(crate) report: KpiReport,
    dimensions: Vec<&'static str>,
    names: BTreeMap<(u16, u16), String>,
    /// Per calendar, the report of each shift window, in the order of
    /// [`Places::shift_windows`].
    pub(crate) shifts: Vec<Vec<KpiReport>>,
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
            shifts: Vec::new(),
        }
    }

    /// The class rows of the place at `index`: per dimension with two or more classes
    /// named or seen, sorted by dimension and name. A class named at the start and not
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
                .filter(|(d, _)| *d == position)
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
