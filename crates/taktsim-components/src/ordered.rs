//! What a Source releases for its orders (ADR-0056 §6), read from the trace: not more
//! units than an order asks for, none before its release date, each unit of such a Source
//! with the order it is of, and the orders in the turn its release rule gives.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use taktsim_core::{ComponentId, ItemId, TraceRecord, Violation};
use taktsim_model::Document;
use taktsim_units::SimTime;

use crate::flow::{Plan, plans};
use crate::message::FlowMessage;
use crate::run::Audit;

/// What one order allows, and what it has got.
struct Allowed {
    /// The Source that releases it, by its place in the model.
    by: usize,
    /// Its place in that Source's plan.
    at: usize,
    release: SimTime,
    units: u64,
    given: u64,
}

/// The orders of one Source that have not started, and the one that has.
struct Turn {
    plan: Plan,
    /// The first order whose release date had not come at the last start.
    waiting: usize,
    /// The orders before it that have not started, by rank.
    ready: BTreeSet<(Reverse<u8>, usize)>,
    /// The order given out in part.
    current: Option<usize>,
}

impl Turn {
    /// The order whose unit is to come at `time`.
    fn next(&mut self, time: SimTime) -> Option<usize> {
        while let Some(order) = self.plan.orders.get(self.waiting)
            && order.from <= time
        {
            self.ready.insert(self.plan.rank(self.waiting));
            self.waiting += 1;
        }
        self.current
            .or_else(|| self.ready.first().map(|(_, at)| *at))
    }
}

/// The account of one run.
pub(crate) struct Ordered {
    /// By component, for one that releases orders.
    releases: Vec<Option<Turn>>,
    /// By the order's place in the model's list.
    orders: BTreeMap<u32, Allowed>,
    /// A unit just created whose order is not said yet.
    unsaid: Option<(ComponentId, ItemId)>,
}

type Checked = Result<(), (ComponentId, Violation)>;

const ASKED: &str = "a Source releases no more units than an order asks for";
const DATED: &str = "a Source releases no unit before its order's release date";
const TURN: &str =
    "a Source starts the order its release rule puts first, and gives it out in full";
const SAID: &str = "each unit of a Source with orders is of one order";

impl Ordered {
    /// The account of a run of `document`; `None` for a model without orders.
    pub(crate) fn of(document: &Document) -> Option<Self> {
        if document.orders().is_empty() {
            return None;
        }
        let mut plans = plans(document);
        let mut releases = Vec::new();
        let mut orders = BTreeMap::new();
        for (by, c) in document.components().iter().enumerate() {
            let plan = plans.remove(c.id());
            for (at, order) in plan.iter().flat_map(|plan| plan.orders.iter().enumerate()) {
                let allowed = Allowed {
                    by,
                    at,
                    release: order.from,
                    units: order.units,
                    given: 0,
                };
                orders.insert(order.number, allowed);
            }
            releases.push(plan.map(|plan| Turn {
                plan,
                waiting: 0,
                ready: BTreeSet::new(),
                current: None,
            }));
        }
        Some(Self {
            releases,
            orders,
            unsaid: None,
        })
    }

    fn created(&mut self, by: ComponentId, item: ItemId) -> Checked {
        self.said()?;
        if self.releases.get(by.index()).is_some_and(Option::is_some) {
            self.unsaid = Some((by, item));
        }
        Ok(())
    }

    /// Every unit created so far has its order.
    fn said(&self) -> Checked {
        match self.unsaid {
            Some((by, item)) => Err(broken(by, SAID, format!("{item} has none"))),
            None => Ok(()),
        }
    }

    fn released(&mut self, by: ComponentId, (item, number): (ItemId, u32), at: SimTime) -> Checked {
        if self.unsaid.take() != Some((by, item)) {
            let detail =
                format!("{item} is said to be of order {number}, but was not just created");
            return Err(broken(by, SAID, detail));
        }
        let Some(order) = self
            .orders
            .get_mut(&number)
            .filter(|order| order.by == by.index())
        else {
            let detail = format!("{item} is of order {number}, which this Source does not release");
            return Err(broken(by, SAID, detail));
        };
        if at < order.release {
            let detail = format!(
                "order {number}: {item} at {at}, due out at {}",
                order.release
            );
            return Err(broken(by, DATED, detail));
        }
        order.given += 1;
        if order.given > order.units {
            let detail = format!("order {number}: {} of {}", order.given, order.units);
            return Err(broken(by, ASKED, detail));
        }
        let (rank, full) = (order.at, order.given == order.units);
        if let Some(turn) = self.releases.get_mut(by.index()).and_then(Option::as_mut) {
            let next = turn.next(at);
            if next != Some(rank) {
                let first = next.and_then(|next| turn.plan.orders.get(next));
                let detail = format!(
                    "order {number} at {at}, before order {}",
                    first.map_or_else(String::new, |order| order.number.to_string())
                );
                return Err(broken(by, TURN, detail));
            }
            turn.ready.remove(&turn.plan.rank(rank));
            turn.current = (!full).then_some(rank);
        }
        Ok(())
    }
}

fn broken(by: ComponentId, invariant: &'static str, detail: String) -> (ComponentId, Violation) {
    (by, Violation { invariant, detail })
}

impl Audit<FlowMessage> for Ordered {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) -> Checked {
        match record {
            TraceRecord::ItemCreated { item, by, .. } => self.created(*by, *item),
            TraceRecord::Note {
                time,
                by,
                message: FlowMessage::Released { item, order },
            } => self.released(*by, (*item, *order), *time),
            TraceRecord::Event { .. }
            | TraceRecord::ItemDisposed { .. }
            | TraceRecord::Note { .. }
            | TraceRecord::Decision { .. } => Ok(()),
        }
    }

    fn event_ended(&mut self) -> Checked {
        self.said()
    }
}

/// Several checks as one: each reads every record, and the first that finds something
/// says so.
pub(crate) struct Together(Vec<Box<dyn Audit<FlowMessage>>>);

impl Together {
    /// The checks there are; `None` if there is none.
    pub(crate) fn of(
        checks: impl IntoIterator<Item = Option<Box<dyn Audit<FlowMessage>>>>,
    ) -> Option<Box<dyn Audit<FlowMessage>>> {
        let mut checks: Vec<_> = checks.into_iter().flatten().collect();
        if checks.len() < 2 {
            return checks.pop();
        }
        Some(Box::new(Self(checks)))
    }
}

impl Audit<FlowMessage> for Together {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) -> Checked {
        self.0.iter_mut().try_for_each(|check| check.record(record))
    }

    fn event_ended(&mut self) -> Checked {
        self.0.iter_mut().try_for_each(|check| check.event_ended())
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, Loader};

    use super::*;

    /// A Source of order 0 (2 parts, from 10:00) and a Sink, from 08:00.
    fn account() -> Ordered {
        account_of(
            "- {id: A, quantity: 2 parts, release: \"2026-03-02T10:00\", due: \"2026-03-03\"}\n",
            "release_rule: release_date",
        )
    }

    /// A Source of these orders with this rule, and a Sink, from 08:00.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn account_of(orders: &str, rule: &str) -> Ordered {
        let registry = crate::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(
                &format!(
                    "format: \"1.0\"\n\
                 model: {{name: m}}\n\
                 experiment: {{type: terminating, start: \"2026-03-02T08:00:00Z\", horizon: 24h}}\n\
                 orders:\n\
                 {orders}\
                 components:\n\
                 - {{id: in, type: Source, releases: orders, {rule}}}\n\
                 - {{id: weld, type: Machine, cycle_time: 1min}}\n\
                 - {{id: out, type: Sink}}\n\
                 flow: [[in, weld, out]]\n"
                ),
                Format::Yaml,
            )
            .unwrap();
        Ordered::of(model.document()).unwrap()
    }

    fn at(hours: u64) -> SimTime {
        SimTime::from_nanos(hours * 3_600_000_000_000)
    }

    /// The invariant that a unit created and released at `hours` breaks.
    fn unit(account: &mut Ordered, item: u64, order: u32, hours: u64) -> Option<&'static str> {
        let by = ComponentId::from_index(0);
        let item = ItemId::from_raw(item);
        let released = FlowMessage::Released { item, order };
        let time = at(hours);
        account
            .record(&TraceRecord::ItemCreated { time, item, by })
            .and_then(|()| {
                account.record(&TraceRecord::Note {
                    time,
                    by,
                    message: &released,
                })
            })
            .and_then(|()| account.event_ended())
            .err()
            .map(|(_, violation)| violation.invariant)
    }

    #[test]
    fn as_many_units_as_ordered_and_no_more() {
        let mut account = account();
        assert_eq!(unit(&mut account, 0, 0, 2), None);
        assert_eq!(unit(&mut account, 1, 0, 2), None);
        assert_eq!(unit(&mut account, 2, 0, 2), Some(ASKED));
    }

    /// Orders 0 and 1 are out from the start, 1 with the higher priority, and 2 with the
    /// highest from 10:00.
    #[test]
    fn the_orders_start_in_the_turn_of_the_rule() {
        let new = |rule: &str| {
            let list = "- {id: A, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"}\n\
                 - {id: B, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-03\", priority: 1}\n\
                 - {id: C, quantity: 1 parts, release: \"2026-03-02T10:00\", due: \"2026-03-03\", priority: 2}\n";
            account_of(list, &format!("release_rule: {rule}"))
        };
        let mut by_date = new("release_date");
        for order in [0, 1, 1, 2] {
            assert_eq!(unit(&mut by_date, order.into(), order, 3), None);
        }
        assert_eq!(unit(&mut new("release_date"), 0, 1, 3), Some(TURN));
        assert_eq!(unit(&mut new("priority"), 0, 0, 1), Some(TURN));
        assert_eq!(unit(&mut new("priority"), 0, 1, 2), Some(TURN));
        let mut started = new("priority");
        assert_eq!(unit(&mut started, 0, 1, 1), None);
        // `C` is out by now, and waits for the rest of `B`.
        assert_eq!(unit(&mut started, 1, 2, 3), Some(TURN));
        let mut in_turn = new("priority");
        for (order, hour) in [(1, 1), (1, 3), (2, 3), (0, 3)] {
            assert_eq!(unit(&mut in_turn, 0, order, hour), None);
        }
    }

    #[test]
    fn no_unit_before_the_release_date() {
        assert_eq!(unit(&mut account(), 0, 0, 1), Some(DATED));
    }

    #[test]
    fn a_unit_is_of_an_order_of_this_source() {
        assert_eq!(unit(&mut account(), 0, 1, 2), Some(SAID));
        let mut account = account();
        let (time, by) = (at(2), ComponentId::from_index(0));
        let created = |item| TraceRecord::ItemCreated {
            time,
            by,
            item: ItemId::from_raw(item),
        };
        assert!(account.record(&created(0)).is_ok());
        assert_eq!(
            account.event_ended().unwrap_err().1.invariant,
            SAID,
            "no order said"
        );
        assert_eq!(account.record(&created(1)).unwrap_err().1.invariant, SAID);
        let other = FlowMessage::Released {
            item: ItemId::from_raw(7),
            order: 0,
        };
        let note = TraceRecord::Note {
            time,
            by,
            message: &other,
        };
        assert_eq!(account.record(&note).unwrap_err().1.invariant, SAID);
    }

    #[test]
    fn units_of_other_components_have_none() {
        let mut account = account();
        let created = TraceRecord::ItemCreated {
            time: at(0),
            item: ItemId::from_raw(0),
            by: ComponentId::from_index(1),
        };
        assert!(account.record(&created).is_ok());
        assert!(account.event_ended().is_ok());
    }
}
