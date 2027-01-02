//! A stored run against another: the what-if (ADR-0038). Two runs or experiments
//! are paired by seed, each value's difference other − base is stated with its 95 %
//! interval and judged at a level corrected for the values judged at once, and the share
//! of replications that reach a target is stated with its Clopper–Pearson interval. It
//! reads the store and writes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use taktsim_components::{Domain, Kpi, Registry};
use taktsim_model::{ChangeKind, ExperimentKind, Json, Model, changes, suggest_part};
use taktsim_stats::{
    ConfidenceLevel, Difference, DifferenceMethod, DifferenceVerdict, NoInterval, Probability,
    Side, clopper_pearson, paired_difference, verdict, welch_difference,
};
use taktsim_units::{Rate, Ratio, SimDuration, SimTime};

use crate::checks::parse_number;
use crate::compare::{Reader, Stored, read_stored};
use crate::compare_advice::SeedsRun;
use crate::comparison::{LEVEL, per_value};
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::experiment::RowPlan;
use crate::id::StoredId;
use crate::metrics::{IN_FULL, ON_TIME, ORDER, kpi_specs, renamed};
use crate::result::{AccuracyKind, Metric, MetricValue, ResultDocument, Scalar};
use crate::store::{Store, TRACE_FILE};
use crate::vocabulary::{MetricUnit, NoIntervalReason};
use crate::what_if_document::{
    ChangeEntry, DifferenceAccuracy, DifferenceEntry, DifferenceInterval, LabelMap, LeftOut,
    OverPair, PairWindow, Pairing, ShareAccuracy, ShareIntervalEntry, Streams, TargetEntry,
    TargetSide, ValueEntry, VerdictIntervalEntry, WhatIfCounts, WhatIfDocument, WhatIfErrorRate,
    WhatIfNotCompared, WhatIfRun, WhatIfSide,
};

/// The grammar of a selector, for errors.
pub(crate) const SELECTOR_GRAMMAR: &str =
    "<metric name>, or <metric name>[<label>=<value>,…]: a result's metric name exactly";

/// The grammar of a target, for errors.
const TARGET_GRAMMAR: &str = "<METRIC> >= <quantity>, or <METRIC> <= <quantity>";

/// Where a selector or target does not parse: the column, from 1, and why.
///
/// ```
/// use taktsim_run::MetricSelector;
///
/// let error = MetricSelector::parse("state_shares(weld)[state=setup").unwrap_err();
/// assert_eq!(error.column, 31);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorError {
    /// The character at fault, counted from 1.
    pub column: usize,
    /// What is wrong.
    pub reason: String,
}

fn syntax(column: usize, reason: &str) -> SelectorError {
    SelectorError {
        column,
        reason: reason.to_owned(),
    }
}

/// Which rows of a result a what-if judges (ADR-0038 §6): a metric's name, and
/// optionally labels every row must hold.
///
/// ```
/// use taktsim_run::MetricSelector;
///
/// let s = MetricSelector::parse("state_shares(weld)[state=setup]")?;
/// assert_eq!(s.name(), "state_shares(weld)");
/// assert_eq!(s.labels(), [("state".to_owned(), "setup".to_owned())]);
/// assert_eq!(s.text(), "state_shares(weld)[state=setup]");
/// # Ok::<(), taktsim_run::SelectorError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricSelector {
    text: String,
    name: String,
    labels: Vec<(String, String)>,
}

impl MetricSelector {
    /// Parses `<metric name>` or `<metric name>[<label>=<value>,…]`.
    ///
    /// # Errors
    ///
    /// The column and the reason, for an empty name, an unclosed bracket or a label
    /// that is not `label=value`.
    ///
    /// ```
    /// use taktsim_run::MetricSelector;
    ///
    /// assert!(MetricSelector::parse("throughput(sink)").is_ok());
    /// assert!(MetricSelector::parse("[state=setup]").is_err());
    /// assert!(MetricSelector::parse("x[state]").is_err());
    /// ```
    pub fn parse(text: &str) -> Result<Self, SelectorError> {
        Self::parse_at(text, 0)
    }

    /// Parses `text`, which starts at column `offset + 1` of what was given.
    fn parse_at(text: &str, offset: usize) -> Result<Self, SelectorError> {
        let text = text.trim_end();
        let col = |byte: usize| offset + text[..byte].chars().count() + 1;
        let (name, labels) = match text.find('[') {
            None => {
                if let Some(at) = text.find(']') {
                    return Err(syntax(col(at), "a `]` without `[`"));
                }
                (text.trim(), Vec::new())
            }
            Some(open) => {
                let Some(inner) = text[open + 1..].strip_suffix(']') else {
                    return Err(syntax(
                        col(text.len()),
                        "the labels are not closed: end them with `]`",
                    ));
                };
                let mut labels = Vec::new();
                let mut at = open + 1;
                for item in inner.split(',') {
                    let pair = item.split_once('=').filter(|(label, value)| {
                        let ok =
                            |s: &str| !s.trim().is_empty() && !s.contains(['[', ']', '=', ',']);
                        ok(label) && ok(value)
                    });
                    let Some((label, value)) = pair else {
                        return Err(syntax(
                            col(at),
                            "each label is <label>=<value>, such as state=setup",
                        ));
                    };
                    labels.push((label.trim().to_owned(), value.trim().to_owned()));
                    at += item.len() + 1;
                }
                (text[..open].trim(), labels)
            }
        };
        if name.is_empty() {
            return Err(syntax(offset + 1, "the metric's name is empty"));
        }
        Ok(Self {
            text: text.trim().to_owned(),
            name: name.to_owned(),
            labels,
        })
    }

    /// The selector as given.
    ///
    /// ```
    /// let s = taktsim_run::MetricSelector::parse("delivered(sink)")?;
    /// assert_eq!(s.text(), "delivered(sink)");
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The metric's name.
    ///
    /// ```
    /// let s = taktsim_run::MetricSelector::parse("lead_time(sink)[statistic=p90]")?;
    /// assert_eq!(s.name(), "lead_time(sink)");
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The labels every row it selects holds.
    ///
    /// ```
    /// let s = taktsim_run::MetricSelector::parse("throughput(sink)")?;
    /// assert!(s.labels().is_empty());
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }

    /// Whether it selects `row`: one with its name and every label it states. The row of
    /// one order only if it names the order, so `order_on_time()` is the share over the list and
    /// not a row for each of its orders (ADR-0056 §5).
    pub(crate) fn matches(&self, row: &Row<'_>) -> bool {
        row.metric.name == self.name
            && (!row.labels.contains_key(ORDER) || self.labels.iter().any(|(l, _)| l == ORDER))
            && self
                .labels
                .iter()
                .all(|(label, value)| row.labels.get(label) == Some(value))
    }
}

/// How a target compares (ADR-0038 §9).
///
/// ```
/// use taktsim_run::TargetOperator;
///
/// assert_eq!(TargetOperator::AtLeast.as_str(), "at_least");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOperator {
    /// `>=`: a value equal to the target reaches it.
    AtLeast,
    /// `<=`.
    AtMost,
}

impl TargetOperator {
    /// The operator's word in the document.
    ///
    /// ```
    /// assert_eq!(taktsim_run::TargetOperator::AtMost.as_str(), "at_most");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AtLeast => "at_least",
            Self::AtMost => "at_most",
        }
    }

    fn reaches(self, value: f64, target: f64) -> bool {
        match self {
            Self::AtLeast => value >= target,
            Self::AtMost => value <= target,
        }
    }
}

/// A target: a row, `>=` or `<=`, and a quantity in the row's dimension (ADR-0038 §9).
///
/// ```
/// use taktsim_run::{Target, TargetOperator};
///
/// let t = Target::parse("delivered(sink) >= 450 parts")?;
/// assert_eq!(t.selector().name(), "delivered(sink)");
/// assert_eq!(t.operator(), TargetOperator::AtLeast);
/// assert_eq!(t.quantity(), "450 parts");
/// assert_eq!(t.text(), "delivered(sink) >= 450 parts");
/// # Ok::<(), taktsim_run::SelectorError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    text: String,
    selector: MetricSelector,
    operator: TargetOperator,
    quantity: String,
}

impl Target {
    /// Parses `<METRIC> >= <quantity>` or `<METRIC> <= <quantity>`.
    ///
    /// # Errors
    ///
    /// The column and the reason: no operator, `>`, `<` or `==`, an empty quantity, or
    /// a selector that does not parse.
    ///
    /// ```
    /// use taktsim_run::Target;
    ///
    /// assert!(Target::parse("delivered(sink) > 449 parts").is_err());
    /// assert!(Target::parse("delivered(sink) == 450 parts").is_err());
    /// assert!(Target::parse("state_shares(weld)[state=down] <= 10%").is_ok());
    /// ```
    pub fn parse(text: &str) -> Result<Self, SelectorError> {
        let col = |byte: usize| text[..byte].chars().count() + 1;
        let mut depth = 0_u32;
        let mut operator_at = None;
        for (i, c) in text.char_indices() {
            match c {
                '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                '<' | '>' | '=' if depth == 0 => {
                    operator_at = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let Some(at) = operator_at else {
            return Err(syntax(
                col(text.len()),
                "no `>=` or `<=`: write <METRIC> >= <quantity>",
            ));
        };
        let rest = &text[at..];
        let operator = if rest.starts_with(">=") {
            TargetOperator::AtLeast
        } else if rest.starts_with("<=") {
            TargetOperator::AtMost
        } else {
            return Err(syntax(
                col(at),
                "only `>=` (at least) and `<=` (at most): a count is whole, so “more than 449” is `>= 450 parts`",
            ));
        };
        let quantity = rest[2..].trim();
        if quantity.is_empty() {
            return Err(syntax(col(text.len()), "the quantity is empty"));
        }
        let selector = MetricSelector::parse_at(text[..at].trim_end(), 0)?;
        Ok(Self {
            text: text.trim().to_owned(),
            selector,
            operator,
            quantity: quantity.to_owned(),
        })
    }

    /// The target as given.
    ///
    /// ```
    /// let t = taktsim_run::Target::parse("lead_time(sink)[statistic=p90] <= 4min")?;
    /// assert_eq!(t.text(), "lead_time(sink)[statistic=p90] <= 4min");
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The row it asks about.
    ///
    /// ```
    /// let t = taktsim_run::Target::parse("lead_time(sink)[statistic=p90] <= 4min")?;
    /// assert_eq!(t.selector().labels().len(), 1);
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub const fn selector(&self) -> &MetricSelector {
        &self.selector
    }

    /// At least or at most.
    ///
    /// ```
    /// use taktsim_run::{Target, TargetOperator};
    ///
    /// assert_eq!(Target::parse("wip() <= 30.5 parts")?.operator(), TargetOperator::AtMost);
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub const fn operator(&self) -> TargetOperator {
        self.operator
    }

    /// The quantity as written.
    ///
    /// ```
    /// assert_eq!(taktsim_run::Target::parse("throughput(sink) >= 56.25 parts/h")?.quantity(), "56.25 parts/h");
    /// # Ok::<(), taktsim_run::SelectorError>(())
    /// ```
    #[must_use]
    pub fn quantity(&self) -> &str {
        &self.quantity
    }
}

/// Parses every `--metric` and `--target`, collecting every error, each at its flag
/// (`what_if.metric_syntax`, `what_if.target_syntax`).
///
/// # Errors
///
/// Every selector and target that does not parse.
///
/// ```
/// let (metrics, targets) = taktsim_run::parse_what_if_args(&["throughput(sink)"], &["delivered(sink) >= 450 parts"])?;
/// assert_eq!((metrics.len(), targets.len()), (1, 1));
/// let failure = taktsim_run::parse_what_if_args(&["x[a"], &["y > 1 parts"]).unwrap_err();
/// assert_eq!(failure.diagnostics.len(), 2);
/// assert_eq!(failure.diagnostics[1].path.as_deref(), Some("--target[0]"));
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
pub fn parse_what_if_args<M: AsRef<str>, T: AsRef<str>>(
    metrics: &[M],
    targets: &[T],
) -> Result<(Vec<MetricSelector>, Vec<Target>), Failure> {
    let mut errors = Vec::new();
    let mut selectors = Vec::new();
    for (i, text) in metrics.iter().enumerate() {
        match MetricSelector::parse(text.as_ref()) {
            Ok(selector) => selectors.push(selector),
            Err(e) => errors.push(syntax_line(
                "what_if.metric_syntax",
                &format!("--metric[{i}]"),
                text.as_ref(),
                &e,
                SELECTOR_GRAMMAR,
                "state_shares(weld)[state=setup]",
            )),
        }
    }
    let mut parsed = Vec::new();
    for (i, text) in targets.iter().enumerate() {
        match Target::parse(text.as_ref()) {
            Ok(target) => parsed.push(target),
            Err(e) => errors.push(syntax_line(
                "what_if.target_syntax",
                &format!("--target[{i}]"),
                text.as_ref(),
                &e,
                TARGET_GRAMMAR,
                "delivered(sink) >= 450 parts",
            )),
        }
    }
    if errors.is_empty() {
        Ok((selectors, parsed))
    } else {
        Err(Failure::new(FailureClass::Invalid, errors))
    }
}

fn syntax_line(
    type_name: &str,
    path: &str,
    text: &str,
    error: &SelectorError,
    allowed: &str,
    example: &str,
) -> Diagnostic {
    let mut line = Diagnostic::error(type_name, format!("`{text}`: {}", error.reason))
        .at(path)
        .found(text)
        .allowed(allowed)
        .example(example);
    line.column = Some(error.column as u64);
    line
}

/// What [`what_if`] compares.
///
/// ```
/// use taktsim_run::{StoredId, WhatIfRequest};
///
/// let base: StoredId = "exp-0000000000000000000000000000000000000000000000000000000000000000".parse()?;
/// let request = WhatIfRequest { base: &base, other: None, metrics: &[], targets: &[] };
/// assert!(request.other.is_none());
/// # Ok::<(), taktsim_run::ParseIdError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct WhatIfRequest<'a> {
    /// The base run or experiment.
    pub base: &'a StoredId,
    /// The other; without it, only the targets are reported.
    pub other: Option<&'a StoredId>,
    /// The values to judge; empty for every target row present in both.
    pub metrics: &'a [MetricSelector],
    /// The targets, each reported for each run given.
    pub targets: &'a [Target],
}

/// What [`what_if`] returns.
///
/// ```
/// use taktsim_run::WhatIfResponse;
///
/// fn judged(response: &WhatIfResponse) -> u32 { response.result.error_rate.judged }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct WhatIfResponse {
    /// The document.
    pub result: WhatIfDocument,
    /// The document as printed.
    pub text: String,
    /// One `what_if.not_judged` line per value not judged.
    pub warnings: Vec<Diagnostic>,
}

/// `what-if`'s reading of its ids: it takes a run, or an experiment with the values
/// of each replication.
pub(crate) const READ_BASE: Reader = Reader {
    namespace: "what_if",
    argument: "<BASE>",
    takes: has_replication_values,
};
/// `explain`'s reading of its id and of the runs it makes (ADR-0071).
pub(crate) const READ_EXPLAINED: Reader = Reader {
    namespace: "explain",
    argument: "<id>",
    takes: has_replication_values,
};
const READ_OTHER: Reader = Reader {
    namespace: "what_if",
    argument: "<OTHER>",
    takes: has_replication_values,
};

/// Whether `stored` is a run, or an experiment with the values of each replication
/// (`what_if.no_replication_values` otherwise).
fn has_replication_values(stored: &Stored) -> bool {
    !(stored.experiment
        && stored
            .result
            .metrics
            .iter()
            .flat_map(|m| &m.values)
            .any(|v| v.per_replication.is_none()))
}

/// One row of a result.
pub(crate) struct Row<'a> {
    pub(crate) metric: &'a Metric,
    pub(crate) value: &'a MetricValue,
    pub(crate) labels: BTreeMap<String, String>,
}

impl Row<'_> {
    pub(crate) fn key(&self) -> (&str, &BTreeMap<String, String>) {
        (&self.metric.name, &self.labels)
    }

    /// One value per counted run, `None` where undefined; `Err` for a boolean row.
    pub(crate) fn values(&self) -> Result<Vec<Option<f64>>, ()> {
        let number = |s: &Scalar| match s {
            Scalar::Integer(n) => {
                #[allow(clippy::cast_precision_loss)] // A count below 2^53.
                let x = *n as f64;
                Ok(x)
            }
            Scalar::Number(x) => Ok(*x),
            Scalar::Flag(_) => Err(()),
        };
        match &self.value.per_replication {
            Some(column) => column
                .values
                .iter()
                .map(|v| v.as_ref().map(number).transpose())
                .collect(),
            None => Ok(vec![Some(number(&self.value.value)?)]),
        }
    }

    pub(crate) fn stored_value(&self) -> Option<f64> {
        match self.value.value {
            Scalar::Integer(n) => {
                #[allow(clippy::cast_precision_loss)] // A count below 2^53.
                let x = n as f64;
                Some(x)
            }
            Scalar::Number(x) => Some(x),
            Scalar::Flag(_) => None,
        }
    }
}

/// One side read from the store.
pub(crate) struct Run<'a> {
    id: &'a StoredId,
    reader: &'a Reader,
    stored: Stored,
    /// Each counted run's seed, in the document's order.
    seeds: Vec<Option<u64>>,
    /// It draws nothing: one exact value.
    exact: bool,
    steady: bool,
    kpis: BTreeMap<String, (Kpi, bool)>,
}

impl<'a> Run<'a> {
    pub(crate) fn read<D: Domain>(
        registry: &Registry<D>,
        store: &Store,
        id: &'a StoredId,
        reader: &'a Reader,
    ) -> Result<Self, Failure> {
        let stored = read_stored(registry, store, id, reader)?;
        if !has_replication_values(&stored) {
            return Err(Failure::one(
                FailureClass::Invalid,
                Diagnostic::error(
                    "what_if.no_replication_values",
                    format!(
                        "the stored experiment {id} has no per-replication values: an older version of taktsim wrote it; run the same command again, which replaces it with the same numbers"
                    ),
                )
                .at(reader.argument)
                .found("an experiment document without per_replication")
                .allowed("an experiment document with per_replication on every value")
                .example("taktsim run line.yaml --seed 1..20"),
            ));
        }
        let document = stored.model.document();
        let steady = document.experiment().kind() == ExperimentKind::SteadyState;
        let kpis = kpi_specs(registry, document)
            .into_iter()
            .map(|spec| {
                let total_row_target = spec.is_target_row(None);
                (spec.metric.clone(), (spec.kpi, total_row_target))
            })
            .collect();
        let seeds = stored.result.runs.iter().map(|r| r.seed).collect();
        let exact = stored.result.provenance.seeds.is_empty();
        let _ = reader;
        Ok(Self {
            id,
            reader,
            stored,
            seeds,
            exact,
            steady,
            kpis,
        })
    }

    pub(crate) fn rows(&self) -> Vec<Row<'_>> {
        rows_of(&self.stored.result.metrics)
    }

    pub(crate) const fn id(&self) -> &StoredId {
        self.id
    }

    pub(crate) const fn result(&self) -> &ResultDocument {
        &self.stored.result
    }

    pub(crate) const fn model(&self) -> &Model {
        &self.stored.model
    }

    /// Whether its replications went on until a precision was reached.
    pub(crate) const fn sequential(&self) -> bool {
        self.stored.sequential
    }

    pub(crate) fn kpi(&self, metric: &str) -> Option<Kpi> {
        self.kpis.get(metric).map(|(kpi, _)| *kpi)
    }

    /// Whether a row is a target row (ADR-0025 §5), from its metric's `Kpi`.
    pub(crate) fn is_target_row(&self, row: &Row<'_>) -> bool {
        let Some(kpi) = self.kpi(&row.metric.name) else {
            return false;
        };
        let labels = row.value.labels.as_ref();
        match kpi {
            Kpi::Deliveries | Kpi::Outcomes | Kpi::HeldUpShare | Kpi::Stops => labels.is_none(),
            Kpi::Occupancy
            | Kpi::AwaitingRelease
            | Kpi::StateShares
            | Kpi::InProgress
            | Kpi::OutcomeShares
            | Kpi::ChangeoverShare => true,
            Kpi::Transit | Kpi::StopLengths => {
                labels.is_some_and(|l| l.get("statistic").is_some_and(|s| s == "mean"))
            }
            // `oee`'s product, not its factors (ADR-0038 §6 as ADR-0039 §6 amends it).
            Kpi::Oee => labels.is_some_and(|l| l.get("factor").is_some_and(|f| f == "oee")),
            Kpi::Changeovers
            // Asked for with `--metric` (ADR-0056 §5).
            | Kpi::GroupStatuses
            | Kpi::GroupsOnTime
            | Kpi::GroupsOnTimeInFull
            | Kpi::GroupLateness
            | Kpi::GroupCompletion
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses => false,
        }
    }

    fn summary(&self) -> WhatIfRun {
        WhatIfRun {
            id: self.id.to_string(),
            complete: self.stored.result.complete,
            stop_reason: self.stored.result.stop_reason.clone(),
            replications: self.stored.replications,
            provenance: self.stored.result.provenance.clone(),
        }
    }

    fn counted_seeds(&self) -> Vec<u64> {
        self.seeds.iter().flatten().copied().collect()
    }
}

/// The rows of a result, in its order.
pub(crate) fn rows_of(metrics: &[Metric]) -> Vec<Row<'_>> {
    metrics
        .iter()
        .flat_map(|metric| {
            metric.values.iter().map(move |value| Row {
                metric,
                value,
                labels: value.labels.clone().unwrap_or_default(),
            })
        })
        .collect()
}

/// How the two sides pair (ADR-0038 §3).
pub(crate) enum Pairs {
    /// Over these seeds, both sides' positions of each.
    Paired {
        seeds: Vec<u64>,
        base: Vec<usize>,
        other: Vec<usize>,
    },
    /// Unpaired: the positions each side uses, and those of a single common seed.
    Unpaired {
        base: Vec<usize>,
        other: Vec<usize>,
        common: Option<(usize, usize)>,
    },
    /// A side draws nothing.
    Exact,
}

pub(crate) fn pair(base: &Run<'_>, other: &Run<'_>) -> (Pairs, Pairing) {
    let empty = LeftOut {
        base: Vec::new(),
        other: Vec::new(),
    };
    if base.exact || other.exact {
        return (
            Pairs::Exact,
            Pairing {
                paired: false,
                seeds: Vec::new(),
                left_out: empty,
                reason: Some("no_random_draws".to_owned()),
                window: None,
            },
        );
    }
    let base_seeds: BTreeSet<u64> = base.counted_seeds().into_iter().collect();
    let other_seeds: BTreeSet<u64> = other.counted_seeds().into_iter().collect();
    let common: Vec<u64> = base_seeds.intersection(&other_seeds).copied().collect();
    let position = |run: &Run<'_>, seed: u64| run.seeds.iter().position(|s| *s == Some(seed));
    let outside = |run: &Run<'_>, keep: &dyn Fn(u64) -> bool| -> (Vec<u64>, Vec<usize>) {
        let mut seeds = Vec::new();
        let mut positions = Vec::new();
        for (i, seed) in run.seeds.iter().enumerate() {
            if let Some(seed) = seed {
                if keep(*seed) {
                    positions.push(i);
                } else {
                    seeds.push(*seed);
                }
            }
        }
        seeds.sort_unstable();
        (seeds, positions)
    };
    if common.len() >= 2 {
        let in_common = |s: u64| common.binary_search(&s).is_ok();
        let (left_base, _) = outside(base, &in_common);
        let (left_other, _) = outside(other, &in_common);
        let b = common.iter().filter_map(|s| position(base, *s)).collect();
        let o = common.iter().filter_map(|s| position(other, *s)).collect();
        return (
            Pairs::Paired {
                seeds: common.clone(),
                base: b,
                other: o,
            },
            Pairing {
                paired: true,
                seeds: common,
                left_out: LeftOut {
                    base: left_base,
                    other: left_other,
                },
                reason: None,
                window: None,
            },
        );
    }
    // Unpaired over the seeds only one side ran; a single common seed is left out of
    // both, so the two samples are independent.
    let not_common = |s: u64| common.binary_search(&s).is_err();
    let (left_base, b) = outside(base, &not_common);
    let (left_other, o) = outside(other, &not_common);
    let reason = if common.is_empty() {
        "no_common_seeds"
    } else {
        "one_common_seed"
    };
    let common_at = common
        .first()
        .and_then(|s| Some((position(base, *s)?, position(other, *s)?)));
    (
        Pairs::Unpaired {
            base: b,
            other: o,
            common: common_at,
        },
        Pairing {
            paired: false,
            seeds: Vec::new(),
            left_out: LeftOut {
                base: left_base,
                other: left_other,
            },
            reason: Some(reason.to_owned()),
            window: None,
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SideName {
    Base,
    Other,
}

impl SideName {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Other => "other",
        }
    }
}

/// The paired runs of one side folded again over the pair's window.
pub(crate) struct Refold {
    plan: RowPlan,
    /// Per position of a paired run, its metrics over the window.
    runs: BTreeMap<usize, Vec<Metric>>,
}

/// The one window of two paired steady-state experiments (ADR-0038 §3, amended by PR
/// #120), and each side's runs folded again over it.
pub(crate) struct OneWindow {
    entry: PairWindow,
    base: Option<Rc<Refold>>,
    other: Option<Rc<Refold>>,
}

impl OneWindow {
    /// A row's values on `side` as its paired differences take them: over the window.
    fn values(&self, side: SideName, row: &Row<'_>, stored: &[Option<f64>]) -> Vec<Option<f64>> {
        let refold = match side {
            SideName::Base => &self.base,
            SideName::Other => &self.other,
        };
        match refold {
            Some(refold) => stored
                .iter()
                .enumerate()
                .map(|(i, v)| match refold.runs.get(&i) {
                    Some(metrics) => {
                        refold
                            .plan
                            .value_in(&row.metric.name, row.value.labels.as_ref(), metrics)
                    }
                    None => *v,
                })
                .collect(),
            None => stored.to_vec(),
        }
    }

    /// The window could not be applied: the differences are over each side's own.
    const fn not_applied(&self) -> bool {
        self.entry.not_applied.is_some()
    }

    /// Why the claim is nominal when the window could not be applied: `windows_differ`
    /// when the two sides' own windows differ, so each difference is over two windows;
    /// `floor_not_applied` when they are one window, but it starts before a tenth of
    /// the horizon. `None` when the window was applied.
    fn unapplied(&self) -> Option<&'static str> {
        let entry = &self.entry;
        entry.not_applied.as_ref().map(|_| {
            if entry.base_warm_up == entry.other_warm_up {
                "floor_not_applied"
            } else {
                "windows_differ"
            }
        })
    }
}

/// Where every paired difference of two steady-state experiments starts (ADR-0038 §3,
/// amended by PR #120): the later of their two warm-ups, and no earlier than a tenth of
/// the shorter horizon.
///
/// Over a window from w to T with the arrivals shared, a throughput difference is the
/// difference of the WIP the two designs hold at w and at T, over T − w. Its bias,
/// the part of the WIP difference at w still short of its steady value, shrinks like
/// e^(−w/τ) in the relaxation time τ, while the paired standard error shrinks like
/// 1/(T − w) like the bias itself: so a longer run does not help, a later start does.
/// A tenth of a steady-state horizon is many relaxation times for any run long enough
/// to state a steady-state value, and MSER-5 alone often cuts nothing (ADR-0038 §14).
fn paired_window_start(
    base_warm_up: SimDuration,
    other_warm_up: SimDuration,
    horizon: SimDuration,
) -> SimDuration {
    let floor = SimDuration::from_nanos(horizon.as_nanos() / 10);
    base_warm_up.max(other_warm_up).max(floor)
}

/// For two paired steady-state experiments, the one window of every paired difference
/// ([`paired_window_start`]): each side whose own warm-up ends earlier has its paired
/// runs folded again from their stored traces, as `run` folds a run moved to a later
/// warm-up (ADR-0026 §4). `None` when not paired, or when a side is not a steady-state
/// experiment.
fn one_window<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    base: &Run<'_>,
    other: &Run<'_>,
    pairs: &Pairs,
) -> Result<Option<OneWindow>, Failure> {
    let Pairs::Paired {
        base: base_at,
        other: other_at,
        ..
    } = pairs
    else {
        return Ok(None);
    };
    if !(base.steady && other.steady) {
        return Ok(None);
    }
    let cut = |run: &Run<'_>| run.stored.result.warm_up.as_ref().map(|w| w.length);
    let (Some(base_cut), Some(other_cut)) = (cut(base), cut(other)) else {
        return Ok(None);
    };
    let horizon = |run: &Run<'_>| run.stored.model.document().experiment().horizon();
    let shorter = horizon(base).min(horizon(other));
    let from = paired_window_start(base_cut, other_cut, shorter);
    let mut entry = PairWindow {
        from,
        base_warm_up: base_cut,
        other_warm_up: other_cut,
        floor: SimDuration::from_nanos(shorter.as_nanos() / 10),
        refolded: Vec::new(),
        not_applied: None,
    };
    let mut refolds = [None, None];
    for (slot, (side, run, positions, own)) in [
        (SideName::Base, base, base_at, base_cut),
        (SideName::Other, other, other_at, other_cut),
    ]
    .into_iter()
    .enumerate()
    {
        if own >= from {
            continue;
        }
        let Some(folded) = refold(registry, store, run, positions, from)? else {
            entry.refolded.clear();
            entry.not_applied = Some("traces_not_kept".to_owned());
            return Ok(Some(OneWindow {
                entry,
                base: None,
                other: None,
            }));
        };
        entry.refolded.push(side.as_str().to_owned());
        refolds[slot] = Some(Rc::new(folded));
    }
    let [base_refold, other_refold] = refolds;
    Ok(Some(OneWindow {
        entry,
        base: base_refold,
        other: other_refold,
    }))
}

/// The one window of every paired difference between any two of `runs`, as [`one_window`]
/// has it for two: from the latest of the warm-ups of those in steady state that draw, and
/// no earlier than a tenth of their shortest horizon. Each of them is folded again once,
/// whatever the number of pairs. Per pair `(i, j)` of `pairs`, in their order; `None` for a
/// pair with any other run, which `one_window` gives no window either.
pub(crate) fn one_window_for_all<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    runs: &[Run<'_>],
    pairs: &[(usize, usize)],
) -> Result<Vec<Option<OneWindow>>, Failure> {
    // Per run its own warm-up, if it has a part in the window.
    let cuts: Vec<Option<SimDuration>> = runs
        .iter()
        .map(|run| {
            let length = run.stored.result.warm_up.as_ref().map(|w| w.length);
            length.filter(|_| run.steady && !run.exact)
        })
        .collect();
    let horizons = runs.iter().zip(&cuts).filter(|(_, cut)| cut.is_some());
    let shortest = horizons
        .map(|(run, _)| run.stored.model.document().experiment().horizon())
        .min();
    let (Some(latest), Some(shortest)) = (cuts.iter().copied().flatten().max(), shortest) else {
        return Ok(pairs.iter().map(|_| None).collect());
    };
    let from = paired_window_start(latest, latest, shortest);
    let mut folded: Option<Vec<Option<Rc<Refold>>>> = Some(Vec::new());
    for (run, own) in runs.iter().zip(&cuts) {
        let all: Vec<usize> = (0..run.seeds.len()).collect();
        let again = if own.is_none_or(|own| own >= from) {
            Some(None)
        } else {
            refold(registry, store, run, &all, from)?.map(|again| Some(Rc::new(again)))
        };
        match (again, &mut folded) {
            (Some(again), Some(list)) => list.push(again),
            // One without its traces: no pair has the one window.
            (None, _) | (_, None) => folded = None,
        }
    }
    let windows = pairs.iter().map(|&(i, j)| {
        let (base, other) = (cuts.get(i).copied()??, cuts.get(j).copied()??);
        let of = |at: usize| {
            folded
                .as_ref()
                .and_then(|all| all.get(at).cloned().flatten())
        };
        Some(OneWindow {
            entry: PairWindow {
                from,
                base_warm_up: base,
                other_warm_up: other,
                floor: SimDuration::from_nanos(shortest.as_nanos() / 10),
                refolded: Vec::new(),
                not_applied: folded.is_none().then(|| "traces_not_kept".to_owned()),
            },
            base: of(i),
            other: of(j),
        })
    });
    Ok(windows.collect())
}

/// The paired runs of `run` at `positions` folded again from `from`; `None` if one of
/// them keeps no trace.
fn refold<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    run: &Run<'_>,
    positions: &[usize],
    from: SimDuration,
) -> Result<Option<Refold>, Failure> {
    let start = SimTime::from_nanos(from.as_nanos());
    let document = run.stored.model.document();
    let mut runs = BTreeMap::new();
    for &position in positions {
        let counted = run.stored.result.runs.get(position);
        let trace = counted
            .and_then(|r| r.run_id.as_ref())
            .map(|id| store.run_file(id, TRACE_FILE))
            .filter(|path| path.is_file());
        let Some(trace) = trace else {
            return Ok(None);
        };
        let seed = counted.and_then(|r| r.seed);
        runs.insert(
            position,
            crate::metrics_from(registry, document, &trace, seed, start)?,
        );
    }
    Ok(Some(Refold {
        plan: RowPlan::of(registry, document),
        runs,
    }))
}

/// The warning of a pair whose window could not be applied; its example runs the side
/// it names again, with seeds that side's model accepts (issue #181, finding 14).
fn windows_differ(window: &OneWindow, base: &Run<'_>, other: &Run<'_>) -> Diagnostic {
    let entry = &window.entry;
    let (argument, side) = if entry.base_warm_up < entry.from {
        ("<BASE>", base)
    } else {
        ("<OTHER>", other)
    };
    let seeds = SeedsRun::of_model(side.stored.model.document(), !side.exact);
    let reason = window.unapplied().unwrap_or("windows_differ");
    let message = if reason == "floor_not_applied" {
        format!(
            "the pair's window could not start at a tenth of the horizon ({}) because a side kept no traces: both sides are over one window from their warm-up, {}, which may still hold the transient, so each difference is judged at a nominal level",
            entry.floor, entry.base_warm_up
        )
    } else {
        format!(
            "every paired difference should be over one window from {} (the later warm-up, base {} and other {}, and no earlier than a tenth of the horizon, {}), but a side whose warm-up ends earlier keeps no trace to fold again: each difference is over the two sides' own windows, judged at a nominal level",
            entry.from, entry.base_warm_up, entry.other_warm_up, entry.floor
        )
    };
    Diagnostic::warning(&format!("what_if.{reason}"), message)
        .at(argument)
        .found(format!(
            "warm-ups of {} and {}, a window from {}",
            entry.base_warm_up, entry.other_warm_up, entry.from
        ))
        .allowed("both runs with a warm-up of at least the window's start, or with their traces")
        .example(format!(
            "taktsim run <MODEL> {} --set experiment.warm_up={}",
            seeds.flags(20),
            entry.from
        ))
}

/// The difference of one row's values.
fn difference_of(
    pairs: &Pairs,
    base: (&[Option<f64>], Option<f64>, bool),
    other: (&[Option<f64>], Option<f64>, bool),
) -> Result<Difference, Failure> {
    let pick = |values: &[Option<f64>], positions: &[usize]| -> Vec<Option<f64>> {
        positions
            .iter()
            .map(|p| values.get(*p).copied().flatten())
            .collect()
    };
    let defined = |values: Vec<Option<f64>>| -> Vec<f64> { values.into_iter().flatten().collect() };
    let result = match pairs {
        Pairs::Paired {
            base: b, other: o, ..
        } => paired_difference(&pick(base.0, b), &pick(other.0, o)),
        // A side whose only seed is the common one, left out: the one pair is all
        // there is, too few for an interval (ADR-0038 §4, `too_few_pairs`).
        Pairs::Unpaired {
            common: Some((pb, po)),
            base: b,
            other: o,
        } if b.is_empty() || o.is_empty() => {
            paired_difference(&pick(base.0, &[*pb]), &pick(other.0, &[*po]))
        }
        Pairs::Unpaired {
            base: b, other: o, ..
        } => {
            let (x, y) = (defined(pick(base.0, b)), defined(pick(other.0, o)));
            welch_difference(Side::Values(&x), Side::Values(&y))
        }
        Pairs::Exact => {
            let all = |v: &[Option<f64>]| v.iter().flatten().copied().collect::<Vec<f64>>();
            let (x, y) = (all(base.0), all(other.0));
            welch_difference(
                exact_side(base.2, base.1, &x),
                exact_side(other.2, other.1, &y),
            )
        }
    };
    result.map_err(|e| internal(&e))
}

/// A side of a what-if with a model that draws nothing: its one value, exact; the
/// values of a side that draws, as they are.
fn exact_side(exact: bool, value: Option<f64>, values: &[f64]) -> Side<'_> {
    match (exact, value) {
        (true, Some(v)) => Side::Exact(v),
        (true, None) => Side::Values(&[]),
        (false, _) => Side::Values(values),
    }
}

fn internal(error: &taktsim_stats::StatsError) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.what_if", error.to_string()),
    )
}

/// Words for a difference with no interval, and its fix.
const fn no_interval_words(reason: NoInterval) -> (&'static str, &'static str) {
    match reason {
        NoInterval::NoVariationObserved => (
            "every pair's difference is 0: the value does not vary between the two runs",
            "nothing to fix",
        ),
        NoInterval::NoSpread => (
            "every pair differs by the same number, so the interval would have no width",
            "run both with more seeds",
        ),
        NoInterval::TooFewPairs => (
            "fewer than two pairs are defined on both sides",
            "run both with the same --seed list of at least 2 seeds",
        ),
        NoInterval::SingleReplication => (
            "a side has one value, so its spread is unknown",
            "run both with the same --seed list of at least 2 seeds",
        ),
        NoInterval::UndefinedInRun => (
            "the value is defined in no run of one side",
            "run longer, or ask about another value",
        ),
        NoInterval::NoRandomDraws => (
            "both models draw nothing: the difference is exact",
            "nothing to fix",
        ),
        NoInterval::UnpairedShare => (
            "a share of orders takes few values in a run, and over runs with different random \
             numbers its interval is wrong too often",
            "run both with the same --seed list of at least 2 seeds",
        ),
    }
}

/// The 95 % interval of a difference, or why there is none, and the notes the sides
/// carry (ADR-0038 §4).
fn difference_accuracy(
    d: &Difference,
    sides: [(&str, &MetricValue); 2],
    paired_of: usize,
    sequential: bool,
) -> Result<Vec<DifferenceAccuracy>, Failure> {
    let blank = |kind: &str| DifferenceAccuracy {
        kind: kind.to_owned(),
        interval: None,
        reason: None,
        detail: None,
        side: None,
        units_inside: None,
        undefined: None,
        of: None,
    };
    let mut out = Vec::new();
    match (d.standard_error(), d.degrees_of_freedom(), d.no_interval()) {
        (Some(se), Some(df), _) => {
            let half_width = d
                .half_width(ConfidenceLevel::DEFAULT)
                .map_err(|e| internal(&e))?
                .unwrap_or(0.0);
            let replicated = match d.method() {
                DifferenceMethod::Paired | DifferenceMethod::OneSideExact => {
                    let n = df + 1;
                    (Some(n), Some(se * f64::from(n).sqrt()))
                }
                DifferenceMethod::Welch | DifferenceMethod::Exact => (None, None),
            };
            out.push(DifferenceAccuracy {
                interval: Some(DifferenceInterval {
                    mean: d.value().unwrap_or(0.0),
                    half_width,
                    level: ConfidenceLevel::DEFAULT.level(),
                    standard_error: se,
                    degrees_of_freedom: df,
                    replications: replicated.0,
                    std_dev: replicated.1,
                    stopping: sequential.then(|| "sequential".to_owned()),
                }),
                ..blank(d.method().as_str())
            });
        }
        (_, _, reason) => {
            let reason = reason.unwrap_or(NoInterval::NoSpread);
            out.push(DifferenceAccuracy {
                reason: Some(reason.into()),
                detail: Some(no_interval_words(reason).0.to_owned()),
                ..blank("none")
            });
        }
    }
    if d.dropped() > 0 {
        out.push(DifferenceAccuracy {
            undefined: Some(d.dropped()),
            of: Some(u32::try_from(paired_of).unwrap_or(u32::MAX)),
            detail: Some("pairs with the value undefined on a side are left out".to_owned()),
            ..blank("partly_undefined")
        });
    }
    for (side, value) in sides {
        for accuracy in &value.accuracy {
            match &accuracy.kind {
                AccuracyKind::Censored {
                    units_inside,
                    detail,
                } => out.push(DifferenceAccuracy {
                    side: Some(side.to_owned()),
                    units_inside: Some(*units_inside),
                    detail: Some(detail.clone()),
                    ..blank("censored")
                }),
                AccuracyKind::PartlyUndefined {
                    undefined,
                    of,
                    detail,
                } => out.push(DifferenceAccuracy {
                    side: Some(side.to_owned()),
                    undefined: Some(*undefined),
                    of: Some(*of),
                    detail: Some(detail.clone()),
                    ..blank("partly_undefined")
                }),
                // Whether a side states its ideal time is in that side's own document;
                // the difference does not repeat it.
                AccuracyKind::Sampling(_)
                | AccuracyKind::None { .. }
                | AccuracyKind::Binomial { .. }
                | AccuracyKind::IdealTimeNotStated { .. }
                | AccuracyKind::Unknown { .. } => {}
            }
        }
    }
    Ok(out)
}

/// A value compared, before its verdict.
pub(crate) struct Compared<'r> {
    pub(crate) base: Row<'r>,
    other: Row<'r>,
    base_values: Vec<Option<f64>>,
    other_values: Vec<Option<f64>>,
    difference: Difference,
}

/// Compares two stored runs or experiments (ADR-0038). Reads only.
///
/// # Errors
///
/// `args.nothing_asked` without `<OTHER>` or a target; `args.metric_without_other`;
/// the store's and the stored results' errors (ADR-0038 §11); `what_if.*` for a
/// selector or target that names no row, several rows, a boolean row or another
/// dimension.
///
/// ```no_run
/// use taktsim_run::{Store, StoredId, WhatIfRequest, what_if};
///
/// let registry = taktsim_components::standard()?;
/// let store = Store::open(std::path::Path::new(".taktsim"))?;
/// let base: StoredId = "exp-…".parse()?;
/// let other: StoredId = "exp-…".parse()?;
/// let request = WhatIfRequest { base: &base, other: Some(&other), metrics: &[], targets: &[] };
/// let response = what_if(&registry, &store, &request)?;
/// println!("{}", response.text);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn what_if<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    request: &WhatIfRequest<'_>,
) -> Result<WhatIfResponse, Failure> {
    check_asked(request)?;
    let base = Run::read(registry, store, request.base, &READ_BASE);
    let other = request
        .other
        .map(|id| Run::read(registry, store, id, &READ_OTHER))
        .transpose();
    let (base, other) = match (base, other) {
        (Ok(base), Ok(other)) => (base, other),
        (Err(a), Err(b)) => {
            let mut diagnostics = a.diagnostics;
            diagnostics.extend(b.diagnostics);
            return Err(Failure::new(a.class, diagnostics));
        }
        (Err(failure), Ok(_)) | (Ok(_), Err(failure)) => return Err(failure),
    };
    let mut errors = Vec::new();
    let base_rows = base.rows();
    let other_rows = other.as_ref().map(Run::rows).unwrap_or_default();
    let (selected, not_compared) = match &other {
        Some(other) => select(request, &base, &base_rows, other, &other_rows, &mut errors),
        None => (Vec::new(), Vec::new()),
    };
    let targets: Vec<Option<TargetEntry>> = request
        .targets
        .iter()
        .enumerate()
        .map(|(i, target)| {
            target_entry(
                i,
                target,
                &base,
                &base_rows,
                other.as_ref().map(|o| (o, other_rows.as_slice())),
                &mut errors,
            )
        })
        .collect();
    // A selector wrong the same way on both sides is said once.
    errors.dedup();
    if !errors.is_empty() {
        let class = if errors.iter().any(|e| e.type_name.starts_with("internal.")) {
            FailureClass::Internal
        } else {
            FailureClass::Invalid
        };
        return Err(Failure::new(class, errors));
    }
    let targets: Vec<TargetEntry> = targets.into_iter().flatten().collect();
    let Some(other) = other.as_ref() else {
        let result = document_of(
            &base,
            None,
            Judged::default(),
            Vec::new(),
            targets,
            D::PACKAGE_VERSION,
        )?;
        let text = result.to_text();
        return Ok(WhatIfResponse {
            result,
            text,
            warnings: Vec::new(),
        });
    };
    let (pairs, mut pairing) = pair(&base, other);
    let window = one_window(registry, store, &base, other, &pairs)?;
    pairing.window = window.as_ref().map(|w| w.entry.clone());
    let judged = judge(&base, other, selected, &pairs, window.as_ref())?;
    let mut change_list = model_changes(&base, other);
    change_list.extend(provenance_changes(&base, other));
    let mut warnings: Vec<Diagnostic> = window
        .as_ref()
        .filter(|w| w.not_applied())
        .map(|w| windows_differ(w, &base, other))
        .into_iter()
        .collect();
    warnings.extend(judged.warnings.iter().cloned());
    let result = document_of(
        &base,
        Some((other, change_list, pairing, not_shared(&base, other))),
        judged,
        not_compared,
        targets,
        D::PACKAGE_VERSION,
    )?;
    let text = result.to_text();
    Ok(WhatIfResponse {
        result,
        text,
        warnings,
    })
}

/// The values judged, and what the error rate says of them.
#[derive(Default)]
pub(crate) struct Judged {
    pub(crate) values: Vec<ValueEntry>,
    /// The values judged with an interval.
    k: u32,
    covered: u32,
    nominal: u32,
    pub(crate) assumes: Vec<String>,
    warnings: Vec<Diagnostic>,
}

/// The rows' differences, then each verdict at the level corrected for all of them
/// (ADR-0038 §4, §5).
fn judge(
    base: &Run<'_>,
    other: &Run<'_>,
    selected: Selected<'_>,
    pairs: &Pairs,
    window: Option<&OneWindow>,
) -> Result<Judged, Failure> {
    let compared = differences(base, other, selected, pairs, window)?;
    let k = with_an_interval(&compared);
    verdicts(base, other, compared, pairs, window, k)
}

/// The differences of the rows, each other − base.
pub(crate) fn differences<'r>(
    base: &Run<'_>,
    other: &Run<'_>,
    selected: Selected<'r>,
    pairs: &Pairs,
    window: Option<&OneWindow>,
) -> Result<Vec<Compared<'r>>, Failure> {
    let mut compared = Vec::new();
    for (b, o) in selected {
        let (Ok(base_values), Ok(other_values)) = (b.values(), o.values()) else {
            continue;
        };
        // The differences are over the pair's one window; each side's own values, as
        // stored, over its own.
        let (base_over, other_over) = match window {
            Some(w) => (
                w.values(SideName::Base, &b, &base_values),
                w.values(SideName::Other, &o, &other_values),
            ),
            None => (base_values.clone(), other_values.clone()),
        };
        let difference = difference_of(
            pairs,
            (&base_over, b.stored_value(), base.exact),
            (&other_over, o.stored_value(), other.exact),
        )?;
        let difference = if is_share_of_orders(base.kpi(&b.metric.name)) {
            difference.of_shares()
        } else {
            difference
        };
        compared.push(Compared {
            base: b,
            other: o,
            base_values,
            other_values,
            difference,
        });
    }
    Ok(compared)
}

/// How many of them have an interval, and so a verdict that can be wrong.
pub(crate) fn with_an_interval(compared: &[Compared<'_>]) -> u32 {
    let judged = compared
        .iter()
        .filter(|c| c.difference.standard_error().is_some());
    u32::try_from(judged.count()).unwrap_or(u32::MAX)
}

/// Each verdict at the level corrected for `k` of them.
pub(crate) fn verdicts(
    base: &Run<'_>,
    other: &Run<'_>,
    compared: Vec<Compared<'_>>,
    pairs: &Pairs,
    window: Option<&OneWindow>,
    k: u32,
) -> Result<Judged, Failure> {
    let paired_of = match pairs {
        Pairs::Paired { seeds, .. } => seeds.len(),
        Pairs::Unpaired { .. } | Pairs::Exact => 0,
    };
    let alpha = Probability::new(LEVEL.alpha()).map_err(|e| internal(&e))?;
    let sequential = base.stored.sequential || other.stored.sequential;
    let steady = base.steady || other.steady;
    let unaligned = window.and_then(OneWindow::unapplied);
    let mut judged = Judged {
        k,
        ..Judged::default()
    };
    let mut nominal_steady = false;
    let mut share_of_orders = false;
    for c in compared {
        let (claim, claim_reason) =
            claim_of(sequential, unaligned, steady, base.kpi(&c.base.metric.name));
        if c.difference.standard_error().is_some() {
            if claim_reason.is_none() {
                judged.covered += 1;
            } else {
                judged.nominal += 1;
                nominal_steady |= claim_reason == Some("steady_state_short_run_coverage");
                share_of_orders |= claim_reason == Some(SHARE_OF_ORDERS);
            }
        }
        judged.values.push(value_entry(
            &c,
            k,
            alpha,
            paired_of,
            sequential,
            (claim, claim_reason),
            &mut judged.warnings,
        )?);
    }
    judged.assumes = assumptions(sequential, unaligned, nominal_steady, share_of_orders);
    Ok(judged)
}

/// Why the claim does not cover a share of orders.
pub(crate) const SHARE_OF_ORDERS: &str = "share_of_orders";

/// Whether a KPI counts orders by whether they were on time: a few yes-or-no answers per
/// run, for which a t interval misses more often than it says (ADR-0056 §5).
fn is_share_of_orders(kpi: Option<Kpi>) -> bool {
    matches!(
        kpi,
        Some(Kpi::GroupsOnTime | Kpi::GroupsOnTimeInFull | Kpi::GroupStatuses)
    )
}

/// Whether the claim covers a value, or holds at a nominal level only, and why
/// (ADR-0038 §5; `windows_differ` and `floor_not_applied` amended by PR #120).
fn claim_of(
    sequential: bool,
    unaligned: Option<&'static str>,
    steady: bool,
    kpi: Option<Kpi>,
) -> (&'static str, Option<&'static str>) {
    if sequential {
        ("nominal", Some("sequential_stopping"))
    } else if let Some(reason) = unaligned {
        ("nominal", Some(reason))
    } else if is_share_of_orders(kpi) {
        ("nominal", Some(SHARE_OF_ORDERS))
    } else if steady && !matches!(kpi, Some(Kpi::Deliveries | Kpi::InProgress)) {
        ("nominal", Some("steady_state_short_run_coverage"))
    } else {
        ("covered", None)
    }
}

/// One value's entry, its verdict read at 1 − α/k; a warning if it is not judged.
fn value_entry(
    c: &Compared<'_>,
    k: u32,
    alpha: Probability,
    paired_of: usize,
    sequential: bool,
    (claim, claim_reason): (&str, Option<&str>),
    warnings: &mut Vec<Diagnostic>,
) -> Result<ValueEntry, Failure> {
    let judged = verdict(&c.difference, k.max(1), alpha).map_err(|e| internal(&e))?;
    if let DifferenceVerdict::NotJudged(reason) = judged.verdict() {
        let (words, fix) = no_interval_words(reason);
        warnings.push(
            Diagnostic::warning(
                "what_if.not_judged",
                format!("{} not judged: {words}; {fix}", row_name(&c.base)),
            )
            .at(row_name(&c.base))
            .found(reason.as_str())
            .allowed("a value with a difference and its interval")
            .example(fix),
        );
    }
    let accuracy = difference_accuracy(
        &c.difference,
        [("base", c.base.value), ("other", c.other.value)],
        paired_of,
        sequential,
    )?;
    Ok(ValueEntry {
        metric: c.base.metric.name.clone(),
        labels: LabelMap(c.base.labels.clone()),
        unit: c.base.metric.unit.clone(),
        base: side_entry(&c.base, c.base_values.clone()),
        other: side_entry(&c.other, c.other_values.clone()),
        over: OverPair {
            base: c.base.metric.over,
            other: c.other.metric.over,
        },
        difference: DifferenceEntry {
            value: c.difference.value(),
            values: (c.difference.method() == DifferenceMethod::Paired)
                .then(|| c.difference.values().to_vec()),
            accuracy,
        },
        verdict: judged.verdict().as_str().to_owned(),
        verdict_interval: judged.interval().map(|i| VerdictIntervalEntry {
            level: i.level().level(),
            half_width: i.half_width(),
            lower: i.lower(),
            upper: i.upper(),
            degrees_of_freedom: i.degrees_of_freedom(),
        }),
        claim: claim.to_owned(),
        claim_reason: claim_reason.map(str::to_owned),
    })
}

/// The assumptions of the claim, in words (ADR-0038 §5).
fn assumptions(
    sequential: bool,
    unaligned: Option<&'static str>,
    nominal_steady: bool,
    share_of_orders: bool,
) -> Vec<String> {
    let mut assumes = vec![
        "replications are independent across seeds".to_owned(),
        "each side's values are what its document counted".to_owned(),
        "each value's difference is near normal".to_owned(),
    ];
    if sequential {
        assumes.push("the level is nominal under sequential stopping".to_owned());
    }
    match unaligned {
        Some("floor_not_applied") => assumes.push("the two sides' window starts before a tenth of the horizon and could not be moved there, so each difference may still hold the transient: the level is nominal".to_owned()),
        Some(_) => assumes.push("the two sides' warm-ups differ and could not be made one window, so each difference also holds the WIP each side carries at its own cut: the level is nominal".to_owned()),
        None => {}
    }
    if nominal_steady {
        assumes.push("WIP, lead time and other values of a steady-state experiment are judged at a nominal level: their intervals cover 95 % on long runs (ADR-0027), less on short ones".to_owned());
    }
    if share_of_orders {
        assumes.push("the share and the number of orders on time are judged at a nominal level: they take few values in a run, and their intervals miss more often than they say".to_owned());
    }
    assumes
}

/// A what-if of two experiments, as a command line that parses: the example of an
/// argument missing (`describe` gives the same).
const WHAT_IF_EXAMPLE: &str = "taktsim what-if \
    exp-0000000000000000000000000000000000000000000000000000000000000000 \
    exp-1111111111111111111111111111111111111111111111111111111111111111 \
    --metric \"throughput(sink)\"";

fn check_asked(request: &WhatIfRequest<'_>) -> Result<(), Failure> {
    if request.other.is_none() && request.targets.is_empty() {
        return Err(Failure::one(
            FailureClass::Invalid,
            Diagnostic::error(
                "args.nothing_asked",
                "a what-if with neither <OTHER> nor --target asks nothing",
            )
            .at("<OTHER>")
            .found("one id and no --target")
            .allowed("a second id, a --target, or both")
            .example(WHAT_IF_EXAMPLE),
        ));
    }
    if request.other.is_none() && !request.metrics.is_empty() {
        return Err(Failure::one(
            FailureClass::Invalid,
            Diagnostic::error(
                "args.metric_without_other",
                "--metric names values to compare, and there is no <OTHER> to compare with",
            )
            .at("--metric[0]")
            .found(request.metrics[0].text())
            .allowed("--metric with a second id")
            .example(WHAT_IF_EXAMPLE),
        ));
    }
    Ok(())
}

/// A row as text: its metric, and its labels in brackets.
pub(crate) fn row_name(row: &Row<'_>) -> String {
    if row.labels.is_empty() {
        row.metric.name.clone()
    } else {
        let labels: Vec<String> = row.labels.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("{}[{}]", row.metric.name, labels.join(","))
    }
}

fn side_entry(row: &Row<'_>, values: Vec<Option<f64>>) -> WhatIfSide {
    WhatIfSide {
        value: row.stored_value(),
        accuracy: row.value.accuracy.clone(),
        values,
    }
}

pub(crate) type Selected<'r> = Vec<(Row<'r>, Row<'r>)>;

/// The rows to compare, in the base's order, and the target rows of one side only.
fn select<'r>(
    request: &WhatIfRequest<'_>,
    base: &Run<'_>,
    base_rows: &'r [Row<'r>],
    other: &Run<'_>,
    other_rows: &'r [Row<'r>],
    errors: &mut Vec<Diagnostic>,
) -> (Selected<'r>, Vec<WhatIfNotCompared>) {
    let chosen = |run: &Run<'_>,
                  rows: &'r [Row<'r>],
                  side: &str,
                  errors: &mut Vec<Diagnostic>|
     -> Vec<&'r Row<'r>> {
        if request.metrics.is_empty() {
            return rows.iter().filter(|row| run.is_target_row(row)).collect();
        }
        for (i, selector) in request.metrics.iter().enumerate() {
            if !rows.iter().any(|row| selector.matches(row)) {
                let result = format!("{side} result {}", run.id);
                let path = format!("--metric[{i}]");
                let mut line = unknown_metric(&path, selector, rows, &result);
                line.file = Some(run.reader.argument.to_owned());
                errors.push(line);
            }
        }
        rows.iter()
            .filter(|row| request.metrics.iter().any(|s| s.matches(row)))
            .collect()
    };
    let in_base = chosen(base, base_rows, "base", errors);
    let in_other = chosen(other, other_rows, "other", errors);
    for row in in_base.iter().chain(&in_other) {
        if row.values().is_err() {
            errors.push(not_numeric(row));
        }
    }
    let mut selected = Vec::new();
    let mut not_compared = Vec::new();
    for b in &in_base {
        match other_rows.iter().find(|o| o.key() == b.key()) {
            Some(o) => selected.push((copy(b), copy(o))),
            None => not_compared.push(WhatIfNotCompared {
                metric: b.metric.name.clone(),
                labels: LabelMap(b.labels.clone()),
                reason: "only_in_base".to_owned(),
            }),
        }
    }
    for o in &in_other {
        if !base_rows.iter().any(|b| b.key() == o.key()) {
            not_compared.push(WhatIfNotCompared {
                metric: o.metric.name.clone(),
                labels: LabelMap(o.labels.clone()),
                reason: "only_in_other".to_owned(),
            });
        }
    }
    (selected, not_compared)
}

/// `--metric` names a row of yes or no.
pub(crate) fn not_numeric(row: &Row<'_>) -> Diagnostic {
    Diagnostic::error(
        "what_if.not_numeric",
        format!(
            "{} holds yes or no values, which have no difference",
            row_name(row)
        ),
    )
    .at(row_name(row))
    .found("boolean values")
    .allowed("a row of numbers")
    .example("throughput(sink)")
}

pub(crate) fn copy<'r>(row: &Row<'r>) -> Row<'r> {
    Row {
        metric: row.metric,
        value: row.value,
        labels: row.labels.clone(),
    }
}

/// `--metric` names no row of `result`, such as `base result run-…`. The caller adds the
/// argument that names it.
pub(crate) fn unknown_metric(
    path: &str,
    selector: &MetricSelector,
    rows: &[Row<'_>],
    result: &str,
) -> Diagnostic {
    let names: Vec<&str> = {
        let mut names: Vec<&str> = rows.iter().map(|r| r.metric.name.as_str()).collect();
        names.dedup();
        names
    };
    if selector.name() == IN_FULL && names.contains(&ON_TIME) && !names.contains(&IN_FULL) {
        // No other metric says the same, so none is suggested.
        return Diagnostic::error(
            "what_if.unknown_metric",
            format!(
                "the {result} was stored before taktsim reported `{IN_FULL}`: run its model \
                 again with this version"
            ),
        )
        .at(path)
        .found(selector.text())
        .allowed(names.join(", "));
    }
    let (allowed, example, close) = if names.contains(&selector.name()) {
        label_fix(selector, rows)
    } else if let Some(new) = renamed(selector.name()).filter(|new| names.contains(&new.as_str())) {
        // As asked, under the name it has now.
        let labels = selector
            .text()
            .find('[')
            .map_or("", |at| &selector.text()[at..]);
        (names.join(", "), format!("{new}{labels}"), true)
    } else {
        let mut sorted = names.clone();
        sorted.sort_unstable();
        let nearest = suggest_part(selector.name(), sorted);
        let close = nearest.is_some();
        let first = || names.first().copied().unwrap_or("throughput(sink)");
        let example = nearest.unwrap_or_else(|| first().to_owned());
        (names.join(", "), example, close)
    };
    // Only for a name close to the one asked: any other is an example of what is allowed.
    let hint = if close {
        format!("; did you mean `{example}`?")
    } else {
        String::new()
    };
    Diagnostic::error(
        "what_if.unknown_metric",
        format!("`{}` matches no row of the {result}{hint}", selector.text()),
    )
    .at(path)
    .found(selector.text())
    .allowed(allowed)
    .example(example)
}

/// For a metric that exists with labels no row holds: the labels its rows hold, those
/// of the label asked first, and the selector with the closest value of it. With whether
/// that value is close, not only an example.
pub(crate) fn label_fix(selector: &MetricSelector, rows: &[Row<'_>]) -> (String, String, bool) {
    let of_metric: Vec<&Row<'_>> = rows
        .iter()
        .filter(|r| r.metric.name == selector.name())
        .collect();
    let wrong = selector
        .labels()
        .iter()
        .find(|(label, value)| !of_metric.iter().any(|r| r.labels.get(label) == Some(value)));
    let Some((label, value)) = wrong else {
        // Each label is held by some row, but no row holds them all.
        let pairs: BTreeSet<String> = of_metric.iter().map(|r| row_name(r)).collect();
        let pairs: Vec<String> = pairs.into_iter().collect();
        let example = pairs
            .first()
            .cloned()
            .unwrap_or_else(|| selector.name().to_owned());
        return (pairs.join(", "), example, false);
    };
    let values: BTreeSet<&str> = of_metric
        .iter()
        .filter_map(|r| r.labels.get(label).map(String::as_str))
        .collect();
    if values.is_empty() {
        let labels: BTreeSet<&str> = of_metric
            .iter()
            .flat_map(|r| r.labels.keys().map(String::as_str))
            .collect();
        let labels: Vec<&str> = labels.into_iter().collect();
        let example = of_metric
            .first()
            .map_or_else(|| selector.name().to_owned(), |r| row_name(r));
        let allowed = if labels.is_empty() {
            "no label".to_owned()
        } else {
            format!("the labels {}", labels.join(", "))
        };
        return (allowed, example, false);
    }
    let values: Vec<&str> = values.into_iter().collect();
    let nearest = suggest_part(value, values.iter().copied());
    let close = nearest.is_some();
    let nearest = nearest.unwrap_or_else(|| values[0].to_owned());
    let fixed: Vec<String> = selector
        .labels()
        .iter()
        .map(|(l, v)| {
            if l == label {
                format!("{l}={nearest}")
            } else {
                format!("{l}={v}")
            }
        })
        .collect();
    (
        values
            .iter()
            .map(|v| format!("{label}={v}"))
            .collect::<Vec<_>>()
            .join(", "),
        format!("{}[{}]", selector.name(), fixed.join(",")),
        close,
    )
}

/// A target's entry, or `None` with its errors pushed.
fn target_entry(
    index: usize,
    target: &Target,
    base: &Run<'_>,
    base_rows: &[Row<'_>],
    other: Option<(&Run<'_>, &[Row<'_>])>,
    errors: &mut Vec<Diagnostic>,
) -> Option<TargetEntry> {
    let path = format!("--target[{index}]");
    let row_of = |run: &Run<'_>,
                  rows: &'_ [Row<'_>],
                  side: &str,
                  errors: &mut Vec<Diagnostic>|
     -> Option<usize> {
        let matching: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| target.selector().matches(r))
            .map(|(i, _)| i)
            .collect();
        match matching.as_slice() {
            [] => {
                let result = format!("{side} result {}", run.id);
                let mut line = unknown_metric(&path, target.selector(), rows, &result);
                line.file = Some(run.reader.argument.to_owned());
                errors.push(line);
                None
            }
            [one] => Some(*one),
            several => {
                let names: Vec<String> = several.iter().map(|i| row_name(&rows[*i])).collect();
                errors.push(
                    Diagnostic::error(
                        "what_if.target_rows",
                        format!(
                            "`{}` selects {} rows; a target asks about one",
                            target.selector().text(),
                            several.len()
                        ),
                    )
                    .at(&path)
                    .found(names.join(", "))
                    .allowed("a selector of one row")
                    // The target, asked of the first row it selects.
                    .example(format!(
                        "{} {} {}",
                        names.first().map_or("throughput(sink)", String::as_str),
                        operator_symbol(target.operator()),
                        target.quantity()
                    )),
                );
                None
            }
        }
    };
    let b = row_of(base, base_rows, "base", errors);
    let o = other.map(|(run, rows)| (run, rows, row_of(run, rows, "other", errors)));
    let b = b?;
    let row = &base_rows[b];
    let Some(value) = quantity_in(&row.metric.unit, target.quantity()) else {
        let (allowed, example) = dimension_words(&row.metric.unit);
        errors.push(
            Diagnostic::error(
                "what_if.target_unit",
                format!(
                    "{} is not in the dimension of {}, whose unit is {}",
                    target.quantity(),
                    row_name(row),
                    row.metric.unit
                ),
            )
            .at(&path)
            .found(target.quantity())
            .allowed(allowed)
            // The whole target, as `--target` takes it, with a quantity of the row's
            // dimension.
            .example(format!(
                "{} {} {example}",
                target.selector().text(),
                operator_symbol(target.operator())
            )),
        );
        return None;
    };
    let base_side = share_side(base, row, target.operator(), value, errors, &path)?;
    let other_side = match o {
        None => None,
        Some((run, rows, Some(i))) => Some(share_side(
            run,
            &rows[i],
            target.operator(),
            value,
            errors,
            &path,
        )?),
        Some((_, _, None)) => return None,
    };
    Some(TargetEntry {
        target: target.text().to_owned(),
        metric: row.metric.name.clone(),
        labels: LabelMap(row.labels.clone()),
        operator: target.operator().as_str().to_owned(),
        value,
        unit: row.metric.unit.clone(),
        base: base_side,
        other: other_side,
    })
}

/// The operator as a target writes it: `>=` or `<=`.
const fn operator_symbol(operator: TargetOperator) -> &'static str {
    match operator {
        TargetOperator::AtLeast => ">=",
        TargetOperator::AtMost => "<=",
    }
}

/// A quantity in the dimension of `unit`, converted to it; `None` otherwise.
fn quantity_in(unit: &MetricUnit, text: &str) -> Option<f64> {
    match unit {
        MetricUnit::ItemsPerSecond => text.parse::<Rate>().ok().map(Rate::as_per_second),
        MetricUnit::Share => text.parse::<Ratio>().ok().map(Ratio::as_fraction),
        MetricUnit::Seconds => text
            .parse::<SimDuration>()
            .ok()
            .map(SimDuration::as_secs_f64),
        MetricUnit::Stops => parse_number(text, "stop"),
        MetricUnit::Items
        | MetricUnit::Outcomes
        | MetricUnit::Setups
        | MetricUnit::Orders
        | MetricUnit::Other(_) => parse_number(text, "part"),
    }
}

const fn dimension_words(unit: &MetricUnit) -> (&'static str, &'static str) {
    match unit {
        MetricUnit::Stops => ("a number of stops, a fraction allowed", "2 stops"),
        MetricUnit::ItemsPerSecond => ("a rate: parts/s, parts/min or parts/h", "56.25 parts/h"),
        MetricUnit::Share => ("a share with its unit: `10%`", "10%"),
        MetricUnit::Seconds => ("a duration: d, h, min, s, ms", "4min"),
        MetricUnit::Items
        | MetricUnit::Outcomes
        | MetricUnit::Setups
        | MetricUnit::Orders
        | MetricUnit::Other(_) => ("a number of parts, a fraction allowed", "450 parts"),
    }
}

fn share_side(
    run: &Run<'_>,
    row: &Row<'_>,
    operator: TargetOperator,
    target: f64,
    errors: &mut Vec<Diagnostic>,
    path: &str,
) -> Option<TargetSide> {
    let Ok(values) = row.values() else {
        errors.push(
            Diagnostic::error(
                "what_if.not_numeric",
                format!(
                    "{} holds yes or no values; a target needs numbers",
                    row_name(row)
                ),
            )
            .at(path)
            .found("boolean values")
            .allowed("a row of numbers")
            .example("delivered(sink) >= 450 parts"),
        );
        return None;
    };
    let defined: Vec<f64> = values.iter().flatten().copied().collect();
    let undefined = u32::try_from(values.len() - defined.len()).unwrap_or(u32::MAX);
    let of = u32::try_from(defined.len()).unwrap_or(u32::MAX);
    let reached = u32::try_from(
        defined
            .iter()
            .filter(|v| operator.reaches(**v, target))
            .count(),
    )
    .unwrap_or(u32::MAX);
    let none = |reason: NoIntervalReason, detail: &str| ShareAccuracy {
        kind: "none".to_owned(),
        method: None,
        interval: None,
        reason: Some(reason),
        detail: Some(detail.to_owned()),
        stopping: None,
    };
    let accuracy = if of == 0 {
        none(
            NoIntervalReason::UndefinedInRun,
            "the row is defined in no replication",
        )
    } else if run.exact {
        none(
            NoIntervalReason::NoRandomDraws,
            "the model draws nothing: every replication gives the same value, so the share is exact",
        )
    } else {
        let interval = match clopper_pearson(reached, of, ConfidenceLevel::DEFAULT) {
            Ok(interval) => interval,
            Err(error) => {
                // Unreachable for 0 < of and reached ≤ of; said, never dropped.
                errors.push(Diagnostic::error("internal.what_if", error.to_string()).at(path));
                return None;
            }
        };
        ShareAccuracy {
            kind: "binomial".to_owned(),
            method: Some("clopper_pearson".to_owned()),
            interval: Some(ShareIntervalEntry {
                lower: interval.lower(),
                upper: interval.upper(),
                level: ConfidenceLevel::DEFAULT.level(),
            }),
            reason: None,
            detail: None,
            stopping: run.stored.sequential.then(|| "sequential".to_owned()),
        }
    };
    Some(TargetSide {
        reached,
        of,
        undefined,
        value: (of > 0).then(|| f64::from(reached) / f64::from(of)),
        accuracy: vec![accuracy],
    })
}

fn model_changes(base: &Run<'_>, other: &Run<'_>) -> Vec<ChangeEntry> {
    changes(&base.stored.model, &other.stored.model)
        .into_iter()
        .map(|change| {
            let path = change.path().to_owned();
            match change.kind() {
                ChangeKind::Value { base, other } => ChangeEntry {
                    path,
                    base: Some(base.clone()),
                    other: Some(other.clone()),
                    only_in: None,
                    what: None,
                },
                ChangeKind::OnlyIn { side, value } => {
                    let is_base = side.as_str() == "base";
                    ChangeEntry {
                        path,
                        base: is_base.then(|| value.clone()),
                        other: (!is_base).then(|| value.clone()),
                        only_in: Some(side.as_str().to_owned()),
                        what: None,
                    }
                }
                ChangeKind::Order { base, other } => {
                    let ids = |ids: &[String]| {
                        Json::Array(ids.iter().map(|id| Json::from(id.as_str())).collect())
                    };
                    ChangeEntry {
                        path,
                        base: Some(ids(base)),
                        other: Some(ids(other)),
                        only_in: None,
                        what: Some("order".to_owned()),
                    }
                }
            }
        })
        .collect()
}

/// The code that ran, where it differs (ADR-0038 §8).
fn provenance_changes(base: &Run<'_>, other: &Run<'_>) -> Vec<ChangeEntry> {
    let (b, o) = (&base.stored.result, &other.stored.result);
    let trace =
        |r: &crate::result::ResultDocument| r.runs.first().and_then(|run| run.trace.clone());
    let (bt, ot) = (trace(b), trace(o));
    let mut fields = vec![
        (
            "engine",
            Some(b.provenance.engine.clone()),
            Some(o.provenance.engine.clone()),
        ),
        (
            "engine_version",
            Some(b.provenance.engine_version.clone()),
            Some(o.provenance.engine_version.clone()),
        ),
        (
            "package",
            Some(b.provenance.package.clone()),
            Some(o.provenance.package.clone()),
        ),
        (
            "package_version",
            Some(b.provenance.package_version.clone()),
            Some(o.provenance.package_version.clone()),
        ),
    ];
    if let (Some(bt), Some(ot)) = (bt, ot) {
        fields.push((
            "record_format",
            Some(bt.record_format),
            Some(ot.record_format),
        ));
        fields.push((
            "message_format",
            Some(bt.message_format),
            Some(ot.message_format),
        ));
    }
    fields
        .into_iter()
        .filter(|(_, x, y)| x != y)
        .map(|(key, x, y)| ChangeEntry {
            path: format!("provenance.{key}"),
            base: x.map(Json::from),
            other: y.map(Json::from),
            only_in: None,
            what: None,
        })
        .collect()
}

/// The ids of components in one model only, sorted.
fn not_shared(base: &Run<'_>, other: &Run<'_>) -> Vec<String> {
    let ids = |run: &Run<'_>| -> BTreeSet<String> {
        run.stored
            .model
            .document()
            .components()
            .iter()
            .map(|c| c.id().to_owned())
            .collect()
    };
    let (b, o) = (ids(base), ids(other));
    b.symmetric_difference(&o).cloned().collect()
}

/// The document of a what-if from its parts.
fn document_of(
    base: &Run<'_>,
    other: Option<(&Run<'_>, Vec<ChangeEntry>, Pairing, Vec<String>)>,
    judged: Judged,
    not_compared: Vec<WhatIfNotCompared>,
    targets: Vec<TargetEntry>,
    version: &str,
) -> Result<WhatIfDocument, Failure> {
    let Judged {
        values,
        k,
        covered,
        nominal,
        assumes,
        warnings: _,
    } = judged;
    let per_value = per_value(k).map_err(|e| internal(&e))?;
    let count = |word: &str| {
        u32::try_from(values.iter().filter(|v| v.verdict == word).count()).unwrap_or(u32::MAX)
    };
    let counts = WhatIfCounts {
        higher: count("higher"),
        lower: count("lower"),
        no_significant_difference: count("no_significant_difference"),
        not_judged: count("not_judged"),
    };
    let (other_run, changes, pairing, not_shared) = match other {
        Some((run, changes, pairing, not_shared)) => (
            Some(run.summary()),
            Some(changes),
            Some(pairing),
            not_shared,
        ),
        None => (None, None, None, Vec::new()),
    };
    Ok(WhatIfDocument {
        base: base.summary(),
        other: other_run,
        changes,
        pairing,
        streams: Streams { not_shared },
        values,
        counts,
        error_rate: WhatIfErrorRate {
            stated: LEVEL.alpha(),
            judged: k,
            covered,
            nominal,
            per_value,
            correction: "bonferroni".to_owned(),
            scope: "one_comparison".to_owned(),
            assumes,
        },
        not_compared,
        targets,
        taktsim_version: version.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::paired_window_start;

    #[test]
    fn a_pair_starts_at_the_later_warm_up_or_a_tenth_of_the_horizon() {
        let start = |b: &str, o: &str, h: &str| {
            paired_window_start(b.parse().unwrap(), o.parse().unwrap(), h.parse().unwrap())
                .to_string()
        };
        assert_eq!(start("0s", "0s", "800min"), "80min");
        assert_eq!(start("45s", "525s", "50min"), "525s");
        assert_eq!(start("0s", "2h", "800min"), "2h");
    }
}
