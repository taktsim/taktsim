//! The what-if document, `taktsim-what-if/1` (ADR-0038 §10): an open record, keys
//! sorted, no time of day, host or path.

use std::collections::BTreeMap;

use taktsim_model::{Encode, Fields, Json, Record, record_schema};
use taktsim_units::SimDuration;

use crate::comparison::{Maybe, encode_values, record};
use crate::result::{Accuracy, AnyJson, Labels, Over, Provenance, format_word};
use crate::vocabulary::{MetricUnit, NoIntervalReason};

/// The format of a [`WhatIfDocument`].
///
/// ```
/// assert_eq!(taktsim_run::WHAT_IF_FORMAT, "taktsim-what-if/1");
/// ```
pub const WHAT_IF_FORMAT: &str = "taktsim-what-if/1";

format_word!(WhatIfFormat, WHAT_IF_FORMAT);

record! {
    /// One of the two stored results compared (ADR-0038 §10).
    ///
    /// ```
    /// use taktsim_run::WhatIfRun;
    ///
    /// fn replications(run: &WhatIfRun) -> u32 { run.replications }
    /// ```
    pub struct WhatIfRun ("a run or experiment compared", "{id: exp-…, replications: 20}") {
        req id: String => "The id as given.",
        req complete: bool => "The stored document's `complete`.",
        req stop_reason: String => "The stored document's `stop_reason`.",
        req replications: u32 => "The counted replications, 1 for one run.",
        req provenance: Provenance => "The stored result's provenance, copied whole.",
    }
}

/// One difference between the two runs' models or provenances (ADR-0038 §8).
///
/// ```
/// use taktsim_model::{Encode, Json};
/// use taktsim_run::ChangeEntry;
///
/// let change = ChangeEntry { path: "components.buffer.capacity".into(), base: Some(Json::from(5)), other: Some(Json::from(40)), only_in: None, what: None };
/// assert_eq!(change.encode()["other"], Json::from(40));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeEntry {
    /// The path, in `--set`'s form.
    pub path: String,
    /// The base's value, when it has one.
    pub base: Option<Json>,
    /// The other's value, when it has one.
    pub other: Option<Json>,
    /// `base` or `other`, for a path in one model only.
    pub only_in: Option<String>,
    /// `order`, for a list whose shared entries stand in another sequence: the components,
    /// or in a summary the orders.
    pub what: Option<String>,
}

impl Encode for ChangeEntry {
    fn encode(&self) -> Json {
        Json::object([])
            .with("path", &self.path)
            .with_optional("base", self.base.as_ref())
            .with_optional("other", self.other.as_ref())
            .with_optional("only_in", self.only_in.as_ref())
            .with_optional("what", self.what.as_ref())
    }
}

impl Record for ChangeEntry {
    const EXPECTED: &'static str = "a change";
    const EXAMPLE: &'static str =
        "{path: components.buffer.capacity, base: 5 parts, other: 40 parts}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let path = fields.required("path");
        let base = fields.optional::<AnyJson>("base");
        let other = fields.optional::<AnyJson>("other");
        let only_in = fields.optional("only_in");
        let what = fields.optional("what");
        fields.describe_key("path", "What changed. `--set` takes the same path under `model`, `experiment` or a component, except its `id` and `type`.");
        fields.describe_key("base", "The base's value, when it has one.");
        fields.describe_key("other", "The other's value, when it has one.");
        fields.describe_key(
            "only_in",
            "`base` or `other`, for something only one of the two has.",
        );
        fields.describe_key(
            "what",
            "`order`, when what both models have stands in another sequence. At `components`, `base` and `other` are then the ids in order. A summary says it at `orders` too, beside any orders that differ.",
        );
        Some(Self {
            path: path?,
            base: base?.map(|j| j.0),
            other: other?.map(|j| j.0),
            only_in: only_in?,
            what: what?,
        })
    }
}

record! {
    /// The seeds left out of the pairing, per side (ADR-0038 §3).
    ///
    /// ```
    /// let left = taktsim_run::LeftOut { base: vec![], other: vec![13, 14, 15] };
    /// assert_eq!(left.other.len(), 3);
    /// ```
    pub struct LeftOut ("the seeds left out", "{base: [], other: [13]}") {
        req base: Vec<u64> => "The base's.",
        req other: Vec<u64> => "The other's.",
    }
}

record! {
    /// The one window a paired difference of two steady-state experiments is over
    /// (ADR-0038 §3, amended by PR #120): from the later of the two warm-up cuts, and
    /// no earlier than a tenth of the shorter horizon, applied to both sides of every
    /// paired seed. A side whose own warm-up ends earlier has its paired runs folded
    /// again from their stored traces over this window.
    ///
    /// ```
    /// use taktsim_run::PairWindow;
    ///
    /// let w = PairWindow {
    ///     from: "5min".parse()?,
    ///     base_warm_up: "45s".parse()?,
    ///     other_warm_up: "0s".parse()?,
    ///     floor: "5min".parse()?,
    ///     refolded: vec!["base".into(), "other".into()],
    ///     not_applied: None,
    /// };
    /// assert_eq!(w.from, w.floor);
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    pub struct PairWindow ("the window of a paired difference", "{from: 5min, base_warm_up: 45s, other_warm_up: 0s, floor: 5min, refolded: [base, other]}") {
        req from: SimDuration => "Where the window starts: the latest of the two warm-ups and `floor`.",
        req base_warm_up: SimDuration => "The warm-up the base experiment found or was given.",
        req other_warm_up: SimDuration => "The warm-up the other experiment found or was given.",
        req floor: SimDuration => "A tenth of the shorter of the two horizons: no paired difference starts earlier.",
        req refolded: Vec<String> => "The sides whose values were computed again over the window, `base`, `other` or both; empty when both warm-ups end at `from`.",
        opt not_applied: Option<String> => "Why the window could not be applied, when it could not: `traces_not_kept`, a side whose warm-up ends earlier keeps no trace. The differences are then over each side's own window, and their claim is nominal: `windows_differ` when the two warm-ups differ, `floor_not_applied` when they are equal and so one window, but one that starts before `floor`.",
    }
}

record! {
    /// How the two runs are paired (ADR-0038 §3).
    ///
    /// ```
    /// use taktsim_run::{LeftOut, Pairing};
    ///
    /// let p = Pairing { paired: false, seeds: vec![], left_out: LeftOut { base: vec![], other: vec![] }, reason: Some("no_common_seeds".into()), window: None };
    /// assert!(!p.paired);
    /// ```
    pub struct Pairing ("the pairing", "{paired: true, seeds: [1, 2]}") {
        req paired: bool => "Whether the values are paired by seed.",
        req seeds: Vec<u64> => "The seeds paired, in order.",
        req left_out: LeftOut => "The seeds left out, per side.",
        opt reason: Option<String> => "Why not paired: `no_common_seeds`, `one_common_seed` or `no_random_draws`.",
        opt window: Option<PairWindow> => "For two paired steady-state experiments, the one window their differences are over.",
    }
}

record! {
    /// What random numbers the two runs do not share (ADR-0038 §3).
    ///
    /// ```
    /// let s = taktsim_run::Streams { not_shared: vec!["press".into()] };
    /// assert_eq!(s.not_shared[0], "press");
    /// ```
    pub struct Streams ("the streams not shared", "{not_shared: []}") {
        req not_shared: Vec<String> => "The ids of components in one model only, sorted.",
    }
}

/// One run's side of a compared value.
///
/// ```
/// let side = taktsim_run::WhatIfSide { value: Some(2.0), accuracy: vec![], values: vec![Some(1.0), Some(3.0)] };
/// assert_eq!(side.values.len(), 2);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct WhatIfSide {
    /// The value as stored; `None` where undefined.
    pub value: Option<f64>,
    /// Its accuracy as stored.
    pub accuracy: Vec<Accuracy>,
    /// The side's `per_replication.values`, `None` where undefined; one run's value
    /// for one run.
    pub values: Vec<Option<f64>>,
}

impl Encode for WhatIfSide {
    fn encode(&self) -> Json {
        Json::object([])
            .with_optional("value", self.value.as_ref())
            .with("accuracy", &self.accuracy)
            .with("values", &encode_values(&self.values))
    }
}

impl Record for WhatIfSide {
    const EXPECTED: &'static str = "one run's side of a compared value";
    const EXAMPLE: &'static str = "{value: 0.5, accuracy: [], values: [0.4, 0.6]}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let value = fields.optional("value");
        let accuracy = fields.required("accuracy");
        let values = fields.required::<Vec<Maybe>>("values");
        fields.describe_key("value", "The value as stored; absent where undefined.");
        fields.describe_key("accuracy", "Its accuracy as stored.");
        fields.describe_key(
            "values",
            "The value in each replication, `null` where undefined.",
        );
        Some(Self {
            value: value?,
            accuracy: accuracy?,
            values: values?.into_iter().map(|m| m.0).collect(),
        })
    }
}

record! {
    /// The span each side's value covers: two warm-ups may differ.
    ///
    /// ```
    /// use taktsim_run::{Over, OverPair};
    ///
    /// let at = Over::At { at: "8h".parse()? };
    /// let pair = OverPair { base: at, other: at };
    /// assert_eq!(pair.base, pair.other);
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    pub struct OverPair ("the spans of the two sides", "{base: {from: 0s, to: 8h}, other: {from: 0s, to: 8h}}") {
        req base: Over => "The base's.",
        req other: Over => "The other's.",
    }
}

record! {
    /// A difference's 95 % interval (ADR-0038 §4).
    ///
    /// ```
    /// let i = taktsim_run::DifferenceInterval { mean: 1.0, half_width: 0.5, level: 0.95, standard_error: 0.2, degrees_of_freedom: 9, replications: Some(10), std_dev: Some(0.63), stopping: None };
    /// assert!(i.mean > i.half_width);
    /// ```
    pub struct DifferenceInterval ("a difference's interval", "{mean: 1.0, half_width: 0.5, level: 0.95}") {
        req mean: f64 => "The difference.",
        req half_width: f64 => "The half-width at `level`.",
        req level: f64 => "0.95: this difference's own interval, the one to report for it. A verdict reads `verdict_interval`, which is wider when several values are judged at once.",
        req standard_error: f64 => "The standard error.",
        req degrees_of_freedom: u32 => "The degrees of freedom of the t quantile.",
        opt replications: Option<u32> => "The pairs, for a paired difference; the replicated side's runs, for one side exact.",
        opt std_dev: Option<f64> => "The standard deviation of the pairs' differences, or of the replicated side.",
        opt stopping: Option<String> => "`sequential`, when a side stopped on its precision: the level is nominal.",
    }
}

record! {
    /// What can be said about a difference's error (ADR-0038 §4).
    ///
    /// ```
    /// let a = taktsim_run::DifferenceAccuracy { kind: "none".into(), interval: None, reason: Some("too_few_pairs".into()), detail: None, side: None, units_inside: None, undefined: None, of: None };
    /// assert_eq!(a.kind, "none");
    /// ```
    pub struct DifferenceAccuracy ("a difference's accuracy", "{kind: paired, interval: {mean: 1.0, half_width: 0.5, level: 0.95}}") {
        req kind: String => "`paired`, `welch`, `one_side_exact`, `none`; or a note carried from a side, `censored` or `partly_undefined`.",
        opt interval: Option<DifferenceInterval> => "The 95 % interval.",
        opt reason: Option<NoIntervalReason> => "Why there is no interval.",
        opt detail: Option<String> => "In words.",
        opt side: Option<String> => "The side a carried note comes from: `base` or `other`.",
        opt units_inside: Option<f64> => "A censored note's units inside at the end.",
        opt undefined: Option<u32> => "A `partly_undefined` note: the pairs or runs left out.",
        opt of: Option<u32> => "Of how many.",
    }
}

/// The difference other − base of one value.
///
/// ```
/// let d = taktsim_run::DifferenceEntry { value: Some(0.5), values: Some(vec![0.4, 0.6]), accuracy: vec![] };
/// assert_eq!(d.values.as_ref().map(Vec::len), Some(2));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct DifferenceEntry {
    /// d̄ over the paired seeds, or ȳ − x̄; `None` where a side is undefined.
    pub value: Option<f64>,
    /// For a paired difference, one per paired seed defined on both sides.
    pub values: Option<Vec<f64>>,
    /// Its 95 % interval, or why there is none, and the notes carried from the sides.
    pub accuracy: Vec<DifferenceAccuracy>,
}

impl Encode for DifferenceEntry {
    fn encode(&self) -> Json {
        Json::object([])
            .with_optional("value", self.value.as_ref())
            .with_optional("values", self.values.as_ref())
            .with("accuracy", &self.accuracy)
    }
}

impl Record for DifferenceEntry {
    const EXPECTED: &'static str = "a difference";
    const EXAMPLE: &'static str = "{value: 0.5, accuracy: [{kind: none, reason: too_few_pairs}]}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let value = fields.optional("value");
        let values = fields.optional("values");
        let accuracy = fields.required("accuracy");
        fields.describe_key("value", "The mean difference over the paired seeds, or between the two means when not paired; absent where a side is undefined.");
        fields.describe_key(
            "values",
            "For a paired difference, one per paired seed defined on both sides.",
        );
        fields.describe_key(
            "accuracy",
            "Its own 95 % interval, or why there is none, and the notes carried from the sides.",
        );
        Some(Self {
            value: value?,
            values: values?,
            accuracy: accuracy?,
        })
    }
}

record! {
    /// The interval a verdict reads, at 1 − α/k (ADR-0038 §5).
    ///
    /// ```
    /// let v = taktsim_run::VerdictIntervalEntry { level: 0.99375, half_width: 1.23, lower: -0.13, upper: 2.33, degrees_of_freedom: 19 };
    /// assert!(v.lower < 0.0 && v.upper > 0.0);
    /// ```
    pub struct VerdictIntervalEntry ("a verdict's interval", "{level: 0.95, half_width: 0.5, lower: 0.1, upper: 1.1, degrees_of_freedom: 9}") {
        req level: f64 => "Its level: 1 − 0.05 / `error_rate.judged`, so that all verdicts hold together at 95 %.",
        req half_width: f64 => "Its half-width.",
        req lower: f64 => "Its lower end: above 0, the verdict is `higher`.",
        req upper: f64 => "Its upper end: below 0, the verdict is `lower`.",
        req degrees_of_freedom: u32 => "The degrees of freedom.",
    }
}

/// One value compared, judged or not (ADR-0038 §10).
///
/// ```
/// use taktsim_run::ValueEntry;
///
/// fn verdict(value: &ValueEntry) -> &str { &value.verdict }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValueEntry {
    /// The metric, as in the results.
    pub metric: String,
    /// The row's labels, empty for a metric's only row.
    pub labels: LabelMap,
    /// The unit, the results' base unit.
    pub unit: MetricUnit,
    /// The base's side.
    pub base: WhatIfSide,
    /// The other's side.
    pub other: WhatIfSide,
    /// The span of each side.
    pub over: OverPair,
    /// The difference other − base.
    pub difference: DifferenceEntry,
    /// `higher`, `lower`, `no_significant_difference` or `not_judged`.
    pub verdict: String,
    /// The interval the verdict read; absent when it read none.
    pub verdict_interval: Option<VerdictIntervalEntry>,
    /// `covered` or `nominal` (ADR-0038 §5).
    pub claim: String,
    /// Why the level is nominal: `sequential_stopping`, `windows_differ`,
    /// `floor_not_applied`, `steady_state_short_run_coverage` or `share_of_orders`.
    pub claim_reason: Option<String>,
}

impl Encode for ValueEntry {
    fn encode(&self) -> Json {
        Json::object([])
            .with("metric", &self.metric)
            .with("labels", &self.labels)
            .with("unit", &self.unit)
            .with("base", &self.base)
            .with("other", &self.other)
            .with("over", &self.over)
            .with("difference", &self.difference)
            .with("verdict", &self.verdict)
            .with_optional("verdict_interval", self.verdict_interval.as_ref())
            .with("claim", &self.claim)
            .with_optional("claim_reason", self.claim_reason.as_ref())
    }
}

impl Record for ValueEntry {
    const EXPECTED: &'static str = "a compared value";
    const EXAMPLE: &'static str = "{metric: throughput(sink), verdict: higher}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let metric = fields.required("metric");
        let labels = fields.required("labels");
        let unit = fields.required("unit");
        let base = fields.required("base");
        let other = fields.required("other");
        let over = fields.required("over");
        let difference = fields.required("difference");
        let verdict = fields.required("verdict");
        let verdict_interval = fields.optional("verdict_interval");
        let claim = fields.required("claim");
        let claim_reason = fields.optional("claim_reason");
        fields.describe_key("metric", "The metric, as in the results.");
        fields.describe_key("labels", "Which row of the metric; empty for its only row.");
        fields.describe_key("unit", "The unit, the results' base unit.");
        fields.describe_key("base", "The base's side.");
        fields.describe_key("other", "The other's side.");
        fields.describe_key("over", "The span each side's value covers.");
        fields.describe_key(
            "difference",
            "other − base. To report how large the change is, use its interval in `accuracy`.",
        );
        fields.describe_key("verdict", "`higher`, `lower`, `no_significant_difference` or `not_judged`. To say whether the value changed, use this: it reads `verdict_interval`, not the interval in `difference`.");
        fields.describe_key("verdict_interval", "The interval the verdict read, wider than the difference's own when several values are judged at once; absent when it read none.");
        fields.describe_key("claim", "`covered`: the error rate is shown to hold for this verdict; or `nominal`: it is what the method aims for.");
        fields.describe_key(
            "claim_reason",
            "Why it is nominal: `sequential_stopping`, the number of runs depended on the results; `windows_differ` or `floor_not_applied`, the pair's window could not be applied (see `pairing.window`); `steady_state_short_run_coverage`, short steady-state runs can make intervals too narrow; or `share_of_orders`, a share of a few orders per run, whose interval misses more often than it says.",
        );
        Some(Self {
            metric: metric?,
            labels: labels?,
            unit: unit?,
            base: base?,
            other: other?,
            over: over?,
            difference: difference?,
            verdict: verdict?,
            verdict_interval: verdict_interval?,
            claim: claim?,
            claim_reason: claim_reason?,
        })
    }
}

record! {
    /// How many values got each verdict.
    ///
    /// ```
    /// let c = taktsim_run::WhatIfCounts { higher: 1, lower: 0, no_significant_difference: 2, not_judged: 0 };
    /// assert_eq!(c.higher + c.no_significant_difference, 3);
    /// ```
    pub struct WhatIfCounts ("the counts of verdicts", "{higher: 1, lower: 0, no_significant_difference: 0, not_judged: 0}") {
        req higher: u32 => "Values called higher. The counts are of every entry of `values`; the text view says two values that read the same in words once, so it may count fewer.",
        req lower: u32 => "Values called lower.",
        req no_significant_difference: u32 => "Values with no significant difference.",
        req not_judged: u32 => "Values not judged.",
    }
}

record! {
    /// What is claimed about a wrong higher or lower (ADR-0038 §5).
    ///
    /// ```
    /// let r = taktsim_run::WhatIfErrorRate { stated: 0.05, judged: 1, covered: 1, nominal: 0, per_value: Some(0.05), correction: "bonferroni".into(), scope: "one_comparison".into(), assumes: vec![] };
    /// assert_eq!(r.covered + r.nominal, r.judged);
    /// ```
    pub struct WhatIfErrorRate ("the error rate", "{stated: 0.05, judged: 1}") {
        req stated: f64 => "How often, at most, one or more of this what-if's `higher` and `lower` is wrong.",
        req judged: u32 => "The values judged with an interval, over which `stated` is shared: with more values each verdict is stricter, so ask about few with `--metric`.",
        req covered: u32 => "Of those, the values the claim covers.",
        req nominal: u32 => "Of those, the values judged at a nominal level.",
        opt per_value: Option<f64> => "The share of `stated` each value gets, `stated` / `judged`; absent when no value was judged with an interval.",
        req correction: String => "`bonferroni`.",
        req scope: String => "`one_comparison`: the rate holds for this comparison of two results. Over several what-ifs the rates add up: with m of them, at most m × `stated`.",
        req assumes: Vec<String> => "The assumptions, in words.",
    }
}

record! {
    /// A target row of one side only (ADR-0038 §6).
    ///
    /// ```
    /// let n = taktsim_run::WhatIfNotCompared { metric: "utilization(press)".into(), labels: Default::default(), reason: "only_in_other".into() };
    /// assert_eq!(n.reason, "only_in_other");
    /// ```
    pub struct WhatIfNotCompared ("a row not compared", "{metric: utilization(press), labels: {}, reason: only_in_other}") {
        req metric: String => "The metric.",
        req labels: LabelMap => "The row's labels.",
        req reason: String => "`only_in_base` or `only_in_other`.",
    }
}

/// A row's labels in a document: an object of text, empty for a metric's only row.
///
/// ```
/// let labels = taktsim_run::LabelMap::default();
/// assert!(labels.0.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LabelMap(pub BTreeMap<String, String>);

impl Encode for LabelMap {
    fn encode(&self) -> Json {
        Json::Object(
            self.0
                .iter()
                .map(|(k, v)| (k.clone(), Json::from(v.as_str())))
                .collect(),
        )
    }
}

impl taktsim_model::Decode for LabelMap {
    const EXPECTED: &'static str = "a mapping of text, such as `{state: setup}`";
    const EXAMPLE: &'static str = "{state: setup}";

    fn decode(node: &taktsim_model::Node, cx: &mut taktsim_model::Decoder) -> Option<Self> {
        Labels::decode(node, cx).map(|l| Self(l.0))
    }

    fn schema(schemas: &mut taktsim_model::Schemas) -> Json {
        <Labels as taktsim_model::Decode>::schema(schemas)
    }
}

record! {
    /// A share's interval (ADR-0038 §9).
    ///
    /// ```
    /// let i = taktsim_run::ShareIntervalEntry { lower: 0.12, upper: 0.54, level: 0.95 };
    /// assert!(i.lower < i.upper);
    /// ```
    pub struct ShareIntervalEntry ("a share's interval", "{lower: 0.12, upper: 0.54, level: 0.95}") {
        req lower: f64 => "Its lower bound.",
        req upper: f64 => "Its upper bound.",
        req level: f64 => "0.95.",
    }
}

record! {
    /// What can be said about a share's error.
    ///
    /// ```
    /// let a = taktsim_run::ShareAccuracy { kind: "binomial".into(), method: Some("clopper_pearson".into()), interval: None, reason: None, detail: None, stopping: None };
    /// assert_eq!(a.kind, "binomial");
    /// ```
    pub struct ShareAccuracy ("a share's accuracy", "{kind: binomial, method: clopper_pearson}") {
        req kind: String => "`binomial`, or `none`.",
        opt method: Option<String> => "`clopper_pearson`.",
        opt interval: Option<ShareIntervalEntry> => "The interval.",
        opt reason: Option<NoIntervalReason> => "Why there is none: `no_random_draws` or `undefined_in_run`.",
        opt detail: Option<String> => "In words.",
        opt stopping: Option<String> => "`sequential`, when the side stopped on its precision: the level is nominal.",
    }
}

record! {
    /// One run's share of replications that reach a target.
    ///
    /// ```
    /// let s = taktsim_run::TargetSide { reached: 6, of: 20, undefined: 0, value: Some(0.3), accuracy: vec![] };
    /// assert_eq!(f64::from(s.reached) / f64::from(s.of), 0.3);
    /// ```
    pub struct TargetSide ("one run's share", "{reached: 6, of: 20, undefined: 0, value: 0.3}") {
        req reached: u32 => "Replications that reach it.",
        req of: u32 => "Replications in which the row is defined.",
        req undefined: u32 => "Replications in which it is undefined, left out.",
        opt value: Option<f64> => "The share, m/n; absent when no replication defines the row.",
        req accuracy: Vec<ShareAccuracy> => "Its accuracy.",
    }
}

record! {
    /// One `--target`, as asked and as each run reaches it (ADR-0038 §9).
    ///
    /// ```
    /// use taktsim_run::TargetEntry;
    ///
    /// fn operator(target: &TargetEntry) -> &str { &target.operator }
    /// ```
    pub struct TargetEntry ("a target", "{target: delivered(sink) >= 450 parts, operator: at_least}") {
        req target: String => "The text as given.",
        req metric: String => "The metric.",
        req labels: LabelMap => "The row's labels.",
        req operator: String => "`at_least` or `at_most`.",
        req value: f64 => "The value, in the row's base unit.",
        req unit: MetricUnit => "The row's unit.",
        req base: TargetSide => "The base run's share.",
        opt other: Option<TargetSide> => "The other run's share, with `<OTHER>`.",
    }
}

/// Two stored runs compared (ADR-0038 §10). Nothing passes or fails: the differences
/// and their accuracy are the answer.
///
/// ```
/// use taktsim_run::WhatIfDocument;
///
/// fn verdicts(document: &WhatIfDocument) -> Vec<&str> {
///     document.values.iter().map(|v| v.verdict.as_str()).collect()
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct WhatIfDocument {
    /// The base run.
    pub base: WhatIfRun,
    /// The other run; absent without `<OTHER>`.
    pub other: Option<WhatIfRun>,
    /// What changed between the two; absent without `<OTHER>`.
    pub changes: Option<Vec<ChangeEntry>>,
    /// How the two are paired; absent without `<OTHER>`.
    pub pairing: Option<Pairing>,
    /// What random numbers they do not share.
    pub streams: Streams,
    /// One entry per value compared, in the base result's row order.
    pub values: Vec<ValueEntry>,
    /// The counts of verdicts.
    pub counts: WhatIfCounts,
    /// The claim about a wrong higher or lower.
    pub error_rate: WhatIfErrorRate,
    /// Target rows of one side only.
    pub not_compared: Vec<WhatIfNotCompared>,
    /// One per `--target`, in the order given.
    pub targets: Vec<TargetEntry>,
    /// The build's package version.
    pub taktsim_version: String,
}

impl WhatIfDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::WhatIfDocument;
    ///
    /// fn print(document: &WhatIfDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for WhatIfDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &WHAT_IF_FORMAT)
            .with("base", &self.base)
            .with_optional("other", self.other.as_ref())
            .with_optional("changes", self.changes.as_ref())
            .with_optional("pairing", self.pairing.as_ref())
            .with("streams", &self.streams)
            .with("values", &self.values)
            .with("counts", &self.counts)
            .with("error_rate", &self.error_rate)
            .with("not_compared", &self.not_compared)
            .with("targets", &self.targets)
            .with("taktsim_version", &self.taktsim_version)
    }
}

impl Record for WhatIfDocument {
    const EXPECTED: &'static str = "a what-if";
    const EXAMPLE: &'static str = "{format: taktsim-what-if/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("WhatIf");
    const DESCRIPTION: Option<&'static str> = Some(
        "Two stored runs or experiments compared, paired by seed: each value's difference other − base with its 95 % interval and a verdict corrected for the values judged at once, and the share of replications that reach each target. Nothing passes or fails. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<WhatIfFormat>("format");
        let base = fields.required("base");
        let other = fields.optional("other");
        let changes = fields.optional("changes");
        let pairing = fields.optional("pairing");
        let streams = fields.required("streams");
        let values = fields.required("values");
        let counts = fields.required("counts");
        let error_rate = fields.required("error_rate");
        let not_compared = fields.required("not_compared");
        let targets = fields.required("targets");
        let taktsim_version = fields.required("taktsim_version");
        fields.describe_key("base", "The base run or experiment.");
        fields.describe_key(
            "other",
            "The other one; absent when only targets were asked for.",
        );
        fields.describe_key(
            "changes",
            "What changed between the two models; absent without `other`.",
        );
        fields.describe_key("pairing", "How the two are paired; absent without `other`.");
        fields.describe_key("streams", "What random numbers the two do not share.");
        fields.describe_key(
            "values",
            "One entry per value compared, in the base result's row order.",
        );
        fields.describe_key("counts", "How many values have each verdict.");
        fields.describe_key("error_rate", "The claim about a wrong `higher` or `lower`.");
        fields.describe_key("not_compared", "Rows that only one of the two has.");
        fields.describe_key("targets", "One per `--target`, in the order given.");
        fields.describe_key("taktsim_version", "The version that compared them.");
        format?;
        Some(Self {
            base: base?,
            other: other?,
            changes: changes?,
            pairing: pairing?,
            streams: streams?,
            values: values?,
            counts: counts?,
            error_rate: error_rate?,
            not_compared: not_compared?,
            targets: targets?,
            taktsim_version: taktsim_version?,
        })
    }
}

/// The JSON Schema of a [`WhatIfDocument`].
///
/// ```
/// let schema = taktsim_run::what_if_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-what-if/1");
/// ```
#[must_use]
pub fn what_if_schema() -> Json {
    record_schema::<WhatIfDocument>().with("title", &WHAT_IF_FORMAT)
}
