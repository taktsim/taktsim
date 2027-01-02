//! From document to run (ADR-0022 §2). Nothing here is about factories: a
//! [`Domain`] brings its messages and what spans a document, a
//! [`ComponentType`] says how to build one behaviour, and a [`Registry`] holds
//! them, filled by one call per type. So a type cannot be readable but not
//! runnable, and M7 and M12 are written against one way to run.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Read, Write};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use taktsim_core::random::DistributionError;
use taktsim_core::{
    Component as Behaviour, ComponentId, Engine, EngineConfig, EngineError, ItemCounts, RunError,
    RunLimits, RunOutcome, RunSummary, TraceRecord, TraceSink, Violation,
};
use taktsim_model::expr::{EnvError, ExprError, Signature};
use taktsim_model::{
    Catalog, CatalogError, Component as Entry, ComponentParams, Document, FieldPath, Findings,
    Json, LoadErrors, Model, RoutingWords, Segment,
};
use taktsim_trace::{
    Header, ModelHash, ReplayError, ReplayReport, Summary, SystemHash, TraceMessage, TraceReader,
    TraceWriter, WriteError, replay,
};
use taktsim_units::SimTime;

use crate::flow::IdealTime;

/// A family of components with their messages (`Flow` for production lines; a
/// later domain brings its own).
///
/// ```
/// use taktsim_components::{BuildError, Domain, Flow, MessageFact, Roles};
/// use taktsim_model::{Document, Findings};
///
/// /// Flow's messages, with no rules of its own.
/// struct Lax;
///
/// impl Domain for Lax {
///     type Message = taktsim_components::FlowMessage;
///     type Shared = ();
///     type Facts = ();
///     const PACKAGE: &'static str = "lax";
///     const PACKAGE_VERSION: &'static str = "1.0.0";
///     fn check(_: &Document, _: &Roles, _: &mut Findings) {}
///     fn prepare(_: &Document, _: &Roles) -> Result<(), BuildError> { Ok(()) }
///     fn draws_random(_: &Document) -> bool { false }
///     fn read_message(_: &Self::Message, _: &mut dyn FnMut(MessageFact<'_>)) {}
///     const MESSAGES: &'static [&'static str] = Flow::MESSAGES;
///     fn message_name(message: &Self::Message) -> &'static str { Flow::message_name(message) }
/// }
///
/// let _ = taktsim_components::Registry::<Lax>::new();
/// let _ = std::marker::PhantomData::<Flow>;
/// ```
pub trait Domain: 'static {
    /// The messages of its components.
    type Message: TraceMessage;
    /// What every builder reads, such as the model's variants.
    type Shared;
    /// What a component type states about one component, for what spans a
    /// document: a rule on a type that does not state what it needs is an error
    /// at load (ADR-0023 §13).
    type Facts: Default;

    /// The routing words this domain honours (ADR-0023 §2). A word it does not is
    /// an unknown key in its models and absent from its schema.
    const ROUTING: RoutingWords = RoutingWords::NONE;

    /// Whether this domain honours the `shifts` section (ADR-0037 §1). Where it does
    /// not, `shifts` is an unknown key and absent from its schema.
    const SHIFTS: bool = false;

    /// Whether this domain honours the `materials` and `products` sections (ADR-0054
    /// §1). Where it does not, they are unknown keys and absent from its schema.
    const MATERIALS: bool = false;

    /// Whether this domain honours the `orders` section (ADR-0056 §1). Where it does
    /// not, it is an unknown key and absent from its schema.
    const ORDERS: bool = false;

    /// Whether this domain honours the `fill` section (ADR-0076 §1). Where it does not, it
    /// is an unknown key and absent from its schema.
    const FILL: bool = false;

    /// Whether this domain honours the `recorded` section (ADR-0077 §1). Where it does not,
    /// it is an unknown key and absent from its schema.
    const RECORDED: bool = false;

    /// The package's name, in every run's provenance and run id (ADR-0024 §6):
    /// the name before the `/` in its message format.
    const PACKAGE: &'static str;
    /// The package's version, usually `env!("CARGO_PKG_VERSION")`. A package
    /// that changes what its components do gets a new version, and so new run
    /// ids, even when its message format stays.
    const PACKAGE_VERSION: &'static str;

    /// What it checks across a document, reported at a place and field path.
    /// Run at load time, and again when building.
    fn check(document: &Document, roles: &Roles<Self::Facts>, findings: &mut Findings);

    /// What every builder of `document` reads.
    ///
    /// # Errors
    ///
    /// A [`BuildError`] with the field path of what cannot be prepared.
    fn prepare(document: &Document, roles: &Roles<Self::Facts>)
    -> Result<Self::Shared, BuildError>;

    /// Whether a run of `document` draws random numbers for what no single
    /// component's parameters state, such as a split on an edge (ADR-0024 §5).
    /// Required, so a domain must answer for it.
    fn draws_random(document: &Document) -> bool;

    /// What a message states for the KPIs (ADR-0025 §1), through a callback, since one
    /// message can state several facts: a later item has a variant, a product and a
    /// material at once. Required, and a domain should match every message without
    /// `_`, so a new message does not compile until it answers.
    fn read_message(message: &Self::Message, facts: &mut dyn FnMut(MessageFact<'_>));

    /// Every name [`message_name`](Self::message_name) can give, so a trace
    /// query's filter can be checked before a trace is read (ADR-0033 §2).
    const MESSAGES: &'static [&'static str];

    /// A message's name in a trace query, one of [`MESSAGES`](Self::MESSAGES).
    /// Required, and a domain should match every message without `_`, so a new
    /// message does not compile until it is named.
    fn message_name(message: &Self::Message) -> &'static str;

    /// The classes of each dimension of `document`, by name, in the order of their
    /// ids, for what is measured per class against a component's own times
    /// (ADR-0039 §3). By default none.
    #[must_use]
    fn classes(document: &Document) -> Vec<(&'static str, Vec<String>)> {
        let _ = document;
        Vec::new()
    }

    /// The dimensions in which not every class can be at every component, such as a
    /// material: what gets a row per class where (ADR-0054 §7). By default none.
    #[must_use]
    fn classes_at(document: &Document, roles: &Roles<Self::Facts>) -> Vec<ClassesAt> {
        let _ = (document, roles);
        Vec::new()
    }

    /// A check of its own on every record of a run, for what the engine cannot know,
    /// such as conservation per material (ADR-0054 §5). It runs with the checks of
    /// [`RunOptions`]. By default none.
    #[must_use]
    fn audit(document: &Document) -> Option<Box<dyn Audit<Self::Message>>> {
        let _ = document;
        None
    }

    /// The groups of items that `document` asks for, such as its orders, in the order of
    /// their numbers in a trace (ADR-0056 §5). By default none.
    #[must_use]
    fn groups(document: &Document) -> Vec<ItemGroup> {
        let _ = document;
        Vec::new()
    }

    /// The shifts of each calendar of `document` that meet its run, for the result's
    /// `shifts` block (ADR-0037 §8). By default none: a domain without calendars has
    /// no shifts.
    #[must_use]
    fn calendars(document: &Document) -> Vec<CalendarShifts> {
        let _ = document;
        Vec::new()
    }

    /// The names of the planned stops that count as a loss in OEE on the calendar
    /// `component` follows, each once, in the calendar's order; `None` when it follows
    /// no calendar with planned stops: what a comparison of its OEE states it assumes
    /// (ADR-0041 §9). By default `None`.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let sink = &model.document().components()[1];
    /// assert_eq!(Flow::loss_stops(model.document(), sink), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn loss_stops(document: &Document, component: &Entry) -> Option<Vec<String>> {
        let _ = (document, component);
        None
    }

    /// The kinds of stop `component` has of its own, in the order of their positions in a
    /// trace, such as a jam and a tool change (ADR-0067 §6). By default none.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components:\n\
    ///      - {id: source, type: Source}\n\
    ///      - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: tool, every: {cycles: 50}, duration: 6min, planned: true}]}\n\
    ///      - {id: sink, type: Sink}\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let stops = Flow::own_stops(model.document(), &model.document().components()[1]);
    /// assert_eq!((stops[0].name.as_str(), stops[0].planned), ("tool", true));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn own_stops(document: &Document, component: &Entry) -> Vec<OwnStop> {
        let _ = (document, component);
        Vec::new()
    }

    /// How many people `component` has, if it is a group of people (ADR-0068): its
    /// `state_shares` are then shares of the time of all of them. By default none.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components:\n\
    ///      - {id: source, type: Source}\n\
    ///      - {id: cut, type: Machine, cycle_time: 1min, mtbf: 8h, mttr: 6min, repair_by: fitters}\n\
    ///      - {id: fitters, type: Operator, people: 2}\n\
    ///      - {id: sink, type: Sink}\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let components = model.document().components();
    /// assert_eq!((Flow::people(&components[2]), Flow::people(&components[1])), (Some(2), None));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn people(component: &Entry) -> Option<u32> {
        let _ = component;
        None
    }

    /// How many pieces `component` has, if it is equipment that others share (ADR-0069): its
    /// `state_shares` are then shares of the time of all of them. By default none.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components:\n\
    ///      - {id: source, type: Source}\n\
    ///      - {id: pick, type: Machine, cycle_time: 1min, uses: gripper}\n\
    ///      - {id: gripper, type: Equipment, count: 1}\n\
    ///      - {id: sink, type: Sink}\n\
    ///      flow: [[source, pick, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let components = model.document().components();
    /// assert_eq!((Flow::pieces(&components[2]), Flow::pieces(&components[1])), (Some(1), None));
    /// assert_eq!(Flow::equipment(&components[1])[0].equipment, "gripper");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn pieces(component: &Entry) -> Option<u32> {
        let _ = component;
        None
    }

    /// The equipment of which `component` needs a piece for each cycle (ADR-0069 §1). By
    /// default none; the example is at [`Domain::pieces`].
    #[must_use]
    fn equipment(component: &Entry) -> Vec<EquipmentNeed> {
        let _ = component;
        Vec::new()
    }

    /// The tasks of `component` that people do, with who does them (ADR-0068 §1). By
    /// default none.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components:\n\
    ///      - {id: source, type: Source}\n\
    ///      - {id: cut, type: Machine, cycle_time: 1min, mtbf: 8h, mttr: 6min, repair_by: fitters}\n\
    ///      - {id: fitters, type: Operator, people: 2}\n\
    ///      - {id: sink, type: Sink}\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let tasks = Flow::tasks(model.document(), &model.document().components()[1]);
    /// assert_eq!((tasks[0].people, tasks[0].groups.as_slice()), (1, &["fitters".to_owned()][..]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn tasks(document: &Document, component: &Entry) -> Vec<TaskOfPeople> {
        let _ = (document, component);
        Vec::new()
    }

    /// The components that `component` is made of, by id, in its own order, such as the
    /// stations of a line: what can hold it up (ADR-0057 §6). By default none.
    #[must_use]
    fn members(document: &Document, component: &Entry) -> Vec<String> {
        let _ = (document, component);
        Vec::new()
    }

    /// The key without which `kpi` says nothing of `component`, though its type is one the
    /// KPI takes, such as the changeovers of a line that makes none (ADR-0058 §5): then a
    /// result has no row of it, and the domain's check refuses it as an observable. By
    /// default none.
    #[must_use]
    fn needs_key(document: &Document, component: &Entry, kpi: Kpi) -> Option<&'static str> {
        let _ = (document, component, kpi);
        None
    }

    /// The states of `component` that no run of `document` can enter, by name, beyond
    /// `off` for a component on no calendar, which every domain drops: a `state_shares`
    /// row lists only the states a run can reach (ADR-0041 §5, §8). By default none.
    #[must_use]
    fn unreachable_states(document: &Document, component: &Entry) -> Vec<&'static str> {
        let _ = (document, component);
        Vec::new()
    }

    /// What `component` must have beside its work places before it begins an item, such as
    /// the parts of an assembly: what it can be waiting for (ADR-0061 §4). By default
    /// none: it begins with any item it takes.
    #[must_use]
    fn needs(document: &Document, component: &Entry) -> Vec<Need> {
        let _ = (document, component);
        Vec::new()
    }

    /// Where `component` sends items back to outside the flow's edges, by id, such as an
    /// inspection for rework: a component that nothing else reaches waits for those (ADR-0061
    /// §4). By default nowhere.
    #[must_use]
    fn sends_back_to(component: &Entry) -> Option<String> {
        let _ = component;
        None
    }

    /// What of `component` could be made a little better: each value a plant can work on, one
    /// step better, and the rows of a run that show what it costs today (ADR-0071 §2). By
    /// default nothing.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Json, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 50s}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let better = Flow::improvements(model.document(), &model.document().components()[1]);
    /// assert_eq!((better[0].what, &better[0].values[0].to), ("cycle_time", &Json::from("45s")));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn improvements(document: &Document, component: &Entry) -> Vec<Improvement> {
        let _ = (document, component);
        Vec::new()
    }

    /// The values of `component` that `calibrate` may fit to measured data (ADR-0073 §1), each
    /// with the numbers in it that change. By default none.
    ///
    /// ```
    /// use taktsim_components::{Domain, Flow};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 50s}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let values = Flow::fit_values(&model.document().components()[1]);
    /// assert_eq!(values[0].path, ["cycle_time"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    fn fit_values(component: &Entry) -> Vec<FitValue> {
        let _ = component;
        Vec::new()
    }

    /// How many items `component` can hold, for one that only stores them, such as a
    /// buffer: when it is full, what gives to it waits (ADR-0061 §4). By default `None`.
    #[must_use]
    fn capacity(component: &Entry) -> Option<u64> {
        let _ = component;
        None
    }
}

/// A value of a component that may be fitted ([`Domain::fit_values`]).
///
/// ```
/// use taktsim_components::{FitNumber, FitPart, FitValue};
/// use taktsim_model::Json;
///
/// let part = FitPart { path: vec![], number: FitNumber::Time("50s".parse()?) };
/// let value = FitValue { path: vec!["cycle_time".into()], from: Json::from("50s"), parts: vec![part], shape: None };
/// assert_eq!(value.parts.len(), 1);
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct FitValue {
    /// The keys from the component to the value, as an override names it.
    pub path: Vec<String>,
    /// The value, as the normalized model has it.
    pub from: Json,
    /// The numbers in it that change, all by one factor.
    pub parts: Vec<FitPart>,
    /// For the number that gives a distribution its shape: which one, and whether the stop
    /// waits for people, so that measured lengths are not those of the distribution.
    pub shape: Option<(FitShape, bool)>,
}

/// One number of a [`FitValue`] that changes.
///
/// ```
/// use taktsim_components::{FitNumber, FitPart, FitStep};
///
/// let mean = FitPart { path: vec![FitStep::Key("mean".into())], number: FitNumber::Time("50s".parse()?) };
/// assert_eq!(mean.number.to_string(), "50s");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct FitPart {
    /// The way from the value to the number; empty if the value is the number.
    pub path: Vec<FitStep>,
    /// The number today.
    pub number: FitNumber,
}

/// One step into a value.
///
/// ```
/// use taktsim_components::FitStep;
///
/// assert_ne!(FitStep::Key("0".into()), FitStep::Index(0));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FitStep {
    /// The entry of a mapping with this key.
    Key(String),
    /// The item of a list, from 0.
    Index(usize),
}

/// A number that a fit changes.
///
/// ```
/// assert_eq!(taktsim_components::FitNumber::Count(500).to_string(), "500");
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FitNumber {
    /// A time.
    Time(taktsim_units::SimDuration),
    /// A whole number, such as of cycles between two stops.
    Count(u64),
    /// A share of units, up to 100 %.
    Share(taktsim_units::Ratio),
    /// A number without a unit, such as a distribution's `sigma`.
    Plain(f64),
}

impl std::fmt::Display for FitNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Time(time) => time.fmt(f),
            Self::Count(count) => count.fmt(f),
            Self::Share(share) => share.fmt(f),
            Self::Plain(number) => number.fmt(f),
        }
    }
}

/// A distribution with a number for its shape.
///
/// ```
/// assert_ne!(taktsim_components::FitShape::Gamma, taktsim_components::FitShape::Weibull);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitShape {
    /// Its `sigma`.
    LogNormal,
    /// Its `cv`.
    Gamma,
    /// Its `shape`.
    Weibull,
}

/// A small improvement of one component ([`Domain::improvements`]).
///
/// ```
/// use taktsim_components::{ImprovedValue, Improvement};
/// use taktsim_model::Json;
///
/// let quicker = ImprovedValue { path: vec!["cycle_time".into()], from: Json::from("50s"), to: Json::from("45s") };
/// let better = Improvement { what: "cycle_time", of: None, values: vec![quicker], evidence: vec![] };
/// assert_eq!(better.values.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Improvement {
    /// What gets better, by the key of the model that states it: `cycle_time`, `people`.
    pub what: &'static str,
    /// Which of several, such as the name of a kind of stop.
    pub of: Option<String>,
    /// The values that change together, at least one.
    pub values: Vec<ImprovedValue>,
    /// The rows of a result that show what it costs today.
    pub evidence: Vec<Evidence>,
}

/// One value of an [`Improvement`].
///
/// ```
/// use taktsim_components::ImprovedValue;
/// use taktsim_model::Json;
///
/// let one_more = ImprovedValue { path: vec!["people".into()], from: Json::from(1), to: Json::from(2) };
/// assert_eq!(one_more.path, ["people"]);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ImprovedValue {
    /// The keys from the component to the value, as an override names it.
    pub path: Vec<String>,
    /// The value today, as the normalized model has it.
    pub from: Json,
    /// The value one step better.
    pub to: Json,
}

/// A row of a result that shows what a value costs today.
///
/// ```
/// use taktsim_components::Evidence;
///
/// let waits = Evidence { metric: "state_shares(press)".into(), labels: [("state".into(), "unattended".into())].into(), limits: true };
/// assert!(waits.limits);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// The metric, as a result names it.
    pub metric: String,
    /// The labels of its row; none for its only one.
    pub labels: BTreeMap<String, String>,
    /// Whether nothing is to be gained while this is zero, along with every other row of the
    /// improvement that says so.
    pub limits: bool,
}

/// One line of what a component needs before it begins an item ([`Domain::needs`]).
///
/// Why a component waits is worked out with two limits. Those before it that can bring what
/// is missing are found in the dimension of the first `Need` of the model, so all needs of a
/// domain are to be in one dimension. And the variant of the main item, on which
/// [`of`](Self::of) depends, is its class in the dimension named `variant`.
///
/// ```
/// use taktsim_components::Need;
///
/// let screws = Need { dimension: "material", class: 1, quantity: 4, by_variant: [(2, 6)].into(), places: 6, main: false };
/// assert_eq!((screws.of(Some(2)), screws.of(None)), (6, 4));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// The dimension of its class.
    pub dimension: &'static str,
    /// The class of items it needs.
    pub class: u16,
    /// How many, for a variant without a number of its own.
    pub quantity: u64,
    /// How many, by the variant of the main item.
    pub by_variant: BTreeMap<u16, u64>,
    /// How many of them it keeps beside its work places: the most that any variant needs.
    pub places: u64,
    /// Whether this is the main item, whose variant decides.
    pub main: bool,
}

impl Need {
    /// How many it needs for a main item of `variant`.
    ///
    /// ```
    /// use taktsim_components::Need;
    ///
    /// let door = Need { dimension: "material", class: 0, quantity: 1, by_variant: [].into(), places: 1, main: true };
    /// assert_eq!(door.of(Some(0)), 1);
    /// ```
    #[must_use]
    pub fn of(&self, variant: Option<u16>) -> u64 {
        variant
            .and_then(|variant| self.by_variant.get(&variant).copied())
            .unwrap_or(self.quantity)
    }
}

/// Which classes of one dimension can be at each component ([`Domain::classes_at`]).
///
/// ```
/// use taktsim_components::{ClassesAt, PlaceClasses};
///
/// let there = ClassesAt {
///     dimension: "material",
///     places: vec![PlaceClasses { present: vec![0, 1], consumed: vec![0], given: vec![] }],
/// };
/// assert_eq!(there.places.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassesAt {
    /// The dimension.
    pub dimension: &'static str,
    /// The classes at each component, in document order.
    pub places: Vec<PlaceClasses>,
}

/// The classes of one dimension at one component, sorted by id.
///
/// ```
/// assert!(taktsim_components::PlaceClasses::default().present.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaceClasses {
    /// Those an item there can be of.
    pub present: Vec<u16>,
    /// Those it consumes into what it makes.
    pub consumed: Vec<u16>,
    /// Those it makes of what it consumes, where that can be more than one.
    pub given: Vec<u16>,
}

/// A domain's own check on the records of a run ([`Domain::audit`]). It reads what the
/// trace states, not what a component holds, so it is a second account of the run.
///
/// ```
/// use taktsim_components::Audit;
/// use taktsim_core::{ComponentId, TraceRecord, Violation};
///
/// /// No component writes a decision.
/// struct NoDecisions;
///
/// impl<M> Audit<M> for NoDecisions {
///     fn record(&mut self, record: &TraceRecord<'_, M>) -> Result<(), (ComponentId, Violation)> {
///         match record {
///             TraceRecord::Decision { by, .. } => Err((
///                 *by,
///                 Violation { invariant: "no decisions", detail: String::new() },
///             )),
///             _ => Ok(()),
///         }
///     }
///
///     fn event_ended(&mut self) -> Result<(), (ComponentId, Violation)> {
///         Ok(())
///     }
/// }
/// ```
pub trait Audit<M>: Send {
    /// Reads one record.
    ///
    /// # Errors
    ///
    /// What the record breaks, and at which component.
    fn record(&mut self, record: &TraceRecord<'_, M>) -> Result<(), (ComponentId, Violation)>;

    /// An event has ended: its records are all there.
    ///
    /// # Errors
    ///
    /// What does not hold after it, and at which component.
    fn event_ended(&mut self) -> Result<(), (ComponentId, Violation)>;
}

/// The shifts of one calendar that meet a run (ADR-0037 §8), in the domain's neutral
/// words: what the result lists and what `taktsim-run` folds a window over.
///
/// ```
/// use taktsim_components::{CalendarShifts, Domain, Flow};
///
/// let none: Vec<CalendarShifts> = Vec::new();
/// assert_eq!(none.len(), 0);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarShifts {
    /// The calendar's id.
    pub calendar: String,
    /// The names of its pattern entries, in pattern order, each once: what a checks
    /// file's `periods.shifts` may name (ADR-0037 §10).
    pub names: Vec<String>,
    /// Its shifts that meet the run, in time order; a shift's number is its position.
    pub shifts: Vec<ShiftWindow>,
}

/// One shift of a run (ADR-0037 §8).
///
/// ```
/// use taktsim_components::ShiftWindow;
///
/// fn hours(shift: &ShiftWindow) -> i128 {
///     (shift.end - shift.start) / 3_600_000_000_000
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftWindow {
    /// The name of its pattern entry.
    pub name: String,
    /// Its number in the run, per calendar, from 0 in time order.
    pub number: u32,
    /// The local date it starts on.
    pub date: taktsim_units::instant::Date,
    /// Its start, with the local offset in force then.
    pub from: (
        taktsim_units::instant::Timestamp,
        taktsim_units::instant::UtcOffset,
    ),
    /// Its end, with the local offset in force then.
    pub to: (
        taktsim_units::instant::Timestamp,
        taktsim_units::instant::UtcOffset,
    ),
    /// Its start in nanoseconds of simulation time; negative before time zero.
    pub start: i128,
    /// Its end in nanoseconds of simulation time.
    pub end: i128,
}

/// What a message states for the KPIs: the domain's words, which `taktsim-run` maps to
/// positions.
///
/// ```
/// use taktsim_components::{Domain, Flow, FlowMessage, ItemAttrs, MessageFact, VariantId};
///
/// let mut facts = Vec::new();
/// let arrive = FlowMessage::Arrive(ItemAttrs::new(VariantId::new(2), 0));
/// Flow::read_message(&arrive, &mut |fact| facts.push(format!("{fact:?}")));
/// assert_eq!(facts, ["Class { dimension: \"variant\", value: 2 }"]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageFact<'a> {
    /// The resource is in this state now, with this many units in progress. The name
    /// is one of its type's [`STATES`](ComponentType::STATES).
    State {
        /// The state.
        name: &'static str,
        /// Units in progress.
        in_progress: u32,
    },
    /// The item this message carries is of this class.
    Class {
        /// The dimension, such as `variant`.
        dimension: &'static str,
        /// The class.
        value: u16,
    },
    /// This is the name of a class. A package that names every class of a dimension at
    /// the start of a run gets the same class rows from every run, whatever each one
    /// happened to deliver.
    ClassName {
        /// The dimension.
        dimension: &'static str,
        /// The class.
        value: u16,
        /// Its name.
        name: &'a str,
    },
    /// The resource decided this outcome for `item`. The name is one of its type's
    /// [`OUTCOMES`](ComponentType::OUTCOMES). A decision record carries no item of its
    /// own, so the message names it (ADR-0035 §8).
    Outcome {
        /// The outcome.
        name: &'static str,
        /// The item it was decided for.
        item: u64,
    },
    /// The resource made `item` from other items: `main` is the one whose release time
    /// and classes it takes over, all but `dimension`, in which it is `value` (ADR-0054
    /// §7).
    Assembled {
        /// The new item.
        item: u64,
        /// The item it takes over from.
        main: u64,
        /// The dimension in which it differs, such as `material`.
        dimension: &'static str,
        /// Its class there.
        value: u16,
    },
    /// `item`, just created, is of this class.
    ClassOf {
        /// The item.
        item: u64,
        /// The dimension, such as `variant`.
        dimension: &'static str,
        /// The class.
        value: u16,
    },
    /// The resource begins a cycle of `item`, which takes this long without its pauses.
    Started {
        /// The item.
        item: u64,
        /// The working time; `None` past the end of the clock.
        work: Option<taktsim_units::SimDuration>,
    },
    /// The resource begins a takt: its items move on together, one enters it empty, or a
    /// changeover it made as one has ended.
    TaktStarted,
    /// The resource ended a cycle of `item`: one per finished cycle, never for a
    /// paused cycle's cancelled timer (ADR-0039 §8).
    Finished {
        /// The item.
        item: u64,
    },
    /// The message is about this one item and changes nothing of it, such as a decision
    /// where it goes or an offer of it.
    About {
        /// The item.
        item: u64,
    },
    /// The resource begins a change of what it is set up for, in `dimension`, from one
    /// class to another (ADR-0039 §7).
    Change {
        /// The dimension, such as `variant`.
        dimension: &'static str,
        /// The class it was set up for.
        from: u16,
        /// The class it is set up for next.
        to: u16,
    },
    /// This is the name of a group of items that belong together, such as an order
    /// (ADR-0056 §6).
    GroupName {
        /// The group.
        group: u32,
        /// Its name.
        name: &'a str,
    },
    /// `item`, just created, belongs to this group.
    Grouped {
        /// The item.
        item: u64,
        /// The group.
        group: u32,
    },
    /// The calendar is in this shift now, by its number among
    /// [`Domain::calendars`]' shifts, or in none.
    Shift {
        /// The shift's number in the run.
        number: Option<u32>,
    },
    /// The resource begins, or ceases, to be held up by one of its members
    /// ([`Domain::members`]), such as a line by a station (ADR-0057 §6).
    HeldUp {
        /// The member: a component, by its place in the document.
        by: u32,
        /// Whether it begins (`true`) or ceases.
        begins: bool,
    },
    /// A stop of the resource itself takes this step (ADR-0067 §6).
    Stop {
        /// Its kind, by [`OwnStop::place`].
        stop: u16,
        /// What it does.
        step: crate::StopStep,
    },
    /// The component that sent this, a member of the resource ([`Domain::members`]), tells
    /// it whether an item waits to come in there, such as the first station of a line
    /// whose items move on together (ADR-0057 §7).
    Entry {
        /// Whether one waits.
        waits: bool,
    },
    /// One person of the resource, a group of people ([`Domain::people`]), is in this
    /// state now (ADR-0068 §6). The name is one of its type's
    /// [`STATES`](ComponentType::STATES).
    Person {
        /// Which one, by the place in the group, from 0.
        person: u16,
        /// The state.
        state: &'static str,
        /// The station they walk to or are at, by its place in the document, and the task
        /// there; `None` for one without a task.
        at: Option<(u32, crate::StationTask)>,
    },
    /// One piece of the resource, equipment ([`Domain::pieces`]), is in this state now
    /// (ADR-0069 §6). The name is one of its type's [`STATES`](ComponentType::STATES).
    Piece {
        /// Which one, by its number, from 0.
        piece: u16,
        /// The state.
        state: &'static str,
        /// The item that has it.
        item: Option<u64>,
    },
    /// The component that sent this waits for the people of this task from now on, or for
    /// nobody (ADR-0068 §6).
    Wants {
        /// The task, one of [`Domain::tasks`].
        task: Option<crate::StationTask>,
    },
}

/// Which of a type's [`STATES`](ComponentType::STATES) count for OEE and setup share
/// (ADR-0039 §8): the one in which it works, the one in which it changes over, and the
/// one in which it is planned off. A name that is not among its states counts as
/// none.
///
/// ```
/// use taktsim_components::{ComponentType, Flow, Machine, Sink, TimeRoles};
///
/// let machine = <Machine as ComponentType<Flow>>::TIME_ROLES;
/// assert_eq!((machine.productive, machine.changeover, machine.off), (Some("busy"), Some("setup"), Some("off")));
/// assert_eq!(<Sink as ComponentType<Flow>>::TIME_ROLES, TimeRoles::NONE);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRoles {
    /// The productive state: time in it is availability's numerator.
    pub productive: Option<&'static str>,
    /// The state of a changeover: setup share's numerator.
    pub changeover: Option<&'static str>,
    /// The state of planned time off: outside planned time.
    pub off: Option<&'static str>,
}

impl TimeRoles {
    /// No roles: a type that does no work.
    ///
    /// ```
    /// assert_eq!(taktsim_components::TimeRoles::NONE.productive, None);
    /// ```
    pub const NONE: Self = Self {
        productive: None,
        changeover: None,
        off: None,
    };
}

/// In which of a type's [`STATES`](ComponentType::STATES) a component waits, and for what
/// (ADR-0061 §4). A name that is not among its states counts as none.
///
/// ```
/// use taktsim_components::{Buffer, ComponentType, Flow, Line, Machine, WaitRoles};
///
/// let machine = <Machine as ComponentType<Flow>>::WAIT_ROLES;
/// assert_eq!((machine.items, machine.room), (&["idle", "starved"][..], Some("blocked")));
/// assert_eq!(<Line as ComponentType<Flow>>::WAIT_ROLES.members, Some("overrun"));
/// assert_eq!(<Buffer as ComponentType<Flow>>::WAIT_ROLES, WaitRoles::NONE);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitRoles {
    /// Those in which it waits for an item to come.
    pub items: &'static [&'static str],
    /// The one in which it holds an item that cannot go on.
    pub room: Option<&'static str>,
    /// The one in which it waits for one of its members ([`Domain::members`]) to finish. A
    /// component that can be in it moves the items of its members on together.
    pub members: Option<&'static str>,
    /// The one in which it waits for the people of its task ([`Domain::tasks`]).
    pub people: Option<&'static str>,
    /// The one in which it waits for equipment ([`Domain::equipment`]).
    pub equipment: Option<&'static str>,
}

impl WaitRoles {
    /// No roles: a type that never waits, or whose states do not say so.
    ///
    /// ```
    /// assert_eq!(taktsim_components::WaitRoles::NONE.room, None);
    /// ```
    pub const NONE: Self = Self {
        items: &[],
        room: None,
        members: None,
        people: None,
        equipment: None,
    };
}

/// When an item a component creates counts as work in progress (ADR-0025 §1).
/// A type's ports do not say what its output means, so it says this itself.
///
/// ```
/// use taktsim_components::{ComponentType, Creation, Flow, Source, Sink};
///
/// assert_eq!(<Source as ComponentType<Flow>>::CREATION, Creation::HeldUntilFirstMove);
/// assert_eq!(<Sink as ComponentType<Flow>>::CREATION, Creation::Never);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Creation {
    /// It never creates an item; a trace that says so breaks conservation.
    Never,
    /// An item waits here and is released at its first move, like a Source's part.
    HeldUntilFirstMove,
    /// An item is released as it is created, like an assembly's output.
    InSystem,
}

/// What an observable computes, as data, so a package can give a KPI its own word
/// (ADR-0025 §2). A new kind of computation is a new variant here and a change in
/// `taktsim-stats` and `taktsim-run`.
///
/// ```
/// use taktsim_components::{Flow, Kpi, Registry};
/// use taktsim_model::expr::{Arity, Signature, Type};
///
/// let census = Signature::new(Arity::Exactly(1), Type::Number).accepting(["Bed"]);
/// let registry = Registry::<Flow>::new().with_kpi("census", census, Kpi::Occupancy)?;
/// assert_eq!(registry.kpis().next().map(|(name, _, kpi)| (name, kpi)), Some(("census", Kpi::Occupancy)));
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kpi {
    /// Delivered by it in the window, per time; per class too.
    Deliveries,
    /// The time-weighted mean of what is here; of the whole system with no argument.
    Occupancy,
    /// The share of the window in each of its type's states.
    StateShares,
    /// Time-weighted units in progress, over its places.
    InProgress,
    /// The time-weighted mean of what it created and has not released; of the whole
    /// system with no argument.
    AwaitingRelease,
    /// Release to delivery, as a distribution.
    Transit,
    /// Outcomes it decided in the window, in all and per name of its type's
    /// [`OUTCOMES`](ComponentType::OUTCOMES) (ADR-0035 §8).
    Outcomes,
    /// Each outcome's count over all it decided in the window; none if it decided
    /// none.
    OutcomeShares,
    /// Availability, performance, quality and their product, over planned time
    /// (ADR-0039 §1 to §5).
    Oee,
    /// The share of planned time spent changing over (ADR-0039 §7).
    ChangeoverShare,
    /// The changeovers begun in the window, in all and per change of class (ADR-0039
    /// §7).
    Changeovers,
    /// How many of the model's groups of items, such as orders, are complete in time,
    /// complete late, still open past their due date, or not due yet (ADR-0056 §5).
    GroupStatuses,
    /// The share of the groups due by the end that were complete in time; then each one,
    /// 1 or 0.
    GroupsOnTime,
    /// The same of those complete in time with none of their items lost, such as scrapped.
    GroupsOnTimeInFull,
    /// Completion less due date, negative if early, of the groups due by the end.
    GroupLateness,
    /// When the groups were complete, from the start of the run.
    GroupCompletion,
    /// Release date to completion of the groups that are complete.
    GroupLeadTime,
    /// The items of groups that were scrapped, in all and per group.
    GroupLosses,
    /// The share of planned time in which something held it up, in all and per cause: one of
    /// its members (ADR-0057 §6), or a stop of its own (ADR-0067 §6).
    HeldUpShare,
    /// The stops of its own that began in the window, in all and per kind (ADR-0067 §6).
    Stops,
    /// How long those lasted that ended in the window, per kind.
    StopLengths,
}

/// A kind of stop that a component has of its own (ADR-0067 §6).
///
/// ```
/// use taktsim_components::OwnStop;
///
/// let jam = OwnStop { place: 0, name: "jam".into(), planned: false };
/// assert!(!jam.planned);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnStop {
    /// Its place among the kinds, as [`MessageFact::Stop`] gives it: 65,535 for the stops of
    /// no kind.
    pub place: u16,
    /// Its name.
    pub name: String,
    /// Whether it is planned, as a tool change is.
    pub planned: bool,
}

/// Equipment of which a component needs a piece for each cycle (ADR-0069 §1).
///
/// ```
/// use taktsim_components::EquipmentNeed;
///
/// let need = EquipmentNeed { equipment: "pallets".into(), stays: true };
/// assert!(need.stays);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentNeed {
    /// Which, by its id.
    pub equipment: String,
    /// Whether the piece stays with the item afterwards.
    pub stays: bool,
}

/// A task of a component that people do (ADR-0068 §1).
///
/// ```
/// use taktsim_components::{StationTask, TaskOfPeople};
///
/// let repair = TaskOfPeople {
///     task: StationTask::Repair,
///     people: 1,
///     groups: vec!["fitters".into()],
/// };
/// assert_eq!(repair.groups.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskOfPeople {
    /// Which one.
    pub task: crate::StationTask,
    /// How many people it needs at once.
    pub people: u16,
    /// The groups that can do it, by id, the preferred one first.
    pub groups: Vec<String>,
}

/// A group of items that a model asks for, such as an order (ADR-0056): what a result
/// measures it against, in the domain's neutral words. Its position in the list of
/// [`Domain::groups`] is its number in a trace.
///
/// ```
/// use taktsim_components::{Domain, Flow, ItemGroup};
///
/// let order = ItemGroup { name: "W10-1".into(), items: 40, release: 0, due: 3_600_000_000_000 };
/// assert!(order.due > order.release);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemGroup {
    /// Its name.
    pub name: String,
    /// How many items are released for it.
    pub items: u64,
    /// Its release date, in nanoseconds from the start of the run; negative before it.
    pub release: i128,
    /// Its due date, the same way.
    pub due: i128,
}

/// Which edges a component type may have (ADR-0022 §3). A type with inlets or
/// outlets must be connected; a type with [`None`](Self::None) may not appear
/// in `flow`.
///
/// ```
/// use taktsim_components::Ports;
///
/// assert!(Ports::Both.has_inlet() && Ports::Both.has_outlet());
/// assert!(!Ports::Outlet.has_inlet());
/// assert!(!Ports::None.has_outlet());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ports {
    /// Incoming edges only, like a Sink.
    Inlet,
    /// Outgoing edges only, like a Source.
    Outlet,
    /// Both, like a Machine or a Buffer.
    Both,
    /// None, like a calendar or an operator.
    None,
}

impl Ports {
    /// Whether edges may enter.
    ///
    /// ```
    /// assert!(taktsim_components::Ports::Inlet.has_inlet());
    /// ```
    #[must_use]
    pub const fn has_inlet(self) -> bool {
        match self {
            Self::Inlet | Self::Both => true,
            Self::Outlet | Self::None => false,
        }
    }

    /// Whether edges may leave.
    ///
    /// ```
    /// assert!(taktsim_components::Ports::Outlet.has_outlet());
    /// ```
    #[must_use]
    pub const fn has_outlet(self) -> bool {
        match self {
            Self::Outlet | Self::Both => true,
            Self::Inlet | Self::None => false,
        }
    }
}

/// A component type: its parameters, its place in a flow, and how to build its
/// behaviour.
///
/// ```
/// use taktsim_components::{BuildError, ComponentType, Creation, Flow, FlowMessage, FlowShared, Ports, Wiring};
/// use taktsim_core::{Component, ComponentError, Context, Delivery};
/// use taktsim_model::{ComponentParams, Encode, Fields, Json};
///
/// /// A shift calendar: not in the flow, does nothing yet.
/// #[derive(Debug)]
/// struct Calendar;
/// impl Encode for Calendar {
///     fn encode(&self) -> Json { Json::object([]) }
/// }
/// impl ComponentParams for Calendar {
///     const TYPE: &'static str = "Calendar";
///     const EXAMPLE: &'static str = "{id: shifts, type: Calendar}";
///     fn decode(_: &mut Fields<'_, '_>) -> Option<Self> { Some(Self) }
/// }
///
/// struct Quiet;
/// impl Component<FlowMessage> for Quiet {
///     fn handle(&mut self, _: Delivery<'_, FlowMessage>, _: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
///         Ok(())
///     }
/// }
///
/// impl ComponentType<Flow> for Calendar {
///     const PORTS: Ports = Ports::None;
///     const STATES: &'static [&'static str] = &[];
///     const CREATION: Creation = Creation::Never;
///     fn places(&self) -> u32 { 1 }
///     fn build(&self, _: &Wiring<'_, FlowShared>) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
///         Ok(Box::new(Quiet))
///     }
/// }
///
/// let registry = taktsim_components::standard()?.with::<Calendar>()?;
/// assert!(registry.catalog().types().any(|t| t == "Calendar"));
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
pub trait ComponentType<D: Domain>: ComponentParams {
    /// Which edges it may have.
    const PORTS: Ports = Ports::Both;
    /// Whether it does work: a station a part waits for (ADR-0022 §5).
    const STATION: bool = false;
    /// The states its notes can state, in the order of its `state_shares` rows. A
    /// state on a new type adds no row to a line without that type (ADR-0025 §1).
    const STATES: &'static [&'static str];
    /// Whether it is a calendar: `shifts[i].calendar` may name it (ADR-0037 §1).
    ///
    /// ```
    /// use taktsim_components::{ComponentType, Flow, Machine, ShiftCalendar};
    ///
    /// assert!(<ShiftCalendar as ComponentType<Flow>>::CALENDAR);
    /// assert!(!<Machine as ComponentType<Flow>>::CALENDAR);
    /// ```
    const CALENDAR: bool = false;
    /// Whether it can follow a calendar: `applies_to` may name it, its `STATES` end
    /// with `off`, and it answers `OffBegins` and `OffEnds` (ADR-0037 §1). A type that
    /// says so without `off` last is refused when it registers. A type that also names
    /// `stopped` answers `StopBegins` and `StopEnds`, and only such a type may follow a
    /// calendar with a planned stop that counts as a loss (ADR-0041 §5).
    ///
    /// ```
    /// use taktsim_components::{Buffer, ComponentType, Flow, Machine};
    ///
    /// assert!(<Machine as ComponentType<Flow>>::FOLLOWS_CALENDAR);
    /// assert!(!<Buffer as ComponentType<Flow>>::FOLLOWS_CALENDAR);
    /// ```
    const FOLLOWS_CALENDAR: bool = false;
    /// What creating an item here means. Required: a wrong default would miscount.
    const CREATION: Creation;
    /// When in its cycle it makes and consumes items: at the bound of two shifts, what ends
    /// counts in the earlier one, and what begins in the later (ADR-0037 §8). By default as
    /// it begins. A type that has its items only as its cycle ends must say so, or shifts
    /// miscount them.
    ///
    /// ```
    /// use taktsim_components::{Assembly, ComponentType, Flow, MakesAt, Split};
    ///
    /// assert_eq!(<Split as ComponentType<Flow>>::MAKES_AT, MakesAt::CycleEnd);
    /// assert_eq!(<Assembly as ComponentType<Flow>>::MAKES_AT, MakesAt::CycleBegin);
    /// ```
    const MAKES_AT: MakesAt = MakesAt::CycleBegin;
    /// An entry that makes the line hold fewer items at a component of this type,
    /// valid in any entry of the type, for a run with more than [`MAX_ITEMS_ALIVE`]
    /// items alive (ADR-0028 §5). The failure names the fullest component whose
    /// type gives one. Give one only if writing it in reduces the items alive,
    /// not merely moves them upstream: a Machine creates nothing, so a smaller
    /// `capacity` leaves the parts waiting in front of it. By default none.
    ///
    /// ```
    /// use taktsim_components::{Buffer, ComponentType, Flow, Machine, Sink, Source};
    ///
    /// assert_eq!(<Buffer as ComponentType<Flow>>::HOLD_FEWER, Some("capacity: 100 parts"));
    /// assert_eq!(<Source as ComponentType<Flow>>::HOLD_FEWER, Some("batch: 1 parts"));
    /// assert_eq!(<Machine as ComponentType<Flow>>::HOLD_FEWER, None);
    /// assert_eq!(<Sink as ComponentType<Flow>>::HOLD_FEWER, None);
    /// ```
    const HOLD_FEWER: Option<&'static str> = None;
    /// The parameters `taktsim render` shows on a component of this type, in
    /// this order (ADR-0033 §5). By default none: an empty list shows less,
    /// never something wrong.
    ///
    /// ```
    /// use taktsim_components::{Buffer, ComponentType, Flow, Sink};
    ///
    /// assert_eq!(<Buffer as ComponentType<Flow>>::SUMMARY, ["capacity", "discipline"]);
    /// assert!(<Sink as ComponentType<Flow>>::SUMMARY.is_empty());
    /// ```
    const SUMMARY: &'static [&'static str] = &[];

    /// The outcomes it decides, in the order of their positions, as `STATES` names its
    /// states (ADR-0035 §8). By default none: it writes no outcome.
    ///
    /// ```
    /// use taktsim_components::{ComponentType, Flow, Inspection, Machine};
    ///
    /// assert_eq!(<Inspection as ComponentType<Flow>>::OUTCOMES, ["passed", "rework", "scrap"]);
    /// assert!(<Machine as ComponentType<Flow>>::OUTCOMES.is_empty());
    /// ```
    const OUTCOMES: &'static [&'static str] = &[];

    /// Which of its states count for OEE and setup share (ADR-0039 §8). By default
    /// none: a type that does no work.
    const TIME_ROLES: TimeRoles = TimeRoles::NONE;

    /// In which of its states it waits, and for what (ADR-0061 §4). By default none.
    const WAIT_ROLES: WaitRoles = WaitRoles::NONE;

    /// The units it can hold in progress: what `utilization` divides by. 1 for a type
    /// that does no work. Required, because a wrong default would state a wrong number
    /// (ADR-0025 §2).
    fn places(&self) -> u32;

    /// Whether a run of this entry draws random numbers (ADR-0024 §5). `true`
    /// unless the type says otherwise, because a false `false` labels one sample
    /// path as exact. Taking a stream is not drawing, and sampling a constant
    /// draws nothing. Destructure the parameters without `..`, so a new key
    /// does not compile until it is answered for.
    fn draws_random(&self) -> bool {
        true
    }

    /// Its ideal time per unit by variant, ISO 22400's planned run time per item: from
    /// its keys, or its mean time where none states it (ADR-0039 §3). By default
    /// `None`: a type that does no work.
    fn ideal_time(&self) -> Option<IdealTime> {
        None
    }

    /// What this component states for the domain's rules (ADR-0023 §13). By
    /// default nothing, so it cannot be given a rule that needs a fact.
    fn facts(&self) -> D::Facts {
        D::Facts::default()
    }

    /// Its behaviour in one run.
    ///
    /// # Errors
    ///
    /// A [`BuildError`] with the field path of the component.
    fn build(
        &self,
        wiring: &Wiring<'_, D::Shared>,
    ) -> Result<Box<dyn Behaviour<D::Message>>, BuildError>;
}

/// When in its cycle a component makes and consumes items.
///
/// ```
/// use taktsim_components::MakesAt;
///
/// assert_ne!(MakesAt::CycleBegin, MakesAt::CycleEnd);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MakesAt {
    /// As it begins: an Assembly puts its unit together from parts it has.
    CycleBegin,
    /// As it ends: a Split has its pieces once the unit is taken apart.
    CycleEnd,
}

/// What every registered type declares, for what a domain checks without
/// matching on a type's name.
///
/// ```
/// use taktsim_components::Ports;
///
/// let registry = taktsim_components::standard()?;
/// let roles = registry.roles();
/// assert_eq!(roles.ports("Sink"), Some(Ports::Inlet));
/// assert!(roles.is_station("Machine"));
/// assert!(!roles.is_station("Buffer"));
/// assert_eq!(roles.ports("Nothing"), None);
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
pub struct Roles<F = ()> {
    types: BTreeMap<&'static str, Role<F>>,
    /// The domain's [`Domain::unreachable_states`], if a registry made these roles.
    unreachable: Option<Unreachable>,
}

/// What [`Domain::unreachable_states`] is.
type Unreachable = fn(&Document, &Entry) -> Vec<&'static str>;

/// What one type declares, and how to ask a component of it for its facts.
struct Role<F> {
    ports: Ports,
    station: bool,
    calendar: bool,
    follows_calendar: bool,
    facts: fn(&Entry) -> F,
    states: &'static [&'static str],
    creation: Creation,
    makes_at: MakesAt,
    hold_fewer: Option<&'static str>,
    summary: &'static [&'static str],
    outcomes: &'static [&'static str],
    time_roles: TimeRoles,
    wait_roles: WaitRoles,
    example: &'static str,
}

impl<F> Clone for Role<F> {
    fn clone(&self) -> Self {
        Self {
            ports: self.ports,
            station: self.station,
            calendar: self.calendar,
            follows_calendar: self.follows_calendar,
            facts: self.facts,
            states: self.states,
            creation: self.creation,
            makes_at: self.makes_at,
            hold_fewer: self.hold_fewer,
            summary: self.summary,
            outcomes: self.outcomes,
            time_roles: self.time_roles,
            wait_roles: self.wait_roles,
            example: self.example,
        }
    }
}

impl<F> Clone for Roles<F> {
    fn clone(&self) -> Self {
        Self {
            types: self.types.clone(),
            unreachable: self.unreachable,
        }
    }
}

impl<F> Default for Roles<F> {
    fn default() -> Self {
        Self {
            types: BTreeMap::new(),
            unreachable: None,
        }
    }
}

impl<F> fmt::Debug for Roles<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let types: Vec<(&str, Ports, bool)> = self
            .types
            .iter()
            .map(|(name, role)| (*name, role.ports, role.station))
            .collect();
        f.debug_struct("Roles")
            .field("types", &types)
            .field("unreachable", &self.unreachable.is_some())
            .finish()
    }
}

impl<F> Roles<F> {
    /// The ports of type `name`, if it is registered.
    ///
    /// ```
    /// assert!(taktsim_components::Roles::<()>::default().ports("Sink").is_none());
    /// ```
    #[must_use]
    pub fn ports(&self, name: &str) -> Option<Ports> {
        self.types.get(name).map(|role| role.ports)
    }

    /// Whether type `name` is a station.
    ///
    /// ```
    /// assert!(!taktsim_components::Roles::<()>::default().is_station("Machine"));
    /// ```
    #[must_use]
    pub fn is_station(&self, name: &str) -> bool {
        self.types.get(name).is_some_and(|role| role.station)
    }

    /// When in its cycle type `name` makes and consumes items
    /// ([`ComponentType::MAKES_AT`]), if it is registered.
    ///
    /// ```
    /// use taktsim_components::MakesAt;
    ///
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().makes_at("Split"), Some(MakesAt::CycleEnd));
    /// assert_eq!(registry.roles().makes_at("Nothing"), None);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn makes_at(&self, name: &str) -> Option<MakesAt> {
        self.types.get(name).map(|role| role.makes_at)
    }

    /// Whether type `name` is a calendar ([`ComponentType::CALENDAR`]).
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert!(registry.roles().is_calendar("ShiftCalendar"));
    /// assert!(!registry.roles().is_calendar("Machine"));
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn is_calendar(&self, name: &str) -> bool {
        self.types.get(name).is_some_and(|role| role.calendar)
    }

    /// Whether type `name` can follow a calendar ([`ComponentType::FOLLOWS_CALENDAR`]).
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert!(registry.roles().follows_calendar("Source"));
    /// assert!(!registry.roles().follows_calendar("Sink"));
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn follows_calendar(&self, name: &str) -> bool {
        self.types
            .get(name)
            .is_some_and(|role| role.follows_calendar)
    }

    /// The types that can follow a calendar, sorted.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().followers(), ["Assembly", "Inspection", "Machine", "Operator", "Source", "Split"]);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn followers(&self) -> Vec<&'static str> {
        self.types
            .iter()
            .filter(|(_, role)| role.follows_calendar)
            .map(|(name, _)| *name)
            .collect()
    }

    /// The states `component` can enter, in the order of its `state_shares` rows: its
    /// type's [`STATES`](ComponentType::STATES), without `off` when its type can follow
    /// a calendar and `shifts` names it in no entry (ADR-0037 §4, L2), and without what
    /// the domain says no run of `document` reaches, by name (ADR-0041 §5).
    ///
    /// ```
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let document = model.document();
    /// assert_eq!(registry.roles().states_of(document, &document.components()[0]), ["waiting", "blocked"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn states_of(&self, document: &Document, component: &Entry) -> Vec<&'static str> {
        let on_calendar = document
            .shifts()
            .iter()
            .any(|rule| rule.applies_to().iter().any(|r| r.id() == component.id()));
        let mut unreachable = self
            .unreachable
            .map_or_else(Vec::new, |of| of(document, component));
        if self.follows_calendar(component.type_name()) && !on_calendar {
            unreachable.push("off");
        }
        self.states(component.type_name())
            .iter()
            .copied()
            .filter(|state| !unreachable.contains(state))
            .collect()
    }

    /// The states type `name` declares, `off` last for a type that can follow a
    /// calendar; none if it is not registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(
    ///     registry.roles().states("Source"),
    ///     ["waiting", "blocked", "stopped", "off"]
    /// );
    /// assert!(registry.roles().states("Buffer").is_empty());
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn states(&self, name: &str) -> &'static [&'static str] {
        self.types.get(name).map_or(&[], |role| role.states)
    }

    /// What creating an item means for type `name`, if it is registered.
    ///
    /// ```
    /// use taktsim_components::Creation;
    ///
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().creation("Source"), Some(Creation::HeldUntilFirstMove));
    /// assert_eq!(registry.roles().creation("Nothing"), None);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn creation(&self, name: &str) -> Option<Creation> {
        self.types.get(name).map(|role| role.creation)
    }

    /// The entry that makes a component of type `name` hold fewer items
    /// ([`ComponentType::HOLD_FEWER`], ADR-0028); none if it is not registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().hold_fewer("Buffer"), Some("capacity: 100 parts"));
    /// assert_eq!(registry.roles().hold_fewer("Nothing"), None);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn hold_fewer(&self, name: &str) -> Option<&'static str> {
        self.types.get(name).and_then(|role| role.hold_fewer)
    }

    /// The parameters a diagram shows on a component of type `name`
    /// ([`ComponentType::SUMMARY`]); none if it is not registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().summary("Buffer"), ["capacity", "discipline"]);
    /// assert!(registry.roles().summary("Nothing").is_empty());
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn summary(&self, name: &str) -> &'static [&'static str] {
        self.types.get(name).map_or(&[], |role| role.summary)
    }

    /// Every state any registered type declares, sorted, without duplicates:
    /// what a trace query's `state` may name (ADR-0033 §2).
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// let states = registry.roles().all_states();
    /// assert!(states.contains(&"blocked") && states.windows(2).all(|w| w[0] < w[1]));
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn all_states(&self) -> Vec<&'static str> {
        let states: std::collections::BTreeSet<&'static str> = self
            .types
            .values()
            .flat_map(|role| role.states.iter().copied())
            .collect();
        states.into_iter().collect()
    }

    /// The outcomes type `name` decides ([`ComponentType::OUTCOMES`]); none if it is
    /// not registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().outcomes("Inspection"), ["passed", "rework", "scrap"]);
    /// assert!(registry.roles().outcomes("Machine").is_empty());
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn outcomes(&self, name: &str) -> &'static [&'static str] {
        self.types.get(name).map_or(&[], |role| role.outcomes)
    }

    /// Which states of type `name` count for OEE and setup share
    /// ([`ComponentType::TIME_ROLES`]); none if it is not registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().time_roles("Inspection").changeover, None);
    /// assert_eq!(registry.roles().time_roles("Inspection").productive, Some("busy"));
    /// assert_eq!(registry.roles().time_roles("Nothing"), taktsim_components::TimeRoles::NONE);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn time_roles(&self, name: &str) -> TimeRoles {
        self.types
            .get(name)
            .map_or(TimeRoles::NONE, |role| role.time_roles)
    }

    /// In which states a component of type `name` waits, and for what
    /// ([`ComponentType::WAIT_ROLES`]); none if it is not registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().wait_roles("Source").room, Some("blocked"));
    /// assert_eq!(registry.roles().wait_roles("Nothing"), taktsim_components::WaitRoles::NONE);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn wait_roles(&self, name: &str) -> WaitRoles {
        self.types
            .get(name)
            .map_or(WaitRoles::NONE, |role| role.wait_roles)
    }

    /// An entry of type `name`, its [`ComponentParams::EXAMPLE`]; none if it is not
    /// registered.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().example("Sink"), Some("{id: sink, type: Sink}"));
    /// assert_eq!(registry.roles().example("Nothing"), None);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn example(&self, name: &str) -> Option<&'static str> {
        self.types.get(name).map(|role| role.example)
    }

    /// The registered types that decide outcomes, sorted: in the standard catalog,
    /// the ones that set the quality state, which a condition's fix names.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.roles().deciding().collect::<Vec<_>>(), ["Inspection"]);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    pub fn deciding(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.types
            .iter()
            .filter(|(_, role)| !role.outcomes.is_empty())
            .map(|(name, _)| *name)
    }
}

impl<F: Default> Roles<F> {
    /// What `component` states (ADR-0023 §13). A component of a type this registry
    /// does not know states nothing.
    ///
    /// ```
    /// use taktsim_components::{StatusFact, StationFacts};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let facts: StationFacts = registry.roles().facts(&model.document().components()[1]);
    /// assert_eq!(facts.status, StatusFact::AlwaysRoom);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn facts(&self, component: &Entry) -> F {
        self.types
            .get(component.type_name())
            .map_or_else(F::default, |role| (role.facts)(component))
    }
}

/// Where the components of one run say that a wait of theirs ends past the end of
/// the clock, about 584 years, and so never ends (ADR-0022 §6). Such a wait's
/// event is after every horizon. So a run that core reports as out of events
/// while one is pending did not run dry: it reached its horizon (ADR-0024 §3),
/// and items such a wait holds are not a stall. People who are missing until a shift after
/// the run say so too (ADR-0074 §4).
///
/// Each run has its own, which every builder reaches through
/// [`Wiring::clock_end`]; a clone says it for the same run. Once said it stays
/// said, because a wait that never ends is pending for the rest of the run. Its
/// answer reaches [`RunReport::wait_never_ends`].
///
/// ```
/// use taktsim_components::ClockEnd;
///
/// let run = ClockEnd::default();
/// let machine = run.clone();
/// assert!(!run.any_wait_never_ends());
/// machine.wait_never_ends();
/// assert!(run.any_wait_never_ends());
/// assert!(!ClockEnd::default().any_wait_never_ends(), "another run's");
/// ```
#[derive(Debug, Clone, Default)]
pub struct ClockEnd(Arc<AtomicBool>);

impl ClockEnd {
    /// Says that a wait of this run ends past the end of the clock: it never
    /// ends, and nothing is scheduled for it.
    ///
    /// ```
    /// let run = taktsim_components::ClockEnd::default();
    /// run.wait_never_ends();
    /// assert!(run.any_wait_never_ends());
    /// ```
    pub fn wait_never_ends(&self) {
        // One run is single-threaded; moving it to another thread orders this.
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether a component of this run said that a wait of its never ends.
    ///
    /// ```
    /// assert!(!taktsim_components::ClockEnd::default().any_wait_never_ends());
    /// ```
    #[must_use]
    pub fn any_wait_never_ends(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What a builder knows about its component: the id, the neighbours in declared
/// order, what the domain shares (ADR-0022 §2), and where to say that a wait
/// never ends.
///
/// ```
/// use taktsim_components::Wiring;
///
/// fn describe<S>(wiring: &Wiring<'_, S>) -> String {
///     format!("{} at {}: {:?} -> {:?}", wiring.id(), wiring.path(), wiring.upstream(), wiring.downstream())
/// }
/// ```
#[derive(Debug)]
pub struct Wiring<'a, S> {
    id: &'a str,
    path: &'a FieldPath,
    upstream: &'a [String],
    downstream: &'a [String],
    shared: &'a S,
    clock_end: &'a ClockEnd,
}

impl<'a, S> Wiring<'a, S> {
    /// The component's id.
    ///
    /// ```
    /// fn id<'a>(wiring: &taktsim_components::Wiring<'a, ()>) -> &'a str {
    ///     wiring.id()
    /// }
    /// ```
    #[must_use]
    pub const fn id(&self) -> &'a str {
        self.id
    }

    /// The field path of its entry, for a [`BuildError`].
    ///
    /// ```
    /// fn path(wiring: &taktsim_components::Wiring<'_, ()>) -> String {
    ///     wiring.path().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn path(&self) -> &'a FieldPath {
        self.path
    }

    /// The ids of the components feeding it, in the order `flow` first names
    /// them.
    ///
    /// ```
    /// fn feeders(wiring: &taktsim_components::Wiring<'_, ()>) -> usize {
    ///     wiring.upstream().len()
    /// }
    /// ```
    #[must_use]
    pub const fn upstream(&self) -> &'a [String] {
        self.upstream
    }

    /// The ids of the components it feeds, each once, in the order `flow` first
    /// names them.
    ///
    /// ```
    /// fn targets(wiring: &taktsim_components::Wiring<'_, ()>) -> usize {
    ///     wiring.downstream().len()
    /// }
    /// ```
    #[must_use]
    pub const fn downstream(&self) -> &'a [String] {
        self.downstream
    }

    /// What the domain shares with every builder.
    ///
    /// ```
    /// fn shared(wiring: &taktsim_components::Wiring<'_, u32>) -> u32 {
    ///     *wiring.shared()
    /// }
    /// ```
    #[must_use]
    pub const fn shared(&self) -> &'a S {
        self.shared
    }

    /// Where its behaviour says that a wait ends past the end of the clock
    /// (ADR-0022 §6); keep a clone. A type that never waits that long, or whose
    /// waits all fit, does not need it.
    ///
    /// ```
    /// fn keep(wiring: &taktsim_components::Wiring<'_, ()>) -> taktsim_components::ClockEnd {
    ///     wiring.clock_end().clone()
    /// }
    /// ```
    #[must_use]
    pub const fn clock_end(&self) -> &'a ClockEnd {
        self.clock_end
    }
}

/// Builds the behaviour of one entry.
type Builder<D> = fn(
    &Entry,
    &Wiring<'_, <D as Domain>::Shared>,
) -> Result<Box<dyn Behaviour<<D as Domain>::Message>>, BuildError>;

fn facts_of<D: Domain, T: ComponentType<D>>(entry: &Entry) -> D::Facts {
    entry.params::<T>().map_or_else(D::Facts::default, T::facts)
}

fn build_entry<D: Domain, T: ComponentType<D>>(
    entry: &Entry,
    wiring: &Wiring<'_, D::Shared>,
) -> Result<Box<dyn Behaviour<D::Message>>, BuildError> {
    let Some(params) = entry.params::<T>() else {
        return Err(BuildError::WrongParameters {
            path: entry.path().clone(),
            type_name: entry.type_name().to_owned(),
            example: T::EXAMPLE,
        });
    };
    params.build(wiring)
}

/// Whether `entry` draws; an entry of another type is taken to draw.
fn entry_draws<D: Domain, T: ComponentType<D>>(entry: &Entry) -> bool {
    entry
        .params::<T>()
        .is_none_or(<T as ComponentType<D>>::draws_random)
}

/// The places of `entry`; an entry of another type has one.
fn entry_places<D: Domain, T: ComponentType<D>>(entry: &Entry) -> u32 {
    entry
        .params::<T>()
        .map_or(1, <T as ComponentType<D>>::places)
}

/// The ideal time of `entry`; none for an entry of another type.
fn entry_ideal<D: Domain, T: ComponentType<D>>(entry: &Entry) -> Option<IdealTime> {
    entry
        .params::<T>()
        .and_then(<T as ComponentType<D>>::ideal_time)
}

/// The component types of a domain: its catalog and one builder per type,
/// filled by one call per type, so a type cannot be readable but not runnable.
/// "Registered at compile time" (spec §4) through an ordinary call (ADR-0022
/// §11).
///
/// The determinism promise (same model, seed, engine version) covers
/// [`standard`](crate::standard) and in-tree types, whose versions move with
/// the workspace. A registry with a type from outside is not named by the trace
/// header or a run id.
///
/// ```
/// use taktsim_core::{EngineConfig, NoTrace, RunLimits};
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///      flow: [[source, cut, sink]]\n",
///     Format::Yaml,
/// )?;
/// // Directly, one engine per seed, for instance on several threads.
/// let mut engine = registry.build(model.document(), EngineConfig::new(1))?;
/// engine.run(RunLimits::until("1h".parse()?), &mut NoTrace)?;
/// assert_eq!(engine.item_counts().delivered.get(), 60);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Registry<D: Domain> {
    catalog: Catalog,
    builders: BTreeMap<&'static str, Builder<D>>,
    drawing: BTreeMap<&'static str, fn(&Entry) -> bool>,
    places: BTreeMap<&'static str, fn(&Entry) -> u32>,
    ideal: BTreeMap<&'static str, fn(&Entry) -> Option<IdealTime>>,
    kpis: BTreeMap<String, (Signature, Kpi)>,
    roles: Roles<D::Facts>,
    _domain: PhantomData<fn() -> D>,
}

impl<D: Domain> fmt::Debug for Registry<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registry")
            .field("catalog", &self.catalog)
            .field("roles", &self.roles)
            .finish_non_exhaustive()
    }
}

impl<D: Domain> Default for Registry<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: Domain> Registry<D> {
    /// An empty registry.
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry};
    ///
    /// assert_eq!(Registry::<Flow>::new().catalog().types().count(), 0);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self {
            catalog: {
                let mut catalog = Catalog::new().with_routing(D::ROUTING);
                if D::SHIFTS {
                    catalog = catalog.with_shifts();
                }
                if D::MATERIALS {
                    catalog = catalog.with_materials();
                }
                if D::ORDERS {
                    catalog = catalog.with_orders();
                }
                if D::FILL {
                    catalog = catalog.with_fill();
                }
                if D::RECORDED {
                    catalog = catalog.with_recorded();
                }
                catalog
            },
            builders: BTreeMap::new(),
            drawing: BTreeMap::new(),
            places: BTreeMap::new(),
            ideal: BTreeMap::new(),
            kpis: BTreeMap::new(),
            roles: Roles {
                types: BTreeMap::new(),
                unreachable: Some(D::unreachable_states),
            },
            _domain: PhantomData,
        }
    }

    /// Adds the component type `T` to the catalog and the builders. The
    /// domain's check sees the roles of every type added so far.
    ///
    /// # Errors
    ///
    /// A [`CatalogError`] if the catalog refuses the type.
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry, Sink};
    ///
    /// let registry = Registry::<Flow>::new().with::<Sink>()?;
    /// assert_eq!(registry.catalog().types().collect::<Vec<_>>(), ["Sink"]);
    /// assert!(registry.with::<Sink>().is_err());
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    pub fn with<T: ComponentType<D>>(mut self) -> Result<Self, CatalogError> {
        if T::FOLLOWS_CALENDAR && T::STATES.last() != Some(&"off") {
            return Err(CatalogError::NoOffState {
                type_name: T::TYPE.to_owned(),
            });
        }
        let catalog = self.catalog.with::<T>()?;
        self.roles.types.insert(
            T::TYPE,
            Role {
                ports: T::PORTS,
                station: T::STATION,
                calendar: T::CALENDAR,
                follows_calendar: T::FOLLOWS_CALENDAR,
                facts: facts_of::<D, T>,
                states: T::STATES,
                creation: T::CREATION,
                makes_at: T::MAKES_AT,
                hold_fewer: T::HOLD_FEWER,
                summary: T::SUMMARY,
                outcomes: T::OUTCOMES,
                time_roles: T::TIME_ROLES,
                wait_roles: T::WAIT_ROLES,
                example: T::EXAMPLE,
            },
        );
        self.builders.insert(T::TYPE, build_entry::<D, T>);
        self.drawing.insert(T::TYPE, entry_draws::<D, T>);
        self.places.insert(T::TYPE, entry_places::<D, T>);
        self.ideal.insert(T::TYPE, entry_ideal::<D, T>);
        let roles = Arc::new(self.roles.clone());
        self.catalog = catalog.with_check(Box::new(move |document, findings| {
            D::check(document, &roles, findings);
        }));
        Ok(self)
    }

    /// Adds a KPI: an observable that `observe` and `experiment.precision` may name,
    /// with what computes it, so a registered observable always has an answer. Every
    /// component its signature accepts gets its rows in each result, declared or not
    /// (ADR-0025 §2). A signature that allows no argument adds a row for the whole
    /// system, for [`Kpi::Occupancy`] and [`Kpi::AwaitingRelease`].
    ///
    /// # Errors
    ///
    /// A [`CatalogError`] if the catalog refuses it.
    ///
    /// ```
    /// use taktsim_components::{Flow, Kpi, Registry};
    /// use taktsim_model::expr::{Arity, Signature, Type};
    ///
    /// let registry = Registry::<Flow>::new()
    ///     .with_kpi("wip", Signature::new(Arity::Exactly(1), Type::Number), Kpi::Occupancy)?;
    /// assert_eq!(registry.catalog().observables().collect::<Vec<_>>(), ["wip"]);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    pub fn with_kpi(
        mut self,
        name: &str,
        signature: Signature,
        kpi: Kpi,
    ) -> Result<Self, CatalogError> {
        self.catalog = self.catalog.with_observable(name, signature.clone())?;
        self.kpis.insert(name.to_owned(), (signature, kpi));
        Ok(self)
    }

    /// Notes that a KPI was once called `old`: a model that still says so gets an error
    /// that names `new` ([`Catalog::with_renamed_observable`]).
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry};
    ///
    /// let registry = Registry::<Flow>::new().with_renamed_kpi("on_time", "order_on_time");
    /// assert!(registry.catalog().observables().next().is_none());
    /// ```
    #[must_use]
    pub fn with_renamed_kpi(mut self, old: &str, new: &str) -> Self {
        self.catalog = self.catalog.with_renamed_observable(old, new);
        self
    }

    /// The registered KPIs, sorted by name.
    ///
    /// ```
    /// use taktsim_components::Kpi;
    ///
    /// let registry = taktsim_components::standard()?;
    /// let names: Vec<_> = registry.kpis().map(|(name, _, _)| name).collect();
    /// assert_eq!(
    ///     names,
    ///     [
    ///         "held", "inspected", "lead_time", "oee", "order_completion", "order_lateness",
    ///         "order_lead_time", "order_on_time", "order_on_time_in_full", "order_scrapped",
    ///         "order_status", "outcome_shares", "setup_share", "setups", "state_shares",
    ///         "stop_length", "stop_share", "stops", "throughput", "utilization", "wip",
    ///     ]
    /// );
    /// assert!(registry.kpis().any(|(_, _, kpi)| kpi == Kpi::Transit));
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    pub fn kpis(&self) -> impl Iterator<Item = (&str, &Signature, Kpi)> {
        self.kpis
            .iter()
            .map(|(name, (signature, kpi))| (name.as_str(), signature, *kpi))
    }

    /// The key that `entry` would need for `kpi` to say anything of it, which it does not
    /// have; `None` for a component that is measured ([`Domain::needs_key`]).
    ///
    /// ```
    /// use taktsim_components::Kpi;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: a, type: Machine, cycle_time: 1min}, {id: b, type: Machine, cycle_time: 1min}, {id: line, type: Line, stations: [a, b], takt: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, a, b, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let line = &model.document().components()[3];
    /// assert_eq!(registry.needs_key(model.document(), line, Kpi::Changeovers), Some("setup"));
    /// assert_eq!(registry.needs_key(model.document(), line, Kpi::HeldUpShare), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn needs_key(&self, document: &Document, entry: &Entry, kpi: Kpi) -> Option<&'static str> {
        D::needs_key(document, entry, kpi)
    }

    /// The places of a component of `document`: what `utilization` divides by.
    ///
    /// ```
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min, capacity: 2 parts}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// assert_eq!(registry.places(&model.document().components()[1]), 2);
    /// assert_eq!(registry.places(&model.document().components()[2]), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn places(&self, entry: &Entry) -> u32 {
        self.places
            .get(entry.type_name())
            .map_or(1, |places| places(entry))
    }

    /// The ideal time per unit of a component of `document`, by variant: what its
    /// performance is measured against (ADR-0039 §3); `None` for a type that does no
    /// work.
    ///
    /// ```
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min, ideal_cycle_time: 50s}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let ideal = registry.ideal_time(&model.document().components()[1]).ok_or("an ideal time")?;
    /// assert_eq!(ideal.times.default.to_string(), "50s");
    /// assert!(ideal.stated_for("default"));
    /// assert!(registry.ideal_time(&model.document().components()[2]).is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn ideal_time(&self, entry: &Entry) -> Option<IdealTime> {
        self.ideal
            .get(entry.type_name())
            .and_then(|ideal| ideal(entry))
    }

    /// The catalog, for the loader and the schema generator.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert_eq!(registry.catalog().types().collect::<Vec<_>>(), ["Assembly", "Buffer", "Equipment", "Inspection", "Line", "Machine", "Operator", "ShiftCalendar", "Sink", "Source", "Split"]);
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub const fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// What the registered types declare.
    ///
    /// ```
    /// let registry = taktsim_components::standard()?;
    /// assert!(registry.roles().is_station("Machine"));
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub const fn roles(&self) -> &Roles<D::Facts> {
        &self.roles
    }

    /// Whether a run of `document` draws random numbers: the union of what its
    /// components and the domain answer (ADR-0024 §5). A type this registry does
    /// not know is taken to draw.
    ///
    /// ```
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let loader = Loader::new(registry.catalog());
    /// let text = |cycle: &str| format!(
    ///     "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
    ///      components: [{{id: source, type: Source}}, {{id: cut, type: Machine, cycle_time: {cycle}}}, {{id: sink, type: Sink}}]\n\
    ///      flow: [[source, cut, sink]]\n"
    /// );
    /// let constant = loader.load_str(&text("1min"), Format::Yaml)?;
    /// assert!(!registry.draws_random(constant.document()));
    /// let drawn = loader.load_str(&text("{dist: exponential, mean: 1min}"), Format::Yaml)?;
    /// assert!(registry.draws_random(drawn.document()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn draws_random(&self, document: &Document) -> bool {
        D::draws_random(document) || self.drawing_component(document).is_some()
    }

    /// The first component of `document` that draws.
    fn drawing_component<'d>(&self, document: &'d Document) -> Option<&'d Entry> {
        document.components().iter().find(|entry| {
            self.drawing
                .get(entry.type_name())
                .is_none_or(|draws| draws(entry))
        })
    }

    /// An engine for `document`, with the components in document order
    /// (ADR-0020 §7). It runs the domain's check again, so a document loaded
    /// with another catalog cannot reach the engine unchecked. Can be called
    /// once per seed, from several threads. Whether a wait of the run never
    /// ends is not kept here; [`prepare`](Self::prepare) keeps it for its
    /// [`RunReport`].
    ///
    /// # Errors
    ///
    /// A [`BuildError`] naming the component's field path.
    ///
    /// ```
    /// use taktsim_core::EngineConfig;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let engine = registry.build(model.document(), EngineConfig::new(7))?;
    /// assert_eq!(engine.config().seed, 7);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn build(
        &self,
        document: &Document,
        config: EngineConfig,
    ) -> Result<Engine<D::Message>, BuildError> {
        self.build_for(document, config, &ClockEnd::default())
    }

    /// [`build`](Self::build), with the run's [`ClockEnd`] in every wiring.
    fn build_for(
        &self,
        document: &Document,
        config: EngineConfig,
        clock_end: &ClockEnd,
    ) -> Result<Engine<D::Message>, BuildError> {
        let mut findings = Findings::new();
        self.catalog.check(document, &mut findings);
        findings
            .finish()
            .map_err(|errors| BuildError::Model(Box::new(errors)))?;
        let shared = D::prepare(document, &self.roles)?;
        let (upstream, downstream) = neighbours(document);
        let none: Vec<String> = Vec::new();
        let mut engine = Engine::new(config);
        for entry in document.components() {
            let Some(builder) = self.builders.get(entry.type_name()) else {
                return Err(BuildError::UnknownType {
                    path: entry.path().clone(),
                    type_name: entry.type_name().to_owned(),
                    registered: self.builders.keys().map(|t| (*t).to_owned()).collect(),
                });
            };
            let wiring = Wiring {
                id: entry.id(),
                path: entry.path(),
                upstream: upstream.get(entry.id()).unwrap_or(&none),
                downstream: downstream.get(entry.id()).unwrap_or(&none),
                shared: &shared,
                clock_end,
            };
            let behaviour = builder(entry, &wiring)?;
            engine
                .add_component(entry.id(), behaviour)
                .map_err(|source| BuildError::Engine {
                    path: entry.path().clone(),
                    source: Box::new(source),
                })?;
        }
        Ok(engine)
    }

    /// A run of `model`, ready to go: the engine, its header and its limits,
    /// together, so a header cannot name a seed that did not run. The horizon is
    /// always the model's; [`Model::with_horizon`] makes another version.
    ///
    /// # Errors
    ///
    /// [`RunFailure::NoSeed`] without a seed in the options or the model,
    /// [`RunFailure::DrawsRandom`] if [`RunOptions::no_seed`] asks for no seed
    /// and the model draws, or [`RunFailure::Build`].
    ///
    /// ```
    /// use taktsim_components::RunOptions;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m, seed: 42}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let prepared = registry.prepare(&model, RunOptions::new())?;
    /// assert_eq!(prepared.header().seed, Some(42));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare<'a>(
        &self,
        model: &Model,
        options: RunOptions<'a>,
    ) -> Result<Prepared<'a, D>, RunFailure> {
        let document = model.document();
        let seed_path = || {
            FieldPath::from(vec![
                Segment::Key("model".to_owned()),
                Segment::Key("seed".to_owned()),
            ])
        };
        let seed = match options.without_seed {
            Some(internal) => {
                if let Some(entry) = self.drawing_component(document) {
                    return Err(RunFailure::DrawsRandom {
                        path: entry.path().clone(),
                    });
                }
                if D::draws_random(document) {
                    return Err(RunFailure::DrawsRandom { path: seed_path() });
                }
                internal
            }
            None => match options.seed.or_else(|| document.model().seed()) {
                Some(seed) => seed,
                None => return Err(RunFailure::NoSeed { path: seed_path() }),
            },
        };
        let mut config = EngineConfig::new(seed);
        if !options.checks {
            config = config.without_checks();
        }
        let clock_end = ClockEnd::default();
        let engine = self
            .build_for(document, config, &clock_end)
            .map_err(|e| RunFailure::Build(Box::new(e)))?;
        let mut header = Header::for_engine(
            &engine,
            ModelHash::from_bytes(*model.hash().as_bytes()),
            SystemHash::from_bytes(*model.system_hash().as_bytes()),
        );
        if options.without_seed.is_some() {
            header.seed = None;
        }
        Ok(Prepared {
            engine,
            clock_end,
            header,
            paths: document
                .components()
                .iter()
                .map(|c| c.path().clone())
                .collect(),
            hold_fewer: document
                .components()
                .iter()
                .map(|c| self.roles.hold_fewer(c.type_name()))
                .collect(),
            until: SimTime::from_nanos(document.experiment().horizon().as_nanos()),
            max_events: options.max_events,
            cancel: options.cancel,
            audit: options.checks.then(|| D::audit(document)).flatten(),
        })
    }
}

/// The ids next to each component.
type Neighbours<'a> = BTreeMap<&'a str, Vec<String>>;

/// Each component's neighbours in declared order: upstream and downstream.
fn neighbours(document: &Document) -> (Neighbours<'_>, Neighbours<'_>) {
    let mut upstream = Neighbours::new();
    let mut downstream = Neighbours::new();
    for edge in document.flow() {
        for from in edge.from() {
            for to in edge.to() {
                // A pair can repeat after a condition (ADR-0023 §1).
                let targets: &mut Vec<String> = downstream.entry(from.id()).or_default();
                if !targets.iter().any(|t| t == to.id()) {
                    targets.push(to.id().to_owned());
                }
                let feeders: &mut Vec<String> = upstream.entry(to.id()).or_default();
                if !feeders.iter().any(|f| f == from.id()) {
                    feeders.push(from.id().to_owned());
                }
            }
        }
    }
    (upstream, downstream)
}

/// How a run is asked for: everything except the model. The horizon is not
/// here: it is always the model's.
///
/// ```
/// use taktsim_components::RunOptions;
///
/// let options = RunOptions::new().seed(7).max_events(1000);
/// assert_eq!((options.seed, options.max_events, options.checks), (Some(7), Some(1000), true));
/// assert!(!options.without_checks().checks);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct RunOptions<'a> {
    /// The seed; `None` takes the model's. Neither is an error, never entropy
    /// and never an unstated default.
    pub seed: Option<u64>,
    /// Whether invariants and conservation are checked after every event. On
    /// by default (spec §7 Layer 3).
    pub checks: bool,
    /// The most events the run processes.
    pub max_events: Option<u64>,
    /// Once set, the run stops, e.g. a wall-clock budget kept by the caller.
    pub cancel: Option<&'a AtomicBool>,
    /// A run with no seed: the engine's internal seed, which the header does not
    /// state. Set by [`no_seed`](Self::no_seed) and
    /// [`no_seed_check`](Self::no_seed_check).
    without_seed: Option<u64>,
}

impl Default for RunOptions<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> RunOptions<'a> {
    /// The model's seed, checks on, no limits.
    ///
    /// ```
    /// assert!(taktsim_components::RunOptions::new().checks);
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            seed: None,
            checks: true,
            max_events: None,
            cancel: None,
            without_seed: None,
        }
    }

    /// With this seed instead of the model's.
    ///
    /// ```
    /// assert_eq!(taktsim_components::RunOptions::new().seed(3).seed, Some(3));
    /// ```
    #[must_use]
    pub const fn seed(self, seed: u64) -> Self {
        Self {
            seed: Some(seed),
            without_seed: None,
            ..self
        }
    }

    /// A run with no seed, for a model that draws nothing (ADR-0024 §5). The
    /// header states none and the engine has an internal seed of 0, which
    /// nothing may depend on. [`Registry::prepare`] refuses it for a model that
    /// draws.
    ///
    /// ```
    /// use taktsim_components::{RunFailure, RunOptions};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let loader = Loader::new(registry.catalog());
    /// let text = |cycle: &str| format!(
    ///     "format: \"1.0\"\nmodel: {{name: m, seed: 42}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
    ///      components: [{{id: source, type: Source}}, {{id: cut, type: Machine, cycle_time: {cycle}}}, {{id: sink, type: Sink}}]\n\
    ///      flow: [[source, cut, sink]]\n"
    /// );
    /// let exact = loader.load_str(&text("1min"), Format::Yaml)?;
    /// let prepared = registry.prepare(&exact, RunOptions::new().no_seed())?;
    /// assert_eq!(prepared.header().seed, None);
    ///
    /// let drawn = loader.load_str(&text("{dist: exponential, mean: 1min}"), Format::Yaml)?;
    /// let refused = registry.prepare(&drawn, RunOptions::new().no_seed());
    /// assert!(matches!(refused, Err(RunFailure::DrawsRandom { .. })));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn no_seed(self) -> Self {
        Self {
            seed: None,
            without_seed: Some(0),
            ..self
        }
    }

    /// As [`no_seed`](Self::no_seed), with an internal seed of 1: for replaying a
    /// run with no seed under another seed, so a false claim of drawing nothing
    /// diverges (ADR-0024 §5).
    ///
    /// ```
    /// use taktsim_components::RunOptions;
    /// use taktsim_core::NoTrace;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let (trace, _) = registry.prepare(&model, RunOptions::new().no_seed())?.run_traced(Vec::new())?;
    /// let report = registry.prepare(&model, RunOptions::new().no_seed_check())?.replay(trace.as_slice())?;
    /// assert!(report.events > 0);
    /// # let _ = NoTrace;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn no_seed_check(self) -> Self {
        Self {
            seed: None,
            without_seed: Some(1),
            ..self
        }
    }

    /// With checks off (`--fast`): only for calibration inner loops after one
    /// checked run.
    ///
    /// ```
    /// assert!(!taktsim_components::RunOptions::new().without_checks().checks);
    /// ```
    #[must_use]
    pub const fn without_checks(self) -> Self {
        Self {
            checks: false,
            ..self
        }
    }

    /// Stopping after `n` events.
    ///
    /// ```
    /// assert_eq!(taktsim_components::RunOptions::new().max_events(5).max_events, Some(5));
    /// ```
    #[must_use]
    pub const fn max_events(self, n: u64) -> Self {
        Self {
            max_events: Some(n),
            ..self
        }
    }

    /// Stopping as soon as `flag` is set.
    ///
    /// ```
    /// use std::sync::atomic::AtomicBool;
    ///
    /// let flag = AtomicBool::new(false);
    /// assert!(taktsim_components::RunOptions::new().cancel_on(&flag).cancel.is_some());
    /// ```
    #[must_use]
    pub const fn cancel_on(self, flag: &'a AtomicBool) -> Self {
        Self {
            cancel: Some(flag),
            ..self
        }
    }
}

/// A run that is ready to go.
///
/// ```
/// use taktsim_components::RunOptions;
/// use taktsim_core::NoTrace;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// let report = registry.prepare(&model, RunOptions::new())?.run(&mut NoTrace)?;
/// assert_eq!(report.items.delivered.get(), 60);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Prepared<'a, D: Domain> {
    engine: Engine<D::Message>,
    clock_end: ClockEnd,
    header: Header,
    /// The field path of each component's entry, in engine order.
    paths: Vec<FieldPath>,
    /// What makes each component hold fewer items, by its type, in engine order.
    hold_fewer: Vec<Option<&'static str>>,
    until: SimTime,
    max_events: Option<u64>,
    cancel: Option<&'a AtomicBool>,
    /// The domain's own check, unless checks are off.
    audit: Option<Box<dyn Audit<D::Message>>>,
}

impl<D: Domain> fmt::Debug for Prepared<'_, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prepared")
            .field("header", &self.header)
            .field("until", &self.until)
            .field("max_events", &self.max_events)
            .finish_non_exhaustive()
    }
}

impl<D: Domain> Prepared<'_, D> {
    /// Runs the engine to the horizon or a limit of the options, in steps short
    /// enough that no component addresses more than [`TIMERS_PER_INSTANT`]
    /// events to itself at one instant unnoticed (ADR-0022 §6). The steps leave
    /// the events, and so the trace, exactly as one call would.
    ///
    /// The engine's cancel flag is the run layer's own: the watch sets it once
    /// more than [`MAX_ITEMS_ALIVE`] items are alive (ADR-0028), so the engine
    /// stops before the next event, and passes the caller's flag on at every
    /// record and before every step.
    fn drive(&mut self, trace: &mut dyn TraceSink<D::Message>) -> Result<RunSummary, RunFailure> {
        let halt = AtomicBool::new(false);
        let mut watch = Watch::new(trace, self.paths.len(), &halt, self.cancel);
        watch.audit = self.audit.take();
        let mut events: u64 = 0;
        loop {
            watch.pass_cancel_on();
            // At most this many events before the budget is passed: each event
            // adds at most one to one component's count.
            let room = (TIMERS_PER_INSTANT + 1).saturating_sub(watch.most);
            let step = self
                .max_events
                .map_or(room, |max| room.min(max.saturating_sub(events)));
            let limits = RunLimits {
                until: self.until,
                max_events: Some(step),
                cancel: Some(&halt),
            };
            let summary = self
                .engine
                .run(limits, &mut watch)
                .map_err(|e| RunFailure::Run(Box::new(e)))?;
            events += summary.events;
            // A step ends between two events.
            watch.audit_event();
            if let Some(broken) = watch.broken.take() {
                return Err(self.broken(broken));
            }
            if watch.most > TIMERS_PER_INSTANT {
                return Err(self.clock_stopped(&watch));
            }
            if let Some(past) = watch.past {
                return Err(self.too_many_items(&watch, past));
            }
            let limit_reached = self.max_events == Some(events);
            match summary.outcome {
                RunOutcome::EventLimit if !limit_reached => {}
                RunOutcome::EventLimit
                | RunOutcome::Horizon
                | RunOutcome::Idle
                | RunOutcome::Cancelled => {
                    return Ok(RunSummary {
                        outcome: summary.outcome,
                        events,
                        now: summary.now,
                    });
                }
            }
        }
    }

    /// The failure of a run that broke what the domain checks, as for an invariant of a
    /// component.
    fn broken(
        &self,
        Broken {
            by,
            time,
            violation,
        }: Broken,
    ) -> RunFailure {
        let names = &self.header.components;
        RunFailure::Run(Box::new(RunError::Invariant {
            component: names.get(by.index()).cloned().unwrap_or_default(),
            time,
            violation,
            recent: Vec::new(),
        }))
    }

    /// The failure of a run whose clock stopped moving, naming the component
    /// that kept addressing events to itself.
    fn clock_stopped(&self, watch: &Watch<'_, D::Message>) -> RunFailure {
        let index = watch.who.map_or(0, ComponentId::index);
        RunFailure::ClockStopped {
            path: self.paths.get(index).cloned().unwrap_or_default(),
            component: self
                .header
                .components
                .get(index)
                .cloned()
                .unwrap_or_default(),
            time: watch.instant,
            timers: watch.most,
            events: watch.events,
        }
    }

    /// The failure of a run with more than [`MAX_ITEMS_ALIVE`] items alive
    /// (ADR-0028 §5): it names the fullest component whose type gives an entry to
    /// hold fewer ([`ComponentType::HOLD_FEWER`]), with that entry, the first in
    /// engine order of equal ones; if none of those holds an item, or the components
    /// without such an entry together hold more than half, the fullest of these, with no
    /// example. And the component that created the item
    /// past the limit.
    fn too_many_items(&self, watch: &Watch<'_, D::Message>, past: Past) -> RunFailure {
        // Of the components with an entry to hold fewer, or of those without one.
        let fullest = |with_entry: bool| {
            let mut most: Option<(usize, u64)> = None;
            for (index, &held) in watch.held.iter().enumerate() {
                let has_entry = self.hold_fewer.get(index).copied().flatten().is_some();
                if has_entry == with_entry && held > most.map_or(0, |(_, most)| most) {
                    most = Some((index, held));
                }
            }
            most
        };
        // Together more than half without an entry to hold fewer: a return lane without a
        // bound, not a Buffer that is only full (ADR-0053 §3).
        let without_entry: u64 = watch
            .held
            .iter()
            .zip(&self.hold_fewer)
            .filter(|(_, entry)| entry.is_none())
            .map(|(held, _)| *held)
            .sum();
        let named_with_entry = without_entry <= watch.alive / 2;
        let (index, held) = fullest(named_with_entry)
            .or_else(|| fullest(!named_with_entry))
            .unwrap_or((0, 0));
        let name = |index: usize| {
            self.header
                .components
                .get(index)
                .cloned()
                .unwrap_or_default()
        };
        RunFailure::TooManyItems {
            path: self.paths.get(index).cloned().unwrap_or_default(),
            component: name(index),
            held,
            example: self
                .hold_fewer
                .get(index)
                .copied()
                .flatten()
                .map(str::to_owned),
            created_by: name(past.by.index()),
            time: past.time,
            items: watch.alive,
        }
    }

    /// The trace header of this run, taken from its engine.
    ///
    /// ```
    /// use taktsim_components::RunOptions;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let prepared = registry.prepare(&model, RunOptions::new().seed(9))?;
    /// assert_eq!(prepared.header().seed, Some(9));
    /// assert_eq!(prepared.header().components, ["source", "sink"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// Runs to the model's horizon, or a limit of the options, recording to
    /// `trace`.
    ///
    /// # Errors
    ///
    /// [`RunFailure::Run`] if the run fails, [`RunFailure::ClockStopped`] if its
    /// clock stops moving, [`RunFailure::TooManyItems`] if more than
    /// [`MAX_ITEMS_ALIVE`] items are alive at once.
    ///
    /// ```
    /// use taktsim_components::RunOptions;
    /// use taktsim_core::{NoTrace, RunOutcome};
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let report = registry.prepare(&model, RunOptions::new().seed(1).max_events(3))?.run(&mut NoTrace)?;
    /// assert_eq!(report.summary.outcome, RunOutcome::EventLimit);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn run(mut self, trace: &mut dyn TraceSink<D::Message>) -> Result<RunReport, RunFailure> {
        let summary = self.drive(trace)?;
        Ok(RunReport {
            summary,
            items: self.engine.item_counts(),
            wait_never_ends: self.clock_end.any_wait_never_ends(),
            trace: None,
        })
    }

    /// Runs and writes the trace to `out`, always stating how the run ended
    /// (ADR-0022 §9). Returns `out` and the report.
    ///
    /// If the run fails, every record up to the failure is still written and
    /// `out` flushed, without an end marker, so the trace reads as cut off
    /// after the event trace that led to the failure (spec §4, ADR-0021). Pass
    /// `&mut out` to keep an in-memory output on failure.
    ///
    /// # Errors
    ///
    /// [`RunFailure::Write`] if the trace cannot be written, [`RunFailure::Run`]
    /// if the run fails, [`RunFailure::ClockStopped`] if its clock stops moving and
    /// [`RunFailure::TooManyItems`] if more than [`MAX_ITEMS_ALIVE`] items are alive
    /// at once (whether or not its trace could be written).
    ///
    /// ```
    /// use taktsim_components::RunOptions;
    /// use taktsim_core::RunOutcome;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let (bytes, report) = registry.prepare(&model, RunOptions::new().seed(1))?.run_traced(Vec::new())?;
    /// let trace = report.trace.ok_or("a trace was written")?;
    /// assert_eq!(trace.bytes, bytes.len() as u64);
    /// assert_eq!(trace.end.map(|e| e.outcome), Some(RunOutcome::Horizon));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn run_traced<W: Write>(mut self, out: W) -> Result<(W, RunReport), RunFailure> {
        let mut writer = TraceWriter::<W, D::Message>::new(out, &self.header)
            .map_err(|e| RunFailure::Write(Box::new(e)))?;
        let summary = match self.drive(&mut writer) {
            Ok(summary) => summary,
            Err(failure) => {
                // The records that led to the failure reach `out` (spec §4).
                // The run's error is the one to report; if the trace cannot be
                // written either, it reads as cut off earlier.
                drop(writer.abandon());
                return Err(failure);
            }
        };
        writer.run_ended(&summary);
        let (out, trace) = writer
            .finish()
            .map_err(|e| RunFailure::Write(Box::new(e)))?;
        Ok((
            out,
            RunReport {
                summary,
                items: self.engine.item_counts(),
                wait_never_ends: self.clock_end.any_wait_never_ends(),
                trace: Some(trace),
            },
        ))
    }
}

/// The most events one component may address to itself at one instant, its
/// timers, before a run ends with [`RunFailure::ClockStopped`] (ADR-0022 §6).
///
/// A duration whose draws almost always round to 0 ns, such as a gamma of mean
/// 1 s and cv 10⁶, loads, and then keeps its timer landing at the instant it was
/// set, so the clock would never move. The budget ends such a run the same way on
/// every PC: it counts events, never wall-clock time or memory, and it is always
/// on.
///
/// Counted per component, of the events it addresses to itself, because that is
/// what the model's limits bound: a component's timers at one instant are at most
/// one per unit in cycle (at most 65,535) plus a failure, a repair and a setup,
/// and a timer set at an instant lands at it again only on a draw of 0 ns. All
/// events at an instant have no such bound, since any number of Sources may
/// release a batch of 65,535 parts at the same instant. One million is about 15
/// times the most a component can reach without a run of 0 ns draws: a reading
/// for the owner, not a measurement.
///
/// ```
/// assert_eq!(taktsim_components::TIMERS_PER_INSTANT, 1_000_000);
/// ```
pub const TIMERS_PER_INSTANT: u64 = 1_000_000;

/// The most items alive at once, created and not yet disposed of, before a run
/// ends with [`RunFailure::TooManyItems`] (ADR-0028).
///
/// A Source whose intervals are short against what the line can take fills a
/// Buffer of 10¹² places, and a Source whose interval draws 0 ns does so at one
/// instant. Without a limit such a run grows until memory decides, which happens
/// at a different point on every PC. The limit ends it the same way on every PC:
/// it counts items, never bytes or wall-clock time, it is always on, and no model
/// or option changes it.
///
/// One million is about 15 times the most a single `batch`, Machine `capacity`
/// or on-demand fill may hold (65,535). At an estimated 220 bytes an item alive
/// (ADR-0028, to be measured on the CI proxy) it is some 220 MB: a tenth of a
/// replication's 2 GB, and room for two replications on ADR-0010's minimum
/// machine of 4 GB.
///
/// ```
/// assert_eq!(taktsim_components::MAX_ITEMS_ALIVE, 1_000_000);
/// ```
pub const MAX_ITEMS_ALIVE: u64 = 1_000_000;

/// Where and when the item past [`MAX_ITEMS_ALIVE`] was created.
#[derive(Debug, Clone, Copy)]
struct Past {
    by: ComponentId,
    time: SimTime,
}

/// What the domain's check found broken, where and when.
struct Broken {
    by: ComponentId,
    time: SimTime,
    violation: Violation,
}

/// Passes every record on, counts what each component addresses to itself at
/// the current instant, counts the items alive (ADR-0028), and has the domain check
/// what it can (ADR-0054 §5).
struct Watch<'t, M> {
    inner: &'t mut dyn TraceSink<M>,
    /// The instant of the last event.
    instant: SimTime,
    /// Events at `instant`.
    events: u64,
    /// Events each component addressed to itself at `instant`, by index.
    timers: Vec<u64>,
    /// The indices whose count is not zero, to reset them.
    touched: Vec<usize>,
    /// The highest count at `instant`, and the first component to reach it.
    most: u64,
    who: Option<ComponentId>,
    /// Items created and not yet disposed of.
    alive: u64,
    /// Items each component holds, by index; an item in transit counts with the
    /// component that sent it until its event is delivered.
    held: Vec<u64>,
    /// The item past [`MAX_ITEMS_ALIVE`], once there is one.
    past: Option<Past>,
    /// The engine's cancel flag: set past the limit, or once `cancel` is.
    stop: &'t AtomicBool,
    /// The caller's cancel flag.
    cancel: Option<&'t AtomicBool>,
    /// The domain's check, until something is broken.
    audit: Option<Box<dyn Audit<M>>>,
    broken: Option<Broken>,
}

impl<'t, M> Watch<'t, M> {
    fn new(
        inner: &'t mut dyn TraceSink<M>,
        components: usize,
        stop: &'t AtomicBool,
        cancel: Option<&'t AtomicBool>,
    ) -> Self {
        Self {
            inner,
            instant: SimTime::START,
            events: 0,
            timers: vec![0; components],
            touched: Vec::new(),
            most: 0,
            who: None,
            alive: 0,
            held: vec![0; components],
            past: None,
            stop,
            cancel,
            audit: None,
            broken: None,
        }
    }

    /// Keeps what the domain's check found first, and stops the run.
    fn audited(&mut self, found: Result<(), (ComponentId, Violation)>) {
        if let Err((by, violation)) = found {
            self.broken = Some(Broken {
                by,
                time: self.instant,
                violation,
            });
            self.audit = None;
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The records of the last event are all there.
    fn audit_event(&mut self) {
        if let Some(found) = self.audit.as_mut().map(|audit| audit.event_ended()) {
            self.audited(found);
        }
    }

    /// Passes the caller's cancel flag on to the engine's.
    fn pass_cancel_on(&self) {
        if self.cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Counts an event at `time` that `from` addressed to `target`.
    fn event(&mut self, time: SimTime, target: ComponentId, from: ComponentId) {
        if time != self.instant {
            self.instant = time;
            self.events = 0;
            for index in self.touched.drain(..) {
                if let Some(count) = self.timers.get_mut(index) {
                    *count = 0;
                }
            }
            self.most = 0;
            self.who = None;
        }
        self.events += 1;
        if target == from
            && let Some(count) = self.timers.get_mut(target.index())
        {
            if *count == 0 {
                self.touched.push(target.index());
            }
            *count += 1;
            if *count > self.most {
                self.most = *count;
                self.who = Some(target);
            }
        }
    }

    /// One item more or fewer in component `index`.
    fn hold(&mut self, index: usize, change: Change) {
        if let Some(held) = self.held.get_mut(index) {
            *held = match change {
                Change::More => held.saturating_add(1),
                Change::Fewer => held.saturating_sub(1),
            };
        }
    }
}

/// One item more or fewer.
#[derive(Debug, Clone, Copy)]
enum Change {
    More,
    Fewer,
}

impl<M> TraceSink<M> for Watch<'_, M> {
    fn record(&mut self, record: &TraceRecord<'_, M>) {
        if matches!(record, TraceRecord::Event { .. }) {
            self.audit_event();
        }
        match record {
            TraceRecord::Event {
                time,
                target,
                from,
                item,
                ..
            } => {
                self.event(*time, *target, *from);
                if item.is_some() {
                    self.hold(from.index(), Change::Fewer);
                    self.hold(target.index(), Change::More);
                }
            }
            TraceRecord::ItemCreated { time, by, .. } => {
                self.alive = self.alive.saturating_add(1);
                self.hold(by.index(), Change::More);
                if self.alive > MAX_ITEMS_ALIVE && self.past.is_none() {
                    self.past = Some(Past {
                        by: *by,
                        time: *time,
                    });
                    self.stop.store(true, Ordering::Relaxed);
                }
            }
            TraceRecord::ItemDisposed { by, .. } => {
                self.alive = self.alive.saturating_sub(1);
                self.hold(by.index(), Change::Fewer);
            }
            TraceRecord::Note { .. } | TraceRecord::Decision { .. } => {}
        }
        if let Some(found) = self.audit.as_mut().map(|audit| audit.record(record)) {
            self.audited(found);
        }
        self.inner.record(record);
        // After the sink, so a flag set while it records stops the run before the
        // next event.
        self.pass_cancel_on();
    }
}

impl<D: Domain> Prepared<'_, D> {
    /// Re-executes the run recorded in `reader` with this engine and compares it
    /// at every event (ADR-0021), through the registry, so a caller needs no
    /// type of the domain. It compares the seed if the trace states one.
    ///
    /// # Errors
    ///
    /// [`RunFailure::Replay`] if the trace cannot be read or the replay differs.
    ///
    /// ```
    /// use taktsim_components::RunOptions;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let (trace, written) = registry.prepare(&model, RunOptions::new())?.run_traced(Vec::new())?;
    /// let report = registry.prepare(&model, RunOptions::new())?.replay(trace.as_slice())?;
    /// assert_eq!(Some(report.hash), written.trace.map(|t| t.hash));
    /// assert!(registry.prepare(&model, RunOptions::new().seed(2))?.replay(trace.as_slice()).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn replay<R: Read>(mut self, reader: R) -> Result<ReplayReport, RunFailure> {
        let trace = TraceReader::<R, D::Message>::new(reader)
            .map_err(|e| RunFailure::Replay(Box::new(ReplayError::Trace(e))))?;
        replay(trace, &mut self.engine).map_err(|e| RunFailure::Replay(Box::new(e)))
    }
}

/// What a run did.
///
/// ```
/// use taktsim_components::RunReport;
/// use taktsim_core::{ItemCounts, RunOutcome, RunSummary};
///
/// let report = RunReport {
///     summary: RunSummary { outcome: RunOutcome::Idle, events: 0, now: "1h".parse()? },
///     items: ItemCounts::default(),
///     wait_never_ends: false,
///     trace: None,
/// };
/// assert_eq!(report.items.delivered.get(), 0);
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct RunReport {
    /// Why it stopped, how many events, and the clock.
    pub summary: RunSummary,
    /// Items by where they are or how they left.
    pub items: ItemCounts,
    /// Whether a component has a wait that ends past the end of the clock and so
    /// never ends (ADR-0022 §6), as its [`ClockEnd`] says. Its event is after
    /// every horizon: with it, core's [`RunOutcome::Idle`](taktsim_core::RunOutcome::Idle)
    /// means the run reached its horizon, not that it ran dry (ADR-0024 §3).
    pub wait_never_ends: bool,
    /// What the trace holds, if it was written by
    /// [`run_traced`](Prepared::run_traced).
    pub trace: Option<Summary>,
}

/// Why a document cannot become an engine. Each variant names the field path,
/// what was found, what is allowed and one valid example, as fields for the
/// CLI and any other client (spec §5, §7 Layer 1).
///
/// ```
/// use taktsim_components::BuildError;
/// use taktsim_model::{FieldPath, Segment};
///
/// let e = BuildError::UnknownType {
///     path: FieldPath::from(vec![Segment::Key("components".into()), Segment::Index(1)]),
///     type_name: "Conveyor".into(),
///     registered: vec!["Machine".into(), "Sink".into()],
/// };
/// assert_eq!(e.path().map(ToString::to_string).as_deref(), Some("components[1]"));
/// assert_eq!(e.found().as_deref(), Some("Conveyor"));
/// assert_eq!(e.allowed().as_deref(), Some("a component type of this registry: Machine, Sink"));
/// assert_eq!(e.example().as_deref(), Some("type: Machine"));
/// assert_eq!(
///     e.to_string(),
///     "components[1]: this registry has no component type `Conveyor`; load the model with the registry that runs it"
/// );
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BuildError {
    /// The document breaks what the domain checks: every error with its field
    /// path, what was found, what is allowed and an example.
    #[error("{0}")]
    Model(#[source] Box<LoadErrors>),
    /// The registry has no such component type: the document was loaded with
    /// another catalog.
    #[error(
        "{path}: this registry has no component type `{type_name}`; load the model with the registry that runs it"
    )]
    UnknownType {
        /// The entry.
        path: FieldPath,
        /// The type.
        type_name: String,
        /// The registry's types, sorted.
        registered: Vec<String>,
    },
    /// The entry's parameters are not this registry's type of that name: the
    /// document was loaded with another catalog.
    #[error(
        "{path}: the parameters of `{type_name}` are of another type than this registry's; load the model with the registry that runs it"
    )]
    WrongParameters {
        /// The entry.
        path: FieldPath,
        /// The type.
        type_name: String,
        /// One valid entry of this registry's type.
        example: &'static str,
    },
    /// A distribution cannot be sampled. A distribution the loader read always
    /// can.
    #[error("{path}: {source}")]
    Distribution {
        /// The entry.
        path: FieldPath,
        /// Why.
        #[source]
        source: Box<DistributionError>,
    },
    /// A variant name the model's list does not hold. A check at load time
    /// finds every such name first.
    #[error(
        "{path}: no variant `{name}` in this model; declare it on a Source, e.g. `variants: {{{name}: 100%}}`"
    )]
    UnknownVariant {
        /// The entry.
        path: FieldPath,
        /// The name.
        name: String,
        /// The variants the model declares, sorted.
        declared: Vec<String>,
    },
    /// A product that `products` does not hold. A check at load time finds every such
    /// name first.
    #[error("{path}: no product `{name}` in this model; declare it in `products`")]
    UnknownProduct {
        /// The entry.
        path: FieldPath,
        /// The name.
        name: String,
    },
    /// A condition that does not type-check. A check at load time finds every
    /// such condition first.
    #[error("{path}: in `{text}`: {source}")]
    Condition {
        /// Where it is written.
        path: FieldPath,
        /// As written.
        text: String,
        /// Why.
        #[source]
        source: Box<ExprError>,
    },
    /// The model's variant names cannot be compared in a condition. A check at load
    /// time finds that first.
    #[error("the model's variant names: {source}")]
    Conditions {
        /// Why.
        #[source]
        source: Box<EnvError>,
    },
    /// The engine refuses the component.
    #[error("{path}: {source}")]
    Engine {
        /// The entry.
        path: FieldPath,
        /// Why.
        #[source]
        source: Box<EngineError>,
    },
}

impl BuildError {
    /// The field path of what cannot be built: the first error's, for
    /// [`Model`](Self::Model).
    ///
    /// ```
    /// use taktsim_components::BuildError;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = BuildError::WrongParameters {
    ///     path: FieldPath::default(),
    ///     type_name: "Sink".into(),
    ///     example: "{id: sink, type: Sink}",
    /// };
    /// assert_eq!(e.path().map(ToString::to_string).as_deref(), Some("(document)"));
    /// ```
    #[must_use]
    pub fn path(&self) -> Option<&FieldPath> {
        Some(match self {
            Self::Model(errors) => errors.first().path(),
            Self::UnknownType { path, .. }
            | Self::WrongParameters { path, .. }
            | Self::Distribution { path, .. }
            | Self::UnknownVariant { path, .. }
            | Self::UnknownProduct { path, .. }
            | Self::Condition { path, .. }
            | Self::Engine { path, .. } => path,
            Self::Conditions { .. } => return None,
        })
    }

    /// What was found: the first error's, for [`Model`](Self::Model).
    ///
    /// ```
    /// use taktsim_components::BuildError;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = BuildError::UnknownVariant {
    ///     path: FieldPath::default(),
    ///     name: "gold".into(),
    ///     declared: vec!["basic".into(), "premium".into()],
    /// };
    /// assert_eq!(e.found().as_deref(), Some("gold"));
    /// ```
    #[must_use]
    pub fn found(&self) -> Option<String> {
        match self {
            Self::Model(errors) => errors.first().kind().found(),
            Self::UnknownType { type_name, .. } => Some(type_name.clone()),
            Self::WrongParameters { type_name, .. } => Some(format!(
                "parameters of `{type_name}` read by another catalog"
            )),
            Self::UnknownVariant { name, .. } | Self::UnknownProduct { name, .. } => {
                Some(name.clone())
            }
            Self::Condition { text, source, .. } => Some(format!("`{text}`: {source}")),
            Self::Distribution { source, .. } => Some(source.to_string()),
            Self::Conditions { source } => Some(source.to_string()),
            Self::Engine { source, .. } => Some(source.to_string()),
        }
    }

    /// What is allowed: the first error's, for [`Model`](Self::Model).
    ///
    /// ```
    /// use taktsim_components::BuildError;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = BuildError::UnknownVariant {
    ///     path: FieldPath::default(),
    ///     name: "gold".into(),
    ///     declared: vec!["basic".into(), "premium".into()],
    /// };
    /// assert_eq!(
    ///     e.allowed().as_deref(),
    ///     Some("a variant a Source of the model declares: basic, premium")
    /// );
    /// ```
    #[must_use]
    pub fn allowed(&self) -> Option<String> {
        match self {
            Self::Model(errors) => errors.first().kind().allowed(),
            Self::UnknownType { registered, .. } => Some(format!(
                "a component type of this registry: {}",
                registered.join(", ")
            )),
            Self::WrongParameters { type_name, .. } => Some(format!(
                "parameters read by this registry's `{type_name}`: load the model with the \
                 registry that runs it"
            )),
            Self::UnknownVariant { declared, .. } => Some(format!(
                "a variant a Source of the model declares: {}",
                declared.join(", ")
            )),
            Self::UnknownProduct { .. } => Some("a product of the section `products`".to_owned()),
            Self::Distribution { .. } => Some("a distribution that can be sampled".to_owned()),
            Self::Condition { .. } => Some(
                "a boolean condition over the unit's `variant`, `priority` and, in a model with \
                 materials, `material`, with no functions or component ids"
                    .to_owned(),
            ),
            Self::Conditions { .. } => Some("variant names a condition can compare".to_owned()),
            Self::Engine { .. } => {
                Some("a component the engine accepts: an id used once in the model".to_owned())
            }
        }
    }

    /// One valid value: the first error's, for [`Model`](Self::Model); `None`
    /// only where there is none to give, such as a registry with no types.
    ///
    /// ```
    /// use taktsim_components::BuildError;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = BuildError::UnknownVariant {
    ///     path: FieldPath::default(),
    ///     name: "gold".into(),
    ///     declared: vec!["basic".into(), "premium".into()],
    /// };
    /// assert_eq!(e.example().as_deref(), Some("basic"));
    /// ```
    #[must_use]
    pub fn example(&self) -> Option<String> {
        match self {
            Self::Model(errors) => errors.first().example(),
            Self::UnknownType { registered, .. } => {
                registered.first().map(|t| format!("type: {t}"))
            }
            Self::WrongParameters { example, .. } => Some((*example).to_owned()),
            Self::UnknownVariant { name, declared, .. } => Some(
                declared
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("variants: {{{name}: 100%}}")),
            ),
            Self::UnknownProduct { .. } => Some(
                "products: [{id: frame-assembly, bom: [{material: frame, qty: 1 parts}]}]"
                    .to_owned(),
            ),
            Self::Distribution { .. } => {
                Some("{dist: lognormal, mean: 42s, sigma: 0.08}".to_owned())
            }
            Self::Condition { .. } => Some("variant == 'premium'".to_owned()),
            Self::Conditions { .. } => Some("{basic: 80%, premium: 20%}".to_owned()),
            Self::Engine { .. } => Some("weld-1".to_owned()),
        }
    }
}

/// Why a run could not be done.
///
/// ```
/// use taktsim_components::RunFailure;
/// use taktsim_model::{FieldPath, Segment};
///
/// let e = RunFailure::NoSeed {
///     path: FieldPath::from(vec![Segment::Key("model".into()), Segment::Key("seed".into())]),
/// };
/// assert_eq!(
///     e.to_string(),
///     "model.seed: no seed: give one in the run options or in the model, e.g. `model: {name: line-a, seed: 42}`; a run never takes one from entropy"
/// );
/// assert_eq!(e.path().map(ToString::to_string).as_deref(), Some("model.seed"));
/// assert_eq!(e.example().as_deref(), Some("model: {name: line-a, seed: 42}"));
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RunFailure {
    /// Neither the options nor the model give a seed.
    #[error(
        "{path}: no seed: give one in the run options or in the model, e.g. `model: {{name: line-a, seed: 42}}`; a run never takes one from entropy"
    )]
    NoSeed {
        /// Where the model would give it.
        path: FieldPath,
    },
    /// A run with no seed was asked for, and the model draws random numbers.
    #[error(
        "{path}: this model draws random numbers, so a run of it needs a seed, e.g. `model: {{name: line-a, seed: 42}}`"
    )]
    DrawsRandom {
        /// What draws: a component's entry, or `model.seed` if the domain does.
        path: FieldPath,
    },
    /// The document cannot become an engine.
    #[error(transparent)]
    Build(Box<BuildError>),
    /// The replay failed.
    #[error(transparent)]
    Replay(Box<ReplayError>),
    /// The run failed.
    #[error("the run failed: {0}")]
    Run(#[source] Box<RunError>),
    /// The trace could not be written.
    #[error(transparent)]
    Write(Box<WriteError>),
    /// The clock stopped moving: a component addressed more than
    /// [`TIMERS_PER_INSTANT`] events to itself at one instant, as a duration
    /// whose draws almost all round to 0 ns does (ADR-0022 §6). The records up
    /// to that event are in the trace, which has no end marker.
    #[error(
        "{path}: `{component}` addressed {timers} events to itself at {time} without the clock moving ({events} events in all), more than the {TIMERS_PER_INSTANT} a run allows at one instant; give it durations whose draws are not almost all 0 ns, e.g. `{{dist: lognormal, mean: 42s, sigma: 0.08}}`"
    )]
    ClockStopped {
        /// The component's entry.
        path: FieldPath,
        /// The component's id.
        component: String,
        /// The instant the clock stayed at.
        time: SimTime,
        /// Events it addressed to itself at that instant: one more than the
        /// budget.
        timers: u64,
        /// Events of every component at that instant.
        events: u64,
    },
    /// More than [`MAX_ITEMS_ALIVE`] items were alive at once, as in a line whose
    /// Source sends more than it can take into a Buffer with room for all
    /// (ADR-0028). The run stopped after the event that created the item past the
    /// limit; the records up to there are in the trace, which has no end marker.
    #[error(
        "{path}: {items} items alive at {time}, more than the {MAX_ITEMS_ALIVE} a run allows at once; `{component}` holds {held} of them, and `{created_by}` created the last; {}",
        advice(example.as_deref())
    )]
    TooManyItems {
        /// Where to hold fewer: the entry of the fullest component whose type gives
        /// an entry for it ([`ComponentType::HOLD_FEWER`]); if none of those holds
        /// an item, of the fullest component. The first in engine order of equal
        /// ones.
        path: FieldPath,
        /// Its id.
        component: String,
        /// The items it holds, counting those it sent that have not arrived yet.
        held: u64,
        /// An entry that makes the line hold fewer, valid at `path`: what its type
        /// gives ([`ComponentType::HOLD_FEWER`]), `capacity: 100 parts` for a Buffer
        /// or `batch: 1 parts` for a Source; `None` if it gives none.
        example: Option<String>,
        /// The id of the component that created the item past the limit.
        created_by: String,
        /// The instant the limit was passed.
        time: SimTime,
        /// Items alive when the run stopped: more than the limit, by the rest of
        /// what was created in the event that passed it, or, if it was passed while
        /// the components started, by everything created before the first event.
        items: u64,
    },
}

/// What a run with too many items alive asks of the model, with the example at the
/// failure's path when its type gives one.
fn advice(example: Option<&str>) -> String {
    example.map_or_else(
        || {
            "give the line Buffers with a capacity it can work off, or arrivals it can take"
                .to_owned()
        },
        |example| format!("let it hold fewer, e.g. `{example}`"),
    )
}

impl RunFailure {
    /// The field path of the input at fault: the model's seed, what could not
    /// be built, or the component whose clock stopped moving. `None` for a
    /// failed run or trace, which are not about the input.
    ///
    /// ```
    /// use taktsim_components::RunFailure;
    /// use taktsim_model::{FieldPath, Segment};
    ///
    /// let e = RunFailure::NoSeed { path: FieldPath::from(vec![Segment::Key("model".into())]) };
    /// assert_eq!(e.path().map(ToString::to_string).as_deref(), Some("model"));
    /// ```
    #[must_use]
    pub fn path(&self) -> Option<&FieldPath> {
        match self {
            Self::NoSeed { path }
            | Self::DrawsRandom { path }
            | Self::ClockStopped { path, .. }
            | Self::TooManyItems { path, .. } => Some(path),
            Self::Build(error) => error.path(),
            Self::Replay(_) | Self::Run(_) | Self::Write(_) => None,
        }
    }

    /// What was found; for a failed run or trace, what went wrong.
    ///
    /// ```
    /// use taktsim_components::RunFailure;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = RunFailure::NoSeed { path: FieldPath::default() };
    /// assert_eq!(e.found().as_deref(), Some("no seed in the run options or the model"));
    /// ```
    #[must_use]
    pub fn found(&self) -> Option<String> {
        match self {
            Self::NoSeed { .. } => Some("no seed in the run options or the model".to_owned()),
            Self::DrawsRandom { .. } => {
                Some("a run with no seed of a model that draws random numbers".to_owned())
            }
            Self::Build(error) => error.found(),
            Self::Replay(error) => Some(error.to_string()),
            Self::Run(error) => Some(error.to_string()),
            Self::Write(error) => Some(error.to_string()),
            Self::ClockStopped {
                component,
                time,
                timers,
                events,
                ..
            } => Some(format!(
                "{timers} events `{component}` addressed to itself at {time} without the clock \
                 moving, {events} events in all"
            )),
            Self::TooManyItems {
                component,
                held,
                created_by,
                time,
                items,
                ..
            } => Some(format!(
                "{items} items alive at {time}, {held} of them in `{component}`; `{created_by}` \
                 created the last"
            )),
        }
    }

    /// What is allowed; `None` for a failed run or trace.
    ///
    /// ```
    /// use taktsim_components::RunFailure;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = RunFailure::NoSeed { path: FieldPath::default() };
    /// assert_eq!(
    ///     e.allowed().as_deref(),
    ///     Some("a seed in the run options or in the model; a run never takes one from entropy")
    /// );
    /// ```
    #[must_use]
    pub fn allowed(&self) -> Option<String> {
        match self {
            Self::NoSeed { .. } => Some(
                "a seed in the run options or in the model; a run never takes one from entropy"
                    .to_owned(),
            ),
            Self::DrawsRandom { .. } => Some(
                "a seed in the run options or in the model; a run with no seed only of a model that draws nothing"
                    .to_owned(),
            ),
            Self::Build(error) => error.allowed(),
            Self::ClockStopped { .. } => Some(format!(
                "at most {TIMERS_PER_INSTANT} events a component addresses to itself at one \
                 instant: durations whose draws are not almost all 0 ns"
            )),
            Self::TooManyItems { .. } => Some(format!(
                "at most {MAX_ITEMS_ALIVE} items alive at once: fewer where they pile up, through \
                 Buffer capacities, smaller batches or fewer arrivals"
            )),
            Self::Replay(_) | Self::Run(_) | Self::Write(_) => None,
        }
    }

    /// One valid value; `None` for a failed run or trace.
    ///
    /// ```
    /// use taktsim_components::RunFailure;
    /// use taktsim_model::FieldPath;
    ///
    /// let e = RunFailure::NoSeed { path: FieldPath::default() };
    /// assert_eq!(e.example().as_deref(), Some("model: {name: line-a, seed: 42}"));
    /// ```
    #[must_use]
    pub fn example(&self) -> Option<String> {
        match self {
            Self::NoSeed { .. } | Self::DrawsRandom { .. } => {
                Some("model: {name: line-a, seed: 42}".to_owned())
            }
            Self::Build(error) => error.example(),
            Self::ClockStopped { .. } => {
                Some("{dist: lognormal, mean: 42s, sigma: 0.08}".to_owned())
            }
            Self::TooManyItems { example, .. } => example.clone(),
            Self::Replay(_) | Self::Run(_) | Self::Write(_) => None,
        }
    }
}
