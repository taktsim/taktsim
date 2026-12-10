//! `taktsim what-if` and `--set` through the real binary (ADR-0038): docs/try-it.md's
//! steps 10 and 16 as snapshots, with the lines the page shows, step 15's planned stop
//! with the lines it shows, and the table of B2,
//! each malformed invocation with its typed error, argument and exit code (§12).

mod support;

use regex::Regex;
use support::{Dir, Outcome, repo};

/// The try-it page.
#[allow(clippy::unwrap_used)] // Test helper.
fn page() -> String {
    std::fs::read_to_string(repo(&["docs", "try-it.md"]))
        .unwrap()
        .replace("\r\n", "\n")
}

/// The text of step `n` of the page, up to the next step.
#[allow(clippy::unwrap_used)] // Test helper.
fn step_of(page: &str, n: &str) -> String {
    page.split(&format!("\n## {n}. "))
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap()
        .to_owned()
}

/// Step 2's line, the page's first whole model.
#[allow(clippy::unwrap_used)] // Test helper.
fn line() -> String {
    page()
        .split("```yaml\n")
        .find(|block| block.starts_with("format:"))
        .unwrap()
        .split("```")
        .next()
        .unwrap()
        .to_owned()
}

/// The words of a command line, `"…"` kept as one word.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            ' ' if !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// Runs `line`, a command of the page starting with `taktsim`, in `dir`.
#[allow(clippy::unwrap_used)] // Test helper.
fn run_line(dir: &Dir, line: &str) -> Outcome {
    let words = words(line);
    assert_eq!(words[0], "taktsim", "{line}");
    let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let outcome = dir.taktsim(&args);
    assert_eq!(outcome.code, 0, "{line}: {}", outcome.stderr);
    outcome
}

/// The experiment id on the last line of `run`'s text output, as the page says to copy it.
#[allow(clippy::unwrap_used)] // Test helper.
fn experiment_in_the_text(outcome: &Outcome) -> String {
    let last = outcome.stdout.lines().last().unwrap();
    last.strip_prefix("Experiment id: ").unwrap().to_owned()
}

/// What-if's text with each id shortened as the page shows it, `exp-` and eight digits.
#[allow(clippy::unwrap_used)] // Test helper.
fn shortened(text: &str) -> String {
    Regex::new(r"exp-([0-9a-f]{8})[0-9a-f]{56}")
        .unwrap()
        .replace_all(text, "exp-$1…")
        .into_owned()
}

/// Every line of the `text` block after `after` in `step` is a line of `printed`.
#[allow(clippy::unwrap_used)] // Test helper.
fn page_shows(step: &str, after: &str, printed: &str) {
    let shown = step
        .split(after)
        .nth(1)
        .unwrap()
        .split("```text\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    assert!(shown.lines().count() >= 4, "{shown}");
    let printed = shortened(printed);
    for line in shown.lines() {
        assert!(
            printed.lines().any(|l| l == line),
            "the page shows `{line}`, what-if prints:\n{printed}"
        );
    }
}

/// Step 16, run from the page's own commands: `run`, `run --set` and `what-if` with a
/// metric and a target print the lines it shows; without `--metric` every main value is
/// judged at the level it states; other seeds are not paired and the interval is the one
/// it says; and `validate --set` returns a model that runs as the same experiment.
#[test]
#[allow(clippy::unwrap_used)]
fn step_16_prints_what_the_page_shows() {
    let page = page();
    let step = step_of(&page, "16");
    let commands: Vec<&str> = step
        .split("```sh\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap()
        .lines()
        .collect();
    assert_eq!(commands.len(), 3, "{step}");
    let dir = Dir::new();
    dir.write("line.yaml", &line());
    let first = experiment_in_the_text(&run_line(&dir, commands[0]));
    let second = experiment_in_the_text(&run_line(&dir, commands[1]));
    assert_ne!(first, second);
    let what_if = commands[2]
        .replace("<first-id>", &first)
        .replace("<second-id>", &second);
    let outcome = run_line(&dir, &what_if);
    assert_eq!(outcome.stderr, "");
    page_shows(&step, "taktsim what-if <first-id>", &outcome.stdout);
    insta::assert_snapshot!("what_if_step_16", dir.masked(&outcome));

    // Every main value, at the level the page states.
    let every = dir.taktsim(&["what-if", &first, &second]);
    assert_eq!(every.code, 0, "{}", every.stderr);
    let level = "18 values judged, each verdict at 99.7222 % so that all hold together at 95 %";
    assert!(
        step.contains("18 here, each verdict read at 99.7222 %"),
        "{step}"
    );
    assert!(every.stdout.contains(level), "{}", every.stdout);
    // PR #120's review: what each "no significant difference" could hide, why a ± that
    // leaves out 0 can stand beside it, the rows not judged, and the sharper question.
    for said in [
        "; ask about one with --metric for a sharper verdict.",
        "a ± that leaves out 0 can still be no significant difference.",
        "wip(): no significant difference: the true difference lies between ",
        " items (99.7222 %, 18 values at once)",
        "not counted among the values judged: setup_share(cut) (the same in every pair), \
         setup_share(weld) (the same in every pair), \
         state_shares(cut)[resource=cut,state=starved] (the same in every pair), ",
    ] {
        assert!(every.stdout.contains(said), "{said}:\n{}", every.stdout);
    }

    // Other seeds: not paired, and the interval the page gives.
    let unpaired_run = commands[1].replace("--seed 1..20", "--seed 21..40");
    assert_ne!(unpaired_run, commands[1]);
    let third = experiment_in_the_text(&run_line(&dir, &unpaired_run));
    let unpaired = dir.taktsim(&["what-if", &first, &third, "--metric", "throughput(sink)"]);
    assert_eq!(unpaired.code, 0, "{}", unpaired.stderr);
    assert!(step.contains("`not paired: no seed in common`"), "{step}");
    assert!(step.contains("to ±1.1 items/h"), "{step}");
    assert!(
        unpaired
            .stdout
            .contains("not paired: no seed in common; compared as independent samples"),
        "{}",
        unpaired.stdout
    );
    let throughput = unpaired
        .stdout
        .lines()
        .find(|l| l.starts_with("throughput(sink)"))
        .unwrap();
    assert!(throughput.contains(" ± 1.1 items/h "), "{throughput}");
    assert!(
        unpaired.stdout.contains(
            "could not pair: the runs have no seed in common; the interval is wider than a paired one. Run both with the same --seed list.\n"
        ),
        "{}",
        unpaired.stdout
    );

    // A prefix: the differences over the paired seeds, the means over each side's own.
    let prefix_run = commands[1].replace("--seed 1..20", "--seed 1..10");
    let fourth = experiment_in_the_text(&run_line(&dir, &prefix_run));
    let prefix = dir.taktsim(&["what-if", &first, &fourth, "--metric", "throughput(sink)"]);
    assert_eq!(prefix.code, 0, "{}", prefix.stderr);
    assert!(
        prefix
            .stdout
            .contains("differences over 10 paired seeds; the means above are over 20 and 10\n"),
        "{}",
        prefix.stdout
    );

    // The new version as a file: the same experiment.
    let set =
        r#"taktsim validate line.yaml --set "components.buffer.capacity=40 parts" --format json"#;
    assert!(step.replace('\n', " ").contains(set), "{step}");
    let validated = run_line(&dir, set).json();
    assert_eq!(validated["valid"], true);
    dir.write("bigger.json", &validated["model"].to_string());
    let again = dir.taktsim(&["run", "bigger.json", "--seed", "1..20", "--format", "json"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.json()["experiment_id"], second.as_str());
}

/// The `n`-th block of `step` that opens with `fence` (counted from 1), without its fences.
#[allow(clippy::unwrap_used)] // Test helper.
fn block<'a>(step: &'a str, fence: &str, n: usize) -> &'a str {
    step.split(fence)
        .nth(n)
        .unwrap()
        .split("```")
        .next()
        .unwrap()
}

/// Step 15's two models: its `shifts.yaml` with the planned stop the page gives after the
/// early shift's `breaks`, counted as a loss, and the copy that counts it as planned
/// downtime.
#[allow(clippy::unwrap_used)] // Test helper.
fn step_15s_models(step: &str) -> (String, String) {
    let model = block(step, "```yaml\n", 1);
    assert!(model.starts_with("format:"), "{model}");
    let stops = step
        .split("`planned_stops: ")
        .nth(1)
        .unwrap()
        .split('`')
        .next()
        .unwrap();
    assert!(stops.contains("counts_as: loss"), "{stops}");
    let breaks = r#"{from: "11:45", to: "12:15"}]"#;
    let loss = model.replacen(
        &format!("{breaks}}}"),
        &format!("{breaks}, planned_stops: {stops}}}"),
        1,
    );
    assert_ne!(loss, model);
    let downtime = loss.replace("counts_as: loss", "counts_as: planned_downtime");
    assert_ne!(downtime, loss);
    (loss, downtime)
}

/// Step 15's planned stop (ADR-0041 §5), run from the page's own commands: `shifts.yaml`
/// with the stop the page gives, counted as a loss, against a copy that counts it as
/// planned downtime. The loss puts the machines in `stopped`; the what-if prints the
/// lines the page shows, with the whole `pattern` as its one change; the throughput is
/// the same in every pair; and the whole `pattern` set with `--set`, as the page says,
/// gives the copy's experiment (ADR-0038 §7).
#[test]
#[allow(clippy::unwrap_used)]
fn step_15s_planned_stop_prints_what_the_page_shows() {
    let page = page();
    let step = step_of(&page, "15");
    let (loss, downtime) = step_15s_models(&step);
    let commands: Vec<&str> = block(&step, "```sh\n", 1).lines().collect();
    assert_eq!(commands.len(), 3, "{step}");
    let dir = Dir::new();
    dir.write("shifts.yaml", &loss);
    dir.write("shifts-downtime.yaml", &downtime);
    let first_run = run_line(&dir, commands[0]);
    for column in ["planned_stop", "stopped"] {
        assert!(
            first_run.stdout.contains(column),
            "{column}:\n{}",
            first_run.stdout
        );
    }
    let first = experiment_in_the_text(&first_run);
    let second = experiment_in_the_text(&run_line(&dir, commands[1]));
    assert_ne!(first, second);
    let what_if = commands[2]
        .replace("<first-id>", &first)
        .replace("<second-id>", &second);
    let outcome = run_line(&dir, &what_if);
    assert_eq!(outcome.stderr, "");
    // The first two `text` blocks are the run on two shifts, without the stop.
    let shown = block(&step, "```text\n", 3);
    assert_eq!(shown.lines().count(), 2, "{shown}");
    for line in shown.lines() {
        assert!(
            outcome.stdout.lines().any(|l| l == line),
            "the page shows `{line}`, what-if prints:\n{}",
            outcome.stdout
        );
    }
    assert!(
        step.contains("costs `weld` 1.6 points of availability"),
        "{step}"
    );
    assert!(
        outcome
            .stdout
            .contains("1 change: components.two-shift.pattern "),
        "{}",
        outcome.stdout
    );

    // The same line both ways: the throughput is the same in every pair.
    let throughput = dir.taktsim(&["what-if", &first, &second, "--metric", "throughput(sink)"]);
    assert_eq!(throughput.code, 0, "{}", throughput.stderr);
    assert!(
        throughput
            .stdout
            .contains("throughput(sink) (the same in every pair)"),
        "{}",
        throughput.stdout
    );

    // One stop changed with `--set`, by setting the calendar's whole `pattern`.
    let entries: Vec<&str> = downtime
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("- {shift: "))
        .collect();
    assert_eq!(entries.len(), 2, "{downtime}");
    let pattern = format!(
        "components.two-shift.pattern=[{{shift: {}]",
        entries.join(", {shift: ")
    );
    let set = dir.taktsim(&[
        "run",
        "shifts.yaml",
        "--seed",
        "1..20",
        "--set",
        &pattern,
        "--format",
        "json",
    ]);
    assert_eq!(set.code, 0, "{pattern}: {}", set.stderr);
    assert_eq!(set.json()["experiment_id"], second.as_str());
}

/// Step 10: `even.yaml` against `shares.yaml`, twenty seeds each, paired; what-if prints
/// the lines the page shows, both changes listed, the setup share lower.
#[test]
#[allow(clippy::unwrap_used)]
fn step_10_prints_what_the_page_shows() {
    let page = page();
    let step = step_of(&page, "10");
    let line = line();
    let source = line.lines().find(|l| l.contains("id: source")).unwrap();
    let sources = step
        .split("```yaml\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    // The block's first two lines: the `weld` line of all three files, step 2's with
    // a changeover.
    let mut lines = sources.lines();
    assert!(
        lines
            .next()
            .unwrap()
            .starts_with("# all three files: weld ")
    );
    let weld = lines.next().unwrap();
    let old = line.lines().find(|l| l.contains("id: weld")).unwrap();
    assert_eq!(
        weld,
        old.replace("mttr: 10min}", "mttr: 10min, setup: {per_variant: 30s}}")
    );
    let with_setup = line.replace(old, weld);
    let dir = Dir::new();
    let mut ids = Vec::new();
    for name in ["even.yaml", "shares.yaml"] {
        let replacement = sources
            .lines()
            .skip_while(|l| !l.starts_with(&format!("# {name}")))
            .nth(1)
            .unwrap();
        dir.write(name, &with_setup.replace(source, replacement));
        let ran = run_line(&dir, &format!("taktsim run {name} --seed 1..20"));
        ids.push(experiment_in_the_text(&ran));
    }
    let command = step
        .split("```sh\n")
        .nth(2)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .replace("<even-id>", &ids[0])
        .replace("<shares-id>", &ids[1]);
    assert!(command.starts_with("taktsim what-if "), "{command}");
    let outcome = run_line(&dir, &command);
    assert_eq!(outcome.stderr, "");
    page_shows(&step, "taktsim what-if <even-id>", &outcome.stdout);
    insta::assert_snapshot!("what_if_step_10", dir.masked(&outcome));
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
/// JSON and in text.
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
            || got != Some((case.error.to_owned(), case.path.to_owned(), true))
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
/// on stderr naming the fix.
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
/// compared over one window, and the text says which, and why; without
/// the earlier side's traces it says that the window could not be applied, a warning
/// gives the fix, and the exit is still 0.
#[test]
#[allow(clippy::unwrap_used)]
fn different_warm_ups_are_said_in_the_text() {
    let dir = Dir::new();
    dir.write(
        "mm3.yaml",
        &std::fs::read_to_string(repo(&["benchmarks", "models", "mm3_rho50.yaml"])).unwrap(),
    );
    let early = mm3_experiment(&dir, &["--set", "experiment.warm_up=1min"]);
    let late = mm3_experiment(&dir, &["--set", "experiment.warm_up=5min"]);
    let outcome = dir.taktsim(&["what-if", &early, &late, "--metric", "throughput(sink)"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "differences over one window from 5min, the later warm-up (base 1min, other 5min), and no earlier than a tenth of the horizon (5min): the base's paired runs were folded again from their traces; each side's value is over its own window\n"
        ),
        "{}",
        outcome.stdout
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
    let outcome = bare.taktsim(&["what-if", &early, &late, "--metric", "throughput(sink)"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "one window from 5min, the later warm-up (base 1min, other 5min), and no earlier than a tenth of the horizon (5min), could not be applied: a side whose warm-up ends earlier keeps no trace, so each difference is over the two sides' own windows, judged at a nominal level. Give both a warm-up of at least 5min: --set experiment.warm_up=5min\n"
        ),
        "{}",
        outcome.stdout
    );
    assert!(
        outcome
            .stderr
            .starts_with("warning[what_if.windows_differ] <BASE>: "),
        "{}",
        outcome.stderr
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
    let outcome = bare.taktsim(&["what-if", &early, &late, "--metric", "throughput(sink)"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains(
            "both sides are over one window from their warm-up, 2min, but it could not start at a tenth of the horizon (5min): a side kept no traces, so each difference may still hold the transient, judged at a nominal level. Give both a warm-up of at least 5min: --set experiment.warm_up=5min\n"
        ),
        "{}",
        outcome.stdout
    );
    assert!(
        outcome
            .stderr
            .starts_with("warning[what_if.floor_not_applied] <BASE>: "),
        "{}",
        outcome.stderr
    );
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
            "`join` (only in other) and `weld` (only in base) share no random numbers: a renamed component counts as changed.\n"
        ),
        "{}",
        outcome.stdout
    );
}
