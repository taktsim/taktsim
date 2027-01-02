//! `compare`: a stored run or experiment against measured data, check by check
//! (ADR-0036). Reads one result, one model, one checks file and one CSV; writes
//! nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use taktsim_adapters::csv::{
    FieldError, FieldRef, Import, Problem, QualityIssue, ReadError, ReadOptions, Stopped,
    read_observations,
};
use taktsim_adapters::observation::{
    Measurement, Name, Quantity, SourceOffset, Timestamp, TimestampError, Unit, UtcOffset,
};
use taktsim_components::{CalendarShifts, Domain, Kpi, Registry};
use taktsim_model::{Document, Format, Json, Model, Start, Value, parse, suggest_part};
use taktsim_stats::{
    Basis, ConfidenceInterval, ConfidenceLevel, JointFactor, Judgement, LeadTimes, Method,
    NotJudged, Probability, ShiftSpread, Shifts, Side, StatsError, Verdict, basis,
    basis_over_shifts, judge, judge_over_shifts, mean, root_mean_square,
};
use taktsim_units::SimDuration;

use crate::checks::{Check, Checks, DataKind, Periods, Threshold, first_names, load_checks};
use crate::compare_advice::{self, SeedsRun};
use crate::comparison::{
    Against, CheckEntry, CheckRef, ChecksFileHash, Compared, ComparisonDocument, Counts, Coverage,
    CoverageCheck, CoverageWanted, DataEntry, ErrorRate, FitPeriods, Gap, LEVEL, NotCompared,
    ObservationsSummary, OrderNotCompared, PeriodEntry, RowEntry, ShiftValue, SideEntry,
    ThresholdEntry, Undefined, UnusedGroup, per_value,
};
use crate::coverage::{self, Edges};
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::id::{ExperimentId, StoredId, sha256_bytes_hex};
use crate::metrics::{ORDER, STOP};
use crate::result::{Accuracy, AccuracyKind, Metric, Over, ResultDocument, SamplingInterval};
use crate::store::{MODEL_FILE, RESULT_FILE, Store};
use crate::text::numbers;
use crate::vocabulary::{MetricUnit, NoIntervalReason};
use crate::{ModelSource, check_filed_under, stored_model, stored_run_differs};

/// The most errors one stage reports, as the CSV reader collects (ADR-0017).
const MAX_ERRORS: usize = 100;

/// The provenance fields ADR-0024 §3 requires.
const PROVENANCE_FIELDS: [&str; 8] = [
    "engine",
    "engine_version",
    "package",
    "package_version",
    "model_hash",
    "system_hash",
    "platform",
    "seeds",
];

/// Where the observations come from.
///
/// ```
/// use taktsim_run::ObservationSource;
///
/// let source = ObservationSource::Text("timestamp,entity,signal,value,unit\n");
/// assert!(matches!(source, ObservationSource::Text(_)));
/// ```
#[derive(Debug, Clone, Copy)]
pub enum ObservationSource<'a> {
    /// A CSV file.
    Path(&'a Path),
    /// CSV text.
    Text(&'a str),
}

/// What to compare: a stored run or experiment, the observations and the checks file.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{CompareRequest, ModelSource, ObservationSource, StoredId};
///
/// let id: StoredId = format!("exp-{}", "0".repeat(64)).parse()?;
/// let request = CompareRequest {
///     id: &id,
///     observations: ObservationSource::Text("timestamp,entity,signal,value,unit\n"),
///     checks: ModelSource::Text("format: taktsim-checks/1\n", Format::Yaml),
/// };
/// assert!(matches!(request.id, StoredId::Experiment(_)));
/// # Ok::<(), taktsim_run::ParseIdError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct CompareRequest<'a> {
    /// The stored run or experiment.
    pub id: &'a StoredId,
    /// The measured data.
    pub observations: ObservationSource<'a>,
    /// The checks file, YAML or JSON.
    pub checks: ModelSource<'a>,
}

/// A comparison: the document, its text, whether it passed, and its warnings.
///
/// ```
/// use taktsim_run::CompareResponse;
///
/// fn exit_code(response: &CompareResponse) -> u8 { if response.passed { 0 } else { 5 } }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CompareResponse {
    /// The comparison document.
    pub result: ComparisonDocument,
    /// Its text, as printed with `--format json`.
    pub text: String,
    /// True exactly when the document's `failed_because` is empty (exit 0).
    pub passed: bool,
    /// Its warnings, as in the document's `warnings` (ADR-0042 §6): a
    /// `compare.not_shown_within` per value that the data can neither show to be within
    /// its threshold nor to differ, a `compare.measured_varies_more` per value whose measured shifts vary
    /// clearly more than the model's or in longer runs, a `compare.unequal_totals` per
    /// check whose ignored codes leave out time a state named by no code holds, a
    /// `compare.reason_without_rows` per reason of a stop that the data do not have
    /// (ADR-0067 §7), a `compare.orders_without_rows` for the orders of a list that the
    /// data do not name and a `compare.orders_not_in_model` for the names in the data
    /// that are none of them (ADR-0036 §3), and one
    /// `compare.beyond_readings` when the readings fall short of the time compared
    /// (ADR-0051).
    pub warnings: Vec<Diagnostic>,
}

/// Compares the stored run or experiment `request.id` with the observations, check by
/// check, under the rule of ADR-0036 §7. Nothing is written.
///
/// # Errors
///
/// A [`Failure`], with every error of the first stage that has any (the id, the checks
/// file, the CSV, the rows against the checks): `Invalid` (exit 1) for an unknown id
/// (`store.unknown_id`), a model without `experiment.start` (`compare.no_start`), a
/// stored result without provenance (`compare.provenance`), a checks file that does
/// not load (`checks.*`), a malformed CSV (`observations.*`), a row in the wrong unit
/// (`compare.unit_mismatch`) or with a code no check names (`compare.unmapped_state`),
/// data that name none of the orders to compare (`compare.no_order_in_data`);
/// `RunFailed` (exit 2) for a stored result that is not its run's
/// (`run.stored_run_differs`); `Io` (exit 7) for a file that cannot be read
/// (`store.*`, `checks.io`, `observations.io`).
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{CompareRequest, ModelSource, ObservationSource, RunRequest, Store, StoredId, compare, run};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-compare-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\n\
///              experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
///              components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, sink]]\n";
/// let response = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
/// let id = StoredId::Run(response.result.runs[0].run_id.clone().ok_or("kept")?);
/// let csv = "timestamp,entity,signal,value,unit\n\
///            2026-03-02T06:30:00Z,Line,good,30,parts\n\
///            2026-03-02T07:00:00Z,Line,good,25,parts\n";
/// let checks = "format: taktsim-checks/1\n\
///               checks: [{metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}]\n";
/// let request = CompareRequest {
///     id: &id,
///     observations: ObservationSource::Text(csv),
///     checks: ModelSource::Text(checks, Format::Yaml),
/// };
/// let comparison = compare(&registry, &store, &request)?;
/// // A model that draws nothing, against one period: no interval exists.
/// assert!(!comparison.passed);
/// assert_eq!(comparison.result.checks[0].reason.as_deref(), Some("no_spread"));
/// assert_eq!(comparison.result.against.observations.used, 2);
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn compare<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    request: &CompareRequest<'_>,
) -> Result<CompareResponse, Failure> {
    let stored = read_stored(registry, store, request.id, &COMPARE)?;
    if stored.model.document().experiment().start().is_none() {
        return Err(no_start(request.id));
    }
    let plant = Plant::read(
        registry,
        &stored.model,
        request.observations,
        request.checks,
    )?;
    // A checks file that fits a model keeps periods back from it, and they are its judges.
    let part = match plant.checks.fit {
        Some(_) => Part::HeldOut,
        None => Part::Whole,
    };
    plant.compare::<D>(&stored, request.id, part)
}

/// Which of the periods are compared (ADR-0073 §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// All of them: nothing is fitted.
    Whole,
    /// Those that `fit` fits the model to.
    Fitted,
    /// Those that it keeps back.
    HeldOut,
}

/// The measured side of a comparison: the checks file and the data, read, and checked
/// against each other and the model.
pub(crate) struct Plant {
    pub(crate) checks: Checks,
    without_rows: Vec<WithoutRows>,
    bytes: Vec<u8>,
    import: Import,
    rows: Rows,
}

/// One value of a check as a search reads it.
pub(crate) struct Steering {
    /// The position of its check among [`Checks::list`].
    pub(crate) check: usize,
    pub(crate) row: RowEntry,
    pub(crate) unit: MetricUnit,
    /// One per run.
    pub(crate) simulated: Vec<Option<f64>>,
    /// One per period.
    pub(crate) measured: Vec<Option<f64>>,
    /// As `compare` counts it (ADR-0036 §7, ADR-0042); `None` where it has none.
    pub(crate) score: Option<f64>,
}

impl Plant {
    /// Reads both files for `model`, which states `experiment.start`.
    pub(crate) fn read<D: Domain>(
        registry: &Registry<D>,
        model: &Model,
        observations: ObservationSource<'_>,
        checks_source: ModelSource<'_>,
    ) -> Result<Self, Failure> {
        let mut checks = read_checks(registry, model, checks_source)?;
        let (bytes, file, import) = read_csv(observations, &checks)?;
        let checks_file = file_name(checks_source);
        let files = (checks_file.as_deref(), file.as_deref());
        let without_rows = drop_orders_without_rows(&mut checks, &import, files)?;
        let rows = Rows::of(&import, &checks);
        rows.check_against(&checks, file.as_deref())?;
        Ok(Self {
            checks,
            without_rows,
            bytes,
            import,
            rows,
        })
    }

    /// The SHA-256 of the checks file.
    pub(crate) fn checks_sha256(&self) -> String {
        sha256_bytes_hex(&self.checks.bytes)
    }

    /// The SHA-256 of the data.
    pub(crate) fn data_sha256(&self) -> String {
        sha256_bytes_hex(&self.bytes)
    }

    fn frame<D: Domain>(
        &self,
        document: &Document,
        start: Start,
        result: &ResultDocument,
        part: Part,
    ) -> Result<Frame, Failure> {
        Frame::of(
            (&self.checks, part),
            i128::from(start.instant().as_unix_nanos()),
            i128::from(document.experiment().horizon().as_nanos()),
            result,
            &D::calendars(document),
        )
    }

    /// Every value that can be compared with the periods of `part`, run by run and period by
    /// period; with the shifts of a calendar, each shift as far from the mean of all as it is
    /// from the same shift of the model.
    pub(crate) fn steering<D: Domain>(
        &self,
        document: &Document,
        result: &ResultDocument,
        part: Part,
    ) -> Result<Vec<Steering>, Failure> {
        let Some(start) = document.experiment().start() else {
            return Ok(Vec::new());
        };
        let checks = &self.checks;
        let frame = self.frame::<D>(document, start, result, part)?;
        let windows = windows_of(checks, result, &frame);
        let found = Evidence::of(&self.rows, &frame, checks, &windows, start.offset());
        let values = values_of(checks, &found.measured, result, &frame);
        let few = found.readings.is_some_and(|n| n < FEWEST_READINGS);
        values
            .into_iter()
            .filter(|value| !(few && reads_silence(&checks.list[value.check])))
            .filter(|value| value.measured.iter().any(Option::is_some))
            .map(Value_::steering)
            .collect::<Result<_, _>>()
            .map_err(|e| internal(&e))
    }

    /// The lengths of the stops that `check` reads, in the periods of `part`, in seconds.
    pub(crate) fn stop_lengths<D: Domain>(
        &self,
        check: usize,
        document: &Document,
        result: &ResultDocument,
        part: Part,
    ) -> Result<Vec<f64>, Failure> {
        let Some(start) = document.experiment().start() else {
            return Ok(Vec::new());
        };
        let frame = self.frame::<D>(document, start, result, part)?;
        let windows = windows_of(&self.checks, result, &frame);
        let measure = Measure::new(&self.rows, &frame, &self.checks, &windows);
        let series = &self.rows.series[check];
        Ok(frame
            .compared()
            .into_iter()
            .flat_map(|i| measure.ended_stops(series, measure.window(check, i), i))
            .map(|r| self.rows.value(r))
            .collect())
    }

    /// Compares the periods of `part` with `stored`, whose id is `id`.
    pub(crate) fn compare<D: Domain>(
        &self,
        stored: &Stored,
        id: &StoredId,
        part: Part,
    ) -> Result<CompareResponse, Failure> {
        let Self {
            checks,
            without_rows,
            bytes,
            import,
            rows,
        } = self;
        let document = stored.model.document();
        let Some(start) = document.experiment().start() else {
            return Err(no_start(id));
        };
        let frame = self.frame::<D>(document, start, &stored.result, part)?;
        let windows = windows_of(checks, &stored.result, &frame);
        let Evidence {
            measure,
            measured,
            coverage,
            readings,
            original,
        } = Evidence::of(rows, &frame, checks, &windows, start.offset());
        let unused = measure.unused_groups();
        let seeds = SeedsRun::of_model(document, !stored.result.provenance.seeds.is_empty());
        let wanted = frame.wanted(start.offset());
        let judged = judge_all(
            checks,
            without_rows,
            &Data {
                measured: &measured,
                original: original.as_deref(),
                readings,
                incomplete: coverage.is_some() || !measure.no_rows.is_empty(),
                misplaced: &rows.misplaced(checks, &frame),
            },
            &stored.result,
            &frame,
            &Steps { seeds, wanted },
        )?;
        let observations = observed(bytes, import, rows, &measure, readings);
        let periods = frame.entries(start.offset(), &measure.period_rows);
        let failed_because = judged.failed_because();
        let passed = failed_because.is_empty();
        let mut warnings = judged.warnings(seeds);
        warnings.extend(unequal_totals(checks, &measured, &stored.result, &frame));
        warnings.extend(reasons_without_rows(checks, rows));
        let without = without_rows.iter();
        warnings.extend(without.map(|w| orders_without_rows(w, &stored.result.metrics)));
        warnings.extend(orders_not_in_model(checks, rows, &frame));
        warnings.extend(coverage.map(beyond_readings_warning));
        let k = judged.k;
        let assumes = assumptions(checks, &frame, &judged.assumes, stored);
        let result = ComparisonDocument {
            passed,
            failed_because,
            compared: Compared {
                id: id.to_string(),
                complete: stored.result.complete,
                stop_reason: stored.result.stop_reason.clone(),
                replications: stored.replications,
                start: start.to_string(),
                horizon: document.experiment().horizon(),
                provenance: stored.result.provenance.clone(),
            },
            against: Against { observations },
            checks_file: ChecksFileHash {
                sha256: sha256_bytes_hex(&checks.bytes),
            },
            periods,
            error_rate: ErrorRate {
                stated: LEVEL.alpha(),
                judged: k,
                per_value: per_value(k).map_err(|e| internal(&e))?,
                correction: "bonferroni".to_owned(),
                assumes,
            },
            counts: judged.counts(),
            gaps_beyond_threshold: Some(judged.gaps_beyond_threshold()),
            score: judged.score(),
            checks: judged.entries,
            not_compared: not_compared(checks),
            orders_not_compared: orders_not_compared(without_rows),
            unused,
            fit_periods: checks.fit.as_ref().map(|fit| FitPeriods {
                fitted: number(fit.fitted.len()),
                held_out: number(fit.held_out.len()),
                judged: match part {
                    Part::Whole | Part::HeldOut => "held_out",
                    Part::Fitted => "fitted",
                }
                .to_owned(),
            }),
            taktsim_version: D::PACKAGE_VERSION.to_owned(),
            warnings: warnings.clone(),
        };
        let text = result.to_text();
        Ok(CompareResponse {
            result,
            text,
            passed,
            warnings,
        })
    }
}

fn number(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The name of the checks file; none for a text.
fn file_name(checks: ModelSource<'_>) -> Option<String> {
    match checks {
        ModelSource::Path(path) => Some(path.display().to_string()),
        ModelSource::Text(..) => None,
    }
}

/// For each check, the part of the run its data are read over.
fn windows_of(checks: &Checks, result: &ResultDocument, frame: &Frame) -> Vec<(i128, i128)> {
    checks
        .list
        .iter()
        .map(|check| match check.order() {
            // A time in the run, whenever the metric itself is read.
            Some(_) => (0, frame.horizon),
            None => window_of(result, &check.metric, frame.horizon),
        })
        .collect()
}

/// The observation file as the document states it: its rows, how many were used, and the
/// readings the rule for too few counts.
fn observed(
    bytes: &[u8],
    import: &Import,
    rows: &Rows,
    measure: &Measure<'_>,
    readings: Option<u64>,
) -> ObservationsSummary {
    let used = measure.used_count();
    let total = u64::try_from(rows.all.len()).unwrap_or(u64::MAX);
    ObservationsSummary {
        rows: total,
        used,
        unused: total - used,
        readings,
        sha256: sha256_bytes_hex(bytes),
        source_offsets: import
            .table
            .source_offsets()
            .iter()
            .map(ToString::to_string)
            .collect(),
    }
}

/// The assumptions of the claim, in words (ADR-0036 §5, §7; ADR-0037 §10).
///
/// In one order, settled once: first how the values are judged (the periods or shifts,
/// a value the model holds constant, ADR-0042 §4, and runs that stopped sequentially),
/// then what the two sides are taken to mean (codes left out of the measured shares,
/// then the conventions of an OEE figure, ADR-0039 §10).
fn assumptions(checks: &Checks, frame: &Frame, judged: &[String], stored: &Stored) -> Vec<String> {
    let mut assumes = match frame.kind {
        FrameKind::Every { .. } => vec![
            "each period is like one run of the model, starting as it starts".to_owned(),
            "periods are independent of each other".to_owned(),
        ],
        FrameKind::Shifts(_) if !stored.model.document().fill().is_empty() => vec![
            "the measured shifts, together, are distributed as the same shifts of one run of the model from its start; the run starts with the units of its `fill` (ADR-0076), as the line did".to_owned(),
        ],
        FrameKind::Shifts(_) => vec![
            "the measured shifts, together, are distributed as the same shifts of one run of the model from its start; the run starts empty (ADR-0027), so the first shifts are left out with `except` when the line takes them to fill".to_owned(),
        ],
    };
    assumes.extend(judged.iter().cloned());
    if stored.sequential {
        assumes.push(
            "the runs stopped sequentially, so the level is nominal (ADR-0025 §7)".to_owned(),
        );
    }
    for check in checks.list.iter().filter(|c| !c.ignored.is_empty()) {
        let codes: Vec<String> = check.ignored.keys().map(ToString::to_string).collect();
        assumes.push(format!(
            "the time in codes {} of {} is left out of its measured shares; the model does not stop for it",
            codes.join(", "),
            check.entity.as_str()
        ));
    }
    if checks.list.iter().any(|c| c.kpi == Kpi::StopLengths) {
        assumes.push(
            "a stop's length in the data is time the plant was to work: breaks and nights it went through are not in it (ADR-0067 §6)".to_owned(),
        );
    }
    if checks.list.iter().any(|c| c.order().is_some()) {
        assumes.push(
            "an order is finished in the data at its last row with a value above 0, and in the model when its last unit has left; both within the time of the run (ADR-0036 §5)".to_owned(),
        );
        assumes.push(
            "the times of all orders are judged together, as one of the values judged: the plant's list is like one more run of the model. The rate is close, not exact: in simulations of a right model mostly 1 to 5 % of the lists were refused. Where single orders rarely slip by a whole night and otherwise hardly vary, it was up to 13 % with a threshold near 0, and below 5 % with one of 15 minutes (ADR-0036 §7)".to_owned(),
        );
    }
    assumes.extend(oee_assumptions(checks));
    assumes
}

/// The conventions a plant's OEE figure must share to be compared, once each, for the
/// `oee` checks (ADR-0039 §10, ADR-0041 §9).
fn oee_assumptions(checks: &Checks) -> Vec<String> {
    let oee: Vec<&Check> = checks.list.iter().filter(|c| c.kpi == Kpi::Oee).collect();
    if oee.is_empty() {
        return Vec::new();
    }
    let mut assumes = vec![
        "planned time is time not off: breaks and time between shifts are outside it, overtime inside it (ADR-0039 §1)".to_owned(),
    ];
    // The stops on the calendars the checked components follow, each once.
    let followed: Vec<&Vec<String>> = oee.iter().filter_map(|c| c.loss_stops.as_ref()).collect();
    if !followed.is_empty() {
        let mut names: Vec<&str> = Vec::new();
        for name in followed.iter().flat_map(|n| n.iter()) {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        let names = if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        };
        assumes.push(format!(
            "planned stops are outside planned time, except those that count as a loss: {names} (ADR-0041 §5)"
        ));
    }
    let factor = |check: &Check, of: &[&str]| check.factor.is_some_and(|f| of.contains(&f));
    if oee.iter().any(|c| factor(c, &["quality", "oee"])) {
        assumes.push(
            "a scrap or rework counts against every station that worked on the unit since its last inspection (ADR-0039 §4)".to_owned(),
        );
    }
    for check in &oee {
        if !check.ideal_not_stated || !factor(check, &["performance", "oee"]) {
            continue;
        }
        let id = check
            .metric
            .strip_prefix("oee(")
            .and_then(|m| m.strip_suffix(')'))
            .unwrap_or(&check.metric);
        let line = format!(
            "the ideal time of {id} is its mean cycle time, so performance is about 1 by construction (ADR-0039 §3)"
        );
        if !assumes.contains(&line) {
            assumes.push(line);
        }
    }
    assumes
}

/// The orders of one check of them all that the data do not name.
struct WithoutRows {
    /// The check of each of them: at least one.
    orders: Vec<Check>,
    /// How many orders the check has.
    of: usize,
}

/// Takes the orders out of `checks` that a check of every order covers and no row names
/// (ADR-0036 §3): a plant's list often has only what was finished, and its silence is no
/// time. One that is named and could not be read stays, and so does one the checks file
/// asks for by its id.
///
/// # Errors
///
/// `compare.no_order_in_data` when the data name none of a check's orders: then it is the
/// signal or the ids to look at, in one of `files`, the checks file and the data.
fn drop_orders_without_rows(
    checks: &mut Checks,
    import: &Import,
    files: (Option<&str>, Option<&str>),
) -> Result<Vec<WithoutRows>, Failure> {
    if !checks.list.iter().any(|check| check.of_every_order) {
        return Ok(Vec::new());
    }
    let in_table = import.table.iter().zip(&import.rows);
    let in_table = in_table.map(|(row, line)| ((row.entity, row.signal), *line));
    let in_flags = import.flags.iter();
    let in_flags = in_flags.map(|flag| ((&flag.entity, &flag.signal), flag.row));
    // Each name with the first row that has it.
    let mut named: BTreeMap<(&Name, &Name), u64> = BTreeMap::new();
    for (name, line) in in_table.chain(in_flags) {
        let first = named.entry(name).or_insert(line);
        *first = line.min(*first);
    }
    let mut dropped: Vec<WithoutRows> = Vec::new();
    let mut missing = Vec::new();
    for part in checks.list.chunk_by(|a, b| a.index == b.index) {
        let has_row = |check: &&Check| {
            let mut signals = check.signals.iter();
            signals.any(|signal| named.contains_key(&(&check.entity, signal)))
        };
        let without: Vec<&Check> = part.iter().filter(|check| !has_row(check)).collect();
        if !without.first().is_some_and(|check| check.of_every_order) {
            continue;
        }
        if without.len() == part.len() {
            missing.push(no_order_in_data(part, &named, files));
            continue;
        }
        dropped.push(WithoutRows {
            orders: without.into_iter().cloned().collect(),
            of: part.len(),
        });
    }
    if !missing.is_empty() {
        return Err(Failure::new(FailureClass::Invalid, missing));
    }
    let gone: BTreeSet<(usize, &str)> = dropped
        .iter()
        .flat_map(|w| &w.orders)
        .filter_map(|check| Some((check.index, check.order()?)))
        .collect();
    checks.list.retain(|check| {
        !check.of_every_order
            || check
                .order()
                .is_none_or(|order| !gone.contains(&(check.index, order)))
    });
    Ok(dropped)
}

/// `compare.no_order_in_data`: no row has both the id of an order of `part`, the parts of
/// one check, and its signal. It names what the data have: another signal for these
/// orders, at the check, or other entities, at the first row that should name an order.
fn no_order_in_data(
    part: &[Check],
    named: &BTreeMap<(&Name, &Name), u64>,
    (checks_file, data_file): (Option<&str>, Option<&str>),
) -> Diagnostic {
    let (index, signal) = part.first().map_or((0, ""), |check| {
        (check.index, check.signals.first().map_or("", Name::as_str))
    });
    let ids: Vec<&str> = part.iter().filter_map(Check::order).collect();
    let orders: BTreeSet<&str> = ids.iter().copied().collect();
    let signals: BTreeSet<&str> = named
        .keys()
        .filter(|(entity, _)| orders.contains(entity.as_str()))
        .map(|(_, signal)| signal.as_str())
        .collect();
    let error = |message: String| Diagnostic::error("compare.no_order_in_data", message);
    if let (Some(listed), closest) = names_beside(signal, &signals) {
        let mut line = error(format!(
            "the data have rows of the model's orders, but none with the signal {}; they have {listed}",
            quoted(signal)
        ))
        .at(format!("checks[{index}].data.signal"))
        .found(signal.to_owned())
        .allowed(listed)
        .example(format!("signal: {}", quoted(closest.unwrap_or(signal))));
        line.file = checks_file.map(str::to_owned);
        return line;
    }
    // The rows with the signal, or, where none has it, all of them.
    let with_signal = |((_, name), _): &(&(&Name, &Name), &u64)| name.as_str() == signal;
    let some_have_it = named.iter().any(|row| with_signal(&row));
    let rows = || named.iter().filter(|row| !some_have_it || with_signal(row));
    let entities: BTreeSet<&str> = rows().map(|((entity, _), _)| entity.as_str()).collect();
    let first = rows().min_by_key(|(_, line)| **line);
    let order = ids.first().copied().unwrap_or_default();
    let listed = names_beside(order, &entities).0;
    let listed = listed.unwrap_or_else(|| "no row".to_owned());
    let line = error(format!(
        "no row of the data has the id of one of the model's orders as its entity: the data have {listed}, the orders are {}",
        first_names(&ids)
    ))
    .allowed(format!("the id of an order: {}", first_names(&ids)));
    let mut line = match first {
        Some(((entity, _), row)) => line
            .at(format!("observations[{row}].entity"))
            .found(entity.as_str().to_owned())
            .example(order.to_owned()),
        None => line
            .at("observations")
            .found("no row")
            .example(format!("2026-03-02T14:00:00+01:00,{order},{signal},1,1")),
    };
    line.file = data_file.map(str::to_owned);
    line
}

/// `compare.orders_without_rows`: the orders that the data do not name are not compared.
/// Where most runs finish one in time, the silence may say that the plant did not.
fn orders_without_rows(without: &WithoutRows, metrics: &[Metric]) -> Diagnostic {
    let WithoutRows { orders, of } = without;
    let names: Vec<&str> = orders.iter().filter_map(Check::order).collect();
    let in_time: Vec<&str> = orders
        .iter()
        .filter(|check| mostly_finished(&simulated(metrics, check, None).values))
        .filter_map(Check::order)
        .collect();
    let it = |names: &[&str]| if names.len() == 1 { "it" } else { "them" };
    let hint = if in_time.is_empty() {
        String::new()
    } else {
        format!(
            "; most runs of the model finish {} before they end, so if the plant did not, the model may be too fast",
            if in_time.len() == names.len() {
                it(&names).to_owned()
            } else {
                first_names(&in_time)
            }
        )
    };
    let mut warning = Diagnostic::warning(
        "compare.orders_without_rows",
        format!(
            "{} of the {of} orders {} no row in the data and {} not compared: {}{hint}",
            names.len(),
            if names.len() == 1 { "has" } else { "have" },
            if names.len() == 1 { "is" } else { "are" },
            first_names(&names),
        ),
    )
    .found(format!("no row of {}", first_names(&names)))
    .allowed("a row for each order that was finished");
    if let Some(check) = orders.first() {
        warning = warning
            .at(format!("checks[{}]", check.index))
            .example(format!(
                "{}[order={}]",
                check.metric,
                check.order().unwrap_or_default()
            ));
        warning.check = Some(whole_check(check));
    }
    warning
}

/// The check as a warning about all of it names it: without a row.
fn whole_check(check: &Check) -> CheckRef {
    CheckRef {
        index: check.index as u64,
        metric: check.metric.clone(),
        row: RowEntry {
            statistic: None,
            factor: None,
            label: None,
            code: None,
            codes: None,
            states: None,
        },
        data: data_entry(check),
    }
}

/// `compare.orders_not_in_model`, for each check of every order: what the data say was
/// finished during the run under its signal, and no check names. It may be an order that
/// the model lacks, or one under another id.
fn orders_not_in_model(checks: &Checks, rows: &Rows, frame: &Frame) -> Vec<Diagnostic> {
    let run = frame.start..=frame.start + frame.horizon;
    let mut out = Vec::new();
    for part in checks.list.chunk_by(|a, b| a.index == b.index) {
        let Some(check) = part.first().filter(|check| check.of_every_order) else {
            continue;
        };
        let mut others: Vec<&str> = Vec::new();
        let mut said = BTreeSet::new();
        for (row, named_by) in rows.all.iter().zip(&rows.named_by) {
            if named_by.is_empty()
                && check.signals.contains(&row.signal)
                && run.contains(&row.t)
                && said.insert(row.entity.as_str())
            {
                others.push(row.entity.as_str());
            }
        }
        if others.is_empty() {
            continue;
        }
        let signal = check.signals.first().map_or("", Name::as_str);
        let one = others.len() == 1;
        let mut warning = Diagnostic::warning(
            "compare.orders_not_in_model",
            format!(
                "{} in the data {} no order of the model and {} not compared: {}",
                if one {
                    "1 name".to_owned()
                } else {
                    format!("{} names", others.len())
                },
                if one { "is" } else { "are" },
                if one { "is" } else { "are" },
                first_names(&others),
            ),
        )
        .at(format!("checks[{}]", check.index))
        .found(format!(
            "rows of {} with the signal {}",
            first_names(&others),
            quoted(signal)
        ))
        .allowed("the id of an order of the model as the entity");
        if let Some(order) = check.order() {
            warning = warning.example(format!("2026-03-02T14:00:00+01:00,{order},{signal},1,1"));
        }
        warning.check = Some(whole_check(check));
        out.push(warning);
    }
    out
}

/// The states of mapped components named by no code.
fn not_compared(checks: &Checks) -> Vec<NotCompared> {
    let of = |check: &Check, state: &str| NotCompared {
        metric: check.metric.clone(),
        reason: "no_code".to_owned(),
        state: state.to_owned(),
    };
    checks
        .list
        .iter()
        .flat_map(|check| {
            check
                .unnamed_states
                .iter()
                .map(move |state| of(check, state))
        })
        .collect()
}

/// The orders named by no row.
fn orders_not_compared(without_rows: &[WithoutRows]) -> Vec<OrderNotCompared> {
    without_rows
        .iter()
        .flat_map(|without| &without.orders)
        .map(|check| OrderNotCompared {
            metric: check.metric.clone(),
            order: check.order().unwrap_or_default().to_owned(),
            reason: "no_row".to_owned(),
        })
        .collect()
}

/// `compare.unequal_totals` (ADR-0042 §5): for each state-share check whose ignored
/// codes hold time in the compared periods, the states named by no code that hold time
/// in the model, whose shares then compare over unequal totals.
fn unequal_totals(
    checks: &Checks,
    measured: &[Measured],
    result: &ResultDocument,
    frame: &Frame,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (check, measured) in checks.list.iter().zip(measured) {
        let held = measured
            .ignored
            .as_ref()
            .is_some_and(|seconds| seconds.iter().any(|s| *s > 0.0));
        if check.kpi != Kpi::StateShares || !held {
            continue;
        }
        let shares: Vec<(&str, f64)> = check
            .unnamed_states
            .iter()
            .filter_map(|state| {
                let one = [(*state).to_owned()];
                let simulated = match &frame.kind {
                    FrameKind::Every { .. } => simulated(&result.metrics, check, Some(&one)),
                    FrameKind::Shifts(_) => over_shifts(frame, result, check, Some(&one), &[]).0,
                };
                let values: Vec<f64> = simulated.values.iter().flatten().copied().collect();
                mean(&values)
                    .filter(|share| *share > 0.0)
                    .map(|share| (*state, share))
            })
            .collect();
        let Some((first, _)) = shares.first() else {
            continue;
        };
        let codes: Vec<String> = check
            .ignored
            .iter()
            .map(|(code, label)| format!("{code}: {label}"))
            .collect();
        let states: Vec<String> = shares
            .iter()
            .map(|(state, share)| format!("`{state}` ({} %)", short(share * 100.0)))
            .collect();
        let mut warning = Diagnostic::warning(
                "compare.unequal_totals",
                format!(
                    "{}: the measured shares of {} leave out the time of the ignored codes ({}), but the model's include {}, named by no code, so the shares compare over unequal totals and the stated error rate does not cover them; if an ignored code is the plant's record of `{first}`, map it under `states`",
                    check.metric,
                    check.entity.as_str(),
                    codes.join(", "),
                    states.join(", "),
                ),
            )
            .at(format!("checks[{}].ignore_codes", check.index))
            .found(format!("{} named by no code", states.join(", ")))
            .allowed("no time in a model state named by no code while codes are ignored")
            .example(format!("states: {{<code>: [{first}]}} in place of ignore_codes"));
        warning.check = Some(CheckRef {
            index: check.index as u64,
            metric: check.metric.clone(),
            row: RowEntry {
                statistic: None,
                factor: None,
                label: None,
                code: None,
                codes: None,
                states: None,
            },
            data: data_entry(check),
        });
        out.push(warning);
    }
    out
}

/// `compare.reason_without_rows` (ADR-0067 §7): a reason that a check of stops names and no
/// row has, once for each, unless the checks name no row at all. It counts as no stops,
/// which is right for a rare stop and wrong for a mistyped name.
fn reasons_without_rows(checks: &Checks, rows: &Rows) -> Vec<Diagnostic> {
    let mut said = BTreeSet::new();
    let mut said_entities = BTreeSet::new();
    let mut out = Vec::new();
    if rows.named_by.iter().all(Vec::is_empty) {
        return out;
    }
    let of_stops = |check: &&Check| [Kpi::Stops, Kpi::StopLengths].contains(&check.kpi);
    for check in checks.list.iter().filter(of_stops) {
        let entity = check.entity.as_str();
        for signal in &check.signals {
            let has = |row: &Row| row.entity == check.entity && row.signal == *signal;
            if rows.all.iter().any(has) || !said.insert((entity, signal.as_str())) {
                continue;
            }
            let mut warning = if rows.all.iter().any(|row| row.entity == check.entity) {
                unknown_reason(check, signal.as_str(), rows)
            } else if said_entities.insert(entity) {
                unknown_entity(check, signal.as_str(), rows)
            } else {
                continue;
            };
            warning.check = Some(whole_check(check));
            out.push(warning);
        }
    }
    out
}

/// The most names a warning about a name lists.
const NAMES_LISTED: usize = 10;

/// The warning about `reason`, which no row of the check's entity has: with the reasons
/// that no check names, and the closest of them as the example.
fn unknown_reason(check: &Check, reason: &str, rows: &Rows) -> Diagnostic {
    let entity = check.entity.as_str();
    let others: BTreeSet<&str> = rows
        .all
        .iter()
        .zip(&rows.named_by)
        .filter(|(row, named_by)| row.entity == check.entity && named_by.is_empty())
        .map(|(row, _)| row.signal.as_str())
        .collect();
    let (listed, closest) = names_beside(reason, &others);
    let unnamed = listed.map(|names| format!("no check names {names}"));
    let mut message = format!(
        "the data have no stop of {entity} with the reason {}, so it counts as none: check its spelling, or leave it if there was no such stop",
        quoted(reason)
    );
    let mut allowed = "a reason the data have".to_owned();
    if let Some(unnamed) = unnamed {
        message = format!("{message}; {unnamed}");
        allowed = format!("{allowed}; {unnamed}");
    }
    Diagnostic::warning("compare.reason_without_rows", message)
        .at(format!("checks[{}].data.signal", check.index))
        .found(reason.to_owned())
        .allowed(allowed)
        .example(format!("signal: {}", quoted(closest.unwrap_or("jam"))))
}

/// The warning where the data have no row at all of the check's entity, so that it is its
/// name to look at, not the `reason`'s.
fn unknown_entity(check: &Check, reason: &str, rows: &Rows) -> Diagnostic {
    let entity = check.entity.as_str();
    let others: BTreeSet<&str> = rows.all.iter().map(|row| row.entity.as_str()).collect();
    let (listed, closest) = names_beside(entity, &others);
    let listed = listed.unwrap_or_default();
    Diagnostic::warning(
        "compare.reason_without_rows",
        format!(
            "the data have no row of {}, so its stops, such as {}, count as none: check the spelling of `entity`; the data have {listed}",
            quoted(entity),
            quoted(reason)
        ),
    )
    .at(format!("checks[{}].data.entity", check.index))
    .found(entity.to_owned())
    .allowed(listed)
    .example(format!("entity: {}", quoted(closest.unwrap_or("Cut"))))
}

/// The first of `names` as a list, `None` without any, and the one closest to `word`, or
/// the first; upper and lower case are the same.
fn names_beside<'a>(word: &str, names: &BTreeSet<&'a str>) -> (Option<String>, Option<&'a str>) {
    let lower: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let close = suggest_part(&word.to_lowercase(), lower.iter().map(String::as_str));
    let at = close.and_then(|close| lower.iter().position(|name| *name == close));
    let closest = names.iter().nth(at.unwrap_or(0)).copied();
    let mut listed: Vec<String> = names.iter().take(NAMES_LISTED).map(|n| quoted(n)).collect();
    if names.len() > NAMES_LISTED {
        listed.push(format!("and {} more", names.len() - NAMES_LISTED));
    }
    (closest.map(|_| listed.join(", ")), closest)
}

/// `name` in quotes, as YAML and JSON both read it: a plant's names have colons and more.
fn quoted(name: &str) -> String {
    Json::from(name).to_string()
}

/// The fewest readings that values read from events and held values are judged on
/// (ADR-0052 §2, rule 2).
pub(crate) const FEWEST_READINGS: u64 = 10;

/// Whether a check reads time without a row as a fact: no event, or the value held
/// (ADR-0036 §5). The two rules for too little data are about these (ADR-0052 §2). The
/// time at which an order was finished is in its own row, whatever else the data hold.
fn reads_silence(check: &Check) -> bool {
    match check.kind {
        DataKind::Events if check.order().is_some() => false,
        DataKind::Events | DataKind::Held => true,
        DataKind::IntervalCounts { .. } | DataKind::Counter | DataKind::Reported { .. } => false,
    }
}

/// What the data say, after the periods the file stops in the middle of are left out.
struct Evidence<'a> {
    measure: Measure<'a>,
    measured: Vec<Measured>,
    /// The facts of a `compare.beyond_readings`, when the readings fall short.
    coverage: Option<Coverage>,
    /// The readings of the checks that read silence, in the periods where each has a
    /// value; `None` without such a check.
    readings: Option<u64>,
    /// The measured values before any period was left out; `None` if none was.
    original: Option<Vec<Measured>>,
}

impl<'a> Evidence<'a> {
    /// Measures every check, once on the whole file and, when rule 1 leaves periods out,
    /// once more without them (ADR-0052 §2).
    fn of(
        rows: &'a Rows,
        frame: &'a Frame,
        checks: &'a Checks,
        windows: &'a [(i128, i128)],
        offset: taktsim_adapters::observation::UtcOffset,
    ) -> Self {
        let mut measure = Measure::new(rows, frame, checks, windows);
        let mut measured = measure.all();
        let mut original = None;
        let periods = frame.compared();
        let spans = reading_windows(checks, frame, windows, &measured, &periods);
        let short = readings_short(rows, &spans);
        let coverage = short.map(|(edges, instants, compared)| {
            let left_out: BTreeSet<u32> = spans
                .iter()
                .flat_map(|(_, s)| s)
                .filter(|(_, window)| edges.cuts(*window))
                .map(|(i, _)| *i)
                .collect();
            let coverage = coverage_of(
                &edges,
                instants,
                &compared,
                affected(checks, &spans, &edges),
                &CoveredPeriods {
                    compared: &periods,
                    without_readings: &measure.no_rows,
                    left_out: &left_out,
                },
                frame.wanted(offset),
                offset,
            );
            if !left_out.is_empty() {
                measure = Measure::new(rows, frame, checks, windows);
                measure.left_out = left_out;
                original = Some(std::mem::replace(&mut measured, measure.all()));
            }
            coverage
        });
        let left = reading_windows(checks, frame, windows, &measured, &periods);
        let readings = (!left.is_empty()).then(|| {
            let mut read = BTreeSet::new();
            for (c, spans) in &left {
                read.extend(rows.series[*c].iter().copied().filter(|&r| {
                    let t = rows.all[r].t;
                    // An event at a bound two periods share counts in one of them.
                    let held = checks.list[*c].kind == DataKind::Held;
                    spans.iter().any(|(i, (a, b))| {
                        (*a..=*b).contains(&t) && (held || frame.place(t) == Placement::In(*i))
                    })
                }));
            }
            read.len() as u64
        });
        Self {
            measure,
            measured,
            coverage,
            readings,
            original,
        }
    }
}

/// The edges of the readings, how many there are, and the compared time, when the
/// readings of the data fall short of it (ADR-0051): when the compared time before the
/// first reading or after the last is longer than any between two readings that follow
/// each other. The compared time is that of `spans`; the readings are every plausible
/// row of an entity and signal some check names.
fn readings_short(rows: &Rows, spans: &[CheckSpans]) -> Option<(Edges, u64, coverage::Compared)> {
    let compared =
        coverage::Compared::of(spans.iter().flat_map(|(_, s)| s.iter().map(|(_, w)| *w)));
    let mut read = vec![false; rows.all.len()];
    for &r in rows.series.iter().flatten() {
        read[r] = true;
    }
    let mut instants: Vec<i128> = rows
        .all
        .iter()
        .zip(&read)
        .filter(|(_, read)| **read)
        .map(|(row, _)| row.t)
        .collect();
    instants.sort_unstable();
    let edges = Edges::of(&instants, &compared)?;
    edges
        .fall_short()
        .then_some((edges, instants.len() as u64, compared))
}

/// The compared periods of a coverage, and which of them hold nothing.
struct CoveredPeriods<'a> {
    compared: &'a [u32],
    without_readings: &'a BTreeSet<u32>,
    left_out: &'a BTreeSet<u32>,
}

/// The facts of a `compare.beyond_readings` as fields (ADR-0051 §3).
fn coverage_of(
    edges: &Edges,
    readings: u64,
    compared: &coverage::Compared,
    affected: Vec<CoverageCheck>,
    periods: &CoveredPeriods<'_>,
    wanted: CoverageWanted,
    offset: taktsim_adapters::observation::UtcOffset,
) -> Coverage {
    Coverage {
        readings,
        first: instant_text(edges.first, offset),
        last: instant_text(edges.last, offset),
        time_compared: secs(compared.total()),
        before_first: secs(edges.before_first),
        after_last: secs(edges.after_last),
        longest_between: secs(edges.longest_between),
        periods_compared: u32::try_from(periods.compared.len()).unwrap_or(u32::MAX),
        periods_without_readings: periods.without_readings.iter().copied().collect(),
        periods_left_out: periods.left_out.iter().copied().collect(),
        checks_affected: affected,
        wanted,
    }
}

/// The checks whose compared time reaches beyond the readings.
fn affected(checks: &Checks, spans: &[CheckSpans], edges: &Edges) -> Vec<CoverageCheck> {
    spans
        .iter()
        .filter(|(_, s)| {
            s.iter()
                .any(|&(_, (a, b))| a < edges.first || b > edges.last)
        })
        .map(|&(c, _)| {
            let check = &checks.list[c];
            CoverageCheck {
                index: check.index as u64,
                metric: check.metric.clone(),
                data: data_entry(check),
            }
        })
        .collect()
}

/// A check's data, as the document names it.
fn data_entry(check: &Check) -> DataEntry {
    DataEntry {
        entity: check.entity.as_str().to_owned(),
        signal: check
            .signals
            .first()
            .map_or_else(String::new, |s| s.as_str().to_owned()),
        signals: (check.signals.len() > 1).then(|| {
            let names = check.signals.iter();
            names.map(|name| name.as_str().to_owned()).collect()
        }),
        kind: check.kind.word().to_owned(),
    }
}

/// A check, by its place in the list, with its window in each period it reads.
type CheckSpans = (usize, Vec<(u32, (i128, i128))>);

/// The windows of each check whose data are events or held values, in the compared
/// periods where its value is defined: the time its value reads.
fn reading_windows(
    checks: &Checks,
    frame: &Frame,
    windows: &[(i128, i128)],
    measured: &[Measured],
    periods: &[u32],
) -> Vec<CheckSpans> {
    checks
        .list
        .iter()
        .enumerate()
        .filter(|(_, check)| reads_silence(check))
        .map(|(c, _)| {
            let defined = periods
                .iter()
                .enumerate()
                .filter(|&(p, _)| {
                    measured[c]
                        .values
                        .first()
                        .is_some_and(|column| column.get(p).copied().flatten().is_some())
                })
                .map(|(_, &i)| (i, frame.window(windows[c], i)))
                .filter(|(_, (a, b))| b > a)
                .collect();
            (c, defined)
        })
        .collect()
}

/// The `compare.beyond_readings` warning of `coverage`: its facts in a sentence, and as
/// fields.
fn beyond_readings_warning(coverage: Coverage) -> Diagnostic {
    let mut metrics: Vec<&str> = Vec::new();
    for check in &coverage.checks_affected {
        // Two rows of one metric are one name here.
        if !metrics.contains(&check.metric.as_str()) {
            metrics.push(&check.metric);
        }
    }
    let mut beyond_edges = Vec::new();
    if coverage.before_first > 0.0 {
        beyond_edges.push(format!(
            "{} s before the first reading",
            short(coverage.before_first)
        ));
    }
    if coverage.after_last > 0.0 {
        beyond_edges.push(format!(
            "{} s after the last reading",
            short(coverage.after_last)
        ));
    }
    let (edge, then) = if coverage.periods_left_out.is_empty() {
        (
            "longer than",
            format!(
                "there, events are read as none and held values as last read, so the values of {} rest on time without readings",
                metrics.join(" and ")
            ),
        )
    } else {
        let numbers: Vec<String> = coverage
            .periods_left_out
            .iter()
            .map(ToString::to_string)
            .collect();
        (
            "more than twice",
            format!(
                "the file stops or starts in the middle of a period, so period {} {} left out of the values of {}",
                numbers.join(", "),
                if numbers.len() == 1 { "is" } else { "are" },
                metrics.join(" and ")
            ),
        )
    };
    let mut warning = Diagnostic::warning(
        "compare.beyond_readings",
        format!(
            "the readings run from {} to {}; of the {} s compared, {} lie beyond them, {edge} the longest time between two readings, {} s; {then}",
            coverage.first,
            coverage.last,
            short(coverage.time_compared),
            beyond_edges.join(" and "),
            short(coverage.longest_between),
        ),
    )
    .at("observations")
    .found(format!(
        "readings from {} to {}; {} s compared before the first, {} s after the last, at most {} s between two",
        coverage.first,
        coverage.last,
        short(coverage.before_first),
        short(coverage.after_last),
        short(coverage.longest_between),
    ))
    .allowed("compared time before the first and after the last reading no longer than the longest time between two readings")
    .example(format!(
        "readings from {} to {}",
        coverage.wanted.from, coverage.wanted.to
    ));
    warning.coverage = Some(coverage);
    warning
}

/// A stored result and the model of its first run.
pub(crate) struct Stored {
    /// Whether an experiment document was read, not a run's result (which the
    /// experiment id of a one-seed run also names).
    pub(crate) experiment: bool,
    pub(crate) result: ResultDocument,
    pub(crate) model: Model,
    pub(crate) replications: u32,
    pub(crate) sequential: bool,
}

/// Which command reads a stored result, for its errors: the namespace of its own
/// error types and the argument that named the id.
pub(crate) struct Reader {
    pub(crate) namespace: &'static str,
    pub(crate) argument: &'static str,
    /// Whether the command takes a stored result it read: the example of an id the
    /// store does not hold is one it takes (issue #181, finding 36).
    pub(crate) takes: fn(&Stored) -> bool,
}

/// `compare`'s reading of its `<ID>`: it takes a result whose model states
/// `experiment.start`.
pub(crate) const COMPARE: Reader = Reader {
    namespace: "compare",
    argument: "<id>",
    takes: |stored| stored.model.document().experiment().start().is_some(),
};

/// The most stored ids read to find one a command takes, so that an error in a large
/// store stays quick; past it, no example.
const MOST_TRIED: usize = 64;

/// `store.unknown_id` for an id `store` does not hold; the experiment id of one stored
/// run under a precision target says so, with the run id as its example (issue #181,
/// finding 25).
fn unknown_id(store: &Store, id: &StoredId, reader: &Reader, taken: Option<String>) -> Failure {
    let (message, example) = match store.one_run_under_precision(id) {
        Ok(Some(run)) => (
            format!(
                "no run or experiment {id} in the store: {}",
                crate::store::under_precision_reason(&run)
            ),
            Some(run.to_string()),
        ),
        Ok(None) => (format!("no run or experiment {id} in the store"), taken),
        Err(failure) => return failure,
    };
    let allowed = "the id of a run or an experiment in the store, as `taktsim store list` gives it";
    Failure::one(
        FailureClass::Invalid,
        store.unknown_id(reader.argument, &id.to_string(), message, allowed, example),
    )
}

fn no_start(id: &StoredId) -> Failure {
    Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "compare.no_start",
            format!(
                "the model of {id} states no `experiment.start`, so its times cannot be matched with the data's; add it and run again (the run id changes, since the model does)"
            ),
        )
        .at("<id>")
        .found("no experiment.start")
        .allowed("a model with experiment.start")
        .example("experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}"),
    )
}

/// Refuses a stored result without provenance, or lacking a field of it, before it is
/// read as a result (ADR-0036 §10).
fn check_provenance(path: &Path, id: &StoredId, reader: &Reader) -> Result<(), Failure> {
    let Ok(text) = std::fs::read_to_string(path) else {
        // Reading again below reports why.
        return Ok(());
    };
    let Ok(node) = parse(&text, Format::Json) else {
        return Ok(());
    };
    let Value::Map(entries) = node.value() else {
        return Ok(());
    };
    let provenance = entries.iter().find(|e| e.key() == "provenance");
    let missing: Vec<&str> = match provenance.map(|e| e.value().value()) {
        Some(Value::Map(fields)) => PROVENANCE_FIELDS
            .iter()
            .copied()
            .filter(|key| !fields.iter().any(|f| f.key() == *key))
            .collect(),
        None
        | Some(
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::List(_),
        ) => vec!["provenance"],
    };
    if missing.is_empty() {
        return Ok(());
    }
    let mut line = Diagnostic::error(
        &format!("{}.provenance", reader.namespace),
        format!(
            "the stored result of {id} has no provenance or lacks {}; a comparison without the provenance of what it compared is refused; remove the entry and run the model again",
            missing.join(", ")
        ),
    )
    .at(reader.argument)
    .found(format!("missing: {}", missing.join(", ")))
    .allowed(format!("a result whose provenance states {}", PROVENANCE_FIELDS.join(", ")))
    // The first of the two steps the message names, as a command line that parses.
    .example(format!("taktsim store remove {id}"));
    line.file = Some(path.display().to_string());
    Err(Failure::one(FailureClass::Invalid, line))
}

/// The file `path`, given as `argument`, could not be read: exit code 7.
fn file_failure(type_name: &str, argument: &str, path: &Path, error: &std::io::Error) -> Failure {
    let mut line = Diagnostic::error(type_name, format!("{}: {error}", path.display()))
        .at(argument)
        .found(error.kind().to_string())
        .allowed("a file that can be read");
    line.file = Some(path.display().to_string());
    Failure::one(FailureClass::Io, line)
}

pub(crate) fn read_stored<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    id: &StoredId,
    reader: &Reader,
) -> Result<Stored, Failure> {
    read_stored_or_offer(registry, store, id, reader, true)
}

/// The first id the store holds that `reader`'s command takes, in the order of
/// [`Store::held_ids`]; `None` if none of the first [`MOST_TRIED`] is.
fn taken_id<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    like: &StoredId,
    reader: &Reader,
) -> Option<String> {
    store
        .held_ids(like)
        .into_iter()
        .take(MOST_TRIED)
        .find(|candidate| {
            read_stored_or_offer(registry, store, candidate, reader, false)
                .is_ok_and(|stored| (reader.takes)(&stored))
        })
        .map(|candidate| candidate.to_string())
}

/// [`read_stored`]; with `offer`, an id the store does not hold gets an example it
/// holds that the command takes.
fn read_stored_or_offer<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    id: &StoredId,
    reader: &Reader,
    offer: bool,
) -> Result<Stored, Failure> {
    // The experiment id of a one-seed run names that run (ADR-0024 §8); errors still
    // name the id as given.
    let given = id;
    let resolved = store.resolve(given)?;
    let id = &resolved;
    let path = match id {
        StoredId::Run(run) => store.run_file(run, RESULT_FILE),
        StoredId::Experiment(experiment) => store.experiment_file(experiment, RESULT_FILE),
    };
    check_provenance(&path, id, reader)?;
    let read = match id {
        StoredId::Run(run) => store.read_result(run)?,
        StoredId::Experiment(experiment) => store.read_experiment(experiment)?,
    };
    let Some(stored) = read else {
        let taken = offer
            .then(|| taken_id(registry, store, given, reader))
            .flatten();
        return Err(unknown_id(store, given, reader, taken));
    };
    let result = stored.document;
    let first = match id {
        StoredId::Run(run) => run.clone(),
        StoredId::Experiment(_) => result
            .runs
            .first()
            .and_then(|r| r.run_id.clone())
            .ok_or_else(|| {
                stored_run_differs(format!("the experiment {id} names no stored run"))
            })?,
    };
    let model = stored_model(registry, store, &first)?;
    match id {
        StoredId::Run(run) => check_filed_under(&result, run, &model)?,
        StoredId::Experiment(experiment) => {
            let ids: Option<Vec<_>> = result.runs.iter().map(|r| r.run_id.clone()).collect();
            if ids.map(ExperimentId::over).and_then(Result::ok).as_ref() != Some(experiment) {
                return Err(stored_run_differs(format!(
                    "the result filed under experiment {id} is not that experiment's: its runs compute to another id"
                )));
            }
            if result.provenance.model_hash != model.hash()
                || result.provenance.system_hash != model.system_hash()
            {
                return Err(stored_run_differs(format!(
                    "the result filed under experiment {id} does not state the hashes of its model, {}",
                    store.run_file(&first, MODEL_FILE).display()
                )));
            }
        }
    }
    let replications = u32::try_from(result.runs.len()).unwrap_or(u32::MAX);
    let sequential = result.metrics.iter().flat_map(|m| &m.values).any(|v| {
        v.accuracy
            .iter()
            .any(|a| matches!(&a.kind, AccuracyKind::Sampling(s) if s.stopping.is_some()))
    });
    Ok(Stored {
        experiment: matches!(id, StoredId::Experiment(_)),
        result,
        model,
        replications,
        sequential,
    })
}

pub(crate) fn read_checks<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    source: ModelSource<'_>,
) -> Result<Checks, Failure> {
    match source {
        ModelSource::Path(path) => {
            let bytes =
                std::fs::read(path).map_err(|e| file_failure("checks.io", "--checks", path, &e))?;
            let file = path.display().to_string();
            let text = String::from_utf8(bytes.clone()).map_err(|_| {
                let mut line = Diagnostic::error("checks.syntax", format!("{file} is not UTF-8"))
                    .at("<checks>")
                    .found("bytes that are not UTF-8")
                    .allowed("a UTF-8 YAML or JSON file")
                    .example("format: taktsim-checks/1");
                line.file = Some(file.clone());
                Failure::one(FailureClass::Invalid, line)
            })?;
            let format = Format::from_path(path).unwrap_or(Format::Yaml);
            load_checks(
                registry,
                model.document(),
                &text,
                format,
                Some(&file),
                bytes,
            )
        }
        ModelSource::Text(text, format) => load_checks(
            registry,
            model.document(),
            text,
            format,
            None,
            text.as_bytes().to_vec(),
        ),
    }
}

/// The observations' bytes, file name and table.
pub(crate) fn read_csv(
    source: ObservationSource<'_>,
    checks: &Checks,
) -> Result<(Vec<u8>, Option<String>, Import), Failure> {
    let (bytes, file) = match source {
        ObservationSource::Path(path) => (
            std::fs::read(path)
                .map_err(|e| file_failure("observations.io", "<observations>", path, &e))?,
            Some(path.display().to_string()),
        ),
        ObservationSource::Text(text) => (text.as_bytes().to_vec(), None),
    };
    let mut options = ReadOptions::default();
    options.naive_timestamps = checks.naive.clone();
    let import = read_observations(bytes.as_slice(), &options)
        .map_err(|error| csv_failure(&error, file.as_deref()))?;
    Ok((bytes, file, import))
}

/// The word of a CSV problem, from an exhaustive match (ADR-0036 §4).
fn problem_word(problem: &Problem) -> &'static str {
    match problem {
        Problem::MissingHeader => "missing_header",
        Problem::Delimiter { .. } => "delimiter",
        Problem::UnknownColumn => "unknown_column",
        Problem::DuplicateColumn => "duplicate_column",
        Problem::MissingColumn => "missing_column",
        Problem::FieldCount { .. } => "field_count",
        Problem::RowTooLong { .. } => "row_too_long",
        Problem::StrayQuote => "stray_quote",
        Problem::TextAfterQuote => "text_after_quote",
        Problem::UnterminatedQuote => "unterminated_quote",
        Problem::InvalidUtf8 => "invalid_utf8",
        Problem::Whitespace => "whitespace",
        Problem::Timestamp(TimestampError::MissingLocalTime { .. }) => "missing_local_time",
        Problem::Timestamp(_) => "timestamp",
        Problem::Name(_) => "name",
        Problem::Value(_) => "value",
        Problem::Unit(_) => "unit",
        // A problem of a later reader.
        _ => "invalid",
    }
}

fn field_path(error: &FieldError) -> String {
    match error.field {
        FieldRef::Column(column) => format!("observations[{}].{}", error.row, column.name()),
        FieldRef::Position(n) => format!("observations[{}].field {n}", error.row),
        FieldRef::Row => format!("observations[{}]", error.row),
    }
}

fn csv_failure(error: &ReadError, file: Option<&str>) -> Failure {
    let (errors, stopped) = match error {
        ReadError::Io(io) => {
            let mut line = Diagnostic::error("observations.io", format!("the observations: {io}"))
                .at("<observations>")
                .found(io.kind().to_string())
                .allowed("a readable file");
            line.file = file.map(str::to_owned);
            return Failure::one(FailureClass::Io, line);
        }
        ReadError::Invalid { errors, stopped } => (errors, *stopped),
        // An error of a later reader.
        _ => {
            return Failure::one(
                FailureClass::Invalid,
                Diagnostic::error("observations.invalid", error.to_string()).at("<observations>"),
            );
        }
    };
    let mut lines: Vec<Diagnostic> = errors
        .iter()
        .map(|e| {
            let mut line = Diagnostic::error(
                &format!("observations.{}", problem_word(&e.problem)),
                e.to_string(),
            )
            .at(field_path(e))
            .found(e.found.clone())
            .allowed(e.allowed())
            .example(e.example());
            line.file = file.map(str::to_owned);
            line.line = Some(e.row);
            line
        })
        .collect();
    if let Some(stopped) = stopped {
        let (word, why) = match stopped {
            Stopped::InvalidHeader => ("observations.header", "the header is invalid"),
            Stopped::ErrorLimit => ("observations.stopped", "the error limit was reached"),
            Stopped::UnclosedQuote => ("observations.stopped", "a quote is never closed"),
            Stopped::RowTooLong => ("observations.stopped", "a row is too long"),
            // A reason of a later reader.
            _ => ("observations.stopped", "reading stopped early"),
        };
        let mut line = Diagnostic::error(word, format!("reading stopped: {why}"))
            .at("observations")
            .found(why)
            .allowed("a file read to its end")
            .example("timestamp,entity,signal,value,unit");
        line.file = file.map(str::to_owned);
        lines.push(line);
    }
    Failure::new(FailureClass::Invalid, lines)
}

/// One data row of the file.
pub(crate) struct Row {
    /// Unix nanoseconds.
    pub(crate) t: i128,
    pub(crate) line: u64,
    pub(crate) entity: Name,
    pub(crate) signal: Name,
    /// `None` for a missing value.
    pub(crate) value: Option<Measurement>,
    pub(crate) implausible: bool,
    /// A naive local time in a repeated hour: `t` is the first of its instants, and the
    /// row has no value (ADR-0037 §10).
    pub(crate) ambiguous: bool,
}

impl Row {
    /// Whether `check` can read it. A stop whose length is missing still is a stop: when it
    /// began is known (ADR-0067 §7).
    pub(crate) fn serves(&self, check: &Check) -> bool {
        if self.value.is_some() {
            !self.implausible
        } else {
            check.kpi == Kpi::Stops && !self.ambiguous
        }
    }
}

/// The data rows and, for each check, the rows of its entity and signal that it can read.
pub(crate) struct Rows {
    pub(crate) all: Vec<Row>,
    /// For each check, its rows in time order.
    pub(crate) series: Vec<Vec<usize>>,
    /// For each row, the checks naming its entity and signal.
    pub(crate) named_by: Vec<Vec<usize>>,
}

impl Rows {
    pub(crate) fn of(import: &Import, checks: &Checks) -> Self {
        let implausible: BTreeSet<usize> = import
            .flags
            .iter()
            .filter(|f| matches!(f.issue, QualityIssue::Implausible { .. }))
            .filter_map(|f| f.table_index)
            .collect();
        let mut rows: Vec<Row> = import
            .table
            .iter()
            .enumerate()
            .map(|(i, o)| Row {
                t: i128::from(o.timestamp.as_unix_nanos()),
                line: import.rows.get(i).copied().unwrap_or_default(),
                entity: o.entity.clone(),
                signal: o.signal.clone(),
                value: Some(o.measurement),
                implausible: implausible.contains(&i),
                ambiguous: false,
            })
            .collect();
        for flag in &import.flags {
            if flag.table_index.is_none() {
                rows.push(Row {
                    t: i128::from(flag.timestamp.as_unix_nanos()),
                    line: flag.row,
                    entity: flag.entity.clone(),
                    signal: flag.signal.clone(),
                    value: None,
                    implausible: false,
                    ambiguous: matches!(flag.issue, QualityIssue::AmbiguousLocalTime),
                });
            }
        }
        let mut series = vec![Vec::new(); checks.list.len()];
        let mut named_by = vec![Vec::new(); rows.len()];
        // By name, since a list of orders is as many checks as it has orders.
        let mut by_name: BTreeMap<(&Name, &Name), Vec<usize>> = BTreeMap::new();
        for (c, check) in checks.list.iter().enumerate() {
            let signals: BTreeSet<&Name> = check.signals.iter().collect();
            for signal in signals {
                by_name.entry((&check.entity, signal)).or_default().push(c);
            }
        }
        for (r, row) in rows.iter().enumerate() {
            let Some(named) = by_name.get(&(&row.entity, &row.signal)) else {
                continue;
            };
            named_by[r].clone_from(named);
            for &c in named {
                if row.serves(&checks.list[c]) {
                    series[c].push(r);
                }
            }
        }
        // The rows without a value come after all others.
        for of_check in &mut series {
            of_check.sort_by_key(|&r| rows[r].t);
        }
        Self {
            all: rows,
            series,
            named_by,
        }
    }

    /// The value of row `r` as a quantity; `None` for a missing or implausible one, which
    /// no check reads.
    fn quantity(&self, r: usize) -> Option<Quantity> {
        self.all[r].value?.to_quantity().ok()
    }

    /// The value of row `r` in its base unit.
    pub(crate) fn value(&self, r: usize) -> f64 {
        match self.quantity(r) {
            Some(Quantity::Duration(time)) => time.as_secs_f64(),
            #[allow(clippy::cast_precision_loss)] // Read from an f64, so exact in one.
            Some(Quantity::Count(count)) => count.get() as f64,
            Some(Quantity::Rate(rate)) => rate.as_per_second(),
            Some(Quantity::Ratio(ratio)) => ratio.as_fraction(),
            Some(Quantity::Number(number)) => number,
            None => 0.0,
        }
    }

    /// The duration row `r` gives, in nanoseconds; 0 for a value that is none.
    pub(crate) fn nanos(&self, r: usize) -> u64 {
        match self.quantity(r) {
            Some(Quantity::Duration(time)) => time.as_nanos(),
            Some(
                Quantity::Count(_) | Quantity::Rate(_) | Quantity::Ratio(_) | Quantity::Number(_),
            )
            | None => 0,
        }
    }

    /// The rows against the checks: units and codes (ADR-0036 §4), and one reported
    /// value per span (ADR-0039 §10).
    pub(crate) fn check_against(&self, checks: &Checks, file: Option<&str>) -> Result<(), Failure> {
        let mut lines = Vec::new();
        self.repeated_reports(checks, file, &mut lines);
        self.misfits(checks, file, &mut lines);
        if lines.is_empty() {
            Ok(())
        } else {
            Err(Failure::new(FailureClass::Invalid, lines))
        }
    }

    /// The rows against the units and codes alone: what `check-data` refuses, which
    /// reports two values for one span among its faults (ADR-0075 §2).
    pub(crate) fn fit_the_checks(
        &self,
        checks: &Checks,
        file: Option<&str>,
    ) -> Result<(), Failure> {
        let mut lines = Vec::new();
        self.misfits(checks, file, &mut lines);
        if lines.is_empty() {
            Ok(())
        } else {
            Err(Failure::new(FailureClass::Invalid, lines))
        }
    }

    /// A line for each row in a wrong unit or with a code no check names.
    fn misfits(&self, checks: &Checks, file: Option<&str>, lines: &mut Vec<Diagnostic>) {
        for (c, check) in checks.list.iter().enumerate() {
            for &r in &self.series[c] {
                if lines.len() >= MAX_ERRORS {
                    break;
                }
                let row = &self.all[r];
                let Some(measurement) = row.value else {
                    continue;
                };
                let (value, unit) = (measurement.value(), measurement.unit());
                let mut line = if check.takes(unit.dimension()) {
                    if check.kpi != Kpi::StateShares {
                        continue;
                    }
                    let code = (value >= 0.0 && value.fract() == 0.0).then_some(value);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    // A whole number at least 0; one too large for u64 names no code.
                    let code = code.map(|v| v as u64);
                    if code.is_some_and(|code| {
                        check.codes.iter().any(|s| s.has(code)) || check.ignored.contains_key(&code)
                    }) {
                        continue;
                    }
                    Diagnostic::error(
                        "compare.unmapped_state",
                        format!(
                            "row {}: code {value} of {} {} is named neither under `states` nor under `ignore_codes` of checks[{}]",
                            row.line,
                            row.entity.as_str(),
                            row.signal.as_str(),
                            check.index
                        ),
                    )
                    .at(format!("observations[{}].value", row.line))
                    .found(value.to_string())
                    .allowed(format!(
                        "a code of checks[{}].states or checks[{}].ignore_codes",
                        check.index, check.index
                    ))
                    // One of the two fixes the `allowed` names, with a label: leaving
                    // the code's rows out claims nothing about what the code means.
                    .example(format!(
                        "checks[{}].ignore_codes: {{\"{value}\": unknown}}",
                        check.index
                    ))
                } else {
                    let allowed: Vec<&str> = Unit::ALL
                        .iter()
                        .filter(|u| check.takes(u.dimension()))
                        .map(|u| u.as_str())
                        .collect();
                    Diagnostic::error(
                        "compare.unit_mismatch",
                        format!(
                            "row {}: {} {} is in {}, but {} reads {}",
                            row.line,
                            row.entity.as_str(),
                            row.signal.as_str(),
                            unit.as_str(),
                            check.metric,
                            allowed.join(", ")
                        ),
                    )
                    .at(format!("observations[{}].unit", row.line))
                    .found(unit.as_str())
                    .allowed(allowed.join(", "))
                    .example(allowed.first().copied().unwrap_or("parts"))
                };
                line.file = file.map(str::to_owned);
                line.line = Some(row.line);
                lines.push(line);
            }
        }
    }

    /// For each check, what is wrong when none of its rows lies in the time the run
    /// covers: the data do not have its entity and signal, or they are of another time. Of
    /// orders, one that was finished after the run ends wants a longer run, if another
    /// was finished within it; one finished before it starts, another start.
    fn misplaced(&self, checks: &Checks, frame: &Frame) -> Vec<Option<&'static str>> {
        let end = frame.start + frame.horizon;
        let mut rows_of: Vec<Vec<&Row>> = vec![Vec::new(); self.series.len()];
        for (row, named) in self.all.iter().zip(&self.named_by) {
            for &c in named {
                rows_of[c].push(row);
            }
        }
        // The time of an ambiguous one is not known.
        let before = |r: &&Row| !r.ambiguous && r.t < frame.start;
        let after = |r: &&Row| !r.ambiguous && r.t > end;
        let some_order_within = checks.list.iter().zip(&rows_of).any(|(check, rows)| {
            check.order().is_some() && rows.iter().any(|r| !before(r) && !after(r))
        });
        checks
            .list
            .iter()
            .zip(&rows_of)
            .map(|(check, rows)| {
                if rows.is_empty() {
                    return Some(compare_advice::MATCHING_ENTITY);
                }
                if check.order().is_some() && some_order_within {
                    // Its last row says when it was finished.
                    return if rows.iter().any(after) {
                        Some(compare_advice::LONGER_RUN)
                    } else {
                        let early = rows.iter().all(before);
                        early.then_some(compare_advice::MATCHING_START)
                    };
                }
                // Rows on both sides of the run can hold what it needs.
                (rows.iter().all(before) || rows.iter().all(after))
                    .then_some(compare_advice::MATCHING_START)
            })
            .collect()
    }

    /// Two rows of one entity and signal that report the same span contradict each
    /// other: `compare.repeated_report` at the later row, naming the earlier one
    /// (ADR-0039 §10).
    fn repeated_reports(&self, checks: &Checks, file: Option<&str>, lines: &mut Vec<Diagnostic>) {
        let mut reported = BTreeSet::new();
        for (c, check) in checks.list.iter().enumerate() {
            let DataKind::Reported { .. } = check.kind else {
                continue;
            };
            let mut series = self.series[c].clone();
            series.sort_by_key(|&r| self.all[r].line);
            let mut first: BTreeMap<(i128, i128), u64> = BTreeMap::new();
            for r in series {
                let row = &self.all[r];
                let Some(span) = check.kind.span(row.t) else {
                    continue;
                };
                let Some(&other) = first.get(&span) else {
                    first.insert(span, row.line);
                    continue;
                };
                if lines.len() >= MAX_ERRORS || !reported.insert(row.line) {
                    continue;
                }
                let utc = taktsim_adapters::observation::UtcOffset::UTC;
                let (from, to) = (instant_text(span.0, utc), instant_text(span.1, utc));
                let mut line = Diagnostic::error(
                    "compare.repeated_report",
                    format!(
                        "row {}: {} {} reports the span {from} to {to}, as row {other} does; two figures for one span contradict each other",
                        row.line,
                        row.entity.as_str(),
                        row.signal.as_str(),
                    ),
                )
                .at(format!("observations[{}].timestamp", row.line))
                .found(format!("rows {other} and {} for {from} to {to}", row.line))
                .allowed("one row per entity, signal and span")
                .example(format!("keep one of rows {other} and {}", row.line));
                line.file = file.map(str::to_owned);
                line.line = Some(row.line);
                lines.push(line);
            }
        }
    }
}

/// The periods in time: Unix nanoseconds.
struct Frame {
    start: i128,
    horizon: i128,
    kind: FrameKind,
    /// With a calendar, the whole window of each of its shifts that is not compared or
    /// excepted: cut by the run's window, of a name not compared, or before it, where a
    /// `reported` row is `outside_shifts` (ADR-0039 §10).
    not_compared: Vec<(i128, i128)>,
    /// The periods of the other part, if a fit divides them (ADR-0073 §1).
    other_part: BTreeSet<u32>,
    /// Which part is compared.
    part: Part,
    /// Whether what is stamped with the end of a shift counts in it, as with `every`.
    holds_its_end: bool,
}

/// Where the span of a `reported` row lies (ADR-0039 §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpanPlace {
    /// The window of a compared or excepted period.
    Period(u32),
    /// The whole window of a shift not compared.
    NotCompared,
    /// No period's window.
    Mismatch,
}

enum FrameKind {
    /// `count` periods as long as the run, one every `every` (ADR-0036 §5).
    Every {
        every: i128,
        count: u32,
        except: BTreeSet<u32>,
    },
    /// The run's shifts of one calendar with a compared name, in time order
    /// (ADR-0037 §10).
    Shifts(Vec<FrameShift>),
}

/// One shift of the run with a compared name.
struct FrameShift {
    number: u32,
    name: String,
    /// Its window, `[from, to)`, as the run folds it (ADR-0037 §8).
    from: i128,
    to: i128,
    from_text: String,
    to_text: String,
    state: ShiftState,
    /// Its place in the result's `shifts`.
    entry: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShiftState {
    Compared,
    /// Left out by `except`.
    Excepted,
    /// Of the other part, if a fit divides the shifts.
    OtherPart,
    /// Cut by the run's window, `whole: false`: neither compared nor excepted.
    Cut,
}

/// Where a time lies among the periods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Before,
    After,
    Between,
    In(u32),
}

impl Frame {
    /// The periods of the checks file over the stored result: with a calendar, the
    /// result's shifts of it with a compared name; one of them at least is compared,
    /// whole and not excepted.
    fn of(
        (checks, part): (&Checks, Part),
        start: i128,
        horizon: i128,
        result: &ResultDocument,
        calendars: &[CalendarShifts],
    ) -> Result<Self, Failure> {
        let other_part = match (&checks.fit, part) {
            (None, _) | (Some(_), Part::Whole) => BTreeSet::new(),
            (Some(fit), Part::Fitted) => fit.held_out.clone(),
            (Some(fit), Part::HeldOut) => fit.fitted.clone(),
        };
        let mut not_compared = Vec::new();
        let kind = match &checks.periods {
            Periods::Every {
                every,
                count,
                except,
            } => FrameKind::Every {
                every: i128::from(*every),
                count: *count,
                except: except.clone(),
            },
            Periods::Calendar {
                calendar,
                shifts,
                except,
            } => {
                let mut listed = Vec::new();
                for (entry, shift) in result.shifts.iter().flatten().enumerate() {
                    if &shift.calendar != calendar || !shifts.contains(&shift.shift) {
                        continue;
                    }
                    let instant = |text: &str| {
                        Timestamp::parse_rfc3339(text)
                            .map(|(t, _)| i128::from(t.as_unix_nanos()))
                            .map_err(|e| {
                                Failure::one(
                                    FailureClass::Internal,
                                    Diagnostic::error(
                                        "internal.compare",
                                        format!("a stored shift's time {text}: {e}"),
                                    ),
                                )
                            })
                    };
                    let state = if except.contains(&shift.number) {
                        ShiftState::Excepted
                    } else if other_part.contains(&shift.number) {
                        ShiftState::OtherPart
                    } else if shift.whole {
                        ShiftState::Compared
                    } else {
                        ShiftState::Cut
                    };
                    listed.push(FrameShift {
                        number: shift.number,
                        name: shift.shift.clone(),
                        from: instant(&shift.from)?,
                        to: instant(&shift.to)?,
                        from_text: shift.from.clone(),
                        to_text: shift.to.clone(),
                        state,
                        entry,
                    });
                }
                let windows = calendars
                    .iter()
                    .filter(|c| &c.calendar == calendar)
                    .flat_map(|c| &c.shifts)
                    .map(|s| {
                        (
                            i128::from(s.from.0.as_unix_nanos()),
                            i128::from(s.to.0.as_unix_nanos()),
                        )
                    });
                not_compared = windows
                    .filter(|&(from, to)| {
                        !listed
                            .iter()
                            .any(|s| s.state != ShiftState::Cut && (s.from, s.to) == (from, to))
                    })
                    .collect();
                if !listed.iter().any(|s| s.state == ShiftState::Compared) {
                    return Err(no_whole_shift(calendar, listed.len()));
                }
                FrameKind::Shifts(listed)
            }
        };
        Ok(Self {
            start,
            horizon,
            kind,
            not_compared,
            other_part,
            part,
            holds_its_end: false,
        })
    }

    /// The whole shifts of `days`, without those of `except`.
    fn of_days(days: &Days<'_>, except: &BTreeSet<u32>) -> Self {
        let offset = |(instant, offset): (Timestamp, UtcOffset)| {
            let unix = i128::from(instant.as_unix_nanos());
            (unix, instant_text(unix, offset))
        };
        let shifts = days.calendar.shifts.iter().enumerate().map(|(entry, s)| {
            let ((from, from_text), (to, to_text)) = (offset(s.from), offset(s.to));
            let whole = s.start >= 0 && s.end <= days.horizon;
            FrameShift {
                number: s.number,
                name: s.name.clone(),
                from,
                to,
                from_text,
                to_text,
                state: match (whole, except.contains(&s.number)) {
                    (false, _) => ShiftState::Cut,
                    (true, true) => ShiftState::Excepted,
                    (true, false) => ShiftState::Compared,
                },
                entry,
            }
        });
        Self {
            start: days.start,
            horizon: days.horizon,
            kind: FrameKind::Shifts(shifts.collect()),
            not_compared: Vec::new(),
            // The days are divided by the day asked for, not by what was fitted.
            other_part: BTreeSet::new(),
            part: Part::Whole,
            holds_its_end: days.holds_its_end,
        }
    }

    /// The period whose window, for a check of window `(from, to)` from a period's
    /// start, is exactly `span` (ADR-0039 §10): a `reported` row is placed by its span,
    /// not its timestamp.
    fn span_place(&self, (from, to): (i128, i128), span: (i128, i128)) -> SpanPlace {
        match &self.kind {
            FrameKind::Every { every, count, .. } => {
                let since = span.0 - self.start - from;
                if span.1 - span.0 != to - from || since < 0 || since % every != 0 {
                    return SpanPlace::Mismatch;
                }
                match u32::try_from(since / every) {
                    Ok(i) if i < *count => SpanPlace::Period(i),
                    Ok(_) | Err(_) => SpanPlace::Mismatch,
                }
            }
            FrameKind::Shifts(shifts) => {
                let listed = shifts.iter().find(|s| (s.from, s.to) == span);
                match listed {
                    Some(s) if s.state != ShiftState::Cut => SpanPlace::Period(s.number),
                    Some(_) => SpanPlace::NotCompared,
                    None if self.not_compared.contains(&span) => SpanPlace::NotCompared,
                    None => SpanPlace::Mismatch,
                }
            }
        }
    }

    /// The shift numbered `i`.
    fn shift(&self, i: u32) -> Option<&FrameShift> {
        match &self.kind {
            FrameKind::Every { .. } => None,
            FrameKind::Shifts(shifts) => shifts
                .binary_search_by_key(&i, |s| s.number)
                .ok()
                .and_then(|k| shifts.get(k)),
        }
    }

    fn period_start(&self, i: u32) -> i128 {
        match &self.kind {
            FrameKind::Every { every, .. } => self.start + i128::from(i) * every,
            FrameKind::Shifts(_) => self.shift(i).map_or(self.start, |s| s.from),
        }
    }

    /// A check's window, `(from, to)` from a period's start, in period `i`; a compared
    /// shift is whole, so the window is the shift's.
    fn window(&self, (from, to): (i128, i128), i: u32) -> (i128, i128) {
        match &self.kind {
            FrameKind::Every { .. } => {
                let s = self.period_start(i);
                (s + from, s + to)
            }
            FrameKind::Shifts(_) => self
                .shift(i)
                .map_or((self.start, self.start), |s| (s.from, s.to)),
        }
    }

    /// Why period `i` is not compared, if it is not.
    fn left_out(&self, i: u32) -> Option<Reason> {
        if self.other_part.contains(&i) {
            return Some(match self.part {
                Part::Whole | Part::HeldOut => Reason::FittedPeriod,
                Part::Fitted => Reason::HeldOutPeriod,
            });
        }
        let excepted = match &self.kind {
            FrameKind::Every { except, .. } => except.contains(&i),
            FrameKind::Shifts(_) => self
                .shift(i)
                .is_some_and(|s| s.state == ShiftState::Excepted),
        };
        excepted.then_some(Reason::ExceptedPeriod)
    }

    fn compared(&self) -> Vec<u32> {
        match &self.kind {
            FrameKind::Every { count, except, .. } => (0..*count)
                .filter(|i| !except.contains(i) && !self.other_part.contains(i))
                .collect(),
            FrameKind::Shifts(shifts) => shifts
                .iter()
                .filter(|s| s.state == ShiftState::Compared)
                .map(|s| s.number)
                .collect(),
        }
    }

    /// The time compared, from the first compared period's start to the last one's end.
    fn wanted(&self, offset: taktsim_adapters::observation::UtcOffset) -> CoverageWanted {
        let periods = self.compared();
        let whole = (0, self.horizon);
        // At least one period is compared: the checks file and `Frame::of` see to it.
        let from = periods
            .first()
            .map_or(self.start, |&i| self.window(whole, i).0);
        let to = periods.last().map_or(from, |&i| self.window(whole, i).1);
        CoverageWanted {
            from: instant_text(from, offset),
            to: instant_text(to, offset),
        }
    }

    /// Where `t` lies. With `every`, a row on the boundary of two adjacent periods counts
    /// in the earlier one (ADR-0036 §5). With a calendar, before and after are the run's
    /// own start and end, and anything else outside a compared or excepted shift is
    /// between; a shift's window is `[from, to)`, as the run folds what a Sink takes in, and
    /// measured events are only of that. So a row at a shift's end belongs to the shift that
    /// starts there (ADR-0037 §8).
    fn place(&self, t: i128) -> Placement {
        match &self.kind {
            FrameKind::Every {
                every,
                count,
                except: _,
            } => {
                if t < self.start {
                    return Placement::Before;
                }
                let since = t - self.start;
                let mut i = since / every;
                if i >= 1 && since % every == 0 && *every == self.horizon {
                    i -= 1;
                }
                let Ok(i) = u32::try_from(i) else {
                    return Placement::After;
                };
                if i >= *count {
                    Placement::After
                } else if t > self.period_start(i) + self.horizon {
                    if i + 1 >= *count {
                        Placement::After
                    } else {
                        Placement::Between
                    }
                } else {
                    Placement::In(i)
                }
            }
            FrameKind::Shifts(shifts) => {
                if t < self.start {
                    return Placement::Before;
                }
                let end = self.start + self.horizon;
                if t > end || (t == end && !self.holds_its_end) {
                    return Placement::After;
                }
                let is_over = |s: &FrameShift| s.to < t || (s.to == t && !self.holds_its_end);
                let k = shifts.partition_point(is_over);
                match shifts.get(k) {
                    Some(s) if s.from <= t && s.state != ShiftState::Cut => Placement::In(s.number),
                    Some(_) | None => Placement::Between,
                }
            }
        }
    }

    /// The compared periods, for the document.
    fn entries(
        &self,
        offset: taktsim_adapters::observation::UtcOffset,
        rows: &BTreeMap<u32, u64>,
    ) -> Vec<PeriodEntry> {
        let count = |i: u32| rows.get(&i).copied().unwrap_or(0);
        match &self.kind {
            FrameKind::Every { .. } => self
                .compared()
                .into_iter()
                .map(|i| PeriodEntry {
                    index: i,
                    from: instant_text(self.period_start(i), offset),
                    to: instant_text(self.period_start(i) + self.horizon, offset),
                    rows: count(i),
                    shift: None,
                })
                .collect(),
            FrameKind::Shifts(shifts) => shifts
                .iter()
                .filter(|s| s.state == ShiftState::Compared)
                .map(|s| PeriodEntry {
                    index: s.number,
                    from: s.from_text.clone(),
                    to: s.to_text.clone(),
                    rows: count(s.number),
                    shift: Some(s.name.clone()),
                })
                .collect(),
        }
    }
}

/// `checks.periods` for a calendar of whose `named` shifts with a compared name none is
/// left whole.
pub(crate) fn no_whole_shift(calendar: &str, named: usize) -> Failure {
    Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "checks.periods",
            format!(
                "no whole shift of calendar {calendar} is left to compare: the run's window cuts or leaves out every one with a compared name; use a shorter warm-up, or fewer shifts in `except`"
            ),
        )
        .at("periods")
        .found(format!(
            "{named} shifts with a compared name, none whole and compared"
        ))
        .allowed("at least one whole shift of the run to compare")
        .example(format!("periods: {{calendar: {calendar}}}")),
    )
}

/// A time of the periods as RFC 3339 in `offset`.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn instant_text(t: i128, offset: taktsim_adapters::observation::UtcOffset) -> String {
    // Periods end at most 10,000 × every after a start that fits i64.
    let nanos = t.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    taktsim_adapters::observation::Timestamp::from_unix_nanos(nanos)
        .rfc3339(SourceOffset::Known(offset))
        .to_string()
}

/// The window of `metric` within its run, as the result states it.
fn over_of(result: &ResultDocument, metric: &str) -> Option<Over> {
    result
        .metrics
        .iter()
        .find(|m| m.name == metric)
        .map(|m| m.over)
}

/// A metric's window within its run, in nanoseconds from the start.
fn window_of(result: &ResultDocument, metric: &str, horizon: i128) -> (i128, i128) {
    match over_of(result, metric) {
        Some(Over::Window { from, to }) => (i128::from(from.as_nanos()), i128::from(to.as_nanos())),
        Some(Over::At { at }) => (i128::from(at.as_nanos()), i128::from(at.as_nanos())),
        None => (0, horizon),
    }
}

/// The measured values of one check: per value (one per code for state shares) and
/// per compared period.
struct Measured {
    /// `values[v][p]`: value `v` in the `p`-th compared period.
    values: Vec<Vec<Option<f64>>>,
    undefined: Vec<Undefined>,
    /// The seconds in ignored codes, per compared period.
    ignored: Option<Vec<f64>>,
}

/// Why a row is not used, in order of priority (ADR-0036 §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    MissingValue,
    Implausible,
    AmbiguousLocalTime,
    Unmapped,
    IgnoredCode,
    BeforeStart,
    AfterEnd,
    ExceptedPeriod,
    FittedPeriod,
    HeldOutPeriod,
    BetweenPeriods,
    OutsideShifts,
    InWarmUp,
    StraddlesWindow,
    SpanMismatch,
    PeriodUndefined,
}

impl Reason {
    const fn word(self) -> &'static str {
        match self {
            Self::MissingValue => "missing_value",
            Self::Implausible => "implausible",
            Self::AmbiguousLocalTime => "ambiguous_local_time",
            Self::Unmapped => "unmapped",
            Self::IgnoredCode => "ignored_code",
            Self::BeforeStart => "before_start",
            Self::AfterEnd => "after_end",
            Self::ExceptedPeriod => "excepted_period",
            Self::FittedPeriod => "fitted_period",
            Self::HeldOutPeriod => "held_out_period",
            Self::BetweenPeriods => "between_periods",
            Self::OutsideShifts => "outside_shifts",
            Self::InWarmUp => "in_warm_up",
            Self::StraddlesWindow => "straddles_window",
            Self::SpanMismatch => "span_mismatch",
            Self::PeriodUndefined => "period_undefined",
        }
    }
}

/// Why a compared period has no value; its word is `Undefined.reason` in the
/// comparison document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PeriodUndefined {
    /// No row of any mapped entity and signal in the window.
    NoRows,
    /// The window is empty: its end is not after its start.
    EmptyWindow,
    /// No event to take a transit statistic of.
    NoEvents,
    /// The interval counts do not cover the window exactly.
    Gap,
    /// A counter has no reading at one of the window's bounds.
    NoReadingAtBound,
    /// A counter decreased inside the window.
    CounterDecreased,
    /// No single reported row spans the window.
    NoReportedValue,
    /// No held value is known at the window's start.
    UnknownAtStart,
    /// The whole window is in ignored codes.
    AllIgnored,
    /// The order was finished after the run ends.
    AfterEnd,
    /// The file stops or starts in the middle of it (ADR-0052 §2, rule 1).
    ReadingsFallShort,
}

impl PeriodUndefined {
    const fn as_str(self) -> &'static str {
        match self {
            Self::NoRows => "no_rows",
            Self::EmptyWindow => "empty_window",
            Self::NoEvents => "no_events",
            Self::Gap => "gap",
            Self::NoReadingAtBound => "no_reading_at_bound",
            Self::CounterDecreased => "counter_decreased",
            Self::NoReportedValue => "no_reported_value",
            Self::UnknownAtStart => "unknown_at_start",
            Self::AllIgnored => "all_ignored",
            Self::AfterEnd => "after_end",
            Self::ReadingsFallShort => READINGS_FALL_SHORT,
        }
    }
}

/// Nanoseconds from one instant to a later one, in seconds.
pub(crate) fn secs(nanos: i128) -> f64 {
    // Instants are i64 nanoseconds and the earlier comes first, so it always fits.
    let nanos = u64::try_from(nanos.max(0)).unwrap_or(u64::MAX);
    SimDuration::from_nanos(nanos).as_secs_f64()
}

struct Measure<'a> {
    rows: &'a Rows,
    frame: &'a Frame,
    checks: &'a Checks,
    windows: &'a [(i128, i128)],
    used: Vec<bool>,
    /// Compared periods without a row of any mapped entity and signal in a window.
    no_rows: BTreeSet<u32>,
    /// Compared periods left out of the checks that read silence (ADR-0052 §2, rule 1).
    left_out: BTreeSet<u32>,
    period_rows: BTreeMap<u32, u64>,
}

impl<'a> Measure<'a> {
    fn new(
        rows: &'a Rows,
        frame: &'a Frame,
        checks: &'a Checks,
        windows: &'a [(i128, i128)],
    ) -> Self {
        let mut period_rows = BTreeMap::new();
        let mut has_rows = BTreeSet::new();
        for (r, row) in rows.all.iter().enumerate() {
            // A row without an instant lies in no period.
            if row.ambiguous {
                continue;
            }
            // A `reported` row lies in the period whose window is its span.
            if let Some(c) = reported_check(rows, checks, r) {
                let span = checks.list[c].kind.span(row.t);
                if let Some(SpanPlace::Period(i)) = span.map(|s| frame.span_place(windows[c], s)) {
                    *period_rows.entry(i).or_insert(0) += 1;
                    if row.value.is_some() && !row.implausible {
                        has_rows.insert(i);
                    }
                }
                continue;
            }
            let Placement::In(i) = frame.place(row.t) else {
                continue;
            };
            *period_rows.entry(i).or_insert(0) += 1;
            let read_in_window = rows.named_by[r].iter().any(|&c| {
                let (a, b) = frame.window(windows[c], i);
                row.serves(&checks.list[c]) && (a..=b).contains(&row.t)
            });
            if read_in_window {
                has_rows.insert(i);
            }
        }
        let no_rows = frame
            .compared()
            .into_iter()
            .filter(|i| !has_rows.contains(i))
            .collect();
        Self {
            rows,
            frame,
            checks,
            windows,
            used: vec![false; rows.all.len()],
            no_rows,
            left_out: BTreeSet::new(),
            period_rows,
        }
    }

    /// The measured values of every check, in the checks file's order.
    fn all(&mut self) -> Vec<Measured> {
        let checks = self.checks;
        checks
            .list
            .iter()
            .enumerate()
            .map(|(c, check)| self.check(c, check))
            .collect()
    }

    fn used_count(&self) -> u64 {
        self.used.iter().filter(|u| **u).count() as u64
    }

    /// The window of check `c` in period `i`.
    fn window(&self, c: usize, i: u32) -> (i128, i128) {
        self.frame.window(self.windows[c], i)
    }

    fn check(&mut self, c: usize, check: &Check) -> Measured {
        let width = if check.kpi == Kpi::StateShares {
            check.codes.len()
        } else {
            1
        };
        let periods: Vec<u32> = self.frame.compared();
        let mut values = vec![Vec::with_capacity(periods.len()); width];
        let mut undefined = Vec::new();
        let mut ignored = Vec::new();
        for &i in &periods {
            let result = if self.no_rows.contains(&i) {
                Err(PeriodUndefined::NoRows)
            } else {
                let read = self.period(c, check, i);
                if reads_silence(check) && self.left_out.contains(&i) {
                    // A period undefined on its own keeps its own reason.
                    read.and(Err(PeriodUndefined::ReadingsFallShort))
                } else {
                    read
                }
            };
            match result {
                Ok((period_values, used, ignored_secs)) => {
                    for r in used {
                        self.used[r] = true;
                    }
                    for (v, value) in period_values.into_iter().enumerate() {
                        values[v].push(Some(value));
                    }
                    ignored.push(ignored_secs);
                }
                Err(reason) => {
                    for column in &mut values {
                        column.push(None);
                    }
                    undefined.push(Undefined {
                        period: i,
                        reason: reason.as_str().to_owned(),
                    });
                    ignored.push(0.0);
                }
            }
        }
        Measured {
            values,
            undefined,
            ignored: (!check.ignored.is_empty()).then_some(ignored),
        }
    }

    /// The values of check `c` in period `i`, the rows they read, and the seconds in
    /// ignored codes.
    #[allow(clippy::type_complexity)] // Three plain parts, named here; a type for them would be used once.
    #[allow(clippy::many_single_char_names)] // a, b, c, i, r: a window's bounds, a check, a period, a row (ADR-0036 §5).
    fn period(
        &self,
        c: usize,
        check: &Check,
        i: u32,
    ) -> Result<(Vec<f64>, Vec<usize>, f64), PeriodUndefined> {
        let (a, b) = self.window(c, i);
        if b <= a {
            return Err(PeriodUndefined::EmptyWindow);
        }
        let length = secs(b - a);
        let series = &self.rows.series[c];
        let inside: Vec<usize> = series
            .iter()
            .copied()
            .filter(|&r| (a..=b).contains(&self.rows.all[r].t))
            .collect();
        // An event on the boundary of two adjacent periods counts in the earlier one; a
        // counter's reading there is a reading at both bounds.
        let events = || -> Vec<usize> {
            inside
                .iter()
                .copied()
                .filter(|&r| self.frame.place(self.rows.all[r].t) == Placement::In(i))
                .collect()
        };
        match check.kind {
            DataKind::Events if check.order().is_some() => self.finished(series, (a, b), inside),
            // Each row is one stop, also one whose length is missing.
            DataKind::Events if check.kpi == Kpi::Stops => {
                let inside = events();
                #[allow(clippy::cast_precision_loss)] // Far below 2^53 rows.
                let count = inside.len() as f64;
                Ok((vec![count], inside, 0.0))
            }
            DataKind::Events if [Kpi::Transit, Kpi::StopLengths].contains(&check.kpi) => {
                let inside = if check.kpi == Kpi::StopLengths {
                    self.ended_stops(series, (a, b), i)
                } else {
                    events()
                };
                let value = self.statistic(check, &inside);
                value
                    .map(|v| (vec![v], inside, 0.0))
                    .ok_or(PeriodUndefined::NoEvents)
            }
            DataKind::Events => {
                let inside = events();
                let sum: f64 = inside.iter().map(|&r| self.rows.value(r)).sum::<f64>() + 0.0;
                Ok((vec![sum / length], inside, 0.0))
            }
            DataKind::IntervalCounts { interval, at_end } => {
                let interval = i128::from(interval);
                let mut used = Vec::new();
                let mut covered = a;
                let mut exact = true;
                let mut sum = 0.0;
                for &r in series {
                    let t = self.rows.all[r].t;
                    let lo = if at_end { t - interval } else { t };
                    let hi = lo + interval;
                    if lo >= a && hi <= b {
                        exact &= lo == covered;
                        covered = hi;
                        sum += self.rows.value(r);
                        used.push(r);
                    }
                }
                if exact && covered == b {
                    Ok((vec![sum / length], used, 0.0))
                } else {
                    Err(PeriodUndefined::Gap)
                }
            }
            DataKind::Counter => {
                let first = inside
                    .iter()
                    .rev()
                    .copied()
                    .find(|&r| self.rows.all[r].t == a);
                let last = inside
                    .iter()
                    .rev()
                    .copied()
                    .find(|&r| self.rows.all[r].t == b);
                let (Some(first), Some(last)) = (first, last) else {
                    return Err(PeriodUndefined::NoReadingAtBound);
                };
                let decreased = inside
                    .windows(2)
                    .any(|w| self.rows.value(w[1]) < self.rows.value(w[0]));
                if decreased {
                    return Err(PeriodUndefined::CounterDecreased);
                }
                let count = self.rows.value(last) - self.rows.value(first);
                Ok((vec![count / length], inside, 0.0))
            }
            DataKind::Held => self.held(check, series, a, b, length),
            DataKind::Reported { .. } => self.reported(check, series, (a, b)),
        }
    }

    /// When an order was finished, from the run's start: at the last of its rows with a
    /// value above 0, since parts of it may be delivered before the others. With one after
    /// the run ends, it was not finished within the run.
    #[allow(clippy::type_complexity)] // `period`'s result, as it returns it.
    fn finished(
        &self,
        series: &[usize],
        (a, b): (i128, i128),
        inside: Vec<usize>,
    ) -> Result<(Vec<f64>, Vec<usize>, f64), PeriodUndefined> {
        let last = series.iter().rev().find(|&&r| self.rows.value(r) > 0.0);
        match last.map(|&r| self.rows.all[r].t) {
            Some(t) if t > b => Err(PeriodUndefined::AfterEnd),
            Some(t) if t >= a => Ok((vec![secs(t - self.frame.start)], inside, 0.0)),
            Some(_) | None => Err(PeriodUndefined::NoEvents),
        }
    }

    /// The check's statistic of the durations in `rows`.
    fn statistic(&self, check: &Check, rows: &[usize]) -> Option<f64> {
        let times = LeadTimes::new(rows.iter().map(|&r| self.rows.nanos(r)).collect());
        let time = match check.statistic {
            Some((_, Some(p))) => times.percentile(p),
            Some(("min", None)) => times.min(),
            Some(("max", None)) => times.max(),
            Some(_) | None => return times.mean_secs(),
        };
        time.map(SimDuration::as_secs_f64)
    }

    /// The stops that ended in the window, as the model's lengths are (ADR-0067 §6): each
    /// row is stamped with its start, and its value is how long it took. One that lasts to
    /// the end of a shift ended in it, although a shift does not hold the instant it ends.
    fn ended_stops(&self, series: &[usize], (a, b): (i128, i128), i: u32) -> Vec<usize> {
        let ended = |&r: &usize| {
            let took = i128::from(self.rows.nanos(r));
            let end = self.rows.all[r].t + took;
            let last = end - took.min(1);
            (a..=b).contains(&end) && self.frame.place(last) == Placement::In(i)
        };
        series.iter().copied().filter(ended).collect()
    }

    /// The value of the one row whose span is the window (ADR-0039 §10); two are
    /// refused before this.
    #[allow(clippy::type_complexity)] // `period`'s result, as it returns it.
    fn reported(
        &self,
        check: &Check,
        series: &[usize],
        window: (i128, i128),
    ) -> Result<(Vec<f64>, Vec<usize>, f64), PeriodUndefined> {
        let mut spanning = series
            .iter()
            .copied()
            .filter(|&r| check.kind.span(self.rows.all[r].t) == Some(window));
        match (spanning.next(), spanning.next()) {
            (Some(r), None) => Ok((vec![self.rows.value(r)], vec![r], 0.0)),
            (None, _) | (Some(_), Some(_)) => Err(PeriodUndefined::NoReportedValue),
        }
    }

    /// The time-weighted level, or each code's share of the time not ignored, over
    /// `[a, b]` (ADR-0036 §5).
    #[allow(clippy::type_complexity)] // `period`'s result, as it returns it.
    fn held(
        &self,
        check: &Check,
        series: &[usize],
        a: i128,
        b: i128,
        length: f64,
    ) -> Result<(Vec<f64>, Vec<usize>, f64), PeriodUndefined> {
        let Some(setter) = series
            .iter()
            .rev()
            .copied()
            .find(|&r| self.rows.all[r].t <= a)
        else {
            return Err(PeriodUndefined::UnknownAtStart);
        };
        let mut segments: Vec<(f64, f64)> = Vec::new();
        let (mut value, mut since) = (self.rows.value(setter), a);
        let mut read = vec![setter];
        for &r in series {
            let t = self.rows.all[r].t;
            if t > a && t <= b {
                segments.push((value, secs(t - since)));
                value = self.rows.value(r);
                since = t;
            }
            if (a..=b).contains(&t) && r != setter {
                read.push(r);
            }
        }
        segments.push((value, secs(b - since)));
        if check.kpi != Kpi::StateShares {
            let area: f64 = segments.iter().map(|(v, d)| v * d).sum::<f64>() + 0.0;
            return Ok((vec![area / length], read, 0.0));
        }
        let code_of = |v: f64| -> Option<u64> {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // Checked against the codes before: a whole number at least 0.
            let code = v as u64;
            (v >= 0.0 && v.fract() == 0.0).then_some(code)
        };
        let ignored_secs: f64 = segments
            .iter()
            .filter(|(v, _)| code_of(*v).is_some_and(|c| check.ignored.contains_key(&c)))
            .map(|(_, d)| d)
            .sum::<f64>()
            + 0.0;
        let counted = length - ignored_secs;
        if counted <= 0.0 {
            return Err(PeriodUndefined::AllIgnored);
        }
        let shares = check
            .codes
            .iter()
            .map(|code| {
                let held: f64 = segments
                    .iter()
                    .filter(|(v, _)| code_of(*v).is_some_and(|c| code.has(c)))
                    .map(|(_, d)| d)
                    .sum::<f64>()
                    + 0.0;
                held / counted
            })
            .collect();
        read.retain(|&r| {
            code_of(self.rows.value(r)).is_none_or(|c| !check.ignored.contains_key(&c))
        });
        Ok((shares, read, ignored_secs))
    }

    /// The first reason that applies to an unused row (ADR-0036 §9).
    #[allow(clippy::many_single_char_names)] // a, b, c, i, r: a window's bounds, a check, a period, a row (ADR-0036 §5).
    fn reason(&self, r: usize) -> (Reason, Option<(u64, String)>) {
        let row = &self.rows.all[r];
        let named = &self.rows.named_by[r];
        if row.value.is_none() {
            // The reader flags a missing value before an ambiguous time.
            if row.ambiguous {
                return (Reason::AmbiguousLocalTime, None);
            }
            return (Reason::MissingValue, None);
        }
        if row.implausible {
            return (Reason::Implausible, None);
        }
        if named.is_empty() {
            return (Reason::Unmapped, None);
        }
        let value = self.rows.value(r);
        for &c in named {
            let check = &self.checks.list[c];
            if check.kpi == Kpi::StateShares && value >= 0.0 && value.fract() == 0.0 {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // A whole number at least 0.
                let code = value as u64;
                if let Some(label) = check.ignored.get(&code) {
                    return (Reason::IgnoredCode, Some((code, label.clone())));
                }
            }
        }
        if let Some(c) = reported_check(self.rows, self.checks, r) {
            let span = self.checks.list[c].kind.span(row.t);
            let reason = match span.map(|s| self.frame.span_place(self.windows[c], s)) {
                Some(SpanPlace::Period(i)) => {
                    self.frame.left_out(i).unwrap_or(Reason::PeriodUndefined)
                }
                Some(SpanPlace::NotCompared) => Reason::OutsideShifts,
                Some(SpanPlace::Mismatch) | None => Reason::SpanMismatch,
            };
            return (reason, None);
        }
        let i = match self.frame.place(row.t) {
            Placement::Before => return (Reason::BeforeStart, None),
            Placement::After => return (Reason::AfterEnd, None),
            Placement::Between => {
                let reason = match self.frame.kind {
                    FrameKind::Every { .. } => Reason::BetweenPeriods,
                    FrameKind::Shifts(_) => Reason::OutsideShifts,
                };
                return (reason, None);
            }
            Placement::In(i) => {
                if let Some(reason) = self.frame.left_out(i) {
                    return (reason, None);
                }
                i
            }
        };
        let s = self.frame.period_start(i);
        let mut straddles = false;
        for &c in named {
            let (a, b) = self.window(c, i);
            match self.checks.list[c].kind {
                DataKind::IntervalCounts { interval, at_end } => {
                    let lo = if at_end {
                        row.t - i128::from(interval)
                    } else {
                        row.t
                    };
                    let hi = lo + i128::from(interval);
                    if hi <= a && lo >= s {
                        return (Reason::InWarmUp, None);
                    }
                    straddles |= lo < a || hi > b;
                }
                DataKind::Events
                | DataKind::Counter
                | DataKind::Held
                | DataKind::Reported { .. } => {
                    if row.t < a {
                        return (Reason::InWarmUp, None);
                    }
                }
            }
        }
        if straddles {
            (Reason::StraddlesWindow, None)
        } else {
            (Reason::PeriodUndefined, None)
        }
    }

    fn unused_groups(&self) -> Vec<UnusedGroup> {
        type Key = (Reason, String, String, Option<u64>);
        let mut groups: BTreeMap<Key, (u64, u64, u64, Option<String>)> = BTreeMap::new();
        for (r, row) in self.rows.all.iter().enumerate() {
            if self.used[r] {
                continue;
            }
            let (reason, code) = self.reason(r);
            let key = (
                reason,
                row.entity.as_str().to_owned(),
                row.signal.as_str().to_owned(),
                code.as_ref().map(|(c, _)| *c),
            );
            let group = groups
                .entry(key)
                .or_insert((0, row.line, row.line, code.map(|(_, l)| l)));
            group.0 += 1;
            group.1 = group.1.min(row.line);
            group.2 = group.2.max(row.line);
        }
        groups
            .into_iter()
            .map(
                |((reason, entity, signal, code), (count, first, last, label))| UnusedGroup {
                    reason: reason.word().to_owned(),
                    entity,
                    signal,
                    count,
                    first_row: first,
                    last_row: last,
                    code,
                    label,
                },
            )
            .collect()
    }
}

/// The first check of kind `reported` that names row `r`'s entity and signal.
fn reported_check(rows: &Rows, checks: &Checks, r: usize) -> Option<usize> {
    rows.named_by[r]
        .iter()
        .copied()
        .find(|&c| matches!(checks.list[c].kind, DataKind::Reported { .. }))
}

/// The days of a run that `stop-costs` reads (ADR-0077 §2): the shifts of one calendar, or
/// periods of `every` written as such.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Days<'a> {
    pub(crate) calendar: &'a CalendarShifts,
    /// Whether what happens at the end of a day counts in it.
    pub(crate) holds_its_end: bool,
    /// The start of the run and its length, in nanoseconds: Unix time, and a time.
    pub(crate) start: i128,
    pub(crate) horizon: i128,
    pub(crate) offset: UtcOffset,
}

/// What the data say of a day.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DayRead {
    pub(crate) number: u32,
    /// Whether any row that a check names lies in it.
    pub(crate) has_rows: bool,
    /// The value of the check asked for, or the word for why there is none.
    pub(crate) value: Result<f64, String>,
}

/// What the data say of each whole day, and the value of the check at `of` in it.
pub(crate) fn read_days(
    import: &Import,
    checks: &Checks,
    of: usize,
    days: &Days<'_>,
) -> Vec<DayRead> {
    let rows = Rows::of(import, checks);
    let frame = Frame::of_days(days, &BTreeSet::new());
    let windows = vec![(0, days.horizon); checks.list.len()];
    let evidence = Evidence::of(&rows, &frame, checks, &windows, days.offset);
    let column = evidence.measured.get(of).and_then(|m| m.values.first());
    let why = |number: u32| {
        let undefined = evidence.measured.get(of).map(|m| m.undefined.iter());
        let found = undefined.into_iter().flatten().find(|u| u.period == number);
        found.map_or_else(String::new, |u| u.reason.clone())
    };
    let compared = frame.compared().into_iter().enumerate();
    compared
        .map(|(p, number)| DayRead {
            number,
            has_rows: !evidence.measure.no_rows.contains(&number),
            value: column
                .and_then(|values| values.get(p).copied().flatten())
                .ok_or_else(|| why(number)),
        })
        .collect()
}

/// Judges the values of `checks` over the days that are not in `except`, as `compare` does
/// over shifts (ADR-0042); `shifts` are those of `days` in the model's runs.
pub(crate) fn judge_days(
    import: &Import,
    checks: &Checks,
    (days, except): (&Days<'_>, &BTreeSet<u32>),
    (model, result): (&Model, &ResultDocument),
) -> Result<Vec<CheckEntry>, Failure> {
    let rows = Rows::of(import, checks);
    let frame = Frame::of_days(days, except);
    let windows = vec![(0, days.horizon); checks.list.len()];
    let evidence = Evidence::of(&rows, &frame, checks, &windows, days.offset);
    let draws = !result.provenance.seeds.is_empty();
    let judged = judge_all(
        checks,
        &[],
        &Data {
            measured: &evidence.measured,
            original: evidence.original.as_deref(),
            readings: evidence.readings,
            incomplete: evidence.coverage.is_some() || !evidence.measure.no_rows.is_empty(),
            misplaced: &rows.misplaced(checks, &frame),
        },
        result,
        &frame,
        &Steps {
            seeds: SeedsRun::of_model(model.document(), draws),
            wanted: frame.wanted(days.offset),
        },
    )?;
    Ok(judged.entries)
}

/// The value of `check` in the metrics of one run, per second for a rate.
pub(crate) fn value_in(metrics: &[Metric], check: &Check) -> Option<f64> {
    let found = simulated(metrics, check, None);
    found.values.first().copied().flatten()
}

/// The verdicts of every value.
struct Judged {
    entries: Vec<CheckEntry>,
    /// The place of each entry's check in the checks file.
    places: Vec<usize>,
    /// Over calendar shifts: each entry's spreads and the warning's tests (ADR-0042 §3).
    spreads: Vec<Option<ShiftSpread>>,
    /// The assumptions the methods used over shifts add (ADR-0042 §2, §4).
    assumes: Vec<String>,
    k: u32,
}

impl Judged {
    fn counts(&self) -> Counts {
        let mut counts = Counts {
            agrees: 0,
            cannot_tell_yet: 0,
            differs: 0,
            not_judged: 0,
        };
        for entry in &self.entries {
            match entry.verdict.as_str() {
                "agrees" => counts.agrees += 1,
                CANNOT_TELL_YET => counts.cannot_tell_yet += 1,
                "differs" => counts.differs += 1,
                _ => counts.not_judged += 1,
            }
        }
        counts
    }

    /// How many values have a gap larger than their threshold.
    fn gaps_beyond_threshold(&self) -> u32 {
        let beyond = |e: &&CheckEntry| e.gap_beyond_threshold == Some(true);
        u32::try_from(self.entries.iter().filter(beyond).count()).unwrap_or(u32::MAX)
    }

    /// The model's score: the root of the mean of the squares of its values' scores.
    fn score(&self) -> Option<f64> {
        let scores: Vec<f64> = self.entries.iter().filter_map(|e| e.score).collect();
        root_mean_square(&scores)
    }

    /// What makes the comparison fail, each word once (ADR-0052 §2). A value that is
    /// only not shown within its threshold does not (the owner, 2026-12-06).
    fn failed_because(&self) -> Vec<String> {
        [
            "differs",
            "not_judged",
            READINGS_FALL_SHORT,
            TOO_FEW_READINGS,
        ]
        .into_iter()
        .filter(|word| {
            self.entries.iter().any(|e| {
                e.verdict == *word
                    || (e.verdict == CANNOT_TELL_YET && e.reason.as_deref() == Some(*word))
            })
        })
        .map(str::to_owned)
        .collect()
    }

    /// The warnings of each value in turn: `compare.not_shown_within`, then
    /// `compare.measured_varies_more`. `seeds` is how the compared result ran them.
    fn warnings(&self, seeds: SeedsRun) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        for ((e, i), spread) in self.entries.iter().zip(&self.places).zip(&self.spreads) {
            if e.reason.as_deref() == Some(NOT_SHOWN_WITHIN) {
                let beyond = short(e.differs_beyond.unwrap_or_default());
                let threshold = threshold_text(&e.threshold, &e.unit);
                // Issues #135 and #139: the interval's ends, and what more data would do.
                let advice = compare_advice::more_data(e, seeds);
                let mut warning = Diagnostic::warning(
                    "compare.not_shown_within",
                    format!(
                        "{}{}: can't tell yet, since {}; {}",
                        e.metric,
                        row_text(&e.row),
                        compare_advice::not_shown(e, &format!("its threshold of {threshold}")),
                        advice.text
                    ),
                )
                .at(format!("checks[{i}]"))
                .found(format!("differs_beyond {beyond} {}", e.unit))
                .allowed(format!("a gap shown within {threshold}"))
                .example(advice.example);
                warning.check = Some(check_ref(e, *i));
                out.push(warning);
            }
            if let Some(spread) = spread.filter(ShiftSpread::warns) {
                out.push(varies_more(e, *i, &spread));
            }
        }
        out
    }
}

/// The value `e` of the check at `index` of the checks file, for a warning about it.
fn check_ref(e: &CheckEntry, index: usize) -> CheckRef {
    CheckRef {
        index: index as u64,
        metric: e.metric.clone(),
        row: e.row.clone(),
        data: e.data.clone(),
    }
}

/// The verdict of a value whose data are too few to say (ADR-0052 §2).
pub(crate) const CANNOT_TELL_YET: &str = "cannot_tell_yet";
/// Its reason when the interval is too wide for the threshold; the comparison may pass.
pub(crate) const NOT_SHOWN_WITHIN: &str = "not_shown_within";
/// Its reason when rule 1 leaves no period; the comparison fails.
pub(crate) const READINGS_FALL_SHORT: &str = "readings_fall_short";
/// Its reason when rule 2 finds too few readings; the comparison fails.
pub(crate) const TOO_FEW_READINGS: &str = "too_few_readings";

/// Why the orders are not judged when the model has too few runs to say how far a list
/// strays (ADR-0036 §7).
pub(crate) const TOO_FEW_RUNS: &str = "too_few_runs";

/// How the `found` of a `compare.measured_varies_more` starts when the model holds the
/// value constant; the text view words its note from what fired (ADR-0049 §5).
pub(crate) const FOUND_CONSTANT: &str = "a constant model";
/// How it ends when the model's shifts do not vary within a run.
pub(crate) const FOUND_FLAT: &str = "the model's 0";
/// What it holds when the measured shifts vary more than the model's.
pub(crate) const FOUND_RATIO: &str = "spread_ratio";
/// What it holds when the measured shifts run in longer stretches than the model's.
pub(crate) const FOUND_RUNS: &str = "lag-1 autocorrelation";

/// `compare.measured_varies_more` (ADR-0042 §3, §4): the measured shifts vary clearly
/// more than the model's, or in longer runs, or the model holds the value constant.
fn varies_more(e: &CheckEntry, index: usize, spread: &ShiftSpread) -> Diagnostic {
    let value = format!("{}{}", e.metric, row_text(&e.row));
    let unit = &e.unit;
    let measured = short(spread.measured_spread());
    let allowed = "a ratio below 1.5, or within chance; runs no longer than the model's";
    let (message, found) = if spread.model_constant() {
        let held = short(e.simulated.value.unwrap_or_default());
        (
            format!(
                "{value}: the model holds this value constant ({held} {unit} in every replication) while the measured shifts vary (spread {measured} {unit} per shift); it is judged on the plant's spread alone: model what varies, or accept the value as judged on the plant's spread"
            ),
            format!("{FOUND_CONSTANT} against a measured spread of {measured} {unit} per shift"),
        )
    } else if let Some(ratio) = spread.ratio() {
        let mut parts = Vec::new();
        let mut found = Vec::new();
        if spread.varies_more() {
            parts.push(format!(
                "the measured shifts vary {} times as much as the model's around its shift levels ({measured} against {} {unit} per shift); the interval allows for it, but the model is missing a source of variation, or its shift levels differ from the plant's: see `per_shift`, then model what varies (a product mix, a varying stop) or compare a stretch where it is constant",
                short_ratio(ratio),
                short(spread.simulated_spread()),
            ));
            found.push(format!("{FOUND_RATIO} {}", short_ratio(ratio)));
        }
        if let (true, Some((plant, model))) = (spread.longer_runs(), spread.lag1()) {
            parts.push(format!(
                "the measured shifts run in longer stretches than the model's (lag-1 autocorrelation {} against {} around its shift levels); campaigns longer than about √m shifts make the interval too narrow (see `error_rate.assumes`)",
                short_ratio(plant),
                short_ratio(model),
            ));
            found.push(format!(
                "{FOUND_RUNS} {} against {}",
                short_ratio(plant),
                short_ratio(model)
            ));
        }
        (
            format!("{value}: {}", parts.join("; also, ")),
            found.join("; "),
        )
    } else {
        (
            format!(
                "{value}: the model's shifts do not vary within a run while the measured shifts do (spread {measured} {unit} per shift); the interval allows for it, but the model is missing a source of variation: see `per_shift`, then model what varies (a product mix, a varying stop)"
            ),
            format!("a measured spread of {measured} {unit} per shift, {FOUND_FLAT}"),
        )
    };
    let mut warning = Diagnostic::warning("compare.measured_varies_more", message)
        .at(format!("checks[{index}]"))
        .found(found)
        .allowed(allowed)
        .example("a model whose shifts vary as the plant's do, a spread_ratio near 1");
    warning.check = Some(check_ref(e, index));
    warning
}

/// A ratio or a correlation to two decimals: `3.45`, `-0.12`.
fn short_ratio(v: f64) -> String {
    let text = format!("{v:.2}");
    if text == "-0.00" {
        "0.00".to_owned()
    } else {
        text
    }
}

/// The error rates measured for `prediction_both_spreads` over some number of shifts, each
/// the worst found over the plant's extra variation, rounded (ADR-0043's table).
struct ShiftRates {
    /// Extra variation in campaigns, neighbouring shifts correlated 0.5.
    campaigns: &'static str,
    /// The same, correlated 0.8.
    strong_campaigns: &'static str,
    /// Independent extra variation, the model's own shifts offsetting each other within
    /// a run: lag-1 correlation −0.5.
    offsetting: &'static str,
    /// The same, −0.8.
    strong_offsetting: &'static str,
}

/// The rates with `m` shifts.
const fn shift_rates(m: usize) -> ShiftRates {
    let (campaigns, strong_campaigns, offsetting, strong_offsetting) = match m {
        0..=2 => ("29 %", "37 %", "20 %", "28 %"),
        3 => ("21 %", "35 %", "13 %", "15 %"),
        4..=16 => ("26 %", "54 %", "11 %", "18 %"),
        17.. => ("11 %", "25 %", "7 %", "10 %"),
    };
    ShiftRates {
        campaigns,
        strong_campaigns,
        offsetting,
        strong_offsetting,
    }
}

/// The assumption a value judged over `m` shifts by `method` adds (ADR-0042 §2, §4,
/// amended by ADR-0043).
fn shift_assumption(method: Method, m: usize) -> Option<String> {
    match method {
        Method::PredictionBothSpreads => {
            let ShiftRates {
                campaigns,
                strong_campaigns,
                offsetting,
                strong_offsetting,
            } = shift_rates(m);
            let offsetting = if m == 2 {
                format!(
                    "; with two shifts the plant's spread rests on one degree of freedom: measured up to 13 % even with independent shifts, and up to {offsetting} if the model's shifts offset each other within a run (work carried from one shift to the next; lag-1 correlation −0.5; {strong_offsetting} at −0.8)"
                )
            } else {
                format!(
                    "; if the model's shifts offset each other within a run (work carried from one shift to the next), measured up to {offsetting} even with independent shifts (lag-1 correlation −0.5; {strong_offsetting} at −0.8)"
                )
            };
            Some(format!(
                "the plant's variation beyond the model's is taken as independent from shift to shift (between batches of about √m shifts, from 17 shifts); if it runs in campaigns the error rate is higher: with {m} shifts, measured up to {campaigns} with neighbouring shifts correlated 0.5 and {strong_campaigns} at 0.8{offsetting}"
            ))
        }
        Method::MeasuredOnly => Some(if m >= 17 {
            "the model holds this value constant, so the measured shifts are taken as independent (between batches of about √m shifts, from 17 shifts): measured up to 10 % if neighbouring shifts are correlated 0.5 and 25 % at 0.8".to_owned()
        } else {
            let (half, strong) = if m <= 2 {
                ("9 %", "15 %")
            } else {
                ("26 %", "54 %")
            };
            format!(
                "the model holds this value constant, so the measured shifts are taken as independent (between batches of about √m shifts, from 17 shifts): with {m} shifts, measured up to {half} if neighbouring shifts are correlated 0.5 and {strong} at 0.8"
            )
        }),
        Method::Welch
        | Method::PredictionFromSimulated
        | Method::PredictionFromMeasured
        | Method::SimulatedOnly
        | Method::PredictionJoint => None,
    }
}

/// `v` to six decimals, a rounding error below them as `0.000000`, not `-0.000000`.
pub(crate) fn fixed(v: f64) -> String {
    numbers::fixed(v, 6)
}

/// `v` to six decimals without trailing zeros: `0.000742`, `47.95207`, `5`.
pub(crate) fn short(v: f64) -> String {
    numbers::trimmed(v, 6)
}

/// A threshold in words: `5 % (0.000742 items/s)` or `0.05 share`.
pub(crate) fn threshold_text(threshold: &ThresholdEntry, unit: &MetricUnit) -> String {
    match (threshold.relative, threshold.value) {
        (Some(r), Some(value)) => format!("{} % ({} {unit})", short(r * 100.0), short(value)),
        // Without a measured value, a relative threshold has none in the unit.
        (Some(r), None) => format!("{} %", short(r * 100.0)),
        (None, value) => format!(
            "{} {unit}",
            short(value.or(threshold.absolute).unwrap_or_default())
        ),
    }
}

/// The row of a value in words, for a person: ` code 2`, ` p90`.
pub(crate) fn row_text(row: &RowEntry) -> String {
    match (&row.label, &row.statistic) {
        // One kind of stop (ADR-0067 §7).
        (Some(label), Some(statistic)) => return format!("[{label},statistic={statistic}]"),
        (Some(label), None) => return format!("[{label}]"),
        (None, _) => {}
    }
    if let Some(factor) = &row.factor {
        return format!(" {factor}");
    }
    // Several codes for the same states (ADR-0046): ` codes 6, 8 (off)`.
    let code = match (&row.codes, row.code) {
        (Some(codes), _) => {
            let codes: Vec<String> = codes.iter().map(ToString::to_string).collect();
            Some(format!("codes {}", codes.join(", ")))
        }
        (None, code) => code.map(|code| format!("code {code}")),
    };
    match (&row.statistic, code) {
        (Some(statistic), _) => format!(" {statistic}"),
        (None, Some(code)) => match &row.states {
            Some(states) => format!(" {code} ({})", states.join(", ")),
            None => format!(" {code}"),
        },
        (None, None) => String::new(),
    }
}

/// The simulated values of one value of a check: per replication, or exact.
struct Simulated {
    values: Vec<Option<f64>>,
    exact: bool,
    /// The stored statement of a single row, carried over.
    accuracy: Option<Vec<Accuracy>>,
    /// Without a word when the result does not have the metric.
    unit: MetricUnit,
}

fn simulated(metrics: &[Metric], check: &Check, states: Option<&[String]>) -> Simulated {
    let Some(metric) = metrics.iter().find(|m| m.name == check.metric) else {
        return Simulated {
            values: vec![],
            exact: false,
            accuracy: None,
            unit: MetricUnit::from(""),
        };
    };
    let rows: Vec<_> = metric
        .values
        .iter()
        .filter(|v| match check.kpi {
            Kpi::StateShares => v.labels.as_ref().is_some_and(|labels| {
                states.is_some_and(|s| labels.get("state").is_some_and(|state| s.contains(state)))
            }),
            Kpi::Transit => v.labels.as_ref().is_some_and(|labels| {
                labels.get("statistic").map(String::as_str) == check.statistic.map(|s| s.0)
            }),
            Kpi::Deliveries => match (&check.class, &v.labels) {
                (None, labels) => labels.is_none(),
                (Some((dimension, class)), labels) => labels
                    .as_ref()
                    .is_some_and(|labels| labels.get(*dimension) == Some(class)),
            },
            Kpi::Occupancy | Kpi::ChangeoverShare => v.labels.is_none(),
            Kpi::Stops => {
                let stop = v.labels.as_ref().and_then(|labels| labels.get(STOP));
                stop == check.class.as_ref().map(|(_, stop)| stop)
            }
            Kpi::StopLengths => v.labels.as_ref().is_some_and(|labels| {
                labels.get(STOP) == check.class.as_ref().map(|(_, stop)| stop)
                    && labels.get("statistic").map(String::as_str) == check.statistic.map(|s| s.0)
            }),
            Kpi::GroupCompletion => {
                let order = v.labels.as_ref().and_then(|labels| labels.get(ORDER));
                order.is_some_and(|order| check.order() == Some(order.as_str()))
            }
            Kpi::Oee => v
                .labels
                .as_ref()
                .is_some_and(|labels| labels.get("factor").map(String::as_str) == check.factor),
            // Not comparable (§3): the checks file refuses them before this.
            Kpi::InProgress
            | Kpi::AwaitingRelease
            | Kpi::Outcomes
            | Kpi::OutcomeShares
            | Kpi::Changeovers
            | Kpi::HeldUpShare
            | Kpi::GroupStatuses
            | Kpi::GroupsOnTime
            | Kpi::GroupsOnTimeInFull
            | Kpi::GroupLateness
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses => false,
        })
        .collect();
    let exact = rows.iter().any(|v| {
        v.accuracy.iter().any(
            |a| matches!(&a.kind, AccuracyKind::None { reason, .. } if *reason == NoIntervalReason::NoRandomDraws),
        )
    });
    let replications = rows
        .first()
        .and_then(|v| v.per_replication.as_ref())
        .map(|p| p.values.len());
    let values = replications.map_or_else(
        || {
            let sum: Option<f64> = rows.iter().map(|v| v.value.as_f64()).sum();
            if rows.is_empty() { vec![] } else { vec![sum] }
        },
        |n| {
            (0..n)
                .map(|j| {
                    rows.iter()
                        .map(|v| {
                            v.per_replication
                                .as_ref()
                                .and_then(|p| p.values.get(j).copied().flatten())
                                .and_then(crate::result::Scalar::as_f64)
                        })
                        .sum()
                })
                .collect()
        },
    );
    Simulated {
        values,
        exact,
        accuracy: (rows.len() == 1).then(|| rows[0].accuracy.clone()),
        unit: metric.unit.clone(),
    }
}

/// What can be said about one side's error, from its values (ADR-0024 §4).
fn side_accuracy(
    values: &[Option<f64>],
    exact: bool,
    one: (NoIntervalReason, &str),
) -> Vec<Accuracy> {
    if exact {
        return vec![Accuracy::none(
            NoIntervalReason::NoRandomDraws,
            "the model draws nothing, so the number is exact for this model",
        )];
    }
    let defined: Vec<f64> = values.iter().flatten().copied().collect();
    let mut out = Vec::new();
    let all_equal = defined.windows(2).all(|w| w[0].to_bits() == w[1].to_bits());
    match defined.len() {
        0 => out.push(Accuracy::none(
            NoIntervalReason::Undefined,
            "no value is defined",
        )),
        1 => out.push(Accuracy::none(one.0, one.1)),
        _ if all_equal => out.push(Accuracy::none(
            NoIntervalReason::NoVariationObserved,
            "every value is the same; an interval of width zero would not be certainty",
        )),
        _ => out.push(
            match ConfidenceInterval::from_values(&defined, ConfidenceLevel::DEFAULT) {
                Ok(interval) => Accuracy {
                    kind: AccuracyKind::Sampling(SamplingInterval::from(&interval)),
                    target: None,
                    reached: None,
                },
                // A number without a word on its error is not a result (spec §2).
                Err(error) => Accuracy::none(
                    NoIntervalReason::NoInterval,
                    &format!("an interval could not be computed: {error}"),
                ),
            },
        ),
    }
    let undefined = values.len() - defined.len();
    if undefined > 0 && !defined.is_empty() {
        let (undefined, of) = (
            u32::try_from(undefined).unwrap_or(u32::MAX),
            u32::try_from(values.len()).unwrap_or(u32::MAX),
        );
        out.push(Accuracy {
            kind: AccuracyKind::PartlyUndefined {
                undefined,
                of,
                detail: format!("{undefined} of {of} values are undefined and left out"),
            },
            target: None,
            reached: None,
        });
    }
    out
}

/// One value of a check, ready to judge.
struct Value_ {
    check: usize,
    row: RowEntry,
    simulated: Simulated,
    measured: Vec<Option<f64>>,
    /// With calendar periods, each shift of J (ADR-0037 §10).
    per_shift: Option<Vec<ShiftValue>>,
    /// With calendar periods and a shift in J: the values per replication and shift,
    /// judged over shifts (ADR-0042).
    shifts: Option<ShiftTable>,
}

/// The values of one value over the compared shifts J (ADR-0042 §1).
struct ShiftTable {
    /// One row per replication with a value in every shift of J.
    rows: Vec<Vec<f64>>,
    /// A model that draws nothing: its value in each shift of J; empty if one is
    /// undefined.
    exact: Option<Vec<f64>>,
    /// The plant's value in each shift of J.
    plant: Vec<f64>,
    /// For each compared shift, whether it is in J.
    in_j: Vec<bool>,
}

impl ShiftTable {
    fn side(&self) -> Shifts<'_> {
        self.exact
            .as_deref()
            .map_or(Shifts::Replications(&self.rows), Shifts::Exact)
    }
}

/// Every value asked for, in the checks file's order, and within a check by code.
fn values_of(
    checks: &Checks,
    measured: &[Measured],
    result: &ResultDocument,
    frame: &Frame,
) -> Vec<Value_> {
    let mut values = Vec::new();
    for (index, check) in checks.list.iter().enumerate() {
        let mut push = |row: RowEntry, states: Option<&[String]>, measured: &[Option<f64>]| {
            let value = match &frame.kind {
                FrameKind::Every { .. } => Value_ {
                    check: index,
                    row,
                    simulated: simulated(&result.metrics, check, states),
                    measured: measured.to_vec(),
                    per_shift: None,
                    shifts: None,
                },
                FrameKind::Shifts(_) => {
                    let (simulated, measured, per_shift, table) =
                        over_shifts(frame, result, check, states, measured);
                    Value_ {
                        check: index,
                        row,
                        simulated,
                        measured,
                        per_shift: Some(per_shift),
                        shifts: (!table.plant.is_empty()).then_some(table),
                    }
                }
            };
            values.push(value);
        };
        if check.kpi == Kpi::StateShares {
            for (v, code) in check.codes.iter().enumerate() {
                push(
                    RowEntry {
                        statistic: None,
                        factor: None,
                        label: None,
                        code: Some(code.code),
                        codes: code.merged(),
                        states: Some(code.states.clone()),
                    },
                    Some(&code.states),
                    &measured[index].values[v],
                );
            }
        } else {
            push(
                RowEntry {
                    statistic: check.statistic.map(|s| s.0.to_owned()),
                    factor: check.factor.map(str::to_owned),
                    label: check
                        .class
                        .as_ref()
                        .map(|(dimension, class)| format!("{dimension}={class}")),
                    code: None,
                    codes: None,
                    states: None,
                },
                None,
                measured[index]
                    .values
                    .first()
                    .map_or(&[][..], Vec::as_slice),
            );
        }
    }
    values
}

/// A value over the compared shifts (ADR-0037 §10): J is the shifts with a defined
/// measured value; the measured side is one value, ȳ, their mean; each replication's
/// simulated value is its mean over the same shifts, undefined if any of them is; and
/// each shift of J is shown with its own values. The table holds the values per
/// replication and shift of J, for the rule over shifts (ADR-0042).
fn over_shifts(
    frame: &Frame,
    result: &ResultDocument,
    check: &Check,
    states: Option<&[String]>,
    measured: &[Option<f64>],
) -> (Simulated, Vec<Option<f64>>, Vec<ShiftValue>, ShiftTable) {
    let FrameKind::Shifts(shifts) = &frame.kind else {
        return (
            simulated(&result.metrics, check, states),
            measured.to_vec(),
            Vec::new(),
            ShiftTable {
                rows: Vec::new(),
                exact: None,
                plant: Vec::new(),
                in_j: Vec::new(),
            },
        );
    };
    let compared: Vec<&FrameShift> = shifts
        .iter()
        .filter(|s| s.state == ShiftState::Compared)
        .collect();
    let entries = result.shifts.as_deref().unwrap_or_default();
    let of = |shift: &FrameShift| {
        entries.get(shift.entry).map_or_else(
            || simulated(&[], check, states),
            |e| simulated(&e.metrics, check, states),
        )
    };
    let j: Vec<(&FrameShift, f64)> = compared
        .iter()
        .zip(measured)
        .filter_map(|(s, y)| y.map(|y| (*s, y)))
        .collect();
    let ys: Vec<f64> = j.iter().map(|(_, y)| *y).collect();
    // Without J, the simulated side is still shown, over every compared shift.
    let over: Vec<&FrameShift> = if j.is_empty() {
        compared
    } else {
        j.iter().map(|(s, _)| *s).collect()
    };
    let each: Vec<Simulated> = over.iter().map(|s| of(s)).collect();
    let n = each.iter().map(|s| s.values.len()).max().unwrap_or(0);
    let values = (0..n)
        .map(|i| {
            let row: Option<Vec<f64>> = each
                .iter()
                .map(|s| s.values.get(i).copied().flatten())
                .collect();
            row.and_then(|row| mean(&row))
        })
        .collect();
    let exact = !each.is_empty() && each.iter().all(|s| s.exact);
    let rows: Vec<Vec<f64>> = (0..n)
        .filter_map(|i| {
            each.iter()
                .map(|s| s.values.get(i).copied().flatten())
                .collect()
        })
        .collect();
    let table = ShiftTable {
        exact: exact.then(|| {
            each.iter()
                .map(|s| s.values.first().copied().flatten())
                .collect::<Option<Vec<f64>>>()
                .unwrap_or_default()
        }),
        rows,
        plant: ys.clone(),
        in_j: measured.iter().map(Option::is_some).collect(),
    };
    let combined = Simulated {
        values,
        exact,
        accuracy: None,
        unit: each
            .iter()
            .map(|s| s.unit.clone())
            .find(|u| *u != "")
            .unwrap_or_else(|| MetricUnit::from("")),
    };
    let per_shift = j
        .iter()
        .zip(&each)
        .map(|((shift, y), sim)| {
            let defined: Vec<f64> = sim.values.iter().flatten().copied().collect();
            ShiftValue {
                number: shift.number,
                shift: shift.name.clone(),
                from: shift.from_text.clone(),
                to: shift.to_text.clone(),
                measured: *y,
                simulated: if sim.exact {
                    defined.first().copied()
                } else {
                    mean(&defined)
                },
                accuracy: side_accuracy(&sim.values, sim.exact, SINGLE_REPLICATION),
            }
        })
        .collect();
    (combined, vec![mean(&ys)], per_shift, table)
}

/// The statement of one replication's value.
const SINGLE_REPLICATION: (NoIntervalReason, &str) = (
    NoIntervalReason::SingleReplication,
    "one replication has no interval; run several seeds",
);

/// The values, each back at its place: a place that is not `there` stays empty.
fn in_places(there: &[bool], values: Vec<f64>) -> Vec<Option<f64>> {
    let mut values = values.into_iter();
    there
        .iter()
        .map(|&there| there.then(|| values.next()).flatten())
        .collect()
}

impl Value_ {
    /// The defined simulated and measured values.
    fn defined(&self) -> (Vec<f64>, Vec<f64>) {
        (
            self.simulated.values.iter().flatten().copied().collect(),
            self.measured.iter().flatten().copied().collect(),
        )
    }

    /// The value as a search reads it. Over shifts each measured one has the model's own
    /// difference of that shift from the others taken out, which no fit is to explain: an
    /// early shift may make fewer parts than a late one in both. A shift without a value keeps
    /// its empty place, so that the places of two checks are the same shift.
    fn steering(self) -> Result<Steering, StatsError> {
        // The score does not depend on the threshold, nor on how many values are judged.
        let score = self
            .judge(0.0, Probability::new(LEVEL.alpha())?, 1)?
            .score();
        let (mut simulated, mut measured) = (self.simulated.values, self.measured);
        if let Some(table) = self.shifts {
            let of_shift = |j: usize| match &table.exact {
                Some(exact) => exact.get(j).copied(),
                None => mean(&table.rows.iter().map(|row| row[j]).collect::<Vec<f64>>()),
            };
            let of_model: Option<Vec<f64>> = (0..table.plant.len()).map(of_shift).collect();
            let all = of_model.as_deref().and_then(mean);
            let plant: Vec<f64> = match (of_model, all) {
                (Some(of_model), Some(all)) => {
                    let plant = table.plant.iter().zip(of_model);
                    plant.map(|(y, x)| y - x + all).collect()
                }
                _ => table.plant,
            };
            measured = in_places(&table.in_j, plant);
        }
        if self.simulated.exact {
            // One run is every run.
            simulated = vec![simulated.first().copied().flatten(); 2];
        }
        Ok(Steering {
            check: self.check,
            row: self.row,
            unit: self.simulated.unit,
            simulated,
            measured,
            score,
        })
    }

    /// The simulated side for the rule: exact, or the values.
    fn side<'s>(&self, simulated: &'s [f64]) -> Side<'s> {
        match (self.simulated.exact, simulated.first()) {
            (true, Some(&exact)) => Side::Exact(exact),
            (true, None) | (false, _) => Side::Values(simulated),
        }
    }

    /// What the value can be judged on: over shifts by ADR-0042's rule, otherwise by
    /// ADR-0036 §7's.
    fn basis(&self) -> Basis {
        if let Some(table) = &self.shifts {
            basis_over_shifts(table.side(), &table.plant)
        } else {
            let (sim, meas) = self.defined();
            basis(self.side(&sim), Side::Values(&meas))
        }
    }

    fn judge(&self, threshold: f64, alpha: Probability, k: u32) -> Result<Judgement, StatsError> {
        if let Some(table) = &self.shifts {
            judge_over_shifts(table.side(), &table.plant, threshold, alpha, k)
        } else {
            let (sim, meas) = self.defined();
            judge(self.side(&sim), Side::Values(&meas), threshold, alpha, k)
        }
    }
}

/// The measured data as the verdicts read them.
struct Data<'a> {
    measured: &'a [Measured],
    /// As [`Evidence::original`].
    original: Option<&'a [Measured]>,
    readings: Option<u64>,
    /// Whether some of the time compared has no readings: data over it could help.
    incomplete: bool,
    /// As [`Rows::misplaced`].
    misplaced: &'a [Option<&'static str>],
}

/// What the next step of a value is made from.
struct Steps {
    seeds: SeedsRun,
    wanted: CoverageWanted,
}

/// How one value is judged (ADR-0052 §2).
enum Rule {
    /// By its interval, or as not judged.
    Judge,
    /// Without an interval: this verdict, for this reason.
    Without(&'static str, &'static str),
}

/// Which rule each value of `values` is judged by. What could not be judged on the
/// whole file stays so, first; then a value rule 1 leaves no period; then, by rule 2, one
/// read from too few readings.
fn rules(checks: &Checks, data: &Data<'_>, values: &[Value_], original: &[Value_]) -> Vec<Rule> {
    values
        .iter()
        .enumerate()
        .map(|(v, value)| {
            if !reads_silence(&checks.list[value.check]) {
                return Rule::Judge;
            }
            match original.get(v).unwrap_or(value).basis() {
                // Without periods left out, `judge` says the same of it.
                Basis::NotJudged(why) => Rule::Without("not_judged", not_judged_word(why)),
                Basis::Interval(_) | Basis::SameEverywhere => {
                    if value.defined().1.is_empty() {
                        Rule::Without(CANNOT_TELL_YET, READINGS_FALL_SHORT)
                    } else if data.readings.is_some_and(|n| n < FEWEST_READINGS) {
                        Rule::Without(CANNOT_TELL_YET, TOO_FEW_READINGS)
                    } else {
                        Rule::Judge
                    }
                }
            }
        })
        .collect()
}

/// The word of a reason not to judge.
const fn not_judged_word(why: NotJudged) -> &'static str {
    match why {
        NotJudged::NoSpread => "no_spread",
        NotJudged::NoSimulatedValue => "undefined_in_run",
        NotJudged::NoMeasuredValue => "no_measured_value",
    }
}

fn judge_all(
    checks: &Checks,
    without_rows: &[WithoutRows],
    data: &Data<'_>,
    result: &ResultDocument,
    frame: &Frame,
    steps: &Steps,
) -> Result<Judged, Failure> {
    let values = values_of(checks, data.measured, result, frame);
    let original = data
        .original
        .map(|original| values_of(checks, original, result, frame))
        .unwrap_or_default();
    let rules = rules(checks, data, &values, &original);
    let level = Level::of(checks, without_rows, &values, &rules, &result.metrics)?;
    let mut entries = Vec::with_capacity(values.len());
    let mut places = Vec::with_capacity(values.len());
    let mut spreads = Vec::with_capacity(values.len());
    // Each assumption once, with the values it covers, in order of first use.
    let mut assumed: Vec<(String, Vec<String>)> = Vec::new();
    for (value, rule) in values.into_iter().zip(rules) {
        let of_check = value.check;
        let check = &checks.list[value.check];
        places.push(check.index);
        let threshold = match check.threshold {
            Threshold::Absolute(t) => Some(t),
            Threshold::Relative(r) => mean(&value.defined().1).map(|y| r * y.abs()),
        };
        let found = level.found(check, &value, &rule, threshold)?;
        let judgement = found.judgement();
        spreads.push(judgement.and_then(Judgement::spread));
        let assumption = value.shifts.as_ref().and_then(|table| {
            let method = judgement?.interval()?.method();
            shift_assumption(method, table.plant.len())
        });
        if let Some(text) = assumption {
            let name = format!("{}{}", check.metric, row_text(&value.row));
            match assumed.iter_mut().find(|(t, _)| *t == text) {
                Some((_, names)) => names.push(name),
                None => assumed.push((text, vec![name])),
            }
        }
        let over = match frame.kind {
            FrameKind::Every { .. } => over_of(result, &check.metric),
            FrameKind::Shifts(_) => None,
        };
        let mut entry = entry(
            check,
            &data.measured[value.check],
            value,
            &found,
            threshold,
            over,
        );
        entry.next_step =
            compare_advice::next_step(&entry, steps.seeds, &steps.wanted, data.incomplete);
        if entry.reason.as_deref() == Some(TOO_FEW_RUNS) {
            entry.next_step = Some(compare_advice::too_few_runs(
                &entry,
                steps.seeds,
                level.of_orders,
            ));
        }
        // Too few readings are some all the same: a state set before the run counts in it.
        if entry.reason.as_deref() != Some(TOO_FEW_READINGS)
            && let Some(need) = data.misplaced.get(of_check).copied().flatten()
        {
            entry.next_step = entry
                .next_step
                .map(|step| compare_advice::misplaced(step, need));
        }
        entries.push(entry);
    }
    Ok(Judged {
        entries,
        places,
        spreads,
        assumes: assumed
            .into_iter()
            .map(|(text, names)| format!("{}: {text}", names.join(", ")))
            .collect(),
        k: level.judged,
    })
}

/// Whether at least half of a model's runs finish an order, of whose times `values` has
/// one for each run. The mean of fewer says when it is finished in the few runs that are
/// early enough, not when the model finishes it.
fn mostly_finished(values: &[Option<f64>]) -> bool {
    let finished = values.iter().flatten().count();
    finished > 0 && finished * 2 >= values.len()
}

/// The level of a comparison, shared among the values it judges (ADR-0036 §7).
struct Level {
    /// How many values are judged; the orders together are one.
    judged: u32,
    /// The level at which the orders are judged, or would be with enough runs.
    of_orders: ConfidenceLevel,
    /// The factor of the orders, if enough runs say how far a list strays.
    joint: Option<JointFactor>,
}

impl Level {
    /// Shares the level among `values`. The factor of the orders is read from every order
    /// that the checks file asks for and most runs finish, also where the plant has no
    /// time of it: which ones the plant finished is part of how its list strays, and each
    /// run is scored on those that it finished.
    fn of(
        checks: &Checks,
        without_rows: &[WithoutRows],
        values: &[Value_],
        rules: &[Rule],
        metrics: &[Metric],
    ) -> Result<Self, Failure> {
        let (orders, others): (Vec<&Value_>, Vec<&Value_>) = values
            .iter()
            .zip(rules)
            .filter(|(value, rule)| {
                matches!(rule, Rule::Judge) && matches!(value.basis(), Basis::Interval(_))
            })
            .map(|(value, _)| value)
            .partition(|value| checks.list[value.check].order().is_some());
        let others = u32::try_from(others.len()).unwrap_or(u32::MAX - 1);
        let of_orders = LEVEL
            .bonferroni(others.saturating_add(1))
            .map_err(|e| internal(&e))?;
        let mut joint = None;
        if orders
            .iter()
            .any(|value| mostly_finished(&value.simulated.values))
        {
            let unnamed = without_rows.iter().flat_map(|without| &without.orders);
            let unnamed: Vec<Simulated> = unnamed
                .map(|check| simulated(metrics, check, None))
                .collect();
            let list: Vec<&[Option<f64>]> = values
                .iter()
                .filter(|value| checks.list[value.check].order().is_some())
                .map(|value| &value.simulated)
                .chain(&unnamed)
                .map(|simulated| simulated.values.as_slice())
                .filter(|times| mostly_finished(times))
                .collect();
            joint = JointFactor::of(&list, of_orders).map_err(|e| internal(&e))?;
        }
        Ok(Self {
            // Orders that are not judged take no share of the level.
            judged: others + u32::from(joint.is_some()),
            of_orders,
            joint,
        })
    }

    /// What `rule` finds of `value`, one of those counted.
    fn found(
        &self,
        check: &Check,
        value: &Value_,
        rule: &Rule,
        threshold: Option<f64>,
    ) -> Result<Found, Failure> {
        let threshold = threshold.unwrap_or(0.0);
        let judgement = match *rule {
            Rule::Judge
                if check.order().is_some()
                    && value.measured.iter().any(Option::is_some)
                    && !mostly_finished(&value.simulated.values) =>
            {
                return Ok(Found::Without(
                    "not_judged",
                    not_judged_word(NotJudged::NoSimulatedValue),
                ));
            }
            Rule::Judge
                if check.order().is_some() && matches!(value.basis(), Basis::Interval(_)) =>
            {
                let (runs, plant) = value.defined();
                let (Some(joint), Some(&plant)) = (self.joint, plant.first()) else {
                    return Ok(Found::Without("not_judged", TOO_FEW_RUNS));
                };
                joint.judge(&runs, plant, threshold)
            }
            Rule::Judge => {
                let alpha = Probability::new(LEVEL.alpha()).map_err(|e| internal(&e))?;
                value.judge(threshold, alpha, self.judged)
            }
            Rule::Without(verdict, reason) => return Ok(Found::Without(verdict, reason)),
        };
        judgement.map(Found::Judged).map_err(|e| internal(&e))
    }
}

/// What was found of one value.
enum Found {
    /// Its judgement.
    Judged(Judgement),
    /// No judgement was made: this verdict, for this reason.
    Without(&'static str, &'static str),
}

impl Found {
    const fn judgement(&self) -> Option<&Judgement> {
        match self {
            Self::Judged(judgement) => Some(judgement),
            Self::Without(..) => None,
        }
    }
}

/// The document's entry of one value.
fn entry(
    check: &Check,
    measured: &Measured,
    value: Value_,
    found: &Found,
    threshold: Option<f64>,
    over: Option<Over>,
) -> CheckEntry {
    let (sim, meas) = value.defined();
    let simulated_value = if value.simulated.exact {
        sim.first().copied()
    } else {
        mean(&sim)
    };
    let (verdict, reason) = match found {
        Found::Without(verdict, reason) => (*verdict, Some(*reason)),
        Found::Judged(judgement) => {
            let verdict = judgement.verdict();
            let reason = match verdict {
                Verdict::Agrees {
                    shown_within_threshold: true,
                }
                | Verdict::Differs => None,
                Verdict::Agrees {
                    shown_within_threshold: false,
                } => Some(NOT_SHOWN_WITHIN),
                Verdict::NotJudged(why) => Some(not_judged_word(why)),
            };
            (verdict.as_str(), reason)
        }
    };
    let judgement = found.judgement();
    let interval = judgement.and_then(Judgement::interval);
    // The judgement's gap where there is one: the same difference of the two means.
    let difference = judgement.filter(|_| interval.is_some()).map_or_else(
        || Some(simulated_value? - mean(&meas)?),
        |judgement| Some(judgement.gap()),
    );
    let gap = difference.map(|difference| Gap {
        value: difference,
        lower: interval.map(|i| difference - i.half_width()),
        upper: interval.map(|i| difference + i.half_width()),
        half_width: interval.map(|i| i.half_width()),
        level: interval.map(|i| i.level().level()),
        degrees_of_freedom: interval
            .filter(|i| i.method() != Method::PredictionJoint)
            .map(|i| i.degrees_of_freedom()),
        method: interval.map(|i| i.method().as_str().to_owned()),
        spread_ratio: judgement.and_then(Judgement::spread_ratio),
    });
    let gap_beyond_threshold = difference
        .zip(threshold)
        .map(|(difference, threshold)| difference.abs() > threshold);
    let simulated_accuracy = value.simulated.accuracy.clone().unwrap_or_else(|| {
        side_accuracy(
            &value.simulated.values,
            value.simulated.exact,
            SINGLE_REPLICATION,
        )
    });
    let one = one_value(check, &value);
    let measured_accuracy = side_accuracy(&value.measured, false, one);
    let (relative, absolute) = match check.threshold {
        Threshold::Relative(r) => (Some(r), None),
        Threshold::Absolute(t) => (None, Some(t)),
    };
    CheckEntry {
        metric: check.metric.clone(),
        data: data_entry(check),
        row: value.row,
        unit: value.simulated.unit,
        simulated: SideEntry {
            value: simulated_value,
            values: value.simulated.values,
            accuracy: simulated_accuracy,
            undefined: None,
            ignored: None,
        },
        measured: SideEntry {
            value: mean(&meas),
            values: value.measured,
            accuracy: measured_accuracy,
            undefined: Some(measured.undefined.clone()),
            ignored: measured.ignored.clone(),
        },
        gap,
        threshold: ThresholdEntry {
            relative,
            absolute,
            value: threshold,
        },
        over,
        verdict: verdict.to_owned(),
        reason: reason.map(str::to_owned),
        score: judgement.and_then(Judgement::score),
        gap_beyond_threshold,
        differs_beyond: judgement
            .filter(|_| reason == Some(NOT_SHOWN_WITHIN))
            .and_then(Judgement::differs_beyond),
        next_step: None,
        per_shift: value.per_shift,
    }
}

/// Why one measured value has no interval of its own: the word and the sentence.
fn one_value(check: &Check, value: &Value_) -> (NoIntervalReason, &'static str) {
    if value.per_shift.is_some() {
        (
            NoIntervalReason::SingleRealization,
            "the compared shifts of the data are one realization of a run, so one value; it is judged against the spread of the replications' means and, over two or more shifts, the plant's own spread beyond the model's",
        )
    } else if check.order().is_some() {
        (
            NoIntervalReason::SingleRealization,
            "an order is finished once, which has no interval; it is judged against how much the model's runs vary",
        )
    } else {
        (
            NoIntervalReason::SinglePeriod,
            "one period has no interval; compare more periods",
        )
    }
}

pub(crate) fn internal(error: &taktsim_stats::StatsError) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.compare", error.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use taktsim_stats::Method;

    use super::{
        NoIntervalReason, PeriodUndefined, fixed, in_places, secs, shift_assumption, short,
        side_accuracy,
    };
    use crate::result::AccuracyKind;

    /// The values of two checks are compared shift by shift, so a shift that has none keeps its
    /// place and the later ones do not move up.
    #[test]
    fn a_shift_without_a_value_keeps_its_place() {
        assert_eq!(
            in_places(&[true, false, true, false], vec![5.0, 7.0]),
            [Some(5.0), None, Some(7.0), None]
        );
    }

    /// The rates of ADR-0043's table and ADR-0042 §4 at the edges of each band of shifts:
    /// correlated 0.5, correlated 0.8, offsetting −0.5 and −0.8; then a constant model's.
    #[test]
    fn the_stated_rates_are_those_measured() {
        let few = ["26 %", "54 %", "11 %", "18 %"];
        let many = ["11 %", "25 %", "7 %", "10 %"];
        for (m, [half, strong, offset, more], [constant, constant_strong]) in [
            (2, ["29 %", "37 %", "20 %", "28 %"], ["9 %", "15 %"]),
            (3, ["21 %", "35 %", "13 %", "15 %"], ["26 %", "54 %"]),
            (4, few, ["26 %", "54 %"]),
            (16, few, ["26 %", "54 %"]),
            (17, many, ["10 %", "25 %"]),
            (60, many, ["10 %", "25 %"]),
        ] {
            let both = shift_assumption(Method::PredictionBothSpreads, m).unwrap();
            for part in [
                format!(
                    "with {m} shifts, measured up to {half} with neighbouring shifts correlated 0.5 and {strong} at 0.8;"
                ),
                format!("up to {offset} "),
                format!("lag-1 correlation −0.5; {more} at −0.8)"),
            ] {
                assert!(both.contains(&part), "{m}: {part} in {both}");
            }
            let alone = shift_assumption(Method::MeasuredOnly, m).unwrap();
            let part = format!(
                "measured up to {constant} if neighbouring shifts are correlated 0.5 and {constant_strong} at 0.8"
            );
            assert!(alone.contains(&part), "{m}: {part} in {alone}");
        }
    }

    /// Values whose spread no number can hold have no interval; that is said.
    #[test]
    fn a_failed_interval_is_said() {
        let values = [Some(f64::MAX), Some(-f64::MAX), Some(1.0)];
        let accuracy = side_accuracy(
            &values,
            false,
            (NoIntervalReason::SinglePeriod, "one value"),
        );
        let [one] = accuracy.as_slice() else {
            unreachable!("{accuracy:?}")
        };
        assert!(
            matches!(&one.kind, AccuracyKind::None { reason, detail }
                if *reason == NoIntervalReason::NoInterval && detail.starts_with("an interval could not be computed: ")),
            "{one:?}"
        );
    }

    proptest! {
        /// Principle 4: a number without an accuracy statement is not a result.
        #[test]
        fn a_side_always_says_something_of_its_error(
            values in proptest::collection::vec(proptest::option::of(any::<f64>()), 0..6),
            exact in any::<bool>(),
        ) {
            prop_assert!(!side_accuracy(&values, exact, (NoIntervalReason::SinglePeriod, "one value")).is_empty());
        }
    }

    #[test]
    fn an_undefined_period_keeps_its_word() {
        let words = [
            (PeriodUndefined::NoRows, "no_rows"),
            (PeriodUndefined::EmptyWindow, "empty_window"),
            (PeriodUndefined::NoEvents, "no_events"),
            (PeriodUndefined::Gap, "gap"),
            (PeriodUndefined::NoReadingAtBound, "no_reading_at_bound"),
            (PeriodUndefined::CounterDecreased, "counter_decreased"),
            (PeriodUndefined::NoReportedValue, "no_reported_value"),
            (PeriodUndefined::UnknownAtStart, "unknown_at_start"),
            (PeriodUndefined::AllIgnored, "all_ignored"),
            (PeriodUndefined::ReadingsFallShort, "readings_fall_short"),
        ];
        for (reason, word) in words {
            assert_eq!(reason.as_str(), word);
        }
    }

    #[test]
    fn nanoseconds_read_as_seconds() {
        assert_eq!(secs(1_500_000_000).to_bits(), 1.5_f64.to_bits());
        assert_eq!(secs(0).to_bits(), 0.0_f64.to_bits());
        assert_eq!(secs(28_800_000_000_000).to_bits(), 28_800.0_f64.to_bits());
    }

    #[test]
    fn a_rounding_error_prints_as_zero() {
        assert_eq!(fixed(-1e-17), "0.000000");
        assert_eq!(fixed(-0.000_000_4), "0.000000");
        assert_eq!(fixed(-0.000_000_6), "-0.000001");
        assert_eq!(fixed(0.678_92), "0.678920");
        assert_eq!(short(-1e-17), "0");
        assert_eq!(short(47.952_07), "47.95207");
        assert_eq!(short(5.0), "5");
    }
}
