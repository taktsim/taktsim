//! The short documents of `--format json-summary` (ADR-0052 §1): a stated part of a
//! full document, with the same keys and values and nothing listed per seed or shift,
//! so the size does not grow with the seeds. Each is made from the full document and
//! computes nothing.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_model::{Encode, Fields, Json, Record, record_schema};
use taktsim_units::SimDuration;

use crate::comparison::{
    CheckEntry, Compared, ComparisonDocument, Counts, DataEntry, FitPeriods, GAPS_BEYOND_THRESHOLD,
    Gap, NextStep, RowEntry, SCORE, ThresholdEntry, record,
};
use crate::diagnostic::Diagnostic;
use crate::id::{ExperimentId, RunId};
use crate::metrics::{LATENESS, ON_TIME, ORDER};
use crate::result::{
    Accuracy, AccuracyKind, AccuracyTarget, EXPERIMENT_ID, Metric, MetricValue, Over,
    ResultDocument, Scalar, Unreported, WarmUpReport, describe_all, format_word,
};
use crate::vocabulary::{MetricUnit, NoIntervalReason};
use crate::what_if_document::{
    ChangeEntry, DifferenceAccuracy, LabelMap, OverPair, PairWindow, Pairing, ShareAccuracy,
    ShareIntervalEntry, TargetEntry, TargetSide, ValueEntry, WhatIfCounts, WhatIfDocument,
    WhatIfNotCompared, WhatIfRun,
};

/// The format of a [`ResultSummary`].
///
/// ```
/// assert_eq!(taktsim_run::RESULT_SUMMARY_FORMAT, "taktsim-result-summary/1");
/// ```
pub const RESULT_SUMMARY_FORMAT: &str = "taktsim-result-summary/1";

/// The format of a [`WhatIfSummary`].
///
/// ```
/// assert_eq!(taktsim_run::WHAT_IF_SUMMARY_FORMAT, "taktsim-what-if-summary/1");
/// ```
pub const WHAT_IF_SUMMARY_FORMAT: &str = "taktsim-what-if-summary/1";

/// The format of a [`ComparisonSummary`].
///
/// ```
/// assert_eq!(taktsim_run::COMPARISON_SUMMARY_FORMAT, "taktsim-comparison-summary/1");
/// ```
pub const COMPARISON_SUMMARY_FORMAT: &str = "taktsim-comparison-summary/1";

format_word!(ResultSummaryFormat, RESULT_SUMMARY_FORMAT);
format_word!(WhatIfSummaryFormat, WHAT_IF_SUMMARY_FORMAT);
format_word!(ComparisonSummaryFormat, COMPARISON_SUMMARY_FORMAT);

/// The orders a summary names at most: of a run, those furthest from being on time in
/// every run (ADR-0056 §5); of a what-if, the first that differ (ADR-0052 §1).
const NAMED_ORDERS: usize = 20;

/// The levels of a summary with a line per entry: its keys, and the entries of each
/// list. A value stands on one line.
const LEVELS: usize = 2;

/// A summary as printed.
fn text_of(summary: &impl Encode) -> String {
    let mut text = summary.encode().to_outline(LEVELS);
    text.push('\n');
    text
}

record! {
    /// The interval of a summary's value: what its reader needs to state it.
    ///
    /// ```
    /// let i = taktsim_run::SummaryInterval { half_width: 0.5, level: 0.95, replications: Some(20), stopping: None };
    /// assert_eq!(i.level, 0.95);
    /// ```
    pub struct SummaryInterval ("an interval", "{half_width: 0.5, level: 0.95, replications: 20}") {
        /// The half-width.
        req half_width: f64 => "The interval is `value` plus and minus this, in the value's unit.",
        /// The confidence level.
        req level: f64 => "The confidence level, such as 0.95.",
        /// The runs or pairs it is over.
        opt replications: Option<u32> => "The runs, or the pairs of runs, it is over.",
        /// `sequential`, when the number of runs depended on the results.
        opt stopping: Option<String> => "`sequential` if the number of runs depended on the results: the level is then nominal.",
    }
}

record! {
    /// One accuracy statement, without the sentence that explains it to a person.
    ///
    /// ```
    /// use taktsim_run::{Accuracy, SummaryAccuracy};
    ///
    /// let none = Accuracy::none(taktsim_run::NoIntervalReason::SingleReplication, "one replication has no interval");
    /// let short = SummaryAccuracy::from(&none);
    /// assert_eq!(short.reason, Some("single_replication".into()));
    /// ```
    pub struct SummaryAccuracy ("an accuracy statement", "{kind: none, reason: single_replication}") {
        /// The kind, as in the full document.
        req kind: String => "`sampling`: a confidence interval over runs. `paired`, `welch` and `one_side_exact`: one of a difference. `binomial`: `share_interval`, the interval of a share of runs. `none`: no interval, and `reason` says why. `censored`: units were still inside at the end, and the value would be another had they finished. `partly_undefined`: some runs do not define the value. `ideal_time_not_stated`: performance is about 1 by construction. The full document explains each in its `detail`.",
        /// The interval, for the kinds that have one.
        opt interval: Option<SummaryInterval> => "With `sampling`, `paired`, `welch` and `one_side_exact`: the interval.",
        /// The interval of a share of runs, such as those in which an order was on time.
        opt share_interval: Option<ShareIntervalEntry> => "With `binomial`: the interval of the share of runs.",
        /// `sequential`, when the results chose how many runs there are.
        opt stopping: Option<String> => "With `binomial`: `sequential`, when the results chose how many runs there are, so the level is nominal.",
        /// Why there is no interval.
        opt reason: Option<NoIntervalReason> => "With `none`: why there is no interval, such as `single_replication`. An open word.",
        /// Units still inside at the end.
        opt units_inside: Option<f64> => "With `censored`: the units still inside at the end; over several runs, their mean.",
        /// The runs that leave the value undefined.
        opt undefined: Option<u32> => "With `partly_undefined`: how many runs, or pairs of runs, do not define the value.",
        /// Of how many.
        opt of: Option<u32> => "With `partly_undefined`: of how many.",
        /// The side of a what-if a statement comes from.
        opt side: Option<String> => "In a what-if, the side the statement is about: `base` or `other`.",
        /// The precision asked for.
        opt target: Option<AccuracyTarget> => "The precision `experiment.precision` asks for.",
        /// Whether it was reached.
        opt reached: Option<bool> => "Whether the precision asked for was reached.",
    }
}

impl SummaryAccuracy {
    /// A statement of this kind with nothing else to say.
    fn of_kind(kind: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            interval: None,
            share_interval: None,
            stopping: None,
            reason: None,
            units_inside: None,
            undefined: None,
            of: None,
            side: None,
            target: None,
            reached: None,
        }
    }
}

impl From<&Accuracy> for SummaryAccuracy {
    fn from(full: &Accuracy) -> Self {
        let statement = match &full.kind {
            AccuracyKind::Sampling(interval) => Self {
                interval: Some(SummaryInterval {
                    half_width: interval.half_width,
                    level: interval.level,
                    replications: Some(interval.replications),
                    stopping: interval.stopping.clone(),
                }),
                ..Self::of_kind("sampling")
            },
            AccuracyKind::Binomial { interval, stopping } => Self {
                share_interval: Some(interval.clone()),
                stopping: stopping.clone(),
                ..Self::of_kind("binomial")
            },
            AccuracyKind::None { reason, detail: _ } => Self {
                reason: Some(reason.clone()),
                ..Self::of_kind("none")
            },
            AccuracyKind::Censored {
                units_inside,
                detail: _,
            } => Self {
                units_inside: Some(*units_inside),
                ..Self::of_kind("censored")
            },
            AccuracyKind::PartlyUndefined {
                undefined,
                of,
                detail: _,
            } => Self {
                undefined: Some(*undefined),
                of: Some(*of),
                ..Self::of_kind("partly_undefined")
            },
            AccuracyKind::IdealTimeNotStated { detail: _ } => {
                Self::of_kind("ideal_time_not_stated")
            }
            AccuracyKind::Unknown { kind } => Self::of_kind(kind),
        };
        Self {
            target: full.target,
            reached: full.reached,
            ..statement
        }
    }
}

impl From<&DifferenceAccuracy> for SummaryAccuracy {
    fn from(full: &DifferenceAccuracy) -> Self {
        Self {
            interval: full.interval.as_ref().map(|interval| SummaryInterval {
                half_width: interval.half_width,
                level: interval.level,
                replications: interval.replications,
                stopping: interval.stopping.clone(),
            }),
            reason: full.reason.clone(),
            units_inside: full.units_inside,
            undefined: full.undefined,
            of: full.of,
            side: full.side.clone(),
            ..Self::of_kind(&full.kind)
        }
    }
}

record! {
    /// Which version of the model a result came from.
    ///
    /// ```
    /// let p = taktsim_run::SummaryProvenance { model_hash: "e3b0".into() };
    /// assert_eq!(p.model_hash, "e3b0");
    /// ```
    pub struct SummaryProvenance ("the model's version", "{model_hash: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855}") {
        /// The model hash.
        req model_hash: String => "The hash of the model that ran: another version of it has another.",
    }
}

record! {
    /// The id and the seed of a result's only run.
    ///
    /// ```
    /// let run = taktsim_run::SummaryRun { run_id: None, seed: Some(42) };
    /// assert_eq!(run.seed, Some(42));
    /// ```
    pub struct SummaryRun ("a run's id and seed", "{seed: 42}") {
        /// Its id in the store, if it is kept.
        opt run_id: Option<RunId> => "Its id in the run store, which `trace query` takes; absent if the run was not kept.",
        /// Its seed, if it has one.
        opt seed: Option<u64> => "Its seed; absent for a model that draws nothing.",
    }
}

record! {
    /// One value of a summary's metric.
    ///
    /// ```
    /// use taktsim_run::{Scalar, SummaryValue};
    ///
    /// let value = SummaryValue { labels: None, value: Scalar::Integer(639), accuracy: vec![] };
    /// assert_eq!(value.value, Scalar::Integer(639));
    /// ```
    pub struct SummaryValue ("a value with its accuracy", "{value: 42, accuracy: [{kind: none, reason: single_replication}]}") {
        /// What tells it apart from the other values of its metric.
        opt labels: Option<LabelMap> => "What tells it apart from the other values of its metric.",
        /// The number.
        req value: Scalar => "The value; over several runs, their mean.",
        /// What can be said about its error.
        req accuracy: Vec<SummaryAccuracy> => "What can be said about the value's error.",
    }
}

impl From<&MetricValue> for SummaryValue {
    fn from(full: &MetricValue) -> Self {
        Self {
            labels: full.labels.clone().map(LabelMap),
            value: full.value,
            accuracy: full.accuracy.iter().map(Into::into).collect(),
        }
    }
}

record! {
    /// One metric of a summary, with its unit and the period it is over.
    ///
    /// ```
    /// use taktsim_run::{Over, SummaryMetric};
    ///
    /// let over = Over::At { at: "8h".parse()? };
    /// let metric = SummaryMetric { name: "items_alive".into(), unit: "items".into(), over, values: vec![] };
    /// assert_eq!(metric.unit, "items");
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    pub struct SummaryMetric ("a metric", "{name: delivered(sink), unit: items}") {
        /// Its name.
        req name: String => "Its name, such as `throughput(sink)`; `taktsim describe compare` lists the kinds.",
        /// Its unit.
        req unit: MetricUnit => "The unit of all its values.",
        /// The period it is over.
        req over: Over => "The time it covers.",
        /// Its values.
        req values: Vec<SummaryValue> => "Its values: one, or several told apart by their `labels`.",
    }
}

impl From<&Metric> for SummaryMetric {
    fn from(full: &Metric) -> Self {
        Self {
            name: full.name.clone(),
            unit: full.unit.clone(),
            over: full.over,
            values: full.values.iter().map(Into::into).collect(),
        }
    }
}

record! {
    /// Whether the detected warm-up may be longer than the run could show.
    ///
    /// ```
    /// let found = taktsim_run::SummaryMser5 { at_search_limit: Some(false) };
    /// assert_eq!(found.at_search_limit, Some(false));
    /// ```
    pub struct SummaryMser5 ("what the detection of the warm-up found", "{at_search_limit: false}") {
        /// Whether the warm-up ends where the search does; absent if the run was too
        /// short to search.
        opt at_search_limit: Option<bool> => "Whether the warm-up ends where the search does, so it may be longer; absent if the run was too short to search.",
    }
}

record! {
    /// The warm-up a steady-state result leaves out.
    ///
    /// ```
    /// let w = taktsim_run::SummaryWarmUp { rule: "fixed".into(), length: "2h".parse()?, mser5: None };
    /// assert_eq!(w.rule, "fixed");
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    pub struct SummaryWarmUp ("the warm-up", "{rule: fixed, length: 2h}") {
        /// `fixed` or `mser5`.
        req rule: String => "How its length was chosen: `fixed`, by the model, or `mser5`, found in the runs. An open word.",
        /// Its length.
        req length: SimDuration => "How long it is: the KPIs count from here.",
        /// What the detection found, for the rule `mser5`.
        opt mser5: Option<SummaryMser5> => "With the rule `mser5`: what it found.",
    }
}

impl From<&WarmUpReport> for SummaryWarmUp {
    fn from(full: &WarmUpReport) -> Self {
        Self {
            rule: full.rule.clone(),
            length: full.length,
            mser5: full.mser5.as_ref().map(|found| SummaryMser5 {
                at_search_limit: found.at_search_limit,
            }),
        }
    }
}

/// What `run --format json-summary` prints: the part of a [`ResultDocument`] an agent
/// reads to decide its next step.
///
/// ```
/// use taktsim_run::{ResultDocument, ResultSummary};
///
/// fn short(result: &ResultDocument) -> String { ResultSummary::of(result).to_text() }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ResultSummary {
    /// Whether the run or the experiment finished what was asked.
    pub complete: bool,
    /// Why it stopped.
    pub stop_reason: String,
    /// The id later commands take.
    pub experiment_id: Option<ExperimentId>,
    /// The model's version.
    pub provenance: SummaryProvenance,
    /// The run, when there is only one.
    pub runs: Option<Vec<SummaryRun>>,
    /// How many runs the numbers are over.
    pub replications: u32,
    /// Every value of the result, but for most rows of single orders.
    pub metrics: Vec<SummaryMetric>,
    /// How many orders not on time in every run `metrics` does not name, if any.
    pub more_late_orders: Option<u32>,
    /// What the model declares that the result does not hold.
    pub unreported: Vec<Unreported>,
    /// The warm-up left out, for a steady-state experiment.
    pub warm_up: Option<SummaryWarmUp>,
}

impl ResultSummary {
    /// The summary of `result`.
    ///
    /// ```
    /// use taktsim_run::{ResultDocument, ResultSummary};
    ///
    /// fn complete(result: &ResultDocument) -> bool { ResultSummary::of(result).complete }
    /// ```
    #[must_use]
    pub fn of(result: &ResultDocument) -> Self {
        let late = late_orders(result);
        let named = &late[..late.len().min(NAMED_ORDERS)];
        let more = late.len() - named.len();
        Self {
            complete: result.complete,
            stop_reason: result.stop_reason.clone(),
            experiment_id: result.experiment_id.clone(),
            provenance: SummaryProvenance {
                model_hash: result.provenance.model_hash.to_string(),
            },
            runs: match result.runs.as_slice() {
                [run] => Some(vec![SummaryRun {
                    run_id: run.run_id.clone(),
                    seed: run.seed,
                }]),
                _ => None,
            },
            replications: u32::try_from(result.runs.len()).unwrap_or(u32::MAX),
            metrics: metrics_of(result, named),
            // An order list holds at most 65,535 orders.
            more_late_orders: (more > 0).then(|| u32::try_from(more).unwrap_or(u32::MAX)),
            unreported: result.unreported.clone(),
            warm_up: result.warm_up.as_ref().map(Into::into),
        }
    }

    /// The summary as printed: keys sorted, a line per metric, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::ResultSummary;
    ///
    /// fn print(summary: &ResultSummary) -> String { summary.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        text_of(self)
    }
}

/// The order a value is about, if it is about one.
fn order_of(value: &MetricValue) -> Option<&str> {
    value.labels.as_ref()?.get(ORDER).map(String::as_str)
}

/// The orders not on time in every run, the worst first: on time in the fewest runs, then
/// the latest on average, then in the order of the list.
fn late_orders(result: &ResultDocument) -> Vec<&str> {
    let rows = |name: &'static str| {
        let of = result.metrics.iter().filter(move |m| m.name == name);
        of.flat_map(|metric| &metric.values)
            .filter_map(|value| Some((order_of(value)?, value.value.as_f64()?)))
    };
    let lateness: BTreeMap<&str, f64> = rows(LATENESS).collect();
    let by = |order: &str| lateness.get(order).copied().unwrap_or_default();
    let mut late: Vec<(&str, f64)> = rows(ON_TIME).filter(|(_, share)| *share < 1.0).collect();
    late.sort_by(|a, b| {
        let share = a.1.total_cmp(&b.1);
        share.then_with(|| by(b.0).total_cmp(&by(a.0)))
    });
    late.into_iter().map(|(order, _)| order).collect()
}

/// The metrics of a summary: all but most rows of single orders, since a list can hold
/// thousands (ADR-0056 §5). The orders in `named` keep their share on time and their
/// lateness.
fn metrics_of(result: &ResultDocument, named: &[&str]) -> Vec<SummaryMetric> {
    result
        .metrics
        .iter()
        .map(|metric| {
            let told = [ON_TIME, LATENESS].contains(&metric.name.as_str());
            let kept = metric
                .values
                .iter()
                .filter(|value| order_of(value).is_none_or(|order| told && named.contains(&order)));
            SummaryMetric {
                values: kept.map(Into::into).collect(),
                name: metric.name.clone(),
                unit: metric.unit.clone(),
                over: metric.over,
            }
        })
        .filter(|metric| !metric.values.is_empty())
        .collect()
}

impl Encode for ResultSummary {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &RESULT_SUMMARY_FORMAT)
            .with("complete", &self.complete)
            .with("stop_reason", &self.stop_reason)
            .with_optional("experiment_id", self.experiment_id.as_ref())
            .with("provenance", &self.provenance)
            .with_optional("runs", self.runs.as_ref())
            .with("replications", &self.replications)
            .with("metrics", &self.metrics)
            .with_optional("more_late_orders", self.more_late_orders.as_ref())
            .with("unreported", &self.unreported)
            .with_optional("warm_up", self.warm_up.as_ref())
    }
}

impl Record for ResultSummary {
    const EXPECTED: &'static str = "a result's summary";
    const EXAMPLE: &'static str = "{format: taktsim-result-summary/1, complete: true}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The short form of a result: a part of `taktsim-result/1` with the same keys and values. Left out: each run's own entry and values, the shifts, the sentences that explain an accuracy statement, and the orders that went well: a row for one order is only in `order_on_time()` and `order_lateness()`, and only for the 20 orders furthest from being on time in every run: those not on time in the most runs, and of these the latest on average. Their rows stand in the order of the list, not worst first. Which orders were on time and lost units to scrap is not here: `order_on_time_in_full()` has only its share, and `--format json` has a row for every order. `more_late_orders` counts the others that were not on time in every run. Readers use `complete` to decide and ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ResultSummaryFormat>("format");
        let complete = fields.required("complete");
        let stop_reason = fields.required("stop_reason");
        let experiment_id = fields.optional("experiment_id");
        let provenance = fields.required("provenance");
        let runs = fields.optional("runs");
        fields.describe_key(
            "runs",
            "The run, when there is only one. The id of one run of several: `runs[].run_id` with `--format json`; for a list of seeds also `run` with that one `--seed`, which returns the stored run (not for a model with `experiment.precision`, where one seed starts another experiment).",
        );
        let replications = fields.required("replications");
        fields.describe_key(
            "replications",
            "How many runs the numbers are over. In an experiment that was cut short, those that finished; if none did, 1, the run that was cut.",
        );
        let metrics = fields.required("metrics");
        let more_late_orders = fields.optional("more_late_orders");
        fields.describe_key(
            "more_late_orders",
            "How many more orders were not on time in every run than the 20 that `order_on_time()` and `order_lateness()` name here; absent if they name all. `--format json` has a row for every order.",
        );
        let unreported = fields.required("unreported");
        let warm_up = fields.optional("warm_up");
        describe_all(
            fields,
            &[
                (
                    "complete",
                    "Whether the run, or the experiment, finished what was asked. If not, do not compare its numbers with a complete result.",
                ),
                (
                    "stop_reason",
                    "Why it stopped, such as `horizon`, `seeds_finished`, `precision_reached` or `event_limit`. An open word that only explains: decide by `complete`.",
                ),
                ("experiment_id", EXPERIMENT_ID),
                ("provenance", "Which version of the model it came from."),
                (
                    "metrics",
                    "What the runs measured. Over several runs, each value is the mean over them.",
                ),
                (
                    "unreported",
                    "What the model declares in `observe` or `experiment.precision` and this result has no value for.",
                ),
                (
                    "warm_up",
                    "For a steady-state experiment: the time at the start that the KPIs leave out.",
                ),
            ],
        );
        format?;
        Some(Self {
            complete: complete?,
            stop_reason: stop_reason?,
            experiment_id: experiment_id?,
            provenance: provenance?,
            runs: runs?,
            replications: replications?,
            metrics: metrics?,
            more_late_orders: more_late_orders?,
            unreported: unreported?,
            warm_up: warm_up?,
        })
    }
}

/// The JSON Schema of a [`ResultSummary`].
///
/// ```
/// let schema = taktsim_run::result_summary_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-result-summary/1");
/// ```
#[must_use]
pub fn result_summary_schema() -> Json {
    record_schema::<ResultSummary>().with("title", &RESULT_SUMMARY_FORMAT)
}

record! {
    /// One of the two results a what-if compares.
    ///
    /// ```
    /// fn runs(side: &taktsim_run::SummaryCompared) -> u32 { side.replications }
    /// ```
    pub struct SummaryCompared ("a run or experiment compared", "{id: exp-…, replications: 20}") {
        /// The id as given.
        req id: String => "The id as given.",
        /// Whether the stored result is complete.
        req complete: bool => "The stored document's `complete`.",
        /// Why it stopped.
        req stop_reason: String => "The stored document's `stop_reason`.",
        /// Its runs.
        req replications: u32 => "The counted replications, 1 for one run.",
        /// The model's version.
        req provenance: SummaryProvenance => "Which version of the model it came from.",
    }
}

impl From<&WhatIfRun> for SummaryCompared {
    fn from(full: &WhatIfRun) -> Self {
        Self {
            id: full.id.clone(),
            complete: full.complete,
            stop_reason: full.stop_reason.clone(),
            replications: full.replications,
            provenance: SummaryProvenance {
                model_hash: full.provenance.model_hash.to_string(),
            },
        }
    }
}

impl From<&Compared> for SummaryCompared {
    fn from(full: &Compared) -> Self {
        Self {
            id: full.id.clone(),
            complete: full.complete,
            stop_reason: full.stop_reason.clone(),
            replications: full.replications,
            provenance: SummaryProvenance {
                model_hash: full.provenance.model_hash.to_string(),
            },
        }
    }
}

record! {
    /// Whether the two results are paired by seed, without the seeds.
    ///
    /// ```
    /// let p = taktsim_run::SummaryPairing { paired: false, reason: Some("no_common_seeds".into()), window: None };
    /// assert!(!p.paired);
    /// ```
    pub struct SummaryPairing ("the pairing", "{paired: true}") {
        /// Whether the values are paired by seed.
        req paired: bool => "Whether the values are paired by seed.",
        /// Why not.
        opt reason: Option<String> => "Why not paired: `no_common_seeds`, `one_common_seed` or `no_random_draws`.",
        /// The one window of two steady-state experiments.
        opt window: Option<PairWindow> => "For two paired steady-state experiments, the one window their differences are over.",
    }
}

impl From<&Pairing> for SummaryPairing {
    fn from(full: &Pairing) -> Self {
        Self {
            paired: full.paired,
            reason: full.reason.clone(),
            window: full.window.clone(),
        }
    }
}

record! {
    /// One side's value in a what-if.
    ///
    /// ```
    /// let side = taktsim_run::SummarySide { value: Some(2.0) };
    /// assert_eq!(side.value, Some(2.0));
    /// ```
    pub struct SummarySide ("one side's value", "{value: 0.5}") {
        /// The value; absent where undefined.
        opt value: Option<f64> => "The value; absent where undefined. The full document has its accuracy.",
    }
}

record! {
    /// A difference other − base with its accuracy.
    ///
    /// ```
    /// let d = taktsim_run::SummaryDifference { value: Some(0.5), accuracy: vec![] };
    /// assert_eq!(d.value, Some(0.5));
    /// ```
    pub struct SummaryDifference ("a difference", "{value: 0.5, accuracy: [{kind: none, reason: too_few_pairs}]}") {
        /// The difference; absent where a side is undefined.
        opt value: Option<f64> => "The mean difference over the paired seeds, or between the two means when not paired; absent where a side is undefined.",
        /// Its interval, or why there is none.
        req accuracy: Vec<SummaryAccuracy> => "Its own 95 % interval, or why there is none, and the notes carried from the sides.",
    }
}

record! {
    /// The interval a verdict reads.
    ///
    /// ```
    /// let v = taktsim_run::SummaryVerdictInterval { lower: 0.1, upper: 1.1, level: 0.95 };
    /// assert!(v.lower > 0.0);
    /// ```
    pub struct SummaryVerdictInterval ("a verdict's interval", "{lower: 0.1, upper: 1.1, level: 0.99}") {
        /// Its lower end.
        req lower: f64 => "Its lower end: above 0, the verdict is `higher`.",
        /// Its upper end.
        req upper: f64 => "Its upper end: below 0, the verdict is `lower`.",
        /// Its level.
        req level: f64 => "Its level: 95 % corrected for the number of values judged at once.",
    }
}

record! {
    /// One value a what-if compared.
    ///
    /// ```
    /// fn verdict(value: &taktsim_run::SummaryComparison) -> &str { &value.verdict }
    /// ```
    pub struct SummaryComparison ("a compared value", "{metric: throughput(sink), verdict: higher}") {
        /// The metric.
        req metric: String => "The metric, as in the results.",
        /// The row's labels, empty for a metric's only row.
        req labels: LabelMap => "Which row of the metric; empty for its only row.",
        /// The unit.
        req unit: MetricUnit => "The unit, the results' base unit.",
        /// The base's value.
        req base: SummarySide => "The base's side.",
        /// The other's value.
        req other: SummarySide => "The other's side.",
        /// The period each value is over.
        req over: OverPair => "The span each side's value covers.",
        /// The difference other − base.
        req difference: SummaryDifference => "other − base. To report how large the change is, use its interval in `accuracy`.",
        /// The verdict.
        req verdict: String => "`higher`, `lower`, `no_significant_difference` or `not_judged`.",
        /// The interval the verdict read; absent when it read none.
        opt verdict_interval: Option<SummaryVerdictInterval> => "The interval the verdict read, wider than the difference's own when several values are judged at once; absent when it read none.",
        /// `covered` or `nominal`.
        req claim: String => "`covered` if the stated error rate holds for this verdict, `nominal` if it holds only nominally.",
        /// Why it is nominal.
        opt claim_reason: Option<String> => "Why nominal: `sequential_stopping`, the number of runs depended on the results; `windows_differ` or `floor_not_applied`, the window of a pair could not be applied (see `pairing.window`); `steady_state_short_run_coverage`, short steady-state runs can make intervals too narrow; `share_of_orders`, a share of a few orders per run, whose interval misses more often than it says.",
    }
}

impl From<&ValueEntry> for SummaryComparison {
    fn from(full: &ValueEntry) -> Self {
        Self {
            metric: full.metric.clone(),
            labels: full.labels.clone(),
            unit: full.unit.clone(),
            base: SummarySide {
                value: full.base.value,
            },
            other: SummarySide {
                value: full.other.value,
            },
            over: full.over.clone(),
            difference: SummaryDifference {
                value: full.difference.value,
                accuracy: full.difference.accuracy.iter().map(Into::into).collect(),
            },
            verdict: full.verdict.clone(),
            verdict_interval: full.verdict_interval.as_ref().map(|interval| {
                SummaryVerdictInterval {
                    lower: interval.lower,
                    upper: interval.upper,
                    level: interval.level,
                }
            }),
            claim: full.claim.clone(),
            claim_reason: full.claim_reason.clone(),
        }
    }
}

record! {
    /// How often a higher or lower may be wrong.
    ///
    /// ```
    /// let r = taktsim_run::SummaryErrorRate { stated: 0.05, judged: 2, covered: 1, nominal: 1 };
    /// assert_eq!(r.covered + r.nominal, r.judged);
    /// ```
    pub struct SummaryErrorRate ("the error rate", "{stated: 0.05, judged: 1, covered: 1, nominal: 0}") {
        /// The level for the whole what-if.
        req stated: f64 => "The chance that any `higher` or `lower` of the whole what-if is wrong.",
        /// The values judged with an interval.
        req judged: u32 => "The values judged with an interval, over which `stated` is shared.",
        /// Of those, the values the claim covers.
        req covered: u32 => "Of those, the values the claim covers.",
        /// Of those, the values judged at a nominal level.
        req nominal: u32 => "Of those, the values judged at a nominal level.",
    }
}

record! {
    /// What can be said about a share's error.
    ///
    /// ```
    /// let a = taktsim_run::SummaryShareAccuracy { kind: "none".into(), interval: None, reason: Some("no_random_draws".into()), stopping: None };
    /// assert_eq!(a.kind, "none");
    /// ```
    pub struct SummaryShareAccuracy ("a share's accuracy", "{kind: binomial, interval: {lower: 0.12, upper: 0.54, level: 0.95}}") {
        /// `binomial`, or `none`.
        req kind: String => "`binomial`, or `none`.",
        /// The interval.
        opt interval: Option<ShareIntervalEntry> => "The interval.",
        /// Why there is none.
        opt reason: Option<NoIntervalReason> => "Why there is none: `no_random_draws` or `undefined_in_run`.",
        /// `sequential`, when the number of runs depended on the results.
        opt stopping: Option<String> => "`sequential`, when the side stopped on its precision: the level is nominal.",
    }
}

impl From<&ShareAccuracy> for SummaryShareAccuracy {
    fn from(full: &ShareAccuracy) -> Self {
        Self {
            kind: full.kind.clone(),
            interval: full.interval.clone(),
            reason: full.reason.clone(),
            stopping: full.stopping.clone(),
        }
    }
}

record! {
    /// One result's share of runs that reach a target.
    ///
    /// ```
    /// let s = taktsim_run::SummaryShare { reached: 6, of: 20, undefined: 0, value: Some(0.3), accuracy: vec![] };
    /// assert_eq!(s.reached, 6);
    /// ```
    pub struct SummaryShare ("a share of runs", "{reached: 6, of: 20, undefined: 0, value: 0.3}") {
        /// Runs that reach it.
        req reached: u32 => "Replications that reach it.",
        /// Runs that define the value.
        req of: u32 => "Replications in which the row is defined.",
        /// Runs that do not, left out.
        req undefined: u32 => "Replications in which it is undefined, left out.",
        /// The share.
        opt value: Option<f64> => "The share, reached / of; absent when no replication defines the row.",
        /// Its accuracy.
        req accuracy: Vec<SummaryShareAccuracy> => "Its accuracy.",
    }
}

impl From<&TargetSide> for SummaryShare {
    fn from(full: &TargetSide) -> Self {
        Self {
            reached: full.reached,
            of: full.of,
            undefined: full.undefined,
            value: full.value,
            accuracy: full.accuracy.iter().map(Into::into).collect(),
        }
    }
}

record! {
    /// One `--target`, and how often each result reaches it.
    ///
    /// ```
    /// fn asked(target: &taktsim_run::SummaryTarget) -> &str { &target.target }
    /// ```
    pub struct SummaryTarget ("a target", "{target: delivered(sink) >= 450 parts}") {
        /// The text as given.
        req target: String => "The text as given.",
        /// The base's share.
        req base: SummaryShare => "The base's share.",
        /// The other's share, with `<OTHER>`.
        opt other: Option<SummaryShare> => "The other's share, with `<OTHER>`.",
    }
}

impl From<&TargetEntry> for SummaryTarget {
    fn from(full: &TargetEntry) -> Self {
        Self {
            target: full.target.clone(),
            base: (&full.base).into(),
            other: full.other.as_ref().map(Into::into),
        }
    }
}

/// The path of a change of the order list.
const ORDERS: &str = "orders";

/// Leaves in a change of the order list only the orders that differ, matched by id, and of
/// those the first [`NAMED_ORDERS`]: in the order of the base's list, then of the other's.
/// Returns how many more differ.
fn shorten_orders(change: &mut ChangeEntry) -> usize {
    let id = |order: &Json| order["id"].as_str().map(str::to_owned);
    let orders = |list: &Option<Json>| -> Vec<(String, Json)> {
        let list = list.as_ref().and_then(Json::as_array).unwrap_or_default();
        let named = list.iter().filter_map(|o| Some((id(o)?, o.clone())));
        named.collect()
    };
    let (base, other) = (orders(&change.base), orders(&change.other));
    let in_base: BTreeMap<&String, &Json> = base.iter().map(|(id, order)| (id, order)).collect();
    let in_other: BTreeMap<&String, &Json> = other.iter().map(|(id, order)| (id, order)).collect();

    let changed = base.iter().filter(|(id, o)| in_other.get(id) != Some(&o));
    let added = other.iter().filter(|(id, _)| !in_base.contains_key(id));
    let differ: Vec<&String> = changed.chain(added).map(|(id, _)| id).collect();
    let named: BTreeSet<&String> = differ.iter().take(NAMED_ORDERS).copied().collect();

    let base_shared = base.iter().filter(|(id, _)| in_other.contains_key(id));
    let other_shared = other.iter().filter(|(id, _)| in_base.contains_key(id));
    if !base_shared
        .map(|(id, _)| id)
        .eq(other_shared.map(|(id, _)| id))
    {
        change.what = Some("order".to_owned());
    }
    for list in [&mut change.base, &mut change.other] {
        if let Some(Json::Array(list)) = list {
            list.retain(|order| id(order).is_some_and(|id| named.contains(&id)));
        }
    }
    differ.len() - named.len()
}

/// What `what-if --format json-summary` prints: the part of a [`WhatIfDocument`] an
/// agent reads to decide its next step.
///
/// ```
/// use taktsim_run::{WhatIfDocument, WhatIfSummary};
///
/// fn short(document: &WhatIfDocument) -> String { WhatIfSummary::of(document).to_text() }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct WhatIfSummary {
    /// The base result.
    pub base: SummaryCompared,
    /// The other result; absent without `<OTHER>`.
    pub other: Option<SummaryCompared>,
    /// What changed between the two models, of two order lists at most 20 orders that
    /// differ; absent without `<OTHER>`.
    pub changes: Option<Vec<ChangeEntry>>,
    /// How many orders that differ `changes` does not name, if any.
    pub more_changed_orders: Option<u32>,
    /// Whether the two are paired; absent without `<OTHER>`.
    pub pairing: Option<SummaryPairing>,
    /// Every value compared.
    pub values: Vec<SummaryComparison>,
    /// The counts of verdicts.
    pub counts: WhatIfCounts,
    /// How often a higher or lower may be wrong.
    pub error_rate: SummaryErrorRate,
    /// The rows of one side only.
    pub not_compared: Vec<WhatIfNotCompared>,
    /// One per `--target`.
    pub targets: Vec<SummaryTarget>,
}

impl WhatIfSummary {
    /// The summary of `document`.
    ///
    /// ```
    /// use taktsim_run::{WhatIfDocument, WhatIfSummary};
    ///
    /// fn higher(document: &WhatIfDocument) -> u32 { WhatIfSummary::of(document).counts.higher }
    /// ```
    #[must_use]
    pub fn of(document: &WhatIfDocument) -> Self {
        let mut changes = document.changes.clone();
        let more = changes
            .iter_mut()
            .flatten()
            .filter(|change| change.path == ORDERS)
            .map(shorten_orders)
            .sum::<usize>();
        Self {
            base: (&document.base).into(),
            other: document.other.as_ref().map(Into::into),
            changes,
            // Two order lists hold at most 65,535 orders each.
            more_changed_orders: (more > 0).then(|| u32::try_from(more).unwrap_or(u32::MAX)),
            pairing: document.pairing.as_ref().map(Into::into),
            values: document.values.iter().map(Into::into).collect(),
            counts: document.counts.clone(),
            error_rate: SummaryErrorRate {
                stated: document.error_rate.stated,
                judged: document.error_rate.judged,
                covered: document.error_rate.covered,
                nominal: document.error_rate.nominal,
            },
            not_compared: document.not_compared.clone(),
            targets: document.targets.iter().map(Into::into).collect(),
        }
    }

    /// The summary as printed: keys sorted, a line per value, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::WhatIfSummary;
    ///
    /// fn print(summary: &WhatIfSummary) -> String { summary.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        text_of(self)
    }
}

impl Encode for WhatIfSummary {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &WHAT_IF_SUMMARY_FORMAT)
            .with("base", &self.base)
            .with_optional("other", self.other.as_ref())
            .with_optional("changes", self.changes.as_ref())
            .with_optional("more_changed_orders", self.more_changed_orders.as_ref())
            .with_optional("pairing", self.pairing.as_ref())
            .with("values", &self.values)
            .with("counts", &self.counts)
            .with("error_rate", &self.error_rate)
            .with("not_compared", &self.not_compared)
            .with("targets", &self.targets)
    }
}

impl Record for WhatIfSummary {
    const EXPECTED: &'static str = "a what-if's summary";
    const EXAMPLE: &'static str = "{format: taktsim-what-if-summary/1}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The short form of a what-if: a part of `taktsim-what-if/1` with the same keys and values. Left out: the seeds, each run's own values, each side's own accuracy, the sentences that explain a statement, and of two order lists that differ the orders both have alike and those past the first 20 that differ. Nothing passes or fails. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<WhatIfSummaryFormat>("format");
        let base = fields.required("base");
        let other = fields.optional("other");
        let changes = fields.optional("changes");
        let more_changed_orders = fields.optional("more_changed_orders");
        fields.describe_key(
            "changes",
            "What changed between the two models; absent without a second result. Under `orders`, `base` and `other` hold not the whole lists but the orders that differ: changed, or in one list only. They name at most 20, in the order of the base's list, then the other's. `what: order` there says that the orders both lists have stand in another sequence; `--format json` shows which.",
        );
        fields.describe_key(
            "more_changed_orders",
            "How many more orders differ than the 20 that `changes` names; absent if it names all. `--format json` has both lists whole.",
        );
        let pairing = fields.optional("pairing");
        let values = fields.required("values");
        let counts = fields.required("counts");
        let error_rate = fields.required("error_rate");
        let not_compared = fields.required("not_compared");
        let targets = fields.required("targets");
        describe_all(
            fields,
            &[
                ("base", "The base result."),
                (
                    "other",
                    "The other result; absent when only targets were asked for.",
                ),
                (
                    "pairing",
                    "Whether the two are paired by seed; absent without `other`.",
                ),
                ("values", "Every value compared."),
                ("counts", "How many values have each verdict."),
                (
                    "error_rate",
                    "How often a `higher` or `lower` may be wrong.",
                ),
                ("not_compared", "The rows that only one of the two has."),
                (
                    "targets",
                    "One entry per `--target`: how often each result reaches it.",
                ),
            ],
        );
        format?;
        Some(Self {
            base: base?,
            other: other?,
            changes: changes?,
            more_changed_orders: more_changed_orders?,
            pairing: pairing?,
            values: values?,
            counts: counts?,
            error_rate: error_rate?,
            not_compared: not_compared?,
            targets: targets?,
        })
    }
}

/// The JSON Schema of a [`WhatIfSummary`].
///
/// ```
/// let schema = taktsim_run::what_if_summary_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-what-if-summary/1");
/// ```
#[must_use]
pub fn what_if_summary_schema() -> Json {
    record_schema::<WhatIfSummary>().with("title", &WHAT_IF_SUMMARY_FORMAT)
}

record! {
    /// How much of the data a comparison used.
    ///
    /// ```
    /// let o = taktsim_run::SummaryObservations { rows: 3, used: 2, unused: 1, readings: Some(2) };
    /// assert_eq!(o.rows, o.used + o.unused);
    /// ```
    pub struct SummaryObservations ("how much of the data was used", "{rows: 3, used: 2, unused: 1}") {
        /// Its data rows.
        req rows: u64 => "The file's data rows.",
        /// Rows read into a measured value.
        req used: u64 => "Rows read into a measured value.",
        /// Rows not used.
        req unused: u64 => "Rows not used; the full document says why, in `unused`.",
        /// The readings of events and held values.
        opt readings: Option<u64> => "For the checks of events and held values: their readings in the periods compared, not left out. Fewer than 10 are too few to judge them.",
    }
}

record! {
    /// The data a comparison read.
    ///
    /// ```
    /// fn rows(against: &taktsim_run::SummaryAgainst) -> u64 { against.observations.rows }
    /// ```
    pub struct SummaryAgainst ("what was compared with", "{observations: {rows: 3, used: 2, unused: 1}}") {
        /// The observation file.
        req observations: SummaryObservations => "The observation file.",
    }
}

record! {
    /// The gap of a compared value, with the ends of its interval.
    ///
    /// ```
    /// let gap = taktsim_run::SummaryGap { value: 0.02, lower: Some(0.01), upper: Some(0.03) };
    /// assert!(gap.lower > Some(0.0));
    /// ```
    pub struct SummaryGap ("a gap", "{value: 0.02, lower: 0.01, upper: 0.03}") {
        /// Simulated minus measured.
        req value: f64 => "Simulated minus measured, in the value's unit.",
        /// The interval's lower end.
        opt lower: Option<f64> => "The interval's lower end: above 0, the model is higher than the data.",
        /// The interval's upper end.
        opt upper: Option<f64> => "The interval's upper end: below 0, the model is lower than the data.",
    }
}

impl From<&Gap> for SummaryGap {
    fn from(full: &Gap) -> Self {
        Self {
            value: full.value,
            lower: full.lower,
            upper: full.upper,
        }
    }
}

record! {
    /// One value of a comparison with measured data.
    ///
    /// ```
    /// fn verdict(value: &taktsim_run::SummaryCheck) -> &str { &value.verdict }
    /// ```
    pub struct SummaryCheck ("a compared value", "{metric: throughput(sink), verdict: agrees}") {
        /// The metric.
        req metric: String => "The metric, as in the result.",
        /// The data it was compared with.
        req data: DataEntry => "The data it was compared with.",
        /// Which row of the metric.
        req row: RowEntry => "Which row of the metric.",
        /// The unit.
        req unit: MetricUnit => "The unit of the values, the result's base unit.",
        /// The simulated side.
        req simulated: SummarySide => "The simulated side.",
        /// The measured side.
        req measured: SummarySide => "The measured side.",
        /// The gap.
        opt gap: Option<SummaryGap> => "The gap and its interval; absent when a side has no value.",
        /// The threshold.
        req threshold: ThresholdEntry => "The threshold.",
        /// The verdict.
        req verdict: String => "`agrees`, `differs`, `cannot_tell_yet` or `not_judged`.",
        /// Why it cannot be told or was not judged.
        opt reason: Option<String> => "For `cannot_tell_yet`: `not_shown_within`, `readings_fall_short` or `too_few_readings`; the comparison fails for the last two. For `not_judged`: `no_spread`, `no_measured_value`, `undefined_in_run` or `too_few_runs`.",
        /// How large the gap is, in standard errors.
        opt score: Option<f64> => "How far the model is from the data: the size of the gap in standard errors of both sides. About 1 is what chance alone makes. Absent without an interval.",
        /// Whether the gap itself is larger than the threshold.
        opt gap_beyond_threshold: Option<bool> => "Whether the gap itself is larger than the threshold; absent without a gap.",
        /// What would help.
        opt next_step: Option<NextStep> => "For `cannot_tell_yet` and `not_judged`: which data would help, where any would.",
    }
}

impl From<&CheckEntry> for SummaryCheck {
    fn from(full: &CheckEntry) -> Self {
        Self {
            metric: full.metric.clone(),
            data: full.data.clone(),
            row: full.row.clone(),
            unit: full.unit.clone(),
            simulated: SummarySide {
                value: full.simulated.value,
            },
            measured: SummarySide {
                value: full.measured.value,
            },
            gap: full.gap.as_ref().map(Into::into),
            threshold: full.threshold.clone(),
            verdict: full.verdict.clone(),
            reason: full.reason.clone(),
            score: full.score,
            gap_beyond_threshold: full.gap_beyond_threshold,
            next_step: full.next_step.clone(),
        }
    }
}

record! {
    /// How often a comparison's `differs` may be wrong, without its assumptions.
    ///
    /// ```
    /// let rate = taktsim_run::SummaryCompareRate { stated: 0.05, judged: 7 };
    /// assert_eq!(rate.judged, 7);
    /// ```
    pub struct SummaryCompareRate ("the error rate", "{stated: 0.05, judged: 7}") {
        /// The level for the whole comparison.
        req stated: f64 => "How often a correct model gets one `differs` or more, at most, under the assumptions in the full document.",
        /// The values judged with an interval.
        req judged: u32 => "The values judged with an interval, over which that level is shared.",
    }
}

/// What `compare --format json-summary` prints: the part of a [`ComparisonDocument`] an
/// agent reads to decide its next step.
///
/// ```
/// use taktsim_run::{ComparisonDocument, ComparisonSummary};
///
/// fn short(document: &ComparisonDocument) -> String { ComparisonSummary::of(document).to_text() }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ComparisonSummary {
    /// Whether the comparison passed.
    pub passed: bool,
    /// What made it fail.
    pub failed_because: Vec<String>,
    /// The stored run or experiment.
    pub compared: SummaryCompared,
    /// The data.
    pub against: SummaryAgainst,
    /// Every value compared.
    pub checks: Vec<SummaryCheck>,
    /// The counts of verdicts.
    pub counts: Counts,
    /// How many values have a gap larger than their threshold.
    pub gaps_beyond_threshold: Option<u32>,
    /// How far the model is from the data.
    pub score: Option<f64>,
    /// How often a `differs` may be wrong.
    pub error_rate: SummaryCompareRate,
    /// Which part of the periods was compared, if the checks file fits a model to the others.
    pub fit_periods: Option<FitPeriods>,
    /// The warnings but `compare.not_shown_within`, whose facts are in its value.
    pub warnings: Vec<Diagnostic>,
}

impl ComparisonSummary {
    /// The summary of `document`.
    ///
    /// ```
    /// use taktsim_run::{ComparisonDocument, ComparisonSummary};
    ///
    /// fn passed(document: &ComparisonDocument) -> bool { ComparisonSummary::of(document).passed }
    /// ```
    #[must_use]
    pub fn of(document: &ComparisonDocument) -> Self {
        let observations = &document.against.observations;
        Self {
            passed: document.passed,
            failed_because: document.failed_because.clone(),
            compared: (&document.compared).into(),
            against: SummaryAgainst {
                observations: SummaryObservations {
                    rows: observations.rows,
                    used: observations.used,
                    unused: observations.unused,
                    readings: observations.readings,
                },
            },
            checks: document.checks.iter().map(Into::into).collect(),
            counts: document.counts.clone(),
            gaps_beyond_threshold: document.gaps_beyond_threshold,
            score: document.score,
            error_rate: SummaryCompareRate {
                stated: document.error_rate.stated,
                judged: document.error_rate.judged,
            },
            fit_periods: document.fit_periods.clone(),
            warnings: document
                .warnings
                .iter()
                .filter(|w| w.type_name != "compare.not_shown_within")
                .map(|w| Diagnostic {
                    found: None,
                    allowed: None,
                    example: None,
                    ..w.clone()
                })
                .collect(),
        }
    }

    /// The summary as printed: keys sorted, a line per value, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::ComparisonSummary;
    ///
    /// fn print(summary: &ComparisonSummary) -> String { summary.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        text_of(self)
    }
}

impl Encode for ComparisonSummary {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &COMPARISON_SUMMARY_FORMAT)
            .with("passed", &self.passed)
            .with("failed_because", &self.failed_because)
            .with("compared", &self.compared)
            .with("against", &self.against)
            .with("checks", &self.checks)
            .with("counts", &self.counts)
            .with_optional("gaps_beyond_threshold", self.gaps_beyond_threshold.as_ref())
            .with_optional("score", self.score.as_ref())
            .with("error_rate", &self.error_rate)
            .with_optional("fit_periods", self.fit_periods.as_ref())
            .with_optional(
                "warnings",
                (!self.warnings.is_empty()).then_some(&self.warnings),
            )
    }
}

impl Record for ComparisonSummary {
    const EXPECTED: &'static str = "a comparison's summary";
    const EXAMPLE: &'static str = "{format: taktsim-comparison-summary/1, passed: true}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The short form of a comparison with measured data: a part of `taktsim-comparison/2` with the same keys and values. Left out: the values per run, period and shift, each side's accuracy, how each interval was formed, the rows not used, the assumptions, and the warnings of values whose `reason` is `not_shown_within`. `passed` is true too while a gap larger than its threshold is not shown yet, so read `gaps_beyond_threshold` beside it. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ComparisonSummaryFormat>("format");
        let passed = fields.required("passed");
        fields.describe_key(
            "passed",
            "True exactly when `failed_because` is empty; the exit code is then 0, otherwise 5.",
        );
        let failed_because = fields.required("failed_because");
        fields.describe_key("failed_because", "What made the comparison fail, each once: `differs`, `not_judged`, `readings_fall_short`, `too_few_readings`. An open word.");
        let compared = fields.required("compared");
        let against = fields.required("against");
        let checks = fields.required("checks");
        fields.describe_key("checks", "One entry per value asked for, in the checks file's order, and within a check by code.");
        let counts = fields.required("counts");
        let gaps_beyond_threshold = fields.optional("gaps_beyond_threshold");
        fields.describe_key("gaps_beyond_threshold", GAPS_BEYOND_THRESHOLD);
        let score = fields.optional("score");
        fields.describe_key("score", SCORE);
        let error_rate = fields.required("error_rate");
        describe_all(
            fields,
            &[
                ("compared", "The run or experiment."),
                ("against", "The measured data."),
                ("counts", "How many values have each verdict."),
                (
                    "error_rate",
                    "How often, at most, a comparison of a correct model says `differs` for one value or more.",
                ),
            ],
        );
        let fit_periods = fields.optional("fit_periods");
        fields.describe_key(
            "fit_periods",
            "With `fit` in the checks file: which part of the periods was compared.",
        );
        let warnings = fields.optional::<Vec<Diagnostic>>("warnings");
        fields.describe_key(
            "warnings",
            "The other warnings, without `found`, `allowed` and `example`; absent when there is none.",
        );
        format?;
        Some(Self {
            passed: passed?,
            failed_because: failed_because?,
            compared: compared?,
            against: against?,
            checks: checks?,
            counts: counts?,
            gaps_beyond_threshold: gaps_beyond_threshold?,
            score: score?,
            error_rate: error_rate?,
            fit_periods: fit_periods?,
            warnings: warnings?.unwrap_or_default(),
        })
    }
}

/// The JSON Schema of a [`ComparisonSummary`].
///
/// ```
/// let schema = taktsim_run::comparison_summary_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-comparison-summary/1");
/// ```
#[must_use]
pub fn comparison_summary_schema() -> Json {
    record_schema::<ComparisonSummary>().with("title", &COMPARISON_SUMMARY_FORMAT)
}

/// Whether the full document already says what `warning` says, so that `--format
/// json-summary` leaves it off stderr (ADR-0052 §1): a what-if's values not judged, with
/// the reason, are in its document, and a comparison lists its warnings; what `run` or
/// `store remove` warns of is in none, and how to give two steady-state runs one window
/// is only in the warning of a what-if.
///
/// ```
/// use taktsim_run::{Diagnostic, document_says};
///
/// assert!(document_says(&Diagnostic::warning("what_if.not_judged", "one run each")));
/// assert!(!document_says(&Diagnostic::warning("run.seed_unused", "the model draws nothing")));
/// ```
#[must_use]
pub fn document_says(warning: &Diagnostic) -> bool {
    matches!(
        warning.type_name.as_str(),
        "what_if.not_judged" | "store.none_here"
    ) || warning.type_name.starts_with("compare.")
}
