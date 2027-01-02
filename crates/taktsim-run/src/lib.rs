//! **An internal part of taktsim.** Use the `taktsim` command (crate
//! [`taktsim-cli`](https://crates.io/crates/taktsim-cli)); this crate's API may
//! change in any release before 1.0.
//!
//! Validate a model, run it into a run store and report a typed result: the logic
//! behind the `taktsim` CLI, which any other client calls too (ADR-0024 §1). It
//! is generic over a [`Domain`], so it names no factory word.
//!
//! ```
//! use taktsim_model::Format;
//! use taktsim_run::{ModelSource, RunRequest, Store, run};
//!
//! let registry = taktsim_components::standard()?;
//! let dir = std::env::temp_dir().join(format!("taktsim-doc-crate-{}", std::process::id()));
//! let store = Store::open(&dir)?;
//! let model = "format: \"1.0\"\nmodel: {name: line-a, seed: 42}\n\
//!              experiment: {type: terminating, horizon: 8h}\n\
//!              components:\n\
//!              - {id: source, type: Source}\n\
//!              - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}}\n\
//!              - {id: sink, type: Sink}\n\
//!              flow: [[source, cut, sink]]\n";
//!
//! let first = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
//! assert!(first.result.complete);
//! assert_eq!(first.result.provenance.seeds, [42]);
//! assert!(first.result.metrics.iter().any(|m| m.name == "delivered(sink)"));
//!
//! // The same model and seed: returned from the store without running.
//! let second = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
//! assert!(second.reused);
//! assert_eq!(second.result, first.result);
//! # std::fs::remove_dir_all(&dir)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Part of [taktsim](https://github.com/taktsim/taktsim).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod admin;
mod calibrate;
mod calibration_document;
mod certificate;
mod checks;
mod compare;
mod compare_advice;
mod comparison;
mod counted;
mod coverage;
mod data_quality;
mod data_quality_document;
mod diagnostic;
mod diagram;
mod ending;
mod experiment;
mod explain;
mod explain_document;
mod facts;
mod fit;
mod fitted_values;
mod id;
mod layout;
mod memory;
mod metric_kinds;
mod metrics;
mod moment;
mod order_metrics;
mod query;
mod recording;
mod result;
mod schemas;
mod seeds;
mod shapes;
mod shell;
mod stop_costs;
mod stop_costs_document;
mod store;
mod stored;
mod summary;
mod sweep;
mod sweep_document;
pub mod text;
mod trace_space;
mod unstored;
mod vocabulary;
mod waiting;
mod warm_up;
mod way;
mod what_if;
mod what_if_document;

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use taktsim_components::{Domain, Registry, RunFailure, RunOptions, RunReport};
use taktsim_core::{ENGINE_NAME, ENGINE_VERSION, RunOutcome};
use taktsim_model::{
    Document, Encode, Format, LoadErrors, Loader, Model, Override, parse_overrides,
};
use taktsim_trace::{
    FORMAT_VERSION, RECORD_FORMAT, ReplayError, Summary, TraceHash, TraceMessage, TraceReader,
    WriteError,
};
use taktsim_units::{SimDuration, SimTime};

pub use admin::{
    KeptRun, ListedExperiment, ListedRun, REMOVAL_FORMAT, Removal, RemoveRequest, RemoveResponse,
    Removed, STORE_LISTING_FORMAT, ShowResponse, StoreListing, TmpUse, Unreadable, first_run,
    list_store, removal_schema, remove_from_store, remove_selected, show_stored,
    store_listing_schema, traces_missing_text,
};
pub use calibrate::{CalibrateRequest, CalibrateResponse, JUDGING_SEEDS, calibrate};
pub use calibration_document::{
    CALIBRATION_FORMAT, CalibratedCheck, CalibratedValue, CalibrationData, CalibrationDocument,
    CalibrationInputs, CalibrationPeriods, CalibrationRuns, FittedPlaceEntry, FittedSize, ToldBy,
    calibration_schema,
};
pub use certificate::{
    CERTIFICATE_FORMAT, Certificate, CertifiedCheck, CertifiedVersions, certificate_file,
    certificate_says, certificate_schema,
};
pub use checks::{CHECKS_FORMAT, checks_schema};
pub use compare::{CompareRequest, CompareResponse, ObservationSource, compare};
pub use comparison::{
    Against, COMPARISON_FORMAT, CheckEntry, CheckRef, ChecksFileHash, Compared, ComparisonDocument,
    Counts, Coverage, CoverageCheck, CoverageWanted, DataEntry, ErrorRate, FitPeriods, Gap,
    NextStep, NotCompared, ObservationsSummary, OrderNotCompared, PeriodEntry, RowEntry,
    ShiftValue, SideEntry, ThresholdEntry, Undefined, UnusedGroup, comparison_schema,
    observations_schema,
};
pub use data_quality::{CheckDataRequest, check_data};
pub use data_quality_document::{
    CheckQuality, DATA_QUALITY_FORMAT, DataFault, DataFile, DataQualityDocument, FaultCount,
    data_quality_schema,
};
pub use diagnostic::{Diagnostic, DiagnosticKind, Failure, FailureClass, FixLine};
pub use diagram::{DIAGRAM_FORMAT, Diagram, diagram_schema, render, render_with};
pub use experiment::{Budget, Ended, Progress, Spent};
pub use explain::{DEFAULT_CHANGES, ExplainRequest, ExplainResponse, explain};
pub use explain_document::{
    EXPLAIN_FORMAT, ExplainChange, ExplainDocument, ExplainErrorRate, ExplainEvidence, ExplainGain,
    ExplainNotTried, ExplainValue, explain_schema,
};
pub use id::{ExperimentId, ParseIdError, RunId, RunIdInputs, StoredId};
pub use layout::{LAYOUT_FORMAT, Layout, Position, layout_file};
pub use metric_kinds::{MetricKind, metric_kinds};
pub use moment::{ComponentNow, CycleNow, Moment, PersonNow, StateNow, UnitNow};
pub use query::{
    DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT, PageRecord, Scanned, TRACE_FIELDS, TRACE_PAGE_FORMAT,
    TracePage, TraceQuery, query_trace, trace_page_schema,
};
pub use recording::{Recorder, RecordingRequest};
pub use result::{
    Accuracy, AccuracyKind, AccuracyPlan, AccuracyTarget, Metric, MetricValue, Mser5Report, Over,
    PerReplication, Provenance, RESULT_FORMAT, Replicated, ResultDocument, RunEntry,
    SamplingInterval, Scalar, ShiftEntry, TraceRef, Unreported, VALIDATION_FORMAT,
    ValidationReport, WarmUpReport, diagnostic_schema, result_schema, validation_schema,
};
pub use schemas::{SCHEMA_NAMES, schema_named, schema_names};
pub use seeds::{MAX_SEEDS, MAX_SHORT_LIST, ParseSeedError, SeedSpec, expand_seeds};
pub use shapes::{
    SHAPES_CHECK_FORMAT, Shapes, ShapesCheck, StationShape, UnitShape, check_shapes, shapes_file,
};
pub use stop_costs::{DEFAULT_STOPS, DayOfStops, STOP_COSTS_SEEDS, StopCostsRequest, stop_costs};
pub use stop_costs_document::{
    CarriedStop, CostIfWaiting, CountedParts, DayParts, LineDay, OrdinaryDays, ReplayedDay,
    STOP_COSTS_FORMAT, StillDrawn, StopCost, StopCostsDocument, StopsNotTried, StopsTogether,
    UnusedName, UsualGap, stop_costs_schema,
};
pub use store::Store;
pub use stored::{StoredRun, open_stored_run};
pub use summary::{
    COMPARISON_SUMMARY_FORMAT, ComparisonSummary, RESULT_SUMMARY_FORMAT, ResultSummary,
    SummaryAccuracy, SummaryAgainst, SummaryCheck, SummaryCompareRate, SummaryCompared,
    SummaryComparison, SummaryDifference, SummaryErrorRate, SummaryGap, SummaryInterval,
    SummaryMetric, SummaryMser5, SummaryObservations, SummaryPairing, SummaryProvenance,
    SummaryRun, SummaryShare, SummaryShareAccuracy, SummarySide, SummaryTarget, SummaryValue,
    SummaryVerdictInterval, SummaryWarmUp, WHAT_IF_SUMMARY_FORMAT, WhatIfSummary,
    comparison_summary_schema, document_says, result_summary_schema, what_if_summary_schema,
};
pub use sweep::{MAX_SETTINGS, SweepRequest, SweepResponse, Vary, sweep};
pub use sweep_document::{
    SWEEP_FORMAT, SweepDifference, SweepDocument, SweepErrorRate, SweepExtreme, SweepFailure,
    SweepRow, SweepSetting, SweepValue, sweep_schema,
};
pub use unstored::{UnstoredRequest, run_unstored};
pub use vocabulary::{MetricUnit, NoIntervalReason};
pub use waiting::{WaitReason, Waiting, WaitsOn};
pub use what_if::{
    MetricSelector, SelectorError, Target, TargetOperator, WhatIfRequest, WhatIfResponse,
    parse_what_if_args, what_if,
};
pub use what_if_document::{
    ChangeEntry, DifferenceAccuracy, DifferenceEntry, DifferenceInterval, LabelMap, LeftOut,
    OverPair, PairWindow, Pairing, ShareAccuracy, ShareIntervalEntry, Streams, TargetEntry,
    TargetSide, ValueEntry, VerdictIntervalEntry, WHAT_IF_FORMAT, WhatIfCounts, WhatIfDocument,
    WhatIfErrorRate, WhatIfNotCompared, WhatIfRun, WhatIfSide, what_if_schema,
};

use crate::ending::Ending;
use crate::experiment::SeedList;
use crate::facts::Places;
use crate::metrics::{Fold, FoldError, Window};
use crate::seeds::Mode;
use crate::store::{
    Commit, MODEL_FILE, RESULT_FILE, StoredResult, TRACE_FILE, TempRun, io_failure,
};
use crate::trace_space::{Asked, Limits, TraceSpace};

/// Where a model comes from.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::ModelSource;
///
/// let text = ModelSource::Text("format: \"1.0\"", Format::Yaml);
/// assert!(matches!(text, ModelSource::Text(..)));
/// ```
#[derive(Debug, Clone, Copy)]
pub enum ModelSource<'a> {
    /// A file; its format is chosen by its extension, and `include:` is read from
    /// its directory.
    Path(&'a Path),
    /// Text in this format.
    Text(&'a str, Format),
}

impl ModelSource<'_> {
    /// The model, with `overrides` applied to each file's tree before it is decoded
    /// (ADR-0038 §7).
    fn load<D: Domain>(
        self,
        registry: &Registry<D>,
        overrides: &[Override],
    ) -> Result<Model, LoadErrors> {
        let loader = Loader::new(registry.catalog()).with_overrides(overrides);
        match self {
            Self::Path(path) => loader.load_file(path),
            Self::Text(text, format) => loader.load_str(text, format),
        }
    }
}

/// What [`read_model`] gave.
///
/// ```
/// fn loads(opened: &taktsim_run::OpenedModel) -> bool {
///     opened.model.is_ok()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct OpenedModel {
    /// The model, or the failure with a line for each problem.
    pub model: Result<Model, Failure>,
    /// The files to watch: until one of them changes, the model loads the same, or fails
    /// with the same errors ([`ReadModel::files`](taktsim_model::ReadModel::files)).
    pub files: Vec<PathBuf>,
}

/// Loads the model file at `path` with `overrides` applied, and says which files that
/// took, also when it does not load: for a client that follows a model while it is edited.
///
/// ```
/// use std::path::Path;
/// use taktsim_run::read_model;
///
/// let registry = taktsim_components::standard()?;
/// let opened = read_model(&registry, Path::new("missing.yaml"), &[]);
/// let failure = opened.model.err().ok_or("no such file")?;
/// assert_eq!(failure.diagnostics[0].file.as_deref(), Some("missing.yaml"));
/// assert_eq!(opened.files, [Path::new("missing.yaml")]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn read_model<D: Domain>(
    registry: &Registry<D>,
    path: &Path,
    overrides: &[Override],
) -> OpenedModel {
    let read = Loader::new(registry.catalog())
        .with_overrides(overrides)
        .read_file(path);
    OpenedModel {
        model: read.model.map_err(|errors| Failure::from_load(&errors)),
        files: read.files,
    }
}

/// How a run is asked for: everything except the model and the store.
///
/// ```
/// use taktsim_run::{RunRequest, SeedSpec};
///
/// let request = RunRequest::new();
/// assert!(request.reuse);
/// assert!(request.seeds.is_empty());
///
/// // What `--seed 1..20` says, checked and expanded by `run` once the model is known.
/// let specs = [SeedSpec::Range { first: 1, last: 20 }];
/// let list = RunRequest { seed_specs: &specs, ..RunRequest::new() };
/// assert_eq!(list.seed_specs.len(), 1);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct RunRequest<'a> {
    /// The seeds; empty, with `seed_specs` empty too, takes the model's (ADR-0024 §5,
    /// ADR-0025 §4). Two or more, counting those of `seed_specs`, are a list; with
    /// `experiment.precision`, one is the first of a sequence.
    pub seeds: &'a [u64],
    /// More seeds, as `--seed` names them: each a seed or a range, not expanded. They
    /// join `seeds`. Their number comes from each range's two ends, and they are
    /// expanded only once the model is known to need a list, so a model that draws
    /// nothing is one run whatever they name, and a precision target refuses a list
    /// before any budget is checked (ADR-0025 §4).
    pub seed_specs: &'a [SeedSpec],
    /// What an experiment may spend.
    pub budget: Budget,
    /// The most replications at once.
    pub threads: Option<NonZeroUsize>,
    /// The memory replications at once may take, in MiB.
    pub max_memory_mib: Option<NonZeroU64>,
    /// Another horizon: a new version of the model, with its own hash.
    pub horizon: Option<SimDuration>,
    /// Values changed before the model is decoded (`--set`, ADR-0038 §7): a new version
    /// of the model, with its own hash, the same as the file edited the same way. One of
    /// `experiment.horizon` with `horizon` is `set.overlap`.
    pub overrides: &'a [Override],
    /// The most events the run processes. A run stopped by it is partial.
    pub max_events: Option<u64>,
    /// Whether a stored run is returned without running. `false` runs anyway and
    /// compares with the stored run, never overwriting.
    pub reuse: bool,
    /// Whether the runs this call computes are kept without their trace (ADR-0033 §7).
    /// Their results are the same bytes either way, and a trace already in the store
    /// stays. A model whose warm-up MSER-5 detects is refused with it, and a run whose
    /// result cannot state the units inside at its end keeps its trace.
    pub no_traces: bool,
    /// Once set, the run stops and is partial. An experiment starts no further
    /// replication, cuts the running ones within 100 ms and counts only the finished
    /// ones (ADR-0025 §9). Set before the call, only the lowest seed starts, cut at
    /// once, and its partial document is returned; if that seed's run is in the store,
    /// it is the one run counted. A steady-state experiment with MSER-5 runs its pilot
    /// first, so there the lowest seed is the pilot's (ADR-0030).
    pub cancel: Option<&'a AtomicBool>,
}

impl RunRequest<'_> {
    /// The model's seed and horizon, no limit, and a stored run reused.
    ///
    /// ```
    /// assert_eq!(taktsim_run::RunRequest::new().horizon, None);
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            seeds: &[],
            seed_specs: &[],
            budget: Budget::none(),
            threads: None,
            max_memory_mib: None,
            horizon: None,
            overrides: &[],
            max_events: None,
            reuse: true,
            no_traces: false,
            cancel: None,
        }
    }
}

impl Default for RunRequest<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// What [`run`] returns.
///
/// ```
/// use taktsim_run::{Ended, RunResponse};
///
/// fn exit_code(response: &RunResponse) -> u8 {
///     match response.ended {
///         Ended::Complete => 0,
///         Ended::BudgetExhausted | Ended::EventLimit => 3,
///         Ended::Cancelled => 4,
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct RunResponse {
    /// The model's name, from its `model` section: what a client says ran. Not in
    /// the result document, so naming a model differently changes no id.
    pub model_name: String,
    /// The result.
    pub result: ResultDocument,
    /// The result as a document: the bytes in the store for a run or an experiment
    /// that is kept or reused, including any key this build does not read (ADR-0024
    /// §3, ADR-0025 §10).
    pub text: String,
    /// Whether all of it came from the store without running.
    pub reused: bool,
    /// How many of the runs it counts came from the store without running.
    pub runs_reused: u32,
    /// How many of the runs it counts the store holds: every one that reached its end,
    /// so 0 for the partial document of a run that did not.
    pub runs_kept: u32,
    /// How many of the runs it counts name a trace that is not in the store, because
    /// they ran with [`RunRequest::no_traces`], in this call or before it (ADR-0033 §7).
    pub traces_missing: u32,
    /// What the caller should know, such as a calendar that no component follows or a
    /// seed that is not used.
    pub warnings: Vec<Diagnostic>,
    /// How it ended; the exit code follows from this, never from `stop_reason`.
    pub ended: Ended,
    /// What an experiment over several seeds did beside its document; `None` for one
    /// run.
    pub progress: Option<Progress>,
    /// With [`RunRequest::no_traces`], how many runs this call computed kept their
    /// trace anyway: those whose result cannot state the units inside at their end,
    /// which an experiment reads from the trace (ADR-0033 §7). 0 otherwise.
    pub traces_kept_anyway: u32,
    /// The arguments that run the model with twenty seeds, for a view to suggest: a
    /// model that states `experiment.precision` refuses a list of seeds while its target
    /// stands, so they take the target away.
    pub more_seeds: Vec<String>,
}

/// What [`replay_stored`] compared.
///
/// ```
/// use taktsim_run::ReplaySummary;
/// use taktsim_trace::TraceHash;
///
/// let summary = ReplaySummary { records: 3, events: 2, stream_hash: TraceHash::sha256(b"") };
/// assert_eq!(summary.events, 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaySummary {
    /// Records compared.
    pub records: u64,
    /// Of these, events.
    pub events: u64,
    /// The trace's stream hash, checked against its records.
    pub stream_hash: TraceHash,
}

/// Checks a model without running it. Reads only.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, validate};
///
/// let registry = taktsim_components::standard()?;
/// let report = validate(&registry, ModelSource::Text("{}", Format::Json));
/// assert!(!report.valid);
/// assert_eq!(report.errors[0].path.as_deref(), Some("format"));
/// assert_eq!(report.model_hash, None);
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
#[must_use]
pub fn validate<D: Domain>(registry: &Registry<D>, source: ModelSource<'_>) -> ValidationReport {
    validate_with(registry, source, &[])
}

/// Checks a model with `overrides` applied (`--set`, ADR-0038 §7), without running it.
/// Reads only. With overrides, a valid model's report holds the new version's
/// normalized form, `model`: itself a valid model with the same hash.
///
/// ```
/// use taktsim_model::{Format, parse_overrides};
/// use taktsim_run::{ModelSource, validate_with};
///
/// let registry = taktsim_components::standard()?;
/// let text = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///             components: [{id: source, type: Source, interarrival: 40s}, {id: sink, type: Sink}]\nflow: [[source, sink]]\n";
/// let sets = parse_overrides(&["experiment.horizon=2h"])?;
/// let report = validate_with(&registry, ModelSource::Text(text, Format::Yaml), &sets);
/// assert!(report.valid);
/// let model = report.model.ok_or("the new version")?;
/// assert_eq!(model["experiment"]["horizon"], "2h");
///
/// let sets = parse_overrides(&["components.press.capacity=3 parts"])?;
/// let report = validate_with(&registry, ModelSource::Text(text, Format::Yaml), &sets);
/// assert_eq!(report.errors[0].type_name, "set.unknown_component");
/// assert_eq!(report.errors[0].path.as_deref(), Some("--set[0]"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn validate_with<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    overrides: &[Override],
) -> ValidationReport {
    match source.load(registry, overrides) {
        Ok(model) => ValidationReport {
            valid: true,
            errors: Vec::new(),
            warnings: model_warnings(&model),
            model_hash: Some(model.hash()),
            system_hash: Some(model.system_hash()),
            model: (!overrides.is_empty()).then(|| model.normalized_json()),
        },
        Err(errors) => ValidationReport {
            valid: false,
            errors: errors.iter().map(Diagnostic::from).collect(),
            warnings: Vec::new(),
            model_hash: None,
            system_hash: None,
            model: None,
        },
    }
}

/// What a valid model says and may not mean: a calendar that stops nothing, a planned stop
/// that is due just as the run starts, a Source with `releases: orders` that no order reaches,
/// and exceptions of which none is on a date of the run. [`validate`] and [`run`] give the same.
///
/// ```
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let text = "
/// format: \"1.0\"
/// model: {name: line}
/// experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}
/// components:
///   - {id: source, type: Source}
///   - {id: cut, type: Machine, cycle_time: 1min}
///   - {id: sink, type: Sink}
///   - {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}
/// flow: [[source, cut, sink]]
/// ";
/// let model = Loader::new(registry.catalog()).load_str(text, Format::Yaml)?;
/// let warnings = taktsim_run::model_warnings(&model);
/// assert_eq!(warnings[0].type_name, "model.unused_calendar");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn model_warnings(model: &Model) -> Vec<Diagnostic> {
    let document = model.document();
    let mut warnings = unused_calendars(document);
    warnings.extend(stops_due_at_the_start(document));
    warnings.extend(sources_without_orders(document));
    warnings.extend(exceptions_outside_the_run(document));
    warnings.extend(stops_not_drawn(document));
    warnings.extend(recorded_outside_the_run(document));
    warnings
}

/// The stations of `recorded` with kinds of stop that it neither draws nor lists
/// (ADR-0077 §1).
fn stops_not_drawn(document: &Document) -> Vec<Diagnostic> {
    let lines = taktsim_components::stops_not_drawn(document);
    lines
        .into_iter()
        .map(|(entry, kinds)| {
            let (id, kind) = (entry.at().id(), kinds.first().copied().unwrap_or_default());
            let named = kinds
                .iter()
                .map(|kind| format!("`{kind}`"))
                .collect::<Vec<_>>();
            let line = Diagnostic::warning(
                "model.stops_not_drawn",
                format!(
                    "`recorded` names `{id}` and has no entry for its stops {}, so the run has none of them",
                    named.join(", ")
                ),
            )
            .at(entry.at().path().to_string())
            .found(format!("no entry for {}", named.join(", ")))
            .allowed(format!(
                "`{{at: {id}, stop: {kind}, drawn: true}}` for a kind that nobody wrote down, or `{{at: {id}, stop: {kind}, times: []}}` for one that did not happen"
            ));
            placed(line, entry.at().place())
        })
        .collect()
}

/// The stops of `recorded`, if none of them is in the run (ADR-0077 §1).
fn recorded_outside_the_run(document: &Document) -> Option<Diagnostic> {
    if !taktsim_components::recorded_outside_the_run(document) {
        return None;
    }
    let entry = document
        .recorded()
        .iter()
        .find(|entry| !entry.times().is_empty())?;
    let from = entry.times().first()?.from();
    let (place, path) = entry.value("times");
    let line = Diagnostic::warning(
        "model.recorded_outside_run",
        "no stop of `recorded` begins in the run, so its stations have no stops at all",
    )
    .at(path.to_string())
    .found(from.to_string())
    .allowed(
        "a `from` at or after `experiment.start` and before the end of the `horizon`, or a `start` and `horizon` that reach the stops",
    );
    Some(placed(line, &place))
}

/// `line` at `place`: its file, line and column.
fn placed(mut line: Diagnostic, place: &taktsim_model::Place) -> Diagnostic {
    line.file = place.file().map(str::to_owned);
    line.line = u64::try_from(place.location().line()).ok();
    line.column = u64::try_from(place.location().column()).ok();
    line
}

/// The exceptions, if none of them is on a date of the run (ADR-0074 §1).
fn exceptions_outside_the_run(document: &Document) -> Option<Diagnostic> {
    let (first, last) = taktsim_components::exceptions_outside_the_run(document)?;
    let exception = document.exceptions().first()?;
    let (place, path) = exception.value("date", None);
    let line = Diagnostic::warning(
        "model.exceptions_outside_run",
        format!(
            "no entry of `exceptions` is on a date of the run, which goes from {first} to {last}, so they change nothing"
        ),
    )
    .at(path.to_string())
    .found(exception.date().to_string())
    .allowed(format!(
        "a date from {first} to {last}, or an `experiment.start` and `horizon` that reach the dates. If the list is for other runs of this model, nothing needs to change"
    ));
    Some(placed(line, &place))
}

/// The Sources with `releases: orders` whose material no order needs as its main part
/// (issue #292).
fn sources_without_orders(document: &Document) -> Vec<Diagnostic> {
    taktsim_components::sources_without_orders(document)
        .into_iter()
        .map(|(source, place)| {
            let id = source.id();
            let line = Diagnostic::warning(
                "model.source_without_orders",
                format!(
                    "the Source `{id}` releases no order of the list, so with `releases: orders` it makes nothing"
                ),
            )
            .at(format!("{}.releases", source.path()))
            .found("orders")
            .allowed(
                "an order for its material, or for a product that has it as the main part, the first line of `bom`, if no other such Source gives that product or a part on the way. If this list has nothing for it, nothing needs to change. For a part that is not the main one, leave `releases` out, and `release_rule` and a list of `variants` with it: the Source then makes one whenever the next component takes one",
            );
            placed(line, &place)
        })
        .collect()
}

/// The place of component `index` of `document` in its own file, as the path of an error
/// has it.
fn index_in_file(document: &Document, index: usize) -> usize {
    let (before, rest) = document.components().split_at(index);
    let file = rest.first().and_then(|c| c.place().file());
    before.iter().filter(|c| c.place().file() == file).count()
}

/// The planned stops that are due exactly when the run starts, which it leaves out
/// (ADR-0041 §3).
fn stops_due_at_the_start(document: &Document) -> Vec<Diagnostic> {
    let index_of = |id: &str| document.components().iter().position(|c| c.id() == id);
    taktsim_components::stops_due_at_the_start(document)
        .into_iter()
        .filter_map(|(calendar, skipped)| {
            let index = index_in_file(document, index_of(calendar.id())?);
            let (stop, shift, id) = (skipped.stop, skipped.shift, calendar.id());
            let line = Diagnostic::warning(
                "model.stop_at_start",
                format!(
                    "the planned stop `{stop}` of the shift `{shift}` in the calendar `{id}` is due exactly when the run starts, and a run has only the stops that begin after its start: the one at the start is left out"
                ),
            )
            .at(format!(
                "components[{index}].pattern[{}].planned_stops[{}].after",
                skipped.entry, skipped.index
            ))
            .found(skipped.after.to_string());
            let earlier = "an `experiment.start` before the stop";
            let line = match skipped.later {
                Some(later) => line
                    .allowed(format!("a longer `after`, if only by a second, or {earlier}"))
                    .example(format!("after: {later}")),
                None => line.allowed(earlier),
            };
            Some(placed(line, calendar.place()))
        })
        .collect()
}

/// The calendars that no entry of `shifts` names, so nothing stops for them (issue #181,
/// finding 22).
fn unused_calendars(document: &Document) -> Vec<Diagnostic> {
    let unused = taktsim_components::unused_calendars(document);
    let entries = document.components().iter().enumerate();
    entries
        .filter(|(_, c)| unused.iter().any(|calendar| calendar.id() == c.id()))
        .map(|(index, calendar)| {
            let id = calendar.id();
            let place = calendar.place();
            let index = index_in_file(document, index);
            let line = Diagnostic::warning(
                "model.unused_calendar",
                format!(
                    "no component follows the calendar `{id}`: no entry of `shifts` names it, so it stops nothing and only gives shifts to report by"
                ),
            )
            .at(format!("components[{index}]"))
            .found(id.to_string())
            .allowed(format!(
                "a calendar that an entry of `shifts` names with the components that follow it, as in `shifts: [{{calendar: {id}, applies_to: […]}}]`"
            ));
            placed(line, place)
        })
        .collect()
}

/// Parses `--set` texts (ADR-0038 §7), each error at its flag, `--set[i]`.
///
/// # Errors
///
/// Every override that does not parse, and two of one path (`set.overlap`).
///
/// ```
/// let sets = taktsim_run::parse_sets(&["components.buffer.capacity=40 parts"])?;
/// assert_eq!(sets[0].path(), "components.buffer.capacity");
/// let failure = taktsim_run::parse_sets(&["flow.0=x"]).unwrap_err();
/// assert_eq!(failure.diagnostics[0].type_name, "set.not_settable");
/// assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--set[0]"));
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
pub fn parse_sets<S: AsRef<str>>(texts: &[S]) -> Result<Vec<Override>, Failure> {
    parse_overrides(texts).map_err(|errors| Failure::from_load(&errors))
}

/// `--horizon` and an override of `experiment.horizon` at once: one change asked
/// twice (ADR-0038 §7).
fn horizon_overlap(request: &RunRequest<'_>) -> Result<(), Failure> {
    let Some(set) = request
        .overrides
        .iter()
        .find(|set| request.horizon.is_some() && set.overlaps(&["experiment", "horizon"]))
    else {
        return Ok(());
    };
    Err(Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "set.overlap",
            format!(
                "--set {} and --horizon both change experiment.horizon; give one of them",
                set.path()
            ),
        )
        .at(format!("--set[{}]", set.index()))
        .found(format!("{} and --horizon", set.path()))
        // No other value here helps: one of the two goes (ADR-0052 §3).
        .allowed("one change to each path: leave one of the two out"),
    ))
}

/// The inputs of the run id of `model` with `seed` under this registry's domain.
fn run_id<D: Domain>(model: &Model, seed: Option<u64>) -> Result<RunId, Failure> {
    let inputs = RunIdInputs {
        engine: ENGINE_NAME,
        engine_version: ENGINE_VERSION,
        record_format: RECORD_FORMAT,
        package: D::PACKAGE,
        package_version: D::PACKAGE_VERSION,
        message_format: <D::Message as TraceMessage>::FORMAT,
        model_hash: model.hash(),
        seed,
    };
    RunId::of(&inputs).map_err(|e| {
        Failure::one(
            FailureClass::Invalid,
            Diagnostic::error("run.seed_out_of_range", e.to_string()).at("--seed"),
        )
    })
}

/// A horizon the rules refuse came from the request, and the file's is fine, so the
/// error stands at the flag (ADR-0024 §9). Any other error is the model's.
fn horizon_refused(errors: &LoadErrors) -> Failure {
    let mut failure = Failure::from_load(errors);
    for line in &mut failure.diagnostics {
        if line.path.as_deref() == Some("experiment.horizon") {
            line.path = Some("--horizon".to_owned());
        }
    }
    failure
}

/// Where this binary runs: the only field of a result that differs across targets.
fn platform() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

/// Each declared observable that these metrics do not answer: only a value that does
/// not exist (ADR-0025 §2).
fn unreported(document: &Document, metrics: &[Metric]) -> Vec<Unreported> {
    metrics::unreported(document, metrics)
}

/// The failure of a run that did not go through.
fn from_run_failure(failure: RunFailure, document: &Document) -> Failure {
    match failure {
        RunFailure::NoSeed { path } | RunFailure::DrawsRandom { path } => Failure::one(
            FailureClass::Invalid,
            Diagnostic::error("run.no_seed", "this model needs a seed")
                .at(path.to_string())
                .found("no seed")
                .allowed("`--seed` or `model.seed`")
                .example("--seed 42"),
        ),
        RunFailure::Build(error) => {
            let mut line = Diagnostic::error("run.build", error.to_string());
            line.path = error.path().map(ToString::to_string);
            Failure::one(FailureClass::Invalid, line)
        }
        RunFailure::Run(error) => Failure::one(
            FailureClass::RunFailed,
            diagnostic::from_run_error(&error, document),
        ),
        RunFailure::Write(error) => {
            if let WriteError::Io { .. } = *error {
                Failure::one(
                    FailureClass::Io,
                    Diagnostic::error("store.write", error.to_string()).at("--store"),
                )
            } else {
                Failure::one(
                    FailureClass::RunFailed,
                    Diagnostic::error("run.trace_format", error.to_string()),
                )
            }
        }
        RunFailure::Replay(error) => Failure::one(
            FailureClass::RunFailed,
            Diagnostic::error("run.replay_differs", error.to_string()),
        ),
        RunFailure::ClockStopped { time, .. } => Failure::one(
            FailureClass::RunFailed,
            with_fix("run.clock_stopped", &failure).at_time(time),
        ),
        RunFailure::TooManyItems { time, items, .. } => {
            let mut line = with_fix("run.too_many_items", &failure).at_time(time);
            line.items_alive = Some(items);
            Failure::one(FailureClass::RunFailed, line)
        }
        other => Failure::one(
            FailureClass::RunFailed,
            Diagnostic::error("run.engine", other.to_string()),
        ),
    }
}

/// A run the run layer ended with a fix in the model: exit code 2, not kept, and not
/// a stall, which is a run with no events left. A clock that stopped moving
/// (ADR-0022 §6, `run.clock_stopped`) needs durations whose draws are not almost all
/// 0 ns; too many items alive (ADR-0028, `run.too_many_items`) need fewer where
/// they pile up, such as a Buffer's capacity or a Source's batch. Unlike a broken invariant such a line carries what was
/// found, what is allowed and one valid value, all from the failure (ADR-0024 §9).
/// The message leaves out the path the failure's text starts with, since the line
/// carries it already.
fn with_fix(type_name: &str, failure: &RunFailure) -> Diagnostic {
    let text = failure.to_string();
    let path = failure.path().map(ToString::to_string);
    let message = path
        .as_ref()
        .and_then(|path| text.strip_prefix(&format!("{path}: ")))
        .map_or_else(|| text.clone(), ToOwned::to_owned);
    let mut line = Diagnostic::error(type_name, message);
    line.path = path;
    line.found = failure.found();
    line.allowed = failure.allowed();
    line.example = failure.example();
    line
}

/// A failed check on a finished run: exit code 2, with the last events.
fn run_failed(type_name: &str, message: String, fold: &Fold) -> Failure {
    let mut line = Diagnostic::error(type_name, message).at_time(fold.last_event);
    line.items_alive = Some(fold.items_alive());
    line.recent.clone_from(&fold.recent);
    Failure::one(FailureClass::RunFailed, line)
}

/// A trace at `path` that cannot be read: a file that failed (exit code 7), not a
/// run that diverged (exit code 2), since no run writes such a trace.
fn unreadable_trace(path: &Path, error: &dyn std::fmt::Display) -> Failure {
    let mut line =
        Diagnostic::error("store.read", format!("{}: {error}", path.display())).at("--store");
    line.file = Some(path.display().to_string());
    Failure::one(FailureClass::Io, line)
}

/// The failure of a trace that cannot be folded.
fn from_fold_error(
    error: FoldError,
    unreadable: impl FnOnce(&taktsim_trace::ReadError) -> Failure,
) -> Failure {
    match error {
        FoldError::Read(error) => unreadable(&error),
        FoldError::Kpi {
            type_name,
            message,
            last_event,
            recent,
        } => {
            let mut line = Diagnostic::error(type_name, message).at_time(last_event);
            line.recent = recent;
            // `internal.stats` is a bug, the rest a run that failed (ADR-0047 §4).
            let class = if type_name.starts_with("internal.") {
                FailureClass::Internal
            } else {
                FailureClass::RunFailed
            };
            Failure::one(class, line)
        }
    }
}

/// Folds the trace at `path`, its KPIs over `window`.
fn fold_trace<D: Domain>(path: &Path, places: &Places, window: Window) -> Result<Fold, Failure> {
    let file = File::open(path).map_err(|e| io_failure("store.read", path, &e))?;
    let unreadable = |e: &taktsim_trace::ReadError| unreadable_trace(path, e);
    let reader =
        TraceReader::<_, D::Message>::new(BufReader::new(file)).map_err(|e| unreadable(&e))?;
    metrics::fold::<_, D>(reader, places, window).map_err(|e| from_fold_error(e, unreadable))
}

/// The metrics of a run's stored trace at `path`, its KPIs from `start` on: what the
/// run's result would say with a warm-up that ends there (ADR-0026 §4).
fn metrics_from<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    path: &Path,
    seed: Option<u64>,
    start: SimTime,
) -> Result<Vec<Metric>, Failure> {
    let places = Places::of(registry, document);
    let fold = fold_trace::<D>(path, &places, Window::from(start))?;
    let end = SimDuration::from_nanos(fold.end_time().as_nanos());
    Ok(run_metrics(registry, document, &fold, seed, end))
}

/// The metrics of a trace, however it was written: the fold of a run, with no engine
/// (ADR-0025 §1). A trace that states no seed says that the model draws nothing. The
/// second list is what the model declares and these metrics do not answer. A
/// steady-state model's KPIs leave out its warm-up, found in this trace alone for
/// MSER-5, which reads it twice (ADR-0026 §4).
///
/// # Errors
///
/// A [`Failure`]: `Io` if the trace cannot be read, `RunFailed` if it states something
/// impossible (`run.kpi_conservation`), a state or an outcome its type does not
/// declare (`run.kpi_undeclared_state`) or no end (`run.kpi_no_end`).
///
/// ```
/// use taktsim_components::RunOptions;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// let (trace, _) = registry.prepare(&model, RunOptions::new())?.run_traced(Vec::new())?;
/// let (metrics, unreported) = taktsim_run::metrics_of_trace(&registry, &model, trace.as_slice())?;
/// assert!(metrics.iter().any(|m| m.name == "throughput(sink)"));
/// assert!(unreported.is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn metrics_of_trace<D: Domain, R: Read + Clone>(
    registry: &Registry<D>,
    model: &Model,
    trace: R,
) -> Result<(Vec<Metric>, Vec<Unreported>), Failure> {
    let unreadable = |e: &taktsim_trace::ReadError| {
        Failure::one(
            FailureClass::Io,
            Diagnostic::error("store.read", format!("the trace: {e}")).at("<trace>"),
        )
    };
    let document = model.document();
    let places = Places::of(registry, document);
    let fold_at = |trace: R, window: Window| -> Result<(Fold, Option<u64>), Failure> {
        let reader = TraceReader::<_, D::Message>::new(trace).map_err(|e| unreadable(&e))?;
        let seed = reader.header().seed;
        let fold = metrics::fold::<_, D>(reader, &places, window)
            .map_err(|e| from_fold_error(e, unreadable))?;
        Ok((fold, seed))
    };
    let rule = warm_up::Rule::of(document);
    // The end is in the trace's last record: a fixed warm-up past it takes the run.
    let (first, seed) = match rule {
        Some(warm_up::Rule::Fixed(_)) => {
            let (whole, _) = fold_at(trace.clone(), Window::WHOLE)?;
            fold_at(trace.clone(), warm_up::first_window(rule, whole.end_time()))?
        }
        Some(warm_up::Rule::Mser5 { .. }) | None => {
            fold_at(trace.clone(), warm_up::first_window(rule, SimTime::START))?
        }
    };
    let (fold, _) = warm_up::own_warm_up(rule, first, |start| {
        fold_at(trace, Window::from(start)).map(|(fold, _)| fold)
    })?;
    let end = SimDuration::from_nanos(fold.end_time().as_nanos());
    let metrics = run_metrics(registry, document, &fold, seed, end);
    let unreported = unreported(document, &metrics);
    Ok((metrics, unreported))
}

/// MSER-5 on the mean system WIP of these traces of `model`, in the order given: the
/// warm-up a steady-state experiment whose pilot runs are these would state
/// (ADR-0026 §3, ADR-0030), without `pilot_seeds`, which only the experiment knows. The
/// WIP is averaged over each thousandth of the model's horizon, whatever warm-up rule
/// the model declares, so a model's runs can be read without a store, as the warm-up
/// recovery test does.
///
/// # Errors
///
/// A [`Failure`] as for [`metrics_of_trace`], for each trace.
///
/// ```
/// use taktsim_components::RunOptions;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: steady_state, horizon: 1h, warm_up: {detect: mser5}}\n\
///      components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// let traces: Vec<Vec<u8>> = (1..=3)
///     .map(|seed| Ok(registry.prepare(&model, RunOptions::new().seed(seed))?.run_traced(Vec::new())?.0))
///     .collect::<Result<_, Box<dyn std::error::Error>>>()?;
/// let warm_up = taktsim_run::detect_warm_up(&registry, &model, traces.iter().map(Vec::as_slice))?;
/// let mser5 = warm_up.mser5.ok_or("detected")?;
/// assert_eq!((mser5.replications, mser5.observations, mser5.interval.to_string()), (3, 1000, "3.6s".to_owned()));
/// // A source straight into a sink holds no WIP, so nothing is left out.
/// assert_eq!(warm_up.length.to_string(), "0s");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn detect_warm_up<D: Domain, R: Read>(
    registry: &Registry<D>,
    model: &Model,
    traces: impl IntoIterator<Item = R>,
) -> Result<WarmUpReport, Failure> {
    let unreadable = |e: &taktsim_trace::ReadError| {
        Failure::one(
            FailureClass::Io,
            Diagnostic::error("store.read", format!("the trace: {e}")).at("<trace>"),
        )
    };
    let document = model.document();
    let places = Places::of(registry, document);
    let interval = taktsim_model::WarmUp::interval(document.experiment().horizon());
    let window = Window {
        start: SimTime::START,
        sample: Some(interval),
    };
    let mut series = Vec::new();
    let mut end = SimTime::START;
    for trace in traces {
        let reader = TraceReader::<_, D::Message>::new(trace).map_err(|e| unreadable(&e))?;
        let fold = metrics::fold::<_, D>(reader, &places, window)
            .map_err(|e| from_fold_error(e, unreadable))?;
        end = fold.end_time();
        series.push(fold.wip_means().unwrap_or_default());
    }
    warm_up::detect(&series, interval, end)
}

/// What can be said of a run with this seed (ADR-0024 §4).
fn run_accuracy(seed: Option<u64>) -> Accuracy {
    if seed.is_some() {
        Accuracy::none(
            NoIntervalReason::SingleReplication,
            "one replication has no interval; run several seeds",
        )
    } else {
        Accuracy::none(
            NoIntervalReason::NoRandomDraws,
            "the model draws nothing, so the number is exact for this model; it says nothing about how well the model fits reality",
        )
    }
}

/// The metrics of one fold.
fn run_metrics<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    fold: &Fold,
    seed: Option<u64>,
    end: SimDuration,
) -> Vec<Metric> {
    let accuracy = run_accuracy(seed);
    let specs = metrics::kpi_specs(registry, document);
    let targets = metrics::targets(document);
    // With no seed there is no interval to compare: the target is stated, and `reached`
    // left out (ADR-0025 §5).
    let stated = seed.is_none().then_some(&targets);
    fold.metrics(document, registry.roles(), &specs, end, (&accuracy, stated))
}

/// The `shifts` block of one fold (ADR-0037 §8): `None` without a calendar.
fn run_shifts<D: Domain>(
    registry: &Registry<D>,
    (document, places): (&Document, &Places),
    fold: &Fold,
    seed: Option<u64>,
    end: SimDuration,
) -> Option<Vec<ShiftEntry>> {
    let specs = metrics::kpi_specs(registry, document);
    fold.shifts(
        places,
        (document, registry.roles()),
        &specs,
        end,
        &run_accuracy(seed),
    )
}

/// Runs into the temporary directory, returning the report and its trace's summary.
fn write_trace<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    options: RunOptions<'_>,
    temp: &TempRun,
) -> Result<(RunReport, Summary), Failure> {
    let document = model.document();
    let prepared = registry
        .prepare(model, options)
        .map_err(|e| from_run_failure(e, document))?;
    let path = temp.file(TRACE_FILE);
    let file = File::create(&path).map_err(|e| io_failure("store.write", &path, &e))?;
    let (mut out, report) = prepared
        .run_traced(BufWriter::new(file))
        .map_err(|e| from_run_failure(e, document))?;
    out.flush()
        .map_err(|e| io_failure("store.write", &path, &e))?;
    let written = report.trace.ok_or_else(|| {
        Failure::one(
            FailureClass::Internal,
            Diagnostic::error("internal.no_trace", "a traced run reported no trace"),
        )
    })?;
    Ok((report, written))
}

/// The check run (ADR-0024 §5): a run that claims to draw nothing and reached its
/// end is replayed against an engine with a different internal seed, before it is
/// stored. It asks what matters: whether the trace depends on the seed.
fn check_no_draw_claim<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    trace: &Path,
    fold: &Fold,
) -> Result<(), Failure> {
    let file = File::open(trace).map_err(|e| io_failure("store.read", trace, &e))?;
    let checked = registry
        .prepare(model, RunOptions::new().no_seed_check())
        .and_then(|prepared| prepared.replay(BufReader::new(file)));
    match checked {
        Ok(_) => Ok(()),
        Err(RunFailure::Replay(error)) if matches!(*error, ReplayError::Trace(_)) => {
            Err(unreadable_trace(trace, &error))
        }
        Err(error) => Err(no_draw_claim_false(&error, fold)),
    }
}

/// A run that claims to draw nothing, and does not, as `how` shows.
fn no_draw_claim_false(how: &dyn std::fmt::Display, fold: &Fold) -> Failure {
    run_failed(
        "run.no_draw_claim_false",
        format!("this model claims to draw nothing, but another seed gives another run: {how}"),
        fold,
    )
}

/// Whether the run ended because no event was left, before or after its end.
fn has_come_to_rest(report: &RunReport) -> bool {
    report.summary.outcome == RunOutcome::Idle && !report.wait_never_ends
}

/// The checks of a run that has ended, however it was read: the trace against the
/// engine's own counts, and how it ended (ADR-0024 §3): the stop reason, and whether the
/// run is complete.
fn checked_ending(
    document: &Document,
    report: &RunReport,
    fold: &Fold,
) -> Result<(&'static str, bool), Failure> {
    if let Some((what, sum, counter)) = fold.differs_from(&report.items) {
        return Err(run_failed(
            "run.metrics_differ",
            format!("the trace says {sum} items {what}, the engine counted {counter}"),
            fold,
        ));
    }
    match ending::ending(
        report.summary.outcome,
        fold.items_alive(),
        report.wait_never_ends,
        !document.orders().is_empty(),
    ) {
        Ending::Ended {
            stop_reason,
            complete,
        } => Ok((stop_reason, complete)),
        Ending::Stalled => Err(run_failed(
            "run.stalled",
            format!(
                "no event is left and {} items are still in the system: a lost wake-up, or a broken component type",
                fold.items_alive()
            ),
            fold,
        )),
    }
}

/// Everything about a finished run that goes into its result.
struct Finished<'a> {
    id: Option<&'a RunId>,
    seed: Option<u64>,
    stop_reason: &'static str,
    complete: bool,
    report: &'a RunReport,
    /// How many events and records the run has.
    counted: (u64, u64),
    /// Its trace, if it was written: always when it has an id.
    written: Option<&'a Summary>,
    fold: &'a Fold,
    warm_up: Option<&'a WarmUpReport>,
}

/// The result of a run.
fn result_document<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    finished: &Finished<'_>,
) -> Result<ResultDocument, Failure> {
    let places = Places::of(registry, model.document());
    result_over(registry, model, finished, &places)
}

/// The result of a run that was folded over the shifts of `places`.
fn result_over<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    finished: &Finished<'_>,
    places: &Places,
) -> Result<ResultDocument, Failure> {
    let Finished {
        id,
        seed,
        stop_reason,
        complete,
        report,
        counted: (events, records),
        written,
        fold,
        warm_up,
    } = finished;
    let document = model.document();
    let end = SimDuration::from_nanos(report.summary.now.as_nanos());
    let experiment_id = id
        .map(|id| ExperimentId::over([(*id).clone()]))
        .transpose()
        .map_err(|e| {
            Failure::one(
                FailureClass::Internal,
                Diagnostic::error("internal.experiment_id", e.to_string()),
            )
        })?;
    let trace = id.zip(*written).map(|(id, written)| TraceRef {
        path: format!("runs/{id}/{TRACE_FILE}"),
        bytes: written.bytes,
        trace_format: u32::from(FORMAT_VERSION),
        record_format: RECORD_FORMAT.to_owned(),
        message_format: <D::Message as TraceMessage>::FORMAT.to_owned(),
        stream_hash: written.hash,
    });
    let metrics = run_metrics(registry, document, fold, *seed, end);
    let shifts = run_shifts(registry, (document, places), fold, *seed, end);
    Ok(ResultDocument {
        complete: *complete,
        experiment_id,
        stop_reason: (*stop_reason).to_owned(),
        provenance: Provenance {
            engine: ENGINE_NAME.to_owned(),
            engine_version: ENGINE_VERSION.to_owned(),
            package: D::PACKAGE.to_owned(),
            package_version: D::PACKAGE_VERSION.to_owned(),
            model_hash: model.hash(),
            system_hash: model.system_hash(),
            platform: platform(),
            seeds: seed.iter().copied().collect(),
        },
        runs: vec![RunEntry {
            complete: *complete,
            stop_reason: (*stop_reason).to_owned(),
            end_time: end,
            events: *events,
            records: *records,
            run_id: id.map(|id| (*id).clone()),
            seed: *seed,
            trace,
        }],
        unreported: unreported(document, &metrics),
        metrics,
        warm_up: warm_up.cloned(),
        shifts,
    })
}

/// Runs a model into the store and returns its result (ADR-0024 §3, §8).
///
/// A run that reached its end is checked, kept and named by its run id. A run
/// stopped by a limit has `complete: false`, is not kept and has no id; it is still
/// returned. A stored run is returned without running, unless the request says not
/// to reuse it; then the new run's trace and result are compared with it, it is
/// never overwritten, and on a match its stored bytes are returned.
///
/// # Errors
///
/// A [`Failure`]: `Invalid` if the model does not load or has no seed it needs,
/// `RunFailed` if the run breaks an invariant, stalls, differs from the stored run
/// or its claim of drawing nothing is false, `Io` if a file or the store fails.
/// Nothing is stored after any of these.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, RunRequest, Store, run};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-run-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let source = ModelSource::Text(model, Format::Yaml);
///
/// // Draws nothing, so no seed.
/// let exact = run(&registry, source, &RunRequest::new(), &store)?;
/// assert!(exact.result.provenance.seeds.is_empty());
/// assert_eq!(exact.model_name, "m");
/// assert!(exact.result.runs[0].run_id.is_some());
///
/// // Stopped by a limit: partial, not kept, no id.
/// let mut limited = RunRequest::new();
/// limited.max_events = Some(1);
/// limited.reuse = false;
/// let partial = run(&registry, source, &limited, &store)?;
/// assert!(!partial.result.complete);
/// assert_eq!(partial.result.stop_reason, "event_limit");
/// assert_eq!(partial.result.experiment_id, None);
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn run<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    request: &RunRequest<'_>,
    store: &Store,
) -> Result<RunResponse, Failure> {
    run_with_early_warnings(registry, source, request, store, &|_| {})
}

/// [`run`], which also calls `early` with a warning that helps only while the call still
/// runs, as soon as it is known: `run.large_traces`, once the first run it computes shows
/// that the traces of the call may take 1 GiB or more in the store (ADR-0033 §7).
/// `early` is called on this thread, at most once; the warning is in
/// [`RunResponse::warnings`] too.
///
/// # Errors
///
/// Those of [`run`].
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, RunRequest, Store, run_with_early_warnings};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-early-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let source = ModelSource::Text(model, Format::Yaml);
///
/// // An hour of one machine writes a small trace: nothing is said.
/// let early = |warning: &taktsim_run::Diagnostic| eprintln!("{}", warning.message);
/// let response = run_with_early_warnings(&registry, source, &RunRequest::new(), &store, &early)?;
/// assert!(response.warnings.is_empty());
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn run_with_early_warnings<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    request: &RunRequest<'_>,
    store: &Store,
    early: &dyn Fn(&Diagnostic),
) -> Result<RunResponse, Failure> {
    run_within(registry, source, request, store, (Limits::DEFAULT, early))
}

/// [`run_with_early_warnings`] within these limits, which a test makes small.
fn run_within<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    request: &RunRequest<'_>,
    store: &Store,
    (limits, early): (Limits, &dyn Fn(&Diagnostic)),
) -> Result<RunResponse, Failure> {
    horizon_overlap(request)?;
    let model = source
        .load(registry, request.overrides)
        .map_err(|errors| Failure::from_load(&errors))?;
    let model = match request.horizon {
        Some(horizon) => {
            let model = model
                .with_horizon(horizon)
                .map_err(|errors| horizon_refused(&errors))?;
            // The rules that read the horizon hold for another one too: no more
            // shifts than a calendar may have (ADR-0037 §8).
            let mut findings = taktsim_model::Findings::new();
            registry.catalog().check(model.document(), &mut findings);
            findings
                .finish()
                .map_err(|errors| horizon_refused(&errors))?;
            model
        }
        None => model,
    };
    let document = model.document();
    let detected = matches!(
        warm_up::Rule::of(document),
        Some(warm_up::Rule::Mser5 { .. })
    );
    if request.no_traces && detected {
        return Err(no_traces_with_detected_warm_up());
    }
    let space = TraceSpace::new(limits, !detected, early);
    let asked = Asked {
        request,
        space: &space,
    };
    let draws = registry.draws_random(document);
    let mode = seeds::plan(draws, request, document)?;
    let mut response = match mode {
        Mode::One(seeding) => {
            let one = run_one(registry, &model, seeding.seed, request, store)?;
            let traces_kept_anyway = u32::from(
                request.no_traces && !one.reused && keeps_its_trace(registry, &model, &one.result),
            );
            if !request.no_traces
                && !one.reused
                && one.partial.is_none()
                && let [run] = one.result.runs.as_slice()
                && let (Some(id), Some(trace)) = (&run.run_id, &run.trace)
            {
                space.after_one(trace.bytes, id);
            }
            let ended = match one.partial {
                None | Some(RunOutcome::Horizon | RunOutcome::Idle) => Ended::Complete,
                Some(RunOutcome::EventLimit) => Ended::EventLimit,
                Some(RunOutcome::Cancelled) => Ended::Cancelled,
            };
            Ok(RunResponse {
                model_name: document.model().name().to_owned(),
                runs_reused: u32::from(one.reused),
                runs_kept: u32::from(one.partial.is_none()),
                traces_missing: admin::traces_missing(store, &one.result),
                result: one.result,
                text: one.text,
                reused: one.reused,
                warnings: seeding.warnings,
                ended,
                progress: None,
                traces_kept_anyway,
                more_seeds: compare_advice::some_more_seeds(document, draws),
            })
        }
        Mode::List { seeds } => {
            experiment::run_experiment(registry, &model, SeedList::List(&seeds), asked, store)
        }
        Mode::Sequence { first, max_runs } => experiment::run_experiment(
            registry,
            &model,
            SeedList::Sequence {
                first,
                count: max_runs,
            },
            asked,
            store,
        ),
    }?;
    response.warnings.splice(0..0, model_warnings(&model));
    response.warnings.extend(space.into_warning());
    Ok(response)
}

/// `--no-traces` on a model whose warm-up MSER-5 detects: refused, nothing run
/// (ADR-0033 §7, W1). Three of the four places an experiment reads a stored trace
/// exist only for such a warm-up.
fn no_traces_with_detected_warm_up() -> Failure {
    Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "run.no_traces_with_detected_warm_up",
            "an experiment whose warm-up MSER-5 detects reads every run's trace, so its runs keep them: run it once with its traces, and copy its result's `warm_up.length` into the model, such as `warm_up: 288min`",
        )
        .at("--no-traces")
        .found("warm_up: {detect: mser5}")
        .allowed("a terminating experiment, or a fixed warm-up such as `warm_up: 2h`")
        .example("warm_up: 2h"),
    )
}

/// Whether a run of `model` with this result keeps its trace under `--no-traces`:
/// its result cannot state the units inside at its end, which an experiment then
/// reads from its trace (ADR-0033 §7).
fn keeps_its_trace<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    result: &ResultDocument,
) -> bool {
    experiment::units_inside_unstated(registry, model.document(), result)
}

/// One run's result, and how it ended.
#[derive(Debug)]
pub(crate) struct One {
    pub(crate) result: ResultDocument,
    /// The result as a document: the bytes in the store for a run that is kept or
    /// reused (ADR-0024 §3).
    pub(crate) text: String,
    pub(crate) reused: bool,
    /// How a partial run stopped; `None` for one that reached its end.
    pub(crate) partial: Option<RunOutcome>,
}

/// A run that reached its end and waits in `tmp/` to be committed (ADR-0025 §8).
/// Dropped, it leaves nothing behind.
#[derive(Debug)]
pub(crate) struct Ready {
    temp: TempRun,
    id: RunId,
    written: Summary,
    pub(crate) result: ResultDocument,
    /// The bytes of `result` written beside it.
    text: String,
    /// What one replication like this takes in memory, in bytes.
    pub(crate) memory: u64,
    /// Whether its trace is kept: always, unless `--no-traces` is given and its
    /// result states the units inside at its end (ADR-0033 §7).
    keep_trace: bool,
}

impl Ready {
    /// The size of the trace it wrote, in bytes, whether or not it is kept.
    pub(crate) const fn trace_bytes(&self) -> u64 {
        self.written.bytes
    }
}

/// What running one replication gave, before anything is committed.
#[derive(Debug)]
pub(crate) enum Worked {
    /// It reached its end: commit it to keep it.
    Ready(Box<Ready>),
    /// A limit or the cancel flag stopped it: it is not kept.
    Partial(Box<One>),
}

/// The stored run of `model` with `seed`, if the request reuses one, checked against
/// the id it is filed under (ADR-0024 §6, §8).
fn stored<D: Domain>(
    model: &Model,
    seed: Option<u64>,
    request: &RunRequest<'_>,
    store: &Store,
) -> Result<Option<One>, Failure> {
    if !request.reuse {
        return Ok(None);
    }
    let id = run_id::<D>(model, seed)?;
    Ok(read_filed(store, &id, model)?.map(|stored| One {
        result: stored.document,
        text: stored.text,
        reused: true,
        partial: None,
    }))
}

/// The stored result of the run `id` of `model`, if it is in the store, once it is
/// checked to be that run's: every path that reads a run's result back, reused or
/// just committed, reads it here.
fn read_filed(store: &Store, id: &RunId, model: &Model) -> Result<Option<StoredResult>, Failure> {
    let stored = store.read_result(id)?;
    if let Some(stored) = &stored {
        check_filed_under(&stored.document, id, model)?;
    }
    Ok(stored)
}

/// One run of `model` with `seed`, from the store or run and kept (ADR-0024 §3, §8).
fn run_one<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    seed: Option<u64>,
    request: &RunRequest<'_>,
    store: &Store,
) -> Result<One, Failure> {
    if let Some(one) = stored::<D>(model, seed, request, store)? {
        return Ok(one);
    }
    match work_one(registry, model, seed, request, request.cancel, store)? {
        Worked::Partial(one) => Ok(*one),
        Worked::Ready(ready) => {
            let stored = commit(store, model, *ready)?;
            Ok(One {
                result: stored.document,
                text: stored.text,
                reused: false,
                partial: None,
            })
        }
    }
}

/// Runs `model` with `seed` into `tmp/`, folds it and writes its result there; a
/// worker's part (ADR-0025 §8). `cancel` cuts it.
fn work_one<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    seed: Option<u64>,
    request: &RunRequest<'_>,
    cancel: Option<&AtomicBool>,
    store: &Store,
) -> Result<Worked, Failure> {
    let document = model.document();
    let id = run_id::<D>(model, seed)?;
    let temp = store.begin()?;
    let model_path = temp.file(MODEL_FILE);
    std::fs::write(&model_path, model.canonical_json())
        .map_err(|e| io_failure("store.write", &model_path, &e))?;
    let (report, written) = write_trace(registry, model, options(request, seed, cancel), &temp)?;
    let trace_path = temp.file(TRACE_FILE);
    let places = Places::of(registry, document);
    // A steady-state run's own result leaves out its own warm-up (ADR-0026 §4).
    let rule = warm_up::Rule::of(document);
    let first = fold_trace::<D>(
        &trace_path,
        &places,
        warm_up::first_window(rule, report.summary.now),
    )?;
    let (fold, warm_up) = warm_up::own_warm_up(rule, first, |start| {
        fold_trace::<D>(&trace_path, &places, Window::from(start))
    })?;
    let nothing_happens = has_come_to_rest(&report);
    waiting::standstill::check(registry, document, &trace_path, seed, nothing_happens)?;
    let (stop_reason, complete) = checked_ending(document, &report, &fold)?;
    let finished = |id| Finished {
        id,
        seed,
        stop_reason,
        complete,
        report: &report,
        counted: (written.events, written.records),
        written: Some(&written),
        fold: &fold,
        warm_up: warm_up.as_ref(),
    };
    if !complete {
        let result = result_document(registry, model, &finished(None))?;
        return Ok(Worked::Partial(Box::new(One {
            text: result.to_text(),
            result,
            reused: false,
            partial: Some(report.summary.outcome),
        })));
    }
    if seed.is_none() {
        check_no_draw_claim(registry, model, &trace_path, &fold)?;
    }
    let result = result_document(registry, model, &finished(Some(&id)))?;
    let text = result.to_text();
    let result_path = temp.file(RESULT_FILE);
    std::fs::write(&result_path, &text).map_err(|e| io_failure("store.write", &result_path, &e))?;
    let keep_trace = !request.no_traces || keeps_its_trace(registry, model, &result);
    if !keep_trace {
        // Now, not when it is committed: a run that waits for the seeds before it would
        // hold the space (issue #137).
        std::fs::remove_file(&trace_path)
            .map_err(|e| io_failure("store.write", &trace_path, &e))?;
    }
    Ok(Worked::Ready(Box::new(Ready {
        keep_trace,
        memory: fold.memory_estimate(places.orders().count()),
        temp,
        id,
        written,
        result,
        text,
    })))
}

/// Renames a finished run of `model` into the store: the coordinator's part. A run
/// with its id already there is checked and compared as in M7, and never
/// overwritten; its stored bytes are returned (ADR-0024 §8). A run kept without its
/// trace deleted it once it was folded; a stored run without its trace gets this one back once
/// the two compare equal, unless this one is not kept either (ADR-0033 §7).
fn commit(store: &Store, model: &Model, ready: Ready) -> Result<StoredResult, Failure> {
    match store.commit(&ready.temp, &ready.id)? {
        Commit::Stored => Ok(StoredResult {
            document: ready.result,
            text: ready.text,
        }),
        Commit::AlreadyThere => {
            let stored =
                compare_with_stored(store, &ready.id, model, &ready.result, &ready.written)?;
            if ready.keep_trace {
                store.give_back_trace(&ready.temp.file(TRACE_FILE), &ready.id)?;
            }
            Ok(stored)
        }
    }
}

/// The options of a run with this seed, cut by `cancel`.
fn options<'a>(
    request: &RunRequest<'_>,
    seed: Option<u64>,
    cancel: Option<&'a AtomicBool>,
) -> RunOptions<'a> {
    let mut options = match seed {
        Some(seed) => RunOptions::new().seed(seed),
        None => RunOptions::new().no_seed(),
    };
    if let Some(max_events) = request.max_events {
        options = options.max_events(max_events);
    }
    if let Some(cancel) = cancel {
        options = options.cancel_on(cancel);
    }
    options
}

/// A failure of a stored run whose files disagree: exit code 2.
pub(crate) fn stored_run_differs(what: String) -> Failure {
    Failure::one(
        FailureClass::RunFailed,
        Diagnostic::error("run.stored_run_differs", what).at("--store"),
    )
}

/// A run's id is computed from what it ran, so its result can be checked against the
/// directory it is filed under (spec §5, ADR-0024 §6). A result that says or computes
/// to another id, states hashes other than `model`'s, names a trace other than the
/// one filed beside it, or holds more than its one run, is not this run's, and must
/// not be returned as this run.
pub(crate) fn check_filed_under(
    result: &ResultDocument,
    id: &RunId,
    model: &Model,
) -> Result<(), Failure> {
    let disagrees = |what: &str| {
        stored_run_differs(format!(
            "the result filed under run {id} is not that run's: {what}"
        ))
    };
    let provenance = &result.provenance;
    let [run] = result.runs.as_slice() else {
        return Err(disagrees(if result.runs.is_empty() {
            "it names no run"
        } else {
            "it states more than its one run"
        }));
    };
    if run.run_id.as_ref() != Some(id) {
        return Err(disagrees("it states another run id"));
    }
    // A partial run is never stored (ADR-0024 §8).
    if !result.complete || !run.complete {
        return Err(disagrees("it says it is partial"));
    }
    let experiment = ExperimentId::over([id.clone()]).map_err(|e| {
        Failure::one(
            FailureClass::Internal,
            Diagnostic::error("internal.experiment_id", e.to_string()),
        )
    })?;
    if result.experiment_id.as_ref() != Some(&experiment) {
        return Err(disagrees("it states another experiment id than its run's"));
    }
    if provenance.seeds.as_slice() != run.seed.as_slice() {
        return Err(disagrees("its provenance states another seed than its run"));
    }
    if provenance.model_hash != model.hash() || provenance.system_hash != model.system_hash() {
        return Err(disagrees("it does not state the hashes of its model"));
    }
    let Some(trace) = &run.trace else {
        return Err(disagrees("it names no trace"));
    };
    if trace.path != format!("runs/{id}/{TRACE_FILE}") {
        return Err(disagrees(
            "it names another trace than the one filed with it",
        ));
    }
    let inputs = RunIdInputs {
        engine: &provenance.engine,
        engine_version: &provenance.engine_version,
        record_format: &trace.record_format,
        package: &provenance.package,
        package_version: &provenance.package_version,
        message_format: &trace.message_format,
        model_hash: provenance.model_hash,
        seed: run.seed,
    };
    if RunId::of(&inputs).as_ref() != Ok(id) {
        return Err(disagrees("what it states computes to another id"));
    }
    Ok(())
}

/// An experiment's id is computed from its runs, so a stored experiment document
/// can be checked against the directory it is filed under, as a run's result is
/// (ADR-0024 §6, ADR-0025 §10). `made` is the document of the counted runs, each
/// read back from its own checked result. A stored document that states another
/// id, runs whose ids compute to another one, runs or seeds other than the counted
/// ones, hashes other than the model's, or another `complete`, is not this
/// experiment's, and must not be returned as it.
fn check_experiment_filed_under(
    stored: &ResultDocument,
    id: &ExperimentId,
    made: &ResultDocument,
) -> Result<(), Failure> {
    let disagrees = |what: &str| {
        stored_run_differs(format!(
            "the result filed under experiment {id} is not that experiment's: {what}"
        ))
    };
    if stored.experiment_id.as_ref() != Some(id) {
        return Err(disagrees("it states another experiment id"));
    }
    let ids: Option<Vec<RunId>> = stored.runs.iter().map(|run| run.run_id.clone()).collect();
    let computed = ids.map(ExperimentId::over).and_then(Result::ok);
    if computed.as_ref() != Some(id) {
        return Err(disagrees("its runs compute to another experiment id"));
    }
    if stored.runs != made.runs {
        return Err(disagrees("it states other runs than the counted ones"));
    }
    let seeds: Vec<u64> = stored.runs.iter().filter_map(|run| run.seed).collect();
    if stored.provenance.seeds != seeds {
        return Err(disagrees("its provenance states other seeds than its runs"));
    }
    if stored.provenance.model_hash != made.provenance.model_hash
        || stored.provenance.system_hash != made.provenance.system_hash
    {
        return Err(disagrees("it does not state the hashes of its model"));
    }
    if stored.complete != made.complete {
        return Err(disagrees(if stored.complete {
            "it says it is complete, and these runs are not"
        } else {
            "it says it is partial, and these runs are complete"
        }));
    }
    Ok(())
}

/// A run with this id is in the store already: it must be the run just made. Its
/// stream must be the same, or the engine changed or determinism broke; and so must
/// everything its result states but `provenance.platform`, or the stored numbers
/// are not this run's (ADR-0024 §8). The stored bytes are returned, so a key this
/// build does not read is kept.
fn compare_with_stored(
    store: &Store,
    id: &RunId,
    model: &Model,
    result: &ResultDocument,
    written: &Summary,
) -> Result<StoredResult, Failure> {
    let stored = read_filed(store, id, model)?;
    let stored_hash = stored
        .iter()
        .flat_map(|stored| &stored.document.runs)
        .find_map(|run| run.trace.as_ref())
        .map(|trace| trace.stream_hash);
    let stored = match stored {
        Some(stored) if stored_hash == Some(written.hash) => stored,
        Some(_) | None => {
            return Err(Failure::one(
                FailureClass::RunFailed,
                Diagnostic::error(
                    "run.store_differs",
                    format!(
                        "run {id} is in the store with another trace: the engine changed or determinism broke"
                    ),
                )
                .at("--no-reuse")
                .found(written.hash.to_string())
                .allowed(
                    stored_hash.map_or_else(|| "no stored hash".to_owned(), |h| h.to_string()),
                ),
            ));
        }
    };
    let mut made = result.clone();
    made.provenance
        .platform
        .clone_from(&stored.document.provenance.platform);
    let (made, kept) = (made.encode(), stored.document.encode());
    let differs = made
        .as_object()
        .into_iter()
        .flatten()
        .find(|(key, value)| kept[key.as_str()] != **value);
    if let Some((key, value)) = differs {
        return Err(Failure::one(
            FailureClass::RunFailed,
            Diagnostic::error(
                "run.store_differs",
                format!(
                    "run {id} is in the store with the same trace but another `{key}`: the stored result is not what this run gives"
                ),
            )
            .at("--no-reuse")
            .found(value.to_string())
            .allowed(kept[key.as_str()].to_string()),
        ));
    }
    Ok(stored)
}

/// The header of the stored trace at `path` must name the stored model and the
/// result's seed (ADR-0024 §1). Replay compares the records, which two models
/// that differ only in, say, their name share, and it skips the seed of a trace
/// that states none; so a trace copied from another run would replay.
fn check_trace_header<D: Domain>(
    path: &Path,
    model: &Model,
    seed: Option<u64>,
    id: &RunId,
) -> Result<(), Failure> {
    let file = File::open(path).map_err(|e| io_failure("store.read", path, &e))?;
    let reader = TraceReader::<_, D::Message>::new(BufReader::new(file))
        .map_err(|e| unreadable_trace(path, &e))?;
    header_of_the_run(reader.header(), model, seed, id)
}

/// What [`check_trace_header`] checks, of a header that was read.
fn header_of_the_run(
    header: &taktsim_trace::Header,
    model: &Model,
    seed: Option<u64>,
    id: &RunId,
) -> Result<(), Failure> {
    let seed_text =
        |seed: Option<u64>| seed.map_or_else(|| "no seed".to_owned(), |s| s.to_string());
    let differs = if header.model_hash.as_bytes() != model.hash().as_bytes() {
        Some((
            "model hash",
            header.model_hash.to_string(),
            model.hash().to_string(),
        ))
    } else if header.system_hash.as_bytes() != model.system_hash().as_bytes() {
        Some((
            "system hash",
            header.system_hash.to_string(),
            model.system_hash().to_string(),
        ))
    } else if header.seed != seed {
        Some(("seed", seed_text(header.seed), seed_text(seed)))
    } else {
        None
    };
    let Some((what, found, allowed)) = differs else {
        return Ok(());
    };
    Err(Failure::one(
        FailureClass::RunFailed,
        Diagnostic::error(
            "run.stored_run_differs",
            format!(
                "the trace of run {id} states another {what} than its stored model and result: it is another run's trace"
            ),
        )
        .at("--store")
        .found(found)
        .allowed(allowed),
    ))
}

/// The stored model of the run `id`.
pub(crate) fn stored_model<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    id: &RunId,
) -> Result<Model, Failure> {
    let model_path = store.run_file(id, MODEL_FILE);
    let text = std::fs::read_to_string(&model_path)
        .map_err(|e| io_failure("store.read", &model_path, &e))?;
    Loader::new(registry.catalog())
        .load_str(&text, Format::Json)
        .map_err(|errors| {
            // The caller gave an id, not this file: the fault is in the store.
            let mut line = Diagnostic::error(
                "store.read",
                format!("{} is not a model this build loads", model_path.display()),
            )
            .at("--store")
            .found(errors.first().to_string())
            .allowed("the canonical model this build stored with the run");
            line.file = Some(model_path.display().to_string());
            Failure::one(FailureClass::Io, line)
        })
}

/// Replays the stored run `id` against this registry, after checking the stored
/// model against the trace header's hashes and the result's seed, the stored model
/// against the result's hashes, the running package against the result's
/// provenance and the result against the id it is filed under; the replay's stream
/// hash, records and events must then be what the result states. A run with no seed
/// is replayed under a different internal seed, so a false claim of drawing nothing
/// diverges (ADR-0024 §1, §5).
///
/// # Errors
///
/// A [`Failure`]: `Invalid` for an id that is not in the store, or a run stored
/// without its trace (`trace.not_kept`, ADR-0033 §7), `Io` if a stored
/// file cannot be read, or does not read as what it is (a damaged trace, a model
/// this build does not load), `RunFailed` if the stored files disagree, the package
/// differs or the replay diverges.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, RunRequest, Store, replay_stored, run};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-replay-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
///              flow: [[source, sink]]\n";
/// let response = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
/// let id = response.result.runs[0].run_id.as_ref().ok_or("kept")?;
/// let replayed = replay_stored(&registry, &store, id)?;
/// assert_eq!(Some(replayed.stream_hash), response.result.runs[0].trace.as_ref().map(|t| t.stream_hash));
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn replay_stored<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    id: &RunId,
) -> Result<ReplaySummary, Failure> {
    let Some(StoredResult {
        document: result, ..
    }) = store.read_result(id)?
    else {
        return Err(Failure::one(
            FailureClass::Invalid,
            store.unknown_id(
                "<run-id>",
                id.as_str(),
                format!("no run {id} in the store"),
                "the id of a run in the store, as `taktsim store list` gives it",
                store.first_traced_run().map(|held| held.to_string()),
            ),
        ));
    };
    let provenance = &result.provenance;
    if provenance.package != D::PACKAGE || provenance.package_version != D::PACKAGE_VERSION {
        return Err(stored_run_differs(format!(
            "run {id} came from package {} {}, this is {} {}; replay it with the package that wrote it",
            provenance.package,
            provenance.package_version,
            D::PACKAGE,
            D::PACKAGE_VERSION
        )));
    }
    let model = stored_model(registry, store, id)?;
    check_filed_under(&result, id, &model)?;
    let trace_path = store.run_file(id, TRACE_FILE);
    let seed = result.runs.first().and_then(|run| run.seed);
    let document = model.document();
    if !trace_path.is_file() {
        return Err(query::not_kept(store, id, seed));
    }
    check_trace_header::<D>(&trace_path, &model, seed, id)?;
    let file = File::open(&trace_path).map_err(|e| io_failure("store.read", &trace_path, &e))?;
    let options = seed.map_or_else(
        || RunOptions::new().no_seed_check(),
        |seed| RunOptions::new().seed(seed),
    );
    let replayed = registry
        .prepare(&model, options)
        .and_then(|prepared| prepared.replay(BufReader::new(file)))
        .map_err(|e| {
            if let RunFailure::Replay(error) = &e
                && let ReplayError::Trace(read) = &**error
            {
                return unreadable_trace(&trace_path, read);
            }
            from_run_failure(e, document)
        })?;
    let stated = result.runs.first().and_then(|run| {
        let trace = run.trace.as_ref()?;
        Some((trace.stream_hash, run.records, run.events))
    });
    if stated != Some((replayed.hash, replayed.records, replayed.events)) {
        return Err(stored_run_differs(format!(
            "the result of run {id} does not state the stream hash, records and events of its trace"
        )));
    }
    Ok(ReplaySummary {
        records: replayed.records,
        events: replayed.events,
        stream_hash: replayed.hash,
    })
}

#[cfg(test)]
mod tests {
    use taktsim_components::Flow;

    use super::*;

    /// A check run that cannot read the trace is a file that failed (exit 7), not a
    /// model that lies about drawing nothing (exit 2): only a damaged trace reaches
    /// that arm, and no run writes one.
    #[test]
    fn a_trace_the_check_run_cannot_read_is_an_io_failure() {
        let registry = taktsim_components::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(
                "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
                 components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
                 flow: [[source, cut, sink]]\n",
                Format::Yaml,
            )
            .unwrap();
        let (trace, _) = registry
            .prepare(&model, RunOptions::new().no_seed())
            .unwrap()
            .run_traced(Vec::new())
            .unwrap();
        let dir =
            std::env::temp_dir().join(format!("taktsim-run-check-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(TRACE_FILE);
        std::fs::write(&path, &trace).unwrap();
        let places = Places::of(&registry, model.document());
        let fold = fold_trace::<Flow>(&path, &places, Window::WHOLE).unwrap();
        assert!(check_no_draw_claim(&registry, &model, &path, &fold).is_ok());

        std::fs::write(&path, &trace[..trace.len() / 2]).unwrap();
        let failure = check_no_draw_claim(&registry, &model, &path, &fold).unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(failure.class, FailureClass::Io);
        assert_eq!(failure.diagnostics[0].type_name, "store.read");
        assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--store"));
    }

    /// An hour that draws, with this experiment.
    fn hour(experiment: &str) -> String {
        format!(
            "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{{experiment}}}\n\
             components: [{{id: source, type: Source, interarrival: {{dist: exponential, mean: 1min}}}}, {{id: sink, type: Sink}}]\n\
             flow: [[source, sink]]\n"
        )
    }

    /// Runs the seeds within the limits, `early` seeing the store as it is then.
    fn within(
        yaml: &str,
        request: &RunRequest<'_>,
        store: &Store,
        limits: Limits,
        early: &dyn Fn(&Diagnostic),
    ) -> RunResponse {
        let registry = taktsim_components::standard().unwrap();
        let source = ModelSource::Text(yaml, Format::Yaml);
        run_within(&registry, source, request, store, (limits, early)).unwrap()
    }

    /// A store in a new directory.
    fn new_store(name: &str) -> (std::path::PathBuf, Store) {
        let dir = std::env::temp_dir().join(format!("taktsim-run-{name}-{}", std::process::id()));
        let store = Store::open(&dir).unwrap();
        (dir, store)
    }

    const TINY: Limits = Limits {
        kept: 1,
        temporary: 1,
    };

    /// Issue #137: a call says that its traces are large after its first run, before
    /// anything more runs, and once; it counts the runs it may still compute.
    #[test]
    fn large_traces_are_said_before_the_other_runs() {
        let terminating = hour("type: terminating, horizon: 1h");
        let detected = hour("type: steady_state, horizon: 1h, warm_up: {detect: mser5}");
        for (yaml, stored, seeds, says) in [
            (&terminating, vec![], vec![4], "this run's trace"),
            (&terminating, vec![], vec![1, 2, 3, 4, 5], "up to 5 runs"),
            // The first two come from the store.
            (
                &terminating,
                vec![1, 2],
                vec![1, 2, 3, 4, 5],
                "up to 3 runs",
            ),
            // Ten runs of the pilot, then its own.
            (&detected, vec![], vec![1, 2, 3], "up to 13 runs"),
        ] {
            let (dir, store) = new_store("large");
            if !stored.is_empty() {
                let before = RunRequest {
                    seeds: &stored,
                    ..RunRequest::new()
                };
                within(yaml, &before, &store, Limits::DEFAULT, &|line| {
                    panic!("{line:?}")
                });
            }
            let request = RunRequest {
                seeds: &seeds,
                ..RunRequest::new()
            };
            let said = std::cell::RefCell::new(Vec::new());
            let runs = dir.join("runs");
            let kept = || std::fs::read_dir(&runs).map_or(0, Iterator::count);
            let response = within(yaml, &request, &store, TINY, &|line| {
                if seeds.len() > 1 {
                    assert_eq!(kept(), stored.len(), "before the others");
                }
                said.borrow_mut().push(line.clone());
            });
            std::fs::remove_dir_all(&dir).unwrap();
            let said = said.into_inner();
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].message.contains(says), "{said:?}");
            assert_eq!(response.warnings, said);
        }
    }

    /// Runs without traces say nothing, and run at once only as many as the temporary
    /// space holds; the result is the same bytes.
    #[test]
    fn runs_without_traces_stay_within_the_temporary_space() {
        let yaml = hour("type: terminating, horizon: 1h");
        let request = RunRequest {
            seeds: &[1, 2, 3, 4, 5, 6],
            no_traces: true,
            ..RunRequest::new()
        };
        let mut texts = Vec::new();
        for limits in [TINY, Limits::DEFAULT] {
            let (dir, store) = new_store("temporary");
            let response = within(&yaml, &request, &store, limits, &|line| panic!("{line:?}"));
            std::fs::remove_dir_all(&dir).unwrap();
            assert_eq!(response.warnings, []);
            if limits.temporary == 1 {
                let at_once = response.progress.and_then(|p| p.at_once);
                assert_eq!(at_once, Some(NonZeroUsize::MIN));
            }
            texts.push(response.text);
        }
        assert_eq!(texts[0], texts[1]);
    }

    /// A run that is not to keep its trace holds none while it waits to be committed.
    #[test]
    fn a_trace_that_is_not_kept_is_gone_before_the_commit() {
        let registry = taktsim_components::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(&hour("type: terminating, horizon: 1h"), Format::Yaml)
            .unwrap();
        let (dir, store) = new_store("early-delete");
        for no_traces in [true, false] {
            let request = RunRequest {
                no_traces,
                ..RunRequest::new()
            };
            let worked = work_one(&registry, &model, Some(1), &request, None, &store).unwrap();
            let Worked::Ready(ready) = worked else {
                panic!("it reaches its end")
            };
            assert_eq!(ready.temp.file(TRACE_FILE).exists(), !no_traces);
            assert!(ready.trace_bytes() > 0);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
