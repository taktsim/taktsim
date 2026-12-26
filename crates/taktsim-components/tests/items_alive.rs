//! The limit on items alive (ADR-0028, ADR-0022 question 20 b): a run that grows
//! without limit ends with a typed failure at the same event on every PC, not by
//! running out of memory, and a run within the limit is not touched.

mod support;

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};

use proptest::prelude::*;
use support::{document, load, registry};
use taktsim_components::{
    BuildError, ComponentType, Creation, Flow, FlowMessage, FlowShared, MAX_ITEMS_ALIVE, Ports,
    RunFailure, RunOptions, Wiring,
};
use taktsim_core::{
    Component, ComponentError, Context, Delivery, ItemId, NoTrace, RunOutcome, TraceRecord,
    TraceSink,
};
use taktsim_model::{ComponentParams, Encode, Format, Json, Loader, Model};
use taktsim_trace::{ReadError, Record, TraceReader};

/// A failure's fields, to compare two runs: path, component, held, example,
/// created by, time, items. `None` for another failure.
type Fields = (String, String, u64, Option<String>, String, String, u64);

fn too_many(failure: &RunFailure) -> Option<Fields> {
    let RunFailure::TooManyItems {
        path,
        component,
        held,
        example,
        created_by,
        time,
        items,
    } = failure
    else {
        return None;
    };
    Some((
        path.to_string(),
        component.clone(),
        *held,
        example.clone(),
        created_by.clone(),
        time.to_string(),
        *items,
    ))
}

/// The fields of a failure named at `at`: path, component, held and example.
fn fields(at: (&str, &str, u64, &str), by: &str, time: &str, items: u64) -> Fields {
    let (path, component, held, example) = at;
    (
        path.to_owned(),
        component.to_owned(),
        held,
        Some(example.to_owned()),
        by.to_owned(),
        time.to_owned(),
        items,
    )
}

/// A Source with `interarrival` and `batch` into a Buffer of 10¹² places in front
/// of a Machine that takes an hour a part.
fn into_a_huge_buffer(interarrival: &str, batch: &str) -> Model {
    load(&document(
        "1000d",
        &format!(
            "  - {{id: source, type: Source, interarrival: {interarrival}{batch}}}\n  \
             - {{id: queue, type: Buffer, capacity: 1000000000000 parts}}\n  \
             - {{id: cut, type: Machine, cycle_time: 1h}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, queue, cut, sink]",
    ))
}

/// The question's first case: a part a second into a Buffer of 10¹² places, in
/// front of a Machine of an hour a part. Checks are off, as calibration inner
/// loops will run; `a_checked_line_that_grows_without_limit_ends_the_same_way`
/// runs it checked, as the CLI does.
///
/// Part n is created at n s, and the Machine finishes its k-th part at
/// 1 s + k h. At 1,000,278 s, 1,000,278 parts were created and 277 finished:
/// 1,000,001 are alive, one in the Machine, the one just created still in the
/// Source, and 999,999 in the Buffer.
#[test]
fn a_line_that_grows_without_limit_ends_with_the_typed_failure() {
    let model = into_a_huge_buffer("1s", "");
    let registry = registry();
    let failure = registry
        .prepare(&model, RunOptions::new().seed(1).without_checks())
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    assert_eq!(
        too_many(&failure),
        Some(fields(
            ("components[1]", "queue", 999_999, "capacity: 100 parts"),
            "source",
            "1000278s",
            MAX_ITEMS_ALIVE + 1
        ))
    );
    assert_eq!(
        failure.path().map(ToString::to_string).as_deref(),
        Some("components[1]")
    );
    assert_eq!(
        failure.to_string(),
        "components[1]: 1000001 items alive at 1000278s, more than the 1000000 a run allows at \
         once; `queue` holds 999999 of them, and `source` created the last; let it hold fewer, \
         e.g. `capacity: 100 parts`"
    );
    assert_eq!(
        failure.found().as_deref(),
        Some(
            "1000001 items alive at 1000278s, 999999 of them in `queue`; `source` created the last"
        )
    );
    assert_eq!(
        failure.allowed().as_deref(),
        Some(
            "at most 1000000 items alive at once: fewer where they pile up, through Buffer \
             capacities, smaller batches or fewer arrivals"
        )
    );
    assert_eq!(failure.example().as_deref(), Some("capacity: 100 parts"));

    // The example, in the entry at the path, runs to the horizon: the Source then
    // holds its part until there is room (ADR-0022 §7).
    let capped = load(&document(
        "1000d",
        "  - {id: source, type: Source, interarrival: 1s}\n  \
         - {id: queue, type: Buffer, capacity: 100 parts}\n  \
         - {id: cut, type: Machine, cycle_time: 1h}\n  \
         - {id: sink, type: Sink}",
        "  - [source, queue, cut, sink]",
    ));
    let report = registry
        .prepare(&capped, RunOptions::new().seed(1))
        .unwrap()
        .run(&mut NoTrace)
        .unwrap();
    assert_eq!(report.summary.outcome, RunOutcome::Horizon);
}

/// The same line checked, as every CLI run is. Conservation is checked through
/// each component's ledger, at a cost per part moved (ADR-0029), so the run
/// reaches the limit at the same event as unchecked, instead of slowing down as
/// the square of what the Buffer holds (ADR-0028 §6), which took hours.
#[test]
fn a_checked_line_that_grows_without_limit_ends_the_same_way() {
    let model = into_a_huge_buffer("1s", "");
    let failure = registry()
        .prepare(&model, RunOptions::new().seed(1))
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    // What `a_line_that_grows_without_limit_ends_with_the_typed_failure` finds
    // without checks.
    assert_eq!(
        too_many(&failure),
        Some(fields(
            ("components[1]", "queue", 999_999, "capacity: 100 parts"),
            "source",
            "1000278s",
            MAX_ITEMS_ALIVE + 1
        ))
    );
}

/// The question's second case: a Source whose interval draws 0 ns, here with a
/// batch, fills the Buffer at one instant. The budget of events per instant
/// (ADR-0022 §6) would need a million batches; the limit ends the run at the
/// sixteenth, 16 × 65,535 parts. The Machine holds one, and the last part of
/// the fifteenth batch is still on its way to the Buffer when the sixteenth
/// is created, so it counts with the Source.
#[test]
fn a_source_drawing_0_ns_fills_one_instant_until_the_limit() {
    let model = into_a_huge_buffer(
        "{dist: gamma, mean: 1s, cv: 1000000}",
        ", batch: 65535 parts",
    );
    let failure = registry()
        .prepare(&model, RunOptions::new().seed(1).without_checks())
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    assert_eq!(
        too_many(&failure),
        Some(fields(
            (
                "components[1]",
                "queue",
                15 * 65_535 - 2,
                "capacity: 100 parts"
            ),
            "source",
            "0s",
            16 * 65_535
        ))
    );
}

/// Timed Sources releasing one batch each at 1 h, of the sizes in `batches`, in
/// the order of their ids, all into one Machine of an hour a part; the horizon
/// is 2 h, so every part is still alive at the end.
#[allow(clippy::unwrap_used)] // Test helper.
fn batches_at_once(batches: &[u64]) -> Model {
    let (mut sources, mut edges) = (String::new(), String::new());
    for (i, batch) in batches.iter().enumerate() {
        writeln!(
            sources,
            "  - {{id: s{i:02}, type: Source, interarrival: 1h, batch: {batch} parts}}"
        )
        .unwrap();
        writeln!(edges, "  - [s{i:02}, cut]").unwrap();
    }
    load(&document(
        "2h",
        &format!(
            "{sources}  - {{id: cut, type: Machine, cycle_time: 1h}}\n  - {{id: sink, type: Sink}}"
        ),
        &format!("{edges}  - [cut, sink]"),
    ))
}

/// Fifteen batches of 65,535 and one of `last`; 16,975 makes exactly the limit.
fn up_to_the_limit(last: u64) -> Model {
    let mut batches = vec![65_535; 15];
    batches.push(last);
    batches_at_once(&batches)
}

/// Exactly the limit alive at once runs to its horizon, checks on.
#[test]
fn the_most_items_the_limit_allows_run_untouched() {
    let report = registry()
        .prepare(&up_to_the_limit(16_975), RunOptions::new().seed(1))
        .unwrap()
        .run(&mut NoTrace)
        .unwrap();
    assert_eq!(report.summary.outcome, RunOutcome::Horizon);
    assert_eq!(report.items.created.get(), MAX_ITEMS_ALIVE);
}

/// One more item, and the run ends at the event that created it, the same with
/// checks on or off, traced or not. No Buffer holds any item and each of the first
/// fifteen Sources holds its whole batch, so the first of them is named, with an
/// example valid at a Source; written there, the model runs.
#[test]
fn one_item_past_the_limit_ends_the_run_at_its_event() {
    let model = up_to_the_limit(16_976);
    let registry = registry();
    let expected = fields(
        ("components[0]", "s00", 65_535, "batch: 1 parts"),
        "s15",
        "1h",
        MAX_ITEMS_ALIVE + 1,
    );
    let failure = registry
        .prepare(&model, RunOptions::new().seed(1))
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    assert_eq!(too_many(&failure), Some(expected.clone()));
    let unchecked = registry
        .prepare(&model, RunOptions::new().seed(1).without_checks())
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    assert_eq!(too_many(&unchecked), Some(expected.clone()));
    let traced = registry
        .prepare(&model, RunOptions::new().seed(1))
        .unwrap()
        .run_traced(std::io::sink())
        .unwrap_err();
    assert_eq!(too_many(&traced), Some(expected));

    let mut batches = vec![65_535; 15];
    batches.push(16_976);
    batches[0] = 1;
    let fixed = registry
        .prepare(&batches_at_once(&batches), RunOptions::new().seed(1))
        .unwrap()
        .run(&mut NoTrace)
        .unwrap();
    assert_eq!(fixed.summary.outcome, RunOutcome::Horizon);
}

/// The fullest component is named, with its own type's example, even beside a
/// Buffer that holds items: a `capacity` there would not end the run. A Source
/// sends a part a minute into `buf`, in front of `cut`, which is busy with the
/// first of them for an hour; at 1 h the sixteen batches pass the limit. By then
/// `early` has made 59 parts: one in `cut`, 58 in `buf`, against 65,535 in each of
/// `s00` to `s14`.
#[test]
fn the_fullest_component_is_named_even_beside_a_buffer() {
    let (mut batches, mut edges) = (String::new(), String::new());
    for i in 0..16 {
        writeln!(
            batches,
            "  - {{id: s{i:02}, type: Source, interarrival: 1h, batch: 65535 parts}}"
        )
        .unwrap();
        writeln!(edges, "  - [s{i:02}, cut]").unwrap();
    }
    let model = load(&document(
        "2h",
        &format!(
            "  - {{id: early, type: Source, interarrival: 1min}}\n  \
             - {{id: buf, type: Buffer, capacity: 1000000000000 parts}}\n\
             {batches}  - {{id: cut, type: Machine, cycle_time: 1h}}\n  - {{id: sink, type: Sink}}"
        ),
        &format!("  - [early, buf, cut]\n{edges}  - [cut, sink]"),
    ));
    let failure = registry()
        .prepare(&model, RunOptions::new().seed(1))
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    assert_eq!(
        too_many(&failure),
        Some(fields(
            ("components[2]", "s00", 65_535, "batch: 1 parts"),
            "s15",
            "1h",
            16 * 65_535 + 59
        ))
    );
}

/// A bench that cannot keep up, beside a Buffer that is full and innocent (ADR-0053
/// §3): the bench holds more than half of all parts, its type gives no entry to hold
/// fewer, and it is named, without an example.
///
/// A part every 2 s is tested in 1 s and sent to a bench of 1,000 h; the bench's first
/// repair ends after the run, so it holds every part but the one just created. `early`
/// sends a part a second into `buf`, 100 places before a Machine of 1,000 h: one in the
/// Machine, 100 in `buf` and one waiting in `early`, 102 for ever.
#[test]
fn a_bench_that_holds_most_parts_is_named_before_a_buffer() {
    let model = load(&document(
        "2000000s",
        "  - {id: source, type: Source, interarrival: 2s}\n  \
         - {id: test, type: Inspection, inspection_time: 1s, rework_rate: 100%, rework_to: repair, max_reworks: 1}\n  \
         - {id: repair, type: Machine, cycle_time: 1000h}\n  \
         - {id: early, type: Source, interarrival: 1s}\n  \
         - {id: buf, type: Buffer, capacity: 100 parts}\n  \
         - {id: slow, type: Machine, cycle_time: 1000h}\n  \
         - {id: sink, type: Sink}",
        "  - [source, test, sink]\n  - [repair, test]\n  - [early, buf, slow, sink]",
    ));
    let failure = registry()
        .prepare(&model, RunOptions::new().seed(1).without_checks())
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    let (path, component, held, example, by, time, items) = too_many(&failure).unwrap();
    assert_eq!(
        (path.as_str(), component.as_str()),
        ("components[2]", "repair")
    );
    // 102 beside the bench's line, and the part just created.
    assert_eq!((held, items), (MAX_ITEMS_ALIVE - 102, MAX_ITEMS_ALIVE + 1));
    assert_eq!((example, by.as_str()), (None, "source"));
    assert_eq!(time, format!("{}s", 2 * (MAX_ITEMS_ALIVE - 101)));
}

/// Sets the caller's cancel flag while recording the `at`-th event.
struct CancelAt<'a> {
    flag: &'a AtomicBool,
    at: u64,
    events: u64,
}

impl TraceSink<FlowMessage> for CancelAt<'_> {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event { .. } = record {
            self.events += 1;
            if self.events == self.at {
                self.flag.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// The caller's flag is passed on at every record, not only between the run
/// layer's steps, which here last the whole 1,000 events of its limit: set while
/// the tenth event is recorded, it stops the run before the eleventh.
#[test]
fn a_cancel_set_during_a_run_stops_it_before_the_next_event() {
    let flag = AtomicBool::new(false);
    let mut sink = CancelAt {
        flag: &flag,
        at: 10,
        events: 0,
    };
    let report = registry()
        .prepare(
            &into_a_huge_buffer("1s", ""),
            RunOptions::new().seed(1).max_events(1000).cancel_on(&flag),
        )
        .unwrap()
        .run(&mut sink)
        .unwrap();
    assert_eq!(report.summary.outcome, RunOutcome::Cancelled);
    assert_eq!(report.summary.events, 10);
}

/// The trace stops where the run stops: right after the event that created the
/// item past the limit, cut off without an end marker (ADR-0021).
#[test]
fn the_trace_stops_after_the_event_that_passed_the_limit() {
    let model = batches_at_once(&[65_535; 16]);
    let mut bytes = Vec::new();
    let failure = registry()
        .prepare(&model, RunOptions::new().seed(1))
        .unwrap()
        .run_traced(&mut bytes)
        .unwrap_err();
    assert!(too_many(&failure).is_some(), "{failure}");
    let reader = TraceReader::<_, FlowMessage>::new(bytes.as_slice()).unwrap();
    let (mut created, mut at_last_event, mut error) = (0_u64, None, None);
    for record in reader {
        match record {
            Ok(Record::ItemCreated { .. }) => created += 1,
            Ok(Record::Event { .. }) => at_last_event = Some(created),
            Ok(Record::ItemDisposed { .. } | Record::Note { .. } | Record::Decision { .. }) => {}
            Err(e) => error = Some(e),
        }
    }
    assert!(
        matches!(error, Some(ReadError::Truncated { .. })),
        "{error:?}"
    );
    // Every part of the sixteenth batch is in the trace, and no event after it.
    assert_eq!(created, 16 * 65_535);
    assert_eq!(at_last_event, Some(15 * 65_535));
}

/// The engine's cancel flag is now the run layer's own; the caller's still
/// reaches it.
#[test]
fn a_cancel_flag_still_cancels() {
    let flag = AtomicBool::new(true);
    let report = registry()
        .prepare(
            &into_a_huge_buffer("1s", ""),
            RunOptions::new().seed(1).cancel_on(&flag),
        )
        .unwrap()
        .run(&mut NoTrace)
        .unwrap();
    assert_eq!(report.summary.outcome, RunOutcome::Cancelled);
    assert_eq!(report.summary.events, 0);
}

/// Batch sizes, 16 to 20 of them, adding up to the limit plus `extra`, each from 1
/// to 65,535, spread unevenly by `moves`.
#[allow(clippy::unwrap_used)] // Test helper.
fn batches(sources: usize, extra: i64, moves: &[(usize, usize, u64)]) -> Vec<u64> {
    let total = MAX_ITEMS_ALIVE.checked_add_signed(extra).unwrap();
    let n = sources as u64;
    let mut batches: Vec<u64> = (0..n)
        .map(|i| total / n + u64::from(i < total % n))
        .collect();
    for &(from, to, amount) in moves {
        let (from, to) = (from % sources, to % sources);
        let amount = amount.min(batches[from] - 1).min(65_535 - batches[to]);
        batches[from] -= amount;
        batches[to] += amount;
    }
    batches
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    /// Batches released together in id order around the limit: the run ends
    /// exactly when they pass it, at the batch that does, with the items created
    /// up to its end; otherwise it reaches its horizon untouched.
    #[test]
    fn the_limit_holds_for_any_batches_around_it(
        sources in 16_usize..=20,
        extra in prop_oneof![-3_i64..=3, 4_i64..=48_560],
        moves in prop::collection::vec((0_usize..20, 0_usize..20, 0_u64..=20_000), 0..12),
    ) {
        let batches = batches(sources, extra, &moves);
        let result = registry()
            .prepare(&batches_at_once(&batches), RunOptions::new().seed(1))
            .unwrap()
            .run(&mut NoTrace);
        let mut sum = 0;
        let crossing = batches.iter().position(|batch| {
            sum += batch;
            sum > MAX_ITEMS_ALIVE
        });
        match crossing {
            None => {
                let report = result.unwrap();
                prop_assert_eq!(report.summary.outcome, RunOutcome::Horizon);
                prop_assert_eq!(report.items.created.get(), batches.iter().sum::<u64>());
            }
            Some(at) => {
                let failure = result.unwrap_err();
                let (_, _, _, _, by, time, items) = too_many(&failure).unwrap();
                prop_assert_eq!(by, format!("s{at:02}"));
                prop_assert_eq!(time, "1h");
                prop_assert_eq!(items, batches[..=at].iter().sum::<u64>());
            }
        }
    }
}

/// The re-check's model: Source `s00` releases 65,535 parts at 40 min into Machine
/// `m` of 65,535 units, which takes them all and works on them for an hour; at
/// 1 h, 19 Sources `t01` to `t19` release 50,000 each towards `m`. `first` is
/// `t01`'s batch entry. The horizon, 70 min, comes before `s00`'s next batch.
#[allow(clippy::unwrap_used)] // Test helper.
fn a_full_machine(first: &str) -> Model {
    let (mut sources, mut edges) = (String::new(), String::new());
    for i in 1..=19 {
        let batch = if i == 1 { first } else { "batch: 50000 parts" };
        writeln!(
            sources,
            "  - {{id: t{i:02}, type: Source, interarrival: 1h, {batch}}}"
        )
        .unwrap();
        writeln!(edges, "  - [t{i:02}, m]").unwrap();
    }
    load(&document(
        "70min",
        &format!(
            "  - {{id: s00, type: Source, interarrival: 40min, batch: 65535 parts}}\n\
             {sources}  - {{id: m, type: Machine, cycle_time: 1h, capacity: 65535 parts}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        &format!("  - [s00, m]\n{edges}  - [m, sink]"),
    ))
}

/// A Machine creates nothing, so a smaller `capacity` would only leave its parts
/// waiting upstream: its type gives no example, and the failure names the fullest
/// component whose type gives one. At 1 h, `m` holds 65,535 parts and each `t`
/// Source 50,000: `t01` is named, and `batch: 1 parts` written there brings the
/// items alive to 965,536, under the limit, so the run reaches its horizon.
/// Checks are off: `m` takes in 65,535 parts, at O(k) each (ADR-0028 §6).
#[test]
fn a_full_machine_is_passed_over_for_a_source_that_can_hold_fewer() {
    let registry = registry();
    let failure = registry
        .prepare(
            &a_full_machine("batch: 50000 parts"),
            RunOptions::new().seed(1).without_checks(),
        )
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    assert_eq!(
        too_many(&failure),
        Some(fields(
            ("components[1]", "t01", 50_000, "batch: 1 parts"),
            "t19",
            "1h",
            65_535 + 19 * 50_000
        ))
    );
    let fixed = registry
        .prepare(
            &a_full_machine("batch: 1 parts"),
            RunOptions::new().seed(1).without_checks(),
        )
        .unwrap()
        .run(&mut NoTrace)
        .unwrap();
    assert_eq!(fixed.summary.outcome, RunOutcome::Horizon);
    assert_eq!(fixed.items.created.get(), 65_535 + 18 * 50_000 + 1);
}

/// What `example` each standard type gives loads in an entry of that type, in a
/// line that holds one component of each, and the line runs.
#[test]
fn every_types_entry_to_hold_fewer_loads_in_an_entry_of_that_type() {
    let registry = registry();
    // One entry of each type, with what it needs besides the example's key.
    let entries = [
        ("Source", "interarrival: 1min, batch: 2 parts"),
        ("Buffer", "capacity: 10 parts"),
        ("Machine", "cycle_time: 1min"),
        ("Inspection", "inspection_time: 30s"),
        ("Sink", ""),
    ];
    // A calendar, a Line, a group of people and equipment hold no loads and are in no flow
    // (ADR-0037 §2, ADR-0057 §1, ADR-0068 §1, ADR-0069 §1). An Assembly turns
    // several parts into one and a Split one into several, and they give no example.
    let outside_the_line = [
        "Assembly",
        "Equipment",
        "Line",
        "Operator",
        "ShiftCalendar",
        "Split",
    ];
    for name in outside_the_line {
        assert_eq!(registry.roles().hold_fewer(name), None, "{name}");
    }
    let types: Vec<&str> = registry.catalog().types().collect();
    for name in &types {
        assert!(
            entries.iter().any(|(t, _)| t == name) || outside_the_line.contains(name),
            "{name}: add an entry for it to this test"
        );
    }
    let mut checked = 0;
    for (name, _) in entries {
        let Some(example) = registry.roles().hold_fewer(name) else {
            continue;
        };
        let key = example.split(':').next().unwrap();
        let line = |type_name: &str, keys: &str| {
            let kept: Vec<&str> = keys
                .split(", ")
                .filter(|k| !k.is_empty())
                .filter(|k| type_name != name || !k.starts_with(&format!("{key}:")))
                .collect();
            let mut all = kept.join(", ");
            if type_name == name {
                if !all.is_empty() {
                    all.push_str(", ");
                }
                all.push_str(example);
            }
            format!(
                "{{id: {}, type: {type_name}, {all}}}",
                type_name.to_lowercase()
            )
        };
        let components: Vec<String> = entries.iter().map(|(t, k)| line(t, k)).collect();
        let model = load(&document(
            "1h",
            &format!("  - {}", components.join("\n  - ")),
            "  - [source, buffer, machine, inspection, sink]",
        ));
        let report = registry
            .prepare(&model, RunOptions::new().seed(1))
            .unwrap()
            .run(&mut NoTrace)
            .unwrap();
        assert_eq!(report.summary.outcome, RunOutcome::Horizon, "{name}");
        checked += 1;
    }
    assert_eq!(checked, 2, "the Buffer's and the Source's");
}

/// A component type that creates `n` items when it starts and holds them, and
/// gives no example: for the failure's fallback.
#[derive(Debug)]
struct Pile {}

impl Encode for Pile {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl ComponentParams for Pile {
    const TYPE: &'static str = "Pile";
    const EXAMPLE: &'static str = "{id: pile, type: Pile}";
    fn decode(_: &mut taktsim_model::Fields<'_, '_>) -> Option<Self> {
        Some(Self {})
    }
}

/// Holds what it created.
struct PileBehaviour(Vec<ItemId>);

impl Component<FlowMessage> for PileBehaviour {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        for _ in 0..=MAX_ITEMS_ALIVE + 4 {
            self.0.push(ctx.create_item());
        }
        Ok(())
    }

    fn handle(
        &mut self,
        _: Delivery<'_, FlowMessage>,
        _: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        Ok(())
    }

    fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
        self.0.iter().copied().for_each(visit);
    }
}

impl ComponentType<Flow> for Pile {
    const PORTS: Ports = Ports::None;
    const STATES: &'static [&'static str] = &[];
    const CREATION: Creation = Creation::InSystem;

    fn places(&self) -> u32 {
        1
    }

    fn build(
        &self,
        _: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        Ok(Box::new(PileBehaviour(Vec::new())))
    }
}

/// With no component whose type gives an example holding an item, the fullest of
/// all is named, with no example, and the text asks for Buffers or fewer
/// arrivals. Passed while the components start, the limit is overshot by all
/// they created before the first event.
#[test]
fn with_nothing_to_write_the_fullest_is_named_without_an_example() {
    let registry = registry().with::<Pile>().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(
            &document(
                "1h",
                "  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 1min}\n  \
                 - {id: sink, type: Sink}\n  - {id: pile, type: Pile}",
                "  - [source, cut, sink]",
            ),
            Format::Yaml,
        )
        .unwrap();
    let failure = registry
        .prepare(&model, RunOptions::new().seed(1).without_checks())
        .unwrap()
        .run(&mut NoTrace)
        .unwrap_err();
    let (path, component, held, example, by, time, items) = too_many(&failure).unwrap();
    assert_eq!(
        (
            path.as_str(),
            component.as_str(),
            example,
            by.as_str(),
            time.as_str()
        ),
        ("components[3]", "pile", None, "pile", "0s")
    );
    assert_eq!((held, items), (MAX_ITEMS_ALIVE + 5, MAX_ITEMS_ALIVE + 5));
    assert_eq!(failure.example(), None);
    assert!(
        failure.to_string().ends_with(
            "`pile` holds 1000005 of them, and `pile` created the last; give the line Buffers \
             with a capacity it can work off, or arrivals it can take"
        ),
        "{failure}"
    );
}
