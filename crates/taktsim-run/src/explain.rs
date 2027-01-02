//! What to change first (ADR-0071): `explain` reads a stored run for what could be better,
//! tries a small improvement of each, and ranks them by what a metric gains. Each try is an
//! ordinary run or experiment of the model with that change, kept in the store, and compared
//! as a what-if compares two (ADR-0038).

use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64};
use std::time::{Duration, Instant};

use taktsim_components::{Domain, Improvement, Kpi, Registry};
use taktsim_core::ENGINE_VERSION;
use taktsim_model::{Format, Json, LoadError, LoadErrorKind, Override, parse_overrides};

use crate::comparison::LEVEL;
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::experiment::{Budget, Ended};
use crate::explain_document::{
    ExplainChange, ExplainDocument, ExplainErrorRate, ExplainEvidence, ExplainGain,
    ExplainNotTried, ExplainValue,
};
use crate::id::StoredId;
use crate::result::{Accuracy, ResultDocument};
use crate::store::Store;
use crate::sweep::stored_id;
use crate::sweep_document::SweepFailure;
use crate::text::words;
use crate::vocabulary::MetricUnit;
use crate::what_if::{
    Compared, MetricSelector, OneWindow, Pairs, READ_EXPLAINED, Row, Run, copy, differences,
    not_numeric, one_window_for_all, pair, row_name, rows_of, unknown_metric, verdicts,
    with_an_interval,
};
use crate::what_if_document::{LabelMap, ValueEntry};
use crate::{ModelSource, RunRequest, RunResponse, run_with_early_warnings};

/// How many changes `explain` tries, unless it is told.
///
/// ```
/// assert_eq!(taktsim_run::DEFAULT_CHANGES, 20);
/// ```
pub const DEFAULT_CHANGES: u32 = 20;

/// How many names of changes not tried are listed per reason.
const LISTED: usize = 20;

/// How many times the replications of the base a change may take to its precision target.
const MORE_RUNS: u32 = 10;

/// What [`explain`] is asked.
///
/// ```
/// use taktsim_run::{ExplainRequest, RunRequest, StoredId};
///
/// let base: StoredId = format!("exp-{}", "0".repeat(64)).parse()?;
/// let request = ExplainRequest { base: &base, metric: None, max_changes: None, run: RunRequest::new() };
/// assert!(request.metric.is_none());
/// # Ok::<(), taktsim_run::ParseIdError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct ExplainRequest<'a> {
    /// The stored run or experiment to explain.
    pub base: &'a StoredId,
    /// The value that is to get better; `None` for the parts per hour of the only Sink.
    pub metric: Option<&'a MetricSelector>,
    /// The most changes to try; `None` for [`DEFAULT_CHANGES`].
    pub max_changes: Option<NonZeroU32>,
    /// How each change is run: its threads, memory, traces and flag to cancel. Of its budget
    /// `max_seconds` holds for all changes together: then no other is started, and one with
    /// several runs is cut short, while a single run is finished. Seeds, horizon and overrides are not
    /// read: they are those of the base.
    pub run: RunRequest<'a>,
}

/// What [`explain`] returns.
///
/// ```
/// use taktsim_run::ExplainResponse;
///
/// fn tried(response: &ExplainResponse) -> usize { response.result.changes.len() }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ExplainResponse {
    /// The document.
    pub result: ExplainDocument,
    /// The document as printed.
    pub text: String,
    /// What the runs warn of, each once.
    pub warnings: Vec<Diagnostic>,
    /// How it ended: `Complete` also when a change failed, since that is an answer.
    pub ended: Ended,
}

/// Tries small improvements of the model that `request.base` ran, and ranks them by what the
/// metric gains. `say` is called while it goes on: an `explain.change` line per change that
/// was tried, and a run's early warnings.
///
/// Nothing is changed but the store, which gets the run of each change.
///
/// # Errors
///
/// Those of the store for an id it does not hold; `explain.which_metric` without a metric
/// where the model has no Sink or several; `what_if.unknown_metric`, `what_if.not_numeric`,
/// `explain.metric_rows` and `explain.no_direction` for a metric that is no single number to
/// be made better; `explain.other_version` for a run of another build; and those of [`run`](crate::run) but for a run that fails, which is a
/// change that is no use.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ExplainRequest, ModelSource, RunRequest, Store, StoredId, explain, run};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-explain-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 50s}, \
///              {id: weld, type: Machine, cycle_time: 60s}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, weld, sink]]\n";
/// let done = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
/// let base = StoredId::Run(done.result.runs[0].run_id.clone().ok_or("stored")?);
///
/// let request = ExplainRequest { base: &base, metric: None, max_changes: None, run: RunRequest::new() };
/// let answer = explain(&registry, &request, &store, &|_| {})?.result;
/// assert_eq!((answer.answer.as_str(), answer.changes[0].component.as_str()), ("one", "weld"));
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn explain<D: Domain>(
    registry: &Registry<D>,
    request: &ExplainRequest<'_>,
    store: &Store,
    say: &dyn Fn(&Diagnostic),
) -> Result<ExplainResponse, Failure> {
    let started = Instant::now();
    let base = Run::read(registry, store, request.base, &READ_EXPLAINED)?;
    same_version::<D>(&base)?;
    let base_rows = base.rows();
    let row = asked_row(&base, &base_rows, request.metric)?;
    let better = direction(&base, row)?;
    let text = base.model().canonical_json().to_owned();
    let source = ModelSource::Text(&text, Format::Json);
    let most = request.max_changes.map_or(DEFAULT_CHANGES, NonZeroU32::get);
    let most = usize::try_from(most).unwrap_or(usize::MAX);
    let (plan, left_out) = plan(registry, &base, &base_rows, source, most)?;

    let mut tried = Tried {
        changes: Vec::new(),
        warnings: Vec::new(),
        ended: Ended::Complete,
        left_out,
    };
    let of = plan.len();
    let seeds: Vec<u64> = base.result().provenance.seeds.clone();
    let run = own_run(&base, &seeds, request.run);
    let mut plan = plan.into_iter();
    let mut at = 0;
    for change in plan.by_ref() {
        let Some(budget) = left(run.budget, started) else {
            tried.ended = Ended::BudgetExhausted;
            tried.left_out.budget.push(change);
            break;
        };
        let overrides = change.overrides.clone();
        let run = RunRequest {
            overrides: &overrides,
            budget,
            ..run
        };
        let ran = run_with_early_warnings(registry, source, &run, store, say);
        let name = change.name();
        let said = tried.add(change, ran, budget.max_runs)?;
        if tried.ended != Ended::Complete {
            break;
        }
        at += 1;
        say(&Diagnostic::progress(
            "explain.change",
            format!("{name}: {said} ({at} of {of})"),
        ));
    }
    tried.left_out.budget.extend(plan);
    let judged = judge(registry, store, request.base, row, better, &tried.changes)?;
    let result = document::<D>(
        &base,
        row,
        better,
        tried.changes,
        judged,
        &tried.left_out,
        tried.ended,
    );
    tried.warnings.extend(not_judged(&result));
    Ok(ExplainResponse {
        text: result.to_text(),
        result,
        warnings: tried.warnings,
        ended: tried.ended,
    })
}

/// The changes run with this build. Compared with a base of another one, a gain would also be
/// what changed between the two.
fn same_version<D: Domain>(base: &Run<'_>) -> Result<(), Failure> {
    let ran = &base.result().provenance;
    let of = [
        (ran.engine_version.as_str(), ENGINE_VERSION),
        (ran.package_version.as_str(), D::PACKAGE_VERSION),
    ];
    let Some((then, now)) = of.into_iter().find(|(then, now)| then != now) else {
        return Ok(());
    };
    Err(Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "explain.other_version",
            format!(
                "it was run with taktsim {then}, and the changes would run with {now}: a gain \
                 could also come from what changed between the two; run the model again, then \
                 explain that"
            ),
        )
        .at("<id>")
        .found(then)
        .allowed(format!("a run or an experiment of taktsim {now}"))
        .example("taktsim run line.yaml --seed 1..20"),
    ))
}

/// Which way a value is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Better {
    Higher,
    Lower,
}

impl Better {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Higher => "higher",
            Self::Lower => "lower",
        }
    }

    /// How far `x` is on the good side of 0.
    const fn of(self, x: f64) -> f64 {
        match self {
            Self::Higher => x,
            Self::Lower => -x,
        }
    }
}

/// The row that is to get better.
fn asked_row<'r>(
    base: &Run<'_>,
    rows: &'r [Row<'r>],
    metric: Option<&MetricSelector>,
) -> Result<&'r Row<'r>, Failure> {
    let invalid = |line: Diagnostic| Failure::one(FailureClass::Invalid, line.at("--metric"));
    let Some(selector) = metric else {
        let rates: Vec<&Row<'_>> = rows
            .iter()
            .filter(|row| row.metric.name.starts_with("throughput(") && row.labels.is_empty())
            .collect();
        return match rates.as_slice() {
            [one] => Ok(one),
            several => {
                let names: Vec<String> = several.iter().map(|row| row_name(row)).collect();
                let line = Diagnostic::error(
                    "explain.which_metric",
                    format!(
                        "the model has {}: say what is to get better",
                        words::count(names.len(), "Sink", "Sinks")
                    ),
                );
                Err(invalid(match names.first() {
                    Some(first) => line.allowed(names.join(", ")).example(first.clone()),
                    None => line.allowed("a metric of the result, such as `wip()`"),
                }))
            }
        };
    };
    let matching: Vec<&Row<'_>> = rows.iter().filter(|row| selector.matches(row)).collect();
    let row = match matching.as_slice() {
        [] => {
            let result = format!("result {}", base.id());
            return Err(Failure::one(
                FailureClass::Invalid,
                unknown_metric("--metric", selector, rows, &result),
            ));
        }
        [one] => *one,
        several => {
            // Without a label the whole, or for a time its mean.
            let whole = several.iter().find(|row| row.labels.is_empty());
            let target = || {
                let mut targets = several.iter().filter(|row| base.is_target_row(row));
                targets.next().filter(|_| targets.next().is_none())
            };
            let Some(row) = whole.or_else(target) else {
                let names: Vec<String> = several.iter().map(|row| row_name(row)).collect();
                // One that it takes: of a state, more or less is no better.
                let mut taken = several.iter().filter(|row| direction(base, row).is_ok());
                let example = taken
                    .next()
                    .map_or_else(|| best_example(base), |row| row_name(row));
                return Err(invalid(
                    Diagnostic::error(
                        "explain.metric_rows",
                        format!(
                            "`{}` selects {} values; one is to get better",
                            selector.text(),
                            names.len()
                        ),
                    )
                    .found(selector.text())
                    .allowed(names.join(", "))
                    .example(example),
                ));
            };
            *row
        }
    };
    if row.values().is_err() {
        return Err(Failure::one(FailureClass::Invalid, not_numeric(row)));
    }
    Ok(row)
}

/// Which way `row` is better, where that is no matter of opinion: a station may well work
/// more or less.
fn direction(base: &Run<'_>, row: &Row<'_>) -> Result<Better, Failure> {
    let name = row.metric.name.split('(').next().unwrap_or_default();
    let outcome = row.labels.get("outcome").map(String::as_str);
    let known = match base.kpi(&row.metric.name) {
        Some(Kpi::Deliveries | Kpi::Oee | Kpi::GroupsOnTime | Kpi::GroupsOnTimeInFull) => {
            Some(Better::Higher)
        }
        Some(
            Kpi::Transit
            | Kpi::Occupancy
            | Kpi::AwaitingRelease
            | Kpi::HeldUpShare
            | Kpi::Stops
            | Kpi::StopLengths
            | Kpi::ChangeoverShare
            | Kpi::Changeovers
            | Kpi::GroupLateness
            | Kpi::GroupCompletion
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses,
        ) => Some(Better::Lower),
        Some(Kpi::Outcomes | Kpi::OutcomeShares) => match outcome {
            Some("passed") => Some(Better::Higher),
            Some(_) => Some(Better::Lower),
            None => None,
        },
        Some(Kpi::StateShares | Kpi::InProgress | Kpi::GroupStatuses) => None,
        // The engine's own counts.
        None => match name {
            "delivered" => Some(Better::Higher),
            "scrapped" => Some(Better::Lower),
            _ => None,
        },
    };
    known.ok_or_else(|| {
        Failure::one(
            FailureClass::Invalid,
            Diagnostic::error(
                "explain.no_direction",
                format!(
                    "whether more or less of {} is better depends on the line",
                    row_name(row)
                ),
            )
            .at("--metric")
            .found(row_name(row))
            .allowed(
                "a value that is better the higher (`throughput`, `delivered`, `oee`, \
                 `order_on_time`) or the lower (`lead_time`, `wip`, `scrapped`, `stop_share`, \
                 `setup_share`, `order_lateness`)",
            )
            .example(best_example(base)),
        )
    })
}

/// The parts per hour of the first Sink.
fn best_example(base: &Run<'_>) -> String {
    let rows = base.rows();
    let mut rates = rows
        .iter()
        .filter(|r| r.metric.name.starts_with("throughput("));
    rates
        .next()
        .map_or_else(|| "wip()".to_owned(), |row| row.metric.name.clone())
}

/// One change of the model, before it is tried.
#[derive(Debug, Clone)]
struct Change {
    component: String,
    what: &'static str,
    of: Option<String>,
    values: Vec<ExplainValue>,
    overrides: Vec<Override>,
    evidence: Vec<ExplainEvidence>,
    /// The largest share that the run shows for it, of time or of units; for people and pieces
    /// that of all stations together.
    weight: f64,
}

impl Change {
    /// `cut stops jam`.
    fn name(&self) -> String {
        let of = self
            .of
            .as_ref()
            .map_or_else(String::new, |of| format!(" {of}"));
        format!("{} {}{of}", self.component, self.what)
    }
}

/// The changes that are not tried, by reason.
#[derive(Debug, Default)]
struct NotTried {
    no_time_lost: Vec<Change>,
    not_allowed: Vec<Change>,
    /// Of stops that `recorded` lists, so that the runs do not draw them (ADR-0077 §1).
    recorded: Vec<Change>,
    too_many_runs: Vec<Change>,
    budget: Vec<Change>,
}

impl NotTried {
    fn entries(&self) -> Vec<ExplainNotTried> {
        let all = [
            ("no_time_lost", &self.no_time_lost),
            ("not_allowed", &self.not_allowed),
            ("recorded", &self.recorded),
            ("too_many_runs", &self.too_many_runs),
            ("budget", &self.budget),
        ];
        all.into_iter()
            .filter(|(_, changes)| !changes.is_empty())
            .map(|(reason, changes)| ExplainNotTried {
                reason: reason.to_owned(),
                count: number(changes.len()),
                changes: changes.iter().take(LISTED).map(Change::name).collect(),
            })
            .collect()
    }
}

/// Whether an override failed since `recorded` lists the stops that it changes.
fn is_of_recorded_stops(error: &LoadError) -> bool {
    matches!(error.kind(), LoadErrorKind::StopNotDrawn { .. })
}

/// The changes to try, those first for which the run shows the largest share of time; and
/// those not tried.
fn plan<D: Domain>(
    registry: &Registry<D>,
    base: &Run<'_>,
    rows: &[Row<'_>],
    source: ModelSource<'_>,
    most: usize,
) -> Result<(Vec<Change>, NotTried), Failure> {
    let document = base.model().document();
    let mut not_tried = NotTried::default();
    let mut all = Vec::new();
    for entry in document.components() {
        for improvement in D::improvements(document, entry) {
            let is_free = limit(&improvement, rows, |_| true) == Some(0.0);
            // A count says whether anything is lost, not how much: one changeover may be short.
            // What the run says nothing of comes last.
            let weight = limit(&improvement, rows, |unit| *unit == MetricUnit::Share);
            let change = change_of(entry.id(), improvement, rows, weight.unwrap_or(0.0))?;
            if is_free {
                not_tried.no_time_lost.push(change);
            } else {
                all.push(change);
            }
        }
    }
    // Stable: of two alike the one earlier in the model.
    all.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let mut plan = Vec::new();
    for change in all {
        if plan.len() == most {
            not_tried.budget.push(change);
            continue;
        }
        match source.load(registry, &change.overrides) {
            Ok(_) => plan.push(change),
            Err(errors) if errors.iter().any(is_of_recorded_stops) => {
                not_tried.recorded.push(change);
            }
            Err(_) => not_tried.not_allowed.push(change),
        }
    }
    Ok((plan, not_tried))
}

/// How much the rows that say whether anything is to be gained show, of those in a unit that
/// `counts`: the largest, or for what `is_shared` the sum of the largest of each station.
/// `None` if the run does not say.
fn limit(
    improvement: &Improvement,
    rows: &[Row<'_>],
    counts: impl Fn(&MetricUnit) -> bool,
) -> Option<f64> {
    // A metric is of one component.
    let mut largest: BTreeMap<&str, f64> = BTreeMap::new();
    for one in improvement.evidence.iter().filter(|one| one.limits) {
        let mut of_metric = rows
            .iter()
            .filter(|r| r.metric.name == one.metric)
            .peekable();
        // Without the metric nothing is known.
        if !counts(&of_metric.peek()?.metric.unit) {
            continue;
        }
        // A state that no run can reach has no row.
        let value = of_metric
            .find(|row| row.labels == one.labels)
            .map_or(Some(0.0), Row::stored_value)?;
        largest
            .entry(one.metric.as_str())
            .and_modify(|known| *known = known.max(value))
            .or_insert(value);
    }
    let of_stations = largest.into_values();
    if is_shared(improvement) {
        of_stations.reduce(|sum, share| sum + share)
    } else {
        of_stations.reduce(f64::max)
    }
}

/// Whether stations take turns with it: people, and pieces of an equipment. Each wait for them
/// is usually a loss of its own, which one more shortens; not where all pieces are held before
/// a slow station, which then comes one place later. Stations that wait for room in a
/// buffer, or for a Source, wait at the same time for the same thing: their waits would count
/// one loss several times, and go before the station that holds the line back.
fn is_shared(improvement: &Improvement) -> bool {
    matches!(improvement.what, "people" | "count")
}

fn change_of(
    component: &str,
    improvement: Improvement,
    rows: &[Row<'_>],
    weight: f64,
) -> Result<Change, Failure> {
    let Improvement {
        what,
        of,
        values,
        evidence,
    } = improvement;
    let values: Vec<ExplainValue> = values
        .into_iter()
        .map(|value| ExplainValue {
            path: format!("components.{component}.{}", value.path.join(".")),
            from: flow_text(&value.from),
            to: flow_text(&value.to),
        })
        .collect();
    let sets: Vec<String> = values
        .iter()
        .map(|v| format!("{}={}", v.path, v.to))
        .collect();
    let overrides = parse_overrides(&sets).map_err(|errors| Failure::from_load(&errors))?;
    let evidence = evidence
        .into_iter()
        .filter_map(|one| {
            let row = rows
                .iter()
                .find(|row| row.metric.name == one.metric && row.labels == one.labels)?;
            Some(ExplainEvidence {
                metric: one.metric,
                labels: LabelMap(one.labels),
                unit: row.metric.unit.clone(),
                value: row.stored_value(),
                accuracy: row.value.accuracy.clone(),
            })
        })
        .collect();
    Ok(Change {
        component: component.to_owned(),
        what,
        of,
        values,
        overrides,
        evidence,
        weight,
    })
}

/// A value of the model in YAML's flow style, as `--set` takes it: without the quotes of
/// JSON where none are needed.
fn flow_text(value: &Json) -> String {
    match value {
        Json::String(text) if is_plain(text) => text.clone(),
        Json::Array(all) => {
            let all: Vec<String> = all.iter().map(flow_text).collect();
            format!("[{}]", all.join(", "))
        }
        Json::Object(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|(key, value)| {
                    let key = flow_text(&Json::from(key.as_str()));
                    format!("{key}: {}", flow_text(value))
                })
                .collect();
            format!("{{{}}}", entries.join(", "))
        }
        Json::String(_) | Json::Null | Json::Bool(_) | Json::Integer(_) | Json::Float(_) => {
            value.to_string()
        }
    }
}

/// Whether YAML reads `text` as itself: a word that is none of its own, or a number with a
/// unit.
fn is_plain(text: &str) -> bool {
    const OWN: [&str; 9] = ["true", "false", "null", "yes", "no", "on", "off", "y", "n"];
    let starts = text.starts_with(|c: char| c.is_ascii_alphanumeric());
    let quantity = text.starts_with(|c: char| c.is_ascii_digit());
    let unit = text.ends_with(|c: char| c.is_ascii_alphabetic() || c == '%');
    let hex = text.len() > 1 && text.starts_with('0') && !text[1..].starts_with(['.', ' ']);
    starts
        && (!quantity || (unit && !hex))
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '%' | ' '))
        && !text.contains("  ")
        && !OWN.iter().any(|own| text.eq_ignore_ascii_case(own))
}

/// The base's own seeds, as `run` takes them, and what may be spent on one change.
fn own_run<'a>(base: &Run<'_>, seeds: &'a [u64], run: RunRequest<'a>) -> RunRequest<'a> {
    // Under a precision target one seed starts the sequence.
    let seeds = if base.sequential() {
        seeds.get(..1).unwrap_or(seeds)
    } else {
        seeds
    };
    let max_runs = base.sequential().then(|| {
        let runs = number(base.result().runs.len()).saturating_mul(MORE_RUNS);
        NonZeroU32::new(runs).unwrap_or(NonZeroU32::MIN)
    });
    RunRequest {
        seeds,
        seed_specs: &[],
        horizon: None,
        overrides: &[],
        budget: Budget {
            max_runs,
            max_seconds: run.budget.max_seconds,
        },
        ..run
    }
}

/// What is left of the budget; `None` if nothing is.
pub(crate) fn left(budget: Budget, started: Instant) -> Option<Budget> {
    let Some(seconds) = budget.max_seconds else {
        return Some(budget);
    };
    let left = Duration::from_secs(seconds.get()).saturating_sub(started.elapsed());
    // Whole seconds, so what is left of one counts as one.
    let left = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    Some(Budget {
        max_seconds: Some(NonZeroU64::new(left)?),
        ..budget
    })
}

/// A change that was tried.
struct Try {
    change: Change,
    id: Option<StoredId>,
    replications: u32,
    result: Option<ResultDocument>,
    failed: Option<SweepFailure>,
}

struct Tried {
    changes: Vec<Try>,
    warnings: Vec<Diagnostic>,
    ended: Ended,
    left_out: NotTried,
}

impl Tried {
    /// Takes what the run of `change` gave, of at most `most` runs, and says it in words.
    fn add(
        &mut self,
        change: Change,
        ran: Result<RunResponse, Failure>,
        most: Option<NonZeroU32>,
    ) -> Result<String, Failure> {
        let response = match ran {
            Ok(response) => response,
            Err(failure) => {
                // Anything else, such as a full disk, would befall the next one too.
                if failure.class != FailureClass::RunFailed {
                    return Err(failure);
                }
                let line = failure.diagnostics.first();
                let said = line.map_or("failed".to_owned(), |line| {
                    format!("failed, {}", line.type_name)
                });
                self.changes.push(Try {
                    change,
                    id: None,
                    replications: 0,
                    result: None,
                    failed: line.map(|line| SweepFailure {
                        error: line.type_name.clone(),
                        message: line.message.clone(),
                    }),
                });
                return Ok(said);
            }
        };
        let replications = number(response.result.runs.len());
        let runs = words::count(response.result.runs.len(), "run", "runs");
        match response.ended {
            Ended::Complete => {}
            // Its own limit, not that of the answer: the next one may need fewer.
            Ended::BudgetExhausted if most.is_some_and(|most| replications >= most.get()) => {
                self.left_out.too_many_runs.push(change);
                return Ok(format!("left out after {runs}"));
            }
            ended @ (Ended::BudgetExhausted | Ended::EventLimit | Ended::Cancelled) => {
                // Cut short, it is compared with nothing.
                self.ended = ended;
                self.left_out.budget.push(change);
                return Ok(runs);
            }
        }
        for warning in response.warnings {
            if !is_time_unused(&warning) && !self.warnings.contains(&warning) {
                self.warnings.push(warning);
            }
        }
        self.changes.push(Try {
            change,
            id: stored_id(&response.result),
            replications,
            result: Some(response.result),
            failed: None,
        });
        Ok(runs)
    }
}

/// Whether a run says that it does not use `--max-seconds`. The answer does: no change is
/// started after it.
fn is_time_unused(warning: &Diagnostic) -> bool {
    warning.type_name == "run.flag_unused" && warning.path.as_deref() == Some("--max-seconds")
}

/// What the comparisons say, by the position of each change in the order tried.
#[derive(Default)]
struct Judged {
    gains: Vec<Option<ExplainGain>>,
    /// Per change those significantly better.
    behind: Vec<Vec<usize>>,
    /// Whether a change is judged: it is better than the model as it is, or has a verdict
    /// against any other; if it is the only one, any verdict against the model as it is.
    known: Vec<bool>,
    /// Over how many differences the error rate is shared.
    differences: u32,
    assumes: Vec<String>,
}

/// The gain of each change and the difference of every two.
///
/// Of n changes let one bring most in truth. The answer is wrong if one of the n gains is
/// judged wrongly, or if that one is found significantly behind another: n + (n − 1)
/// differences, whichever it is. So 2 n − 1 share the error rate, although every two changes
/// are compared (ADR-0071 §3).
fn judge<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    base: &StoredId,
    row: &Row<'_>,
    better: Better,
    tried: &[Try],
) -> Result<Judged, Failure> {
    let finished: Vec<(usize, &StoredId)> = tried
        .iter()
        .enumerate()
        .filter_map(|(at, one)| Some((at, one.id.as_ref()?)))
        .collect();
    // The first is the base, the others are the changes.
    let ids = std::iter::once(base).chain(finished.iter().map(|(_, id)| *id));
    let runs = ids
        .map(|id| Run::read(registry, store, id, &READ_EXPLAINED))
        .collect::<Result<Vec<_>, _>>()?;
    let of_runs: Vec<Vec<Row<'_>>> = runs.iter().map(Run::rows).collect();
    let both: Vec<(usize, usize)> = (0..runs.len())
        .flat_map(|i| (i + 1..runs.len()).map(move |j| (i, j)))
        .collect();
    let windows = one_window_for_all(registry, store, &runs, &both)?;
    let mut pending: Vec<Pending<'_>> = Vec::new();
    for (&(i, j), window) in both.iter().zip(windows) {
        let (pairs, _) = pair(&runs[i], &runs[j]);
        let of = |run: usize| of_runs[run].iter().find(|other| other.key() == row.key());
        let selected = of(i).zip(of(j)).map(|(a, b)| (copy(a), copy(b)));
        let selected = selected.into_iter().collect();
        let compared = differences(&runs[i], &runs[j], selected, &pairs, window.as_ref())?;
        pending.push(Pending {
            at: (i, j),
            pairs,
            window,
            compared,
        });
    }
    let intervals: u32 = pending
        .iter()
        .map(|one| with_an_interval(&one.compared))
        .sum();
    let level = number(finished.len()).saturating_mul(2).saturating_sub(1);
    let mut judged = Judged {
        gains: vec![None; tried.len()],
        behind: vec![Vec::new(); tried.len()],
        known: vec![false; tried.len()],
        differences: if intervals > 0 { level } else { 0 },
        assumes: Vec::new(),
    };
    for one in pending {
        let (i, j) = one.at;
        let window = one.window.as_ref();
        let said = verdicts(&runs[i], &runs[j], one.compared, &one.pairs, window, level)?;
        if intervals > 0 {
            for line in said.assumes {
                if !judged.assumes.contains(&line) {
                    judged.assumes.push(line);
                }
            }
        }
        let Some(value) = said.values.into_iter().next() else {
            continue;
        };
        let other = finished[j - 1].0;
        let verdict = in_words(&value.verdict, better);
        if i == 0 {
            judged.known[other] |=
                verdict == "better" || (finished.len() == 1 && verdict != NOT_JUDGED);
            judged.gains[other] = Some(gain(value, verdict));
            continue;
        }
        let first = finished[i - 1].0;
        match verdict {
            "better" => judged.behind[first].push(other),
            "worse" => judged.behind[other].push(first),
            _ => {}
        }
        if verdict != NOT_JUDGED {
            judged.known[first] = true;
            judged.known[other] = true;
        }
    }
    Ok(judged)
}

/// The difference of two runs, before its verdict.
struct Pending<'r> {
    at: (usize, usize),
    pairs: Pairs,
    window: Option<OneWindow>,
    compared: Vec<Compared<'r>>,
}

const NOT_JUDGED: &str = "not_judged";

/// A what-if's verdict on `other` against `base`, by which way is better.
fn in_words(verdict: &str, better: Better) -> &'static str {
    match verdict {
        "no_significant_difference" => "no_significant_difference",
        "higher" | "lower" if verdict == better.as_str() => "better",
        "higher" | "lower" => "worse",
        _ => NOT_JUDGED,
    }
}

fn gain(value: ValueEntry, verdict: &str) -> ExplainGain {
    ExplainGain {
        value: value.difference.value,
        accuracy: value.difference.accuracy,
        verdict: verdict.to_owned(),
        verdict_interval: value.verdict_interval,
        claim: value.claim,
        claim_reason: value.claim_reason,
    }
}

/// Where a change stands among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    Leading,
    Behind,
    NotJudged,
    Failed,
}

impl Standing {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Leading => "leading",
            Self::Behind => "behind",
            Self::NotJudged => NOT_JUDGED,
            Self::Failed => "failed",
        }
    }
}

fn document<D: Domain>(
    base: &Run<'_>,
    row: &Row<'_>,
    better: Better,
    tried: Vec<Try>,
    judged: Judged,
    not_tried: &NotTried,
    ended: Ended,
) -> ExplainDocument {
    let standing = |at: usize, one: &Try| {
        if one.failed.is_some() {
            Standing::Failed
        } else if judged
            .behind
            .get(at)
            .is_some_and(|behind| !behind.is_empty())
        {
            Standing::Behind
        } else if judged.known.get(at) == Some(&true) {
            Standing::Leading
        } else {
            Standing::NotJudged
        }
    };
    let size = |at: usize| {
        let gain = judged.gains.get(at).and_then(Option::as_ref);
        let value = gain.and_then(|gain| gain.value);
        value.map_or(f64::NEG_INFINITY, |x| better.of(x))
    };
    let mut order: Vec<(Standing, usize)> = tried
        .iter()
        .enumerate()
        .map(|(at, one)| (standing(at, one), at))
        .collect();
    let answer = answer(&order, &judged.gains, size);
    // Where nothing is shown to help, first what may: a gain that nobody could judge.
    let may_help = |standing: Standing, at: usize| {
        answer == NOT_JUDGED && standing == Standing::NotJudged && size(at) > 0.0
    };
    order.sort_by(|&(a, i), &(b, j)| {
        may_help(b, j)
            .cmp(&may_help(a, i))
            .then(a.cmp(&b))
            .then_with(|| size(j).total_cmp(&size(i)))
    });
    // Where each change went.
    let place = |at: usize| order.iter().position(|(_, one)| *one == at).map(number);
    let mut tried: Vec<Option<Try>> = tried.into_iter().map(Some).collect();
    let mut gains = judged.gains;
    let mut changes = Vec::new();
    for (standing, at) in &order {
        let Some(one) = tried.get_mut(*at).and_then(Option::take) else {
            continue;
        };
        let mut behind: Vec<u32> = judged.behind[*at]
            .iter()
            .filter_map(|i| place(*i))
            .collect();
        behind.sort_unstable();
        let (value, accuracy) = value_in(one.result.as_ref(), row);
        changes.push(ExplainChange {
            component: one.change.component,
            what: one.change.what.to_owned(),
            of: one.change.of,
            values: one.change.values,
            id: one.id.as_ref().map(ToString::to_string),
            replications: one.replications,
            failed: one.failed,
            value,
            accuracy,
            gain: gains.get_mut(*at).and_then(Option::take),
            standing: standing.as_str().to_owned(),
            behind,
            evidence: one.change.evidence,
        });
    }
    ExplainDocument {
        base: base.id().to_string(),
        metric: row.metric.name.clone(),
        labels: LabelMap(row.labels.clone()),
        unit: row.metric.unit.clone(),
        better: better.as_str().to_owned(),
        value: row.stored_value(),
        accuracy: row.value.accuracy.clone(),
        replications: number(base.result().runs.len()),
        complete: ended == Ended::Complete,
        stop_reason: match ended {
            Ended::Complete => "all_tried",
            Ended::BudgetExhausted => "budget_exhausted",
            Ended::EventLimit => "event_limit",
            Ended::Cancelled => "cancelled",
        }
        .to_owned(),
        answer: answer.to_owned(),
        changes,
        not_tried: not_tried.entries(),
        error_rate: ExplainErrorRate {
            stated: LEVEL.alpha(),
            judged: judged.differences,
            per_difference: (judged.differences > 0)
                .then(|| LEVEL.alpha() / f64::from(judged.differences)),
            correction: "bonferroni".to_owned(),
            scope: "one_answer".to_owned(),
            assumes: judged.assumes,
        },
        taktsim_version: D::PACKAGE_VERSION.to_owned(),
    }
}

/// What the changes say together: each with its standing and its position in `gains`, and how
/// far that gain is on the good side.
fn answer(
    changes: &[(Standing, usize)],
    gains: &[Option<ExplainGain>],
    size: impl Fn(usize) -> f64,
) -> &'static str {
    let verdict = |at: usize| {
        let gain = gains.get(at).and_then(Option::as_ref);
        gain.map_or(NOT_JUDGED, |gain| gain.verdict.as_str())
    };
    let finished = || {
        changes
            .iter()
            .filter(|(standing, _)| *standing != Standing::Failed)
    };
    if finished().any(|&(_, at)| verdict(at) == "better") {
        let leading = finished().filter(|(standing, _)| *standing == Standing::Leading);
        // Some change is better, so the one that brings most is no other than a single leading
        // one.
        return if leading.count() == 1 {
            "one"
        } else {
            "several"
        };
    }
    // Of one that gains the same in every run nobody can say how sure that is, and not that it
    // does not help.
    let may_help = finished().any(|&(_, at)| verdict(at) == NOT_JUDGED && size(at) > 0.0);
    let is_judged = finished().any(|&(_, at)| verdict(at) != NOT_JUDGED);
    if !may_help && (is_judged || finished().next().is_none()) {
        "none"
    } else {
        NOT_JUDGED
    }
}

fn value_in(result: Option<&ResultDocument>, row: &Row<'_>) -> (Option<f64>, Vec<Accuracy>) {
    let rows = result
        .map(|result| rows_of(&result.metrics))
        .unwrap_or_default();
    let same = rows.iter().find(|other| other.key() == row.key());
    same.map_or((None, Vec::new()), |row| {
        (row.stored_value(), row.value.accuracy.clone())
    })
}

/// One run of a model that draws random numbers, or a gain that is the same in every run: how
/// much it varies is not known.
fn not_judged(result: &ExplainDocument) -> Option<Diagnostic> {
    (result.answer == NOT_JUDGED).then(|| {
        if result.replications < 2 {
            return Diagnostic::warning(
                "explain.not_judged",
                "no change is judged better than another: how much a value varies from run to run \
                 is unknown; run the model with several seeds and explain that experiment",
            )
            .at("--seed")
            .allowed("at least 2 seeds, better 20")
            .example("--seed 1..20");
        }
        Diagnostic::warning(
            "explain.not_judged",
            "no change is shown to gain, and one that gains is not judged: its gain is the same in \
             every run, or is known from too few, so nothing says how much it varies",
        )
    })
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use taktsim_model::parse;

    use super::*;

    /// What is left of a second is a second, and after the last one nothing is started.
    #[test]
    fn a_budget_holds_for_all_changes_together() {
        let budget = Budget {
            max_runs: None,
            max_seconds: NonZeroU64::new(3600),
        };
        let now = Instant::now();
        let seconds = |started| left(budget, started).map(|left| left.max_seconds);
        assert_eq!(seconds(now), Some(NonZeroU64::new(3600)));
        if let Some(earlier) = now.checked_sub(Duration::from_secs(3600)) {
            assert_eq!(seconds(earlier), None);
        }
        assert_eq!(left(Budget::none(), now), Some(Budget::none()));
    }

    /// What is written without quotes reads as the same value.
    #[test]
    fn a_value_reads_as_it_was() {
        for text in [
            "45s", "8 parts", "1.8%", "0s", "0.5s", "no", "Off", "null", "12", "1e3", "0x1f",
            "0o17", "1_000", "a", "b-2", "", " a", "a: b", "a, b", "it's", "ü", "-", "~", "y",
        ] {
            let value = Json::object([(text, Json::Array(vec![Json::from(text)]))]);
            let as_json = parse(&value.to_string(), Format::Json).unwrap();
            let as_yaml = parse(&flow_text(&value), Format::Yaml).unwrap();
            assert_eq!(
                format!("{:?}", decoded(&as_json)),
                format!("{:?}", decoded(&as_yaml)),
                "{text}"
            );
        }
        assert_eq!(flow_text(&Json::from("45s")), "45s");
    }

    /// The key and the entry of `{key: [entry]}`, without where they stand.
    fn decoded(node: &taktsim_model::Node) -> (String, Option<String>) {
        let taktsim_model::Value::Map(entries) = node.value() else {
            return (String::new(), None);
        };
        let taktsim_model::Value::List(list) = entries[0].value().value() else {
            return (String::new(), None);
        };
        let taktsim_model::Value::Str(text) = list[0].value() else {
            return (entries[0].key().to_owned(), None);
        };
        (entries[0].key().to_owned(), Some(text.clone()))
    }
}
