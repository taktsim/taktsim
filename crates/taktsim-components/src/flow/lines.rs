//! What the loader checks of a Line, and where each of its stations stands in it
//! (ADR-0057 §2, ADR-0058 §2): units enter a Line at its first station, leave it at its
//! last, and in between only the other parts of an Assembly come in.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_model::expr::ExprKind;
use taktsim_model::{
    Component as Entry, ComponentRef, Document, Edge, Encode, FieldPath, Findings, Json,
    Observable, Place, Segment,
};

use super::{
    Graph, StationFacts, gate_returns, leaving_edges, loops, materials, not_allowed, parent,
};
use crate::assembly::Assembly;
use crate::buffer::Buffer;
use crate::inspection::Inspection;
use crate::line::{Line, LinePlace, MemberKind};
use crate::machine::{Machine, Setup};
use crate::run::Kpi;

type Facts<'a> = BTreeMap<&'a str, (&'a str, StationFacts)>;

/// One rule broken: what was found, and what is allowed.
type Fault = (String, String);

/// What kind of station `entry` is in a Line; `None` for a type that is none.
fn kind_of(entry: &Entry) -> Option<MemberKind> {
    if machine_of(entry).is_some() {
        Some(MemberKind::Station)
    } else if entry.params::<Inspection>().is_some() {
        Some(MemberKind::Inspection)
    } else if entry.params::<Buffer>().is_some() {
        Some(MemberKind::Buffer)
    } else {
        None
    }
}

fn machine_of(entry: &Entry) -> Option<&Machine> {
    entry
        .params::<Machine>()
        .or_else(|| entry.params::<Assembly>().map(Assembly::machine))
}

/// What the rules read of a flow.
struct Flows<'a> {
    components: BTreeMap<&'a str, &'a Entry>,
    leaving: BTreeMap<&'a str, Vec<(&'a Edge, &'a ComponentRef)>>,
    /// The components with an edge to each.
    entering: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// Each way back of a loop: a split's as `(from, to)`, and each `rework_to`.
    returns: BTreeSet<(&'a str, &'a str)>,
    /// The material of the main part of each Assembly, if every variant takes one.
    mains: BTreeMap<&'a str, Main<'a>>,
    /// What comes over each edge to an Assembly.
    brought: BTreeMap<(&'a str, &'a str), Vec<&'a str>>,
}

/// The main part of an Assembly's product.
struct Main<'a> {
    material: &'a str,
    /// Every variant takes exactly one.
    is_one: bool,
}

impl<'a> Flows<'a> {
    fn new(document: &'a Document, graph: &Graph<'a>, facts: &'a Facts<'a>) -> Self {
        let mut entering: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for edge in document.flow() {
            for to in edge.to() {
                entering
                    .entry(to.id())
                    .or_default()
                    .extend(edge.from().iter().map(ComponentRef::id));
            }
        }
        let mut returns = gate_returns(document, &loops(document, graph, facts));
        returns.extend(
            facts
                .iter()
                .filter_map(|(from, (_, f))| Some((*from, f.rework_to.as_ref()?.id()))),
        );
        let mains = document
            .components()
            .iter()
            .filter_map(|c| {
                let product = c.params::<Assembly>()?.produces().id();
                let product = document.products().iter().find(|p| p.id() == product)?;
                let main = product.bom().first()?;
                let is_one = main.qty().get() == 1
                    && main.qty_by_variant().iter().all(|(_, qty)| qty.get() == 1);
                Some((
                    c.id(),
                    Main {
                        material: main.material().id(),
                        is_one,
                    },
                ))
            })
            .collect();
        Self {
            components: document.components().iter().map(|c| (c.id(), c)).collect(),
            leaving: leaving_edges(document),
            entering,
            returns,
            mains,
            brought: materials::brought_to_assemblies(document, facts),
        }
    }

    /// Whether `id` can be a station of a Line at all, with a takt if `is_paced`, its
    /// first if `is_first`.
    fn check_station(&self, id: &str, is_first: bool, is_paced: bool) -> Option<Fault> {
        let entry = self.components.get(id)?;
        let kind = kind_of(entry);
        let of_type = || format!("`{id}`, of type `{}`", entry.type_name());
        let inside = matches!(kind, Some(MemberKind::Inspection | MemberKind::Buffer));
        if is_paced && kind != Some(MemberKind::Station) {
            let mut allowed =
                "stations of type Machine or Assembly: anything else stands before or \
                               behind the line"
                    .to_owned();
            if inside && !is_first {
                allowed.push_str(
                    ", or in a Line with a `setup` and no `takt`, which may hold Buffers and \
                     Inspections",
                );
            }
            return Some((of_type(), allowed));
        }
        if kind.is_none() {
            return Some((
                of_type(),
                "stations of type Machine, Assembly, Buffer or Inspection".to_owned(),
            ));
        }
        if is_first && inside {
            return Some((
                format!(
                    "`{id}`, of type `{}`, as the first station",
                    entry.type_name()
                ),
                "a first station of type Machine or Assembly, where a new variant waits until \
                 the line has run empty"
                    .to_owned(),
            ));
        }
        let machine = machine_of(entry);
        if is_paced
            && let Some(capacity) = machine.and_then(Machine::capacity).filter(|c| c.get() != 1)
        {
            return Some((
                format!("`{id}`, with `capacity: {capacity}`"),
                format!(
                    "stations with room for one unit, since each place of a line is a station of \
                     its own: leave `capacity` out at `{id}`"
                ),
            ));
        }
        if let Some(main) = self.mains.get(id).filter(|main| !main.is_one) {
            return Some((
                format!(
                    "the Assembly `{id}`, which takes more than one `{}` for a unit",
                    main.material
                ),
                "Assemblies whose main part, the first of the `bom`, has `qty: 1 parts` for every \
                 variant: it is the unit of the line"
                    .to_owned(),
            ));
        }
        None
    }

    /// Whether the units of `before` go to `next` and nowhere else.
    fn check_step(&self, before: &str, next: &str) -> Option<Fault> {
        let edges = self.leaving.get(before).map_or(&[][..], Vec::as_slice);
        let alone = match edges {
            [(edge, _)] => edge.when().is_none() && matches!(edge.to(), [to] if to.id() == next),
            _ => false,
        };
        (!alone).then(|| {
            let goes = edges
                .iter()
                .any(|(edge, _)| edge.to().iter().any(|to| to.id() == next));
            let found = if goes {
                format!("`{before}` before `{next}`, though its units can go elsewhere too")
            } else {
                format!("`{before}` before `{next}`, to which it has no edge")
            };
            (
                found,
                "stations in the order of the flow, each but the last with one edge, to the next, \
                 without a condition"
                    .to_owned(),
            )
        })
    }

    /// Whether every unit of the line that `station` gets comes from `before`.
    fn check_entrance(&self, before: &str, station: &str) -> Option<Fault> {
        let main = self.mains.get(station);
        let allowed = || {
            "units that enter the line at its first station only: a later one gets them from the \
             station before it and, if it is an Assembly, the other parts of its `bom`"
                .to_owned()
        };
        if let Some((from, _)) = self
            .returns
            .iter()
            .find(|(from, to)| *to == station && *from != before)
        {
            return Some((
                format!("`{station}`, to which `{from}` sends units back"),
                "units that come back to a line at its first station only".to_owned(),
            ));
        }
        // The station before comes first: if it brings the wrong part, that is the cause.
        let entering = self.entering.get(station).into_iter().flatten();
        let (line, others): (Vec<&str>, Vec<&str>) = entering.partition(|from| **from == before);
        for from in line.into_iter().chain(others) {
            let brings_main = main.is_some_and(|main| {
                self.brought
                    .get(&(from, station))
                    .is_some_and(|materials| materials.contains(&main.material))
            });
            if from == before {
                if let Some(main) = main
                    && !brings_main
                {
                    return Some((
                        format!(
                            "`{station}`, to which `{before}` does not bring the main part, `{}`",
                            main.material
                        ),
                        "Assemblies that get the main part, the first of the `bom`, from the \
                         station before them: it is the unit of the line"
                            .to_owned(),
                    ));
                }
            } else if main.is_none() || brings_main {
                return Some((
                    format!("`{station}`, which gets units from `{from}` too"),
                    allowed(),
                ));
            }
        }
        None
    }

    /// Every rule `stations` break, those in `taken` being of another Line.
    fn faults(
        &self,
        stations: &[&str],
        taken: &BTreeMap<&str, &str>,
        is_paced: bool,
    ) -> Vec<Fault> {
        let mut faults = Vec::new();
        for (position, id) in stations.iter().enumerate() {
            if let Some(line) = taken.get(id) {
                faults.push((
                    format!("`{id}`, a station of the Line `{line}`"),
                    "stations that are in no other Line".to_owned(),
                ));
            }
            faults.extend(self.check_station(id, position == 0, is_paced));
        }
        for pair in stations.windows(2) {
            if let [before, station] = pair {
                faults.extend(self.check_step(before, station));
                // Without an edge between them, whatever enters is not the fault.
                if self
                    .entering
                    .get(station)
                    .is_some_and(|from| from.contains(before))
                {
                    faults.extend(self.check_entrance(before, station));
                }
            }
        }
        // Without a takt a unit sent back only has to go to the first station or past the
        // line, which holds for every station.
        if is_paced
            && let Some(last) = stations.last()
            && let Some((_, to)) = self.returns.iter().find(|(from, _)| from == last)
        {
            faults.push((
                format!("`{last}` as the last station, which sends units back to `{to}`"),
                "a last station whose units all go on: test them at an Inspection behind the \
                 line, which sends them back"
                    .to_owned(),
            ));
        }
        faults
    }

    /// The longest run of stations from `first` along the flow that could be a Line, of
    /// those that `admits`.
    fn run_from(
        &self,
        first: &'a str,
        taken: &BTreeMap<&str, &str>,
        is_paced: bool,
        admits: impl Fn(&str) -> bool,
    ) -> Vec<&'a str> {
        let mut longest = Vec::new();
        let mut run = vec![first];
        while let Some(last) = run.last()
            && let Some([(edge, _)]) = self.leaving.get(last).map(Vec::as_slice)
            && let [next] = edge.to()
            && !run.contains(&next.id())
            && admits(next.id())
        {
            run.push(next.id());
            // Only a longer line may stand: its last station may send units back.
            if self.faults(&run, taken, is_paced).is_empty() {
                longest.clone_from(&run);
            } else if self.check_station(next.id(), false, is_paced).is_some() {
                break;
            }
        }
        longest
    }

    /// Stations that could be a Line instead of `listed`: those of them that can, or
    /// others of the flow.
    fn instead(
        &self,
        listed: &[&str],
        taken: &BTreeMap<&str, &str>,
        is_paced: bool,
    ) -> Option<Vec<&'a str>> {
        let best = |of_listed: bool| {
            let admits = |id: &str| !of_listed || listed.contains(&id);
            self.components
                .keys()
                .filter(|id| admits(id))
                .map(|id| self.run_from(id, taken, is_paced, admits))
                .filter(|run| run.len() > 1)
                .max_by_key(Vec::len)
        };
        best(true).or_else(|| best(false))
    }
}

/// Every Line of `document`, with its parameters.
fn lines(document: &Document) -> impl Iterator<Item = (&Entry, &Line)> {
    document
        .components()
        .iter()
        .filter_map(|c| c.params::<Line>().map(|line| (c, line)))
}

/// The `setup` of the Line `line` is the time of every station, so none has its own
/// (ADR-0058 §1).
fn check_own_setup(line: &str, station: &Entry, findings: &mut Findings) {
    if machine_of(station).and_then(Machine::setup).is_none() {
        return;
    }
    let keys = station
        .params::<Machine>()
        .map(Encode::encode)
        .or_else(|| station.params::<Assembly>().map(Encode::encode));
    let mut without = Json::object([]);
    for (key, value) in keys.iter().filter_map(Json::as_object).flatten() {
        if key != "setup" {
            without = without.with(key, value);
        }
    }
    let without = without
        .with("id", &station.id().to_owned())
        .with("type", &station.type_name().to_owned());
    not_allowed(
        findings,
        (station.place(), station.path()),
        format!(
            "a `setup` at `{}`, a station of the Line `{line}`, which has one",
            station.id()
        ),
        "one `setup` for the whole line, at the Line: its stations change over together, all in \
         the same time",
        &without.to_string(),
    );
}

/// The key `line` lacks for `kpi` to say anything of it.
pub(super) fn needs_key(line: &Line, kpi: Kpi) -> Option<&'static str> {
    match kpi {
        Kpi::HeldUpShare => (!line.is_paced()).then_some("takt"),
        Kpi::ChangeoverShare | Kpi::Changeovers => line.setup().is_none().then_some("setup"),
        Kpi::Deliveries
        | Kpi::Occupancy
        | Kpi::StateShares
        | Kpi::InProgress
        | Kpi::Transit
        | Kpi::AwaitingRelease
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Oee
        | Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupCompletion
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => None,
    }
}

/// The observables that say nothing of a Line without a key, with what computes them.
const OBSERVABLES: [(&str, Kpi); 3] = [
    ("setup_share", Kpi::ChangeoverShare),
    ("setups", Kpi::Changeovers),
    ("stop_share", Kpi::HeldUpShare),
];

/// An observable of a Line needs the key it is about (ADR-0058 §5).
fn check_observables(document: &Document, findings: &mut Findings) {
    let lacks = |observable: &Observable| {
        let ExprKind::Call(call) = observable.expr().clone().into_kind() else {
            return None;
        };
        let name = call.name.value.as_str();
        let (_, kpi) = OBSERVABLES.into_iter().find(|(known, _)| *known == name)?;
        let [id] = &call.args[..] else {
            return None;
        };
        let (_, line) = lines(document).find(|(entry, _)| entry.id() == id.value.as_str())?;
        Some((id.value.as_str().to_owned(), needs_key(line, kpi)?))
    };
    let key = |key: &str| Segment::Key(key.to_owned());
    let observed = document.observe().iter().enumerate().map(|(i, o)| {
        let path = FieldPath::default().child(key("observe"));
        (o, path.child(Segment::Index(i)))
    });
    let precise = document.experiment().precision().iter().map(|p| {
        let path = FieldPath::default().child(key("experiment"));
        let path = path.child(key("precision"));
        (p.observable(), path.child(key(p.observable().text())))
    });
    for (observable, path) in observed.chain(precise) {
        if let Some((id, missing)) = lacks(observable) {
            not_allowed(
                findings,
                (observable.place(), &path),
                format!("`{}` of a Line without a `{missing}`", observable.text()),
                &format!(
                    "`stop_share` of a Line with a `takt`, `setup_share` and `setups` of one with a \
                     `setup`: give the Line a `{missing}`, or leave this out"
                ),
                &format!("state_shares({id})"),
            );
        }
    }
}

/// Checks each Line against the flow (ADR-0057 §2). An unknown id is the loader's error.
pub(super) fn check(
    document: &Document,
    graph: &Graph<'_>,
    facts: &Facts<'_>,
    findings: &mut Findings,
) {
    if lines(document).next().is_none() {
        return;
    }
    check_observables(document, findings);
    let flows = Flows::new(document, graph, facts);
    let mut taken: BTreeMap<&str, &str> = BTreeMap::new();
    for (entry, line) in lines(document) {
        let stations: Vec<&str> = line.stations().iter().map(ComponentRef::id).collect();
        if stations.iter().any(|id| !flows.components.contains_key(id)) {
            continue;
        }
        let is_paced = line.is_paced();
        if line.setup().is_some() {
            for station in stations.iter().filter_map(|id| flows.components.get(id)) {
                check_own_setup(entry.id(), station, findings);
            }
        }
        let faults = flows.faults(&stations, &taken, is_paced);
        let instead = if faults.is_empty() {
            None
        } else {
            flows.instead(&stations, &taken, is_paced)
        };
        let file = entry.place().file().map(str::to_owned);
        let list = Place::new(file, line.stations_start());
        for (found, allowed) in faults {
            match (&instead, line.stations().first()) {
                (Some(run), Some(first)) => not_allowed(
                    findings,
                    (&list, &parent(first.path())),
                    found,
                    &allowed,
                    &format!("[{}]", run.join(", ")),
                ),
                (Some(_) | None, _) => not_allowed(
                    findings,
                    (entry.place(), entry.path()),
                    found,
                    &format!(
                        "{allowed}. No two stations of this model can be a Line as it stands: \
                         leave `{}` out, or change the flow first",
                        entry.id()
                    ),
                    &line.entry(entry.id(), &["trim", "doors"]),
                ),
            }
        }
        for station in stations {
            taken.entry(station).or_insert(entry.id());
        }
    }
}

/// The first station of each Line that changes over together, with the line's `setup`.
pub(super) fn first_stations(document: &Document) -> impl Iterator<Item = (&str, &Setup)> {
    lines(document).filter_map(|(_, line)| Some((line.stations().first()?.id(), line.setup()?)))
}

/// Where each station of a Line stands in it.
pub(super) fn plans(document: &Document) -> BTreeMap<String, LinePlace> {
    let kinds: BTreeMap<&str, MemberKind> = document
        .components()
        .iter()
        .filter_map(|c| Some((c.id(), kind_of(c)?)))
        .collect();
    let mut plans = BTreeMap::new();
    for (entry, line) in lines(document) {
        let stations = line.stations();
        for (position, station) in stations.iter().enumerate() {
            let at = |position: usize| stations.get(position).map(|s| s.id().to_owned());
            plans.insert(
                station.id().to_owned(),
                LinePlace {
                    line: entry.id().to_owned(),
                    kind: kinds
                        .get(station.id())
                        .copied()
                        .unwrap_or(MemberKind::Station),
                    previous: position.checked_sub(1).and_then(at),
                    next: at(position + 1),
                    is_paced: line.is_paced(),
                    is_joint: line.setup().is_some(),
                    setup: line.setup().filter(|_| position == 0).cloned(),
                },
            );
        }
    }
    plans
}
