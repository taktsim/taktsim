//! The units that are in the line when a run starts (ADR-0076), each case worked out by
//! hand and read back from the trace.

mod support;

use proptest::prelude::*;
use support::{Run, load, run, try_load};
use taktsim_components::FlowMessage;
use taktsim_trace::Record;
use taktsim_units::SimTime;

fn seconds(time: SimTime) -> f64 {
    std::time::Duration::from_nanos(time.as_nanos()).as_secs_f64()
}

/// A model over `horizon` with what comes after its `flow`.
fn model(horizon: &str, components: &[&str], flow: &str, rest: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: test}}\nexperiment: {{type: terminating, \
         horizon: {horizon}}}\ncomponents:\n  - {{{}}}\nflow: [{flow}]\n{rest}\n",
        components.join("}\n  - {")
    )
}

fn fill(entries: &[&str]) -> String {
    format!("fill:\n  - {{{}}}", entries.join("}\n  - {"))
}

/// The units there at the start, in order of creation: where, and of which variant.
fn at_start(r: &Run) -> Vec<(String, String)> {
    let mut first_event = false;
    let mut units = Vec::new();
    for record in &r.records {
        match record {
            Record::Event { .. } => first_event = true,
            Record::Note {
                time,
                by,
                message: FlowMessage::AtStart { item, attrs },
            } => {
                assert!(!first_event, "{item} comes after the first event");
                assert_eq!(*time, SimTime::START);
                let variant = r.variant_name(attrs.variant).unwrap_or_default();
                units.push((r.name(*by).to_owned(), variant));
            }
            Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    units
}

/// When units reach a Sink, and of which variant.
fn delivered(r: &Run) -> Vec<String> {
    let times = r.delivered().into_iter().map(|(time, _)| time);
    times
        .zip(r.arrival_variants("sink"))
        .map(|(time, variant)| format!("{} {variant}", seconds(time)))
        .collect()
}

/// When units reach a Sink, in seconds.
fn times(r: &Run) -> Vec<f64> {
    r.delivered().into_iter().map(|(t, _)| seconds(t)).collect()
}

const SOURCE: &str = "id: source, type: Source, sequence: [light, heavy], interarrival: 1h";
const SINK: &str = "id: sink, type: Sink";

/// A Buffer before a Machine of 10 s.
fn buffered(rest: &str) -> String {
    let components = [
        SOURCE,
        "id: buf, type: Buffer, capacity: 5 parts",
        "id: m, type: Machine, cycle_time: 10s",
        SINK,
    ];
    model("50s", &components, "[source, buf, m, sink]", rest)
}

/// Two light ones came to the Buffer before a heavy one, and the Machine has 4 s of a heavy
/// one left: they leave after 4 s, and then every 10 s in the order in which they came.
#[test]
fn the_units_are_there_and_go_on_from_there() {
    let yaml = buffered(&fill(&[
        "at: buf, variant: light, quantity: 2 parts",
        "at: m, variant: heavy, left: 4s",
        "at: buf, variant: heavy",
    ]));
    let r = run(&yaml, 1);
    let of = |at: &str, variant: &str| (at.to_owned(), variant.to_owned());
    assert_eq!(
        at_start(&r),
        [
            of("buf", "light"),
            of("buf", "light"),
            of("buf", "heavy"),
            of("m", "heavy")
        ]
    );
    assert_eq!(
        delivered(&r),
        ["4 heavy", "14 light", "24 light", "34 heavy"]
    );
    // The engine's own account has them from the first event.
    assert_eq!(r.report.items.created.get(), 4);
    assert_eq!(r.report.items.delivered.get(), 4);
}

/// A rule goes by the priority that an entry states: the heavy one goes first.
#[test]
fn a_rule_goes_by_the_stated_priority() {
    let entries = fill(&[
        "at: buf, variant: light, quantity: 2 parts",
        "at: buf, variant: heavy, priority: 3",
    ]);
    let rule = "control:\n  dispatch: {m: priority_class}\n";
    let r = run(&buffered(&format!("{rule}{entries}")), 1);
    assert_eq!(delivered(&r), ["10 heavy", "20 light", "30 light"]);
}

/// Without `left` a unit has its whole cycle before it, and with `left: 0s` none.
#[test]
fn a_unit_at_a_station_has_left_what_is_stated() {
    for (entry, at) in [
        ("at: m, variant: light", "10 light"),
        ("at: m, variant: light, left: 10s", "10 light"),
        ("at: m, variant: light, left: 3s", "3 light"),
        ("at: m, variant: light, left: 0s", "0 light"),
    ] {
        let r = run(&buffered(&fill(&[entry])), 1);
        assert_eq!(delivered(&r), [at], "{entry}");
    }
}

/// A stated `left` takes no draw: the first drawn cycle is the same one, with a unit under
/// way before it and without.
#[test]
fn a_stated_rest_leaves_the_draws_to_the_others() {
    let waiting = "at: buf, variant: light";
    let first_drawn = |entries: &[&str]| {
        let yaml = buffered(&fill(entries)).replace(
            "cycle_time: 10s",
            "cycle_time: {dist: uniform, min: 5s, max: 20s}",
        );
        let times = times(&run(&yaml, 1));
        times[entries.len() - 1] - if entries.len() == 2 { 4.0 } else { 0.0 }
    };
    let alone = first_drawn(&[waiting]);
    let after = first_drawn(&["at: m, variant: heavy, left: 4s", waiting]);
    assert!((alone - after).abs() < 1e-6, "{alone} and {after}");
}

/// A cycle of a person's load of 30 s, 1 min of work and 15 s of unloading: a unit with
/// `left` is loaded already, and one that is finished waits only for its unloading.
#[test]
fn a_cycle_under_way_is_loaded_already() {
    let components = [
        SOURCE,
        "id: fitters, type: Operator, people: 1",
        "id: m, type: Machine, cycle_time: 1min, load: {time: 30s, by: fitters}, \
         unload: {time: 15s, by: fitters}",
        SINK,
    ];
    for (left, at) in [("", 105.0), (", left: 20s", 35.0), (", left: 0s", 15.0)] {
        let entry = fill(&[&format!("at: m, variant: light{left}")]);
        let r = run(&model("3min", &components, "[source, m, sink]", &entry), 1);
        assert_eq!(times(&r), [at], "{left}");
    }
}

/// The station is set up for the unit that is in it: the light one waits for 1 min of setup
/// after the 5 s the heavy one has left. An empty one is set up for the first that comes.
#[test]
fn a_station_is_set_up_for_what_is_in_it() {
    let components = [
        SOURCE,
        "id: buf, type: Buffer, capacity: 5 parts",
        "id: m, type: Machine, cycle_time: 10s, setup: {per_variant: 1min}",
        SINK,
    ];
    let waiting = "at: buf, variant: light";
    for (entries, expected) in [
        (
            vec!["at: m, variant: heavy, left: 5s", waiting],
            vec!["5 heavy", "75 light"],
        ),
        (vec![waiting], vec!["10 light"]),
    ] {
        let yaml = model(
            "2min",
            &components,
            "[source, buf, m, sink]",
            &fill(&entries),
        );
        assert_eq!(delivered(&run(&yaml, 1)), expected);
    }
}

/// Two places, each with a unit of another variant and a whole cycle before it: the second
/// starts when the first is done and the station has changed over.
#[test]
fn units_of_two_variants_in_one_station_take_turns() {
    let components = [
        SOURCE,
        "id: m, type: Machine, cycle_time: 10s, capacity: 2 parts, setup: {per_variant: 1min}",
        SINK,
    ];
    let entries = fill(&["at: m, variant: heavy", "at: m, variant: light"]);
    let r = run(
        &model("2min", &components, "[source, m, sink]", &entries),
        1,
    );
    assert_eq!(delivered(&r), ["10 heavy", "80 light"]);
}

/// The shift opens at 06:00: what is left of a cycle goes on then.
#[test]
fn a_station_that_is_off_goes_on_when_its_shift_opens() {
    let yaml = model(
        "1d, start: \"2026-03-02T00:00:00+01:00\"",
        &[
            "id: source, type: Source, interarrival: 7d",
            "id: cal, type: ShiftCalendar, pattern: [{shift: early, days: [mon], \
             from: \"06:00\", to: \"14:00\"}]",
            "id: m, type: Machine, cycle_time: 1h",
            SINK,
        ],
        "[source, m, sink]",
        &format!(
            "shifts:\n  - {{calendar: cal, applies_to: [m], work: pause}}\n{}",
            fill(&["at: m, left: 4s"])
        ),
    );
    assert_eq!(times(&run(&yaml, 1)), [6.0 * 3600.0 + 4.0]);
}

/// An Inspection judges the unit in it when its time is over, and a reworked one goes round.
#[test]
fn an_inspection_goes_on_with_its_unit() {
    let yaml = model(
        "2min",
        &[
            SOURCE,
            "id: m, type: Machine, cycle_time: 10s",
            "id: qc, type: Inspection, inspection_time: 5s, rework_rate: 100%, rework_to: m, \
             retest: {scrap_rate: 0%, rework_rate: 0%}",
            SINK,
        ],
        "[source, m, qc, sink]",
        &fill(&["at: qc, variant: light, left: 2s"]),
    );
    // Judged at 2 s, worked on again until 12 s, and passed at 17 s.
    assert_eq!(delivered(&run(&yaml, 1)), ["17 light"]);
}

const FRAMES: &str = "materials: [{id: frame, unit: parts}, {id: bolt, unit: parts}]
products:
  - id: vehicle
    bom: [{material: frame, qty: 1 parts}, {material: bolt, qty: 6 parts}]";

/// The Assembly has 30 s left of one, and beside it the next frame with 4 of its 6 bolts;
/// the others come after 20 and 40 s. So the second one takes from 40 s to 160 s.
#[test]
fn an_assembly_goes_on_with_its_product_and_the_parts_beside_it() {
    let yaml = model(
        "3min",
        &[
            "id: frames, type: Source, material: frame, interarrival: 1h",
            "id: bolts, type: Source, material: bolt, interarrival: 20s",
            "id: asm, type: Assembly, produces: vehicle, cycle_time: 2min",
            SINK,
        ],
        "[frames, asm, sink], [bolts, asm]",
        &format!(
            "{FRAMES}\n{}",
            fill(&[
                "at: asm, material: vehicle, left: 30s",
                "at: asm, material: frame",
                "at: asm, material: bolt, quantity: 4 parts",
            ])
        ),
    );
    let r = run(&yaml, 1);
    assert_eq!(times(&r), [30.0, 160.0]);
    assert_eq!(at_start(&r).len(), 6);
}

/// Only the unit in its cycle says what an Assembly is set up for, not the parts that lie
/// beside it: a heavy vehicle is under way, and the next frame is a light one. So the
/// order of the two entries says nothing, and the changeover of 1 min comes after 30 s.
#[test]
fn parts_beside_an_assembly_do_not_set_it_up() {
    let vehicle = "at: asm, material: vehicle, variant: heavy, left: 30s";
    let frame = "at: asm, material: frame, variant: light";
    let bolts = "at: asm, material: bolt, quantity: 6 parts";
    for entries in [[vehicle, frame, bolts], [bolts, frame, vehicle]] {
        let yaml = model(
            "5min",
            &[
                "id: frames, type: Source, material: frame, sequence: [light, heavy], \
                 interarrival: 1h",
                "id: bolts, type: Source, material: bolt, interarrival: 20s",
                "id: asm, type: Assembly, produces: vehicle, cycle_time: 2min, \
                 setup: {per_variant: 1min}",
                SINK,
            ],
            "[frames, asm, sink], [bolts, asm]",
            &format!("{FRAMES}\n{}", fill(&entries)),
        );
        assert_eq!(delivered(&run(&yaml, 1)), ["30 heavy", "210 light"]);
    }
}

/// A Split has 5 s left of a panel, and gives four boards then, which are worked on for 10 s
/// each.
#[test]
fn a_split_goes_on_with_its_unit() {
    let yaml = model(
        "1min",
        &[
            "id: panels, type: Source, material: panel, interarrival: 1h",
            "id: cut, type: Split, takes: panel, gives: [{material: board, qty: 4 parts}], \
             cycle_time: 20s",
            "id: sand, type: Machine, cycle_time: 10s",
            SINK,
        ],
        "[panels, cut, sand, sink]",
        &format!(
            "materials: [{{id: panel, unit: parts}}, {{id: board, unit: parts}}]\n{}",
            fill(&["at: cut, material: panel, left: 5s"])
        ),
    );
    assert_eq!(times(&run(&yaml, 1)), [15.0, 25.0, 35.0, 45.0]);
}

/// Three stations of 1, 3 and 2 min, two pallets that come back after 1 min, and a unit on
/// each of them: in the mill with 1 min left, and in the drill with its whole cycle.
#[test]
fn a_unit_has_the_pallet_it_would_have() {
    let components = [
        "id: source, type: Source",
        "id: pallets, type: Equipment, count: 2, return_time: 1min",
        "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
        "id: mill, type: Machine, cycle_time: 3min",
        "id: drill, type: Machine, cycle_time: 2min, releases: pallets",
        SINK,
    ];
    let minutes = |entries: &[&str]| -> Vec<f64> {
        let yaml = model(
            "17min",
            &components,
            "[source, load, mill, drill, sink]",
            &fill(entries),
        );
        times(&run(&yaml, 1))
            .into_iter()
            .map(|t| t / 60.0)
            .collect()
    };
    // The drill is done at 2 min, and its pallet is back at 3; then the unit of the mill,
    // done at 1 min, is drilled until 4 min. The next ones are loaded at 3, 5 and 10 min.
    assert_eq!(
        minutes(&["at: mill, left: 1min", "at: drill"]),
        [2.0, 4.0, 9.0, 12.0, 16.0]
    );
    // At the station that puts it on its pallet, a unit has one if its cycle is under way.
    // The second unit takes the other pallet at 0.5 min and is done after the first.
    assert_eq!(minutes(&["at: load, left: 30s"])[..2], [5.5, 8.5]);
}

/// A Line with a takt of 60 s: its first takt begins with the run, so the unit at `c` leaves
/// at 1 min, that at `a` two takts later, and the next one that comes behind it.
#[test]
fn a_takt_begins_with_the_run() {
    let yaml = model(
        "5min",
        &[
            "id: source, type: Source",
            "id: a, type: Machine, cycle_time: 50s",
            "id: b, type: Machine, cycle_time: 40s",
            "id: c, type: Machine, cycle_time: 60s",
            "id: line, type: Line, stations: [a, b, c], takt: 60s",
            SINK,
        ],
        "[source, a, b, c, sink]",
        &fill(&["at: c", "at: a, left: 10s"]),
    );
    assert_eq!(times(&run(&yaml, 1)), [60.0, 180.0, 240.0, 300.0]);
}

/// Also for units that are finished when the run starts: the first leaves after the whole
/// takt, and the second after two.
#[test]
fn finished_units_wait_for_the_first_takt() {
    let yaml = model(
        "150s",
        &[
            "id: source, type: Source, interarrival: 1h",
            "id: a, type: Machine, cycle_time: 5s",
            "id: b, type: Machine, cycle_time: 5s",
            "id: line, type: Line, stations: [a, b], takt: 1min",
            SINK,
        ],
        "[source, a, b, sink]",
        &fill(&["at: b, left: 0s", "at: a, left: 0s"]),
    );
    assert_eq!(times(&run(&yaml, 1)), [60.0, 120.0]);
}

/// Two stations of 10 s that change over together in 1 min, and a heavy one in the second.
/// The line is set up for it: the light one waits until it has left at 10 s, and for the
/// setup until 70 s.
#[test]
fn a_line_that_changes_over_together_is_set_up_for_its_units() {
    let yaml = model(
        "2min",
        &[
            SOURCE,
            "id: buf, type: Buffer, capacity: 5 parts",
            "id: p, type: Machine, cycle_time: 10s",
            "id: q, type: Machine, cycle_time: 10s",
            "id: line, type: Line, stations: [p, q], setup: {per_variant: 1min}",
            SINK,
        ],
        "[source, buf, p, q, sink]",
        &fill(&["at: q, variant: heavy", "at: buf, variant: light"]),
    );
    assert_eq!(delivered(&run(&yaml, 1)), ["10 heavy", "90 light"]);
}

/// Another Monday's fill is another model of the same system (ADR-0020 §8).
#[test]
fn a_fill_is_of_the_model_and_not_of_the_system() {
    let hashes = |entries: &[&str]| {
        let model = load(&buffered(&fill(entries)));
        (model.hash(), model.system_hash())
    };
    let empty = load(&buffered(""));
    let one = hashes(&["at: buf, variant: light"]);
    let two = hashes(&["at: buf, variant: light, quantity: 2 parts"]);
    assert_ne!(one.0, two.0);
    assert_ne!(one.0, empty.hash());
    assert_eq!(one.1, two.1);
    assert_eq!(one.1, empty.system_hash());
    // How far along a unit is, is part of the model too.
    let left = hashes(&["at: m, variant: light, left: 5s"]);
    assert_ne!(left.0, hashes(&["at: m, variant: light, left: 9s"]).0);
    assert_ne!(left.0, hashes(&["at: m, variant: light"]).0);
    // The order of the entries is the order in which the units came.
    let turned = hashes(&["at: buf, variant: heavy", "at: buf, variant: light"]);
    let model = load(&buffered(&fill(&[
        "at: buf, variant: light",
        "at: buf, variant: heavy",
    ])));
    assert_ne!(model.hash(), turned.0);
    // The normalized form loads as the same model.
    let again = load(&model.normalized_json().to_string());
    assert_eq!(again.hash(), model.hash());
}

/// What a model refuses: the path, and what it says is allowed.
#[allow(clippy::unwrap_used)] // Test helper.
fn refused(yaml: &str, path: &str, said: &str) {
    let errors = try_load(yaml).unwrap_err();
    assert_eq!(errors.iter().count(), 1, "{yaml}\n{errors}");
    let e = errors.first();
    assert_eq!(e.path().to_string(), path, "{yaml}\n{errors}");
    let allowed = e.kind().allowed().unwrap_or_default();
    assert!(allowed.contains(said), "{yaml}\n{errors}");
}

#[test]
fn a_fill_that_does_not_fit_is_refused_with_its_path() {
    let light = "at: buf, variant: light, quantity: 5 parts";
    for (entries, path, said) in [
        // More units than places, in one entry and in two.
        (
            vec!["at: buf, variant: light, quantity: 6 parts"],
            "fill[0].quantity",
            "at most 5 parts",
        ),
        (
            vec![light, "at: buf, variant: heavy, quantity: 2 parts"],
            "fill[1]",
            "at most 5 parts",
        ),
        (
            vec!["at: m, variant: light, quantity: 2 parts"],
            "fill[0].quantity",
            "at most 1 parts in `m`",
        ),
        // Where no unit can be.
        (vec!["at: sink, variant: light"], "fill[0].at", "a Buffer"),
        // What they are.
        (vec!["at: buf"], "fill[0]", "`light`"),
        (
            vec!["at: buf, variant: lihgt"],
            "fill[0].variant",
            "`light`",
        ),
        (
            vec!["at: buf, material: frame, variant: light"],
            "fill[0]",
            "no `material`",
        ),
        // How far along they are.
        (
            vec!["at: m, variant: light, left: 11s"],
            "fill[0].left",
            "at most 10s",
        ),
        (
            vec!["at: buf, variant: light, left: 1s"],
            "fill[0]",
            "units of a station",
        ),
    ] {
        refused(&buffered(&fill(&entries)), path, said);
    }
}

#[test]
fn materials_lines_and_equipment_refuse_what_cannot_be() {
    let assembly = |entry: &str| {
        let components = [
            "id: frames, type: Source, material: frame",
            "id: bolts, type: Source, material: bolt",
            "id: buf, type: Buffer, capacity: 9 parts",
            "id: asm, type: Assembly, produces: vehicle, cycle_time: 2min",
            SINK,
        ];
        let flow = "[frames, asm, sink], [bolts, buf, asm]";
        let rest = format!("{FRAMES}\n{}", fill(&[entry]));
        model("3min", &components, flow, &rest)
    };
    for (entry, path, said) in [
        ("at: asm", "fill[0]", "the `material`"),
        ("at: buf, material: frame", "fill[0].material", "`bolt`"),
        (
            "at: asm, material: bolt, quantity: 7 parts",
            "fill[0].quantity",
            "at most 6 parts of `bolt`",
        ),
        (
            "at: asm, material: bolt, left: 1s",
            "fill[0]",
            "the unit in the cycle",
        ),
    ] {
        refused(&assembly(entry), path, said);
    }

    let two = |line: &str, entries: &[&str]| {
        let line = format!("id: line, type: Line, stations: [a, b], {line}");
        let components = [
            SOURCE,
            "id: a, type: Machine, cycle_time: 50s",
            "id: b, type: Machine, cycle_time: 50s",
            line.as_str(),
            SINK,
        ];
        model("5min", &components, "[source, a, b, sink]", &fill(entries))
    };
    refused(
        &two(
            "setup: {per_variant: 1min}",
            &["at: a, variant: light", "at: b, variant: heavy"],
        ),
        "fill[1].variant",
        "one variant",
    );
    // In a Line with a takt the next frame does not lie beside the vehicle under way.
    let entries = ["at: asm, material: vehicle", "at: asm, material: frame"];
    let paced = model(
        "3min",
        &[
            "id: frames, type: Source, material: frame",
            "id: bolts, type: Source, material: bolt",
            "id: asm, type: Assembly, produces: vehicle, cycle_time: 50s",
            "id: end, type: Machine, cycle_time: 50s",
            "id: line, type: Line, stations: [asm, end], takt: 1min",
            SINK,
        ],
        "[frames, asm, end, sink], [bolts, asm]",
        &format!("{FRAMES}\n{}", fill(&entries)),
    );
    refused(&paced, "fill[1]", "one unit at each station");

    let pallets = |entries: &[&str]| {
        let components = [
            "id: source, type: Source",
            "id: pallets, type: Equipment, count: 2",
            "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
            "id: buf, type: Buffer, capacity: 5 parts",
            "id: drill, type: Machine, cycle_time: 2min, releases: pallets",
            SINK,
        ];
        let flow = "[source, load, buf, drill, sink]";
        model("9min", &components, flow, &fill(entries))
    };
    refused(
        &pallets(&["at: buf, quantity: 2 parts", "at: drill"]),
        "fill[1]",
        "at most 2",
    );
    // One that is still to be put on a pallet has none.
    load(&pallets(&["at: buf, quantity: 2 parts", "at: load"]));
}

/// A line whose stations draw their times, fail, change over, and send units back or carry
/// them on pallets; and units in it at the start.
#[derive(Debug, Clone)]
struct Drawn {
    yaml: String,
    units: Vec<(String, String)>,
    /// Whether units go back, which can block the line for good.
    returns: bool,
}

fn drawn() -> impl Strategy<Value = Drawn> {
    let units = prop::collection::vec((any::<bool>(), 0..4_u8), 0..7);
    (
        (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()),
        units,
        prop::collection::vec((any::<bool>(), 0..40_u32), 0..3),
        prop::option::of(0..20_u32),
        prop::collection::vec((any::<bool>(), 0..3_u8), 0..3),
    )
        .prop_map(|((setup, fails, people, pallets), buf, a, qc, b)| {
            let name = |light: bool| if light { "light" } else { "heavy" };
            let mut entries = Vec::new();
            let mut units = Vec::new();
            let mut add = |at: &str, light: bool, keys: String| {
                entries.push(format!("at: {at}, variant: {}{keys}", name(light)));
                units.push((at.to_owned(), name(light).to_owned()));
            };
            for (light, priority) in buf {
                add("buf", light, format!(", priority: {priority}"));
            }
            let one = a.first().is_some_and(|(light, _)| *light);
            // A station that people serve, or that attaches pallets, has one place.
            for (light, left) in a.into_iter().take(if people || pallets { 1 } else { 2 }) {
                add(
                    "a",
                    if setup { one } else { light },
                    format!(", left: {left}s"),
                );
            }
            if let Some(left) = qc {
                add("qc", true, format!(", left: {left}s"));
            }
            for (light, _) in b {
                add("b", light, String::new());
            }
            let key = |on: bool, text: &'static str| if on { text } else { "" };
            let a = format!(
                "id: a, type: Machine, cycle_time: {{dist: exponential, mean: 20s}}{}{}{}{}{}",
                key(setup, ", setup: {per_variant: 30s}"),
                key(fails, ", mtbf: {dist: exponential, mean: 3min}, mttr: 1min"),
                key(people, ", load: {time: 5s, by: fitters}, cycle_by: fitters"),
                key(pallets, ", attaches: pallets"),
                key(!people && !pallets, ", capacity: 2 parts"),
            );
            let qc = format!(
                "id: qc, type: Inspection, inspection_time: {{dist: exponential, mean: 9s}}{}",
                key(!pallets, ", rework_rate: 20%, rework_to: a")
            );
            let b = format!(
                "id: b, type: Machine, cycle_time: 15s, capacity: 2 parts{}",
                key(pallets, ", releases: pallets")
            );
            let components = [
                "id: source, type: Source, variants: {light: 60%, heavy: 40%}",
                "id: fitters, type: Operator, people: 1",
                "id: pallets, type: Equipment, count: 6, return_time: 20s",
                "id: buf, type: Buffer, capacity: 7 parts",
                &a,
                &qc,
                &b,
                SINK,
            ];
            let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
            let rest = if entries.is_empty() {
                String::new()
            } else {
                fill(&entries)
            };
            let flow = "[source, buf, a, qc, b, sink]";
            let yaml = model("20min", &components, flow, &rest);
            Drawn {
                yaml,
                units,
                returns: !pallets,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Whatever a line has at the start: the run holds exactly the stated units before its
    /// first event, in their order, keeps every invariant, replays, and accounts for each
    /// unit; and the line goes on.
    #[test]
    fn a_run_starts_with_exactly_the_stated_units(line in drawn(), seed in 0..1000_u64) {
        let r = run(&line.yaml, seed);
        prop_assert_eq!(&at_start(&r), &line.units);
        let items = r.report.items;
        prop_assert!(items.created.get() >= line.units.len() as u64);
        prop_assert!(line.returns || items.delivered.get() > 0, "{}", line.yaml);
    }
}
