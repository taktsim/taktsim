//! The what-if document, `taktsim-what-if/1` (ADR-0038 §10): an open record, keys
//! sorted, no time of day, host or path.

use std::collections::BTreeMap;

use taktsim_model::{Encode, Fields, Json, Record, record_schema};
use taktsim_units::SimDuration;

use crate::comparison::{Maybe, encode_values, record};
use crate::result::{Accuracy, AnyJson, Labels, Over, Provenance, format_word};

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
        /// The id as given.
        req id: String,
        /// The stored document's `complete`.
        req complete: bool,
        /// The stored document's `stop_reason`.
        req stop_reason: String,
        /// The counted replications, 1 for one run.
        req replications: u32,
        /// The stored result's provenance, copied whole.
        req provenance: Provenance,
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
    /// `order`, for the order of the components.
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
        /// The base's.
        req base: Vec<u64>,
        /// The other's.
        req other: Vec<u64>,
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
        /// Where the window starts: the latest of the two warm-ups and `floor`.
        req from: SimDuration,
        /// The warm-up the base experiment found or was given.
        req base_warm_up: SimDuration,
        /// The other's.
        req other_warm_up: SimDuration,
        /// A tenth of the shorter of the two horizons: no paired difference starts
        /// earlier.
        req floor: SimDuration,
        /// The sides folded again over the window, `base`, `other` or both; empty when
        /// both warm-ups end at `from`.
        req refolded: Vec<String>,
        /// Why the window could not be applied, when it could not: `traces_not_kept`,
        /// a side whose warm-up ends earlier keeps no trace. The differences are then
        /// over each side's own window, and their claim is nominal: `windows_differ` when
        /// the two warm-ups differ, `floor_not_applied` when they are equal and so one
        /// window, but one that starts before `floor`.
        opt not_applied: Option<String>,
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
        /// Whether the values are paired by seed.
        req paired: bool,
        /// The seeds paired, in order.
        req seeds: Vec<u64>,
        /// The seeds left out, per side.
        req left_out: LeftOut,
        /// Why not paired: `no_common_seeds`, `one_common_seed` or `no_random_draws`.
        opt reason: Option<String>,
        /// For two paired steady-state experiments, the one window their differences
        /// are over.
        opt window: Option<PairWindow>,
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
        /// The ids of components in one model only, sorted.
        req not_shared: Vec<String>,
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
        /// The base's.
        req base: Over,
        /// The other's.
        req other: Over,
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
        /// The difference.
        req mean: f64,
        /// The half-width at `level`.
        req half_width: f64,
        /// 0.95.
        req level: f64,
        /// The standard error.
        req standard_error: f64,
        /// The degrees of freedom of the t quantile.
        req degrees_of_freedom: u32,
        /// The pairs, for a paired difference; the replicated side's runs, for one side
        /// exact.
        opt replications: Option<u32>,
        /// The standard deviation of the pairs' differences, or of the replicated side.
        opt std_dev: Option<f64>,
        /// `sequential`, when a side stopped on its precision: the level is nominal.
        opt stopping: Option<String>,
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
        /// `paired`, `welch`, `one_side_exact`, `none`; or a note carried from a side,
        /// `censored` or `partly_undefined`.
        req kind: String,
        /// The 95 % interval.
        opt interval: Option<DifferenceInterval>,
        /// Why there is no interval.
        opt reason: Option<String>,
        /// In words.
        opt detail: Option<String>,
        /// The side a carried note comes from: `base` or `other`.
        opt side: Option<String>,
        /// A censored note's units inside at the end.
        opt units_inside: Option<f64>,
        /// A `partly_undefined` note: the pairs or runs left out.
        opt undefined: Option<u32>,
        /// Of how many.
        opt of: Option<u32>,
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
        /// 1 − α/k.
        req level: f64,
        /// h.
        req half_width: f64,
        /// d̄ − h.
        req lower: f64,
        /// d̄ + h.
        req upper: f64,
        /// The degrees of freedom.
        req degrees_of_freedom: u32,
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
    pub unit: String,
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
    /// Why the level is nominal: `steady_state_short_run_coverage` or
    /// `sequential_stopping`.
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
        /// Values called higher.
        req higher: u32,
        /// Values called lower.
        req lower: u32,
        /// Values with no significant difference.
        req no_significant_difference: u32,
        /// Values not judged.
        req not_judged: u32,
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
        /// The level for the whole what-if.
        req stated: f64,
        /// The values judged with an interval, k.
        req judged: u32,
        /// Of those, the values the claim covers.
        req covered: u32,
        /// Of those, the values judged at a nominal level.
        req nominal: u32,
        /// α/k; absent when no value was judged with an interval.
        opt per_value: Option<f64>,
        /// `bonferroni`.
        req correction: String,
        /// `one_comparison`.
        req scope: String,
        /// The assumptions, in words.
        req assumes: Vec<String>,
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
        /// The metric.
        req metric: String,
        /// The row's labels.
        req labels: LabelMap,
        /// `only_in_base` or `only_in_other`.
        req reason: String,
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
        /// Its lower bound.
        req lower: f64,
        /// Its upper bound.
        req upper: f64,
        /// 0.95.
        req level: f64,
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
        /// `binomial`, or `none`.
        req kind: String,
        /// `clopper_pearson`.
        opt method: Option<String>,
        /// The interval.
        opt interval: Option<ShareIntervalEntry>,
        /// Why there is none: `no_random_draws` or `undefined_in_run`.
        opt reason: Option<String>,
        /// In words.
        opt detail: Option<String>,
        /// `sequential`, when the side stopped on its precision: the level is nominal.
        opt stopping: Option<String>,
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
        /// Replications that reach it.
        req reached: u32,
        /// Replications in which the row is defined.
        req of: u32,
        /// Replications in which it is undefined, left out.
        req undefined: u32,
        /// The share, m/n; absent when no replication defines the row.
        opt value: Option<f64>,
        /// Its accuracy.
        req accuracy: Vec<ShareAccuracy>,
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
        /// The text as given.
        req target: String,
        /// The metric.
        req metric: String,
        /// The row's labels.
        req labels: LabelMap,
        /// `at_least` or `at_most`.
        req operator: String,
        /// The value, in the row's base unit.
        req value: f64,
        /// The row's unit.
        req unit: String,
        /// The base run's share.
        req base: TargetSide,
        /// The other run's share, with `<OTHER>`.
        opt other: Option<TargetSide>,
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
        "Two stored runs or experiments compared, paired by seed (ADR-0038 §10): each value's difference other − base with its 95 % interval and a verdict corrected for the values judged at once, and the share of replications that reach each target. Nothing passes or fails. Readers ignore unknown keys.",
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
