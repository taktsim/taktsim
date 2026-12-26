//! Split: a station that takes one unit apart into many (spec §4, ADR-0055). Its work is
//! a Machine's; what it adds is here: what a unit gives, and the pieces of a unit, which
//! hold its work place until the last one has left.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_core::random::Stream;
use taktsim_core::{Component, ComponentError, Context, ItemId, Violation};
use taktsim_model::{
    ComponentParams, ComponentRef, Decode, Decoder, Document, Encode, Fields, Json, LoadErrorKind,
    Location, Node, Record, Schemas, Segment, Value,
};
use taktsim_units::{Count, Ratio};

use crate::flow::{Flow, FlowShared, IdealTime, StationFacts};
use crate::machine::Machine;
use crate::message::{FlowMessage, ItemAttrs, MaterialId, VariantId};
use crate::params::{ByVariant, MAX_UNITS, MaterialRef, VariantKey};
use crate::quality::{Quality, SHARE_TOLERANCE};
use crate::route::split_target;
use crate::run::{BuildError, ComponentType, Creation, MakesAt, TimeRoles, WaitRoles, Wiring};
use crate::state::MachineState;

const LINES: &str = "[{material: board, qty: 8 parts}, {material: frame, qty: 2 parts}]";
const MIX: &str = "[{qty: 8 parts, share: 95%}, {qty: 7 parts, share: 5%}]";

/// The one material a Split takes.
#[derive(Debug, Clone)]
struct Takes(ComponentRef);

impl Decode for Takes {
    const EXPECTED: &'static str = MaterialRef::EXPECTED;
    const EXAMPLE: &'static str = "panel";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        MaterialRef::decode(node, cx).map(|material| Self(material.0))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<ComponentRef>().with(
            "description",
            &"The one material it takes, an id of `materials` or `products`: every edge to it \
              brings this and nothing else.",
        )
    }
}

/// A material a unit gives.
#[derive(Debug, Clone)]
struct Given(ComponentRef);

impl Decode for Given {
    const EXPECTED: &'static str = MaterialRef::EXPECTED;
    const EXAMPLE: &'static str = "board";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        MaterialRef::decode(node, cx).map(|material| Self(material.0))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<ComponentRef>().with(
            "description",
            &"What the pieces are: an id of `materials` or `products`, not the one it takes.",
        )
    }
}

/// How many pieces: 0 to 65,535. Where 0 is allowed is checked over the whole line.
#[derive(Debug, Clone, Copy)]
struct Pieces(Count);

impl Decode for Pieces {
    const EXPECTED: &'static str = "a count from 0 to 65535 parts, such as `8 parts`";
    const EXAMPLE: &'static str = "8 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = Count::decode(node, cx)?;
        if count.get() > MAX_UNITS {
            cx.not_allowed(
                node,
                count.to_string(),
                "at most 65535 parts: one unit gives all of them at one instant",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(count))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<Count>()
            .with("description", &"How many pieces, from 0 to 65535 parts.")
    }
}

impl Encode for Pieces {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

/// The key `qty_by_variant` of a line of `gives`.
#[derive(Debug, Clone)]
struct PiecesByVariant;

impl VariantKey for PiecesByVariant {
    type Written = Pieces;
    type Value = Count;
    const EXPECTED: &'static str = "a mapping from variant to count, such as `{wide: 1 parts}`";
    const EXAMPLE: &'static str = "{wide: 1 parts}";
    const DESCRIPTION: &'static str = "How many a unit of a variant gives, instead of `qty`. Each \
                                       is a variant some Source declares.";

    fn value(written: Pieces) -> Count {
        written.0
    }
}

/// One entry of `qty_mix`.
#[derive(Debug, Clone, Copy)]
struct QuantityShare {
    qty: Pieces,
    share: Ratio,
}

impl Record for QuantityShare {
    const EXPECTED: &'static str = "a count and its share, such as `{qty: 8 parts, share: 95%}`";
    const EXAMPLE: &'static str = "{qty: 8 parts, share: 95%}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let qty = fields.required("qty");
        let share = fields.required("share");
        Some(Self {
            qty: qty?,
            share: share?,
        })
    }
}

impl Encode for QuantityShare {
    fn encode(&self) -> Json {
        Json::object([])
            .with("qty", &self.qty)
            .with("share", &self.share)
    }
}

/// `qty_mix`: at least two entries, each count once, shares above 0 % that sum to
/// 100 %, sorted by count (ADR-0055 §2).
#[derive(Debug, Clone)]
struct QuantityMix(Vec<QuantityShare>);

impl Decode for QuantityMix {
    const EXPECTED: &'static str = "a list of counts with shares, such as `[{qty: 8 parts, share: 95%}, {qty: 7 parts, share: 5%}]`";
    const EXAMPLE: &'static str = MIX;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.len() < 2 {
            let kind = LoadErrorKind::TooFew {
                what: "a qty_mix",
                min: 2,
                found: items.len(),
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let mut entries = Vec::<QuantityShare>::decode(node, cx)?;
        let mut ok = true;
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        for (i, (entry, item)) in entries.iter().zip(items).enumerate() {
            let qty = entry.qty.0;
            if !seen.insert(qty.get()) {
                // At the list, whose other entry says it too.
                let found = format!("{qty} twice");
                cx.not_allowed(node, found, "each count once", Self::EXAMPLE);
                ok = false;
            }
            if entry.share.as_percent() <= 0.0 {
                cx.within(Segment::Index(i), |cx| {
                    let example = format!("{{qty: {qty}, share: 5%}}");
                    let allowed = "a share above 0%; leave out a count that never occurs";
                    cx.not_allowed(item, entry.share.to_string(), allowed, &example);
                });
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        let total: f64 = entries.iter().map(|e| e.share.as_percent()).sum();
        if (total - 100.0).abs() > SHARE_TOLERANCE {
            cx.not_allowed(
                node,
                format!("shares summing to {total}%"),
                "shares summing to 100%",
                Self::EXAMPLE,
            );
            return None;
        }
        entries.sort_by_key(|e| e.qty.0.get());
        Some(Self(entries))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<QuantityShare>()),
            ("minItems", Json::from(2)),
            (
                "description",
                Json::from(
                    "The share of each count, instead of `qty`, each above 0 %, summing to 100 %: \
                     a yield drawn for each unit.",
                ),
            ),
        ])
    }
}

impl Encode for QuantityMix {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

/// How many pieces of a line one unit gives.
#[derive(Debug, Clone)]
enum Amount {
    /// The same for every unit of a variant.
    Stated {
        qty: Pieces,
        by_variant: Option<ByVariant<PiecesByVariant>>,
    },
    /// Drawn for each unit.
    Mix(QuantityMix),
}

impl Amount {
    /// The most a unit of `variant` gives.
    fn most(&self, variant: Option<&str>) -> u64 {
        match self {
            Self::Stated { qty, by_variant } => variant
                .and_then(|v| by_variant.as_ref()?.of(v))
                .unwrap_or(&qty.0)
                .get(),
            // Sorted by count.
            Self::Mix(mix) => mix.0.last().map_or(0, |entry| entry.qty.0.get()),
        }
    }

    /// The variants with their own count.
    fn variants(&self) -> impl Iterator<Item = &ComponentRef> {
        let by_variant = match self {
            Self::Stated { by_variant, .. } => by_variant.as_ref(),
            Self::Mix(_) => None,
        };
        by_variant.into_iter().flat_map(ByVariant::names)
    }
}

/// One line of `gives`.
#[derive(Debug, Clone)]
pub(crate) struct GivenLine {
    material: ComponentRef,
    amount: Amount,
}

impl GivenLine {
    /// Whether a unit of any of `variants` can give some.
    pub(crate) fn gives_any(&self, variants: &BTreeSet<&str>) -> bool {
        variants.iter().any(|v| self.amount.most(Some(v)) > 0)
    }

    pub(crate) const fn material(&self) -> &ComponentRef {
        &self.material
    }
}

impl Encode for GivenLine {
    fn encode(&self) -> Json {
        let line = Json::object([]).with("material", &self.material);
        match &self.amount {
            Amount::Stated { qty, by_variant } => line
                .with("qty", qty)
                .with_optional("qty_by_variant", by_variant.as_ref()),
            Amount::Mix(mix) => line.with("qty_mix", mix),
        }
    }
}

impl Record for GivenLine {
    const EXPECTED: &'static str =
        "a line of what a unit gives: a mapping with `material`, and `qty` or `qty_mix`";
    const EXAMPLE: &'static str = "{material: board, qty: 8 parts}";
    const SCHEMA_NAME: Option<&'static str> = Some("GivenLine");
    const DESCRIPTION: Option<&'static str> =
        Some("A material, and how many pieces of it one unit gives.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let material = fields.required::<Given>("material");
        let qty = fields.optional::<Pieces>("qty");
        let by_variant = fields.optional::<ByVariant<PiecesByVariant>>("qty_by_variant");
        let mix = fields.optional::<QuantityMix>("qty_mix");
        fields.needs("qty_by_variant", &["qty"]);
        let (qty, by_variant, mix) = (qty?, by_variant?, mix?);
        let stated = ["qty", "qty_by_variant"]
            .into_iter()
            .find(|key| fields.entry(key).is_some());
        let amount = match (qty, mix) {
            (_, Some(mix)) => {
                if let Some((key, node)) = stated.zip(fields.node()) {
                    // Reported at the line, which the example is: no value of `qty_mix`
                    // alone would be valid.
                    fields.decoder().not_allowed(
                        node,
                        format!("`qty_mix` together with `{key}`"),
                        "one of them: a count, with `qty_by_variant` where variants differ, or \
                         the share of each count",
                        "{material: board, qty_mix: [{qty: 8 parts, share: 95%}, {qty: 7 parts, share: 5%}]}",
                    );
                    return None;
                }
                Amount::Mix(mix)
            }
            (Some(qty), None) => Amount::Stated { qty, by_variant },
            (None, None) => {
                if let Some(node) = fields.node() {
                    let kind = LoadErrorKind::MissingField {
                        field: "qty",
                        expected: "a count, or `qty_mix` with the share of each count",
                        example: "8 parts",
                    };
                    fields
                        .decoder()
                        .within(Segment::Key("qty".to_owned()), |cx| {
                            cx.error(node.start(), kind);
                        });
                }
                return None;
            }
        };
        if amount.most(None) == 0
            && amount.variants().all(|v| amount.most(Some(v.id())) == 0)
            && let Some(entry) = fields.entry("qty")
        {
            fields
                .decoder()
                .within(Segment::Key("qty".to_owned()), |cx| {
                    cx.not_allowed(
                        entry.value(),
                        "0 parts for every variant",
                        "at least 1 part, for some variant if not for all; leave out a material \
                         that no unit gives",
                        "1 parts",
                    );
                });
            return None;
        }
        Some(Self {
            material: material?.0,
            amount,
        })
    }
}

/// `gives`: at least one line, each material once, and a sum that fits.
#[derive(Debug, Clone)]
struct Gives(Vec<GivenLine>);

impl Decode for Gives {
    const EXPECTED: &'static str = "a list of what one unit gives, such as `[{material: board, qty: 8 parts}, {material: frame, qty: 2 parts}]`";
    const EXAMPLE: &'static str = LINES;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let lines = Vec::<GivenLine>::decode(node, cx)?;
        if lines.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "`gives`",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let once = check_each_once(&lines, cx);
        let fits = check_total(&lines, node.start(), cx);
        (once && fits).then_some(Self(lines))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<GivenLine>()),
            ("minItems", Json::from(1)),
            (
                "description",
                Json::from(
                    "What one unit becomes, each material once, at most 65535 parts in all. It may \
                     be left out where `takes` is a product: then a unit gives back its parts \
                     list.",
                ),
            ),
        ])
    }
}

fn check_each_once(lines: &[GivenLine], cx: &mut Decoder) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut ok = true;
    for (i, line) in lines.iter().enumerate() {
        if !seen.insert(line.material.id()) {
            ok = false;
            cx.within(Segment::Index(i), |cx| {
                cx.within(Segment::Key("material".to_owned()), |cx| {
                    let kind = LoadErrorKind::Repeated {
                        id: line.material.id().to_owned(),
                    };
                    cx.error(line.material.place().location(), kind);
                });
            });
        }
    }
    ok
}

fn check_total(lines: &[GivenLine], at: Location, cx: &mut Decoder) -> bool {
    let named = lines.iter().flat_map(|line| line.amount.variants());
    let variants: BTreeSet<Option<&str>> = std::iter::once(None)
        .chain(named.map(|variant| Some(variant.id())))
        .collect();
    for variant in variants {
        let total = lines
            .iter()
            .map(|line| line.amount.most(variant))
            .fold(0, u64::saturating_add);
        if total > MAX_UNITS {
            let of = variant.map_or_else(String::new, |v| format!(" of variant `{v}`"));
            let kind = LoadErrorKind::NotAllowed {
                found: format!("up to {total} parts from one unit{of}"),
                allowed: "at most 65535 parts from one unit: it gives all of them at one instant"
                    .to_owned(),
                example: LINES.to_owned(),
            };
            cx.error(at, kind);
            return false;
        }
    }
    true
}

impl Encode for Gives {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

/// `type: Split`: `takes`, the one material it takes; `gives`, what one unit of it
/// becomes, left out where that is the parts list of the product it takes; and the keys
/// of a [`Machine`]. At the end of its cycle a unit is consumed and its pieces leave,
/// each on its own; the unit's work place is free when the last piece has left.
///
/// ```
/// use taktsim_components::{RunOptions, Split};
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     r#"
/// format: "1.0"
/// model: {name: boards, seed: 1}
/// experiment: {type: terminating, horizon: 1h}
/// materials:
///   - {id: panel, unit: parts}
///   - {id: board, unit: parts}
/// components:
///   - {id: panels, type: Source, material: panel}
///   - {id: cut, type: Split, takes: panel, gives: [{material: board, qty: 8 parts}], cycle_time: 7min}
///   - {id: sink, type: Sink}
/// flow:
///   - [panels, cut, sink]
/// "#,
///     Format::Yaml,
/// )?;
/// let report = registry
///     .prepare(&model, RunOptions::new())?
///     .run(&mut taktsim_core::NoTrace)?;
/// // A panel every 7 minutes, eight of them in the hour.
/// assert_eq!(report.items.consumed.get(), 8);
/// assert_eq!(report.items.delivered.get(), 8 * 8);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Split {
    takes: ComponentRef,
    gives: Option<Gives>,
    machine: Machine,
}

impl Split {
    /// The material it takes, as written.
    pub(crate) const fn takes(&self) -> &ComponentRef {
        &self.takes
    }

    /// The lines of `gives`, if it is written.
    pub(crate) fn gives(&self) -> Option<&[GivenLine]> {
        self.gives.as_ref().map(|gives| gives.0.as_slice())
    }

    /// The variants its lines name.
    pub(crate) fn variants_named(&self) -> impl Iterator<Item = &ComponentRef> {
        let lines = self.gives().unwrap_or_default();
        lines.iter().flat_map(|line| line.amount.variants())
    }

    /// The keys it shares with a Machine.
    pub(crate) const fn machine(&self) -> &Machine {
        &self.machine
    }

    /// The ids of what one unit gives, in order: of `gives`, or of the parts list of the
    /// product it takes.
    pub(crate) fn given<'a>(&'a self, document: &'a Document) -> Vec<&'a str> {
        self.gives().map_or_else(
            || {
                let product = document
                    .products()
                    .iter()
                    .find(|p| p.id() == self.takes.id());
                let bom = product.map(taktsim_model::Product::bom).unwrap_or_default();
                bom.iter().map(|line| line.material().id()).collect()
            },
            |lines| lines.iter().map(|line| line.material.id()).collect(),
        )
    }

    /// What a unit gives, with ids for names: `None` if a name is unknown, which the
    /// check at load refuses.
    pub(crate) fn plan(
        &self,
        document: &Document,
        variants: &[String],
        material: impl Fn(&str) -> Option<MaterialId>,
    ) -> Option<SplitPlan> {
        let named = |id: &str| Some((material(id)?, id.to_owned()));
        let lines = if let Some(lines) = self.gives() {
            let line = |line: &GivenLine| {
                let amount = match &line.amount {
                    Amount::Stated { .. } => PlanAmount::Stated(
                        variants
                            .iter()
                            .map(|variant| line.amount.most(Some(variant)))
                            .collect(),
                    ),
                    Amount::Mix(mix) => {
                        let mut total = 0.0;
                        let shares = mix.0.iter().map(|entry| {
                            total += entry.share.as_fraction();
                            total
                        });
                        let cumulative = shares.collect();
                        let quantities = mix.0.iter().map(|entry| entry.qty.0.get()).collect();
                        PlanAmount::Mix {
                            quantities,
                            cumulative,
                        }
                    }
                };
                Some((named(line.material.id())?, amount))
            };
            lines.iter().map(line).collect::<Option<Vec<_>>>()?
        } else {
            let mut products = document.products().iter();
            let product = products.find(|p| p.id() == self.takes.id())?;
            let line = |line: &taktsim_model::BomLine| {
                let of = |variant: &String| line.qty_of(variant).get();
                let amount = PlanAmount::Stated(variants.iter().map(of).collect());
                Some((named(line.material().id())?, amount))
            };
            product.bom().iter().map(line).collect::<Option<Vec<_>>>()?
        };
        Some(SplitPlan {
            takes: material(self.takes.id())?,
            lines: lines
                .into_iter()
                .map(|((material, name), amount)| PlanLine {
                    material,
                    name,
                    amount,
                })
                .collect(),
        })
    }
}

impl Encode for Split {
    fn encode(&self) -> Json {
        self.machine
            .encode()
            .with("takes", &self.takes)
            .with_optional("gives", self.gives.as_ref())
    }
}

impl ComponentParams for Split {
    const TYPE: &'static str = "Split";
    const EXAMPLE: &'static str = "{id: cut, type: Split, takes: panel, gives: [{material: board, qty: 8 parts}], cycle_time: 30s}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let takes = fields.required::<Takes>("takes");
        let gives = fields.optional::<Gives>("gives");
        let machine = Machine::read(
            fields,
            (
                "{id: cut, type: Split, takes: panel, gives: [{material: board, qty: 8 parts}], \
                 cycle_time: 30s, mtbf: {dist: exponential, mean: 6h}, mttr: 12min}",
                "{id: cut, type: Split, takes: panel, gives: [{material: board, qty: 8 parts}], \
                 cycle_time: 30s, stops: [{stop: breakdown, every: {calendar_time: {dist: \
                 exponential, mean: 6h}}, duration: 12min}]}",
            ),
        );
        Some(Self {
            takes: takes?.0,
            gives: gives?,
            machine: machine?,
        })
    }

    fn references(&self) -> Vec<&ComponentRef> {
        self.machine.others_named().collect()
    }
}

impl ComponentType<Flow> for Split {
    const STATION: bool = true;
    const STATES: &'static [&'static str] = &MachineState::NAMES;
    const FOLLOWS_CALENDAR: bool = true;
    const SUMMARY: &'static [&'static str] = &[
        "takes",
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
    const TIME_ROLES: TimeRoles = <Machine as ComponentType<Flow>>::TIME_ROLES;
    const WAIT_ROLES: WaitRoles = <Machine as ComponentType<Flow>>::WAIT_ROLES;
    /// A piece takes over the release time of its unit (ADR-0055 §2).
    const CREATION: Creation = Creation::InSystem;
    /// Its cycle takes the unit apart, so the pieces are there as it ends (ADR-0055 §2).
    const MAKES_AT: MakesAt = MakesAt::CycleEnd;

    fn places(&self) -> u32 {
        self.machine.places()
    }

    fn draws_random(&self) -> bool {
        let Self {
            takes: _,
            gives: _,
            machine,
        } = self;
        machine.draws_random()
            || self
                .gives()
                .unwrap_or_default()
                .iter()
                .any(|line| matches!(line.amount, Amount::Mix(_)))
    }

    fn ideal_time(&self) -> Option<IdealTime> {
        self.machine.ideal_time()
    }

    fn facts(&self) -> StationFacts {
        self.machine.facts()
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let mut behaviour = self.machine.behaviour(wiring)?;
        let plan =
            wiring
                .shared()
                .split_plan(wiring.id())
                .ok_or_else(|| BuildError::UnknownProduct {
                    path: wiring.path().clone(),
                    name: self.takes.id().to_owned(),
                })?;
        behaviour.splitter = Some(Box::new(Splitter::new(plan)));
        Ok(Box::new(behaviour))
    }
}

/// What a Split gives for one unit, with ids for names.
#[derive(Debug, Clone)]
pub(crate) struct SplitPlan {
    pub(crate) takes: MaterialId,
    pub(crate) lines: Vec<PlanLine>,
}

/// One line of what a unit gives.
#[derive(Debug, Clone)]
pub(crate) struct PlanLine {
    pub(crate) material: MaterialId,
    name: String,
    pub(crate) amount: PlanAmount,
}

/// How many pieces of a line.
#[derive(Debug, Clone)]
pub(crate) enum PlanAmount {
    /// By variant, in the order of their ids.
    Stated(Vec<u64>),
    /// The counts, rising, and the cumulative fraction of each.
    Mix {
        quantities: Vec<u64>,
        cumulative: Vec<f64>,
    },
}

impl PlanAmount {
    /// Whether a unit of `variant` can give `count`.
    pub(crate) fn allows(&self, variant: VariantId, count: u64) -> bool {
        match self {
            Self::Stated(quantities) => {
                quantities.get(usize::from(variant.get())).copied() == Some(count)
            }
            Self::Mix { quantities, .. } => quantities.contains(&count),
        }
    }
}

/// A Split at run time, beside what it shares with a Machine.
pub(crate) struct Splitter {
    plan: SplitPlan,
    /// Taken with a `qty_mix`.
    yields: Option<Stream>,
    /// Units taken apart whose pieces have not all left, by the first piece, with how
    /// many are still here. The pieces of a unit are numbered in a row.
    units: BTreeMap<ItemId, u64>,
}

impl Splitter {
    fn new(plan: &SplitPlan) -> Self {
        Self {
            plan: plan.clone(),
            yields: None,
            units: BTreeMap::new(),
        }
    }

    /// Takes its stream, if it draws, and names what it gives.
    pub(crate) fn start(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let mut lines = self.plan.lines.iter();
        if lines.any(|line| matches!(line.amount, PlanAmount::Mix { .. })) {
            self.yields = Some(ctx.stream("yield")?);
        }
        for line in &self.plan.lines {
            ctx.note(&FlowMessage::MaterialName {
                id: line.material,
                name: line.name.clone(),
            });
        }
        Ok(())
    }

    /// Whether a unit of `variant` may give no piece, and so be gone as its cycle ends.
    pub(crate) fn may_give_none(&self, variant: VariantId) -> bool {
        let mut lines = self.plan.lines.iter();
        lines.all(|line| line.amount.allows(variant, 0))
    }

    /// Takes `unit` apart: its pieces in the order of the list. In the trace, for each
    /// line that gives any, the new items and a note, then the unit (ADR-0055 §5).
    pub(crate) fn take_apart(
        &mut self,
        unit: ItemId,
        attrs: ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<Vec<(ItemId, ItemAttrs)>, ComponentError> {
        let mut pieces: Vec<(ItemId, ItemAttrs)> = Vec::new();
        for line in &self.plan.lines {
            let count = match (&line.amount, &mut self.yields) {
                (PlanAmount::Stated(quantities), _) => {
                    quantities.get(usize::from(attrs.variant.get()))
                }
                (
                    PlanAmount::Mix {
                        quantities,
                        cumulative,
                    },
                    Some(stream),
                ) => quantities.get(split_target(cumulative, stream.next_open01())),
                (PlanAmount::Mix { .. }, None) => None,
            };
            let count = count.copied().ok_or_else(|| ComponentError::Unexpected {
                state: "a split without a count for this unit",
                event: format!("{attrs:?}"),
            })?;
            let mut of_line = attrs;
            of_line.quality = Quality::UNCHECKED;
            of_line.material = Some(line.material);
            let from = pieces.len();
            for _ in 0..count {
                pieces.push((ctx.create_item(), of_line));
            }
            if let Some((first, _)) = pieces.get(from) {
                ctx.note(&FlowMessage::Pieces {
                    first: *first,
                    // At most 65,535 pieces of a unit.
                    count: u32::try_from(count).unwrap_or(u32::MAX),
                    from: unit,
                    material: line.material,
                });
            }
        }
        if let Some((first, _)) = pieces.first() {
            self.units.insert(*first, pieces.len() as u64);
        }
        Ok(pieces)
    }

    /// `piece` has left.
    pub(crate) fn left(&mut self, piece: ItemId) {
        let Some((first, left)) = self.units.range_mut(..=piece).next_back() else {
            return;
        };
        *left = left.saturating_sub(1);
        if *left == 0 {
            let first = *first;
            self.units.remove(&first);
        }
    }

    /// The units whose pieces have not all left.
    pub(crate) fn units(&self) -> usize {
        self.units.len()
    }

    /// The pieces counted by unit are the pieces here.
    pub(crate) fn check_pieces(&self, here: usize) -> Result<(), Violation> {
        let counted: u64 = self.units.values().sum();
        if counted == here as u64 {
            return Ok(());
        }
        Err(Violation {
            invariant: "a unit taken apart keeps its place until its last piece has left",
            detail: format!("{here} pieces here, {counted} counted by unit"),
        })
    }
}
