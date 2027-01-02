//! Inspection: a station whose every inspection ends in an outcome, pass, rework or
//! scrap (spec §4, ADR-0035). Its behaviour is a Machine's, with the outcome step at
//! the end of each inspection.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_core::random::Stream;
use taktsim_core::{Component, ComponentError, ComponentId, Context, ItemId, Violation};
use taktsim_model::{
    ComponentParams, ComponentRef, Decode, Decoder, Distribution, Encode, Fields, Json, Node,
    Record, Schemas, Segment, Value,
};
use taktsim_units::{Count, Ratio, SimDuration};

use crate::by_hand::ByHand;
use crate::flow::{
    Flow, FlowShared, IdealTime, MeanTimes, SetupMeans, StationFacts, StatusFact, variant_id,
};
use crate::kit::KitKeys;
use crate::machine::{MachineBehaviour, Station, constant, mean_of, means_of};
use crate::message::{FlowMessage, InspectionDecision, ItemAttrs, VariantId};
use crate::params::{
    ByVariant, IdealDuration, IdealInspectionTimes, Ideals, InspectionTime, Mtbf, Mttr, Units,
    VariantKey, draws,
};
use crate::people::By;
use crate::quality::{Outcome, OutcomeBounds, QualityState, SHARE_TOLERANCE};
use crate::run::{BuildError, ComponentType, Creation, TimeRoles, WaitRoles, Wiring};
use crate::state::MachineState;
use crate::stops::{self, StopKinds};

/// The example of a whole entry, for an error at the entry.
const EXAMPLE: &str = "{id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}";

/// A scrap or rework rate: a percentage from 0 % to 100 %.
#[derive(Debug, Clone, Copy)]
struct Chance(Ratio);

impl Decode for Chance {
    const EXPECTED: &'static str = "a percentage from 0% to 100%, such as `2%`";
    const EXAMPLE: &'static str = "2%";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let share = Ratio::decode(node, cx)?;
        if share.as_percent() > 100.0 {
            cx.not_allowed(
                node,
                share.to_string(),
                "a percentage from 0% to 100%",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(share))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Ratio>().with(
            "description",
            &"The chance that an inspection ends so, from 0% to 100%, written with its unit.",
        )
    }
}

/// The key `inspection_time_by_variant` (ADR-0053 §4).
#[derive(Debug, Clone)]
struct InspectionTimes;

impl VariantKey for InspectionTimes {
    type Written = InspectionTime;
    type Value = Distribution;
    const EXPECTED: &'static str =
        "a mapping from variant to duration or distribution, such as `{premium: 60s}`";
    const EXAMPLE: &'static str = "{premium: 60s}";
    const DESCRIPTION: &'static str = "The time one inspection of a variant takes, instead of \
        `inspection_time`, from the same stream. Each is a variant some Source declares, and \
        not a constant 0s.";

    fn value(written: InspectionTime) -> Distribution {
        written.0
    }
}

/// The key `scrap_rate_by_variant` (ADR-0053 §4).
#[derive(Debug, Clone)]
struct ScrapRates;

impl VariantKey for ScrapRates {
    type Written = Chance;
    type Value = Ratio;
    const EXPECTED: &'static str =
        "a mapping from variant to a percentage, such as `{premium: 4%}`";
    const EXAMPLE: &'static str = "{premium: 4%}";
    const DESCRIPTION: &'static str = "The scrap rate of a variant, instead of `scrap_rate`, \
        which must be written too: a variant not listed takes it. Each is a variant some Source \
        declares. With the variant's rework rate at most 100% together.";

    fn value(written: Chance) -> Ratio {
        written.0
    }
}

/// The key `rework_rate_by_variant` (ADR-0053 §4).
#[derive(Debug, Clone)]
struct ReworkRates;

impl VariantKey for ReworkRates {
    type Written = Chance;
    type Value = Ratio;
    const EXPECTED: &'static str =
        "a mapping from variant to a percentage, such as `{premium: 8%}`";
    const EXAMPLE: &'static str = "{premium: 8%}";
    const DESCRIPTION: &'static str = "The rework rate of a variant, instead of `rework_rate`, \
        which must be written too: a variant not listed takes it. Each is a variant some Source \
        declares. With the variant's scrap rate at most 100% together.";

    fn value(written: Chance) -> Ratio {
        written.0
    }
}

/// `max_reworks`: 1 to 65,535.
#[derive(Debug, Clone, Copy)]
struct MaxReworks(u16);

impl Decode for MaxReworks {
    const EXPECTED: &'static str = "a whole number from 1 to 65535, such as `2`";
    const EXAMPLE: &'static str = "2";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let number = u32::decode(node, cx)?;
        match u16::try_from(number) {
            Ok(most) if most >= 1 => Some(Self(most)),
            Ok(_) | Err(_) => {
                cx.not_allowed(
                    node,
                    number.to_string(),
                    "from 1 to 65535: the most times a part may be sent to rework in its life",
                    Self::EXAMPLE,
                );
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("integer")),
            ("minimum", Json::from(1)),
            ("maximum", Json::from(65_535)),
            (
                "description",
                Json::from(
                    "The most times a part may be sent to rework in its life, by any \
                     Inspection: a part sent that often that fails again is scrapped. Absent: \
                     no limit.",
                ),
            ),
        ])
    }
}

impl Encode for MaxReworks {
    fn encode(&self) -> Json {
        Json::from(u32::from(self.0))
    }
}

/// `retest`: the rates for a part whose last inspection sent it to rework; both keys
/// required.
#[derive(Debug, Clone, Copy)]
struct Retest {
    scrap_rate: Ratio,
    rework_rate: Ratio,
}

impl Record for Retest {
    const EXPECTED: &'static str =
        "the rates of a retest such as `{scrap_rate: 0%, rework_rate: 0%}`";
    const EXAMPLE: &'static str = "{scrap_rate: 0%, rework_rate: 0%}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The rates for a part whose last inspection sent it to rework, at whichever Inspection \
         it reaches next. Both keys; `{scrap_rate: 0%, rework_rate: 0%}`: a repaired part \
         always passes. Absent: the first rates apply to every inspection.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let scrap_rate = fields.required::<Chance>("scrap_rate");
        let rework_rate = fields.required::<Chance>("rework_rate");
        let (scrap_rate, rework_rate) = (scrap_rate?.0, rework_rate?.0);
        if scrap_rate.as_percent() + rework_rate.as_percent() > 100.0 + SHARE_TOLERANCE
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                format!("`scrap_rate: {scrap_rate}` and `rework_rate: {rework_rate}`"),
                "a scrap rate and a rework rate of at most 100% together",
                <Self as Record>::EXAMPLE,
            );
            return None;
        }
        Some(Self {
            scrap_rate,
            rework_rate,
        })
    }
}

impl Encode for Retest {
    fn encode(&self) -> Json {
        Json::object([])
            .with("rework_rate", &self.rework_rate)
            .with("scrap_rate", &self.scrap_rate)
    }
}

/// `type: Inspection`: `inspection_time`, required; `scrap_rate`; `rework_rate` and
/// `rework_to`, both or neither; `retest` and `max_reworks`, with rework; the time and
/// the two rates per variant (ADR-0053 §4); and, as a Machine's, `capacity`, `mtbf` and
/// `mttr` or `stops` (ADR-0035, ADR-0067).
///
/// ```
/// use taktsim_components::Inspection;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source}\n\
///      - {id: weld, type: Machine, cycle_time: 45s}\n\
///      - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, weld, qc, sink]]\n",
///     Format::Yaml,
/// )?;
/// assert!(model.document().components()[2].params::<Inspection>().is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Inspection {
    /// `inspection_time`.
    time: Distribution,
    /// `inspection_time_by_variant`.
    times: Option<ByVariant<InspectionTimes>>,
    scrap_rate: Option<Ratio>,
    scrap_rates: Option<ByVariant<ScrapRates>>,
    rework_rate: Option<Ratio>,
    rework_rates: Option<ByVariant<ReworkRates>>,
    rework_to: Option<ComponentRef>,
    retest: Option<Retest>,
    max_reworks: Option<MaxReworks>,
    capacity: Option<Count>,
    mtbf: Option<Distribution>,
    mttr: Option<Distribution>,
    repair_by: Option<By>,
    stops: Option<StopKinds>,
    by_hand: ByHand,
    kit: KitKeys,
    ideal_inspection_time: Option<SimDuration>,
    ideal_inspection_times: Option<ByVariant<IdealInspectionTimes>>,
}

impl Inspection {
    /// The bounds of the first rates, and of `retest`'s (ADR-0035 §3). An absent rate
    /// is 0 %.
    fn bounds(&self) -> (OutcomeBounds, Option<OutcomeBounds>) {
        bounds_of(self.scrap_rate, self.rework_rate, self.retest)
    }

    /// The first rates of each variant with a rate of its own, scrap then rework: the
    /// general one where it has none (ADR-0053 §4).
    fn rates_by_variant(&self) -> Vec<(&str, Ratio, Ratio)> {
        let zero = Ratio::default();
        let scrapped = self.scrap_rates.iter().flat_map(ByVariant::names);
        let reworked = self.rework_rates.iter().flat_map(ByVariant::names);
        let names: BTreeSet<&str> = scrapped.chain(reworked).map(ComponentRef::id).collect();
        names
            .into_iter()
            .map(|name| {
                let scrap = self.scrap_rates.as_ref().and_then(|rates| rates.of(name));
                let rework = self.rework_rates.as_ref().and_then(|rates| rates.of(name));
                (
                    name,
                    scrap.copied().or(self.scrap_rate).unwrap_or(zero),
                    rework.copied().or(self.rework_rate).unwrap_or(zero),
                )
            })
            .collect()
    }

    /// The inspection time, if it is always the same.
    pub(crate) const fn constant_time(&self) -> Option<SimDuration> {
        constant(&self.time)
    }

    /// Where it sends a part back to, if it does.
    pub(crate) const fn reworks_to(&self) -> Option<&ComponentRef> {
        self.rework_to.as_ref()
    }

    /// What it states that can do nothing or never end where a reworked part comes back as
    /// a new piece (ADR-0055 §3), as a key each.
    pub(crate) fn for_the_same_part(&self) -> Vec<Vec<&str>> {
        let certain =
            |bounds: OutcomeBounds| (bounds.certain() == Some(Outcome::Rework)).then_some(());
        let mut keys: Vec<Vec<&str>> = Vec::new();
        keys.extend(self.retest.map(|_| vec!["retest"]));
        keys.extend(self.max_reworks.as_ref().map(|_| vec!["max_reworks"]));
        keys.extend(certain(self.bounds().0).map(|()| vec!["rework_rate"]));
        for (name, scrap, rework) in self.rates_by_variant() {
            let own = self.rework_rates.as_ref().and_then(|rates| rates.of(name));
            if own.is_some() && certain(OutcomeBounds::from_rates(scrap, rework)).is_some() {
                keys.push(vec!["rework_rate_by_variant", name]);
            }
        }
        keys
    }

    /// The variants its times and rates name.
    pub(crate) fn variants_named(&self) -> impl Iterator<Item = &ComponentRef> {
        let timed = self.times.iter().flat_map(ByVariant::names);
        let scrapped = self.scrap_rates.iter().flat_map(ByVariant::names);
        let reworked = self.rework_rates.iter().flat_map(ByVariant::names);
        timed.chain(scrapped).chain(reworked)
    }

    /// The variants its `ideal_inspection_time_by_variant` names.
    pub(crate) fn variants_ideal(&self) -> impl Iterator<Item = &ComponentRef> {
        self.ideal_inspection_times
            .iter()
            .flat_map(ByVariant::names)
    }

    /// Its mean and ideal times.
    fn ideals(&self) -> Ideals<'_> {
        Ideals {
            keys: ("ideal_inspection_time", "ideal_inspection_time_by_variant"),
            mean: self.by_hand.mean_with(mean_of(&self.time)),
            has_mean: true,
            means: means_of(self.times.as_ref())
                .into_iter()
                .map(|(name, mean)| (name, self.by_hand.mean_with(mean)))
                .collect(),
            ideal: self.ideal_inspection_time,
            own: self
                .ideal_inspection_times
                .iter()
                .flat_map(|times| times.0.iter())
                .map(|(name, time)| (name.id(), *time))
                .collect(),
        }
    }

    /// The general rates sum to at most 100 %, and a rework rate of 100 % ends
    /// somewhere. Reports the first that does not.
    fn general_ends(&self, fields: &mut Fields<'_, '_>) -> bool {
        let zero = Ratio::default();
        let (scrap, rework) = (
            self.scrap_rate.unwrap_or(zero),
            self.rework_rate.unwrap_or(zero),
        );
        if scrap.as_percent() + rework.as_percent() > 100.0 + SHARE_TOLERANCE
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                format!("`scrap_rate: {scrap}` and `rework_rate: {rework}`"),
                "a scrap rate and a rework rate of at most 100% together; the rest pass",
                EXAMPLE,
            );
            return false;
        }
        // A rework rate of 100 % sends a part round for ever unless something ends it.
        if self.max_reworks.is_none() {
            let (first, retest) = self.bounds();
            let reworks = |b: OutcomeBounds| b.certain() == Some(Outcome::Rework);
            if retest.is_some_and(reworks) {
                endless(fields, &["retest", "rework_rate"]);
                return false;
            }
            if retest.is_none() && reworks(first) {
                endless(fields, &["rework_rate"]);
                return false;
            }
        }
        true
    }

    /// Each variant's rates sum to at most 100 %, and a rework rate of 100 % ends
    /// somewhere, as the general ones do. Reports the first variant that breaks one.
    fn variants_end(&self, fields: &mut Fields<'_, '_>) -> bool {
        for (name, scrap, rework) in self.rates_by_variant() {
            if scrap.as_percent() + rework.as_percent() > 100.0 + SHARE_TOLERANCE
                && let Some(node) = fields.node()
            {
                fields.decoder().not_allowed(
                    node,
                    format!(
                        "a scrap rate of {scrap} and a rework rate of {rework} for the variant \
                         `{name}`"
                    ),
                    "a scrap rate and a rework rate of at most 100% together for each variant, \
                     which takes the general rate where it has none of its own; the rest pass",
                    VARIANT_EXAMPLE,
                );
                return false;
            }
            let certain = OutcomeBounds::from_rates(scrap, rework).certain();
            if self.max_reworks.is_none()
                && self.retest.is_none()
                && certain == Some(Outcome::Rework)
            {
                endless(fields, &["rework_rate_by_variant", name]);
                return false;
            }
        }
        true
    }
}

/// The example of a whole entry with a rate per variant.
const VARIANT_EXAMPLE: &str = "{id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, scrap_rate_by_variant: {premium: 4%}}";

/// The bounds of the first rates, an absent one 0 %, and of `retest`'s.
fn bounds_of(
    scrap_rate: Option<Ratio>,
    rework_rate: Option<Ratio>,
    retest: Option<Retest>,
) -> (OutcomeBounds, Option<OutcomeBounds>) {
    let zero = Ratio::default();
    let first = OutcomeBounds::from_rates(scrap_rate.unwrap_or(zero), rework_rate.unwrap_or(zero));
    let retest = retest.map(
        |Retest {
             scrap_rate,
             rework_rate,
         }| OutcomeBounds::from_rates(scrap_rate, rework_rate),
    );
    (first, retest)
}

/// Whether some of `bounds` leave the outcome uncertain, so an inspection draws: the
/// same test the run makes before each draw (ADR-0035 §5).
fn draws_outcome(bounds: impl IntoIterator<Item = OutcomeBounds>) -> bool {
    bounds.into_iter().any(|b| b.certain().is_none())
}

impl Encode for Inspection {
    fn encode(&self) -> Json {
        let station = Json::object([])
            .with("inspection_time", &self.time)
            .with_optional("inspection_time_by_variant", self.times.as_ref())
            .with_optional("scrap_rate", self.scrap_rate.as_ref())
            .with_optional("scrap_rate_by_variant", self.scrap_rates.as_ref())
            .with_optional("rework_rate", self.rework_rate.as_ref())
            .with_optional("rework_rate_by_variant", self.rework_rates.as_ref())
            .with_optional("rework_to", self.rework_to.as_ref())
            .with_optional("retest", self.retest.as_ref())
            .with_optional("max_reworks", self.max_reworks.as_ref())
            .with_optional("capacity", self.capacity.as_ref())
            .with_optional("mtbf", self.mtbf.as_ref())
            .with_optional("mttr", self.mttr.as_ref())
            .with_optional("repair_by", self.repair_by.as_ref())
            .with_optional("stops", self.stops.as_ref())
            .with_optional("ideal_inspection_time", self.ideal_inspection_time.as_ref())
            .with_optional(
                "ideal_inspection_time_by_variant",
                self.ideal_inspection_times.as_ref(),
            );
        self.kit
            .encode_into(self.by_hand.encode_into("inspect_by", station))
    }
}

/// On an entry without rework: reports, at the entry, each of `retest` and `max_reworks`
/// it has, since both are about parts sent to rework. The fix adds `rework_rate` and
/// `rework_to` beside the key, so the example is a whole entry. False if it reported.
fn rework_keys_alone(fields: &mut Fields<'_, '_>) -> bool {
    let mut ok = true;
    for (key, example) in [
        (
            "retest",
            "{id: qc, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: weld, \
             retest: {scrap_rate: 0%, rework_rate: 0%}}",
        ),
        (
            "max_reworks",
            "{id: qc, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: weld, \
             max_reworks: 2}",
        ),
    ] {
        if fields.entry(key).is_some()
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                format!("`{key}` on an Inspection without rework"),
                format!(
                    "`{key}` on an Inspection with `rework_rate` and `rework_to`, since it is \
                     about parts sent to rework"
                ),
                example,
            );
            ok = false;
        }
    }
    ok
}

/// A rate per variant stands beside the general one, which the others take (ADR-0053
/// §4). Reports, at the entry, each that stands alone. False if it reported.
fn general_rates_written(fields: &mut Fields<'_, '_>) -> bool {
    let mut ok = true;
    for (key, general, example) in [
        ("scrap_rate_by_variant", "scrap_rate", VARIANT_EXAMPLE),
        (
            "rework_rate_by_variant",
            "rework_rate",
            "{id: qc, type: Inspection, inspection_time: 40s, rework_rate: 5%, \
             rework_rate_by_variant: {premium: 8%}, rework_to: weld}",
        ),
    ] {
        if fields.entry(key).is_some()
            && fields.entry(general).is_none()
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                format!("`{key}` without `{general}`"),
                format!("`{general}` beside `{key}`, `0%` included: a variant not listed takes it"),
                example,
            );
            ok = false;
        }
    }
    ok
}

/// Reports, at `path` under the entry, a rework rate of 100 % that nothing ends.
fn endless(fields: &mut Fields<'_, '_>, path: &[&str]) {
    let mut node = fields.entry(path[0]).map(taktsim_model::Entry::value);
    for key in &path[1..] {
        node = node.and_then(|n| match n.value() {
            Value::Map(entries) => entries
                .iter()
                .find(|e| e.key() == *key)
                .map(taktsim_model::Entry::value),
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::List(_) => None,
        });
    }
    let Some(node) = node else {
        return;
    };
    let decoder = fields.decoder();
    let segments: Vec<Segment> = path.iter().map(|k| Segment::Key((*k).to_owned())).collect();
    within_all(decoder, &segments, &mut |cx| {
        cx.not_allowed(
            node,
            "a rework rate of 100% that nothing ends: a part would go round for ever".to_owned(),
            "a rework rate below 100%, or `max_reworks` on the Inspection, or a `retest` whose \
             `rework_rate` is below 100%",
            "99%",
        );
    });
}

/// Runs `report` within every segment of `segments`.
fn within_all(cx: &mut Decoder, segments: &[Segment], report: &mut dyn FnMut(&mut Decoder)) {
    match segments.split_first() {
        Some((first, rest)) => cx.within(first.clone(), |cx| within_all(cx, rest, report)),
        None => report(cx),
    }
}

impl Inspection {
    /// Whether it stops by `mtbf` and `mttr`.
    pub(crate) const fn has_mtbf(&self) -> bool {
        self.mtbf.is_some()
    }

    /// Its `stops`, if written.
    pub(crate) const fn stops(&self) -> Option<&StopKinds> {
        self.stops.as_ref()
    }

    /// What people do in each inspection.
    pub(crate) const fn by_hand(&self) -> &ByHand {
        &self.by_hand
    }

    /// The equipment it needs and gives back.
    pub(crate) const fn kit(&self) -> &KitKeys {
        &self.kit
    }

    /// Who repairs it, if somebody has to.
    pub(crate) const fn repair_by(&self) -> Option<&By> {
        self.repair_by.as_ref()
    }
}

impl ComponentParams for Inspection {
    const TYPE: &'static str = "Inspection";
    const EXAMPLE: &'static str = "{id: qc, type: Inspection, inspection_time: 40s}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let inspection_time = fields.required::<InspectionTime>("inspection_time");
        let times = fields.optional::<ByVariant<InspectionTimes>>("inspection_time_by_variant");
        let scrap_rate = fields.optional::<Chance>("scrap_rate");
        let scrap_rates = fields.optional::<ByVariant<ScrapRates>>("scrap_rate_by_variant");
        let rework_rate = fields.optional::<Chance>("rework_rate");
        let rework_rates = fields.optional::<ByVariant<ReworkRates>>("rework_rate_by_variant");
        let rework_to = fields.optional::<ComponentRef>("rework_to");
        let retest = fields.optional::<Retest>("retest");
        let max_reworks = fields.optional::<MaxReworks>("max_reworks");
        let by_hand = ByHand::read(fields, ("inspect_by", "inspection_time"));
        let kit = KitKeys::read(fields);
        let capacity = fields.optional::<Units>("capacity");
        let mtbf = fields.optional::<Mtbf>("mtbf");
        let mttr = fields.optional::<Mttr>("mttr");
        let repair_by = fields.optional::<By>("repair_by");
        let stops = fields.optional::<StopKinds>("stops");
        let ideal = fields.optional::<IdealDuration>("ideal_inspection_time");
        let ideals =
            fields.optional::<ByVariant<IdealInspectionTimes>>("ideal_inspection_time_by_variant");
        fields.needs("scrap_rate_by_variant", &["scrap_rate"]);
        fields.needs("rework_rate_by_variant", &["rework_rate"]);
        fields.needs("rework_rate", &["rework_to"]);
        fields.needs("rework_to", &["rework_rate"]);
        fields.needs("retest", &["rework_rate"]);
        fields.needs("max_reworks", &["rework_rate"]);
        fields.needs("mtbf", &["mttr"]);
        fields.needs("mttr", &["mtbf"]);
        let has_rework = fields.entry("rework_rate").is_some();
        let has_stops = fields.entry("stops").is_some();
        let mut ok = true;
        for (lone, other, example) in [
            ("rework_rate", "rework_to", EXAMPLE),
            (
                "mtbf",
                "mttr",
                "{id: qc, type: Inspection, inspection_time: 40s, mtbf: {dist: exponential, \
                 mean: 20h}, mttr: 15min}",
            ),
        ] {
            // Beside `stops` neither key belongs, which is said below.
            if lone == "mtbf" && has_stops {
                continue;
            }
            if let Some((key, missing)) = lone_key(lone, other, fields)
                && let Some(node) = fields.node()
            {
                fields.decoder().not_allowed(
                    node,
                    format!("`{key}` without `{missing}`"),
                    format!("`{lone}` and `{other}` together, or neither"),
                    example,
                );
                ok = false;
            }
        }
        if !has_rework && !rework_keys_alone(fields) {
            ok = false;
        }
        ok &= general_rates_written(fields);
        ok &= stops::refuse_beside_mtbf(
            fields,
            "{id: qc, type: Inspection, inspection_time: 40s, stops: [{stop: breakdown, every: \
             {calendar_time: {dist: exponential, mean: 20h}}, duration: 15min}]}",
        );
        ok &= stops::repair_by_has_a_repair(
            fields,
            "{id: qc, type: Inspection, inspection_time: 40s, mtbf: {dist: exponential, mean: \
             20h}, mttr: 15min, repair_by: fitters}",
        );
        let inspection = Self {
            time: inspection_time?.0,
            times: times?,
            scrap_rate: scrap_rate?.map(|c| c.0),
            scrap_rates: scrap_rates?,
            rework_rate: rework_rate?.map(|c| c.0),
            rework_rates: rework_rates?,
            rework_to: rework_to?,
            retest: retest?,
            max_reworks: max_reworks?,
            capacity: capacity?.map(|c| c.0),
            mtbf: mtbf?.map(|m| m.0),
            mttr: mttr?.map(|m| m.0),
            repair_by: repair_by?,
            stops: stops?,
            by_hand: by_hand?,
            kit: kit?,
            ideal_inspection_time: ideal?.map(|t| t.0),
            ideal_inspection_times: ideals?,
        };
        ok &= inspection.ideals().within_means(fields);
        ok &= inspection.by_hand.fits(inspection.capacity, fields)
            && inspection.kit.fits(inspection.capacity, fields);
        if !ok {
            return None;
        }
        (inspection.general_ends(fields) && inspection.variants_end(fields)).then_some(inspection)
    }

    fn references(&self) -> Vec<&ComponentRef> {
        let repair = self.repair_by.iter().flat_map(By::groups);
        let stops = self.stops.iter().flat_map(StopKinds::groups_named);
        self.rework_to
            .iter()
            .chain(repair)
            .chain(stops)
            .chain(self.by_hand.groups_named())
            .chain(self.kit.references())
            .collect()
    }
}

/// Of two keys that go together, the one that is written alone, then the one that is missing.
fn lone_key(
    a: &'static str,
    b: &'static str,
    fields: &Fields<'_, '_>,
) -> Option<(&'static str, &'static str)> {
    match (fields.entry(a), fields.entry(b)) {
        (Some(_), None) => Some((a, b)),
        (None, Some(_)) => Some((b, a)),
        (Some(_), Some(_)) | (None, None) => None,
    }
}

/// The states an Inspection uses: a Machine's but `setup`, in their order, `stopped`
/// then `off` last (ADR-0037 §4, ADR-0041 §5).
const STATES: [&str; 9] = [
    MachineState::Idle.as_str(),
    MachineState::Busy.as_str(),
    MachineState::Blocked.as_str(),
    MachineState::Starved.as_str(),
    MachineState::Down.as_str(),
    MachineState::Unattended.as_str(),
    MachineState::Unequipped.as_str(),
    MachineState::Stopped.as_str(),
    MachineState::Off.as_str(),
];

impl ComponentType<Flow> for Inspection {
    const STATION: bool = true;
    const STATES: &'static [&'static str] = &STATES;
    const FOLLOWS_CALENDAR: bool = true;
    const CREATION: Creation = Creation::Never;
    const OUTCOMES: &'static [&'static str] = &Outcome::NAMES;
    const TIME_ROLES: TimeRoles = TimeRoles {
        productive: Some(MachineState::Busy.as_str()),
        changeover: None,
        off: Some(MachineState::Off.as_str()),
    };
    const WAIT_ROLES: WaitRoles = WaitRoles {
        items: &[MachineState::Idle.as_str(), MachineState::Starved.as_str()],
        room: Some(MachineState::Blocked.as_str()),
        members: None,
        people: Some(MachineState::Unattended.as_str()),
        equipment: Some(MachineState::Unequipped.as_str()),
    };
    const SUMMARY: &'static [&'static str] = &[
        "inspection_time",
        "inspection_time_by_variant",
        "load",
        "unload",
        "uses",
        "attaches",
        "releases",
        "scrap_rate",
        "scrap_rate_by_variant",
        "rework_rate",
        "rework_rate_by_variant",
        "rework_to",
        "retest",
        "max_reworks",
        "capacity",
        "mtbf",
        "mttr",
        "stops",
    ];

    /// Its capacity: at most 65,535 units, which fits.
    fn places(&self) -> u32 {
        self.capacity
            .map_or(1, |c| u32::try_from(c.get()).unwrap_or(u32::MAX))
    }

    fn draws_random(&self) -> bool {
        let Self {
            time,
            times,
            scrap_rate,
            scrap_rates: _,
            rework_rate,
            rework_rates: _,
            rework_to: _,
            retest,
            max_reworks: _,
            capacity: _,
            mtbf,
            mttr,
            repair_by: _,
            stops,
            by_hand,
            kit: _,
            ideal_inspection_time: _,
            ideal_inspection_times: _,
        } = self;
        // `bounds_of` destructures `retest` without `..`, and `rates_by_variant` reads
        // the two rates per variant.
        let (first, retest) = bounds_of(*scrap_rate, *rework_rate, *retest);
        let own = self
            .rates_by_variant()
            .into_iter()
            .map(|(_, scrap, rework)| OutcomeBounds::from_rates(scrap, rework));
        draws(time)
            || times
                .as_ref()
                .is_some_and(|times| times.0.iter().any(|(_, time)| draws(time)))
            || mtbf.as_ref().is_some_and(draws)
            || mttr.as_ref().is_some_and(draws)
            || stops.as_ref().is_some_and(StopKinds::draws_random)
            || by_hand.draws_random()
            || draws_outcome(own.chain([first]).chain(retest))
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
                default: self.by_hand.mean_with(mean_of(&self.time)),
                by_variant: means_of(self.times.as_ref())
                    .into_iter()
                    .map(|(name, mean)| (name.to_owned(), self.by_hand.mean_with(mean)))
                    .collect(),
            }),
            setup: Some(SetupMeans::default()),
            takes_returns: true,
            rework_to: self.rework_to.clone(),
            sets_quality: true,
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
        let (first, retest) = self.bounds();
        let mut behaviour = MachineBehaviour::new(
            &Station {
                capacity: self.capacity.map_or(1, Count::get),
                cycle_time: &self.time,
                purpose: "inspection_time",
                mtbf: self.mtbf.as_ref(),
                mttr: self.mttr.as_ref(),
                stops: self.stops.as_ref(),
            },
            wiring,
        )?;
        behaviour.time_by_variant(self.times.as_ref(), wiring)?;
        behaviour.steps = self.by_hand.at_run_time(self.kit.needs_any(), wiring)?;
        let mut by_variant = BTreeMap::new();
        for (name, scrap, rework) in self.rates_by_variant() {
            by_variant.insert(
                variant_id(wiring.shared(), name, wiring.path())?,
                OutcomeBounds::from_rates(scrap, rework),
            );
        }
        behaviour.inspector = Some(Box::new(Inspector {
            first,
            by_variant,
            retest,
            max_reworks: self.max_reworks.map(|m| m.0),
            rework_to: self.rework_to.as_ref().map(|r| r.id().to_owned()),
            target: None,
            stream: None,
            inspected: 0,
            counts: [0; 3],
            limited: 0,
        }));
        Ok(Box::new(behaviour))
    }
}

/// An Inspection's outcome step at run time (ADR-0035 §3).
pub(crate) struct Inspector {
    first: OutcomeBounds,
    /// The first rates of a variant with its own (ADR-0053 §4).
    by_variant: BTreeMap<VariantId, OutcomeBounds>,
    retest: Option<OutcomeBounds>,
    max_reworks: Option<u16>,
    rework_to: Option<String>,
    /// `rework_to`'s component, once started.
    target: Option<ComponentId>,
    /// The `outcome` stream, taken only if some bounds leave doubt.
    stream: Option<Stream>,
    /// Inspections whose outcome was decided.
    inspected: u64,
    /// Inspections by outcome, in the order of [`Outcome::ALL`].
    counts: [u64; 3],
    /// Reworks that `max_reworks` turned into scrap.
    limited: u64,
}

impl Inspector {
    /// Finds `rework_to` and takes the `outcome` stream if some inspection draws.
    pub(crate) fn start(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if let Some(name) = &self.rework_to {
            self.target = Some(ctx.lookup(name)?);
        }
        let own = self.by_variant.values().copied();
        if draws_outcome(own.chain([self.first]).chain(self.retest)) {
            self.stream = Some(ctx.stream("outcome")?);
        }
        Ok(())
    }

    /// Where a reworked part goes back to.
    pub(crate) const fn rework_target(&self) -> Option<ComponentId> {
        self.target
    }

    /// The rates that hold for a part with `attrs`, and whether they are the retest's.
    fn bounds(&self, attrs: &ItemAttrs) -> (OutcomeBounds, bool) {
        let first = self.by_variant.get(&attrs.variant).unwrap_or(&self.first);
        match (attrs.quality.state(), self.retest) {
            (QualityState::Rework, Some(retest)) => (retest, true),
            (QualityState::Rework, None)
            | (QualityState::Unchecked | QualityState::Passed, Some(_) | None) => (*first, false),
        }
    }

    /// Whether the inspection of a part with `attrs` may end in scrap or rework.
    pub(crate) fn may_send_away(&self, attrs: &ItemAttrs) -> bool {
        self.bounds(attrs).0.certain() != Some(Outcome::Pass)
    }

    /// Decides the outcome of `item`'s inspection, writes its record, and gives the
    /// part its new quality: `passed`, or `rework` with one more rework.
    pub(crate) fn decide(
        &mut self,
        item: ItemId,
        attrs: &mut ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<Outcome, ComponentError> {
        let reworks = attrs.quality.reworks();
        let (bounds, retest) = self.bounds(attrs);
        let (drawn, draw) = if let Some(certain) = bounds.certain() {
            (certain, None)
        } else {
            let Some(stream) = self.stream.as_mut() else {
                return Err(ComponentError::Unexpected {
                    state: "an uncertain outcome without an outcome stream",
                    event: format!("item {}", item.as_u64()),
                });
            };
            let u = stream.next_open01();
            (bounds.of(u), Some(u))
        };
        let limited = drawn == Outcome::Rework
            && self
                .max_reworks
                .is_some_and(|most| reworks >= u32::from(most));
        let outcome = if limited { Outcome::Scrap } else { drawn };
        ctx.decide(&FlowMessage::InspectionDecision(Box::new(
            InspectionDecision {
                item,
                outcome,
                retest,
                limited,
                reworks,
                bounds,
                draw,
            },
        )));
        attrs.quality = match outcome {
            Outcome::Pass => attrs.quality.passed(),
            Outcome::Rework => attrs.quality.sent_to_rework(),
            Outcome::Scrap => attrs.quality,
        };
        self.inspected += 1;
        if let Some(count) = self.counts.get_mut(usize::from(outcome.code())) {
            *count += 1;
        }
        self.limited += u64::from(limited);
        Ok(outcome)
    }

    /// Inspected = passed + scrapped + reworked, each counted when decided, and no
    /// more limited outcomes than scraps (ADR-0035 §7).
    pub(crate) fn check_invariants(&self) -> Result<(), Violation> {
        let [passed, reworked, scrapped] = self.counts;
        if self.limited > scrapped {
            return Err(Violation {
                invariant: "limited outcomes <= scrapped",
                detail: format!("{} limited, {scrapped} scrapped", self.limited),
            });
        }
        if self.inspected != passed + reworked + scrapped {
            return Err(Violation {
                invariant: "inspected = passed + scrapped + reworked",
                detail: format!(
                    "{} inspected, {passed} + {scrapped} + {reworked}",
                    self.inspected
                ),
            });
        }
        Ok(())
    }
}
