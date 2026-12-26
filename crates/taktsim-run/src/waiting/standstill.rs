//! Whether a part of a line stands still for good because of equipment (ADR-0069 §5): every
//! station of it waits for another of it, and at least one for pieces that the units there
//! have. Nothing outside can end such a wait, so no result of the run would say anything.
//!
//! What it finds is always one. It does not find every one: where it cannot tell, such as
//! where a condition on an edge reads the state of another place, it takes the wait for one
//! that ends.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use taktsim_components::{Domain, Registry};
use taktsim_core::TraceRecord;
use taktsim_model::Document;
use taktsim_trace::TraceReader;
use taktsim_units::SimTime;

use super::{View, WaitReason};
use crate::diagnostic::{Diagnostic, Failure, FailureClass, component_path};
use crate::moment::Moment;

impl View<'_> {
    /// The components that wait and that nothing can set going again. `nothing_happens`: no
    /// event is left, so that is each that waits.
    fn stuck(self, nothing_happens: bool) -> BTreeSet<usize> {
        let mut stuck: BTreeSet<usize> = (0..self.components.len())
            .filter(|index| self.reason(*index).is_some())
            .collect();
        if nothing_happens {
            return stuck;
        }
        // What stands, less what waits for something that goes on, until all of it stays.
        loop {
            let ends = |index: &usize| !self.waits_for_ever(*index, &stuck);
            match stuck.iter().copied().find(ends) {
                Some(index) => stuck.remove(&index),
                None => return stuck,
            };
        }
    }

    /// Whether what `index` waits for never comes if those in `stuck` never go on.
    fn waits_for_ever(self, index: usize, stuck: &BTreeSet<usize>) -> bool {
        let Some((reason, on)) = self.waits(index) else {
            return false;
        };
        match reason {
            WaitReason::Room => self
                .exit(index)
                .is_some_and(|exit| self.never_has_room(exit, stuck)),
            WaitReason::Units => self
                .entrance(index)
                .is_some_and(|entrance| self.never_brings(entrance, stuck)),
            WaitReason::Equipment => on.iter().any(|kind| self.never_free(*kind, stuck)),
            WaitReason::Advance
            | WaitReason::LateStation
            | WaitReason::LineEmpty
            | WaitReason::LineChangeover => on.iter().any(|other| stuck.contains(other)),
            // Whoever is busy elsewhere is done with it at some time: people are called only
            // to a task that has its equipment (ADR-0069 §3).
            WaitReason::People => false,
        }
    }

    /// Whether nothing after `start` takes a unit of it again.
    fn never_has_room(self, start: usize, stuck: &BTreeSet<usize>) -> bool {
        let mut seen = BTreeSet::from([start]);
        let mut from = vec![start];
        while let Some((at, link)) = from.pop().and_then(|at| Some((at, self.link(at)?))) {
            if link.after.is_empty() {
                return false;
            }
            for next in &link.after {
                let stores = self.link(*next).is_some_and(|link| link.capacity.is_some());
                let takes = self.takes(*next, at);
                if takes && (stores || link.by_state) || !stores && !stuck.contains(next) {
                    return false;
                }
                if stores && seen.insert(*next) {
                    from.push(*next);
                }
            }
        }
        true
    }

    /// Whether nothing brings the station at `start` what it needs next.
    fn never_brings(self, start: usize, stuck: &BTreeSet<usize>) -> bool {
        let missing = self.missing(start);
        let fits = |index: usize| {
            let mut units = self.units_of(index);
            units.any(|unit| missing.is_empty() || missing.iter().any(|need| self.is_a(unit, need)))
        };
        let mut seen = BTreeSet::from([start]);
        let mut from = vec![(start, true)];
        while let Some((at, is_empty)) = from.pop() {
            let Some(link) = self.link(at) else {
                return false;
            };
            let before = self.bring(at, &self.missing(at));
            if before.is_empty() && link.back.is_empty() {
                return false;
            }
            for next in before.iter().chain(&link.back) {
                let stores = self.link(*next).is_some_and(|link| link.capacity.is_some());
                if !stores && !stuck.contains(next) || stores && is_empty && fits(*next) {
                    return false;
                }
                if stores && seen.insert(*next) {
                    // Behind a full Buffer the units do not move on, whatever they are.
                    from.push((*next, is_empty && self.takes(*next, *next)));
                }
            }
        }
        true
    }

    /// Whether no piece of the equipment `kind` is free again: each is with a unit that does
    /// not go on.
    fn never_free(self, kind: usize, stuck: &BTreeSet<usize>) -> bool {
        self.holders(kind).is_some_and(|holders| {
            holders.keys().all(|at| {
                let stores = self.link(*at).is_some_and(|link| link.capacity.is_some());
                stuck.contains(at) || stores && self.never_has_room(*at, stuck)
            })
        })
    }

    /// Where the units are that have the pieces of `kind`, and how many each place has; `None`
    /// if one is with no unit.
    fn holders(self, kind: usize) -> Option<BTreeMap<usize, usize>> {
        let mut holders = BTreeMap::new();
        for piece in self.components.get(kind)?.people() {
            let at = self.units.get(&piece.unit?)?.component();
            *holders.entry(at.index()).or_default() += 1;
        }
        Some(holders)
    }
}

/// Follows a run of a model whose units keep equipment, and finds the first moment at which a
/// part of the line stands still for good.
pub(crate) struct Watch<D: Domain> {
    moment: Moment<D>,
    ids: Vec<String>,
    /// Whether a component has changed its state in this instant.
    changed: bool,
    found: Option<Failure>,
}

impl<D: Domain> Watch<D> {
    /// Of a run of `document`; `None` for a model in which no unit keeps equipment: what is
    /// used for one cycle is always given back.
    pub(crate) fn of(registry: &Registry<D>, document: &Document) -> Option<Self> {
        let components = document.components();
        let keeps = components
            .iter()
            .any(|component| D::equipment(component).iter().any(|need| need.stays));
        keeps.then(|| Self {
            moment: Moment::new(registry, document),
            ids: components.iter().map(|c| c.id().to_owned()).collect(),
            changed: false,
            found: None,
        })
    }

    /// Goes on by one record.
    pub(crate) fn push(&mut self, record: &TraceRecord<'_, D::Message>, document: &Document) {
        if self.found.is_some() {
            return;
        }
        if time(record) > self.moment.time() {
            self.look(false, document);
        }
        self.changed |= matches!(record, TraceRecord::Note { .. });
        // A record that cannot follow is what the run's own fold says.
        let _ = self.moment.push(record);
    }

    /// The failure of the run, if a part of the line stood still for good. `nothing_happens`:
    /// the run ended because no event was left.
    pub(crate) fn finish(mut self, nothing_happens: bool, document: &Document) -> Option<Failure> {
        self.changed |= nothing_happens;
        self.look(nothing_happens, document);
        self.found
    }

    fn look(&mut self, nothing_happens: bool, document: &Document) {
        let view = self.moment.view();
        let waits = |index: &usize| view.reason(*index) == Some(WaitReason::Equipment);
        if self.found.is_some()
            || !std::mem::take(&mut self.changed)
            || !(0..self.ids.len()).any(|index| waits(&index))
        {
            return;
        }
        let stuck = view.stuck(nothing_happens);
        let unequipped: Vec<usize> = stuck.iter().copied().filter(waits).collect();
        if !unequipped.is_empty() {
            self.found = Some(self.says(&stuck, &unequipped, document));
        }
    }

    /// Who waits for which equipment, who has it, and what those wait for.
    fn says(&self, stuck: &BTreeSet<usize>, unequipped: &[usize], document: &Document) -> Failure {
        let view = self.moment.view();
        let name = |index: &usize| {
            let id = self.ids.get(*index).map_or("", String::as_str);
            format!("`{id}`")
        };
        let on = |index: &usize| view.waits(*index).map_or_else(Vec::new, |(_, on)| on);
        let mut wanted: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for station in unequipped {
            for kind in on(station) {
                wanted.entry(kind).or_default().push(*station);
            }
        }
        let mut parts = Vec::new();
        let mut holding = BTreeSet::new();
        for (kind, stations) in &wanted {
            let Some(holders) = view.holders(*kind) else {
                continue;
            };
            let count: usize = holders.values().sum();
            let places = holders
                .iter()
                .map(|(at, pieces)| format!("{pieces} at {}", name(at)));
            parts.push(format!(
                "{} {} for {}, and the units that have {} go on no more: {}",
                list(stations.iter().map(name)),
                if stations.len() == 1 { "waits" } else { "wait" },
                name(kind),
                if count == 1 { "it" } else { "them" },
                list(places)
            ));
            holding.extend(holders.into_keys());
        }
        for at in holding.iter().filter(|at| !unequipped.contains(at)) {
            let what = match view.waits(*at).map(|(reason, _)| reason) {
                Some(WaitReason::Units) => "a unit or part",
                Some(WaitReason::Room) => "room",
                Some(
                    WaitReason::Advance
                    | WaitReason::LateStation
                    | WaitReason::LineEmpty
                    | WaitReason::LineChangeover,
                ) => "its Line",
                Some(WaitReason::People | WaitReason::Equipment) | None => continue,
            };
            let others = on(at);
            let from = if others.is_empty() {
                String::new()
            } else {
                format!(", on {}", list(others.iter().map(name)))
            };
            parts.push(format!("{} waits for {what}{from}", name(at)));
        }
        let since = stuck
            .iter()
            .filter_map(|index| Some(view.components.get(*index)?.state()?.since))
            .max()
            .unwrap_or(SimTime::START);
        let mut line = Diagnostic::error(
            "run.standstill",
            format!(
                "from {since} on the line stands still for good: {}",
                parts.join("; ")
            ),
        )
        .allowed(
            "more pieces, or units that give them back before they wait for one another: a \
             `count` above the places from where they get one to where they `releases` it is \
             always enough",
        )
        .at_time(since);
        line.path = unequipped
            .first()
            .and_then(|index| component_path(document, self.ids.get(*index)?));
        line.items_alive = u64::try_from(view.units.len()).ok();
        Failure::one(FailureClass::RunFailed, line)
    }
}

/// `a`, `a and b`, or `a, b and c`.
fn list(entries: impl Iterator<Item = String>) -> String {
    let mut entries: Vec<String> = entries.collect();
    match (entries.pop(), entries.is_empty()) {
        (None, _) => String::new(),
        (Some(last), true) => last,
        (Some(last), false) => format!("{} and {last}", entries.join(", ")),
    }
}

const fn time<M>(record: &TraceRecord<'_, M>) -> SimTime {
    match record {
        TraceRecord::Event { time, .. }
        | TraceRecord::ItemCreated { time, .. }
        | TraceRecord::ItemDisposed { time, .. }
        | TraceRecord::Note { time, .. }
        | TraceRecord::Decision { time, .. } => *time,
    }
}

/// Looks for a standstill in the stored trace at `path`, of a run that ended with
/// `nothing_happens` if no event was left.
pub(crate) fn check<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    path: &Path,
    nothing_happens: bool,
) -> Result<(), Failure> {
    let Some(mut watch) = Watch::of(registry, document) else {
        return Ok(());
    };
    let file = File::open(path).map_err(|e| crate::io_failure("store.read", path, &e))?;
    let unreadable = |e: &taktsim_trace::ReadError| crate::unreadable_trace(path, e);
    let mut reader =
        TraceReader::<_, D::Message>::new(BufReader::new(file)).map_err(|e| unreadable(&e))?;
    while let Some(record) = reader.next_record().map_err(|e| unreadable(&e))? {
        watch.push(&record.as_trace(), document);
        if watch.found.is_some() {
            break;
        }
    }
    watch.finish(nothing_happens, document).map_or(Ok(()), Err)
}
