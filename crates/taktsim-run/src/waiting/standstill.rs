//! Whether a part of a line stands still for good because of equipment (ADR-0069 §5): every
//! station of it waits for another of it, and at least one for pieces that the units there
//! have. Nothing outside can end such a wait, so no result of the run would say anything.
//!
//! What it finds is always one. It does not find every one: where it cannot tell, such as
//! before a Line with a takt, it takes the wait for one that ends.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use taktsim_components::{Domain, Equipment, Registry};
use taktsim_core::TraceRecord;
use taktsim_model::Document;
use taktsim_trace::TraceReader;
use taktsim_units::{SimDuration, SimTime};

use super::{View, WaitReason};
use crate::diagnostic::{Diagnostic, Failure, FailureClass, component_path};
use crate::moment::{Changed, ComponentNow, Moment};
use crate::text::numbers::duration_places;

impl View<'_> {
    /// Those of `waiting` that nothing can set going again, if one of `unequipped`, those
    /// that wait for equipment, is among them; else none. `nothing_happens`: no event is
    /// left, so that is each that waits.
    fn stuck(
        self,
        nothing_happens: bool,
        waiting: &BTreeSet<usize>,
        unequipped: &BTreeSet<usize>,
    ) -> BTreeSet<usize> {
        if nothing_happens {
            return waiting.clone();
        }
        // Mostly each waits for a piece of somebody who goes on, and nothing else matters.
        if !unequipped
            .iter()
            .any(|index| self.waits_for_ever(*index, waiting))
        {
            return BTreeSet::new();
        }
        let mut stuck = waiting.clone();
        // What stands, less what waits for something that goes on, until all of it stays. One
        // that goes on sets going what is before or after it along the flow, so they are
        // looked at one way and then the other. Those that wait for equipment come first.
        let mut order: Vec<usize> = unequipped.iter().copied().collect();
        loop {
            order.retain(|index| self.waits_for_ever(*index, &stuck) || !stuck.remove(index));
            if !unequipped.iter().any(|index| stuck.contains(index)) {
                return BTreeSet::new();
            }
            let before = stuck.len();
            let forward: Vec<usize> = stuck.iter().copied().collect();
            for index in forward.iter().chain(forward.iter().rev()) {
                if stuck.contains(index) && !self.waits_for_ever(*index, &stuck) {
                    stuck.remove(index);
                }
            }
            if stuck.len() == before {
                return stuck;
            }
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
            // A Line that waits for a unit moves on with its takt when one can come in, which
            // is what its first station waits for.
            WaitReason::Advance => on
                .iter()
                .any(|line| stuck.contains(line) && self.reason(*line) != Some(WaitReason::Units)),
            // A station that only waits for the advance is not late.
            WaitReason::LateStation => on.iter().any(|station| {
                stuck.contains(station) && self.reason(*station) != Some(WaitReason::Advance)
            }),
            WaitReason::LineEmpty | WaitReason::LineChangeover => {
                on.iter().any(|other| stuck.contains(other))
            }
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
                if takes && (stores || self.moves_with_a_takt(*next))
                    || !stores && !stuck.contains(next)
                {
                    return false;
                }
                if stores && seen.insert(*next) {
                    from.push(*next);
                }
            }
        }
        true
    }

    /// Whether `index` is a station of a Line with a takt: it takes a unit only as that moves
    /// on.
    fn moves_with_a_takt(self, index: usize) -> bool {
        let line = self.link(index).and_then(|link| self.link(link.line?));
        line.is_some_and(|line| line.together)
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
        let Some(equipment) = self.components.get(kind) else {
            return false;
        };
        // The first piece that comes free again ends it, and mostly that is one of the first.
        let mut seen = BTreeSet::new();
        equipment.people().iter().all(|piece| {
            let unit = piece.unit.and_then(|unit| self.units.get(&unit));
            unit.is_some_and(|unit| {
                let at = unit.component().index();
                let stores = self.link(at).is_some_and(|link| link.capacity.is_some());
                !seen.insert(at) || stuck.contains(&at) || stores && self.never_has_room(at, stuck)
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
    seed: Option<u64>,
    /// Whether a component has noted anything in this instant.
    changed: bool,
    /// Those whose state changed since the last look.
    moved: BTreeSet<usize>,
    /// Those that waited then, and those of them that waited for equipment. Kept, so that the
    /// work of an instant grows with what happens in it and not with the size of the model.
    waiting: BTreeSet<usize>,
    unequipped: BTreeSet<usize>,
    found: Option<Failure>,
}

impl<D: Domain> Watch<D> {
    /// Of a run of `document`; `None` for a model in which no unit keeps equipment: what is
    /// used for one cycle is always given back.
    pub(crate) fn of(
        registry: &Registry<D>,
        document: &Document,
        seed: Option<u64>,
    ) -> Option<Self> {
        let components = document.components();
        let keeps = components
            .iter()
            .any(|component| D::equipment(component).iter().any(|need| need.stays));
        keeps.then(|| Self {
            moment: Moment::new(registry, document),
            ids: components.iter().map(|c| c.id().to_owned()).collect(),
            seed,
            changed: false,
            moved: BTreeSet::new(),
            waiting: BTreeSet::new(),
            unequipped: BTreeSet::new(),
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
        let moved = &mut self.moved;
        // A record that cannot follow is what the run's own fold says.
        let _ = self.moment.step(record, &mut |change| {
            if let Changed::State(component) = change {
                moved.extend(usize::try_from(component));
            }
        });
    }

    /// The failure of the run, if a part of the line stood still for good. `nothing_happens`:
    /// the run ended because no event was left.
    pub(crate) fn finish(mut self, nothing_happens: bool, document: &Document) -> Option<Failure> {
        self.changed |= nothing_happens;
        self.look(nothing_happens, document);
        self.found
    }

    fn look(&mut self, nothing_happens: bool, document: &Document) {
        if self.found.is_some() || !std::mem::take(&mut self.changed) {
            return;
        }
        let view = self.moment.view();
        // Whether one waits, and whether for equipment, is in its own state alone.
        for index in std::mem::take(&mut self.moved) {
            let reason = view.reason(index);
            keep(&mut self.waiting, index, reason.is_some());
            let lacks = reason == Some(WaitReason::Equipment);
            keep(&mut self.unequipped, index, lacks);
        }
        debug_assert!(
            (0..self.ids.len()).all(|index| {
                let reason = view.reason(index);
                self.waiting.contains(&index) == reason.is_some()
                    && self.unequipped.contains(&index) == (reason == Some(WaitReason::Equipment))
            }),
            "what is kept is what a look at every component finds"
        );
        if self.unequipped.is_empty() {
            return;
        }
        let stuck = view.stuck(nothing_happens, &self.waiting, &self.unequipped);
        let unequipped: Vec<usize> = stuck.intersection(&self.unequipped).copied().collect();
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
        // Of two kinds that a station lacks, one can be in use elsewhere and come back.
        let mut wanted: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for station in unequipped {
            let mut kinds = on(station);
            if kinds.iter().any(|kind| view.never_free(*kind, stuck)) {
                kinds.retain(|kind| view.never_free(*kind, stuck));
            }
            for kind in kinds {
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
        // A unit with a piece can come to its last place, such as a Buffer, after all of these
        // have begun to wait.
        let kinds = wanted.keys().filter_map(|kind| view.components.get(*kind));
        let arrivals = kinds
            .flat_map(ComponentNow::people)
            .filter_map(|piece| Some(view.units.get(&piece.unit?)?.arrived()));
        let since = stuck
            .iter()
            .filter_map(|index| Some(view.components.get(*index)?.state()?.since))
            .chain(arrivals)
            .max()
            .unwrap_or(SimTime::START);
        let seed = self
            .seed
            .map_or_else(String::new, |seed| format!(", with seed {seed}"));
        // Of each kind how many pieces there are, and a `--set` of more.
        let (mut found, mut example) = (Vec::new(), Vec::new());
        for kind in wanted.keys() {
            let pieces = view.components.get(*kind).map_or(0, |c| c.people().len());
            let id = self.ids.get(*kind).map_or("", String::as_str);
            found.push(format!("components.{id}.count={pieces}"));
            if let Some(more) = to_try(pieces) {
                example.push(format!("--set components.{id}.count={more}"));
            }
        }
        let from = SimDuration::from_nanos(since.as_nanos());
        let mut line = Diagnostic::error(
            "run.standstill",
            format!(
                "from {} on{seed}, the line stands still for good: {}",
                duration_places(from, 0),
                parts.join("; ")
            ),
        )
        .found(found.join(", "))
        .example_if((!example.is_empty()).then(|| example.join(" ")))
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

/// `index` is in `set` if it `belongs` there.
fn keep(set: &mut BTreeSet<usize>, index: usize, belongs: bool) {
    if belongs {
        set.insert(index);
    } else {
        set.remove(&index);
    }
}

/// A `count` to try in place of `pieces`: twice as many, or as many as there can be; `None`
/// if these are already so many.
fn to_try(pieces: usize) -> Option<usize> {
    let more = (2 * pieces).min(Equipment::MAX_COUNT.into());
    (more > pieces).then_some(more)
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
    seed: Option<u64>,
    nothing_happens: bool,
) -> Result<(), Failure> {
    let Some(mut watch) = Watch::of(registry, document, seed) else {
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

#[cfg(test)]
mod tests {
    use super::to_try;

    #[test]
    fn a_count_to_try_is_one_that_a_model_can_have() {
        let counts = [1, 5_000, 5_120, 10_000].map(to_try);
        assert_eq!(counts, [Some(2), Some(10_000), Some(10_000), None]);
    }
}
