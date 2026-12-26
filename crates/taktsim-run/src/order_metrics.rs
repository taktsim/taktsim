//! The metrics of the orders at the end of a run (ADR-0056 §5): which were on time, how
//! late each was, when it was complete, how long it took and what it lost.

use taktsim_components::Kpi;

use crate::facts::KpiFacts;
use crate::metrics::{Labels, MAX, MEAN, ORDER, STATISTIC, STATUS, STATUSES, single_label, to_f64};

/// One row of the orders: its labels, its value, and the units left where the truth is
/// larger, since an order was not complete.
pub(crate) type OrderRow = (Option<Labels>, f64, Option<f64>);

/// One order at the end of a run, in nanoseconds from its start.
struct OrderEnd<'a> {
    name: &'a str,
    release: i128,
    due: i128,
    /// When it was complete.
    complete: Option<i128>,
    /// Its units in the line and not yet released.
    left: u64,
    /// Its units scrapped.
    scrapped: u64,
}

impl OrderEnd<'_> {
    fn on_time(&self) -> bool {
        self.complete.is_some_and(|at| at <= self.due)
    }

    fn labels(&self) -> Labels {
        single_label(ORDER, self.name)
    }
}

/// The rows of a KPI of the orders: the value over the list, then one row per order it
/// covers, in the order of the list. None in a model without orders, and none for a KPI
/// that is not about them.
pub(crate) fn order_rows(kpi: Kpi, facts: &KpiFacts) -> Vec<OrderRow> {
    if facts.groups.is_empty() {
        return Vec::new();
    }
    let end = i128::from(facts.report.end().as_nanos());
    let orders: Vec<OrderEnd<'_>> = facts
        .groups
        .iter()
        .map(|(asked, got)| OrderEnd {
            name: &asked.name,
            release: asked.release,
            due: asked.due,
            complete: got
                .complete_at(asked.items)
                .map(|at| i128::from(at.as_nanos())),
            left: got.inside + asked.items.saturating_sub(got.released),
            scrapped: got.removed,
        })
        .collect();
    // An order due after the end is not judged, complete or not.
    let due: Vec<&OrderEnd<'_>> = orders.iter().filter(|order| order.due <= end).collect();
    match kpi {
        Kpi::GroupStatuses => statuses(&due, orders.len()),
        Kpi::GroupsOnTime => share_of(&due, OrderEnd::on_time),
        Kpi::GroupsOnTimeInFull => share_of(&due, |order| order.on_time() && order.scrapped == 0),
        Kpi::GroupLateness => lateness(&due, end),
        Kpi::GroupCompletion => completion(&orders),
        Kpi::GroupLeadTime => lead_time(&orders, end),
        Kpi::GroupLosses => losses(&orders, facts.groups_removed),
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
        | Kpi::Changeovers => Vec::new(),
    }
}

/// How many of `all` orders are on time, late, open and not due.
fn statuses(due: &[&OrderEnd<'_>], all: usize) -> Vec<OrderRow> {
    let punctual = due.iter().filter(|order| order.on_time()).count();
    let open = due.iter().filter(|order| order.complete.is_none()).count();
    let counts = [punctual, due.len() - punctual - open, open, all - due.len()];
    STATUSES
        .iter()
        .zip(counts)
        .map(|(status, count)| (Some(single_label(STATUS, status)), number(count), None))
        .collect()
}

/// The share of the orders `due` of which `holds` is true, then each, 1 or 0.
fn share_of<'a>(due: &[&OrderEnd<'a>], holds: impl Fn(&OrderEnd<'a>) -> bool) -> Vec<OrderRow> {
    if due.is_empty() {
        return Vec::new();
    }
    let count = due.iter().filter(|order| holds(order)).count();
    std::iter::once((None, number(count) / number(due.len()), None))
        .chain(due.iter().map(|order| {
            let value = if holds(order) { 1.0 } else { 0.0 };
            (Some(order.labels()), value, None)
        }))
        .collect()
}

/// An open order counts up to the end.
fn lateness(due: &[&OrderEnd<'_>], end: i128) -> Vec<OrderRow> {
    let late = |order: &OrderEnd<'_>| order.complete.unwrap_or(end) - order.due;
    let values: Vec<i128> = due.iter().map(|order| late(order)).collect();
    statistics(&values, units_left(due.iter().copied()))
        .into_iter()
        .chain(due.iter().map(|order| {
            let left = units_left(std::iter::once(*order));
            (Some(order.labels()), seconds(late(order)), left)
        }))
        .collect()
}

/// When the whole list was done, if it was, then each complete order.
fn completion(orders: &[OrderEnd<'_>]) -> Vec<OrderRow> {
    let whole: Option<Vec<i128>> = orders.iter().map(|order| order.complete).collect();
    whole
        .and_then(|whole| whole.into_iter().max())
        .map(|last| (Some(single_label(STATISTIC, MAX)), seconds(last), None))
        .into_iter()
        .chain(
            orders
                .iter()
                .filter_map(|order| Some((Some(order.labels()), seconds(order.complete?), None))),
        )
        .collect()
}

fn lead_time(orders: &[OrderEnd<'_>], end: i128) -> Vec<OrderRow> {
    let time = |order: &OrderEnd<'_>| order.complete.map(|at| at - order.release);
    let values: Vec<i128> = orders.iter().filter_map(time).collect();
    let released = orders.iter().filter(|order| order.release <= end);
    statistics(&values, units_left(released))
        .into_iter()
        .chain(
            orders
                .iter()
                .filter_map(|order| Some((Some(order.labels()), seconds(time(order)?), None))),
        )
        .collect()
}

/// `all` counts a unit of two orders once.
fn losses(orders: &[OrderEnd<'_>], all: u64) -> Vec<OrderRow> {
    std::iter::once((None, to_f64(all.into()), None))
        .chain(
            orders
                .iter()
                .filter(|order| order.scrapped > 0)
                .map(|order| (Some(order.labels()), to_f64(order.scrapped.into()), None)),
        )
        .collect()
}

/// A count of orders.
#[allow(clippy::cast_precision_loss)] // At most 65,535.
fn number(count: usize) -> f64 {
    count as f64
}

/// Nanoseconds in seconds.
#[allow(clippy::cast_precision_loss)] // The rounding is the documented conversion.
fn seconds(nanos: i128) -> f64 {
    nanos as f64 / 1e9
}

/// The mean of `values` in seconds, from their exact sum.
fn mean_seconds(values: &[i128]) -> Option<f64> {
    (!values.is_empty()).then(|| seconds(values.iter().sum()) / number(values.len()))
}

/// The units left of the orders among `orders` that are not complete, in all; `None` if
/// every one is.
fn units_left<'a>(orders: impl Iterator<Item = &'a OrderEnd<'a>>) -> Option<f64> {
    orders
        .filter(|order| order.complete.is_none())
        .map(|order| u128::from(order.left))
        .reduce(|a, b| a + b)
        .map(to_f64)
}

/// The mean and the largest of `values`, in seconds, each with the units left.
fn statistics(values: &[i128], left: Option<f64>) -> Vec<OrderRow> {
    let largest = values.iter().max().map(|value| seconds(*value));
    [(MEAN, mean_seconds(values)), (MAX, largest)]
        .into_iter()
        .filter_map(|(word, value)| Some((Some(single_label(STATISTIC, word)), value?, left)))
        .collect()
}
