//! Inspection: a station whose every inspection ends in an outcome, pass, rework or
//! scrap (spec §4, ADR-0035). Its behaviour is a Machine's, with the outcome step at
//! the end of each inspection.

use taktsim_core::random::Stream;
use taktsim_core::{Component, ComponentError, ComponentId, Context, ItemId, Violation};
use taktsim_model::{
    ComponentParams, ComponentRef, Decode, Decoder, Distribution, Encode, Fields, Json, Node,
    Record, Schemas, Segment, Value,
};
use taktsim_units::{Count, Ratio, SimDuration};

use crate::flow::{Flow, FlowShared, IdealTime, MeanTimes, SetupMeans, StationFacts, StatusFact};
use crate::machine::{MachineBehaviour, Station, mean_of};
use crate::message::{FlowMessage, InspectionDecision, ItemAttrs};
use crate::params::{IdealDuration, InspectionTime, Mtbf, Mttr, Units, draws, ideal_within_mean};
use crate::quality::{Outcome, OutcomeBounds, QualityState, SHARE_TOLERANCE};
use crate::run::{BuildError, ComponentType, Creation, TimeRoles, Wiring};
use crate::state::MachineState;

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
/// `rework_to`, both or neither; `retest` and `max_reworks`, with rework; and, as a
/// Machine's, `capacity`, `mtbf` and `mttr` (ADR-0035).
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
    scrap_rate: Option<Ratio>,
    rework_rate: Option<Ratio>,
    rework_to: Option<ComponentRef>,
    retest: Option<Retest>,
    max_reworks: Option<MaxReworks>,
    capacity: Option<Count>,
    mtbf: Option<Distribution>,
    mttr: Option<Distribution>,
    ideal_inspection_time: Option<SimDuration>,
}

impl Inspection {
    /// The bounds of the first rates, and of `retest`'s (ADR-0035 §3). An absent rate
    /// is 0 %.
    fn bounds(&self) -> (OutcomeBounds, Option<OutcomeBounds>) {
        bounds_of(self.scrap_rate, self.rework_rate, self.retest)
    }
}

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

/// Whether some bounds leave the outcome uncertain, so an inspection draws: the same
/// test the run makes before each draw (ADR-0035 §5).
fn draws_outcome(first: OutcomeBounds, retest: Option<OutcomeBounds>) -> bool {
    first.certain().is_none() || retest.is_some_and(|r| r.certain().is_none())
}

impl Encode for Inspection {
    fn encode(&self) -> Json {
        Json::object([])
            .with("inspection_time", &self.time)
            .with_optional("scrap_rate", self.scrap_rate.as_ref())
            .with_optional("rework_rate", self.rework_rate.as_ref())
            .with_optional("rework_to", self.rework_to.as_ref())
            .with_optional("retest", self.retest.as_ref())
            .with_optional("max_reworks", self.max_reworks.as_ref())
            .with_optional("capacity", self.capacity.as_ref())
            .with_optional("mtbf", self.mtbf.as_ref())
            .with_optional("mttr", self.mttr.as_ref())
            .with_optional("ideal_inspection_time", self.ideal_inspection_time.as_ref())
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

/// Reports, at `path` under the entry, a rework rate of 100 % that nothing ends.
fn endless(fields: &mut Fields<'_, '_>, path: &[&'static str]) {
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

impl ComponentParams for Inspection {
    const TYPE: &'static str = "Inspection";
    const EXAMPLE: &'static str = "{id: qc, type: Inspection, inspection_time: 40s}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let inspection_time = fields.required::<InspectionTime>("inspection_time");
        let scrap_rate = fields.optional::<Chance>("scrap_rate");
        let rework_rate = fields.optional::<Chance>("rework_rate");
        let rework_to = fields.optional::<ComponentRef>("rework_to");
        let retest = fields.optional::<Retest>("retest");
        let max_reworks = fields.optional::<MaxReworks>("max_reworks");
        let capacity = fields.optional::<Units>("capacity");
        let mtbf = fields.optional::<Mtbf>("mtbf");
        let mttr = fields.optional::<Mttr>("mttr");
        let ideal = fields.optional::<IdealDuration>("ideal_inspection_time");
        fields.needs("rework_rate", &["rework_to"]);
        fields.needs("rework_to", &["rework_rate"]);
        fields.needs("retest", &["rework_rate"]);
        fields.needs("max_reworks", &["rework_rate"]);
        fields.needs("mtbf", &["mttr"]);
        fields.needs("mttr", &["mtbf"]);
        let pair = |a: &'static str, b: &'static str, fields: &Fields<'_, '_>| match (
            fields.entry(a),
            fields.entry(b),
        ) {
            (Some(_), None) => Some((a, b)),
            (None, Some(_)) => Some((b, a)),
            (Some(_), Some(_)) | (None, None) => None,
        };
        let has_rework = fields.entry("rework_rate").is_some();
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
            if let Some((key, missing)) = pair(lone, other, fields)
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
        let inspection = Self {
            time: inspection_time?.0,
            scrap_rate: scrap_rate?.map(|c| c.0),
            rework_rate: rework_rate?.map(|c| c.0),
            rework_to: rework_to?,
            retest: retest?,
            max_reworks: max_reworks?,
            capacity: capacity?.map(|c| c.0),
            mtbf: mtbf?.map(|m| m.0),
            mttr: mttr?.map(|m| m.0),
            ideal_inspection_time: ideal?.map(|t| t.0),
        };
        if let Some(ideal) = inspection.ideal_inspection_time {
            let mean = mean_of(&inspection.time);
            ok &= ideal_within_mean(fields, ("ideal_inspection_time", None), ideal, mean);
        }
        if !ok {
            return None;
        }
        let zero = Ratio::default();
        let (scrap, rework) = (
            inspection.scrap_rate.unwrap_or(zero),
            inspection.rework_rate.unwrap_or(zero),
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
            return None;
        }
        // A rework rate of 100 % sends a part round for ever unless something ends it.
        if inspection.max_reworks.is_none() {
            let (first, retest) = inspection.bounds();
            let reworks = |b: OutcomeBounds| b.certain() == Some(Outcome::Rework);
            if retest.is_some_and(reworks) {
                endless(fields, &["retest", "rework_rate"]);
                return None;
            }
            if retest.is_none() && reworks(first) {
                endless(fields, &["rework_rate"]);
                return None;
            }
        }
        Some(inspection)
    }

    fn references(&self) -> Vec<&ComponentRef> {
        self.rework_to.iter().collect()
    }
}

/// The states an Inspection uses: a Machine's but `setup`, in their order, `stopped`
/// then `off` last (ADR-0037 §4, ADR-0041 §5).
const STATES: [&str; 7] = [
    MachineState::Idle.as_str(),
    MachineState::Busy.as_str(),
    MachineState::Blocked.as_str(),
    MachineState::Starved.as_str(),
    MachineState::Down.as_str(),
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
    const SUMMARY: &'static [&'static str] = &[
        "inspection_time",
        "scrap_rate",
        "rework_rate",
        "rework_to",
        "retest",
        "max_reworks",
        "capacity",
        "mtbf",
        "mttr",
    ];

    /// Its capacity: at most 65,535 units, which fits.
    fn places(&self) -> u32 {
        self.capacity
            .map_or(1, |c| u32::try_from(c.get()).unwrap_or(u32::MAX))
    }

    fn draws_random(&self) -> bool {
        let Self {
            time,
            scrap_rate,
            rework_rate,
            rework_to: _,
            retest,
            max_reworks: _,
            capacity: _,
            mtbf,
            mttr,
            ideal_inspection_time: _,
        } = self;
        // `bounds_of` destructures `retest` without `..`.
        let (first, retest) = bounds_of(*scrap_rate, *rework_rate, *retest);
        draws(time)
            || mtbf.as_ref().is_some_and(draws)
            || mttr.as_ref().is_some_and(draws)
            || draws_outcome(first, retest)
    }

    fn ideal_time(&self) -> Option<IdealTime> {
        Some(IdealTime {
            times: MeanTimes {
                default: self
                    .ideal_inspection_time
                    .unwrap_or_else(|| mean_of(&self.time)),
                by_variant: std::collections::BTreeMap::new(),
            },
            default_stated: self.ideal_inspection_time.is_some(),
            stated: std::collections::BTreeSet::new(),
        })
    }

    fn facts(&self) -> StationFacts {
        StationFacts {
            routes: true,
            status: StatusFact::Reports,
            work: true,
            places: Some(self.capacity.map_or(1, Count::get)),
            takes_rule: true,
            mean_time: Some(MeanTimes {
                default: mean_of(&self.time),
                by_variant: std::collections::BTreeMap::new(),
            }),
            setup: Some(SetupMeans::default()),
            takes_returns: true,
            rework_to: self.rework_to.clone(),
            sets_quality: true,
            fails: self.mtbf.is_some(),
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
            },
            wiring,
        )?;
        behaviour.inspector = Some(Box::new(Inspector {
            first,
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
        if draws_outcome(self.first, self.retest) {
            self.stream = Some(ctx.stream("outcome")?);
        }
        Ok(())
    }

    /// Where a reworked part goes back to.
    pub(crate) const fn rework_target(&self) -> Option<ComponentId> {
        self.target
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
        let (bounds, retest) = match (attrs.quality.state(), self.retest) {
            (QualityState::Rework, Some(retest)) => (retest, true),
            (QualityState::Rework, None)
            | (QualityState::Unchecked | QualityState::Passed, Some(_) | None) => {
                (self.first, false)
            }
        };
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
