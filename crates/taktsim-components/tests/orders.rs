//! Order lists (ADR-0056 §2, §6): which units a Source gives out, when and in what
//! order, and which orders the loader refuses.

mod support;

use std::collections::BTreeMap;

use proptest::prelude::*;
use support::{Run, load, run, t, try_load};
use taktsim_components::{Domain, Flow, FlowMessage, RouteRule};
use taktsim_core::Disposal;
use taktsim_trace::Record;
use taktsim_units::SimTime;

/// Monday 2 March 2026 at 06:00, over `horizon`, with these orders and components.
fn model(horizon: &str, orders: &[&str], rest: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00+01:00\", horizon: {horizon}}}\n\
         orders:\n{}\n{rest}",
        orders
            .iter()
            .map(|order| format!("  - {{{order}}}"))
            .collect::<Vec<_>>()
            .join("\n")
    )
}

/// One machine of 10 min after a Source of orders.
const LINE: &str = "components:\n\
    \x20 - {id: source, type: Source, releases: orders}\n\
    \x20 - {id: weld, type: Machine, cycle_time: 10min}\n\
    \x20 - {id: sink, type: Sink}\n\
    flow:\n\
    \x20 - [source, weld, sink]\n";

/// Each unit released: when, and its order's place in the list.
fn released(run: &Run) -> Vec<(SimTime, u32)> {
    run.records
        .iter()
        .filter_map(|record| match record {
            Record::Note {
                time,
                message: FlowMessage::Released { order, .. },
                ..
            } => Some((*time, *order)),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect()
}

/// Each delivery: when, and the orders its unit was released for, by hand from the
/// trace of a line without assemblies.
fn delivered(run: &Run) -> Vec<(SimTime, u32)> {
    let mut of = BTreeMap::new();
    let mut out = Vec::new();
    for record in &run.records {
        match record {
            Record::Note {
                message: FlowMessage::Released { item, order },
                ..
            } => {
                of.insert(*item, *order);
            }
            Record::ItemDisposed {
                time,
                item,
                how: Disposal::Delivered,
                ..
            } => out.push((*time, of[item])),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    out
}

#[test]
fn units_come_by_release_date_then_by_the_list_each_order_in_full() {
    let text = model(
        "24h",
        &[
            "id: late, quantity: 2 parts, release: \"2026-03-02T08:00\", due: \"2026-03-03\"",
            "id: b, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
            "id: a, quantity: 1 parts, release: \"2026-03-01\", due: \"2026-03-03\"",
        ],
        LINE,
    );
    let r = run(&text, 1);
    // `b` and `a` could both start before the run does; `a` is a day older.
    assert_eq!(
        released(&r),
        [
            (t("0s"), 2),
            (t("10min"), 1),
            (t("20min"), 1),
            (t("2h"), 0),
            (t("130min"), 0)
        ]
    );
    assert_eq!(delivered(&r).last(), Some(&(t("140min"), 0)));
    let names: Vec<(u32, &str)> = r
        .records
        .iter()
        .filter_map(|record| match record {
            Record::Note {
                message: FlowMessage::OrderName { order, id },
                ..
            } => Some((*order, id.as_str())),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect();
    assert_eq!(names, [(2, "a"), (1, "b"), (0, "late")]);
}

#[test]
fn a_release_date_waits_for_the_date_also_while_the_source_is_off() {
    // Works from 08:00; `x` is out from 07:00, `z` from 09:00.
    let rest = LINE.replace(
        "  - {id: weld",
        "  - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon, tue, wed, thu, fri], from: \"08:00\", to: \"16:00\"}]}\n  - {id: weld",
    ) + "shifts:\n  - {calendar: day, applies_to: [source]}\n";
    let r = run(
        &model(
            "24h",
            &[
                "id: x, quantity: 1 parts, release: \"2026-03-02T07:00\", due: \"2026-03-03\"",
                "id: z, quantity: 1 parts, release: \"2026-03-02T09:00\", due: \"2026-03-03\"",
            ],
            &rest,
        ),
        1,
    );
    assert_eq!(released(&r), [(t("2h"), 0), (t("3h"), 1)]);
}

#[test]
fn a_unit_and_its_offer_carry_the_order_s_variant_priority_and_due_date() {
    let r = run(
        &model(
            "24h",
            &[
                "id: x, variant: heavy, priority: 7, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-02T09:00\"",
            ],
            &LINE
                .replace(
                    "releases: orders}",
                    "releases: orders, variants: [light, heavy]}",
                )
                .replace(
                    "cycle_time: 10min",
                    "cycle_time: 10min, cycle_time_by_variant: {heavy: 20min}",
                ),
        ),
        1,
    );
    let mut arrived = 0;
    for record in &r.records {
        if let Record::Event {
            message: FlowMessage::Arrive(attrs),
            ..
        } = record
        {
            arrived += 1;
            // `heavy` is the first of the two names.
            assert_eq!((attrs.variant.get(), attrs.priority), (0, 7));
            assert_eq!(attrs.due(), Some(t("3h")));
        }
    }
    assert_eq!(arrived, 2, "at the machine and at the sink");
    assert_eq!(delivered(&r), [(t("20min"), 0)]);
}

/// `LINE` with the highest priority first.
fn by_priority() -> String {
    LINE.replace(
        "releases: orders",
        "releases: orders, release_rule: priority",
    )
}

/// D8: by hand, on one machine of 10 min from 06:00. `big` starts at 0, since `rush` is
/// not out before 06:15 and `small` has no higher priority; it is finished before `rush`,
/// which goes before `small`; `old` ties with `rush` and is out earlier.
#[test]
fn of_the_orders_that_are_out_the_highest_priority_starts_first() {
    let orders = [
        "id: small, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        "id: big, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-03\", priority: 1",
        "id: rush, quantity: 2 parts, release: \"2026-03-02T06:15\", due: \"2026-03-03\", priority: 9",
        "id: old, quantity: 1 parts, release: \"2026-03-02T06:05\", due: \"2026-03-03\", priority: 9",
        "id: last, quantity: 1 parts, release: \"2026-03-02T09:00\", due: \"2026-03-03\", priority: 200",
    ];
    let at = |minutes: u64| t(&format!("{minutes}min"));
    let r = run(&model("24h", &orders, &by_priority()), 1);
    assert_eq!(
        released(&r),
        [
            (at(0), 1),
            (at(10), 1),
            (at(20), 1),
            (at(30), 3),
            (at(40), 2),
            (at(50), 2),
            (at(60), 0),
            (at(180), 4),
        ]
    );
    // Without the rule: by release date, then the list.
    let r = run(&model("24h", &orders, LINE), 1);
    let turn: Vec<u32> = released(&r).iter().map(|(_, order)| *order).collect();
    assert_eq!(turn, [0, 1, 1, 1, 3, 2, 2, 4]);
}

#[test]
fn an_order_released_at_the_instant_a_station_is_free_takes_part_in_the_choice() {
    let orders = [
        "id: first, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        "id: later, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        "id: rush, quantity: 1 parts, release: \"2026-03-02T06:10\", due: \"2026-03-03\", priority: 1",
    ];
    let r = run(&model("24h", &orders, &by_priority()), 1);
    assert_eq!(
        released(&r),
        [(t("0s"), 0), (t("10min"), 2), (t("20min"), 1)]
    );
}

/// A Source with routes draws its next part ahead. While `slow` waits for the busy
/// machine, `rush` comes out: its part takes the place of the one drawn, and goes where
/// its own variant goes.
#[test]
fn a_part_drawn_ahead_gives_way_to_an_order_of_higher_priority() {
    let rest = "components:\n\
        \x20 - {id: source, type: Source, releases: orders, release_rule: priority}\n\
        \x20 - {id: a, type: Machine, cycle_time: 1h}\n\
        \x20 - {id: b, type: Machine, cycle_time: 1h}\n\
        \x20 - {id: sink, type: Sink}\n\
        flow:\n\
        \x20 - {from: source, to: b, when: \"variant == 'other'\"}\n\
        \x20 - {from: source, to: a}\n\
        \x20 - {from: [a, b], to: sink}\n";
    let orders = [
        "id: slow, variant: one, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        "id: next, variant: one, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        "id: rush, variant: other, quantity: 1 parts, release: \"2026-03-02T07:30\", due: \"2026-03-03\", priority: 1",
    ];
    let r = run(&model("24h", &orders, rest), 1);
    assert_eq!(
        released(&r),
        [(t("0s"), 0), (t("1h"), 0), (t("90min"), 2), (t("2h"), 1),]
    );
    assert_eq!(
        delivered(&r),
        [(t("1h"), 0), (t("2h"), 0), (t("150min"), 2), (t("3h"), 1),]
    );
}

/// Where each part went by a split, with its draw, in the order they left.
fn split(run: &Run) -> Vec<(u16, u64)> {
    run.records
        .iter()
        .filter_map(|record| match record {
            Record::Decision {
                message: FlowMessage::RouteDecision(decision),
                ..
            } if decision.rule == RouteRule::Split => Some((decision.chosen, decision.detail)),
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => None,
        })
        .collect()
}

/// A part that gives way to an urgent order hands on its draw. Before, a part for the slow
/// `b` waited longest and lost its draw most often: with half of the parts meant for `b`,
/// 36 % went there.
#[test]
fn a_split_keeps_its_shares_when_urgent_orders_go_first() {
    let orders: Vec<String> = (0..400_u64)
        .map(|i| {
            // Priorities in no order: 97 has no factor in common with 250.
            let (release, priority) = (clock(i * 10), i * 97 % 250);
            format!(
                "id: \"{i}\", quantity: 1 parts, release: \"{release}\", due: \"2026-03-30\", \
                 priority: {priority}"
            )
        })
        .collect();
    let orders: Vec<&str> = orders.iter().map(String::as_str).collect();
    let line = |rule: &str| {
        let rest = format!(
            "components:\n  - {{id: source, type: Source, releases: orders, release_rule: {rule}}}\n  \
             - {{id: a, type: Machine, cycle_time: 1min}}\n  \
             - {{id: b, type: Machine, cycle_time: 25min}}\n  - {{id: sink, type: Sink}}\n\
             flow:\n  - {{from: source, split: {{a: 50%, b: 50%}}}}\n  - {{from: [a, b], to: sink}}\n"
        );
        model("400h", &orders, &rest)
    };
    for seed in 1..=5 {
        let by_priority = run(&line("priority"), seed);
        let by_date = run(&line("release_date"), seed);
        let turn = |run: &Run| -> Vec<u32> { released(run).iter().map(|(_, o)| *o).collect() };
        assert_ne!(turn(&by_priority), turn(&by_date), "the rule matters here");
        let left = split(&by_priority);
        assert_eq!(left.len(), 400);
        // The same draws in the same order, so the same number for each target.
        assert_eq!(left, split(&by_date));
        let slow = left.iter().filter(|(target, _)| *target == 1).count();
        // 200 ± 4 standard deviations of 10.
        assert!((160..=240).contains(&slow), "{slow}");
    }
}

#[test]
fn an_old_name_of_a_result_is_an_error_that_names_the_new_one() {
    for (old, new) in taktsim_components::RENAMED_KPIS {
        let text = model(
            "24h",
            &["id: x, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\""],
            LINE,
        );
        let observed = |name: &str| format!("{text}observe: [\"{name}()\"]\n");
        assert!(try_load(&observed(new)).is_ok(), "{new}");
        let error = try_load(&observed(old)).unwrap_err().to_string();
        assert!(error.contains(&format!("did you mean `{new}`?")), "{error}");
    }
}

/// 3 cartons of 4 and a crate of 2 cartons: 12 + 8 bottles, and the lids are of no order.
const PACK: &str = "materials:\n\
    \x20 - {id: bottle, unit: parts}\n\
    \x20 - {id: lid, unit: parts}\n\
    products:\n\
    \x20 - {id: carton, bom: [{material: bottle, qty: 4 parts}, {material: lid, qty: 1 parts}]}\n\
    \x20 - {id: crate, bom: [{material: carton, qty: 2 parts}]}\n\
    components:\n\
    \x20 - {id: bottles, type: Source, material: bottle, releases: orders}\n\
    \x20 - {id: lids, type: Source, material: lid}\n\
    \x20 - {id: pack, type: Assembly, produces: carton, cycle_time: 1min}\n\
    \x20 - {id: load, type: Assembly, produces: crate, cycle_time: 1min}\n\
    \x20 - {id: sink, type: Sink}\n\
    flow:\n\
    \x20 - [bottles, pack, load, sink]\n\
    \x20 - [lids, pack]\n";

#[test]
fn the_units_follow_from_the_parts_lists() {
    let text = model(
        "24h",
        &[
            "id: \"1\", product: crate, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
            "id: \"2\", product: carton, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
            "id: \"3\", product: bottle, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        ],
        PACK,
    );
    let r = run(&text, 1);
    let mut count: BTreeMap<u32, u64> = BTreeMap::new();
    for (_, order) in released(&r) {
        *count.entry(order).or_default() += 1;
    }
    assert_eq!(
        count.into_iter().collect::<Vec<_>>(),
        [(0, 24), (1, 8), (2, 5)]
    );
    let model = load(&text);
    let groups = Flow::groups(model.document());
    let items: Vec<(&str, u64)> = groups.iter().map(|g| (g.name.as_str(), g.items)).collect();
    assert_eq!(items, [("1", 24), ("2", 8), ("3", 5)]);
    // Midnight to 06:00 is before the start; the due day ends at 24:00 of the next.
    let hour = 3_600_000_000_000;
    assert_eq!((groups[0].release, groups[0].due), (-6 * hour, 42 * hour));
}

#[test]
fn an_order_file_s_errors_name_its_line() {
    let dir = std::env::temp_dir().join(format!("taktsim-orders-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("week.csv"),
        "id,variant,quantity,release,due\nA,light,2,2026-03-02,2026-03-03\nB,heavi,1,2026-03-02,2026-03-03\n",
    )
    .unwrap();
    let main = dir.join("line.yaml");
    std::fs::write(
        &main,
        model("24h", &[], LINE)
            .replace("orders:\n\n", "orders: {from: week.csv}\n")
            .replace(
                "releases: orders}",
                "releases: orders, variants: [light, heavy]}",
            ),
    )
    .unwrap();
    let registry = support::registry();
    let errors = taktsim_model::Loader::new(registry.catalog())
        .load_file(&main)
        .unwrap_err();
    std::fs::remove_dir_all(&dir).unwrap();
    let error = errors.iter().next().unwrap();
    assert_eq!(error.path().to_string(), "orders[1].variant");
    assert!(error.file().unwrap().ends_with("week.csv"));
    assert_eq!(error.location().unwrap().line(), 3);
    assert!(error.to_string().contains("heavy"), "{error}");
}

#[test]
fn a_source_without_orders_of_its_own_still_has_a_variant() {
    // Both materials have a Source with orders, and the list names one of them.
    let text = model(
        "2h",
        &[
            "id: x, product: carton, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"",
        ],
        &PACK.replace(
            "{id: lids, type: Source, material: lid}",
            "{id: lids, type: Source, material: lid, releases: orders}",
        ),
    );
    assert!(try_load(&text).is_ok());
    let r = run(&text, 1);
    assert_eq!(released(&r).len(), 4, "no lid, so the carton waits");
    assert_eq!(delivered(&r).len(), 0);
}

/// An order of a generated list: its quantity, release and due date in minutes.
fn orders() -> impl Strategy<Value = Vec<(u64, u64, u64)>> {
    proptest::collection::vec((1_u64..6, 0_u64..600, 0_u64..400), 1..12)
}

fn clock(minutes: u64) -> String {
    let minutes = minutes + 360;
    format!(
        "2026-03-{:02}T{:02}:{:02}",
        2 + minutes / 1440,
        minutes / 60 % 24,
        minutes % 60
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Exactly the units ordered, none before its order's date, in the order of release
    /// date and list, each order in full before the next: through one machine or two
    /// behind a buffer, with a routed Source.
    #[test]
    fn a_source_gives_out_exactly_what_is_ordered(
        list in orders(),
        routed in any::<bool>(),
        seed in 0_u64..1000,
    ) {
        let lines: Vec<String> = list
            .iter()
            .enumerate()
            .map(|(i, (quantity, release, slack))| {
                format!(
                    "id: \"{i}\", quantity: {quantity} parts, release: \"{}\", due: \"{}\"",
                    clock(*release),
                    clock(release + slack)
                )
            })
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let rest = if routed {
            "components:\n  - {id: source, type: Source, releases: orders}\n  \
             - {id: a, type: Machine, cycle_time: {dist: exponential, mean: 7min}}\n  \
             - {id: b, type: Machine, cycle_time: {dist: exponential, mean: 9min}}\n  \
             - {id: sink, type: Sink}\nflow:\n  \
             - {from: source, to: [a, b], choose: shortest_queue}\n  \
             - {from: [a, b], to: sink}\n"
                .to_owned()
        } else {
            LINE.replace("10min", "{dist: exponential, mean: 8min}")
        };
        let r = run(&model("72h", &lines, &rest), seed);
        let given = released(&r);
        let mut expected: Vec<(u64, u32)> = Vec::new();
        for (i, (quantity, release, _)) in (0_u32..).zip(&list) {
            expected.extend((0..*quantity).map(|_| (*release, i)));
        }
        expected.sort_unstable();
        prop_assert_eq!(
            given.iter().map(|(_, order)| *order).collect::<Vec<_>>(),
            expected.iter().map(|(_, order)| *order).collect::<Vec<_>>()
        );
        for ((at, _), (release, _)) in given.iter().zip(&expected) {
            prop_assert!(at.as_nanos() >= release * 60_000_000_000);
        }
        prop_assert_eq!(delivered(&r).len(), given.len());
    }

    /// With `release_rule: priority`, whatever the list, the line and the route: each order
    /// starts when it ranks first among those out and not started, by a second account
    /// from the times of the trace alone, and is given out in full. Where all priorities
    /// are equal, the rule changes nothing.
    #[test]
    fn the_highest_priority_that_is_out_starts_first(
        list in proptest::collection::vec((1_u64..6, 0_u64..60, 0_u8..4), 1..14),
        way in 0_usize..4,
        seed in 0_u64..1000,
    ) {
        let lines = |priorities: bool| -> Vec<String> {
            list.iter()
                .enumerate()
                .map(|(i, (quantity, release, priority))| {
                    // Steps of 5 min, so dates often meet a station that gets free.
                    let release = clock(release * 5);
                    let priority = if priorities { *priority } else { 3 };
                    let variant = ["small", "large"][i % 2];
                    format!(
                        "id: \"{i}\", variant: {variant}, quantity: {quantity} parts, \
                         release: \"{release}\", due: \"2026-03-09\", priority: {priority}"
                    )
                })
                .collect()
        };
        let line = |rule: &str| {
            let source = format!(
                "components:\n  - {{id: source, type: Source, releases: orders, \
                 release_rule: {rule}, variants: [small, large]}}\n"
            );
            let machines = "  - {id: a, type: Machine, cycle_time: 5min}\n  \
                - {id: b, type: Machine, cycle_time: {dist: exponential, mean: 9min}}\n  \
                - {id: sink, type: Sink}\n";
            let flow = [
                "flow:\n  - [source, a, b, sink]\n",
                "flow:\n  - {from: source, to: [a, b], choose: shortest_queue}\n  \
                 - {from: [a, b], to: sink}\n",
                "flow:\n  - {from: source, to: a, when: \"variant == 'small'\"}\n  \
                 - {from: source, to: b}\n  - {from: [a, b], to: sink}\n",
                "flow:\n  - {from: source, split: {a: 30%, b: 70%}}\n  \
                 - {from: [a, b], to: sink}\ncontrol:\n  dispatch: {a: earliest_due_date}\n",
            ][way];
            format!("{source}{machines}{flow}")
        };
        let text = |rule: &str, priorities: bool| {
            let lines = lines(priorities);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            model("96h", &lines, &line(rule))
        };
        let r = run(&text("priority", true), seed);
        let given = released(&r);
        let mut left: Vec<u64> = list.iter().map(|(quantity, ..)| *quantity).collect();
        let mut current: Option<usize> = None;
        for (at, order) in &given {
            let order = *order as usize;
            let first = current.or_else(|| {
                (0..list.len())
                    .filter(|i| left[*i] > 0 && t(&format!("{}min", list[*i].1 * 5)) <= *at)
                    .min_by_key(|i| (std::cmp::Reverse(list[*i].2), list[*i].1, *i))
            });
            prop_assert_eq!(first, Some(order), "at {}", at);
            left[order] -= 1;
            current = (left[order] > 0).then_some(order);
        }
        prop_assert!(left.iter().all(|left| *left == 0));
        prop_assert_eq!(delivered(&r).len(), given.len());

        // A split, on its one edge, uses the same draws in the same order under both rules.
        prop_assert_eq!(split(&r), split(&run(&text("release_date", true), seed)));

        let equal = released(&run(&text("priority", false), seed));
        prop_assert_eq!(equal, released(&run(&text("release_date", false), seed)));
    }
}
