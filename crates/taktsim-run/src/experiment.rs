//! Experiments over several seeds (ADR-0025 §4, §5, §8, §9). An experiment is a prefix
//! of its seed order: runs enter the statistics and the stopping decision strictly in
//! that order, so the document is a function of the counted runs, whatever finished
//! first and whatever thread ran what.

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use taktsim_components::{Domain, Kpi, Ports, Registry};
use taktsim_core::RunOutcome;
use taktsim_model::{Document, Model};
use taktsim_stats::{ReplicationControl, ReplicationPlan, ReplicationStatus, StatsError};
use taktsim_units::{Ratio, SimDuration, SimTime};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::facts::Places;
use crate::id::ExperimentId;
use crate::memory;
use crate::metrics::{self, KpiSpec, Labels, Targets, Window};
use crate::result::{
    Accuracy, AccuracyKind, AccuracyPlan, Metric, MetricValue, Over, PerReplication, Provenance,
    ResultDocument, Scalar, ShiftEntry, WarmUpReport,
};
use crate::store::{Store, StoredResult, TRACE_FILE};
use crate::trace_space::{Asked, TraceSpace};
use crate::warm_up::{self, PILOT, Rule};
use crate::{One, Ready, RunRequest, RunResponse, Worked};

/// What a long command may spend (ADR-0019 item 4, ADR-0025 §4). Each is a flag; which
/// are required depends on what is asked, so each may be absent here.
///
/// ```
/// use std::num::{NonZeroU32, NonZeroU64};
/// use taktsim_run::Budget;
///
/// let budget = Budget { max_runs: NonZeroU32::new(100), max_seconds: NonZeroU64::new(600) };
/// assert_eq!(budget.max_runs.map(NonZeroU32::get), Some(100));
/// assert_eq!(Budget::none().max_seconds, None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Budget {
    /// The most replications.
    pub max_runs: Option<NonZeroU32>,
    /// The most seconds of wall-clock time. Only the length of the counted prefix
    /// depends on it, never its content.
    pub max_seconds: Option<NonZeroU64>,
}

impl Budget {
    /// No budget.
    ///
    /// ```
    /// assert_eq!(taktsim_run::Budget::none().max_runs, None);
    /// ```
    #[must_use]
    pub const fn none() -> Self {
        Self {
            max_runs: None,
            max_seconds: None,
        }
    }
}

/// How a command ended, typed, so an exit code never comes from the open word
/// `stop_reason` (ADR-0025 §5).
///
/// ```
/// use taktsim_run::Ended;
///
/// fn exit_code(ended: Ended) -> u8 {
///     match ended {
///         Ended::Complete => 0,
///         Ended::BudgetExhausted | Ended::EventLimit => 3,
///         Ended::Cancelled => 4,
///     }
/// }
/// assert_eq!(exit_code(Ended::Cancelled), 4);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Everything asked for finished: the list, or every target.
    Complete,
    /// `--max-runs` or `--max-seconds` was used up first.
    BudgetExhausted,
    /// A replication was stopped by `--max-events`.
    EventLimit,
    /// A signal, or the caller's flag.
    Cancelled,
}

/// How one replication ended, as the sequencer takes it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outcome {
    /// It finished: its value on each target row, `None` where undefined.
    Values(Vec<Option<f64>>),
    /// `--max-events` stopped it.
    EventLimit,
    /// It failed.
    Failed,
}

/// Why an experiment stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Every seed of a list finished.
    SeedsFinished,
    /// Every target row reached its target.
    PrecisionReached,
    /// `--max-runs` ran under targets.
    BudgetExhausted,
    /// `--max-seconds` ran out.
    Clock,
    /// The replication at this index hit `--max-events`.
    EventLimit(u32),
    /// The replication at this index failed.
    Failed(u32),
    /// A signal.
    Cancelled,
}

/// What the sequencer says after a result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Step {
    /// The indices committed by this result, in order.
    pub(crate) committed: Vec<u32>,
    /// Every replication from this index on is not needed and may be cut.
    pub(crate) cancel_from: Option<u32>,
}

/// One target row's control. A row undefined in some replication never reaches its
/// target (ADR-0025 §5).
#[derive(Debug, Clone, PartialEq)]
struct RowControl {
    control: ReplicationControl,
    spoiled: bool,
}

/// The stopping decision, with no threads and no clock (ADR-0025 §8). It keeps the
/// value matrix, one `Option<f64>` per committed seed and target row; the controls are
/// an incremental form of a function of that matrix, which [`rebuild`](Self::rebuild)
/// replays.
#[derive(Debug, Clone)]
pub(crate) struct Sequencer {
    total: u32,
    sequential: bool,
    plans: Vec<ReplicationPlan>,
    min_replications: u32,
    matrix: Vec<Vec<Option<f64>>>,
    controls: Vec<RowControl>,
    pending: BTreeMap<u32, Outcome>,
    lowest_failure: Option<u32>,
    stop: Option<Stop>,
}

impl Sequencer {
    /// A sequencer of `total` seeds; with `sequential`, one control per target.
    pub(crate) fn new(
        targets: &[Ratio],
        total: u32,
        sequential: bool,
        min_replications: u32,
    ) -> Result<Self, StatsError> {
        let plans = if sequential {
            targets
                .iter()
                .map(|target| ReplicationPlan::new(*target, min_replications, total))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let mut sequencer = Self {
            total,
            sequential,
            plans,
            min_replications,
            matrix: Vec::new(),
            controls: Vec::new(),
            pending: BTreeMap::new(),
            lowest_failure: None,
            stop: None,
        };
        sequencer.rebuild_controls()?;
        Ok(sequencer)
    }

    /// Why it stopped, once it has.
    pub(crate) const fn stop(&self) -> Option<Stop> {
        self.stop
    }

    /// How many seeds are committed.
    pub(crate) fn committed(&self) -> u32 {
        u32::try_from(self.matrix.len()).unwrap_or(u32::MAX)
    }

    /// The committed values.
    pub(crate) fn matrix(&self) -> &[Vec<Option<f64>>] {
        &self.matrix
    }

    fn rebuild_controls(&mut self) -> Result<(), StatsError> {
        self.controls = self
            .plans
            .iter()
            .map(|plan| RowControl {
                control: ReplicationControl::new(*plan),
                spoiled: false,
            })
            .collect();
        let matrix = std::mem::take(&mut self.matrix);
        for row in &matrix {
            self.push_controls(row)?;
        }
        self.matrix = matrix;
        Ok(())
    }

    /// Replaces the matrix, as M9 does when a warm-up moves, and replays the controls.
    pub(crate) fn rebuild(&mut self, matrix: &[Vec<Option<f64>>]) -> Result<(), StatsError> {
        self.matrix = matrix.to_vec();
        self.rebuild_controls()?;
        self.stop = self.stop.or_else(|| self.decide());
        Ok(())
    }

    fn push_controls(&mut self, values: &[Option<f64>]) -> Result<(), StatsError> {
        for (row, control) in self.controls.iter_mut().enumerate() {
            match values.get(row).copied().flatten() {
                Some(value) => {
                    control.control.push(value)?;
                }
                None => control.spoiled = true,
            }
        }
        Ok(())
    }

    /// The decision after the committed seeds.
    fn decide(&self) -> Option<Stop> {
        let n = self.committed();
        if !self.sequential {
            return (n >= self.total).then_some(Stop::SeedsFinished);
        }
        let reached = n >= self.min_replications
            && self.controls.iter().all(|row| {
                !row.spoiled && row.control.status() == ReplicationStatus::PrecisionReached
            });
        if reached {
            Some(Stop::PrecisionReached)
        } else if n >= self.total {
            Some(Stop::BudgetExhausted)
        } else {
            None
        }
    }

    /// The replication at `index` finished with `outcome`.
    pub(crate) fn on_finished(&mut self, index: u32, outcome: Outcome) -> Result<Step, StatsError> {
        if self.stop.is_some() || index < self.committed() || index >= self.total {
            if let Some(step) = self.settle_lowest(index, outcome)? {
                return Ok(step);
            }
            return Ok(Step {
                committed: Vec::new(),
                cancel_from: Some(self.committed()),
            });
        }
        if matches!(outcome, Outcome::EventLimit | Outcome::Failed) {
            self.lowest_failure = Some(self.lowest_failure.map_or(index, |low| low.min(index)));
        }
        self.pending.insert(index, outcome);
        let mut committed = Vec::new();
        while self.stop.is_none() {
            let next = self.committed();
            let Some(outcome) = self.pending.remove(&next) else {
                break;
            };
            match outcome {
                Outcome::Values(values) => {
                    self.push_controls(&values)?;
                    self.matrix.push(values);
                    committed.push(next);
                    self.stop = self.decide();
                }
                Outcome::EventLimit => self.stop = Some(Stop::EventLimit(next)),
                Outcome::Failed => self.stop = Some(Stop::Failed(next)),
            }
        }
        let cancel_from = if self.stop.is_some() {
            self.pending.clear();
            Some(self.committed())
        } else {
            self.lowest_failure.map(|low| low + 1)
        };
        Ok(Step {
            committed,
            cancel_from,
        })
    }

    /// After a clock stop or a signal with nothing committed, the lowest seed's own
    /// ending settles what is left (ADR-0025 §5). The cut reaches a run only while it
    /// processes events, so the lowest seed can still arrive finished, while it folds
    /// and writes its result: it is then the one run counted, since the document needs
    /// one and a finished run says more than a partial one. Its failure is the
    /// experiment's. Its event limit leaves the stop, and its partial document is what
    /// is left. `Some` if this commits it.
    fn settle_lowest(&mut self, index: u32, outcome: Outcome) -> Result<Option<Step>, StatsError> {
        let open = match self.stop {
            Some(Stop::Clock | Stop::Cancelled) => index == 0 && self.committed() == 0,
            Some(
                Stop::SeedsFinished
                | Stop::PrecisionReached
                | Stop::BudgetExhausted
                | Stop::EventLimit(_)
                | Stop::Failed(_),
            )
            | None => false,
        };
        if !open {
            return Ok(None);
        }
        match outcome {
            Outcome::Values(values) => {
                self.push_controls(&values)?;
                self.matrix.push(values);
                Ok(Some(Step {
                    committed: vec![0],
                    cancel_from: Some(1),
                }))
            }
            Outcome::Failed => {
                self.stop = Some(Stop::Failed(0));
                Ok(None)
            }
            Outcome::EventLimit => Ok(None),
        }
    }

    /// The clock ran out: the committed prefix is the experiment.
    pub(crate) fn on_deadline(&mut self) {
        if self.stop.is_none() {
            self.stop = Some(Stop::Clock);
            self.pending.clear();
        }
    }

    /// A signal: the committed prefix is what is left.
    pub(crate) fn on_cancel(&mut self) {
        if self.stop.is_none() {
            self.stop = Some(Stop::Cancelled);
            self.pending.clear();
        }
    }
}

/// The seeds of an experiment.
#[derive(Debug, Clone, Copy)]
pub(crate) enum SeedList<'a> {
    /// A sorted list.
    List(&'a [u64]),
    /// `first, first + 1, …`, at most `count`.
    Sequence { first: u64, count: u32 },
}

impl SeedList<'_> {
    fn len(&self) -> u32 {
        match self {
            Self::List(seeds) => u32::try_from(seeds.len()).unwrap_or(u32::MAX),
            Self::Sequence { count, .. } => *count,
        }
    }

    fn seed(&self, index: u32) -> u64 {
        match self {
            Self::List(seeds) => seeds.get(index as usize).copied().unwrap_or(0),
            Self::Sequence { first, .. } => first + u64::from(index),
        }
    }

    const fn sequential(&self) -> bool {
        match self {
            Self::List(_) => false,
            Self::Sequence { .. } => true,
        }
    }
}

/// What a row's value is in a run that does not have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowKind {
    /// A count or a rate: 0, a true value.
    Zero,
    /// Undefined.
    Undefined,
}

/// A metric of the experiment: its name, what it is, and the rows the model
/// determines, in order.
#[derive(Debug, Clone)]
struct PlanMetric {
    name: String,
    unit: &'static str,
    at_end: bool,
    kind: RowKind,
    required: bool,
    fixed: Vec<Option<Labels>>,
    spec: Option<KpiSpec>,
}

/// A run's rows of one metric by their labels.
type RowsByLabel<'a> = BTreeMap<Option<&'a Labels>, &'a MetricValue>;

impl PlanMetric {
    /// A run's value on a row, given what the run has there.
    fn value(&self, found: Option<&MetricValue>) -> Option<f64> {
        match (found.and_then(|v| v.value.as_f64()), self.kind) {
            (Some(value), RowKind::Zero | RowKind::Undefined) => Some(value),
            (None, RowKind::Zero) => Some(0.0),
            (None, RowKind::Undefined) => None,
        }
    }
}

/// The rows of an experiment, from the model and the registry, so neither the order
/// nor the set depends on what the lowest seed happened to do (ADR-0025 §5).
#[derive(Debug, Clone)]
pub(crate) struct RowPlan {
    metrics: Vec<PlanMetric>,
    targets: Targets,
}

/// The unit of M7's counters.
const ITEMS: &str = "items";

impl RowPlan {
    pub(crate) fn of<D: Domain>(registry: &Registry<D>, document: &Document) -> Self {
        let roles = registry.roles();
        let mut metrics = Vec::new();
        let count = |name: String, required: bool| PlanMetric {
            name,
            unit: ITEMS,
            at_end: false,
            kind: RowKind::Zero,
            required,
            fixed: vec![None],
            spec: None,
        };
        for entry in document.components() {
            let ports = roles.ports(entry.type_name());
            let id = entry.id();
            metrics.push(count(
                format!("created({id})"),
                ports == Some(Ports::Outlet),
            ));
            metrics.push(count(
                format!("delivered({id})"),
                ports == Some(Ports::Inlet),
            ));
            metrics.push(count(format!("scrapped({id})"), false));
            metrics.push(count(format!("consumed({id})"), false));
        }
        metrics.push(PlanMetric {
            at_end: true,
            ..count("items_alive".to_owned(), true)
        });
        for spec in metrics::kpi_specs(registry, document) {
            let kind = match spec.kpi {
                Kpi::Deliveries
                | Kpi::Outcomes
                | Kpi::Changeovers
                | Kpi::GroupStatuses
                | Kpi::GroupLosses => RowKind::Zero,
                Kpi::Occupancy
                | Kpi::StateShares
                | Kpi::InProgress
                | Kpi::AwaitingRelease
                | Kpi::Transit
                | Kpi::OutcomeShares
                | Kpi::Oee
                | Kpi::ChangeoverShare
                | Kpi::HeldUpShare
                | Kpi::GroupsOnTime
                | Kpi::GroupsOnTimeInFull
                | Kpi::GroupLateness
                | Kpi::GroupCompletion
                | Kpi::GroupLeadTime => RowKind::Undefined,
            };
            metrics.push(PlanMetric {
                name: spec.metric.clone(),
                unit: spec.unit(),
                at_end: false,
                kind,
                // The orders are the run's: a shift has no rows of them.
                required: !metrics::is_of_orders(spec.kpi),
                fixed: spec.fixed_rows(),
                spec: Some(spec),
            });
        }
        Self {
            metrics,
            targets: metrics::targets(document),
        }
    }

    /// The target rows, in plan order: a metric, a row, and its target.
    fn target_rows(&self) -> Vec<(usize, Option<Labels>, Ratio)> {
        let mut rows = Vec::new();
        for (index, metric) in self.metrics.iter().enumerate() {
            let (Some(spec), Some(target)) = (&metric.spec, self.targets.get(&metric.name)) else {
                continue;
            };
            for labels in &metric.fixed {
                if spec.is_target_row(labels.as_ref()) {
                    rows.push((index, labels.clone(), *target));
                }
            }
        }
        rows
    }

    /// The names of the lead time KPIs.
    fn transit(&self) -> Vec<&str> {
        self.metrics
            .iter()
            .filter(|metric| {
                metric
                    .spec
                    .as_ref()
                    .is_some_and(|spec| spec.kpi == Kpi::Transit)
            })
            .map(|metric| metric.name.as_str())
            .collect()
    }

    /// The targets of the target rows, for the sequencer.
    pub(crate) fn targets(&self) -> Vec<Ratio> {
        self.target_rows().into_iter().map(|(_, _, t)| t).collect()
    }

    /// A run's value on one row.
    fn value_of(metric: &PlanMetric, labels: Option<&Labels>, metrics: &[Metric]) -> Option<f64> {
        metric.value(
            metrics
                .iter()
                .find(|m| m.name == metric.name)
                .and_then(|m| m.values.iter().find(|v| v.labels.as_ref() == labels)),
        )
    }

    /// A run's value on the row `name` with `labels`, as an experiment folds it into its
    /// `per_replication` column; `None` also for a metric the plan does not have.
    pub(crate) fn value_in(
        &self,
        name: &str,
        labels: Option<&Labels>,
        metrics: &[Metric],
    ) -> Option<f64> {
        let metric = self.metrics.iter().find(|m| m.name == name)?;
        Self::value_of(metric, labels, metrics)
    }

    /// A run's values on the target rows.
    pub(crate) fn target_values(&self, result: &ResultDocument) -> Vec<Option<f64>> {
        self.target_rows()
            .iter()
            .map(|(index, labels, _)| {
                Self::value_of(&self.metrics[*index], labels.as_ref(), &result.metrics)
            })
            .collect()
    }

    /// The metrics over these counted runs; `inside` holds the units inside at the end
    /// of each. The KPIs are over `[from, end]`, after a warm-up of `from`, and M7's
    /// counters over the whole run (ADR-0026 §4).
    pub(crate) fn metrics(
        &self,
        runs: &[&ResultDocument],
        inside: &[f64],
        sequential: bool,
        window: (SimDuration, SimDuration),
    ) -> Result<Vec<Metric>, StatsError> {
        let runs: Vec<&[Metric]> = runs.iter().map(|run| run.metrics.as_slice()).collect();
        self.metrics_over(&runs, inside, sequential, window, true)
    }

    /// The same shift of every counted run (ADR-0037 §8): each row across them, its
    /// interval from them alone, with no target, which is the run's. Its counters and
    /// KPIs are over the shift's window, `(from, end)`.
    pub(crate) fn shift_metrics(
        &self,
        runs: &[&[Metric]],
        inside: &[f64],
        sequential: bool,
        window: (SimDuration, SimDuration),
    ) -> Result<Vec<Metric>, StatsError> {
        let mut metrics = self.metrics_over(runs, inside, sequential, window, false)?;
        for metric in &mut metrics {
            if let Over::Window { from, .. } = &mut metric.over {
                *from = window.0;
            }
        }
        Ok(metrics)
    }

    fn metrics_over(
        &self,
        runs: &[&[Metric]],
        inside: &[f64],
        sequential: bool,
        (from, end): (SimDuration, SimDuration),
        with_targets: bool,
    ) -> Result<Vec<Metric>, StatsError> {
        let mut out = Vec::new();
        for metric in &self.metrics {
            let seen: Vec<&Metric> = runs
                .iter()
                .filter_map(|run| run.iter().find(|m| m.name == metric.name))
                .collect();
            if !metric.required && seen.is_empty() {
                continue;
            }
            let (labels, by_label) = rows_by_label(metric, &seen, runs);
            let mut values = Vec::new();
            for label in labels {
                let column: Vec<Option<f64>> = by_label
                    .iter()
                    .map(|run| metric.value(run.get(&label.as_ref()).copied()))
                    .collect();
                let mut plan = if sequential {
                    AccuracyPlan::sequential()
                } else {
                    AccuracyPlan::fixed()
                };
                if let (Some(spec), Some(target)) = (&metric.spec, self.targets.get(&metric.name))
                    && with_targets
                    && spec.is_target_row(label.as_ref())
                {
                    plan = plan.with_target(*target);
                }
                let Some(row) = Accuracy::from_replications(&column, &plan)? else {
                    continue;
                };
                let (mut mean, mut accuracy) = (row.value, row.accuracy);
                if let Some((share, stated)) =
                    share_of_runs(metric, label.as_ref(), &column, sequential)?
                {
                    (mean, accuracy) = (share, vec![stated]);
                }
                if let Some(inside) = censored_mean(metric, inside) {
                    accuracy.insert(1, Accuracy::censored(inside));
                }
                if let Some(spec) = &metric.spec
                    && metrics::is_of_orders(spec.kpi)
                {
                    let rows = by_label.iter().filter_map(|run| run.get(&label.as_ref()));
                    accuracy.extend(
                        unfinished_mean(rows.copied())
                            .map(|units| Accuracy::unfinished(units, spec.kpi)),
                    );
                } else if let Some(spec) = &metric.spec {
                    let unjudged = unjudged_mean(&metric.name, label.as_ref(), runs);
                    accuracy.extend(spec.oee_entries(label.as_ref(), unjudged));
                }
                // The column itself, and what each entry is: one run's value, then the
                // value's own statements after its first (ADR-0033 §4).
                let per_replication = PerReplication {
                    values: column.iter().map(|v| v.map(Scalar::measured)).collect(),
                    accuracy: std::iter::once(PerReplication::single())
                        .chain(accuracy.iter().skip(1).cloned())
                        .collect(),
                };
                values.push(MetricValue {
                    value: Scalar::measured(mean),
                    labels: label,
                    accuracy,
                    per_replication: Some(per_replication),
                });
            }
            if values.is_empty() {
                continue;
            }
            out.push(Metric {
                name: metric.name.clone(),
                unit: metric.unit.to_owned(),
                over: if metric.at_end {
                    Over::At { at: end }
                } else {
                    Over::Window {
                        from: if metric.spec.is_some() {
                            from
                        } else {
                            SimDuration::ZERO
                        },
                        to: end,
                    }
                },
                observables: metric
                    .spec
                    .as_ref()
                    .map(|spec| spec.observables.clone())
                    .unwrap_or_default(),
                values,
            });
        }
        Ok(out)
    }
}

/// The labels of the rows of `metric` over the runs, those every run has first, and each
/// run's rows by their labels: a list of orders has a row per order, too many to search
/// one by one.
fn rows_by_label<'a>(
    metric: &PlanMetric,
    seen: &[&'a Metric],
    runs: &[&'a [Metric]],
) -> (Vec<Option<Labels>>, Vec<RowsByLabel<'a>>) {
    let fixed: BTreeSet<&Option<Labels>> = metric.fixed.iter().collect();
    let extra: BTreeSet<&Option<Labels>> = seen
        .iter()
        .flat_map(|m| m.values.iter().map(|v| &v.labels))
        .filter(|l| !fixed.contains(l))
        .collect();
    let labels = metric.fixed.iter().chain(extra).cloned().collect();
    let by_label = runs
        .iter()
        .map(|run| {
            run.iter()
                .find(|m| m.name == metric.name)
                .into_iter()
                .flat_map(|m| m.values.iter().rev())
                .map(|v| (v.labels.as_ref(), v))
                .collect()
        })
        .collect();
    (labels, by_label)
}

/// The share of runs in which one order was on time, and what can be said of it: a yes or
/// no per run, so its interval is a share's (ADR-0056 §5). `None` for any other row, and for one
/// run, which has no share.
fn share_of_runs(
    metric: &PlanMetric,
    labels: Option<&Labels>,
    column: &[Option<f64>],
    sequential: bool,
) -> Result<Option<(f64, Accuracy)>, StatsError> {
    let of_an_order = metric
        .spec
        .as_ref()
        .is_some_and(|spec| matches!(spec.kpi, Kpi::GroupsOnTime | Kpi::GroupsOnTimeInFull))
        && labels.is_some();
    let defined: Vec<f64> = column.iter().flatten().copied().collect();
    if !of_an_order || defined.len() < 2 {
        return Ok(None);
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let on_time = count(defined.iter().filter(|value| **value > 0.5).count());
    let of = count(defined.len());
    let stated = Accuracy::binomial(on_time, of, sequential)?;
    Ok(Some((f64::from(on_time) / f64::from(of), stated)))
}

/// The mean, over the runs that have a row, of the units each says are left of orders
/// not complete, 0 for a run without; `None` if no run says so.
fn unfinished_mean<'a>(rows: impl Iterator<Item = &'a MetricValue>) -> Option<f64> {
    let units: Vec<Option<f64>> = rows.map(censored_units).collect();
    let sum: f64 = units.iter().flatten().sum();
    #[allow(clippy::cast_precision_loss)] // At most 100,000 runs.
    let n = units.len() as f64;
    units.iter().any(Option::is_some).then(|| sum / n)
}

/// The mean of the units inside at the end over the runs, for a lead time row, if any
/// run had some (ADR-0025 §3).
fn censored_mean(metric: &PlanMetric, inside: &[f64]) -> Option<f64> {
    metric
        .spec
        .as_ref()
        .filter(|spec| spec.kpi == Kpi::Transit)?;
    let sum: f64 = inside.iter().sum();
    #[allow(clippy::cast_precision_loss)] // At most 100,000 runs.
    let n = inside.len() as f64;
    (sum > 0.0).then(|| sum / n)
}

/// The mean over the runs that define an OEE row of the units each run's `censored`
/// entry on it states, 0 for a run without one; `None` if it is 0 (ADR-0039 §6).
fn unjudged_mean(name: &str, labels: Option<&Labels>, runs: &[&[Metric]]) -> Option<Accuracy> {
    let units: Vec<f64> = runs
        .iter()
        .filter_map(|run| {
            run.iter()
                .find(|m| m.name == name)
                .and_then(|m| m.values.iter().find(|v| v.labels.as_ref() == labels))
                .map(censored_entry)
        })
        .collect();
    let sum: f64 = units.iter().sum();
    #[allow(clippy::cast_precision_loss)] // At most 100,000 runs.
    let n = units.len() as f64;
    (sum > 0.0).then(|| Accuracy::unjudged(sum / n, None))
}

/// What a run's `censored` entry states on a lead time row: its units inside at the
/// end, or 0 without one.
fn censored_entry(value: &MetricValue) -> f64 {
    censored_units(value).unwrap_or(0.0)
}

/// The units a `censored` entry states, if there is one.
fn censored_units(value: &MetricValue) -> Option<f64> {
    value.accuracy.iter().find_map(|a| match &a.kind {
        AccuracyKind::Censored { units_inside, .. } => Some(*units_inside),
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Binomial { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    })
}

/// The units inside at the end of each counted run, for the `censored` entry of the
/// lead time rows (ADR-0025 §3). Each run's result states them on every lead time row
/// it has, the same number on each. A run with none delivered nothing at any Sink, and
/// its result does not state them: they are 0 if nothing was alive at its end, and
/// otherwise come from its stored trace, the fold its result caches, fresh or reused
/// alike. `items_alive` would count a part held at a Source, which is no unit inside.
fn units_inside<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    store: &Store,
    plan: &RowPlan,
    counted: &[One],
) -> Result<Vec<f64>, Failure> {
    let transit = plan.transit();
    if transit.is_empty() {
        return Ok(vec![0.0; counted.len()]);
    }
    let places = Places::of(registry, model.document());
    counted
        .iter()
        .map(|one| {
            let result = &one.result;
            if let Some(inside) = stated_units_inside(&transit, result) {
                return Ok(inside);
            }
            let Some(id) = result.runs.first().and_then(|run| run.run_id.as_ref()) else {
                return Err(internal_line("a counted run has no run id"));
            };
            let fold =
                crate::fold_trace::<D>(&store.run_file(id, TRACE_FILE), &places, Window::WHOLE)?;
            #[allow(clippy::cast_precision_loss)] // A count of units in a line.
            Ok(fold.wip_end() as f64)
        })
        .collect()
}

/// With `--no-traces`, how many of the counted runs this call computed kept their
/// trace anyway, since their result cannot state the units inside (ADR-0033 §7).
fn traces_kept_anyway<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    request: &RunRequest<'_>,
    counted: &[One],
) -> u32 {
    if !request.no_traces {
        return 0;
    }
    let kept = counted
        .iter()
        .filter(|one| !one.reused && units_inside_unstated(registry, document, &one.result))
        .count();
    u32::try_from(kept).unwrap_or(u32::MAX)
}

/// The units inside at the end of the run of `result`, if its result states them:
/// on a lead time row, or as 0 when nothing was alive (ADR-0025 §3). `None` is the
/// one case [`units_inside`] reads from the trace.
fn stated_units_inside(transit: &[&str], result: &ResultDocument) -> Option<f64> {
    let row = result
        .metrics
        .iter()
        .filter(|metric| transit.contains(&metric.name.as_str()))
        .find_map(|metric| metric.values.first());
    if let Some(value) = row {
        return Some(censored_entry(value));
    }
    let alive = result
        .metrics
        .iter()
        .find(|metric| metric.name == "items_alive")
        .and_then(|metric| metric.values.first())
        .and_then(|value| value.value.as_f64());
    (alive == Some(0.0)).then_some(0.0)
}

/// Whether an experiment over `document` would read the units inside at the end of
/// the run of `result` from its trace: the model has a lead time KPI, the run
/// delivered nothing, and items were alive at its end. Such a run keeps its trace
/// under `--no-traces` (ADR-0033 §7).
pub(crate) fn units_inside_unstated<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    result: &ResultDocument,
) -> bool {
    let plan = RowPlan::of(registry, document);
    let transit = plan.transit();
    !transit.is_empty() && stated_units_inside(&transit, result).is_none()
}

fn internal(error: &StatsError) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.stats", error.to_string()),
    )
}

/// The words of a stop, and what follows from it.
const fn ending(stop: Stop) -> (Ended, &'static str) {
    match stop {
        Stop::SeedsFinished => (Ended::Complete, "seeds_finished"),
        Stop::PrecisionReached => (Ended::Complete, "precision_reached"),
        Stop::BudgetExhausted | Stop::Clock => (Ended::BudgetExhausted, "budget_exhausted"),
        Stop::EventLimit(_) | Stop::Failed(_) => (Ended::EventLimit, "event_limit"),
        Stop::Cancelled => (Ended::Cancelled, "cancelled"),
    }
}

/// Which budget ended an experiment.
///
/// ```
/// use taktsim_run::Spent;
///
/// let flag = |spent: Spent| match spent {
///     Spent::MaxRuns => "--max-runs",
///     Spent::MaxSeconds => "--max-seconds",
/// };
/// assert_eq!(flag(Spent::MaxSeconds), "--max-seconds");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spent {
    /// `--max-runs`: every replication it allows ran, under the targets.
    MaxRuns,
    /// `--max-seconds`: the clock ran out.
    MaxSeconds,
}

/// What an experiment did beside its document, for the `progress` line (ADR-0025 §5,
/// §8). None of it is in the document, which stays a function of the counted runs.
///
/// ```
/// use std::num::NonZeroUsize;
/// use taktsim_run::{Progress, Spent};
///
/// let progress = Progress { counted: 14, planned: 100, at_once: NonZeroUsize::new(4), spent: Some(Spent::MaxSeconds) };
/// assert!(progress.counted < progress.planned);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Replications counted.
    pub counted: u32,
    /// The most there could have been: the list's length, or `--max-runs`.
    pub planned: u32,
    /// The most replications that ran at once, never more than ran; `None` if every
    /// one came from the store. When some seeds come from the store, it can depend on
    /// the order running ones finish; it reaches no byte of a result.
    pub at_once: Option<NonZeroUsize>,
    /// Which budget ended it, if one did.
    pub spent: Option<Spent>,
}

/// What the replications of an experiment gave, in seed order.
struct Replications {
    stop: Stop,
    counted: Vec<One>,
    lowest_partial: Option<One>,
    failure: Option<Failure>,
    at_once: AtOnce,
    /// Whether these are the runs of a pilot that ended early, a list of other seeds
    /// than the experiment's (ADR-0030 §3): never stored.
    in_pilot: bool,
}

/// How many replications run at once (ADR-0025 §8).
#[derive(Debug, Clone, Copy)]
struct AtOnce {
    /// How many may run at once, once the first that ran alone gave the estimate;
    /// the next phase of an experiment starts from it.
    window: Option<NonZeroUsize>,
    /// The most that ran at once, for the progress line: fewer than the window when
    /// fewer seeds were left (issue #181, finding 30); `None` if none ran.
    most: Option<NonZeroUsize>,
}

/// How often the coordinator looks at the signal flag and the clock.
const POLL: Duration = Duration::from_millis(100);

/// A seed that finished before the ones below it, waiting to be committed.
#[derive(Debug)]
enum Waiting {
    /// It was in the store.
    Stored(Box<One>),
    /// It ran, and waits in `tmp/`.
    Fresh(Box<Ready>),
}

/// What reached the coordinator for one seed.
#[derive(Debug)]
enum Arrived {
    /// It was in the store, and takes no thread.
    Stored(Box<One>),
    /// A worker ran it.
    Worked(Worked),
}

/// The one thread that commits in seed order (ADR-0025 §8). Workers run into `tmp/`;
/// this feeds the sequencer, renames what it commits into the store, and cuts what it
/// no longer needs.
struct Coordinator<'r> {
    sequencer: Sequencer,
    plan: &'r RowPlan,
    /// What a committed run is checked against (ADR-0024 §6, §8).
    model: &'r Model,
    store: &'r Store,
    /// One cancel flag per replication.
    flags: &'r [AtomicBool],
    /// Nothing at or above this index is started, and what runs there is cut.
    limit: u32,
    waiting: BTreeMap<u32, Waiting>,
    counted: Vec<One>,
    lowest_partial: Option<One>,
    failures: BTreeMap<u32, Failure>,
    /// The KPIs of a run after the experiment's warm-up, when it is not the run's own.
    rewindow: Option<&'r Rewindow<'r>>,
    /// Those KPIs, by index, until the run is committed.
    windowed: BTreeMap<u32, Vec<Metric>>,
}

/// The metrics of a run, given its result and its trace, with the KPIs after an
/// experiment's warm-up; `None` if the result's own warm-up is that one.
pub(crate) type Rewindow<'a> =
    dyn Fn(&ResultDocument, &Path) -> Result<Option<Vec<Metric>>, Failure> + 'a;

fn internal_line(message: &str) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.experiment", message.to_owned()),
    )
}

impl Coordinator<'_> {
    /// Cuts every replication from `from` on, and drops what waits there.
    fn cut(&mut self, from: u32) {
        self.limit = self.limit.min(from);
        for flag in self.flags.iter().skip(from as usize) {
            flag.store(true, Ordering::Relaxed);
        }
        self.waiting.retain(|index, _| *index < from);
        self.windowed.retain(|index, _| *index < from);
    }

    /// A run's values on the target rows, after the experiment's warm-up: from its own
    /// result, or from its trace at `trace` (its stored one if `None`) folded again.
    fn values(
        &mut self,
        index: u32,
        result: &ResultDocument,
        trace: Option<PathBuf>,
    ) -> Result<Vec<Option<f64>>, Failure> {
        let Some(rewindow) = self.rewindow else {
            return Ok(self.plan.target_values(result));
        };
        let path = if let Some(path) = trace {
            path
        } else {
            let id = result
                .runs
                .first()
                .and_then(|run| run.run_id.as_ref())
                .ok_or_else(|| internal_line("a stored run has no run id"))?;
            self.store.run_file(id, TRACE_FILE)
        };
        let Some(metrics) = rewindow(result, &path)? else {
            return Ok(self.plan.target_values(result));
        };
        let windowed = ResultDocument {
            metrics,
            ..result.clone()
        };
        let values = self.plan.target_values(&windowed);
        self.windowed.insert(index, windowed.metrics);
        Ok(values)
    }

    /// The seed at `index` finished: feed the sequencer, commit what it commits in
    /// order, and cut what it no longer needs.
    fn finished(&mut self, index: u32, arrived: Result<Arrived, Failure>) -> Result<(), Failure> {
        let outcome = match arrived {
            Ok(Arrived::Stored(one)) => {
                let values = self.values(index, &one.result, None)?;
                self.waiting.insert(index, Waiting::Stored(one));
                Outcome::Values(values)
            }
            Ok(Arrived::Worked(Worked::Ready(ready))) => {
                let trace = ready.temp.file(TRACE_FILE);
                let values = self.values(index, &ready.result, Some(trace))?;
                self.waiting.insert(index, Waiting::Fresh(ready));
                Outcome::Values(values)
            }
            Ok(Arrived::Worked(Worked::Partial(one))) => {
                // Only this coordinator sets a replication's flag, and only once it
                // has decided: a cut replication tells the sequencer nothing.
                let outcome = match one.partial {
                    Some(RunOutcome::Cancelled) => None,
                    Some(RunOutcome::EventLimit | RunOutcome::Horizon | RunOutcome::Idle)
                    | None => Some(Outcome::EventLimit),
                };
                if index == 0 {
                    self.lowest_partial = Some(*one);
                }
                let Some(outcome) = outcome else {
                    return Ok(());
                };
                outcome
            }
            Err(failure) => {
                self.failures.insert(index, failure);
                Outcome::Failed
            }
        };
        // Past the limit only the lowest seed still counts, while nothing is committed:
        // the sequencer decides whether it settles the stop.
        let lowest = index == 0 && self.sequencer.committed() == 0;
        if index >= self.limit && !lowest {
            self.waiting.remove(&index);
            self.windowed.remove(&index);
            return Ok(());
        }
        let step = self
            .sequencer
            .on_finished(index, outcome)
            .map_err(|e| internal(&e))?;
        for committed in step.committed {
            let mut one = match self.waiting.remove(&committed) {
                Some(Waiting::Stored(one)) => *one,
                Some(Waiting::Fresh(ready)) => {
                    let id = ready.id.clone();
                    crate::commit(self.store, self.model, *ready)?;
                    // Each counted run is read back from the store, fresh or reused,
                    // so both follow one path (ADR-0025 §5), and both are checked
                    // against the id they are filed under (ADR-0024 §8).
                    let stored = crate::read_filed(self.store, &id, self.model)?
                        .ok_or_else(|| internal_line("a committed run is not in the store"))?;
                    One {
                        result: stored.document,
                        text: stored.text,
                        reused: false,
                        partial: None,
                    }
                }
                None => return Err(internal_line("a committed seed has no result")),
            };
            if let Some(metrics) = self.windowed.remove(&committed) {
                one.result.metrics = metrics;
            }
            self.counted.push(one);
        }
        if let Some(from) = step.cancel_from {
            self.cut(from);
        }
        Ok(())
    }
}

/// What a worker tells the coordinator about its replication.
#[derive(Debug)]
enum Report {
    /// It returned.
    Done(Result<Worked, Failure>),
    /// It panicked. rayon raises the panic again when the scope ends, so it reaches
    /// ADR-0007's path once the coordinator stops waiting and cuts the others.
    Panicked,
}

/// A worker's way back to the coordinator. Dropped unsent, as a panicking worker
/// unwinds, it says `Panicked`, so the coordinator never waits for a report that will
/// not come.
struct Reporter {
    sender: Option<mpsc::Sender<(u32, Report)>>,
    index: u32,
}

impl Reporter {
    fn send(mut self, worked: Result<Worked, Failure>) {
        if let Some(sender) = self.sender.take() {
            // The coordinator holds the receiver until every worker has reported; a
            // failed send drops the run, and its temp directory.
            let _ = sender.send((self.index, Report::Done(worked)));
        }
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send((self.index, Report::Panicked));
        }
    }
}

/// Where the workers run and what they share.
struct Work<'r, D: Domain> {
    registry: &'r Registry<D>,
    model: &'r Model,
    seeds: SeedList<'r>,
    request: &'r RunRequest<'r>,
    space: &'r TraceSpace<'r>,
    store: &'r Store,
    cores: NonZeroUsize,
}

impl<'r, D: Domain> Work<'r, D> {
    /// Whether the caller's flag is set.
    fn signalled(&self) -> bool {
        self.request
            .cancel
            .is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// Runs the replication of `seed` on the pool, cut by `flag`; it reports through
    /// `reporter`, even when it panics.
    fn spawn(
        &self,
        scope: &rayon::Scope<'r>,
        reporter: Reporter,
        seed: Option<u64>,
        flag: Option<&'r AtomicBool>,
    ) {
        let Work {
            registry,
            model,
            request,
            store,
            ..
        } = *self;
        scope.spawn(move |_| {
            let reporter = reporter;
            let worked = crate::work_one(registry, model, seed, request, flag, store);
            reporter.send(worked);
        });
    }

    /// Starts replications while the window allows, waits for one, polls the signal
    /// and the clock, until the sequencer has decided and nothing runs. At most
    /// `at_once` seeds run past the decision point, so waste is bounded. `later` runs
    /// follow in the experiment's next phase.
    fn drive(
        &self,
        scope: &rayon::Scope<'r>,
        coordinator: &mut Coordinator<'r>,
        deadline: Option<Instant>,
        (at_once, later): (Option<NonZeroUsize>, u32),
    ) -> Result<AtOnce, Failure> {
        let (sender, receiver) = mpsc::channel::<(u32, Report)>();
        // Unknown until the first replication that runs has gone alone (ADR-0010),
        // unless an earlier phase of the experiment ran one.
        let mut at_once = at_once;
        let mut next = 0_u32;
        let mut running = 0_usize;
        let mut most = 0_usize;
        // Once seen, the caller's flag stays seen, even if the caller clears it.
        let mut cancelled = false;
        loop {
            while coordinator.sequencer.stop().is_none() && next < coordinator.limit {
                cancelled |= self.signalled();
                if cancelled && next > 0 {
                    // Nothing more starts. What runs reports, cut, before the poll
                    // below decides; with nothing running it decides now.
                    if running == 0 {
                        coordinator.sequencer.on_cancel();
                    }
                    break;
                }
                let window = at_once.map_or(1, NonZeroUsize::get);
                let ahead = (next - coordinator.sequencer.committed()) as usize;
                if ahead >= window || running >= window {
                    break;
                }
                let index = next;
                next += 1;
                let seed = Some(self.seeds.seed(index));
                match crate::stored::<D>(self.model, seed, self.request, self.store) {
                    Ok(Some(one)) => {
                        coordinator.finished(index, Ok(Arrived::Stored(Box::new(one))))?;
                    }
                    Ok(None) => {
                        running += 1;
                        most = most.max(running);
                        let reporter = Reporter {
                            sender: Some(sender.clone()),
                            index,
                        };
                        let flag = coordinator.flags.get(index as usize);
                        if cancelled {
                            // Signalled before anything ran: the lowest seed starts cut,
                            // so its partial document is what is left (ADR-0025 §5),
                            // as one run's is.
                            if let Some(flag) = flag {
                                flag.store(true, Ordering::Relaxed);
                            }
                        }
                        self.spawn(scope, reporter, seed, flag);
                    }
                    Err(failure) => coordinator.finished(index, Err(failure))?,
                }
            }
            if running == 0 {
                if coordinator.sequencer.stop().is_some() {
                    return Ok(AtOnce {
                        window: at_once,
                        most: NonZeroUsize::new(most),
                    });
                }
                return Err(internal_line(
                    "an experiment waits for a replication that does not run",
                ));
            }
            match receiver.recv_timeout(POLL) {
                Ok((index, Report::Panicked)) => {
                    // The caller cuts every other replication, and the scope then
                    // raises the panic.
                    return Err(internal_line(&format!(
                        "the replication at index {index} panicked"
                    )));
                }
                Ok((index, Report::Done(worked))) => {
                    running -= 1;
                    if let (None, Ok(Worked::Ready(ready))) = (at_once, &worked) {
                        let by_memory = memory::parallel(
                            self.cores,
                            self.request.threads,
                            self.request.max_memory_mib,
                            ready.memory,
                        );
                        let trace = ready.trace_bytes();
                        at_once = Some(if self.request.no_traces {
                            by_memory.min(self.space.at_once(trace))
                        } else {
                            // This run, those after it, and the next phase's.
                            let runs = u64::from(self.seeds.len() - index) + u64::from(later);
                            self.space.before_the_others(trace, runs);
                            by_memory
                        });
                    }
                    coordinator.finished(index, worked.map(Arrived::Worked))?;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(internal_line("the replications stopped reporting"));
                }
            }
            if coordinator.sequencer.stop().is_none() {
                cancelled |= self.signalled();
                if cancelled {
                    coordinator.sequencer.on_cancel();
                } else if deadline.is_some_and(|d| Instant::now() >= d) {
                    coordinator.sequencer.on_deadline();
                }
            }
            if coordinator.sequencer.stop().is_some() {
                let committed = coordinator.sequencer.committed();
                coordinator.cut(committed);
            }
        }
    }
}

/// What one phase of an experiment starts from (ADR-0026 §3, ADR-0030): the clock's
/// deadline for the whole experiment, how many ran at once before (in its pilot), and
/// how a run's KPIs move to the experiment's warm-up.
#[derive(Clone, Copy)]
struct Phase<'r> {
    deadline: Option<Instant>,
    at_once: Option<NonZeroUsize>,
    /// The most runs of the phase after it.
    later: u32,
    rewindow: Option<&'r Rewindow<'r>>,
}

impl Phase<'_> {
    /// The whole experiment in one phase.
    const fn only(deadline: Option<Instant>) -> Self {
        Self {
            deadline,
            at_once: None,
            later: 0,
            rewindow: None,
        }
    }
}

/// Runs the replications on a pool of an explicit size, committing in seed order until
/// the sequencer stops (ADR-0025 §8).
fn replicate<'r, D: Domain>(
    (registry, model, store): (&Registry<D>, &'r Model, &'r Store),
    seeds: SeedList<'_>,
    Asked { request, space }: Asked<'_>,
    plan: &'r RowPlan,
    phase: Phase<'r>,
) -> Result<Replications, Failure> {
    let n0 = ReplicationPlan::DEFAULT_MIN_REPLICATIONS;
    let sequencer = Sequencer::new(&plan.targets(), seeds.len(), seeds.sequential(), n0)
        .map_err(|e| internal(&e))?;
    // Only speed depends on the cores: no thread count reaches a byte.
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(memory::pool_size(cores, request.threads).get())
        .thread_name(|i| format!("taktsim-replication-{i}"))
        .build()
        .map_err(|e| {
            Failure::one(
                FailureClass::RunFailed,
                Diagnostic::error(
                    "run.thread_pool",
                    format!("the replication threads cannot start: {e}"),
                ),
            )
        })?;
    let flags: Vec<AtomicBool> = (0..seeds.len()).map(|_| AtomicBool::new(false)).collect();
    let mut coordinator = Coordinator {
        sequencer,
        plan,
        model,
        store,
        flags: &flags,
        limit: seeds.len(),
        waiting: BTreeMap::new(),
        counted: Vec::new(),
        lowest_partial: None,
        failures: BTreeMap::new(),
        rewindow: phase.rewindow,
        windowed: BTreeMap::new(),
    };
    let work = Work {
        registry,
        model,
        seeds,
        request,
        space,
        store,
        cores,
    };
    let driven = pool.in_place_scope(|scope| {
        let driven = work.drive(
            scope,
            &mut coordinator,
            phase.deadline,
            (phase.at_once, phase.later),
        );
        if driven.is_err() {
            // Nothing more is needed: cut every worker, so the scope ends soon.
            coordinator.cut(0);
        }
        driven
    });
    let at_once = driven?;
    let Coordinator {
        sequencer,
        counted,
        lowest_partial,
        mut failures,
        ..
    } = coordinator;
    // A runtime invariant (spec §7 Layer 3): the incremental decision is the decision
    // over the matrix.
    let mut check = sequencer.clone();
    check
        .rebuild(sequencer.matrix())
        .map_err(|e| internal(&e))?;
    if check.controls != sequencer.controls {
        return Err(Failure::one(
            FailureClass::Internal,
            Diagnostic::error(
                "internal.sequencer",
                "the replication controls differ from a replay of the value matrix",
            ),
        ));
    }
    let Some(stop) = sequencer.stop() else {
        return Err(internal_line("an experiment ended without a decision"));
    };
    if counted.len() != sequencer.committed() as usize {
        return Err(internal_line(
            "the counted runs differ from the committed seeds",
        ));
    }
    let failure = match stop {
        Stop::Failed(index) => failures.remove(&index),
        Stop::SeedsFinished
        | Stop::PrecisionReached
        | Stop::BudgetExhausted
        | Stop::Clock
        | Stop::EventLimit(_)
        | Stop::Cancelled => None,
    };
    Ok(Replications {
        stop,
        counted,
        lowest_partial,
        failure,
        at_once,
        in_pilot: false,
    })
}

/// A state of an experiment that the code above rules out.
fn ruled_out(what: &str) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.experiment", what),
    )
}

/// Which part of the budget ended the experiment, if any did.
const fn spent(stop: Stop) -> Option<Spent> {
    match stop {
        Stop::BudgetExhausted => Some(Spent::MaxRuns),
        Stop::Clock => Some(Spent::MaxSeconds),
        Stop::SeedsFinished
        | Stop::PrecisionReached
        | Stop::EventLimit(_)
        | Stop::Failed(_)
        | Stop::Cancelled => None,
    }
}

/// Runs an experiment over `seeds`, in seed order, and returns its document
/// (ADR-0025 §5). Each counted run is stored, and so is the document when the model and
/// the run set determine it (§10).
pub(crate) fn run_experiment<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    seeds: SeedList<'_>,
    asked: Asked<'_>,
    store: &Store,
) -> Result<RunResponse, Failure> {
    let request = asked.request;
    let document = model.document();
    let plan = RowPlan::of(registry, document);
    let deadline = request
        .budget
        .max_seconds
        .and_then(|s| Instant::now().checked_add(Duration::from_secs(s.get())));
    let (
        Replications {
            stop,
            counted,
            lowest_partial,
            failure,
            at_once,
            in_pilot,
        },
        warm_up,
    ) = steady_state(registry, model, seeds, asked, store, &plan, deadline)?;
    // A pilot cut early is a list of its own seeds, whatever the experiment asked.
    let sequential = seeds.sequential() && !in_pilot;
    if let Stop::Failed(_) = stop {
        let unsaid = || ruled_out("a replication failed without a reason");
        return Err(failure.unwrap_or_else(unsaid));
    }
    let (ended, stop_reason) = ending(stop);
    let more_seeds =
        crate::compare_advice::some_more_seeds(document, registry.draws_random(document));
    let progress = Some(Progress {
        counted: u32::try_from(counted.len()).unwrap_or(u32::MAX),
        planned: seeds.len(),
        at_once: at_once.most,
        spent: spent(stop),
    });
    if counted.is_empty() {
        // No finished replication: the lowest seed's partial document (ADR-0025 §5).
        let Some(partial) = lowest_partial else {
            return Err(ruled_out("no replication ran"));
        };
        // Its own word says how the run stopped; the top one, why the experiment did,
        // as the exit code does.
        let mut result = partial.result;
        stop_reason.clone_into(&mut result.stop_reason);
        return Ok(RunResponse {
            model_name: document.model().name().to_owned(),
            text: result.to_text(),
            result,
            reused: false,
            runs_reused: 0,
            runs_kept: 0,
            traces_missing: 0,
            warnings: Vec::new(),
            ended,
            progress,
            traces_kept_anyway: 0,
            more_seeds,
        });
    }
    let traces_kept_anyway = traces_kept_anyway(registry, document, request, &counted);
    let inside = units_inside(registry, model, store, &plan, &counted)?;
    let result = experiment_document(
        document,
        &plan,
        (&counted, &inside),
        sequential,
        (ended, stop_reason),
        warm_up,
    )?;
    // Not if another run was begun and cut short: that one was not.
    let cut_short = matches!(stop, Stop::EventLimit(_) | Stop::Clock | Stop::Cancelled);
    let reused = !cut_short && counted.iter().all(|one| one.reused);
    let runs_reused = counted.iter().filter(|one| one.reused).count();
    let determined = !in_pilot
        && match stop {
            Stop::SeedsFinished | Stop::PrecisionReached | Stop::BudgetExhausted => true,
            Stop::Clock => sequential,
            Stop::EventLimit(_) | Stop::Failed(_) | Stop::Cancelled => false,
        };
    let kept = match (result.experiment_id.clone(), determined) {
        (Some(id), true) => store.keep_experiment(&id, &result, !request.reuse, |stored| {
            crate::check_experiment_filed_under(stored, &id, &result)
        })?,
        (Some(_) | None, true | false) => StoredResult {
            text: result.to_text(),
            document: result,
        },
    };
    Ok(RunResponse {
        model_name: document.model().name().to_owned(),
        traces_missing: crate::admin::traces_missing(store, &kept.document),
        result: kept.document,
        text: kept.text,
        reused,
        runs_reused: u32::try_from(runs_reused).unwrap_or(u32::MAX),
        runs_kept: u32::try_from(counted.len()).unwrap_or(u32::MAX),
        warnings: Vec::new(),
        ended,
        progress,
        traces_kept_anyway,
        more_seeds,
    })
}

/// The replications of an experiment with the model's warm-up rule (ADR-0026 §3,
/// ADR-0030), and the warm-up its document states. A fixed warm-up is each run's own.
/// MSER-5 reads the mean WIP of the experiment's pilot: ten runs it does not count,
/// whose seeds follow from its first seed. The pilot runs first, as a list; then the
/// experiment's own seeds run, a list or a sequence, each run's KPIs moved to the
/// pilot's warm-up as it arrives, before the stop rule reads a value.
fn steady_state<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    seeds: SeedList<'_>,
    asked: Asked<'_>,
    store: &Store,
    plan: &RowPlan,
    deadline: Option<Instant>,
) -> Result<(Replications, Option<WarmUpReport>), Failure> {
    let parts = (registry, model, store);
    let interval = match Rule::of(model.document()) {
        None => {
            let replications = replicate(parts, seeds, asked, plan, Phase::only(deadline))?;
            return Ok((replications, None));
        }
        Some(Rule::Fixed(_)) => {
            let replications = replicate(parts, seeds, asked, plan, Phase::only(deadline))?;
            // Equal windows, so every run states the same warm-up as the first.
            let warm_up = replications
                .counted
                .first()
                .and_then(|one| one.result.warm_up.clone());
            return Ok((replications, warm_up));
        }
        Some(Rule::Mser5 { interval }) => interval,
    };
    let pilot_seeds = match seeds {
        SeedList::List(list) => {
            let first = list.first().copied().unwrap_or(0);
            warm_up::pilot_seeds(first, |seed| list.binary_search(&seed).is_ok())
        }
        SeedList::Sequence { first, count } => warm_up::pilot_seeds(first, |seed| {
            seed >= first && seed - first < u64::from(count)
        }),
    };
    let pilot = replicate(
        parts,
        SeedList::List(&pilot_seeds),
        asked,
        plan,
        Phase {
            later: seeds.len(),
            ..Phase::only(deadline)
        },
    )?;
    if pilot.stop != Stop::SeedsFinished {
        // The experiment ended inside its pilot (the clock, a signal, an event limit, a
        // failure): what the pilot finished is all there is, an incomplete document
        // over those runs with the warm-up they show, never stored (ADR-0030).
        let pilot = Replications {
            in_pilot: true,
            ..pilot
        };
        return detected(registry, model, store, pilot, interval);
    }
    let Some(mut warm_up) = pilot_warm_up(registry, model, store, &pilot.counted, interval)? else {
        return Err(internal_line("a finished pilot found no warm-up"));
    };
    if let Some(mser5) = warm_up.mser5.as_mut() {
        mser5.pilot_seeds = Some(pilot_seeds);
    }
    let start = SimTime::from_nanos(warm_up.length.as_nanos());
    let length = warm_up.length;
    let document = model.document();
    let rewindow =
        |result: &ResultDocument, trace: &Path| -> Result<Option<Vec<Metric>>, Failure> {
            if result.warm_up.as_ref().map(|w| w.length) == Some(length) {
                return Ok(None);
            }
            let seed = result.runs.first().and_then(|run| run.seed);
            crate::metrics_from(registry, document, trace, seed, start).map(Some)
        };
    let phase = Phase {
        deadline,
        at_once: pilot.at_once.window,
        later: 0,
        rewindow: Some(&rewindow),
    };
    let replications = replicate(parts, seeds, asked, plan, phase)?;
    // The pilot's replications ran too: the most at once is over both phases.
    let replications = Replications {
        at_once: AtOnce {
            most: replications.at_once.most.max(pilot.at_once.most),
            ..replications.at_once
        },
        ..replications
    };
    Ok((replications, Some(warm_up)))
}

/// The stored trace of a counted run.
fn trace_of(store: &Store, one: &One) -> Result<PathBuf, Failure> {
    let id = one
        .result
        .runs
        .first()
        .and_then(|run| run.run_id.as_ref())
        .ok_or_else(|| internal_line("a counted run has no run id"))?;
    Ok(store.run_file(id, TRACE_FILE))
}

/// MSER-5 on the mean WIP of the first ten of `runs` in seed order (all, if fewer);
/// `None` if there is none.
fn pilot_warm_up<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    store: &Store,
    runs: &[One],
    interval: SimDuration,
) -> Result<Option<WarmUpReport>, Failure> {
    let Some(end) = runs
        .first()
        .and_then(|one| one.result.runs.first())
        .map(|run| SimTime::from_nanos(run.end_time.as_nanos()))
    else {
        return Ok(None);
    };
    let places = Places::of(registry, model.document());
    let sampled = Window {
        start: SimTime::START,
        sample: Some(interval),
    };
    let series = runs
        .iter()
        .take(PILOT as usize)
        .map(|one| {
            let fold = crate::fold_trace::<D>(&trace_of(store, one)?, &places, sampled)?;
            Ok(fold.wip_means().unwrap_or_default())
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    warm_up::detect(&series, interval, end).map(Some)
}

/// For a pilot that ended early: MSER-5 on the mean WIP of the runs it counted (ADR-0026
/// §3, P3), and each of them moved to the warm-up found.
fn detected<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    store: &Store,
    mut replications: Replications,
    interval: SimDuration,
) -> Result<(Replications, Option<WarmUpReport>), Failure> {
    let Some(warm_up) = pilot_warm_up(registry, model, store, &replications.counted, interval)?
    else {
        return Ok((replications, None));
    };
    let document = model.document();
    let start = SimTime::from_nanos(warm_up.length.as_nanos());
    for one in &mut replications.counted {
        if one.result.warm_up.as_ref().map(|w| w.length) != Some(warm_up.length) {
            let seed = one.result.runs.first().and_then(|run| run.seed);
            one.result.metrics =
                crate::metrics_from(registry, document, &trace_of(store, one)?, seed, start)?;
        }
    }
    Ok((replications, Some(warm_up)))
}

/// The document of the counted runs.
fn experiment_document(
    document: &Document,
    plan: &RowPlan,
    (counted, inside): (&[One], &[f64]),
    sequential: bool,
    (ended, stop_reason): (Ended, &str),
    warm_up: Option<WarmUpReport>,
) -> Result<ResultDocument, Failure> {
    let end = counted[0].result.runs[0].end_time;
    if let Some(other) = counted
        .iter()
        .find(|one| one.result.runs[0].end_time != end)
    {
        return Err(Failure::one(
            FailureClass::RunFailed,
            Diagnostic::error(
                "run.windows_differ",
                format!(
                    "replications ended at {end} and at {}; an experiment averages over one window",
                    other.result.runs[0].end_time
                ),
            ),
        ));
    }
    let documents: Vec<&ResultDocument> = counted.iter().map(|one| &one.result).collect();
    let from = warm_up.as_ref().map_or(SimDuration::ZERO, |w| w.length);
    let metrics = plan
        .metrics(&documents, inside, sequential, (from, end))
        .map_err(|e| internal(&e))?;
    let runs: Vec<_> = counted
        .iter()
        .map(|one| one.result.runs[0].clone())
        .collect();
    let ids: Option<Vec<_>> = runs.iter().map(|run| run.run_id.clone()).collect();
    let experiment_id = ids.map(ExperimentId::over).transpose().map_err(|e| {
        Failure::one(
            FailureClass::Internal,
            Diagnostic::error("internal.experiment_id", e.to_string()),
        )
    })?;
    let shifts = experiment_shifts(document, plan, &documents, sequential)?;
    let first = &counted[0].result.provenance;
    Ok(ResultDocument {
        complete: ended == Ended::Complete,
        experiment_id,
        stop_reason: stop_reason.to_owned(),
        provenance: Provenance {
            seeds: runs.iter().filter_map(|run| run.seed).collect(),
            platform: crate::platform(),
            ..first.clone()
        },
        unreported: crate::unreported(document, &metrics),
        metrics,
        runs,
        warm_up,
        shifts,
    })
}

/// Each shift across the counted runs (ADR-0037 §8). Every run lists the same
/// shifts, since they share their calendar, KPI window and end; the first run's
/// list names them.
fn experiment_shifts(
    document: &Document,
    plan: &RowPlan,
    documents: &[&ResultDocument],
    sequential: bool,
) -> Result<Option<Vec<ShiftEntry>>, Failure> {
    let Some(listed) = documents.first().and_then(|first| first.shifts.as_ref()) else {
        return Ok(None);
    };
    let transit = plan.transit();
    let mut shifts = Vec::with_capacity(listed.len());
    for (position, shift) in listed.iter().enumerate() {
        let each: Vec<&ShiftEntry> = documents
            .iter()
            .filter_map(|result| result.shifts.as_ref()?.get(position))
            .collect();
        if each.len() != documents.len()
            || each
                .iter()
                .any(|other| (&other.calendar, other.number) != (&shift.calendar, shift.number))
        {
            return Err(internal_line("replications list different shifts"));
        }
        let runs: Vec<&[Metric]> = each.iter().map(|one| one.metrics.as_slice()).collect();
        let inside: Vec<f64> = runs
            .iter()
            .map(|metrics| {
                metrics
                    .iter()
                    .filter(|metric| transit.contains(&metric.name.as_str()))
                    .find_map(|metric| metric.values.first())
                    .map_or(0.0, censored_entry)
            })
            .collect();
        let Over::Window { from, to } = shift.over else {
            return Err(internal_line("a shift is over a window"));
        };
        let metrics = plan
            .shift_metrics(&runs, &inside, sequential, (from, to))
            .map_err(|e| internal(&e))?;
        shifts.push(ShiftEntry {
            unreported: crate::metrics::unreported(document, &metrics),
            metrics,
            ..shift.clone()
        });
    }
    Ok(Some(shifts))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn target(text: &str) -> Ratio {
        text.parse().unwrap()
    }

    /// Feeds outcomes in seed order.
    fn in_order(sequencer: &mut Sequencer, outcomes: &[Outcome]) {
        for (index, outcome) in outcomes.iter().enumerate() {
            if sequencer.stop().is_some() {
                break;
            }
            sequencer
                .on_finished(u32::try_from(index).unwrap(), outcome.clone())
                .unwrap();
        }
    }

    fn outcome() -> impl Strategy<Value = Outcome> {
        prop_oneof![
            18 => prop::collection::vec(prop::option::weighted(0.97, 90.0_f64..110.0), 2)
                .prop_map(Outcome::Values),
            1 => Just(Outcome::EventLimit),
            1 => Just(Outcome::Failed),
        ]
    }

    proptest! {
        /// Whatever order replications finish in, one decision and one committed set.
        #[test]
        fn sequencer_any_finishing_order(
            outcomes in prop::collection::vec(outcome(), 2..40),
            sequential in any::<bool>(),
            keys in prop::collection::vec(any::<u32>(), 40),
        ) {
            let total = u32::try_from(outcomes.len()).unwrap();
            let targets = [target("3%"), target("5%")];
            let make = || Sequencer::new(&targets, total, sequential, 2).unwrap();
            let mut reference = make();
            in_order(&mut reference, &outcomes);
            prop_assert!(reference.stop().is_some());

            let mut order: Vec<u32> = (0..total).collect();
            order.sort_by_key(|i| keys[*i as usize]);
            let mut shuffled = make();
            let mut cancelled_from = u32::MAX;
            for index in order {
                // A cut replication never reports.
                if index >= cancelled_from {
                    continue;
                }
                let step = shuffled.on_finished(index, outcomes[index as usize].clone()).unwrap();
                if let Some(from) = step.cancel_from {
                    cancelled_from = cancelled_from.min(from);
                }
            }
            prop_assert_eq!(shuffled.stop(), reference.stop());
            prop_assert_eq!(shuffled.matrix(), reference.matrix());
        }

        /// The controls are an incremental form of a function of the matrix.
        #[test]
        fn rebuild_equals_incremental(
            rows in prop::collection::vec(
                prop::collection::vec(prop::option::weighted(0.95, -50.0_f64..50.0), 3), 0..30),
        ) {
            let targets = [target("2%"), target("10%"), target("50%")];
            let mut incremental = Sequencer::new(&targets, 30, true, 2).unwrap();
            let outcomes: Vec<Outcome> = rows.iter().cloned().map(Outcome::Values).collect();
            in_order(&mut incremental, &outcomes);
            let mut rebuilt = Sequencer::new(&targets, 30, true, 2).unwrap();
            rebuilt.rebuild(incremental.matrix()).unwrap();
            prop_assert_eq!(&rebuilt.controls, &incremental.controls);
            prop_assert_eq!(rebuilt.stop(), incremental.stop());
        }
    }

    #[test]
    fn a_list_finishes_with_its_seeds() {
        let mut sequencer = Sequencer::new(&[], 3, false, 10).unwrap();
        for index in 0..3 {
            assert_eq!(sequencer.stop(), None);
            let step = sequencer
                .on_finished(index, Outcome::Values(vec![]))
                .unwrap();
            assert_eq!(step.committed, [index]);
        }
        assert_eq!(sequencer.stop(), Some(Stop::SeedsFinished));
    }

    #[test]
    fn a_later_seed_waits_for_the_ones_before() {
        let mut sequencer = Sequencer::new(&[], 3, false, 10).unwrap();
        let step = sequencer.on_finished(2, Outcome::Values(vec![])).unwrap();
        assert_eq!(step.committed, Vec::<u32>::new());
        let step = sequencer.on_finished(0, Outcome::Values(vec![])).unwrap();
        assert_eq!(step.committed, [0]);
        let step = sequencer.on_finished(1, Outcome::Values(vec![])).unwrap();
        assert_eq!(step.committed, [1, 2]);
        assert_eq!(sequencer.stop(), Some(Stop::SeedsFinished));
    }

    /// A failure at seed k cuts only above k, and a lower failure found later wins.
    #[test]
    fn lowest_failure_wins() {
        let mut sequencer = Sequencer::new(&[], 10, false, 10).unwrap();
        let step = sequencer.on_finished(6, Outcome::Failed).unwrap();
        assert_eq!(step.cancel_from, Some(7));
        let step = sequencer.on_finished(3, Outcome::EventLimit).unwrap();
        assert_eq!(step.cancel_from, Some(4));
        for index in 0..3 {
            sequencer
                .on_finished(index, Outcome::Values(vec![]))
                .unwrap();
        }
        assert_eq!(sequencer.stop(), Some(Stop::EventLimit(3)));
        assert_eq!(sequencer.committed(), 3);
    }

    /// Under targets, a clock stop after 14 results gives what `--max-runs 14` gives.
    #[test]
    fn clock_stop_equals_max_runs() {
        let values: Vec<Outcome> = (0..14)
            .map(|i| Outcome::Values(vec![Some(if i % 2 == 0 { 50.0 } else { 150.0 })]))
            .collect();
        let mut clock = Sequencer::new(&[target("1%")], 100, true, 10).unwrap();
        in_order(&mut clock, &values);
        clock.on_deadline();
        let mut runs = Sequencer::new(&[target("1%")], 14, true, 10).unwrap();
        in_order(&mut runs, &values);
        assert_eq!(clock.matrix(), runs.matrix());
        assert_eq!(ending(clock.stop().unwrap()), ending(runs.stop().unwrap()));
        assert_eq!(ending(runs.stop().unwrap()).0, Ended::BudgetExhausted);
    }

    #[test]
    fn precision_stops_and_an_undefined_row_never_reaches() {
        let same = |n: usize, value: Option<f64>| -> Vec<Outcome> {
            (0..n).map(|_| Outcome::Values(vec![value])).collect()
        };
        let mut reached = Sequencer::new(&[target("5%")], 50, true, 10).unwrap();
        in_order(&mut reached, &same(10, Some(4.0)));
        assert_eq!(reached.stop(), Some(Stop::PrecisionReached));
        assert_eq!(reached.committed(), 10);

        let mut spoiled = Sequencer::new(&[target("5%")], 12, true, 10).unwrap();
        let mut outcomes = same(12, Some(4.0));
        outcomes[0] = Outcome::Values(vec![None]);
        in_order(&mut spoiled, &outcomes);
        assert_eq!(spoiled.stop(), Some(Stop::BudgetExhausted));
    }

    #[test]
    fn a_signal_keeps_the_prefix() {
        let mut sequencer = Sequencer::new(&[], 5, false, 10).unwrap();
        sequencer.on_finished(0, Outcome::Values(vec![])).unwrap();
        sequencer.on_finished(2, Outcome::Values(vec![])).unwrap();
        sequencer.on_cancel();
        assert_eq!(sequencer.stop(), Some(Stop::Cancelled));
        assert_eq!(sequencer.committed(), 1);
        let step = sequencer.on_finished(1, Outcome::Values(vec![])).unwrap();
        assert_eq!(step.committed, Vec::<u32>::new());
        sequencer.on_deadline();
        assert_eq!(
            sequencer.stop(),
            Some(Stop::Cancelled),
            "the first stop stays"
        );
    }

    /// After a clock stop or a signal with nothing committed, the lowest seed's own
    /// ending settles what is left: a run that finished all the same is the one
    /// counted, and a failure is the experiment's. Nothing above it is.
    #[test]
    fn the_lowest_seed_settles_a_stop_with_nothing_committed() {
        for stop in [Sequencer::on_deadline, Sequencer::on_cancel] {
            let mut sequencer = Sequencer::new(&[target("5%")], 3, true, 2).unwrap();
            stop(&mut sequencer);
            let before = sequencer.stop();
            let step = sequencer
                .on_finished(1, Outcome::Values(vec![Some(1.0)]))
                .unwrap();
            assert_eq!(step.committed, Vec::<u32>::new());
            let step = sequencer
                .on_finished(0, Outcome::Values(vec![Some(2.0)]))
                .unwrap();
            assert_eq!(step.committed, [0]);
            assert_eq!(step.cancel_from, Some(1));
            assert_eq!(sequencer.stop(), before, "the stop stays");
            assert_eq!(sequencer.matrix(), [vec![Some(2.0)]]);
            let step = sequencer
                .on_finished(0, Outcome::Values(vec![Some(3.0)]))
                .unwrap();
            assert_eq!(step.committed, Vec::<u32>::new(), "once only");

            let mut failed = Sequencer::new(&[], 3, false, 10).unwrap();
            stop(&mut failed);
            failed.on_finished(0, Outcome::Failed).unwrap();
            assert_eq!(failed.stop(), Some(Stop::Failed(0)));
            assert_eq!(failed.committed(), 0);

            let mut limited = Sequencer::new(&[], 3, false, 10).unwrap();
            stop(&mut limited);
            limited.on_finished(0, Outcome::EventLimit).unwrap();
            assert_eq!(
                limited.stop(),
                before,
                "its partial document is what is left"
            );
        }
        // A stop the sequencer decided is not reopened.
        let mut finished = Sequencer::new(&[], 1, false, 10).unwrap();
        finished.on_finished(0, Outcome::Values(vec![])).unwrap();
        let step = finished.on_finished(0, Outcome::Values(vec![])).unwrap();
        assert_eq!(step.committed, Vec::<u32>::new());
    }

    /// The clock runs out while the lowest seed folds and writes its result, after its
    /// last event, so the cut cannot stop it: it arrives finished, and is the one run
    /// counted, not dropped for an internal error.
    #[test]
    fn a_lowest_seed_that_finishes_after_the_clock_is_counted() {
        let registry = taktsim_components::standard().unwrap();
        let model = taktsim_model::Loader::new(registry.catalog())
            .load_str(
                "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
                 components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
                 flow: [[source, sink]]\n",
                taktsim_model::Format::Yaml,
            )
            .unwrap();
        let dir =
            std::env::temp_dir().join(format!("taktsim-run-late-lowest-{}", std::process::id()));
        let store = Store::open(&dir).unwrap();
        let request = RunRequest::new();
        let worked = crate::work_one(&registry, &model, Some(1), &request, None, &store).unwrap();
        assert!(matches!(worked, Worked::Ready(_)));
        let plan = RowPlan::of(&registry, model.document());
        let flags: Vec<AtomicBool> = (0..3).map(|_| AtomicBool::new(false)).collect();
        let mut coordinator = Coordinator {
            sequencer: Sequencer::new(&plan.targets(), 3, false, 10).unwrap(),
            plan: &plan,
            model: &model,
            store: &store,
            flags: &flags,
            limit: 3,
            waiting: BTreeMap::new(),
            counted: Vec::new(),
            lowest_partial: None,
            failures: BTreeMap::new(),
            rewindow: None,
            windowed: BTreeMap::new(),
        };
        coordinator.sequencer.on_deadline();
        coordinator.cut(0);
        coordinator
            .finished(0, Ok(Arrived::Worked(worked)))
            .unwrap();
        let counted = coordinator.counted.len();
        let stop = coordinator.sequencer.stop();
        let cut = flags.iter().all(|flag| flag.load(Ordering::Relaxed));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(counted, 1);
        assert_eq!(stop, Some(Stop::Clock));
        assert!(cut);
    }

    #[test]
    fn the_endings_table() {
        assert_eq!(
            ending(Stop::SeedsFinished),
            (Ended::Complete, "seeds_finished")
        );
        assert_eq!(
            ending(Stop::PrecisionReached),
            (Ended::Complete, "precision_reached")
        );
        assert_eq!(
            ending(Stop::BudgetExhausted),
            (Ended::BudgetExhausted, "budget_exhausted")
        );
        assert_eq!(
            ending(Stop::Clock),
            (Ended::BudgetExhausted, "budget_exhausted")
        );
        assert_eq!(
            ending(Stop::EventLimit(3)),
            (Ended::EventLimit, "event_limit")
        );
        assert_eq!(ending(Stop::Cancelled), (Ended::Cancelled, "cancelled"));
    }
}
