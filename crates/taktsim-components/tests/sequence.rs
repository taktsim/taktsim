//! A Source's `sequence`: a planned order of variants, released exactly and
//! repeating (ADR-0034, acceptance B13), and what it changes downstream.

mod support;

use proptest::prelude::*;
use support::{document, load, registry, run, t, try_load};
use taktsim_components::{FlowMessage, MachineState};
use taktsim_model::{Format, Loader};

/// The variant of each part the Source `source` released, in trace order: each
/// part's first `Arrive`, read from the trace, not from the Source's counters.
#[allow(clippy::unwrap_used)] // Test helper.
fn releases(r: &support::Run, source: &str) -> Vec<String> {
    r.events()
        .into_iter()
        .filter(|e| e.from == source)
        .filter_map(|e| support::arrive_attrs(&e))
        .map(|attrs| r.variant_name(attrs.variant).unwrap())
        .collect()
}

/// One pass of `entries`, each `(name, count)`, written out part by part.
fn pass(entries: &[(&str, u64)]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|(name, count)| (0..*count).map(|_| (*name).to_owned()))
        .collect()
}

/// The first `n` parts of `one_pass` repeated.
fn repeated(one_pass: &[String], n: usize) -> Vec<String> {
    one_pass.iter().cycle().take(n).cloned().collect()
}

/// How many neighbouring parts differ: the changeovers of a machine that takes
/// them in this order, the first part costing none (ADR-0022 §7).
fn changes(order: &[String]) -> usize {
    order.windows(2).filter(|w| w[0] != w[1]).count()
}

/// The changeovers a machine starts, from its notes.
fn setups_started(r: &support::Run, machine: &str) -> usize {
    let notes = r.machine_notes(machine);
    let mut count = 0;
    let mut before = None;
    for (_, note) in notes {
        if note.state == MachineState::Setup && before != Some(MachineState::Setup) {
            count += 1;
        }
        before = Some(note.state);
    }
    count
}

const EVEN: &str = "[large, small, small, large, small, small, large, small, small, small]";

fn even() -> Vec<String> {
    pass(&[
        ("large", 1),
        ("small", 2),
        ("large", 1),
        ("small", 2),
        ("large", 1),
        ("small", 3),
    ])
}

#[test]
fn the_even_order_is_released_exactly_and_repeating() {
    let yaml = document(
        "1h",
        &format!(
            "  - {{id: source, type: Source, interarrival: 1min, sequence: {EVEN}}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, sink]",
    );
    let r = run(&yaml, 1);
    let released = releases(&r, "source");
    assert_eq!(released.len(), 60);
    assert_eq!(released, repeated(&even(), 60));
}

/// A line with constant times and a sequence draws nothing, so it runs without a
/// seed and its numbers are exact (ADR-0034 §4, ADR-0024 §5); with a varying
/// time it draws.
#[test]
fn a_sequence_draws_nothing() {
    let registry = registry();
    let line = |interarrival: &str| {
        document(
            "1h",
            &format!(
                "  - {{id: source, type: Source, interarrival: {interarrival}, sequence: {EVEN}}}\n  \
                 - {{id: m, type: Machine, cycle_time: 45s, setup: {{per_variant: 1min}}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, m, sink]",
        )
    };
    let exact = load(&line("1min"));
    assert!(!registry.draws_random(exact.document()));
    let drawing = load(&line("{dist: exponential, mean: 1min}"));
    assert!(registry.draws_random(drawing.document()));
    // The same shares drawn at random draw.
    let shares = load(&line("1min").replace(
        &format!("sequence: {EVEN}"),
        "variants: {large: 30%, small: 70%}",
    ));
    assert!(registry.draws_random(shares.document()));
    // And two seeds give the same events (the header names its seed).
    assert_eq!(
        run(&line("1min"), 1).events(),
        run(&line("1min"), 2).events()
    );
}

/// Every replication starts at the first entry (ADR-0034 §4).
#[test]
fn a_sequence_restarts_in_every_replication() {
    let yaml = document(
        "2h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 1min}, \
         sequence: [b, {variant: a, count: 3 parts}, c]}\n  \
         - {id: m, type: Machine, cycle_time: {dist: exponential, mean: 30s}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, m, sink]",
    );
    let one_pass = pass(&[("b", 1), ("a", 3), ("c", 1)]);
    let mut lengths = Vec::new();
    for seed in 1..=3 {
        let released = releases(&run(&yaml, seed), "source");
        assert_eq!(released[0], "b", "seed {seed}");
        assert_eq!(released, repeated(&one_pass, released.len()), "seed {seed}");
        lengths.push(released.len());
    }
    // Different seeds, different runs: the order is all they share.
    assert!(lengths.windows(2).any(|w| w[0] != w[1]), "{lengths:?}");
}

/// Worked by hand: an on-demand Source, so the machine never waits; 45 s a part,
/// 1 min a changeover, over 3590 s (ADR-0034 §6).
///
/// - First pass: 10 parts and 5 changes, 450 s + 300 s = 750 s.
/// - Each later pass: 10 parts and 6 changes (one at the wrap), 810 s; after three
///   of them, 3180 s, 40 parts, 23 changes.
/// - Then: change (24) to 3240, large to 3285 (41), change (25) to 3345, small to
///   3390 (42), small to 3435 (43), change (26) to 3495, large to 3540 (44), and
///   change 27 starts at 3540 and is still running at 3590.
///
/// So 44 parts delivered, 27 changeovers started, 26 done, and 26 × 60 + 50 =
/// 1610 s in setup.
#[test]
fn changeovers_behind_a_sequence_equal_the_hand_count() {
    let yaml = document(
        "3590s",
        &format!(
            "  - {{id: source, type: Source, sequence: {EVEN}}}\n  \
             - {{id: weld, type: Machine, cycle_time: 45s, setup: {{per_variant: 1min}}}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, weld, sink]",
    );
    let r = run(&yaml, 1);
    assert_eq!(r.report.items.delivered.get(), 44);
    assert_eq!(setups_started(&r, "weld"), 27);
    assert_eq!(
        r.times("weld", |m| matches!(m, FlowMessage::SetupDone))
            .len(),
        26
    );
    let setup = r.state_shares("weld")[usize::from(MachineState::Setup.code())];
    assert!((setup * 3590.0 - 1610.0).abs() < 1e-6, "{setup}");
}

/// The same shares in three orders, on a line with a FIFO buffer: each machine's
/// changeovers are the changes between neighbouring released parts, counted here
/// from the released order alone.
#[test]
fn the_order_not_the_shares_decides_the_changeovers() {
    let orders = [
        (EVEN, even()),
        (
            "[{variant: large, count: 3 parts}, {variant: small, count: 7 parts}]",
            pass(&[("large", 3), ("small", 7)]),
        ),
        ("[small]", pass(&[("small", 1)])),
    ];
    let mut counts = Vec::new();
    for (sequence, one_pass) in orders {
        let yaml = document(
            "8h",
            &format!(
                "  - {{id: source, type: Source, interarrival: 2min, sequence: {sequence}}}\n  \
                 - {{id: buf, type: Buffer, capacity: 1000 parts}}\n  \
                 - {{id: weld, type: Machine, cycle_time: 45s, setup: {{per_variant: 1min}}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, buf, weld, sink]",
        );
        let r = run(&yaml, 1);
        let entered = r.arrival_variants("weld");
        assert_eq!(entered, repeated(&one_pass, entered.len()), "{sequence}");
        assert_eq!(setups_started(&r, "weld"), changes(&entered), "{sequence}");
        counts.push(changes(&entered));
    }
    // 240 parts: 6 per 10 but one fewer in the first pass; 2 per 10 but one fewer;
    // none.
    assert_eq!(counts, [143, 47, 0]);
}

/// Normalizing forgets spelling and keeps the order (ADR-0034 §8).
#[test]
fn sequence_spelling_changes_no_hash() {
    let model = |sequence: &str| {
        load(&document(
            "1h",
            &format!(
                "  - {{id: source, type: Source, interarrival: 1min, sequence: {sequence}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, sink]",
        ))
    };
    let written = model("[a, a, b]");
    let run_form = model("[{variant: a, count: 2 parts}, b]");
    let split = model("[a, {variant: a, count: 1 parts}, {variant: b, count: 1 parts}]");
    for other in [&run_form, &split] {
        assert_eq!(written.hash(), other.hash());
        assert_eq!(written.system_hash(), other.system_hash());
        assert_eq!(written.canonical_json(), other.canonical_json());
    }
    assert!(
        written
            .canonical_json()
            .contains(r#""sequence":[{"count":"2 parts","variant":"a"},"b"]"#),
        "{}",
        written.canonical_json()
    );
}

#[test]
fn sequence_order_changes_the_hash() {
    let model = |sequence: &str| {
        load(&document(
            "1h",
            &format!(
                "  - {{id: source, type: Source, interarrival: 1min, sequence: {sequence}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, sink]",
        ))
    };
    let hashes = [
        model("[a, b]").hash(),
        model("[b, a]").hash(),
        model("[a, b, a, b]").hash(),
        model("[a, b, a]").hash(),
    ];
    for (i, one) in hashes.iter().enumerate() {
        for other in &hashes[i + 1..] {
            assert_ne!(one, other);
        }
    }
    // And a model without a sequence keeps its own.
    let shares = load(&document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min, variants: {a: 50%, b: 50%}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, sink]",
    ));
    assert!(!shares.canonical_json().contains("sequence"));
    assert!(hashes.iter().all(|h| *h != shares.hash()));
}

/// Two runs of 60,000 parts merge into one of 120,000, above `batch`'s limit, and
/// the normalized form still loads, to the same hash (ADR-0020 §7, ADR-0034 §1).
#[test]
fn a_merged_run_loads_again() {
    let model = load(&document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min, \
         sequence: [{variant: a, count: 60000 parts}, {variant: a, count: 60000 parts}, b]}\n  \
         - {id: sink, type: Sink}",
        "  - [source, sink]",
    ));
    assert!(
        model
            .canonical_json()
            .contains(r#""sequence":[{"count":"120000 parts","variant":"a"},"b"]"#)
    );
    let again = Loader::new(registry().catalog())
        .load_str(model.canonical_json(), Format::Json)
        .unwrap();
    assert_eq!(again.hash(), model.hash());
    assert_eq!(again.canonical_json(), model.canonical_json());
}

/// Leaving out the `variant` stream moves no other stream: arrivals and cycles
/// are the same whether the variants come in an order, from one share, or from
/// shares drawn at random (ADR-0034 §4, ADR-0013).
#[test]
fn a_source_with_a_sequence_takes_no_variant_stream() {
    let line = |variants: &str| {
        document(
            "2h",
            &format!(
                "  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 1min}}, {variants}}}\n  \
                 - {{id: m, type: Machine, cycle_time: {{dist: exponential, mean: 40s}}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            "  - [source, m, sink]",
        )
    };
    let times = |variants: &str| {
        let r = run(&line(variants), 7);
        (
            r.arrivals("m").iter().map(|e| e.time).collect::<Vec<_>>(),
            r.delivered()
                .iter()
                .map(|(time, _)| *time)
                .collect::<Vec<_>>(),
        )
    };
    let ordered = times("sequence: [a, b, b]");
    assert!(ordered.0.len() > 50);
    assert_eq!(ordered, times("variants: {a: 100%}"));
    assert_eq!(ordered, times("variants: {a: 34%, b: 66%}"));
}

/// The trace names the sequence's variants once each, sorted, as for shares.
#[test]
fn a_trace_names_the_variants_of_a_sequence_sorted() {
    let yaml = document(
        "10min",
        "  - {id: source, type: Source, interarrival: 1min, sequence: [c, a, c, b]}\n  \
         - {id: sink, type: Sink}",
        "  - [source, sink]",
    );
    let r = run(&yaml, 1);
    let named: Vec<String> = r
        .records
        .iter()
        .filter_map(|record| match record {
            taktsim_trace::Record::Note {
                message: FlowMessage::VariantName { name, .. },
                ..
            } => Some(name.clone()),
            taktsim_trace::Record::Event { .. }
            | taktsim_trace::Record::ItemCreated { .. }
            | taktsim_trace::Record::ItemDisposed { .. }
            | taktsim_trace::Record::Note { .. }
            | taktsim_trace::Record::Decision { .. } => None,
        })
        .collect();
    assert_eq!(named, ["a", "b", "c"]);
}

/// Conditions, times per variant and setup matrices see a sequence's names, and
/// one that names a variant no Source makes is still an error (ADR-0034 §6).
#[test]
fn conditions_see_the_names_of_a_sequence() {
    let routed = |when: &str, times: &str| {
        document(
            "1h",
            &format!(
                "  - {{id: source, type: Source, interarrival: 1min, sequence: [large, small, small]}}\n  \
                 - {{id: m1, type: Machine, cycle_time: 30s{times}}}\n  \
                 - {{id: m2, type: Machine, cycle_time: 30s, setup: {{matrix: [{{from: large, to: small, time: 10s}}]}}}}\n  \
                 - {{id: sink, type: Sink}}"
            ),
            &format!(
                "  - {{from: source, to: m1, when: \"variant == '{when}'\"}}\n  \
                 - {{from: source, to: m2}}\n  - {{from: [m1, m2], to: sink}}"
            ),
        )
    };
    let r = run(&routed("large", ", cycle_time_by_variant: {large: 40s}"), 1);
    let at_m1 = r.arrival_variants("m1");
    assert_eq!(at_m1.len(), 20);
    assert!(at_m1.iter().all(|v| v == "large"));
    assert!(r.arrival_variants("m2").iter().all(|v| v == "small"));
    assert!(try_load(&routed("huge", "")).is_err());
    assert!(try_load(&routed("large", ", cycle_time_by_variant: {huge: 40s}")).is_err());
}

/// More entries than a sequence may have: reported at the key, with what was
/// found, what is allowed and an example. The file would be too large for the
/// corpus.
#[test]
fn a_sequence_of_more_than_65535_entries_is_rejected() {
    let names = vec!["a"; 65_536].join(", ");
    let yaml = document(
        "1h",
        &format!(
            "  - {{id: source, type: Source, interarrival: 1min, sequence: [{names}]}}\n  \
             - {{id: sink, type: Sink}}"
        ),
        "  - [source, sink]",
    );
    let errors = try_load(&yaml).unwrap_err();
    let e = errors.iter().next().unwrap();
    assert_eq!(e.path().to_string(), "components[0].sequence");
    assert_eq!(e.kind().found().as_deref(), Some("65536 entries"));
    assert!(e.kind().allowed().unwrap().contains("at most 65535"));
    assert_eq!(e.kind().example().as_deref(), Some("[large, small, small]"));
    // And 65,535 load.
    let fits = vec!["a"; 65_535].join(", ");
    load(&yaml.replace(&names, &fits));
}

/// The parts of the Source on its way out, on the draw ahead of a routed
/// on-demand Source too, are the start of the order repeated.
fn source_line(mode: u8, routed: bool, priorities: bool, first: &str, sequence: &str) -> String {
    let interarrival = match mode {
        0 => ", interarrival: 20s",
        1 => ", interarrival: {dist: exponential, mean: 20s}",
        _ => "",
    };
    let priorities = if priorities {
        ", priority_mix: [{priority: 1, share: 30%}, {priority: 0, share: 70%}]"
    } else {
        ""
    };
    // Each route ends at a Sink, so the Source never stalls.
    let flow = if routed {
        format!(
            "  - {{from: source, to: m1, when: \"variant == '{first}'\"}}\n  \
             - {{from: source, to: m2}}\n  - {{from: [m1, m2], to: sink}}"
        )
    } else {
        "  - {from: source, to: m1}\n  - {from: m1, to: sink}\n  - {from: m2, to: sink}\n  \
         - {from: other, to: m2}"
            .to_owned()
    };
    let other = if routed {
        String::new()
    } else {
        "\n  - {id: other, type: Source, interarrival: 1h}".to_owned()
    };
    document(
        "2h",
        &format!(
            "  - {{id: source, type: Source{interarrival}, sequence: {sequence}{priorities}}}\n  \
             - {{id: m1, type: Machine, cycle_time: 5s}}\n  \
             - {{id: m2, type: Machine, cycle_time: 5s}}\n  - {{id: sink, type: Sink}}{other}"
        ),
        &flow,
    )
}

const NAMES: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

/// A sequence of 1 to 20 entries over up to 6 names, each one part or a run of up
/// to 5, written as a name, a run, or a run of one.
fn entries() -> impl Strategy<Value = Vec<(usize, u64, u8)>> {
    prop::collection::vec((0..NAMES.len(), 1_u64..=5, 0_u8..3), 1..=20)
}

fn written(entries: &[(usize, u64, u8)]) -> String {
    let items: Vec<String> = entries
        .iter()
        .map(|&(name, count, form)| match (count, form) {
            (1, 0) => NAMES[name].to_owned(),
            _ => format!("{{variant: {}, count: {count} parts}}", NAMES[name]),
        })
        .collect();
    format!("[{}]", items.join(", "))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        rng_seed: proptest::test_runner::RngSeed::Fixed(34),
        ..ProptestConfig::default()
    })]

    /// B13: a Source with a stated order releases exactly that order, again and
    /// again: timed with constant or exponential intervals, or on demand; routed
    /// on its variant or not; with priorities drawn or not.
    #[test]
    fn a_source_releases_its_sequence_exactly_and_repeating(
        entries in entries(),
        mode in 0_u8..3,
        routed in any::<bool>(),
        priorities in any::<bool>(),
    ) {
        let one_pass: Vec<String> = entries
            .iter()
            .flat_map(|&(name, count, _)| (0..count).map(move |_| NAMES[name].to_owned()))
            .collect();
        let first = one_pass[0].clone();
        let yaml = source_line(mode, routed, priorities, &first, &written(&entries));
        let r = run(&yaml, 13);
        let released = releases(&r, "source");
        prop_assert!(released.len() >= 2 * one_pass.len(), "{} of {}\n{yaml}", released.len(), one_pass.len());
        prop_assert_eq!(&released, &repeated(&one_pass, released.len()), "{}", yaml);
    }
}

/// The generator makes all three kinds of Source, routed and not, so the
/// property is not vacuous; and a routed line sends each part where its variant
/// says.
#[test]
fn the_generated_lines_route_and_drain() {
    for mode in 0..3 {
        for routed in [false, true] {
            let yaml = source_line(mode, routed, true, "a", "[a, {variant: b, count: 2 parts}]");
            let r = run(&yaml, 13);
            let released = releases(&r, "source");
            assert!(released.len() >= 300, "{mode} {routed}: {}", released.len());
            if routed {
                assert!(r.arrival_variants("m1").iter().all(|v| v == "a"));
                assert!(r.arrival_variants("m2").iter().all(|v| v == "b"));
            }
        }
    }
    // The timed Sources' first part comes after the first interval.
    let r = run(&source_line(0, false, false, "a", "[a]"), 1);
    assert_eq!(r.arrivals("m1")[0].time, t("20s"));
}
