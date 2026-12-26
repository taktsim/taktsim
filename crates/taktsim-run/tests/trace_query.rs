//! `trace query` (ADR-0033 §2, §3): pages hold every matching record exactly once,
//! in trace order, whatever the limit; a filter is checked, with its position,
//! before the trace is opened; a field a record lacks is unknown; a cursor is bound
//! to its run, filter and index; `age` counts from creation, is printed only when
//! named, and a page without it skips the chunks before its cursor.

mod support;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::num::NonZeroU32;

use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use support::TempDir;
use taktsim_components::{Domain, Flow, FlowMessage, Registry, standard};
use taktsim_core::Disposal;
use taktsim_model::{Encode, Format, decode_str};
use taktsim_run::{
    Failure, FailureClass, ModelSource, PageRecord, RunId, RunRequest, Store, TracePage,
    TraceQuery, query_trace, run,
};
use taktsim_trace::{Record, TraceReader};
use taktsim_units::SimDuration;

/// A serial line over three hours: a few thousand records, in several chunks.
const LINE: &str = "format: \"1.0\"\nmodel: {name: line, seed: 42}\n\
    experiment: {type: terminating, horizon: 3h}\n\
    components:\n\
    - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}\n\
    - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}, mtbf: {dist: exponential, mean: 1h}, mttr: 5min}\n\
    - {id: buf1, type: Buffer, capacity: 5 parts}\n\
    - {id: weld-1, type: Machine, cycle_time: 45s}\n\
    - {id: sink, type: Sink}\n\
    flow: [[source, cut, buf1, weld-1, sink]]\n";

/// A run of `model` kept in a store of its own.
struct Stored {
    _dir: TempDir,
    store: Store,
    id: RunId,
    records: u64,
    registry: Registry<Flow>,
}

#[allow(clippy::unwrap_used)] // Test helper.
impl Stored {
    fn new(model: &str) -> Self {
        let registry = standard().unwrap();
        let dir = TempDir::new();
        let store = dir.store();
        let response = run(
            &registry,
            ModelSource::Text(model, Format::Yaml),
            &RunRequest::new(),
            &store,
        )
        .unwrap();
        let entry = &response.result.runs[0];
        Self {
            id: entry.run_id.clone().unwrap(),
            records: entry.records,
            _dir: dir,
            store,
            registry,
        }
    }

    fn trace_path(&self) -> std::path::PathBuf {
        self.store
            .root()
            .join("runs")
            .join(self.id.as_str())
            .join("trace.takt")
    }

    fn page(
        &self,
        filter: Option<&str>,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<TracePage, Failure> {
        self.page_of(&self.id, filter, limit, cursor)
    }

    fn page_of(
        &self,
        id: &RunId,
        filter: Option<&str>,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<TracePage, Failure> {
        let query = TraceQuery {
            filter,
            limit: NonZeroU32::new(limit).unwrap(),
            cursor,
        };
        query_trace(&self.registry, &self.store, id, &query)
    }

    /// Every page of a query, the limit of each taken in turn from `limits`.
    fn walk(&self, filter: Option<&str>, limits: &[u32]) -> Vec<TracePage> {
        let mut pages = Vec::new();
        let mut cursor: Option<String> = None;
        for limit in limits.iter().cycle() {
            let page = self.page(filter, *limit, cursor.as_deref()).unwrap();
            cursor.clone_from(&page.next_cursor);
            pages.push(page);
            if cursor.is_none() {
                break;
            }
        }
        pages
    }
}

fn records(pages: &[TracePage]) -> Vec<PageRecord> {
    pages.iter().flat_map(|p| p.records.clone()).collect()
}

fn type_of(failure: &Failure) -> &str {
    &failure.diagnostics[0].type_name
}

const FILTERS: [Option<&str>; 12] = [
    None,
    Some("kind == 'item_disposed'"),
    Some("kind == 'note' or item == 3"),
    Some("component == 'cut' and kind == 'event'"),
    Some("age > 5min"),
    Some("age >= 0s and component == 'sink'"),
    Some("not (item == 5)"),
    Some("message == 'arrive' and from == 'cut'"),
    Some("state == 'down' or state == 'blocked'"),
    Some("index >= 100 and index < 900"),
    Some("time > 1h and kind == 'item_created'"),
    Some("component == 'weld-1' and seq > 10"),
];

/// The pages of a query hold every matching record exactly once, in trace order,
/// whatever the limit, and whether or not it changes between pages; each page tests
/// from where the last stopped (the roadmap's property, ADR-0033 §3).
#[test]
fn pages_hold_every_match_once_in_order() {
    let stored = Stored::new(LINE);
    assert!(stored.records > 2_000, "{}", stored.records);
    let reference: Vec<Vec<PageRecord>> = FILTERS
        .iter()
        .map(|filter| records(&stored.walk(*filter, &[10_000])))
        .collect();
    let mut runner = TestRunner::new(Config {
        cases: 48,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (
        0..FILTERS.len(),
        prop::collection::vec(prop_oneof![1 => 1_u32..5, 4 => 20_u32..400], 1..6),
    );
    runner
        .run(&strategy, |(which, limits)| {
            let filter = FILTERS[which];
            // A limit of 1 on a filter that matches thousands is slow, not wrong.
            let limits: Vec<u32> = if reference[which].len() > 500 {
                limits.iter().map(|l| l.max(&50) * 4).collect()
            } else {
                limits
            };
            let pages = stored.walk(filter, &limits);
            let found = records(&pages);
            prop_assert_eq!(&found, &reference[which], "{:?} {:?}", filter, limits);
            prop_assert!(found.windows(2).all(|w| w[0].index < w[1].index));
            let mut from = 0;
            for (page, limit) in pages.iter().zip(limits.iter().cycle()) {
                prop_assert_eq!(page.scanned.from, from);
                prop_assert!(page.records.len() <= *limit as usize);
                prop_assert!(
                    page.records
                        .iter()
                        .all(|r| (page.scanned.from..page.scanned.to).contains(&r.index))
                );
                prop_assert_eq!(page.trace_records, stored.records);
                from = page.scanned.to;
            }
            prop_assert_eq!(from, stored.records);
            prop_assert!(pages.last().unwrap().next_cursor.is_none());
            Ok(())
        })
        .unwrap();
}

/// One filter whose matches are known without the query: every delivery is one
/// `item_disposed` record at the Sink.
#[test]
fn item_disposed_records_are_the_deliveries() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let response = run(
        &registry,
        ModelSource::Text(LINE, Format::Yaml),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    let delivered = response
        .result
        .metrics
        .iter()
        .find(|m| m.name == "delivered(sink)")
        .unwrap()
        .values[0]
        .value
        .as_f64()
        .unwrap();
    let stored = Stored::new(LINE);
    let found = records(&stored.walk(Some("kind == 'item_disposed'"), &[10_000]));
    #[allow(clippy::cast_precision_loss)]
    let count = found.len() as f64;
    assert!((count - delivered).abs() < 0.5, "{count} {delivered}");
    assert!(
        found
            .iter()
            .all(|r| r.component == "sink" && r.how.as_deref() == Some("delivered"))
    );
}

/// Page 12's line C over two hours: an Inspection that scraps and reworks.
const INSPECTED: &str = "format: \"1.0\"\nmodel: {name: line-c, seed: 42}\n\
    experiment: {type: terminating, horizon: 2h}\n\
    components:\n\
    - {id: source, type: Source}\n\
    - {id: weld, type: Machine, cycle_time: 45s}\n\
    - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}\n\
    - {id: sink, type: Sink}\n\
    flow: [[source, weld, qc, sink]]\n";

/// An Inspection's records are found by name (ADR-0033 §2, ADR-0035 §6): one
/// `inspection_decision` per outcome that `inspected(qc)` counts, each a decision of
/// `qc`, and one scrapped disposal at `qc` per part `scrapped(qc)` counts.
#[test]
fn an_inspection_s_decisions_and_scraps_are_found_by_name() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let response = run(
        &registry,
        ModelSource::Text(INSPECTED, Format::Yaml),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    let total = |name: &str| {
        response
            .result
            .metrics
            .iter()
            .find(|m| m.name == name)
            .unwrap()
            .values
            .iter()
            .find(|v| v.labels.is_none())
            .unwrap()
            .value
            .as_f64()
            .unwrap()
    };
    let stored = Stored::new(INSPECTED);
    let decided = records(&stored.walk(Some("message == 'inspection_decision'"), &[10_000]));
    let scrapped = records(&stored.walk(
        Some("kind == 'item_disposed' and how == 'scrapped'"),
        &[10_000],
    ));
    #[allow(clippy::cast_precision_loss)]
    let (decided_count, scrapped_count) = (decided.len() as f64, scrapped.len() as f64);
    assert!(decided_count > 100.0, "{decided_count}");
    assert!(scrapped_count > 0.0, "{scrapped_count}");
    assert!((decided_count - total("inspected(qc)")).abs() < 0.5);
    assert!((scrapped_count - total("scrapped(qc)")).abs() < 0.5);
    assert!(
        decided
            .iter()
            .all(|r| r.kind == "decision" && r.component == "qc")
    );
    assert!(scrapped.iter().all(|r| r.component == "qc"));
}

/// The limit may change from page to page; the cursor holds no limit.
#[test]
fn the_limit_may_change_between_pages() {
    let stored = Stored::new(LINE);
    let first = stored.page(None, 7, None).unwrap();
    assert_eq!(first.records.len(), 7);
    let cursor = first.next_cursor.unwrap();
    let small = stored.page(None, 3, Some(&cursor)).unwrap();
    let large = stored.page(None, 30, Some(&cursor)).unwrap();
    assert_eq!(small.records[..], large.records[..3]);
    assert_eq!(small.records[0].index, 7);
}

/// A filter that does not parse or type-check is exit 1 at `--filter`, with its line
/// and column, counted from 1, the column in characters.
#[test]
fn a_filter_that_does_not_type_check_gives_its_position() {
    let stored = Stored::new(LINE);
    let cases = [
        ("kind == 'item_dispsoed'", 1, 9),
        ("kind == 'event' and\n  itme == 5", 2, 3),
        ("component == 'grind'", 1, 14),
        ("age > 20", 1, 7),
        ("kind == 'note' AND item == 1", 1, 16),
        ("item ==", 1, 8),
        ("é == 1", 1, 1),
    ];
    for (filter, line, column) in cases {
        let failure = stored.page(Some(filter), 10, None).unwrap_err();
        assert_eq!(failure.class, FailureClass::Invalid, "{filter}");
        let diagnostic = &failure.diagnostics[0];
        assert_eq!(diagnostic.type_name, "trace.filter", "{filter}");
        assert_eq!(diagnostic.path.as_deref(), Some("--filter"), "{filter}");
        assert_eq!(
            (diagnostic.line, diagnostic.column),
            (Some(line), Some(column)),
            "{filter}"
        );
        assert!(diagnostic.message.contains('^'), "{filter}: a caret");
    }
}

/// The example of a filter error type-checks: the fix ADR-0015 suggests, or a
/// filter that always does.
#[test]
fn the_example_of_a_filter_error_type_checks() {
    let stored = Stored::new(LINE);
    for filter in [
        "kind == 'item_dispsoed'",
        "kind == 'note' AND item == 1",
        "age > 20",
        "itme == 5",
        "compnent == 'cut'",
        "item ==",
        "state == 'brokn'",
    ] {
        let failure = stored.page(Some(filter), 10, None).unwrap_err();
        let example = failure.diagnostics[0].example.clone().unwrap();
        assert!(
            stored.page(Some(&example), 10, None).is_ok(),
            "{filter} -> {example}"
        );
    }
    // Two mistakes, both repaired (issue #181).
    let two = "kind == 'item_dispsoed' AND compnent == 'cut'";
    let failure = stored.page(Some(two), 10, None).unwrap_err();
    assert_eq!(
        failure.diagnostics[0].example.as_deref(),
        Some("kind == 'item_disposed' and component == 'cut'")
    );
}

/// The filter is checked against the stored model before the trace is opened, so a
/// run kept without its trace still says what is wrong with the filter first.
#[test]
fn a_filter_is_checked_before_the_trace_is_opened() {
    let stored = Stored::new(LINE);
    std::fs::remove_file(stored.trace_path()).unwrap();
    let bad = stored.page(Some("kind == 'evnt'"), 10, None).unwrap_err();
    assert_eq!(type_of(&bad), "trace.filter");
    let good = stored.page(Some("kind == 'event'"), 10, None).unwrap_err();
    assert_eq!(type_of(&good), "trace.not_kept");
    assert_eq!(good.class, FailureClass::Invalid);
    let example = good.diagnostics[0].example.clone().unwrap();
    assert!(example.contains("--seed 42"), "{example}");
    assert!(
        example.ends_with(&format!(
            " --no-reuse --store {}",
            stored.store.root().display()
        )),
        "{example}"
    );
    // The fix holds: the stored model, run again with `--no-reuse` into the same
    // store, is the same run, and gives its trace back there (ADR-0033 §7).
    let model = stored
        .store
        .root()
        .join("runs")
        .join(stored.id.as_str())
        .join("model.json");
    let again = run(
        &stored.registry,
        ModelSource::Path(&model),
        &RunRequest {
            seeds: &[42],
            reuse: false,
            ..RunRequest::new()
        },
        &stored.store,
    )
    .unwrap();
    assert_eq!(again.result.runs[0].run_id.as_ref(), Some(&stored.id));
    assert!(stored.trace_path().is_file());
    let query = TraceQuery {
        filter: Some("kind == 'event'"),
        limit: NonZeroU32::new(10).unwrap(),
        cursor: None,
    };
    assert!(query_trace(&stored.registry, &stored.store, &stored.id, &query).is_ok());
}

/// A field a record lacks is unknown, in three-valued logic (ADR-0033 §2, U2).
#[test]
fn a_missing_field_is_unknown() {
    let stored = Stored::new(LINE);
    let all = records(&stored.walk(None, &[10_000]));
    let notes = all.iter().filter(|r| r.kind == "note").count();
    assert!(notes > 0);
    let or = records(&stored.walk(Some("kind == 'note' or item == 3"), &[10_000]));
    assert_eq!(
        or.len(),
        all.iter()
            .filter(|r| r.kind == "note" || r.item == Some(3))
            .count()
    );
    let not = records(&stored.walk(Some("not (item == 3)"), &[10_000]));
    assert!(not.iter().all(|r| r.item.is_some_and(|i| i != 3)));
    assert_eq!(
        not.len(),
        all.iter()
            .filter(|r| r.item.is_some_and(|i| i != 3))
            .count()
    );
    // A note that names no unit is unknown in both, so neither finds it.
    let silent = notes
        - all
            .iter()
            .filter(|r| r.kind == "note" && r.item.is_some())
            .count();
    assert!(silent > 0);
    let and = records(&stored.walk(Some("kind == 'note' and item == 3"), &[10_000]));
    let and_not = records(&stored.walk(Some("kind == 'note' and item != 3"), &[10_000]));
    assert_eq!(and.len() + and_not.len() + silent, notes);
}

/// A cursor is valid only for its run, its filter and its index; garbage, another
/// format, an edited index and a cursor past the end are refused at `--cursor`.
#[test]
fn a_cursor_is_bound_to_its_run_filter_and_index() {
    let stored = Stored::new(LINE);
    let other = Stored::new(&LINE.replace("seed: 42", "seed: 43"));
    let filter = Some("kind == 'item_disposed'");
    let cursor = stored.page(filter, 2, None).unwrap().next_cursor.unwrap();
    assert!(stored.page(filter, 2, Some(&cursor)).is_ok());
    let mut parts: Vec<String> = cursor.split('.').map(str::to_owned).collect();
    let index: u64 = parts[1].parse().unwrap();
    parts[1] = (index + 1).to_string();
    let edited = parts.join(".");
    let format_two = format!("2{}", &cursor[1..]);
    let refused: [(Option<&str>, &str, &RunId); 5] = [
        (Some("kind == 'item_created'"), cursor.as_str(), &stored.id),
        (None, cursor.as_str(), &stored.id),
        (filter, edited.as_str(), &stored.id),
        (filter, "not a cursor", &stored.id),
        (filter, format_two.as_str(), &stored.id),
    ];
    for (filter, cursor, id) in refused {
        let failure = stored.page_of(id, filter, 2, Some(cursor)).unwrap_err();
        assert_eq!(type_of(&failure), "trace.cursor", "{cursor}");
        assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--cursor"));
        // The example is a valid cursor: the first page's.
        let example = failure.diagnostics[0].example.clone().unwrap();
        assert!(stored.page_of(id, filter, 2, Some(&example)).is_ok());
    }
    let failure = other.page(filter, 2, Some(&cursor)).unwrap_err();
    assert_eq!(type_of(&failure), "trace.cursor", "another run");
    // The same filter written another way has the same canonical text, and so the
    // same cursors.
    let spaced = Some("kind=='item_disposed'");
    assert!(stored.page(spaced, 2, Some(&cursor)).is_ok());
}

/// A cursor that points at or past the end of the trace is refused: here a store
/// whose result was edited to state fewer records than the cursor's index.
#[test]
fn a_cursor_past_the_end_is_refused() {
    let stored = Stored::new(LINE);
    let page = stored.page(None, 50, None).unwrap();
    let cursor = page.next_cursor.unwrap();
    let result = stored
        .store
        .root()
        .join("runs")
        .join(stored.id.as_str())
        .join("result.json");
    let text = std::fs::read_to_string(&result).unwrap();
    let edited = text.replace(
        &format!("\"records\": {}", stored.records),
        "\"records\": 50",
    );
    assert_ne!(text, edited);
    std::fs::write(&result, edited).unwrap();
    let failure = stored.page(None, 50, Some(&cursor)).unwrap_err();
    assert_eq!(type_of(&failure), "trace.cursor");
    assert!(failure.diagnostics[0].message.contains("past the end"));
}

/// `age` is the time since the item was created: checked against a fold of the item
/// records written here, from the trace itself.
#[test]
fn age_is_the_time_since_creation() {
    let stored = Stored::new(LINE);
    let file = File::open(stored.trace_path()).unwrap();
    let reader = TraceReader::<_, FlowMessage>::new(BufReader::new(file)).unwrap();
    let mut born = BTreeMap::new();
    let mut expected = Vec::new();
    for (index, record) in reader.enumerate() {
        let record = record.unwrap();
        let item = match &record {
            Record::ItemCreated { time, item, .. } => {
                born.insert(item.as_u64(), *time);
                Some(item.as_u64())
            }
            Record::ItemDisposed { item, how, .. } => {
                assert_eq!(*how, Disposal::Delivered);
                Some(item.as_u64())
            }
            Record::Event {
                item: Some(item), ..
            }
            | Record::Event {
                message: FlowMessage::CycleDone { item },
                ..
            }
            | Record::Note {
                message: FlowMessage::CycleStarted { item, .. } | FlowMessage::CycleDone { item },
                ..
            } => Some(item.as_u64()),
            Record::Event { .. } | Record::Note { .. } | Record::Decision { .. } => None,
        };
        if let Some(item) = item {
            let age = record.time().as_nanos() - born[&item].as_nanos();
            expected.push((index as u64, SimDuration::from_nanos(age)));
        }
    }
    let found: Vec<(u64, SimDuration)> = records(&stored.walk(Some("age >= 0s"), &[10_000]))
        .into_iter()
        .map(|r| (r.index, r.age.unwrap()))
        .collect();
    assert_eq!(found, expected);
    // The same, a page at a time: each page reads from the first record.
    let paged: Vec<(u64, SimDuration)> = records(&stored.walk(Some("age >= 0s"), &[333]))
        .into_iter()
        .map(|r| (r.index, r.age.unwrap()))
        .collect();
    assert_eq!(paged, expected);
}

/// Two orders of two variants through a machine that changes over, and an assembly.
const ORDERED: &str = "format: \"1.0\"\nmodel: {name: ordered, seed: 7}\n\
    experiment: {type: terminating, horizon: 4h, start: \"2026-03-02T06:00:00+01:00\"}\n\
    materials: [{id: bottle, unit: parts}]\n\
    products: [{id: carton, bom: [{material: bottle, qty: 2 parts}]}]\n\
    orders:\n\
    - {id: A-1, product: carton, variant: still, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02T09:00\"}\n\
    - {id: B-1, product: carton, variant: sparkling, quantity: 4 parts, release: \"2026-03-02\", due: \"2026-03-02T10:00\"}\n\
    components:\n\
    - {id: bottles, type: Source, material: bottle, releases: orders, variants: [still, sparkling]}\n\
    - {id: fill, type: Machine, cycle_time: 24s, setup: {per_variant: 5min}}\n\
    - {id: pack, type: Assembly, produces: carton, cycle_time: 45s}\n\
    - {id: sink, type: Sink}\n\
    flow: [[bottles, fill, pack, sink]]\n";

/// A record gives the order, the variant and the unit its message states, by name, and
/// they can be filtered on: checked against the messages in the trace itself.
#[test]
fn a_record_says_its_order_variant_and_unit() {
    let stored = Stored::new(ORDERED);
    let file = File::open(stored.trace_path()).unwrap();
    let reader = TraceReader::<_, FlowMessage>::new(BufReader::new(file)).unwrap();
    let mut variants = BTreeMap::new();
    let mut orders = BTreeMap::new();
    let mut expected = Vec::new();
    for record in reader {
        let record = record.unwrap();
        let (message, carried) = match &record {
            Record::Event { message, item, .. } => (Some(message), *item),
            Record::Note { message, .. } | Record::Decision { message, .. } => {
                (Some(message), None)
            }
            Record::ItemCreated { item, .. } | Record::ItemDisposed { item, .. } => {
                (None, Some(*item))
            }
        };
        let (mut item, mut variant, mut order) = (carried, None, None);
        match message {
            Some(FlowMessage::VariantName { id, name }) => {
                variants.insert(*id, name.clone());
                variant = Some(name.clone());
            }
            Some(FlowMessage::OrderName { order: number, id }) => {
                orders.insert(*number, id.clone());
                order = Some(id.clone());
            }
            Some(FlowMessage::Arrive(attrs)) => variant = Some(variants[&attrs.variant].clone()),
            Some(FlowMessage::Changeover { to, .. }) => variant = Some(variants[to].clone()),
            Some(FlowMessage::Released {
                item: named,
                order: number,
            }) => {
                item = Some(*named);
                order = Some(orders[number].clone());
            }
            Some(
                FlowMessage::CycleStarted { item: named, .. }
                | FlowMessage::CycleDone { item: named }
                | FlowMessage::Assembled { item: named, .. },
            ) => item = Some(*named),
            Some(FlowMessage::RouteDecision(decision)) => item = Some(decision.item),
            Some(FlowMessage::OfferOf(unit)) => item = item.or(unit.item),
            _ => {}
        }
        expected.push((item.map(taktsim_core::ItemId::as_u64), variant, order));
    }
    let said = |r: PageRecord| (r.item, r.variant, r.order);
    let found: Vec<_> = records(&stored.walk(None, &[500]))
        .into_iter()
        .map(said)
        .collect();
    assert_eq!(found, expected);

    // An order's units are the ones released for it: 2 bottles for each carton.
    let released = |order: &str| {
        let filter = format!("message == 'released' and order == '{order}'");
        records(&stored.walk(Some(&filter), &[3])).len()
    };
    assert_eq!((released("A-1"), released("B-1")), (10, 8));
    let changes = records(&stored.walk(
        Some("message == 'changeover' and variant == 'sparkling'"),
        &[10],
    ));
    assert_ne!(changes, [] as [PageRecord; 0]);
    assert!(changes.iter().all(|r| r.component == "fill"));
    // A cursor reads on without the start of the trace, and says the same.
    let whole = records(&stored.walk(Some("variant == 'still'"), &[10_000]));
    assert_eq!(
        records(&stored.walk(Some("variant == 'still'"), &[4])),
        whole
    );

    let failure = stored.page(Some("order == 'C-1'"), 5, None).unwrap_err();
    assert_eq!(type_of(&failure), "trace.filter");
}

/// A record that names one unit is found by it, whatever it says of it: an inspection's
/// result and the route decision after it. What names several units has no `item`.
#[test]
fn a_unit_is_found_wherever_a_record_names_it_alone() {
    let stored = Stored::new(INSPECTED);
    let of = |filter: &str| records(&stored.walk(Some(filter), &[10_000]));
    let judged = of("message == 'inspection_decision'");
    assert_ne!(judged, [] as [PageRecord; 0]);
    assert!(judged.iter().all(|r| r.item.is_some()));
    let unit = judged[3].item.unwrap();
    assert!(of(&format!("item == {unit}")).contains(&judged[3]));

    // A Split says each time which pieces it made: three, or one.
    let split = |qty: u32| {
        let model = format!(
            "format: \"1.0\"\nmodel: {{name: cut, seed: 1}}\n\
             experiment: {{type: terminating, horizon: 10min}}\n\
             materials: [{{id: panel, unit: parts}}, {{id: board, unit: parts}}]\n\
             components:\n\
             - {{id: panels, type: Source, material: panel}}\n\
             - {{id: cut, type: Split, takes: panel, gives: [{{material: board, qty: {qty} parts}}], cycle_time: 20s}}\n\
             - {{id: left, type: Sink}}\n\
             - {{id: right, type: Sink}}\n\
             flow: [[panels, cut], {{from: cut, to: [left, right], choose: shortest_queue}}]\n"
        );
        let stored = Stored::new(&model);
        let of = |filter: &str| records(&stored.walk(Some(filter), &[10_000]));
        (of("message == 'pieces'"), of("message == 'route_decision'"))
    };
    let (several, routed) = split(3);
    assert_ne!(several, [] as [PageRecord; 0]);
    assert!(several.iter().all(|r| r.item.is_none()));
    assert_ne!(routed, [] as [PageRecord; 0]);
    assert!(routed.iter().all(|r| r.item.is_some()));
    let (one, _) = split(1);
    assert_ne!(one, [] as [PageRecord; 0]);
    assert!(one.iter().all(|r| r.item.is_some()));
}

/// A variant the model calls `default`, beside another, is a variant like any other.
#[test]
fn a_variant_called_default_beside_another_is_named() {
    let model = ORDERED.replace("still", "default");
    let stored = Stored::new(&model);
    for variant in ["default", "sparkling"] {
        let filter = format!("message == 'arrive' and variant == '{variant}'");
        assert_ne!(
            records(&stored.walk(Some(&filter), &[500])),
            [] as [PageRecord; 0],
            "{variant}"
        );
    }
}

/// A page read back from its JSON is the same page, with its variants and orders.
#[test]
fn a_page_with_variants_and_orders_reads_back_the_same() {
    let page = Stored::new(ORDERED).page(None, 200, None).unwrap();
    assert!(page.records.iter().any(|r| r.variant.is_some()));
    assert!(page.records.iter().any(|r| r.order.is_some()));
    let read: TracePage = decode_str(&page.encode().to_string(), Format::Json).unwrap();
    assert_eq!(read, page);
}

/// A misspelt order among thousands is refused with the closest one, and not all of them.
#[test]
fn a_misspelt_order_does_not_list_them_all() {
    let orders: Vec<String> = (0..3_000)
        .map(|n| {
            format!(
                "- {{id: A-{n}, product: carton, variant: still, quantity: 1 parts, \
                 release: \"2026-03-02\", due: \"2026-03-03\"}}"
            )
        })
        .collect();
    let orders = orders.join("\n");
    let (before, rest) = ORDERED.split_once("- {id: A-1,").unwrap();
    let (_, after) = rest.split_once("components:").unwrap();
    let model = format!("{}\n{orders}\ncomponents:{after}", before.trim_end());
    let failure = Stored::new(&model)
        .page(Some("order == 'A-12x'"), 5, None)
        .unwrap_err();
    let said = failure.diagnostics[0].encode().to_string();
    assert!(said.contains("A-12"), "{said}");
    assert!(said.contains("and 2900 more"), "{said}");
    assert!(said.len() < 6_000, "{} bytes", said.len());
}

/// Nothing else lists the names of the messages, so a refusal gives them all.
#[test]
fn a_misspelt_message_lists_every_name() {
    let failure = Stored::new(LINE)
        .page(Some("message == 'arive'"), 5, None)
        .unwrap_err();
    let said = failure.diagnostics[0].encode().to_string();
    for name in <Flow as Domain>::MESSAGES {
        assert!(said.contains(&format!("'{name}'")), "{name}: {said}");
    }
}

/// A model without variants or orders has neither field: no record repeats `default`,
/// and a filter that names one is refused before the trace is opened.
#[test]
fn a_model_without_variants_or_orders_has_no_such_field() {
    let stored = Stored::new(LINE);
    let all = records(&stored.walk(None, &[10_000]));
    assert!(all.iter().all(|r| r.variant.is_none() && r.order.is_none()));
    for filter in ["variant == 'default'", "order == 'A-1'"] {
        let failure = stored.page(Some(filter), 5, None).unwrap_err();
        assert_eq!(type_of(&failure), "trace.filter", "{filter}");
        // Nor is it offered.
        let allowed = failure.diagnostics[0].allowed.clone().unwrap();
        assert!(
            allowed.contains("item, age, how, message, state"),
            "{allowed}"
        );
        assert!(
            !allowed.contains("variant") && !allowed.contains("order"),
            "{allowed}"
        );
    }
}

/// `age` is printed only when the filter names it.
#[test]
fn age_is_printed_only_when_named() {
    let stored = Stored::new(LINE);
    let without = stored
        .page(Some("kind == 'item_disposed'"), 20, None)
        .unwrap();
    assert!(without.records.iter().all(|r| r.age.is_none()));
    let with = stored
        .page(Some("kind == 'item_disposed' and age >= 0s"), 20, None)
        .unwrap();
    assert!(with.records.iter().all(|r| r.age.is_some()));
    assert_eq!(
        without.records.iter().map(|r| r.index).collect::<Vec<_>>(),
        with.records.iter().map(|r| r.index).collect::<Vec<_>>()
    );
}

/// A page without `age` skips the chunks before its cursor unread: with a byte of
/// the first chunk damaged, it still reads; a page with `age` reads from the first
/// record and finds the damage.
#[test]
fn a_page_without_age_skips_chunks() {
    // Long enough for several chunks of 64 KiB.
    let stored = Stored::new(&LINE.replace("horizon: 3h", "horizon: 16h"));
    let plain = Some("kind == 'item_disposed'");
    let aged = Some("kind == 'item_disposed' and age >= 0s");
    let skip = |filter| {
        // A cursor past the first chunk: its records hold at most 64 KiB.
        let mut cursor = None;
        loop {
            let page = stored.page(filter, 200, cursor.as_deref()).unwrap();
            cursor = page.next_cursor;
            if page.scanned.to > stored.records / 2 {
                return cursor.unwrap();
            }
        }
    };
    let (plain_cursor, aged_cursor) = (skip(plain), skip(aged));
    let path = stored.trace_path();
    let mut bytes = std::fs::read(&path).unwrap();
    let mut reader =
        TraceReader::<_, taktsim_components::FlowMessage>::new(bytes.as_slice()).unwrap();
    while reader.next_record().unwrap().is_some() {}
    let chunks = reader.summary().unwrap().chunks;
    assert!(chunks > 2, "{chunks} chunks");
    // Well inside the first chunk's records, after a header of a few hundred bytes.
    bytes[2_000] ^= 0xff;
    std::fs::write(&path, &bytes).unwrap();
    let page = stored.page(plain, 200, Some(&plain_cursor)).unwrap();
    assert_ne!(page.records, [] as [PageRecord; 0]);
    let failure = stored.page(aged, 200, Some(&aged_cursor)).unwrap_err();
    assert_eq!(type_of(&failure), "trace.read");
    assert_eq!(failure.class, FailureClass::Io);
    let failure = stored.page(plain, 200, None).unwrap_err();
    assert_eq!(type_of(&failure), "trace.read", "from the start it is read");
}

/// A trace an older release stored is another format, not damage (ADR-0060 §6): its
/// version comes first, so nothing else of it is read.
#[test]
fn a_trace_of_an_older_format_is_not_called_damaged() {
    let stored = Stored::new(LINE);
    let path = stored.trace_path();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8..10].copy_from_slice(&3_u16.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    let failure = stored.page(None, 10, None).unwrap_err();
    assert_eq!(type_of(&failure), "trace.format");
    assert_eq!(failure.class, FailureClass::Io);
    let line = &failure.diagnostics[0];
    assert!(
        line.message
            .contains("trace format version 3 is not supported: this build reads version 4 only"),
        "{line:?}"
    );
}

/// An id with no run is `store.unknown_id`; an experiment's id says to query one of
/// its runs, and gives one as the example.
#[test]
fn an_unknown_or_experiment_id_is_refused() {
    let stored = Stored::new(LINE);
    let unknown: RunId = format!("taktsim-core-{}", "0".repeat(64)).parse().unwrap();
    let failure = stored.page_of(&unknown, None, 10, None).unwrap_err();
    assert_eq!(type_of(&failure), "store.unknown_id");
    assert_eq!(failure.class, FailureClass::Invalid);
    let seeds = [taktsim_run::SeedSpec::Range { first: 1, last: 2 }];
    let response = run(
        &stored.registry,
        ModelSource::Text(LINE, Format::Yaml),
        &RunRequest {
            seed_specs: &seeds,
            ..RunRequest::new()
        },
        &stored.store,
    )
    .unwrap();
    let experiment: RunId = response
        .result
        .experiment_id
        .unwrap()
        .as_str()
        .parse()
        .unwrap();
    let failure = stored.page_of(&experiment, None, 10, None).unwrap_err();
    assert_eq!(type_of(&failure), "store.unknown_id");
    let example: RunId = failure.diagnostics[0]
        .example
        .clone()
        .unwrap()
        .parse()
        .unwrap();
    assert!(stored.page_of(&example, None, 10, None).is_ok());
}

/// The `experiment_id` a one-seed run's result carries (ADR-0024 §8) is not a run id
/// either, but the refusal names that one run, as its example (issue #181, finding
/// 25): before, it said only "no run … in the store".
#[test]
fn a_one_seed_runs_experiment_id_names_its_run() {
    let stored = Stored::new(LINE);
    let response = run(
        &stored.registry,
        ModelSource::Text(LINE, Format::Yaml),
        &RunRequest::new(),
        &stored.store,
    )
    .unwrap();
    let experiment: RunId = response
        .result
        .experiment_id
        .unwrap()
        .as_str()
        .parse()
        .unwrap();
    let failure = stored.page_of(&experiment, None, 10, None).unwrap_err();
    assert_eq!(type_of(&failure), "store.unknown_id");
    assert_eq!(failure.class, FailureClass::Invalid);
    let line = &failure.diagnostics[0];
    assert_eq!(line.example.as_deref(), Some(stored.id.as_str()));
    assert!(
        line.message.contains(&format!(
            "is the experiment id of the one run {}",
            stored.id
        )),
        "{}",
        line.message
    );
}

/// A page is a function of the store, the run and the arguments: the same bytes
/// twice, and no absolute path in it.
#[test]
fn a_page_is_the_same_bytes_every_time() {
    let stored = Stored::new(LINE);
    let filter = Some("component == 'cut' and state == 'down'");
    let first = stored.page(filter, 5, None).unwrap().to_text();
    assert_eq!(first, stored.page(filter, 5, None).unwrap().to_text());
    assert!(!first.contains(stored.store.root().to_str().unwrap()));
    let read: TracePage = taktsim_model::decode_str(&first, Format::Json).unwrap();
    assert_eq!(read.to_text(), first);
}

/// A limit above 10,000 is refused at `--limit`, as the parser refuses it.
#[test]
fn a_limit_above_the_most_is_refused() {
    let stored = Stored::new(LINE);
    let failure = stored.page(None, 10_001, None).unwrap_err();
    assert_eq!(type_of(&failure), "args.invalid_value");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--limit"));
    assert!(stored.page(None, 10_000, None).is_ok());
}

/// The end of a step of a cycle is a message like any other, and a filter can name it.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_model_with_loading_can_be_asked_for_its_messages() {
    let yaml = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 5min}\n\
        components:\n\
        - {id: source, type: Source}\n\
        - {id: cut, type: Machine, cycle_time: 1min, load: {time: 30s, by: hands}}\n\
        - {id: sink, type: Sink}\n\
        - {id: hands, type: Operator, people: 1}\n\
        flow: [[source, cut, sink]]\n";
    let stored = Stored::new(yaml);
    let times = |filter: &str| {
        let page = stored.page(Some(filter), 100, None).unwrap();
        let times = page.records.iter().map(|r| r.time.to_string());
        times.collect::<Vec<_>>()
    };
    assert_eq!(
        times("message == 'step_done'"),
        ["30s", "2min", "210s", "5min"]
    );
    assert_eq!(
        times("message == 'person_state' and state == 'busy'").len(),
        4
    );
}

/// A record of a person says which of the group, from 1, and at which station; a model
/// without people has no such field to name.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_person_and_their_station_can_be_asked_for() {
    let yaml = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 20min}\n\
        components:\n\
        - {id: source, type: Source}\n\
        - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 10min}, duration: 3min, by: fitters}]}\n\
        - {id: sink, type: Sink}\n\
        - {id: fitters, type: Operator, people: 2, walking_time: 1min}\n\
        flow: [[source, cut, sink]]\n";
    let stored = Stored::new(yaml);
    let page = stored
        .page(Some("person == 1 and station == 'cut'"), 10, None)
        .unwrap();
    let said: Vec<String> = page
        .records
        .iter()
        .map(|r| {
            let state = r.state.as_deref().unwrap_or_default();
            format!("{} {} {state}", r.time, r.component)
        })
        .collect();
    assert_eq!(said, ["10min fitters walking", "11min fitters busy"]);
    assert_eq!(page.records[0].person, Some(1));
    let text = page.encode().to_string();
    let read: TracePage = decode_str(&text, Format::Json).unwrap();
    assert_eq!(read.records[0].person, Some(1));
    let nobody = text.replace("\"person\":1", "\"person\":0");
    assert_ne!(nobody, text);
    let e = decode_str::<TracePage>(&nobody, Format::Json).unwrap_err();
    assert!(e.to_string().contains("a whole number from 1"), "{e}");
    let failure = Stored::new(LINE)
        .page(Some("person == 1"), 10, None)
        .unwrap_err();
    let allowed = failure.diagnostics[0].allowed.clone().unwrap_or_default();
    assert!(!allowed.contains("station"), "{failure:?}");
}

/// A record of a piece of equipment says which of them, from 1, and which unit has it; a
/// model without equipment has no such field to name.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_piece_and_its_unit_can_be_asked_for() {
    let yaml = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 5min}\n\
        components:\n\
        - {id: source, type: Source}\n\
        - {id: load, type: Machine, cycle_time: 1min, attaches: pallets}\n\
        - {id: clear, type: Machine, cycle_time: 1min, releases: pallets}\n\
        - {id: sink, type: Sink}\n\
        - {id: pallets, type: Equipment, count: 2, return_time: 30s}\n\
        flow: [[source, load, clear, sink]]\n";
    let stored = Stored::new(yaml);
    let page = stored.page(Some("piece == 2"), 3, None).unwrap();
    let said: Vec<String> = page
        .records
        .iter()
        .map(|r| {
            let state = r.state.as_deref().unwrap_or_default();
            format!("{} {} {state} {:?}", r.time, r.component, r.item.is_some())
        })
        .collect();
    assert_eq!(
        said,
        [
            "0s pallets free false",
            "1min pallets held true",
            "3min pallets returning false"
        ]
    );
    let first = page.records[1].item.unwrap();
    // The text says it too: two free pieces are two different lines.
    let text = taktsim_run::text::trace_page(&page);
    let line = " 0s note pallets, message piece_state, state free, piece 2\n";
    assert!(text.contains(line), "{text}");
    let filter = format!("message == 'piece_state' and item == {first}");
    let held = stored.page(Some(&filter), 10, None).unwrap();
    assert_eq!(held.records.len(), 1);
    let read: TracePage = decode_str(&page.encode().to_string(), Format::Json).unwrap();
    assert_eq!(read, page);
    let failure = Stored::new(LINE)
        .page(Some("piece == 1"), 10, None)
        .unwrap_err();
    let allowed = failure.diagnostics[0].allowed.clone().unwrap_or_default();
    assert!(!allowed.contains("piece"), "{failure:?}");
}
