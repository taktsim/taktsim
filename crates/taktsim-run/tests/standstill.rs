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
        "from 2min on the line stands still for good: `load` waits for `pallets`, and the units \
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
        "from 10min on the line stands still for good: `fix-body` and `fix-lid` wait for \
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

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
