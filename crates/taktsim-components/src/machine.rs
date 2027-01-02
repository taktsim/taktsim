//! Machine: a station that works, fails and changes over (spec §4,
//! ADR-0022 §5, §6, §7).

use std::collections::BTreeMap;
use std::sync::Arc;

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{
    Component, ComponentError, ComponentId, Context, Delivery, Disposal, ItemId, Ledger, Violation,
};
use taktsim_model::{
    ComponentParams, ComponentRef, Decode, Decoder, Distribution, Encode, Fields, Json,
    LoadErrorKind, Node, Record, Schemas, Segment, Value,
};
use taktsim_units::{Count, SimDuration, SimTime};

use crate::assembly::Assembler;
use crate::by_hand::{ByHand, Steps};
use crate::clock::{self, Timer};
use crate::fill::{Placed, Stated};
use crate::flow::{
    Flow, FlowShared, IdealTime, MeanTimes, SetupMeans, StationFacts, StatusFact, variant_id,
};
use crate::inspection::Inspector;
use crate::kept::{Carries, Entry, KeptMap, KeptQueue};
use crate::kit::{Kit, KitKeys};
use crate::line::{InLine, Pace};
use crate::message::{
    FlowMessage, ItemAttrs, JointSetup, MachineStateNote, Rest, StationTask, StationUnit, VariantId,
};
use crate::params::{
    ByVariant, CycleTime, IdealCycleTimes, IdealDuration, Ideals, Mtbf, Mttr, PerVariant, Units,
    VariantKey, VariantRef, draws,
};
use crate::people::{By, Caller};
use crate::port::{Inlet, Outlet, TargetView};
use crate::quality::Outcome;
use crate::route::{Part, Route};
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, TimeRoles, WaitRoles, Wiring};
use crate::shifts::Follow;
use crate::split::Splitter;
use crate::state::MachineState;
use crate::stops::{self, NO_KIND, StopKinds, Stops};
use taktsim_model::{ClockRule, WorkRule};

/// One entry of a setup's `matrix`: the time of one change of variant.
#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub(crate) from: ComponentRef,
    pub(crate) to: ComponentRef,
    time: Distribution,
}

impl Record for Change {
    const EXPECTED: &'static str =
        "a change of variant such as `{from: basic, to: premium, time: 6min}`";
    const EXAMPLE: &'static str = "{from: basic, to: premium, time: 6min}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required::<VariantRef>("from");
        let to = fields.required::<VariantRef>("to");
        let time = fields.required("time");
        let (from, to, time) = (from?.0, to?.0, time?);
        if from == to
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                format!("a change from `{from}` to `{to}`"),
                "a change between two different variants",
                <Self as Record>::EXAMPLE,
            );
            return None;
        }
        Some(Self { from, to, time })
    }
}

impl Encode for Change {
    fn encode(&self) -> Json {
        Json::object([])
            .with("from", &self.from)
            .with("time", &self.time)
            .with("to", &self.to)
    }
}

/// A setup's `matrix`: sorted by `(from, to)`, at least one entry, no pair
/// twice.
#[derive(Debug, Clone)]
struct Matrix(Vec<Change>);

impl Decode for Matrix {
    const EXPECTED: &'static str =
        "a list of changes such as `[{from: basic, to: premium, time: 6min}]`";
    const EXAMPLE: &'static str = "[{from: basic, to: premium, time: 6min}]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a setup's matrix",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let mut changes = Vec::<Change>::decode(node, cx)?;
        let mut ok = true;
        for (i, change) in changes.iter().enumerate() {
            if changes[..i]
                .iter()
                .any(|c| c.from == change.from && c.to == change.to)
            {
                cx.within(Segment::Index(i), |cx| {
                    cx.not_allowed(
                        &items[i],
                        format!("the change from `{}` to `{}` twice", change.from, change.to),
                        "each change once",
                        <Change as Record>::EXAMPLE,
                    );
                });
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        changes.sort_by(|a, b| (a.from.id(), a.to.id()).cmp(&(b.from.id(), b.to.id())));
        Some(Self(changes))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Change>()),
            ("minItems", Json::from(1)),
            (
                "description",
                Json::from(
                    "The changeover time of each listed change of variant. `0s` means the change \
                     costs nothing: no timer, no `setup` state.",
                ),
            ),
        ])
    }
}

/// A Machine's `setup`: at least one of `per_variant` and `matrix`. The first
/// unit costs no setup. A unit of another variant needs a changeover: `matrix`
/// if it has the pair, otherwise `per_variant`, otherwise none.
///
/// ```
/// use taktsim_components::Machine;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     r#"
/// format: "1.0"
/// model: {name: m}
/// experiment: {type: terminating, horizon: 1h}
/// components:
///   - {id: source, type: Source, variants: {basic: 80%, premium: 20%}}
///   - id: weld
///     type: Machine
///     cycle_time: 45s
///     setup:
///       per_variant: 4min
///       matrix:
///         - {from: premium, to: basic, time: 0s}
///         - {from: basic, to: premium, time: 6min}
///   - {id: sink, type: Sink}
/// flow: [[source, weld, sink]]
/// "#,
///     Format::Yaml,
/// )?;
/// // The matrix is sorted in the normalized form.
/// assert!(model.canonical_json().contains(
///     r#""matrix":[{"from":"basic","time":"6min","to":"premium"},{"from":"premium","time":"0s","to":"basic"}]"#
/// ));
/// assert!(model.document().components()[1].params::<Machine>().is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Setup {
    per_variant: Option<Distribution>,
    matrix: Option<Matrix>,
    /// Who changes over; nobody has to if absent (ADR-0068 §1).
    by: Option<By>,
}

impl Setup {
    /// Whether any of its times is drawn.
    pub(crate) fn draws_random(&self) -> bool {
        let Self {
            per_variant,
            matrix,
            by: _,
        } = self;
        per_variant.as_ref().is_some_and(draws)
            || matrix.as_ref().is_some_and(|Matrix(changes)| {
                changes.iter().any(|change| {
                    let Change {
                        from: _,
                        to: _,
                        time,
                    } = change;
                    draws(time)
                })
            })
    }

    /// The listed changes, sorted by `(from, to)`.
    pub(crate) fn changes(&self) -> &[Change] {
        self.matrix.as_ref().map_or(&[], |m| m.0.as_slice())
    }

    /// Who changes over, if somebody has to.
    pub(crate) const fn by(&self) -> Option<&By> {
        self.by.as_ref()
    }

    /// The groups of people it names.
    pub(crate) fn groups_named(&self) -> impl Iterator<Item = &ComponentRef> {
        self.by.iter().flat_map(By::groups)
    }

    /// The variants its matrix names.
    pub(crate) fn variants_named(&self) -> impl Iterator<Item = &ComponentRef> {
        self.changes()
            .iter()
            .flat_map(|change| [&change.from, &change.to])
    }

    /// The mean time of each change.
    pub(crate) fn means(&self) -> SetupMeans {
        SetupMeans {
            per_variant: self.per_variant.as_ref().map(mean_of),
            matrix: self
                .changes()
                .iter()
                .map(|c| {
                    (
                        (c.from.id().to_owned(), c.to.id().to_owned()),
                        mean_of(&c.time),
                    )
                })
                .collect(),
        }
    }

    /// Its times at run time.
    pub(crate) fn times(&self, wiring: &Wiring<'_, FlowShared>) -> Result<SetupTimes, BuildError> {
        let path = wiring.path();
        let per_variant = self
            .per_variant
            .as_ref()
            .map(|time| sampler(time, path))
            .transpose()?;
        let mut matrix = BTreeMap::new();
        for change in self.changes() {
            let pair = (
                variant_id(wiring.shared(), change.from.id(), path)?,
                variant_id(wiring.shared(), change.to.id(), path)?,
            );
            let time = if change.time == Distribution::Constant(SimDuration::ZERO) {
                None
            } else {
                Some(sampler(&change.time, path)?)
            };
            matrix.insert(pair, time);
        }
        Ok(SetupTimes {
            per_variant,
            matrix,
        })
    }
}

/// A [`Setup`] at run time.
#[derive(Debug, Default)]
pub(crate) struct SetupTimes {
    per_variant: Option<DurationDistribution>,
    /// Listed changes; `None` for a `0s` entry, which is no changeover.
    matrix: BTreeMap<(VariantId, VariantId), Option<DurationDistribution>>,
}

impl SetupTimes {
    /// The time of the change from `from` to `to`; `None` if it needs no changeover.
    pub(crate) fn change(&self, from: VariantId, to: VariantId) -> Option<&DurationDistribution> {
        if from == to {
            return None;
        }
        match self.matrix.get(&(from, to)) {
            Some(time) => time.as_ref(),
            None => self.per_variant.as_ref(),
        }
    }
}

impl Record for Setup {
    const EXPECTED: &'static str = "a setup such as `{per_variant: 4min}`";
    const EXAMPLE: &'static str = "{per_variant: 4min}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let per_variant = fields.optional::<PerVariant>("per_variant");
        let matrix = fields.optional("matrix");
        let by = fields.optional::<By>("by");
        let (per_variant, matrix) = (per_variant?.map(|p| p.0), matrix?);
        if per_variant.is_none() && matrix.is_none() {
            // With unknown keys in it, they are reported instead.
            if let Some(node) = fields.node()
                && matches!(node.value(), Value::Map(entries) if entries.iter().all(|entry| entry.key() == "by"))
            {
                fields.decoder().not_allowed(
                    node,
                    "a setup without times",
                    "at least one of `per_variant` and `matrix`; leave out `setup` if variant \
                     changes cost nothing",
                    <Self as Record>::EXAMPLE,
                );
            }
            return None;
        }
        Some(Self {
            per_variant,
            matrix,
            by: by?,
        })
    }
}

/// `setup` as a value, for the schema's rule that at least one key is there.
#[derive(Debug, Clone)]
pub(crate) struct SetupEntry(pub(crate) Setup);

impl Decode for SetupEntry {
    const EXPECTED: &'static str = <Setup as Record>::EXPECTED;
    const EXAMPLE: &'static str = <Setup as Record>::EXAMPLE;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Setup::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let required = |key: &str| Json::object([("required", Json::Array(vec![Json::from(key)]))]);
        schemas
            .of::<Setup>()
            .with(
                "anyOf",
                &Json::Array(vec![required("per_variant"), required("matrix")]),
            )
            .with(
                "description",
                &"Changeover times. The first unit costs none; a unit of another variant takes \
                  the `matrix` entry for that change, otherwise `per_variant`, otherwise none. \
                  A failure pauses a changeover under way, which resumes with the time it had \
                  left once repaired.",
            )
    }
}

impl Encode for Setup {
    fn encode(&self) -> Json {
        let value = Json::object([]).with_optional("per_variant", self.per_variant.as_ref());
        let value = match &self.matrix {
            Some(matrix) => value.with("matrix", &matrix.0),
            None => value,
        };
        value.with_optional("by", self.by.as_ref())
    }
}

/// What a machine's entry says of `cycle_time`, the time of every variant without its own.
#[derive(Debug, Clone, Copy)]
enum General {
    /// It gives one.
    Stated(Distribution),
    /// It gives none: every variant that arrives must have its own.
    LeftOut,
}

/// `type: Machine`: `cycle_time`, which may be left out if `cycle_time_by_variant`
/// gives a time to every variant that can arrive; `mtbf` and `mttr`, both or neither;
/// or `stops`, several kinds of stop with a name each; `setup`; and `capacity`, default
/// `1 parts`. `repair_by` beside `mttr`, and `by` in a kind of stop and in `setup`, say who
/// does it.
///
/// ```
/// use taktsim_components::Machine;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source}\n\
///      - {id: cut, type: Machine, cycle_time: 42s, mtbf: {dist: exponential, mean: 6h}, mttr: 12min, capacity: 2 parts}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, cut, sink]]\n",
///     Format::Yaml,
/// )?;
/// assert!(model.document().components()[1].params::<Machine>().is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Machine {
    /// Without a stated one, the time of its first variant: no unit takes it, since
    /// every variant that arrives has its own.
    cycle_time: Distribution,
    /// Whether the model states `cycle_time`.
    has_default_time: bool,
    cycle_time_by_variant: Option<ByVariant<CycleTimes>>,
    mtbf: Option<Distribution>,
    mttr: Option<Distribution>,
    repair_by: Option<By>,
    stops: Option<StopKinds>,
    by_hand: ByHand,
    kit: KitKeys,
    setup: Option<Setup>,
    capacity: Option<Count>,
    ideal_cycle_time: Option<SimDuration>,
    ideal_cycle_time_by_variant: Option<ByVariant<IdealCycleTimes>>,
}

impl Machine {
    /// Reads a Machine's keys, for an Assembly and a Split; `examples` are an entry of the
    /// type with `mtbf` and `mttr`, and one with `stops`.
    pub(crate) fn read(
        fields: &mut Fields<'_, '_>,
        examples: (&'static str, &'static str),
    ) -> Option<Self> {
        let cycle_time = fields.required::<CycleTime>("cycle_time");
        let cycle_time = cycle_time.map(|time| General::Stated(time.0));
        Self::read_with(fields, cycle_time, examples)
    }

    /// Reads the other keys beside `cycle_time`. If that is left out, the time of the first
    /// variant stands for it.
    fn read_with(
        fields: &mut Fields<'_, '_>,
        cycle_time: Option<General>,
        (both, with_stops): (&'static str, &'static str),
    ) -> Option<Self> {
        let cycle_time_by_variant =
            fields.optional::<ByVariant<CycleTimes>>("cycle_time_by_variant");
        let mtbf = fields.optional::<Mtbf>("mtbf");
        let mttr = fields.optional::<Mttr>("mttr");
        let repair_by = fields.optional::<By>("repair_by");
        let stops = fields.optional::<StopKinds>("stops");
        let setup = fields.optional::<SetupEntry>("setup");
        let by_hand = ByHand::read(fields, ("cycle_by", "cycle_time"));
        let kit = KitKeys::read(fields);
        let capacity = fields.optional::<Units>("capacity");
        let ideal_cycle_time = fields.optional::<IdealDuration>("ideal_cycle_time");
        let ideal_by_variant =
            fields.optional::<ByVariant<IdealCycleTimes>>("ideal_cycle_time_by_variant");
        fields.needs("mtbf", &["mttr"]);
        fields.needs("mttr", &["mtbf"]);
        if !stops::refuse_beside_mtbf(fields, with_stops) {
            return None;
        }
        let lone = match (fields.entry("mtbf"), fields.entry("mttr")) {
            (Some(_), None) => Some("mtbf"),
            (None, Some(_)) => Some("mttr"),
            (Some(_), Some(_)) | (None, None) => None,
        };
        // Reported at the component, whose entry the example is: no value of
        // the lone key alone would be valid.
        if let Some(key) = lone
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                format!("`{key}` alone"),
                "`mtbf` and `mttr` together, or neither",
                both,
            );
            return None;
        }
        if !stops::repair_by_has_a_repair(fields, both) {
            return None;
        }
        let stated = match cycle_time? {
            General::Stated(time) => Some(time),
            General::LeftOut => None,
        };
        let cycle_time_by_variant = cycle_time_by_variant?;
        let first = cycle_time_by_variant
            .iter()
            .flat_map(|times| times.0.iter())
            .map(|(_, time)| *time)
            .next();
        let machine = Self {
            has_default_time: stated.is_some(),
            cycle_time: stated.or(first)?,
            cycle_time_by_variant,
            mtbf: mtbf?.map(|m| m.0),
            mttr: mttr?.map(|m| m.0),
            repair_by: repair_by?,
            stops: stops?,
            by_hand: by_hand?,
            kit: kit?,
            setup: setup?.map(|s| s.0),
            capacity: capacity?.map(|c| c.0),
            ideal_cycle_time: ideal_cycle_time?.map(|t| t.0),
            ideal_cycle_time_by_variant: ideal_by_variant?,
        };
        let fits = machine.by_hand.fits(machine.capacity, fields)
            && machine.kit.fits(machine.capacity, fields);
        (machine.ideals().within_means(fields) && fits).then_some(machine)
    }

    /// The behaviour its keys describe.
    pub(crate) fn behaviour(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<MachineBehaviour, BuildError> {
        let mut behaviour = MachineBehaviour::new(
            &Station {
                capacity: self.capacity.map_or(1, Count::get),
                cycle_time: &self.cycle_time,
                purpose: "cycle_time",
                mtbf: self.mtbf.as_ref(),
                mttr: self.mttr.as_ref(),
                stops: self.stops.as_ref(),
            },
            wiring,
        )?;
        if let Some(setup) = &self.setup {
            behaviour.setup_times = setup.times(wiring)?;
        }
        behaviour.has_setup = self.setup.is_some();
        behaviour.steps = self.by_hand.at_run_time(self.kit.needs_any(), wiring)?;
        behaviour.time_by_variant(self.cycle_time_by_variant.as_ref(), wiring)?;
        Ok(behaviour)
    }

    /// Its `capacity`, if written.
    pub(crate) const fn capacity(&self) -> Option<Count> {
        self.capacity
    }

    /// Whether it stops by `mtbf` and `mttr`.
    pub(crate) const fn has_mtbf(&self) -> bool {
        self.mtbf.is_some()
    }

    /// Its `stops`, if written.
    pub(crate) const fn stops(&self) -> Option<&StopKinds> {
        self.stops.as_ref()
    }

    /// Who repairs it, if somebody has to.
    pub(crate) const fn repair_by(&self) -> Option<&By> {
        self.repair_by.as_ref()
    }

    /// The groups of people and the equipment its keys name.
    pub(crate) fn others_named(&self) -> impl Iterator<Item = &ComponentRef> {
        let repair = self.repair_by.iter().flat_map(By::groups);
        let stops = self.stops.iter().flat_map(StopKinds::groups_named);
        let setup = self.setup.iter().flat_map(Setup::groups_named);
        repair
            .chain(stops)
            .chain(setup)
            .chain(self.by_hand.groups_named())
            .chain(self.kit.references())
    }

    /// The equipment it needs and gives back.
    pub(crate) const fn kit(&self) -> &KitKeys {
        &self.kit
    }

    /// What people do in each cycle.
    pub(crate) const fn by_hand(&self) -> &ByHand {
        &self.by_hand
    }

    /// Its `setup`, if written.
    pub(crate) const fn setup(&self) -> Option<&Setup> {
        self.setup.as_ref()
    }

    /// The variants its keys name that some Source must declare: of its changeovers and
    /// of its own times.
    pub(crate) fn variants_named(&self) -> impl Iterator<Item = &ComponentRef> {
        self.setup
            .iter()
            .flat_map(Setup::variants_named)
            .chain(self.variants_timed())
    }

    /// The variants its `ideal_cycle_time_by_variant` names.
    pub(crate) fn variants_ideal(&self) -> impl Iterator<Item = &ComponentRef> {
        self.ideal_cycle_time_by_variant
            .iter()
            .flat_map(ByVariant::names)
    }

    /// The times per variant of a machine without a `cycle_time` for the others.
    pub(crate) fn only_by_variant(&self) -> Option<Vec<(&ComponentRef, &Distribution)>> {
        (!self.has_default_time).then(|| {
            self.cycle_time_by_variant
                .iter()
                .flat_map(|times| times.0.iter())
                .map(|(name, time)| (name, time))
                .collect()
        })
    }

    /// A time to offer for the variant `name` that has none: `like`, or its ideal time if
    /// that is longer than the mean of `like`, since no ideal time may be.
    pub(crate) fn time_offered(&self, name: &str, like: Distribution) -> Distribution {
        self.ideals()
            .own
            .iter()
            .find(|(own, ideal)| *own == name && *ideal > self.by_hand.mean_with(mean_of(&like)))
            .map_or(like, |(_, ideal)| Distribution::Constant(*ideal))
    }

    /// Its mean and ideal times.
    fn ideals(&self) -> Ideals<'_> {
        Ideals {
            keys: ("ideal_cycle_time", "ideal_cycle_time_by_variant"),
            mean: self.by_hand.mean_with(mean_of(&self.cycle_time)),
            has_mean: self.has_default_time,
            means: means_of(self.cycle_time_by_variant.as_ref())
                .into_iter()
                .map(|(name, mean)| (name, self.by_hand.mean_with(mean)))
                .collect(),
            ideal: self.ideal_cycle_time,
            own: self
                .ideal_cycle_time_by_variant
                .iter()
                .flat_map(|times| times.0.iter())
                .map(|(name, time)| (name.id(), *time))
                .collect(),
        }
    }

    /// The cycle time of `variant`, if it is always the same.
    pub(crate) fn constant_time(&self, variant: &str) -> Option<SimDuration> {
        let own = self.cycle_time_by_variant.as_ref();
        let time = own.and_then(|times| times.of(variant));
        constant(time.unwrap_or(&self.cycle_time))
    }

    /// The variants its `cycle_time_by_variant` names.
    fn variants_timed(&self) -> impl Iterator<Item = &ComponentRef> {
        self.cycle_time_by_variant.iter().flat_map(ByVariant::names)
    }
}

/// A mean as a fact: beyond what a duration holds, the longest there is, which
/// ranks after every other.
pub(crate) fn mean_of(distribution: &Distribution) -> SimDuration {
    distribution.mean().unwrap_or(SimDuration::MAX)
}

/// A time that is always the same, if it is.
pub(crate) const fn constant(distribution: &Distribution) -> Option<SimDuration> {
    match distribution {
        Distribution::Constant(time) => Some(*time),
        Distribution::Exponential { .. }
        | Distribution::Normal { .. }
        | Distribution::LogNormal { .. }
        | Distribution::Uniform { .. }
        | Distribution::Triangular { .. }
        | Distribution::Gamma { .. }
        | Distribution::Erlang { .. }
        | Distribution::Weibull { .. } => None,
    }
}

/// The mean of each variant's own time.
pub(crate) fn means_of<K: VariantKey<Value = Distribution>>(
    times: Option<&ByVariant<K>>,
) -> Vec<(&str, SimDuration)> {
    times
        .into_iter()
        .flat_map(|times| times.0.iter())
        .map(|(name, time)| (name.id(), mean_of(time)))
        .collect()
}

/// The key `cycle_time_by_variant`, each entry by the rule on `cycle_time` (ADR-0023
/// §6).
#[derive(Debug, Clone)]
struct CycleTimes;

impl VariantKey for CycleTimes {
    type Written = CycleTime;
    type Value = Distribution;
    const EXPECTED: &'static str =
        "a mapping from variant to duration or distribution, such as `{premium: 60s}`";
    const EXAMPLE: &'static str = "{premium: 60s}";
    const DESCRIPTION: &'static str = "The time one unit of a variant takes, instead of \
        `cycle_time`, from the same stream. Each is a variant some Source declares, and not a \
        constant 0s.";

    fn value(written: CycleTime) -> Distribution {
        written.0
    }
}

impl Encode for Machine {
    fn encode(&self) -> Json {
        let station = Json::object([])
            .with_optional(
                "cycle_time",
                self.has_default_time.then_some(&self.cycle_time),
            )
            .with_optional("cycle_time_by_variant", self.cycle_time_by_variant.as_ref())
            .with_optional("mtbf", self.mtbf.as_ref())
            .with_optional("mttr", self.mttr.as_ref())
            .with_optional("repair_by", self.repair_by.as_ref())
            .with_optional("stops", self.stops.as_ref())
            .with_optional("setup", self.setup.as_ref())
            .with_optional("capacity", self.capacity.as_ref())
            .with_optional("ideal_cycle_time", self.ideal_cycle_time.as_ref())
            .with_optional(
                "ideal_cycle_time_by_variant",
                self.ideal_cycle_time_by_variant.as_ref(),
            );
        self.kit
            .encode_into(self.by_hand.encode_into("cycle_by", station))
    }
}

impl ComponentParams for Machine {
    const TYPE: &'static str = "Machine";
    const EXAMPLE: &'static str = "{id: cut, type: Machine, cycle_time: 42s}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        // Required only where no variant has its own time.
        fields.needs_one_of(&["cycle_time", "cycle_time_by_variant"]);
        let per_variant = fields
            .entry("cycle_time_by_variant")
            .is_some_and(|e| !matches!(e.value().value(), Value::Map(times) if times.is_empty()));
        let cycle_time = if fields.node().is_some() && !per_variant {
            fields.required::<CycleTime>("cycle_time").map(Some)
        } else {
            fields.optional::<CycleTime>("cycle_time")
        };
        let cycle_time = cycle_time.map(|time| match time {
            Some(time) => General::Stated(time.0),
            None => General::LeftOut,
        });
        Self::read_with(
            fields,
            cycle_time,
            (
                "{id: cut, type: Machine, cycle_time: 42s, mtbf: {dist: exponential, mean: 6h}, \
                 mttr: 12min}",
                "{id: cut, type: Machine, cycle_time: 42s, stops: [{stop: breakdown, every: \
                 {calendar_time: {dist: exponential, mean: 6h}}, duration: 12min}]}",
            ),
        )
    }

    fn references(&self) -> Vec<&ComponentRef> {
        self.others_named().collect()
    }
}

impl ComponentType<Flow> for Machine {
    const STATION: bool = true;
    const STATES: &'static [&'static str] = &MachineState::NAMES;
    const FOLLOWS_CALENDAR: bool = true;
    const SUMMARY: &'static [&'static str] = &[
        "cycle_time",
        "cycle_time_by_variant",
        "load",
        "unload",
        "uses",
        "attaches",
        "releases",
        "capacity",
        "mtbf",
        "mttr",
        "stops",
        "setup",
    ];
    const TIME_ROLES: TimeRoles = TimeRoles {
        productive: Some(MachineState::Busy.as_str()),
        changeover: Some(MachineState::Setup.as_str()),
        off: Some(MachineState::Off.as_str()),
    };
    const WAIT_ROLES: WaitRoles = WaitRoles {
        items: &[MachineState::Idle.as_str(), MachineState::Starved.as_str()],
        room: Some(MachineState::Blocked.as_str()),
        members: None,
        people: Some(MachineState::Unattended.as_str()),
        equipment: Some(MachineState::Unequipped.as_str()),
    };
    const CREATION: Creation = Creation::Never;

    /// Its capacity: at most 65,535 units, which fits.
    fn places(&self) -> u32 {
        self.capacity
            .map_or(1, |c| u32::try_from(c.get()).unwrap_or(u32::MAX))
    }

    fn draws_random(&self) -> bool {
        let Self {
            cycle_time,
            has_default_time: _,
            cycle_time_by_variant,
            mtbf,
            mttr,
            repair_by: _,
            stops,
            by_hand,
            kit: _,
            setup,
            capacity: _,
            ideal_cycle_time: _,
            ideal_cycle_time_by_variant: _,
        } = self;
        draws(cycle_time)
            || cycle_time_by_variant
                .as_ref()
                .is_some_and(|times| times.0.iter().any(|(_, time)| draws(time)))
            || mtbf.as_ref().is_some_and(draws)
            || mttr.as_ref().is_some_and(draws)
            || stops.as_ref().is_some_and(StopKinds::draws_random)
            || by_hand.draws_random()
            || setup.as_ref().is_some_and(Setup::draws_random)
    }

    fn ideal_time(&self) -> Option<IdealTime> {
        Some(self.ideals().ideal_time())
    }

    fn facts(&self) -> StationFacts {
        StationFacts {
            routes: true,
            status: StatusFact::Reports,
            work: true,
            places: Some(self.capacity.map_or(1, Count::get)),
            takes_rule: true,
            mean_time: Some(MeanTimes {
                default: self.by_hand.mean_with(mean_of(&self.cycle_time)),
                by_variant: means_of(self.cycle_time_by_variant.as_ref())
                    .into_iter()
                    .map(|(name, mean)| (name.to_owned(), self.by_hand.mean_with(mean)))
                    .collect(),
            }),
            setup: Some(
                self.setup
                    .as_ref()
                    .map_or_else(SetupMeans::default, Setup::means),
            ),
            takes_returns: true,
            rework_to: None,
            sets_quality: false,
            stops: self.mtbf.is_some() || self.stops.is_some(),
            counts_calendar_time: self.mtbf.is_some()
                || self
                    .stops
                    .as_ref()
                    .is_some_and(StopKinds::counts_calendar_time),
        }
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        Ok(Box::new(self.behaviour(wiring)?))
    }
}

/// The sampler of `distribution`, or the error at the component's `path`.
pub(crate) fn sampler(
    distribution: &Distribution,
    path: &taktsim_model::FieldPath,
) -> Result<DurationDistribution, BuildError> {
    distribution
        .sampler()
        .map_err(|source| BuildError::Distribution {
            path: path.clone(),
            source: Box::new(source),
        })
}

/// What a station's behaviour is built from: a Machine's keys, or an Inspection's,
/// which shares the Machine's code (ADR-0035 §1). A setup and times by variant are
/// added by the Machine.
pub(crate) struct Station<'a> {
    pub(crate) capacity: u64,
    pub(crate) cycle_time: &'a Distribution,
    /// The purpose of the stream its times are drawn from.
    pub(crate) purpose: &'static str,
    pub(crate) mtbf: Option<&'a Distribution>,
    pub(crate) mttr: Option<&'a Distribution>,
    pub(crate) stops: Option<&'a StopKinds>,
}

/// When the machine fails and how long a repair takes: one machine, one
/// failure process. The clock runs while up, whatever the machine does, and pauses
/// while down (ADR-0022 §6); on a calendar, a clock keyed `pause` also stands still
/// while the machine is off (ADR-0037 §5).
struct FailureProcess {
    up: DurationDistribution,
    repair: DurationDistribution,
    /// The `failures` and `repairs` streams, once started.
    streams: Option<(Stream, Stream)>,
    /// Where it says that an up time or a repair ends past the clock.
    clock_end: ClockEnd,
    /// The up time to the next failure, or the repair under way.
    clock: Timer,
    /// Whether `clock` is a repair.
    repairing: bool,
}

impl FailureProcess {
    /// Takes the streams and arms the first failure.
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.streams = Some((ctx.stream("failures")?, ctx.stream("repairs")?));
        self.arm(ctx)
    }

    /// Draws the next up time and schedules the failure. Past the end of the
    /// clock, it never fails again.
    fn arm(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if let Some((failures, _)) = &mut self.streams {
            let up = clock::draw(&self.up, failures)?;
            self.clock = Timer::start(up, FlowMessage::Failure, &self.clock_end, ctx)?;
            self.repairing = false;
        }
        Ok(())
    }

    /// Draws the repair time and schedules its end, or lets it stand until its people are
    /// there. Past the end of the clock, it stays down.
    fn repair(
        &mut self,
        attended: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if let Some((_, repairs)) = &mut self.streams {
            let time = clock::draw(&self.repair, repairs)?;
            self.clock = if attended {
                Timer::start(time, FlowMessage::Repaired, &self.clock_end, ctx)?
            } else {
                Timer::standing(time, &self.clock_end)
            };
            self.repairing = true;
        }
        Ok(())
    }

    /// Stands its clock still while the machine is off, if its key says `pause`, and
    /// lets it run otherwise (ADR-0037 §5). A repair also stands while its people are not
    /// there (ADR-0068 §1).
    fn sync(
        &mut self,
        (off, attended): (bool, bool),
        follow: Option<Follow>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let rule = follow.and_then(|f| {
            if self.repairing {
                f.repairs
            } else {
                f.failures
            }
        });
        let stands = off && rule == Some(ClockRule::Pause) || self.repairing && !attended;
        if stands {
            self.clock.pause(ctx)
        } else {
            let message = if self.repairing {
                FlowMessage::Repaired
            } else {
                FlowMessage::Failure
            };
            self.clock.resume(message, &self.clock_end, ctx)
        }
    }
}

/// A changeover: to which variant, and its timer.
struct Changeover {
    to: VariantId,
    timer: Timer,
}

/// A Machine at run time, and an Inspection, which adds the outcome of each
/// inspection (ADR-0035 §1).
pub(crate) struct MachineBehaviour {
    capacity: u64,
    cycle_time: DurationDistribution,
    /// The purpose of the stream of `cycle_time`: `cycle_time` for a Machine,
    /// `inspection_time` for an Inspection.
    cycle_purpose: &'static str,
    /// By variant, from the same stream; empty without `cycle_time_by_variant`.
    cycle_times: BTreeMap<VariantId, DurationDistribution>,
    cycle_stream: Option<Stream>,
    failures: Option<FailureProcess>,
    /// Its kinds of stop, instead of `failures` (ADR-0067).
    stops: Option<Box<Stops>>,
    /// When a new variant needs a changeover: its own, or at the first station of a Line
    /// that changes over together, the line's.
    setup_times: SetupTimes,
    setup_stream: Option<Stream>,
    has_setup: bool,
    /// When empty it is `idle`, not `starved`: a Source reaches it through
    /// non-stations only (ADR-0022 §5).
    source_near: bool,
    downstream: Vec<String>,
    /// Where it says that a cycle or a changeover ends past the clock.
    clock_end: ClockEnd,
    inlet: Inlet,
    outlet: Outlet,
    /// Parts come back from a gate of a loop, ahead of new parts: not places, so
    /// they never wait for one (ADR-0023 §8).
    lane: KeptQueue<(ItemId, ItemAttrs)>,
    /// C: the places of the loop this machine is the return target of; `None` for a
    /// lane without a bound (ADR-0053 §3).
    lane_bound: Option<u64>,
    /// Arrived and not started, in arrival order.
    waiting: KeptQueue<(ItemId, ItemAttrs)>,
    /// Each unit in its cycle, found by id for its timer only: no order a part
    /// sees follows from this id. The number is when its cycle started.
    cycles: KeptMap<ItemId, (ItemAttrs, Timer, u64)>,
    /// The units that are there when the run starts, until it does (ADR-0076).
    fill: Option<Arc<Stated>>,
    /// What the cycle of each such unit still needs, until it goes on.
    left: BTreeMap<ItemId, SimDuration>,
    /// Cycles started so far, which numbers the next one.
    started: u64,
    /// Finished, in the order they finished; they keep their places.
    finished: KeptQueue<Part>,
    changeover: Option<Changeover>,
    /// The variant it is set up for; `None` until the first unit, which costs
    /// no setup.
    ready_for: Option<VariantId>,
    /// In a stop of its own: failed, or in one of its `stops`.
    down: bool,
    /// Unit-nanoseconds worked, exact, up to `worked_at`; kept only if someone
    /// hears about it (ADR-0023 §5).
    worked: u128,
    /// Units in their cycle, as of `worked_at`; not while down.
    running: u32,
    worked_at: SimTime,
    noted: Option<MachineStateNote>,
    /// A change of state the table of ADR-0022 §5 does not allow.
    bad_transition: Option<(MachineState, MachineState)>,
    /// What `lane`, `waiting`, `cycles` and `finished` took in and let go of, for
    /// the engine's check (ADR-0029). A part moving between them is written out
    /// of one and into the next.
    ledger: Ledger,
    /// An Inspection's outcome step; `None` for a Machine.
    pub(crate) inspector: Option<Box<Inspector>>,
    /// An Assembly's parts and their suppliers; `None` for a Machine.
    pub(crate) assembler: Option<Box<Assembler>>,
    /// What a Split makes of a unit, and its pieces here; `None` for a Machine.
    pub(crate) splitter: Option<Box<Splitter>>,
    /// What it tells its Line, as a station of one, and what it changes over with it.
    line: Option<Box<InLine>>,
    /// When it may let go of a unit and take one, as a station of a Line with a takt.
    pace: Option<Box<Pace>>,
    /// How it asks for the people of its tasks, if any of them needs some.
    people: Option<Box<Caller>>,
    /// How it asks for equipment and gives it back, if it has to do with any.
    kit: Option<Box<Kit>>,
    /// The steps of its cycle, if people do any of them, or if it waits for equipment.
    pub(crate) steps: Option<Box<Steps>>,
    /// What it does when working time ends, if it follows a calendar (ADR-0037 §5).
    follow: Option<Follow>,
    /// Outside working time, its calendar not working: what it had when working time
    /// ended, for the invariants of ADR-0037 §7.
    closed: Option<Closed>,
    /// Whether its cycle and changeover timers run now, so they are paused or resumed
    /// only on a change: a machine holds up to 65,535 cycles.
    timers: Timers,
}

/// Whether a station's work timers run (ADR-0022 §6, ADR-0037 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timers {
    Running,
    Paused,
}

/// What a station had when working time ended, and what has landed since: outside
/// working time nothing starts and no `Accept` is sent, so a part lands only on a
/// place reserved before, or in the return lane (ADR-0037 §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Closed {
    /// Cycles started up to then.
    started: u64,
    /// Places reserved then: `Accept`s sent whose part had not landed.
    promised: u64,
    /// Parts landed since by `Arrive`.
    landed: u64,
    /// In a planned stop that counts as a loss: `stopped`, not `off`, once no work
    /// under way is finishing (ADR-0041 §4, §5).
    stopped: bool,
}

impl Closed {
    const fn at(started: u64, promised: u64) -> Self {
        Self {
            started,
            promised,
            landed: 0,
            stopped: false,
        }
    }
}

/// Whether a part is leaving a station at once as its note is written: scrapped,
/// sent to rework or returned into a loop (ADR-0022 §5, ADR-0037 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leaving {
    No,
    AtOnce,
}

impl Carries for (ItemId, ItemAttrs) {
    fn item(&self) -> ItemId {
        self.0
    }
}

impl Entry<ItemId> for (ItemAttrs, Timer, u64) {
    fn item(key: &ItemId, _: &Self) -> ItemId {
        *key
    }
}

/// Whether a unit with `attrs` may leave a station without an `Accept` as its cycle ends: into
/// a loop, by the outcome of an inspection, or because it gives no pieces.
fn may_leave_at_once(
    outlet: &Outlet,
    inspector: Option<&Inspector>,
    splitter: Option<&Splitter>,
    attrs: &ItemAttrs,
) -> bool {
    outlet.has_returns()
        || inspector.is_some_and(|i| i.may_send_away(attrs))
        || splitter.is_some_and(|s| s.may_give_none(attrs.variant))
}

impl MachineBehaviour {
    /// A station with no setup and one time for every variant.
    pub(crate) fn new(
        station: &Station<'_>,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Self, BuildError> {
        let path = wiring.path();
        let recorded = wiring.shared().recorded(wiring.id());
        let failures = match (station.mtbf, station.mttr) {
            (Some(mtbf), Some(mttr)) if recorded.is_none() => Some(FailureProcess {
                up: sampler(mtbf, path)?,
                repair: sampler(mttr, path)?,
                streams: None,
                clock_end: wiring.clock_end().clone(),
                clock: Timer::Never,
                repairing: false,
            }),
            (Some(_) | None, _) => None,
        };
        let shared = wiring.shared();
        let follow = shared.follow(wiring.id());
        Ok(Self {
            follow,
            closed: follow
                .is_some_and(|f| f.starts_off)
                .then_some(Closed::at(0, 0)),
            timers: Timers::Running,
            capacity: station.capacity,
            cycle_time: sampler(station.cycle_time, path)?,
            cycle_purpose: station.purpose,
            cycle_times: BTreeMap::new(),
            cycle_stream: None,
            failures,
            stops: match (recorded, station.stops) {
                (Some(listed), kinds) => {
                    let end = wiring.clock_end();
                    Some(Box::new(Stops::listed(kinds, listed, path, end)?))
                }
                (None, Some(kinds)) => Some(Box::new(kinds.at_run_time(path, wiring.clock_end())?)),
                (None, None) => None,
            },
            setup_times: match shared.member(wiring.id()).and_then(|m| m.setup.as_ref()) {
                Some(setup) => setup.times(wiring)?,
                None => SetupTimes::default(),
            },
            setup_stream: None,
            has_setup: false,
            source_near: shared.is_idle_when_empty(wiring.id()),
            downstream: wiring.downstream().to_vec(),
            clock_end: wiring.clock_end().clone(),
            inlet: Inlet::new(shared.taker(wiring.id()), shared.subscribers(wiring.id())),
            outlet: Outlet::new(shared.route_table(wiring.id())),
            lane: KeptQueue::default(),
            lane_bound: shared.return_bound(wiring.id()),
            waiting: KeptQueue::default(),
            cycles: KeptMap::default(),
            fill: shared.fill(wiring.id()).cloned(),
            left: BTreeMap::new(),
            started: 0,
            finished: KeptQueue::default(),
            changeover: None,
            ready_for: shared.set_up_for(wiring.id()),
            down: false,
            worked: 0,
            running: 0,
            worked_at: SimTime::START,
            noted: None,
            bad_transition: None,
            ledger: Ledger::new(),
            inspector: None,
            assembler: None,
            splitter: None,
            line: InLine::of(shared, wiring.id()),
            pace: Pace::of(shared, wiring.id()),
            people: Caller::of(shared, wiring.id()),
            kit: Kit::of(shared, wiring.id()),
            steps: None,
        })
    }

    /// Gives each variant in `times` its own time.
    pub(crate) fn time_by_variant<K: VariantKey<Value = Distribution>>(
        &mut self,
        times: Option<&ByVariant<K>>,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<(), BuildError> {
        for (name, time) in times.into_iter().flat_map(|t| t.0.iter()) {
            self.cycle_times.insert(
                variant_id(wiring.shared(), name.id(), wiring.path())?,
                sampler(time, wiring.path())?,
            );
        }
        Ok(())
    }

    /// Outside working time with no work under way finishing: `off` (ADR-0037 §4).
    /// Under `work: finish`, a cycle or changeover under way runs on, and the machine
    /// is off when the last ends.
    fn is_off(&self) -> bool {
        let finishing = self.follow.and_then(|f| f.work) == Some(WorkRule::Finish)
            && (self.works_on_now() || self.changes_over_now());
        self.outside() && !finishing
    }

    /// Whether a changeover is under way. One that people do is not while they are not
    /// there, nor during a stop, which sends them away (ADR-0068 §3).
    fn changes_over_now(&self) -> bool {
        self.changeover.is_some()
            && (!self.needs_people(StationTask::Setup)
                || !self.down && self.attends(StationTask::Setup))
    }

    /// Whether a cycle is under way. One whose step people do is not while they are not
    /// there, nor during a stop, which sends them away (ADR-0068 §8), and none is before it
    /// has its equipment (ADR-0069 §3).
    fn works_on_now(&self) -> bool {
        !self.cycles.is_empty()
            && !self.lacks_equipment()
            && self.steps.as_deref().is_none_or(|steps| {
                !self.needs_people(steps.now()) || !self.down && self.attends(steps.now())
            })
    }

    /// Whether the cycle under way waits for equipment, or stands before it can ask.
    fn lacks_equipment(&self) -> bool {
        self.kit.as_deref().is_some_and(Kit::lacks)
    }

    /// Whether it stands still because its unit has not the equipment it needs.
    fn is_unequipped(&self) -> bool {
        self.lacks_equipment() && !self.down && !self.is_off()
    }

    /// Asks for the equipment of its cycle, or stops asking while it stands still.
    fn call_equipment(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let works = self.is_unequipped();
        match &mut self.kit {
            Some(kit) => kit.sync(works, ctx),
            None => Ok(()),
        }
    }

    /// The step of the cycle under way, unless it ends now; `None` without steps, and
    /// before it has its equipment.
    fn step_now(&self) -> Option<StationTask> {
        if self.lacks_equipment() {
            return None;
        }
        let steps = self.steps.as_deref()?;
        let (_, timer, _) = self.cycles.values().next()?;
        (!matches!(timer, Timer::Due)).then(|| steps.now())
    }

    /// Whether people do `task`.
    fn needs_people(&self, task: StationTask) -> bool {
        self.people.as_deref().is_some_and(|p| p.does(task))
    }

    /// Whether `task` can go on: it needs nobody, or its people are there.
    fn attends(&self, task: StationTask) -> bool {
        self.people.as_deref().is_none_or(|p| p.attends(task))
    }

    /// The stop or repair under way.
    fn stop_now(&self) -> Option<StationTask> {
        if !self.down {
            return None;
        }
        // A stop of no kind is what `mtbf` and `mttr` draw: a repair, if people do any.
        let stop = self.stops.as_deref().and_then(Stops::current);
        let stop = stop.filter(|kind| *kind != NO_KIND);
        Some(stop.map_or(StationTask::Repair, StationTask::Stop))
    }

    /// Whether it is in a stop that `recorded` lists: it holds its people while they are
    /// there, and ends without them (ADR-0077 §1).
    fn is_in_a_listed_stop(&self) -> bool {
        self.stops.as_deref().is_some_and(Stops::is_listed)
    }

    /// The task that goes on now, or would if its people were there. One that stands still
    /// for another reason needs nobody.
    fn task_now(&self) -> Option<StationTask> {
        let off = self.is_off();
        if let Some(stop) = self.stop_now() {
            let pauses = self.follow.and_then(|f| f.repairs) == Some(ClockRule::Pause);
            let stands = off && (pauses || self.is_in_a_listed_stop());
            return (!stands).then_some(stop);
        }
        let ends_now = |changeover: &Changeover| matches!(changeover.timer, Timer::Due);
        let changeover = self.changeover.as_ref().filter(|c| !ends_now(c));
        let changeover = changeover.map(|_| StationTask::Setup);
        changeover.or_else(|| self.step_now()).filter(|_| !off)
    }

    /// Whether the task under way waits for people.
    fn is_unattended(&self) -> bool {
        self.people.is_some()
            && !self.is_in_a_listed_stop()
            && self.task_now().is_some_and(|task| !self.attends(task))
    }

    /// Asks for the people of the task that goes on now, and lets all others go.
    fn call_people(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if self.people.is_none() {
            return Ok(());
        }
        let task = self.task_now();
        match &mut self.people {
            Some(people) => people.want(task, ctx),
            None => Ok(()),
        }
    }

    /// The task its people did is over.
    fn let_people_go(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        match &mut self.people {
            Some(people) => people.let_go(ctx),
            None => Ok(()),
        }
    }

    /// Lets the timer of a changeover that people do run while they are there, and only
    /// then. One that ends as they leave has ended (ADR-0068 §3).
    fn sync_changeover(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if !self.needs_people(StationTask::Setup) {
            return Ok(());
        }
        let runs = self.timers_run() && self.attends(StationTask::Setup);
        match &mut self.changeover {
            Some(changeover) if runs => {
                changeover
                    .timer
                    .resume(FlowMessage::SetupDone, &self.clock_end, ctx)
            }
            Some(changeover) => changeover.timer.pause_unless_due(ctx),
            None => Ok(()),
        }
    }

    /// Lets the timer of a cycle with steps run while the step can go on: while its people
    /// are there, if it needs some. A step of theirs that ends as they leave has ended
    /// (ADR-0068 §8).
    fn sync_steps(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let Some((step, last)) = self.steps.as_deref().map(|s| (s.now(), s.is_last())) else {
            return Ok(());
        };
        let runs = self.timers_run() && self.attends(step) && !self.lacks_equipment();
        let theirs = self.needs_people(step);
        // At most one: `capacity` is 1.
        for (item, (attrs, timer, _)) in self.cycles.iter_mut() {
            if runs {
                let message = if last {
                    FlowMessage::CycleDone { item: *item }
                } else {
                    FlowMessage::StepDone
                };
                timer.resume(message, &self.clock_end, ctx)?;
            } else if theirs
                || last
                    && may_leave_at_once(
                        &self.outlet,
                        self.inspector.as_deref(),
                        self.splitter.as_deref(),
                        attrs,
                    )
            {
                timer.pause_unless_due(ctx)?;
            } else {
                timer.pause(ctx)?;
            }
        }
        Ok(())
    }

    /// Outside working time: its calendar is not working.
    const fn outside(&self) -> bool {
        self.closed.is_some()
    }

    /// What its work timers must change to, if anything: they are walked only when
    /// the machine goes down or off or comes back, never on every event, since it may
    /// hold 65,535 cycles (`clock_stopped.rs` runs that many at one instant).
    fn timers_change(&self) -> Option<Timers> {
        let timers = if self.timers_run() {
            Timers::Running
        } else {
            Timers::Paused
        };
        (timers != self.timers).then_some(timers)
    }

    /// Whether its cycle and changeover timers run: neither down nor off.
    fn timers_run(&self) -> bool {
        !self.down && !self.is_off()
    }

    /// Pauses every cycle and changeover timer when the machine goes down or off, and
    /// resumes them when it is neither, in the order the cycles started, so units with
    /// equal remaining times finish in that order (ADR-0022 §6, ADR-0037 §5). A changeover
    /// that people do is `sync_changeover`'s, and a cycle with steps `sync_steps`'s.
    fn sync_work_timers(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(timers) = self.timers_change() else {
            return Ok(());
        };
        self.timers = timers;
        let changes_alone = !self.needs_people(StationTask::Setup);
        let cycles_alone = self.steps.is_none();
        if timers == Timers::Running {
            let mut cycles: Vec<_> = self.cycles.iter_mut().filter(|_| cycles_alone).collect();
            cycles.sort_by_key(|(_, (_, _, started))| *started);
            for (item, (_, timer, _)) in cycles {
                timer.resume(FlowMessage::CycleDone { item: *item }, &self.clock_end, ctx)?;
            }
            if let Some(changeover) = self.changeover.as_mut().filter(|_| changes_alone) {
                changeover
                    .timer
                    .resume(FlowMessage::SetupDone, &self.clock_end, ctx)?;
            }
        } else {
            for (attrs, timer, _) in self.cycles.values_mut().filter(|_| cycles_alone) {
                // A unit that may leave without an `Accept` must not wait until the station
                // is back, so its cycle ends if it ends now (ADR-0037 §5).
                if may_leave_at_once(
                    &self.outlet,
                    self.inspector.as_deref(),
                    self.splitter.as_deref(),
                    attrs,
                ) {
                    timer.pause_unless_due(ctx)?;
                } else {
                    timer.pause(ctx)?;
                }
            }
            if let Some(changeover) = self.changeover.as_mut().filter(|_| changes_alone) {
                // Its Line waits for the end of a joint one, so one that ends now ends
                // (ADR-0058 §3).
                if self.line.as_deref().is_some_and(InLine::is_joint) {
                    changeover.timer.pause_unless_due(ctx)?;
                } else {
                    changeover.timer.pause(ctx)?;
                }
            }
        }
        Ok(())
    }

    /// Stands the failure clock still while off, where its key says so.
    fn sync_failure_clock(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let off = self.is_off();
        let attended = self.attends(StationTask::Repair);
        let follow = self.follow;
        match &mut self.failures {
            Some(process) => process.sync((off, attended), follow, ctx),
            None => Ok(()),
        }
    }

    /// Counts running time towards its stops only while `busy`, and stands their other
    /// clocks still while off, where its key says so.
    fn sync_stop_clocks(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let off = self.is_off();
        let busy = self.timers_run()
            && !self.cycles.is_empty()
            && !self.is_unattended()
            && !self.lacks_equipment();
        let attended = self.stop_now().is_none_or(|stop| self.attends(stop));
        let follow = self.follow;
        match &mut self.stops {
            Some(stops) => stops.sync((busy, off, attended), follow, ctx),
            None => Ok(()),
        }
    }

    /// Whether it is in a stop of its own that is planned.
    fn is_stopped_as_planned(&self) -> bool {
        self.stops.as_deref().is_some_and(Stops::is_planned)
    }

    /// The state, from what the machine holds. The first line that holds
    /// wins.
    fn state(&self) -> MachineState {
        self.state_while(Leaving::No)
    }

    /// The state, while a part may be leaving at once: as it leaves, the machine is
    /// `blocked` for zero time, also in overtime, where it would otherwise be `off`
    /// (ADR-0037 §5).
    fn state_while(&self, leaving: Leaving) -> MachineState {
        if let Some(closed) = self.closed
            && self.is_off()
            && leaving == Leaving::No
        {
            if closed.stopped {
                MachineState::Stopped
            } else {
                MachineState::Off
            }
        } else if self.is_unattended() {
            MachineState::Unattended
        } else if self.is_unequipped() {
            MachineState::Unequipped
        } else if self.is_stopped_as_planned() {
            MachineState::Stopped
        } else if self.down {
            MachineState::Down
        } else if self.changeover.is_some() {
            MachineState::Setup
        } else if !self.cycles.is_empty() {
            MachineState::Busy
        } else if !self.finished.is_empty() || self.waits_for_the_line() {
            MachineState::Blocked
        } else if self.source_near {
            MachineState::Idle
        } else {
            MachineState::Starved
        }
    }

    /// Whether its next unit waits for its Line to run empty and change over (ADR-0058
    /// §3).
    fn waits_for_the_line(&self) -> bool {
        self.line.as_deref().is_some_and(InLine::waits)
    }

    /// Whether finished units are in the way of a changeover, as at a station of a Line
    /// that changes over together.
    fn waits_for_the_finished(&self) -> bool {
        self.line.as_deref().is_some_and(InLine::is_joint) && !self.finished.is_empty()
    }

    /// Finished units: those whose pieces have not all left count as one each (ADR-0055
    /// §2).
    fn finished_units(&self) -> usize {
        self.splitter
            .as_deref()
            .map_or(self.finished.len(), Splitter::units)
    }

    /// Places taken: by units, by reservations, and by the unit an Assembly's changeover
    /// has begun for.
    fn taken(&self) -> u64 {
        (self.waiting.len() + self.cycles.len() + self.finished_units()) as u64
            + self.inlet.reserved()
            + u64::from(self.claimed())
    }

    /// Places that a new or returned unit may take now. A station of a Line has one only
    /// at an advance, and an Assembly there only without a main part beside it, which
    /// is the unit of the line (ADR-0057 §3).
    fn free(&self) -> u64 {
        match &self.pace {
            None => self.capacity.saturating_sub(self.taken()),
            Some(pace) => u64::from(pace.may_accept() && self.taken_in_line() == 0),
        }
    }

    /// Places taken at a station of a Line, with an Assembly's main part: a changeover
    /// begun for one is that one.
    fn taken_in_line(&self) -> u64 {
        let beside = self.assembler.as_deref().map_or(0, Assembler::main_taken);
        self.taken() - u64::from(self.claimed()) + beside
    }

    /// The unit of its Line that it holds.
    fn unit_in_line(&self) -> StationUnit {
        if !self.finished.is_empty() {
            StationUnit::Finished
        } else if !self.waiting.is_empty()
            || !self.cycles.is_empty()
            || self.claimed()
            || self.assembler.as_deref().is_some_and(Assembler::holds_main)
        {
            StationUnit::Unfinished
        } else {
            StationUnit::None
        }
    }

    /// How many main parts an Assembly in a Line may take now; `None` outside one, where
    /// its places beside the work places say.
    fn main_parts(&self) -> Option<u64> {
        self.pace.is_some().then(|| self.free())
    }

    /// Tells its Line what this event changed.
    fn report_to_line(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if self.line.is_none() {
            return Ok(());
        }
        // A planned stop is to its Line what one of its calendar is.
        let planned = self.is_stopped_as_planned();
        let rest = match self.closed {
            None if planned => Rest::Stopped,
            None => Rest::Working,
            Some(closed) if closed.stopped => Rest::Stopped,
            Some(_) => Rest::Off,
        };
        let here = (self.unit_in_line(), self.down && !planned, rest);
        let waits = !self.lane.is_empty()
            || self.inlet.has_waiting()
            || self
                .assembler
                .as_deref()
                .is_some_and(Assembler::main_offered);
        match &mut self.line {
            Some(line) => line.report(here, waits, ctx),
            None => Ok(()),
        }
    }

    /// Puts the units in their places that are there when the run starts, and begins or goes
    /// on with their cycles (ADR-0076 §2, §3).
    fn start_with(
        &mut self,
        fill: &Stated,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for Placed { item, of } in fill.create(ctx)? {
            match &mut self.assembler {
                Some(assembler) if of.beside => {
                    assembler.place(item, of.attrs, &mut self.ledger)?;
                }
                Some(_) | None => {
                    self.left.extend(of.left.map(|left| (item, left)));
                    self.waiting.push_back((item, of.attrs), &mut self.ledger);
                }
            }
        }
        self.settle(false, ctx)
    }

    /// Its Line advances: its finished unit goes to the next station, without an offer.
    fn advance(
        &mut self,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if self.down || self.outside() || self.unit_in_line() == StationUnit::Unfinished {
            return Err(self.unexpected(message));
        }
        let Some(pace) = &mut self.pace else {
            return Err(self.unexpected(message));
        };
        let next = pace.advances(ctx.now(), message)?;
        if let Some(part) = self.finished.pop_front(&mut self.ledger) {
            self.outlet.leaving(part.route, 0, part.item, ctx);
            ctx.transfer(part.item, next, FlowMessage::Arrive(part.attrs))?;
        }
        Ok(())
    }

    /// Its Line lets it offer its unit, or no longer.
    fn exit_open(
        &mut self,
        open: bool,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(pace) = &mut self.pace else {
            return Err(self.unexpected(message));
        };
        pace.open_exit(open, message)?;
        if open {
            // Rank once more, since it moved nothing while the exit was closed.
            self.outlet.repaired();
            Ok(())
        } else {
            // Also while down, when it settles nothing.
            self.outlet.withdraw(ctx)
        }
    }

    /// A unit comes: a place was kept for it, but within a Line, where it comes without
    /// an offer.
    fn arrived(
        &mut self,
        d: &Delivery<'_, FlowMessage>,
        attrs: ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if !self.pace.as_deref().is_some_and(|p| p.comes_after(d.from)) {
            self.inlet_for(d.from, d.message)?.release("Arrive")?;
        }
        if let Some(closed) = &mut self.closed {
            closed.landed += 1;
        }
        let Some(item) = d.item else {
            return Err(self.unexpected(d.message));
        };
        self.inlet.confirm_pick(d.from, item, attrs, ctx);
        ctx.receive(item)?;
        if let Some(assembler) = &mut self.assembler {
            return assembler.stage(d.from, item, attrs, &mut self.ledger);
        }
        self.waiting.push_back((item, attrs), &mut self.ledger);
        Ok(())
    }

    /// Whether an Assembly has begun a changeover for a new unit it has not started.
    fn claimed(&self) -> bool {
        self.assembler.as_deref().is_some_and(Assembler::claimed)
    }

    /// Reservations of any place, a work place or one beside it for parts.
    fn promised(&self) -> u64 {
        self.inlet.reserved() + self.assembler.as_deref().map_or(0, Assembler::reserved)
    }

    /// Whether a unit of `variant` must wait for a changeover, which begins now if no
    /// unit is in a cycle. At the first station of a Line that changes over together, the
    /// line begins it once it has run empty: asked for when nothing here is in its way
    /// (ADR-0058 §3).
    fn changes_over(
        &mut self,
        variant: VariantId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<bool, ComponentError> {
        let Some((from, time)) = self
            .ready_for
            .and_then(|from| Some((from, self.setup_times.change(from, variant)?)))
        else {
            return Ok(false);
        };
        if !self.cycles.is_empty() {
            return Ok(true);
        }
        if let Some(line) = self.line.as_deref_mut().filter(|line| line.is_joint()) {
            if self.finished.is_empty() {
                line.want(from, variant, ctx)?;
            }
            return Ok(true);
        }
        let Some(stream) = self.setup_stream.as_mut() else {
            return Err(ComponentError::Unexpected {
                state: "a changeover without a setup stream",
                event: "start".to_owned(),
            });
        };
        let after = clock::draw(time, stream)?;
        self.begin_changeover((from, variant), after, ctx)?;
        Ok(true)
    }

    fn begin_changeover(
        &mut self,
        (from, to): (VariantId, VariantId),
        after: Option<SimDuration>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        ctx.note(&FlowMessage::Changeover { from, to });
        let timer = if self.needs_people(StationTask::Setup) {
            Timer::standing(after, &self.clock_end)
        } else {
            Timer::start(after, FlowMessage::SetupDone, &self.clock_end, ctx)?
        };
        self.changeover = Some(Changeover { to, timer });
        Ok(())
    }

    /// Whether no unit may start: a changeover runs, or its Line's is still to come or to
    /// end.
    fn changing(&self) -> bool {
        self.changeover.is_some() || self.waits_for_the_line()
    }

    /// Its changeover is over: the unit it was for may start, or it tells its Line.
    fn setup_done(
        &mut self,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(changeover) = self.changeover.take() else {
            return Err(self.unexpected(message));
        };
        self.ready_for = Some(changeover.to);
        if !self.down {
            self.let_people_go(ctx)?;
        }
        match self.line.as_deref().filter(|line| line.is_joint()) {
            Some(line) => line.send(FlowMessage::SetupOver, ctx),
            None => Ok(()),
        }
    }

    /// Its Line, now empty, says to change over.
    fn change_together(
        &mut self,
        change: JointSetup,
        message: &FlowMessage,
    ) -> Result<(), ComponentError> {
        let empty = self.cycles.is_empty()
            && self.finished.is_empty()
            && (self.waits_for_the_line() || self.unit_in_line() == StationUnit::None);
        match self.line.as_deref_mut() {
            Some(line) if empty && self.changeover.is_none() && line.is_joint() => {
                line.asked = Some(change);
                Ok(())
            }
            Some(_) | None => Err(self.unexpected(message)),
        }
    }

    /// Starts the cycle of `item`.
    fn begin_cycle(
        &mut self,
        item: ItemId,
        attrs: ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.ready_for = Some(attrs.variant);
        let Some(stream) = self.cycle_stream.as_mut() else {
            return Err(ComponentError::Unexpected {
                state: "a cycle before the machine started",
                event: "start".to_owned(),
            });
        };
        let distribution = self
            .cycle_times
            .get(&attrs.variant)
            .unwrap_or(&self.cycle_time);
        // One that was under way before the run started takes no draw (ADR-0076 §2).
        let left = self.left.remove(&item);
        let after = match left {
            Some(left) => Some(left),
            None => clock::draw(distribution, stream)?,
        };
        let steps = self.steps.as_deref_mut();
        let timer = if let (Some(steps), Some(left)) = (steps, left) {
            let (work, first) = steps.go_on(left)?;
            ctx.note(&FlowMessage::CycleStarted { item, work });
            if first == Some(SimDuration::ZERO) && steps.is_last() {
                // It is done, so nobody has to come for it.
                ctx.schedule(SimDuration::ZERO, FlowMessage::CycleDone { item })?;
                Timer::Due
            } else {
                Timer::standing(first, &self.clock_end)
            }
        } else if let Some(steps) = &mut self.steps {
            let (work, first) = steps.begin(after)?;
            ctx.note(&FlowMessage::CycleStarted { item, work });
            Timer::standing(first, &self.clock_end)
        } else {
            ctx.note(&FlowMessage::CycleStarted { item, work: after });
            Timer::start(after, FlowMessage::CycleDone { item }, &self.clock_end, ctx)?
        };
        self.cycles
            .insert(item, (attrs, timer, self.started), &mut self.ledger);
        self.started += 1;
        if let Some(kit) = &mut self.kit {
            if left.is_some() {
                kit.goes_on();
            } else {
                kit.begin(item);
            }
        }
        Ok(())
    }

    /// A step of its cycle is over, and the next one begins.
    fn step_done(
        &mut self,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let next = self.steps.as_deref_mut().and_then(Steps::next);
        let (Some(step), Some((_, timer, _))) = (next, self.cycles.values_mut().next()) else {
            return Err(self.unexpected(message));
        };
        *timer = Timer::standing(step.time, &self.clock_end);
        self.step_over(ctx)
    }

    /// The people of a step that has ended are free. During a stop those here are its own.
    fn step_over(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if self.steps.is_none() || self.down {
            return Ok(());
        }
        self.let_people_go(ctx)
    }

    /// Starts every new unit an Assembly can start: a work place is free, no unit that
    /// came back goes first, and every quantity is there. One that needs a changeover
    /// keeps its work place while that runs (ADR-0054 §3).
    fn start_new_units(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        while !self.changing()
            && self.waiting.is_empty()
            // In a Line the main part here came in first: what is back waits for the next
            // advance.
            && (self.lane.is_empty() || self.pace.is_some())
            && self.taken() < self.capacity
        {
            let Some(variant) = self.assembler.as_deref().and_then(Assembler::ready) else {
                break;
            };
            if self.changes_over(variant, ctx)? {
                if self.changing()
                    && let Some(assembler) = &mut self.assembler
                {
                    assembler.claim();
                }
                break;
            }
            self.assemble(ctx)?;
        }
        Ok(())
    }

    /// Makes one new unit of an Assembly from its parts and starts its cycle.
    fn assemble(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let Some(assembler) = &mut self.assembler else {
            return Ok(());
        };
        let mut parts = Vec::new();
        let (item, attrs) = assembler.assemble(&mut self.ledger, |part| parts.push(part), ctx)?;
        if let Some(kit) = &self.kit {
            kit.made_of(&parts, item, ctx)?;
        }
        self.begin_cycle(item, attrs, ctx)
    }

    /// Starts every unit that can start: in arrival order, and a unit whose
    /// change costs time waits at the front until no unit is in a cycle, then
    /// the changeover runs, without waiting for finished units to leave.
    fn start_units(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        while !self.changing() {
            let Some(&(item, attrs)) = self.waiting.front() else {
                break;
            };
            if self.changes_over(attrs.variant, ctx)? {
                break;
            }
            self.waiting.pop_front(&mut self.ledger);
            self.begin_cycle(item, attrs, ctx)?;
        }
        Ok(())
    }

    /// Does what can be done now: a down machine moves nothing. A declared rule picks
    /// only when its `Pick` comes (`picking`). Then writes a note if the state or the
    /// count of units in a cycle changed.
    fn settle(
        &mut self,
        picking: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.call_equipment(ctx)?;
        self.call_people(ctx)?;
        self.sync_work_timers(ctx)?;
        self.sync_changeover(ctx)?;
        self.sync_steps(ctx)?;
        self.sync_failure_clock(ctx)?;
        if let Some(pace) = &mut self.pace {
            pace.at(ctx.now());
        }
        if self.outside() {
            // Outside working time nothing starts or moves but by a promise already
            // made or without a handshake: no offer stands (ADR-0037 §5).
            self.outlet.withdraw(ctx)?;
        } else if !self.down {
            if let Some(change) = self.line.as_deref_mut().and_then(|line| line.asked.take()) {
                self.begin_changeover((change.from, change.to), Some(change.duration), ctx)?;
            }
            // The unit an Assembly has changed over for kept its place, so it goes first.
            if self.claimed() && !self.changing() {
                self.assemble(ctx)?;
            }
            // The lane fills free places first, before any offer (ADR-0023 §8).
            while self.free() > 0 {
                let Some(unit) = self.lane.pop_front(&mut self.ledger) else {
                    break;
                };
                self.waiting.push_back(unit, &mut self.ledger);
            }
            self.start_units(ctx)?;
            self.start_new_units(ctx)?;
            let main = self.main_parts();
            if let Some(assembler) = &mut self.assembler {
                assembler.accept(main, ctx)?;
            }
            let free = self.free();
            if self.inlet.has_rule() {
                let follows = self.committed_variant();
                self.inlet.settle_by_rule(picking, free, follows, ctx)?;
            } else {
                self.inlet.accept(free, ctx)?;
            }
            if !self.offers() {
                self.outlet.withdraw(ctx)?;
            } else if self.outlet.is_routed() {
                let (outlet, finished) = (&mut self.outlet, &self.finished);
                outlet.settle_routed(ctx, |asking| {
                    // The first finished unit meant for this target.
                    let meant = finished.iter().find(|p| asking.wants(p.route));
                    meant.map(|part| (part.offered(), part.item.as_u64()))
                })?;
            } else if self.finished.is_empty() {
                self.outlet.withdraw(ctx)?;
            } else {
                self.outlet.offer(ctx)?;
            }
        }
        // For a changeover or a cycle that has just begun.
        self.call_equipment(ctx)?;
        self.call_people(ctx)?;
        self.sync_steps(ctx)?;
        self.sync_stop_clocks(ctx)?;
        let off = self.is_off();
        if let Some(stops) = &mut self.stops {
            stops.write_note(off, ctx);
        }
        self.write_note(ctx);
        self.report(ctx)?;
        self.report_to_line(ctx)
    }

    /// Whether a finished unit is offered: in a Line only by the last station, while its
    /// Line lets it.
    fn offers(&self) -> bool {
        self.pace.as_deref().is_none_or(Pace::may_offer)
    }

    /// What the next accepted unit follows, not counting reserved places: the back
    /// of `waiting`, otherwise the changeover's target, otherwise what it is set up
    /// for, otherwise none (ADR-0023 §6).
    fn committed_variant(&self) -> Option<VariantId> {
        self.waiting
            .back()
            .map(|(_, attrs)| attrs.variant)
            .or_else(|| self.changeover.as_ref().map(|c| c.to))
            .or_else(|| self.line.as_deref().and_then(InLine::wanted))
            .or(self.ready_for)
    }

    /// Brings the exact count of work up to now, and tells whoever hears from this
    /// machine what changed (ADR-0023 §5).
    fn report(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if self.inlet.is_plain() {
            return Ok(());
        }
        if self.inlet.reports() {
            let now = ctx.now();
            let elapsed = now.checked_duration_since(self.worked_at)?;
            self.worked += u128::from(self.running) * u128::from(elapsed.as_nanos());
            self.worked_at = now;
            self.running = if self.timers == Timers::Running
                && !self.is_unattended()
                && !self.lacks_equipment()
            {
                u32::try_from(self.cycles.len()).unwrap_or(u32::MAX)
            } else {
                0
            };
        }
        self.inlet.end_event(self.view(), ctx)
    }

    /// What this machine states as a target.
    fn view(&self) -> TargetView {
        let held = self.waiting.len() + self.cycles.len() + self.finished_units() + self.lane.len();
        TargetView {
            room: !self.down
                && !self.outside()
                && self.lane.is_empty()
                && self.taken() < self.capacity,
            units: held as u64,
            running: self.running,
            worked: self.worked,
            follows: if self.inlet.states_follows() {
                self.inlet
                    .newest_reserved()
                    .or_else(|| self.committed_variant())
            } else {
                None
            },
        }
    }

    /// One note after an event, if anything changed.
    fn write_note(&mut self, ctx: &mut Context<'_, FlowMessage>) {
        if let Some(note) = self.next_note() {
            ctx.note(&FlowMessage::MachineState(note));
        }
    }

    /// Writes the note of a part leaving at once, which holds its finished place for
    /// zero time.
    fn write_leaving_note(&mut self, ctx: &mut Context<'_, FlowMessage>) {
        if let Some(note) = self.next_note_while(Leaving::AtOnce) {
            ctx.note(&FlowMessage::MachineState(note));
        }
    }

    /// The note to write, if anything changed since the last one; remembers
    /// it, and a change of state the table does not allow.
    fn next_note(&mut self) -> Option<MachineStateNote> {
        self.next_note_while(Leaving::No)
    }

    /// As [`Self::next_note`], while a part may be leaving at once.
    fn next_note_while(&mut self, leaving: Leaving) -> Option<MachineStateNote> {
        let state = self.state_while(leaving);
        // At most 65,535 units (`capacity`).
        let running = u32::try_from(self.cycles.len()).unwrap_or(u32::MAX);
        let note = MachineStateNote {
            state,
            units_in_cycle: if self.down
                || matches!(
                    state,
                    MachineState::Off
                        | MachineState::Stopped
                        | MachineState::Unattended
                        | MachineState::Unequipped
                ) {
                0
            } else {
                running
            },
            setup_variant: match state {
                MachineState::Setup => self.changeover.as_ref().map(|c| c.to),
                MachineState::Idle
                | MachineState::Busy
                | MachineState::Blocked
                | MachineState::Starved
                | MachineState::Down
                | MachineState::Off
                | MachineState::Stopped
                | MachineState::Unattended
                | MachineState::Unequipped => None,
            },
        };
        if self.noted == Some(note) {
            return None;
        }
        if let Some(before) = self.noted
            && before.state != state
            && !before.state.successors().contains(&state)
            && !self
                .line
                .as_deref()
                .is_some_and(|line| line.allows(before.state, state))
        {
            self.bad_transition.get_or_insert((before.state, state));
        }
        self.noted = Some(note);
        Some(note)
    }

    /// A failure: cancel each timer and keep what remains (ADR-0001, ADR-0018).
    fn fail(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.down = true;
        self.sync_work_timers(ctx)?;
        let attended = !self.needs_people(StationTask::Repair);
        if let Some(process) = &mut self.failures {
            process.repair(attended, ctx)?;
        }
        Ok(())
    }

    /// A repair ended: everything resumes, in the order the cycles started, so
    /// units with equal remaining times finish in that order, as without a
    /// failure; then the next up time is drawn.
    fn repaired(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.down = false;
        self.let_people_go(ctx)?;
        self.outlet.repaired();
        self.sync_work_timers(ctx)?;
        if let Some(process) = &mut self.failures {
            process.arm(ctx)?;
        }
        Ok(())
    }

    /// Some kind of its stops falls due: the first begins, unless one is under way.
    fn stop_due(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let Some(stops) = &mut self.stops else {
            return Err(self.unexpected(&FlowMessage::StopDue));
        };
        stops.fall_due(ctx)?;
        self.down = stops.is_under_way();
        self.sync_work_timers(ctx)
    }

    /// The stop under way is over: the next one that is due begins, or everything resumes,
    /// as after a repair.
    fn stop_over(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let ended = match &mut self.stops {
            Some(stops) => stops.end(ctx)?,
            None => false,
        };
        if !ended {
            return Err(self.unexpected(&FlowMessage::StopOver));
        }
        self.let_people_go(ctx)?;
        self.down = self.stops.as_deref().is_some_and(Stops::is_under_way);
        if !self.down {
            self.outlet.repaired();
            self.sync_work_timers(ctx)?;
        }
        Ok(())
    }
}

impl Component<FlowMessage> for MachineBehaviour {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.outlet.connect(&self.downstream, ctx)?;
        self.inlet.connect(ctx)?;
        if let Some(line) = &mut self.line {
            line.connect(ctx)?;
        }
        if let Some(pace) = &mut self.pace {
            pace.connect(ctx)?;
        }
        if let Some(people) = &mut self.people {
            people.connect(ctx)?;
        }
        if let Some(kit) = &mut self.kit {
            kit.connect(ctx)?;
        }
        self.cycle_stream = Some(ctx.stream(self.cycle_purpose)?);
        if let Some(steps) = &mut self.steps {
            steps.start(ctx)?;
        }
        if self.has_setup {
            self.setup_stream = Some(ctx.stream("setup")?);
        }
        if let Some(process) = &mut self.failures {
            process.start(ctx)?;
        }
        if let Some(stops) = &mut self.stops {
            stops.start(ctx)?;
        }
        self.sync_failure_clock(ctx)?;
        self.sync_stop_clocks(ctx)?;
        if let Some(inspector) = &mut self.inspector {
            inspector.start(ctx)?;
        }
        if let Some(assembler) = &mut self.assembler {
            assembler.start(ctx)?;
        }
        if let Some(splitter) = &mut self.splitter {
            splitter.start(ctx)?;
        }
        if let Some(fill) = self.fill.take() {
            return self.start_with(&fill, ctx);
        }
        self.write_note(ctx);
        Ok(())
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let picking = matches!(d.message, FlowMessage::Pick);
        match d.message {
            FlowMessage::Failure => self.fail(ctx)?,
            FlowMessage::Repaired => self.repaired(ctx)?,
            FlowMessage::StopDue => self.stop_due(ctx)?,
            FlowMessage::StopOver => self.stop_over(ctx)?,
            FlowMessage::CycleDone { item } => self.cycle_done(*item, d.message, ctx)?,
            FlowMessage::SetupDone => self.setup_done(d.message, ctx)?,
            FlowMessage::StepDone => self.step_done(d.message, ctx)?,
            FlowMessage::Pick => self.inlet.pick_came(),
            // Working time ends at `OffBegins` or `StopBegins`; between `off` and
            // `stopped` nothing under way changes (ADR-0041 §4).
            FlowMessage::OffBegins | FlowMessage::StopBegins => {
                let (started, promised) = (self.started, self.promised());
                self.closed
                    .get_or_insert_with(|| Closed::at(started, promised))
                    .stopped = matches!(d.message, FlowMessage::StopBegins);
            }
            FlowMessage::OffEnds | FlowMessage::StopEnds => {
                self.closed = None;
                // Rank once more, since it moved nothing while off.
                self.outlet.repaired();
            }
            FlowMessage::Offer => self.inlet_for(d.from, d.message)?.offered(d.from),
            FlowMessage::OfferOf(unit) => {
                self.inlet_for(d.from, d.message)?
                    .offered_unit(d.from, **unit);
            }
            FlowMessage::Withdraw => self.inlet_for(d.from, d.message)?.withdrawn(d.from),
            FlowMessage::Decline => {
                self.inlet_for(d.from, d.message)?
                    .declined(d.from, ctx.now())?;
            }
            FlowMessage::Status(status) => self.outlet.status(d.from, status, ctx.now()),
            FlowMessage::Arrive(attrs) => self.arrived(&d, *attrs, ctx)?,
            FlowMessage::Return(attrs) => {
                let Some(item) = d.item else {
                    return Err(self.unexpected(d.message));
                };
                ctx.receive(item)?;
                self.lane.push_back((item, *attrs), &mut self.ledger);
            }
            FlowMessage::Accept => self.accepted(d.from, ctx)?,
            FlowMessage::Advance => self.advance(d.message, ctx)?,
            FlowMessage::ExitOpen { open } => self.exit_open(*open, d.message, ctx)?,
            FlowMessage::SetupTogether(change) => self.change_together(*change, d.message)?,
            FlowMessage::StartWork => match self.line.as_deref_mut() {
                Some(line) if line.waits() && self.changeover.is_none() => line.start_work(),
                Some(_) | None => return Err(self.unexpected(d.message)),
            },
            FlowMessage::PersonArrived { call } => self.caller(d.message)?.arrived(*call),
            FlowMessage::PeopleLeft { call } => self.caller(d.message)?.left(*call),
            FlowMessage::Equipment(message) => {
                let kit = self.kit.as_deref_mut();
                if !kit.is_some_and(|kit| kit.hears(message)) {
                    return Err(self.unexpected(d.message));
                }
            }
            message @ (FlowMessage::NextArrival
            | FlowMessage::MachineState(_)
            | FlowMessage::SourceState(_)
            | FlowMessage::VariantName { .. }
            | FlowMessage::RouteDecision(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::InspectionDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::CalendarTick
            | FlowMessage::CalendarState(_)
            | FlowMessage::ShiftName { .. }
            | FlowMessage::Changeover { .. }
            | FlowMessage::PlannedStopEdge { .. }
            | FlowMessage::PlannedStopName { .. }
            | FlowMessage::MaterialName { .. }
            | FlowMessage::Assembled { .. }
            | FlowMessage::Pieces { .. }
            | FlowMessage::OrderName { .. }
            | FlowMessage::Released { .. }
            | FlowMessage::CycleStarted { .. }
            | FlowMessage::TaktStarted
            | FlowMessage::StationReport(_)
            | FlowMessage::TaktOver
            | FlowMessage::LineState(_)
            | FlowMessage::LineStop { .. }
            | FlowMessage::StationStopName { .. }
            | FlowMessage::StationStop { .. }
            | FlowMessage::PeopleWanted { .. }
            | FlowMessage::PeopleReleased { .. }
            | FlowMessage::PeopleDue
            | FlowMessage::PersonGoes { .. }
            | FlowMessage::PeopleReturn { .. }
            | FlowMessage::WalkOver { .. }
            | FlowMessage::GroupWorks { .. }
            | FlowMessage::PresenceDue
            | FlowMessage::PeopleThere { .. }
            | FlowMessage::AtStart { .. }
            | FlowMessage::PersonState(_)
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupOver) => return Err(self.unexpected(message)),
        }
        self.settle(picking, ctx)
    }

    fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
        for (item, _) in self.waiting.iter() {
            visit(*item);
        }
        for item in self.cycles.keys() {
            visit(*item);
        }
        for part in self.finished.iter() {
            visit(part.item);
        }
        for (item, _) in self.lane.iter() {
            visit(*item);
        }
        if let Some(assembler) = &self.assembler {
            assembler.held_items(visit);
        }
    }

    fn ledger(&mut self) -> Option<&mut Ledger> {
        Some(&mut self.ledger)
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        let taken = self.taken();
        if taken > self.capacity {
            return Err(Violation {
                invariant: "units in cycle + waiting to start + finished + reserved places <= capacity",
                detail: format!("{taken} places taken, capacity {}", self.capacity),
            });
        }
        if let Some((from, to)) = self.bad_transition {
            return Err(Violation {
                invariant: "a machine changes state only along the allowed transitions",
                detail: format!("{} to {}", from.as_str(), to.as_str()),
            });
        }
        if self.noted.map(|n| n.state) != Some(self.state()) {
            return Err(Violation {
                invariant: "the noted state is what the machine holds implies",
                detail: format!("{} from what it holds", self.state().as_str()),
            });
        }
        if self.changing() && !self.cycles.is_empty() {
            return Err(Violation {
                invariant: "no changeover runs while a unit is in its cycle",
                detail: format!("{} units in a cycle", self.cycles.len()),
            });
        }
        if let Some(inspector) = &self.inspector {
            if self.state() == MachineState::Setup {
                return Err(Violation {
                    invariant: "an Inspection never enters setup",
                    detail: "setup from what it holds".to_owned(),
                });
            }
            if let Some(part) = self
                .finished
                .iter()
                .find(|p| p.attrs.quality.state() != crate::QualityState::Passed)
            {
                return Err(Violation {
                    invariant: "a part an Inspection holds after its outcome has quality passed",
                    detail: format!("{:?} for item {}", part.attrs.quality, part.item.as_u64()),
                });
            }
            inspector.check_invariants()?;
        }
        if let Some(assembler) = &self.assembler {
            assembler.check_places()?;
        }
        if let Some(splitter) = &self.splitter {
            splitter.check_pieces(self.finished.len())?;
        }
        if let Some(bound) = self.lane_bound
            && self.lane.len() as u64 > bound
        {
            return Err(Violation {
                invariant: "lane <= C",
                detail: format!("{} on the lane, C {bound}", self.lane.len()),
            });
        }
        self.check_stops()?;
        self.check_people()?;
        self.check_equipment()?;
        self.check_calendar_invariants()?;
        self.check_line_invariants()?;
        if !self.down && !self.outside() {
            if self.free() > 0 && !self.lane.is_empty() {
                return Err(Violation {
                    invariant: "unless down, a free place and a non-empty lane never coexist",
                    detail: format!("{taken} places taken, capacity {}", self.capacity),
                });
            }
            if self.free() > 0 && self.inlet.has_waiting() && !self.inlet.waits_for_a_pick() {
                return Err(Violation {
                    invariant: "unless down, a free place and a waiting offer never coexist",
                    detail: format!("{taken} places taken, capacity {}", self.capacity),
                });
            }
            if self.offers() && !self.finished.is_empty() && !self.outlet.parts_offered() {
                return Err(Violation {
                    invariant: "unless down, a finished unit and no outstanding offer never coexist",
                    detail: format!("{} finished", self.finished.len()),
                });
            }
            if self.offers() {
                self.outlet.check_standing_offers()?;
            }
            if let Some(assembler) = &self.assembler {
                self.check_new_units(assembler)?;
            }
            if !self.waiting.is_empty()
                && self.cycles.is_empty()
                && !self.changing()
                && !self.waits_for_the_finished()
            {
                return Err(Violation {
                    invariant: "unless down, a unit waits to start only behind a cycle or a changeover",
                    detail: format!("{} waiting", self.waiting.len()),
                });
            }
        }
        Ok(())
    }
}

impl MachineBehaviour {
    /// ADR-0067 §3: one stop at a time, and it is what holds the station up.
    fn check_stops(&self) -> Result<(), Violation> {
        match &self.stops {
            Some(stops) if stops.is_under_way() != self.down || !stops.takes_turns() => {
                Err(Violation {
                    invariant: "a station stands exactly while one of its stops is under way, and none waits for its turn while it works",
                    detail: format!("down: {}", self.down),
                })
            }
            Some(_) | None => Ok(()),
        }
    }

    /// ADR-0069 §1, §3: its cycle goes on only with its equipment, which it asks for exactly
    /// while it could go on.
    fn check_equipment(&self) -> Result<(), Violation> {
        let Some(kit) = self.kit.as_deref().filter(|kit| kit.lacks()) else {
            return Ok(());
        };
        let runs = self.cycles.values().any(|(_, timer, _)| timer.is_running());
        if runs || kit.has_asked() != self.is_unequipped() {
            return Err(Violation {
                invariant: "a cycle goes on only with its equipment, and its station asks for it while nothing else is in the way",
                detail: format!("runs: {runs}, has asked: {}", kit.has_asked()),
            });
        }
        Ok(())
    }

    /// ADR-0068 §1, §3: it asks for people exactly for the task that goes on, and that task
    /// goes on only while all it needs are there.
    fn check_people(&self) -> Result<(), Violation> {
        let Some(people) = &self.people else {
            return Ok(());
        };
        let wanted = self.task_now().filter(|task| people.does(*task));
        if people.asks_for() != wanted || people.has_too_many() {
            return Err(Violation {
                invariant: "a station asks for as many people as its task needs, while it goes on",
                detail: format!("asks for {:?}, needs {wanted:?}", people.asks_for()),
            });
        }
        if self.is_in_a_listed_stop() {
            return Ok(());
        }
        let runs = match self.task_now() {
            Some(StationTask::Stop(_)) => self.stops.as_deref().is_some_and(Stops::runs_down),
            Some(StationTask::Repair) => self
                .failures
                .as_ref()
                .is_some_and(|process| process.clock.is_running()),
            Some(StationTask::Setup) => self
                .changeover
                .as_ref()
                .is_some_and(|changeover| changeover.timer.is_running()),
            Some(StationTask::Load | StationTask::Cycle | StationTask::Unload) => {
                self.cycles.values().any(|(_, timer, _)| timer.is_running())
            }
            None => false,
        };
        if runs && wanted.is_some_and(|task| !people.attends(task)) {
            return Err(Violation {
                invariant: "a task goes on only while all the people it needs are there",
                detail: format!("{wanted:?}"),
            });
        }
        Ok(())
    }

    /// ADR-0037 §7: outside working time nothing starts and nothing is offered, and
    /// while off no work timer runs.
    fn check_calendar_invariants(&self) -> Result<(), Violation> {
        if let Some(closed) = self.closed {
            if self.started != closed.started {
                return Err(Violation {
                    invariant: "outside working time, no unit starts",
                    detail: format!(
                        "{} started since working time ended",
                        self.started - closed.started
                    ),
                });
            }
            if self.promised() + closed.landed > closed.promised {
                return Err(Violation {
                    invariant: "outside working time, no Accept is sent and a part lands only on a place promised before",
                    detail: format!(
                        "{} promised when working time ended, {} landed since, {} reserved",
                        closed.promised,
                        closed.landed,
                        self.promised()
                    ),
                });
            }
            if self.outlet.any_offered() {
                return Err(Violation {
                    invariant: "outside working time, no offer of its own stands",
                    detail: format!("{} finished", self.finished.len()),
                });
            }
        }
        if matches!(self.state(), MachineState::Off | MachineState::Stopped)
            && (self.cycles.values().any(|(_, timer, _)| timer.is_running())
                || self
                    .changeover
                    .as_ref()
                    .is_some_and(|c| c.timer.is_running()))
        {
            return Err(Violation {
                invariant: "while off or stopped, no cycle or changeover timer runs",
                detail: format!("{} units in a cycle", self.cycles.len()),
            });
        }
        Ok(())
    }

    /// ADR-0057 §8: a station of a Line holds one unit, and outside an advance it offers
    /// nothing and has promised no place.
    fn check_line_invariants(&self) -> Result<(), Violation> {
        let Some(pace) = &self.pace else {
            return Ok(());
        };
        let taken = self.taken_in_line();
        if taken > 1 {
            return Err(Violation {
                invariant: "a station of a line holds one unit of it",
                detail: format!("{taken} places taken"),
            });
        }
        let promised = self.inlet.reserved()
            + self
                .assembler
                .as_deref()
                .map_or(0, Assembler::main_reserved);
        if (promised > 0 && !pace.may_accept()) || (self.outlet.any_offered() && !pace.may_offer())
        {
            return Err(Violation {
                invariant: "a station of a line offers and accepts a unit of it only when its line says so",
                detail: format!(
                    "{promised} places promised, {} finished",
                    self.finished.len()
                ),
            });
        }
        Ok(())
    }

    /// A cycle or an inspection is done: the unit takes its outcome, then its way out or
    /// back.
    fn cycle_done(
        &mut self,
        item: ItemId,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some((mut attrs, _, _)) = self.cycles.remove(&item, &mut self.ledger) else {
            return Err(self.unexpected(message));
        };
        self.step_over(ctx)?;
        if let Some(stops) = &mut self.stops {
            stops.cycle_ended(ctx)?;
        }
        let outcome = match self.inspector.as_deref_mut() {
            Some(inspector) => inspector.decide(item, &mut attrs, ctx)?,
            None => Outcome::Pass,
        };
        if let Some(kit) = &mut self.kit {
            kit.over(
                item,
                outcome == Outcome::Scrap || self.splitter.is_some(),
                ctx,
            )?;
        }
        if outcome != Outcome::Pass {
            return self.leave_at_once(item, attrs, outcome, ctx);
        }
        if self.splitter.is_some() {
            return self.take_apart(item, attrs, ctx);
        }
        self.finish(item, attrs, ctx)
    }

    /// A Split takes a unit apart as its cycle ends: the pieces are created, the unit is
    /// consumed, and each piece leaves as a finished unit does (ADR-0055 §2).
    fn take_apart(
        &mut self,
        unit: ItemId,
        attrs: ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(splitter) = self.splitter.as_deref_mut() else {
            return Ok(());
        };
        let pieces = splitter.take_apart(unit, attrs, ctx)?;
        if pieces.is_empty() {
            self.pass_through(unit, attrs, ctx);
        }
        ctx.dispose(unit, Disposal::Consumed)?;
        for (piece, attrs) in pieces {
            self.finish(piece, attrs, ctx)?;
        }
        Ok(())
    }

    /// `item` is finished: it waits for its way out, or goes back into a loop at once.
    fn finish(
        &mut self,
        item: ItemId,
        attrs: ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let route = self.outlet.route(attrs)?;
        let part = Part {
            item,
            attrs,
            since: ctx.now(),
            route,
        };
        self.finished.push_back(part, &mut self.ledger);
        if let Some((position, to)) = self.outlet.returns_to(route) {
            // A way back into a loop never waits. A finished unit still
            // passes through `blocked`, for zero time (ADR-0022 §5).
            self.write_leaving_note(ctx);
            self.finished.pop_back(&mut self.ledger);
            if let Some(splitter) = &mut self.splitter {
                splitter.left(item);
            }
            self.outlet.leaving(route, position, item, ctx);
            ctx.transfer(item, to, FlowMessage::Return(attrs))?;
        }
        Ok(())
    }

    /// A part whose inspection scrapped it or sent it to rework leaves as its
    /// inspection ends. It first takes its finished place, so the machine passes
    /// through `blocked` for zero time, as a part returning into a loop does
    /// (ADR-0022 §5, ADR-0035 §1).
    fn leave_at_once(
        &mut self,
        item: ItemId,
        attrs: ItemAttrs,
        outcome: Outcome,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.pass_through(item, attrs, ctx);
        match outcome {
            Outcome::Scrap => ctx.dispose(item, Disposal::Scrapped)?,
            Outcome::Rework => {
                let to = self
                    .inspector
                    .as_deref()
                    .and_then(Inspector::rework_target)
                    .ok_or_else(|| ComponentError::Unexpected {
                        state: "a rework without a station to go back to",
                        event: format!("item {}", item.as_u64()),
                    })?;
                ctx.transfer(item, to, FlowMessage::Return(attrs))?;
            }
            Outcome::Pass => {
                return Err(ComponentError::Unexpected {
                    state: "a passed part leaving at once",
                    event: format!("item {}", item.as_u64()),
                });
            }
        }
        Ok(())
    }

    /// `item` holds a finished place for zero time as it leaves, so the machine passes
    /// through `blocked` (ADR-0022 §5).
    fn pass_through(&mut self, item: ItemId, attrs: ItemAttrs, ctx: &mut Context<'_, FlowMessage>) {
        let part = Part {
            item,
            attrs,
            since: ctx.now(),
            route: Route::default(),
        };
        self.finished.push_back(part, &mut self.ledger);
        self.write_leaving_note(ctx);
        self.finished.pop_back(&mut self.ledger);
    }

    /// Answers an `Accept`: with a finished unit, or with `Decline` if there is none for it.
    fn accepted(
        &mut self,
        from: ComponentId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let position = self.outlet.accepted(from, ctx)?;
        let Some(part) = self.give(position, ctx.now()) else {
            return Ok(ctx.send(from, FlowMessage::Decline)?);
        };
        if let Some(splitter) = &mut self.splitter {
            splitter.left(part.item);
        }
        if let Some(pace) = &mut self.pace {
            pace.exit_taken();
        }
        self.outlet.leaving(part.route, position, part.item, ctx);
        ctx.transfer(part.item, from, FlowMessage::Arrive(part.attrs))?;
        Ok(())
    }

    /// What an `Accept` from the target at `position` gets: nothing while down; the
    /// first finished unit, or the first meant for that target when routed; at a
    /// station with a rule, the unit it picked, and nothing if that unit has gone
    /// (ADR-0023 §3, §6).
    fn give(&mut self, position: usize, now: SimTime) -> Option<Part> {
        if self.down || self.outside() || !self.offers() {
            return None;
        }
        if !self.outlet.is_routed() {
            return self.finished.pop_front(&mut self.ledger);
        }
        let at = match self.outlet.answered(position) {
            Some(token) => self.finished.iter().position(|p| p.item.as_u64() == token),
            None => self
                .finished
                .iter()
                .position(|p| self.outlet.meant_for(p.route, position, now)),
        }?;
        self.finished.remove(at, &mut self.ledger)
    }

    /// Where the offers of `from` wait: an Assembly has an inlet for each material.
    fn inlet_for(
        &mut self,
        from: ComponentId,
        message: &FlowMessage,
    ) -> Result<&mut Inlet, ComponentError> {
        if self.assembler.is_none() {
            return Ok(&mut self.inlet);
        }
        let state = self.state().as_str();
        self.assembler
            .as_deref_mut()
            .and_then(|assembler| assembler.inlet_of(from))
            .ok_or_else(|| ComponentError::Unexpected {
                state,
                event: format!("{message:?} from a component that supplies no material"),
            })
    }

    /// Up and in working time, an Assembly leaves nothing it can do: no free place
    /// beside a waiting offer, and no unit that could start (ADR-0054 §3).
    fn check_new_units(&self, assembler: &Assembler) -> Result<(), Violation> {
        assembler.check_offers(self.main_parts())?;
        if self.changing() {
            return Ok(());
        }
        if assembler.claimed() {
            return Err(Violation {
                invariant: "unless down, a new unit starts the moment its changeover ends",
                detail: "claimed, and no changeover".to_owned(),
            });
        }
        // Units in their cycle may stand in the way of a changeover, and so of a unit that
        // came back and goes first.
        let could_start = assembler.ready().is_some_and(|variant| {
            self.waiting.is_empty()
                && (self.ready_for == Some(variant)
                    || (self.cycles.is_empty() && !self.waits_for_the_finished()))
        });
        if could_start && self.taken() < self.capacity {
            return Err(Violation {
                invariant: "unless down, a unit that could start never waits",
                detail: format!("{} places taken, capacity {}", self.taken(), self.capacity),
            });
        }
        Ok(())
    }

    /// How it asks for people, if they do any of its tasks; `message` is about them.
    fn caller(&mut self, message: &FlowMessage) -> Result<&mut Caller, ComponentError> {
        let unexpected = self.unexpected(message);
        self.people.as_deref_mut().ok_or(unexpected)
    }

    fn unexpected(&self, message: &FlowMessage) -> ComponentError {
        ComponentError::Unexpected {
            state: self.state().as_str(),
            event: format!("{message:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(capacity: u64) -> MachineBehaviour {
        let mut m = MachineBehaviour {
            capacity,
            cycle_time: DurationDistribution::constant(SimDuration::ZERO),
            cycle_purpose: "cycle_time",
            cycle_times: BTreeMap::new(),
            cycle_stream: None,
            failures: None,
            stops: None,
            setup_times: SetupTimes::default(),
            setup_stream: None,
            has_setup: false,
            source_near: true,
            downstream: Vec::new(),
            clock_end: ClockEnd::default(),
            inlet: Inlet::default(),
            outlet: Outlet::default(),
            lane: KeptQueue::default(),
            lane_bound: Some(0),
            waiting: KeptQueue::default(),
            cycles: KeptMap::default(),
            fill: None,
            left: BTreeMap::new(),
            started: 0,
            finished: KeptQueue::default(),
            changeover: None,
            ready_for: None,
            down: false,
            worked: 0,
            running: 0,
            worked_at: SimTime::START,
            noted: None,
            bad_transition: None,
            ledger: Ledger::new(),
            inspector: None,
            assembler: None,
            splitter: None,
            line: None,
            pace: None,
            people: None,
            kit: None,
            steps: None,
            follow: None,
            closed: None,
            timers: Timers::Running,
        };
        note(&mut m);
        m
    }

    /// Says the note matches, as after an event.
    fn note(m: &mut MachineBehaviour) {
        m.noted = Some(MachineStateNote {
            state: m.state(),
            units_in_cycle: 0,
            setup_variant: None,
        });
    }

    fn unit(n: u64) -> (ItemId, ItemAttrs) {
        (ItemId::from_raw(n), ItemAttrs::new(VariantId::new(0), 0))
    }

    fn running(m: &mut MachineBehaviour, n: u64) {
        let (item, attrs) = unit(n);
        let timer = Timer::Paused {
            remaining: SimDuration::ZERO,
        };
        m.cycles.insert(item, (attrs, timer, n), &mut m.ledger);
    }

    fn done(n: u64) -> Part {
        let (item, attrs) = unit(n);
        Part {
            item,
            attrs,
            since: SimTime::START,
            route: crate::route::Route::default(),
        }
    }

    fn violated(m: &MachineBehaviour) -> &'static str {
        m.check_invariants().unwrap_err().invariant
    }

    #[test]
    fn its_invariants_catch_what_they_say() {
        assert!(machine(1).check_invariants().is_ok());

        let mut m = machine(1);
        m.finished.push_back(done(0), &mut m.ledger);
        m.finished.push_back(done(1), &mut m.ledger);
        note(&mut m);
        assert_eq!(
            violated(&m),
            "units in cycle + waiting to start + finished + reserved places <= capacity"
        );

        let mut m = machine(1);
        m.bad_transition = Some((MachineState::Busy, MachineState::Idle));
        assert_eq!(
            violated(&m),
            "a machine changes state only along the allowed transitions"
        );

        let mut m = machine(1);
        running(&mut m, 0);
        assert_eq!(
            violated(&m),
            "the noted state is what the machine holds implies"
        );

        let mut m = machine(2);
        running(&mut m, 0);
        m.changeover = Some(Changeover {
            to: VariantId::new(1),
            timer: Timer::Paused {
                remaining: SimDuration::ZERO,
            },
        });
        note(&mut m);
        assert_eq!(
            violated(&m),
            "no changeover runs while a unit is in its cycle"
        );

        let mut m = machine(1);
        m.inlet.offered(ComponentId::from_index(0));
        assert_eq!(
            violated(&m),
            "unless down, a free place and a waiting offer never coexist"
        );
        // A down machine queues offers without accepting.
        m.down = true;
        note(&mut m);
        assert!(m.check_invariants().is_ok());

        let mut m = machine(1);
        m.finished.push_back(done(0), &mut m.ledger);
        m.outlet = Outlet::with_unoffered_target();
        note(&mut m);
        assert_eq!(
            violated(&m),
            "unless down, a finished unit and no outstanding offer never coexist"
        );

        let mut m = machine(1);
        m.waiting.push_back(unit(0), &mut m.ledger);
        note(&mut m);
        assert_eq!(
            violated(&m),
            "unless down, a unit waits to start only behind a cycle or a changeover"
        );

        let mut m = machine(1);
        m.lane.push_back(unit(0), &mut m.ledger);
        assert_eq!(violated(&m), "lane <= C");

        let mut m = machine(1);
        m.lane_bound = Some(3);
        m.lane.push_back(unit(0), &mut m.ledger);
        assert_eq!(
            violated(&m),
            "unless down, a free place and a non-empty lane never coexist"
        );
        // A down machine takes returns and moves nothing.
        m.down = true;
        note(&mut m);
        assert!(m.check_invariants().is_ok());
        // So does an off one (ADR-0037 §5).
        let mut m = machine(1);
        m.lane_bound = Some(3);
        m.lane.push_back(unit(0), &mut m.ledger);
        m.closed = Some(Closed::at(0, 0));
        note(&mut m);
        assert!(m.check_invariants().is_ok());
    }

    /// The work timers are walked only on a change: going down or off, or coming back,
    /// however many units are in their cycle. At capacity 1,000 a walk on every event
    /// would cost a thousand timer operations each time.
    #[test]
    fn work_timers_change_only_with_the_state() {
        let mut m = machine(1_000);
        for n in 0..1_000 {
            running(&mut m, n);
        }
        assert_eq!(m.timers_change(), None);
        m.down = true;
        assert_eq!(m.timers_change(), Some(Timers::Paused));
        m.timers = Timers::Paused;
        assert_eq!(m.timers_change(), None);
        // Down and off: still paused, no walk.
        m.closed = Some(Closed::at(1_000, 0));
        assert_eq!(m.timers_change(), None);
        m.down = false;
        assert_eq!(m.timers_change(), None);
        m.closed = None;
        assert_eq!(m.timers_change(), Some(Timers::Running));
        m.timers = Timers::Running;
        assert_eq!(m.timers_change(), None);
    }

    /// ADR-0037 §7, each invariant of a station on a calendar.
    #[test]
    fn its_calendar_invariants_catch_what_they_say() {
        let mut m = machine(1);
        m.closed = Some(Closed::at(0, 0));
        note(&mut m);
        assert_eq!(m.state(), MachineState::Off);
        assert!(m.check_invariants().is_ok());

        let mut m = machine(2);
        m.closed = Some(Closed::at(0, 0));
        m.started = 1;
        note(&mut m);
        assert_eq!(violated(&m), "outside working time, no unit starts");

        let mut m = machine(1);
        m.finished.push_back(done(0), &mut m.ledger);
        m.outlet = Outlet::with_offered_target();
        m.closed = Some(Closed::at(0, 0));
        note(&mut m);
        assert_eq!(
            violated(&m),
            "outside working time, no offer of its own stands"
        );

        // A part landed with no place promised before working time ended.
        let mut m = machine(2);
        m.closed = Some(Closed {
            started: 0,
            promised: 0,
            landed: 1,
            stopped: false,
        });
        m.waiting.push_back(unit(0), &mut m.ledger);
        note(&mut m);
        assert_eq!(
            violated(&m),
            "outside working time, no Accept is sent and a part lands only on a place promised before"
        );
        // One promised before may land.
        m.closed = Some(Closed {
            started: 0,
            promised: 1,
            landed: 1,
            stopped: false,
        });
        assert!(m.check_invariants().is_ok());

        let mut m = machine(1);
        let (item, attrs) = unit(0);
        let timer = Timer::Running {
            event: taktsim_core::EventId::from_raw(1),
            ends: SimTime::START,
        };
        m.cycles.insert(item, (attrs, timer, 0), &mut m.ledger);
        m.closed = Some(Closed::at(1, 0));
        m.started = 1;
        note(&mut m);
        assert_eq!(m.state(), MachineState::Off);
        assert_eq!(
            violated(&m),
            "while off or stopped, no cycle or changeover timer runs"
        );
    }

    #[test]
    fn a_change_of_state_the_table_does_not_allow_is_caught_from_the_notes() {
        // Busy to blocked is in the table: no violation.
        let mut m = machine(1);
        running(&mut m, 0);
        assert_eq!(m.next_note().map(|n| n.state), Some(MachineState::Busy));
        let (item, (attrs, _, _)) = m.cycles.pop_first(&mut m.ledger).unwrap();
        let part = Part {
            item,
            attrs,
            since: SimTime::START,
            route: crate::route::Route::default(),
        };
        m.finished.push_back(part, &mut m.ledger);
        assert_eq!(m.next_note().map(|n| n.state), Some(MachineState::Blocked));
        assert_eq!(m.next_note(), None);
        assert!(m.bad_transition.is_none());
        // Busy straight to idle skips blocked: the note records it and the
        // invariant reports the first such change.
        let mut m = machine(1);
        running(&mut m, 0);
        m.next_note();
        m.cycles.pop_first(&mut m.ledger);
        assert_eq!(m.next_note().map(|n| n.state), Some(MachineState::Idle));
        assert_eq!(
            m.bad_transition,
            Some((MachineState::Busy, MachineState::Idle))
        );
        assert_eq!(
            violated(&m),
            "a machine changes state only along the allowed transitions"
        );
    }

    #[test]
    fn the_state_is_what_it_holds_implies_the_first_line_wins() {
        let mut m = machine(4);
        assert_eq!(m.state(), MachineState::Idle);
        m.source_near = false;
        assert_eq!(m.state(), MachineState::Starved);
        m.finished.push_back(done(0), &mut m.ledger);
        assert_eq!(m.state(), MachineState::Blocked);
        running(&mut m, 1);
        assert_eq!(m.state(), MachineState::Busy);
        m.changeover = Some(Changeover {
            to: VariantId::new(1),
            timer: Timer::Paused {
                remaining: SimDuration::ZERO,
            },
        });
        assert_eq!(m.state(), MachineState::Setup);
        m.down = true;
        assert_eq!(m.state(), MachineState::Down);
    }
}
