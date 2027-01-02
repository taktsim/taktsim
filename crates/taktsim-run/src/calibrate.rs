//! Fitting a model to measured data (ADR-0073): `calibrate` changes the values that the checks
//! file's `fit` names until the model is as close to the fitted periods as it comes, and judges
//! the result with new seeds, on those periods and on the ones held out.
//!
//! The search is `taktsim-calibrate`'s; here are the runs it asks for. Each is an ordinary
//! experiment of the model with other values, in a store of its own that is dropped at once, so
//! that the user's store holds no run of the search. The one that judges is kept there.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{ErrorKind, Write as _};
use std::num::{NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use taktsim_calibrate as fitting;
use taktsim_calibrate::{Answer, CalibrateError, Ended as SearchEnded, Seen};
use taktsim_components::{Domain, Registry};
use taktsim_core::ENGINE_VERSION;
use taktsim_model::{Model, WarmUp, parse_overrides};
use taktsim_stats::{mean, root_mean_square, variance};

use crate::calibration_document::{
    CalibratedCheck, CalibratedValue, CalibrationData, CalibrationDocument, CalibrationInputs,
    CalibrationRuns, ToldBy,
};
use crate::checks::{is_comparable, metric_call};
use crate::compare::{
    COMPARE, FEWEST_READINGS, ObservationSource, Part, Plant, Steering, read_stored,
};
use crate::comparison::{ComparisonDocument, HeldOut, RowEntry};
use crate::data_quality::{CheckDataRequest, DATA_QUALITY_WANTED, check_data};
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::experiment::{Budget, Ended};
use crate::explain::left;
use crate::fit::Fit;
use crate::fitted_values::{Changes, FittedModel, Shape, shape_of};
use crate::result::ResultDocument;
use crate::seeds::{self, Mode};
use crate::store::Store;
use crate::sweep::stored_id;
use crate::what_if::{row_name, rows_of};
use crate::{ModelSource, RunRequest, run_with_early_warnings};

/// How many new seeds judge a fitted model (ADR-0073 §4).
///
/// ```
/// assert_eq!(taktsim_run::JUDGING_SEEDS, 200);
/// ```
pub const JUDGING_SEEDS: u32 = 200;

/// The command in examples.
const EXAMPLE: &str = "taktsim calibrate line.yaml week.csv --checks line.checks.yaml --seed 1..20 --max-runs 5000 --max-seconds 600 --out line.fitted.yaml";

/// What [`calibrate`] is asked.
///
/// ```
/// use std::path::Path;
/// use taktsim_run::{CalibrateRequest, ModelSource, ObservationSource, RunRequest};
///
/// let request = CalibrateRequest {
///     model: ModelSource::Path(Path::new("line.yaml")),
///     observations: ObservationSource::Path(Path::new("week.csv")),
///     checks: ModelSource::Path(Path::new("line.checks.yaml")),
///     out: None,
///     run: RunRequest::new(),
/// };
/// assert!(request.run.seeds.is_empty());
/// ```
#[derive(Debug, Clone, Copy)]
pub struct CalibrateRequest<'a> {
    /// The model to fit.
    pub model: ModelSource<'a>,
    /// What the plant measured.
    pub observations: ObservationSource<'a>,
    /// The checks file, with `fit`.
    pub checks: ModelSource<'a>,
    /// The file to write the fitted model to, which must not exist.
    pub out: Option<&'a Path>,
    /// Its seeds, its budget, both parts of which are required, its threads, memory and flag to
    /// cancel. The rest is not read: no run of the search is kept, and none has a trace.
    pub run: RunRequest<'a>,
}

/// What [`calibrate`] gives.
///
/// ```
/// fn may_be_used(response: &taktsim_run::CalibrateResponse) -> bool { response.result.passed() }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CalibrateResponse {
    /// The model's name.
    pub model_name: String,
    /// The document.
    pub result: CalibrationDocument,
    /// The document as printed.
    pub text: String,
    /// The fitted model as a file, in the format of `out` or of the model that was given;
    /// `None` if nothing was judged, so that there is none to write.
    pub model: Option<String>,
    /// The file it was written to.
    pub written: Option<PathBuf>,
    /// What the caller should know.
    pub warnings: Vec<Diagnostic>,
    /// How it ended. A budget that ran out after the search still leaves no verdict.
    pub ended: Ended,
}

fn refuse(line: Diagnostic) -> Failure {
    Failure::one(FailureClass::Invalid, line)
}

fn internal(error: &CalibrateError) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.calibrate", error.to_string()),
    )
}

/// What ends the search of a command: a failure, or an error of the search itself.
enum Trouble {
    Failed(Failure),
    Search(CalibrateError),
}

impl From<CalibrateError> for Trouble {
    fn from(error: CalibrateError) -> Self {
        Self::Search(error)
    }
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl From<Trouble> for Failure {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::Failed(failure) => failure,
            Trouble::Search(error) => internal(&error),
        }
    }
}

/// Fits the model to the data, and judges what comes out.
///
/// `say` gets the progress, and the warnings of a run while it lasts.
///
/// # Errors
///
/// A [`Failure`] of class `Invalid`, before any run: for a model, checks file or file of
/// observations that [`compare`](crate::compare) or [`check_data`] would refuse; `run.no_budget`
/// without both budgets; `calibrate.no_fit`, `calibrate.warm_up_detected`,
/// `calibrate.precision`, `calibrate.too_few_seeds`, `calibrate.budget_too_small`,
/// `calibrate.data_quality` and `calibrate.out`. After the first runs `calibrate.nothing_told`
/// if no check has a value on both sides, and `calibrate.too_few_stops` for a shape. And what
/// running the model that was given fails with.
///
/// ```
/// use std::num::{NonZeroU32, NonZeroU64};
/// use taktsim_model::Format;
/// use taktsim_run::{
///     Budget, CalibrateRequest, ModelSource, ObservationSource, RunRequest, Store, calibrate,
/// };
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-calibrate-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// // The model says 60 s a part, and the plant makes 72 of them an hour.
/// let model = "format: \"1.0\"\nmodel: {name: m}\n\
///              experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 60s}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let mut csv = String::from("timestamp,entity,signal,value,unit\n");
/// for (hour, parts) in [(6, 12), (7, 13), (8, 12), (9, 11)] {
///     for minute in [10, 20, 30, 40, 50, 59] {
///         csv += &format!("2026-03-02T0{hour}:{minute}:00Z,Line,good,{parts},parts\n");
///     }
/// }
/// let checks = "format: taktsim-checks/1\nperiods: {every: 1h, count: 4}\n\
///               checks: [{metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 20%}}]\n\
///               fit: {held_out: 2, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}\n";
/// let request = CalibrateRequest {
///     model: ModelSource::Text(model, Format::Yaml),
///     observations: ObservationSource::Text(&csv),
///     checks: ModelSource::Text(checks, Format::Yaml),
///     out: None,
///     run: RunRequest {
///         budget: Budget { max_runs: NonZeroU32::new(1000), max_seconds: NonZeroU64::new(60) },
///         ..RunRequest::new()
///     },
/// };
/// let found = calibrate(&registry, &request, &store, &|_| {})?;
/// let fitted = &found.result.values[0].places[0];
/// assert_eq!(fitted.before, "1min");
/// let seconds: f64 = fitted.after.trim_end_matches('s').parse()?;
/// assert!((46.0..49.0).contains(&seconds)); // 75 parts in the mean of the first two hours
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn calibrate<D: Domain>(
    registry: &Registry<D>,
    request: &CalibrateRequest<'_>,
    store: &Store,
    say: &dyn Fn(&Diagnostic),
) -> Result<CalibrateResponse, Failure> {
    let started = Instant::now();
    let model = request
        .model
        .load(registry, &[])
        .map_err(|errors| Failure::from_load(&errors))?;
    let missing = seeds::missing_flags(request.run.budget, "a fit takes as many runs as it may");
    if !missing.is_empty() {
        return Err(Failure::new(FailureClass::Invalid, missing));
    }
    let seeds = seeds_of(registry, &model, (request.model, &request.run))?;
    if let Some(out) = request.out {
        check_out(out)?;
    }
    // It says first what is missing for a comparison with data, in its own words.
    let quality = check_data(
        registry,
        &CheckDataRequest {
            model: request.model,
            observations: request.observations,
            checks: request.checks,
        },
    )?;
    let plant = Plant::read(registry, &model, request.observations, request.checks)?;
    let Some(fit) = plant.checks.fit.clone() else {
        return Err(no_fit(request.checks));
    };
    let searched = fit.values.iter().filter(|value| value.lengths.is_none());
    let max_runs = enough_runs(request.run.budget, seeds.len(), searched.count())?;
    let wanted = fit.quality.unwrap_or(DATA_QUALITY_WANTED);
    if quality.score < wanted {
        return Err(poor_data(quality.score, wanted));
    }

    let mut runs = Runs {
        registry,
        request,
        store,
        model: &model,
        plant: &plant,
        seeds: &seeds,
        most: max_runs,
        started,
        say,
        made: 0,
        rounds: 0,
        longest: Duration::ZERO,
        stopped: None,
        rows: None,
        first: Vec::new(),
        seen: Vec::new(),
    };
    let found = Found::search(&mut runs, &fit)?;
    let judged = match found.refused(runs.stopped) {
        Some(_) => None,
        None => runs.judge(&found.changes.overrides(&found.factors, true))?,
    };
    respond(
        &runs,
        &found,
        judged.as_ref(),
        CalibrationData {
            score: quality.score,
            wanted,
            perhaps_wrong: quality
                .faults
                .into_iter()
                .filter(|fault| !fault.certain && fault.worked_on.is_none())
                .collect(),
        },
    )
}

/// The seeds of the search, in order; none for a model that draws nothing.
fn seeds_of<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    (source, run): (ModelSource<'_>, &RunRequest<'_>),
) -> Result<Vec<u64>, Failure> {
    let refuse_model = |mut line: Diagnostic| {
        line.file = file_of(source);
        refuse(line)
    };
    let document = model.document();
    let experiment = document.experiment();
    if !experiment.precision().is_empty() {
        return Err(refuse_model(
            Diagnostic::error(
                "calibrate.precision",
                "the model runs until a precision is reached, and a fit compares models on the same seeds, so their number has to stay",
            )
            .at("experiment.precision")
            .found("a precision target")
            .allowed("no `experiment.precision`, and the seeds from `--seed`")
            .example("--seed 1..20"),
        ));
    }
    match experiment.warm_up() {
        Some(WarmUp::Mser5) => {
            return Err(refuse_model(
                Diagnostic::error(
                    "calibrate.warm_up_detected",
                    "the model finds the end of its warm-up by itself, which can be another one for every value tried",
                )
                .at("experiment.warm_up")
                .found("mser5")
                .allowed("a fixed warm-up, such as the one that `taktsim run` found")
                .example("warm_up: 8h"),
            ));
        }
        Some(WarmUp::Fixed(_)) | None => {}
    }
    if !registry.draws_random(document) {
        return Ok(Vec::new());
    }
    match seeds::plan(true, run, document)? {
        Mode::List { seeds } => Ok(seeds),
        Mode::One(_) | Mode::Sequence { .. } => Err(refuse(
            Diagnostic::error(
                "calibrate.too_few_seeds",
                "with one run nothing shows how much the model varies by chance, and the fit would follow it",
            )
            .at("--seed")
            .found("one seed")
            .allowed("two seeds or more; 20 is a good start")
            .example(EXAMPLE),
        )),
    }
}

/// The runs the search may make: what the budget leaves after those that judge.
fn enough_runs(budget: Budget, seeds: usize, values: usize) -> Result<u32, Failure> {
    let max_runs = budget.max_runs.map_or(0, NonZeroU32::get);
    let per_round = u32::try_from(seeds.max(1)).unwrap_or(u32::MAX);
    let rounds = u32::try_from(values).unwrap_or(u32::MAX).saturating_add(2);
    let judging = if seeds == 0 { 1 } else { JUDGING_SEEDS };
    let least = per_round.saturating_mul(rounds).saturating_add(judging);
    if max_runs < least {
        return Err(refuse(
            Diagnostic::error(
                "calibrate.budget_too_small",
                format!(
                    "{max_runs} runs are not enough: {judging} judge the fitted model, and a single round of the search takes {per_round} for each of {rounds} sets of values"
                ),
            )
            .at("--max-runs")
            .found(max_runs.to_string())
            .allowed(format!("at least {least}; most fits take ten rounds or fewer"))
            .example(format!(
                "--max-runs {}",
                per_round.saturating_mul(rounds).saturating_mul(10).saturating_add(judging)
            )),
        ));
    }
    Ok(max_runs - judging)
}

fn no_fit(checks: ModelSource<'_>) -> Failure {
    let mut line = Diagnostic::error(
        "calibrate.no_fit",
        "the checks file does not say what may change",
    )
    .at("fit")
    .found("nothing")
    .allowed(
        "`fit` with `held_out`, the number of periods kept back to judge the fit, and `values`",
    )
    .example("fit: {held_out: 5, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}");
    line.file = file_of(checks);
    refuse(line)
}

/// The file to change, for an error that names a key in it.
fn file_of(source: ModelSource<'_>) -> Option<String> {
    match source {
        ModelSource::Path(path) => Some(path.display().to_string()),
        ModelSource::Text(..) => None,
    }
}

fn poor_data(score: f64, wanted: f64) -> Failure {
    let percent = |share: f64| format!("{:.1}%", share * 100.0);
    refuse(
        Diagnostic::error(
            "calibrate.data_quality",
            format!(
                "only {} of the data can be used, and {} are wanted: the model would be fitted to their faults; `taktsim check-data` names each one",
                percent(score),
                percent(wanted)
            ),
        )
        .at("fit.quality")
        .found(percent(score))
        .allowed(format!("at least {}", percent(wanted)))
        .example("taktsim check-data line.yaml week.csv --checks line.checks.yaml"),
    )
}

/// Refuses a file that exists, or cannot be written, before any run.
fn check_out(out: &Path) -> Result<(), Failure> {
    let line = |message: String| {
        Diagnostic::error("calibrate.out", message)
            .at("--out")
            .found(out.display().to_string())
    };
    if taktsim_model::Format::from_path(out).is_none() {
        return Err(refuse(
            line("the name does not say how to write the model".to_owned())
                .allowed("a name that ends in .yaml, .yml or .json")
                .example("--out line.fitted.yaml"),
        ));
    }
    if out.symlink_metadata().is_ok() {
        return Err(refuse(out_exists(out)));
    }
    let folder = out.parent().filter(|folder| !folder.as_os_str().is_empty());
    if folder.is_some_and(|folder| !folder.is_dir()) {
        return Err(refuse(
            line("its folder does not exist".to_owned())
                .allowed("a file in a folder that exists")
                .example("--out line.fitted.yaml"),
        ));
    }
    Ok(())
}

fn out_exists(out: &Path) -> Diagnostic {
    Diagnostic::error(
        "calibrate.out",
        "the file exists, and a fitted model never replaces one",
    )
    .at("--out")
    .found(out.display().to_string())
    .allowed("the name of a new file")
    .example("--out line.fitted-2.yaml")
}

/// Writes the model to a new file.
fn write_out(out: &Path, text: &str) -> Result<(), Failure> {
    let made = File::options().write(true).create_new(true).open(out);
    let written = made.and_then(|mut file| file.write_all(text.as_bytes()));
    written.map_err(|error| {
        if error.kind() == ErrorKind::AlreadyExists {
            return refuse(out_exists(out));
        }
        crate::store::io_failure("calibrate.write", out, &error)
    })
}

/// Why a search was stopped from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stopped {
    Budget,
    Cancelled,
}

/// The mean and the variance of every row of some metrics, over the runs of one set of values.
type Rows = BTreeMap<(String, String), (f64, f64)>;

/// The runs of a calibration.
struct Runs<'a, D: Domain> {
    registry: &'a Registry<D>,
    request: &'a CalibrateRequest<'a>,
    store: &'a Store,
    model: &'a Model,
    plant: &'a Plant,
    seeds: &'a [u64],
    /// The most runs of the search.
    most: u32,
    started: Instant,
    say: &'a dyn Fn(&Diagnostic),
    made: u32,
    rounds: u32,
    /// The longest that one set of values took.
    longest: Duration,
    stopped: Option<Stopped>,
    /// Which values steer: those with a value on both sides in the model as it is.
    rows: Option<Vec<(usize, RowEntry)>>,
    /// The checks of the model as it is.
    first: Vec<(Steering, fitting::Check)>,
    /// What each answer to the search had of the other metrics.
    seen: Vec<Rows>,
}

impl<D: Domain> Runs<'_, D> {
    fn per_round(&self) -> u32 {
        u32::try_from(self.seeds.len().max(1)).unwrap_or(u32::MAX)
    }

    /// Whether another set of values can be run, with the time the judging runs need left.
    fn may_go_on(&mut self) -> bool {
        let cancelled = |flag: &AtomicBool| flag.load(Ordering::Relaxed);
        if self.request.run.cancel.is_some_and(cancelled) {
            self.stopped = Some(Stopped::Cancelled);
            return false;
        }
        let judging = if self.seeds.is_empty() {
            1
        } else {
            JUDGING_SEEDS
        };
        let times = judging.div_ceil(self.per_round()).saturating_add(1);
        let needed = self.longest.saturating_mul(times);
        let seconds = self
            .request
            .run
            .budget
            .max_seconds
            .map_or(0, NonZeroU64::get);
        let enough = self.made.saturating_add(self.per_round()) <= self.most
            && self.started.elapsed().saturating_add(needed) < Duration::from_secs(seconds);
        if !enough {
            self.stopped = Some(Stopped::Budget);
        }
        enough
    }

    /// Runs the model with `overrides` on the seeds of the search. `None` if it was stopped, in
    /// or before it; [`Err`] as the run fails.
    fn result(&mut self, overrides: &[String]) -> Result<Option<ResultDocument>, Failure> {
        if !self.may_go_on() {
            return Ok(None);
        }
        let overrides = parse_overrides(overrides).map_err(|e| Failure::from_load(&e))?;
        let Some(budget) = left(self.request.run.budget, self.started) else {
            self.stopped = Some(Stopped::Budget);
            return Ok(None);
        };
        let since = Instant::now();
        let place = self.store.begin()?;
        let scratch = Store::open(place.dir())?;
        let run = RunRequest {
            seeds: self.seeds,
            budget,
            threads: self.request.run.threads,
            max_memory_mib: self.request.run.max_memory_mib,
            cancel: self.request.run.cancel,
            overrides: &overrides,
            no_traces: true,
            ..RunRequest::new()
        };
        let ran =
            run_with_early_warnings(self.registry, self.request.model, &run, &scratch, &|_| {})?;
        self.made = self.made.saturating_add(self.per_round());
        self.rounds = self.rounds.saturating_add(1);
        self.longest = self.longest.max(since.elapsed());
        self.stopped = match ran.ended {
            Ended::Complete => None,
            Ended::BudgetExhausted | Ended::EventLimit => Some(Stopped::Budget),
            Ended::Cancelled => Some(Stopped::Cancelled),
        };
        Ok(self.stopped.is_none().then_some(ran.result))
    }

    fn steering(&self, result: &ResultDocument) -> Result<Vec<Steering>, Failure> {
        let document = self.model.document();
        self.plant.steering::<D>(document, result, Part::Fitted)
    }

    /// The model as it is: which values steer, and how far off they are.
    fn start(&mut self, result: &ResultDocument) -> Result<(), Failure> {
        let values = self.steering(result)?;
        self.first = values
            .into_iter()
            .filter_map(|value| {
                let check = fitting::Check::new(&value.simulated, &value.measured).ok()?;
                Some((value, check))
            })
            .collect();
        if self.first.is_empty() {
            return Err(refuse(
                Diagnostic::error(
                    "calibrate.nothing_told",
                    "no check has both a value of the model and one of the fitted periods, so nothing says where to go",
                )
                .at("checks")
                .found("no value on both sides")
                .allowed(format!(
                    "at least one check that `taktsim compare` can judge; those of events and states need {FEWEST_READINGS} rows in the fitted periods"
                ))
                .example("taktsim check-data line.yaml week.csv --checks line.checks.yaml"),
            ));
        }
        let rows = self.first.iter().map(|(v, _)| (v.check, v.row.clone()));
        self.rows = Some(rows.collect());
        Ok(())
    }

    /// The checks with another set of values; `None` if one of them has no value now.
    fn checks(&self, result: &ResultDocument) -> Result<Option<Vec<fitting::Check>>, Failure> {
        let values = self.steering(result)?;
        let of = |(check, row): &(usize, RowEntry)| {
            let value = values.iter().find(|v| v.check == *check && v.row == *row)?;
            fitting::Check::new(&value.simulated, &value.measured).ok()
        };
        Ok(self.rows.iter().flatten().map(of).collect())
    }

    /// An answer to the search.
    fn answer(&mut self, overrides: &[String], components: &[&str]) -> Result<Answer, Trouble> {
        let ran = self.result(overrides);
        let result = match ran {
            Ok(Some(result)) => Some(result),
            Ok(None) => return Ok(Answer::Stop),
            // A model that does not load or run with these values, such as scrap and rework
            // above 100 % together or a line that stands still: the search looks elsewhere.
            Err(failure) => match failure.class {
                FailureClass::Invalid | FailureClass::RunFailed if self.rows.is_some() => None,
                FailureClass::Invalid
                | FailureClass::RunFailed
                | FailureClass::Io
                | FailureClass::Internal => return Err(failure.into()),
            },
        };
        let Some(result) = result else {
            self.seen.push(Rows::new());
            return Ok(Answer::NoValue);
        };
        if self.rows.is_none() {
            self.start(&result)?;
        }
        self.seen.push(self.other_rows(&result, components));
        let Some(checks) = self.checks(&result)? else {
            return Ok(Answer::NoValue);
        };
        let squares: f64 = checks.iter().map(|c| c.score() * c.score()).sum();
        let count = f64::from(u32::try_from(checks.len()).unwrap_or(u32::MAX));
        (self.say)(&Diagnostic::progress(
            "calibrate.runs",
            format!(
                "{} of {} runs: on average {:.1} standard errors from the data",
                self.made,
                self.most,
                (squares / count).sqrt()
            ),
        ));
        Ok(Answer::Checks(checks))
    }

    /// The rows of `components` that data could check and no check does.
    fn other_rows(&self, result: &ResultDocument, components: &[&str]) -> Rows {
        let checked = |name: &str| self.plant.checks.list.iter().any(|c| c.metric == name);
        let wanted = |name: &str| {
            !checked(name)
                && metric_call(name).is_some_and(|(kpi, of)| {
                    of.iter().any(|id| components.contains(&id.as_str()))
                        && self
                            .registry
                            .kpis()
                            .any(|(name, _, k)| name == kpi && is_comparable(k))
                })
        };
        rows_of(&result.metrics)
            .iter()
            .filter(|row| wanted(&row.metric.name))
            .filter_map(|row| {
                let values: Option<Vec<f64>> = row.values().ok()?.into_iter().collect();
                let values = values?;
                let spread = variance(&values).unwrap_or(0.0);
                let key = (row.metric.name.clone(), row_name(row));
                Some((key, (mean(&values)?, spread)))
            })
            .collect()
    }

    /// Runs the fitted model with new seeds, kept in the user's store, and compares it with both
    /// parts. `None` if it was stopped.
    fn judge(&mut self, overrides: &[String]) -> Result<Option<Judged>, Failure> {
        let parsed = parse_overrides(overrides).map_err(|e| Failure::from_load(&e))?;
        let Some(budget) = left(self.request.run.budget, self.started) else {
            self.stopped = Some(Stopped::Budget);
            return Ok(None);
        };
        let seeds: Vec<u64> = match self.seeds.last() {
            Some(last) => {
                let last_new = last.saturating_add(u64::from(JUDGING_SEEDS));
                seeds::check_seed(last_new)?;
                (last + 1..=last_new).collect()
            }
            None => Vec::new(),
        };
        let run = RunRequest {
            seeds: &seeds,
            budget,
            threads: self.request.run.threads,
            max_memory_mib: self.request.run.max_memory_mib,
            cancel: self.request.run.cancel,
            overrides: &parsed,
            no_traces: true,
            ..RunRequest::new()
        };
        let ran = run_with_early_warnings(
            self.registry,
            self.request.model,
            &run,
            self.store,
            self.say,
        )?;
        self.stopped = match ran.ended {
            Ended::Complete => None,
            Ended::BudgetExhausted | Ended::EventLimit => Some(Stopped::Budget),
            Ended::Cancelled => Some(Stopped::Cancelled),
        };
        let Some(id) = stored_id(&ran.result).filter(|_| self.stopped.is_none()) else {
            return Ok(None);
        };
        let stored = read_stored(self.registry, self.store, &id, &COMPARE)?;
        let compared = |part| self.plant.compare::<D>(&stored, &id, part);
        Ok(Some(Judged {
            fitted: compared(Part::Fitted)?.result,
            held_out: compared(Part::HeldOut)?.result,
            id: id.to_string(),
            runs: stored.replications,
            first_seed: seeds.first().copied(),
            model: stored.model,
        }))
    }
}

/// The fitted model, run with new seeds and compared.
struct Judged {
    fitted: ComparisonDocument,
    held_out: ComparisonDocument,
    id: String,
    runs: u32,
    first_seed: Option<u64>,
    model: Model,
}

/// What the search found.
struct Found {
    fit: Fit,
    changes: Changes,
    /// One per value of the checks file, the shapes included.
    factors: Vec<f64>,
    shapes: BTreeMap<usize, Shape>,
    /// Which value each factor of the search is.
    searched: Vec<usize>,
    search: fitting::Fitted,
}

impl Found {
    fn search<D: Domain>(runs: &mut Runs<'_, D>, fit: &Fit) -> Result<Self, Failure> {
        let changes = Changes::of(fit);
        let mut factors = vec![1.0; fit.values.len()];
        let mut shapes = BTreeMap::new();
        if fit.values.iter().any(|value| value.lengths.is_some()) {
            // The model as it is, which also says where its periods are.
            let Some(result) = runs.result(&[])? else {
                return Err(stopped_at_once());
            };
            runs.start(&result)?;
            for (i, value) in fit.values.iter().enumerate() {
                let Some(check) = value.lengths else { continue };
                let document = runs.model.document();
                let plant = runs.plant;
                let lengths = plant.stop_lengths::<D>(check, document, &result, Part::Fitted)?;
                let shape = shape_of(value, &lengths).map_err(|line| refuse(*line))?;
                factors[i] = shape.factor;
                shapes.insert(i, shape);
            }
        }
        let searched: Vec<usize> = (0..fit.values.len())
            .filter(|i| !shapes.contains_key(i))
            .collect();
        let bounds = searched
            .iter()
            .map(|&i| changes.bounds(i))
            .collect::<Result<Vec<_>, CalibrateError>>()
            .map_err(|e| internal(&e))?;
        let places = searched.iter().flat_map(|&i| &fit.values[i].places);
        let components: Vec<&str> = places.map(|place| place.component.as_str()).collect();
        let search = fitting::search(&bounds, |tried| {
            for (&i, &factor) in searched.iter().zip(tried) {
                factors[i] = factor;
            }
            runs.answer(&changes.overrides(&factors, false), &components)
        });
        let search = match search {
            Ok(search) => search,
            Err(Trouble::Search(CalibrateError::NoStart)) => return Err(stopped_at_once()),
            Err(trouble) => return Err(trouble.into()),
        };
        for (&i, &factor) in searched.iter().zip(search.factors()) {
            factors[i] = factor;
        }
        Ok(Self {
            fit: fit.clone(),
            changes,
            factors,
            shapes,
            searched,
            search,
        })
    }

    /// How the search ended, in a word of the document.
    fn ended(&self, stopped: Option<Stopped>) -> &'static str {
        match (self.search.ended(), stopped) {
            (SearchEnded::Settled, _) => "settled",
            (SearchEnded::NoBetterStep, _) => "no_better_step",
            (SearchEnded::Stopped, Some(Stopped::Budget)) => "budget",
            (SearchEnded::Stopped, Some(Stopped::Cancelled)) => "cancelled",
            (SearchEnded::Stopped, None) => "not_settled",
        }
    }

    /// Why nothing can be judged, if so.
    fn refused(&self, stopped: Option<Stopped>) -> Option<&'static str> {
        match self.ended(stopped) {
            word @ ("budget" | "cancelled" | "not_settled") => Some(word),
            _ => (!self.search.not_told().is_empty()).then_some("not_told_apart"),
        }
    }

    /// For each factor of the search that is not told, a metric that would tell it: the one that
    /// tells most of them, and that one best.
    fn would_tell(&self, seen: &[Rows], periods: f64, seeds: f64) -> Vec<Option<String>> {
        let none = vec![None; self.searched.len()];
        let Some(sure) = self.search.certainty() else {
            return none;
        };
        let untold: Vec<usize> = (0..self.searched.len())
            .filter(|&i| sure.growth()[i] > fitting::MOST_GROWTH)
            .collect();
        let Some(Seen { from, .. }) = sure.seen().iter().flatten().next() else {
            return none;
        };
        let at = |evaluation: u32| seen.get(usize::try_from(evaluation).ok()?);
        let Some(here) = at(*from).filter(|_| !untold.is_empty()) else {
            return none;
        };
        // One more check per row: how it changes with each factor, in its standard errors, if the
        // plant varied as the model does.
        let mut metrics: BTreeMap<&str, Vec<Vec<f64>>> = BTreeMap::new();
        for (key, &(value, spread)) in here {
            let error = (spread * (1.0 / seeds + 1.0 / periods)).sqrt();
            let change = |seen: &Option<Seen>| -> Option<f64> {
                let seen = (*seen)?;
                let (there, _) = at(seen.to)?.get(key)?;
                Some((there - value) / seen.moved / error)
            };
            let row: Option<Vec<f64>> = sure.seen().iter().map(change).collect();
            if let Some(row) = row.filter(|row| error > 0.0 && row.iter().all(|x| x.is_finite())) {
                metrics.entry(&key.0).or_default().push(row);
            }
        }
        let growths: Vec<(&str, Vec<f64>)> = metrics
            .into_iter()
            .map(|(name, rows)| (name, sure.growth_with(&rows)))
            .collect();
        let told = |growth: &[f64]| {
            untold
                .iter()
                .filter(|&&i| growth[i] <= fitting::MOST_GROWTH)
                .count()
        };
        let best = |i: usize| {
            let telling = growths
                .iter()
                .filter(|(_, growth)| growth[i] <= fitting::MOST_GROWTH);
            let first = telling.reduce(|a, b| {
                let better = told(&b.1)
                    .cmp(&told(&a.1))
                    .then(a.1[i].total_cmp(&b.1[i]))
                    .is_gt();
                if better { b } else { a }
            });
            first.map(|(name, _)| (*name).to_owned())
        };
        (0..self.searched.len())
            .map(|i| untold.contains(&i).then(|| best(i)).flatten())
            .collect()
    }

    /// What each check says before and after.
    fn checks<D: Domain>(&self, runs: &Runs<'_, D>) -> Vec<CalibratedCheck> {
        let checks = runs.first.iter().zip(self.search.checks());
        checks
            .map(|((value, before), after)| {
                let simulated = value
                    .simulated
                    .iter()
                    .copied()
                    .flatten()
                    .collect::<Vec<_>>();
                let before_mean = mean(&simulated).unwrap_or(f64::NAN);
                // The measured mean of a check with shifts moves with the model, and the mean of
                // the gap does not.
                let measured = before_mean - before.gap();
                CalibratedCheck {
                    metric: runs.plant.checks.list[value.check].metric.clone(),
                    row: value.row.clone(),
                    unit: value.unit.clone(),
                    measured,
                    before: before_mean,
                    score_before: before.score_in_compare(),
                    after: measured + after.gap(),
                    score_after: after.score_in_compare(),
                }
            })
            .collect()
    }

    fn values<D: Domain>(&self, runs: &Runs<'_, D>) -> Vec<CalibratedValue> {
        let periods = f64::from(u32::try_from(self.fit.fitted.len()).unwrap_or(u32::MAX));
        let would_tell = self.would_tell(&runs.seen, periods, f64::from(runs.per_round()));
        let told_by = |check: usize, row: RowEntry| ToldBy {
            metric: runs.plant.checks.list[check].metric.clone(),
            row,
        };
        let value = |(i, fitted): (usize, &crate::fit::Fitted)| {
            let factor = self.factors[i];
            let within = vec![fitted.within.0, fitted.within.1];
            if let Some(shape) = self.shapes.get(&i) {
                let (from, to) = shape.interval;
                let check = fitted.lengths.unwrap_or_default();
                let steering = runs.first.iter().find(|(value, _)| value.check == check);
                return CalibratedValue {
                    places: self.changes.places(i, &self.factors, Some(shape.interval)),
                    factor,
                    within,
                    interval: Some(vec![from, to]),
                    told: true,
                    reaches_limit: from <= fitted.within.0 || to >= fitted.within.1,
                    growth: None,
                    told_by: steering.map(|(value, _)| told_by(check, value.row.clone())),
                    from_lengths: Some(shape.count),
                    would_tell: None,
                };
            }
            let s = self.searched.iter().position(|&of| of == i);
            let s = s.unwrap_or_default();
            let sure = self.search.certainty();
            let interval = sure
                .map(|sure| sure.intervals()[s])
                .filter(|(from, to)| *from > 0.0 && to.is_finite());
            CalibratedValue {
                places: self.changes.places(i, &self.factors, interval),
                factor,
                within,
                interval: interval.map(|(from, to)| vec![from, to]),
                told: !self.search.not_told().contains(&s),
                reaches_limit: self.search.at_bound()[s],
                growth: sure
                    .map(|sure| sure.growth()[s])
                    .filter(|growth| growth.is_finite()),
                told_by: sure.and_then(|sure| sure.told_by()[s]).and_then(|check| {
                    let (value, _) = runs.first.get(check)?;
                    Some(told_by(value.check, value.row.clone()))
                }),
                from_lengths: None,
                would_tell: would_tell[s].clone(),
            }
        };
        self.fit.values.iter().enumerate().map(value).collect()
    }
}

/// The score of a model, over the checks that have one.
fn score(scores: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    root_mean_square(&scores.flatten().collect::<Vec<f64>>())
}

/// The model as it is was not run to its end: nothing at all is known.
fn stopped_at_once() -> Failure {
    refuse(
        Diagnostic::error(
            "calibrate.budget_too_small",
            "the model as it is was not run to the end in the time there was, so nothing could be compared",
        )
        .at("--max-seconds")
        .found("less than one round of runs takes")
        .allowed("time for the runs of some ten rounds; `taktsim run` shows how long one takes")
        .example("--max-seconds 600"),
    )
}

/// The verdict and its reason (ADR-0073 §4), once the fitted model is compared.
fn verdict(judged: &Judged, values: &[CalibratedValue]) -> (&'static str, Option<String>) {
    let both = [&judged.fitted, &judged.held_out];
    let failed = |word: &str| {
        both.iter().any(|document| {
            document
                .failed_because
                .iter()
                .any(|because| because == word)
        })
    };
    if failed("differs") {
        return ("rejected", Some("differs".to_owned()));
    }
    let other = both.iter().flat_map(|d| &d.failed_because).next();
    if let Some(other) = other {
        return ("cannot_tell_yet", Some(other.clone()));
    }
    if values.iter().any(|value| value.reaches_limit) {
        return ("partially_calibrated", Some("at_bound".to_owned()));
    }
    if both
        .iter()
        .any(|document| document.counts.cannot_tell_yet > 0)
    {
        return ("partially_calibrated", Some("not_shown_within".to_owned()));
    }
    ("calibrated", None)
}

fn respond<D: Domain>(
    runs: &Runs<'_, D>,
    found: &Found,
    judged: Option<&Judged>,
    data: CalibrationData,
) -> Result<CalibrateResponse, Failure> {
    let request = runs.request;
    let values = found.values(runs);
    let refused = found.refused(runs.stopped);
    let (word, reason) = match (judged, refused) {
        (Some(judged), _) => verdict(judged, &values),
        (None, Some(reason)) => ("cannot_tell_yet", Some(reason.to_owned())),
        (None, None) => {
            let reason = match runs.stopped {
                Some(Stopped::Cancelled) => "cancelled",
                Some(Stopped::Budget) | None => "budget",
            };
            ("cannot_tell_yet", Some(reason.to_owned()))
        }
    };
    let model = match judged {
        Some(judged) => {
            let fitted = FittedModel {
                given: request.model,
                out: request.out,
                changes: &found.changes,
                factors: &found.factors,
                judged: &judged.model,
            };
            Some(fitted.text(runs.registry)?)
        }
        None => None,
    };
    let mut written = None;
    if let (Some(out), Some(text)) = (request.out, &model) {
        write_out(out, text)?;
        written = Some(out.to_owned());
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let checks = found.checks(runs);
    let result = CalibrationDocument {
        verdict: word.to_owned(),
        reason,
        search_ended: found.ended(runs.stopped).to_owned(),
        values,
        score_before: score(checks.iter().map(|check| check.score_before)),
        score_after: score(checks.iter().map(|check| check.score_after)),
        checks,
        periods: HeldOut {
            fitted: count(found.fit.fitted.len()),
            held_out: count(found.fit.held_out.len()),
            judged: "held_out".to_owned(),
        },
        experiment: judged.map(|judged| judged.id.clone()),
        data,
        runs: CalibrationRuns {
            seeds: runs.seeds.to_vec(),
            rounds_of_runs: runs.rounds,
            search: runs.made,
            judging: judged.map_or(0, |judged| judged.runs),
            first_judging_seed: judged.and_then(|judged| judged.first_seed),
        },
        inputs: CalibrationInputs {
            system_hash: runs.model.system_hash().to_string(),
            fitted_system_hash: judged.map(|judged| judged.model.system_hash().to_string()),
            observations: runs.plant.data_sha256(),
            checks_file: runs.plant.checks_sha256(),
        },
        engine_version: ENGINE_VERSION.to_owned(),
        taktsim_version: D::PACKAGE_VERSION.to_owned(),
        fitted_periods: judged.map(|judged| judged.fitted.clone()),
        held_out_periods: judged.map(|judged| judged.held_out.clone()),
    };
    Ok(CalibrateResponse {
        model_name: runs.model.document().model().name().to_owned(),
        text: result.to_text(),
        ended: match result.reason.as_deref() {
            Some("budget") => Ended::BudgetExhausted,
            Some("cancelled") => Ended::Cancelled,
            _ => Ended::Complete,
        },
        result,
        model,
        written,
        warnings: Vec::new(),
    })
}
