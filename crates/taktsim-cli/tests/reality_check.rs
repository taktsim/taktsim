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
        "with 773 rows over 1 shift",
        "measured 1.205387 items/s",
    ),
    (
        "heavy_clay.yaml",
        "test-weeks.csv",
        "with 763 rows over 1 shift",
        "measured 1.676768 items/s",
    ),
    (
        "heavy_clay_after.yaml",
        "after-weeks.csv",
        "with 1266 rows over 1 shift",
        "measured 1.016918 items/s",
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
/// break), and one shift gives the plant no spread either, so that share is not
/// judged and the comparison fails, with exit code 5. Over two or more shifts it is
/// judged on the plant's spread (ADR-0042 §4): see the next test.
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
        // Issue #134: the answer says that a value could not be checked, and the row
        // says why, in plain words (ADR-0049).
        assert!(
            compared
                .stdout
                .lines()
                .next()
                .is_some_and(|l| l.contains("1 could not be checked")
                    || l.starts_with("1 of ")
                        && l.ends_with(" could not be checked, so the comparison does not pass.")),
            "{model}: {}",
            compared.stdout
        );
        assert!(
            compared
                .stdout
                .contains("\nCouldn't check\n  extruder   planned time off")
                && compared
                    .stdout
                    .contains("no spread to judge by: run more seeds, or compare more periods"),
            "{model}: {}",
            compared.stdout
        );
        assert!(
            compared.stdout.contains(" rows of the data were not used."),
            "{model}: {}",
            compared.stdout
        );
        // `--details` names each value and row group as the document does.
        let compared = dir.taktsim(&["compare", &id, data, "--checks", "checks.yaml", "--details"]);
        assert_eq!(compared.code, 5, "{model}: {}", compared.stderr);
        for expected in [
            rows,
            measured,
            "state_shares(extruder) code 6 (off): model",
            "couldn't check: no_spread",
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

/// The held-out stretch over its first week (five shifts, 10 to 14 November 2025)
/// and three seeds, short enough for the ordinary test job: the reality check's
/// regression for ADR-0042 (issue #140). The planned time off, which the model holds
/// constant, is judged on the plant's spread (`measured_only`) instead of `no_spread`;
/// the good pieces, which vary far more from day to day than the model's, are judged
/// with both spreads, with the warning `compare.measured_varies_more`. Nothing is
/// left not judged, so the comparison passes. The whole stretch with 30 seeds gives a
/// spread ratio of 3.45, this week 3.62; the test asserts only that it is above 2.5,
/// well above the warning's floor of 1.5. The good pieces' assumption states the error
/// rates of ADR-0043's table for five shifts.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_reality_check_is_judged() {
    let dir = Dir::new();
    dir.write("checks.yaml", &committed("heavy_clay.checks.yaml"));
    dir.write("heavy_clay.yaml", &committed("heavy_clay.yaml"));
    dir.write("test-weeks.csv", &committed("test-weeks.csv"));
    // Monday 07:15 to Friday 15:00, the end of the week's last shift.
    let run = dir.taktsim(&[
        "run",
        "heavy_clay.yaml",
        "--seed",
        "1..3",
        "--horizon",
        "6225min",
        "--no-traces",
        "--format",
        "json",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let id = run.json()["experiment_id"].as_str().unwrap().to_owned();
    let compared = dir.taktsim(&[
        "compare",
        &id,
        "test-weeks.csv",
        "--checks",
        "checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(compared.code, 0, "{}", compared.stderr);
    let document = compared.json();
    assert_eq!(document["passed"], true, "{}", compared.stdout);
    let checks = document["checks"].as_array().unwrap();
    assert_eq!(checks.len(), 5, "{}", compared.stdout);
    for check in checks {
        assert!(
            check["verdict"].as_str().unwrap() != "not_judged",
            "{}",
            compared.stdout
        );
    }
    let good = &checks[0];
    assert_eq!(good["metric"].as_str(), Some("throughput(packed)"));
    assert_eq!(
        good["gap"]["method"].as_str(),
        Some("prediction_both_spreads")
    );
    let ratio = good["gap"]["spread_ratio"].as_f64().unwrap();
    assert!(ratio > 2.5, "spread ratio {ratio}");
    let off = checks
        .iter()
        .find(|c| c["row"]["code"].as_f64() == Some(6.0))
        .unwrap();
    assert_eq!(off["gap"]["method"].as_str(), Some("measured_only"));
    let warned: Vec<&str> = document["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["type"].as_str() == Some("compare.measured_varies_more"))
        .map(|w| w["path"].as_str().unwrap())
        .collect();
    assert_eq!(warned, ["checks[0]", "checks[1]"], "{}", compared.stdout);
    // As text, each warning in plain words, from what fired: the good pieces vary more
    // than the model's; the model holds the planned time off the same in every run.
    let text = dir.taktsim(&["compare", &id, "test-weeks.csv", "--checks", "checks.yaml"]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stderr.is_empty(), "{}", text.stderr);
    assert!(
        text.stdout.contains(
            "packed, parts per hour: the plant's shifts vary more than the model's, so the model may be missing something that varies"
        ),
        "{}",
        text.stdout
    );
    assert!(
        text.stdout.contains(
            "planned time off: the model holds this value the same in every run while the plant's shifts vary"
        ),
        "{}",
        text.stdout
    );
    let assumes = document["error_rate"]["assumes"].as_array().unwrap();
    assert!(
        assumes.iter().filter_map(|a| a.as_str()).any(|a| {
            a.contains("with 5 shifts, measured up to 24 % with neighbouring shifts correlated 0.5 (52 % at 0.8, measured at 9 shifts)")
                && a.contains("if the model's shifts offset each other within a run (work carried from one shift to the next), measured up to 9 % even with independent shifts")
        }),
        "{assumes:?}"
    );
}
