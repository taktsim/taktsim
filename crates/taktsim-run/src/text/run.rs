//! The text view of a run's result, for a person (ADR-0049 §10): the answer first, in
//! one or two sentences (what the line made and how sure that is); then the values in
//! plain words and rounded to the digits that matter (time from start to finish, parts
//! inside, where each machine's time went, the OEE, the shifts); the notes that change
//! what a value means; and the id the next command needs, last. `--details` adds the
//! technical lines: the seeds, every value with its error bar in the document's units
//! and names, and every note on accuracy.
//!
//! The sections come from the metric names, their labels and units, the registry's KPI
//! words and the states its types declare, so no component id or type is named here; a
//! metric this view has no place for is still printed, as it is named.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use taktsim_components::{Creation, Domain, Kpi, NO_KIND_NAME, Registry};
use taktsim_units::{Ratio, SimDuration};

use super::Detail;
use super::numbers::{
    duration, duration_plain, duration_rounded, error_bar, half_width, number, number_plain,
    percent, percent_rounded, rounded, trimmed,
};
use super::orders::{Orders, parts};
use super::words;
use crate::result::{
    Accuracy, AccuracyKind, Metric, MetricValue, Over, ResultDocument, SamplingInterval, Scalar,
    WarmUpReport,
};
use crate::vocabulary::{MetricUnit, NoIntervalReason};
use crate::{Diagnostic, RunResponse};

/// The label of a state share's state.
const STATE: &str = "state";
/// The label of a kind of stop of a station.
const STOP: &str = "stop";
/// The label of a lead time's statistic.
const STATISTIC: &str = "statistic";
/// The warning of a seed not used, which the answer says.
const SEED_UNUSED: &str = "run.seed_unused";
/// What the answer says of a model that draws no random numbers.
const EXACT: &str = "The model draws no random numbers, so every seed gives the same answer.";
/// What a table of states is headed by when no one type declares its states.
const ANY_TYPE: &str = "Resource";
/// The lead-time statistics a person asks for first, and how the details say each.
const LEAD_TIME_WORDS: [(&str, &str); 3] =
    [("mean", "mean"), ("p50", "median"), ("p90", "90 % within")];
/// The order the plain view lists a resource's states in: what it does, what it waits
/// for, what stops it, and the time it is not planned to work. A state not here comes
/// after, in the order its type declares.
const STATE_ORDER: [&str; 21] = [
    "busy",
    "working",
    "running",
    "held",
    "walking",
    "returning",
    "idle",
    "free",
    "empty",
    "break",
    "starved",
    "overrun",
    "blocked",
    "unattended",
    "unequipped",
    "down",
    "setup",
    "stopped",
    "planned_stop",
    "missing",
    "off",
];

/// How a value is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    /// Without its error bar, to the digits that matter, in plain units: the plain
    /// view's tables.
    Plain,
    /// With its error bar, in plain units: the answer's.
    Answer,
    /// With its error bar, in the document's units: the details.
    Technical,
}

/// One of the result document's own counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Count {
    Created,
    Delivered,
    Scrapped,
    Consumed,
    AtStart,
    Alive,
}

impl Count {
    /// The count a metric's word names, if it is one.
    fn of(word: &str) -> Option<Self> {
        match word {
            "created" => Some(Self::Created),
            "delivered" => Some(Self::Delivered),
            "scrapped" => Some(Self::Scrapped),
            "consumed" => Some(Self::Consumed),
            "items_at_start" => Some(Self::AtStart),
            "items_alive" => Some(Self::Alive),
            _ => None,
        }
    }
}

/// What a metric's word is: one of the document's counts, a KPI of the registry, or
/// neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    Count(Count),
    Kpi(Kpi),
    Other,
}

/// Where a metric is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    /// The rate of the output line, and the variant line.
    Output,
    /// The count of the output line.
    Delivered,
    Scrapped,
    Consumed,
    LeadTime,
    Wip,
    /// For a resource without a table of states.
    Utilization,
    States,
    /// An Inspection's outcomes, with their shares (ADR-0035 §8).
    Inspected,
    /// Said by `Inspected`.
    OutcomeShares,
    /// A table of each resource's OEE and its factors (ADR-0039 §5).
    Oee,
    /// Setup share, with the setups beside it (ADR-0039 §7).
    SetupShare,
    /// Said by `SetupShare`.
    Setups,
    /// How long each Line was stopped, and by which station (ADR-0057 §6); or each station,
    /// and by which kind of its stops (ADR-0067 §6).
    HeldUp,
    /// How many stops of its own a station had, beside `HeldUp`.
    Stops,
    /// How long they lasted, beside it too.
    StopLengths,
    /// What a Split gave, beside what it consumed; what a Source or an Assembly created
    /// is not said.
    Created,
    /// How many units were there when the run started (ADR-0076 §6).
    AtStart,
    /// Said by the view of the orders (ADR-0056 §5).
    Orders,
    /// Said by another section: what is left inside (in the
    /// accuracy statement), what a creator held (its blocked share).
    Elsewhere,
    /// As it is named.
    Other,
}

/// The section of a word: matched exhaustively, so a new KPI needs a place here.
const fn section_of(word: Word) -> Section {
    match word {
        Word::Count(Count::Delivered) => Section::Delivered,
        Word::Count(Count::Scrapped) => Section::Scrapped,
        Word::Count(Count::Consumed) => Section::Consumed,
        Word::Count(Count::Created) => Section::Created,
        Word::Count(Count::AtStart) => Section::AtStart,
        Word::Count(Count::Alive) | Word::Kpi(Kpi::AwaitingRelease) => Section::Elsewhere,
        Word::Kpi(Kpi::Deliveries) => Section::Output,
        Word::Kpi(Kpi::Transit) => Section::LeadTime,
        Word::Kpi(Kpi::Occupancy) => Section::Wip,
        Word::Kpi(Kpi::StateShares) => Section::States,
        Word::Kpi(Kpi::InProgress) => Section::Utilization,
        Word::Kpi(Kpi::Outcomes) => Section::Inspected,
        Word::Kpi(Kpi::OutcomeShares) => Section::OutcomeShares,
        Word::Kpi(Kpi::Oee) => Section::Oee,
        Word::Kpi(Kpi::ChangeoverShare) => Section::SetupShare,
        Word::Kpi(Kpi::Changeovers) => Section::Setups,
        Word::Kpi(Kpi::HeldUpShare) => Section::HeldUp,
        Word::Kpi(Kpi::Stops) => Section::Stops,
        Word::Kpi(Kpi::StopLengths) => Section::StopLengths,
        Word::Kpi(
            Kpi::GroupStatuses
            | Kpi::GroupsOnTime
            | Kpi::GroupsOnTimeInFull
            | Kpi::GroupLateness
            | Kpi::GroupCompletion
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses,
        ) => Section::Orders,
        Word::Other => Section::Other,
    }
}

/// A metric, read.
struct Row<'a> {
    metric: &'a Metric,
    /// The word before the parenthesis, or the whole name.
    word: &'a str,
    /// What is in the parenthesis: empty for the whole system, `None` without one.
    arg: Option<&'a str>,
    /// Which KPI it is, if it is one.
    kpi: Option<Kpi>,
    section: Section,
}

impl<'a> Row<'a> {
    fn of(metric: &'a Metric, kpis: &[(&str, Kpi)]) -> Self {
        let (word, arg) = split_name(&metric.name);
        let kind = Count::of(word).map_or_else(
            || {
                kpis.iter()
                    .find(|(name, _)| *name == word)
                    .map_or(Word::Other, |(_, kpi)| Word::Kpi(*kpi))
            },
            Word::Count,
        );
        let mut section = section_of(kind);
        // A share without a state cannot go in a table.
        if section == Section::States && !metric.values.iter().all(|v| label(v, STATE).is_some()) {
            section = Section::Other;
        }
        Self {
            metric,
            word,
            arg,
            kpi: match kind {
                Word::Kpi(kpi) => Some(kpi),
                Word::Count(_) | Word::Other => None,
            },
            section,
        }
    }

    /// The component it is about, if it names one.
    fn place(&self) -> Option<&'a str> {
        self.arg.filter(|arg| !arg.is_empty())
    }
}

/// A metric's name split at its parenthesis: `throughput(sink)` is `throughput` and
/// `sink`; a name without one is the whole word.
fn split_name(name: &str) -> (&str, Option<&str>) {
    match name.strip_suffix(')').and_then(|n| n.split_once('(')) {
        Some((word, arg)) => (word, Some(arg)),
        None => (name, None),
    }
}

/// The text view of a run's or an experiment's result, for a person (ADR-0049 §10):
/// one or two sentences that answer (what the line made, with its `±` and how sure
/// that is); then the values in plain words, rounded to the digits that matter; the
/// notes that change what a value means; with [`Detail::Full`], the technical lines
/// under `Details`; and last, labelled, the id the next command takes (`Run id:` for
/// one run, `Experiment id:` for several). `registry` gives the KPI words and the
/// states its types declare.
///
/// ```
/// use taktsim_model::{Format, decode_str};
/// use taktsim_run::text::{Detail, run};
/// use taktsim_run::{Ended, ResultDocument, RunResponse};
///
/// # let json = r#"{"format": "taktsim-result/1", "complete": true, "stop_reason": "horizon",
/// #   "provenance": {"engine": "e", "engine_version": "1", "package": "p", "package_version": "1",
/// #     "model_hash": "HASH", "system_hash": "HASH", "platform": "x", "seeds": [1]},
/// #   "runs": [{"complete": true, "stop_reason": "horizon", "end_time": "8h", "events": 0,
/// #     "records": 0, "seed": 1}],
/// #   "metrics": [
/// #     {"name": "delivered(sink)", "unit": "items", "over": {"from": "0s", "to": "8h"},
/// #      "values": [{"value": 438, "accuracy": [{"kind": "none", "reason": "single_replication", "detail": "d"}]}]},
/// #     {"name": "throughput(sink)", "unit": "items/s", "over": {"from": "0s", "to": "8h"},
/// #      "values": [{"value": 0.015208, "accuracy": [{"kind": "none", "reason": "single_replication", "detail": "d"}]}]}],
/// #   "unreported": []}"#
/// #     .replace("HASH", &"0".repeat(64));
/// // The result document, as `taktsim run --format json` prints it.
/// let result: ResultDocument = decode_str(&json, Format::Json)?;
/// let response = RunResponse {
///     model_name: "first-line".to_owned(),
///     text: String::new(),
///     result,
///     reused: false,
///     runs_reused: 0,
///     runs_kept: 0,
///     traces_missing: 0,
///     warnings: vec![],
///     ended: Ended::Complete,
///     progress: None,
///     traces_kept_anyway: 0,
///     more_seeds: vec!["--seed".to_owned(), "1..20".to_owned()],
/// };
/// let registry = taktsim_components::standard()?;
/// let text = run(&response, &registry, Detail::Plain);
/// assert!(text.starts_with("In 8 h, first-line made 438 parts, 54.7 parts per hour."));
/// assert!(text.ends_with("the notes on accuracy: --details\n"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn run<D: Domain>(response: &RunResponse, registry: &Registry<D>, detail: Detail) -> String {
    let kpis: Vec<(&str, Kpi)> = registry.kpis().map(|(name, _, kpi)| (name, kpi)).collect();
    let result = &response.result;
    let rows: Vec<Row<'_>> = result.metrics.iter().map(|m| Row::of(m, &kpis)).collect();
    let groups = state_groups(&rows, registry);
    let stated: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.members.iter().map(|(id, _)| *id))
        .collect();

    // What a reader may do with the numbers comes first.
    let mut text = if result.complete {
        String::new()
    } else {
        let spent = response.progress.and_then(|p| p.spent);
        format!(
            "Partial: {}. Do not compare these numbers with a complete result.\n",
            words::ended(response.ended, spent)
        )
    };
    text.push_str(&answer(response, &rows));
    let orders = orders(result, &rows);
    section(&mut text, &aligned(&orders.facts(Style::Plain)));
    section(&mut text, &orders.late());
    let facts = facts(&rows, &stated, result.warm_up.as_ref(), Style::Plain);
    section(&mut text, &aligned(&facts));
    section(&mut text, &time_spent(&groups, &paced(&rows)));
    section(&mut text, &oee_table(&rows, Style::Plain));
    for table in shift_tables(result, &rows, Style::Plain) {
        section(&mut text, &table);
    }
    section(&mut text, &unreported(result));
    let mut notes = plain_notes(result, &rows);
    notes.extend(orders.notes(result));
    section(&mut text, &lines(&notes));
    let mut closing = String::new();
    match detail {
        Detail::Plain => closing.push_str(if result.runs.len() > 1 {
            "Each value with its ±, the seeds and the notes on accuracy: --details\n"
        } else if draws_nothing(response) {
            "Each value as the JSON document names it, and the notes on accuracy: --details\n"
        } else {
            "The seed and the notes on accuracy: --details\n"
        }),
        Detail::Full => {
            text.push_str("\nDetails\n");
            text.push_str(&technical(response, &rows, &groups, &stated));
            closing.push_str("Every digit: --format json\n");
        }
    }
    closing.push_str(&id_line(result));
    section(&mut text, &closing);
    text
}

/// The technical lines (`--details`): what ran, every value with its error bar in the
/// document's units and names, the tables of states, and every note on accuracy.
fn technical(
    response: &RunResponse,
    rows: &[Row<'_>],
    groups: &[Group<'_>],
    stated: &[&str],
) -> String {
    let result = &response.result;
    let mut text = summary(response);
    let facts = facts(rows, stated, result.warm_up.as_ref(), Style::Technical);
    section(&mut text, &aligned(&facts));
    // The tables first, then the sentences of the creators with two states.
    let (tables, sentences): (Vec<&Group<'_>>, Vec<&Group<'_>>) =
        groups.iter().partition(|g| g.is_table());
    for group in tables {
        section(&mut text, &group.text());
    }
    let sentences: String = sentences.iter().map(|g| g.text()).collect();
    section(&mut text, &sentences);
    section(&mut text, &oee_table(rows, Style::Technical));
    let orders = orders(result, rows);
    section(&mut text, &aligned(&orders.facts(Style::Technical)));
    section(&mut text, &orders.every());
    for table in shift_tables(result, rows, Style::Technical) {
        section(&mut text, &table);
    }
    let mut notes = notes(result, rows, &response.more_seeds.join(" "));
    // The warnings the answer says, in their own words.
    for warning in response.warnings.iter().filter(|w| run_says(w)) {
        let message = words::without_references(&warning.message);
        let mut chars = message.chars();
        if let Some(first) = chars.next() {
            notes.push(format!("{}{}.", first.to_uppercase(), chars.as_str()));
        }
    }
    section(&mut text, &lines(&notes));
    text
}

/// The orders of a result.
fn orders<'a>(result: &ResultDocument, rows: &[Row<'a>]) -> Orders<'a> {
    let of_orders = rows
        .iter()
        .filter(|row| row.section == Section::Orders)
        .filter_map(|row| row.kpi.map(|kpi| (kpi, row.metric)));
    Orders::of(of_orders, result.runs.len())
}

/// Each line of `notes`, with its line end.
fn lines(notes: &[String]) -> String {
    let mut text = String::new();
    for note in notes {
        let _ = writeln!(text, "{note}");
    }
    text
}

/// The answer: what the line made over the window, with its `±`, and how sure that
/// is; one line. A result with nothing made, such as one of another domain, says how
/// many runs its values are over instead.
fn answer(response: &RunResponse, rows: &[Row<'_>]) -> String {
    let result = &response.result;
    // The rate's window, which leaves out a warm-up; otherwise the document's.
    let rate = in_section(rows, Section::Output)
        .into_iter()
        .find_map(|row| match row.metric.over {
            Over::Window { from, to } => Some((from, to)),
            Over::At { .. } => None,
        });
    let window = window_phrase(rate.or_else(|| window(result)));
    let made = made(rows);
    let exact = draws_nothing(response);
    let runs = result.runs.len();
    let mut text = if made.is_empty() {
        match runs {
            1 => format!("{window}, {} ran once.", response.model_name),
            n => format!(
                "{window}, {} ran {n} times; the values below are over {}.",
                response.model_name,
                all_runs(n)
            ),
        }
    } else {
        format!(
            "{window}, {} made {}.",
            response.model_name,
            made.join("; ")
        )
    };
    let hint = response.more_seeds.join(" ");
    let sure = if made.is_empty() {
        how_sure_of_all(result, exact, &hint)
    } else {
        how_sure(result, &answer_values(rows), exact, &hint)
    };
    if let Some(sure) = sure {
        text.push(' ');
        text.push_str(&sure);
    }
    text.push('\n');
    text
}

/// `both runs`, or `all 7 runs`.
fn all_runs(n: usize) -> String {
    if n == 2 {
        "both runs".to_owned()
    } else {
        format!("all {n} runs")
    }
}

/// Whether the model draws no random numbers: a value says so, or a seed asked for
/// was not used.
fn draws_nothing(response: &RunResponse) -> bool {
    let said = response
        .result
        .metrics
        .iter()
        .flat_map(|m| &m.values)
        .flat_map(|v| &v.accuracy)
        .any(
            |a| matches!(&a.kind, AccuracyKind::None { reason, .. } if *reason == NoIntervalReason::NoRandomDraws),
        );
    said || response.warnings.iter().any(run_says)
}

/// Whether the run view says `warning` itself: a seed that is not used because the
/// model draws no random numbers, which its answer says, so a client prints it again
/// only with `--format json` (ADR-0049 §5).
///
/// ```
/// use taktsim_run::Diagnostic;
/// use taktsim_run::text::run_says;
///
/// assert!(run_says(&Diagnostic::warning("run.seed_unused", "…")));
/// assert!(!run_says(&Diagnostic::warning("run.flag_unused", "…")));
/// ```
#[must_use]
pub fn run_says(warning: &Diagnostic) -> bool {
    warning.type_name == SEED_UNUSED
}

/// The values the answer prints: what each place items leave made, and its rate.
fn answer_values<'a>(rows: &[Row<'a>]) -> Vec<&'a MetricValue> {
    rows.iter()
        .filter(|row| matches!(row.section, Section::Output | Section::Delivered))
        .filter_map(|row| whole(row.metric))
        .collect()
}

/// What each place items leave made, with its `±`: `438 parts, 54.8 parts per hour`,
/// naming the place where there are several.
fn made(rows: &[Row<'_>]) -> Vec<String> {
    let rates = in_section(rows, Section::Output);
    let counts = in_section(rows, Section::Delivered);
    let places = places_of(&rates, &counts);
    let several = places.len() > 1;
    places
        .into_iter()
        .filter_map(|place| {
            let parts = output_parts(&rates, &counts, place, Style::Answer);
            if parts.is_empty() {
                return None;
            }
            let parts = parts.join(", ");
            Some(match (several, place) {
                (true, Some(place)) => format!("{parts} at {place}"),
                (true, None) => format!("{parts} in all"),
                (false, _) => parts,
            })
        })
        .collect()
}

/// The places of the output rates and counts, in the document's order.
fn places_of<'a>(rates: &[&Row<'a>], counts: &[&Row<'a>]) -> Vec<Option<&'a str>> {
    let mut places: Vec<Option<&str>> = Vec::new();
    for row in rates.iter().chain(counts) {
        if !places.contains(&row.place()) {
            places.push(row.place());
        }
    }
    places
}

/// The count delivered at `place` and its rate, as `style` prints them. A count over
/// another window than the rate, such as the whole run beside a rate after the
/// warm-up, would mix the two (ADR-0026 §5): the rate alone.
fn output_parts(
    rates: &[&Row<'_>],
    counts: &[&Row<'_>],
    place: Option<&str>,
    style: Style,
) -> Vec<String> {
    let rate_row = rates.iter().find(|row| row.place() == place);
    let count = counts
        .iter()
        .find(|row| row.place() == place)
        .filter(|row| rate_row.is_none_or(|rate| rate.metric.over == row.metric.over))
        .and_then(|row| whole(row.metric).map(|v| (row, v)))
        .map(|(row, v)| {
            let count = value_text(row.metric, v, style);
            match style {
                Style::Technical => format!("{count} delivered"),
                Style::Plain | Style::Answer => count,
            }
        });
    let rate = rate_row.and_then(|row| whole(row.metric).map(|v| value_text(row.metric, v, style)));
    [count, rate].into_iter().flatten().collect()
}

/// `In 8 h`, or `From 4 h to 28 h` for a window that starts later.
fn window_phrase(window: Option<(SimDuration, SimDuration)>) -> String {
    match window {
        Some((from, to)) if from == SimDuration::ZERO => format!("In {}", duration_plain(to)),
        Some((from, to)) => format!("From {} to {}", duration_plain(from), duration_plain(to)),
        None => "In no time".to_owned(),
    }
}

/// How sure the answer is, in one sentence, from the answer's own values: the runs
/// and the level of its `±`; a model that draws nothing; one run, and how to get an
/// error bar; or the same value in every run.
fn how_sure(
    result: &ResultDocument,
    values: &[&MetricValue],
    exact: bool,
    more_seeds: &str,
) -> Option<String> {
    let statements = || values.iter().flat_map(|v| &v.accuracy);
    let sampling = statements().find_map(error_bar);
    if let Some(interval) = sampling {
        let level = trimmed(interval.level * 100.0, 6);
        let about = if interval.stopping.is_some() {
            "about "
        } else {
            ""
        };
        return Some(format!(
            "That is the average of {} runs, {about}{level} % sure to within the ±.",
            interval.replications
        ));
    }
    if exact {
        return Some(EXACT.to_owned());
    }
    let runs = result.runs.len();
    if runs == 1 {
        return Some(format!(
            "This is one run: to see how much it varies, run more seeds, such as {more_seeds}."
        ));
    }
    let same = statements().any(
        |s| matches!(&s.kind, AccuracyKind::None { reason, .. } if *reason == NoIntervalReason::NoVariationObserved),
    );
    same.then(|| format!("It was the same in {}.", all_runs(runs)))
}

/// How sure the values are, for a result whose answer has no value of its own: a model
/// that draws nothing, or one run and how to see how much it varies.
fn how_sure_of_all(result: &ResultDocument, exact: bool, more_seeds: &str) -> Option<String> {
    if exact {
        Some(EXACT.to_owned())
    } else if result.runs.len() == 1 {
        Some(format!(
            "To see how much it varies, run more seeds, such as {more_seeds}."
        ))
    } else {
        None
    }
}

/// Appends `body` after a blank line, if there is a body.
fn section(text: &mut String, body: &str) {
    if !body.is_empty() {
        text.push('\n');
        text.push_str(body);
    }
}

/// `model · runs · seeds · window · how it ended`.
fn summary(response: &RunResponse) -> String {
    let result = &response.result;
    let runs = words::count(result.runs.len(), "run", "runs");
    let spent = response.progress.and_then(|p| p.spent);
    format!(
        "{} · {runs} · {} · {} · {}\n",
        response.model_name,
        words::seeds(&result.provenance.seeds),
        window_text(result),
        words::ended(response.ended, spent)
    )
}

/// The window the numbers are over: the first metric's, or from zero to where the
/// first run ended.
fn window(result: &ResultDocument) -> Option<(SimDuration, SimDuration)> {
    let over = result
        .metrics
        .iter()
        .map(|m| m.over)
        .find_map(|over| match over {
            Over::Window { from, to } => Some((from, to)),
            Over::At { .. } => None,
        });
    over.or_else(|| {
        result
            .runs
            .first()
            .map(|run| (SimDuration::ZERO, run.end_time))
    })
}

/// The time the numbers are over, as the details say it: `8 h`, `30 min to 2 h`.
fn window_text(result: &ResultDocument) -> String {
    match window(result) {
        Some((from, to)) if from == SimDuration::ZERO => duration_plain(to),
        Some((from, to)) => format!("{} to {}", duration_plain(from), duration_plain(to)),
        None => "no time".to_owned(),
    }
}

/// The labelled lines: the warm-up left out, output (in the details: the plain view
/// opens with it), lead time, WIP and the rest.
fn facts(
    rows: &[Row<'_>],
    stated: &[&str],
    warm_up: Option<&WarmUpReport>,
    style: Style,
) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    if let Some(warm_up) = warm_up {
        let text = match style {
            Style::Technical => warm_up_text(warm_up),
            Style::Plain | Style::Answer => warm_up_plain(warm_up),
        };
        lines.push(("Warm-up".to_owned(), text));
    }
    if style == Style::Technical {
        output(rows, &mut lines);
    }
    at_start(rows, &mut lines, style);
    lost(rows, Section::Scrapped, "Scrapped", &mut lines, style);
    lost(rows, Section::Consumed, "Consumed", &mut lines, style);
    inspected(rows, &mut lines, style);
    lead_times(rows, &mut lines, style);
    occupancy(rows, stated, &mut lines, style);
    utilization(rows, stated, &mut lines, style);
    setups(rows, &mut lines, style);
    held_up(rows, &mut lines, style);
    variants(rows, &mut lines, style);
    others(rows, &mut lines, style);
    lines
}

/// How many units were there when the run started, and what leaves them out
/// (ADR-0076 §6).
fn at_start(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    for row in in_section(rows, Section::AtStart) {
        // The model's own number, the same in every run.
        let Some(units) = whole(row.metric).and_then(|value| value.value.as_f64()) else {
            continue;
        };
        let left_out = match style {
            Style::Technical => "lead time",
            Style::Plain | Style::Answer => "time from start to finish",
        };
        lines.push((
            "At the start".to_owned(),
            format!(
                "{} in the line, as the model says; the {left_out} leaves them out",
                parts(units)
            ),
        ));
    }
}

/// What a steady-state result left out (ADR-0026 §5, ADR-0030): `2 h 27 min, found by
/// MSER-5 in the WIP of this run; left out below`, or in the mean WIP of an
/// experiment's pilot, `10 extra runs, not counted`.
fn warm_up_text(warm_up: &WarmUpReport) -> String {
    let length = duration_plain(warm_up.length);
    let Some(mser5) = &warm_up.mser5 else {
        return if warm_up.length == SimDuration::ZERO {
            "none, as the model says".to_owned()
        } else {
            format!("{length}, as the model says; left out below")
        };
    };
    let runs = match (mser5.replications, &mser5.pilot_seeds) {
        (n, Some(_)) => format!("the mean WIP of {n} extra runs, not counted"),
        (1, None) => "the WIP of this run".to_owned(),
        (n, None) => format!("the mean WIP of the first {n} runs"),
    };
    match mser5.deleted_batches {
        None => format!(
            "the whole run: {} observations are too few for MSER-5, which needs 15",
            mser5.observations
        ),
        Some(0) => format!("none found by MSER-5 in {runs}"),
        Some(_) => format!("{length}, found by MSER-5 in {runs}; left out below"),
    }
}

/// The warm-up in plain words: how long, and whether the model stated it or the runs
/// showed it.
fn warm_up_plain(warm_up: &WarmUpReport) -> String {
    let length = duration_plain(warm_up.length);
    let Some(mser5) = &warm_up.mser5 else {
        return if warm_up.length == SimDuration::ZERO {
            "none".to_owned()
        } else {
            format!("the first {length} left out, as the model says")
        };
    };
    match (mser5.deleted_batches, &mser5.pilot_seeds) {
        (None, _) => "not found: the run is too short to show it".to_owned(),
        (Some(0), _) => "none found".to_owned(),
        (Some(_), Some(_)) => format!(
            "the first {length} left out, found in {} extra runs",
            mser5.replications
        ),
        (Some(_), None) if mser5.replications == 1 => {
            format!("the first {length} left out, found in this run")
        }
        (Some(_), None) => format!("the first {length} left out, found in the runs"),
    }
}

/// `label` alone, or naming its place when there are several.
fn labelled(label: &str, place: Option<&str>, several: bool) -> String {
    match (several, place) {
        (true, Some(place)) => format!("{label} at {place}"),
        (true, None) => format!("{label} in all"),
        (false, _) => label.to_owned(),
    }
}

fn in_section<'r, 'a>(rows: &'r [Row<'a>], wanted: Section) -> Vec<&'r Row<'a>> {
    rows.iter().filter(|row| row.section == wanted).collect()
}

/// The value without labels: what a metric says of its place as a whole.
pub(super) fn whole(metric: &Metric) -> Option<&MetricValue> {
    metric.values.iter().find(|v| {
        v.labels
            .as_ref()
            .is_none_or(std::collections::BTreeMap::is_empty)
    })
}

/// The value of label `key`, if it has one.
pub(super) fn label<'a>(value: &'a MetricValue, key: &str) -> Option<&'a str> {
    value
        .labels
        .as_ref()
        .and_then(|labels| labels.get(key))
        .map(String::as_str)
}

/// `438 items delivered · 54.8 items/h`, for each place items leave (the details).
fn output(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
    let rates = in_section(rows, Section::Output);
    let counts = in_section(rows, Section::Delivered);
    let places = places_of(&rates, &counts);
    let several = places.len() > 1;
    for place in places {
        let parts = output_parts(&rates, &counts, place, Style::Technical);
        if !parts.is_empty() {
            lines.push((labelled("Output", place, several), parts.join(" · ")));
        }
    }
}

/// The rows of a count by class, such as `bolt 480`.
fn of_classes(metric: &Metric, style: Style) -> Vec<String> {
    let rows = metric.values.iter().filter_map(|value| {
        let (_, class) = value.labels.as_ref()?.first_key_value()?;
        Some(format!("{class} {}", bare_text(metric, value, style)))
    });
    rows.collect()
}

/// Items scrapped or consumed, where any were.
fn lost(
    rows: &[Row<'_>],
    wanted: Section,
    label: &str,
    lines: &mut Vec<(String, String)>,
    style: Style,
) {
    let mut parts: Vec<String> = Vec::new();
    for row in in_section(rows, wanted) {
        let Some(value) = whole(row.metric) else {
            continue;
        };
        if value.value.as_f64().is_none_or(|x| x == 0.0) {
            continue;
        }
        let amount = value_text(row.metric, value, style);
        let text = row
            .place()
            .map_or_else(|| amount.clone(), |place| format!("{place} {amount}"));
        // What a Split made of what it consumed (ADR-0055 §6).
        let given = in_section(rows, Section::Created)
            .into_iter()
            .find(|given| wanted == Section::Consumed && given.place() == row.place())
            .map(|given| of_classes(given.metric, style))
            .unwrap_or_default();
        if !given.is_empty() {
            let into = given.join(" · ");
            lines.push(("Taken apart".to_owned(), format!("{text} into {into}")));
            continue;
        }
        // What an Assembly consumed of each material, on a line of its own (ADR-0054 §7).
        let of_class = of_classes(row.metric, style);
        if of_class.is_empty() {
            parts.push(text);
        } else {
            lines.push((
                label.to_owned(),
                format!("{text}: {}", of_class.join(" · ")),
            ));
        }
    }
    if !parts.is_empty() {
        lines.push((label.to_owned(), parts.join(" · ")));
    }
}

/// `qc 1 180 outcomes: passed 93 % · rework 5 % · scrap 2 %`, a line per Inspection
/// (ADR-0035 §8).
fn inspected(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    let shares = in_section(rows, Section::OutcomeShares);
    for row in in_section(rows, Section::Inspected) {
        let Some(total) = whole(row.metric) else {
            continue;
        };
        let mut text = value_text(row.metric, total, style);
        if let Some(place) = row.place() {
            text = format!("{place} {text}");
        }
        let parts: Vec<String> = shares
            .iter()
            .filter(|share| share.place() == row.place())
            .flat_map(|share| share.metric.values.iter())
            .filter_map(|value| {
                label(value, "outcome")
                    .map(|outcome| format!("{outcome} {}", share_text(value, style)))
            })
            .collect();
        if !parts.is_empty() {
            text = format!("{text}: {}", parts.join(" · "));
        }
        lines.push(("Inspected".to_owned(), text));
    }
}

/// A row per resource with an OEE: its three factors and their product, `–` where one
/// is undefined (ADR-0039 §5). It does not say which factor is lowest: the lowest
/// factor is not where the line loses output, and what limits a line is an analysis
/// of its own (ADR-0049 §9).
fn oee_table(rows: &[Row<'_>], style: Style) -> String {
    const FACTORS: [&str; 4] = ["availability", "performance", "quality", "oee"];
    let oee = in_section(rows, Section::Oee);
    if oee.is_empty() {
        return String::new();
    }
    let head: Vec<String> = match style {
        Style::Technical => std::iter::once("OEE")
            .chain(FACTORS)
            .map(str::to_owned)
            .collect(),
        Style::Plain | Style::Answer => {
            ["Machine", "availability", "performance", "quality", "OEE"]
                .map(str::to_owned)
                .to_vec()
        }
    };
    let mut table: Vec<Vec<String>> = vec![head];
    for row in &oee {
        let mut line = vec![row.place().unwrap_or("").to_owned()];
        line.extend(FACTORS.iter().map(|factor| {
            row.metric
                .values
                .iter()
                .find(|value| label(value, "factor") == Some(factor))
                .map_or_else(|| "–".to_owned(), |v| value_text(row.metric, v, style))
        }));
        table.push(line);
    }
    columns(&table, 1)
}

/// Rows of cells, aligned: the first `left` columns to the left, the rest to the
/// right.
pub(super) fn columns(table: &[Vec<String>], left: usize) -> String {
    let count = table.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..count)
        .map(|col| {
            table
                .iter()
                .filter_map(|row| row.get(col))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut text = String::new();
    for row in table {
        let mut line = String::new();
        for (col, (cell, width)) in row.iter().zip(&widths).enumerate() {
            let gap = if col == 0 { "" } else { "  " };
            if col < left {
                let _ = write!(line, "{gap}{cell:<width$}");
            } else {
                let _ = write!(line, "{gap}{cell:>width$}");
            }
        }
        let _ = writeln!(text, "{}", line.trim_end());
    }
    text
}

/// `weld 6 % of planned time, 14 changeovers`: each resource with a setup share above
/// zero or a setup (ADR-0039 §7).
fn setups(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    let counts = in_section(rows, Section::Setups);
    let parts: Vec<String> = in_section(rows, Section::SetupShare)
        .iter()
        .filter_map(|row| {
            let share = whole(row.metric)?;
            let count = counts
                .iter()
                .find(|c| c.place() == row.place())
                .and_then(|c| whole(c.metric).map(|v| (c.metric, v)));
            let none = share.value.as_f64() == Some(0.0)
                && count.is_none_or(|(_, v)| v.value.as_f64() == Some(0.0));
            if none {
                return None;
            }
            let mut text = format!(
                "{} {} of planned time",
                row.place().unwrap_or(""),
                share_text(share, style)
            );
            if let Some((metric, value)) = count {
                let _ = write!(text, ", {}", value_text(metric, value, style));
            }
            Some(text)
        })
        .collect();
    if !parts.is_empty() {
        let label = match style {
            Style::Technical => "Setup share",
            Style::Plain | Style::Answer => "Changing over",
        };
        lines.push((label.to_owned(), parts.join(" · ")));
    }
}

/// `final 12 % of planned time: doors 9 % · trim 4 %`: each Line that a station stopped,
/// and the stations that did, the one that did it longest first (ADR-0057 §6); and each
/// station with stops of its own, by kind, with how many and how long (ADR-0067 §6).
fn held_up(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    let share = |v: &MetricValue| v.value.as_f64().unwrap_or(0.0);
    for row in in_section(rows, Section::HeldUp) {
        let Some(total) = whole(row.metric).filter(|v| nonzero(v)) else {
            continue;
        };
        let causes_by = |key: &str| {
            let mut causes: Vec<(&str, &MetricValue)> = row
                .metric
                .values
                .iter()
                .filter_map(|v| Some((label(v, key)?, v)))
                .filter(|(_, v)| nonzero(v))
                .collect();
            causes.sort_by(|(_, a), (_, b)| share(b).total_cmp(&share(a)));
            causes
        };
        let stations = causes_by("station");
        let own = causes_by(STOP);
        let name = match (style, own.is_empty()) {
            (Style::Technical, _) => "Stop share",
            (Style::Plain | Style::Answer, true) => "Line stopped",
            (Style::Plain | Style::Answer, false) => "Stopped",
        };
        let causes: Vec<String> = stations
            .iter()
            .map(|(station, v)| format!("{station} {}", share_text(v, style)))
            .chain(own.iter().map(|(stop, v)| {
                let more = stops_text(rows, row.place(), stop, style);
                let stop = stop_name(stop);
                format!("{stop} {}{more}", share_text(v, style))
            }))
            .collect();
        lines.push((
            name.to_owned(),
            format!(
                "{} {} of planned time: {}",
                row.place().unwrap_or(""),
                share_text(total, style),
                causes.join(" · ")
            ),
        ));
    }
}

/// A kind of stop in words: its name, or that `recorded` gives none (ADR-0077 §7).
fn stop_name(stop: &str) -> &str {
    if stop == NO_KIND_NAME {
        "no kind given"
    } else {
        stop
    }
}

/// How many stops of the kind `stop` the station at `place` had, and how long they were on
/// average: ` (31 stops, average 3 min 2 s)`; nothing without the metrics.
fn stops_text(rows: &[Row<'_>], place: Option<&str>, stop: &str, style: Style) -> String {
    let value = |section: Section, statistic: Option<&str>| {
        let row = in_section(rows, section)
            .into_iter()
            .find(|row| row.place() == place)?;
        let value = row
            .metric
            .values
            .iter()
            .find(|v| label(v, STOP) == Some(stop) && label(v, STATISTIC) == statistic)?;
        Some(value_text(row.metric, value, style))
    };
    let length = value(Section::StopLengths, Some("mean")).map(|mean| format!("average {mean}"));
    let parts: Vec<String> = [value(Section::Stops, None), length]
        .into_iter()
        .flatten()
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

/// `mean 2 min 30 s · median 1 min 35 s · 90 % within 5 min 14 s`, for each place and
/// each set of other labels; in plain words, `average …`, `90 % of parts within …`.
fn lead_times(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    let transit = in_section(rows, Section::LeadTime);
    let several = transit.len() > 1;
    for row in transit {
        let mut groups: Vec<(String, Vec<&MetricValue>)> = Vec::new();
        for value in &row.metric.values {
            let rest: Vec<String> = value
                .labels
                .iter()
                .flatten()
                .filter(|(key, _)| key.as_str() != STATISTIC)
                .map(|(key, v)| format!("{key}={v}"))
                .collect();
            let rest = rest.join(", ");
            match groups.iter_mut().find(|(key, _)| *key == rest) {
                Some((_, values)) => values.push(value),
                None => groups.push((rest, vec![value])),
            }
        }
        for (rest, values) in groups {
            let said = |statistic: &str, technical: &str| match style {
                Style::Technical => technical.to_owned(),
                Style::Plain | Style::Answer => words::statistic(statistic),
            };
            let mut parts: Vec<String> = LEAD_TIME_WORDS
                .iter()
                .filter_map(|(statistic, technical)| {
                    values
                        .iter()
                        .find(|v| label(v, STATISTIC) == Some(statistic))
                        .map(|v| {
                            let value = value_text(row.metric, v, style);
                            format!("{} {value}", said(statistic, technical))
                        })
                })
                .collect();
            if parts.is_empty() {
                parts = values
                    .iter()
                    .map(|v| {
                        let statistic = label(v, STATISTIC).unwrap_or("value");
                        let value = value_text(row.metric, v, style);
                        format!("{} {value}", said(statistic, statistic))
                    })
                    .collect();
            }
            let name = match style {
                Style::Technical => "Lead time",
                Style::Plain | Style::Answer => "Time from start to finish",
            };
            let mut name = labelled(name, row.place(), several);
            if !rest.is_empty() {
                let _ = write!(name, " ({rest})");
            }
            lines.push((name, parts.join(" · ")));
        }
    }
}

/// `2.3 items in the system on average (buffer 0.9)`: the places that have no table of
/// states in the parenthesis, since a table already says what its rows hold. In plain
/// words, `Parts inside  2.3 on average (buffer 0.9)`.
fn occupancy(rows: &[Row<'_>], stated: &[&str], lines: &mut Vec<(String, String)>, style: Style) {
    let wip = in_section(rows, Section::Wip);
    let mut kinds: Vec<&str> = Vec::new();
    for row in &wip {
        if !kinds.contains(&row.word) {
            kinds.push(row.word);
        }
    }
    let several_kinds = kinds.len() > 1;
    let plain = style != Style::Technical;
    for kind in kinds {
        let of_kind: Vec<&&Row<'_>> = wip.iter().filter(|row| row.word == kind).collect();
        let system = of_kind
            .iter()
            .find(|row| row.place().is_none())
            .and_then(|row| {
                whole(row.metric).map(|v| {
                    if plain {
                        bare_text(row.metric, v, style)
                    } else {
                        value_text(row.metric, v, style)
                    }
                })
            });
        let places: Vec<(&str, &Metric, &MetricValue)> = of_kind
            .iter()
            .filter_map(|row| {
                let place = row.place().filter(|place| !stated.contains(place))?;
                whole(row.metric).map(|v| (place, row.metric, v))
            })
            .collect();
        let name = if plain { "Parts inside" } else { "WIP" };
        let label = if several_kinds {
            format!("{name} ({kind})")
        } else {
            name.to_owned()
        };
        let in_system = if plain {
            "on average"
        } else {
            "in the system on average"
        };
        let text = match system {
            Some(system) if places.is_empty() => format!("{system} {in_system}"),
            Some(system) => {
                let parts: Vec<String> = places
                    .iter()
                    .map(|(place, metric, v)| format!("{place} {}", bare_text(metric, v, style)))
                    .collect();
                format!("{system} {in_system} ({})", parts.join(" · "))
            }
            None if places.is_empty() => continue,
            None => {
                let parts: Vec<String> = places
                    .iter()
                    .map(|(place, metric, v)| {
                        let value = if plain {
                            bare_text(metric, v, style)
                        } else {
                            value_text(metric, v, style)
                        };
                        format!("{place} {value}")
                    })
                    .collect();
                format!("{} on average", parts.join(" · "))
            }
        };
        lines.push((label, text));
    }
}

/// The utilization of each resource without a table of states.
fn utilization(rows: &[Row<'_>], stated: &[&str], lines: &mut Vec<(String, String)>, style: Style) {
    let parts: Vec<String> = in_section(rows, Section::Utilization)
        .iter()
        .filter_map(|row| {
            let place = row.place().filter(|place| !stated.contains(place))?;
            whole(row.metric).map(|v| format!("{place} {}", value_text(row.metric, v, style)))
        })
        .collect();
    if !parts.is_empty() {
        let label = match style {
            Style::Technical => "Utilization",
            Style::Plain | Style::Answer => "Working",
        };
        lines.push((label.to_owned(), parts.join(" · ")));
    }
}

/// `basic 42.9 items/h · premium 10.8 items/h`: the output by each label it has; in
/// plain words, `Parts per hour by variant  basic 43 · premium 11`.
fn variants(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    let outputs = in_section(rows, Section::Output);
    let several = outputs.len() > 1;
    for row in outputs {
        let mut by: Vec<(String, Vec<String>)> = Vec::new();
        for value in &row.metric.values {
            let Some(labels) = value.labels.as_ref().filter(|l| !l.is_empty()) else {
                continue;
            };
            // Parts that only go into others, such as bolts, have no variant and leave
            // the line as none.
            let unnamed = labels.get("variant").is_some_and(|name| name == "default");
            if unnamed && style != Style::Technical && value.value.as_f64() == Some(0.0) {
                continue;
            }
            let key: Vec<&str> = labels.keys().map(String::as_str).collect();
            let key = key.join("/");
            let name: Vec<&str> = labels.values().map(String::as_str).collect();
            let amount = match style {
                Style::Technical => value_text(row.metric, value, style),
                Style::Plain | Style::Answer => bare_text(row.metric, value, style),
            };
            let part = format!("{} {amount}", name.join("/"));
            match by.iter_mut().find(|(k, _)| *k == key) {
                Some((_, parts)) => parts.push(part),
                None => by.push((key, vec![part])),
            }
        }
        for (key, parts) in by {
            let name = match style {
                Style::Technical => format!("By {key}"),
                Style::Plain | Style::Answer => {
                    let what = rate_words(row.metric).unwrap_or_else(|| row.word.to_owned());
                    let mut what = what;
                    if let Some(first) = what.get(..1) {
                        what = format!("{}{}", first.to_uppercase(), &what[1..]);
                    }
                    format!("{what} by {key}")
                }
            };
            lines.push((labelled(&name, row.place(), several), parts.join(" · ")));
        }
    }
}

/// The note on values without an error bar for `reason`, where one note is for all of them;
/// `None` where each value has its own.
fn once_note(reason: &NoIntervalReason, more_seeds: &str, runs: usize) -> Option<String> {
    match reason {
        NoIntervalReason::SingleReplication => {
            Some(format!("One run, so no error bar. For one: {more_seeds}"))
        }
        NoIntervalReason::NoRandomDraws => Some(
            "Exact: the model draws no random numbers, so every seed gives these numbers."
                .to_owned(),
        ),
        NoIntervalReason::NoVariationObserved => Some(format!(
            "Values without ± were the same in {}.",
            all_runs(runs)
        )),
        NoIntervalReason::OneDefinedValue
        | NoIntervalReason::Undefined
        | NoIntervalReason::NoInterval
        | NoIntervalReason::SinglePeriod
        | NoIntervalReason::SingleRealization
        | NoIntervalReason::NoSpread
        | NoIntervalReason::TooFewPairs
        | NoIntervalReason::UndefinedInRun
        | NoIntervalReason::UnpairedShare
        | NoIntervalReason::Other(_) => None,
    }
}

/// `parts per hour`, for a metric whose unit is per second.
fn rate_words(metric: &Metric) -> Option<String> {
    metric
        .unit
        .per_second()
        .map(|per| format!("{} per hour", words::unit(per)))
}

/// Every metric this view has no place for, as it is named.
fn others(rows: &[Row<'_>], lines: &mut Vec<(String, String)>, style: Style) {
    for row in in_section(rows, Section::Other) {
        for value in &row.metric.values {
            let mut name = row.metric.name.clone();
            if let Some(labels) = value.labels.as_ref().filter(|l| !l.is_empty()) {
                let parts: Vec<String> = labels.iter().map(|(k, v)| format!("{k}={v}")).collect();
                let _ = write!(name, " [{}]", parts.join(", "));
            }
            let mut text = value_text(row.metric, value, style);
            if let Over::At { at } = row.metric.over {
                let _ = write!(text, " at {}", duration_plain(at));
            }
            lines.push((name, text));
        }
    }
}

/// `label  text` lines, the texts in one column.
fn aligned(lines: &[(String, String)]) -> String {
    let width = lines
        .iter()
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    let mut text = String::new();
    for (label, value) in lines {
        let _ = writeln!(text, "{label:<width$}  {value}");
    }
    text
}

/// The resources whose types declare the same states, in the document's order.
struct Group<'a> {
    /// The type that declares these states, or [`ANY_TYPE`].
    title: String,
    /// Whether these types create units: the first of two states is then the usual one.
    creates: bool,
    states: Vec<&'a str>,
    members: Vec<(&'a str, &'a [MetricValue])>,
}

fn state_groups<'a, D: Domain>(rows: &[Row<'a>], registry: &Registry<D>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    for row in in_section(rows, Section::States) {
        let states: Vec<&str> = row
            .metric
            .values
            .iter()
            .filter_map(|v| label(v, STATE))
            .collect();
        let resource = row.place().unwrap_or(row.metric.name.as_str());
        let member = (resource, row.metric.values.as_slice());
        if let Some(group) = groups.iter_mut().find(|g| g.states == states) {
            group.members.push(member);
            continue;
        }
        let types: Vec<&str> = registry
            .catalog()
            .types()
            .filter(|t| {
                // A row lists only the states a run can reach: no `off` for a resource
                // on no calendar (ADR-0037 §4), no `stopped` without a stop that counts
                // as a loss, no `planned_stop` without planned stops (ADR-0041 §5, §8).
                let declared = registry.roles().states(t);
                let reached = declared
                    .iter()
                    .filter(|s| states.contains(s) || !UNREACHABLE.contains(s));
                reached.eq(states.iter())
            })
            .collect();
        let title = match types.as_slice() {
            [one] => (*one).to_owned(),
            // Their states are a Machine's (ADR-0054 §3, ADR-0055 §2).
            ["Assembly", "Machine", "Split"] => "Machine".to_owned(),
            _ => ANY_TYPE.to_owned(),
        };
        let creates = types.iter().any(|t| {
            let creation = registry.roles().creation(t);
            creation.is_some_and(|creation| creation != Creation::Never)
        });
        groups.push(Group {
            title,
            creates,
            states,
            members: vec![member],
        });
    }
    groups
}

/// The states a `state_shares` row may leave out of its type's (ADR-0041 §5, §8).
const UNREACHABLE: [&str; 8] = [
    "off",
    "stopped",
    "planned_stop",
    "unattended",
    "walking",
    "unequipped",
    "returning",
    "missing",
];

/// Whether a value is anything but a plain zero.
fn nonzero(value: &MetricValue) -> bool {
    value.value.as_f64().is_none_or(|x| x != 0.0) || half_width(&value.accuracy).is_some()
}

/// The stations of the Lines, whose finished units wait until all can move on.
fn paced<'a>(rows: &[Row<'a>]) -> Vec<&'a str> {
    in_section(rows, Section::HeldUp)
        .iter()
        .flat_map(|row| &row.metric.values)
        .filter_map(|value| label(value, "station"))
        .collect()
}

/// Where each resource's time went, in the shared words, a line per resource:
/// `cut  working 61 % · idle 35 % · stuck: next station full 4 %`. A state no one was
/// in is left out; a station of `paced` is
/// blocked until its line moves; of a creator with two states, which releases parts or is
/// held, only the second is said.
fn time_spent(groups: &[Group<'_>], paced: &[&str]) -> String {
    let mut lines: Vec<(String, String)> = Vec::new();
    for group in groups {
        let states: Vec<&str> = if group.is_table() {
            let mut known: Vec<&str> = STATE_ORDER
                .iter()
                .copied()
                .filter(|s| group.states.contains(s))
                .collect();
            known.extend(group.states.iter().filter(|s| !STATE_ORDER.contains(s)));
            known
        } else {
            group.states.iter().skip(1).copied().collect()
        };
        for (resource, values) in &group.members {
            let parts: Vec<String> = states
                .iter()
                .filter_map(|state| {
                    Group::value(values, state).filter(|v| nonzero(v)).map(|v| {
                        let word = if *state == "blocked" && paced.contains(resource) {
                            words::WAITS_FOR_ITS_LINE
                        } else {
                            words::state(state)
                        };
                        format!("{word} {}", share_text(v, Style::Plain))
                    })
                })
                .collect();
            if !parts.is_empty() {
                lines.push(((*resource).to_owned(), parts.join(" · ")));
            }
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut text = "Where the time went\n".to_owned();
    for line in aligned(&lines).lines() {
        let _ = writeln!(text, "  {line}");
    }
    text
}

impl Group<'_> {
    /// The value of `state` for `values`.
    fn value<'v>(values: &'v [MetricValue], state: &str) -> Option<&'v MetricValue> {
        values.iter().find(|v| label(v, STATE) == Some(state))
    }

    /// Whether it is shown as a table: every type but a creator with two states. People who
    /// do not walk have two states as well, and both say something.
    fn is_table(&self) -> bool {
        self.states.len() > 2 || !self.creates
    }

    /// A table of states in percent with `–` for zero, without the states no one
    /// was in; a creator with two states, which waits or is blocked, gets a sentence for
    /// the second instead. The details' view.
    fn text(&self) -> String {
        let mut text = String::new();
        if !self.is_table() {
            for (resource, values) in &self.members {
                for state in self.states.iter().skip(1) {
                    if let Some(v) = Self::value(values, state).filter(|v| nonzero(v)) {
                        let share = share_text(v, Style::Technical);
                        let _ = writeln!(text, "{resource} {state} {share} of the time");
                    }
                }
            }
            return text;
        }
        let shown: Vec<&str> = self
            .states
            .iter()
            .copied()
            .filter(|state| {
                self.members
                    .iter()
                    .any(|(_, values)| Self::value(values, state).is_some_and(nonzero))
            })
            .collect();
        if shown.is_empty() {
            return text;
        }
        let mut table: Vec<Vec<String>> = vec![
            std::iter::once(self.title.clone())
                .chain(shown.iter().map(|s| (*s).to_owned()))
                .collect(),
        ];
        for (resource, values) in &self.members {
            let cells = shown.iter().map(|state| {
                Self::value(values, state)
                    .filter(|v| nonzero(v))
                    .map_or_else(|| "–".to_owned(), |v| share_text(v, Style::Technical))
            });
            table.push(
                std::iter::once((*resource).to_owned())
                    .chain(cells)
                    .collect(),
            );
        }
        let widths: Vec<usize> = (0..=shown.len())
            .map(|col| {
                table
                    .iter()
                    .filter_map(|row| row.get(col))
                    .map(|cell| cell.chars().count())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        for row in &table {
            let mut line = String::new();
            for (col, (cell, width)) in row.iter().zip(&widths).enumerate() {
                if col == 0 {
                    let _ = write!(line, "{cell:<width$}");
                } else {
                    let _ = write!(line, "  {cell:>width$}");
                }
            }
            let _ = writeln!(text, "{line}");
        }
        text
    }
}

/// A column of a shift table: a metric, one of its rows by its labels, and its head.
type Column<'a> = (&'a Metric, Option<&'a BTreeMap<String, String>>, String);

/// One table per calendar (ADR-0037 §8): a row per shift, with its number, name and
/// local date, and the values of the observables the model declares, or the
/// throughput of each Sink if it declares none. A labelled row of a metric is a
/// column of its own.
fn shift_tables(result: &ResultDocument, rows: &[Row<'_>], style: Style) -> Vec<String> {
    let Some(shifts) = &result.shifts else {
        return Vec::new();
    };
    let declared: Vec<&Metric> = rows
        .iter()
        .filter(|row| !row.metric.observables.is_empty())
        .map(|row| row.metric)
        .collect();
    let metrics: Vec<&Metric> = if declared.is_empty() {
        rows.iter()
            .filter(|row| row.section == Section::Output)
            .map(|row| row.metric)
            .collect()
    } else {
        declared
    };
    // The columns: a metric and one of its rows, by the labels the run gave it.
    let mut columns_of: Vec<Column<'_>> = metrics
        .iter()
        .flat_map(|metric| {
            metric
                .values
                .iter()
                .map(move |value| (*metric, value.labels.as_ref(), head(metric, value, style)))
        })
        .collect();
    tell_apart(&mut columns_of);
    let mut calendars: Vec<&str> = Vec::new();
    for shift in shifts {
        if !calendars.contains(&shift.calendar.as_str()) {
            calendars.push(&shift.calendar);
        }
    }
    calendars
        .iter()
        .map(|calendar| {
            let mut table: Vec<Vec<String>> = vec![
                ["#", "shift", "date"]
                    .iter()
                    .map(|word| (*word).to_owned())
                    .chain(columns_of.iter().map(|(_, _, head)| head.clone()))
                    .collect(),
            ];
            for shift in shifts.iter().filter(|s| s.calendar == *calendar) {
                let mut row = vec![
                    shift.number.to_string(),
                    shift.shift.clone(),
                    if shift.whole {
                        shift.date.clone()
                    } else {
                        format!("{} (part)", shift.date)
                    },
                ];
                row.extend(columns_of.iter().map(|(metric, labels, _)| {
                    shift
                        .metrics
                        .iter()
                        .find(|m| m.name == metric.name)
                        .and_then(|m| {
                            m.values
                                .iter()
                                .find(|v| v.labels.as_ref() == *labels)
                                .map(|v| cell(m, v, style))
                        })
                        .unwrap_or_else(|| "–".to_owned())
                }));
                table.push(row);
            }
            format!("Shifts of {calendar}\n{}", columns(&table, 3))
        })
        .collect()
}

/// Gives columns that plain words name alike their technical names, so that no two have
/// the same heading.
fn tell_apart(columns: &mut [Column<'_>]) {
    let heads: Vec<String> = columns.iter().map(|(_, _, head)| head.clone()).collect();
    for (metric, labels, head) in columns {
        if heads.iter().filter(|other| *other == head).count() > 1 {
            *head = technical_head(metric, *labels);
        }
    }
}

/// The metric's name and its labels, but for the resource, which the name holds.
fn technical_head(metric: &Metric, labels: Option<&BTreeMap<String, String>>) -> String {
    let words_of: Vec<&str> = labels
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.as_str() != "resource")
        .map(|(_, word)| word.as_str())
        .collect();
    if words_of.is_empty() {
        metric.name.clone()
    } else {
        format!("{} {}", metric.name, words_of.join(" "))
    }
}

/// The head of a shift table's column: the metric's name and its labels in the
/// details; in plain words, the place and what the value is, `sink parts per hour`,
/// `weld working`, and the variant or material of its row, `sink parts per hour, red`.
fn head(metric: &Metric, value: &MetricValue, style: Style) -> String {
    let labels = value.labels.as_ref();
    if style == Style::Technical {
        return technical_head(metric, labels);
    }
    let (word, place) = split_name(&metric.name);
    let (said, more): (Vec<_>, Vec<_>) = labels
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.as_str() != "resource")
        .partition(|(key, _)| words::SAID_LABELS.contains(&key.as_str()));
    let what = match label(value, STATE) {
        Some(state) => Some(words::state(state).to_owned()),
        None => words::metric(word, said.first().map(|(_, word)| word.as_str())),
    };
    let Some(what) = what else {
        return technical_head(metric, labels);
    };
    let mut head = match place.filter(|p| !p.is_empty()) {
        Some(place) => format!("{place} {what}"),
        None => what,
    };
    for (_, word) in more {
        let _ = write!(head, ", {word}");
    }
    head
}

/// A cell of a shift table: the value as `style` prints it; in plain words a rate
/// without its unit, which the head says.
fn cell(metric: &Metric, value: &MetricValue, style: Style) -> String {
    match style {
        Style::Technical => value_text(metric, value, style),
        Style::Plain | Style::Answer => bare_text(metric, value, style),
    }
}

/// What the document does not report, and why, in plain words.
fn unreported(result: &ResultDocument) -> String {
    let mut text = String::new();
    for missing in &result.unreported {
        let why = match missing.reason.as_str() {
            "undefined" => "it has no value in these runs".to_owned(),
            other => other.replace('_', " "),
        };
        let _ = writeln!(text, "Not reported: {}: {why}.", missing.observable);
    }
    text
}

/// A share in percent, whatever its unit says: whole percent in plain words, with its
/// error bar otherwise.
fn share_text(value: &MetricValue, style: Style) -> String {
    match value
        .value
        .as_f64()
        .map(|x| (x, Ratio::from_percent(x * 100.0)))
    {
        Some((x, Ok(_))) if style == Style::Plain => percent_rounded(x),
        Some((_, Ok(share))) => percent(
            share,
            half_width(&value.accuracy).and_then(|h| Ratio::from_percent(h * 100.0).ok()),
        ),
        Some((_, Err(_))) | None => scalar_text(value),
    }
}

/// The notes of the plain view: what changes what a value means, in plain words. How
/// sure the values are is said by the answer; the details say the rest.
fn plain_notes(result: &ResultDocument, rows: &[Row<'_>]) -> Vec<String> {
    let runs = result.runs.len();
    let mut targets = Vec::new();
    let mut caveats = Vec::new();
    let mut ideal: Vec<&str> = Vec::new();
    let transit = in_section(rows, Section::LeadTime).len();
    // The view of the orders says what limits theirs.
    for row in rows.iter().filter(|row| row.section != Section::Orders) {
        let name = match row.section {
            Section::LeadTime => labelled("Time from start to finish", row.place(), transit > 1),
            Section::Output
            | Section::Delivered
            | Section::Scrapped
            | Section::Consumed
            | Section::Created
            | Section::AtStart
            | Section::Wip
            | Section::Utilization
            | Section::States
            | Section::Inspected
            | Section::OutcomeShares
            | Section::Oee
            | Section::SetupShare
            | Section::Setups
            | Section::HeldUp
            | Section::Stops
            | Section::StopLengths
            | Section::Orders
            | Section::Elsewhere
            | Section::Other => plain_name(row),
        };
        for value in &row.metric.values {
            for statement in &value.accuracy {
                let note = match &statement.kind {
                    AccuracyKind::Sampling(_) | AccuracyKind::Binomial { .. } => None,
                    AccuracyKind::None { reason, detail } => {
                        once_note(reason, "", 0).is_none().then(|| {
                            // The document's words, not its code.
                            format!(
                                "{name}: no error bar: {}.",
                                words::without_references(detail).trim_end_matches('.')
                            )
                        })
                    }
                    AccuracyKind::Censored { units_inside, .. } if row.section == Section::Oee => {
                        Some(unjudged_note(
                            row.place().unwrap_or(""),
                            *units_inside,
                            runs,
                            "parts",
                        ))
                    }
                    AccuracyKind::Censored { units_inside, .. } => {
                        Some(censored_note(&name, *units_inside, runs, "parts"))
                    }
                    AccuracyKind::PartlyUndefined { undefined, of, .. } => {
                        undefined_note(&name, value, *undefined, *of)
                    }
                    AccuracyKind::IdealTimeNotStated { .. } => {
                        let place = row.place().unwrap_or("");
                        if !ideal.contains(&place) {
                            ideal.push(place);
                        }
                        None
                    }
                    AccuracyKind::Unknown { kind } => Some(format!(
                        "{name}: an accuracy statement this build cannot read (`{kind}`)."
                    )),
                };
                if let Some(note) = note {
                    push_new(&mut caveats, note);
                }
                if let Some(relative) = statement.target.and_then(|t| t.relative) {
                    let target = trimmed(relative * 100.0, 6);
                    let outcome = match statement.reached {
                        Some(true) => {
                            format!("was reached with {}", words::count(runs, "run", "runs"))
                        }
                        Some(false) => {
                            format!("was not reached in {}", words::count(runs, "run", "runs"))
                        }
                        None => "has nothing to judge it on".to_owned(),
                    };
                    let what = labelled_value(&name, value);
                    push_new(
                        &mut targets,
                        format!("The precision asked for, {what} to ± {target} %, {outcome}."),
                    );
                }
            }
        }
    }
    if let Some(note) = ideal_note(&ideal) {
        caveats.push(note);
    }
    if at_search_limit(result) {
        caveats.push(
            "The warm-up may be longer than the runs could show: try a longer horizon.".to_owned(),
        );
    }
    targets.into_iter().chain(caveats).collect()
}

/// One note for the resources whose performance is measured against their own average
/// time, as the comparison's view says it of one.
fn ideal_note(places: &[&str]) -> Option<String> {
    let (whose, places) = match places {
        [] => return None,
        [one] => ("its", (*one).to_owned()),
        [first @ .., last] => ("their", format!("{} and {last}", first.join(", "))),
    };
    Some(format!(
        "No ideal cycle time is stated for {places}, so {whose} performance is measured \
         against {whose} own average time: about 100 % by construction, with no speed losses \
         counted. State `ideal_cycle_time` to count them."
    ))
}

/// That a value has none in some runs. Each kind of stop has a length of its own, and none
/// in a run without such a stop; the note on its mean stands for its longest.
fn undefined_note(name: &str, value: &MetricValue, undefined: u32, of: u32) -> Option<String> {
    let label = |key| value.labels.as_ref().and_then(|labels| labels.get(key));
    let stop = label(STOP);
    if stop.is_some() && label(STATISTIC).is_some_and(|word| word == "max") {
        return None;
    }
    let kind = stop.map_or_else(String::new, |stop| format!(": {}", stop_name(stop)));
    Some(format!(
        "{name}{kind}: no value in {undefined} of {of} runs; the value is over the others."
    ))
}

/// A metric's name in plain words where the vocabulary has them, `sink parts per
/// hour`; otherwise as it is named.
fn plain_name(row: &Row<'_>) -> String {
    match (words::metric(row.word, None), row.place()) {
        (Some(what), Some(place)) => format!("{place} {what}"),
        (Some(what), None) => what,
        (None, _) => row.metric.name.clone(),
    }
}

/// `name`, and the values of `value`'s labels after it, if it has any.
fn labelled_value(name: &str, value: &MetricValue) -> String {
    match value.labels.as_ref().filter(|l| !l.is_empty()) {
        Some(labels) => {
            let parts: Vec<&str> = labels.values().map(String::as_str).collect();
            format!("{name} {}", parts.join("/"))
        }
        None => name.to_owned(),
    }
}

/// Whether MSER-5 stopped at the end of the part of the run it searches.
fn at_search_limit(result: &ResultDocument) -> bool {
    result
        .warm_up
        .as_ref()
        .and_then(|w| w.mser5.as_ref())
        .and_then(|m| m.at_search_limit)
        == Some(true)
}

/// What the details say of a warm-up that MSER-5 may have cut short.
const MSER5_LIMIT: &str = "MSER-5 stopped at half the run, so the warm-up may be longer than \
                           it could see: try a longer horizon.";

/// Whether the view of the orders says a statement on a row of theirs: what limits it,
/// apart from its interval.
fn orders_say(row: &Row<'_>, statement: &Accuracy) -> bool {
    row.section == Section::Orders
        && matches!(
            statement.kind,
            AccuracyKind::Censored { .. } | AccuracyKind::PartlyUndefined { .. }
        )
}

/// The accuracy statement of the details, once: what `±` means or how to get one,
/// whether each target was reached, and what else limits a number.
fn notes(result: &ResultDocument, rows: &[Row<'_>], more_seeds: &str) -> Vec<String> {
    let runs = result.runs.len();
    let mut first = Vec::new();
    let mut same = Vec::new();
    let mut targets = Vec::new();
    let mut caveats = Vec::new();
    let transit = in_section(rows, Section::LeadTime).len();
    for row in rows {
        let name = match row.section {
            Section::LeadTime => labelled("Lead time", row.place(), transit > 1),
            Section::Output
            | Section::Delivered
            | Section::Scrapped
            | Section::Consumed
            | Section::Created
            | Section::AtStart
            | Section::Wip
            | Section::Utilization
            | Section::States
            | Section::Inspected
            | Section::OutcomeShares
            | Section::Oee
            | Section::SetupShare
            | Section::Setups
            | Section::HeldUp
            | Section::Stops
            | Section::StopLengths
            | Section::Orders
            | Section::Elsewhere
            | Section::Other => row.metric.name.clone(),
        };
        for value in &row.metric.values {
            for statement in value.accuracy.iter().filter(|a| !orders_say(row, a)) {
                let (list, note) = match &statement.kind {
                    AccuracyKind::Sampling(interval) => (&mut first, sampling_note(interval)),
                    AccuracyKind::None { reason, .. } => {
                        match once_note(reason, more_seeds, runs) {
                            Some(note) if *reason == NoIntervalReason::NoVariationObserved => {
                                (&mut same, note)
                            }
                            Some(note) => (&mut first, note),
                            None => (&mut caveats, format!("{name}: no error bound ({reason}).")),
                        }
                    }
                    AccuracyKind::Binomial { interval, .. } => {
                        (&mut first, binomial_note(interval.level, runs))
                    }
                    AccuracyKind::Censored { units_inside, .. } if row.section == Section::Oee => (
                        &mut caveats,
                        unjudged_note(row.place().unwrap_or(""), *units_inside, runs, "items"),
                    ),
                    AccuracyKind::Censored { units_inside, .. } => (
                        &mut caveats,
                        censored_note(&name, *units_inside, runs, "items"),
                    ),
                    AccuracyKind::PartlyUndefined { undefined, of, .. } => (
                        &mut caveats,
                        format!(
                            "{name}: undefined in {undefined} of {of} runs; the value is over \
                             the others."
                        ),
                    ),
                    // One line for every resource: the reason is the same.
                    AccuracyKind::IdealTimeNotStated { .. } => (
                        &mut caveats,
                        "Performance: no ideal time is stated, so it is measured against the \
                         mean time and is about 100 % by construction; state \
                         `ideal_cycle_time` to measure speed losses."
                            .to_owned(),
                    ),
                    AccuracyKind::Unknown { kind } => (
                        &mut caveats,
                        format!("{name}: an accuracy statement this build cannot read (`{kind}`)."),
                    ),
                };
                push_new(list, note);
                if let Some(relative) = statement.target.and_then(|t| t.relative) {
                    push_new(
                        &mut targets,
                        target_note(row.metric, value, relative, statement.reached, runs),
                    );
                }
            }
        }
    }
    if at_search_limit(result) {
        caveats.push(MSER5_LIMIT.to_owned());
    }
    first
        .into_iter()
        .chain(same)
        .chain(targets)
        .chain(caveats)
        .collect()
}

fn push_new(list: &mut Vec<String>, note: String) {
    if !list.contains(&note) {
        list.push(note);
    }
}

/// What `±` means.
fn sampling_note(interval: &SamplingInterval) -> String {
    let level = trimmed(interval.level * 100.0, 6);
    let runs = interval.replications;
    if interval.stopping.is_some() {
        format!(
            "± is the {level} % confidence interval over {runs} runs; nominal, since the \
             precision target chose how many."
        )
    } else {
        format!("± is the {level} % confidence interval over {runs} runs.")
    }
}

/// What the range after a share of the runs is.
fn binomial_note(level: f64, runs: usize) -> String {
    let level = trimmed(level * 100.0, 6);
    format!("A range after a share is its {level} % confidence interval over {runs} runs.")
}

/// A precision target and whether it was reached.
fn target_note(
    metric: &Metric,
    value: &MetricValue,
    relative: f64,
    reached: Option<bool>,
    runs: usize,
) -> String {
    let name = labelled_value(&metric.name, value);
    let target = trimmed(relative * 100.0, 6);
    let runs = words::count(runs, "run", "runs");
    let outcome = match reached {
        Some(true) => format!("reached with {runs}"),
        Some(false) => format!("not reached in {runs}"),
        None => "stated, with nothing to judge it on".to_owned(),
    };
    format!("Target: {name} to ± {target} %, {outcome}.")
}

/// What a station's quality leaves out: its cycles on units that no inspection has
/// judged yet (ADR-0039 §4). `units` names them: `items` in the details, `parts` in
/// plain words.
fn unjudged_note(place: &str, count: f64, runs: usize, units: &str) -> String {
    let count = number_plain(count);
    if runs == 1 {
        let units = if count == "1" {
            units.strip_suffix('s').unwrap_or(units)
        } else {
            units
        };
        format!("Quality of {place} leaves out the {count} {units} not yet inspected at the end.")
    } else {
        format!(
            "Quality of {place} leaves out the {units} not yet inspected at the end: {count} per \
             run on average."
        )
    }
}

/// What a lead time leaves out. `units` names them: `items` in the details, `parts`
/// in plain words.
fn censored_note(name: &str, units_inside: f64, runs: usize, units: &str) -> String {
    let count = number_plain(units_inside);
    if runs == 1 {
        let units = if count == "1" {
            units.strip_suffix('s').unwrap_or(units)
        } else {
            units
        };
        format!("{name} leaves out the {count} {units} still inside at the end.")
    } else {
        format!(
            "{name} leaves out the {units} still inside at the end: {count} per run on average."
        )
    }
}

/// The result's id in full on a line of its own, so a reader can copy it into the next
/// command (`compare`, `what-if`, `trace query`, `store show`): a run's when there is
/// one, else the experiment's.
fn id_line(result: &ResultDocument) -> String {
    let run = match result.runs.as_slice() {
        [one] => one.run_id.as_ref().map(|id| format!("Run id: {id}\n")),
        _ => None,
    };
    run.or_else(|| {
        result
            .experiment_id
            .as_ref()
            .map(|id| format!("Experiment id: {id}\n"))
    })
    .unwrap_or_default()
}

/// A value with its unit, rounded for a person: a share in percent, a time in the
/// largest sensible unit, a rate per hour. With its error bar in the answer and the
/// details; in the plain view, without it and to the digits that matter (ADR-0049 §3),
/// in plain units (`parts per hour`).
pub(super) fn value_text(metric: &Metric, value: &MetricValue, style: Style) -> String {
    let unit = &metric.unit;
    let Some(x) = value.value.as_f64() else {
        return scalar_text(value);
    };
    let hw = half_width(&value.accuracy);
    if *unit == MetricUnit::Share {
        return share_text(value, style);
    }
    if *unit == MetricUnit::Seconds
        && let Ok(time) = SimDuration::from_secs_f64(x)
    {
        let hw = hw.and_then(|h| SimDuration::from_secs_f64(h).ok());
        return match style {
            Style::Plain => duration_rounded(time, hw),
            Style::Answer | Style::Technical => duration(time, hw),
        };
    }
    if let Some(per) = unit.per_second() {
        let (x, hw) = (x * 3600.0, hw.map(|h| h * 3600.0));
        return match style {
            Style::Technical => format!("{} {per}/h", number(x, hw)),
            Style::Answer => format!("{} {} per hour", number(x, hw), words::unit(per)),
            Style::Plain => format!("{} {} per hour", rounded(x, hw), words::unit(per)),
        };
    }
    let amount = match (value.value, style) {
        (Scalar::Integer(n), _) => n.to_string(),
        (Scalar::Number(_) | Scalar::Flag(_), Style::Plain) => rounded(x, hw),
        (Scalar::Number(_) | Scalar::Flag(_), Style::Answer | Style::Technical) => number(x, hw),
    };
    let unit = match style {
        Style::Technical => unit.as_str(),
        Style::Plain | Style::Answer => words::unit(unit.as_str()),
    };
    match unit {
        "" | "1" => amount,
        unit => format!("{amount} {unit}"),
    }
}

/// A value without its unit where the unit is a plain word, such as `items`, or a rate
/// whose head says it.
fn bare_text(metric: &Metric, value: &MetricValue, style: Style) -> String {
    let text = value_text(metric, value, style);
    let unit = metric.unit.as_str();
    // The seconds of a time are a part of it, as in `57 min 30 s`.
    if metric.unit == MetricUnit::Seconds {
        return text;
    }
    let suffix = match (style, metric.unit.per_second()) {
        (Style::Technical, _) => format!(" {unit}"),
        (Style::Plain | Style::Answer, Some(per)) => format!(" {} per hour", words::unit(per)),
        (Style::Plain | Style::Answer, None) => format!(" {}", words::unit(unit)),
    };
    text.strip_suffix(&suffix)
        .map_or(text.clone(), str::to_owned)
}

/// A value that is not a number: a flag as yes or no.
fn scalar_text(value: &MetricValue) -> String {
    match value.value {
        Scalar::Flag(true) => "yes".to_owned(),
        Scalar::Flag(false) => "no".to_owned(),
        Scalar::Integer(n) => n.to_string(),
        Scalar::Number(x) => number_plain(x),
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, decode_str};

    use super::*;
    use crate::experiment::{Ended, Progress, Spent};
    use crate::result::Mser5Report;
    use crate::result::ResultDocument;

    /// A time in a shift table keeps its seconds' unit, and a rate leaves its own to the head.
    #[test]
    fn a_cell_with_a_time_keeps_its_unit() {
        let value = |x: f64| MetricValue {
            value: Scalar::Number(x),
            labels: None,
            accuracy: vec![],
            per_replication: None,
        };
        let metric = |unit: &str| Metric {
            name: "m".to_owned(),
            unit: unit.into(),
            over: Over::At {
                at: SimDuration::ZERO,
            },
            observables: vec![],
            values: vec![],
        };
        let said = |unit: &str, x: f64| bare_text(&metric(unit), &value(x), Style::Plain);
        assert_eq!(said("s", 3450.0), "57 min 30 s");
        assert_eq!(said("items/s", 0.0152), "54.7");
        assert_eq!(said("items", 2.5), "2.5");
    }

    /// Two metrics whose plain words are the same get their technical names.
    #[test]
    fn columns_with_the_same_words_are_named_technically() {
        let metric = |name: &str| Metric {
            name: name.to_owned(),
            unit: MetricUnit::ItemsPerSecond,
            over: Over::At {
                at: SimDuration::ZERO,
            },
            observables: vec![],
            values: vec![],
        };
        let (a, b, c) = (metric("a"), metric("b"), metric("c"));
        let labels = BTreeMap::from([("variant".to_owned(), "red".to_owned())]);
        let mut columns = [
            (&a, None, "parts".to_owned()),
            (&b, Some(&labels), "parts".to_owned()),
            (&c, None, "time".to_owned()),
        ];
        tell_apart(&mut columns);
        assert_eq!(columns.map(|(_, _, head)| head), ["a", "b red", "time"]);
    }

    fn secs(x: f64) -> SimDuration {
        SimDuration::from_secs_f64(x).unwrap()
    }

    /// Each way a warm-up is said (ADR-0026 §5), in the details and in plain words.
    #[test]
    fn the_warm_up_line_says_how_it_was_chosen() {
        let fixed = |length: f64| WarmUpReport {
            rule: "fixed".to_owned(),
            length: secs(length),
            mser5: None,
        };
        assert_eq!(
            warm_up_text(&fixed(7200.0)),
            "2 h, as the model says; left out below"
        );
        assert_eq!(warm_up_text(&fixed(0.0)), "none, as the model says");
        assert_eq!(
            warm_up_plain(&fixed(7200.0)),
            "the first 2 h left out, as the model says"
        );
        assert_eq!(warm_up_plain(&fixed(0.0)), "none");
        let mser5 = |replications: u32, deleted: Option<u64>, length: f64| WarmUpReport {
            rule: "mser5".to_owned(),
            length: secs(length),
            mser5: Some(Mser5Report {
                series: "wip()".to_owned(),
                interval: secs(86.4),
                replications,
                pilot_seeds: None,
                observations: if deleted.is_some() { 1000 } else { 12 },
                batches: if deleted.is_some() { 200 } else { 2 },
                deleted_batches: deleted,
                at_search_limit: deleted.map(|d| d == 100),
            }),
        };
        assert_eq!(
            warm_up_text(&mser5(1, Some(34), 14_688.0)),
            "4 h 5 min, found by MSER-5 in the WIP of this run; left out below"
        );
        assert_eq!(
            warm_up_plain(&mser5(1, Some(34), 14_688.0)),
            "the first 4 h 5 min left out, found in this run"
        );
        assert_eq!(
            warm_up_plain(&mser5(3, Some(34), 14_688.0)),
            "the first 4 h 5 min left out, found in the runs"
        );
        assert_eq!(
            warm_up_text(&mser5(10, Some(0), 0.0)),
            "none found by MSER-5 in the mean WIP of the first 10 runs"
        );
        assert_eq!(warm_up_plain(&mser5(10, Some(0), 0.0)), "none found");
        let mut pilot = mser5(10, Some(40), 17_280.0);
        if let Some(report) = pilot.mser5.as_mut() {
            report.pilot_seeds = Some((1..=10).map(|j| (1 << 52) + j).collect());
        }
        assert_eq!(
            warm_up_text(&pilot),
            "4 h 48 min, found by MSER-5 in the mean WIP of 10 extra runs, not counted; left out below"
        );
        assert_eq!(
            warm_up_plain(&pilot),
            "the first 4 h 48 min left out, found in 10 extra runs"
        );
        assert_eq!(
            warm_up_text(&mser5(1, None, 1036.8)),
            "the whole run: 12 observations are too few for MSER-5, which needs 15"
        );
        assert_eq!(
            warm_up_plain(&mser5(1, None, 1036.8)),
            "not found: the run is too short to show it"
        );
    }

    /// A document of another domain: no machine, no lead time, a KPI this view does
    /// not know, a flag, a reading, every kind of accuracy statement and a target.
    const OTHER_DOMAIN: &str = r#"{"format": "taktsim-result/1", "complete": false,
      "stop_reason": "budget_exhausted",
      "provenance": {"engine": "e", "engine_version": "1", "package": "p", "package_version": "1",
        "model_hash": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "system_hash": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "platform": "x", "seeds": [3, 4]},
      "runs": [{"complete": true, "stop_reason": "horizon", "end_time": "2h", "events": 0, "records": 0, "seed": 3},
               {"complete": true, "stop_reason": "horizon", "end_time": "2h", "events": 0, "records": 0, "seed": 4}],
      "metrics": [
        {"name": "census(ward)", "unit": "beds", "over": {"from": "30min", "to": "2h"},
         "values": [{"value": 12.25, "accuracy": [{"kind": "partly_undefined", "undefined": 1, "of": 2, "detail": "d"}]}]},
        {"name": "full(ward)", "unit": "1", "over": {"at": "2h"},
         "values": [{"value": true, "accuracy": [{"kind": "none", "reason": "flag", "detail": "a yes or no has no interval (ADR-0024 §4)"}]}]},
        {"name": "rate(ward)", "unit": "beds/s", "over": {"from": "30min", "to": "2h"},
         "values": [{"value": 0.001, "labels": {"shift": "late"},
                     "accuracy": [{"kind": "later", "target": {"relative": 0.05}, "reached": false}]}]},
        {"name": "state_shares(bed)", "unit": "share", "over": {"from": "30min", "to": "2h"},
         "values": [{"value": 0.5, "accuracy": [{"kind": "none", "reason": "no_variation_observed", "detail": "d"}]}]}
      ],
      "unreported": [{"observable": "census(hall)", "reason": "no such place"}]}"#;

    fn other_domain() -> RunResponse {
        let result: ResultDocument = decode_str(OTHER_DOMAIN, Format::Json).unwrap();
        RunResponse {
            model_name: "ward".to_owned(),
            text: result.to_text(),
            result,
            reused: false,
            runs_reused: 0,
            runs_kept: 0,
            traces_missing: 0,
            warnings: vec![],
            ended: Ended::BudgetExhausted,
            progress: Some(Progress {
                counted: 2,
                planned: 2,
                at_once: None,
                spent: Some(Spent::MaxRuns),
            }),
            traces_kept_anyway: 0,
            more_seeds: vec!["--seed".to_owned(), "1..20".to_owned()],
        }
    }

    #[test]
    fn a_result_of_another_domain_still_reads() {
        let registry = taktsim_components::standard().unwrap();
        let response = other_domain();
        assert_eq!(
            run(&response, &registry, Detail::Plain),
            "Partial: --max-runs ended it before every target was reached. Do not compare these numbers with a complete result.\n\
             From 30 min to 2 h, ward ran 2 times; the values below are over both runs.\n\
             \n\
             census(ward)             12.2 beds\n\
             full(ward)               yes at 2 h\n\
             rate(ward) [shift=late]  3.6 beds per hour\n\
             state_shares(bed)        50 %\n\
             \n\
             Not reported: census(hall): no such place.\n\
             \n\
             The precision asked for, rate(ward) late to ± 5 %, was not reached in 2 runs.\n\
             census(ward): no value in 1 of 2 runs; the value is over the others.\n\
             full(ward): no error bar: a yes or no has no interval.\n\
             rate(ward): an accuracy statement this build cannot read (`later`).\n\
             \n\
             Each value with its ±, the seeds and the notes on accuracy: --details\n"
        );
        let full = run(&response, &registry, Detail::Full);
        assert!(
            full.ends_with(
                "\nDetails\n\
                 ward · 2 runs · seeds 3..4 · 30 min to 2 h · --max-runs ended it before every target was reached\n\
                 \n\
                 census(ward)             12.2 beds\n\
                 full(ward)               yes at 2 h\n\
                 rate(ward) [shift=late]  3.6 beds/h\n\
                 state_shares(bed)        50 %\n\
                 \n\
                 Values without ± were the same in both runs.\n\
                 Target: rate(ward) late to ± 5 %, not reached in 2 runs.\n\
                 census(ward): undefined in 1 of 2 runs; the value is over the others.\n\
                 full(ward): no error bound (flag).\n\
                 rate(ward): an accuracy statement this build cannot read (`later`).\n\
                 \n\
                 Every digit: --format json\n"
            ),
            "{full}"
        );
    }

    /// A result of the first line over `runs` runs, its output `delivered` and
    /// `throughput` with the accuracy `output`, and its WIP with the accuracy `wip`.
    fn line_result(runs: usize, seeds: &str, output: &str, wip: &str) -> ResultDocument {
        let run = r#"{"complete": true, "stop_reason": "horizon", "end_time": "8h", "events": 0, "records": 0}"#;
        let json = format!(
            r#"{{"format": "taktsim-result/1", "complete": true, "stop_reason": "horizon",
              "provenance": {{"engine": "e", "engine_version": "1", "package": "p", "package_version": "1",
                "model_hash": "{hash}", "system_hash": "{hash}", "platform": "x", "seeds": {seeds}}},
              "runs": [{runs}],
              "metrics": [
                {{"name": "delivered(sink)", "unit": "items", "over": {{"from": "0s", "to": "8h"}},
                 "values": [{{"value": 438, "accuracy": [{output}]}}]}},
                {{"name": "throughput(sink)", "unit": "items/s", "over": {{"from": "0s", "to": "8h"}},
                 "values": [{{"value": 0.015208, "accuracy": [{output}]}}]}},
                {{"name": "wip()", "unit": "items", "over": {{"from": "0s", "to": "8h"}},
                 "values": [{{"value": 2.3, "accuracy": [{wip}]}}]}}],
              "unreported": []}}"#,
            hash = "0".repeat(64),
            runs = vec![run; runs].join(", "),
        );
        decode_str(&json, Format::Json).unwrap()
    }

    fn response_of(result: ResultDocument, warnings: Vec<Diagnostic>) -> RunResponse {
        RunResponse {
            model_name: "first-line".to_owned(),
            text: result.to_text(),
            result,
            reused: false,
            runs_reused: 0,
            runs_kept: 0,
            traces_missing: 0,
            warnings,
            ended: Ended::Complete,
            progress: None,
            traces_kept_anyway: 0,
            more_seeds: vec!["--seed".to_owned(), "1..20".to_owned()],
        }
    }

    /// The answer says how sure its own values are: output that was the same in every
    /// run is not "to within the ±" because another value has an interval.
    #[test]
    fn the_answer_says_how_sure_its_own_values_are() {
        let registry = taktsim_components::standard().unwrap();
        let same = r#"{"kind": "none", "reason": "no_variation_observed", "detail": "d"}"#;
        let sampling = r#"{"kind": "sampling", "interval": {"mean": 2.3, "half_width": 0.2, "std_dev": 0.3, "replications": 3, "level": 0.95}}"#;
        let result = line_result(3, "[1, 2, 3]", same, sampling);
        let text = run(&response_of(result, vec![]), &registry, Detail::Plain);
        assert!(
            text.starts_with(
                "In 8 h, first-line made 438 parts, 54.7 parts per hour. It was the same in all 3 runs.\n"
            ),
            "{text}"
        );
        let result = line_result(3, "[1, 2, 3]", sampling, same);
        let text = run(&response_of(result, vec![]), &registry, Detail::Plain);
        assert!(
            text.contains("That is the average of 3 runs, 95 % sure to within the ±.\n"),
            "{text}"
        );
    }

    /// A model that draws no random numbers says so once, in the answer: the seed it
    /// was given and did not use is not said again, and `--details` gives the warning's
    /// own words. The closing line names what the details add, with no seed to show.
    #[test]
    fn a_model_that_draws_nothing_says_it_once() {
        let registry = taktsim_components::standard().unwrap();
        let exact = r#"{"kind": "none", "reason": "no_random_draws", "detail": "d"}"#;
        let unused = Diagnostic::warning(
            "run.seed_unused",
            "this model draws nothing, so the seed 7 from --seed is not used",
        );
        assert!(run_says(&unused));
        let response = response_of(line_result(1, "[]", exact, exact), vec![unused]);
        let plain = run(&response, &registry, Detail::Plain);
        assert_eq!(
            plain.matches("draws no random numbers").count(),
            1,
            "{plain}"
        );
        assert!(!plain.contains("seed 7"), "{plain}");
        assert!(
            plain.ends_with(
                "\nEach value as the JSON document names it, and the notes on accuracy: --details\n"
            ),
            "{plain}"
        );
        assert!(!plain.contains("The seed and"), "{plain}");
        let full = run(&response, &registry, Detail::Full);
        assert!(
            full.contains("This model draws nothing, so the seed 7 from --seed is not used.\n"),
            "{full}"
        );
        // The same model with no warning still says it, from its values.
        let quiet = response_of(line_result(1, "[]", exact, exact), vec![]);
        assert!(run(&quiet, &registry, Detail::Plain).contains(EXACT));
    }
}
