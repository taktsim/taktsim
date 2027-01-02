//! `taktsim calibrate` (ADR-0073) through the binary: what a person reads, what an agent
//! gets, the file it writes, and the exit codes.

mod support;

#[path = "../../taktsim-model/tests/support/schema_checker.rs"]
mod schema_checker;

use std::fmt::Write as _;

use schema_checker::Checker;
use support::{Dir, Outcome};
use taktsim_model::Json;

/// One machine that is measured to take 50 s, not 60 s.
const MODEL: &str = "format: \"1.0\"\nmodel: {name: weld, seed: 1}\n\
    # Of the line's book.\n\
    experiment: {type: terminating, horizon: 4h, start: \"2026-03-02T06:00:00Z\"}\n\
    components:\n  - {id: source, type: Source}\n  \
    - id: weld\n    type: Machine\n    \
    cycle_time: {dist: lognormal, mean: 60s, sigma: 0.2}   # guessed\n  \
    - {id: sink, type: Sink}\nflow:\n  - [source, weld, sink]\n";

/// Ten days of four hours: the parts of each quarter of an hour, `low` or one more.
#[allow(clippy::unwrap_used)] // Test helper.
fn parts(days: std::ops::Range<u32>, low: u32) -> String {
    let mut rows = String::new();
    for day in days {
        for quarter in 0..16 {
            let (hour, minute) = (6 + quarter / 4, 15 * (quarter % 4) + 7);
            let count = low + (day * 7 + quarter * 3) % 5 % 2;
            writeln!(
                rows,
                "2026-03-{:02}T{hour:02}:{minute:02}:00Z,Line,good,{count},parts",
                2 + day
            )
            .unwrap();
        }
    }
    rows
}

const HEADER: &str = "timestamp,entity,signal,value,unit\n";

fn checks(values: &str) -> String {
    format!(
        "format: taktsim-checks/1\nperiods: {{every: 24h, count: 10}}\nchecks:\n  \
         - {{metric: throughput(sink), data: {{entity: Line, signal: good, kind: events}}, threshold: {{relative: 10%}}}}\n\
         fit:\n  held_out: 4\n  values:\n{values}"
    )
}

const CYCLE: &str = "    - {value: components.weld.cycle_time, within: [0.5, 2]}\n";

fn dir(rows: &str, values: &str) -> Dir {
    let dir = Dir::new();
    dir.write("line.yaml", MODEL);
    dir.write("weeks.csv", &format!("{HEADER}{rows}"));
    dir.write("line.checks.yaml", &checks(values));
    dir
}

fn calibrate(dir: &Dir, more: &[&str]) -> Outcome {
    let fixed = [
        "calibrate",
        "line.yaml",
        "weeks.csv",
        "--checks",
        "line.checks.yaml",
        "--seed",
        "1..5",
        "--max-seconds",
        "600",
    ];
    dir.taktsim(&[&fixed[..], more].concat())
}

const RUNS: [&str; 2] = ["--max-runs", "1000"];

/// The text, the file with the fitted number in place of the old one, and what one does next.
#[test]
fn the_fitted_model_is_written_and_used() {
    let dir = dir(&parts(0..10, 17), CYCLE);
    let out = ["--max-runs", "1000", "--out", "line.fitted.yaml"];
    let first = calibrate(&dir, &out);
    assert_eq!(first.code, 0, "{}", first.stderr);
    // What a fit says while it runs depends on the time it takes.
    let said = Outcome {
        stderr: String::new(),
        ..first
    };
    insta::assert_snapshot!("calibrate_text", dir.masked(&said));

    let written = std::fs::read_to_string(dir.path().join("line.fitted.yaml")).unwrap();
    let changed: Vec<(&str, &str)> = MODEL
        .lines()
        .zip(written.lines())
        .filter(|(before, after)| before != after)
        .collect();
    let [(_, after)] = changed.as_slice() else {
        panic!("one line changes: {changed:?}");
    };
    assert!(after.ends_with("sigma: 0.2}   # guessed"), "{after}");

    // `run` knows how the model was fitted, and says so without being asked.
    let run = |file: &str, more: &[&str]| {
        let fixed = ["run", file, "--seed", "1..2", "--no-traces"];
        dir.taktsim(&[&fixed[..], more].concat())
    };
    let fitted = run("line.fitted.yaml", &[]);
    assert_eq!(fitted.code, 0);
    assert!(
        fitted
            .stderr
            .contains("progress[run.certificate]: the model is calibrated"),
        "{}",
        fitted.stderr
    );
    // That a model has none is a technical line.
    assert!(!run("line.yaml", &[]).stderr.contains("certificate"));
    assert!(
        run("line.yaml", &["--details"])
            .stderr
            .contains("run.no_certificate")
    );
    let json = run("line.yaml", &["--format", "json"]);
    assert!(!json.stderr.contains("certificate"), "{}", json.stderr);
    let short = run("line.fitted.yaml", &["--format", "json-summary"]);
    assert!(!short.stderr.contains("certificate"), "{}", short.stderr);
    dir.write(
        "line.fitted.yaml",
        &written.replace("sigma: 0.2", "sigma: 0.3"),
    );
    let stale = run("line.fitted.yaml", &[]);
    assert_eq!(stale.code, 0);
    assert!(
        stale.stderr.contains("warning[run.certificate_stale]"),
        "{}",
        stale.stderr
    );
    // Also where nobody reads the other lines.
    let short = run("line.fitted.yaml", &["--format", "json-summary"]);
    assert!(
        short.stderr.contains("run.certificate_stale"),
        "{}",
        short.stderr
    );
    dir.write("line.fitted.yaml", &written);

    // A file is never replaced.
    let again = calibrate(&dir, &out);
    assert_eq!(again.code, 1);
    assert!(again.stderr.contains("calibrate.out"), "{}", again.stderr);

    // The checks file with `fit` judges the written model on the days held out.
    let ran = dir.taktsim(&[
        "run",
        "line.fitted.yaml",
        "--seed",
        "1..40",
        "--format",
        "json",
    ]);
    let experiment = ran.json()["experiment_id"].as_str().unwrap().to_owned();
    let compared = dir.taktsim(&[
        "compare",
        &experiment,
        "weeks.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(compared.code, 0, "{}", compared.stdout);
    assert_eq!(compared.json()["fit_periods"]["held_out"], Json::Integer(4));
}

/// A plant that makes fewer parts than when the model was fitted: the answer says it once, and
/// an agent gets the warning.
#[test]
fn a_drift_is_said_once() {
    let dir = dir(&parts(0..10, 17), CYCLE);
    let out = ["--max-runs", "1000", "--out", "line.fitted.yaml"];
    assert_eq!(calibrate(&dir, &out).code, 0);
    dir.write("line.yaml", "");
    for end in ["yaml", "certificate.json"] {
        let from = dir.path().join(format!("line.fitted.{end}"));
        std::fs::rename(from, dir.path().join(format!("line.{end}"))).unwrap();
    }
    dir.write("weeks.csv", &format!("{HEADER}{}", parts(0..10, 11)));
    let text = calibrate(&dir, &RUNS);
    assert!(
        text.stdout
            .contains("The value of `components.weld.cycle_time` has drifted"),
        "{}",
        text.stdout
    );
    assert!(!text.stderr.contains("drifted"), "{}", text.stderr);
    let json = calibrate(&dir, &[&RUNS[..], &["--format", "json"]].concat());
    assert!(json.stderr.contains("calibrate.drifted"), "{}", json.stderr);
}

/// The document is of the schema that `schema calibration` prints, the same with one thread,
/// and `json-summary` leaves the progress out.
#[test]
fn the_document() {
    let dir = dir(&parts(0..10, 17), CYCLE);
    let json = calibrate(&dir, &[&RUNS[..], &["--format", "json"]].concat());
    assert_eq!(json.code, 0, "{}", json.stderr);
    let schema = dir.taktsim(&["schema", "calibration"]).json();
    assert!(Checker { root: &schema }.valid(&schema, &json.json()));
    let progress = |outcome: &Outcome| {
        outcome
            .lines()
            .iter()
            .filter(|line| line["type"] == "calibrate.runs")
            .count()
    };
    assert!(progress(&json) > 0);

    let one = [&RUNS[..], &["--format", "json-summary", "--threads", "1"]].concat();
    let summary = calibrate(&dir, &one);
    assert_eq!(summary.stdout, json.stdout);
    assert_eq!(progress(&summary), 0);
}

/// The four last days were made by a slower machine: the model is rejected, exit 5.
#[test]
fn a_rejected_model_exits_5() {
    let rows = parts(0..6, 17) + &parts(6..10, 12);
    let outcome = calibrate(&dir(&rows, CYCLE), &RUNS);
    assert_eq!(outcome.code, 5, "{}", outcome.stderr);
    assert!(
        outcome.stdout.starts_with(
            "The model fits the 6 periods it was fitted to, but not the 4 later ones."
        ),
        "{}",
        outcome.stdout
    );
}

/// A budget that ends the search is exit 3, and no file is written.
#[test]
fn a_spent_budget_exits_3() {
    let dir = dir(&parts(0..10, 17), CYCLE);
    let outcome = calibrate(&dir, &["--max-runs", "220", "--out", "line.fitted.yaml"]);
    assert_eq!(outcome.code, 3, "{}", outcome.stderr);
    assert!(
        outcome.stdout.starts_with(
            "No verdict: the search was not done when the runs of `--max-runs` ran out"
        ),
        "{}",
        outcome.stdout
    );
    // Nothing was found out about the value yet, which is no fault of the data.
    assert!(
        outcome.stdout.contains("not known yet"),
        "{}",
        outcome.stdout
    );
    for wrong in ["a guess", "No check reacts"] {
        assert!(!outcome.stdout.contains(wrong), "{}", outcome.stdout);
    }
    assert!(!dir.path().join("line.fitted.yaml").exists());
}

/// Poor data are refused before any run, with the share that is usable.
#[test]
fn poor_data_exit_1() {
    let rows = parts(0..10, 17).replacen("good,18,", "good,,", 12);
    let dir = dir(&rows, CYCLE);
    let outcome = calibrate(&dir, &RUNS);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.stderr.contains("calibrate.data_quality"),
        "{}",
        outcome.stderr
    );
    assert!(dir.store_is_empty());
}

/// An hour and a half without a part passes, since nobody else can say why; the second line
/// names it.
#[test]
fn a_silence_is_named_beside_the_verdict() {
    let rows: String = parts(0..10, 17)
        .lines()
        .filter(|row| {
            !["T07:07", "T07:22", "T07:37", "T07:52", "T08:07"]
                .iter()
                .any(|at| row.starts_with("2026-03-05") && row.contains(at))
        })
        .fold(String::new(), |all, row| all + row + "\n");
    let outcome = calibrate(&dir(&rows, CYCLE), &RUNS);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let second = outcome.stdout.lines().nth(1).unwrap();
    assert!(
        second.starts_with("Only the plant can say whether data are missing: Line good"),
        "{}",
        outcome.stdout
    );
}

/// A model in two files is written as one, and stderr says so, as JSON for an agent and not
/// beside the text, which says it itself.
#[test]
fn a_model_written_anew_is_a_warning() {
    let dir = dir(&parts(0..10, 17), CYCLE);
    let sink = "  - {id: sink, type: Sink}\n";
    dir.write("rest.yaml", &format!("components:\n{sink}"));
    let main = MODEL.replace(sink, "");
    let main = main.replace("components:\n", "include: [rest.yaml]\ncomponents:\n");
    dir.write("line.yaml", &main);
    let out = |file: &str, format: &str| {
        let more = ["--out", file, "--format", format];
        let outcome = calibrate(&dir, &[&RUNS[..], &more].concat());
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        outcome
    };
    let json = out("one.yaml", "json-summary");
    assert!(
        json.stderr.contains("calibrate.written_anew"),
        "{}",
        json.stderr
    );
    let text = out("two.yaml", "text");
    assert!(!text.stderr.contains("written_anew"), "{}", text.stderr);
    assert!(text.stdout.contains("written anew"), "{}", text.stdout);
}
