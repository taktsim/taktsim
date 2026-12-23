//! Runs the real `taktsim` binary: its stdout, stderr and exit code, as snapshots,
//! with what differs by platform or version masked.

mod support;

use std::process::{Command, Stdio};

use support::{Dir, EXACT, INSPECTED, PRECISE, ROUTED, STEADY, TARGET, UNSEEDED};

fn taktsim(args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(args)
        .output()
}

#[test]
fn version_prints_package_version() {
    for flag in ["--version", "-V"] {
        let out = taktsim(&[flag]).unwrap();
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            format!("taktsim {}", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn help_prints_usage() {
    for flag in ["--help", "-h"] {
        let out = taktsim(&[flag]).unwrap();
        assert!(out.status.success());
        assert!(
            String::from_utf8(out.stdout)
                .unwrap()
                .starts_with("usage: taktsim")
        );
    }
}

/// Each command has its own help, for people; the JSON stays for agents.
#[test]
fn every_command_has_help() {
    for command in ["describe", "schema", "validate", "run"] {
        let out = taktsim(&[command, "--help"]).unwrap();
        assert!(out.status.success(), "{command}");
        assert!(
            String::from_utf8(out.stdout).unwrap().contains("--format"),
            "{command}"
        );
    }
}

/// The placeholder binary exited 2 here and printed its usage. ADR-0019's code for
/// invalid arguments is 1, and an agent reads a typed error, so this asks for more:
/// exit 1, nothing on stdout, and in JSON one line with a path, what was found, what
/// is allowed and an example.
#[test]
fn invalid_invocations_exit_1_with_a_typed_error_and_an_empty_stdout() {
    let dir = Dir::new();
    for args in [
        &[][..],
        &["run"][..],
        &["--version", "extra"][..],
        &["no-such-command"][..],
        &["run", "m.yaml", "--no-such-flag"][..],
    ] {
        let text = dir.taktsim(args);
        assert_eq!(text.code, 1, "{args:?}");
        assert_eq!(text.stdout, "", "{args:?}");
        assert!(
            text.stderr.starts_with("error[args."),
            "{args:?}: {}",
            text.stderr
        );

        let mut with_json = args.to_vec();
        with_json.extend(["--format", "json"]);
        let json = dir.taktsim(&with_json);
        assert_eq!(json.code, 1, "{args:?}");
        assert_eq!(json.stdout, "", "{args:?}");
        let lines = json.lines();
        assert_eq!(lines.len(), 1, "{args:?}: {}", json.stderr);
        assert_eq!(lines[0]["kind"], "error");
        for key in ["type", "message", "path", "found", "allowed", "example"] {
            assert!(
                lines[0][key].as_str().is_some(),
                "{args:?} {key}: {}",
                json.stderr
            );
        }
    }
}

/// Every key without a description that `schema` gives an object, below `path`.
fn undescribed(schema: &taktsim_model::Json, path: &str, found: &mut Vec<String>) {
    for (key, property) in schema["properties"].as_object().into_iter().flatten() {
        // A key that one shape of a record refuses.
        if *property == taktsim_model::Json::Bool(false) {
            continue;
        }
        let path = format!("{path}.{key}");
        if property["description"].as_str().is_none() && property["const"].as_str().is_none() {
            found.push(path.clone());
        }
        undescribed(property, &path, found);
        undescribed(&property["items"], &path, found);
    }
}

/// Issue #181, findings 16 and 19: an agent reads what each key of a checks file, of a
/// trace's page and of a what-if means from its schema.
#[test]
fn every_key_an_agent_writes_or_reads_is_described() {
    let dir = Dir::new();
    for name in [
        "checks",
        "trace-page",
        "what-if",
        "result",
        "error",
        "comparison",
        "validation",
        "result-summary",
        "comparison-summary",
        "what-if-summary",
    ] {
        let schema = dir.taktsim(&["schema", name]).json();
        let mut found = Vec::new();
        undescribed(&schema, "", &mut found);
        // The parts that documents share, wherever they are used.
        for (part, inner) in schema["$defs"].as_object().into_iter().flatten() {
            undescribed(inner, part, &mut found);
            for shape in inner["oneOf"].as_array().into_iter().flatten() {
                undescribed(shape, part, &mut found);
            }
        }
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

/// The seeds the text suggests after one run are ones `run` accepts, also for a model
/// that states a precision target, which refuses a list of seeds.
#[test]
fn the_seeds_run_suggests_are_accepted() {
    let dir = Dir::new();
    dir.write("precise.yaml", PRECISE);
    // One run, cut short: a target's own runs are ten or more.
    let one = dir.taktsim(&[
        "run",
        "precise.yaml",
        "--max-runs",
        "10",
        "--max-seconds",
        "60",
        "--max-events",
        "30",
    ]);
    let (_, hint) = one.stdout.split_once("run more seeds, such as ").unwrap();
    let hint = hint.lines().next().unwrap().trim_end_matches('.');
    assert_eq!(hint, "--seed 1..20 --set experiment.precision={}");
    let mut args = vec!["run", "precise.yaml"];
    args.extend(hint.split(' '));
    let more = dir.taktsim(&args);
    assert_eq!(more.code, 0, "{}", more.stderr);
}

/// A pipe whose reader has already gone: every write to it fails, on every target.
fn broken_pipe() -> std::io::Result<Stdio> {
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    Ok(Stdio::from(writer))
}

/// A stdout that cannot be written is exit 7 with an `io.stdout` line, on every path
/// that prints (ADR-0024 §9): also when `validate` has an invalid model, whose exit 1
/// would tell the caller that a report is on stdout, and for help and version.
#[test]
fn a_stdout_that_cannot_be_written_is_exit_7_with_io_stdout() {
    let dir = Dir::new();
    dir.write("bad.yaml", "format: \"1.0\"\nbogus: 1\n");
    for args in [
        &["validate", "bad.yaml", "--format", "json"][..],
        &["validate", "bad.yaml"][..],
        &["--help"][..],
        &["--help", "--format", "json"][..],
        &["run", "--help"][..],
        &["--version"][..],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_taktsim"))
            .args(args)
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .stdout(broken_pipe().unwrap())
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(7), "{args:?}: {stderr}");
        let first = stderr.lines().next().unwrap_or_default();
        if args.contains(&"json") {
            assert_eq!(support::parse(first)["type"], "io.stdout", "{args:?}");
        } else {
            assert!(first.starts_with("error[io.stdout]"), "{args:?}: {stderr}");
        }
    }
}

/// The invariant-violation path through the real binary (ADR-0024 §9): exit 101, and
/// with `--format json` one JSON line of type `internal.panic` on stderr and nothing
/// else, not Rust's text. Needs the `__test-panic` feature, which `--all-features` and CI
/// turn on.
#[cfg(feature = "__test-panic")]
#[test]
fn a_panic_is_exit_101_and_one_json_line_with_format_json() {
    let dir = Dir::new();
    let panicking = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_taktsim"))
            .args(args)
            .current_dir(dir.path())
            .env("TAKTSIM_TEST_PANIC", "1")
            .env("RUST_BACKTRACE", "1")
            .output()
            .unwrap()
    };
    let json = panicking(&["describe", "--format", "json"]);
    assert_eq!(json.status.code(), Some(101));
    assert_eq!(String::from_utf8(json.stdout).unwrap(), "");
    let stderr = String::from_utf8(json.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    let line = support::parse(&stderr);
    assert_eq!(line["kind"], "error");
    assert_eq!(line["type"], "internal.panic");
    assert!(
        line["message"]
            .as_str()
            .unwrap()
            .contains("TAKTSIM_TEST_PANIC"),
        "{stderr}"
    );

    let text = panicking(&["describe"]);
    assert_eq!(text.status.code(), Some(101));
    let stderr = String::from_utf8(text.stderr).unwrap();
    assert!(stderr.contains("panicked"), "{stderr}");
    assert!(!stderr.starts_with('{'), "{stderr}");
}

/// A line with a material and a product, and stations of several types.
const SHAPED: &str = "format: \"1.0\"\n\
model: {name: shaped, seed: 42}\n\
experiment: {type: terminating, horizon: 1h}\n\
materials: [{id: plate, unit: parts}, {id: screw, unit: parts}]\n\
products:\n\
  - {id: frame, bom: [{material: plate, qty: 1 parts}, {material: screw, qty: 2 parts}]}\n\
components:\n\
  - {id: plates, type: Source, material: plate}\n\
  - {id: screws, type: Source, material: screw}\n\
  - {id: cut, type: Machine, cycle_time: 42s}\n\
  - {id: rack, type: Buffer, capacity: 5 parts}\n\
  - {id: join, type: Assembly, produces: frame, cycle_time: 45s}\n\
  - {id: check, type: Machine, cycle_time: 45s}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [plates, cut, rack, join, check, sink]\n\
  - [screws, join]\n";

/// Shapes for [`SHAPED`], with everything `taktsim shapes` warns of.
fn shapes_of_shaped() -> String {
    support::SHAPES
        .replace(
            "stations: {cut: saw}\n",
            "stations: {cut: saw, joim: saw, rack: saw, check: check}\n\
         units:\n  \
         plate: {parts: {body: {box: {width: 0.6, depth: 0.4, height: 0.05}}}}\n  \
         frames: {parts: {body: {box: {width: 0.6, depth: 0.4, height: 0.3}}}}\n",
        )
        .replace(
            "shapes:\n",
            "shapes:\n  \
         check:\n    \
         size: {width: 1, depth: 1, height: 1}\n    \
         work: {}\n    \
         parts: {post: {box: {width: 0.2, depth: 0.2, height: 1}}}\n  \
         spare:\n    \
         size: {width: 1, depth: 1, height: 1}\n    \
         work: {}\n    \
         parts: {post: {box: {width: 0.2, depth: 0.2, height: 1}}}\n",
        )
        .replace("other_units: ", "# ")
}

/// A file of shapes beside the model, whether it loads or not, leaves the run's id, its
/// result and its trace as they are (ADR-0066 §1).
#[test]
fn a_file_of_shapes_changes_no_run() {
    let ran = |shapes: Option<&str>| {
        let dir = Dir::new();
        dir.write("line.yaml", SHAPED);
        if let Some(shapes) = shapes {
            dir.write("line.shapes.yaml", shapes);
        }
        let run = dir.taktsim(&["run", "line.yaml", "--seed", "1", "--format", "json"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        run.stdout
    };
    let without = ran(None);
    assert!(without.contains("\"stream_hash\""), "{without}");
    assert_eq!(ran(Some(&shapes_of_shaped())), without);
    assert_eq!(ran(Some("format: [")), without);
}

/// One snapshot of an invocation in a fresh directory with `line.yaml`.
#[track_caller]
fn snapshot(name: &str, args: &[&str]) {
    let dir = Dir::new().with_line();
    dir.write("unseeded.yaml", UNSEEDED);
    dir.write("exact.yaml", EXACT);
    dir.write("inspected.yaml", INSPECTED);
    dir.write("precise.yaml", PRECISE);
    dir.write("target.yaml", TARGET);
    dir.write("routed.yaml", ROUTED);
    dir.write("steady.yaml", STEADY);
    dir.write(
        "fixed.yaml",
        &STEADY.replace("warm_up: {detect: mser5}", "warm_up: 5h"),
    );
    dir.write(
        "broken.yaml",
        "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
         components:\n  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 10}\n  \
         - {id: sink, type: Sink}\nflow:\n  - [source, cut, sink]\n",
    );
    dir.write("shaped.yaml", SHAPED);
    dir.write("shaped.shapes.yaml", &shapes_of_shaped());
    dir.write("misshapen.yaml", SHAPED);
    let wrong = shapes_of_shaped().replace("lit: true", "lit: red");
    dir.write("misshapen.shapes.yaml", &wrong);
    let outcome = dir.taktsim(args);
    insta::assert_snapshot!(name, dir.masked(&outcome));
}

#[test]
fn validate_snapshots() {
    snapshot("validate_text", &["validate", "line.yaml"]);
    snapshot(
        "validate_json",
        &["validate", "line.yaml", "--format", "json"],
    );
    snapshot("validate_invalid_text", &["validate", "broken.yaml"]);
    snapshot(
        "validate_invalid_json",
        &["validate", "broken.yaml", "--format", "json"],
    );
    snapshot("validate_missing_file", &["validate", "nothing.yaml"]);
}

/// The shapes beside a model (ADR-0066 §6): which stations have one, what the file says
/// and may not mean, what is wrong with it, and that there is none.
#[test]
fn shapes_snapshots() {
    snapshot("shapes_text", &["shapes", "shaped.yaml"]);
    snapshot(
        "shapes_json",
        &["shapes", "shaped.yaml", "--format", "json"],
    );
    snapshot("shapes_invalid_text", &["shapes", "misshapen.yaml"]);
    snapshot(
        "shapes_invalid_json",
        &["shapes", "misshapen.yaml", "--format", "json"],
    );
    snapshot("shapes_no_file", &["shapes", "exact.yaml"]);
    snapshot("shapes_broken_model", &["shapes", "broken.yaml"]);
}

#[test]
fn run_snapshots() {
    snapshot("run_text", &["run", "line.yaml"]);
    // The plain view, then the technical lines, and the progress on stderr (ADR-0049 §5).
    snapshot("run_details", &["run", "line.yaml", "--details"]);
    snapshot("run_json", &["run", "line.yaml", "--format", "json"]);
    snapshot(
        "run_seed_and_horizon",
        &["run", "line.yaml", "--seed", "7", "--horizon", "1h"],
    );
    snapshot("run_exact_text", &["run", "exact.yaml"]);
    snapshot("run_unused_seed", &["run", "exact.yaml", "--seed", "7"]);
    snapshot("run_no_seed", &["run", "unseeded.yaml", "--format", "json"]);
    snapshot(
        "run_event_limit",
        &["run", "line.yaml", "--max-events", "5", "--format", "json"],
    );
    snapshot("run_invalid_model", &["run", "broken.yaml"]);
    // An Inspection's outcomes, in a line of their own and as metrics (ADR-0035 §8).
    snapshot("run_inspected_text", &["run", "inspected.yaml"]);
    snapshot(
        "run_inspected_json",
        &["run", "inspected.yaml", "--format", "json"],
    );
}

/// As text, `run` writes its progress lines only with `--details`, and says the answer
/// first; with `--format json`, `--details` changes no byte on stdout or stderr
/// (ADR-0049 §5).
#[test]
fn progress_only_with_details_and_the_json_unchanged() {
    let dir = Dir::new().with_line();
    let args = ["run", "line.yaml", "--seed", "1..3", "--threads", "1"];
    let plain = dir.taktsim(&args);
    assert_eq!(plain.code, 0, "{}", plain.stderr);
    assert_eq!(plain.stderr, "");
    assert!(
        plain.stdout.starts_with("In 8 h, line-a made "),
        "{}",
        plain.stdout
    );
    assert!(!plain.stdout.contains("Lowest factor"), "{}", plain.stdout);
    let details = dir.taktsim(&[&args[..], &["--details"]].concat());
    assert_eq!(details.code, 0, "{}", details.stderr);
    // The plain view, all but its closing lines, then the details.
    let view = &plain.stdout[..plain.stdout.rfind("\n\nEach value").unwrap()];
    assert!(details.stdout.starts_with(view), "{}", details.stdout);
    assert!(details.stdout.contains("\nDetails\n"), "{}", details.stdout);
    for kind in ["run.store", "run.ended"] {
        assert!(
            details.stderr.contains(&format!("progress[{kind}]")),
            "{kind}: {}",
            details.stderr
        );
    }
    let json = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    let json_details = dir.taktsim(&[&args[..], &["--format", "json", "--details"]].concat());
    assert_eq!(json.code, 0, "{}", json.stderr);
    assert_eq!(json_details.stdout, json.stdout);
    assert_eq!(json_details.stderr, json.stderr);
    assert!(
        json.stderr.contains("\"type\":\"run.store\""),
        "{}",
        json.stderr
    );
}

/// A global flag with no command: the error says no command was found, as it does
/// with no arguments at all, not the binary's name, which clap holds there.
#[test]
fn a_global_flag_alone_finds_no_command() {
    let dir = Dir::new();
    for args in [
        &[][..],
        &["--format", "json"][..],
        &["--format", "text"][..],
    ] {
        let out = dir.taktsim(args);
        assert_eq!(out.code, 1, "{args:?}");
        assert_eq!(out.stdout, "", "{args:?}");
        if args.contains(&"json") {
            let line = &out.lines()[0];
            assert_eq!(line["type"], "args.missing_command");
            assert_eq!(line["path"], "<command>");
            assert_eq!(line["found"], "nothing");
        } else {
            assert!(
                out.stderr.contains("\n  found: nothing\n"),
                "{}",
                out.stderr
            );
        }
        assert!(!out.stderr.contains("taktsim\""), "{}", out.stderr);
    }
}

/// An experiment over a list, and one to a precision it cannot reach (ADR-0025 §5).
#[test]
fn experiment_snapshots() {
    // `--threads 1`: how many run at once depends on the cores, and is on a progress
    // line, never in the document.
    snapshot(
        "run_list_text",
        &["run", "line.yaml", "--seed", "1..3", "--threads", "1"],
    );
    snapshot(
        "run_list_details",
        &[
            "run",
            "line.yaml",
            "--seed",
            "1..3",
            "--threads",
            "1",
            "--details",
        ],
    );
    snapshot(
        "run_list_json",
        &[
            "run",
            "line.yaml",
            "--seed",
            "1..3",
            "--format",
            "json",
            "--threads",
            "1",
        ],
    );
    snapshot(
        "run_budget_exhausted",
        &[
            "run",
            "precise.yaml",
            "--max-runs",
            "10",
            "--max-seconds",
            "600",
            "--threads",
            "1",
        ],
    );
    snapshot(
        "run_no_budget",
        &["run", "precise.yaml", "--format", "json"],
    );
    snapshot(
        "run_no_draw_list",
        &["run", "exact.yaml", "--seed", "1..5", "--max-runs", "5"],
    );
}

/// A steady-state run and experiment (ADR-0026 §5): the warm-up line in the text, and
/// in the JSON only the new `warm_up` key and the KPIs' `over.from`.
#[test]
fn steady_state_snapshots() {
    snapshot("run_steady_text", &["run", "steady.yaml"]);
    snapshot(
        "run_steady_list_text",
        &["run", "steady.yaml", "--seed", "1..3", "--threads", "1"],
    );
    snapshot(
        "run_steady_fixed_text",
        &["run", "fixed.yaml", "--seed", "1..3", "--threads", "1"],
    );
    snapshot(
        "run_steady_json",
        &["run", "steady.yaml", "--format", "json"],
    );
}

/// The text for a person (#72) of a model with variants and of an experiment that
/// reaches its precision target.
#[test]
fn text_snapshots_of_variants_and_a_reached_target() {
    snapshot("run_variants_text", &["run", "routed.yaml"]);
    snapshot(
        "run_target_text",
        &[
            "run",
            "target.yaml",
            "--max-runs",
            "200",
            "--max-seconds",
            "600",
            "--threads",
            "1",
        ],
    );
}

/// The JSON of a model with variants and of an experiment that reaches its precision
/// target: the agent contract, pinned byte for byte, whatever the text view does.
#[test]
fn json_snapshots_of_variants_and_a_reached_target() {
    snapshot(
        "run_variants_json",
        &["run", "routed.yaml", "--format", "json"],
    );
    snapshot(
        "run_target_json",
        &[
            "run",
            "target.yaml",
            "--max-runs",
            "200",
            "--max-seconds",
            "600",
            "--format",
            "json",
            "--threads",
            "1",
        ],
    );
}

#[test]
fn argument_error_snapshots() {
    snapshot("args_no_command", &[]);
    snapshot("args_unknown_command", &["simulate"]);
    snapshot(
        "args_unknown_flag",
        &["run", "line.yaml", "--sed", "1", "--format", "json"],
    );
    snapshot(
        "args_bad_duration",
        &["run", "line.yaml", "--horizon", "5", "--format", "json"],
    );
    snapshot("args_bad_format", &["run", "line.yaml", "--format", "yaml"]);
    snapshot(
        "args_duplicate_seed",
        &["run", "line.yaml", "--seed", "1", "--seed", "1"],
    );
    snapshot(
        "schema_unknown",
        &["schema", "Conveyor", "--format", "json"],
    );
}

#[test]
fn a_second_run_is_reused_and_says_so() {
    let dir = Dir::new().with_line();
    let first = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    assert_eq!(first.code, 0, "{}", first.stderr);
    assert_eq!(first.lines()[0]["reused"], false);
    let second = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    assert_eq!(second.code, 0);
    assert_eq!(second.lines()[0]["reused"], true);
    assert_eq!(second.stdout, first.stdout, "the same document");
    // With a limit too: nothing runs, so no limit is reached.
    let third = dir.taktsim(&["run", "line.yaml", "--format", "json", "--max-events", "1"]);
    assert_eq!(third.code, 0);
    assert_eq!(third.stdout, first.stdout);
}

#[test]
fn the_store_is_found_upward_and_can_be_named() {
    let dir = Dir::new().with_line();
    std::fs::create_dir_all(dir.path().join("a").join("b")).unwrap();
    assert_eq!(dir.taktsim(&["run", "line.yaml"]).code, 0);
    assert!(dir.path().join(".taktsim").join("store.json").is_file());
    let below = std::process::Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(["run", "../../line.yaml", "--format", "json"])
        .current_dir(dir.path().join("a").join("b"))
        .output()
        .unwrap();
    assert!(below.status.success());
    let progress = String::from_utf8(below.stderr).unwrap();
    assert!(progress.contains("\"reused\":true"), "{progress}");
    assert!(!dir.path().join("a").join("b").join(".taktsim").exists());
    let named = dir.taktsim(&["run", "line.yaml", "--store", "elsewhere"]);
    assert_eq!(named.code, 0);
    assert!(dir.path().join("elsewhere").join("store.json").is_file());
}

/// `--store .` in a directory of models does not drop a store, and its `.gitignore`
/// of `*`, among them: exit 7, `store.not_a_store`, and nothing written.
#[test]
fn a_directory_of_models_is_not_made_a_store() {
    let dir = Dir::new().with_line();
    let listing = || {
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let before = listing();
    let out = dir.taktsim(&["run", "line.yaml", "--store", ".", "--format", "json"]);
    assert_eq!(out.code, 7, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    assert_eq!(out.lines()[0]["type"], "store.not_a_store");
    assert_eq!(out.lines()[0]["path"], "--store");
    assert_eq!(listing(), before);
    assert!(!dir.path().join(".gitignore").exists());
}

#[test]
fn describe_and_schema_print_json_whatever_the_format() {
    let dir = Dir::new();
    for args in [
        &["describe"][..],
        &["describe", "--format", "text"][..],
        &["schema", "all"][..],
        &["schema", "Machine", "--format", "text"][..],
    ] {
        let outcome = dir.taktsim(args);
        assert_eq!(outcome.code, 0, "{args:?}");
        assert!(outcome.json().as_object().is_some(), "{args:?}");
        assert_eq!(outcome.stderr, "", "{args:?}");
    }
}

/// `describe` lists the names `schema <type>` takes, from the same list as the
/// command's error for another name (issue #181, finding 37): every name listed is
/// accepted, and every name the command accepts is listed.
#[test]
fn describe_lists_every_name_schema_takes() {
    let dir = Dir::new();
    let describe = dir.taktsim(&["describe", "all"]).json();
    let schema = describe["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "schema")
        .unwrap();
    let listed: Vec<String> = schema["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "<type>")
        .unwrap()["allowed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().to_owned())
        .collect();
    assert_ne!(listed, Vec::<String>::new());
    for name in &listed {
        let outcome = dir.taktsim(&["schema", name]);
        assert_eq!(outcome.code, 0, "{name}: {}", outcome.stderr);
    }
    // The error for another name lists the same names, in the same order.
    let refused = dir.taktsim(&["schema", "Bufer", "--format", "json"]);
    assert_eq!(refused.code, 1);
    let allowed = refused.lines()[0]["allowed"].as_str().unwrap().to_owned();
    assert_eq!(allowed, listed.join(", "));
    // What the command takes: the documents, `describe` and every component type of
    // the catalog; a name of another case or spelling is refused, and not listed.
    let registry = taktsim_components::standard().unwrap();
    let accepted = taktsim_run::SCHEMA_NAMES
        .into_iter()
        .chain(["describe"])
        .chain(registry.catalog().types());
    for name in accepted {
        assert!(listed.iter().any(|l| l == name), "{name} is not listed");
    }
    // Each section of a model file, small enough for an agent's shell, which cuts at
    // 30,000 characters (issue #181); `format` has nothing to say, and `model` is all.
    let model = dir.taktsim(&["schema", "model"]).json();
    for (key, section) in model["properties"].as_object().unwrap() {
        if ["format", "model"].contains(&key.as_str()) {
            continue;
        }
        assert!(listed.contains(key), "{key} is not listed");
        let printed = dir.taktsim(&["schema", key]);
        assert!(
            printed.stdout.len() < 30_000 || key == "components",
            "{key}"
        );
        let printed = printed.json();
        assert_eq!(printed["title"].as_str(), Some(key.as_str()));
        for (name, value) in section.as_object().unwrap() {
            assert_eq!(&printed[name.as_str()], value, "{key}.{name}");
        }
    }
    for name in [
        "machine",
        "Orders",
        "format",
        "Describe",
        "trace_page",
        "Conveyor",
        "ALL",
    ] {
        assert_eq!(dir.taktsim(&["schema", name]).code, 1, "{name}");
        assert!(!listed.iter().any(|l| l == name), "{name}");
    }
}

/// `validate` reads only.
#[test]
fn validate_writes_nothing() {
    let dir = Dir::new().with_line();
    assert_eq!(dir.taktsim(&["validate", "line.yaml"]).code, 0);
    assert!(dir.store_is_empty());
}

/// A store above the test's directory is the machine's: the tests never use it. Each
/// test directory has a store of its own, which `run` finds first.
#[test]
fn a_store_above_the_test_directory_is_never_used() {
    let outer = Dir::new();
    uses_its_own_store(&outer);
}

/// The same below a directory reached through a link, as macOS's temporary directory
/// is (`/var` -> `/private/var`): the binary names the store from its current
/// directory, which the system gives as the physical path, so the test compares what
/// the two paths name, not how they are spelled.
#[cfg(unix)]
#[test]
fn a_store_below_a_linked_directory_is_its_own() {
    let outer = Dir::new();
    let linked = outer.path().join("linked");
    std::fs::create_dir_all(outer.path().join("real")).unwrap();
    std::os::unix::fs::symlink(outer.path().join("real"), &linked).unwrap();
    let inner = Dir::new_in(&linked);
    uses_its_own_store(&inner);
}

/// Runs in a new directory below `outer`, which has a store of its own, and checks
/// that the run used the new directory's store and not `outer`'s.
#[allow(clippy::unwrap_used)] // Test helper.
fn uses_its_own_store(outer: &Dir) {
    let dir = Dir::new_in(outer.path()).with_line();
    let ran = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    let progress = &ran.lines()[0];
    assert_eq!(progress["reused"], false);
    assert_eq!(
        std::fs::canonicalize(progress["store"].as_str().unwrap()).unwrap(),
        std::fs::canonicalize(dir.path().join(".taktsim")).unwrap()
    );
    assert!(
        outer.store_is_empty(),
        "a test wrote into the store above it"
    );
    assert!(!dir.store_is_empty());
}
