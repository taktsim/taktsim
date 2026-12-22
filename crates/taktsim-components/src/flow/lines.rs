//! What the loader checks of a Line, and where each of its stations stands in it
//! (ADR-0057 §2): units enter a Line at its first station, leave it at its last, and in
//! between only the other parts of an Assembly come in.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_model::{Component as Entry, ComponentRef, Document, Edge, Findings, Place};

use super::{
    Graph, StationFacts, gate_returns, leaving_edges, loops, materials, not_allowed, parent,
};
use crate::assembly::Assembly;
use crate::line::{Line, PacePlan};
use crate::machine::Machine;

type Facts<'a> = BTreeMap<&'a str, (&'a str, StationFacts)>;

/// One rule broken: what was found, and what is allowed.
type Fault = (String, String);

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

    /// Whether `id` can be a station of a Line at all.
    fn check_station(&self, id: &str) -> Option<Fault> {
        let entry = self.components.get(id)?;
        let machine = entry
            .params::<Machine>()
            .or_else(|| entry.params::<Assembly>().map(Assembly::machine));
        let Some(machine) = machine else {
            return Some((
                format!("`{id}`, of type `{}`", entry.type_name()),
                "stations of type Machine or Assembly: anything else stands before or behind \
                 the line"
                    .to_owned(),
            ));
        };
        if let Some(capacity) = machine.capacity().filter(|c| c.get() != 1) {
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
    fn faults(&self, stations: &[&str], taken: &BTreeMap<&str, &str>) -> Vec<Fault> {
        let mut faults = Vec::new();
        for id in stations {
            if let Some(line) = taken.get(id) {
                faults.push((
                    format!("`{id}`, a station of the Line `{line}`"),
                    "stations that are in no other Line".to_owned(),
                ));
            }
            faults.extend(self.check_station(id));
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
        if let Some(last) = stations.last()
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
            if self.faults(&run, taken).is_empty() {
                longest.clone_from(&run);
            } else if self.check_station(next.id()).is_some() {
                break;
            }
        }
        longest
    }

    /// Stations that could be a Line instead of `listed`: those of them that can, or
    /// others of the flow.
    fn instead(&self, listed: &[&str], taken: &BTreeMap<&str, &str>) -> Option<Vec<&'a str>> {
        let best = |of_listed: bool| {
            let admits = |id: &str| !of_listed || listed.contains(&id);
            self.components
                .keys()
                .filter(|id| admits(id))
                .map(|id| self.run_from(id, taken, admits))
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
    let flows = Flows::new(document, graph, facts);
    let mut taken: BTreeMap<&str, &str> = BTreeMap::new();
    for (entry, line) in lines(document) {
        let stations: Vec<&str> = line.stations().iter().map(ComponentRef::id).collect();
        if stations.iter().any(|id| !flows.components.contains_key(id)) {
            continue;
        }
        let faults = flows.faults(&stations, &taken);
        let instead = if faults.is_empty() {
            None
        } else {
            flows.instead(&stations, &taken)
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

/// Where each station of a Line stands in it.
pub(super) fn plans(document: &Document) -> BTreeMap<String, PacePlan> {
    let mut plans = BTreeMap::new();
    for (entry, line) in lines(document) {
        let stations = line.stations();
        for (position, station) in stations.iter().enumerate() {
            let at = |position: usize| stations.get(position).map(|s| s.id().to_owned());
            plans.insert(
                station.id().to_owned(),
                PacePlan {
                    line: entry.id().to_owned(),
                    previous: position.checked_sub(1).and_then(at),
                    next: at(position + 1),
                },
            );
        }
    }
    plans
}
