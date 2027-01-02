//! `Flow`: the domain of production lines, and what it checks across a
//! document (ADR-0022 §3, §5; ADR-0023 §1, §8, §13).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use taktsim_core::{ComponentId, ItemId};
use taktsim_model::expr::{Arity, Condition, Dimension, EnvError, Signature, Type, TypeEnv};
use taktsim_model::{
    CatalogError, ChoiceRule, Component as Entry, ComponentRef, DispatchRule, Document, Edge,
    Encode, FieldPath, Findings, Json, LoadErrorKind, Location, Place, RoutingWords, Segment,
    model_schema,
};
use taktsim_units::SimDuration;

use crate::assembly::{Assembly, AssemblyPlan};
use crate::buffer::Buffer;
use crate::by_hand::ByHand;
use crate::calendar::ShiftCalendar;
use crate::dispatch::TakerPlan;
use crate::equipment::Equipment;
use crate::equipment_message::{EquipmentMessage, PieceStateNote};
use crate::fill::{FillPlan, Stated};
use crate::inspection::Inspection;
use crate::kit::{self, AttachedWays, EquipmentPlan, KitKeys};
use crate::line::{Line, LinePlace};
use crate::machine::{Machine, Setup};
use crate::message::{
    CalendarStateNote, FlowMessage, ItemAttrs, MaterialId, PersonStateNote, StationTask, VariantId,
};
use crate::operator::Operator;
use crate::params::MAX_UNITS;
use crate::people::{self, By, PeoplePlan};
use crate::quality::{QualityState, SHARE_TOLERANCE};
use crate::route::{Pick, RouteEdge, RouteTable, StatusRule, TargetPlan};
use crate::run::{
    BuildError, ClassesAt, Domain, EquipmentNeed, FitValue, Improvement, Kpi, MessageFact, Need,
    OwnStop, Ports, Registry, TaskOfPeople,
};
use crate::sink::Sink;
use crate::source::Source;
use crate::split::{Split, SplitPlan};
use crate::stops::{Listed, NO_KIND, NO_KIND_NAME, StopKinds};

pub use self::orders::sources_without_orders;
pub(crate) use self::orders::{Plan, plans};
pub use self::recorded::{recorded_outside_the_run, stations, stops_drawn, stops_not_drawn};

mod fill;
mod fixes;
mod lines;
mod materials;
mod observed;
mod orders;
mod recorded;

pub(crate) use fill::stated_attrs;
pub(crate) use materials::material_id;

/// `Roles` of this domain.
type Roles = crate::run::Roles<StationFacts>;

/// The variant of a Source that declares none.
const DEFAULT_VARIANT: &str = "default";

/// The most variant names in a model: a `VariantId` is a `u16`.
const MAX_VARIANTS: usize = 65_535;

/// The most edges leaving one component, and the most targets of one edge, so a
/// route record stays far below the largest record (ADR-0023 §1, §9).
const MAX_ROUTES: usize = 1024;

/// The dimension of a variant, in `throughput` rows such as `{variant: basic}`.
const VARIANT: &str = "variant";

/// The dimension of a material, in rows such as `{material: bolt}` (ADR-0054 §7).
const MATERIAL: &str = "material";

/// The domain of production lines: Source, Machine, Assembly, Buffer, Sink and what
/// follows them.
///
/// ```
/// use taktsim_components::{Domain, Flow, FlowMessage};
/// use taktsim_trace::TraceMessage;
///
/// assert_eq!(<<Flow as Domain>::Message as TraceMessage>::FORMAT, FlowMessage::FORMAT);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Flow;

/// What a target says it does for an upstream's rule (ADR-0023 §13).
///
/// ```
/// assert_eq!(taktsim_components::StatusFact::default(), taktsim_components::StatusFact::None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusFact {
    /// It says nothing, so an upstream cannot use a status rule on it.
    #[default]
    None,
    /// It always has room and an empty queue, and sends nothing: a Sink.
    AlwaysRoom,
    /// It sends `Status` to its subscribers at the end of any event that changed it.
    Reports,
}

/// The mean time of a unit by variant: `default` for a variant not listed
/// (ADR-0023 §6).
///
/// ```
/// use taktsim_components::MeanTimes;
///
/// let times = MeanTimes { default: "45s".parse()?, by_variant: Default::default() };
/// assert_eq!(times.of("premium").to_string(), "45s");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeanTimes {
    /// For a variant not listed.
    pub default: SimDuration,
    /// By variant name.
    pub by_variant: BTreeMap<String, SimDuration>,
}

impl MeanTimes {
    /// The mean time of `variant`.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use taktsim_components::MeanTimes;
    ///
    /// let times = MeanTimes {
    ///     default: "45s".parse()?,
    ///     by_variant: BTreeMap::from([("premium".to_owned(), "60s".parse()?)]),
    /// };
    /// assert_eq!(times.of("premium").to_string(), "1min");
    /// assert_eq!(times.of("basic").to_string(), "45s");
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub fn of(&self, variant: &str) -> SimDuration {
        self.by_variant
            .get(variant)
            .copied()
            .unwrap_or(self.default)
    }
}

/// The ideal time of a unit by variant, ISO 22400's planned run time per item
/// (ADR-0039 §3): what a key states, or else the variant's mean time, and which of
/// them a key states.
///
/// ```
/// use std::collections::BTreeSet;
/// use taktsim_components::{IdealTime, MeanTimes};
///
/// let ideal = IdealTime {
///     times: MeanTimes { default: "45s".parse()?, by_variant: Default::default() },
///     default_stated: false,
///     stated: BTreeSet::new(),
/// };
/// assert!(!ideal.stated_for("basic"));
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdealTime {
    /// The time of each variant.
    pub times: MeanTimes,
    /// Whether a key states the time of a variant that `stated` does not list.
    pub default_stated: bool,
    /// The variants whose own time a key states.
    pub stated: BTreeSet<String>,
}

impl IdealTime {
    /// Whether a key states the ideal time of `variant`, rather than its mean.
    ///
    /// ```
    /// use std::collections::BTreeSet;
    /// use taktsim_components::{IdealTime, MeanTimes};
    ///
    /// let ideal = IdealTime {
    ///     times: MeanTimes { default: "45s".parse()?, by_variant: Default::default() },
    ///     default_stated: false,
    ///     stated: BTreeSet::from(["premium".to_owned()]),
    /// };
    /// assert!(ideal.stated_for("premium"));
    /// assert!(!ideal.stated_for("basic"));
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub fn stated_for(&self, variant: &str) -> bool {
        self.default_stated || self.stated.contains(variant)
    }
}

/// The mean time of a change of variant (ADR-0023 §6). The default states that no
/// change takes time, which is a fact about a machine with no `setup`.
///
/// ```
/// use taktsim_components::SetupMeans;
///
/// assert_eq!(SetupMeans::default().of("a", "b"), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SetupMeans {
    /// For a change the matrix does not list.
    pub per_variant: Option<SimDuration>,
    /// By `(from, to)`; `0s` for a listed change that costs nothing.
    pub matrix: BTreeMap<(String, String), SimDuration>,
}

impl SetupMeans {
    /// The mean time of the change from `from` to `to`; `None` if it takes no
    /// changeover.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use taktsim_components::SetupMeans;
    /// use taktsim_units::SimDuration;
    ///
    /// let setup = SetupMeans {
    ///     per_variant: Some("4min".parse()?),
    ///     matrix: BTreeMap::from([(("a".to_owned(), "b".to_owned()), SimDuration::ZERO)]),
    /// };
    /// assert_eq!(setup.of("a", "b"), Some(SimDuration::ZERO));
    /// assert_eq!(setup.of("b", "a").map(|d| d.to_string()).as_deref(), Some("4min"));
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub fn of(&self, from: &str, to: &str) -> Option<SimDuration> {
        self.matrix
            .get(&(from.to_owned(), to.to_owned()))
            .copied()
            .or(self.per_variant)
    }
}

/// What a component states for the rules of a flow (ADR-0023 §13). A rule on a type
/// lacking a fact it needs is an error at load, naming the type, the fact and the
/// rule, so a new station states its facts and never silently gets a default.
///
/// ```
/// use taktsim_components::{StationFacts, StatusFact};
///
/// let facts = StationFacts::default();
/// assert!(!facts.routes && !facts.work && !facts.takes_rule && !facts.takes_returns);
/// assert_eq!(facts.status, StatusFact::None);
/// assert_eq!(facts.places, None);
/// assert!(facts.rework_to.is_none() && !facts.sets_quality);
/// ```
// Four yes-or-no facts among others, each stated by itself: the names are the point.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StationFacts {
    /// It uses the route table for parts leaving. Needed for a leaving `when`,
    /// `split`, or any `choose` but `first_free`.
    pub routes: bool,
    /// What it says as a target. A target of `preferred` or `shortest_queue` needs
    /// more than [`StatusFact::None`].
    pub status: StatusFact,
    /// It keeps `worked` and `running`. Needed by a target of `lowest_utilization`.
    pub work: bool,
    /// How many places it has, however derived. Needed by a target of
    /// `lowest_utilization`, and by every component of a loop whose return lane has a
    /// bound (ADR-0053 §3).
    pub places: Option<u64>,
    /// It picks among described offers. Needed for any `control.dispatch`.
    pub takes_rule: bool,
    /// The mean time of a unit by variant. Needed for `shortest_processing_time`.
    pub mean_time: Option<MeanTimes>,
    /// The mean time of a change of variant. Needed for `minimum_setup`.
    pub setup: Option<SetupMeans>,
    /// It has a return lane. Needed wherever a way back goes (ADR-0053 §1).
    pub takes_returns: bool,
    /// Where it sends a part back to for rework: a way back, which never waits
    /// (ADR-0053 §1).
    pub rework_to: Option<ComponentRef>,
    /// It sets a part's quality state, so a condition may read `quality` and
    /// `reworks` (ADR-0035 §2).
    pub sets_quality: bool,
    /// It has stops of its own: `mtbf`, or `stops`. Needed for `shifts[i].repairs`
    /// (ADR-0037 §5, ADR-0067 §4).
    pub stops: bool,
    /// One of them counts calendar time. Needed for `shifts[i].failures`.
    pub counts_calendar_time: bool,
}

/// What every builder of a flow model reads: the sorted variant names, which
/// stations are `idle` rather than `starved` when empty, and, all built from what the
/// components state, how parts leave each component that is not on a plain edge, the
/// rule of each station that has one, who hears from each target and the bound on each
/// return lane.
///
/// ```
/// use taktsim_components::{Domain, Flow, FlowShared};
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source, variants: {b: 50%, a: 50%}}\n\
///      - {id: cut, type: Machine, cycle_time: 1min}\n\
///      - {id: weld, type: Machine, cycle_time: 1min}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, cut, weld, sink]]\n",
///     Format::Yaml,
/// )?;
/// let shared: FlowShared = Flow::prepare(model.document(), registry.roles())?;
/// assert_eq!(shared.variants(), ["a", "b"]);
/// assert!(shared.is_idle_when_empty("cut"));
/// assert!(!shared.is_idle_when_empty("weld"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct FlowShared {
    variants: Arc<Vec<String>>,
    idle: BTreeSet<String>,
    /// How parts leave, for each component whose edges are not plain.
    routes: BTreeMap<String, Arc<RouteTable>>,
    /// The declared rule of each station that has one.
    takers: BTreeMap<String, Arc<TakerPlan>>,
    /// Who hears from each target, in the order `flow` names them.
    subscribers: BTreeMap<String, Vec<String>>,
    /// Each station a way back goes to, with the bound on its return lane: C, or none
    /// (ADR-0053 §3).
    returns: BTreeMap<String, Option<u64>>,
    /// Each calendar's stretches and followers (ADR-0037 §6).
    calendars: BTreeMap<String, crate::calendar::Plan>,
    /// What each component on a calendar does when working time ends (ADR-0037 §5).
    follows: BTreeMap<String, crate::shifts::Follow>,
    /// From when how many people of a group are missing (ADR-0074).
    absences: BTreeMap<String, crate::dated::Absences>,
    /// What each Source's parts are, in a model with materials.
    sources: BTreeMap<String, (MaterialId, String)>,
    /// What each Assembly is built from.
    assemblies: BTreeMap<String, AssemblyPlan>,
    /// What each Split takes and gives (ADR-0055 §2).
    splits: BTreeMap<String, SplitPlan>,
    /// What each Source with `releases: orders` releases (ADR-0056 §2).
    releases: BTreeMap<String, Plan>,
    /// Where each station of a Line stands in it (ADR-0057).
    members: BTreeMap<String, LinePlace>,
    /// The groups of people and what each station needs them for, in a model with some
    /// (ADR-0068).
    people: Option<Arc<PeoplePlan>>,
    /// The equipment and what each station has to do with it, in a model with some
    /// (ADR-0069).
    equipment: Option<Arc<EquipmentPlan>>,
    /// What is where when the run starts (ADR-0076).
    fill: FillPlan,
    /// What the stations that `recorded` names play (ADR-0077).
    recorded: BTreeMap<String, Arc<Listed>>,
}

impl FlowShared {
    /// The model's variant names, sorted: a [`VariantId`] is a position here.
    ///
    /// ```
    /// assert!(taktsim_components::FlowShared::default().variants().is_empty());
    /// ```
    #[must_use]
    pub fn variants(&self) -> &[String] {
        self.variants.as_slice()
    }

    /// Whether the station `id` is `idle` when it waits for a part: a Source
    /// reaches it through non-stations only. Otherwise it is `starved`.
    ///
    /// ```
    /// assert!(!taktsim_components::FlowShared::default().is_idle_when_empty("cut"));
    /// ```
    #[must_use]
    pub fn is_idle_when_empty(&self, id: &str) -> bool {
        self.idle.contains(id)
    }

    /// How parts leave `id`; `None` for a plain edge.
    pub(crate) fn route_table(&self, id: &str) -> Option<Arc<RouteTable>> {
        self.routes.get(id).cloned()
    }

    /// The declared rule of the station `id`.
    pub(crate) fn taker(&self, id: &str) -> Option<Arc<TakerPlan>> {
        self.takers.get(id).cloned()
    }

    /// Who hears from the target `id`.
    pub(crate) fn subscribers(&self, id: &str) -> &[String] {
        self.subscribers.get(id).map_or(&[], Vec::as_slice)
    }

    /// The bound on the return lane of `id`: 0 where no way back goes, `None` for a
    /// lane without one.
    pub(crate) fn return_bound(&self, id: &str) -> Option<u64> {
        self.returns.get(id).copied().unwrap_or(Some(0))
    }

    /// The plan of the calendar `id`.
    pub(crate) fn calendar(&self, id: &str) -> Option<&crate::calendar::Plan> {
        self.calendars.get(id)
    }

    /// What `id` does when working time ends, if it follows a calendar.
    pub(crate) fn follow(&self, id: &str) -> Option<crate::shifts::Follow> {
        self.follows.get(id).copied()
    }

    /// What the parts of the Source `id` are, with its name; `None` in a model without
    /// materials.
    pub(crate) fn source_material(&self, id: &str) -> Option<(MaterialId, String)> {
        self.sources.get(id).cloned()
    }

    /// What the Assembly `id` is built from.
    pub(crate) fn assembly(&self, id: &str) -> Option<&AssemblyPlan> {
        self.assemblies.get(id)
    }

    /// The orders the Source `id` releases, and its rule; `None` if it releases none.
    pub(crate) fn releases(&self, id: &str) -> Option<&Plan> {
        self.releases.get(id)
    }

    /// Where the station `id` stands in its Line, if it is in one.
    pub(crate) fn member(&self, id: &str) -> Option<&LinePlace> {
        self.members.get(id)
    }

    /// From when how many people of the group `id` are missing; empty if nobody ever is.
    pub(crate) fn absences(&self, id: &str) -> &[(u64, crate::dated::HowMany)] {
        self.absences.get(id).map_or(&[], Vec::as_slice)
    }

    /// The groups of people and what each station needs them for.
    pub(crate) const fn people(&self) -> Option<&Arc<PeoplePlan>> {
        self.people.as_ref()
    }

    /// The equipment and what each station has to do with it.
    pub(crate) const fn equipment(&self) -> Option<&Arc<EquipmentPlan>> {
        self.equipment.as_ref()
    }

    /// The stops that `recorded` lists for the station `id`, if it names it.
    pub(crate) fn recorded(&self, id: &str) -> Option<&Listed> {
        self.recorded.get(id).map(Arc::as_ref)
    }

    /// What is at `id` when the run starts, if anything is.
    pub(crate) fn fill(&self, id: &str) -> Option<&Arc<Stated>> {
        self.fill.places.get(id)
    }

    /// Whether the station `id` of a Line holds a unit of it when the run starts.
    pub(crate) fn starts_with_a_unit(&self, id: &str) -> bool {
        self.fill.in_line.contains(id)
    }

    /// The variant that `id`, the first station of a Line that changes over together, is set
    /// up for when the run starts.
    pub(crate) fn set_up_for(&self, id: &str) -> Option<VariantId> {
        self.fill.set_up.get(id).copied()
    }

    /// What the Split `id` takes and gives.
    pub(crate) fn split_plan(&self, id: &str) -> Option<&SplitPlan> {
        self.splits.get(id)
    }
}

/// The id of variant `name`.
pub(crate) fn variant_id(
    shared: &FlowShared,
    name: &str,
    path: &FieldPath,
) -> Result<VariantId, BuildError> {
    position_of(&shared.variants, name).ok_or_else(|| BuildError::UnknownVariant {
        path: path.clone(),
        name: name.to_owned(),
        declared: shared.variants.to_vec(),
    })
}

/// The variants the Sources of `document` declare, with `default` if some Source
/// declares none.
fn declared_variants(document: &Document) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let releases = orders::Releases::of(document);
    for c in document.components() {
        add_names(&mut names, c, &releases);
    }
    names
}

/// The model's variant names, sorted: a [`VariantId`] is a position here.
pub(crate) fn variant_names(document: &Document) -> Vec<String> {
    declared_variants(document)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Adds the variant names `c` makes, if it is a Source, to `names`: its own, or those of
/// its orders, or `default`.
fn add_names<'a>(names: &mut BTreeSet<&'a str>, c: &'a Entry, releases: &orders::Releases<'a>) {
    let Some(source) = c.params::<Source>() else {
        return;
    };
    if let Some(declared) = source.variant_names() {
        names.extend(declared);
        return;
    }
    let ordered = if source.releases_orders().is_some() {
        releases.variants_of(c.id())
    } else {
        BTreeSet::new()
    };
    if ordered.is_empty() {
        names.insert(DEFAULT_VARIANT);
    }
    names.extend(ordered);
}

/// The flow as a graph.
pub(crate) struct Graph<'a> {
    /// Targets of each component, in declared order, with the reference that
    /// names each.
    down: BTreeMap<&'a str, Vec<&'a ComponentRef>>,
    entered: BTreeSet<&'a str>,
}

impl<'a> Graph<'a> {
    fn new(document: &'a Document) -> Self {
        let mut down: BTreeMap<&str, Vec<&ComponentRef>> = BTreeMap::new();
        let mut entered = BTreeSet::new();
        for edge in document.flow() {
            for from in edge.from() {
                for to in edge.to() {
                    down.entry(from.id()).or_default().push(to);
                    entered.insert(to.id());
                }
            }
        }
        Self { down, entered }
    }

    /// The same graph with each `rework_to` of `reworks` as an edge too: the graph
    /// whose loops the loop rule reads (ADR-0035 §4).
    fn with_reworks(&self, reworks: &[(&'a str, &'a ComponentRef)]) -> Self {
        let mut down = self.down.clone();
        for (from, to) in reworks {
            down.entry(from).or_default().push(to);
        }
        Self {
            down,
            entered: self.entered.clone(),
        }
    }

    pub(crate) fn targets(&self, id: &str) -> impl Iterator<Item = &'a ComponentRef> + '_ {
        self.down.get(id).into_iter().flatten().copied()
    }

    /// Every component reachable from `start`, passing only what `through`
    /// lets through; `start` counts only if a path comes back to it.
    pub(crate) fn reached(
        &self,
        start: &'a str,
        through: impl Fn(&str) -> bool,
    ) -> BTreeSet<&'a str> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            for target in self.targets(id) {
                if seen.insert(target.id()) && through(target.id()) {
                    stack.push(target.id());
                }
            }
        }
        seen
    }
}

/// One rule broken: where, what was found, what is allowed and an example.
fn not_allowed(
    findings: &mut Findings,
    (place, path): (&Place, &FieldPath),
    found: String,
    allowed: &str,
    example: &str,
) {
    let kind = LoadErrorKind::NotAllowed {
        found,
        allowed: allowed.to_owned(),
        example: example.to_owned(),
    };
    findings.error(place, path, kind);
}

/// Each type's ports say which edges it may have, and a type with ports must be
/// connected. A `rework_to` enters the station it names (ADR-0053 §1).
fn check_ports(
    document: &Document,
    roles: &Roles,
    graph: &Graph<'_>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    let reworked: BTreeSet<&str> = facts
        .values()
        .filter_map(|(_, stated)| stated.rework_to.as_ref().map(ComponentRef::id))
        .collect();
    let types: BTreeMap<&str, &str> = document
        .components()
        .iter()
        .map(|c| (c.id(), c.type_name()))
        .collect();
    let ports_of = |id: &str| types.get(id).and_then(|t| roles.ports(t));
    // The example at a reference is an id: one the rule allows there.
    let first_with = |allowed: fn(Ports) -> bool, fallback: &'static str| {
        document
            .components()
            .iter()
            .map(Entry::id)
            .find(|id| ports_of(id).is_some_and(allowed))
            .unwrap_or(fallback)
    };
    let with_outlet = first_with(Ports::has_outlet, "cut");
    let with_inlet = first_with(Ports::has_inlet, "cut");
    for edge in document.flow() {
        for from in edge.from() {
            if ports_of(from.id()).is_some_and(|p| !p.has_outlet()) {
                not_allowed(
                    findings,
                    (from.place(), from.path()),
                    format!("an edge leaving `{}`", from.id()),
                    "edges leave components with an outlet: a Source, a Machine or a Buffer",
                    with_outlet,
                );
            }
        }
        for to in edge.to() {
            if ports_of(to.id()).is_some_and(|p| !p.has_inlet()) {
                not_allowed(
                    findings,
                    (to.place(), to.path()),
                    format!("an edge entering `{}`", to.id()),
                    "edges enter components with an inlet: a Machine, a Buffer or a Sink",
                    with_inlet,
                );
            }
        }
    }
    for c in document.components() {
        let Some(ports) = roles.ports(c.type_name()) else {
            not_allowed(
                findings,
                (c.place(), c.path()),
                format!("a component of type `{}`", c.type_name()),
                "a component type this catalog registers",
                "{id: cut, type: Machine, cycle_time: 42s}",
            );
            continue;
        };
        let entered = graph.entered.contains(c.id()) || reworked.contains(c.id());
        let leaves = graph.down.contains_key(c.id());
        if ports.has_inlet() && !entered {
            not_allowed(
                findings,
                (c.place(), c.path()),
                format!("no edge entering `{}`", c.id()),
                "a component with an inlet is connected: name it in `flow`, after another \
                 component, as `cut` in [source, cut, sink]",
                "[source, cut, sink]",
            );
        }
        if ports.has_outlet() && !leaves {
            not_allowed(
                findings,
                (c.place(), c.path()),
                format!("no edge leaving `{}`", c.id()),
                "a component with an outlet is connected: name it in `flow`, before another \
                 component, as `cut` in [source, cut, sink]",
                "[source, cut, sink]",
            );
        }
    }
}

/// The edges leaving each component, in written order, with the reference naming
/// the component on each.
fn leaving_edges(document: &Document) -> BTreeMap<&str, Vec<(&Edge, &ComponentRef)>> {
    let mut leaving: BTreeMap<&str, Vec<(&Edge, &ComponentRef)>> = BTreeMap::new();
    for edge in document.flow() {
        for from in edge.from() {
            leaving.entry(from.id()).or_default().push((edge, from));
        }
    }
    leaving
}

/// The path of the `flow` entry that holds the reference `at`: `flow[i]`.
fn entry_path(at: &ComponentRef) -> FieldPath {
    let segments = at.path().segments();
    FieldPath::from(segments.get(..2).unwrap_or(segments).to_vec())
}

/// Edges leaving one component are tried in the order written (ADR-0023 §1). The
/// last has no `when`, so every part has a way out; an edge after one without `when`
/// can never be used; at most 1,024 leave one component.
fn check_leaving_edges(document: &Document, findings: &mut Findings) {
    for (id, edges) in leaving_edges(document) {
        if let Some((_, from)) = edges.get(MAX_ROUTES) {
            not_allowed(
                findings,
                (from.place(), &entry_path(from)),
                format!("{} edges leaving `{id}`", edges.len()),
                "at most 1024 edges leaving one component",
                "{from: cut, to: [weld-1, weld-2]}",
            );
        }
        // The example: the one edge that takes the targets of all, in order.
        let mut targets: Vec<&str> = Vec::new();
        for target in edges.iter().flat_map(|(edge, _)| edge.to()) {
            if !targets.contains(&target.id()) {
                targets.push(target.id());
            }
        }
        let one_edge = format!("{{from: {id}, to: [{}]}}", targets.join(", "));
        let mut closed = false;
        for (edge, from) in &edges {
            if closed {
                // At the edge's entry: no id at the reference alone would be valid.
                not_allowed(
                    findings,
                    (from.place(), &entry_path(from)),
                    format!("a second edge leaving `{id}`, after one that takes every part"),
                    "edges tried in the order written, each but the last with a `when`: an edge \
                     after one without `when` can never be used. A branch is one edge with several \
                     targets",
                    &one_edge,
                );
            }
            closed |= edge.when().is_none();
        }
        if !closed
            && let Some((edge, _)) = edges.last()
            && let Some((_, place, path)) = edge.when_written()
        {
            not_allowed(
                findings,
                (place, path),
                format!("a `when` on the last edge leaving `{id}`"),
                "a last edge without `when`, so every part has a way out",
                "{from: qc, to: pack}",
            );
        }
    }
}

/// The path of what holds `path`: the `split` of a share's `split.pack`.
fn parent(path: &FieldPath) -> FieldPath {
    let segments = path.segments();
    FieldPath::from(segments[..segments.len().saturating_sub(1)].to_vec())
}

/// `choose` needs at least two targets; an edge has at most 1,024 (ADR-0023 §1).
fn check_choose(document: &Document, findings: &mut Findings) {
    for edge in document.flow() {
        if let Some(extra) = edge.to().get(MAX_ROUTES) {
            not_allowed(
                findings,
                (extra.place(), extra.path()),
                format!("{} targets on one edge", edge.to().len()),
                "at most 1024 targets on one edge",
                "{from: cut, to: [weld-1, weld-2]}",
            );
        }
        if let (Some(rule), [only]) = (edge.choose(), edge.to()) {
            not_allowed(
                findings,
                (only.place(), only.path()),
                format!("`choose: {}` with one target", rule.as_str()),
                "`choose` with at least two targets",
                "{from: cut, to: [weld-1, weld-2], choose: shortest_queue}",
            );
        }
    }
}

/// `split`: at least two targets, each share above 0 %, summing to 100 % within
/// 10⁻⁹ percentage points, as `variants` does (ADR-0023 §1).
fn check_split(document: &Document, findings: &mut Findings) {
    let example = "{from: qc, split: {cut: 5%, pack: 95%}}";
    for edge in document.flow() {
        let Some(shares) = edge.split() else {
            continue;
        };
        let Some((first, _)) = shares.first() else {
            continue;
        };
        let whole = parent(first.path());
        if shares.len() < 2 {
            not_allowed(
                findings,
                (first.place(), &whole),
                format!("a split with {} target", shares.len()),
                "a split with at least two targets; one target is an edge with `to`",
                example,
            );
            continue;
        }
        let mut positive = true;
        for (target, share) in shares {
            if share.as_percent() <= 0.0 {
                positive = false;
                not_allowed(
                    findings,
                    (target.place(), target.path()),
                    share.to_string(),
                    "a share above 0%; leave out a target that is never taken",
                    example,
                );
            }
        }
        let total: f64 = shares.iter().map(|(_, share)| share.as_percent()).sum();
        if positive && (total - 100.0).abs() > SHARE_TOLERANCE {
            not_allowed(
                findings,
                (first.place(), &whole),
                format!("shares summing to {total}%"),
                "shares summing to 100%",
                example,
            );
        }
    }
}

/// What a condition can read: `variant` as an enum of the model's names and
/// `priority` as an int, no functions and no components. So conditions are about the
/// unit, never about observables, and none can compare a float (ADR-0023 §2). A model
/// that declares no variant names, having no `Source`, has no `variant` to read, so a
/// condition naming it is an error at that condition.
///
/// With a component that sets the quality state, also `quality`, an enum of
/// `unchecked`, `passed` and `rework`, and `reworks`, an int (ADR-0035 §2). In a model
/// with materials, also `material`, an enum of the ids of both sections (ADR-0054 §2).
fn condition_env(document: &Document, sets_quality: bool) -> Result<TypeEnv, EnvError> {
    let declared = declared_variants(document);
    let env = if declared.is_empty() {
        TypeEnv::new()
    } else {
        TypeEnv::new()
            .with_enum("variant", declared)?
            .with_path("variant", Type::Enum("variant".to_owned()))?
    };
    let env = env.with_path("priority", Type::Int)?;
    let materials = document.material_ids();
    let env = if materials.is_empty() {
        env
    } else {
        env.with_enum(MATERIAL, materials)?
            .with_path(MATERIAL, Type::Enum(MATERIAL.to_owned()))?
    };
    if sets_quality {
        env.with_enum("quality", QualityState::NAMES)?
            .with_path("quality", Type::Enum("quality".to_owned()))?
            .with_path("reworks", Type::Int)
    } else {
        Ok(env)
    }
}

/// Whether some component of the model sets the quality state.
fn sets_quality(facts: &BTreeMap<&str, (&str, StationFacts)>) -> bool {
    facts.values().any(|(_, stated)| stated.sets_quality)
}

/// Whether some edge has a `when`: otherwise the model says nothing about conditions.
fn has_conditions(document: &Document) -> bool {
    document.flow().iter().any(|edge| edge.when().is_some())
}

/// Each `when` has type bool in that environment, and names a declared variant. A
/// condition on `quality` or `reworks` in a model where nothing sets the quality state
/// is told which types do, from the registry (ADR-0035 §9).
fn check_conditions(
    document: &Document,
    roles: &Roles,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    if !has_conditions(document) {
        return;
    }
    let with_quality = sets_quality(facts);
    let env = match condition_env(document, with_quality) {
        Ok(env) => env,
        Err(error) => {
            if let Some(first) = document.components().first() {
                not_allowed(
                    findings,
                    (first.place(), first.path()),
                    format!("the model's variant names: {error}"),
                    "variant names a condition can compare",
                    "{basic: 80%, premium: 20%}",
                );
            }
            return;
        }
    };
    for edge in document.flow() {
        let (Some(expr), Some((text, place, path))) = (edge.when(), edge.when_written()) else {
            continue;
        };
        if let Err(error) = Condition::new(expr, &env) {
            let types: Vec<&str> = roles.deciding().collect();
            // The first type that sets the quality state, and an entry of it.
            let setter = types
                .first()
                .and_then(|first| roles.example(first))
                .filter(|_| {
                    !with_quality
                        && condition_env(document, true)
                            .is_ok_and(|wider| Condition::new(expr, &wider).is_ok())
                });
            if let Some(example) = setter {
                not_allowed(
                    findings,
                    (place, path),
                    format!(
                        "the condition `{text}`, which reads `quality` or `reworks` in a model \
                         where no component sets the quality state"
                    ),
                    &format!(
                        "`quality` and `reworks` in a model with a component that sets the \
                         quality state: add a component of type {}; nothing else sets it",
                        fixes::names(&types)
                    ),
                    example,
                );
                continue;
            }
            let kind = LoadErrorKind::Condition {
                text: text.to_owned(),
                error,
            };
            findings.error(place, path, kind);
        }
    }
}

/// Each `rework_to` of `facts` that the loop rule reads (ADR-0035 §4): naming a
/// station that takes returns, not the component itself, from which flow leads back
/// to it. `check_rework_to` reports the others.
fn reworks<'a>(
    graph: &Graph<'a>,
    facts: &'a BTreeMap<&'a str, (&'a str, StationFacts)>,
) -> Vec<(&'a str, &'a ComponentRef)> {
    facts
        .iter()
        .filter_map(|(id, (_, stated))| {
            let to = stated.rework_to.as_ref()?;
            let ok = to.id() != *id
                && facts.get(to.id()).is_some_and(|(_, t)| t.takes_returns)
                && graph.reached(to.id(), |_| true).contains(id);
            ok.then_some((*id, to))
        })
        .collect()
}

/// A station from which flow leads to `id` and that takes returns, the last such in
/// document order: an example of a `rework_to`.
fn station_upstream<'a>(
    document: &'a Document,
    graph: &Graph<'_>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    id: &str,
) -> Option<&'a str> {
    document.components().iter().map(Entry::id).rev().find(|c| {
        *c != id
            && facts.get(c).is_some_and(|(_, f)| f.takes_returns)
            && graph.reached(c, |_| true).contains(id)
    })
}

/// Each `rework_to` names a station that takes returns, not the component itself,
/// from which flow leads back to it, so a reworked part is inspected again (ADR-0035
/// §4, §9). An unknown id is the loader's error.
fn check_rework_to(
    document: &Document,
    graph: &Graph<'_>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    for c in document.components() {
        let Some((_, stated)) = facts.get(c.id()) else {
            continue;
        };
        let Some(to) = &stated.rework_to else {
            continue;
        };
        let Some((type_name, target)) = facts.get(to.id()) else {
            continue;
        };
        // With no station before it, the fix needs one added: the example names the
        // station `weld`, as an example entry of a type with `rework_to` does.
        let none = format!(
            "; this model has none: add one, such as a Machine `weld` that flow leads from \
             to `{}`",
            c.id()
        );
        let (upstream, none) = station_upstream(document, graph, facts, c.id())
            .map_or(("weld", none.as_str()), |id| (id, ""));
        let at = (to.place(), to.path());
        let leads_back = |from: &str| graph.reached(from, |_| true).contains(c.id());
        if to.id() == c.id() {
            not_allowed(
                findings,
                at,
                format!("`rework_to: {}`, the component itself", to.id()),
                &format!(
                    "a station from which flow leads back to `{}`, on the line before it or \
                     beside the line: a part is reworked there, then inspected again{none}",
                    c.id()
                ),
                upstream,
            );
        } else if !target.takes_returns {
            let after = graph.targets(to.id()).map(ComponentRef::id).find(|t| {
                *t != c.id() && facts.get(t).is_some_and(|(_, f)| f.takes_returns) && leads_back(t)
            });
            let (allowed, example) = match after {
                Some(after) => (
                    format!(
                        "a station that takes returns, from which flow leads back to `{}`: \
                         here `{after}`, the one after `{}`",
                        c.id(),
                        to.id()
                    ),
                    after,
                ),
                None => (
                    format!(
                        "a station before `{}` on the flow that takes returns, such as a \
                         Machine{none}",
                        c.id()
                    ),
                    upstream,
                ),
            };
            not_allowed(
                findings,
                at,
                format!(
                    "`rework_to: {}`, whose type `{type_name}` does not state `takes_returns`",
                    to.id()
                ),
                &allowed,
                example,
            );
        } else if !leads_back(to.id()) {
            not_allowed(
                findings,
                at,
                format!(
                    "`rework_to: {}`, from which flow does not lead back to `{}`",
                    to.id(),
                    c.id()
                ),
                &format!(
                    "a station from which flow leads back to `{}`, so a reworked part is \
                     inspected again{none}",
                    c.id()
                ),
                upstream,
            );
        }
    }
}

/// What each component of a document states.
fn facts_of<'a>(
    document: &'a Document,
    roles: &Roles,
) -> BTreeMap<&'a str, (&'a str, StationFacts)> {
    let mut facts: BTreeMap<_, _> = document
        .components()
        .iter()
        .map(|c| (c.id(), (c.type_name(), roles.facts(c))))
        .collect();
    // The first station of a Line that changes over together ranks by the line's times
    // (ADR-0058 §1).
    for (station, setup) in lines::first_stations(document) {
        if let Some((_, stated)) = facts.get_mut(station) {
            stated.setup = Some(setup.means());
        }
    }
    facts
}

/// A rule on a type lacking a fact: found, with the fix.
fn lacks_fact(
    findings: &mut Findings,
    at: (&Place, &FieldPath),
    (id, type_name): (&str, &str),
    fact: &str,
    rule: &str,
) {
    lacks_fact_with(findings, at, (id, type_name), (fact, rule), "weld");
}

/// A rule on a type lacking a fact, with an example of its own.
fn lacks_fact_with(
    findings: &mut Findings,
    at: (&Place, &FieldPath),
    (id, type_name): (&str, &str),
    (fact, rule): (&str, &str),
    example: &str,
) {
    let such_as = if type_name == "Machine" {
        ""
    } else {
        ", such as a Machine"
    };
    not_allowed(
        findings,
        at,
        format!("`{rule}` on `{id}`, whose type `{type_name}` does not state `{fact}`"),
        &format!(
            "`{rule}` on a component whose type states `{fact}`{such_as}; a type \
             that needs it states it in `ComponentType::facts`"
        ),
        example,
    );
}

/// A rule on a type that does not state what the rule needs is an error, naming the
/// type, the fact and the rule (ADR-0023 §13). A plain edge and `first_free` need
/// nothing.
fn check_edge_facts(
    document: &Document,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    for edge in document.flow() {
        let leaving_rule = if edge.split().is_some() {
            Some("split")
        } else if edge.when().is_some() {
            Some("when")
        } else {
            match edge.choose() {
                Some(ChoiceRule::FirstFree) | None => None,
                Some(rule) => Some(rule.as_str()),
            }
        };
        if let Some(rule) = leaving_rule {
            for from in edge.from() {
                if let Some((type_name, stated)) = facts.get(from.id())
                    && !stated.routes
                {
                    lacks_fact(
                        findings,
                        (from.place(), from.path()),
                        (from.id(), type_name),
                        "routes",
                        rule,
                    );
                }
            }
        }
        let Some(rule) = edge.choose() else {
            continue;
        };
        for to in edge.to() {
            let Some((type_name, stated)) = facts.get(to.id()) else {
                continue;
            };
            let at = (to.place(), to.path());
            let name = (to.id(), *type_name);
            match rule {
                ChoiceRule::FirstFree => {}
                ChoiceRule::Preferred | ChoiceRule::ShortestQueue => {
                    if stated.status == StatusFact::None {
                        lacks_fact(findings, at, name, "status", rule.as_str());
                    }
                }
                ChoiceRule::LowestUtilization => {
                    if stated.status != StatusFact::Reports {
                        lacks_fact(findings, at, name, "status", rule.as_str());
                    } else if !stated.work {
                        lacks_fact(findings, at, name, "work", rule.as_str());
                    } else if stated.places.is_none() {
                        lacks_fact(findings, at, name, "places", rule.as_str());
                    }
                }
            }
        }
    }
}

/// `control.dispatch`: each rule on a station that states what it needs, and fed by
/// components that can describe what they offer (ADR-0023 §6, §13).
fn check_dispatch(
    document: &Document,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    for (station, rule) in document.control().dispatch() {
        let Some((type_name, stated)) = facts.get(station.id()) else {
            continue;
        };
        let at = (station.place(), station.path());
        let name = (station.id(), *type_name);
        let word = rule.as_str();
        if !stated.takes_rule {
            lacks_fact(findings, at, name, "takes_rule", word);
        }
        match rule {
            DispatchRule::ShortestProcessingTime => {
                if stated.mean_time.is_none() {
                    lacks_fact(findings, at, name, "mean_time", word);
                }
            }
            DispatchRule::MinimumSetup => {
                if stated.setup.is_none() {
                    lacks_fact(findings, at, name, "setup", word);
                }
            }
            DispatchRule::Fifo | DispatchRule::EarliestDueDate | DispatchRule::PriorityClass => {}
        }
        // A rule ranks what its upstreams describe; a type that cannot would leave
        // the station with offers it cannot rank.
        let feeders = document
            .flow()
            .iter()
            .filter(|edge| edge.to().iter().any(|to| to.id() == station.id()))
            .flat_map(Edge::from);
        for from in feeders {
            if let Some((type_name, stated)) = facts.get(from.id())
                && !stated.routes
            {
                lacks_fact(
                    findings,
                    (from.place(), from.path()),
                    (from.id(), type_name),
                    "routes",
                    word,
                );
            }
        }
    }
}

/// The parts of the graph where every component reaches every other, of two or more
/// components, by Tarjan's algorithm without recursion.
fn strongly_connected<'a>(document: &'a Document, graph: &Graph<'a>) -> Vec<BTreeSet<&'a str>> {
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();
    let mut low: BTreeMap<&str, usize> = BTreeMap::new();
    let mut on_stack: BTreeSet<&str> = BTreeSet::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut parts = Vec::new();
    for start in document.components().iter().map(Entry::id) {
        if index.contains_key(start) {
            continue;
        }
        // Each entry: a component on the walk, and its next target to look at.
        let mut walk: Vec<(&str, usize)> = vec![(start, 0)];
        while let Some(&(id, next)) = walk.last() {
            if next == 0 && !index.contains_key(id) {
                let number = index.len();
                index.insert(id, number);
                low.insert(id, number);
                stack.push(id);
                on_stack.insert(id);
            }
            if let Some(target) = graph.down.get(id).and_then(|t| t.get(next)) {
                if let Some(top) = walk.last_mut() {
                    top.1 += 1;
                }
                if let Some(&seen) = index.get(target.id()) {
                    if on_stack.contains(target.id())
                        && let Some(mine) = low.get_mut(id)
                    {
                        *mine = (*mine).min(seen);
                    }
                } else {
                    walk.push((target.id(), 0));
                }
                continue;
            }
            walk.pop();
            let mine = low.get(id).copied().unwrap_or(0);
            if let Some(&(caller, _)) = walk.last()
                && let Some(theirs) = low.get_mut(caller)
            {
                *theirs = (*theirs).min(mine);
            }
            if index.get(id) == Some(&mine) {
                let mut part = BTreeSet::new();
                while let Some(member) = stack.pop() {
                    on_stack.remove(member);
                    part.insert(member);
                    if member == id {
                        break;
                    }
                }
                if part.len() > 1 {
                    parts.push(part);
                }
            }
        }
    }
    parts
}

/// Whether `edge` leaves the part of `members`: all its targets outside, or a split
/// with a target outside.
fn leaves_part(members: &BTreeSet<&str>, edge: &Edge) -> bool {
    let outside = |to: &ComponentRef| !members.contains(to.id());
    edge.to().iter().all(outside) || (edge.split().is_some() && edge.to().iter().any(outside))
}

/// One loop: components that all reach each other over the flow edges and every
/// `rework_to`, its gates, and the ways back in it (ADR-0023 §8, ADR-0053 §1).
struct LoopPart<'a> {
    members: BTreeSet<&'a str>,
    /// The components whose leaving edges are all exit edges.
    gates: BTreeSet<&'a str>,
    /// Each `rework_to` within the loop.
    reworks: Vec<(&'a str, &'a ComponentRef)>,
    /// The components of the loop that reach each other over the flow edges alone, in
    /// one set per such group. A gate's split goes back only within one: a split that
    /// goes forward waits like any edge.
    rounds: Vec<BTreeSet<&'a str>>,
}

impl<'a> LoopPart<'a> {
    fn new(
        document: &'a Document,
        members: BTreeSet<&'a str>,
        reworks: &[(&'a str, &'a ComponentRef)],
        rounds: &[BTreeSet<&'a str>],
    ) -> Self {
        let leaving = leaving_edges(document);
        let gates = members
            .iter()
            .copied()
            .filter(|id| {
                leaving
                    .get(id)
                    .is_some_and(|edges| edges.iter().all(|(edge, _)| leaves_part(&members, edge)))
            })
            .collect::<BTreeSet<&str>>();
        let reworks = reworks
            .iter()
            .copied()
            .filter(|(from, to)| members.contains(from) && members.contains(to.id()))
            .collect();
        let rounds = rounds
            .iter()
            .filter(|round| round.is_subset(&members))
            .cloned()
            .collect();
        Self {
            members,
            gates,
            reworks,
            rounds,
        }
    }

    /// Whether `edge` is an exit edge: all its targets outside the part, or a split
    /// with a target outside.
    fn is_exit(&self, edge: &Edge) -> bool {
        leaves_part(&self.members, edge)
    }

    /// The splits back within `round`: each edge from a gate of it, with the reference
    /// naming its target there.
    fn splits_back(
        &self,
        document: &'a Document,
        round: &BTreeSet<&'a str>,
    ) -> Vec<(&'a Edge, &'a ComponentRef)> {
        reaching(document, round, |f| {
            self.gates.contains(f) && round.contains(f)
        })
    }

    /// The station all splits back within `round` should go to. Of several, the first
    /// where parts enter too, so that the errors are at the others.
    fn return_target(&self, document: &'a Document, round: &BTreeSet<&'a str>) -> Option<&'a str> {
        let back = self.splits_back(document, round);
        let entries = reaching(document, round, |f| !round.contains(f));
        back.iter()
            .map(|(_, to)| to.id())
            .find(|id| entries.iter().any(|(_, to)| to.id() == *id))
            .or_else(|| back.first().map(|(_, to)| to.id()))
    }

    /// Every station a way back of this loop goes to.
    fn returned_to(&self, document: &'a Document) -> BTreeSet<&'a str> {
        self.rounds
            .iter()
            .flat_map(|round| self.splits_back(document, round))
            .map(|(_, to)| to.id())
            .chain(self.reworks.iter().map(|(_, to)| to.id()))
            .collect()
    }

    /// The return target whose lane C bounds: every way back goes there, and new parts
    /// enter the loop only there, so only while its lane is empty (ADR-0053 §3). Not with
    /// an Assembly further on in the loop: the parts beside its work places can become
    /// more units than C counts. Nor in a loop through a Split, where one place can stand
    /// for many pieces (ADR-0055 §3).
    fn bounded_target(&self, document: &'a Document) -> Option<&'a str> {
        let splits = |c: &Entry| c.params::<Split>().is_some() && self.members.contains(c.id());
        if document.components().iter().any(splits) {
            return None;
        }
        let targets = self.returned_to(document);
        let only = (targets.len() == 1).then(|| targets.first().copied())??;
        let assembles = |c: &Entry| {
            c.params::<Assembly>().is_some() && c.id() != only && self.members.contains(c.id())
        };
        if document.components().iter().any(assembles) {
            return None;
        }
        reaching(document, &self.members, |f| !self.members.contains(f))
            .iter()
            .all(|(_, to)| to.id() == only)
            .then_some(only)
    }
}

/// The edges with a source that `starts` admits, each with the reference naming its
/// target in `members`.
fn reaching<'a>(
    document: &'a Document,
    members: &BTreeSet<&'a str>,
    starts: impl Fn(&str) -> bool,
) -> Vec<(&'a Edge, &'a ComponentRef)> {
    document
        .flow()
        .iter()
        .filter(|edge| edge.from().iter().any(|f| starts(f.id())))
        .flat_map(|edge| edge.to().iter().map(move |to| (edge, to)))
        .filter(|(_, to)| members.contains(to.id()))
        .collect()
}

/// Every cycle of flow edges in `part` passes a gate: with the ways back left out,
/// nothing goes round (ADR-0053 §1). A gate's edge that closes a cycle is a way back,
/// so its edges are left out here. Reports the reference that closes each cycle found.
fn check_cycles_pass_a_gate(
    document: &Document,
    graph: &Graph<'_>,
    part: &LoopPart<'_>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) -> bool {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mark {
        OnPath,
        Done,
    }
    // The example at the reference that closes a loop: an id that ends a path
    // there, like a Sink, so it closes none. A model without one is told to add one.
    let found_end = document
        .components()
        .iter()
        .map(Entry::id)
        .find(|id| graph.entered.contains(id) && graph.targets(id).next().is_none());
    let end = found_end.map_or_else(|| fixes::unused_id(document, "sink"), str::to_owned);
    let mut blamed: BTreeSet<usize> = BTreeSet::new();
    let mut ok = true;
    let mut marks: BTreeMap<&str, Mark> = BTreeMap::new();
    let members = document
        .components()
        .iter()
        .map(Entry::id)
        .filter(|id| part.members.contains(id));
    for start in members {
        if marks.contains_key(start) {
            continue;
        }
        // Each entry: a component on the path, and its next target to look at.
        let mut path: Vec<(&str, usize)> = vec![(start, 0)];
        marks.insert(start, Mark::OnPath);
        while let Some(&(id, next)) = path.last() {
            let targets = if part.gates.contains(id) {
                None
            } else {
                graph.down.get(id)
            };
            let Some(target) = targets.and_then(|t| t.get(next)).copied() else {
                marks.insert(id, Mark::Done);
                path.pop();
                continue;
            };
            if let Some(top) = path.last_mut() {
                top.1 += 1;
            }
            if !part.members.contains(target.id()) {
                continue;
            }
            match marks.get(target.id()) {
                Some(Mark::OnPath) => {
                    let names: Vec<&str> = path
                        .iter()
                        .map(|(name, _)| *name)
                        .skip_while(|name| *name != target.id())
                        .chain([target.id()])
                        .collect();
                    ok = false;
                    // The edge that keeps the loop closed: the one closing this cycle,
                    // unless it leaves the loop already; then one from `id` that does
                    // not, for that is why `id` is no gate. Each edge is blamed once.
                    let flow = document.flow();
                    let closing = flow
                        .iter()
                        .position(|e| e.to().iter().any(|to| std::ptr::eq(to, target)));
                    let staying = || {
                        flow.iter()
                            .position(|e| e.from().iter().any(|f| f.id() == id) && !part.is_exit(e))
                    };
                    let culprit = match closing {
                        Some(i) if flow.get(i).is_some_and(|e| part.is_exit(e)) => staying(),
                        Some(i) => Some(i),
                        None => staying(),
                    };
                    if let Some(i) = culprit
                        && blamed.insert(i)
                        && let Some(edge) = flow.get(i)
                    {
                        let cycle = names.join(" -> ");
                        report_no_exit(
                            document,
                            part,
                            (id, edge),
                            &cycle,
                            (&end, found_end.is_none()),
                            facts,
                            findings,
                        );
                    }
                }
                Some(Mark::Done) => {}
                None => {
                    marks.insert(target.id(), Mark::OnPath);
                    path.push((target.id(), 0));
                }
            }
        }
    }
    ok
}

/// A cycle of `part` that passes no gate, kept closed by `edge`, from `from`. The
/// example ends the loop there: a reference named `end` instead, an id that ends a
/// path, to be added if `added`; or the edge as a split, which keeps a way back.
fn report_no_exit(
    document: &Document,
    part: &LoopPart<'_>,
    (from, edge): (&str, &Edge),
    cycle: &str,
    (end, added): (&str, bool),
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    let found = format!("a loop without an exit: {cycle}");
    let rule = "every loop through a gate: a component whose leaving edges all leave the loop, \
                or are a `split` with a target outside it. A `when` alone is no exit, since nothing \
                in a loop without a gate changes a part's attributes, so a part it sends back \
                is sent back every round, and a first-free edge back could leave a part \
                circling for ever";
    let Some(ending) = fixes::ending(document, part, (from, edge), end, facts) else {
        // No candidate fix: the loop is still rejected, so a loop without an exit can
        // never load because no example was found for it.
        if let Some(at) = edge.from().first() {
            not_allowed(
                findings,
                (at.place(), &entry_path(at)),
                found,
                &format!(
                    "{rule}. No one change found ends this loop; send part of what leaves \
                     `{from}` out of it"
                ),
                &format!("{{from: {from}, to: {end}}}"),
            );
        }
        return;
    };
    let to_add = if added {
        format!(
            "; this model has no component that ends a path, so add one, such as `{{id: {end}, \
             type: Sink}}`"
        )
    } else {
        String::new()
    };
    match ending {
        fixes::Ending::Split(back, example) => {
            let id = back.id();
            not_allowed(
                findings,
                (back.place(), &entry_path(back)),
                found,
                &format!(
                    "{rule}. Here the edge from `{from}` becomes a split, keeping its way back to \
                     `{id}`{to_add}"
                ),
                &example,
            );
        }
        fixes::Ending::Replace(back) => {
            let id = back.id();
            let keep = if edge.split().is_some() {
                format!("so the split from `{from}` has a target outside the loop")
            } else {
                format!(
                    "to keep a way back, leave `{from}` by a split instead, such as `{{from: \
                     {from}, split: {{{id}: 5%, {end}: 95%}}}}`"
                )
            };
            not_allowed(
                findings,
                (back.place(), back.path()),
                found,
                &format!("{rule}. Here `{end}` in place of `{id}` ends the loop; {keep}{to_add}"),
                end,
            );
        }
    }
}

/// The loop rule (ADR-0053 §1), over the parts of the graph where every component
/// reaches every other: with the ways back left out, the flow has no cycle; the splits
/// back within one round of flow edges go to one station, which takes returns; and
/// where C bounds a lane, C fits a count. `check_rework_to` checks where a `rework_to`
/// goes. Each error's example is built from the model's own ids, and following it fixes
/// that error.
fn check_loops(
    document: &Document,
    graph: &Graph<'_>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    for part in loops(document, graph, facts) {
        if !check_cycles_pass_a_gate(document, graph, &part, facts, findings) {
            continue;
        }
        for round in &part.rounds {
            if let Some(target) = part.return_target(document, round) {
                check_one_return_target(document, (&part, round), target, findings);
                check_takes_returns(document, (&part, round), target, facts, findings);
            }
        }
        if let Some(target) = part.bounded_target(document) {
            check_loop_places(document, &part, target, facts, findings);
        }
    }
}

/// The loops of a flow with every `rework_to`.
fn loops<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a BTreeMap<&'a str, (&'a str, StationFacts)>,
) -> Vec<LoopPart<'a>> {
    let reworks = reworks(graph, facts);
    let rounds = strongly_connected(document, graph);
    strongly_connected(document, &graph.with_reworks(&reworks))
        .into_iter()
        .map(|members| LoopPart::new(document, members, &reworks, &rounds))
        .collect()
}

/// All splits back within `round` go to its return target.
fn check_one_return_target(
    document: &Document,
    (part, round): (&LoopPart<'_>, &BTreeSet<&str>),
    target: &str,
    findings: &mut Findings,
) {
    let named = fixes::members_named(document, round);
    for (edge, back) in part.splits_back(document, round) {
        if back.id() == target {
            continue;
        }
        let gates: Vec<&str> = edge
            .from()
            .iter()
            .map(ComponentRef::id)
            .filter(|f| part.gates.contains(f) && round.contains(f))
            .collect();
        let found = format!(
            "a way back from {} to `{}` in the loop of {named}, whose return target is `{target}`",
            fixes::names(&gates),
            back.id()
        );
        let allowed = format!(
            "every `split` back into a loop of flow edges going to one station, the return \
             target; two are not allowed yet: send this one to `{target}` too, or send the \
             rework back with an Inspection's `rework_to`"
        );
        // A split that goes to the return target already: the two shares become one.
        let merged = edge
            .to()
            .iter()
            .any(|to| to.id() == target)
            .then(|| fixes::merged(edge, &[back.id()], target))
            .flatten();
        match merged {
            Some(shares) => not_allowed(
                findings,
                (back.place(), &parent(back.path())),
                found,
                &allowed,
                &shares,
            ),
            None => not_allowed(
                findings,
                (back.place(), back.path()),
                found,
                &allowed,
                target,
            ),
        }
    }
}

/// The return target takes returns. For a Buffer, the fix sends the ways back to a
/// station after it.
fn check_takes_returns(
    document: &Document,
    (part, round): (&LoopPart<'_>, &BTreeSet<&str>),
    target: &str,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    let Some((type_name, stated)) = facts.get(target) else {
        return;
    };
    if stated.takes_returns {
        return;
    }
    let backs: Vec<(&Edge, &ComponentRef)> = part
        .splits_back(document, round)
        .into_iter()
        .filter(|(_, back)| back.id() == target)
        .collect();
    let refs: Vec<&ComponentRef> = backs.iter().map(|(_, back)| *back).collect();
    let found = format!(
        "a loop returning to `{target}`, whose type `{type_name}` does not state `takes_returns`"
    );
    let rule = "a return target with a return lane; for a Buffer, send the way back to the \
                machine after the buffer, since a Buffer's fill must stay what its events say";
    if let Some(after) = fixes::return_target_after(document, round, target, &refs, facts) {
        let allowed = format!("{rule}: here `{after}`");
        for back in &refs {
            not_allowed(
                findings,
                (back.place(), back.path()),
                found.clone(),
                &allowed,
                after,
            );
        }
    } else if let Some((edge, back)) = backs.first() {
        let allowed = format!(
            "{rule}; no station after `{target}` in the loop of {} takes its returns, so leave \
             the way back out",
            fixes::members_named(document, round)
        );
        not_allowed(
            findings,
            (back.place(), &entry_path(back)),
            found,
            &allowed,
            &fixes::without_way_back(edge, round),
        );
    }
}

/// Every component of a loop whose return lane C bounds states its places, and C, their
/// sum, fits a count.
fn check_loop_places(
    document: &Document,
    part: &LoopPart<'_>,
    target: &str,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    let mut total: Option<u64> = Some(0);
    for id in &part.members {
        if let Some((type_name, stated)) = facts.get(id) {
            match stated.places {
                Some(places) => total = total.and_then(|t| t.checked_add(places)),
                None => {
                    if let Some(c) = document.components().iter().find(|c| c.id() == *id) {
                        lacks_fact_with(
                            findings,
                            (c.place(), c.path()),
                            (id, type_name),
                            ("places", "a loop"),
                            &format!("{{id: {id}, type: Machine, cycle_time: 45s}}"),
                        );
                    }
                }
            }
        }
    }
    let backs: Vec<(&Edge, &ComponentRef)> = part
        .rounds
        .iter()
        .flat_map(|round| part.splits_back(document, round))
        .collect();
    if total.is_none()
        && backs.is_empty()
        && let Some((_, back)) = part.reworks.first()
    {
        not_allowed(
            findings,
            (back.place(), back.path()),
            format!("a loop returning to `{target}` whose places do not fit a count"),
            &format!(
                "a loop whose capacities sum to at most 2^64 - 1, the bound on its return lane: \
                 fewer places in the loop of {}",
                fixes::members_named(document, &part.members)
            ),
            target,
        );
    } else if total.is_none()
        && let Some((edge, back)) = backs.first()
    {
        not_allowed(
            findings,
            (back.place(), &entry_path(back)),
            format!("a loop returning to `{target}` whose places do not fit a count"),
            &format!(
                "a loop whose capacities sum to at most 2^64 - 1, the bound on its return lane: \
                 fewer places in the loop of {}, or no way back, as here",
                fixes::members_named(document, &part.members)
            ),
            &fixes::without_way_back(edge, &part.members),
        );
    }
}

/// Every path from an on-demand Source to a Sink passes a station. Otherwise
/// parts would reach the Sink for ever at one instant.
fn check_on_demand(document: &Document, roles: &Roles, graph: &Graph<'_>, findings: &mut Findings) {
    let types: BTreeMap<&str, &str> = document
        .components()
        .iter()
        .map(|c| (c.id(), c.type_name()))
        .collect();
    let is_station = |id: &str| types.get(id).is_some_and(|t| roles.is_station(t));
    for c in document.components() {
        if !c.params::<Source>().is_some_and(Source::on_demand) {
            continue;
        }
        let reached = graph.reached(c.id(), |id| !is_station(id));
        let sink = reached.iter().copied().find(|id| {
            !is_station(id)
                && types
                    .get(id)
                    .and_then(|t| roles.ports(t))
                    .is_some_and(|ports| ports == Ports::Inlet)
        });
        if let Some(sink) = sink {
            not_allowed(
                findings,
                (c.place(), c.path()),
                format!(
                    "a path from on-demand `{}` to `{sink}` that passes no station",
                    c.id()
                ),
                "a Machine on every path, or `interarrival` on the Source: otherwise parts reach \
                 the sink for ever at one instant",
                "{id: source, type: Source, interarrival: 40s}",
            );
        }
    }
}

/// The buffers an on-demand Source reaches through buffers alone hold at most
/// 65,535 places together: it fills them all at time zero, so more could exhaust
/// memory on one PC and not on another (ADR-0022, "The vocabulary"). A buffer
/// behind a timed Source, or behind a station, may be larger.
///
/// Reported once per buffer, at the `capacity` of the largest buffer the Source
/// fills (the first in document order of equal ones), with the capacity that
/// would bring the total to the limit as the example.
fn check_on_demand_places(document: &Document, graph: &Graph<'_>, findings: &mut Findings) {
    let buffers: BTreeSet<&str> = document
        .components()
        .iter()
        .filter(|c| c.params::<Buffer>().is_some())
        .map(Entry::id)
        .collect();
    let mut reported = BTreeSet::new();
    for source in document.components() {
        if !source.params::<Source>().is_some_and(Source::on_demand) {
            continue;
        }
        let reached = graph.reached(source.id(), |id| buffers.contains(id));
        // In document order, with their places and where `capacity` is written.
        let filled: Vec<(&Entry, u64, Location)> = document
            .components()
            .iter()
            .filter(|c| reached.contains(c.id()))
            .filter_map(|c| {
                let (places, at) = c.params::<Buffer>()?.capacity();
                Some((c, places.get(), at))
            })
            .collect();
        let total = filled
            .iter()
            .fold(0_u64, |sum, (_, places, _)| sum.saturating_add(*places));
        let largest = filled
            .iter()
            .copied()
            .reduce(|best, next| if next.1 > best.1 { next } else { best });
        let Some((entry, places, at)) = largest else {
            continue;
        };
        if total <= MAX_UNITS || !reported.insert(entry.id()) {
            continue;
        }
        let names: Vec<String> = filled
            .iter()
            .map(|(c, _, _)| format!("`{}`", c.id()))
            .collect();
        let fits = MAX_UNITS.saturating_sub(total - places).max(1);
        let place = Place::new(entry.place().file().map(str::to_owned), at);
        let path = entry.path().child(Segment::Key("capacity".to_owned()));
        not_allowed(
            findings,
            (&place, &path),
            format!(
                "{total} places in {}, which on-demand `{}` fills at time zero",
                names.join(", "),
                source.id()
            ),
            "at most 65535 places in the buffers an on-demand Source reaches through buffers \
             alone, since it fills them at time zero; a Source with `interarrival` may feed a \
             larger buffer",
            &format!("{fits} parts"),
        );
    }
}

/// Reports `total` variant names, more than a model holds, at the Source whose
/// names, in document order, pass the limit: at its `variants` or `sequence`, or
/// at the entry of a Source that declares none and so adds `default`.
fn too_many_variants(document: &Document, total: usize, findings: &mut Findings) {
    let mut names = BTreeSet::new();
    let releases = orders::Releases::of(document);
    for c in document.components() {
        let Some(source) = c.params::<Source>() else {
            continue;
        };
        add_names(&mut names, c, &releases);
        if names.len() <= MAX_VARIANTS {
            continue;
        }
        let allowed = "at most 65535 variant names in a model";
        match source.variants_at() {
            Some((key, at, example)) => {
                let place = Place::new(c.place().file().map(str::to_owned), at);
                let path = c.path().child(Segment::Key(key.to_owned()));
                not_allowed(
                    findings,
                    (&place, &path),
                    format!("{total} variant names in the model"),
                    allowed,
                    example,
                );
            }
            None => not_allowed(
                findings,
                (c.place(), c.path()),
                format!(
                    "{total} variant names in the model, counting `{DEFAULT_VARIANT}` for this \
                     Source, which declares none"
                ),
                allowed,
                "{id: source, type: Source, interarrival: 1min, variants: {basic: 100%}}",
            ),
        }
        return;
    }
}

/// Reports each of `names` that no Source declares.
fn unknown_variants<'a>(
    names: impl IntoIterator<Item = &'a ComponentRef>,
    declared: &BTreeSet<&str>,
    findings: &mut Findings,
) {
    for name in names {
        if !declared.contains(name.id()) {
            let kind = LoadErrorKind::UnknownValue {
                what: "variant",
                found: name.id().to_owned(),
                allowed: declared.iter().map(|known| (*known).to_owned()).collect(),
                suggestion: taktsim_model::suggest(name.id(), declared.iter().copied()),
            };
            findings.error(name.place(), name.path(), kind);
        }
    }
}

/// Matrix names, also of a Line, a machine's times per variant and the quantities of a parts list and
/// of what a Split gives are declared by some Source, and the model's names fit a `VariantId`.
fn check_variants(document: &Document, findings: &mut Findings) {
    let declared = declared_variants(document);
    if declared.len() > MAX_VARIANTS {
        too_many_variants(document, declared.len(), findings);
    }
    let of_lists = document
        .products()
        .iter()
        .flat_map(taktsim_model::Product::bom)
        .flat_map(|line| line.qty_by_variant().iter().map(|(name, _)| name));
    unknown_variants(of_lists, &declared, findings);
    let given = document
        .components()
        .iter()
        .filter_map(Entry::params::<Split>);
    unknown_variants(given.flat_map(Split::variants_named), &declared, findings);
    for component in document.components() {
        let (timed, ideal): (Vec<&ComponentRef>, Vec<&ComponentRef>) = if let Some(machine) =
            component
                .params::<Machine>()
                .or_else(|| component.params::<Assembly>().map(Assembly::machine))
                .or_else(|| component.params::<Split>().map(Split::machine))
        {
            (
                machine.variants_named().collect(),
                machine.variants_ideal().collect(),
            )
        } else if let Some(inspection) = component.params::<Inspection>() {
            (
                inspection.variants_named().collect(),
                inspection.variants_ideal().collect(),
            )
        } else if let Some(setup) = component.params::<Line>().and_then(Line::setup) {
            (setup.variants_named().collect(), Vec::new())
        } else {
            continue;
        };
        unknown_variants(ideal, &declared, findings);
        for name in timed {
            if !declared.contains(name.id()) {
                let known: Vec<&str> = declared.iter().copied().collect();
                // The one meant, if the name is a misspelt one.
                let meant = taktsim_model::suggest(name.id(), known.iter().copied());
                not_allowed(
                    findings,
                    (name.place(), name.path()),
                    format!("the variant `{}`, which no Source declares", name.id()),
                    &format!("a variant some Source declares: {}", known.join(", ")),
                    meant
                        .as_deref()
                        .or(known.first().copied())
                        .unwrap_or("basic"),
                );
            }
        }
    }
}

/// The variants that the units which can come to each component can have: those of every
/// Source from which the flow or a `rework_to` leads there. In a model with materials, only
/// those a material that comes there can have.
fn variants_arriving<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a BTreeMap<&'a str, (&'a str, StationFacts)>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let graph = graph.with_reworks(&reworks(graph, facts));
    let releases = orders::Releases::of(document);
    let mut arriving: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for c in document.components() {
        if c.params::<Source>().is_none() {
            continue;
        }
        for id in graph.reached(c.id(), |_| true) {
            add_names(arriving.entry(id).or_default(), c, &releases);
        }
    }
    if !document.material_ids().is_empty() {
        let env = env_of_conditions(document, facts);
        let there = materials::variants_there(document, facts, env.as_ref());
        for (id, names) in &mut arriving {
            let possible = there.get(id);
            names.retain(|name| possible.is_some_and(|p| p.contains(name)));
        }
    }
    arriving
}

/// Where units can have a piece of the equipment that stations attach.
fn attached_ways<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a BTreeMap<&'a str, (&'a str, StationFacts)>,
) -> AttachedWays<'a> {
    let names: Vec<String> = document
        .material_ids()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let assemblies = materials::plans(
        document,
        facts,
        env_of_conditions(document, facts).as_ref(),
        &gate_returns(document, &loops(document, &Graph::new(document), facts)),
        (&variant_names(document), &names),
    );
    AttachedWays::of(document, graph, assemblies, names)
}

/// A machine without `cycle_time` has a time for each variant that can arrive: those of
/// every Source from which the flow or a `rework_to` leads to it, whatever a condition on
/// anything but a material keeps away, so no unit is ever without a time during a run
/// (issue #181, finding 23). In a model with materials, only those a material that comes
/// there can have: a unit of a product has the variant of its main part.
fn check_times_of_variants<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a BTreeMap<&'a str, (&'a str, StationFacts)>,
    findings: &mut Findings,
) {
    let by_variant: Vec<_> = document
        .components()
        .iter()
        .filter_map(|c| {
            let machine = c.params::<Machine>()?;
            Some((c, machine, machine.only_by_variant()?))
        })
        .collect();
    if by_variant.is_empty() {
        return;
    }
    let arriving = variants_arriving(document, graph, facts);
    for (machine, params, times) in by_variant {
        let untimed: Vec<&str> = arriving
            .get(machine.id())
            .into_iter()
            .flatten()
            .copied()
            .filter(|name| times.iter().all(|(known, _)| known.id() != *name))
            .collect();
        let (Some((_, first)), false) = (times.first(), untimed.is_empty()) else {
            continue;
        };
        let whole = Json::Object(
            times
                .iter()
                .map(|(name, time)| (name.id(), **time))
                .chain(
                    untimed
                        .iter()
                        .map(|name| (*name, params.time_offered(name, **first))),
                )
                .map(|(name, time)| (name.to_owned(), time.encode()))
                .collect(),
        );
        not_allowed(
            findings,
            (
                machine.place(),
                &machine
                    .path()
                    .child(Segment::Key("cycle_time_by_variant".to_owned())),
            ),
            format!(
                "no time for {}, which can reach `{}`, and no `cycle_time`",
                untimed
                    .iter()
                    .map(|name| format!("`{name}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                machine.id()
            ),
            "a time for every variant that can reach it, or a `cycle_time` for the others",
            &whole.to_string(),
        );
    }
}

impl Domain for Flow {
    type Message = FlowMessage;
    type Shared = FlowShared;
    type Facts = StationFacts;

    const ROUTING: RoutingWords = RoutingWords::ALL;
    const SHIFTS: bool = true;
    const MATERIALS: bool = true;
    const ORDERS: bool = true;
    const FILL: bool = true;
    const RECORDED: bool = true;

    const PACKAGE: &'static str = "taktsim-components";
    const PACKAGE_VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn check(document: &Document, roles: &Roles, findings: &mut Findings) {
        let graph = Graph::new(document);
        let facts = facts_of(document, roles);
        check_ports(document, roles, &graph, &facts, findings);
        check_leaving_edges(document, findings);
        check_choose(document, findings);
        check_split(document, findings);
        check_conditions(document, roles, &facts, findings);
        check_edge_facts(document, &facts, findings);
        check_dispatch(document, &facts, findings);
        check_rework_to(document, &graph, &facts, findings);
        check_loops(document, &graph, &facts, findings);
        check_on_demand(document, roles, &graph, findings);
        check_on_demand_places(document, &graph, findings);
        orders::check(document, findings);
        check_variants(document, findings);
        crate::shifts::check(document, roles, &facts, findings);
        people::check(document, findings);
        let named = materials::check_names(document, findings);
        // Only a flow that holds says what reaches an Assembly.
        let holds = named && findings.is_empty();
        if named {
            check_times_of_variants(document, &graph, &facts, findings);
        }
        if holds {
            let env = env_of_conditions(document, &facts);
            let returns = gate_returns(document, &loops(document, &graph, &facts));
            materials::check_reworks_past_a_split(document, &graph, findings);
            materials::check_supply(document, roles, &facts, env.as_ref(), &returns, findings);
        }
        check_kits(document, &graph, &facts, holds, findings);
        observed::check(document, findings);
        recorded::check(document, findings);
        lines::check(document, &graph, &facts, findings);
        if holds && findings.is_empty() {
            fill::check(document, &graph, &facts, findings);
        }
    }

    fn prepare(document: &Document, roles: &Roles) -> Result<FlowShared, BuildError> {
        let graph = Graph::new(document);
        let types = document.components().iter();
        let types: BTreeMap<&str, &str> = types.map(|c| (c.id(), c.type_name())).collect();
        let is_station = |id: &str| types.get(id).is_some_and(|t| roles.is_station(t));
        let near = near_sources(document, roles, &graph, is_station);
        let variants: Arc<Vec<String>> = Arc::new(variant_names(document));
        let facts = facts_of(document, roles);
        let takers = taker_plans(document, &facts, &variants);
        let mut returns = BTreeMap::new();
        let parts = loops(document, &graph, &facts);
        let gate_returns = gate_returns(document, &parts);
        for part in &parts {
            let bounded = part.bounded_target(document);
            for target in part.returned_to(document) {
                let places = part
                    .members
                    .iter()
                    .filter_map(|id| facts.get(id).and_then(|(_, stated)| stated.places))
                    .fold(0_u64, u64::saturating_add);
                returns.insert(
                    target.to_owned(),
                    (bounded == Some(target)).then_some(places),
                );
            }
        }
        let materials = document.material_ids().into_iter().map(str::to_owned);
        let materials: Arc<Vec<String>> = Arc::new(materials.collect());
        let assemblies = materials::plans(
            document,
            &facts,
            env_of_conditions(document, &facts).as_ref(),
            &gate_returns,
            (&variants, &materials),
        );
        let equipment = EquipmentPlan::of(document, &graph.with_reworks(&reworks(&graph, &facts)));
        let splits = materials::split_plans(document, (&variants, &materials));
        let idle = near
            .iter()
            .filter(|id| is_station(id))
            .filter(|id| {
                // An Assembly needs every material near (ADR-0054 §3).
                assemblies.get(**id).is_none_or(|plan| {
                    plan.lines.iter().all(|line| {
                        line.suppliers
                            .iter()
                            .any(|s| near.contains(s.as_str()) && !is_station(s))
                    })
                })
            })
            .map(|id| (*id).to_owned())
            .collect();
        let sources = document
            .components()
            .iter()
            .filter_map(|c| {
                let name = c.params::<Source>()?.material()?.id();
                let material = materials::material_id(&materials, name)?;
                Some((c.id().to_owned(), (material, name.to_owned())))
            })
            .collect();
        let with_quality = sets_quality(&facts);
        let routes = route_tables(
            document,
            (&facts, with_quality),
            &takers,
            &gate_returns,
            (&variants, &materials),
        )?;
        let subscribers = status_subscribers(document, &facts, &takers);
        let crate::shifts::Prepared {
            plans: calendars,
            follows,
            absences,
        } = crate::shifts::prepare(document);
        let starts_off: BTreeSet<String> = follows
            .iter()
            .filter(|(_, follow)| follow.starts_off)
            .map(|(id, _)| id.clone())
            .collect();
        Ok(FlowShared {
            fill: fill::plan(document, &graph, &facts, (&variants, &materials)),
            recorded: recorded::plan(document),
            variants,
            idle,
            routes,
            takers,
            subscribers,
            returns,
            calendars,
            follows,
            absences,
            sources,
            assemblies,
            splits,
            releases: orders::plans(document),
            members: lines::plans(document),
            people: PeoplePlan::of(document, |id| starts_off.contains(id)),
            equipment,
        })
    }

    /// The variants, sorted: a [`VariantId`] is a position here. In a model with
    /// materials, those too.
    fn classes(document: &Document) -> Vec<(&'static str, Vec<String>)> {
        let mut classes = vec![(VARIANT, variant_names(document))];
        let materials = document.material_ids();
        if !materials.is_empty() {
            classes.push((MATERIAL, materials.into_iter().map(str::to_owned).collect()));
        }
        classes
    }

    /// A Sink has the materials that reach it, an Assembly those of its list and its
    /// product (ADR-0054 §7).
    fn classes_at(document: &Document, roles: &Roles) -> Vec<ClassesAt> {
        if document.material_ids().is_empty() {
            return Vec::new();
        }
        let facts = facts_of(document, roles);
        let env = env_of_conditions(document, &facts);
        vec![ClassesAt {
            dimension: MATERIAL,
            places: materials::at_each(document, &facts, env.as_ref()),
        }]
    }

    fn audit(document: &Document) -> Option<Box<dyn crate::run::Audit<FlowMessage>>> {
        crate::ordered::Together::of([
            crate::conserve::Conservation::of(document).map(|audit| Box::new(audit) as _),
            crate::ordered::Ordered::of(document).map(|audit| Box::new(audit) as _),
            crate::fill::AtStart::of(document).map(|audit| Box::new(audit) as _),
        ])
    }

    /// Its orders (ADR-0056 §5).
    fn groups(document: &Document) -> Vec<crate::run::ItemGroup> {
        orders::groups(document)
    }

    /// Each `ShiftCalendar`'s shifts that meet the run (ADR-0037 §8).
    fn calendars(document: &Document) -> Vec<crate::run::CalendarShifts> {
        crate::shifts::shifts(document)
    }

    /// The planned stops that count as a loss on the calendar a component follows
    /// (ADR-0041 §9).
    fn loss_stops(document: &Document, component: &Entry) -> Option<Vec<String>> {
        crate::shifts::loss_stops(document, component)
    }

    /// The kinds of stop of a station (ADR-0067), and after them the one of its stops of no
    /// kind, if `recorded` names it (ADR-0077 §7).
    fn own_stops(document: &Document, component: &Entry) -> Vec<OwnStop> {
        let kinds = stop_kinds(component).into_iter().flat_map(StopKinds::iter);
        let kinds = (0..NO_KIND).zip(kinds).map(|(place, kind)| OwnStop {
            place,
            name: kind.name().to_owned(),
            planned: kind.is_planned(),
        });
        let of_no_kind = recorded::names(document, component.id()).then(|| OwnStop {
            place: NO_KIND,
            name: NO_KIND_NAME.to_owned(),
            planned: false,
        });
        kinds.chain(of_no_kind).collect()
    }

    /// How many people a group has.
    fn people(component: &Entry) -> Option<u32> {
        component
            .params::<Operator>()
            .map(|operator| u32::from(operator.people()))
    }

    /// How many pieces an Equipment has.
    fn pieces(component: &Entry) -> Option<u32> {
        component
            .params::<Equipment>()
            .map(|equipment| u32::from(equipment.count()))
    }

    /// The equipment a station needs for each cycle (ADR-0069 §1).
    fn equipment(component: &Entry) -> Vec<EquipmentNeed> {
        kit_keys(component).map_or_else(Vec::new, KitKeys::needed)
    }

    /// The tasks of a station that people do (ADR-0068 §1).
    fn tasks(document: &Document, component: &Entry) -> Vec<TaskOfPeople> {
        people::tasks(document, component)
            .into_iter()
            .map(|(task, by)| TaskOfPeople {
                task,
                people: by.people(),
                groups: by.groups().iter().map(|g| g.id().to_owned()).collect(),
            })
            .collect()
    }

    /// The stations of a Line.
    fn members(document: &Document, component: &Entry) -> Vec<String> {
        let _ = document;
        component.params::<Line>().map_or_else(Vec::new, |line| {
            line.stations().iter().map(|s| s.id().to_owned()).collect()
        })
    }

    /// What an Assembly keeps beside its work places: the parts list of its product, whose
    /// first line is the main part (ADR-0054 §3).
    fn needs(document: &Document, component: &Entry) -> Vec<Need> {
        let Some(assembly) = component.params::<Assembly>() else {
            return Vec::new();
        };
        let made = assembly.produces().id();
        let variants = variant_names(document);
        let materials = Self::classes(document)
            .into_iter()
            .find(|(dimension, _)| *dimension == MATERIAL)
            .map_or_else(Vec::new, |(_, names)| names);
        let bom = document.products().iter().find(|p| p.id() == made);
        bom.map_or(&[][..], taktsim_model::Product::bom)
            .iter()
            .enumerate()
            .filter_map(|(position, line)| {
                let quantity = line.qty().get();
                let by_variant: BTreeMap<u16, u64> = line
                    .qty_by_variant()
                    .iter()
                    .filter_map(|(variant, count)| {
                        Some((index_of(&variants, variant.id())?, count.get()))
                    })
                    .collect();
                // The common number counts if a variant has none of its own.
                let common = (by_variant.len() < variants.len()).then_some(quantity);
                Some(Need {
                    dimension: MATERIAL,
                    class: index_of(&materials, line.material().id())?,
                    quantity,
                    places: by_variant.values().copied().chain(common).max()?,
                    by_variant,
                    main: position == 0,
                })
            })
            .collect()
    }

    fn improvements(document: &Document, component: &Entry) -> Vec<Improvement> {
        crate::improve::improvements(document, component)
    }

    fn fit_values(component: &Entry) -> Vec<FitValue> {
        crate::fit::values(component)
    }

    fn sends_back_to(component: &Entry) -> Option<String> {
        let to = component.params::<Inspection>()?.reworks_to()?;
        Some(to.id().to_owned())
    }

    fn capacity(component: &Entry) -> Option<u64> {
        let (capacity, _) = component.params::<crate::buffer::Buffer>()?.capacity();
        Some(capacity.get())
    }

    /// A Line is held up only on a takt, and changes over only with a `setup` (ADR-0058
    /// §5). A station has figures of its stops only with `stops` (ADR-0067 §6).
    fn needs_key(document: &Document, component: &Entry, kpi: Kpi) -> Option<&'static str> {
        match component.params::<Line>() {
            Some(line) => lines::needs_key(line, kpi),
            None => observed::station_needs(document, component, kpi),
        }
    }

    /// A calendar without planned stops is never in `planned_stop`, and a follower
    /// whose calendar has no stop that counts as a loss is never `stopped` (ADR-0041
    /// §5, §8).
    fn unreachable_states(
        document: &Document,
        component: &taktsim_model::Component,
    ) -> Vec<&'static str> {
        crate::shifts::unreachable_states(document, component)
    }

    /// A `split` on an edge draws for every part it sends (ADR-0023 §1); a split
    /// has at least two targets. Nothing else outside the components'
    /// parameters draws.
    fn draws_random(document: &Document) -> bool {
        document
            .flow()
            .iter()
            .any(|edge| edge.split().is_some_and(|shares| shares.len() >= 2))
    }

    /// `Arrive` and `Return` carry an item's variant, the notes a state or a
    /// variant's name, an inspection's decision its outcome (ADR-0035 §8), and
    /// everything else nothing (ADR-0025 §1). M6's status,
    /// offers, decisions and condition texts move no unit and state no state; an offer and
    /// a routing decision name the one they are about.
    fn read_message(message: &FlowMessage, facts: &mut dyn FnMut(MessageFact<'_>)) {
        match message {
            FlowMessage::Arrive(attrs) | FlowMessage::Return(attrs) => read_classes(attrs, facts),
            FlowMessage::MaterialName { id, name } => facts(class_name(MATERIAL, id.get(), name)),
            FlowMessage::Assembled {
                item,
                main,
                material,
            } => read_pieces((*item, 1), (*main, *material), facts),
            FlowMessage::Pieces {
                first,
                count,
                from,
                material,
            } => read_pieces((*first, *count), (*from, *material), facts),
            FlowMessage::OrderName { order, id } => facts(MessageFact::GroupName {
                group: *order,
                name: id,
            }),
            FlowMessage::Released { item, order } => facts(MessageFact::Grouped {
                item: item.as_u64(),
                group: *order,
            }),
            FlowMessage::MachineState(note) => facts(MessageFact::State {
                name: note.state.as_str(),
                in_progress: note.units_in_cycle,
            }),
            FlowMessage::SourceState(note) => facts(resting(note.state.as_str())),
            FlowMessage::VariantName { id, name } => facts(class_name(VARIANT, id.get(), name)),
            FlowMessage::RouteDecision(record) => facts(about(record.item)),
            FlowMessage::OfferOf(unit) => unit.item.into_iter().for_each(|item| facts(about(item))),
            FlowMessage::InspectionDecision(record) => facts(MessageFact::Outcome {
                name: record.outcome.as_str(),
                item: record.item.as_u64(),
            }),
            FlowMessage::CalendarState(note) => read_calendar(*note, facts),
            FlowMessage::LineState(state) => facts(resting(state.as_str())),
            FlowMessage::LineStop { station, begins } => facts(MessageFact::HeldUp {
                by: place_of(*station),
                begins: *begins,
            }),
            FlowMessage::CycleStarted { item, work } => facts(MessageFact::Started {
                item: item.as_u64(),
                work: *work,
            }),
            FlowMessage::TaktStarted => facts(MessageFact::TaktStarted),
            FlowMessage::StationStop { stop, step } => facts(MessageFact::Stop {
                stop: *stop,
                step: *step,
            }),
            FlowMessage::PersonState(note) => facts(person_fact(note)),
            FlowMessage::Equipment(message) => read_equipment(message, facts),
            FlowMessage::PeopleWanted { task, .. } => facts(wants(Some(*task))),
            FlowMessage::PeopleReleased { .. } => facts(wants(None)),
            FlowMessage::StationReport(report) => facts(MessageFact::Entry {
                waits: report.entry,
            }),
            FlowMessage::CycleDone { item } => facts(finished(*item)),
            FlowMessage::Changeover { from, to } => facts(change_over(*from, *to)),
            FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::SetupDone
            | FlowMessage::NextArrival
            | FlowMessage::Accept
            | FlowMessage::Decline
            | FlowMessage::Offer
            | FlowMessage::Withdraw
            | FlowMessage::Status(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::Pick
            | FlowMessage::CalendarTick
            | FlowMessage::OffBegins
            | FlowMessage::OffEnds
            | FlowMessage::ShiftName { .. }
            | FlowMessage::StopBegins
            | FlowMessage::StopEnds
            | FlowMessage::PlannedStopEdge { .. }
            | FlowMessage::PlannedStopName { .. }
            | FlowMessage::TaktOver
            | FlowMessage::ExitOpen { .. }
            | FlowMessage::Advance
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupTogether(_)
            | FlowMessage::SetupOver
            | FlowMessage::StepDone
            | FlowMessage::StartWork
            | FlowMessage::StopDue
            | FlowMessage::StopOver
            | FlowMessage::StationStopName { .. }
            | FlowMessage::PeopleDue
            | FlowMessage::PersonGoes { .. }
            | FlowMessage::PeopleReturn { .. }
            | FlowMessage::WalkOver { .. }
            | FlowMessage::PersonArrived { .. }
            | FlowMessage::PeopleLeft { .. }
            | FlowMessage::GroupWorks { .. }
            | FlowMessage::PresenceDue
            | FlowMessage::PeopleThere { .. } => {}
            FlowMessage::AtStart { item, attrs } => read_at_start(*item, attrs, facts),
        }
    }

    const MESSAGES: &'static [&'static str] = &[
        "failure",
        "repaired",
        "cycle_done",
        "setup_done",
        "next_arrival",
        "arrive",
        "accept",
        "decline",
        "offer",
        "withdraw",
        "machine_state",
        "source_state",
        "variant_name",
        "status",
        "offer_of",
        "return",
        "route_decision",
        "dispatch_decision",
        "edge_condition",
        "pick",
        "inspection_decision",
        "calendar_tick",
        "off_begins",
        "off_ends",
        "calendar_state",
        "shift_name",
        "changeover",
        "stop_begins",
        "stop_ends",
        "planned_stop_edge",
        "planned_stop_name",
        "material_name",
        "assembled",
        "pieces",
        "order_name",
        "released",
        "station_report",
        "takt_over",
        "exit_open",
        "advance",
        "line_state",
        "line_stop",
        "setup_wanted",
        "setup_together",
        "setup_over",
        "start_work",
        "cycle_started",
        "takt_started",
        "stop_due",
        "stop_over",
        "station_stop_name",
        "station_stop",
        "people_wanted",
        "people_released",
        "people_due",
        "person_goes",
        "people_return",
        "walk_over",
        "person_arrived",
        "people_left",
        "group_works",
        "person_state",
        "step_done",
        "equipment_wanted",
        "equipment_not_wanted",
        "equipment_due",
        "piece_goes",
        "equipment_given",
        "work_over",
        "part_of",
        "pieces_move",
        "piece_comes",
        "return_over",
        "piece_free",
        "piece_state",
        "presence_due",
        "people_there",
        "at_start",
        "has_at_start",
    ];

    /// The variant's name in snake case (ADR-0033 §1).
    fn message_name(message: &FlowMessage) -> &'static str {
        match message {
            FlowMessage::Failure => "failure",
            FlowMessage::Repaired => "repaired",
            FlowMessage::CycleDone { .. } => "cycle_done",
            FlowMessage::SetupDone => "setup_done",
            FlowMessage::NextArrival => "next_arrival",
            FlowMessage::Arrive(_) => "arrive",
            FlowMessage::Accept => "accept",
            FlowMessage::Decline => "decline",
            FlowMessage::Offer => "offer",
            FlowMessage::Withdraw => "withdraw",
            FlowMessage::MachineState(_) => "machine_state",
            FlowMessage::SourceState(_) => "source_state",
            FlowMessage::VariantName { .. } => "variant_name",
            FlowMessage::Status(_) => "status",
            FlowMessage::OfferOf(_) => "offer_of",
            FlowMessage::Return(_) => "return",
            FlowMessage::RouteDecision(_) => "route_decision",
            FlowMessage::DispatchDecision(_) => "dispatch_decision",
            FlowMessage::EdgeCondition { .. } => "edge_condition",
            FlowMessage::Pick => "pick",
            FlowMessage::InspectionDecision(_) => "inspection_decision",
            FlowMessage::CalendarTick => "calendar_tick",
            FlowMessage::OffBegins => "off_begins",
            FlowMessage::OffEnds => "off_ends",
            FlowMessage::CalendarState(_) => "calendar_state",
            FlowMessage::ShiftName { .. } => "shift_name",
            FlowMessage::Changeover { .. } => "changeover",
            FlowMessage::StopBegins => "stop_begins",
            FlowMessage::StopEnds => "stop_ends",
            FlowMessage::PlannedStopEdge { .. } => "planned_stop_edge",
            FlowMessage::PlannedStopName { .. } => "planned_stop_name",
            FlowMessage::MaterialName { .. } => "material_name",
            FlowMessage::Assembled { .. } => "assembled",
            FlowMessage::Pieces { .. } => "pieces",
            FlowMessage::OrderName { .. } => "order_name",
            FlowMessage::Released { .. } => "released",
            FlowMessage::CycleStarted { .. } => "cycle_started",
            FlowMessage::TaktStarted => "takt_started",
            FlowMessage::StationReport(_) => "station_report",
            FlowMessage::TaktOver => "takt_over",
            FlowMessage::ExitOpen { .. } => "exit_open",
            FlowMessage::Advance => "advance",
            FlowMessage::LineState(_) => "line_state",
            FlowMessage::LineStop { .. } => "line_stop",
            FlowMessage::SetupWanted { .. } => "setup_wanted",
            FlowMessage::SetupTogether(_) => "setup_together",
            FlowMessage::SetupOver => "setup_over",
            FlowMessage::StartWork => "start_work",
            FlowMessage::StopDue => "stop_due",
            FlowMessage::StopOver => "stop_over",
            FlowMessage::StationStopName { .. } => "station_stop_name",
            FlowMessage::StationStop { .. } => "station_stop",
            FlowMessage::PeopleWanted { .. } => "people_wanted",
            FlowMessage::PeopleReleased { .. } => "people_released",
            FlowMessage::PeopleDue => "people_due",
            FlowMessage::PersonGoes { .. } => "person_goes",
            FlowMessage::PeopleReturn { .. } => "people_return",
            FlowMessage::WalkOver { .. } => "walk_over",
            FlowMessage::PersonArrived { .. } => "person_arrived",
            FlowMessage::PeopleLeft { .. } => "people_left",
            FlowMessage::GroupWorks { .. } => "group_works",
            FlowMessage::PersonState(_) => "person_state",
            FlowMessage::PresenceDue => "presence_due",
            FlowMessage::PeopleThere { .. } => "people_there",
            FlowMessage::AtStart { .. } => "at_start",
            FlowMessage::StepDone => "step_done",
            FlowMessage::Equipment(message) => message.name(),
        }
    }
}

/// The keys of a Machine that a station has: its own, an Assembly's or a Split's.
fn machine_keys(component: &Entry) -> Option<&Machine> {
    component
        .params::<Machine>()
        .or_else(|| component.params::<Assembly>().map(Assembly::machine))
        .or_else(|| component.params::<Split>().map(Split::machine))
}

/// Whether units are worked on there: a Machine, an Assembly, a Split or an Inspection.
pub(crate) fn is_station(component: &Entry) -> bool {
    machine_keys(component).is_some() || component.params::<Inspection>().is_some()
}

/// The equipment a station needs and gives back, for a component of a type that can have
/// some (ADR-0069 §1).
pub(crate) fn kit_keys(component: &Entry) -> Option<&KitKeys> {
    match component.params::<Inspection>() {
        Some(inspection) => Some(inspection.kit()),
        None => machine_keys(component).map(Machine::kit),
    }
}

/// Checks what the stations say of equipment; the parts of an Assembly only if the flow
/// `holds`.
fn check_kits(
    document: &Document,
    graph: &Graph<'_>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    holds: bool,
    findings: &mut Findings,
) {
    let has_kits = document
        .components()
        .iter()
        .filter_map(kit_keys)
        .any(|keys| keys.references().next().is_some());
    if !has_kits {
        return;
    }
    let assemblies = if holds && findings.is_empty() {
        let materials: Vec<String> = document
            .material_ids()
            .into_iter()
            .map(str::to_owned)
            .collect();
        materials::plans(
            document,
            facts,
            env_of_conditions(document, facts).as_ref(),
            &gate_returns(document, &loops(document, graph, facts)),
            (&variant_names(document), &materials),
        )
    } else {
        BTreeMap::new()
    };
    let graph = graph.with_reworks(&reworks(graph, facts));
    kit::check(document, &graph, &assemblies, findings);
}

/// Whether a component is of a type that may have `stops`.
fn can_stop(component: &Entry) -> bool {
    machine_keys(component).is_some() || component.params::<Inspection>().is_some()
}

/// Whether a station stops by `mtbf` and `mttr`.
fn has_mtbf(component: &Entry) -> bool {
    match component.params::<Inspection>() {
        Some(inspection) => inspection.has_mtbf(),
        None => machine_keys(component).is_some_and(Machine::has_mtbf),
    }
}

/// The `stops` of a station, if it has them (ADR-0067 §1).
pub(crate) fn stop_kinds(component: &Entry) -> Option<&StopKinds> {
    match component.params::<Inspection>() {
        Some(inspection) => inspection.stops(),
        None => machine_keys(component)?.stops(),
    }
}

/// Who does each task of a station but its `stops`: its repair, its changeover or that of
/// its Line, and what people do in a cycle (ADR-0068 §1, §8).
pub(crate) fn tasks_beside_stops<'d>(
    document: &'d Document,
    component: &'d Entry,
) -> BTreeMap<StationTask, &'d By> {
    let machine = machine_keys(component);
    let (repair, by_hand) = match component.params::<Inspection>() {
        Some(inspection) => (inspection.repair_by(), Some(inspection.by_hand())),
        None => (
            machine.and_then(Machine::repair_by),
            machine.map(Machine::by_hand),
        ),
    };
    let of_its_line = || {
        let mut lines = document
            .components()
            .iter()
            .filter_map(Entry::params::<Line>);
        lines
            .find(|line| line.stations().iter().any(|s| s.id() == component.id()))
            .and_then(Line::setup)
    };
    let setup = machine
        .and_then(|machine| machine.setup().or_else(of_its_line))
        .and_then(Setup::by);
    repair
        .map(|by| (StationTask::Repair, by))
        .into_iter()
        .chain(setup.map(|by| (StationTask::Setup, by)))
        .chain(by_hand.into_iter().flat_map(ByHand::tasks))
        .collect()
}

/// The position of `name` in the sorted variant names.
fn position_of(variants: &[String], name: &str) -> Option<VariantId> {
    index_of(variants, name).map(VariantId::new)
}

/// The position of `name` in `sorted`, as an id of the trace.
fn index_of(sorted: &[String], name: &str) -> Option<u16> {
    sorted
        .binary_search_by(|v| v.as_str().cmp(name))
        .ok()
        .and_then(|index| u16::try_from(index).ok())
}

/// The ways back over a gate's split, which go into the return lane of their target
/// (ADR-0053 §1): each gate and where it sends a part back to.
fn gate_returns<'a>(
    document: &'a Document,
    parts: &[LoopPart<'a>],
) -> BTreeSet<(&'a str, &'a str)> {
    let mut returns = BTreeSet::new();
    for part in parts {
        for round in &part.rounds {
            for (edge, to) in part.splits_back(document, round) {
                for from in edge.from() {
                    if let Some(gate) = part.gates.get(from.id())
                        && round.contains(gate)
                    {
                        returns.insert((*gate, to.id()));
                    }
                }
            }
        }
    }
    returns
}

/// What the conditions of `document` can read, if it has any and they can be read: an
/// error in one is reported where it is written.
fn env_of_conditions(
    document: &Document,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
) -> Option<TypeEnv> {
    has_conditions(document)
        .then(|| condition_env(document, sets_quality(facts)).ok())
        .flatten()
}

/// The plan of each station with a declared rule, built from its facts: never from a
/// Machine's parameters (ADR-0023 §13).
fn taker_plans(
    document: &Document,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    variants: &[String],
) -> BTreeMap<String, Arc<TakerPlan>> {
    let mut plans = BTreeMap::new();
    for (station, rule) in document.control().dispatch() {
        let Some((_, stated)) = facts.get(station.id()) else {
            continue;
        };
        let mut plan = TakerPlan {
            rule: *rule,
            default_time: 0,
            times: BTreeMap::new(),
            per_variant: None,
            changes: BTreeMap::new(),
        };
        if let Some(times) = &stated.mean_time {
            plan.default_time = times.default.as_nanos();
            for name in variants {
                if let Some(id) = position_of(variants, name) {
                    plan.times.insert(id, times.of(name).as_nanos());
                }
            }
        }
        if let Some(setup) = &stated.setup {
            plan.per_variant = setup.per_variant.map(SimDuration::as_nanos);
            for ((from, to), mean) in &setup.matrix {
                if let (Some(from), Some(to)) =
                    (position_of(variants, from), position_of(variants, to))
                {
                    plan.changes.insert((from, to), mean.as_nanos());
                }
            }
        }
        plans.insert(station.id().to_owned(), Arc::new(plan));
    }
    plans
}

/// A split's pick: its shares as fractions, and their running sums.
fn split_pick(shares: Vec<f64>) -> Pick {
    let mut total = 0.0;
    let cumulative = shares
        .iter()
        .map(|share| {
            total += *share;
            total
        })
        .collect();
    Pick::Split { shares, cumulative }
}

/// How parts leave each component whose edges are not plain: a plain edge has no
/// `when`, no `split`, no status rule, no target with a rule and no way back into a
/// return lane, and keeps M5's path (ADR-0023 §3).
fn route_tables(
    document: &Document,
    (facts, with_quality): (&BTreeMap<&str, (&str, StationFacts)>, bool),
    takers: &BTreeMap<String, Arc<TakerPlan>>,
    gate_returns: &BTreeSet<(&str, &str)>,
    (variants, materials): (&Arc<Vec<String>>, &Arc<Vec<String>>),
) -> Result<BTreeMap<String, Arc<RouteTable>>, BuildError> {
    // Built at the first `when`: a model without one says nothing about conditions.
    let mut env: Option<TypeEnv> = None;
    let mut tables = BTreeMap::new();
    for (id, edges) in leaving_edges(document) {
        let plain = matches!(edges.as_slice(), [(edge, _)]
        if edge.when().is_none()
            && edge.split().is_none()
            && matches!(edge.choose(), None | Some(ChoiceRule::FirstFree))
            && edge.to().iter().all(|to| {
                !takers.contains_key(to.id()) && !gate_returns.contains(&(id, to.id()))
            }));
        if plain {
            continue;
        }
        let mut names: Vec<&str> = Vec::new();
        let mut table_edges = Vec::with_capacity(edges.len());
        let mut has_when = false;
        let mut has_split = false;
        for (edge, _) in &edges {
            let when = match (edge.when(), edge.when_written()) {
                (Some(expr), Some((text, _, path))) => {
                    has_when = true;
                    let env =
                        match env {
                            Some(ref env) => env,
                            None => env.insert(condition_env(document, with_quality).map_err(
                                |source| BuildError::Conditions {
                                    source: Box::new(source),
                                },
                            )?),
                        };
                    let condition =
                        Condition::new(expr, env).map_err(|error| BuildError::Condition {
                            path: path.clone(),
                            text: text.to_owned(),
                            source: Box::new(error),
                        })?;
                    Some((condition, expr.to_string()))
                }
                (Some(_) | None, Some(_) | None) => None,
            };
            let mut targets = Vec::with_capacity(edge.to().len());
            for to in edge.to() {
                let position = names.iter().position(|n| *n == to.id()).unwrap_or_else(|| {
                    names.push(to.id());
                    names.len() - 1
                });
                targets.push(position);
            }
            let pick = if let Some(shares) = edge.split() {
                has_split = true;
                split_pick(shares.iter().map(|(_, s)| s.as_fraction()).collect())
            } else if edge.to().len() == 1 {
                Pick::One
            } else {
                match edge.choose() {
                    None | Some(ChoiceRule::FirstFree) => Pick::FirstFree,
                    Some(ChoiceRule::Preferred) => Pick::Status(StatusRule::Preferred),
                    Some(ChoiceRule::ShortestQueue) => Pick::Status(StatusRule::ShortestQueue),
                    Some(ChoiceRule::LowestUtilization) => {
                        Pick::Status(StatusRule::LowestUtilization)
                    }
                }
            };
            table_edges.push(RouteEdge {
                when,
                targets,
                pick,
            });
        }
        let targets = names
            .iter()
            .map(|name| TargetPlan {
                taker: takers.get(*name).cloned(),
                places: facts
                    .get(name)
                    .and_then(|(_, stated)| stated.places)
                    .unwrap_or(1),
                returns: gate_returns.contains(&(id, *name)),
            })
            .collect();
        tables.insert(
            id.to_owned(),
            Arc::new(RouteTable {
                edges: table_edges,
                targets,
                has_when,
                has_split,
                variants: Arc::clone(variants),
                materials: Arc::clone(materials),
            }),
        );
    }
    Ok(tables)
}

/// Who hears from each target (ADR-0023 §5): each upstream that uses a status rule on
/// it, or each upstream if its rule is `minimum_setup`. A target that always has room
/// sends nothing.
fn status_subscribers(
    document: &Document,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    takers: &BTreeMap<String, Arc<TakerPlan>>,
) -> BTreeMap<String, Vec<String>> {
    let mut subscribers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for edge in document.flow() {
        let status_rule = matches!(
            edge.choose(),
            Some(ChoiceRule::Preferred | ChoiceRule::ShortestQueue | ChoiceRule::LowestUtilization)
        );
        for to in edge.to() {
            let reports = facts
                .get(to.id())
                .is_some_and(|(_, stated)| stated.status == StatusFact::Reports);
            let follows = takers
                .get(to.id())
                .is_some_and(|plan| plan.rule == DispatchRule::MinimumSetup);
            if reports && (status_rule || follows) {
                let list = subscribers.entry(to.id().to_owned()).or_default();
                for from in edge.from() {
                    if !list.iter().any(|known| known == from.id()) {
                        list.push(from.id().to_owned());
                    }
                }
            }
        }
    }
    subscribers
}

/// A message about `item` that changes nothing of it.
const fn about(item: ItemId) -> MessageFact<'static> {
    MessageFact::About {
        item: item.as_u64(),
    }
}

/// What a Source reaches with no station on the way, and the Sources.
fn near_sources<'d>(
    document: &'d Document,
    roles: &Roles,
    graph: &Graph<'d>,
    is_station: impl Fn(&str) -> bool,
) -> BTreeSet<&'d str> {
    let mut near = BTreeSet::new();
    for c in document.components() {
        if roles.ports(c.type_name()) == Some(Ports::Outlet) {
            near.insert(c.id());
            near.extend(graph.reached(c.id(), |id| !is_station(id)));
        }
    }
    near
}

/// A cycle of `item` ends.
const fn finished(item: ItemId) -> MessageFact<'static> {
    MessageFact::Finished {
        item: item.as_u64(),
    }
}

/// What a person of a group does now, and where.
fn person_fact(note: &PersonStateNote) -> MessageFact<'static> {
    MessageFact::Person {
        person: note.person,
        state: note.state.as_str(),
        at: note.at.map(|(station, task)| (place_of(station), task)),
    }
}

/// Of what stations and equipment tell each other, only where each piece is states anything.
fn read_equipment(message: &EquipmentMessage, facts: &mut dyn FnMut(MessageFact<'_>)) {
    if let EquipmentMessage::State(note) = message {
        facts(piece_fact(note));
    }
}

/// What a piece of equipment does now, and which unit has it.
fn piece_fact(note: &PieceStateNote) -> MessageFact<'static> {
    MessageFact::Piece {
        piece: note.piece,
        state: note.state.as_str(),
        item: note.unit.map(ItemId::as_u64),
    }
}

const fn change_over(from: VariantId, to: VariantId) -> MessageFact<'static> {
    MessageFact::Change {
        dimension: VARIANT,
        from: from.get(),
        to: to.get(),
    }
}

/// The task a station needs people for from now on.
const fn wants(task: Option<StationTask>) -> MessageFact<'static> {
    MessageFact::Wants { task }
}

fn place_of(id: ComponentId) -> u32 {
    u32::try_from(id.index()).unwrap_or(u32::MAX)
}

/// The units a Split makes of one: `count` from `first` on, each of the material. Also the
/// one unit that an Assembly makes of its main part.
fn read_pieces(
    (first, count): (ItemId, u32),
    (from, material): (ItemId, MaterialId),
    facts: &mut dyn FnMut(MessageFact<'_>),
) {
    for nth in 0..u64::from(count) {
        facts(MessageFact::Assembled {
            item: first.as_u64().saturating_add(nth),
            main: from.as_u64(),
            dimension: MATERIAL,
            value: material.get(),
        });
    }
}

/// What a unit at the start is.
fn read_at_start(item: ItemId, attrs: &ItemAttrs, facts: &mut dyn FnMut(MessageFact<'_>)) {
    let item = item.as_u64();
    facts(MessageFact::ClassOf {
        item,
        dimension: VARIANT,
        value: attrs.variant.get(),
    });
    if let Some(material) = attrs.material {
        facts(MessageFact::ClassOf {
            item,
            dimension: MATERIAL,
            value: material.get(),
        });
    }
}

/// The variant and the material of a unit that arrives.
fn read_classes(attrs: &ItemAttrs, facts: &mut dyn FnMut(MessageFact<'_>)) {
    facts(MessageFact::Class {
        dimension: VARIANT,
        value: attrs.variant.get(),
    });
    if let Some(material) = attrs.material {
        facts(MessageFact::Class {
            dimension: MATERIAL,
            value: material.get(),
        });
    }
}

/// The KPIs that have another name since taktsim 0.4: the old one, then the new. A model
/// with an old name does not load, and the error names the new one; a stored result with
/// an old name is read under the new one (ADR-0056 §5).
///
/// ```
/// let registry = taktsim_components::standard()?;
/// for (old, new) in taktsim_components::RENAMED_KPIS {
///     assert!(registry.kpis().all(|(name, _, _)| name != old));
///     assert!(registry.kpis().any(|(name, _, _)| name == new));
/// }
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
pub const RENAMED_KPIS: [(&str, &str); 3] = [
    ("completion", "order_completion"),
    ("lateness", "order_lateness"),
    ("on_time", "order_on_time"),
];

/// The standard catalog of production components: Source, Machine, Assembly, Buffer, Sink,
/// Inspection, `ShiftCalendar`, Line, Operator and Equipment, and the KPIs of spec §4 as ADR-0025 §2 and ADR-0035 §8 settle them. The schema generator calls it, so it picks up every
/// registered type with no list of its own.
///
/// # Errors
///
/// A [`CatalogError`] only if a type here broke a catalog rule, which the tests
/// rule out.
///
/// ```
/// let registry = taktsim_components::standard()?;
/// assert_eq!(
///     registry.catalog().types().collect::<Vec<_>>(),
///     [
///         "Assembly", "Buffer", "Equipment", "Inspection", "Line", "Machine",
///         "Operator", "ShiftCalendar", "Sink", "Source", "Split",
///     ]
/// );
/// assert_eq!(
///     registry.catalog().observables().collect::<Vec<_>>(),
///     [
///         "held", "inspected", "lead_time", "oee", "order_completion", "order_lateness",
///         "order_lead_time", "order_on_time", "order_on_time_in_full", "order_scrapped",
///         "order_status", "outcome_shares", "setup_share", "setups", "state_shares",
///         "stop_length", "stop_share", "stops", "throughput", "utilization", "wip",
///     ]
/// );
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
pub fn standard() -> Result<Registry<Flow>, CatalogError> {
    let throughput =
        Signature::new(Arity::Exactly(1), Type::Quantity(Dimension::Rate)).accepting(["Sink"]);
    let lead_time =
        Signature::new(Arity::Exactly(1), Type::Quantity(Dimension::Time)).accepting(["Sink"]);
    let wip = Signature::new(Arity::AtLeast(0), Type::Number).accepting([
        "Assembly",
        "Buffer",
        "Inspection",
        "Machine",
        "Split",
    ]);
    let held = Signature::new(Arity::Exactly(1), Type::Number).accepting(["Source"]);
    let stop_share = Signature::new(Arity::Exactly(1), Type::Number).accepting([
        "Assembly",
        "Inspection",
        "Line",
        "Machine",
        "Split",
    ]);
    let stop_length = Signature::new(Arity::Exactly(1), Type::Quantity(Dimension::Time))
        .accepting(["Assembly", "Inspection", "Machine", "Split"]);
    let state_shares = Signature::new(Arity::AtLeast(1), Type::Number).accepting([
        "Assembly",
        "Inspection",
        "Line",
        "Machine",
        "Operator",
        "Equipment",
        "ShiftCalendar",
        "Source",
        "Split",
    ]);
    let stations = || {
        Signature::new(Arity::Exactly(1), Type::Number).accepting([
            "Assembly",
            "Inspection",
            "Machine",
            "Split",
        ])
    };
    let change_over = || {
        Signature::new(Arity::Exactly(1), Type::Number)
            .accepting(["Assembly", "Line", "Machine", "Split"])
    };
    let inspected = Signature::new(Arity::Exactly(1), Type::Number).accepting(["Inspection"]);
    let outcome_shares = Signature::new(Arity::Exactly(1), Type::Number).accepting(["Inspection"]);
    let of_orders = |unit: Type| Signature::new(Arity::Exactly(0), unit);
    let seconds = || of_orders(Type::Quantity(Dimension::Time));
    let registry = Registry::new()
        .with::<Source>()?
        .with::<Machine>()?
        .with::<Assembly>()?
        .with::<Split>()?
        .with::<Buffer>()?
        .with::<Sink>()?
        .with::<Inspection>()?
        .with::<ShiftCalendar>()?
        .with::<Line>()?
        .with::<Operator>()?
        .with::<Equipment>()?
        .with_kpi("throughput", throughput, Kpi::Deliveries)?
        .with_kpi("lead_time", lead_time, Kpi::Transit)?
        .with_kpi("wip", wip, Kpi::Occupancy)?
        .with_kpi("held", held, Kpi::AwaitingRelease)?
        .with_kpi("state_shares", state_shares, Kpi::StateShares)?
        .with_kpi("utilization", stations(), Kpi::InProgress)?
        .with_kpi("inspected", inspected, Kpi::Outcomes)?
        .with_kpi("outcome_shares", outcome_shares, Kpi::OutcomeShares)?
        .with_kpi("oee", stations(), Kpi::Oee)?
        .with_kpi("setup_share", change_over(), Kpi::ChangeoverShare)?
        .with_kpi("setups", change_over(), Kpi::Changeovers)?
        .with_kpi("stop_share", stop_share, Kpi::HeldUpShare)?
        .with_kpi("stops", stations(), Kpi::Stops)?
        .with_kpi("stop_length", stop_length, Kpi::StopLengths)?
        .with_kpi("order_status", of_orders(Type::Number), Kpi::GroupStatuses)?
        .with_kpi("order_on_time", of_orders(Type::Number), Kpi::GroupsOnTime)?
        .with_kpi(
            "order_on_time_in_full",
            of_orders(Type::Number),
            Kpi::GroupsOnTimeInFull,
        )?
        .with_kpi("order_lateness", seconds(), Kpi::GroupLateness)?
        .with_kpi("order_completion", seconds(), Kpi::GroupCompletion)?
        .with_kpi("order_lead_time", seconds(), Kpi::GroupLeadTime)?
        .with_kpi("order_scrapped", of_orders(Type::Number), Kpi::GroupLosses)?;
    Ok(RENAMED_KPIS
        .into_iter()
        .fold(registry, |registry, (old, new)| {
            registry.with_renamed_kpi(old, new)
        }))
}

/// The JSON Schema of a model of the standard catalog: the bytes of
/// `schemas/model/<format>.json`, once written with [`Json::to_pretty`] and a
/// line end. `taktsim schema` and the schema generator print this one value.
///
/// # Errors
///
/// As [`standard`].
///
/// ```
/// let schema = taktsim_components::standard_schema()?;
/// assert_eq!(schema["properties"]["format"]["const"], "1.0");
/// assert!(schema["$defs"]["Component"].as_object().is_some());
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
pub fn standard_schema() -> Result<Json, CatalogError> {
    let registry = standard()?;
    let catalog = registry.catalog();
    // The types named from the catalog too, so the description cannot fall
    // behind it.
    let types: Vec<&str> = catalog.types().collect();
    let description = format!(
        "A taktsim model of the standard production catalog: {}. Generated from \
         the Rust types; do not edit.",
        types.join(", ")
    );
    Ok(model_schema(catalog).with("description", &description.as_str()))
}

const fn class_name<'a>(dimension: &'static str, value: u16, name: &'a str) -> MessageFact<'a> {
    MessageFact::ClassName {
        dimension,
        value,
        name,
    }
}

/// What a calendar's note states: its state, and the shift it is in.
fn read_calendar(note: CalendarStateNote, facts: &mut dyn FnMut(MessageFact<'_>)) {
    facts(resting(note.state().as_str()));
    facts(MessageFact::Shift {
        number: note.shift().map(|shift| shift.number),
    });
}

/// The state of a component that works on no unit.
const fn resting(name: &'static str) -> MessageFact<'static> {
    MessageFact::State {
        name,
        in_progress: 0,
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, Loader};

    use super::{Domain, Flow};

    /// The bound on the lane of each of `ids`, in a line of these components and flow.
    fn bounds(components: &str, flow: &str, ids: &[&str]) -> Vec<Option<u64>> {
        let source = "- {id: source, type: Source}\n";
        bounds_with("", &format!("{source}{components}"), flow, ids)
    }

    /// The same with these sections of materials and products, and the Sources given.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn bounds_with(lists: &str, components: &str, flow: &str, ids: &[&str]) -> Vec<Option<u64>> {
        let registry = crate::standard().unwrap();
        let text = format!(
            "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
             {lists}components:\n- {{id: sink, type: Sink}}\n{components}\nflow: {flow}\n"
        );
        let model = Loader::new(registry.catalog())
            .load_str(&text, Format::Yaml)
            .unwrap();
        let shared = Flow::prepare(model.document(), registry.roles()).unwrap();
        ids.iter().map(|id| shared.return_bound(id)).collect()
    }

    /// ADR-0053 §3: the places of the loop where new parts enter it only at its one
    /// return target, none elsewhere, and 0 at a station no way back goes to.
    #[test]
    fn a_lane_is_bounded_where_new_parts_enter_only_at_the_return_target() {
        let weld = "- {id: weld, type: Machine, cycle_time: 1min, capacity: 2 parts}\n\
                    - {id: buf, type: Buffer, capacity: 3 parts}\n";
        let qc = |to: &str| {
            format!(
                "- {{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 5%, rework_to: {to}}}"
            )
        };
        let ids = ["weld", "qc"];
        // 2 + 3 + 1 places.
        assert_eq!(
            bounds(
                &format!("{weld}{}", qc("weld")),
                "[[source, weld, buf, qc, sink]]",
                &ids
            ),
            [Some(6), Some(0)]
        );
        // New parts enter at `qc`: `weld` is a bench.
        assert_eq!(
            bounds(
                &format!("{weld}{}", qc("weld")),
                "[[source, qc, sink], [weld, buf, qc]]",
                &ids
            ),
            [None, Some(0)]
        );
        // Two return targets in one loop.
        let two = format!(
            "- {{id: cut, type: Machine, cycle_time: 1min}}\n{weld}{}\n\
             - {{id: last, type: Inspection, inspection_time: 1min, rework_rate: 5%, rework_to: cut}}",
            qc("weld")
        );
        assert_eq!(
            bounds(
                &two,
                "[[source, cut, weld, buf, qc, last, sink]]",
                &["cut", "weld", "last"]
            ),
            [None, None, Some(0)]
        );
    }

    /// ADR-0054 §3: an Assembly keeps parts beside its work places, which C does not
    /// count, so a lane that goes back past it has no bound. One back to it has.
    #[test]
    fn a_lane_back_past_an_assembly_has_no_bound() {
        let lists = "materials: [{id: bottle, unit: parts}]\n\
                     products: [{id: carton, bom: [{material: bottle, qty: 6 parts}]}]\n";
        let line = |to: &str| {
            format!(
                "- {{id: source, type: Source, material: bottle}}\n\
                 - {{id: label, type: Machine, cycle_time: 1min}}\n\
                 - {{id: pack, type: Assembly, produces: carton, cycle_time: 1min}}\n\
                 - {{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 5%, rework_to: {to}}}"
            )
        };
        let ids = ["label", "pack"];
        let past = "[[source, label], {from: label, to: pack, when: \"material == 'bottle'\"}, \
                    {from: label, to: qc}, [pack, qc, sink]]";
        assert_eq!(
            bounds_with(lists, &line("label"), past, &ids),
            [None, Some(0)]
        );
        assert_eq!(
            bounds_with(
                lists,
                &line("pack"),
                "[[source, label, pack, qc, sink]]",
                &ids
            ),
            [Some(0), Some(2)]
        );
    }
    /// ADR-0055 §3: one place at a Split can stand for many pieces, so a lane of a loop
    /// through one has no bound, also with no Assembly in it.
    #[test]
    fn a_lane_of_a_loop_through_a_split_has_no_bound() {
        let lists = "materials: [{id: a, unit: parts}, {id: b, unit: parts}]\n";
        let split = |id: &str, takes: &str, gives: &str| {
            format!(
                "- {{id: {id}, type: Split, takes: {takes}, cycle_time: 1min, \
                 gives: [{{material: {gives}, qty: 3 parts}}]}}\n"
            )
        };
        let line = format!(
            "- {{id: source, type: Source, material: a}}\n\
             - {{id: wash, type: Machine, cycle_time: 1min}}\n{}{}\
             - {{id: qc, type: Inspection, inspection_time: 1min, rework_rate: 5%, rework_to: wash}}",
            split("cut", "a", "b"),
            split("trim", "b", "a"),
        );
        assert_eq!(
            bounds_with(
                lists,
                &line,
                "[[source, wash, cut, trim, qc, sink]]",
                &["wash", "cut"]
            ),
            [None, Some(0)]
        );
    }
}
