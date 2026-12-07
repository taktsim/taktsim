//! The v0.2 reality check's model and data (`benchmarks/reality-check/`,
//! docs/reality-check-v0.2.md): each model validates, and `compare` reads each
//! stretch of the plant's data against a short run of its model.

mod support;

use support::{Dir, repo};

#[allow(clippy::unwrap_used)] // Test helper.
fn committed(name: &str) -> String {
    std::fs::read_to_string(repo(&["benchmarks", "reality-check", name])).unwrap()
}

/// The three models, each with the stretch of data it runs over: its observations,
/// their rows, and the plant's good pieces a second in the stretch's first shift.
const STRETCHES: [(&str, &str, &str, &str); 3] = [
    (
        "heavy_clay_fit.yaml",
        "fit-weeks.csv",
        "with 720 rows over 1 shifts",
        "measured 1.205387 items/s",
    ),
    (
        "heavy_clay.yaml",
        "test-weeks.csv",
        "with 715 rows over 1 shifts",
        "measured 1.676768 items/s",
    ),
    (
        "heavy_clay_after.yaml",
        "after-weeks.csv",
        "with 1197 rows over 1 shifts",
        "measured 0.955286 items/s",
    ),
];

#[test]
fn every_reality_check_model_validates() {
    let dir = Dir::new();
    for (model, ..) in STRETCHES {
        dir.write(model, &committed(model));
        let outcome = dir.taktsim(&["validate", model, "--format", "json"]);
        assert_eq!(outcome.code, 0, "{model}: {}", outcome.stderr);
        assert_eq!(outcome.json()["valid"], true, "{model}");
    }
}

/// One shift and two seeds keep the test short; the report's numbers come from the
/// whole stretches and 30 seeds. The model cannot vary its planned time off (a
/// break), so that share is not judged and the comparison fails, with exit code 5,
/// as the report says.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn compare_reads_each_stretch_of_the_plant() {
    let dir = Dir::new();
    dir.write("checks.yaml", &committed("heavy_clay.checks.yaml"));
    for (model, data, rows, measured) in STRETCHES {
        dir.write(model, &committed(model));
        dir.write(data, &committed(data));
        let run = dir.taktsim(&[
            "run",
            model,
            "--seed",
            "1..2",
            "--horizon",
            "495min",
            "--no-traces",
            "--format",
            "json",
        ]);
        assert_eq!(run.code, 0, "{model}: {}", run.stderr);
        let id = run.json()["experiment_id"].as_str().unwrap().to_owned();
        let compared = dir.taktsim(&["compare", &id, data, "--checks", "checks.yaml"]);
        assert_eq!(compared.code, 5, "{model}: {}", compared.stderr);
        for expected in [
            rows,
            measured,
            "state_shares(extruder) code 6 (off): simulated 0.050505",
            "not judged: no_spread",
            "rows ignored_code: Extruder state",
            "rows unmapped: Line scrapped",
            "rows after_end: Line good",
        ] {
            assert!(
                compared.stdout.contains(expected),
                "{model}: {expected}\n{}",
                compared.stdout
            );
        }
    }
}
