//! A line that stands still for good because of equipment (ADR-0069 §5): the run fails and
//! says who waits, who has the pieces and since when. What goes on at some time is never
//! taken for one.

#![allow(clippy::unwrap_used, clippy::panic)] // Helpers of tests.

mod support;

use proptest::prelude::*;
use taktsim_components::standard;
use taktsim_core::NoTrace;
use taktsim_model::{Format, Loader, Model};
use taktsim_run::{Diagnostic, FailureClass, RunRequest, UnstoredRequest, run_unstored};

fn load(text: &str) -> Model {
    let registry = standard().unwrap();
    Loader::new(registry.catalog())
        .load_str(text, Format::Yaml)
        .unwrap_or_else(|errors| panic!("{text}\n{errors}"))
}

fn model(horizon: &str, components: &[&str], flow: &[&str], more: &str) -> String {
    let components: Vec<String> = components
        .iter()
        .map(|c| format!("  - {{{c}}}\n"))
        .collect();
    let flow: Vec<String> = flow.iter().map(|f| format!("  - {f}\n")).collect();
    format!(
        "format: \"1.0\"\nmodel: {{name: test, seed: 1}}\nexperiment: {{type: terminating, horizon: \
         {horizon}, start: \"2026-03-02T06:00:00+01:00\"}}\ncomponents:\n{}flow:\n{}{more}",
        components.concat(),
        flow.concat()
    )
}

/// The diagnostic of the run, if it fails, the same from a store and without one.
fn failure(text: &str) -> Option<Diagnostic> {
    let model = load(text);
    let registry = standard().unwrap();
    let unstored = run_unstored(&registry, &model, &UnstoredRequest::default(), &mut NoTrace);
    let temp = support::TempDir::new();
    let request = RunRequest::default();
    let stored = support::run_text(text, &request, &temp.store()).map(|_| ());
    match (unstored, stored) {
        (Ok(_), Ok(())) => None,
        (Err(one), Err(other)) => {
            assert_eq!(one.class, FailureClass::RunFailed, "{one:?}");
            let line = one.diagnostics.into_iter().next().unwrap();
            assert_eq!(Some(&line), other.diagnostics.first());
            Some(line)
        }
        (one, other) => panic!("{one:?} and {other:?}"),
    }
}

/// `load` gives each unit a pallet; `test` sends the first back, while the next already waits
/// at `load` for a pallet.
const REWORK: [&str; 6] = [
    "id: source, type: Source",
    "id: pallets, type: Equipment, count: 1",
    "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
    "id: test, type: Inspection, inspection_time: 1min, rework_rate: 100%, rework_to: load, \
     retest: {scrap_rate: 0%, rework_rate: 0%}",
    "id: clear, type: Machine, cycle_time: 1min, releases: pallets",
    "id: sink, type: Sink",
];

/// The unit of 0 min has the only pallet and is back at `load` at 2 min, behind the one that
/// waits there for a pallet since 1 min.
#[test]
fn a_unit_sent_back_behind_one_that_waits_for_its_pallet() {
    let flow = ["[source, load, test, clear, sink]"];
    let line = failure(&model("8h", &REWORK, &flow, "")).unwrap();
    assert_eq!(line.type_name, "run.standstill");
    assert_eq!(line.path.as_deref(), Some("components[2]"));
    assert_eq!(
        line.message,
        "from 2 min on, the line stands still for good: `load` waits for `pallets`, and the units \
         that have it go on no more: 1 at `load`"
    );
    // One more, and the unit that waits gets it.
    let mut enough = REWORK;
    enough[1] = "id: pallets, type: Equipment, count: 3";
    assert_eq!(failure(&model("8h", &enough, &flow, "")), None);
}

/// Two parts of one box each need a fixture until they are joined: both fixtures go to the
/// bodies, whose Buffer has room for two, so that no lid gets one.
#[test]
fn the_parts_of_an_assembly_can_take_each_other_s_fixtures() {
    let parts = "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\nproducts:\n  \
                 - {id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 1 parts}]}\n";
    let line = |count: u32, stops: &str| {
        let fixtures = format!("id: fixtures, type: Equipment, count: {count}");
        let lid =
            format!("id: fix-lid, type: Machine, cycle_time: 1min, attaches: fixtures{stops}");
        failure(&model(
            "8h",
            &[
                "id: in-body, type: Source, material: body",
                "id: in-lid, type: Source, material: lid, interarrival: 10min",
                &fixtures,
                "id: fix-body, type: Machine, cycle_time: 1min, attaches: fixtures",
                &lid,
                "id: bodies, type: Buffer, capacity: 2 parts",
                "id: join, type: Assembly, cycle_time: 1min, produces: box",
                "id: clear, type: Machine, cycle_time: 1min, releases: fixtures",
                "id: sink, type: Sink",
            ],
            &[
                "[in-body, fix-body, bodies, join]",
                "[in-lid, fix-lid, join]",
                "[join, clear, sink]",
            ],
            parts,
        ))
    };
    let found = line(2, "").unwrap();
    assert_eq!(
        found.message,
        "from 10 min on, the line stands still for good: `fix-body` and `fix-lid` wait for \
         `fixtures`, and the units that have them go on no more: 1 at `bodies` and 1 at `join`; \
         `join` waits for a unit or part, on `fix-lid`"
    );
    // The place at `join`, two in `bodies` and one at `fix-body`: five are always enough.
    assert_eq!(line(5, ""), None);
    // Breakdowns of `fix-lid` do not hide it, whatever the state at the end.
    let breaks = ", mtbf: 7min, mttr: 5min";
    assert_eq!(
        line(2, breaks).map(|l| l.type_name).as_deref(),
        Some("run.standstill")
    );
}

/// `fix-lid` waits from 4 min 30 s on, while the unit with the second fixture is still at
/// `fix-body`: it comes to `bodies` at 5 min, and only then does nothing of it go on.
#[test]
fn it_stands_still_once_the_last_unit_with_a_piece_has_come_to_rest() {
    let parts = "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\nproducts:\n  \
                 - {id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 1 parts}]}\n";
    let components = [
        "id: in-body, type: Source, material: body, interarrival: 2min",
        "id: in-lid, type: Source, material: lid, interarrival: 270s",
        "id: fixtures, type: Equipment, count: 2",
        "id: fix-body, type: Machine, cycle_time: 1min, attaches: fixtures",
        "id: fix-lid, type: Machine, cycle_time: 1min, attaches: fixtures",
        "id: bodies, type: Buffer, capacity: 2 parts",
        "id: join, type: Assembly, cycle_time: 1min, produces: box",
        "id: clear, type: Machine, cycle_time: 1min, releases: fixtures",
        "id: sink, type: Sink",
    ];
    let flow = [
        "[in-body, fix-body, bodies, join]",
        "[in-lid, fix-lid, join]",
        "[join, clear, sink]",
    ];
    let line = failure(&model("8h", &components, &flow, parts)).unwrap();
    assert!(
        line.message.starts_with("from 5 min on"),
        "{}",
        line.message
    );
}

/// One pallet and a Line with a takt behind two stations that each give a unit one.
const PACED: [&str; 8] = [
    "id: pallets, type: Equipment, count: 1, return_time: 60s",
    "id: blanks, type: Source",
    "id: load-1, type: Machine, cycle_time: 40s, attaches: pallets",
    "id: load-2, type: Machine, cycle_time: 40s, attaches: pallets",
    "id: weld, type: Machine, cycle_time: 60s",
    "id: paint, type: Machine, cycle_time: 60s, releases: pallets",
    "id: final, type: Line, stations: [weld, paint], takt: 150s",
    "id: done, type: Sink",
];

/// While `load-2` has the only pallet, the empty Line waits for a unit and its first station
/// for the takt, and the takt brings both.
#[test]
fn a_line_with_a_takt_goes_on_by_itself() {
    let flow = [
        "{from: blanks, to: [load-1, load-2], choose: first_free}",
        "[load-1, weld]",
        "[load-2, weld]",
        "[weld, paint, done]",
    ];
    assert_eq!(failure(&model("8h", &PACED, &flow, "")), None);
}

/// A station that only waits for the takt is not late: `load` hands its unit to `weld` once
/// `press` is done, although all of the Line waits for the one that comes back from `test`.
#[test]
fn a_station_that_waits_for_the_takt_is_not_late() {
    let components = [
        "id: pallets, type: Equipment, count: 2",
        "id: parts, type: Source",
        "id: load, type: Machine, cycle_time: 30s, attaches: pallets",
        "id: load-2, type: Machine, cycle_time: 30s, attaches: pallets",
        "id: weld, type: Machine, cycle_time: 60s",
        "id: glue, type: Machine, cycle_time: 60s",
        "id: press, type: Machine, cycle_time: 210s",
        "id: test, type: Inspection, inspection_time: 90s, rework_rate: 100%, rework_to: weld, \
         retest: {rework_rate: 0%, scrap_rate: 0%}, releases: pallets",
        "id: line, type: Line, stations: [weld, glue, press], takt: 30s",
        "id: done, type: Sink",
    ];
    let flow = [
        "{from: parts, to: [load, load-2], choose: first_free}",
        "[load, weld]",
        "[load-2, weld]",
        "[weld, glue, press, test, done]",
    ];
    assert_eq!(failure(&model("24h", &components, &flow, "")), None);
}

/// An Assembly at the front of a Line has room for a unit and takes it with the takt, which
/// waits for `pack` until 1020 s. Later the lids lack the only pallet for good.
#[test]
fn a_line_that_is_down_takes_a_unit_later() {
    let parts = "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\nproducts:\n  \
                 - {id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 2 parts}]}\n";
    let components = [
        "id: pallets, type: Equipment, count: 1",
        "id: bodies, type: Source, material: body",
        "id: lids, type: Source, material: lid",
        "id: load, type: Machine, cycle_time: 60s, attaches: pallets",
        "id: unload, type: Machine, cycle_time: 60s, releases: pallets",
        "id: clean, type: Machine, cycle_time: 60s, uses: pallets",
        "id: join, type: Assembly, cycle_time: 180s, produces: box",
        "id: pack, type: Machine, cycle_time: 60s, mtbf: 2min, mttr: 15min",
        "id: line, type: Line, stations: [join, pack], takt: 240s",
        "id: done, type: Sink",
    ];
    let flow = [
        "[bodies, load, unload, join, pack, done]",
        "[lids, clean, join]",
    ];
    let of = |horizon: &str| failure(&model(horizon, &components, &flow, parts));
    assert_eq!(of("40min"), None);
    let message = of("1h").unwrap().message;
    assert!(message.starts_with("from 54 min on"), "{message}");
}

/// `weld-a` is free, but only for units of `a`: the one of `b` at `load` keeps its pallet for
/// good, so the wait of `mill` for one does not end.
#[test]
fn a_free_station_that_a_condition_closes_hides_no_standstill() {
    let components = [
        "id: parts, type: Source, sequence: [b, b, b, b, a]",
        "id: blanks, type: Source",
        "id: pallets, type: Equipment, count: 2",
        "id: gripper, type: Equipment, count: 1",
        "id: load, type: Machine, cycle_time: 30s, attaches: pallets",
        "id: weld-a, type: Machine, cycle_time: 1min",
        "id: weld-b, type: Machine, cycle_time: 1min, uses: gripper",
        "id: clear, type: Machine, cycle_time: 1min, releases: pallets",
        "id: grab, type: Machine, cycle_time: 1min, attaches: gripper",
        "id: mill, type: Machine, cycle_time: 1min, uses: pallets",
        "id: drop, type: Machine, cycle_time: 1min, releases: gripper",
        "id: done, type: Sink",
        // Goes on, so that the run does not end by itself.
        "id: other, type: Source",
        "id: cut, type: Machine, cycle_time: 1min",
        "id: out, type: Sink",
    ];
    let flow = [
        "[parts, load]",
        "{from: load, to: weld-a, when: \"variant == 'a'\"}",
        "[load, weld-b]",
        "[weld-a, clear]",
        "[weld-b, clear, done]",
        "[blanks, grab, mill, drop, done]",
        "[other, cut, out]",
    ];
    let message = failure(&model("8h", &components, &flow, ""))
        .unwrap()
        .message;
    assert!(message.starts_with("from 1 min on"), "{message}");
}

/// The message names the seed, what the model says and a change to try. Of two kinds that a
/// station lacks it names the one that does not come back.
#[test]
fn the_message_says_what_to_change_and_which_seed() {
    let mut line = REWORK.to_vec();
    line[2] = "id: load, type: Machine, cycle_time: {dist: normal, mean: 1min, sd: 1s}, \
               attaches: pallets, uses: gripper";
    line.push("id: gripper, type: Equipment, count: 1");
    line.push("id: others, type: Source");
    line.push("id: press, type: Machine, cycle_time: 3min, uses: gripper");
    line.push("id: out, type: Sink");
    let flow = ["[source, load, test, clear, sink]", "[others, press, out]"];
    let found = failure(&model("8h", &line, &flow, "")).unwrap();
    assert!(
        found.message.contains(", with seed 1, the line"),
        "{}",
        found.message
    );
    assert!(!found.message.contains("gripper"), "{}", found.message);
    assert_eq!(found.found.as_deref(), Some("components.pallets.count=1"));
    assert_eq!(
        found.example.as_deref(),
        Some("--set components.pallets.count=2")
    );
}

/// A station that is only used for a cycle is always given back, and a shift that is over
/// goes on the next day.
#[test]
fn what_goes_on_later_is_no_standstill() {
    let night = "shifts:\n  - {calendar: day, applies_to: [clear], work: pause}\n";
    let line = failure(&model(
        "20h",
        &[
            "id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon, tue], from: \
             \"06:00\", to: \"14:00\"}]",
            "id: source, type: Source",
            "id: pallets, type: Equipment, count: 1, return_time: 5min",
            "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
            "id: clear, type: Machine, cycle_time: 1min, releases: pallets",
            "id: sink, type: Sink",
        ],
        &["[source, load, clear, sink]"],
        night,
    ));
    assert_eq!(line, None);
}

/// `join` has room for the unit of `load` and takes it with the takt, so while anything goes
/// on nobody can tell. Once nothing is left to happen, all that waits waits for good.
#[test]
fn what_cannot_be_told_is_found_once_nothing_happens_any_more() {
    let parts = "materials:\n  - {id: body, unit: parts}\n  - {id: lid, unit: parts}\nproducts:\n  \
                 - {id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 1 parts}]}\n";
    let components = [
        "id: pallets, type: Equipment, count: 1",
        "id: bodies, type: Source, material: body",
        "id: lids, type: Source, material: lid",
        "id: load, type: Machine, cycle_time: 90s, attaches: pallets",
        "id: join, type: Assembly, cycle_time: 270s, produces: box, releases: pallets",
        "id: pack, type: Machine, cycle_time: 30s",
        "id: grab, type: Machine, cycle_time: 300s, attaches: pallets",
        "id: clear, type: Machine, cycle_time: 90s, releases: pallets",
        "id: line, type: Line, stations: [join, pack], takt: 240s",
        "id: done, type: Sink",
    ];
    let flow = [
        "[bodies, load, join, pack, grab, clear, done]",
        "[lids, join]",
    ];
    let line = failure(&model("4h", &components, &flow, parts)).unwrap();
    assert!(
        line.message.ends_with("`load` waits for room, on `join`"),
        "{}",
        line.message
    );
}

/// `clear` has the only pallet and waits for the fitter, who works at `press` for 20 min:
/// people come at some time.
#[test]
fn who_waits_for_people_goes_on() {
    let components = [
        "id: others, type: Source, interarrival: 30min",
        "id: source, type: Source",
        "id: pallets, type: Equipment, count: 1",
        "id: fitter, type: Operator, people: 1",
        "id: press, type: Machine, cycle_time: 20min, cycle_by: fitter",
        "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
        "id: clear, type: Machine, cycle_time: 1min, releases: pallets, cycle_by: fitter",
        "id: sink, type: Sink",
    ];
    let flow = ["[others, press, sink]", "[source, load, clear, sink]"];
    // The fitter begins at `press` at 30 min, and `clear` waits from then on.
    assert_eq!(failure(&model("8h", &components, &flow, "")), None);
}

/// The only pallet is with a unit in `store`, before a station that works on another unit
/// and then takes that one.
#[test]
fn a_unit_in_a_buffer_goes_on_once_there_is_room() {
    let components = [
        "id: source, type: Source",
        "id: others, type: Source, interarrival: 15min",
        "id: pallets, type: Equipment, count: 1",
        "id: load, type: Machine, cycle_time: 1min, attaches: pallets",
        "id: store, type: Buffer, capacity: 2 parts",
        "id: clear, type: Machine, cycle_time: 10min, releases: pallets",
        "id: sink, type: Sink",
    ];
    let flow = ["[source, load, store, clear, sink]", "[others, clear]"];
    assert_eq!(failure(&model("8h", &components, &flow, "")), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    /// Over random lines whose end is a Line with a takt: in a run that fails
    /// no pallet changes hands any more. What has given its pallet back still leaves the Line.
    /// Not every line that stands still is found there.
    #[test]
    fn a_standstill_before_a_line_with_a_takt_is_for_good(
        count in 1_u32..5,
        rework in 0_u32..5,
        takt in 60_u32..300,
        times in proptest::array::uniform3(20_u32..120),
        seed in 0_u64..1000,
    ) {
        let [a, b, c] = times;
        let text = model(
            "12h",
            &[
                "id: blanks, type: Source",
                &format!("id: pallets, type: Equipment, count: {count}, return_time: 60s"),
                &format!("id: load-1, type: Machine, cycle_time: {a}s, attaches: pallets"),
                &format!("id: load-2, type: Machine, cycle_time: {{dist: exponential, mean: {b}s}}, attaches: pallets"),
                &format!("id: test, type: Inspection, inspection_time: {c}s, rework_rate: {rework}0%, rework_to: load-1"),
                "id: weld, type: Machine, cycle_time: 60s",
                "id: paint, type: Machine, cycle_time: 50s, releases: pallets, mtbf: 30min, mttr: 5min",
                &format!("id: final, type: Line, stations: [weld, paint], takt: {takt}s"),
                "id: done, type: Sink",
            ],
            &[
                "{from: blanks, to: [load-1, load-2], choose: first_free}",
                "[load-1, test]",
                "[load-2, test]",
                "[test, weld, paint, done]",
            ],
            "",
        ).replace("seed: 1", &format!("seed: {seed}"));
        let registry = standard().unwrap();
        let mut last = LastPiece::default();
        let outcome = run_unstored(&registry, &load(&text), &UnstoredRequest::default(), &mut last);
        if let Err(failure) = outcome {
            let line = &failure.diagnostics[0];
            prop_assert_eq!(&line.type_name, "run.standstill");
            let since = line.time.unwrap();
            prop_assert!(last.0.as_nanos() <= since.as_nanos(), "{} after {}", last.0, line.message);
        }
    }

    /// Over random lines with rework: a run that fails delivers nothing more, ever, and one
    /// with more pallets than places from `load` to `clear` never does.
    #[test]
    fn a_standstill_is_for_good_and_enough_pallets_have_none(
        count in 1_u32..8,
        buffer in 1_u32..4,
        rework in 0_u32..5,
        times in proptest::array::uniform3(1_u32..5),
        seed in 0_u64..1000,
    ) {
        let [a, b, c] = times;
        let text = |horizon: &str| model(
            horizon,
            &[
                "id: source, type: Source",
                &format!("id: pallets, type: Equipment, count: {count}"),
                &format!("id: load, type: Machine, cycle_time: {{dist: exponential, mean: {a}min}}, attaches: pallets"),
                &format!("id: wait, type: Buffer, capacity: {buffer} parts"),
                &format!("id: test, type: Inspection, inspection_time: {b}min, rework_rate: {rework}0%, rework_to: load"),
                &format!("id: clear, type: Machine, cycle_time: {c}min, releases: pallets, mtbf: 30min, mttr: 3min"),
                "id: sink, type: Sink",
            ],
            &["[source, load, wait, test, clear, sink]"],
            "",
        ).replace("seed: 1", &format!("seed: {seed}"));
        let registry = standard().unwrap();
        let model = load(&text("12h"));
        let mut last = Last::default();
        let outcome = run_unstored(&registry, &model, &UnstoredRequest::default(), &mut last);
        match outcome {
            Err(failure) => {
                let line = &failure.diagnostics[0];
                prop_assert_eq!(&line.type_name, "run.standstill");
                let since = line.time.unwrap();
                prop_assert!(last.0.as_nanos() <= since.as_nanos(), "{} after {}", last.0, line.message);
                // `load`, the Buffer, `test` and `clear`, and what is on its way back.
                prop_assert!(count <= buffer + 3, "{}", line.message);
            }
            // If it ran on, it delivered in its last quarter.
            Ok(_) => prop_assert!(last.0 >= "9h".parse().unwrap(), "nothing since {}", last.0),
        }
    }
}

/// When the last unit was delivered.
#[derive(Default)]
struct Last(taktsim_units::SimTime);

impl taktsim_core::TraceSink<taktsim_components::FlowMessage> for Last {
    fn record(&mut self, record: &taktsim_core::TraceRecord<'_, taktsim_components::FlowMessage>) {
        if let taktsim_core::TraceRecord::ItemDisposed { time, .. } = record {
            self.0 = *time;
        }
    }
}

/// When a piece of equipment last changed hands.
#[derive(Default)]
struct LastPiece(taktsim_units::SimTime);

impl taktsim_core::TraceSink<taktsim_components::FlowMessage> for LastPiece {
    fn record(&mut self, record: &taktsim_core::TraceRecord<'_, taktsim_components::FlowMessage>) {
        if let taktsim_core::TraceRecord::Note { time, message, .. } = record
            && matches!(
                message,
                taktsim_components::FlowMessage::Equipment(
                    taktsim_components::EquipmentMessage::State(_)
                )
            )
        {
            self.0 = *time;
        }
    }
}
