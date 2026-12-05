//! The limit on items alive (ADR-0028, ADR-0022 question 20 b): a run that grows
//! without limit ends with a typed failure at the same event on every PC, not by
//! running out of memory, and a run within the limit is not touched.

mod support;

use std::fmt::Write as _;
use std::sync::atomic::AtomicBool;

use proptest::prelude::*;
use support::{document, load, registry};
use taktsim_components::{FlowMessage, MAX_ITEMS_ALIVE, RunFailure, RunOptions};
use taktsim_core::{NoTrace, RunOutcome};
use taktsim_model::Model;
use taktsim_trace::{ReadError, Record, TraceReader};

/// A failure's fields, to compare two runs: path, component, held, created by,
/// time, items. `None` for another failure.
type Fields = (String, String, u64, String, String, u64);

fn too_many(failure: &RunFailure) -> Option<Fields> {
    let RunFailure::TooManyItems {
        path,
        component,
        held,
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
        created_by.clone(),
        time.to_string(),
        *items,
    ))
}

fn fields(path: &str, component: &str, held: u64, by: &str, time: &str, items: u64) -> Fields {
    (
        path.to_owned(),
        component.to_owned(),
        held,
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
/// front of a Machine of an hour a part. Checks are off, as where runs grow fast:
/// they cost O(k) per event at a component holding k parts (ADR-0018), so a
/// checked run of this line slows down long before the limit (ADR-0028 §6).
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
            "components[1]",
            "queue",
            999_999,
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
         once; `queue` holds 999999 of them, and `source` created the last; give the line a \
         Buffer `capacity` it can work off, or arrivals it can take, e.g. `capacity: 100 parts`"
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
            "at most 1000000 items alive at once: Buffers with a capacity the line can work off, \
             or arrivals it can take"
        )
    );
    assert_eq!(failure.example().as_deref(), Some("capacity: 100 parts"));

    // The example, as the Buffer's capacity, runs to the horizon: the Source then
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
            "components[1]",
            "queue",
            15 * 65_535 - 2,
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
/// checks on or off, traced or not. Each of the first fifteen Sources holds its
/// whole batch, so the first of them is named.
#[test]
fn one_item_past_the_limit_ends_the_run_at_its_event() {
    let model = up_to_the_limit(16_976);
    let registry = registry();
    let expected = fields(
        "components[0]",
        "s00",
        65_535,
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
                let (_, _, _, by, time, items) = too_many(&failure).unwrap();
                prop_assert_eq!(by, format!("s{at:02}"));
                prop_assert_eq!(time, "1h");
                prop_assert_eq!(items, batches[..=at].iter().sum::<u64>());
            }
        }
    }
}
