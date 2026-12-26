//! What a result reports: one fold over core's records of a trace (ADR-0024 §3,
//! ADR-0025 §2). The counts are keyed on each record's `by` and match `Disposal`
//! exhaustively, so any component may create or dispose of items. `Ports` only chooses
//! which zero rows are shown. The KPI rows take their names from the registry and match
//! [`Kpi`] exhaustively, so nothing here names a throughput or a buffer.

use std::collections::{BTreeMap, VecDeque};
use std::io::Read;

use taktsim_components::{Domain, Kpi, OwnStop, Ports, RENAMED_KPIS, Registry, Roles};
use taktsim_core::{Disposal, ItemCounts, TraceRecord};
use taktsim_model::Document;
use taktsim_model::expr::ExprKind;
use taktsim_stats::{LeadTimes, PlaceKpis, window_at};
use taktsim_trace::{ReadError, Record, TraceReader};
use taktsim_units::{Ratio, SimDuration, SimTime};

use crate::facts::{Bridge, BridgeError, KpiFacts, Places};
use crate::order_metrics::order_rows;
use crate::result::{
    Accuracy, AccuracyTarget, Metric, MetricValue, Over, Scalar, ShiftEntry, Unreported,
};

/// The events an error shows.
const RECENT: usize = 32;
/// The unit of every metric here: the engine's items, in any domain. A lot of a
/// continuous material is one item (spec §4); a quantity in a material's own unit
/// is a declared KPI.
pub(crate) const ITEMS: &str = "items";
/// The unit of a rate of delivery.
const ITEMS_PER_SECOND: &str = "items/s";
/// The unit of a share of the window.
const SHARE: &str = "share";
/// The unit of a lead time.
const SECONDS: &str = "s";
/// The unit of a count of outcomes: a part inspected twice counts twice (ADR-0035 §8).
const OUTCOMES: &str = "outcomes";
/// The label of an outcome's row.
const OUTCOME: &str = "outcome";
/// The label of a lead time's statistic.
pub(crate) const STATISTIC: &str = "statistic";
/// The unit of a count of changeovers (ADR-0039 §7).
const SETUPS: &str = "setups";
/// The label of an OEE row (ADR-0039 §5).
const FACTOR: &str = "factor";
/// The label of a row of a line's station (ADR-0057 §6).
const STATION: &str = "station";
/// The label of a row of a kind of stop of a station (ADR-0067 §6).
pub(crate) const STOP: &str = "stop";
/// The unit of a count of those stops.
const STOPS: &str = "stops";
/// The factors of OEE, in the order of their rows; the last is their product.
pub(crate) const FACTORS: [&str; 4] = ["availability", "performance", "quality", "oee"];
/// The statistic a target on a lead time is about.
pub(crate) const MEAN: &str = "mean";

/// The unit of a count of orders (ADR-0056 §5).
const ORDERS: &str = "orders";
/// The label of an order's row.
pub(crate) const ORDER: &str = "order";
/// The metrics that say whether an order was on time and how late it was.
pub(crate) const ON_TIME: &str = "order_on_time()";
pub(crate) const LATENESS: &str = "order_lateness()";

/// The name a metric of the orders called `name` before taktsim 0.4 has now, `None` for
/// any other name (ADR-0056 §5).
pub(crate) fn renamed(name: &str) -> Option<String> {
    let kpi = name.strip_suffix("()")?;
    let (_, new) = RENAMED_KPIS.into_iter().find(|(old, _)| *old == kpi)?;
    Some(format!("{new}()"))
}

/// The share on time and in full, which a result stored by 0.3 does not have.
pub(crate) const IN_FULL: &str = "order_on_time_in_full()";

/// The label of a status of orders.
pub(crate) const STATUS: &str = "status";
/// The statuses of orders, in the order of their rows.
pub(crate) const STATUSES: [&str; 4] = ["on_time", "late", "open", "not_due"];
/// The statistic of the worst one.
pub(crate) const MAX: &str = "max";

/// The unit of the rows of a KPI of kind `kpi`.
pub(crate) const fn kpi_unit(kpi: Kpi) -> &'static str {
    match kpi {
        Kpi::Deliveries => ITEMS_PER_SECOND,
        Kpi::Occupancy | Kpi::AwaitingRelease | Kpi::GroupLosses => ITEMS,
        Kpi::StateShares
        | Kpi::InProgress
        | Kpi::OutcomeShares
        | Kpi::Oee
        | Kpi::ChangeoverShare
        | Kpi::HeldUpShare
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull => SHARE,
        Kpi::Transit
        | Kpi::StopLengths
        | Kpi::GroupLateness
        | Kpi::GroupCompletion
        | Kpi::GroupLeadTime => SECONDS,
        Kpi::GroupStatuses => ORDERS,
        Kpi::Outcomes => OUTCOMES,
        Kpi::Changeovers => SETUPS,
        Kpi::Stops => STOPS,
    }
}

/// Where a fold's KPI window starts, and whether it also averages the system WIP over
/// intervals for MSER-5 (ADR-0026 §3). M7's counters always cover the whole run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Window {
    /// Where the KPIs start: the end of the warm-up.
    pub(crate) start: SimTime,
    /// The interval of the WIP series, if one is wanted.
    pub(crate) sample: Option<SimDuration>,
}

impl Window {
    /// The whole run, with no series: what a terminating experiment folds.
    pub(crate) const WHOLE: Self = Self {
        start: SimTime::START,
        sample: None,
    };

    /// The KPIs from `start` on, with no series.
    pub(crate) const fn from(start: SimTime) -> Self {
        Self {
            start,
            sample: None,
        }
    }
}

/// What one component did.
#[derive(Debug, Clone, Copy, Default)]
struct Row {
    created: u64,
    delivered: u64,
    scrapped: u64,
    consumed: u64,
}

/// The fold of a trace.
#[derive(Debug)]
pub(crate) struct Fold {
    rows: Vec<Row>,
    /// The time of the last event.
    pub(crate) last_event: SimTime,
    /// The last records, as text, oldest first.
    pub(crate) recent: Vec<String>,
    /// What the records say about the KPIs.
    kpis: KpiFacts,
    /// The most items alive at once.
    peak_alive: u64,
    /// Per calendar, the shifts that meet the KPI window.
    shifts: Vec<CalendarRows>,
}

/// What each component did in each shift of a calendar (ADR-0037 §8), in time order.
#[derive(Debug, Clone)]
struct CalendarRows {
    /// The position of each shift in the calendar's list.
    positions: Vec<usize>,
    windows: Vec<(SimTime, SimTime)>,
    /// Per shift, a row for each component.
    rows: Vec<Vec<Row>>,
}

/// Calls `f` with the row of a component in the shift of each calendar that counts what it
/// does at `time`. What it `finishes` at a shift's bound counts, on its own calendar, in the
/// shift before it (ADR-0037 §8).
fn each_shift_at(
    places: &Places,
    shifts: &mut [CalendarRows],
    (time, component, finishes): (SimTime, usize, bool),
    mut f: impl FnMut(&mut Row),
) {
    for (calendar, shifts) in shifts.iter_mut().enumerate() {
        let of_before = finishes && places.follows(component, calendar);
        let shift = window_at(&shifts.windows, time, of_before);
        let rows = shift.and_then(|shift| shifts.rows.get_mut(shift));
        if let Some(row) = rows.and_then(|rows| rows.get_mut(component)) {
            f(row);
        }
    }
}

impl Fold {
    /// Where the trace says the run ended.
    pub(crate) const fn end_time(&self) -> SimTime {
        self.kpis.report.end()
    }

    /// Where its KPIs start: the end of the warm-up, or time zero.
    pub(crate) const fn kpi_start(&self) -> SimTime {
        self.kpis.report.start()
    }

    /// The mean system WIP of each interval, if the fold sampled it.
    pub(crate) fn wip_means(&self) -> Option<Vec<f64>> {
        self.kpis
            .report
            .wip_series()
            .map(taktsim_stats::LevelSeries::means)
    }
}

/// Why a trace cannot be folded.
#[derive(Debug)]
pub(crate) enum FoldError {
    /// It cannot be read.
    Read(ReadError),
    /// It reads, and states something impossible.
    Kpi {
        /// The word on the error line.
        type_name: &'static str,
        /// What is wrong.
        message: String,
        /// The time of the last event before it.
        last_event: SimTime,
        /// The last records, as text.
        recent: Vec<String>,
    },
}

/// The type of an error line for what the bridge found.
pub(crate) const fn bridge_type(error: &BridgeError) -> &'static str {
    match error {
        BridgeError::Stats(_) | BridgeError::Unknown { .. } => "run.kpi_conservation",
        BridgeError::UndeclaredState { .. } => "run.kpi_undeclared_state",
    }
}

/// The fold of a run, record by record: from a stored trace ([`fold`]), or while the run
/// goes on (`unstored.rs`).
pub(crate) struct Folding<'a> {
    places: &'a Places,
    bridge: Bridge<'a>,
    rows: Vec<Row>,
    last_event: SimTime,
    alive: u64,
    peak_alive: u64,
    shifts: Vec<CalendarRows>,
}

impl<'a> Folding<'a> {
    /// Of a run of the components `places`, its KPIs over `window`.
    pub(crate) fn new(places: &'a Places, window: Window) -> Result<Self, BridgeError> {
        let rows = vec![Row::default(); places.len()];
        let shifts = places
            .shift_windows(window.start)
            .into_iter()
            .map(|calendar| {
                let (positions, windows): (Vec<_>, Vec<_>) = calendar.into_iter().unzip();
                CalendarRows {
                    rows: vec![rows.clone(); windows.len()],
                    positions,
                    windows,
                }
            })
            .collect();
        Ok(Self {
            places,
            bridge: Bridge::new(places, window)?,
            rows,
            last_event: SimTime::START,
            alive: 0,
            peak_alive: 0,
            shifts,
        })
    }

    /// Folds one record.
    pub(crate) fn push<D: Domain>(
        &mut self,
        record: &TraceRecord<'_, D::Message>,
    ) -> Result<(), BridgeError> {
        match record {
            TraceRecord::Event { time, .. } => self.last_event = *time,
            TraceRecord::ItemCreated { by, time, .. } => {
                if let Some(row) = self.rows.get_mut(by.index()) {
                    row.created += 1;
                }
                let made = (*time, by.index(), self.places.makes_at_end(by.index()));
                each_shift_at(self.places, &mut self.shifts, made, |row| row.created += 1);
                self.alive = self.alive.saturating_add(1);
                self.peak_alive = self.peak_alive.max(self.alive);
            }
            TraceRecord::ItemDisposed { by, how, time, .. } => {
                self.alive = self.alive.saturating_sub(1);
                if let Some(row) = self.rows.get_mut(by.index()) {
                    row.dispose(*how);
                }
                let finishes = match how {
                    Disposal::Consumed => self.places.makes_at_end(by.index()),
                    Disposal::Delivered | Disposal::Scrapped => true,
                };
                let gone = (*time, by.index(), finishes);
                each_shift_at(self.places, &mut self.shifts, gone, |row| row.dispose(*how));
            }
            // A note or a decision moves no unit.
            TraceRecord::Note { .. } | TraceRecord::Decision { .. } => {}
        }
        self.bridge.push::<D>(record)
    }

    /// What `error`, found by this fold, says of the run, with its last records `recent`.
    pub(crate) fn failed(&self, error: &BridgeError, recent: Vec<String>) -> FoldError {
        FoldError::Kpi {
            type_name: bridge_type(error),
            message: error.to_string(),
            last_event: self.last_event,
            recent,
        }
    }

    /// The fold of a run that ended at `end`, with its last records `recent`.
    pub(crate) fn finish(self, end: SimTime, recent: Vec<String>) -> Result<Fold, FoldError> {
        let last_event = self.last_event;
        let kpis = self.bridge.finish(end).map_err(|error| FoldError::Kpi {
            type_name: bridge_type(&error),
            message: error.to_string(),
            last_event,
            recent: recent.clone(),
        })?;
        Ok(Fold {
            rows: self.rows,
            last_event,
            recent,
            kpis,
            peak_alive: self.peak_alive,
            shifts: self.shifts,
        })
    }
}

/// The failure of a fold that could not begin: a bug in the window it was asked for.
pub(crate) fn no_fold(error: &BridgeError) -> FoldError {
    FoldError::Kpi {
        type_name: "internal.stats",
        message: error.to_string(),
        last_event: SimTime::START,
        recent: Vec::new(),
    }
}

/// Folds every record of `reader`, with the components `places`, up to the end its
/// marker states, its KPIs over `window`. A trace with no end marker is refused
/// (ADR-0022 §9).
pub(crate) fn fold<R: Read, D: Domain>(
    mut reader: TraceReader<R, D::Message>,
    places: &Places,
    window: Window,
) -> Result<Fold, FoldError> {
    let names = reader.header().components.clone();
    let mut recent = VecDeque::with_capacity(RECENT);
    let mut folding = Folding::new(places, window).map_err(|error| no_fold(&error))?;
    let as_text = |recent: &VecDeque<Record<D::Message>>| -> Vec<String> {
        recent
            .iter()
            .map(|record| record.display(&names).to_string())
            .collect()
    };
    while let Some(record) = reader.next_record().map_err(FoldError::Read)? {
        let pushed = folding.push::<D>(&record.as_trace());
        if recent.len() == RECENT {
            recent.pop_front();
        }
        recent.push_back(record);
        if let Err(error) = pushed {
            return Err(folding.failed(&error, as_text(&recent)));
        }
    }
    let recent = as_text(&recent);
    let Some(end) = reader.summary().and_then(|summary| summary.end) else {
        return Err(FoldError::Kpi {
            type_name: "run.kpi_no_end",
            message:
                "the trace does not state how the run ended, so a time-weighted value has no window"
                    .to_owned(),
            last_event: folding.last_event,
            recent,
        });
    };
    folding.finish(end.time, recent)
}

impl Row {
    fn dispose(&mut self, how: Disposal) {
        match how {
            Disposal::Delivered => self.delivered += 1,
            Disposal::Scrapped => self.scrapped += 1,
            Disposal::Consumed => self.consumed += 1,
        }
    }
}

/// What one set of metrics is over: the whole run, or one shift.
struct View<'a> {
    rows: &'a [Row],
    kpis: &'a KpiFacts,
    /// What the counters cover.
    counted: Over,
    /// What the KPIs cover.
    kpi_window: Over,
    /// Where `items_alive` is read.
    at: SimDuration,
    items_alive: u64,
}

impl Fold {
    fn total(&self, of: impl Fn(&Row) -> u64) -> u64 {
        self.rows.iter().map(of).sum()
    }

    /// Items created and not disposed of. Not WIP: it includes parts a blocked
    /// Source holds, which ADR-0022 §7 keeps out of WIP.
    pub(crate) fn items_alive(&self) -> u64 {
        let disposed =
            self.total(|r| r.delivered) + self.total(|r| r.scrapped) + self.total(|r| r.consumed);
        self.total(|r| r.created).saturating_sub(disposed)
    }

    /// The units inside the system at the end, released and not disposed of: what a
    /// lead time row's `censored` entry states (ADR-0025 §3). A part held at a Source
    /// is not one.
    pub(crate) fn wip_end(&self) -> u64 {
        self.kpis.report.wip_end()
    }

    /// What one replication like this one takes in memory, in bytes (ADR-0025 §8).
    /// The model has `orders` orders.
    pub(crate) fn memory_estimate(&self, orders: usize) -> u64 {
        let orders = u64::try_from(orders).unwrap_or(u64::MAX);
        crate::memory::estimate(self.total(|r| r.delivered), self.peak_alive, orders)
    }

    /// The first of the four sums that differs from the engine's counter: the
    /// name, the sum and the counter.
    pub(crate) fn differs_from(&self, counts: &ItemCounts) -> Option<(&'static str, u64, u64)> {
        [
            ("created", self.total(|r| r.created), counts.created.get()),
            (
                "delivered",
                self.total(|r| r.delivered),
                counts.delivered.get(),
            ),
            (
                "scrapped",
                self.total(|r| r.scrapped),
                counts.scrapped.get(),
            ),
            (
                "consumed",
                self.total(|r| r.consumed),
                counts.consumed.get(),
            ),
        ]
        .into_iter()
        .find(|(_, sum, counter)| sum != counter)
    }

    /// The metrics of the run: each component's rows in document order, then
    /// `items_alive`, then the KPIs. `accuracy` is what can be said of each value,
    /// and `targets` the precision to state on the rows it covers: a model that draws
    /// nothing has no interval to compare, so it states a target and no `reached`.
    pub(crate) fn metrics<F>(
        &self,
        document: &Document,
        roles: &Roles<F>,
        kpis: &[KpiSpec],
        end: SimDuration,
        (accuracy, targets): (&Accuracy, Option<&Targets>),
    ) -> Vec<Metric> {
        // The KPIs leave out a warm-up; the counters say what the whole run did
        // (ADR-0026 §4).
        let view = View {
            rows: &self.rows,
            kpis: &self.kpis,
            counted: Over::Window {
                from: SimDuration::ZERO,
                to: end,
            },
            kpi_window: Over::Window {
                from: SimDuration::from_nanos(self.kpi_start().as_nanos()),
                to: end,
            },
            at: end,
            items_alive: self.items_alive(),
        };
        view.metrics(document, roles, kpis, (accuracy, targets))
    }

    /// The `shifts` block (ADR-0037 §8): `None` for a model with no calendar; else
    /// each shift of each calendar that meets the KPI window and the run, in model
    /// order and then by number, with every metric folded over its window. A shift's
    /// values have the run's accuracy, and no target: a target is the run's.
    pub(crate) fn shifts<F>(
        &self,
        places: &Places,
        (document, roles): (&Document, &Roles<F>),
        kpis: &[KpiSpec],
        end: SimDuration,
        accuracy: &Accuracy,
    ) -> Option<Vec<ShiftEntry>> {
        if places.calendars().is_empty() {
            return None;
        }
        let end_time = SimTime::from_nanos(end.as_nanos());
        let duration = |time: SimTime| SimDuration::from_nanos(time.as_nanos());
        let mut entries = Vec::new();
        for ((calendar, shifts), reports) in places
            .calendars()
            .iter()
            .zip(&self.shifts)
            .zip(&self.kpis.shifts)
        {
            let listed = shifts.positions.iter().zip(&shifts.windows);
            for (((position, &(from, to)), rows), report) in listed.zip(&shifts.rows).zip(reports) {
                let Some(meta) = calendar.shifts.get(*position) else {
                    continue;
                };
                if from >= end_time {
                    continue;
                }
                let to = to.min(end_time);
                let over = Over::Window {
                    from: duration(from),
                    to: duration(to),
                };
                let facts = self.kpis.over(report);
                let view = View {
                    rows,
                    kpis: &facts,
                    counted: over,
                    kpi_window: over,
                    at: duration(to),
                    items_alive: report.items_alive(),
                };
                let metrics = view.metrics(document, roles, kpis, (accuracy, None));
                let start = i128::from(from.as_nanos());
                let stop = i128::from(to.as_nanos());
                entries.push(ShiftEntry {
                    calendar: calendar.calendar.clone(),
                    shift: meta.name.clone(),
                    number: meta.number,
                    date: meta.date.to_string(),
                    from: rfc3339(meta.from),
                    to: rfc3339(meta.to),
                    over,
                    whole: meta.start == start && meta.end == stop,
                    unreported: unreported(document, &metrics),
                    metrics,
                });
            }
        }
        Some(entries)
    }
}

/// An instant as RFC 3339 in the offset given (ADR-0036 §1's canonical text).
fn rfc3339(
    (instant, offset): (
        taktsim_units::instant::Timestamp,
        taktsim_units::instant::UtcOffset,
    ),
) -> String {
    instant
        .rfc3339(taktsim_units::instant::SourceOffset::Known(offset))
        .to_string()
}

/// Each declared observable that these metrics do not answer: only a value that does
/// not exist (ADR-0025 §2).
pub(crate) fn unreported(document: &Document, metrics: &[Metric]) -> Vec<Unreported> {
    declared(document)
        .into_iter()
        .filter(|entry| {
            !entry
                .metric_names()
                .iter()
                .all(|name| metrics.iter().any(|metric| metric.name == *name))
        })
        .map(|entry| Unreported {
            observable: entry.text,
            reason: "undefined".to_owned(),
        })
        .collect()
}

/// `metric` with a row per class after its total.
fn with_rows(
    mut metric: Metric,
    rows: Vec<(&'static str, String, u64)>,
    accuracy: &Accuracy,
) -> Metric {
    metric.values.extend(
        rows.into_iter()
            .map(|(dimension, name, count)| MetricValue {
                value: Scalar::Integer(count),
                labels: Some(single_label(dimension, &name)),
                accuracy: vec![accuracy.clone()],
                per_replication: None,
            }),
    );
    metric
}

impl View<'_> {
    /// Each component's rows in document order, then `items_alive`, then the KPIs.
    fn metrics<F>(
        &self,
        document: &Document,
        roles: &Roles<F>,
        kpis: &[KpiSpec],
        (accuracy, targets): (&Accuracy, Option<&Targets>),
    ) -> Vec<Metric> {
        let (window, kpi_window, end) = (self.counted, self.kpi_window, self.at);
        let metric = |name: String, over: Over, count: u64| Metric {
            name,
            unit: ITEMS.to_owned(),
            over,
            observables: Vec::new(),
            values: vec![MetricValue {
                value: Scalar::Integer(count),
                labels: None,
                accuracy: vec![accuracy.clone()],
                per_replication: None,
            }],
        };
        let mut metrics = Vec::new();
        for (index, (entry, row)) in document.components().iter().zip(self.rows).enumerate() {
            let ports = roles.ports(entry.type_name());
            let id = entry.id();
            if row.created > 0 || ports == Some(Ports::Outlet) {
                let created = metric(format!("created({id})"), window, row.created);
                metrics.push(with_rows(created, self.kpis.given_rows(index), accuracy));
            }
            if row.delivered > 0 || ports == Some(Ports::Inlet) {
                metrics.push(metric(format!("delivered({id})"), window, row.delivered));
            }
            if row.scrapped > 0 {
                metrics.push(metric(format!("scrapped({id})"), window, row.scrapped));
            }
            if row.consumed > 0 {
                let consumed = metric(format!("consumed({id})"), window, row.consumed);
                metrics.push(with_rows(
                    consumed,
                    self.kpis.consumed_rows(index),
                    accuracy,
                ));
            }
        }
        metrics.push(metric(
            "items_alive".to_owned(),
            Over::At { at: end },
            self.items_alive,
        ));
        for spec in kpis {
            let values = self.kpi_values(spec, accuracy, targets);
            if !values.is_empty() {
                metrics.push(Metric {
                    name: spec.metric.clone(),
                    unit: spec.unit().to_owned(),
                    over: kpi_window,
                    observables: spec.observables.clone(),
                    values,
                });
            }
        }
        metrics
    }

    /// The rows of one KPI: none if it has no value in this run (ADR-0025 §2).
    fn kpi_values(
        &self,
        spec: &KpiSpec,
        accuracy: &Accuracy,
        targets: Option<&Targets>,
    ) -> Vec<MetricValue> {
        if is_of_orders(spec.kpi) {
            return order_rows(spec.kpi, self.kpis)
                .into_iter()
                .map(|(labels, value, left)| MetricValue {
                    value: Scalar::measured(value),
                    labels,
                    accuracy: std::iter::once(accuracy.clone())
                        .chain(left.map(|units| Accuracy::unfinished(units, spec.kpi)))
                        .collect(),
                    per_replication: None,
                })
                .collect();
        }
        let inside = self.kpis.report.wip_end();
        let target = targets.and_then(|targets| targets.get(&spec.metric));
        let place = spec.place.and_then(|index| self.kpis.report.place(index));
        let censored = place.map_or((0, 0), taktsim_stats::PlaceKpis::censored);
        kpi_rows(spec, self.kpis)
            .into_iter()
            .map(|(labels, value)| {
                let mut first = accuracy.clone();
                if spec.is_target_row(labels.as_ref()) {
                    first.target = target.map(|ratio| AccuracyTarget {
                        relative: Some(ratio.as_fraction()),
                    });
                }
                let mut statements = vec![first];
                if spec.kpi == Kpi::Transit && inside > 0 {
                    #[allow(clippy::cast_precision_loss)] // A count of units in a line.
                    statements.push(Accuracy::censored(inside as f64));
                }
                statements.extend(spec.oee_statements(labels.as_ref(), censored));
                MetricValue {
                    value: Scalar::measured(value),
                    labels,
                    accuracy: statements,
                    per_replication: None,
                }
            })
            .collect()
    }
}

/// The labels of a row.
pub(crate) type Labels = std::collections::BTreeMap<String, String>;

/// One row: its labels and its value.
type KpiRow = (Option<Labels>, f64);

pub(crate) fn single_label(key: &str, value: &str) -> Labels {
    BTreeMap::from([(key.to_owned(), value.to_owned())])
}

/// The unit of a row that some run of the model can have, by its metric and the labels asked
/// for, although another run may lack it: a lead time needs a finished part, and a class or a
/// change of variant one that came. `None` for a row that no run can have.
pub(crate) fn possible_unit(
    document: &Document,
    specs: &[KpiSpec],
    metric: &str,
    labels: &[(String, String)],
) -> Option<&'static str> {
    // What a component did is counted once it did it (`View::metrics`).
    let is_count = ["created", "consumed", "delivered", "scrapped"]
        .iter()
        .filter_map(|word| {
            metric
                .strip_prefix(word)?
                .strip_prefix('(')?
                .strip_suffix(')')
        })
        .any(|id| document.components().iter().any(|entry| entry.id() == id));
    if is_count {
        return Some(ITEMS);
    }
    let spec = specs.iter().find(|spec| spec.metric == metric)?;
    let is_fixed = spec.fixed_rows().iter().any(|row| {
        labels.iter().all(|(label, value)| {
            let there = row.as_ref().and_then(|row| row.get(label));
            there == Some(value)
        })
    });
    let has_more_rows = matches!(
        spec.kpi,
        Kpi::Deliveries | Kpi::Occupancy | Kpi::Transit | Kpi::Changeovers
    ) && !labels.iter().any(|(label, _)| label == STATISTIC);
    (is_fixed || has_more_rows).then(|| spec.unit())
}

/// The rows of a KPI in this run.
fn kpi_rows(spec: &KpiSpec, facts: &KpiFacts) -> Vec<KpiRow> {
    let report = &facts.report;
    let place = spec.place.and_then(|index| report.place(index));
    match spec.kpi {
        Kpi::Deliveries => {
            let (Some(index), Some(place)) = (spec.place, place) else {
                return Vec::new();
            };
            let span = report.span();
            if span.as_nanos() == 0 {
                return Vec::new();
            }
            let per_second = |count: u64| {
                #[allow(clippy::cast_precision_loss)] // A count of delivered items.
                let count = count as f64;
                count / span.as_secs_f64()
            };
            let mut rows = vec![(None, per_second(place.delivered()))];
            rows.extend(facts.class_rows(index).into_iter().map(|row| {
                (
                    Some(single_label(row.dimension, &row.name)),
                    per_second(row.delivered),
                )
            }));
            rows
        }
        Kpi::Occupancy => {
            let mean = spec.place.map_or_else(
                || report.mean_wip(),
                |_| place.and_then(|p| p.mean_level(report)),
            );
            let by_class = facts.level_rows(spec.place).into_iter();
            mean.map(|value| (None, value))
                .into_iter()
                .chain(
                    by_class.map(|(dimension, name, mean)| {
                        (Some(single_label(dimension, &name)), mean)
                    }),
                )
                .collect()
        }
        Kpi::AwaitingRelease => {
            let mean = spec.place.map_or_else(
                || report.mean_held(),
                |_| place.and_then(|place| place.mean_held(report)),
            );
            Vec::from_iter(mean.map(|value| (None, value)))
        }
        Kpi::StateShares => place.map_or_else(Vec::new, |place| {
            spec.states
                .iter()
                .enumerate()
                .filter_map(|(state, name)| {
                    let state = u16::try_from(state).ok()?;
                    let share = place.state_share(report, state)?;
                    let labels = Labels::from([
                        ("resource".to_owned(), spec.subject.clone()),
                        ("state".to_owned(), (*name).to_owned()),
                    ]);
                    Some((Some(labels), share))
                })
                .collect()
        }),
        Kpi::InProgress => {
            let mean = place.and_then(|place| place.mean_in_progress(report));
            Vec::from_iter(mean.map(|mean| (None, mean / f64::from(spec.places))))
        }
        Kpi::Transit => place.map_or_else(Vec::new, transit_rows),
        Kpi::Outcomes | Kpi::OutcomeShares => {
            place.map_or_else(Vec::new, |place| outcome_rows(spec, place))
        }
        Kpi::Oee => place.map_or_else(Vec::new, |place| {
            oee_factors(spec, place, report)
                .into_iter()
                .zip(FACTORS)
                .filter_map(|(value, factor)| Some((Some(spec.factor_labels(factor)), value?)))
                .collect()
        }),
        Kpi::ChangeoverShare => {
            let share = place.and_then(|place| {
                let of = u128::from(place.planned_nanos(report));
                ratio(u128::from(place.changeover_nanos()), of)
            });
            Vec::from_iter(share.map(|share| (None, share)))
        }
        Kpi::Changeovers => {
            place.map_or_else(Vec::new, |place| changeover_rows(spec, place, facts))
        }
        Kpi::HeldUpShare => place.map_or_else(Vec::new, |place| held_up_rows(spec, place, report)),
        Kpi::Stops => place.map_or_else(Vec::new, |place| stop_rows(spec, place)),
        Kpi::StopLengths => place.map_or_else(Vec::new, |place| stop_length_rows(spec, place)),
        // Rows of the orders state what is left of them, so they are made apart.
        Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupCompletion
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => Vec::new(),
    }
}

/// Whether a KPI is about the orders (ADR-0056 §5).
pub(crate) const fn is_of_orders(kpi: Kpi) -> bool {
    match kpi {
        Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupCompletion
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => true,
        Kpi::Deliveries
        | Kpi::Occupancy
        | Kpi::StateShares
        | Kpi::InProgress
        | Kpi::AwaitingRelease
        | Kpi::Transit
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Oee
        | Kpi::ChangeoverShare
        | Kpi::HeldUpShare
        | Kpi::Stops
        | Kpi::StopLengths
        | Kpi::Changeovers => false,
    }
}

/// The rows of `stop_share`: the total, then one per member, those that never held it up
/// included (ADR-0057 §6); at a station, one per kind of its stops (ADR-0067 §6).
fn held_up_rows(
    spec: &KpiSpec,
    place: &PlaceKpis,
    report: &taktsim_stats::KpiReport,
) -> Vec<KpiRow> {
    if !spec.stops.is_empty() {
        return std::iter::once((None, None))
            .chain(spec.own_stops().map(|(kind, name)| {
                let labels = spec.stop_labels(name);
                (Some(labels), Some(kind))
            }))
            .filter_map(|(labels, kind)| Some((labels, place.stop_share(report, kind)?)))
            .collect();
    }
    std::iter::once((None, None))
        .chain(spec.members.iter().map(|(name, member)| {
            let labels = spec.station_labels(name);
            (Some(labels), Some(*member))
        }))
        .filter_map(|(labels, member)| Some((labels, place.held_up_share(report, member)?)))
        .collect()
}

/// The rows of `stops`: the total, then one per kind, those that never came included
/// (ADR-0067 §6).
fn stop_rows(spec: &KpiSpec, place: &PlaceKpis) -> Vec<KpiRow> {
    #[allow(clippy::cast_precision_loss)] // A count of stops.
    let number = |n: u64| n as f64;
    let begun = |kind: u16| {
        let stops = place.stops().get(&kind);
        stops.map_or(0, taktsim_stats::StopKpis::begun)
    };
    let total = spec.own_stops().map(|(kind, _)| begun(kind)).sum();
    std::iter::once((None, number(total)))
        .chain(
            spec.own_stops()
                .map(|(kind, name)| (Some(spec.stop_labels(name)), number(begun(kind)))),
        )
        .collect()
}

/// The rows of `stop_length`: per kind the mean and the longest, none for a kind of which
/// no stop ended (ADR-0067 §6).
fn stop_length_rows(spec: &KpiSpec, place: &PlaceKpis) -> Vec<KpiRow> {
    let mut rows = Vec::new();
    for (kind, name) in spec.own_stops() {
        let Some(lasted) = place
            .stops()
            .get(&kind)
            .map(taktsim_stats::StopKpis::lasted)
        else {
            continue;
        };
        let values = [
            (MEAN, lasted.mean_secs()),
            (MAX, lasted.max().map(SimDuration::as_secs_f64)),
        ];
        for (statistic, value) in values {
            rows.extend(value.map(|value| (Some(spec.length_labels(name, statistic)), value)));
        }
    }
    rows
}

/// The rows of `setups`: the total, then one per change of variant this run made, in
/// the order of their labels (ADR-0039 §7).
fn changeover_rows(spec: &KpiSpec, place: &PlaceKpis, facts: &KpiFacts) -> Vec<KpiRow> {
    #[allow(clippy::cast_precision_loss)] // A count of changeovers.
    let number = |n: u64| n as f64;
    let total: u64 = place.changes().values().sum();
    let mut rows: Vec<KpiRow> = place
        .changes()
        .iter()
        .map(|(&(dimension, from, to), count)| {
            let labels = spec.change_labels(
                &facts.class_name(dimension, from),
                &facts.class_name(dimension, to),
            );
            (Some(labels), number(*count))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    std::iter::once((None, number(total))).chain(rows).collect()
}

/// `numerator ÷ denominator` as one IEEE division of the two integers; `None` for a
/// denominator of zero.
fn ratio(numerator: u128, denominator: u128) -> Option<f64> {
    (denominator > 0).then(|| to_f64(numerator) / to_f64(denominator))
}

/// An integer as `f64`, rounded above 2^53, as every share is.
#[allow(clippy::cast_precision_loss)] // The rounding is the documented conversion.
pub(crate) const fn to_f64(n: u128) -> f64 {
    n as f64
}

/// Availability, performance, quality and OEE, each `None` where undefined (ADR-0039
/// §2 to §5). The product is of the three rounded factors, in that order; it is 0
/// when planned time had nothing made in it, whatever the others are.
fn oee_factors(
    spec: &KpiSpec,
    place: &PlaceKpis,
    report: &taktsim_stats::KpiReport,
) -> [Option<f64>; 4] {
    let planned = u128::from(place.planned_nanos(report));
    let busy = u128::from(place.productive_nanos());
    let availability = ratio(busy, planned);
    let performance = ratio(place.ideal_nanos(), u128::from(spec.places) * busy);
    let quality = if spec.outcomes.is_empty() {
        let (judged, good) = place.judged();
        ratio(u128::from(good), u128::from(judged))
    } else {
        // An Inspection's own quality is its passed share (ADR-0039 §4).
        let counts = place.outcomes();
        let total: u64 = counts.iter().sum();
        ratio(
            u128::from(counts.first().copied().unwrap_or(0)),
            u128::from(total),
        )
    };
    let oee = if planned > 0 && place.cycles() == 0 {
        Some(0.0)
    } else {
        match (availability, performance, quality) {
            (Some(a), Some(p), Some(q)) => Some(a * p * q),
            (None | Some(_), None | Some(_), None | Some(_)) => None,
        }
    };
    [availability, performance, quality, oee]
}

/// The rows of `inspected` or `outcome_shares`: the count in all and per outcome,
/// always all of them; or each outcome's share, none if nothing was decided
/// (ADR-0035 §8).
fn outcome_rows(spec: &KpiSpec, place: &PlaceKpis) -> Vec<KpiRow> {
    let counts = place.outcomes();
    let count = |position: usize| counts.get(position).copied().unwrap_or(0);
    let total: u64 = counts.iter().sum();
    #[allow(clippy::cast_precision_loss)] // Counts of inspections.
    let number = |n: u64| n as f64;
    if spec.kpi == Kpi::Outcomes {
        std::iter::once((None, number(total)))
            .chain(spec.outcomes.iter().enumerate().map(|(position, name)| {
                (Some(single_label(OUTCOME, name)), number(count(position)))
            }))
            .collect()
    } else if total == 0 {
        Vec::new()
    } else {
        spec.outcomes
            .iter()
            .enumerate()
            .map(|(position, name)| {
                (
                    Some(spec.outcome_labels(name)),
                    number(count(position)) / number(total),
                )
            })
            .collect()
    }
}

/// The statistics of a lead time, in the order of its rows.
const STATISTICS: [(&str, Option<u8>); 7] = [
    (MEAN, None),
    ("min", None),
    ("p50", Some(50)),
    ("p90", Some(90)),
    ("p95", Some(95)),
    ("p99", Some(99)),
    ("max", None),
];

fn transit_rows(place: &PlaceKpis) -> Vec<KpiRow> {
    let times: &LeadTimes = place.lead_times();
    let Some(mean) = times.mean_secs() else {
        return Vec::new();
    };
    STATISTICS
        .iter()
        .filter_map(|(word, percent)| {
            let value = match (*word, percent) {
                (MEAN, _) => mean,
                (_, Some(percent)) => times.percentile(*percent)?.as_secs_f64(),
                ("min", None) => times.min()?.as_secs_f64(),
                (_, None) => times.max()?.as_secs_f64(),
            };
            Some((Some(single_label(STATISTIC, word)), value))
        })
        .collect()
}

/// What the model declares: each text in `observe` or `experiment.precision`, once.
#[derive(Debug, Clone)]
pub(crate) struct Declared {
    pub(crate) text: String,
    function: String,
    args: Vec<String>,
    target: Option<Ratio>,
}

impl Declared {
    /// The metrics it asks for.
    pub(crate) fn metric_names(&self) -> Vec<String> {
        if self.args.is_empty() {
            vec![format!("{}()", self.function)]
        } else {
            self.args
                .iter()
                .map(|arg| format!("{}({arg})", self.function))
                .collect()
        }
    }
}

/// Everything `document` declares, sorted by text.
pub(crate) fn declared(document: &Document) -> Vec<Declared> {
    let mut all: BTreeMap<String, Declared> = BTreeMap::new();
    let read = |observable: &taktsim_model::Observable, target: Option<Ratio>| {
        let ExprKind::Call(call) = observable.expr().clone().into_kind() else {
            return None;
        };
        Some(Declared {
            text: observable.text().to_owned(),
            function: call.name.value.as_str().to_owned(),
            args: call
                .args
                .iter()
                .map(|arg| arg.value.as_str().to_owned())
                .collect(),
            target,
        })
    };
    for observable in document.observe() {
        if let Some(entry) = read(observable, None) {
            all.insert(entry.text.clone(), entry);
        }
    }
    for precision in document.experiment().precision() {
        if let Some(entry) = read(precision.observable(), Some(precision.target())) {
            all.insert(entry.text.clone(), entry);
        }
    }
    all.into_values().collect()
}

/// The metric a KPI gives for one component, or for the whole system.
#[derive(Debug, Clone)]
pub(crate) struct KpiSpec {
    /// Its name, the canonical text of an observable that answers it.
    pub(crate) metric: String,
    pub(crate) kpi: Kpi,
    /// The component's id; empty for the system.
    subject: String,
    /// The component's position; `None` for the system.
    place: Option<usize>,
    /// The states of its type.
    states: Vec<&'static str>,
    /// The outcomes of its type.
    outcomes: &'static [&'static str],
    /// The components it is made of, by id and position, such as a line's stations.
    members: Vec<(String, u32)>,
    /// The kinds of stop it has of its own.
    stops: Vec<OwnStop>,
    /// What `utilization` divides by.
    places: u32,
    /// Whether some variant's ideal time is its mean time (ADR-0039 §6).
    ideal_not_stated: bool,
    /// The orders of the model, for a KPI of theirs.
    orders: Vec<String>,
    /// Every declared text it answers, sorted.
    pub(crate) observables: Vec<String>,
}

impl KpiSpec {
    /// The unit of its rows.
    pub(crate) const fn unit(&self) -> &'static str {
        kpi_unit(self.kpi)
    }

    /// The labels of OEE's row of `factor`.
    fn factor_labels(&self, factor: &str) -> Labels {
        Labels::from([
            (FACTOR.to_owned(), factor.to_owned()),
            ("resource".to_owned(), self.subject.clone()),
        ])
    }

    /// The labels of the row of `station`, one of its members.
    fn station_labels(&self, station: &str) -> Labels {
        Labels::from([
            ("resource".to_owned(), self.subject.clone()),
            (STATION.to_owned(), station.to_owned()),
        ])
    }

    /// The kinds of its stops, each by its place in the trace and its name.
    fn own_stops(&self) -> impl Iterator<Item = (u16, &str)> {
        (0..=u16::MAX).zip(self.stops.iter().map(|stop| stop.name.as_str()))
    }

    /// The labels of the row of `stop`, one of the kinds of its stops.
    fn stop_labels(&self, stop: &str) -> Labels {
        Labels::from([
            ("resource".to_owned(), self.subject.clone()),
            (STOP.to_owned(), stop.to_owned()),
        ])
    }

    /// The labels of a statistic of the lengths of its stops of the kind `stop`.
    fn length_labels(&self, stop: &str, statistic: &str) -> Labels {
        let mut labels = self.stop_labels(stop);
        labels.insert(STATISTIC.to_owned(), statistic.to_owned());
        labels
    }

    /// The labels of the row of a change of variant.
    fn change_labels(&self, from: &str, to: &str) -> Labels {
        Labels::from([
            ("from".to_owned(), from.to_owned()),
            ("resource".to_owned(), self.subject.clone()),
            ("to".to_owned(), to.to_owned()),
        ])
    }

    /// What an OEE row states beyond its first statement (ADR-0039 §6): cycles not yet
    /// judged on `quality` and `oee`, and an ideal time no key states on
    /// `performance` and `oee`. `censored` is the cycles and the units inside.
    pub(crate) fn oee_statements(
        &self,
        labels: Option<&Labels>,
        (cycles, units): (u64, u64),
    ) -> Vec<Accuracy> {
        #[allow(clippy::cast_precision_loss)] // A count of units in a line.
        let unjudged = (units > 0).then(|| Accuracy::unjudged(units as f64, Some(cycles)));
        self.oee_entries(labels, unjudged)
    }

    /// The statements of [`Self::oee_statements`], with the `censored` entry given.
    pub(crate) fn oee_entries(
        &self,
        labels: Option<&Labels>,
        unjudged: Option<Accuracy>,
    ) -> Vec<Accuracy> {
        if self.kpi != Kpi::Oee {
            return Vec::new();
        }
        let factor = labels
            .and_then(|l| l.get(FACTOR))
            .map_or("", String::as_str);
        let mut statements = Vec::new();
        if matches!(factor, "quality" | "oee") {
            statements.extend(unjudged);
        }
        if self.ideal_not_stated && matches!(factor, "performance" | "oee") {
            statements.push(Accuracy::ideal_time_not_stated(&self.subject));
        }
        statements
    }

    /// The labels of the share of outcome `name`.
    fn outcome_labels(&self, name: &str) -> Labels {
        Labels::from([
            (OUTCOME.to_owned(), name.to_owned()),
            ("resource".to_owned(), self.subject.clone()),
        ])
    }

    /// The labels of a row per order, in the order of the list.
    fn order_labels(&self) -> impl Iterator<Item = Option<Labels>> {
        self.orders
            .iter()
            .map(|order| Some(single_label(ORDER, order)))
    }

    /// Whether a row with these labels is one a declared precision covers (ADR-0025 §5).
    pub(crate) fn is_target_row(&self, labels: Option<&Labels>) -> bool {
        match self.kpi {
            Kpi::Deliveries
            | Kpi::Outcomes
            | Kpi::Occupancy
            | Kpi::HeldUpShare
            | Kpi::Stops => labels.is_none(),
            Kpi::AwaitingRelease
            | Kpi::StateShares
            | Kpi::InProgress
            | Kpi::OutcomeShares
            | Kpi::ChangeoverShare => true,
            Kpi::Transit | Kpi::StopLengths => {
                labels.is_some_and(|l| l.get(STATISTIC).is_some_and(|s| s == MEAN))
            }
            // The product alone: the factors move with it (ADR-0039 §6).
            Kpi::Oee => labels.is_some_and(|l| l.get(FACTOR).is_some_and(|f| f == "oee")),
            Kpi::Changeovers
            // The loader refuses a precision for the orders (ADR-0056 §5).
            | Kpi::GroupStatuses
            | Kpi::GroupsOnTime
            | Kpi::GroupsOnTimeInFull
            | Kpi::GroupLateness
            | Kpi::GroupCompletion
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses => false,
        }
    }

    /// The labels of a total, and of a row per kind of its stops.
    fn stop_fixed_rows(&self) -> Vec<Option<Labels>> {
        std::iter::once(None)
            .chain(
                self.own_stops()
                    .map(|(_, name)| Some(self.stop_labels(name))),
            )
            .collect()
    }

    /// The labels of its rows that the model determines, in order. A `Deliveries`
    /// metric also has class rows, which the runs determine.
    pub(crate) fn fixed_rows(&self) -> Vec<Option<Labels>> {
        match self.kpi {
            Kpi::Deliveries
            | Kpi::Occupancy
            | Kpi::AwaitingRelease
            | Kpi::InProgress
            | Kpi::ChangeoverShare
            | Kpi::Changeovers
            | Kpi::GroupLosses => {
                vec![None]
            }
            Kpi::GroupStatuses => STATUSES
                .iter()
                .map(|status| Some(single_label(STATUS, status)))
                .collect(),
            Kpi::GroupsOnTime | Kpi::GroupsOnTimeInFull => {
                std::iter::once(None).chain(self.order_labels()).collect()
            }
            Kpi::GroupLateness | Kpi::GroupLeadTime => [MEAN, MAX]
                .into_iter()
                .map(|word| Some(single_label(STATISTIC, word)))
                .chain(self.order_labels())
                .collect(),
            Kpi::GroupCompletion => std::iter::once(Some(single_label(STATISTIC, MAX)))
                .chain(self.order_labels())
                .collect(),
            Kpi::Stops => self.stop_fixed_rows(),
            Kpi::HeldUpShare if !self.stops.is_empty() => self.stop_fixed_rows(),
            Kpi::StopLengths => self
                .own_stops()
                .flat_map(|(_, name)| {
                    [MEAN, MAX].map(|statistic| Some(self.length_labels(name, statistic)))
                })
                .collect(),
            Kpi::HeldUpShare => std::iter::once(None)
                .chain(
                    self.members
                        .iter()
                        .map(|(name, _)| Some(self.station_labels(name))),
                )
                .collect(),
            Kpi::Oee => FACTORS
                .iter()
                .map(|factor| Some(self.factor_labels(factor)))
                .collect(),
            Kpi::StateShares => self
                .states
                .iter()
                .map(|name| {
                    Some(Labels::from([
                        ("resource".to_owned(), self.subject.clone()),
                        ("state".to_owned(), (*name).to_owned()),
                    ]))
                })
                .collect(),
            Kpi::Transit => STATISTICS
                .iter()
                .map(|(word, _)| Some(single_label(STATISTIC, word)))
                .collect(),
            Kpi::Outcomes => std::iter::once(None)
                .chain(
                    self.outcomes
                        .iter()
                        .map(|name| Some(single_label(OUTCOME, name))),
                )
                .collect(),
            Kpi::OutcomeShares => self
                .outcomes
                .iter()
                .map(|name| Some(self.outcome_labels(name)))
                .collect(),
        }
    }
}

/// The tightest target on each metric: a half-width within it is within the others
/// (ADR-0025 §5).
pub(crate) type Targets = BTreeMap<String, Ratio>;

/// Every KPI's metrics for `document`: sorted by KPI name, then the system's, then in
/// model order. Whether a component has a KPI is its signature's word, so this names no
/// component type (ADR-0025 §2).
pub(crate) fn kpi_specs<D: Domain>(registry: &Registry<D>, document: &Document) -> Vec<KpiSpec> {
    let declared = declared(document);
    let answering = |metric: &str| -> Vec<String> {
        declared
            .iter()
            .filter(|entry| entry.metric_names().iter().any(|name| name == metric))
            .map(|entry| entry.text.clone())
            .collect()
    };
    let mut specs = Vec::new();
    let places = Places::of(registry, document);
    for (name, signature, kpi) in registry.kpis() {
        // A model without orders has no row of them.
        let of_orders = is_of_orders(kpi);
        if of_orders && places.orders().next().is_none() {
            continue;
        }
        let has_system_row = match kpi {
            Kpi::Occupancy
            | Kpi::AwaitingRelease
            | Kpi::GroupStatuses
            | Kpi::GroupsOnTime
            | Kpi::GroupsOnTimeInFull
            | Kpi::GroupLateness
            | Kpi::GroupCompletion
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses => true,
            Kpi::Deliveries
            | Kpi::StateShares
            | Kpi::InProgress
            | Kpi::Transit
            | Kpi::Outcomes
            | Kpi::OutcomeShares
            | Kpi::Oee
            | Kpi::ChangeoverShare
            | Kpi::HeldUpShare
            | Kpi::Stops
            | Kpi::StopLengths
            | Kpi::Changeovers => false,
        };
        if has_system_row && signature.arity().allows(0) {
            let metric = format!("{name}()");
            specs.push(KpiSpec {
                observables: answering(&metric),
                metric,
                kpi,
                subject: String::new(),
                place: None,
                states: Vec::new(),
                outcomes: &[],
                members: Vec::new(),
                stops: Vec::new(),
                places: 1,
                ideal_not_stated: false,
                orders: if of_orders {
                    places.orders().map(str::to_owned).collect()
                } else {
                    Vec::new()
                },
            });
        }
        if !signature.arity().allows(1) {
            continue;
        }
        for (position, entry) in document.components().iter().enumerate() {
            let accepted = signature
                .accepts()
                .is_none_or(|types| types.contains(entry.type_name()));
            if accepted && registry.needs_key(entry, kpi).is_none() {
                let metric = format!("{name}({})", entry.id());
                specs.push(KpiSpec {
                    observables: answering(&metric),
                    metric,
                    kpi,
                    subject: entry.id().to_owned(),
                    place: Some(position),
                    states: registry.roles().states_of(document, entry),
                    outcomes: registry.roles().outcomes(entry.type_name()),
                    members: places.members(position).to_vec(),
                    stops: places.stops(position).to_vec(),
                    places: registry.places(entry),
                    ideal_not_stated: places.ideal_not_stated(position),
                    orders: Vec::new(),
                });
            }
        }
    }
    specs
}

/// The tightest declared target on each metric.
pub(crate) fn targets(document: &Document) -> Targets {
    let mut targets = Targets::new();
    for entry in declared(document) {
        let Some(target) = entry.target else {
            continue;
        };
        for metric in entry.metric_names() {
            let tighter = targets
                .get(&metric)
                .is_none_or(|known| target.as_fraction() < known.as_fraction());
            if tighter {
                targets.insert(metric, target);
            }
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use taktsim_components::{Flow, FlowMessage, RunOptions, standard};
    use taktsim_model::{Format, Loader};
    use taktsim_units::Count;

    use super::*;

    /// The guard behind `run.metrics_differ`: on a correct run the fold equals the
    /// engine's counters, so only a hand-made disagreement shows that each of the
    /// four sums is compared, and reported with its name, sum and counter.
    /// The fold of a run of a short line, for its KPI facts.
    fn folded_line() -> Fold {
        let registry = standard().unwrap();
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
        let places = Places::of(&registry, model.document());
        fold::<_, Flow>(
            TraceReader::<_, FlowMessage>::new(trace.as_slice()).unwrap(),
            &places,
            Window::WHOLE,
        )
        .unwrap()
    }

    #[test]
    fn each_sum_that_differs_from_the_engine_is_reported() {
        // The rows are made by hand; the rest is a real fold's, which
        // `differs_from` does not read.
        let fold = Fold {
            rows: vec![
                Row {
                    created: 3,
                    delivered: 1,
                    scrapped: 0,
                    consumed: 0,
                },
                Row {
                    created: 1,
                    delivered: 1,
                    scrapped: 1,
                    consumed: 1,
                },
            ],
            last_event: SimTime::from_nanos(0),
            recent: Vec::new(),
            ..folded_line()
        };
        let same = ItemCounts {
            created: Count::new(4),
            held: Count::new(1),
            in_transit: Count::ZERO,
            delivered: Count::new(2),
            scrapped: Count::new(1),
            consumed: Count::new(1),
        };
        assert_eq!(fold.differs_from(&same), None);
        // Held and in transit are not in the trace, so not compared.
        let elsewhere = ItemCounts {
            held: Count::ZERO,
            in_transit: Count::new(9),
            ..same
        };
        assert_eq!(fold.differs_from(&elsewhere), None);
        let cases = [
            (
                ItemCounts {
                    created: Count::new(5),
                    ..same
                },
                ("created", 4, 5),
            ),
            (
                ItemCounts {
                    delivered: Count::new(3),
                    ..same
                },
                ("delivered", 2, 3),
            ),
            (
                ItemCounts {
                    scrapped: Count::ZERO,
                    ..same
                },
                ("scrapped", 1, 0),
            ),
            (
                ItemCounts {
                    consumed: Count::new(7),
                    ..same
                },
                ("consumed", 1, 7),
            ),
        ];
        for (counts, expected) in cases {
            assert_eq!(fold.differs_from(&counts), Some(expected), "{expected:?}");
        }
    }

    /// `recent` is the last `RECENT` records, oldest first, however long the trace:
    /// every run folds its whole trace, which must stream, not stay in memory.
    #[test]
    fn recent_is_the_last_records_oldest_first() {
        let registry = standard().unwrap();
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
        let places = Places::of(&registry, model.document());
        let folded = fold::<_, Flow>(
            TraceReader::<_, FlowMessage>::new(trace.as_slice()).unwrap(),
            &places,
            Window::WHOLE,
        )
        .unwrap();

        let mut reader = TraceReader::<_, FlowMessage>::new(trace.as_slice()).unwrap();
        let names = reader.header().components.clone();
        let mut every = Vec::new();
        while let Some(record) = reader.next_record().unwrap() {
            every.push(record.display(&names).to_string());
        }
        assert!(every.len() > 2 * RECENT, "{} records", every.len());
        assert_eq!(folded.recent.len(), RECENT);
        assert_eq!(folded.recent, every[every.len() - RECENT..]);
    }

    /// Whether `x` lies within one unit in its last place of `n / d`, in exact
    /// integer arithmetic: (m − 1) · 2^e ≤ n / d ≤ (m + 1) · 2^e for x = m · 2^e.
    fn within_one_ulp(value: f64, numerator: u128, denominator: u128) -> bool {
        assert!(denominator > 0);
        if numerator == 0 {
            return value == 0.0;
        }
        let bits = value.to_bits();
        let field = (bits >> 52) & 0x7ff;
        // A ratio of nanoseconds or counts is positive, normal and below 2^53.
        assert!(value > 0.0 && field > 0 && field < 1075, "{value}");
        let mantissa = u128::from((bits & ((1 << 52) - 1)) | (1 << 52));
        let shift = u32::try_from(1075 - field).unwrap();
        let scaled = numerator
            .checked_mul(1_u128.checked_shl(shift).unwrap())
            .unwrap();
        (mantissa - 1) * denominator <= scaled && scaled <= (mantissa + 1) * denominator
    }

    /// `value` within 4 ulps of a state's rounded share over 1 − `off`'s.
    fn assert_near_shares(value: f64, state: Option<f64>, off: Option<f64>) {
        let from_shares = state.unwrap() / (1.0 - off.unwrap_or(0.0));
        assert!(
            (value - from_shares).abs() <= 4.0 * f64::EPSILON * value.max(f64::MIN_POSITIVE),
            "{value} against {from_shares}"
        );
    }

    #[test]
    fn within_one_ulp_is_exact() {
        assert!(within_one_ulp(1.0 / 3.0, 1, 3));
        assert!(within_one_ulp(
            f64::from_bits((1.0_f64 / 3.0).to_bits() + 1),
            1,
            3
        ));
        assert!(!within_one_ulp(
            f64::from_bits((1.0_f64 / 3.0).to_bits() + 2),
            1,
            3
        ));
        assert!(!within_one_ulp(0.5, 1, 3));
        assert!(within_one_ulp(0.0, 0, 7) && !within_one_ulp(0.1, 0, 7));
    }

    /// A line drawn from ADR-0039 §5's cases, with a seed and where its KPIs start:
    /// capacity 1 to 3, two variants with setups or none, failures or none, an
    /// Inspection or none, a calendar or none, and a warm-up of up to 30 min.
    fn generated_line() -> impl Strategy<Value = (String, u64, u64, bool)> {
        (
            1_u8..=3,
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            0_u64..1000,
            0_u64..1800,
        )
            .prop_map(
                |(capacity, variants, failures, inspection, calendar, seed, warm_up)| {
                    let source = if variants {
                        "{id: source, type: Source, interarrival: {dist: exponential, mean: 40s}, variants: {a: 60%, b: 40%}}"
                    } else {
                        "{id: source, type: Source, interarrival: {dist: exponential, mean: 40s}}"
                    };
                    let setup = if variants { ", setup: {per_variant: 20s}" } else { "" };
                    let fails = if failures {
                        ", mtbf: {dist: exponential, mean: 40min}, mttr: {dist: exponential, mean: 4min}"
                    } else {
                        ""
                    };
                    let mut components = vec![
                        source.to_owned(),
                        "{id: buf, type: Buffer, capacity: 5 parts}".to_owned(),
                        format!(
                            "{{id: cut, type: Machine, cycle_time: {{dist: exponential, mean: 50s}}, \
                             capacity: {capacity} parts{setup}{fails}}}"
                        ),
                    ];
                    let mut flow = "source, buf, cut".to_owned();
                    if inspection {
                        components.push(
                            "{id: qc, type: Inspection, inspection_time: 20s, scrap_rate: 10%, \
                             rework_rate: 10%, rework_to: cut}"
                                .to_owned(),
                        );
                        flow.push_str(", qc");
                    }
                    components.push("{id: sink, type: Sink}".to_owned());
                    flow.push_str(", sink");
                    let mut experiment = "horizon: 2h".to_owned();
                    let mut shifts = String::new();
                    if calendar {
                        components.insert(
                            0,
                            "{id: cal, type: ShiftCalendar, pattern: [\
                             {shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"07:00\", breaks: [{from: \"06:30\", to: \"06:40\"}]}, \
                             {shift: late, days: [mon, tue, wed, thu, fri], from: \"07:00\", to: \"07:30\"}]}"
                                .to_owned(),
                        );
                        experiment.push_str(", start: \"2026-03-23T06:00:00+01:00\"");
                        let applies = if inspection { "[cut, qc]" } else { "[cut]" };
                        let clocks = if failures { ", repairs: pause, failures: pause" } else { "" };
                        shifts = format!(
                            "shifts:\n  - {{calendar: cal, applies_to: {applies}, work: pause{clocks}}}\n"
                        );
                    }
                    let yaml = format!(
                        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, {experiment}}}\n\
                         components:\n  - {}\nflow:\n  - [{flow}]\n{shifts}",
                        components.join("\n  - ")
                    );
                    (yaml, seed, warm_up, variants)
                },
            )
    }

    /// One report's OEE and setup share against the fold's own integers (ADR-0039 §1
    /// to §5, §7): planned time is the window less the state `off`, each factor is
    /// within 1 ulp of its integer ratio, availability and setup share within 4 ulps
    /// of the rounded `state_shares` over 1 − `off`, and `oee` the product bit for bit.
    fn check_report(specs: &[KpiSpec], facts: &KpiFacts, variants: bool) {
        let report = &facts.report;
        let span = u128::from(report.end().as_nanos() - report.start().as_nanos());
        for spec in specs {
            let Some(place) = spec.place.and_then(|index| report.place(index)) else {
                continue;
            };
            let state = |name: &str| spec.states.iter().position(|s| *s == name);
            let nanos = |name: &str| state(name).map_or(0, |i| u128::from(place.state_nanos()[i]));
            let planned = span - nanos("off");
            let busy = nanos("busy");
            let setup = nanos("setup");
            let rows = kpi_rows(spec, facts);
            let row = |factor: &str| {
                rows.iter()
                    .find(|(labels, _)| {
                        labels
                            .as_ref()
                            .is_some_and(|l| l.get(FACTOR).is_some_and(|f| f == factor))
                    })
                    .map(|(_, value)| *value)
            };
            let share = |name: &str| {
                state(name).and_then(|i| place.state_share(report, u16::try_from(i).unwrap()))
            };
            match spec.kpi {
                Kpi::Oee => {
                    // The getters are the state integrals of the roles.
                    assert_eq!(u128::from(place.planned_nanos(report)), planned);
                    assert_eq!(u128::from(place.productive_nanos()), busy);
                    let availability = row("availability");
                    assert_eq!(availability.is_some(), planned > 0);
                    if let Some(a) = availability {
                        assert!(within_one_ulp(a, busy, planned), "{a}: {busy} / {planned}");
                        assert!((0.0..=1.0).contains(&a));
                        assert_near_shares(a, share("busy"), share("off"));
                    }
                    let capacity = u128::from(spec.places);
                    let ideal = place.ideal_nanos();
                    if !variants {
                        // One ideal time: the mean, 50 s at `cut`, 20 s at `qc`.
                        let each = if spec.outcomes.is_empty() { 50 } else { 20 };
                        assert_eq!(ideal, u128::from(place.cycles()) * each * 1_000_000_000);
                    }
                    let performance = row("performance");
                    assert_eq!(performance.is_some(), busy > 0);
                    if let Some(p) = performance {
                        assert!(within_one_ulp(p, ideal, capacity * busy), "{p}");
                    }
                    let (n, d) = if spec.outcomes.is_empty() {
                        let (judged, good) = place.judged();
                        (good, judged)
                    } else {
                        let outcomes = place.outcomes();
                        (outcomes[0], outcomes.iter().sum())
                    };
                    let quality = row("quality");
                    assert_eq!(quality.is_some(), d > 0);
                    if let Some(q) = quality {
                        assert!(within_one_ulp(q, n.into(), d.into()), "{q}: {n} / {d}");
                        assert!((0.0..=1.0).contains(&q));
                    }
                    let oee = row("oee");
                    if planned > 0 && place.cycles() == 0 {
                        assert_eq!(oee, Some(0.0));
                    } else if let (Some(a), Some(p), Some(q)) = (availability, performance, quality)
                    {
                        assert_eq!(oee.map(f64::to_bits), Some((a * p * q).to_bits()));
                    } else {
                        assert_eq!(oee, None);
                    }
                }
                Kpi::ChangeoverShare => {
                    assert_eq!(u128::from(place.changeover_nanos()), setup);
                    let value = rows.first().map(|(_, value)| *value);
                    assert_eq!(value.is_some(), planned > 0);
                    if let Some(s) = value {
                        assert!(within_one_ulp(s, setup, planned), "{s}");
                        assert_near_shares(s, share("setup"), share("off"));
                    }
                }
                Kpi::Deliveries
                | Kpi::HeldUpShare
                | Kpi::Stops
                | Kpi::StopLengths
                | Kpi::GroupStatuses
                | Kpi::GroupsOnTime
                | Kpi::GroupsOnTimeInFull
                | Kpi::GroupLateness
                | Kpi::GroupCompletion
                | Kpi::GroupLeadTime
                | Kpi::GroupLosses
                | Kpi::Occupancy
                | Kpi::AwaitingRelease
                | Kpi::StateShares
                | Kpi::InProgress
                | Kpi::Transit
                | Kpi::Outcomes
                | Kpi::OutcomeShares
                | Kpi::Changeovers => {}
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

        /// ADR-0039's `availability_reads_from_state_shares`, and the half of
        /// `oee_is_the_product_of_its_factors` that needs the fold's integers: in the
        /// run's window and every shift, each factor and the setup share against the
        /// integers of the fold (`PlaceKpis`' nanoseconds and counts).
        #[test]
        fn availability_reads_from_state_shares(line in generated_line()) {
            let (yaml, seed, warm_up, variants) = line;
            let registry = standard().unwrap();
            let model = Loader::new(registry.catalog()).load_str(&yaml, Format::Yaml).unwrap();
            let (trace, _) = registry
                .prepare(&model, RunOptions::new().seed(seed))
                .unwrap()
                .run_traced(Vec::new())
                .unwrap();
            let places = Places::of(&registry, model.document());
            let start = SimTime::from_nanos(warm_up * 1_000_000_000);
            let folded = fold::<_, Flow>(
                TraceReader::<_, FlowMessage>::new(trace.as_slice()).unwrap(),
                &places,
                Window::from(start),
            )
            .unwrap();
            let specs = kpi_specs(&registry, model.document());
            check_report(&specs, &folded.kpis, variants);
            for report in folded.kpis.shifts.iter().flatten() {
                check_report(&specs, &folded.kpis.over(report), variants);
            }
        }
    }
}
