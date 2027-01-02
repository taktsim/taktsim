//! The v0.2 reality check's model and data (`benchmarks/reality-check/`,
//! docs/reality-check-v0.2.md): each model validates, and `compare` reads each
//! stretch of the plant's data against a short run of its model. The v0.3 reality
//! check's (`benchmarks/reality-check/model-factory/`, docs/reality-check-v0.3.md) are at
//! the end.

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
            a.contains("with 5 shifts, measured up to 26 % with neighbouring shifts correlated 0.5 and 54 % at 0.8")
                && a.contains("if the model's shifts offset each other within a run (work carried from one shift to the next), measured up to 11 % even with independent shifts (lag-1 correlation −0.5; 18 % at −0.8)")
        }),
        "{assumes:?}"
    );
}

/// The four runs of the model factory, with the number of jobs in each one's order list
/// and the jobs that reached the review.
const FACTORY_RUNS: [(&str, usize, usize); 4] = [
    ("fit-1", 32, 25),
    ("fit-2", 34, 28),
    ("test-1", 35, 26),
    ("test-2", 37, 17),
];

/// Ten seeds keep the test short (five gave every run of `test-2` the same count of jobs,
/// so no spread to judge by); the report's numbers come from 100. Every job of the
/// order list gets a time, and on the runs the model was not fitted on, the median error
/// against the log stays under four minutes (3.2 and 1.6 in the report).
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_model_factory_is_compared_with_each_of_its_runs() {
    let dir = Dir::new();
    let file = |name: &str| {
        std::fs::read_to_string(repo(&[
            "benchmarks",
            "reality-check",
            "model-factory",
            name,
        ]))
        .unwrap()
    };
    dir.write("checks.yaml", &file("factory.checks.yaml"));
    for (name, jobs, reviewed) in FACTORY_RUNS {
        let model = format!("factory-{name}.yaml");
        let data = format!("observed-{name}.csv");
        for committed in [&model, &data, &format!("orders-{name}.csv")] {
            dir.write(committed, &file(committed));
        }
        let run = dir.taktsim(&["run", &model, "--seed", "1..10", "--format", "json"]);
        assert_eq!(run.code, 0, "{model}: {}", run.stderr);
        let result = run.json();
        let completion = result["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"].as_str() == Some("order_completion()"))
            .unwrap()["values"]
            .as_array()
            .unwrap();
        let log = file(&format!("jobs-{name}.csv"));
        assert_eq!(log.lines().count() - 1, jobs, "{name}");
        let mut errors: Vec<f64> = log
            .lines()
            .skip(1)
            .filter_map(|line| {
                let cells: Vec<&str> = line.split(',').collect();
                let measured: f64 = cells[3].parse().ok()?;
                let simulated = completion
                    .iter()
                    .find(|v| v["labels"]["order"].as_str() == Some(cells[0]))
                    .unwrap()["value"]
                    .as_f64()
                    .unwrap();
                Some((simulated - measured).abs())
            })
            .collect();
        assert_eq!(errors.len(), reviewed, "{name}");
        errors.sort_by(f64::total_cmp);
        assert!(errors[errors.len() / 2] < 240.0, "{name}: {errors:?}");

        let id = result["experiment_id"].as_str().unwrap();
        let compared = dir.taktsim(&[
            "compare",
            id,
            &data,
            "--checks",
            "checks.yaml",
            "--format",
            "json",
        ]);
        let document = compared.json();
        let checks = document["checks"].as_array().unwrap();
        assert_eq!(checks.len(), 11, "{name}: {}", compared.stdout);
        assert!(
            checks
                .iter()
                .all(|c| c["verdict"].as_str() != Some("not_judged")),
            "{name}: {}",
            compared.stdout
        );
    }
}

/// The order list of the v0.3 reality check, whose times were compared by hand before
/// `compare` could (docs/reality-check-v0.3.md, sections 6 and 7): for every job that
/// reached the review, `compare` gives the gap that the run's document and the log's
/// `jobs-*.csv` give, and it names the jobs that never did. In `fit-1`, where one job was 23
/// minutes later than the model says, it finds the model wrong; on a run that was not
/// fitted it does not. 20 seeds are enough for a verdict; the report's numbers come from 100.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_times_of_the_model_factorys_jobs_are_those_compared_by_hand() {
    let dir = Dir::new();
    dir.write(
        "checks.yaml",
        &committed("model-factory/factory-orders.checks.yaml"),
    );
    for (name, jobs, reviewed) in FACTORY_RUNS {
        let model = format!("factory-{name}.yaml");
        let data = format!("finished-{name}.csv");
        for file in [&model, &data, &format!("orders-{name}.csv")] {
            dir.write(file, &committed(&format!("model-factory/{file}")));
        }
        let run = dir.taktsim(&["run", &model, "--seed", "1..20", "--format", "json"]);
        assert_eq!(run.code, 0, "{model}: {}", run.stderr);
        let result = run.json();
        let metrics = result["metrics"].as_array().unwrap();
        let completion = metrics
            .iter()
            .find(|m| m["name"].as_str() == Some("order_completion()"));
        let completion = completion.unwrap()["values"].as_array().unwrap();
        // By hand: the model's mean less the log's seconds, job by job.
        let log = committed(&format!("model-factory/jobs-{name}.csv"));
        let mut by_hand = std::collections::BTreeMap::new();
        for line in log.lines().skip(1) {
            let cells: Vec<&str> = line.split(',').collect();
            let Ok(measured) = cells[3].parse::<f64>() else {
                continue;
            };
            let of_the_job = |v: &&taktsim_model::Json| v["labels"]["order"] == cells[0];
            let simulated = completion.iter().find(of_the_job).unwrap()["value"].as_f64();
            by_hand.insert(format!("order={}", cells[0]), simulated.unwrap() - measured);
        }
        assert_eq!(by_hand.len(), reviewed, "{name}");

        let id = result["experiment_id"].as_str().unwrap();
        let args = ["compare", id, &data, "--checks", "checks.yaml"];
        let compared = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
        let document = compared.json();
        let checks = document["checks"].as_array().unwrap();
        assert_eq!(checks.len(), reviewed, "{name}");
        for check in checks {
            let job = check["row"]["label"].as_str().unwrap();
            let gap = check["gap"]["value"].as_f64().unwrap();
            assert!((gap - by_hand[job]).abs() < 1e-6, "{name} {job}: {gap}");
            // Judged exactly when at least half of the runs finish the job.
            let runs = check["simulated"]["values"].as_array().unwrap();
            let finished = runs.iter().filter_map(taktsim_model::Json::as_f64).count();
            let judged = check["verdict"] != "not_judged";
            assert_eq!(judged, finished * 2 >= runs.len(), "{name} {job}");
        }
        let never = document["orders_not_compared"].as_array().unwrap();
        assert_eq!(never.len(), jobs - reviewed, "{name}");
        assert!(document["unused"].as_array().unwrap().is_empty(), "{name}");
        let differs = document["counts"]["differs"].as_f64().unwrap();
        assert_eq!(differs > 0.0, name == "fit-1", "{name}: {differs}");
    }
}

/// The two models with stops by reason (`benchmarks/reality-check/stops/`,
/// docs/reality-check-v0.5.md): each reads its plant's list, checks every kind it names,
/// and lists the reasons that no check names. Few seeds keep the test short; the
/// report's numbers come from 100.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_stops_of_two_plants_are_compared_by_reason() {
    for (name, seeds, checks, unused) in [
        ("packaging", "1..20", 8, "A_004"),
        ("brick", "1..4", 10, "MATERIAL CHANGEOVER"),
    ] {
        let dir = Dir::new();
        for committed in ["yaml", "checks.yaml"].map(|end| format!("{name}.{end}")) {
            dir.write(&committed, &stops_file(&committed));
        }
        dir.write("list.csv", &stops_file(&format!("{name}-test.csv")));
        let model = format!("{name}.yaml");
        let run = dir.taktsim(&[
            "run",
            &model,
            "--seed",
            seeds,
            "--no-traces",
            "--format",
            "json",
        ]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let id = run.json()["experiment_id"].as_str().unwrap().to_owned();
        let file = format!("{name}.checks.yaml");
        let compared = dir.taktsim(&[
            "compare", &id, "list.csv", "--checks", &file, "--format", "json",
        ]);
        let document = compared.json();
        let all = document["checks"].as_array().unwrap();
        assert_eq!(all.len(), checks, "{}", compared.stdout);
        for check in all {
            let row = check["row"]["label"].as_str();
            assert!(row.unwrap().starts_with("stop="), "{check}");
            assert!(
                check["measured"]["value"].as_f64().unwrap() > 0.0,
                "{check}"
            );
        }
        assert!(document["unused"].to_string().contains(unused), "{name}");
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn stops_file(name: &str) -> String {
    std::fs::read_to_string(repo(&["benchmarks", "reality-check", "stops", name])).unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn fit_file(name: &str) -> String {
    std::fs::read_to_string(repo(&["benchmarks", "reality-check", "fit", name])).unwrap()
}

/// The two plants that `calibrate` fits (`benchmarks/reality-check/fit/`,
/// docs/reality-check-v0.6.md): their data are good enough, and the packaging machine is
/// fitted, here with five seeds. The brick plant takes a quarter of an hour, so the report has
/// its verdict.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn two_plants_are_fitted_to_their_logs() {
    let dir = Dir::new();
    for name in ["packaging", "brick"] {
        let (model, data, checks) = (
            format!("{name}.yaml"),
            format!("{name}-weeks.csv"),
            format!("{name}.checks.yaml"),
        );
        for file in [&model, &data, &checks] {
            dir.write(file, &fit_file(file));
        }
        let checked = dir.taktsim(&["check-data", &model, &data, "--checks", &checks]);
        assert_eq!(checked.code, 0, "{}", checked.stdout);
    }
    let fitted = dir.taktsim(&[
        "calibrate",
        "packaging.yaml",
        "packaging-weeks.csv",
        "--checks",
        "packaging.checks.yaml",
        "--seed",
        "1..5",
        "--max-runs",
        "2000",
        "--max-seconds",
        "600",
        "--format",
        "json",
    ]);
    assert_eq!(fitted.code, 0, "{}", fitted.stderr);
    let document = fitted.json();
    assert_eq!(
        document["verdict"].as_str(),
        Some("partially_calibrated"),
        "{}",
        document["reason"]
    );
    let values = document["values"].as_array().unwrap();
    assert_eq!(values.len(), 12);
    assert!(values.iter().all(|value| value["told"] == true));
    // Ten stretches of a busy machine: the model meets them to a tenth of a standard error.
    assert!(document["score_before"].as_f64().unwrap() > 5.0);
    assert!(document["score_after"].as_f64().unwrap() < 0.1);
}
