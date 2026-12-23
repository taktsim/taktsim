//! The orders in the text view of a run (ADR-0056 §5): the share on time, what is late
//! and by how much, the worst first, and what was not finished. The details list every
//! order.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use taktsim_components::Kpi;
use taktsim_units::SimDuration;

use super::numbers::{duration, duration_plain, half_width, number_plain, percent_places};
use super::run::{Style, columns, label, value_text, whole};
use super::words;
use crate::ending::STANDSTILL;
use crate::metrics::ORDER;
use crate::result::{AccuracyKind, Metric, MetricValue, ResultDocument, Scalar};

/// The late orders the plain view names; the details name all.
const NAMED: usize = 10;

/// The metrics of the orders in a result.
pub(super) struct Orders<'a> {
    metrics: Vec<(Kpi, &'a Metric)>,
    runs: usize,
}

/// One order that is due, over the runs.
struct Due<'a> {
    name: &'a str,
    /// In how many runs it was not on time.
    late: usize,
    /// In how many of them it was not finished.
    unfinished: usize,
    /// How late it was on average in the runs it was late in, in seconds.
    by: f64,
    /// Its parts left where it was not finished, on average over all runs.
    left: f64,
}

impl<'a> Orders<'a> {
    /// The orders of `metrics`, over `runs` runs.
    pub(super) fn of(metrics: impl Iterator<Item = (Kpi, &'a Metric)>, runs: usize) -> Self {
        Self {
            metrics: metrics.collect(),
            runs,
        }
    }

    fn metric(&self, kpi: Kpi) -> Option<&'a Metric> {
        self.metrics
            .iter()
            .find(|(of, _)| *of == kpi)
            .map(|(_, metric)| *metric)
    }

    /// The value of the row of `kpi` whose label `key` is `word`.
    fn row(&self, kpi: Kpi, key: &str, word: &str) -> Option<(&'a Metric, &'a MetricValue)> {
        let metric = self.metric(kpi)?;
        let value = metric.values.iter().find(|v| label(v, key) == Some(word))?;
        Some((metric, value))
    }

    /// The rows of `kpi` that are about one order, by its name.
    fn each(&self, kpi: Kpi) -> BTreeMap<&'a str, &'a MetricValue> {
        self.metric(kpi)
            .into_iter()
            .flat_map(|metric| &metric.values)
            .filter_map(|value| Some((label(value, ORDER)?, value)))
            .collect()
    }

    /// Each order due by the end, in the order of the list.
    fn due(&self) -> Vec<Due<'a>> {
        let lateness = self.each(Kpi::GroupLateness);
        let completion = self.each(Kpi::GroupCompletion);
        self.metric(Kpi::GroupsOnTime)
            .into_iter()
            .flat_map(|metric| &metric.values)
            .filter_map(|value| Some((label(value, ORDER)?, value)))
            .map(|(name, on_time)| {
                let late_by = lateness.get(name).map(|v| per_run(v)).unwrap_or_default();
                let done = completion.get(name).map(|v| per_run(v)).unwrap_or_default();
                let mut order = Due {
                    name,
                    late: 0,
                    unfinished: 0,
                    by: 0.0,
                    left: lateness.get(name).map_or(0.0, |v| units_left(v)),
                };
                let mut sum = 0.0;
                for (run, on_time) in per_run(on_time).into_iter().enumerate() {
                    if on_time != Some(0.0) {
                        continue;
                    }
                    order.late += 1;
                    sum += late_by.get(run).copied().flatten().unwrap_or(0.0);
                    if done.get(run).copied().flatten().is_none() {
                        order.unfinished += 1;
                    }
                }
                #[allow(clippy::cast_precision_loss)] // At most 100,000 runs.
                if order.late > 0 {
                    order.by = sum / order.late as f64;
                }
                order
            })
            .collect()
    }

    /// The labelled lines: how many were on time, the lead time, the end of the list,
    /// and the parts of orders that were scrapped.
    pub(super) fn facts(&self, style: Style) -> Vec<(String, String)> {
        let mut lines = Vec::new();
        if let Some(text) = self.on_time(style) {
            lines.push(("Orders on time".to_owned(), text));
        }
        if let Some(text) = self.in_full(style) {
            lines.push(("On time and in full".to_owned(), text));
        }
        let mean = |kpi| self.row(kpi, "statistic", "mean");
        if style == Style::Technical
            && let Some((metric, value)) = mean(Kpi::GroupLateness)
        {
            let text = format!("mean {}", signed(metric, value));
            lines.push(("Order lateness".to_owned(), text));
        }
        if let Some((metric, value)) = mean(Kpi::GroupLeadTime) {
            let text = format!("average {}", value_text(metric, value, style));
            lines.push(("Order from release to finish".to_owned(), text));
        }
        if let Some((metric, value)) = self.row(Kpi::GroupCompletion, "statistic", "max") {
            let mut text = format!("after {}", value_text(metric, value, style));
            if let Some(undefined) = undefined(value) {
                let all = self.runs.saturating_sub(undefined);
                let _ = write!(
                    text,
                    ", in the {} that finished every order",
                    words::count(all, "run", "runs")
                );
            }
            lines.push(("Last order finished".to_owned(), text));
        }
        if let Some(metric) = self.metric(Kpi::GroupLosses)
            && let Some(value) = whole(metric)
            && value.value.as_f64().is_some_and(|x| x > 0.0)
        {
            let of = metric
                .values
                .iter()
                .filter(|v| label(v, ORDER).is_some())
                .count();
            let text = format!(
                "{} of {}, not made again",
                value_text(metric, value, style),
                words::count(of, "order", "orders")
            );
            lines.push(("Scrapped of orders".to_owned(), text));
        }
        lines
    }

    /// `10 of the 12 due (83 %)` in one run, `83 ± 4 % of the 12 due` over several, and
    /// how many are due later.
    fn on_time(&self, style: Style) -> Option<String> {
        let count = |status: &str| {
            self.row(Kpi::GroupStatuses, "status", status)
                .and_then(|(_, value)| value.value.as_f64())
                .unwrap_or(0.0)
        };
        let later = count("not_due");
        let share = self
            .metric(Kpi::GroupsOnTime)
            .and_then(|metric| whole(metric).map(|value| (metric, value)));
        let mut text = match share {
            None if later > 0.0 => "none is due before the end".to_owned(),
            None => return None,
            Some((metric, value)) => {
                let due = metric
                    .values
                    .iter()
                    .filter(|v| label(v, ORDER).is_some())
                    .count();
                // With its error bar in the plain view too: it is what the list is for.
                let style = match style {
                    Style::Plain | Style::Answer => Style::Answer,
                    Style::Technical => Style::Technical,
                };
                let share = value_text(metric, value, style);
                if self.runs > 1 {
                    format!("{share} of the {due} due")
                } else {
                    format!(
                        "{} of the {due} due ({share})",
                        number_plain(count("on_time"))
                    )
                }
            }
        };
        if share.is_some() && later > 0.0 {
            let _ = write!(text, "; {} more due after the end", number_plain(later));
        }
        Some(text)
    }

    /// The share on time and in full, where scrap makes it another than the share on time.
    fn in_full(&self, style: Style) -> Option<String> {
        if !self.fell_short() {
            return None;
        }
        let metric = self.metric(Kpi::GroupsOnTimeInFull)?;
        let style = match style {
            Style::Plain | Style::Answer => Style::Answer,
            Style::Technical => Style::Technical,
        };
        let share = value_text(metric, whole(metric)?, style);
        let of_one = metric.values.iter().filter(|v| label(v, ORDER).is_some());
        if self.runs > 1 {
            return Some(format!("{share} of the {} due", of_one.count()));
        }
        let kept = of_one.clone().filter(|v| v.value.as_f64() == Some(1.0));
        Some(format!(
            "{} of the {} due ({share})",
            kept.count(),
            of_one.count()
        ))
    }

    /// Whether an order was on time and lost a part to scrap, in any run.
    fn fell_short(&self) -> bool {
        let share = |kpi| self.metric(kpi).and_then(whole)?.value.as_f64();
        share(Kpi::GroupsOnTimeInFull)
            .zip(share(Kpi::GroupsOnTime))
            .is_some_and(|(full, on_time)| full < on_time)
    }

    /// The orders that were late, the worst first (the plain view).
    pub(super) fn late(&self) -> String {
        let mut late: Vec<Due<'_>> = self.due();
        late.retain(|order| order.late > 0);
        if late.is_empty() {
            return String::new();
        }
        late.sort_by(|a, b| {
            b.late
                .cmp(&a.late)
                .then(b.by.partial_cmp(&a.by).unwrap_or(Ordering::Equal))
        });
        let several = self.runs > 1;
        let head: &[&str] = if several {
            &["Late order", "late in", "then late by"]
        } else {
            &["Late order", "late by"]
        };
        let mut table = vec![head.iter().map(|cell| (*cell).to_owned()).collect()];
        for order in late.iter().take(NAMED) {
            let by = SimDuration::from_secs_f64(order.by)
                .map_or_else(|_| number_plain(order.by), duration_plain);
            let mut row = vec![order.name.to_owned()];
            if several {
                row.push(format!("{} of {} runs", order.late, self.runs));
            }
            row.push(match (order.unfinished, several) {
                (0, _) => by,
                (_, false) => format!("{by} so far, {}", parts_left(order.left)),
                (n, true) if n == order.late => format!("{by} so far, not finished"),
                (n, true) => format!("{by}, not finished in {n}"),
            });
            table.push(row);
        }
        let mut text = columns(&table, head.len());
        if late.len() > NAMED {
            let more = late.len() - NAMED;
            let _ = writeln!(text, "and {more} more: --details");
        }
        text
    }

    /// Every order, in the order of the list (the details).
    pub(super) fn every(&self) -> String {
        let lateness = self.each(Kpi::GroupLateness);
        let lead_time = self.each(Kpi::GroupLeadTime);
        let on_time = self.each(Kpi::GroupsOnTime);
        // The rows of the metrics follow the list; an order may be in only one of them.
        let mut names: Vec<&str> = Vec::new();
        let mut seen = BTreeSet::new();
        for kpi in [Kpi::GroupsOnTime, Kpi::GroupLeadTime] {
            for value in self.metric(kpi).into_iter().flat_map(|m| &m.values) {
                if let Some(name) = label(value, ORDER)
                    && seen.insert(name)
                {
                    names.push(name);
                }
            }
        }
        if names.is_empty() {
            return String::new();
        }
        let mut head = vec!["Order", "on time", "late by (- early)", "release to finish"];
        let in_full = self
            .fell_short()
            .then(|| self.each(Kpi::GroupsOnTimeInFull));
        if in_full.is_some() {
            head.insert(2, "and in full");
        }
        let mut table: Vec<Vec<String>> = vec![head.into_iter().map(str::to_owned).collect()];
        let dash = || "–".to_owned();
        for name in names {
            let cell = |kpi: Kpi, rows: &BTreeMap<&str, &MetricValue>, signs: bool| {
                self.metric(kpi)
                    .zip(rows.get(name))
                    .map_or_else(dash, |(metric, value)| {
                        if signs {
                            signed(metric, value)
                        } else {
                            value_text(metric, value, Style::Technical)
                        }
                    })
            };
            let kept = |rows: &BTreeMap<&str, &MetricValue>| {
                rows.get(name)
                    .map_or_else(|| "not due".to_owned(), |value| self.kept(value))
            };
            let mut row = vec![name.to_owned(), kept(&on_time)];
            row.extend(in_full.as_ref().map(kept));
            row.push(cell(Kpi::GroupLateness, &lateness, true));
            row.push(cell(Kpi::GroupLeadTime, &lead_time, false));
            table.push(row);
        }
        let shown = table.len() - 1;
        let mut text = columns(&table, 1);
        // An order due after the end that no run finished has no value of its own.
        if let Some(statuses) = self.metric(Kpi::GroupStatuses) {
            let all: f64 = statuses
                .values
                .iter()
                .filter_map(|v| v.value.as_f64())
                .sum();
            #[allow(clippy::cast_precision_loss)] // At most 65,535 orders.
            let missing = (all - shown as f64).round();
            if missing > 0.0 {
                let _ = writeln!(
                    text,
                    "and {} more, due after the end and not finished",
                    number_plain(missing)
                );
            }
        }
        text
    }

    /// Whether an order was on time: `yes` or `no` in one run, the share of the runs with
    /// its interval over several.
    fn kept(&self, value: &MetricValue) -> String {
        let share = value.value.as_f64().unwrap_or(0.0);
        if self.runs == 1 {
            return if share > 0.5 { "yes" } else { "no" }.to_owned();
        }
        let interval = value.accuracy.iter().find_map(|a| match &a.kind {
            AccuracyKind::Binomial { interval, .. } => Some(interval),
            AccuracyKind::Sampling(_)
            | AccuracyKind::None { .. }
            | AccuracyKind::Censored { .. }
            | AccuracyKind::PartlyUndefined { .. }
            | AccuracyKind::IdealTimeNotStated { .. }
            | AccuracyKind::Unknown { .. } => None,
        });
        let share = percent_places(share, 0);
        match interval {
            Some(interval) => format!(
                "{share} ({} to {})",
                percent_places(interval.lower, 0).trim_end_matches(" %"),
                percent_places(interval.upper, 0)
            ),
            None => share,
        }
    }

    /// What changes the meaning of the values: orders not finished, and a line that came
    /// to rest.
    pub(super) fn notes(&self, result: &ResultDocument) -> Vec<String> {
        let mut notes = Vec::new();
        let unfinished = self.due().iter().filter(|o| o.unfinished > 0).count();
        if unfinished > 0 {
            let in_runs = if self.runs > 1 { " in some runs" } else { "" };
            let (was, count, are) = if unfinished == 1 {
                ("was", "it counts", "is")
            } else {
                ("were", "they count", "are")
            };
            notes.push(format!(
                "{} due {was} not finished at the end{in_runs}: {count} as not on time, and \
                 {are} later than shown.",
                words::count(unfinished, "order", "orders"),
            ));
        }
        // Such orders are in the time from release to finish only by what they leave out.
        let open = self
            .row(Kpi::GroupLeadTime, "statistic", "mean")
            .is_some_and(|(_, value)| censored(value).is_some());
        if open {
            let in_runs = if self.runs > 1 { " in some runs" } else { "" };
            notes.push(format!(
                "The time from release to finish leaves out the orders that were released and \
                 not finished at the end{in_runs}."
            ));
        }
        let at_rest = result
            .runs
            .iter()
            .filter(|run| run.stop_reason == STANDSTILL)
            .count();
        if at_rest > 0 {
            let left = result
                .metrics
                .iter()
                .find(|m| m.name == "items_alive")
                .and_then(whole)
                .and_then(|v| v.value.as_f64())
                .unwrap_or(0.0);
            notes.push(if self.runs == 1 {
                format!(
                    "The line came to rest with {} left in it: nothing more could move.",
                    parts(left)
                )
            } else {
                format!(
                    "In {at_rest} of {} runs the line came to rest with parts left in it: \
                     nothing more could move.",
                    self.runs
                )
            });
        }
        notes
    }
}

/// What each run gave for a value: the runs' own, or the one run's.
fn per_run(value: &MetricValue) -> Vec<Option<f64>> {
    match &value.per_replication {
        Some(runs) => runs
            .values
            .iter()
            .map(|v| v.and_then(Scalar::as_f64))
            .collect(),
        None => vec![value.value.as_f64()],
    }
}

/// The parts left that a row of an order not finished states.
fn units_left(value: &MetricValue) -> f64 {
    censored(value).unwrap_or(0.0)
}

/// The parts left of orders not finished, where a value says there are such orders.
fn censored(value: &MetricValue) -> Option<f64> {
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

/// In how many runs a value is undefined, if in any.
fn undefined(value: &MetricValue) -> Option<usize> {
    value.accuracy.iter().find_map(|a| match &a.kind {
        AccuracyKind::PartlyUndefined { undefined, .. } => usize::try_from(*undefined).ok(),
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Binomial { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    })
}

/// `1 part`, `40 parts`.
fn parts(count: f64) -> String {
    let count = number_plain(count);
    let unit = if count == "1" { "part" } else { "parts" };
    format!("{count} {unit}")
}

/// `40 parts left`; an order whose parts were all scrapped has none.
fn parts_left(count: f64) -> String {
    if count <= 0.0 {
        "all its parts scrapped".to_owned()
    } else {
        format!("{} left", parts(count))
    }
}

/// A lateness, whose sign says early or late: `3 h 12 min`, `-40 min`.
fn signed(metric: &Metric, value: &MetricValue) -> String {
    let early = value.value.as_f64().filter(|x| *x < 0.0);
    match early.and_then(|x| SimDuration::from_secs_f64(-x).ok()) {
        Some(time) => {
            let half = half_width(&value.accuracy).and_then(|h| SimDuration::from_secs_f64(h).ok());
            format!("-{}", duration(time, half))
        }
        None => value_text(metric, value, Style::Technical),
    }
}
