//! The committed JSON Schema against the loader, for the standard catalog
//! (ADR-0020 §11): the schema accepts every documented example and rejects every
//! malformed model whose error a schema can state, rules between keys included.

#[path = "../../taktsim-model/tests/support/schema_checker.rs"]
mod schema_checker;
mod support;

use std::collections::BTreeSet;
use std::path::Path;

use schema_checker::{ANNOTATIONS, Checker, VALIDATION, keywords};
use support::{model_files, registry};
use taktsim_model::{Format, Json, Loader, model_schema, parse};

fn schema() -> Json {
    model_schema(registry().catalog())
}

#[allow(clippy::unwrap_used)] // Test helper.
fn tree(text: &str) -> Json {
    parse(text, Format::Yaml).unwrap().to_json()
}

#[test]
fn only_supported_keywords() {
    let mut used = BTreeSet::new();
    keywords(&schema(), &mut used);
    let unknown: Vec<_> = used
        .iter()
        .filter(|k| !VALIDATION.contains(&k.as_str()) && !ANNOTATIONS.contains(&k.as_str()))
        .collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}

#[test]
fn the_committed_schema_has_every_entry_closed_to_other_keys() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("schemas")
            .join("model")
            .join("1.0.json"),
    )
    .unwrap();
    assert!(
        text.contains("\"const\": \"Machine\""),
        "regenerate schemas/"
    );
    // The description names the catalog's types as the catalog lists them
    // (ADR-0022 §11: no list of the generator's own).
    let types: Vec<&str> = registry().catalog().types().collect();
    let committed = tree(&text);
    let description = committed["description"].as_str().unwrap();
    assert!(
        description.contains(&format!("catalog: {}.", types.join(", "))),
        "{description}"
    );
    let schema = schema();
    let entries = schema["$defs"]["Component"]["oneOf"].as_array().unwrap();
    // ADR-0037 §2 adds ShiftCalendar, ADR-0054 Assembly, ADR-0055 Split, ADR-0057 Line,
    // ADR-0068 Operator, ADR-0069 Equipment.
    assert_eq!(entries.len(), 11);
    for entry in entries {
        assert_eq!(entry["additionalProperties"], false);
    }
    let machine = entries
        .iter()
        .find(|e| e["properties"]["type"]["const"] == "Machine")
        .unwrap();
    assert_eq!(
        machine["required"],
        Json::Array(vec!["id".into(), "type".into()])
    );
    // Its times: one for every unit, one per variant, or both.
    let rules = machine["allOf"].as_array().unwrap();
    let times = rules
        .iter()
        .find_map(|rule| rule["anyOf"].as_array())
        .unwrap();
    let keys: Vec<_> = times.iter().map(|t| t["required"][0].as_str()).collect();
    assert_eq!(keys, [Some("cycle_time"), Some("cycle_time_by_variant")]);
    // The meaning of `mtbf` is in the schema, because a reliability engineer may
    // read it the other way.
    let mtbf = machine["properties"]["mtbf"]["description"]
        .as_str()
        .unwrap();
    assert!(mtbf.contains("end of a repair"), "{mtbf}");
    assert!(mtbf.contains("name a distribution"), "{mtbf}");
    // What a failure does is there too (ADR-0022 §6, §7): an agent learning
    // taktsim from `taktsim schema Machine` can predict a run without trying it.
    // Pinned in behaviour by failures.rs and setup.rs.
    assert!(mtbf.contains("a failure can strike while"), "{mtbf}");
    assert!(mtbf.contains("never counts the time it is down"), "{mtbf}");
    let mttr = machine["properties"]["mttr"]["description"]
        .as_str()
        .unwrap();
    assert!(
        mttr.contains("starts nothing, takes nothing in and passes nothing on"),
        "{mttr}"
    );
    assert!(mttr.contains("resumes with the time it had left"), "{mttr}");
    let setup = machine["properties"]["setup"]["description"]
        .as_str()
        .unwrap();
    assert!(setup.contains("A failure pauses a changeover"), "{setup}");
    assert!(
        setup.contains("resumes with the time it had left"),
        "{setup}"
    );
}

const VALID: &[&str] = &[
    "  - {id: source, type: Source}\n  - {id: m, type: Machine, cycle_time: 42s}\n  - {id: sink, type: Sink}",
    "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 40s}, batch: 2 parts, variants: {basic: 80%, premium: 20%}, priority: 1}\n  - {id: m, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}, mtbf: 6h, mttr: {dist: exponential, mean: 12min}, setup: {per_variant: 4min, matrix: [{from: basic, to: premium, time: 6min}, {from: premium, to: basic, time: 0s}]}, capacity: 2 parts}\n  - {id: sink, type: Sink}",
    "  - {id: source, type: Source}\n  - {id: m, type: Machine, cycle_time: 42s, setup: {per_variant: 4min}}\n  - {id: sink, type: Sink}",
    "  - {id: source, type: Source, interarrival: 1min, sequence: [large, small, small, large, {variant: small, count: 2 parts}, large, {variant: small, count: 3 parts}], priority_mix: [{priority: 1, share: 20%}, {priority: 0, share: 80%}]}\n  - {id: m, type: Machine, cycle_time: 45s, setup: {per_variant: 4min, matrix: [{from: large, to: small, time: 2min}]}}\n  - {id: sink, type: Sink}",
    "  - {id: source, type: Source, sequence: [{variant: large, count: 30 parts}, {variant: small, count: 70 parts}]}\n  - {id: m, type: Machine, cycle_time: 45s}\n  - {id: sink, type: Sink}",
];

#[test]
fn documented_shapes_load_and_the_schema_accepts_them() {
    let schema = schema();
    let checker = Checker { root: &schema };
    for components in VALID {
        let yaml = support::document("1h", components, "  - [source, m, sink]");
        support::load(&yaml);
        assert!(checker.valid(&schema, &tree(&yaml)), "{yaml}");
    }
    let buffer = support::document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: buf, type: Buffer, capacity: 20 parts, discipline: lifo}\n  - {id: sink, type: Sink}",
        "  - [source, buf, sink]",
    );
    assert!(checker.valid(&schema, &tree(&buffer)));
    // Materials, products and an Assembly (spec §4, ADR-0054): spec §4's example, less
    // the material in litres.
    let assembly = support::with_lists(
        &support::document(
            "1h",
            "  - {id: frames, type: Source, material: frame}\n  \
             - {id: bolts, type: Source, material: bolt, interarrival: 30s}\n  \
             - {id: asm, type: Assembly, produces: frame-assembly, cycle_time: 3min}\n  \
             - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: asm}\n  \
             - {id: sink, type: Sink}",
            "  - [frames, asm, qc, sink]\n  - [bolts, asm]",
        ),
        "materials:\n  \
         - {id: frame, unit: parts}\n  \
         - {id: bolt, unit: parts}\n\
         products:\n  \
         - id: frame-assembly\n    bom:\n      \
         - {material: frame, qty: 1 parts}\n      \
         - {material: bolt, qty: 6 parts}",
    );
    support::load(&assembly);
    assert!(checker.valid(&schema, &tree(&assembly)), "{assembly}");
    // A Split with every form of what it gives, and none (ADR-0055).
    for gives in [
        "",
        "gives: [{material: brick, qty: 480 parts}], ",
        "gives: [{material: brick, qty: 480 parts, qty_by_variant: {red: 0 parts}}, {material: dust, qty: 1 parts}], ",
        "gives: [{material: brick, qty_mix: [{qty: 480 parts, share: 90%}, {qty: 479 parts, share: 10%}]}], ",
    ] {
        let split = support::with_lists(
            &support::document(
                "1h",
                &format!(
                    "  - {{id: loads, type: Source, material: load, variants: {{red: 50%, blue: 50%}}}}\n  \
                     - {{id: unload, type: Split, takes: load, {gives}cycle_time: 8min}}\n  \
                     - {{id: sink, type: Sink}}"
                ),
                "  - [loads, unload, sink]",
            ),
            "materials: [{id: brick, unit: parts}, {id: dust, unit: parts}]\n\
             products: [{id: load, bom: [{material: brick, qty: 480 parts}]}]",
        );
        support::load(&split);
        assert!(checker.valid(&schema, &tree(&split)), "{split}");
    }
}

/// The corpus files whose rule a schema cannot state, each with the reason.
/// Every other file must be rejected by the schema (ADR-0020 §11).
const BEYOND_A_SCHEMA: &[(&str, &str)] = &[
    // What may connect to what: the whole document.
    ("flow-edge-into-source.yaml", "the flow"),
    ("flow-edge-out-of-sink.yaml", "the flow"),
    ("flow-loop.yaml", "the flow"),
    ("flow-machine-not-entered.yaml", "the flow"),
    ("flow-machine-not-left.yaml", "the flow"),
    ("flow-on-demand-branch-without-station.yaml", "the flow"),
    ("flow-on-demand-buffers-too-large.yaml", "the flow"),
    ("flow-on-demand-through-buffer.yaml", "the flow"),
    ("flow-on-demand-to-sink.yaml", "the flow"),
    ("flow-second-edge-chains.yaml", "the flow"),
    ("flow-second-edge-mappings.yaml", "the flow"),
    ("flow-sink-not-entered.yaml", "the flow"),
    ("flow-source-not-left.yaml", "the flow"),
    // A variant a matrix names must be declared by a Source: the whole document.
    ("machine-matrix-default-only.yaml", "the Sources' variants"),
    (
        "machine-matrix-unknown-variant.yaml",
        "the Sources' variants",
    ),
    // An expression's type: the catalog's observables.
    ("observe-wrong-type.yaml", "the expression's type"),
    // Two values compared: entries of a list, or two keys of one entry.
    ("machine-matrix-twice.yaml", "two entries compared"),
    ("machine-matrix-same-variant.yaml", "two values compared"),
    // The value of a quantity written in a string, or a sum of shares.
    ("buffer-capacity-zero.yaml", "the quantity's value"),
    ("machine-capacity-too-large.yaml", "the quantity's value"),
    ("machine-capacity-zero.yaml", "the quantity's value"),
    ("machine-cycle-time-zero.yaml", "the quantity's value"),
    ("machine-mtbf-zero.yaml", "the quantity's value"),
    ("machine-mttr-zero.yaml", "the quantity's value"),
    (
        "machine-setup-per-variant-zero.yaml",
        "the quantity's value",
    ),
    ("source-batch-too-large.yaml", "the quantity's value"),
    ("source-batch-zero.yaml", "the quantity's value"),
    ("source-interarrival-zero.yaml", "the quantity's value"),
    ("source-variants-not-100.yaml", "a sum of shares"),
    ("source-variants-zero-share.yaml", "the quantity's value"),
    ("source-sequence-count-zero.yaml", "the quantity's value"),
    (
        "source-sequence-count-too-large.yaml",
        "the quantity's value",
    ),
    ("source-sequence-pass-too-long.yaml", "a sum of counts"),
    // An Inspection (ADR-0035 §9): its loop and its `rework_to` are the flow's; the
    // rest, the value of a share or a sum of them, and a rate of 100 % that needs
    // `max_reworks` beside it.
    ("inspection-loop-edge-stays.yaml", "the flow"),
    ("inspection-rework-to-buffer.yaml", "the flow"),
    ("inspection-rework-to-downstream.yaml", "the flow"),
    ("inspection-rework-to-itself.yaml", "the flow"),
    ("inspection-rework-to-sink.yaml", "the flow"),
    ("inspection-rework-to-source.yaml", "the flow"),
    ("inspection-rework-to-unknown.yaml", "the flow"),
    ("inspection-rates-above-100.yaml", "a sum of shares"),
    // Its keys per variant (ADR-0053 §4).
    ("inspection-variant-rates-above-100.yaml", "a sum of shares"),
    (
        "inspection-variant-rework-endless.yaml",
        "two values compared",
    ),
    (
        "inspection-variant-time-unknown.yaml",
        "the Sources' variants",
    ),
    (
        "inspection-variant-rate-unknown.yaml",
        "the Sources' variants",
    ),
    ("inspection-variant-time-zero.yaml", "the quantity's value"),
    (
        "inspection-variant-rate-above-100.yaml",
        "the quantity's value",
    ),
    (
        "inspection-variant-ideal-above-mean.yaml",
        "two values compared",
    ),
    ("inspection-retest-above-100.yaml", "a sum of shares"),
    (
        "inspection-scrap-rate-above-100.yaml",
        "the quantity's value",
    ),
    ("inspection-time-zero.yaml", "the quantity's value"),
    ("inspection-rework-endless.yaml", "two values compared"),
    (
        "inspection-retest-rework-endless.yaml",
        "two values compared",
    ),
    // A schema could state these, and the generator does not yet: one key or the
    // other (as `priority_mix` with `priority` in the routed corpus).
    ("source-sequence-with-batch.yaml", "not stated yet"),
    ("source-sequence-with-variants.yaml", "not stated yet"),
    // Orders (ADR-0056): `variants` in the two forms with and without `releases`, and the
    // list read against the Sources, the experiment and what is made.
    ("source-variants-not-a-mapping.yaml", "not stated yet"),
    (
        "source-releases-variants-repeated.yaml",
        "entries of a list compared",
    ),
    ("source-releases-with-due-in.yaml", "not stated yet"),
    ("source-releases-with-interarrival.yaml", "not stated yet"),
    ("source-releases-with-shares.yaml", "not stated yet"),
    ("source-releases-without-orders.yaml", "another section"),
    ("orders-default-not-listed.yaml", "another section"),
    ("orders-observed-without-orders.yaml", "another section"),
    ("orders-precision.yaml", "another section"),
    ("orders-product-not-made.yaml", "the materials"),
    ("orders-second-source.yaml", "entries of a list compared"),
    ("orders-steady-state.yaml", "another section"),
    ("orders-too-many-units.yaml", "a product of quantities"),
    ("orders-variant-not-listed.yaml", "another section"),
    ("orders-without-a-source.yaml", "another section"),
    ("orders-without-start.yaml", "another section"),
    // Exceptions on single dates (ADR-0074): read against the calendars and the groups.
    ("exceptions-begins-after-its-end.yaml", "another section"),
    ("exceptions-break-outside.yaml", "two values compared"),
    (
        "exceptions-calendar-of-another-type.yaml",
        "another section",
    ),
    ("exceptions-calendar-unknown.yaml", "another section"),
    ("exceptions-date-not-a-date.yaml", "the calendar's days"),
    ("exceptions-ends-as-it-begins.yaml", "another section"),
    ("exceptions-extra-though-usual.yaml", "another section"),
    ("exceptions-group-of-another-type.yaml", "another section"),
    (
        "exceptions-missing-in-an-unknown-shift.yaml",
        "another section",
    ),
    (
        "exceptions-missing-more-than-there-are.yaml",
        "another section",
    ),
    ("exceptions-missing-on-a-day-off.yaml", "another section"),
    ("exceptions-no-shift-on-that-date.yaml", "another section"),
    ("exceptions-overlap.yaml", "another section"),
    ("exceptions-shift-unknown.yaml", "another section"),
    (
        "exceptions-shift-without-a-calendar.yaml",
        "another section",
    ),
    ("exceptions-twice.yaml", "entries of a list compared"),
    ("exceptions-without-start.yaml", "another section"),
    // A shift calendar (ADR-0037 §11): times compared within an entry and across the
    // week, a real date, the experiment read with the calendar, local time across the
    // offset changes, and `shifts` read against the components and their types.
    ("calendar-break-at-start.yaml", "two values compared"),
    ("calendar-break-outside.yaml", "two values compared"),
    ("calendar-break-overlap.yaml", "entries of a list compared"),
    (
        "calendar-entries-overlap.yaml",
        "entries of a list compared",
    ),
    ("calendar-from-equals-to.yaml", "two values compared"),
    ("calendar-holiday-not-a-date.yaml", "the calendar's days"),
    (
        "calendar-night-overlaps-the-next-day.yaml",
        "entries of a list compared",
    ),
    ("calendar-too-many-shifts.yaml", "the calendar's expansion"),
    ("calendar-warm-up-mser5.yaml", "the catalog's calendars"),
    ("calendar-without-start.yaml", "the catalog's calendars"),
    // Planned stops (ADR-0041 §11): a window and a start against the shift, names
    // across the list, and values a schema type does not bound.
    (
        "calendar-planned-stop-after-above-window.yaml",
        "two values compared",
    ),
    (
        "calendar-planned-stop-after-at-shift-end.yaml",
        "three values compared",
    ),
    (
        "calendar-planned-stop-chance-above-100.yaml",
        "a share's bounds",
    ),
    ("calendar-planned-stop-chance-zero.yaml", "a share's bounds"),
    (
        "calendar-planned-stop-duration-zero.yaml",
        "one value of a distribution",
    ),
    (
        "calendar-planned-stop-name-repeated.yaml",
        "entries of a list compared",
    ),
    (
        "calendar-planned-stop-window-from-equals-to.yaml",
        "two values compared",
    ),
    (
        "calendar-planned-stop-window-outside.yaml",
        "two values compared",
    ),
    ("offset-change-before-start.yaml", "two values compared"),
    (
        "offset-change-out-of-order.yaml",
        "entries of a list compared",
    ),
    ("offset-change-same-offset.yaml", "two values compared"),
    (
        "offset-change-stretches-overlap.yaml",
        "entries of a list compared",
    ),
    ("offset-change-unknown-offset.yaml", "the offset's value"),
    (
        "shifts-applies-to-a-sink.yaml",
        "the referenced component's type",
    ),
    (
        "shifts-applies-to-repeated.yaml",
        "entries of two lists compared",
    ),
    ("shifts-applies-to-unknown.yaml", "the model's ids"),
    (
        "shifts-calendar-not-a-calendar.yaml",
        "the referenced component's type",
    ),
    ("shifts-calendar-unknown.yaml", "the model's ids"),
    (
        "shifts-failures-without-mtbf.yaml",
        "the referenced components' keys",
    ),
    (
        "shifts-repairs-missing.yaml",
        "the referenced components' keys",
    ),
    (
        "shifts-work-missing.yaml",
        "the referenced component's type",
    ),
    (
        "shifts-work-on-a-source.yaml",
        "the referenced component's type",
    ),
    // An ideal time (ADR-0039 §9): above zero, at most the mean it may apply to, and
    // for a variant some Source declares.
    ("machine-ideal-zero.yaml", "the quantity's value"),
    ("machine-ideal-by-variant-zero.yaml", "the quantity's value"),
    ("inspection-ideal-zero.yaml", "the quantity's value"),
    ("machine-ideal-above-mean.yaml", "two values compared"),
    (
        "machine-ideal-above-a-variant-mean.yaml",
        "two values compared",
    ),
    (
        "machine-ideal-by-variant-above-mean.yaml",
        "two values compared",
    ),
    ("inspection-ideal-above-mean.yaml", "two values compared"),
    (
        "machine-ideal-by-variant-unknown.yaml",
        "the Sources' variants",
    ),
    // The stations of a Line are a chain of the flow (ADR-0057 §2).
    ("line-entered-in-the-middle.yaml", "the flow"),
    ("line-in-the-flow.yaml", "the flow"),
    ("line-main-part-of-another-supplier.yaml", "the flow"),
    ("line-main-part-of-two.yaml", "the products"),
    ("line-none-possible.yaml", "the components"),
    ("line-out-of-order.yaml", "the flow"),
    ("line-return-to-the-middle.yaml", "the flow"),
    ("line-setup-beside-a-setup.yaml", "the components"),
    ("line-setup-from-a-buffer.yaml", "the components"),
    ("line-setup-of-an-unknown-variant.yaml", "the components"),
    ("line-setup-over-a-source.yaml", "the components"),
    ("line-setups-without-setup.yaml", "the components"),
    ("line-station-of-two-places.yaml", "the components"),
    ("line-station-twice.yaml", "two entries compared"),
    ("line-stations-in-two-lines.yaml", "two entries compared"),
    ("line-stop-share-without-takt.yaml", "the components"),
    ("line-takt-zero.yaml", "the quantity's value"),
    ("line-that-branches.yaml", "the flow"),
    ("line-that-sends-back.yaml", "the flow"),
    ("line-that-skips-a-station.yaml", "the flow"),
    ("line-unknown-station.yaml", "the components"),
    ("line-with-a-buffer.yaml", "the components"),
    // Materials, parts lists and who supplies an Assembly (ADR-0054).
    ("assembly-choose-rule.yaml", "the flow"),
    ("assembly-dispatch-rule.yaml", "the components"),
    ("assembly-edge-that-brings-nothing.yaml", "the flow"),
    ("assembly-line-without-supplier.yaml", "the flow"),
    ("assembly-pair-not-the-only-way.yaml", "the flow"),
    ("assembly-pair-with-a-condition.yaml", "the flow"),
    ("assembly-pair-with-a-split.yaml", "the flow"),
    ("assembly-part-on-a-way-back.yaml", "the flow"),
    ("assembly-part-sent-back.yaml", "the flow"),
    ("assembly-produces-a-material.yaml", "the products"),
    ("assembly-produces-unknown.yaml", "the products"),
    ("assembly-product-on-an-edge-back.yaml", "the flow"),
    ("assembly-shared-by-rework.yaml", "the flow"),
    ("assembly-shared-station.yaml", "the flow"),
    ("assembly-supplier-of-another-material.yaml", "the flow"),
    ("assembly-two-materials-over-one-edge.yaml", "the flow"),
    ("assembly-without-products.yaml", "the products"),
    ("condition-material-unknown.yaml", "the materials"),
    ("condition-material-without-materials.yaml", "the materials"),
    ("materials-id-of-a-product.yaml", "two entries compared"),
    ("materials-id-twice.yaml", "two entries compared"),
    ("products-bom-circle.yaml", "the products"),
    ("products-bom-contains-itself.yaml", "the products"),
    (
        "products-bom-main-part-zero-for-a-variant.yaml",
        "the quantity's value",
    ),
    ("products-bom-main-part-zero.yaml", "the quantity's value"),
    ("products-bom-material-twice.yaml", "two entries compared"),
    ("products-bom-material-unknown.yaml", "the materials"),
    ("products-bom-qty-too-large.yaml", "the quantity's value"),
    ("products-bom-qty-zero.yaml", "the quantity's value"),
    ("products-bom-sum-too-large.yaml", "a sum of quantities"),
    ("products-bom-variant-unknown.yaml", "the Sources' variants"),
    ("source-material-missing.yaml", "the materials"),
    ("source-material-unknown.yaml", "the materials"),
    ("source-material-without-materials.yaml", "the materials"),
    // What a Split takes and gives (ADR-0055).
    ("split-edge-of-another-material.yaml", "the flow"),
    ("split-edge-that-brings-nothing.yaml", "the flow"),
    (
        "split-gives-nothing-for-declared-variants.yaml",
        "the variants",
    ),
    ("split-gives-count-too-large.yaml", "the quantity's value"),
    ("split-gives-material-twice.yaml", "two entries compared"),
    ("split-gives-material-unknown.yaml", "the materials"),
    ("split-gives-missing.yaml", "the products"),
    ("split-gives-none.yaml", "the quantity's value"),
    ("split-gives-sum-too-large.yaml", "a sum of quantities"),
    ("split-gives-variant-unknown.yaml", "the Sources' variants"),
    ("split-gives-what-it-takes.yaml", "two entries compared"),
    (
        "split-gives-without-a-count.yaml",
        "two keys, one of them needed",
    ),
    ("split-loop-every-piece-back.yaml", "the flow"),
    ("split-loop-every-piece-of-a-variant-back.yaml", "the flow"),
    ("split-loop-max-reworks.yaml", "the flow"),
    ("split-loop-retest.yaml", "the flow"),
    ("split-mix-count-twice.yaml", "two entries compared"),
    ("split-mix-share-zero.yaml", "the quantity's value"),
    ("split-mix-shares-sum.yaml", "a sum of quantities"),
    ("split-mix-with-qty.yaml", "two keys, one of them needed"),
    ("split-piece-sent-back.yaml", "the flow"),
    ("split-pieces-meet-again.yaml", "the flow"),
    ("split-takes-unknown.yaml", "the materials"),
    ("split-two-materials-over-one-edge.yaml", "the flow"),
    ("split-without-materials.yaml", "the materials"),
    // Equipment (ADR-0069): an id is read against the components, where units go against the
    // flow, and two keys of a station against each other.
    ("equipment-attaches-unknown.yaml", "the components"),
    (
        "equipment-attaches-with-capacity.yaml",
        "two values compared",
    ),
    ("equipment-in-two-keys.yaml", "two values compared"),
    ("equipment-never-released.yaml", "the flow"),
    ("equipment-on-the-flow.yaml", "the flow"),
    ("equipment-released-but-never-attached.yaml", "the flow"),
    ("equipment-releases-unknown.yaml", "the components"),
    ("equipment-uses-a-machine.yaml", "the components"),
    ("equipment-uses-unknown.yaml", "the components"),
    ("equipment-uses-with-capacity.yaml", "two values compared"),
    // People (ADR-0068): which component an id names, and how many a group has.
    ("people-by-a-machine.yaml", "the components"),
    ("people-by-unknown.yaml", "the components"),
    ("people-not-enough.yaml", "the components"),
    ("people-missing-above-90.yaml", "the quantity's value"),
    ("people-missing-shifts-too-few.yaml", "two values compared"),
    ("people-missing-without-a-calendar.yaml", "another section"),
    ("people-shift-without-work.yaml", "the components"),
    // Work by hand (ADR-0068 §8).
    ("hands-cycle-by-the-source.yaml", "the components"),
    ("hands-inspection-many-units.yaml", "the quantity's value"),
    ("hands-load-zero.yaml", "the quantity's value"),
    ("hands-many-units.yaml", "the quantity's value"),
    // Several kinds of stop on one station (ADR-0067).
    ("stops-duration-zero.yaml", "the quantity's value"),
    ("stops-every-zero.yaml", "the quantity's value"),
    ("stops-name-twice.yaml", "two entries compared"),
    ("stops-observed-without.yaml", "the components"),
    // Units that are there at the start (ADR-0076).
    ("fill-at-a-sink.yaml", "the components"),
    ("fill-at-unknown.yaml", "the components"),
    ("fill-left-in-a-buffer.yaml", "the components"),
    ("fill-left-longer-than-the-cycle.yaml", "the components"),
    ("fill-material-without-materials.yaml", "the components"),
    ("fill-quantity-too-many.yaml", "the components"),
    ("fill-quantity-zero.yaml", "the quantity's value"),
    ("fill-variant-missing.yaml", "the components"),
    ("fill-variant-unknown.yaml", "the components"),
    // Stops at stated times (ADR-0077).
    ("recorded-at-a-buffer.yaml", "the components"),
    ("recorded-at-unknown.yaml", "the components"),
    ("recorded-lasts-too-long.yaml", "the quantity's value"),
    ("recorded-lasts-zero.yaml", "the quantity's value"),
    ("recorded-of-no-kind-twice.yaml", "two entries compared"),
    ("recorded-stop-unknown.yaml", "the components"),
    ("recorded-stop-without-stops.yaml", "the components"),
    ("recorded-twice.yaml", "two entries compared"),
    ("recorded-without-start.yaml", "two keys compared"),
];

#[test]
fn the_schema_rejects_every_malformed_model_it_can() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let schema = schema();
    let checker = Checker { root: &schema };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("malformed");
    let (mut files, mut rejected) = (0, 0);
    for path in model_files(&dir) {
        let text = std::fs::read_to_string(&path).unwrap();
        let errors = loader.load_file(&path).unwrap_err();
        files += 1;
        let name = path.file_name().unwrap().to_str().unwrap();
        if !BEYOND_A_SCHEMA.iter().any(|(beyond, _)| *beyond == name) {
            assert!(
                !checker.valid(&schema, &tree(&text)),
                "{}: the schema accepts it: {errors}",
                path.display()
            );
            rejected += 1;
        }
    }
    // Every listed file exists, so the list cannot hide a rule.
    for (name, _) in BEYOND_A_SCHEMA {
        assert!(dir.join(name).is_file(), "{name}");
    }
    // The corpus files whose rule a schema can state, all rejected; among them
    // rules between keys (`mtbf` with `mttr`, `batch` with `interarrival`, an
    // Inspection's `retest` and `max_reworks` with `rework_rate` and its rates per variant with the general one, `offset_changes` with
    // `start`), the length of a variant name, a shift's name as an id and a non-empty
    // `applies_to`, and a planned stop's keys, name, words and bounded start.
    assert_eq!((files, rejected), (434, 182));
}

#[test]
fn the_schema_states_the_rules_a_pattern_or_keyword_can() {
    let schema = schema();
    let checker = Checker { root: &schema };
    let machine = |params: &str| {
        support::document(
            "1h",
            &format!(
                "  - {{id: source, type: Source}}\n  - {{id: m, type: Machine, cycle_time: 1min, {params}}}\n  - {{id: sink, type: Sink}}"
            ),
            "  - [source, m, sink]",
        )
    };
    // `setup` takes at least one of its keys, a known discipline, a closed shape.
    assert!(!checker.valid(&schema, &tree(&machine("setup: {}"))));
    assert!(!checker.valid(&schema, &tree(&machine("setup: {matrix: []}"))));
    assert!(checker.valid(&schema, &tree(&machine("setup: {per_variant: 4min}"))));
    assert!(!checker.valid(&schema, &tree(&machine("priority: 1"))));
    // `mtbf` and `mttr` come together.
    assert!(!checker.valid(&schema, &tree(&machine("mtbf: 6h"))));
    assert!(!checker.valid(&schema, &tree(&machine("mttr: 12min"))));
    assert!(checker.valid(&schema, &tree(&machine("mtbf: 6h, mttr: 12min"))));
    let source = |params: &str| {
        support::document(
            "1h",
            &format!("  - {{id: source, type: Source, {params}}}\n  - {{id: sink, type: Sink}}"),
            "  - [source, sink]",
        )
    };
    assert!(!checker.valid(&schema, &tree(&source("priority: 256"))));
    assert!(!checker.valid(&schema, &tree(&source("variants: {}"))));
    assert!(!checker.valid(&schema, &tree(&source("variants: {\"a b\": 100%}"))));
    assert!(checker.valid(&schema, &tree(&source("priority: 255"))));
    // `batch` needs `interarrival`; a variant name has at most 255 bytes.
    assert!(!checker.valid(&schema, &tree(&source("batch: 2 parts"))));
    assert!(checker.valid(&schema, &tree(&source("interarrival: 40s, batch: 2 parts"))));
    let long = "v".repeat(256);
    assert!(!checker.valid(
        &schema,
        &tree(&source(&format!("variants: {{{long}: 100%}}")))
    ));
    let longest = "v".repeat(255);
    assert!(checker.valid(
        &schema,
        &tree(&source(&format!("variants: {{{longest}: 100%}}")))
    ));
    assert!(checker.valid(&schema, &tree(&source("variants: {a: 100%}"))));
    // A sequence: a non-empty list of names and closed runs counted in parts.
    assert!(checker.valid(&schema, &tree(&source("sequence: [a]"))));
    assert!(checker.valid(
        &schema,
        &tree(&source("sequence: [a, {variant: b, count: 70000 parts}]"))
    ));
    assert!(!checker.valid(&schema, &tree(&source("sequence: []"))));
    assert!(!checker.valid(&schema, &tree(&source("sequence: {a: 3}"))));
    assert!(!checker.valid(&schema, &tree(&source("sequence: [\"a b\"]"))));
    assert!(!checker.valid(&schema, &tree(&source("sequence: [{variant: a}]"))));
    assert!(!checker.valid(
        &schema,
        &tree(&source("sequence: [{variant: a, count: 2min}]"))
    ));
}

const ROUTED: &str = "  - {id: source, type: Source, interarrival: 1min, variants: {red: 50%, blue: 50%}, \
     due_in: {dist: uniform, min: 2h, max: 8h}, priority_mix: [{priority: 1, share: 20%}, {priority: 0, share: 80%}]}\n  \
     - {id: a, type: Machine, cycle_time: 1min, cycle_time_by_variant: {red: 2min}}\n  \
     - {id: b, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}";

#[test]
fn the_routing_words_load_and_the_schema_accepts_them() {
    let schema = schema();
    let checker = Checker { root: &schema };
    for (flow, control) in [
        (
            "  - {from: source, to: [a, b], choose: shortest_queue}\n  - {from: [a, b], to: sink}",
            "",
        ),
        (
            "  - {from: source, to: [a, b], choose: first_free}\n  - {from: [a, b], to: sink}",
            "",
        ),
        (
            "  - {from: source, split: {a: 50%, b: 50%}}\n  - {from: [a, b], to: sink}",
            "",
        ),
        (
            "  - {from: source, to: a, when: \"variant == 'red'\"}\n  - {from: source, to: b}\n  - {from: [a, b], to: sink}",
            "",
        ),
        (
            "  - {from: source, split: {a: 50%, b: 50%}, when: \"priority > 0\"}\n  - {from: source, to: a}\n  - {from: [a, b], to: sink}",
            "",
        ),
        (
            "  - {from: source, to: [a, b]}\n  - {from: [a, b], to: sink}",
            "control:\n  dispatch: {a: earliest_due_date, b: minimum_setup}\n",
        ),
    ] {
        let yaml = format!("{}{control}", support::document("1h", ROUTED, flow));
        support::load(&yaml);
        assert!(checker.valid(&schema, &tree(&yaml)), "{yaml}");
    }
    let rejected = |flow: &str, control: &str| {
        let yaml = format!("{}{control}", support::document("1h", ROUTED, flow));
        assert!(!checker.valid(&schema, &tree(&yaml)), "{yaml}");
    };
    let rest = "\n  - {from: [a, b], to: sink}";
    // An unknown rule, both shapes at once, and `choose` on a split.
    rejected(
        &format!("  - {{from: source, to: [a, b], choose: shortest}}{rest}"),
        "",
    );
    rejected(
        &format!("  - {{from: source, to: a, split: {{a: 50%, b: 50%}}}}{rest}"),
        "",
    );
    rejected(
        &format!("  - {{from: source, split: {{a: 50%, b: 50%}}, choose: preferred}}{rest}"),
        "",
    );
    // A split of one target, and a condition that is no text.
    rejected(
        &format!("  - {{from: source, split: {{a: 100%}}}}{rest}"),
        "",
    );
    rejected(&format!("  - {{from: source, to: a, when: 1}}{rest}"), "");
    // `release` waits for v0.2, and a rule is one of the five.
    let flow = format!("  - {{from: source, to: [a, b]}}{rest}");
    rejected(&flow, "control:\n  release: {policy: conwip}\n");
    rejected(&flow, "control:\n  dispatch: {a: oldest}\n");
    // The included file has no `control`.
    let included = &schema["$defs"]["IncludedFile"]["properties"];
    assert_eq!(included["control"], Json::Null);
    assert_eq!(schema["properties"]["control"]["$ref"], "#/$defs/Control");
}

/// The routing corpus files whose rule a schema cannot state, each with the reason.
/// Every other file must be rejected by the schema (ADR-0020 §11).
const ROUTED_BEYOND_A_SCHEMA: &[(&str, &str)] = &[
    // What may connect to what, and how edges leaving one component combine: the
    // whole document.
    ("edge-after-unconditional.yaml", "the flow"),
    ("edge-repeated.yaml", "the flow"),
    ("loop-first-free-back.yaml", "the flow"),
    ("loop-no-exit.yaml", "the flow"),
    ("loop-no-gate-in-a-cycle.yaml", "the flow"),
    ("loop-return-to-a-buffer.yaml", "the flow"),
    ("loop-two-return-targets.yaml", "the flow"),
    ("loop-when-is-no-exit.yaml", "the flow"),
    ("when-on-last-edge.yaml", "the flow"),
    ("when-on-only-edge.yaml", "the flow"),
    // A component named, or what its type states: the whole document.
    ("dispatch-unknown-station.yaml", "the components"),
    ("split-unknown-target.yaml", "the components"),
    ("dispatch-on-a-buffer.yaml", "what a type states"),
    ("dispatch-on-a-sink.yaml", "what a type states"),
    ("utilization-on-a-buffer.yaml", "what a type states"),
    ("utilization-on-a-sink.yaml", "what a type states"),
    // A variant a machine's times name must be declared by a Source.
    ("variant-time-unknown.yaml", "the Sources' variants"),
    // A condition's type, or its text: the model's variants and the grammar.
    ("when-not-bool.yaml", "the expression's type"),
    ("when-not-parsing.yaml", "the expression's type"),
    ("when-observable.yaml", "the expression's type"),
    ("when-unknown-path.yaml", "the expression's type"),
    ("when-unknown-variant.yaml", "the expression's type"),
    // `quality` and `reworks` need an Inspection: the whole document (ADR-0035 §9).
    (
        "when-quality-without-inspection.yaml",
        "the expression's type",
    ),
    (
        "when-reworks-without-inspection.yaml",
        "the expression's type",
    ),
    // Two entries of a list compared.
    ("priority-mix-twice.yaml", "two entries compared"),
    // The value of a quantity written in a string, or a sum of shares.
    ("priority-mix-not-100.yaml", "a sum of shares"),
    ("priority-mix-zero-share.yaml", "the quantity's value"),
    ("split-not-100.yaml", "a sum of shares"),
    ("split-zero-share.yaml", "the quantity's value"),
    ("variant-time-zero.yaml", "the quantity's value"),
    // A schema could state these, and the generator does not yet: one key or the
    // other, and the length of `to` when `choose` is written.
    ("priority-mix-with-priority.yaml", "not stated yet"),
    ("choose-one-target.yaml", "not stated yet"),
];

#[test]
fn the_schema_rejects_every_malformed_routed_model_it_can() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let schema = schema();
    let checker = Checker { root: &schema };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("routing_malformed");
    let (mut files, mut rejected) = (0, 0);
    for path in model_files(&dir) {
        let text = std::fs::read_to_string(&path).unwrap();
        let errors = loader.load_file(&path).unwrap_err();
        files += 1;
        let name = path.file_name().unwrap().to_str().unwrap();
        if !ROUTED_BEYOND_A_SCHEMA
            .iter()
            .any(|(beyond, _)| *beyond == name)
        {
            assert!(
                !checker.valid(&schema, &tree(&text)),
                "{}: the schema accepts it: {errors}",
                path.display()
            );
            rejected += 1;
        }
    }
    // Every listed file exists, so the list cannot hide a rule.
    for (name, _) in ROUTED_BEYOND_A_SCHEMA {
        assert!(dir.join(name).is_file(), "{name}");
    }
    // The corpus files whose rule a schema can state, all rejected; among them
    // rules between keys (`to` or `split`, `due_in` with `interarrival`).
    assert_eq!((files, rejected), (42, 10));
}

#[test]
fn a_catalog_without_counts_or_distributions_does_not_offer_them() {
    // What a schema offers follows the catalog (ADR-0022, question 17).
    let empty = model_schema(&taktsim_model::Catalog::new());
    let defs = empty["$defs"].as_object().unwrap();
    assert!(!defs.contains_key("Count"));
    assert!(!defs.contains_key("Distribution"));
    assert!(defs.contains_key("Duration"));
    let standard = schema();
    let defs = standard["$defs"].as_object().unwrap();
    assert!(defs.contains_key("Count") && defs.contains_key("Distribution"));
}
