//! The `recorded` of a model (ADR-0077 §1): whether the stations it names can stop and have
//! the kinds it names, and what they play.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use taktsim_model::{
    Component as Entry, Document, Findings, LoadErrorKind, Recorded, RecordedStop, suggest,
};
use taktsim_units::SimTime;

use super::{can_stop, has_mtbf, stop_kinds};
use crate::stops::{Listed, ListedStop, StopKind, StopKinds};

/// The names of the kinds of `station`'s `stops`, in their order.
fn kinds(station: &Entry) -> Vec<&str> {
    let kinds = stop_kinds(station).into_iter().flat_map(StopKinds::iter);
    kinds.map(StopKind::name).collect()
}

/// The component `id`.
fn component<'d>(document: &'d Document, id: &str) -> Option<&'d Entry> {
    document.components().iter().find(|c| c.id() == id)
}

/// Checks each entry against its station. Two entries for one kind are the model's to refuse.
pub(super) fn check(document: &Document, findings: &mut Findings) {
    for entry in document.recorded() {
        // An id that no component has is reported as such.
        let Some(station) = component(document, entry.at().id()) else {
            continue;
        };
        if !can_stop(station) {
            let mut components = document.components().iter();
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`{}`, a {}", station.id(), station.type_name()),
                allowed: "the id of a station: a Machine, an Assembly, an Inspection or a Split"
                    .to_owned(),
                example: components
                    .find(|c| can_stop(c))
                    .map_or("weld", |c| c.id())
                    .to_owned(),
            };
            findings.error(entry.at().place(), entry.at().path(), kind);
            continue;
        }
        let names = kinds(station);
        let Some(stop) = entry.stop().filter(|stop| !names.contains(stop)) else {
            continue;
        };
        if names.is_empty() {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`{stop}` of `{}`, which has no `stops`", station.id()),
                allowed: "no `stop`: its stops have no kinds here; or the kind among the \
                          station's `stops`"
                    .to_owned(),
                example: format!("{{at: {}, times: []}}", station.id()),
            };
            // The example is the entry without the key, so the path is the entry's.
            findings.error(entry.place(), entry.path(), kind);
            continue;
        }
        let (place, path) = entry.value("stop");
        let kind = LoadErrorKind::UnknownValue {
            what: "stop",
            found: stop.to_owned(),
            suggestion: suggest(stop, names.iter().copied()),
            allowed: names.iter().map(|name| (*name).to_owned()).collect(),
        };
        findings.error(&place, &path, kind);
    }
}

/// The time in a run of `document` at which `stop` begins; `None` outside it.
fn time_in_the_run(document: &Document, stop: &RecordedStop) -> Option<SimTime> {
    let start = document.experiment().start()?.instant();
    let after = i128::from(stop.from().as_unix_nanos()) - i128::from(start.as_unix_nanos());
    let after = u64::try_from(after).ok()?;
    (after < document.experiment().horizon().as_nanos()).then(|| SimTime::from_nanos(after))
}

/// What each station that the section names plays.
pub(super) fn plan(document: &Document) -> BTreeMap<String, Arc<Listed>> {
    let mut plans: BTreeMap<String, Listed> = BTreeMap::new();
    for entry in document.recorded() {
        let Some(station) = component(document, entry.at().id()) else {
            continue;
        };
        let names = kinds(station);
        let place = |stop: &str| names.iter().position(|name| *name == stop);
        let kind = entry.stop().and_then(place);
        let kind = kind.and_then(|place| u16::try_from(place).ok());
        let plan = plans.entry(station.id().to_owned()).or_default();
        if let (true, Some(kind)) = (entry.is_drawn(), kind) {
            plan.drawn.insert(kind);
        }
        plan.stops.extend(entry.times().iter().filter_map(|stop| {
            Some(ListedStop {
                at: time_in_the_run(document, stop)?,
                lasts: stop.lasts(),
                kind,
            })
        }));
    }
    plans
        .into_iter()
        .map(|(id, mut plan)| {
            // Stable: of two that begin together, the one written first goes first.
            plan.stops.sort_by_key(|stop| stop.at);
            (id, Arc::new(plan))
        })
        .collect()
}

/// A station that `recorded` names, and the kinds of its stops that it neither draws nor
/// lists, as they have no entry: it has none of them in this run (ADR-0077 §1).
///
/// ```
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\n\
///      experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}\n\
///      components:\n\
///      - {id: source, type: Source}\n\
///      - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {cycles: 50}, duration: 6min}, {stop: tool, every: {cycles: 90}, duration: 2min}]}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, cut, sink]]\n\
///      recorded: [{at: cut, stop: jam, times: []}]\n",
///     Format::Yaml,
/// )?;
/// let missing = taktsim_components::stops_not_drawn(model.document());
/// assert_eq!((missing[0].0.at().id(), &missing[0].1[..]), ("cut", &["tool"][..]));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn stops_not_drawn(document: &Document) -> Vec<(&Recorded, Vec<&str>)> {
    let mut seen = BTreeSet::new();
    let entries = document.recorded().iter();
    let first = entries.filter(|entry| seen.insert(entry.at().id()));
    first
        .filter_map(|first| {
            let id = first.at().id();
            let named = |kind: &&str| {
                let mut entries = document.recorded().iter();
                entries.any(|entry| entry.at().id() == id && entry.stop() == Some(*kind))
            };
            let mut kinds = kinds(component(document, id)?);
            kinds.retain(|kind| !named(kind));
            (!kinds.is_empty()).then_some((first, kinds))
        })
        .collect()
}

/// Whether `document` lists stops and none of them is in its run: they change nothing but
/// that their stations have none (ADR-0077 §1).
///
/// ```
/// fn is_of_another_day(document: &taktsim_model::Document) -> bool {
///     taktsim_components::recorded_outside_the_run(document)
/// }
/// ```
#[must_use]
pub fn recorded_outside_the_run(document: &Document) -> bool {
    let mut stops = document
        .recorded()
        .iter()
        .flat_map(Recorded::times)
        .peekable();
    stops.peek().is_some() && stops.all(|stop| time_in_the_run(document, stop).is_none())
}

/// Whether `recorded` names the component `id`, so that it has the figures of its stops
/// whatever it draws.
pub(crate) fn names(document: &Document, id: &str) -> bool {
    document
        .recorded()
        .iter()
        .any(|entry| entry.at().id() == id)
}

/// The stations of `document`, which `recorded` can name.
///
/// ```
/// fn ids(document: &taktsim_model::Document) -> Vec<&str> {
///     let stations = taktsim_components::stations(document).into_iter();
///     stations.map(taktsim_model::Component::id).collect()
/// }
/// ```
#[must_use]
pub fn stations(document: &Document) -> Vec<&Entry> {
    let components = document.components().iter();
    components.filter(|component| can_stop(component)).collect()
}

/// The stations whose stops the runs of `document` draw, with the kinds of `stops` that they
/// draw; none for the stops of `mtbf`, which have no kind (ADR-0077 §2).
///
/// ```
/// fn draws_any(document: &taktsim_model::Document) -> bool {
///     !taktsim_components::stops_drawn(document).is_empty()
/// }
/// ```
#[must_use]
pub fn stops_drawn(document: &Document) -> Vec<(&Entry, Vec<&str>)> {
    let drawn = |station: &str, kind: &str| {
        let mut entries = document.recorded().iter();
        entries.any(|e| e.is_drawn() && e.at().id() == station && e.stop() == Some(kind))
    };
    stations(document)
        .into_iter()
        .filter_map(|station| {
            let named = names(document, station.id());
            let mut kinds = kinds(station);
            kinds.retain(|kind| !named || drawn(station.id(), kind));
            let fails = !named && has_mtbf(station);
            (fails || !kinds.is_empty()).then_some((station, kinds))
        })
        .collect()
}
