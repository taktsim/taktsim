//! One model at several settings of one value: the sweep (ADR-0070). Each setting is an
//! ordinary run or experiment of the model with that value, kept in the store under the
//! same id; then every two of them are compared as a what-if compares two (ADR-0038), at a
//! level corrected for all these differences at once.

use std::collections::BTreeMap;

use taktsim_components::{Domain, Registry};
use taktsim_model::{ModelHash, Override, parse_overrides};

use crate::comparison::LEVEL;
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::experiment::Ended;
use crate::id::StoredId;
use crate::metrics::{kpi_specs, possible_unit};
use crate::result::ResultDocument;
use crate::store::Store;
use crate::sweep_document::{
    SweepDifference, SweepDocument, SweepErrorRate, SweepExtreme, SweepFailure, SweepRow,
    SweepSetting, SweepValue,
};
use crate::text::words;
use crate::vocabulary::MetricUnit;
use crate::what_if::{
    Compared, MetricSelector, OneWindow, Pairs, READ_BASE, Row, Run, copy, differences, label_fix,
    not_numeric, one_window_for_all, pair, rows_of, unknown_metric, verdicts, with_an_interval,
};
use crate::what_if_document::{LabelMap, ValueEntry};
use crate::{ModelSource, RunRequest, run_with_early_warnings};

/// The most settings of a sweep: every two are compared.
pub const MAX_SETTINGS: usize = 20;

const GRAMMAR: &str = "<PATH>=<VALUE>,<VALUE>,…, or <PATH>=<FIRST>..<LAST> for whole numbers";
/// Every model has a horizon.
const EXAMPLE: &str = "experiment.horizon=8h,16h";

/// One value of a model and what it is to be, one after the other: `--vary` (ADR-0070 §2).
///
/// ```
/// use taktsim_run::Vary;
///
/// let pallets = Vary::parse("components.pallets.count=2..5")?;
/// assert_eq!(pallets.path(), "components.pallets.count");
/// assert_eq!(pallets.values(), ["2", "3", "4", "5"]);
///
/// // A comma inside a value does not end it.
/// let times = Vary::parse("components.cut.cycle_time=40s, {dist: uniform, min: 30s, max: 50s}")?;
/// assert_eq!(times.values(), ["40s", "{dist: uniform, min: 30s, max: 50s}"]);
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vary {
    path: String,
    values: Vec<String>,
}

impl Vary {
    /// Parses `<PATH>=<VALUE>,<VALUE>,…` or `<PATH>=<FIRST>..<LAST>`. Whether the path and
    /// the values stand in a model is seen when it is loaded with each.
    ///
    /// # Errors
    ///
    /// `sweep.syntax` without a `=`, with an empty value, a bracket or quote that is not
    /// closed, or a range that does not rise, stands beside other values or is not of whole
    /// numbers;
    /// `sweep.settings` for fewer than two values or more than [`MAX_SETTINGS`].
    ///
    /// ```
    /// use taktsim_run::Vary;
    ///
    /// let failure = Vary::parse("components.pallets.count=3").unwrap_err();
    /// assert_eq!(failure.diagnostics[0].type_name, "sweep.settings");
    /// assert!(Vary::parse("components.pallets.count=1..500").is_err());
    /// assert!(Vary::parse("components.pallets.count=2,,3").is_err());
    /// // A range has no step, so it has none for a time either.
    /// let failure = Vary::parse("components.cut.cycle_time=40s..60s").unwrap_err();
    /// assert_eq!(failure.diagnostics[0].type_name, "sweep.syntax");
    /// ```
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let syntax = |reason: &str| {
            Failure::one(
                FailureClass::Invalid,
                Diagnostic::error("sweep.syntax", format!("`{text}`: {reason}"))
                    .at("--vary")
                    .found(text)
                    .allowed(GRAMMAR)
                    .example(EXAMPLE),
            )
        };
        let Some((path, given)) = split_at_top(text, '=') else {
            return Err(syntax("no `=` after the path"));
        };
        let (path, given) = (path.trim(), given.trim());
        if path.is_empty() {
            return Err(syntax("the path is empty"));
        }
        let count = |found: String| {
            Failure::one(
                FailureClass::Invalid,
                Diagnostic::error(
                    "sweep.settings",
                    format!(
                        "a sweep compares 2 to {MAX_SETTINGS} settings of one value, not {found}"
                    ),
                )
                .at("--vary")
                .found(found)
                .allowed(format!("2 to {MAX_SETTINGS} settings"))
                .example(EXAMPLE),
            )
        };
        let values = if let Some((first, last)) = whole_range(given) {
            if last < first {
                return Err(syntax("a range goes from the lower to the higher number"));
            }
            let many = (last - first).saturating_add(1);
            if usize::try_from(many).map_or(true, |many| many > MAX_SETTINGS) {
                return Err(count(many.to_string()));
            }
            (first..=last).map(|value| value.to_string()).collect()
        } else {
            let mut values = Vec::new();
            let mut rest = given;
            while let Some((value, after)) = split_at_top(rest, ',') {
                values.push(value.trim().to_owned());
                rest = after;
            }
            values.push(rest.trim().to_owned());
            if values.iter().any(String::is_empty) {
                return Err(syntax("an empty value"));
            }
            if values.iter().any(|value| !at_top(value).1) {
                return Err(syntax("a bracket or a quote is not closed"));
            }
            if values.iter().any(|value| is_like_a_range(value)) {
                return Err(syntax(
                    "a range is of whole numbers from 0 and stands alone, such as 2..6; write \
                     any other values one by one, such as 40s,50s,60s",
                ));
            }
            values
        };
        if !(2..=MAX_SETTINGS).contains(&values.len()) {
            return Err(count(values.len().to_string()));
        }
        Ok(Self {
            path: path.to_owned(),
            values,
        })
    }

    /// The path, in `--set`'s form.
    ///
    /// ```
    /// let vary = taktsim_run::Vary::parse("experiment.horizon=8h,16h")?;
    /// assert_eq!(vary.path(), "experiment.horizon");
    /// # Ok::<(), taktsim_run::Failure>(())
    /// ```
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The values, in the order given.
    ///
    /// ```
    /// let vary = taktsim_run::Vary::parse("experiment.horizon=8h,16h")?;
    /// assert_eq!(vary.values(), ["8h", "16h"]);
    /// # Ok::<(), taktsim_run::Failure>(())
    /// ```
    #[must_use]
    pub fn values(&self) -> &[String] {
        &self.values
    }
}

/// The characters of `text` in no brackets and no quotes, where they stand, and whether
/// every bracket and quote is closed.
fn at_top(text: &str) -> (Vec<(usize, char)>, bool) {
    let mut depth = 0_u32;
    let mut quote = None;
    let mut top = Vec::new();
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '[' | '{' | '(') => depth += 1,
            (None, ']' | '}' | ')') => depth = depth.saturating_sub(1),
            (None, c) if depth == 0 => top.push((i, c)),
            (Some(_) | None, _) => {}
        }
    }
    (top, quote.is_none() && depth == 0)
}

/// `text` before and after the first `at` that is in no brackets and no quotes.
fn split_at_top(text: &str, at: char) -> Option<(&str, &str)> {
    let (top, _) = at_top(text);
    let (i, c) = top.into_iter().find(|(_, c)| *c == at)?;
    Some((&text[..i], &text[i + c.len_utf8()..]))
}

/// `40s..60s` or `2..`, but not `../orders.csv`, which is a file.
fn is_like_a_range(value: &str) -> bool {
    let (top, _) = at_top(value);
    let is_file = value.contains(['/', '\\']);
    !is_file
        && top
            .windows(2)
            .any(|two| matches!(two, [(i, '.'), (j, '.')] if i + 1 == *j))
}

/// The ends of `2..6`.
fn whole_range(text: &str) -> Option<(u64, u64)> {
    let (first, last) = text.split_once("..")?;
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?))
}

/// What [`sweep`] runs and compares.
///
/// ```
/// use taktsim_run::{RunRequest, SweepRequest, Vary};
///
/// let vary = Vary::parse("components.pallets.count=2..6")?;
/// let request = SweepRequest { vary: &vary, sets: &[], metrics: &[], run: RunRequest::new() };
/// assert_eq!(request.vary.values().len(), 5);
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct SweepRequest<'a> {
    /// The value and its settings.
    pub vary: &'a Vary,
    /// Further changes that every setting shares, as `--set` gives them.
    pub sets: &'a [String],
    /// The values to compare; empty for the parts per hour and the mean lead time of each
    /// Sink.
    pub metrics: &'a [MetricSelector],
    /// How each setting is run, as `run` would run it alone; a budget holds for each. Its
    /// `overrides` are not read: they are `sets`.
    pub run: RunRequest<'a>,
}

/// What [`sweep`] returns.
///
/// ```
/// use taktsim_run::SweepResponse;
///
/// fn differences(response: &SweepResponse) -> u32 { response.result.error_rate.judged }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SweepResponse {
    /// The document.
    pub result: SweepDocument,
    /// The document as printed.
    pub text: String,
    /// What the runs warn of, each once.
    pub warnings: Vec<Diagnostic>,
    /// How it ended: `Complete` also when some settings failed, since that is an answer.
    pub ended: Ended,
}

/// Runs the model at `source` once per setting, in the order given, and compares every two
/// settings. `say` is called while it goes on with what helps only then: a
/// `sweep.setting` line per setting that is done, and a run's early warning
/// ([`run_with_early_warnings`]).
///
/// The model is loaded with every setting before anything runs, so a value that is not
/// allowed is refused at once. A setting whose run fails, such as a line that stands still
/// for good with too few pallets, is reported and the others go on.
///
/// # Errors
///
/// Those of [`run`](crate::run) for a model that does not load or cannot be run as asked;
/// `sweep.same_model` for two settings that make the same model; `what_if.*` for a
/// selector that names no row; and the first setting's error if every setting fails.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, RunRequest, Store, SweepRequest, Vary, sweep};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-sweep-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let vary = Vary::parse("components.cut.cycle_time=1min,2min")?;
/// let request = SweepRequest { vary: &vary, sets: &[], metrics: &[], run: RunRequest::new() };
/// let response = sweep(&registry, ModelSource::Text(model, Format::Yaml), &request, &store, &|_| {})?;
/// let mut rows = response.result.rows.iter();
/// let rate = rows.find(|row| row.metric == "throughput(sink)").ok_or("no such row")?;
/// // The model draws nothing, so the difference is exact.
/// assert_eq!(rate.differences[0].verdict, "lower");
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn sweep<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    request: &SweepRequest<'_>,
    store: &Store,
    say: &dyn Fn(&Diagnostic),
) -> Result<SweepResponse, Failure> {
    let Loaded { settings, units } = load_all(registry, source, request)?;
    let mut done = Done {
        settings: Vec::new(),
        results: Vec::new(),
        ids: Vec::new(),
        warnings: Vec::new(),
        failure: None,
        ended: Ended::Complete,
    };
    for (value, overrides) in request.vary.values().iter().zip(&settings) {
        let run = RunRequest {
            overrides,
            ..request.run
        };
        let ran = run_with_early_warnings(registry, source, &run, store, say);
        let first = done.ids.iter().all(Option::is_none);
        let cancelled = done.add(value, ran)?;
        say(&done.progress(request.vary));
        let finished = done.ids.last().is_some_and(Option::is_some);
        if let Some(result) = done.results.last().and_then(Option::as_ref)
            && first
            && finished
        {
            // A name that is wrong is said after one setting, not after all of them.
            check_metrics(result, request.metrics, &units)?;
        }
        if cancelled {
            break;
        }
    }
    if let Some(failure) = done.failure.take().filter(|_| done.all_failed()) {
        return Err(failure);
    }
    if done.ids.iter().all(Option::is_none) {
        // None finished: what the first has shows whether a name is wrong.
        let mut results = done.results.iter().flatten();
        if let Some(result) = results.find(|result| !result.metrics.is_empty()) {
            check_metrics(result, request.metrics, &units)?;
        }
    }
    let (mut rows, error_rate) = compare_all(registry, store, &done, request.metrics)?;
    let (empty, warnings) = without_a_value(&rows, &done.results, request.metrics, &units);
    rows.extend(empty);
    done.warnings.extend(warnings);
    let started = done.settings.len();
    let result = SweepDocument {
        path: request.vary.path().to_owned(),
        complete: started == request.vary.values().len()
            && done
                .settings
                .iter()
                .all(|s| s.complete || s.failed.is_some()),
        settings: done.settings,
        rows,
        error_rate,
        taktsim_version: D::PACKAGE_VERSION.to_owned(),
    };
    done.warnings.extend(not_judged(&result));
    Ok(SweepResponse {
        text: result.to_text(),
        result,
        warnings: done.warnings,
        ended: done.ended,
    })
}

/// Settings that finished with one run each: how much a value varies is not known, so
/// nothing is judged.
fn not_judged(result: &SweepDocument) -> Option<Diagnostic> {
    let mut all = result
        .rows
        .iter()
        .flat_map(|row| &row.differences)
        .peekable();
    all.peek()?;
    if all.any(|difference| difference.verdict != "not_judged") {
        return None;
    }
    let line = if result.needs_more_runs() {
        Diagnostic::warning(
            "sweep.not_judged",
            "no difference is judged: with one run for each setting, how much a value varies \
             from run to run is unknown; run each with several seeds",
        )
        .at("--seed")
        .allowed("at least 2 seeds, better 20")
        .example("--seed 1..20")
    } else {
        Diagnostic::warning(
            "sweep.not_judged",
            "no difference is judged: each says why in its accuracy",
        )
    };
    Some(line)
}

/// What loading the model with every setting gives.
struct Loaded {
    /// The changes of each setting.
    settings: Vec<Vec<Override>>,
    /// Per `--metric` its unit, if a run with some setting can have such a row
    /// ([`possible_unit`]).
    units: Vec<Option<MetricUnit>>,
}

/// The changes of each setting. The model is loaded with each, so that nothing runs when
/// one is refused.
fn load_all<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    request: &SweepRequest<'_>,
) -> Result<Loaded, Failure> {
    let mut all = Vec::new();
    let mut units = vec![None; request.metrics.len()];
    let mut errors: Vec<Diagnostic> = Vec::new();
    let mut class = FailureClass::Invalid;
    let mut known: BTreeMap<ModelHash, &str> = BTreeMap::new();
    let mut refuse = |failure: Failure| {
        class = failure.class;
        for line in failure.diagnostics {
            // Said once, whichever setting: a path that is wrong is wrong in all.
            let same = |e: &Diagnostic| e.type_name == line.type_name && e.message == line.message;
            if !errors.iter().any(same) {
                errors.push(line);
            }
        }
    };
    for (at, value) in request.vary.values().iter().enumerate() {
        let mut texts = request.sets.to_vec();
        texts.push(format!("{}={value}", request.vary.path()));
        let loaded = parse_overrides(&texts)
            .and_then(|overrides| Ok((source.load(registry, &overrides)?, overrides)))
            .map_err(|errors| at_vary(Failure::from_load(&errors), request, at));
        match loaded {
            Ok((model, overrides)) => {
                if let Some(earlier) = known.insert(model.hash(), value) {
                    refuse(same_model(request.vary, earlier, value));
                }
                let document = model.document();
                let specs = kpi_specs(registry, document);
                for (unit, asked) in units.iter_mut().zip(request.metrics) {
                    *unit = unit
                        .take()
                        .or_else(|| possible_unit(document, &specs, asked.name(), asked.labels()));
                }
                all.push(overrides);
            }
            Err(failure) => refuse(failure),
        }
    }
    if errors.is_empty() {
        Ok(Loaded {
            settings: all,
            units,
        })
    } else {
        Err(Failure::new(class, errors))
    }
}

/// The change that the sweep adds stands after the `--set`s: an error about its path is at
/// `--vary`, one in the setting's value, which is read like a file, in `--vary[<setting>]`.
fn at_vary(mut failure: Failure, request: &SweepRequest<'_>, setting: usize) -> Failure {
    let own = format!("--set[{}]", request.sets.len());
    let values = request.vary.values();
    let value = values.get(setting).map_or("", String::as_str);
    for line in &mut failure.diagnostics {
        line.message = line.message.replace(&own, "--vary");
        if line.file.as_ref() == Some(&own) {
            line.file = Some(format!("--vary[{setting}]"));
        }
        if line.path.as_ref() == Some(&own) {
            line.path = Some("--vary".to_owned());
            // The right path, with all the settings.
            let path = |example: &String| {
                let path = example.strip_suffix(value)?.strip_suffix('=')?;
                Some(format!("{path}={}", values.join(",")))
            };
            line.example = line
                .example
                .as_ref()
                .map(|e| path(e).unwrap_or_else(|| e.clone()));
        }
    }
    failure
}

fn same_model(vary: &Vary, one: &str, other: &str) -> Failure {
    let mut names = vec![one, other];
    names.dedup();
    Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "sweep.same_model",
            format!(
                "{} at {} is one model twice: there is nothing to compare",
                vary.path(),
                names.join(" and ")
            ),
        )
        .at("--vary")
        .found(names.join(", "))
        .allowed("settings that differ, each once"),
    )
}

/// The settings that were run so far.
struct Done {
    settings: Vec<SweepSetting>,
    /// The results of those that did not fail, by setting.
    results: Vec<Option<ResultDocument>>,
    /// Of those that finished, where the store has them.
    ids: Vec<Option<StoredId>>,
    warnings: Vec<Diagnostic>,
    /// The first failure.
    failure: Option<Failure>,
    ended: Ended,
}

impl Done {
    /// Takes what running one setting gave. Whether the sweep ends with it.
    fn add(
        &mut self,
        value: &str,
        ran: Result<crate::RunResponse, Failure>,
    ) -> Result<bool, Failure> {
        let response = match ran {
            Ok(response) => response,
            Err(failure) => {
                // Anything else, such as a full disk, would befall the next one too.
                if failure.class != FailureClass::RunFailed {
                    return Err(failure);
                }
                self.settings.push(SweepSetting {
                    value: value.to_owned(),
                    id: None,
                    complete: false,
                    stop_reason: None,
                    replications: 0,
                    failed: failure.diagnostics.first().map(|line| SweepFailure {
                        error: line.type_name.clone(),
                        message: line.message.clone(),
                    }),
                });
                self.results.push(None);
                self.ids.push(None);
                self.failure.get_or_insert(failure);
                return Ok(false);
            }
        };
        for warning in response.warnings {
            if !self.warnings.contains(&warning) {
                self.warnings.push(warning);
            }
        }
        let result = response.result;
        let id = result.complete.then(|| stored_id(&result)).flatten();
        self.settings.push(SweepSetting {
            value: value.to_owned(),
            id: id.as_ref().map(ToString::to_string),
            complete: result.complete,
            stop_reason: Some(result.stop_reason.clone()),
            replications: u32::try_from(result.runs.len()).unwrap_or(u32::MAX),
            failed: None,
        });
        self.results.push(Some(result));
        self.ids.push(id);
        match response.ended {
            Ended::Complete => Ok(false),
            // The next setting has a budget of its own.
            ended @ (Ended::BudgetExhausted | Ended::EventLimit) => {
                self.ended = ended;
                Ok(false)
            }
            Ended::Cancelled => {
                self.ended = Ended::Cancelled;
                Ok(true)
            }
        }
    }

    fn all_failed(&self) -> bool {
        self.settings.iter().all(|setting| setting.failed.is_some())
    }

    /// The line of the last setting, for whoever waits.
    fn progress(&self, vary: &Vary) -> Diagnostic {
        let of = vary.values().len();
        let said = self.settings.last().map(|setting| {
            let ran = setting.failed.as_ref().map_or_else(
                || {
                    let runs = usize::try_from(setting.replications).unwrap_or(usize::MAX);
                    words::count(runs, "run", "runs")
                },
                |failed| format!("failed, {}", failed.error),
            );
            format!("{} = {}: {ran}", vary.path(), setting.value)
        });
        Diagnostic::progress(
            "sweep.setting",
            format!(
                "{} ({} of {of})",
                said.unwrap_or_default(),
                self.settings.len()
            ),
        )
    }
}

pub(crate) fn stored_id(result: &ResultDocument) -> Option<StoredId> {
    match (&result.experiment_id, result.runs.as_slice()) {
        (Some(id), _) => Some(StoredId::Experiment(id.clone())),
        (None, [run]) => run.run_id.clone().map(StoredId::Run),
        (None, _) => None,
    }
}

/// Whether the sweep says something of a row: what is asked for, or without a question the
/// parts per hour and the mean lead time of each Sink.
fn is_chosen(row: &Row<'_>, metrics: &[MetricSelector]) -> bool {
    if !metrics.is_empty() {
        return metrics.iter().any(|selector| selector.matches(row));
    }
    let kind = row.metric.name.split('(').next().unwrap_or_default();
    match kind {
        "throughput" => row.labels.is_empty(),
        "lead_time" => {
            row.labels.len() == 1 && row.labels.get("statistic").is_some_and(|s| s == "mean")
        }
        _ => false,
    }
}

/// The rows asked for that no setting has, although one could, such as the lead time where no
/// part was finished: each with its name and no value, and a warning, since a label that is
/// wrong looks the same.
fn without_a_value(
    rows: &[SweepRow],
    results: &[Option<ResultDocument>],
    metrics: &[MetricSelector],
    units: &[Option<MetricUnit>],
) -> (Vec<SweepRow>, Vec<Diagnostic>) {
    let is_there = |asked: &MetricSelector| {
        rows.iter().any(|row| {
            let has = |(label, value): &(String, String)| row.labels.0.get(label) == Some(value);
            row.metric == asked.name() && asked.labels().iter().all(has)
        })
    };
    let of_results: Vec<Row<'_>> = results
        .iter()
        .flatten()
        .flat_map(|result| rows_of(&result.metrics))
        .collect();
    let mut empty = Vec::new();
    let mut warnings = Vec::new();
    for (i, (asked, unit)) in metrics.iter().zip(units).enumerate() {
        let Some(unit) = unit.as_ref().filter(|_| !is_there(asked)) else {
            continue;
        };
        empty.push(SweepRow {
            metric: asked.name().to_owned(),
            labels: LabelMap(asked.labels().iter().cloned().collect()),
            unit: unit.clone(),
            values: Vec::new(),
            differences: Vec::new(),
            highest: None,
            lowest: None,
        });
        warnings.push(no_value(i, asked, &of_results));
    }
    (empty, warnings)
}

/// No setting has the row that the `--metric` at `i` asks for, although one could.
fn no_value(i: usize, asked: &MetricSelector, rows: &[Row<'_>]) -> Diagnostic {
    let or = if asked.labels().is_empty() {
        "this component never has it"
    } else {
        "the label is wrong"
    };
    let line = Diagnostic::warning(
        "sweep.no_value",
        format!(
            "no setting has a value of `{}`: either it did not come about, or {or}",
            asked.text()
        ),
    )
    .at(format!("--metric[{i}]"))
    .found(asked.text());
    if rows.iter().any(|row| row.metric.name == asked.name()) {
        let (allowed, example, _) = label_fix(asked, rows);
        line.allowed(allowed).example(example)
    } else {
        line
    }
}

/// Every `--metric` names rows of numbers: one that `first` has, or that a run can have.
fn check_metrics(
    first: &ResultDocument,
    metrics: &[MetricSelector],
    units: &[Option<MetricUnit>],
) -> Result<(), Failure> {
    let rows = rows_of(&first.metrics);
    let id = stored_id(first).map_or_else(String::new, |id| format!(" {id}"));
    let result = format!("first result{id}");
    let mut errors: Vec<Diagnostic> = metrics
        .iter()
        .enumerate()
        .filter(|(i, _)| units.get(*i).is_none_or(Option::is_none))
        .filter(|(_, selector)| !rows.iter().any(|row| selector.matches(row)))
        .map(|(i, selector)| unknown_metric(&format!("--metric[{i}]"), selector, &rows, &result))
        .collect();
    let chosen = rows.iter().filter(|row| is_chosen(row, metrics));
    errors.extend(chosen.filter(|row| row.values().is_err()).map(not_numeric));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(Failure::new(FailureClass::Invalid, errors))
    }
}

type Key = (String, BTreeMap<String, String>);

fn key_of(row: &Row<'_>) -> Key {
    let (metric, labels) = row.key();
    (metric.to_owned(), labels.clone())
}

/// The values of every setting, and the difference of every two that finished.
fn compare_all<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    done: &Done,
    metrics: &[MetricSelector],
) -> Result<(Vec<SweepRow>, SweepErrorRate), Failure> {
    let mut rows = values_of(&done.results, metrics);
    let finished: Vec<(usize, &StoredId)> = done
        .ids
        .iter()
        .enumerate()
        .filter_map(|(setting, id)| Some((setting, id.as_ref()?)))
        .collect();
    let runs = finished
        .iter()
        .map(|(_, id)| Run::read(registry, store, id, &READ_BASE))
        .collect::<Result<Vec<_>, _>>()?;
    let of_runs: Vec<Vec<Row<'_>>> = runs.iter().map(Run::rows).collect();
    let both: Vec<(usize, usize)> = (0..runs.len())
        .flat_map(|i| (i + 1..runs.len()).map(move |j| (i, j)))
        .collect();
    let windows = one_window_for_all(registry, store, &runs, &both)?;

    // First every difference, then the verdicts: their level depends on how many there are.
    let mut judged = 0_u32;
    let mut pending: Vec<Pending<'_>> = Vec::new();
    for (&(i, j), window) in both.iter().zip(windows) {
        let (pairs, _) = pair(&runs[i], &runs[j]);
        let selected = of_runs[i]
            .iter()
            .filter(|row| is_chosen(row, metrics))
            .filter_map(|row| {
                let other = of_runs[j].iter().find(|other| other.key() == row.key())?;
                Some((copy(row), copy(other)))
            })
            .collect();
        let compared = differences(&runs[i], &runs[j], selected, &pairs, window.as_ref())?;
        judged += with_an_interval(&compared);
        pending.push(Pending {
            at: (i, j),
            pairs,
            window,
            compared,
        });
    }
    let mut assumes = Vec::new();
    for one in pending {
        let (i, j) = one.at;
        let window = one.window.as_ref();
        let said = verdicts(&runs[i], &runs[j], one.compared, &one.pairs, window, judged)?;
        for line in said.assumes {
            if !assumes.contains(&line) {
                assumes.push(line);
            }
        }
        for value in said.values {
            let key = (value.metric.clone(), value.labels.0.clone());
            let row = rows.iter_mut().find(|(known, _)| *known == key);
            if let Some((_, row)) = row {
                row.differences
                    .push(difference(value, finished[i].0, finished[j].0));
            }
        }
    }
    let mut rows: Vec<SweepRow> = rows.into_iter().map(|(_, row)| row).collect();
    for row in &mut rows {
        row.highest = extreme(row, done.settings.len(), End::Highest);
        row.lowest = extreme(row, done.settings.len(), End::Lowest);
    }
    let rate = SweepErrorRate {
        stated: LEVEL.alpha(),
        judged,
        per_difference: (judged > 0).then(|| LEVEL.alpha() / f64::from(judged)),
        correction: "bonferroni".to_owned(),
        scope: "one_sweep".to_owned(),
        assumes: if judged > 0 { assumes } else { Vec::new() },
    };
    Ok((rows, rate))
}

/// The differences of two settings, before their verdicts.
struct Pending<'r> {
    at: (usize, usize),
    pairs: Pairs,
    window: Option<OneWindow>,
    compared: Vec<Compared<'r>>,
}

/// The chosen rows of all settings, in the order in which they first appear.
fn values_of(
    results: &[Option<ResultDocument>],
    metrics: &[MetricSelector],
) -> Vec<(Key, SweepRow)> {
    let mut rows: Vec<(Key, SweepRow)> = Vec::new();
    for (setting, result) in results.iter().enumerate() {
        let all = result.as_ref().map(|result| rows_of(&result.metrics));
        for row in all.iter().flatten().filter(|row| is_chosen(row, metrics)) {
            let key = key_of(row);
            let value = SweepValue {
                setting: number(setting),
                value: row.stored_value(),
                accuracy: row.value.accuracy.clone(),
            };
            if let Some((_, known)) = rows.iter_mut().find(|(known, _)| *known == key) {
                known.values.push(value);
                continue;
            }
            let row = SweepRow {
                metric: key.0.clone(),
                labels: LabelMap(key.1.clone()),
                unit: row.metric.unit.clone(),
                values: vec![value],
                differences: Vec::new(),
                highest: None,
                lowest: None,
            };
            rows.push((key, row));
        }
    }
    rows
}

fn difference(value: ValueEntry, base: usize, other: usize) -> SweepDifference {
    SweepDifference {
        base: number(base),
        other: number(other),
        value: value.difference.value,
        accuracy: value.difference.accuracy,
        verdict: value.verdict,
        verdict_interval: value.verdict_interval,
        claim: value.claim,
        claim_reason: value.claim_reason,
    }
}

#[derive(Clone, Copy)]
enum End {
    Highest,
    Lowest,
}

/// The setting at one end of a row, by the verdicts: of those that no other is significantly
/// beyond, the one with the farthest mean. The means alone may say otherwise, since a
/// difference is over the seeds, and in steady state the time, that both settings have.
fn extreme(row: &SweepRow, settings: usize, end: End) -> Option<SweepExtreme> {
    // What the verdict says of `one` against `other`, if there is one.
    let said = |one: u32, other: u32| {
        row.differences.iter().find_map(|d| {
            let forward = (d.base, d.other) == (other, one);
            let backward = (d.base, d.other) == (one, other);
            let verdict = d.verdict.as_str();
            match (forward || backward, verdict) {
                (true, "no_significant_difference") => Some(Against::Level),
                (true, "higher" | "lower") => Some(
                    if ((verdict == "higher") == forward) == matches!(end, End::Highest) {
                        Against::Beyond
                    } else {
                        Against::Behind
                    },
                ),
                (true | false, _) => None,
            }
        })
    };
    let all = || (0..settings).map(number);
    let mut best: Option<(u32, f64)> = None;
    for value in &row.values {
        let Some(x) = value.value else { continue };
        let others: Vec<Against> = all().filter_map(|o| said(o, value.setting)).collect();
        if others.is_empty() || others.contains(&Against::Beyond) {
            continue;
        }
        let farther = |known: f64| match end {
            End::Highest => x > known,
            End::Lowest => x < known,
        };
        if best.is_none_or(|(_, known)| farther(known)) {
            best = Some((value.setting, x));
        }
    }
    let (setting, _) = best?;
    let those = |what: Option<Against>| {
        all()
            .filter(|other| *other != setting && said(*other, setting) == what)
            .collect()
    };
    Some(SweepExtreme {
        setting,
        level_with: those(Some(Against::Level)),
        not_judged: those(None),
    })
}

/// Where a verdict puts one setting against another, seen toward one end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Against {
    Beyond,
    Level,
    Behind,
}

fn number(setting: usize) -> u32 {
    u32::try_from(setting).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of three settings with these means, and the verdicts of 0 → 1, 0 → 2, 1 → 2.
    fn row(means: [f64; 3], verdicts: [&str; 3]) -> SweepRow {
        let pairs = [(0, 1), (0, 2), (1, 2)];
        SweepRow {
            metric: "throughput(sink)".to_owned(),
            labels: LabelMap(BTreeMap::new()),
            unit: MetricUnit::ItemsPerSecond,
            values: (0..)
                .zip(means)
                .map(|(setting, mean)| SweepValue {
                    setting,
                    value: Some(mean),
                    accuracy: Vec::new(),
                })
                .collect(),
            differences: pairs
                .into_iter()
                .zip(verdicts)
                .map(|((base, other), verdict)| SweepDifference {
                    base,
                    other,
                    value: None,
                    accuracy: Vec::new(),
                    verdict: verdict.to_owned(),
                    verdict_interval: None,
                    claim: "covered".to_owned(),
                    claim_reason: None,
                })
                .collect(),
            highest: None,
            lowest: None,
        }
    }

    #[test]
    fn an_end_agrees_with_every_verdict() {
        let ends = |means, verdicts| {
            let row = row(means, verdicts);
            let of = |end| {
                extreme(&row, 4, end).map(|e: SweepExtreme| (e.setting, e.level_with, e.not_judged))
            };
            (of(End::Highest), of(End::Lowest))
        };
        let level = "no_significant_difference";
        // Setting 3 failed, so nothing is known against it.
        assert_eq!(
            ends([1.0, 2.0, 3.0], ["higher", "higher", level]),
            (Some((2, vec![1], vec![3])), Some((0, vec![], vec![3])))
        );
        // The verdicts say the opposite of the means.
        assert_eq!(
            ends([1.0, 2.0, 3.0], ["lower", "lower", "lower"]),
            (Some((0, vec![], vec![3])), Some((2, vec![], vec![3])))
        );
        // One without any verdict is no end, whatever its mean.
        assert_eq!(
            ends([1.0, 2.0, 3.0], ["higher", "not_judged", "not_judged"]),
            (Some((1, vec![], vec![2, 3])), Some((0, vec![], vec![2, 3])))
        );
        // Each is beaten by another: there is no end.
        assert_eq!(
            ends([1.0, 2.0, 3.0], ["higher", "lower", "higher"]),
            (None, None)
        );
    }
}
