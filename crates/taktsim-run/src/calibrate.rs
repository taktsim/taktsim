//! Fitting a model to measured data (ADR-0073): `calibrate` changes the values that the checks
//! file's `fit` names until the model is as close to the fitted periods as it comes, and judges
//! the result with new seeds, on those periods and on the ones held out.
//!
//! The search is `taktsim-calibrate`'s; here are the runs it asks for. Each is an ordinary
//! experiment of the model with other values, in a store of its own that is dropped at once, so
//! that the user's store holds no run of the search. The one that judges is kept there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{ErrorKind, Write as _};
use std::num::{NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use taktsim_calibrate as fitting;
use taktsim_calibrate::{Answer, CalibrateError, Ended as SearchEnded, Seen};
use taktsim_components::{Domain, Kpi, Registry};
use taktsim_core::ENGINE_VERSION;
use taktsim_model::{Format, Model, WarmUp, parse_overrides};
use taktsim_stats::{mean, root_mean_square, variance};
use taktsim_units::instant::Date;

use crate::calibration_document::{
    CalibratedCheck, CalibratedValue, CalibrationData, CalibrationDocument, CalibrationInputs,
    CalibrationPeriods, CalibrationRuns, ToldBy,
};
use crate::certificate::{Certificate, DRIFT, certificate_file, drifted};
use crate::checks::{Checks, Periods, metric_call, metric_to_check, selector};
use crate::compare::{
    COMPARE, FEWEST_READINGS, ObservationSource, Part, Plant, Steering, read_stored,
};
use crate::comparison::{ComparisonDocument, RowEntry};
use crate::data_quality::{CheckDataRequest, check_data, worst};
use crate::data_quality_document::{DataFault, DataQualityDocument};
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::experiment::{Budget, Ended};
use crate::explain::left;
use crate::fit::Fit;
use crate::fitted_values::{Changes, FittedModel, Shape, shape_of};
use crate::result::ResultDocument;
use crate::seeds::{self, Mode};
use crate::store::Store;
use crate::sweep::stored_id;
use crate::text::numbers::percent_rounded;
use crate::text::share_below;
use crate::what_if::{row_name, rows_of};
use crate::{ModelSource, RunRequest, run_with_early_warnings};

/// How many new seeds judge a fitted model (ADR-0073 §4).
///
/// ```
/// assert_eq!(taktsim_run::JUDGING_SEEDS, 200);
/// ```
pub const JUDGING_SEEDS: u32 = 200;

/// How many periods without a row a refusal names.
const QUIET_NAMED: usize = 5;

/// The command in examples.
const EXAMPLE: &str = "taktsim calibrate line.yaml week.csv --checks line.checks.yaml --seed 1..20 --max-runs 5000 --max-seconds 600 --out line.fitted.yaml";

/// What [`calibrate`] is asked.
///
/// ```
/// use std::path::Path;
/// use taktsim_run::{CalibrateRequest, ModelSource, ObservationSource, RunRequest};
/// use taktsim_units::instant::Date;
///
/// let request = CalibrateRequest {
///     model: ModelSource::Path(Path::new("line.yaml")),
///     observations: ObservationSource::Path(Path::new("week.csv")),
///     checks: ModelSource::Path(Path::new("line.checks.yaml")),
///     out: None,
///     date: Date::from_days_since_epoch(20_000),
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
    /// The day it is, for the certificate; nothing else depends on it.
    pub date: Date,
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
    /// How the model was fitted and judged; `None` for one that was not judged or is rejected.
    pub certificate: Option<Certificate>,
    /// The file it was written to, beside the model.
    pub certificate_written: Option<PathBuf>,
    /// Why it or its certificate could not be written, if so: nothing else is lost.
    pub not_written: Option<Failure>,
    /// The command that shows all of the comparison with the periods kept back; `None` if
    /// nothing was judged, or the data or the checks were no files.
    pub compare: Option<String>,
    /// What the caller should know: `calibrate.written_anew` if the file is not the text that
    /// was given with other numbers, `calibrate.drifted` for each value that is far from the fit
    /// before.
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
/// `calibrate.precision`, `calibrate.recorded`, `calibrate.too_few_seeds`, `calibrate.budget_too_small`,
/// `calibrate.data_quality`, `calibrate.quiet_periods` and `calibrate.out`. After the first runs `calibrate.nothing_told`
/// if no check has a value on both sides, and `calibrate.too_few_stops` for a shape. And what
/// running the model that was given fails with.
///
/// ```
/// use std::num::{NonZeroU32, NonZeroU64};
/// use taktsim_model::Format;
/// use taktsim_run::{
///     Budget, CalibrateRequest, ModelSource, ObservationSource, RunRequest, Store, calibrate,
/// };
/// use taktsim_units::instant::Date;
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
///     date: Date::from_days_since_epoch(20_000),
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
    // Read once: a file saved while the search runs must not get into it.
    let text = match request.model {
        ModelSource::Path(path) => std::fs::read_to_string(path).ok(),
        ModelSource::Text(text, _) => Some(text.to_owned()),
    };
    let model = request
        .model
        .load(registry, &[])
        .map_err(|errors| Failure::from_load(&errors))?;
    let missing = seeds::missing_flags(request.run.budget, "a fit takes as many runs as it may");
    if !missing.is_empty() {
        return Err(Failure::new(FailureClass::Invalid, missing));
    }
    let seeds = seeds_of(registry, &model, (request.model, &request.run))?;
    if let Some(last) = seeds.last() {
        judging_seeds(*last)?;
    }
    if let Some(out) = request.out {
        check_out(out)?;
    }
    // It says first what is missing for a comparison with data, in its own words.
    let quality = check_data(
        registry,
        &CheckDataRequest {
            model: ModelSource::Text(model.canonical_json(), Format::Json),
            observations: request.observations,
            checks: request.checks,
        },
    )
    .map_err(|mut failure| {
        for line in &mut failure.diagnostics {
            if line.type_name == "check_data.no_start" {
                line.file = file_of(request.model);
            }
        }
        failure
    })?;
    let plant = Plant::read(registry, &model, request.observations, request.checks)?;
    let Some(fit) = plant.checks.fit.clone() else {
        return Err(no_fit(request.checks));
    };
    let searched = fit.values.iter().filter(|value| value.lengths.is_none());
    let max_runs = enough_runs(request.run.budget, seeds.len(), searched.count())?;
    let enough = enough_data(&quality, fit.quality)?;
    no_quiet_periods(&quality, &plant.checks, request.checks)?;

    // One that cannot be read says nothing of a drift, and `run` warns about it.
    let before = match request.model {
        ModelSource::Path(path) => Certificate::beside(path).ok().flatten(),
        ModelSource::Text(..) => None,
    };

    let mut runs = Runs {
        registry,
        request,
        store,
        model: &model,
        given: text.as_deref().map(|text| (text, format_of(request.model))),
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
        before,
        seen: Vec::new(),
    };
    let found = Found::search(&mut runs, &fit)?;
    let judged = match found.refused(runs.stopped) {
        Some(_) => None,
        None => runs.judge(&found.changes.overrides(&found.factors, true))?,
    };
    Ok(respond(
        &runs,
        &found,
        judged.as_ref(),
        CalibrationData {
            score: enough.0,
            wanted: enough.1,
            perhaps_wrong: quality
                .faults
                .into_iter()
                .filter(|fault| !fault.certain && fault.worked_on.is_none())
                .collect(),
        },
    ))
}

/// How the model is written: as the name of its file says, or else as YAML.
fn format_of(source: ModelSource<'_>) -> Format {
    match source {
        ModelSource::Path(path) => Format::from_path(path).unwrap_or(Format::Yaml),
        ModelSource::Text(_, format) => format,
    }
}

/// The seeds that judge the fitted model: those after `last`, the highest of the search.
fn judging_seeds(last: u64) -> Result<Vec<u64>, Failure> {
    let last_new = last.saturating_add(u64::from(JUDGING_SEEDS));
    seeds::check_seed(last_new).map_err(|mut failure| {
        for line in &mut failure.diagnostics {
            line.message = format!(
                "{}; the {JUDGING_SEEDS} seeds after the highest judge the fitted model",
                line.message
            );
        }
        failure
    })?;
    Ok((last + 1..=last_new).collect())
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
    if let Some(entry) = document.recorded().first() {
        return Err(refuse_model(
            Diagnostic::error(
                "calibrate.recorded",
                "the model has `recorded` stops, which are those of certain days, and a fit is for the stops that the model draws",
            )
            .at("recorded")
            .found(format!("an entry for `{}`", entry.at().id()))
            .allowed("a model without `recorded`, or an empty one")
            .example("[]"),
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

/// The score of the data and the least that is enough, of the check that lacks the most;
/// an error if it is not enough.
fn enough_data(data: &DataQualityDocument, quality: Option<f64>) -> Result<(f64, f64), Failure> {
    let Some(check) = worst(&data.checks, quality) else {
        return Ok((data.score, data.wanted));
    };
    let (score, wanted) = (check.score, quality.unwrap_or(check.wanted));
    if score >= wanted {
        return Ok((score, wanted));
    }
    let (left, needed) = (share_below(score, wanted), percent_rounded(wanted));
    Err(refuse(
        Diagnostic::error(
            "calibrate.data_quality",
            format!(
                "only {left} of the data of {} can be used, and {needed} is needed: the model would be fitted to their faults; `taktsim check-data` names each one",
                check.metric
            ),
        )
        .at("fit.quality")
        .found(left)
        .allowed(format!("at least {needed}"))
        .example("taktsim check-data line.yaml week.csv --checks line.checks.yaml"),
    ))
}

/// Refuses periods without any row where stops are counted. `compare` leaves them out, as it
/// does a holiday, so a day that was good because nothing stopped would be missing, and the
/// model would be given too many stops.
fn no_quiet_periods(
    data: &DataQualityDocument,
    checks: &Checks,
    source: ModelSource<'_>,
) -> Result<(), Failure> {
    let quiet: Vec<&DataFault> = data
        .faults
        .iter()
        .filter(|fault| fault.kind == "quiet_period")
        .collect();
    if quiet.is_empty() || !checks.list.iter().any(|check| check.kpi == Kpi::Stops) {
        return Ok(());
    }
    let mut named: Vec<String> = quiet
        .iter()
        .take(QUIET_NAMED)
        .filter_map(|fault| Some(format!("{} (from {})", fault.period?, fault.from.as_ref()?)))
        .collect();
    let counted = data.counts.iter().find(|one| one.kind == "quiet_period");
    let all = counted.map_or(quiet.len(), |one| {
        usize::try_from(one.count).unwrap_or(usize::MAX)
    });
    if all > named.len() {
        named.push(format!("and {} more", all - named.len()));
    }
    let named = named.join(", ");
    let mut line = Diagnostic::error(
        "calibrate.quiet_periods",
        format!(
            "no check has a row in period {named}: a day without a stop looks like a holiday there, and leaving it out makes the stops too frequent"
        ),
    )
    .at("periods.except")
    .found(format!("no row in period {named}"))
    .allowed(
        "a row in every period: add the count of parts of those days and a check of it; `except` is only for days on which the line did not run",
    );
    if all == quiet.len() {
        let (Periods::Every { except, .. } | Periods::Calendar { except, .. }) = &checks.periods;
        let out: BTreeSet<u32> = quiet
            .iter()
            .filter_map(|fault| fault.period)
            .chain(except.iter().copied())
            .collect();
        let out: Vec<String> = out.iter().map(u32::to_string).collect();
        line = line.example(format!("except: [{}]", out.join(", ")));
    }
    line.file = file_of(source);
    Err(refuse(line))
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
    for file in [out, &certificate_file(out)] {
        if file.symlink_metadata().is_ok() {
            return Err(refuse(out_exists(file)));
        }
    }
    let folder = out.parent().filter(|folder| !folder.as_os_str().is_empty());
    if folder.is_some_and(|folder| !folder.is_dir()) {
        return Err(refuse(
            line("its folder does not exist".to_owned())
                .allowed("a file in a folder that exists")
                .example("--out line.fitted.yaml"),
        ));
    }
    // A search can take hours: better to know now that nothing can be written there.
    let tried = File::options().write(true).create_new(true).open(out);
    tried
        .and_then(|file| {
            drop(file);
            std::fs::remove_file(out)
        })
        .map_err(|error| {
            refuse(
                line(format!("it cannot be written: {error}"))
                    .allowed("a file in a folder that may be written to")
                    .example("--out line.fitted.yaml"),
            )
        })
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
        let mut line = Diagnostic::error(
            "calibrate.write",
            format!("the file was not written: {error}"),
        )
        .at("--out")
        .found(error.kind().to_string())
        .allowed("a file in a folder that may be written to, with room for it");
        line.file = Some(out.display().to_string());
        Failure::one(FailureClass::Io, line)
    })
}

/// Why a search was stopped from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stopped {
    /// The runs of the budget are used up, but for those that judge.
    Runs,
    /// So is its time.
    Time,
    Cancelled,
}

/// Every row of some metrics that a check could read, run by run, with one set of values: by the
/// `metric` of that check and the name of the row.
type Rows = BTreeMap<(String, String), Vec<f64>>;

/// How many of its standard errors a row has to move between two sets of values, run by run on
/// the same seeds, before it counts as moved by them.
const REACTS: f64 = 2.0;

/// How far a row moved from one set of values to another: the mean over the runs, and 0 where
/// chance could have done it.
fn reaction(from: &[f64], to: &[f64]) -> Option<f64> {
    let each: Vec<f64> = from.iter().zip(to).map(|(from, to)| to - from).collect();
    let (moved, count) = (mean(&each)?, u32::try_from(each.len()).ok()?);
    let error = (variance(&each).unwrap_or(0.0) / f64::from(count)).sqrt();
    Some(if moved.abs() > REACTS * error {
        moved
    } else {
        0.0
    })
}

/// The runs of a calibration.
struct Runs<'a, D: Domain> {
    registry: &'a Registry<D>,
    request: &'a CalibrateRequest<'a>,
    store: &'a Store,
    model: &'a Model,
    /// The text of the model's file.
    given: Option<(&'a str, Format)>,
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
    /// The certificate of the model that was given, if it has one.
    before: Option<Certificate>,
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
        if self.made.saturating_add(self.per_round()) > self.most {
            self.stopped = Some(Stopped::Runs);
        } else if self.started.elapsed().saturating_add(needed) >= Duration::from_secs(seconds) {
            self.stopped = Some(Stopped::Time);
        }
        self.stopped.is_none()
    }

    /// The model as it was read, which each run changes with its overrides.
    fn source(&self) -> ModelSource<'_> {
        ModelSource::Text(self.model.canonical_json(), Format::Json)
    }

    /// Runs the model with `overrides` on the seeds of the search. `None` if it was stopped, in
    /// or before it; [`Err`] as the run fails.
    fn result(&mut self, overrides: &[String]) -> Result<Option<ResultDocument>, Failure> {
        if !self.may_go_on() {
            return Ok(None);
        }
        let overrides = parse_overrides(overrides).map_err(|e| Failure::from_load(&e))?;
        let Some(budget) = left(self.request.run.budget, self.started) else {
            self.stopped = Some(Stopped::Time);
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
        let ran = run_with_early_warnings(self.registry, self.source(), &run, &scratch, &|_| {})?;
        self.longest = self.longest.max(since.elapsed());
        self.stopped = match ran.ended {
            Ended::Complete => None,
            Ended::BudgetExhausted | Ended::EventLimit => Some(Stopped::Time),
            Ended::Cancelled => Some(Stopped::Cancelled),
        };
        if self.stopped.is_some() {
            return Ok(None);
        }
        self.made = self.made.saturating_add(self.per_round());
        self.rounds = self.rounds.saturating_add(1);
        Ok(Some(ran.result))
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
                let check = check_of(&value)?;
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
            check_of(value)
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
        let checked: BTreeSet<String> = self.plant.checks.list.iter().map(selector).collect();
        let document = self.model.document();
        let of_them = |name: &str| {
            let (_, of) = metric_call(name)?;
            let one = of.iter().any(|id| components.contains(&id.as_str()));
            one.then_some(())
        };
        rows_of(&result.metrics)
            .iter()
            .filter_map(|row| {
                of_them(&row.metric.name)?;
                let named = (row.metric.name.as_str(), &row.labels);
                let metric = metric_to_check(self.registry, document, named)?;
                if checked.contains(&metric) {
                    return None;
                }
                let values: Option<Vec<f64>> = row.values().ok()?.into_iter().collect();
                let key = (metric, row_name(row));
                Some((key, values?))
            })
            .collect()
    }

    /// Runs the fitted model with new seeds, kept in the user's store, and compares it with both
    /// parts. `None` if it was stopped.
    fn judge(&mut self, overrides: &[String]) -> Result<Option<Judged>, Failure> {
        let parsed = parse_overrides(overrides).map_err(|e| Failure::from_load(&e))?;
        let Some(budget) = left(self.request.run.budget, self.started) else {
            self.stopped = Some(Stopped::Time);
            return Ok(None);
        };
        let seeds = match self.seeds.last() {
            Some(last) => judging_seeds(*last)?,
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
        let ran =
            run_with_early_warnings(self.registry, self.source(), &run, self.store, self.say)?;
        self.stopped = match ran.ended {
            Ended::Complete => None,
            Ended::BudgetExhausted | Ended::EventLimit => Some(Stopped::Time),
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
    /// `None` if it was stopped before the model as it is had been run.
    search: Option<fitting::Fitted>,
}

impl Found {
    fn search<D: Domain>(runs: &mut Runs<'_, D>, fit: &Fit) -> Result<Self, Failure> {
        let changes = Changes::of(fit);
        let mut factors = vec![1.0; fit.values.len()];
        let mut shapes = BTreeMap::new();
        if fit.values.iter().any(|value| value.lengths.is_some()) {
            // The model as it is, which also says where its periods are.
            let Some(result) = runs.result(&[])? else {
                return Ok(Self {
                    fit: fit.clone(),
                    changes,
                    searched: (0..fit.values.len()).collect(),
                    factors,
                    shapes,
                    search: None,
                });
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
            Ok(search) => Some(search),
            // The model as it is has a value, or `answer` fails: the caller was told to stop.
            Err(Trouble::Search(CalibrateError::NoStart)) => None,
            Err(trouble) => return Err(trouble.into()),
        };
        let found = search.as_ref().map_or(&[][..], fitting::Fitted::factors);
        for &i in &searched {
            factors[i] = 1.0;
        }
        for (&i, &factor) in searched.iter().zip(found) {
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
        let ended = self.search.as_ref().map(fitting::Fitted::ended);
        match (ended, stopped) {
            (Some(SearchEnded::Settled), _) => "settled",
            (Some(SearchEnded::NoBetterStep), _) => "no_better_step",
            (Some(SearchEnded::Stopped) | None, Some(Stopped::Runs | Stopped::Time)) => "budget",
            (Some(SearchEnded::Stopped) | None, Some(Stopped::Cancelled)) => "cancelled",
            (Some(SearchEnded::Stopped) | None, None) => "not_settled",
        }
    }

    /// How sure the factors are; `None` if the search ended before that was known.
    fn certainty(&self) -> Option<&fitting::Certainty> {
        self.search.as_ref()?.certainty()
    }

    /// The factors of the search that the data do not tell, by their place in it.
    fn not_told(&self) -> &[usize] {
        self.search.as_ref().map_or(&[], fitting::Fitted::not_told)
    }

    /// Why nothing can be judged, if so.
    fn refused(&self, stopped: Option<Stopped>) -> Option<&'static str> {
        match self.ended(stopped) {
            word @ ("budget" | "cancelled" | "not_settled") => Some(word),
            _ => (!self.not_told().is_empty()).then_some("not_told_apart"),
        }
    }

    /// For each factor of the search that is not told, a metric that would tell it: the one that
    /// tells most of them, and that one best.
    fn would_tell(&self, seen: &[Rows], periods: f64, seeds: f64) -> Vec<Option<String>> {
        let none = vec![None; self.searched.len()];
        let Some(sure) = self.certainty() else {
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
        for (key, values) in here {
            let spread = variance(values).unwrap_or(0.0);
            let error = (spread * (1.0 / seeds + 1.0 / periods)).sqrt();
            let change = |seen: &Option<Seen>| -> Option<f64> {
                let seen = (*seen)?;
                let there = at(seen.to)?.get(key)?;
                Some(reaction(values, there)? / seen.moved / error)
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
        let after = self
            .search
            .as_ref()
            .map_or(&[][..], fitting::Fitted::checks);
        let checks = runs.first.iter().zip(after);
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
                    score_before: before.score_shown(),
                    after: measured + after.gap(),
                    score_after: after.score_shown(),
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
                    told: Some(true),
                    reaches_limit: from <= fitted.within.0 || to >= fitted.within.1,
                    growth: None,
                    told_by: steering.map(|(value, _)| told_by(check, value.row.clone())),
                    from_lengths: Some(shape.count),
                    would_tell: None,
                };
            }
            let s = self.searched.iter().position(|&of| of == i);
            let s = s.unwrap_or_default();
            let sure = self.certainty();
            let interval = sure
                .map(|sure| sure.intervals()[s])
                .filter(|(from, to)| *from > 0.0 && to.is_finite());
            CalibratedValue {
                places: self.changes.places(i, &self.factors, interval),
                factor,
                within,
                interval: interval.map(|(from, to)| vec![from, to]),
                told: sure.map(|_| !self.not_told().contains(&s)),
                reaches_limit: self
                    .search
                    .as_ref()
                    .is_some_and(|search| search.at_bound()[s]),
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

/// A value as the search reads it; `None` without one on both sides.
fn check_of(value: &Steering) -> Option<fitting::Check> {
    let check = fitting::Check::new(&value.simulated, &value.measured).ok()?;
    Some(check.showing(value.score))
}

/// The command that shows all of the comparison with the periods kept back.
fn compare_command(request: &CalibrateRequest<'_>, store: &Store, id: &str) -> Option<String> {
    let (ObservationSource::Path(observations), ModelSource::Path(checks)) =
        (request.observations, request.checks)
    else {
        return None;
    };
    let quoted = |path: &Path| {
        let text = path.display().to_string();
        let plain = |c: char| c.is_alphanumeric() || "./\\:_-".contains(c);
        if text.chars().all(plain) {
            text
        } else {
            format!("\"{text}\"")
        }
    };
    let found = std::env::current_dir()
        .ok()
        .and_then(|here| Store::discover(&here).ok());
    let place = if found.is_some_and(|found| found.root() == store.root()) {
        String::new()
    } else {
        format!(" --store {}", quoted(store.root()))
    };
    Some(format!(
        "taktsim compare {id} {} --checks {}{place} --details",
        quoted(observations),
        quoted(checks)
    ))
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
        return ("partially_calibrated", Some("reaches_limit".to_owned()));
    }
    if both
        .iter()
        .any(|document| document.counts.cannot_tell_yet > 0)
    {
        return ("partially_calibrated", Some("not_shown_within".to_owned()));
    }
    ("calibrated", None)
}

/// `calibrate.written_anew`.
fn written_anew(why: &str) -> Diagnostic {
    Diagnostic::warning(
        "calibrate.written_anew",
        format!("the whole model was written anew, as JSON and without comments: {why}"),
    )
    .at("--out")
    .found(why)
    .allowed("a fitted model in the format of the one given, with each fitted number in that file")
    .example("--out line.fitted.yaml")
}

fn inputs_of<D: Domain>(runs: &Runs<'_, D>, judged: Option<&Judged>) -> CalibrationInputs {
    CalibrationInputs {
        system_hash: runs.model.system_hash().to_string(),
        fitted_system_hash: judged.map(|judged| judged.model.system_hash().to_string()),
        observations: runs.plant.data_sha256(),
        checks_file: runs.plant.checks_sha256(),
    }
}

fn respond<D: Domain>(
    runs: &Runs<'_, D>,
    found: &Found,
    judged: Option<&Judged>,
    data: CalibrationData,
) -> CalibrateResponse {
    let request = runs.request;
    let values = found.values(runs);
    let refused = found.refused(runs.stopped);
    let (word, reason) = match (judged, refused) {
        (Some(judged), _) => verdict(judged, &values),
        (None, Some(reason)) => ("cannot_tell_yet", Some(reason.to_owned())),
        (None, None) => {
            let reason = match runs.stopped {
                Some(Stopped::Cancelled) => "cancelled",
                Some(Stopped::Runs | Stopped::Time) | None => "budget",
            };
            ("cannot_tell_yet", Some(reason.to_owned()))
        }
    };
    let model = judged.map(|judged| {
        let fitted = FittedModel {
            given: runs.given,
            out: request.out,
            changes: &found.changes,
            factors: &found.factors,
            judged: &judged.model,
        };
        fitted.text(runs.registry)
    });
    let (mut written, mut not_written, mut warnings) = (None, None, Vec::new());
    if let (Some(out), Some(model)) = (request.out, &model) {
        match write_out(out, &model.text) {
            Ok(()) => written = Some(out.to_owned()),
            Err(failure) => not_written = Some(failure),
        }
        warnings.extend(model.anew.filter(|_| written.is_some()).map(written_anew));
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let checks = found.checks(runs);
    let budget_spent = match (reason.as_deref(), runs.stopped) {
        (Some("budget"), Some(Stopped::Runs)) => Some("runs".to_owned()),
        (Some("budget"), _) => Some("seconds".to_owned()),
        _ => None,
    };
    let result = CalibrationDocument {
        verdict: word.to_owned(),
        reason,
        search_ended: found.ended(runs.stopped).to_owned(),
        budget_spent,
        values,
        score_before: score(checks.iter().map(|check| check.score_before)),
        score_after: score(checks.iter().map(|check| check.score_after)),
        checks,
        periods: CalibrationPeriods {
            fitted: count(found.fit.fitted.len()),
            held_out: count(found.fit.held_out.len()),
        },
        experiment: judged.map(|judged| judged.id.clone()),
        data,
        runs: CalibrationRuns {
            seeds: runs.seeds.to_vec(),
            sets_of_values: runs.rounds,
            search: runs.made,
            judging: judged.map_or(0, |judged| judged.runs),
            first_judging_seed: judged.and_then(|judged| judged.first_seed),
        },
        inputs: inputs_of(runs, judged),
        engine_version: ENGINE_VERSION.to_owned(),
        taktsim_version: D::PACKAGE_VERSION.to_owned(),
        fitted_periods: judged.map(|judged| judged.fitted.clone()),
        held_out_periods: judged.map(|judged| judged.held_out.clone()),
    };
    let certificate = Certificate::of::<D>(&result, &request.date.to_string());
    let mut certificate_written = None;
    if let (Some(model), Some(certificate)) = (&written, &certificate) {
        let file = certificate_file(model);
        match write_out(&file, &certificate.to_text()) {
            Ok(()) => certificate_written = Some(file),
            Err(failure) => not_written = Some(failure),
        }
    }
    if let (Some(before), Some(_)) = (&runs.before, judged) {
        let drift = found.fit.drift.unwrap_or(DRIFT);
        warnings.extend(drifted(before, runs.model, &result.values, drift));
    }
    CalibrateResponse {
        model_name: runs.model.document().model().name().to_owned(),
        text: result.to_text(),
        ended: match result.reason.as_deref() {
            Some("budget") => Ended::BudgetExhausted,
            Some("cancelled") => Ended::Cancelled,
            _ => Ended::Complete,
        },
        compare: judged.and_then(|judged| compare_command(request, runs.store, &judged.id)),
        result,
        model: model.map(|model| model.text),
        written,
        certificate,
        certificate_written,
        not_written,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A search that creeps on to the end of its rounds has found nothing to judge.
    #[test]
    fn a_search_that_does_not_settle_gives_no_model() {
        let bounds = [fitting::Bounds::new(0.01, 100.0).unwrap()];
        let mut gap = 1_000.0;
        let search = fitting::search(&bounds, |_| {
            gap *= 0.99;
            let check = fitting::Check::new(&[Some(gap - 1.0), Some(gap + 1.0)], &[Some(0.0); 2])?;
            Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
        });
        let fit = Fit {
            fitted: BTreeSet::new(),
            held_out: BTreeSet::new(),
            values: Vec::new(),
            quality: None,
            drift: None,
        };
        let found = Found {
            changes: Changes::of(&fit),
            fit,
            factors: vec![1.0],
            shapes: BTreeMap::new(),
            searched: vec![0],
            search: Some(search.unwrap()),
        };
        assert!(found.search.as_ref().unwrap().evaluations() >= 100);
        assert_eq!(found.ended(None), "not_settled");
        assert_eq!(found.refused(None), Some("not_settled"));
        assert_eq!(found.refused(Some(Stopped::Cancelled)), Some("cancelled"));
        assert_eq!(found.refused(Some(Stopped::Time)), Some("budget"));
        assert_eq!(found.refused(Some(Stopped::Runs)), Some("budget"));
    }
}
