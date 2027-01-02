//! What an experiment keeps of a run once it is counted. Its result stays in the store; in
//! memory stay the numbers the experiment's document is made of. A list of orders has a
//! row per order in each of its metrics, and whole rows, with their labels and accuracy
//! statements, took about 15 KB per order and run (issue #219).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::diagnostic::Failure;
use crate::experiment::internal_line;
use crate::metrics::Labels;
use crate::result::{
    AccuracyKind, Metric, MetricValue, Provenance, ResultDocument, RunEntry, ShiftEntry,
    WarmUpReport,
};

/// The counted runs, in seed order, and the labels their rows share.
#[derive(Debug, Default)]
pub(crate) struct Counted {
    pub(crate) labels: LabelIds,
    pub(crate) runs: Vec<CountedRun>,
}

/// A number for each set of labels seen, so that the runs hold each only once. 0 is the row
/// without labels.
#[derive(Debug, Default)]
pub(crate) struct LabelIds {
    ids: BTreeMap<Arc<Labels>, u32>,
    /// The labels of 1, 2, and so on.
    labels: Vec<Arc<Labels>>,
}

impl LabelIds {
    /// The number of `labels`, a new one if they were not seen before.
    fn assign(&mut self, labels: Option<&Labels>) -> Result<u32, Failure> {
        let Some(labels) = labels else {
            return Ok(0);
        };
        if let Some(id) = self.ids.get(labels) {
            return Ok(*id);
        }
        let labels = Arc::new(labels.clone());
        self.labels.push(Arc::clone(&labels));
        let id = u32::try_from(self.labels.len())
            .map_err(|_| internal_line("an experiment has more rows than it can number"))?;
        self.ids.insert(labels, id);
        Ok(id)
    }

    /// The number of `labels`, if a run has a row with them.
    pub(crate) fn id(&self, labels: Option<&Labels>) -> Option<u32> {
        match labels {
            Some(labels) => self.ids.get(labels).copied(),
            None => Some(0),
        }
    }

    /// The labels with the number `id`.
    pub(crate) fn labels(&self, id: u32) -> Option<&Labels> {
        let index = usize::try_from(id).ok()?.checked_sub(1)?;
        self.labels.get(index).map(Arc::as_ref)
    }
}

/// One counted run.
#[derive(Debug)]
pub(crate) struct CountedRun {
    pub(crate) run: RunEntry,
    pub(crate) provenance: Provenance,
    pub(crate) warm_up: Option<WarmUpReport>,
    /// Whether it came from the store.
    pub(crate) reused: bool,
    pub(crate) rows: RunRows,
    /// Each shift without its metrics, and their rows.
    pub(crate) shifts: Option<Vec<(ShiftEntry, RunRows)>>,
}

/// What an experiment reads from the metrics of a run, or of one of its shifts.
#[derive(Debug, Default)]
pub(crate) struct RunRows {
    /// Per metric of the plan, its rows by the number of their labels; `None` if the run
    /// does not have it.
    metrics: Vec<Option<Vec<Row>>>,
    /// The units inside at the end, if these metrics state them.
    pub(crate) inside: Option<f64>,
}

/// One row of one run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Row {
    id: u32,
    pub(crate) value: Option<f64>,
    /// The units its `censored` statement gives.
    pub(crate) censored: Option<f64>,
}

impl RunRows {
    /// The rows of `metrics` for the plan's metrics `names`; `inside` is what they state
    /// of the units inside.
    fn of<'n>(
        names: impl Iterator<Item = &'n str>,
        metrics: &[Metric],
        inside: Option<f64>,
        labels: &mut LabelIds,
    ) -> Result<Self, Failure> {
        let mut found = Vec::new();
        for name in names {
            let rows = metrics
                .iter()
                .find(|metric| metric.name == name)
                .map(|metric| rows_of(&metric.values, labels))
                .transpose()?;
            found.push(rows);
        }
        Ok(Self {
            metrics: found,
            inside,
        })
    }

    /// The rows of the metric at `index` of the plan, if the run has it.
    pub(crate) fn metric(&self, index: usize) -> Option<&[Row]> {
        self.metrics.get(index)?.as_deref()
    }

    /// The row of the metric at `index` whose labels have the number `id`.
    pub(crate) fn row(&self, index: usize, id: Option<u32>) -> Option<Row> {
        let (rows, id) = (self.metric(index)?, id?);
        let at = rows.binary_search_by_key(&id, |row| row.id).ok()?;
        rows.get(at).copied()
    }
}

impl Row {
    /// The number of its labels.
    pub(crate) const fn id(&self) -> u32 {
        self.id
    }
}

/// `values` by the number of their labels; of two with the same labels, the first.
fn rows_of(values: &[MetricValue], labels: &mut LabelIds) -> Result<Vec<Row>, Failure> {
    let mut rows = Vec::with_capacity(values.len());
    for value in values {
        rows.push(Row {
            id: labels.assign(value.labels.as_ref())?,
            value: value.value.as_f64(),
            censored: censored_units(value),
        });
    }
    rows.sort_by_key(|row| row.id);
    rows.dedup_by_key(|row| row.id);
    Ok(rows)
}

impl Counted {
    /// Counts the run of `result`; `names` are the plan's metrics, and `transit` those of
    /// them that are lead times.
    pub(crate) fn push(
        &mut self,
        names: &[&str],
        transit: &[&str],
        result: ResultDocument,
        reused: bool,
    ) -> Result<(), Failure> {
        let rows = self.rows(
            names,
            stated_units_inside(transit, &result.metrics),
            &result.metrics,
        )?;
        let shifts = result
            .shifts
            .map(|shifts| {
                shifts
                    .into_iter()
                    .map(|mut shift| {
                        let metrics = std::mem::take(&mut shift.metrics);
                        shift.unreported = Vec::new();
                        let inside = lead_time_units(transit, &metrics);
                        Ok((shift, self.rows(names, inside, &metrics)?))
                    })
                    .collect::<Result<Vec<_>, Failure>>()
            })
            .transpose()?;
        let run = result
            .runs
            .into_iter()
            .next()
            .ok_or_else(|| internal_line("a counted run has no entry"))?;
        self.runs.push(CountedRun {
            run,
            provenance: result.provenance,
            warm_up: result.warm_up,
            reused,
            rows,
            shifts,
        });
        Ok(())
    }

    /// Replaces the metrics of the run at `index` by `metrics`, its KPIs after another
    /// warm-up.
    pub(crate) fn replace(
        &mut self,
        index: usize,
        names: &[&str],
        transit: &[&str],
        metrics: &[Metric],
    ) -> Result<(), Failure> {
        let rows = self.rows(names, stated_units_inside(transit, metrics), metrics)?;
        if let Some(run) = self.runs.get_mut(index) {
            run.rows = rows;
        }
        Ok(())
    }

    fn rows(
        &mut self,
        names: &[&str],
        inside: Option<f64>,
        metrics: &[Metric],
    ) -> Result<RunRows, Failure> {
        RunRows::of(names.iter().copied(), metrics, inside, &mut self.labels)
    }
}

/// The units inside at the end that the first lead time row states, 0 if it does not;
/// `None` without such a row.
fn lead_time_units(transit: &[&str], metrics: &[Metric]) -> Option<f64> {
    metrics
        .iter()
        .filter(|metric| transit.contains(&metric.name.as_str()))
        .find_map(|metric| metric.values.first())
        .map(|value| censored_units(value).unwrap_or(0.0))
}

/// The units inside at the end of a run with these metrics, if they state them: on a lead
/// time row, or as 0 when nothing was alive (ADR-0025 §3). `None` is the one case an
/// experiment reads from the trace.
pub(crate) fn stated_units_inside(transit: &[&str], metrics: &[Metric]) -> Option<f64> {
    lead_time_units(transit, metrics).or_else(|| {
        let alive = metrics
            .iter()
            .find(|metric| metric.name == "items_alive")
            .and_then(|metric| metric.values.first())
            .and_then(|value| value.value.as_f64());
        (alive == Some(0.0)).then_some(0.0)
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::single_label;
    use crate::result::{Accuracy, Over, Scalar};

    fn row(order: Option<&str>, value: f64, censored: Option<f64>) -> MetricValue {
        MetricValue {
            value: Scalar::measured(value),
            labels: order.map(|name| single_label("order", name)),
            accuracy: std::iter::once(Accuracy::none(
                crate::NoIntervalReason::SingleReplication,
                "one",
            ))
            .chain(censored.map(Accuracy::censored))
            .collect(),
            per_replication: None,
        }
    }

    fn metric(name: &str, values: Vec<MetricValue>) -> Metric {
        Metric {
            name: name.to_owned(),
            unit: crate::MetricUnit::Seconds,
            over: Over::At {
                at: "1h".parse().unwrap(),
            },
            observables: Vec::new(),
            values,
        }
    }

    #[test]
    fn a_row_is_found_by_its_labels_in_every_metric() {
        let late = [
            row(None, 1.5, None),
            row(Some("b"), 2.0, Some(4.0)),
            row(Some("a"), 3.0, None),
            // A second row with the same labels does not count.
            row(Some("b"), 9.0, None),
        ];
        let metrics = [
            metric("late", late.to_vec()),
            metric("not in the plan", vec![row(Some("z"), 1.0, None)]),
            metric("done", vec![row(Some("a"), 7.0, None)]),
        ];
        let mut counted = Counted::default();
        let names = ["done", "absent", "late"];
        let rows = counted.rows(&names, None, &metrics).unwrap();
        let of = |index: usize, order: Option<&str>| {
            let labels = order.map(|name| single_label("order", name));
            let found = rows.row(index, counted.labels.id(labels.as_ref()))?;
            Some((found.value, found.censored))
        };
        assert_eq!(of(2, None), Some((Some(1.5), None)));
        assert_eq!(of(2, Some("a")), Some((Some(3.0), None)));
        assert_eq!(of(2, Some("b")), Some((Some(2.0), Some(4.0))));
        assert_eq!(of(0, Some("a")), Some((Some(7.0), None)));
        assert_eq!(of(0, Some("b")), None);
        assert_eq!(of(0, None), None);
        assert_eq!(of(2, Some("z")), None);
        assert!(rows.metric(1).is_none() && rows.metric(3).is_none());
        let numbers = rows.metric(2).unwrap().iter().map(Row::id);
        let labels: Vec<_> = numbers.map(|id| counted.labels.labels(id)).collect();
        let (a, b) = (single_label("order", "a"), single_label("order", "b"));
        assert_eq!(labels, [None, Some(&a), Some(&b)]);
    }

    /// Issue #219: a run keeps a few numbers per order, and its labels only once however
    /// many runs count.
    #[test]
    fn a_counted_run_keeps_little_per_order() {
        let orders: Vec<MetricValue> = (0..1000)
            .map(|i| row(Some(&format!("o{i}")), f64::from(i), None))
            .collect();
        let metrics = [metric("late", orders.clone()), metric("done", orders)];
        let mut counted = Counted::default();
        for _ in 0..3 {
            let rows = counted.rows(&["late", "done"], None, &metrics).unwrap();
            let kept: usize = rows.metrics.iter().flatten().map(Vec::capacity).sum();
            assert_eq!(kept, 2000);
        }
        assert_eq!(counted.labels.labels.len(), 1000);
        assert!(size_of::<Row>() <= 40);
    }

    #[test]
    fn the_units_inside_are_stated_on_a_lead_time_row_or_by_nothing_alive() {
        let alive = |n: f64| metric("items_alive", vec![row(None, n, None)]);
        let lead = |units| metric("lead", vec![row(None, 60.0, units)]);
        let stated = |metrics: &[Metric]| stated_units_inside(&["lead"], metrics);
        assert_eq!(stated(&[alive(3.0), lead(Some(2.0))]), Some(2.0));
        assert_eq!(stated(&[alive(3.0), lead(None)]), Some(0.0));
        assert_eq!(stated(&[alive(0.0)]), Some(0.0));
        assert_eq!(stated(&[alive(3.0)]), None);
        assert_eq!(stated(&[]), None);
    }
}
