//! `taktsim what-if` and `--set` through the real binary (ADR-0038): the Try it pages'
//! what-ifs followed as a reader does (the main tour's bigger buffer and explore more's
//! variants as snapshots, its planned stop and its every-value what-if), and the table
//! of B2, each malformed invocation with its typed error, argument and exit code (§12).

mod support;

use support::pages::{Page, read, walk};
use support::{Dir, Outcome, parse_yaml, repo};

/// The tour's first line, `benchmarks/try-it/first-line/line.yaml`.
fn line() -> String {
    read(&repo(&["benchmarks", "try-it", "first-line", "line.yaml"]))
}

/// Tour step 6, run from the page's own commands: `run`, `run --set` and `what-if`
/// with a metric and a target print the lines it shows (the walk checks them), and
/// the what-if is pinned whole, plain and with `--details` (ADR-0049). The answer
/// comes first; `--details` adds the technical lines and changes nothing of the JSON,
/// on stdout or stderr.
#[test]
fn tour_6_a_bigger_buffer() {
    let walk = walk(&Page::Tour.step(6));
    assert_eq!(walk.experiments.len(), 2);
    assert_ne!(walk.experiments[0], walk.experiments[1]);
    let outcome = walk.output("taktsim what-if ");
    assert_eq!(outcome.stderr, "");
    assert!(
        outcome.stdout.starts_with(
            "Higher with the change: sink parts per hour, 54.6 → 56.8, by 2.2 ± 0.5.\n"
        ),
        "{}",
        outcome.stdout
    );
    insta::assert_snapshot!("what_if_step_16", walk.dir.masked(outcome));
    let (first, second) = (&walk.experiments[0], &walk.experiments[1]);
    let asked = [
        "what-if",
        first,
        second,
        "--metric",
        "throughput(sink)",
        "--target",
        "delivered(sink) >= 450 parts",
    ];
    let details = walk.ok(&[&asked[..], &["--details"]].concat());
    assert_eq!(details.stderr, "");
    assert!(
        details
            .stdout
            .starts_with(&outcome.stdout[..outcome.stdout.rfind("\n\nEach value").unwrap()])
    );
    insta::assert_snapshot!("what_if_step_16_details", walk.dir.masked(&details));
    let json = walk.ok(&[&asked[..], &["--format", "json"]].concat());
    let json_details = walk.ok(&[&asked[..], &["--format", "json", "--details"]].concat());
    assert_eq!(json.stdout, json_details.stdout);
    assert_eq!(json.stderr, json_details.stderr);
    assert_eq!(json.json()["format"], "taktsim-what-if/1");
}

/// Explore more, step 9, run from the page's own commands: without `--metric` every
/// main value is judged at the level it states; other seeds are not paired and the
/// interval is the one it says; a prefix of the seeds pairs on those; and
/// `validate --set` returns a model that runs as the same experiment.
#[test]
#[allow(clippy::unwrap_used)]
fn more_9_more_from_a_what_if() {
    let step = Page::More.step(9);
    let walk = walk(&step);
    let (first, second) = (&walk.experiments[0], &walk.experiments[1]);
    let every = walk.output("taktsim what-if <first-id> <second-id>");
    let held = "With several values judged at once, each verdict, and each range, is stricter, so that all hold together 95 % sure, for this one comparison of two runs";
    assert!(every.stdout.contains(held), "{}", every.stdout);
    assert!(
        step.prose()
            .contains("for all of them to hold together at 95 %")
    );
    // The opening count is what the view lists: the values that read the same in the
    // same words, said once, are counted once.
    let opening = every.stdout.lines().next().unwrap();
    let listed = every
        .stdout
        .lines()
        .filter(|l| {
            l.starts_with("Higher ") || l.starts_with("Lower ") || l.starts_with("No significant ")
        })
        .count();
    let same = every
        .stdout
        .lines()
        .find_map(|l| l.strip_prefix("The same in every pair of runs: "))
        .map_or(0, |names| names.split(", ").count());
    assert_eq!(
        opening,
        format!(
            "Of {} values: 8 higher with the change, 5 lower, 3 with no significant difference and {same} the same in every pair of runs.",
            listed + same
        )
    );
    assert!(step.prose().contains("each verdict's own level, 99.7222 %"));
    // PR #120's review, in the details: what each "no significant difference" could
    // hide, why a ± that leaves out 0 can stand beside it, the rows not judged, and the
    // sharper question.
    let details = walk.ok(&["what-if", first, second, "--details"]);
    for said in [
        "; ask about one with --metric for a sharper verdict.",
        "a ± that leaves out 0 can still be no significant difference.",
        "wip(): no significant difference: the true difference lies between ",
        " items (99.7222 %, 18 values at once)",
        "not counted among the values judged: setup_share(cut) (the same in every pair), \
         setup_share(weld) (the same in every pair), \
         state_shares(cut)[resource=cut,state=starved] (the same in every pair), ",
        "18 values judged, each verdict at 99.7222 % so that all hold together at 95 %",
    ] {
        assert!(details.stdout.contains(said), "{said}:\n{}", details.stdout);
    }

    // Other seeds: not paired, and the interval the page gives.
    let unpaired = walk.output("taktsim what-if <first-id> <third-id>");
    assert!(
        unpaired
            .stdout
            .contains("The two have no seed in common, so their runs could not be paired"),
        "{}",
        unpaired.stdout
    );
    assert!(step.prose().contains("from ± 0.5 to ± 1.1"));

    // A prefix: the differences over the paired seeds, the means over each side's own.
    let fourth = walk.ok(&[
        "run",
        "line.yaml",
        "--seed",
        "1..10",
        "--set",
        "components.buffer.capacity=40 parts",
        "--format",
        "json",
    ]);
    let fourth = fourth.json()["experiment_id"].as_str().unwrap().to_owned();
    let prefix = walk.ok(&["what-if", first, &fourth, "--metric", "throughput(sink)"]);
    assert!(
        prefix
            .stdout
            .contains("Each difference is over the 10 seeds both ran; each side's own value is over all its runs (20 and 10).\n"),
        "{}",
        prefix.stdout
    );

    // The new version as a file: the same experiment.
    let validated = walk.output("taktsim validate line.yaml --set").json();
    assert_eq!(validated["valid"], true);
    walk.dir
        .write("bigger.json", &validated["model"].to_string());
    let again = walk.ok(&["run", "bigger.json", "--seed", "1..20", "--format", "json"]);
    assert_eq!(again.json()["experiment_id"], second.as_str());
}

/// Explore more, step 8 (ADR-0041 §5), run from the page's own commands: `shifts.yaml`,
/// whose cleaning counts as a loss, against `shifts-downtime.yaml`, which counts it as
/// planned downtime. The loss puts the machines in `stopped`; the what-if prints the
/// lines the page shows, with the whole `pattern` as its one change; the throughput is
/// the same in every pair; and the whole `pattern` set with `--set`, as the page says,
/// gives the copy's experiment (ADR-0038 §7).
#[test]
#[allow(clippy::unwrap_used)]
fn more_8_two_ways_to_count_a_planned_stop() {
    let step = Page::More.step(8);
    let walk = walk(&step);
    let first_run = walk.output("taktsim run shifts.yaml");
    // In plain words, the calendar and the machines are both in a planned stop; the
    // details keep the calendar's `planned_stop` and the machines' `stopped`.
    assert!(
        first_run.stdout.contains(" · in a planned stop "),
        "{}",
        first_run.stdout
    );
    let details = walk.ok(&["run", "shifts.yaml", "--seed", "1..20", "--details"]);
    for column in ["planned_stop", "stopped"] {
        assert!(
            details.stdout.contains(column),
            "{column}:\n{}",
            details.stdout
        );
    }
    let (first, second) = (&walk.experiments[0], &walk.experiments[1]);
    let outcome = walk.output("taktsim what-if ");
    assert_eq!(outcome.stderr, "");
    assert!(
        step.prose()
            .contains("costs `weld` 1.6 points of availability")
    );
    assert!(
        outcome
            .stdout
            .contains("The change: two-shift pattern, changed (--details shows how).\n"),
        "{}",
        outcome.stdout
    );
    let details = walk.ok(&[
        "what-if",
        first,
        second,
        "--metric",
        "oee(weld)[factor=availability]",
        "--details",
    ]);
    assert!(
        details
            .stdout
            .contains("1 change: components.two-shift.pattern "),
        "{}",
        details.stdout
    );

    // The same line both ways: the throughput is the same in every pair.
    let throughput = walk.ok(&["what-if", first, second, "--metric", "throughput(sink)"]);
    assert!(
        throughput
            .stdout
            .starts_with("The same in every pair of runs: sink parts per hour, 26.8.\n"),
        "{}",
        throughput.stdout
    );

    // One stop changed with `--set`, by setting the calendar's whole `pattern`.
    let downtime = read(&repo(&[
        "benchmarks",
        "try-it",
        "shifts",
        "shifts-downtime.yaml",
    ]));
    let pattern = parse_yaml(&downtime)["components"][0]["pattern"].to_string();
    let set = format!("components.two-shift.pattern={pattern}");
    let ran = walk.ok(&[
        "run",
        "shifts.yaml",
        "--seed",
        "1..20",
        "--set",
        &set,
        "--format",
        "json",
    ]);
    assert_eq!(ran.json()["experiment_id"], second.as_str());
}

/// Explore more, step 5: `even.yaml` against `shares.yaml`, twenty seeds each, paired;
/// each run prints the rows the page shows for it (the walk checks them), and the
/// what-if lists both changes, the setup share lower, pinned whole. Counts in place of
/// an order are refused.
#[test]
fn more_5_variants_in_a_planned_order() {
    let walk = walk(&Page::More.step(5));
    assert_eq!(walk.experiments.len(), 3);
    let outcome = walk.output("taktsim what-if ");
    assert_eq!(outcome.stderr, "");
    assert!(
        outcome
            .stdout
            .contains("\n2 changes, and a difference may come from any of them: "),
        "{}",
        outcome.stdout
    );
    insta::assert_snapshot!("what_if_step_10", walk.dir.masked(outcome));
    let counts = walk.output("taktsim validate even.yaml");
    assert!(
        counts
            .stderr
            .contains("error[model.wrong_type] components[0].sequence: "),
        "{}",
        counts.stderr
    );
}

/// One row of B2: the command, `{base}` and `{other}` standing for two stored
/// experiments of step 2's line, and what is expected.
struct Case {
    name: &'static str,
    args: &'static [&'static str],
    error: &'static str,
    path: &'static str,
}

/// ADR-0038 §12's B2 list, every row exit 1.
const CASES: &[Case] = &[
    Case {
        name: "one id and no target",
        args: &["what-if", "{base}"],
        error: "args.nothing_asked",
        path: "<OTHER>",
    },
    Case {
        name: "--metric without <OTHER>",
        args: &[
            "what-if",
            "{base}",
            "--metric",
            "throughput(sink)",
            "--target",
            "delivered(sink) >= 450 parts",
        ],
        error: "args.metric_without_other",
        path: "--metric[0]",
    },
    Case {
        name: "a selector with an unclosed bracket",
        args: &[
            "what-if",
            "{base}",
            "{other}",
            "--metric",
            "throughput(sink)",
            "--metric",
            "state_shares(weld)[state=busy",
        ],
        error: "what_if.metric_syntax",
        path: "--metric[1]",
    },
    Case {
        name: "an unknown metric",
        args: &[
            "what-if",
            "{base}",
            "{other}",
            "--metric",
            "throughput(snk)",
        ],
        error: "what_if.unknown_metric",
        path: "--metric[0]",
    },
    Case {
        name: "an unknown label value",
        args: &[
            "what-if",
            "{base}",
            "{other}",
            "--metric",
            "state_shares(weld)[state=bsy]",
        ],
        error: "what_if.unknown_metric",
        path: "--metric[0]",
    },
    Case {
        name: "a target with >",
        args: &[
            "what-if",
            "{base}",
            "--target",
            "delivered(sink) > 449 parts",
        ],
        error: "what_if.target_syntax",
        path: "--target[0]",
    },
    Case {
        name: "a target matching six rows",
        args: &["what-if", "{base}", "--target", "state_shares(weld) <= 10%"],
        error: "what_if.target_rows",
        path: "--target[0]",
    },
    Case {
        name: "a target in seconds on a throughput",
        args: &["what-if", "{base}", "--target", "throughput(sink) >= 4s"],
        error: "what_if.target_unit",
        path: "--target[0]",
    },
    Case {
        name: "an unknown id",
        args: &[
            "what-if",
            "{base}",
            "exp-0000000000000000000000000000000000000000000000000000000000000000",
        ],
        error: "store.unknown_id",
        path: "<OTHER>",
    },
    Case {
        name: "run --set without =",
        args: &["run", "line.yaml", "--set", "components.buffer.capacity"],
        error: "set.syntax",
        path: "--set[0]",
    },
    Case {
        name: "run --set flow.0",
        args: &["run", "line.yaml", "--set", "flow.0=x"],
        error: "set.not_settable",
        path: "--set[0]",
    },
    Case {
        name: "run --set on an unknown component",
        args: &[
            "run",
            "line.yaml",
            "--set",
            "components.press.capacity=3 parts",
        ],
        error: "set.unknown_component",
        path: "--set[0]",
    },
    Case {
        name: "run --set .mean on a constant",
        args: &[
            "run",
            "line.yaml",
            "--set",
            "components.cut.cycle_time.mean=3s",
        ],
        error: "set.not_a_mapping",
        path: "--set[0]",
    },
    Case {
        name: "run --set the same path twice",
        args: &[
            "run",
            "line.yaml",
            "--set",
            "experiment.horizon=1h",
            "--set",
            "experiment.horizon=2h",
        ],
        error: "set.overlap",
        path: "--set[1]",
    },
    Case {
        name: "run --horizon with --set experiment.horizon",
        args: &[
            "run",
            "line.yaml",
            "--horizon",
            "1h",
            "--set",
            "experiment.horizon=1h",
        ],
        error: "set.overlap",
        path: "--set[0]",
    },
    Case {
        name: "validate --set without =",
        args: &[
            "validate",
            "line.yaml",
            "--set",
            "components.buffer.capacity",
        ],
        error: "set.syntax",
        path: "--set[0]",
    },
    Case {
        name: "render --set on an unknown component",
        args: &[
            "render",
            "line.yaml",
            "--set",
            "components.press.capacity=3 parts",
        ],
        error: "set.unknown_component",
        path: "--set[0]",
    },
];

/// A folder with step 2's line and two experiments of it, the second with a bigger
/// buffer, both on seeds 1 and 2.
#[allow(clippy::unwrap_used)] // Test helper.
fn two_experiments() -> (Dir, String, String) {
    let dir = Dir::new();
    dir.write("line.yaml", &line());
    let mut ids = Vec::new();
    for sets in [&[][..], &["--set", "components.buffer.capacity=40 parts"]] {
        let mut args = vec!["run", "line.yaml", "--seed", "1..2", "--format", "json"];
        args.extend_from_slice(sets);
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        ids.push(outcome.json()["experiment_id"].as_str().unwrap().to_owned());
    }
    let other = ids.pop().unwrap();
    (dir, ids.pop().unwrap(), other)
}

/// The first JSON line of `outcome`'s stderr, if it is a complete error: its type, path
/// and whether it has the message, found, allowed and example.
fn first_error(outcome: &Outcome) -> Option<(String, String, bool)> {
    let line = outcome.lines().into_iter().next()?;
    let complete = ["message", "found", "allowed", "example"]
        .iter()
        .all(|key| line[*key].as_str().is_some());
    Some((
        line["type"].as_str().unwrap_or_default().to_owned(),
        line["path"].as_str().unwrap_or_default().to_owned(),
        complete,
    ))
}

/// B2: every malformed invocation is refused with exit 1 and nothing on stdout (for
/// `validate`, its invalid report), its type, its argument as the path, what was found, what is allowed and an example, in
/// JSON and in text. Of two overrides that overlap one must go, so no value is an
/// example (ADR-0052 §3).
#[test]
#[allow(clippy::unwrap_used)]
fn every_malformed_invocation_names_its_argument() {
    let (dir, base, other) = two_experiments();
    let mut wrong = Vec::new();
    for case in CASES {
        let mut args: Vec<String> = case
            .args
            .iter()
            .map(|a| a.replace("{base}", &base).replace("{other}", &other))
            .collect();
        let text = dir.taktsim(&args.iter().map(String::as_str).collect::<Vec<_>>());
        args.extend(["--format".to_owned(), "json".to_owned()]);
        let outcome = dir.taktsim(&args.iter().map(String::as_str).collect::<Vec<_>>());
        let got = first_error(&outcome);
        // `validate` reports on stdout whatever it refuses (ADR-0024 §9).
        let stdout_right = if case.args[0] == "validate" {
            outcome.json()["valid"] == false
        } else {
            outcome.stdout.is_empty()
        };
        if outcome.code != 1
            || !stdout_right
            || got
                != Some((
                    case.error.to_owned(),
                    case.path.to_owned(),
                    case.error != "set.overlap",
                ))
        {
            wrong.push(format!(
                "{}: exit {}, {got:?}\n{}",
                case.name, outcome.code, outcome.stderr
            ));
        }
        if text.code != 1 || !text.stderr.starts_with(&format!("error[{}]", case.error)) {
            wrong.push(format!("{} in text: {}", case.name, text.stderr));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// B2: a value the model refuses gives the loader's error, with `--set[0]` as its file
/// and the path inside the model (ADR-0038 §7), exit 1.
#[test]
fn a_value_the_model_refuses_names_its_override_as_the_file() {
    let (dir, _, _) = two_experiments();
    let outcome = dir.taktsim(&[
        "run",
        "line.yaml",
        "--set",
        "components.buffer.capacity=-3 parts",
        "--format",
        "json",
    ]);
    assert_eq!(outcome.code, 1, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "");
    let line = &outcome.lines()[0];
    assert_eq!(line["type"], "model.unit");
    assert_eq!(line["file"], "--set[0]");
    assert_eq!(line["path"], "components[2].capacity");
    assert_eq!(line["found"], "-3 parts");
}

/// B2: a stored result edited by `edit` is refused at `<OTHER>` with `error`, exit 1.
#[allow(clippy::unwrap_used)] // Test helper.
fn refused_after_editing(from: &str, to: &str, error: &str) {
    let (dir, base, other) = two_experiments();
    let path = dir
        .path()
        .join(".taktsim")
        .join("experiments")
        .join(&other)
        .join("result.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{from}");
    std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
    let outcome = dir.taktsim(&[
        "what-if",
        &base,
        &other,
        "--metric",
        "throughput(sink)",
        "--format",
        "json",
    ]);
    assert_eq!(outcome.code, 1, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "");
    assert_eq!(
        first_error(&outcome),
        Some((error.to_owned(), "<OTHER>".to_owned(), true)),
        "{}",
        outcome.stderr
    );
}

/// B2: a stored result without its provenance (ADR-0038 §11).
#[test]
fn a_result_without_provenance_is_refused() {
    refused_after_editing(
        "\"provenance\":",
        "\"provenance_was\":",
        "what_if.provenance",
    );
}

/// B2: an experiment document without `per_replication` (ADR-0038 §11).
#[test]
fn an_experiment_without_per_replication_is_refused() {
    refused_after_editing(
        "\"per_replication\":",
        "\"per_replication_was\":",
        "what_if.no_replication_values",
    );
}

/// §12: a value that cannot be judged is in the document, exit 0, with one warning line
/// on stderr naming the fix; as text, the view says it with the fix, and stderr is empty
/// (ADR-0049 §5).
#[test]
#[allow(clippy::unwrap_used)]
fn a_value_not_judged_warns_and_exits_0() {
    let dir = Dir::new();
    dir.write("line.yaml", &line());
    let mut ids = Vec::new();
    for seed in ["1", "2"] {
        let outcome = dir.taktsim(&["run", "line.yaml", "--seed", seed, "--format", "json"]);
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        ids.push(
            outcome.json()["runs"][0]["run_id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let (base, other) = (&ids[0], &ids[1]);
    let outcome = dir.taktsim(&[
        "what-if",
        base,
        other,
        "--metric",
        "throughput(sink)",
        "--format",
        "json",
    ]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.json()["format"], "taktsim-what-if/1");
    let warnings = outcome.lines();
    assert_eq!(warnings.len(), 1, "{}", outcome.stderr);
    assert_eq!(warnings[0]["kind"], "warning");
    assert_eq!(warnings[0]["type"], "what_if.not_judged");
    // As text, the view says it, with the fix, and stderr is empty.
    let text = dir.taktsim(&["what-if", base, other, "--metric", "throughput(sink)"]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert_eq!(text.stderr, "");
    assert!(
        text.stdout.starts_with("Not judged: sink parts per hour, ")
            && text.stdout.contains(": one side is a single run, so how much it varies is unknown; run both with the same --seed list of at least 2 seeds.\n"),
        "{}",
        text.stdout
    );
}

/// Runs mm3 with these seeds and arguments in `dir`: the experiment's id.
#[allow(clippy::unwrap_used)] // Test helper.
fn mm3_experiment(dir: &Dir, args: &[&str]) -> String {
    let mut all = vec!["run", "mm3.yaml", "--seed", "1..3", "--format", "json"];
    all.extend_from_slice(args);
    let outcome = dir.taktsim(&all);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    outcome.json()["experiment_id"].as_str().unwrap().to_owned()
}

/// PR #120's fix (ADR-0038 §3 as amended): two paired steady-state experiments are
/// compared over one window, and the details say which, and why; without the earlier
/// side's traces the plain view says that the window could not be applied, with the
/// fix, and so does the warning, on stderr only with `--format json` (ADR-0049 §5);
/// the exit is still 0.
#[test]
#[allow(clippy::unwrap_used)]
fn different_warm_ups_are_said_in_the_text() {
    let throughput = |dir: &Dir, early: &str, late: &str, extra: &[&str]| {
        let asked = ["what-if", early, late, "--metric", "throughput(sink)"];
        dir.taktsim(&[&asked[..], extra].concat())
    };
    let dir = Dir::new();
    dir.write(
        "mm3.yaml",
        &std::fs::read_to_string(repo(&["benchmarks", "models", "mm3_rho50.yaml"])).unwrap(),
    );
    let early = mm3_experiment(&dir, &["--set", "experiment.warm_up=1min"]);
    let late = mm3_experiment(&dir, &["--set", "experiment.warm_up=5min"]);
    let outcome = throughput(&dir, &early, &late, &["--details"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "differences over one window from 5min, the later warm-up (base 1min, other 5min), and no earlier than a tenth of the horizon (5min): the base's paired runs were folded again from their traces; each side's value is over its own window\n"
        ),
        "{}",
        outcome.stdout
    );
    let plain = throughput(&dir, &early, &late, &[]);
    assert!(
        plain.stdout.contains(
            "\nThe two count from different warm-ups (1 min and 5 min), so each difference is over one window, from 5 min, where both count: a change of warm-up alone changes no difference. Each side's own value is over its own warm-up.\n"
        ),
        "{}",
        plain.stdout
    );
    let json = dir.taktsim(&["what-if", &early, &late, "--format", "json"]);
    assert_eq!(json.json()["pairing"]["window"]["from"], "5min");
    assert_eq!(json.json()["pairing"]["window"]["refolded"][0], "base");

    let bare = Dir::new();
    bare.write(
        "mm3.yaml",
        &std::fs::read_to_string(repo(&["benchmarks", "models", "mm3_rho50.yaml"])).unwrap(),
    );
    let early = mm3_experiment(&bare, &["--set", "experiment.warm_up=1min", "--no-traces"]);
    let late = mm3_experiment(&bare, &["--set", "experiment.warm_up=5min", "--no-traces"]);
    let outcome = throughput(&bare, &early, &late, &[]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "The two count from different warm-ups (1min and 5min), and a run kept no trace to count both from 5min, so each difference also holds what each side had inside at its own start: its verdict is less sure than it says. Give both a warm-up of at least 5min: --set experiment.warm_up=5min\n"
        ),
        "{}",
        outcome.stdout
    );
    assert_eq!(outcome.stderr, "");
    let json = throughput(&bare, &early, &late, &["--format", "json"]);
    assert_eq!(json.lines()[0]["type"], "what_if.windows_differ");
    let details = throughput(&bare, &early, &late, &["--details"]);
    assert!(
        details.stdout.contains(
            "one window from 5min, the later warm-up (base 1min, other 5min), and no earlier than a tenth of the horizon (5min), could not be applied: a side whose warm-up ends earlier keeps no trace, so each difference is over the two sides' own windows, judged at a nominal level\n"
        ),
        "{}",
        details.stdout
    );
    assert!(
        details.stdout.contains(
            "\nwarnings:\n  - every paired difference should be over one window from 5min"
        ),
        "{}",
        details.stdout
    );

    // Equal warm-ups without traces: one window, but before the floor.
    let two = ["--set", "experiment.warm_up=2min", "--no-traces"];
    let early = mm3_experiment(&bare, &two);
    let faster = [
        two[0],
        two[1],
        two[2],
        "--set",
        "components.server.cycle_time={dist: exponential, mean: 12s}",
    ];
    let late = mm3_experiment(&bare, &faster);
    let outcome = throughput(&bare, &early, &late, &[]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "Both count from their warm-up, 2min, which ends before a tenth of the run (5min), and a run kept no trace to count again from there, so each difference may still hold how the line filled up: its verdict is less sure than it says. Give both a warm-up of at least 5min: --set experiment.warm_up=5min\n"
        ),
        "{}",
        outcome.stdout
    );
    assert_eq!(outcome.stderr, "");
    let json = throughput(&bare, &early, &late, &["--format", "json"]);
    assert_eq!(json.lines()[0]["type"], "what_if.floor_not_applied");
}

/// ADR-0038 §3: a renamed component shares no random numbers, and the text says so.
#[test]
#[allow(clippy::unwrap_used)]
fn a_renamed_component_is_said_to_share_no_random_numbers() {
    let dir = Dir::new();
    let model = line();
    assert!(model.contains("weld"));
    dir.write("line.yaml", &model);
    dir.write("renamed.yaml", &model.replace("weld", "join"));
    let mut ids = Vec::new();
    for file in ["line.yaml", "renamed.yaml"] {
        let outcome = dir.taktsim(&["run", file, "--seed", "1..2", "--format", "json"]);
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        ids.push(outcome.json()["experiment_id"].as_str().unwrap().to_owned());
    }
    let outcome = dir.taktsim(&["what-if", &ids[0], &ids[1], "--metric", "throughput(sink)"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "`join` (only in the other) and `weld` (only in the base) share no random numbers: a renamed component counts as changed.\n"
        ),
        "{}",
        outcome.stdout
    );
}
