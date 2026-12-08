//! `taktsim compare` through the real binary (ADR-0036): docs/try-it.md step 14 as a
//! snapshot, and the table of B2, each malformed checks file, table and id with its
//! typed error, field path and exit code.

mod support;

use support::{Dir, repo};

#[allow(clippy::unwrap_used)] // Test helper.
fn try_it(name: &str) -> String {
    std::fs::read_to_string(repo(&["benchmarks", "compare", "try-it", name])).unwrap()
}

/// A folder with step 14's three files.
fn folder() -> Dir {
    let dir = Dir::new();
    for name in ["line.yaml", "line.checks.yaml", "week.csv"] {
        dir.write(name, &try_it(name));
    }
    dir
}

/// Runs `line.yaml` here with `seeds`, giving the experiment id.
#[allow(clippy::unwrap_used)] // Test helper.
fn experiment(dir: &Dir, seeds: &str) -> String {
    let outcome = dir.taktsim(&["run", "line.yaml", "--seed", seeds, "--format", "json"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    outcome.json()["experiment_id"].as_str().unwrap().to_owned()
}

/// The text of step `n` of the try-it page, up to the next step.
#[allow(clippy::unwrap_used)] // Test helper.
fn step_of(page: &str, n: &str) -> String {
    let start = format!("\n## {n}. ");
    page.split(start.as_str())
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap()
        .to_owned()
}

/// Step 18: the plant's reported OEE of the welder differs from the model's while its
/// availability agrees, and the comparison states the ideal time it assumes; with the
/// rated time the page asks for, it passes (ADR-0039 §10). Each line the page shows is
/// one `compare` prints, and the commands are the page's.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn step_18_prints_what_the_page_shows() {
    let page = std::fs::read_to_string(repo(&["docs", "try-it.md"])).unwrap();
    let step = step_of(&page, "18");
    let commands: Vec<&str> = step
        .split("```sh\n")
        .skip(1)
        .filter_map(|block| block.split("```").next())
        .flat_map(str::lines)
        .collect();
    assert_eq!(
        commands,
        [
            "taktsim run line.yaml --seed 1..20",
            "taktsim compare <experiment-id> oee.csv --checks oee.checks.yaml"
        ]
    );
    let blocks: Vec<&str> = step
        .split("```text\n")
        .skip(1)
        .map(|block| block.split("```").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), 2, "{step}");
    let dir = Dir::new();
    for name in ["line.yaml", "oee.csv", "oee.checks.yaml"] {
        dir.write(name, &try_it(name));
    }
    let compare = |dir: &Dir| {
        let id = experiment(dir, "1..20");
        let text = dir.taktsim(&["compare", &id, "oee.csv", "--checks", "oee.checks.yaml"]);
        let json = dir.taktsim(&[
            "compare",
            &id,
            "oee.csv",
            "--checks",
            "oee.checks.yaml",
            "--format",
            "json",
        ]);
        (text, json)
    };
    let (before, json) = compare(&dir);
    assert_eq!(before.code, 5, "{}", before.stderr);
    for shown in blocks[0].lines() {
        assert!(
            before.stdout.lines().any(|l| l == shown),
            "the page shows `{shown}`, compare says:\n{}",
            before.stdout
        );
    }
    assert!(
        before
            .stdout
            .contains("oee(weld) availability: simulated 0.682816, measured 0.683600 share"),
        "{}",
        before.stdout
    );
    let ideal_line =
        "the ideal time of weld is its mean cycle time, so performance is about 1 by construction";
    let words = step.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains(ideal_line), "{step}");
    let assumes = json.json()["error_rate"]["assumes"].clone();
    let assumes = assumes.as_array().unwrap();
    assert!(
        assumes
            .iter()
            .any(|a| a.as_str().unwrap().starts_with(ideal_line)),
        "{assumes:?}"
    );

    let key = "ideal_cycle_time: 40s";
    assert!(step.contains(&format!("`{key}`")) && step.contains("`mttr: 10min`"));
    let rated = try_it("line.yaml").replace("mttr: 10min}", &format!("mttr: 10min, {key}}}"));
    assert_ne!(rated, try_it("line.yaml"));
    dir.write("line.yaml", &rated);
    let (after, _) = compare(&dir);
    assert_eq!(after.code, 0, "{}", after.stderr);
    assert_eq!(
        after.stdout.lines().next(),
        Some(blocks[1].trim_end()),
        "{}",
        after.stdout
    );
}

/// Step 14: the week names the welder's starved share; the model fixed, it passes,
/// with a warning for each value the week cannot show within its threshold.
#[test]
fn the_try_it_week_finds_the_slow_welder() {
    let dir = folder();
    let id = experiment(&dir, "1..10");
    let before = dir.taktsim(&["compare", &id, "week.csv", "--checks", "line.checks.yaml"]);
    assert_eq!(before.code, 5, "{}", before.stderr);
    assert!(
        before
            .stdout
            .contains("state_shares(weld) code 3 (starved): simulated"),
        "{}",
        before.stdout
    );
    insta::assert_snapshot!("compare_try_it_before", dir.masked(&before));

    dir.write(
        "line.yaml",
        &try_it("line.yaml").replace("mean: 45s", "mean: 55s"),
    );
    let id = experiment(&dir, "1..10");
    let after = dir.taktsim(&["compare", &id, "week.csv", "--checks", "line.checks.yaml"]);
    assert_eq!(after.code, 0, "{}", after.stderr);
    assert!(after.stdout.starts_with("passed, but "), "{}", after.stdout);
    assert!(
        after.stderr.contains("warning[compare.not_shown_within]"),
        "{}",
        after.stderr
    );
    insta::assert_snapshot!("compare_try_it_after", dir.masked(&after));

    // The lines the page shows are the lines printed.
    let page = std::fs::read_to_string(repo(&["docs", "try-it.md"])).unwrap();
    let step = page
        .split("## 14. ")
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap();
    let printed = format!("{}{}", before.stdout, after.stdout);
    let shown: Vec<&str> = step
        .lines()
        .filter(|l| {
            [
                "failed:",
                "passed,",
                "  throughput",
                "  state_shares",
                "rows:",
            ]
            .iter()
            .any(|start| l.starts_with(start))
        })
        .collect();
    assert_eq!(shown.len(), 6, "{step}");
    for line in shown {
        assert!(
            printed.lines().any(|l| l == line),
            "the page shows `{line}`:\n{printed}"
        );
    }

    let json = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(json.code, 0);
    let document = json.json();
    assert_eq!(document["format"], "taktsim-comparison/1");
    assert_eq!(document["passed"], true);
    let warnings = json.lines();
    assert_ne!(warnings.len(), 0);
    for line in &warnings {
        assert_eq!(line["kind"], "warning");
        assert_eq!(line["type"], "compare.not_shown_within");
    }
}

/// One row of B2: the files changed, the arguments after `compare`, and what is
/// expected.
struct Case {
    name: &'static str,
    files: &'static [(&'static str, &'static str, &'static str)],
    args: &'static [&'static str],
    error: &'static str,
    path: &'static str,
    exit: i32,
}

/// `{id}` in an argument stands for the experiment's id.
const CASES: &[Case] = &[
    Case {
        name: "a checks file of another format",
        files: &[("line.checks.yaml", "taktsim-checks/1", "taktsim-checks/2")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unsupported_format",
        path: "format",
        exit: 1,
    },
    Case {
        name: "an unknown key",
        files: &[("line.checks.yaml", "periods:", "periodz:")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unknown_field",
        path: "periodz",
        exit: 1,
    },
    Case {
        name: "a metric that cannot be compared",
        files: &[(
            "line.checks.yaml",
            "metric: throughput(sink)",
            "metric: utilization(weld)",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.not_comparable",
        path: "checks[0].metric",
        exit: 1,
    },
    Case {
        name: "an unknown component",
        files: &[(
            "line.checks.yaml",
            "metric: throughput(sink)",
            "metric: throughput(sinq)",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unknown_component",
        path: "checks[0].metric",
        exit: 1,
    },
    Case {
        name: "an unknown state",
        files: &[("line.checks.yaml", "\"2\": idle", "\"2\": asleep")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unknown_state",
        path: "checks[1].states[\"2\"]",
        exit: 1,
    },
    Case {
        name: "states read as events",
        files: &[(
            "line.checks.yaml",
            "signal: state, kind: held",
            "signal: state, kind: events",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.not_allowed",
        path: "checks[1].data.kind",
        exit: 1,
    },
    Case {
        name: "a period shorter than the horizon",
        files: &[("line.checks.yaml", "every: 24h", "every: 1h")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.periods",
        path: "periods.every",
        exit: 1,
    },
    Case {
        name: "an except out of range",
        files: &[("line.checks.yaml", "count: 5}", "count: 5, except: [5]}")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.periods",
        path: "periods.except[0]",
        exit: 1,
    },
    Case {
        name: "no checks file",
        files: &[],
        args: &["{id}", "week.csv", "--checks", "missing.yaml"],
        error: "checks.io",
        path: "--checks",
        exit: 7,
    },
    Case {
        name: "a table with another header",
        files: &[("week.csv", "timestamp,entity", "time,entity")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "observations.unknown_column",
        path: "observations[1].field 1",
        exit: 1,
    },
    Case {
        name: "a timestamp without its offset",
        files: &[(
            "week.csv",
            "2026-03-02T06:00:00+01:00,Weld",
            "2026-03-02T06:00:00,Weld",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "observations.timestamp",
        path: "observations[2].timestamp",
        exit: 1,
    },
    Case {
        name: "no table",
        files: &[],
        args: &["{id}", "missing.csv", "--checks", "line.checks.yaml"],
        error: "observations.io",
        path: "<observations>",
        exit: 7,
    },
    Case {
        name: "a state in a unit of time",
        files: &[(
            "week.csv",
            "2026-03-02T06:00:00+01:00,Weld,state,3,1",
            "2026-03-02T06:00:00+01:00,Weld,state,3,s",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "compare.unit_mismatch",
        path: "observations[2].unit",
        exit: 1,
    },
    Case {
        name: "a state code the checks file does not map",
        files: &[(
            "week.csv",
            "2026-03-02T06:00:00+01:00,Weld,state,3,1",
            "2026-03-02T06:00:00+01:00,Weld,state,9,1",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "compare.unmapped_state",
        path: "observations[2].value",
        exit: 1,
    },
    Case {
        name: "an id that is not one",
        files: &[],
        args: &["exp-123", "week.csv", "--checks", "line.checks.yaml"],
        error: "args.invalid_value",
        path: "<id>",
        exit: 1,
    },
    Case {
        name: "an id not in the store",
        files: &[],
        args: &[
            "exp-0000000000000000000000000000000000000000000000000000000000000000",
            "week.csv",
            "--checks",
            "line.checks.yaml",
        ],
        error: "store.unknown_id",
        path: "<id>",
        exit: 1,
    },
    Case {
        name: "a model without a start",
        files: &[("line.yaml", ", start: \"2026-03-02T06:00:00+01:00\"", "")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "compare.no_start",
        path: "<id>",
        exit: 1,
    },
];

/// B2: every malformed input is refused before anything is compared, with its type,
/// its field path, what was found, what is allowed and an example (a file that cannot
/// be read: its name instead), in text and JSON.
#[test]
fn every_malformed_input_names_its_field() {
    let mut wrong = Vec::new();
    for case in CASES {
        let dir = folder();
        for (file, from, to) in case.files {
            let text = try_it(file);
            assert!(text.contains(from), "{}: {from}", case.name);
            dir.write(file, &text.replacen(from, to, 1));
        }
        let id = experiment(&dir, "1..3");
        let args: Vec<String> = std::iter::once("compare".to_owned())
            .chain(case.args.iter().map(|a| a.replace("{id}", &id)))
            .chain(["--format".to_owned(), "json".to_owned()])
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&args);
        let first = outcome.lines().into_iter().next();
        let got = first.as_ref().map(|line| {
            (
                line["type"].as_str().unwrap_or_default().to_owned(),
                line["path"].as_str().unwrap_or_default().to_owned(),
            )
        });
        let complete = first.as_ref().is_some_and(|line| {
            // A file that cannot be read has no valid value to offer (ADR-0024 §9).
            let keys: &[&str] = if case.exit == 7 {
                &["message", "found", "allowed", "file"]
            } else {
                &["message", "found", "allowed", "example"]
            };
            keys.iter().all(|key| line[*key].as_str().is_some())
        });
        if outcome.code != case.exit
            || !outcome.stdout.is_empty()
            || got != Some((case.error.to_owned(), case.path.to_owned()))
            || !complete
        {
            wrong.push(format!(
                "{}: exit {}, {got:?}\n{}",
                case.name, outcome.code, outcome.stderr
            ));
        }
        let text = dir.taktsim(&args[..args.len() - 2]);
        if !text.stderr.starts_with(&format!("error[{}]", case.error)) {
            wrong.push(format!("{} in text: {}", case.name, text.stderr));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// B2 through the binary: a stored result without its provenance is refused, exit 1,
/// `compare.provenance` at `<id>` (ADR-0036 §10).
#[test]
fn a_result_without_provenance_exits_1() {
    let dir = folder();
    let outcome = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let id = outcome.json()["runs"][0]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = dir
        .path()
        .join(".taktsim")
        .join("runs")
        .join(&id)
        .join("result.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"provenance\":"));
    std::fs::write(
        &path,
        text.replacen("\"provenance\":", "\"provenance_was\":", 1),
    )
    .unwrap();
    let json = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(json.code, 1, "{}", json.stderr);
    assert_eq!(json.stdout, "");
    let line = &json.lines()[0];
    assert_eq!(line["type"], "compare.provenance");
    assert_eq!(line["path"], "<id>");
    for key in ["found", "allowed", "example"] {
        assert!(line[key].as_str().is_some(), "{key}: {}", json.stderr);
    }
}
