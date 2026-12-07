//! A result for a person (#72): what ran, what came out, how sure it is, and where
//! the full numbers are.
//!
//! Rounding happens here and nowhere else: the document, the store and
//! `--format json` keep every digit. The sections come from the metric names, their
//! labels and units, the registry's KPI words and the states its types declare, so
//! no component id or type is named here; a metric this view has no place for is
//! still printed, as it is named.

use std::fmt::Write as _;

use taktsim_components::{Domain, Kpi, Registry};
use taktsim_run::{
    AccuracyKind, Metric, MetricValue, Over, ResultDocument, RunResponse, SamplingInterval, Scalar,
    WarmUpReport,
};
use taktsim_units::{Ratio, SimDuration};

use crate::render::ended_text;

/// The label of a state share's state.
const STATE: &str = "state";
/// The label of a lead time's statistic.
const STATISTIC: &str = "statistic";
/// What to run for an error bar.
const SEEDS_HINT: &str = "--seed 1..20";
/// What a table of states is headed by when no one type declares its states.
const ANY_TYPE: &str = "Resource";
/// The lead-time statistics a person asks for first, and how each is said.
const LEAD_TIME_WORDS: [(&str, &str); 3] =
    [("mean", "mean"), ("p50", "median"), ("p90", "90 % within")];
/// Nanoseconds in a second, a minute and an hour.
const SECOND: u64 = 1_000_000_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
/// The most decimal places a number is shown with, either way.
const MAX_DECIMALS: i32 = 12;

/// One of the result document's own counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Count {
    Created,
    Delivered,
    Scrapped,
    Consumed,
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
            "items_alive" => Some(Self::Alive),
            _ => None,
        }
    }
}

/// What a metric is, by the word before its parenthesis.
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
    /// Said by another section: what was created, what is left inside (in the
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
        Word::Count(Count::Created | Count::Alive) | Word::Kpi(Kpi::AwaitingRelease) => {
            Section::Elsewhere
        }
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
    section: Section,
}

impl<'a> Row<'a> {
    fn of(metric: &'a Metric, kpis: &[(&str, Kpi)]) -> Self {
        let name = metric.name.as_str();
        let (word, arg) = match name.strip_suffix(')').and_then(|n| n.split_once('(')) {
            Some((word, arg)) => (word, Some(arg)),
            None => (name, None),
        };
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
            section,
        }
    }

    /// The component it is about, if it names one.
    fn place(&self) -> Option<&'a str> {
        self.arg.filter(|arg| !arg.is_empty())
    }
}

/// A result for a person; `registry` gives the KPI words and the types' states.
pub(crate) fn result_text<D: Domain>(response: &RunResponse, registry: &Registry<D>) -> String {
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
        format!(
            "partial: these numbers must not be compared with a complete result ({})\n",
            result.stop_reason
        )
    };
    text.push_str(&summary(response));
    section(
        &mut text,
        &aligned(&facts(&rows, &stated, result.warm_up.as_ref())),
    );
    // The tables first, then the sentences of the types with two states.
    let (tables, sentences): (Vec<&Group<'_>>, Vec<&Group<'_>>) =
        groups.iter().partition(|g| g.is_table());
    for group in tables {
        section(&mut text, &group.text());
    }
    let sentences: String = sentences.iter().map(|g| g.text()).collect();
    section(&mut text, &sentences);
    section(&mut text, &oee_table(&rows));
    for table in shift_tables(result, &rows) {
        section(&mut text, &table);
    }
    let mut unreported = String::new();
    for missing in &result.unreported {
        let _ = writeln!(
            unreported,
            "Not reported: {} ({})",
            missing.observable, missing.reason
        );
    }
    section(&mut text, &unreported);
    let mut closing = String::new();
    for note in notes(result, &rows) {
        let _ = writeln!(closing, "{note}");
    }
    closing.push_str(&details(result));
    section(&mut text, &closing);
    text
}

/// A column of a shift table: a metric, one of its rows by its labels, and its head.
type Column<'a> = (
    &'a str,
    Option<&'a std::collections::BTreeMap<String, String>>,
    String,
);

/// One table per calendar (ADR-0037 §8): a row per shift, with its number, name and
/// local date, and the values of the observables the model declares, or the
/// throughput of each Sink if it declares none. A labelled row of a metric is a
/// column of its own.
fn shift_tables(result: &ResultDocument, rows: &[Row<'_>]) -> Vec<String> {
    let Some(shifts) = &result.shifts else {
        return Vec::new();
    };
    let declared: Vec<&str> = rows
        .iter()
        .filter(|row| !row.metric.observables.is_empty())
        .map(|row| row.metric.name.as_str())
        .collect();
    let names: Vec<&str> = if declared.is_empty() {
        rows.iter()
            .filter(|row| row.section == Section::Output)
            .map(|row| row.metric.name.as_str())
            .collect()
    } else {
        declared
    };
    // The columns: a metric and one of its rows, by the labels the run gave it.
    let columns: Vec<Column<'_>> = names
        .iter()
        .filter_map(|name| result.metrics.iter().find(|m| m.name == *name))
        .flat_map(|metric| {
            metric.values.iter().map(move |value| {
                let words: Vec<&str> = value
                    .labels
                    .iter()
                    .flatten()
                    .filter(|(key, _)| key.as_str() != "resource")
                    .map(|(_, word)| word.as_str())
                    .collect();
                let head = if words.is_empty() {
                    metric.name.clone()
                } else {
                    format!("{} {}", metric.name, words.join(" "))
                };
                (metric.name.as_str(), value.labels.as_ref(), head)
            })
        })
        .collect();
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
                    .chain(columns.iter().map(|(_, _, head)| head.clone()))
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
                row.extend(columns.iter().map(|(name, labels, _)| {
                    shift
                        .metrics
                        .iter()
                        .find(|m| m.name == *name)
                        .and_then(|m| {
                            m.values
                                .iter()
                                .find(|v| v.labels.as_ref() == *labels)
                                .map(|v| value_text(m, v))
                        })
                        .unwrap_or_else(|| "–".to_owned())
                }));
                table.push(row);
            }
            format!("Shifts of {calendar}\n{}", table_text(&table))
        })
        .collect()
}

/// Rows of cells, the first column to the left and the rest to the right.
fn table_text(table: &[Vec<String>]) -> String {
    let columns = table.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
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
            if col == 0 {
                let _ = write!(line, "{cell:<width$}");
            } else if col < 3 {
                let _ = write!(line, "  {cell:<width$}");
            } else {
                let _ = write!(line, "  {cell:>width$}");
            }
        }
        let _ = writeln!(text, "{}", line.trim_end());
    }
    text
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
    let runs = match result.runs.len() {
        1 => "1 run".to_owned(),
        n => format!("{n} runs"),
    };
    let spent = response.progress.and_then(|p| p.spent);
    format!(
        "{} · {runs} · {} · {} · {}\n",
        response.model_name,
        seeds_text(&result.provenance.seeds),
        window_text(result),
        ended_text(response.ended, spent)
    )
}

/// The seeds, as a person would type them.
fn seeds_text(seeds: &[u64]) -> String {
    let contiguous = seeds
        .windows(2)
        .all(|pair| pair[0].checked_add(1) == Some(pair[1]));
    match seeds {
        [] => "no random numbers".to_owned(),
        [one] => format!("seed {one}"),
        [first, .., last] if contiguous => format!("seeds {first}..{last}"),
        few if few.len() <= 6 => {
            let list: Vec<String> = few.iter().map(u64::to_string).collect();
            format!("seeds {}", list.join(", "))
        }
        [first, .., last] => format!("{} seeds from {first} to {last}", seeds.len()),
    }
}

/// The time the numbers are over: the first metric's window, or where the first run
/// ended.
fn window_text(result: &ResultDocument) -> String {
    let over = result
        .metrics
        .iter()
        .map(|m| m.over)
        .find_map(|over| match over {
            Over::Window { from, to } => Some((from, to)),
            Over::At { .. } => None,
        });
    match (over, result.runs.first()) {
        (Some((from, to)), _) if from == SimDuration::ZERO => duration_plain(to),
        (Some((from, to)), _) => format!("{} to {}", duration_plain(from), duration_plain(to)),
        (None, Some(run)) => duration_plain(run.end_time),
        (None, None) => "no time".to_owned(),
    }
}

/// The labelled lines: the warm-up left out, output, lead time, WIP and the rest.
fn facts(
    rows: &[Row<'_>],
    stated: &[&str],
    warm_up: Option<&WarmUpReport>,
) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    if let Some(warm_up) = warm_up {
        lines.push(("Warm-up".to_owned(), warm_up_text(warm_up)));
    }
    output(rows, &mut lines);
    lost(rows, Section::Scrapped, "Scrapped", &mut lines);
    lost(rows, Section::Consumed, "Consumed", &mut lines);
    inspected(rows, &mut lines);
    lead_times(rows, &mut lines);
    occupancy(rows, stated, &mut lines);
    utilization(rows, stated, &mut lines);
    setups(rows, &mut lines);
    variants(rows, &mut lines);
    others(rows, &mut lines);
    lines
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
fn whole(metric: &Metric) -> Option<&MetricValue> {
    metric.values.iter().find(|v| {
        v.labels
            .as_ref()
            .is_none_or(std::collections::BTreeMap::is_empty)
    })
}

/// The value of label `key`, if it has one.
fn label<'a>(value: &'a MetricValue, key: &str) -> Option<&'a str> {
    value
        .labels
        .as_ref()
        .and_then(|labels| labels.get(key))
        .map(String::as_str)
}

/// `438 items delivered · 54.8 items/h`, for each place items leave.
fn output(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
    let rates = in_section(rows, Section::Output);
    let counts = in_section(rows, Section::Delivered);
    let mut places: Vec<Option<&str>> = Vec::new();
    for row in rates.iter().chain(&counts) {
        if !places.contains(&row.place()) {
            places.push(row.place());
        }
    }
    let several = places.len() > 1;
    for place in places {
        let rate_row = rates.iter().find(|row| row.place() == place);
        // A count over another window than the rate, such as the whole run beside a
        // rate after the warm-up, would mix the two (ADR-0026 §5): the rate alone.
        let count = counts
            .iter()
            .find(|row| row.place() == place)
            .filter(|row| rate_row.is_none_or(|rate| rate.metric.over == row.metric.over))
            .and_then(|row| whole(row.metric).map(|v| (row, v)))
            .map(|(row, v)| format!("{} delivered", value_text(row.metric, v)));
        let rate = rate_row.and_then(|row| whole(row.metric).map(|v| value_text(row.metric, v)));
        let parts: Vec<String> = [count, rate].into_iter().flatten().collect();
        if !parts.is_empty() {
            lines.push((labelled("Output", place, several), parts.join(" · ")));
        }
    }
}

/// Items scrapped or consumed, where any were.
fn lost(rows: &[Row<'_>], wanted: Section, label: &str, lines: &mut Vec<(String, String)>) {
    let parts: Vec<String> = in_section(rows, wanted)
        .iter()
        .filter_map(|row| {
            let value = whole(row.metric)?;
            let any = value.value.as_f64().is_some_and(|x| x != 0.0);
            any.then(|| {
                let amount = value_text(row.metric, value);
                row.place()
                    .map_or_else(|| amount.clone(), |place| format!("{place} {amount}"))
            })
        })
        .collect();
    if !parts.is_empty() {
        lines.push((label.to_owned(), parts.join(" · ")));
    }
}

/// `qc 1 180 outcomes: passed 93 % · rework 5 % · scrap 2 %`, a line per Inspection
/// (ADR-0035 §8).
fn inspected(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
    let shares = in_section(rows, Section::OutcomeShares);
    for row in in_section(rows, Section::Inspected) {
        let Some(total) = whole(row.metric) else {
            continue;
        };
        let mut text = value_text(row.metric, total);
        if let Some(place) = row.place() {
            text = format!("{place} {text}");
        }
        let parts: Vec<String> = shares
            .iter()
            .filter(|share| share.place() == row.place())
            .flat_map(|share| share.metric.values.iter())
            .filter_map(|value| {
                label(value, "outcome").map(|outcome| format!("{outcome} {}", share_text(value)))
            })
            .collect();
        if !parts.is_empty() {
            text = format!("{text}: {}", parts.join(" · "));
        }
        lines.push(("Inspected".to_owned(), text));
    }
}

/// A row per resource with an OEE: its three factors and their product, `–` where
/// one is undefined, then which factor is lowest, the one that costs most (ADR-0039
/// §5).
fn oee_table(rows: &[Row<'_>]) -> String {
    const FACTORS: [&str; 4] = ["availability", "performance", "quality", "oee"];
    let oee = in_section(rows, Section::Oee);
    if oee.is_empty() {
        return String::new();
    }
    let mut table: Vec<Vec<String>> = vec![
        std::iter::once("OEE".to_owned())
            .chain(FACTORS.iter().map(|f| (*f).to_owned()))
            .collect(),
    ];
    // The one factor that costs most on the line: the lowest of every resource's three.
    let mut lowest: Option<(f64, String)> = None;
    for row in &oee {
        let value_of = |factor: &str| {
            row.metric
                .values
                .iter()
                .find(|value| label(value, "factor") == Some(factor))
        };
        let mut line = vec![row.place().unwrap_or("").to_owned()];
        line.extend(FACTORS.iter().map(|factor| {
            value_of(factor).map_or_else(|| "–".to_owned(), |v| value_text(row.metric, v))
        }));
        table.push(line);
        for factor in &FACTORS[..3] {
            let Some(value) = value_of(factor) else {
                continue;
            };
            let (Some(x), Some(place)) = (value.value.as_f64(), row.place()) else {
                continue;
            };
            if lowest.as_ref().is_none_or(|(least, _)| x < *least) {
                let text = value_text(row.metric, value);
                lowest = Some((x, format!("{factor} of {place}, {text}")));
            }
        }
    }
    let widths: Vec<usize> = (0..=FACTORS.len())
        .map(|col| {
            table
                .iter()
                .filter_map(|line| line.get(col))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut text = String::new();
    for line in &table {
        let mut out = String::new();
        for (col, (cell, width)) in line.iter().zip(&widths).enumerate() {
            if col == 0 {
                let _ = write!(out, "{cell:<width$}");
            } else {
                let _ = write!(out, "  {cell:>width$}");
            }
        }
        let _ = writeln!(text, "{}", out.trim_end());
    }
    if let Some((_, lowest)) = lowest {
        let _ = writeln!(text, "Lowest factor: {lowest}");
    }
    text
}

/// `weld 6 % of planned time, 14 changeovers`: each resource with a setup share above
/// zero or a setup (ADR-0039 §7).
fn setups(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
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
                share_text(share)
            );
            if let Some((metric, value)) = count {
                let _ = write!(text, ", {}", value_text(metric, value));
            }
            Some(text)
        })
        .collect();
    if !parts.is_empty() {
        lines.push(("Setup share".to_owned(), parts.join(" · ")));
    }
}

/// `mean 2 min 30 s · median 1 min 35 s · 90 % within 5 min 14 s`, for each place
/// and each set of other labels.
fn lead_times(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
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
            let mut parts: Vec<String> = LEAD_TIME_WORDS
                .iter()
                .filter_map(|(statistic, said)| {
                    values
                        .iter()
                        .find(|v| label(v, STATISTIC) == Some(statistic))
                        .map(|v| format!("{said} {}", value_text(row.metric, v)))
                })
                .collect();
            if parts.is_empty() {
                parts = values
                    .iter()
                    .map(|v| {
                        let statistic = label(v, STATISTIC).unwrap_or("value");
                        format!("{statistic} {}", value_text(row.metric, v))
                    })
                    .collect();
            }
            let mut name = labelled("Lead time", row.place(), several);
            if !rest.is_empty() {
                let _ = write!(name, " ({rest})");
            }
            lines.push((name, parts.join(" · ")));
        }
    }
}

/// `2.3 items in the system on average (buffer 0.9)`: the places that have no table
/// of states in the parenthesis, since a table already says what its rows hold.
fn occupancy(rows: &[Row<'_>], stated: &[&str], lines: &mut Vec<(String, String)>) {
    let wip = in_section(rows, Section::Wip);
    let mut words: Vec<&str> = Vec::new();
    for row in &wip {
        if !words.contains(&row.word) {
            words.push(row.word);
        }
    }
    let several_words = words.len() > 1;
    for word in words {
        let of_word: Vec<&&Row<'_>> = wip.iter().filter(|row| row.word == word).collect();
        let system = of_word
            .iter()
            .find(|row| row.place().is_none())
            .and_then(|row| whole(row.metric).map(|v| value_text(row.metric, v)));
        let places: Vec<(&str, &Metric, &MetricValue)> = of_word
            .iter()
            .filter_map(|row| {
                let place = row.place().filter(|place| !stated.contains(place))?;
                whole(row.metric).map(|v| (place, row.metric, v))
            })
            .collect();
        let label = if several_words {
            format!("WIP ({word})")
        } else {
            "WIP".to_owned()
        };
        let text = match system {
            Some(system) if places.is_empty() => format!("{system} in the system on average"),
            Some(system) => {
                let parts: Vec<String> = places
                    .iter()
                    .map(|(place, metric, v)| format!("{place} {}", bare_text(metric, v)))
                    .collect();
                format!("{system} in the system on average ({})", parts.join(" · "))
            }
            None if places.is_empty() => continue,
            None => {
                let parts: Vec<String> = places
                    .iter()
                    .map(|(place, metric, v)| format!("{place} {}", value_text(metric, v)))
                    .collect();
                format!("{} on average", parts.join(" · "))
            }
        };
        lines.push((label, text));
    }
}

/// The utilization of each resource without a table of states.
fn utilization(rows: &[Row<'_>], stated: &[&str], lines: &mut Vec<(String, String)>) {
    let parts: Vec<String> = in_section(rows, Section::Utilization)
        .iter()
        .filter_map(|row| {
            let place = row.place().filter(|place| !stated.contains(place))?;
            whole(row.metric).map(|v| format!("{place} {}", value_text(row.metric, v)))
        })
        .collect();
    if !parts.is_empty() {
        lines.push(("Utilization".to_owned(), parts.join(" · ")));
    }
}

/// `basic 42.9 items/h · premium 10.8 items/h`: the output by each label it has.
fn variants(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
    let outputs = in_section(rows, Section::Output);
    let several = outputs.len() > 1;
    for row in outputs {
        let mut by: Vec<(String, Vec<String>)> = Vec::new();
        for value in &row.metric.values {
            let Some(labels) = value.labels.as_ref().filter(|l| !l.is_empty()) else {
                continue;
            };
            let key: Vec<&str> = labels.keys().map(String::as_str).collect();
            let key = key.join("/");
            let name: Vec<&str> = labels.values().map(String::as_str).collect();
            let part = format!("{} {}", name.join("/"), value_text(row.metric, value));
            match by.iter_mut().find(|(k, _)| *k == key) {
                Some((_, parts)) => parts.push(part),
                None => by.push((key, vec![part])),
            }
        }
        for (key, parts) in by {
            lines.push((
                labelled(&format!("By {key}"), row.place(), several),
                parts.join(" · "),
            ));
        }
    }
}

/// Every metric this view has no place for, as it is named.
fn others(rows: &[Row<'_>], lines: &mut Vec<(String, String)>) {
    for row in in_section(rows, Section::Other) {
        for value in &row.metric.values {
            let mut name = row.metric.name.clone();
            if let Some(labels) = value.labels.as_ref().filter(|l| !l.is_empty()) {
                let parts: Vec<String> = labels.iter().map(|(k, v)| format!("{k}={v}")).collect();
                let _ = write!(name, " [{}]", parts.join(", "));
            }
            let mut text = value_text(row.metric, value);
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
            _ => ANY_TYPE.to_owned(),
        };
        groups.push(Group {
            title,
            states,
            members: vec![member],
        });
    }
    groups
}

/// The states a `state_shares` row may leave out of its type's (ADR-0041 §5, §8).
const UNREACHABLE: [&str; 3] = ["off", "stopped", "planned_stop"];

/// Whether a value is anything but a plain zero.
fn nonzero(value: &MetricValue) -> bool {
    value.value.as_f64().is_none_or(|x| x != 0.0) || half_width(value).is_some()
}

impl Group<'_> {
    /// The value of `state` for `values`.
    fn value<'v>(values: &'v [MetricValue], state: &str) -> Option<&'v MetricValue> {
        values.iter().find(|v| label(v, STATE) == Some(state))
    }

    /// Whether it is shown as a table: a type with more than two states.
    fn is_table(&self) -> bool {
        self.states.len() > 2
    }

    /// A table of states in percent with `–` for zero, without the states no one
    /// was in; a type with two states, such as a creator that waits or is blocked,
    /// gets a sentence for each state after its first instead.
    fn text(&self) -> String {
        let mut text = String::new();
        if !self.is_table() {
            for (resource, values) in &self.members {
                for state in self.states.iter().skip(1) {
                    if let Some(v) = Self::value(values, state).filter(|v| nonzero(v)) {
                        let _ = writeln!(text, "{resource} {state} {} of the time", share_text(v));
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
                    .map_or_else(|| "–".to_owned(), share_text)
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

/// A share in percent, whatever its unit says.
fn share_text(value: &MetricValue) -> String {
    match value.value.as_f64().map(|x| Ratio::from_percent(x * 100.0)) {
        Some(Ok(share)) => percent(
            share,
            half_width(value).and_then(|h| Ratio::from_percent(h * 100.0).ok()),
        ),
        Some(Err(_)) | None => scalar_text(value),
    }
}

/// The accuracy statement, once: what `±` means or how to get one, whether each
/// target was reached, and what else limits a number.
fn notes(result: &ResultDocument, rows: &[Row<'_>]) -> Vec<String> {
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
            | Section::Wip
            | Section::Utilization
            | Section::States
            | Section::Inspected
            | Section::OutcomeShares
            | Section::Oee
            | Section::SetupShare
            | Section::Setups
            | Section::Elsewhere
            | Section::Other => row.metric.name.clone(),
        };
        for value in &row.metric.values {
            for statement in &value.accuracy {
                let (list, note) = match &statement.kind {
                    AccuracyKind::Sampling(interval) => (&mut first, sampling_note(interval)),
                    AccuracyKind::None { reason, .. } => match reason.as_str() {
                        "single_replication" => (
                            &mut first,
                            format!("One run, so no error bar. For one: {SEEDS_HINT}"),
                        ),
                        "no_random_draws" => (
                            &mut first,
                            "Exact: the model draws no random numbers, so every seed gives \
                             these numbers."
                                .to_owned(),
                        ),
                        "no_variation_observed" => (
                            &mut same,
                            format!("Values without ± were the same in all {runs} runs."),
                        ),
                        other => (&mut caveats, format!("{name}: no error bound ({other}).")),
                    },
                    AccuracyKind::Censored { units_inside, .. } if row.section == Section::Oee => (
                        &mut caveats,
                        unjudged_note(row.place().unwrap_or(""), *units_inside, runs),
                    ),
                    AccuracyKind::Censored { units_inside, .. } => {
                        (&mut caveats, censored_note(&name, *units_inside, runs))
                    }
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
    if result
        .warm_up
        .as_ref()
        .and_then(|w| w.mser5.as_ref())
        .and_then(|m| m.at_search_limit)
        == Some(true)
    {
        caveats.push(
            "MSER-5 stopped at half the run, so the warm-up may be longer than it could see: \
             try a longer horizon."
                .to_owned(),
        );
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
    let level = trimmed(interval.level * 100.0);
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

/// A precision target and whether it was reached.
fn target_note(
    metric: &Metric,
    value: &MetricValue,
    relative: f64,
    reached: Option<bool>,
    runs: usize,
) -> String {
    let mut name = metric.name.clone();
    if let Some(labels) = value.labels.as_ref().filter(|l| !l.is_empty()) {
        let parts: Vec<&str> = labels.values().map(String::as_str).collect();
        let _ = write!(name, " {}", parts.join("/"));
    }
    let target = trimmed(relative * 100.0);
    let runs = match runs {
        1 => "1 run".to_owned(),
        n => format!("{n} runs"),
    };
    let outcome = match reached {
        Some(true) => format!("reached with {runs}"),
        Some(false) => format!("not reached in {runs}"),
        None => "stated, with nothing to judge it on".to_owned(),
    };
    format!("Target: {name} to ± {target} %, {outcome}.")
}

/// What a station's quality leaves out: its cycles on units that no inspection has
/// judged yet (ADR-0039 §4).
fn unjudged_note(place: &str, units: f64, runs: usize) -> String {
    let count = number_plain(units);
    if runs == 1 {
        let items = if count == "1" { "item" } else { "items" };
        format!("Quality of {place} leaves out the {count} {items} not yet inspected at the end.")
    } else {
        format!(
            "Quality of {place} leaves out the items not yet inspected at the end: {count} per \
             run on average."
        )
    }
}

/// What a lead time leaves out.
fn censored_note(name: &str, units_inside: f64, runs: usize) -> String {
    let count = number_plain(units_inside);
    if runs == 1 {
        let items = if count == "1" { "item" } else { "items" };
        format!("{name} leaves out the {count} {items} still inside at the end.")
    } else {
        format!("{name} leaves out the items still inside at the end: {count} per run on average.")
    }
}

/// Where the full numbers are, and the result's id in full on a line of its own, so
/// a reader can copy it into `trace query` or `store show`: a run's when there is
/// one, else the experiment's.
fn details(result: &ResultDocument) -> String {
    let run = match result.runs.as_slice() {
        [one] => one.run_id.as_ref().map(|id| format!("Run id: {id}")),
        _ => None,
    };
    let id = run.or_else(|| {
        result
            .experiment_id
            .as_ref()
            .map(|id| format!("Experiment id: {id}"))
    });
    match id {
        Some(id) => format!("Details: --format json\n{id}\n"),
        None => "Details: --format json\n".to_owned(),
    }
}

/// A hash with its first eight hex digits and `…`; a prefix such as `exp-` is kept.
/// For a fingerprint the reader compares, never for an id they pass on: those are
/// printed in full.
pub(crate) fn short(id: &str) -> String {
    let start = id.rfind('-').map_or(0, |dash| dash + 1);
    match id.get(..start + 8) {
        Some(head) if head.len() < id.len() => format!("{head}…"),
        Some(_) | None => id.to_owned(),
    }
}

/// The half-width of a value's interval, if it has one above zero.
fn half_width(value: &MetricValue) -> Option<f64> {
    value
        .accuracy
        .iter()
        .find_map(|statement| match &statement.kind {
            AccuracyKind::Sampling(interval)
                if interval.half_width > 0.0 && interval.half_width.is_finite() =>
            {
                Some(interval.half_width)
            }
            AccuracyKind::Sampling(_)
            | AccuracyKind::None { .. }
            | AccuracyKind::Censored { .. }
            | AccuracyKind::PartlyUndefined { .. }
            | AccuracyKind::IdealTimeNotStated { .. }
            | AccuracyKind::Unknown { .. } => None,
        })
}

/// A value with its unit, rounded for a person: a share in percent, a time in the
/// largest sensible unit, a rate per hour, and an error bar where there is one.
fn value_text(metric: &Metric, value: &MetricValue) -> String {
    let unit = metric.unit.as_str();
    let Some(x) = value.value.as_f64() else {
        return scalar_text(value);
    };
    let hw = half_width(value);
    if unit == "share" {
        return share_text(value);
    }
    if unit == "s"
        && let Ok(time) = SimDuration::from_secs_f64(x)
    {
        let hw = hw.and_then(|h| SimDuration::from_secs_f64(h).ok());
        return duration(time, hw);
    }
    if let Some(per) = unit.strip_suffix("/s") {
        return format!("{} {per}/h", number(x * 3600.0, hw.map(|h| h * 3600.0)));
    }
    let amount = match value.value {
        Scalar::Integer(n) => n.to_string(),
        Scalar::Number(_) | Scalar::Flag(_) => number(x, hw),
    };
    match unit {
        "" | "1" => amount,
        unit => format!("{amount} {unit}"),
    }
}

/// A value without its unit where the unit is a plain word, such as `items`.
fn bare_text(metric: &Metric, value: &MetricValue) -> String {
    let text = value_text(metric, value);
    text.strip_suffix(&format!(" {}", metric.unit))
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

/// The decimal places that show `half_width` to one significant digit, two if that
/// digit would be a 1: `0.96` → 1 (`1.0`), `14.05` → 0 (`14`), `61.8` → -1 (`60`).
/// Read from Rust's own decimal rendering, so no platform math is involved.
pub(crate) fn decimals_for(half_width: f64) -> Option<i32> {
    let text = format!("{half_width:.1e}");
    let (mantissa, exponent) = text.split_once('e')?;
    let mantissa: f64 = mantissa.parse().ok()?;
    let exponent: i32 = exponent.parse().ok()?;
    let decimals = if mantissa < 2.0 {
        1 - exponent
    } else {
        -exponent
    };
    Some(decimals.clamp(-MAX_DECIMALS, MAX_DECIMALS))
}

/// `x` with `decimals` places; a negative count rounds to tens, hundreds and so on.
fn fixed(x: f64, decimals: i32) -> String {
    let text = if let Ok(places) = usize::try_from(decimals) {
        format!("{x:.places$}")
    } else {
        let mut step = 1.0_f64;
        for _ in 0..decimals.unsigned_abs() {
            step *= 10.0;
        }
        format!("{:.0}", (x / step).round() * step)
    };
    // No `-0` for a small negative number.
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
        Some(_) | None => text,
    }
}

/// A number without an error bar: whole from 100, one decimal from 1, otherwise one
/// significant digit, two if that digit would be a 1 (`0.9`, `0.012`).
pub(crate) fn number_plain(x: f64) -> String {
    let size = x.abs();
    if size == 0.0 {
        return "0".to_owned();
    }
    if !x.is_finite() {
        return x.to_string();
    }
    let text = if size >= 100.0 {
        fixed(x, 0)
    } else if size >= 1.0 {
        fixed(x, 1)
    } else {
        fixed(x, decimals_for(size).map_or(2, |d| d.max(0)))
    };
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

/// A number, with `± half_width` rounded to it if there is one.
pub(crate) fn number(x: f64, half_width: Option<f64>) -> String {
    match half_width.and_then(|h| decimals_for(h).map(|d| (h, d))) {
        Some((h, d)) => format!("{} ± {}", fixed(x, d), fixed(h, d)),
        None => number_plain(x),
    }
}

/// `x` with up to six decimals and no trailing zeros: `95`, `0.1`.
fn trimmed(x: f64) -> String {
    let text = format!("{x:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A share in whole percent, `<1 %` and `>99 %` near the ends, or with an error bar.
fn percent(share: Ratio, half_width: Option<Ratio>) -> String {
    let p = share.as_percent();
    match half_width
        .map(Ratio::as_percent)
        .and_then(|h| decimals_for(h).map(|d| (h, d)))
    {
        Some((h, d)) => format!("{} ± {} %", fixed(p, d), fixed(h, d)),
        None if p == 0.0 => "0 %".to_owned(),
        None if p < 1.0 => "<1 %".to_owned(),
        None if p > 99.0 && p < 100.0 => ">99 %".to_owned(),
        None => format!("{} %", fixed(p, 0)),
    }
}

/// `n` rounded to a multiple of `step`, half up.
fn round_to(n: u64, step: u64) -> u64 {
    let rest = n % step;
    let down = n - rest;
    if rest >= step - rest {
        down.saturating_add(step)
    } else {
        down
    }
}

/// The step, in nanoseconds, of `decimals` places of a second.
fn step_of(decimals: i32) -> u64 {
    let exponent = u32::try_from(9 - decimals.clamp(-9, 9)).unwrap_or(0);
    10_u64.checked_pow(exponent).unwrap_or(1)
}

/// A time already rounded to `step` nanoseconds: `1 h 5 min`, `2 min 30 s`, `35 s`,
/// `1.3 s`.
fn compound(n: u64, step: u64) -> String {
    if n >= HOUR && step >= MINUTE {
        let minutes = round_to(n, MINUTE) / MINUTE;
        let (hours, minutes) = (minutes / 60, minutes % 60);
        return if minutes == 0 {
            format!("{hours} h")
        } else {
            format!("{hours} h {minutes} min")
        };
    }
    let seconds = |n: u64| {
        let places = (0..9_u8)
            .find(|&p| step >= step_of(i32::from(p)))
            .map_or(9, usize::from);
        let whole = n / SECOND;
        if places == 0 {
            return whole.to_string();
        }
        let fraction = format!("{:09}", n % SECOND);
        format!("{whole}.{}", fraction.get(..places).unwrap_or(&fraction))
    };
    // From an hour with a step under a minute, such as `1 h 0 min 30 s ± 2 s`: the
    // value keeps the seconds its error bar asks for, so the printed interval holds
    // the value the JSON states.
    if n >= HOUR {
        let (hours, rest) = (n / HOUR, n % HOUR);
        let (minutes, rest) = (rest / MINUTE, rest % MINUTE);
        return if rest == 0 && minutes == 0 {
            format!("{hours} h")
        } else if rest == 0 {
            format!("{hours} h {minutes} min")
        } else {
            format!("{hours} h {minutes} min {} s", seconds(rest))
        };
    }
    if n >= MINUTE {
        let rest = n % MINUTE;
        if rest == 0 {
            format!("{} min", n / MINUTE)
        } else {
            format!("{} min {} s", n / MINUTE, seconds(rest))
        }
    } else {
        format!("{} s", seconds(n))
    }
}

/// A time without an error bar: to the minute from an hour, to the second from ten
/// seconds, then a tenth of a second, then two significant digits.
fn duration_plain(time: SimDuration) -> String {
    let n = time.as_nanos();
    let step = if n == 0 {
        return "0 s".to_owned();
    } else if n >= HOUR {
        MINUTE
    } else if n >= 10 * SECOND {
        SECOND
    } else if n >= SECOND {
        SECOND / 10
    } else {
        // Two significant digits: one below the first.
        10_u64
            .checked_pow(n.ilog10().saturating_sub(1))
            .unwrap_or(1)
    };
    compound(round_to(n, step), step)
}

/// A time, with `± half_width` rounded to it if there is one.
fn duration(time: SimDuration, half_width: Option<SimDuration>) -> String {
    let rounded = half_width.filter(|h| *h > SimDuration::ZERO).and_then(|h| {
        let step = step_of(decimals_for(h.as_secs_f64())?);
        let h = round_to(h.as_nanos(), step);
        Some((h, step))
    });
    match rounded {
        Some((h, step)) => format!(
            "{} ± {}",
            compound(round_to(time.as_nanos(), step), step),
            compound(h, step)
        ),
        None => duration_plain(time),
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, decode_str};
    use taktsim_run::{Ended, Progress, Spent};

    use super::*;

    fn secs(x: f64) -> SimDuration {
        SimDuration::from_secs_f64(x).unwrap()
    }

    fn share(x: f64) -> Ratio {
        Ratio::from_percent(x).unwrap()
    }

    /// Each way a warm-up is said (ADR-0026 §5).
    #[test]
    fn the_warm_up_line_says_how_it_was_chosen() {
        use taktsim_run::Mser5Report;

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
            warm_up_text(&mser5(10, Some(0), 0.0)),
            "none found by MSER-5 in the mean WIP of the first 10 runs"
        );
        let mut pilot = mser5(10, Some(40), 17_280.0);
        if let Some(report) = pilot.mser5.as_mut() {
            report.pilot_seeds = Some((1..=10).map(|j| (1 << 52) + j).collect());
        }
        assert_eq!(
            warm_up_text(&pilot),
            "4 h 48 min, found by MSER-5 in the mean WIP of 10 extra runs, not counted; left out below"
        );
        assert_eq!(
            warm_up_text(&mser5(1, None, 1036.8)),
            "the whole run: 12 observations are too few for MSER-5, which needs 15"
        );
    }

    #[test]
    fn an_error_bar_sets_the_digits() {
        assert_eq!(decimals_for(0.96), Some(1));
        assert_eq!(decimals_for(14.05), Some(0));
        assert_eq!(decimals_for(61.8), Some(-1));
        assert_eq!(decimals_for(0.0999), Some(2));
        assert_eq!(decimals_for(1e-300), Some(MAX_DECIMALS));
        assert_eq!(number(436.7, Some(6.9)), "437 ± 7");
        assert_eq!(number(54.5875, Some(0.8627)), "54.6 ± 0.9");
        assert_eq!(number(2.1928, Some(0.1812)), "2.19 ± 0.18");
        assert_eq!(number(1234.0, Some(61.8)), "1230 ± 60");
        assert_eq!(fixed(-0.04, 1), "0.0");
        assert_eq!(fixed(-0.4, -1), "0");
    }

    #[test]
    fn a_number_without_an_error_bar_keeps_a_few_digits() {
        assert_eq!(number_plain(0.0), "0");
        assert_eq!(number_plain(438.0), "438");
        assert_eq!(number_plain(54.75), "54.8");
        assert_eq!(number_plain(2.0), "2");
        assert_eq!(number_plain(0.903), "0.9");
        assert_eq!(number_plain(0.0123), "0.012");
        assert_eq!(number_plain(-3.25), "-3.2");
        assert_eq!(number_plain(f64::NAN), "NaN");
        assert_eq!(trimmed(95.000_000_000_000_01), "95");
        assert_eq!(trimmed(0.1), "0.1");
    }

    #[test]
    fn shares_are_percent_with_the_ends_kept_honest() {
        assert_eq!(percent(share(60.83), None), "61 %");
        assert_eq!(percent(share(0.0), None), "0 %");
        assert_eq!(percent(share(0.4), None), "<1 %");
        assert_eq!(percent(share(99.6), None), ">99 %");
        assert_eq!(percent(share(100.0), None), "100 %");
        assert_eq!(percent(share(60.87), Some(share(0.96))), "60.9 ± 1.0 %");
        assert_eq!(percent(share(4.56), Some(share(1.23))), "4.6 ± 1.2 %");
    }

    #[test]
    fn times_are_in_the_largest_sensible_unit() {
        assert_eq!(duration_plain(secs(150.09)), "2 min 30 s");
        assert_eq!(duration_plain(secs(94.59)), "1 min 35 s");
        assert_eq!(duration_plain(secs(120.2)), "2 min");
        assert_eq!(duration_plain(secs(8.0 * 3600.0)), "8 h");
        assert_eq!(duration_plain(secs(3900.0)), "1 h 5 min");
        assert_eq!(duration_plain(secs(3599.7)), "1 h");
        assert_eq!(duration_plain(secs(46.36)), "46 s");
        assert_eq!(duration_plain(secs(1.25)), "1.3 s");
        assert_eq!(duration_plain(secs(0.0123)), "0.012 s");
        assert_eq!(duration_plain(SimDuration::from_nanos(7)), "0.000000007 s");
        assert_eq!(duration_plain(SimDuration::ZERO), "0 s");
        assert_eq!(
            duration(secs(144.95), Some(secs(14.05))),
            "2 min 25 s ± 14 s"
        );
        assert_eq!(
            duration(secs(260.85), Some(secs(61.79))),
            "4 min 20 s ± 1 min"
        );
        assert_eq!(duration(secs(12.34), Some(secs(0.5))), "12.3 s ± 0.5 s");
        assert_eq!(duration(secs(12.34), Some(SimDuration::ZERO)), "12 s");
        // From an hour, a value keeps the seconds its error bar asks for, so the
        // printed interval holds it: 3630 s is not shown as `1 h 1 min ± 2 s`.
        assert_eq!(
            duration(secs(3630.0), Some(secs(2.0))),
            "1 h 0 min 30 s ± 2 s"
        );
        assert_eq!(
            duration(secs(4360.0), Some(secs(20.0))),
            "1 h 12 min 40 s ± 20 s"
        );
        assert_eq!(duration(secs(7200.0), Some(secs(5.0))), "2 h ± 5 s");
        assert_eq!(
            duration(secs(3900.0), Some(secs(90.0))),
            "1 h 5 min ± 1 min 30 s"
        );
    }

    #[test]
    fn seeds_ids_and_hashes_are_short() {
        assert_eq!(seeds_text(&[]), "no random numbers");
        assert_eq!(seeds_text(&[7]), "seed 7");
        assert_eq!(seeds_text(&[1, 2, 3]), "seeds 1..3");
        assert_eq!(seeds_text(&[1, 5, 9]), "seeds 1, 5, 9");
        assert_eq!(seeds_text(&[1, 3, 5, 7, 9, 11, 13]), "7 seeds from 1 to 13");
        assert_eq!(
            seeds_text(&[u64::MAX - 1, u64::MAX]),
            format!("seeds {}..{}", u64::MAX - 1, u64::MAX)
        );
        let run = format!("taktsim-core-{}", "ab".repeat(32));
        assert_eq!(short(&run), "taktsim-core-abababab…");
        assert_eq!(short(&"0f".repeat(32)), "0f0f0f0f…");
        assert_eq!(short("exp-12"), "exp-12");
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
         "values": [{"value": true, "accuracy": [{"kind": "none", "reason": "flag", "detail": "d"}]}]},
        {"name": "rate(ward)", "unit": "beds/s", "over": {"from": "30min", "to": "2h"},
         "values": [{"value": 0.001, "labels": {"shift": "late"},
                     "accuracy": [{"kind": "later", "target": {"relative": 0.05}, "reached": false}]}]},
        {"name": "state_shares(bed)", "unit": "share", "over": {"from": "30min", "to": "2h"},
         "values": [{"value": 0.5, "accuracy": [{"kind": "none", "reason": "no_variation_observed", "detail": "d"}]}]}
      ],
      "unreported": [{"observable": "census(hall)", "reason": "no such place"}]}"#;

    #[test]
    fn a_result_of_another_domain_still_reads() {
        let result: ResultDocument = decode_str(OTHER_DOMAIN, Format::Json).unwrap();
        let response = RunResponse {
            model_name: "ward".to_owned(),
            text: result.to_text(),
            result,
            reused: false,
            warnings: vec![],
            ended: Ended::BudgetExhausted,
            progress: Some(Progress {
                counted: 2,
                planned: 2,
                at_once: None,
                spent: Some(Spent::MaxRuns),
            }),
            traces_kept_anyway: 0,
        };
        let registry = taktsim_components::standard().unwrap();
        let text = result_text(&response, &registry);
        assert_eq!(
            text,
            "partial: these numbers must not be compared with a complete result (budget_exhausted)\n\
             ward · 2 runs · seeds 3..4 · 30 min to 2 h · --max-runs ended it before every target was reached\n\
             \n\
             census(ward)             12.2 beds\n\
             full(ward)               yes at 2 h\n\
             rate(ward) [shift=late]  3.6 beds/h\n\
             state_shares(bed)        50 %\n\
             \n\
             Not reported: census(hall) (no such place)\n\
             \n\
             Values without ± were the same in all 2 runs.\n\
             Target: rate(ward) late to ± 5 %, not reached in 2 runs.\n\
             census(ward): undefined in 1 of 2 runs; the value is over the others.\n\
             full(ward): no error bound (flag).\n\
             rate(ward): an accuracy statement this build cannot read (`later`).\n\
             Details: --format json\n"
        );
    }
}
