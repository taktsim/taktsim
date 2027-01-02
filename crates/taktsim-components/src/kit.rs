//! The equipment a station needs, as the model says it, and how the station asks for it
//! (ADR-0069 §1 to §3). The pieces themselves are in `equipment`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use taktsim_core::{ComponentError, ComponentId, Context, ItemId};
use taktsim_model::{
    Component as Entry, ComponentRef, Decode, Decoder, Document, Fields, Findings, Json,
    LoadErrorKind, Node, Schemas, Segment,
};
use taktsim_units::Count;

use crate::assembly::{Assembly, AssemblyPlan, LinePlan};
use crate::equipment::Equipment;
use crate::equipment_message::EquipmentMessage;
use crate::flow::{FlowShared, Graph, kit_keys};
use crate::message::FlowMessage;
use crate::run::EquipmentNeed;
use crate::sink::Sink;
use crate::split::Split;

/// The id of an Equipment, with what its key means.
macro_rules! equipment_key {
    ($(#[$doc:meta])* $name:ident, $description:literal) => {
        $(#[$doc])*
        struct $name(ComponentRef);

        impl Decode for $name {
            const EXPECTED: &'static str = "the id of one Equipment, such as `pallets`";
            const EXAMPLE: &'static str = "pallets";

            fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
                if !matches!(node.value(), taktsim_model::Value::Str(_)) {
                    cx.wrong_type::<Self>(node);
                    return None;
                }
                ComponentRef::decode(node, cx).map(Self)
            }

            fn schema(schemas: &mut Schemas) -> Json {
                schemas
                    .of::<ComponentRef>()
                    .with("description", &$description)
            }
        }
    };
}

equipment_key!(
    /// The key `uses`.
    Uses,
    "An Equipment of which the station needs a piece for each cycle, such as a gripper: from \
     the start of the cycle, with loading and unloading, to its end. Until it has one it is \
     `unequipped`. A finished unit that waits for room keeps none. A station that also \
     `attaches` another starts once both are free at the same time, and while others use \
     either of them that can take very long. Needs a `capacity` of 1. Absent: none."
);
equipment_key!(
    /// The key `attaches`.
    Attaches,
    "An Equipment of which each unit gets a piece as its cycle starts here, such as a pallet, \
     and keeps it over the next stations until one `releases` it. Until there is one the \
     station is `unequipped`. A unit that still has one gets no second. At a station that also \
     `uses` another, see there how long it can wait. Needs a `capacity` of \
     1. Absent: none."
);
equipment_key!(
    /// The key `releases`.
    Releases,
    "The Equipment that a unit gives back as its cycle ends here, which a station before this \
     one `attaches`. A unit that is scrapped or taken apart gives back all it has without \
     this. Absent: none."
);

/// The keys of a station for the equipment it needs and gives back.
#[derive(Debug, Clone)]
pub(crate) struct KitKeys {
    uses: Option<ComponentRef>,
    attaches: Option<ComponentRef>,
    releases: Option<ComponentRef>,
}

impl KitKeys {
    pub(crate) fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let uses = fields.optional::<Uses>("uses");
        let attaches = fields.optional::<Attaches>("attaches");
        let releases = fields.optional::<Releases>("releases");
        Some(Self {
            uses: uses?.map(|key| key.0),
            attaches: attaches?.map(|key| key.0),
            releases: releases?.map(|key| key.0),
        })
    }

    /// Whether a cycle needs a piece before it can go on.
    pub(crate) const fn needs_any(&self) -> bool {
        self.uses.is_some() || self.attaches.is_some()
    }

    /// Refuses a `capacity` above one where a cycle needs a piece. Returns whether it fits.
    pub(crate) fn fits(&self, capacity: Option<Count>, fields: &mut Fields<'_, '_>) -> bool {
        let capacity = capacity.map_or(1, Count::get);
        if !self.needs_any() || capacity == 1 {
            return true;
        }
        let Some(node) = fields.entry("capacity").map(|entry| entry.value().clone()) else {
            return true;
        };
        fields
            .decoder()
            .within(Segment::Key("capacity".to_owned()), |cx| {
                cx.not_allowed(
                    &node,
                    format!("{capacity} parts at a station that `uses` or `attaches` equipment"),
                    "1 part, or no `capacity`: for several places, write as many stations; one \
                     that only `releases` may have more",
                    "1 part",
                );
            });
        false
    }

    /// What it names, by key.
    fn named(&self) -> impl Iterator<Item = (&'static str, &ComponentRef)> {
        [
            ("uses", &self.uses),
            ("attaches", &self.attaches),
            ("releases", &self.releases),
        ]
        .into_iter()
        .filter_map(|(key, id)| Some((key, id.as_ref()?)))
    }

    /// The Equipment it `uses` for a cycle alone.
    pub(crate) fn used(&self) -> Option<&str> {
        self.uses.as_ref().map(ComponentRef::id)
    }

    /// The Equipment that it `attaches` to each unit.
    pub(crate) fn attached(&self) -> Option<&str> {
        self.attaches.as_ref().map(ComponentRef::id)
    }

    /// The equipment it names.
    pub(crate) fn references(&self) -> impl Iterator<Item = &ComponentRef> {
        self.named().map(|(_, id)| id)
    }

    /// The kinds a cycle needs a piece of.
    pub(crate) fn needed(&self) -> Vec<EquipmentNeed> {
        [(&self.uses, false), (&self.attaches, true)]
            .into_iter()
            .filter_map(|(id, stays)| {
                Some(EquipmentNeed {
                    equipment: id.as_ref()?.id().to_owned(),
                    stays,
                })
            })
            .collect()
    }

    /// `station` with its keys.
    pub(crate) fn encode_into(&self, station: Json) -> Json {
        self.named()
            .fold(station, |station, (key, id)| station.with(key, id))
    }
}

/// Checks what the stations say of equipment: that it is equipment, that what a unit gets
/// it gives back before it leaves, and that no Assembly needs more pieces than there are.
pub(crate) fn check(
    document: &Document,
    graph: &Graph<'_>,
    assemblies: &BTreeMap<String, AssemblyPlan>,
    findings: &mut Findings,
) {
    let components: BTreeMap<&str, &Entry> =
        document.components().iter().map(|c| (c.id(), c)).collect();
    let example = document
        .components()
        .iter()
        .find(|c| c.params::<Equipment>().is_some())
        .map_or("pallets", Entry::id);
    let mut ok = true;
    for component in document.components() {
        let Some(keys) = kit_keys(component) else {
            continue;
        };
        let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
        for (key, id) in keys.named() {
            // An id that no component has is reported as such.
            let Some(entry) = components.get(id.id()) else {
                ok = false;
                continue;
            };
            let (found, allowed) = if entry.params::<Equipment>().is_none() {
                (
                    format!("`{}`, a {}", id.id(), entry.type_name()),
                    "the id of an Equipment, things that stations share".to_owned(),
                )
            } else if let Some(other) = seen.insert(id.id(), key) {
                (
                    format!("`{}` in `{other}` and `{key}`", id.id()),
                    "each Equipment in one key of a station: `uses` for a piece that it needs \
                     for its cycle alone"
                        .to_owned(),
                )
            } else {
                continue;
            };
            ok = false;
            let kind = LoadErrorKind::NotAllowed {
                found,
                allowed,
                example: example.to_owned(),
            };
            findings.error(id.place(), id.path(), kind);
        }
    }
    if ok {
        check_ways(document, graph, findings);
        check_assemblies(document, graph, assemblies, findings);
    }
}

/// Whether a unit that has a piece of `kind` gives it back at `component`.
fn gives_back(component: &Entry, kind: &str) -> bool {
    let releases = kit_keys(component).and_then(|keys| keys.releases.as_ref());
    // A Split's unit ends there.
    component.params::<Split>().is_some() || releases.is_some_and(|id| id.id() == kind)
}

/// Where a unit can be that got a piece of `kind` at `from`: from there on, up to the
/// stations where it gives it back, those included.
fn way_with<'a>(
    components: &BTreeMap<&str, &Entry>,
    graph: &Graph<'a>,
    (from, kind): (&'a str, &str),
) -> BTreeSet<&'a str> {
    graph.reached(from, |id| {
        components.get(id).is_some_and(|c| !gives_back(c, kind))
    })
}

/// Where the units of a model can have a piece of which Equipment, and how many
/// (ADR-0076 §3).
pub(crate) struct AttachedWays<'a> {
    /// By Equipment: where units can be that have a piece of it.
    ways: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// By Equipment and Assembly: where a unit made there can be that still has the pieces
    /// of its parts.
    made: BTreeMap<(&'a str, &'a str), BTreeSet<&'a str>>,
    /// The stations whose units leave with a piece of it.
    brings: BTreeSet<(&'a str, &'a str)>,
    assemblies: BTreeMap<String, AssemblyPlan>,
    /// The ids of materials and products, sorted.
    names: Vec<String>,
}

impl<'a> AttachedWays<'a> {
    /// Of `document`, whose Assemblies are built by `assemblies`; `graph` has the ways back of
    /// each `rework_to`.
    pub(crate) fn of(
        document: &'a Document,
        graph: &Graph<'a>,
        assemblies: BTreeMap<String, AssemblyPlan>,
        names: Vec<String>,
    ) -> Self {
        let components: BTreeMap<&str, &Entry> =
            document.components().iter().map(|c| (c.id(), c)).collect();
        let mut ways: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut brings = BTreeSet::new();
        for component in document.components() {
            let Some(kind) = kit_keys(component).and_then(KitKeys::attached) else {
                continue;
            };
            if component.params::<Split>().is_none() {
                let way = way_with(&components, graph, (component.id(), kind));
                ways.entry(kind).or_default().extend(way);
                brings.insert((kind, component.id()));
            }
        }
        let mut made = BTreeMap::new();
        for (kind, way) in &ways {
            for id in way {
                let Some(component) = components.get(id).filter(|c| !gives_back(c, kind)) else {
                    continue;
                };
                brings.insert((kind, id));
                if component.params::<Assembly>().is_some() {
                    made.insert((*kind, *id), way_with(&components, graph, (id, kind)));
                }
            }
        }
        Self {
            ways,
            made,
            brings,
            assemblies,
            names,
        }
    }

    /// How many pieces of `kind` a unit, in a model with materials one of `material`, has at
    /// `place`. Where it can have one, it has one.
    pub(crate) fn at(&self, kind: &str, place: &str, material: Option<&str>) -> u64 {
        if !self.ways.get(kind).is_some_and(|way| way.contains(place)) {
            return 0;
        }
        if let Some(plan) = self.assemblies.get(place) {
            let material = material.and_then(|m| crate::flow::material_id(&self.names, m));
            if material == Some(plan.product) {
                return self.in_a_unit(kind, plan);
            }
            let mut lines = plan.lines.iter();
            let line = lines.find(|line| Some(line.material) == material);
            return u64::from(line.is_some_and(|line| self.is_brought(kind, line)));
        }
        self.made
            .iter()
            .filter(|((of, _), way)| *of == kind && way.contains(place))
            .filter_map(|((_, assembly), _)| self.assemblies.get(*assembly))
            .map(|plan| self.in_a_unit(kind, plan))
            .fold(1, u64::max)
    }

    /// How many pieces the parts of one unit bring.
    fn in_a_unit(&self, kind: &str, plan: &AssemblyPlan) -> u64 {
        plan.lines
            .iter()
            .filter(|line| self.is_brought(kind, line))
            .map(|line| line.places)
            .fold(0, u64::saturating_add)
    }

    fn is_brought(&self, kind: &str, line: &LinePlan) -> bool {
        let mut suppliers = line.suppliers.iter();
        suppliers.any(|id| self.brings.contains(&(kind, id.as_str())))
    }
}

fn check_ways(document: &Document, graph: &Graph<'_>, findings: &mut Findings) {
    let components: BTreeMap<&str, &Entry> =
        document.components().iter().map(|c| (c.id(), c)).collect();
    let mut brought: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for component in document.components() {
        let Some(attaches) = kit_keys(component).and_then(|keys| keys.attaches.as_ref()) else {
            continue;
        };
        let kind = attaches.id();
        let way = if component.params::<Split>().is_some() {
            BTreeSet::new()
        } else {
            way_with(&components, graph, (component.id(), kind))
        };
        let sink = way.iter().find(|id| {
            components
                .get(**id)
                .is_some_and(|c| c.params::<Sink>().is_some())
        });
        if let Some(sink) = sink {
            let kind = LoadErrorKind::NotAllowed {
                found: format!(
                    "`{kind}` that a unit can take along to `{sink}`, so that they are lost one \
                     by one"
                ),
                allowed: format!(
                    "an Equipment that a station on every way from here to a Sink `releases`: \
                     add `releases: {kind}` at the last station that needs it"
                ),
                example: kind.to_owned(),
            };
            findings.error(attaches.place(), attaches.path(), kind);
        }
        brought.entry(kind).or_default().extend(way);
    }
    for component in document.components() {
        let Some(releases) = kit_keys(component).and_then(|keys| keys.releases.as_ref()) else {
            continue;
        };
        let kind = releases.id();
        if brought
            .get(kind)
            .is_some_and(|w| w.contains(component.id()))
        {
            continue;
        }
        let kind = LoadErrorKind::NotAllowed {
            found: format!("`{kind}`, which no unit that comes here has"),
            allowed: format!(
                "an Equipment that a station before this one `attaches`; for one that the \
                 station needs for its own cycle alone, write `uses: {kind}`"
            ),
            example: kind.to_owned(),
        };
        findings.error(releases.place(), releases.path(), kind);
    }
}

/// An Assembly whose parts each keep a piece until all of them are there needs at least as
/// many pieces: with fewer, it would wait for ever.
fn check_assemblies(
    document: &Document,
    graph: &Graph<'_>,
    assemblies: &BTreeMap<String, AssemblyPlan>,
    findings: &mut Findings,
) {
    let kinds = document
        .components()
        .iter()
        .filter_map(|c| Some((c.id(), c.params::<Equipment>()?.count())));
    for (kind, count) in kinds {
        let with = always_with(document, graph, kind);
        for (assembly, plan) in assemblies {
            let needs: u64 = plan
                .lines
                .iter()
                .filter(|line| line.suppliers.iter().all(|id| with.contains(id.as_str())))
                .map(|line| line.by_variant.values().copied().fold(line.qty, u64::min))
                .fold(0, u64::saturating_add);
            if needs <= u64::from(count) {
                continue;
            }
            // The first station that attaches it stands for all: the mistake is the count.
            let attaches = document.components().iter().find_map(|c| {
                let attaches = kit_keys(c)?.attaches.as_ref()?;
                (attaches.id() == kind).then_some(attaches)
            });
            if let Some(attaches) = attaches {
                let kind = LoadErrorKind::NotAllowed {
                    found: format!(
                        "`{kind}` with a `count` of {count}, for parts of which `{assembly}` \
                         needs {needs} at once"
                    ),
                    allowed: format!(
                        "an Equipment with a `count` of at least {needs}, or parts that release \
                         it before `{assembly}`: with fewer it would wait for ever"
                    ),
                    example: kind.to_owned(),
                };
                findings.error(attaches.place(), attaches.path(), kind);
            }
        }
    }
}

/// The components whose units all have a piece of `kind` as they leave.
fn always_with<'a>(document: &'a Document, graph: &Graph<'a>, kind: &str) -> BTreeSet<&'a str> {
    let components = document.components();
    let entered: BTreeSet<&str> = components
        .iter()
        .flat_map(|c| graph.targets(c.id()))
        .map(ComponentRef::id)
        .collect();
    let attach: BTreeSet<&str> = components
        .iter()
        .filter(|c| {
            let attaches = kit_keys(c).and_then(|keys| keys.attaches.as_ref());
            attaches.is_some_and(|id| id.id() == kind)
        })
        .map(Entry::id)
        .collect();
    let (mut with, mut without): (BTreeSet<&str>, Vec<&str>) = (BTreeSet::new(), Vec::new());
    for component in components {
        let id = component.id();
        if entered.contains(id) && !gives_back(component, kind) {
            with.insert(id);
        } else {
            without.push(id);
        }
    }
    // What holds of all, less what one of those before it does not bring.
    while let Some(id) = without.pop() {
        for target in graph.targets(id).map(ComponentRef::id) {
            if !attach.contains(target) && with.remove(target) {
                without.push(target);
            }
        }
    }
    with
}

/// A kind of equipment, as the one that gives it out knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KindPlan {
    pub(crate) id: String,
    pub(crate) count: u16,
}

/// What a station needs and gives back, each by its place in [`EquipmentPlan::kinds`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct StationKit {
    uses: Option<usize>,
    attaches: Option<usize>,
    pub(crate) releases: Option<usize>,
    /// Whether units can come here that have a piece already.
    comes_with: bool,
}

impl StationKit {
    /// The kinds it needs a piece of, at `station`: with the station for one that it uses
    /// for its cycle alone.
    pub(crate) fn needs(&self, station: ComponentId) -> [Option<(usize, Option<ComponentId>)>; 2] {
        [
            self.uses.map(|kind| (kind, Some(station))),
            self.attaches.map(|kind| (kind, None)),
        ]
    }
}

/// All equipment of a model, in its order, and what each station has to do with it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EquipmentPlan {
    pub(crate) kinds: Vec<KindPlan>,
    pub(crate) stations: BTreeMap<String, StationKit>,
}

impl EquipmentPlan {
    /// The plan of `document`; `None` for a model without equipment.
    pub(crate) fn of(document: &Document, graph: &Graph<'_>) -> Option<Arc<Self>> {
        let kinds: Vec<KindPlan> = document
            .components()
            .iter()
            .filter_map(|c| {
                Some(KindPlan {
                    id: c.id().to_owned(),
                    count: c.params::<Equipment>()?.count(),
                })
            })
            .collect();
        if kinds.is_empty() {
            return None;
        }
        let components: BTreeMap<&str, &Entry> =
            document.components().iter().map(|c| (c.id(), c)).collect();
        let position = |id: &Option<ComponentRef>| {
            let id = id.as_ref()?.id();
            kinds.iter().position(|kind| kind.id == id)
        };
        let mut stations: BTreeMap<String, StationKit> = BTreeMap::new();
        for component in document.components() {
            let Some(keys) = kit_keys(component) else {
                continue;
            };
            if keys.references().next().is_some() {
                let kit = stations.entry(component.id().to_owned()).or_default();
                kit.uses = position(&keys.uses);
                kit.attaches = position(&keys.attaches);
                kit.releases = position(&keys.releases);
            }
            if let Some(kind) = &keys.attaches {
                // Itself too: a unit it scraps has its piece already.
                let mut way = way_with(&components, graph, (component.id(), kind.id()));
                way.insert(component.id());
                for id in way {
                    if components.get(id).is_some_and(|c| kit_keys(c).is_some()) {
                        stations.entry(id.to_owned()).or_default().comes_with = true;
                    }
                }
            }
        }
        Some(Arc::new(Self { kinds, stations }))
    }
}

/// Where a station is with the equipment for the unit in its cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// It needs none, or has no cycle under way.
    Nothing,
    /// The cycle waits for it: asked for by this call, or not while the station stands.
    Waits { unit: ItemId, call: Option<u32> },
    /// It has what it needs.
    Has,
}

/// How a station asks for equipment and gives it back.
#[derive(Debug)]
pub(crate) struct Kit {
    /// The first Equipment, which gives out the pieces of all, by name and once started.
    first: (String, Option<ComponentId>),
    plan: StationKit,
    phase: Phase,
    /// Calls so far, which numbers the next one.
    calls: u32,
}

impl Kit {
    /// Of the station `id`; `None` if it has nothing to do with equipment.
    pub(crate) fn of(shared: &FlowShared, id: &str) -> Option<Box<Self>> {
        let plan = shared.equipment()?;
        Some(Box::new(Self {
            first: (plan.kinds.first()?.id.clone(), None),
            plan: *plan.stations.get(id)?,
            phase: Phase::Nothing,
            calls: 0,
        }))
    }

    /// Finds whom to ask.
    pub(crate) fn connect(&mut self, ctx: &Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.first.1 = Some(ctx.lookup(&self.first.0)?);
        Ok(())
    }

    /// The cycle of `unit` begins.
    pub(crate) fn begin(&mut self, unit: ItemId) {
        if self.plan.uses.is_some() || self.plan.attaches.is_some() {
            self.phase = Phase::Waits { unit, call: None };
        }
    }

    /// The cycle of a unit goes on that was under way when the run started: it has what it
    /// needs (ADR-0076 §3).
    pub(crate) const fn goes_on(&mut self) {
        if self.plan.uses.is_some() || self.plan.attaches.is_some() {
            self.phase = Phase::Has;
        }
    }

    /// Whether the cycle under way lacks a piece.
    pub(crate) const fn lacks(&self) -> bool {
        matches!(self.phase, Phase::Waits { .. })
    }

    /// Whether it has asked for the piece that the cycle lacks.
    pub(crate) const fn has_asked(&self) -> bool {
        matches!(self.phase, Phase::Waits { call: Some(_), .. })
    }

    /// Asks for what the cycle lacks while the station `works`; one that stands asks anew
    /// once it goes on (ADR-0069 §3).
    pub(crate) fn sync(
        &mut self,
        works: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match self.phase {
            Phase::Waits { unit, call: None } if works => {
                let number = self.calls;
                self.calls = self.calls.wrapping_add(1);
                self.phase = Phase::Waits {
                    unit,
                    call: Some(number),
                };
                self.tell(EquipmentMessage::Wanted { call: number, unit }, ctx)
            }
            Phase::Waits {
                unit,
                call: Some(call),
            } if !works => {
                self.phase = Phase::Waits { unit, call: None };
                self.tell(EquipmentMessage::NotWanted { call }, ctx)
            }
            Phase::Nothing | Phase::Waits { .. } | Phase::Has => Ok(()),
        }
    }

    /// Whether `message` is for a station: that it has all it asked for, which holds unless
    /// the call was over by then.
    pub(crate) fn hears(&mut self, message: &EquipmentMessage) -> bool {
        match message {
            EquipmentMessage::Given { call: number } => {
                if matches!(self.phase, Phase::Waits { call: Some(call), .. } if call == *number) {
                    self.phase = Phase::Has;
                }
                true
            }
            EquipmentMessage::Wanted { .. }
            | EquipmentMessage::HasAtStart { .. }
            | EquipmentMessage::NotWanted { .. }
            | EquipmentMessage::Due
            | EquipmentMessage::Goes { .. }
            | EquipmentMessage::WorkOver { .. }
            | EquipmentMessage::PartOf { .. }
            | EquipmentMessage::Move { .. }
            | EquipmentMessage::Comes { .. }
            | EquipmentMessage::ReturnOver { .. }
            | EquipmentMessage::Freed
            | EquipmentMessage::State(_) => false,
        }
    }

    /// The cycle of `unit` is over; it is `gone` if it was scrapped or taken apart.
    pub(crate) fn over(
        &mut self,
        unit: ItemId,
        gone: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.phase = Phase::Nothing;
        let StationKit {
            uses,
            attaches,
            releases,
            comes_with,
        } = self.plan;
        // A station that only attaches says that its call is over.
        if uses.is_some() || attaches.is_some() || releases.is_some() || gone && comes_with {
            return self.tell(EquipmentMessage::WorkOver { unit, gone }, ctx);
        }
        Ok(())
    }

    /// An Assembly makes `unit` of `parts`, which can have pieces.
    pub(crate) fn made_of(
        &self,
        parts: &[ItemId],
        unit: ItemId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if !self.plan.comes_with {
            return Ok(());
        }
        for part in parts {
            self.tell(EquipmentMessage::PartOf { part: *part, unit }, ctx)?;
        }
        Ok(())
    }

    fn tell(
        &self,
        message: EquipmentMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(first) = self.first.1 else {
            return Err(ComponentError::Unexpected {
                state: "equipment wanted before the station started",
                event: format!("{message:?}"),
            });
        };
        ctx.send(first, FlowMessage::Equipment(message))?;
        Ok(())
    }
}
