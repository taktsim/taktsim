//! The results of a line with pallets (ADR-0069 §7), against values worked out by hand from
//! constant times.

mod support;

use support::{TempDir, run_text};
use taktsim_run::RunRequest;

/// Two pallets for three stations of 1, 3 and 2 min, and 1 min for the way back. Pallet 1 has a
/// unit from 0, 7, 14 and 21 min and pallet 2 from 1, 10 and 17 min, each until `drill` is done.
const ROUND: &str = "format: \"1.0\"\nmodel: {name: round}\n\
    experiment: {type: terminating, horizon: 24min}\n\
    components:\n\
    - {id: source, type: Source}\n\
    - {id: pallets, type: Equipment, count: 2, return_time: 1min}\n\
    - {id: load, type: Machine, cycle_time: 1min, attaches: pallets}\n\
    - {id: mill, type: Machine, cycle_time: 3min}\n\
    - {id: drill, type: Machine, cycle_time: 2min, releases: pallets}\n\
    - {id: sink, type: Sink}\n\
    flow: [[source, load, mill, drill, sink]]\n";

#[test]
fn the_shares_of_pallets_and_of_who_waits_for_them() {
    let dir = TempDir::new();
    let result = run_text(ROUND, &RunRequest::new(), &dir.store())
        .unwrap()
        .result;
    let minutes = |name: &str, state: &str, of: f64| {
        let metric = result.metrics.iter().find(|m| m.name == name).unwrap();
        let row = metric.values.iter().find(|row| {
            let mut labels = row.labels.iter().flatten();
            labels.any(|(key, value)| key == "state" && value == state)
        });
        row.unwrap().value.as_f64().unwrap() * of
    };
    // Pallet 1: 6 + 6 + 6 + 3 min with a unit and 3 min on its way back. Pallet 2: 8 + 6 + 6 min,
    // 3 min, and free for the first one.
    for (state, expected) in [("held", 41.0), ("returning", 6.0), ("free", 1.0)] {
        let found = minutes("state_shares(pallets)", state, 48.0);
        assert!((found - expected).abs() < 1e-9, "{state}: {found}");
    }
    // It loads seven times, is blocked by `mill` from 2 to 4 min, and waits otherwise.
    for (state, expected) in [("busy", 7.0), ("blocked", 2.0), ("unequipped", 15.0)] {
        let found = minutes("state_shares(load)", state, 24.0);
        assert!((found - expected).abs() < 1e-9, "{state}: {found}");
    }
}
