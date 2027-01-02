//! The CLI's contract with an agent (ADR-0019, ADR-0024 §9, §10): `describe` is
//! fresh and true, every error line matches its schema, and each exit code means
//! what the table says.

mod support;

#[path = "../../taktsim-model/tests/support/schema_checker.rs"]
mod schema_checker;

use std::collections::BTreeSet;

use schema_checker::{ANNOTATIONS, Checker, VALIDATION, keywords};
use support::{Dir, EXACT, UNSEEDED, repo};
use taktsim_model::Json;

#[allow(clippy::unwrap_used)] // Test helper.
fn describe() -> Json {
    let outcome = Dir::new().taktsim(&["describe", "all"]);
    assert_eq!(outcome.code, 0);
    outcome.json()
}

#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn command<'a>(description: &'a Json, name: &str) -> &'a Json {
    description["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no command {name}"))
}

#[allow(clippy::panic)] // Test helper.
fn code_of(entry: &Json) -> i128 {
    let Json::Integer(code) = entry["code"] else {
        panic!("a code is an integer: {entry}");
    };
    code
}

/// `describe`, `schema` and `store show` print JSON whatever `--format` says, and
/// `describe` says so: their `--format` sets only how stderr is written (ADR-0047 §5).
#[test]
fn json_only_commands_say_their_result_is_json() {
    let description = describe();
    for name in ["describe", "schema", "store show", "run", "store list"] {
        let format = command(&description, name)["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "--format")
            .unwrap();
        let help = format["help"].as_str().unwrap();
        let json_only = ["describe", "schema", "store show"].contains(&name);
        assert_eq!(
            help.contains("The result on stdout is the same JSON under every value"),
            json_only,
            "{name}: {help}"
        );
        assert_eq!(format["default"], "text", "{name}");
    }
    let dir = Dir::new();
    for args in [
        &["describe"][..],
        &["describe", "run"],
        &["schema", "checks"],
    ] {
        let text = dir.taktsim(&[args, &["--format", "text"]].concat());
        assert_eq!(text.code, 0, "{args:?}");
        for other in ["json", "json-summary"] {
            let json = dir.taktsim(&[args, &["--format", other]].concat());
            assert_eq!(json.code, 0, "{args:?}");
            assert_eq!(text.stdout, json.stdout, "{args:?}");
        }
    }
}

/// The committed file is what the binary prints (spec §5, ADR-0019 item 1).
#[test]
fn describe_is_fresh() {
    let committed = std::fs::read_to_string(repo(&["schemas", "cli", "describe.json"])).unwrap();
    let printed = Dir::new().taktsim(&["describe"]).stdout;
    assert!(
        committed == printed,
        "schemas/cli/describe.json is stale; regenerate it with\n  \
         cargo run -p taktsim-cli -- describe > schemas/cli/describe.json"
    );
}

/// `describe all` and the schema of each document the CLI prints are committed too, so
/// a change to the contract shows in review: `schemas/` has the index and the schemas of
/// the input files, and these are beside this test. Set `TAKTSIM_RECORD=1` to write them
/// again after an intended change.
#[test]
fn everything_describe_names_is_fresh() {
    let dir = Dir::new();
    let mut printed = vec![(
        "describe-all".to_owned(),
        dir.taktsim(&["describe", "all"]).stdout,
    )];
    for name in taktsim_run::SCHEMA_NAMES.into_iter().chain(["describe"]) {
        if !["all", "model", "checks", "observations"].contains(&name) {
            let schema = dir.taktsim(&["schema", name]).stdout;
            printed.push((format!("schema-{name}"), schema));
        }
    }
    let folder = repo(&["crates", "taktsim-cli", "tests", "printed"]);
    let mut stale = Vec::new();
    for (name, text) in &printed {
        let path = folder.join(format!("{name}.json"));
        if std::env::var_os("TAKTSIM_RECORD").is_some() {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        if committed.replace("\r\n", "\n") != *text {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "stale in crates/taktsim-cli/tests/printed: {stale:?}; write them again with\n  \
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-cli --test contract"
    );
    // No file of a document that is gone.
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), printed.len());
}

/// ADR-0052 §1, C14: `describe` is an index an agent's shell shows whole, `describe
/// <command>` adds one command, and the parts together are `describe all`.
#[test]
fn describe_prints_an_index_one_command_or_all() {
    let dir = Dir::new();
    let schema = dir.taktsim(&["schema", "describe"]).json();
    let checker = Checker { root: &schema };
    let index = dir.taktsim(&["describe"]);
    assert_eq!(index.stderr, "");
    assert!(index.stdout.len() < 6_000, "{}", index.stdout.len());
    let index = index.json();
    assert_eq!(index["describes"], "index");
    assert!(checker.valid(&schema, &index));
    let all = describe();
    assert_eq!(all["describes"], "all");
    assert_eq!(index["exit_codes"], all["exit_codes"]);
    let listed = index["commands"].as_array().unwrap();
    assert_eq!(listed.len(), all["commands"].as_array().unwrap().len());
    for entry in listed {
        let name = entry["name"].as_str().unwrap();
        let keys: Vec<&String> = entry.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["example", "name", "purpose"], "{name}");
        let words: Vec<&str> = name.split(' ').collect();
        let one = dir.taktsim(&[&["describe"], &words[..]].concat());
        assert!(one.stdout.len() < 12_000, "{name}: {}", one.stdout.len());
        assert_eq!(dir.taktsim(&["describe", name]).stdout, one.stdout);
        let one = one.json();
        assert_eq!(one["describes"], "command");
        assert!(checker.valid(&schema, &one), "{name}");
        assert_eq!(one["commands"].as_array().unwrap().len(), 1, "{name}");
        assert_eq!(&one["commands"][0], command(&all, name), "{name}");
        for key in ["name", "purpose", "example"] {
            assert_eq!(entry[key], one["commands"][0][key], "{name}");
        }
        // The metrics come with the commands that take a metric's name.
        let metrics = if ["compare", "what-if"].contains(&name) {
            &all["metrics"]
        } else {
            &Json::Null
        };
        assert_eq!(&one["metrics"], metrics, "{name}");
    }
    // A group stands for its commands.
    for (group, count) in [("trace", 1), ("store", 3)] {
        let printed = dir.taktsim(&["describe", group]);
        assert!(printed.stdout.len() < 30_000, "{group}");
        let commands = printed.json()["commands"].as_array().unwrap().len();
        assert_eq!(commands, count, "{group}");
    }
}

/// A name `describe` has no command of is refused with every name it takes, the same
/// list `describe describe` gives.
#[test]
fn describe_refuses_an_unknown_command() {
    let dir = Dir::new();
    let described = dir.taktsim(&["describe", "describe"]).json();
    let allowed: Vec<&str> = described["commands"][0]["arguments"][0]["allowed"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Json::as_str)
        .collect();
    for (args, found) in [
        (&["rnu"][..], "rnu"),
        (&["run", "compare"], "run compare"),
        (&["query"], "query"),
        (&["all", "run"], "all run"),
        (&[""], ""),
    ] {
        let args = [&["describe"], args, &["--format", "json"]].concat();
        let refused = dir.taktsim(&args);
        assert_eq!((refused.code, refused.stdout.as_str()), (1, ""), "{args:?}");
        let line = &refused.lines()[0];
        assert_eq!(line["type"], "args.unknown_command", "{args:?}");
        assert_eq!(line["path"], "<command>", "{args:?}");
        assert_eq!(line["found"], found, "{args:?}");
        assert_eq!(line["allowed"], allowed.join(", ").as_str(), "{args:?}");
    }
    for name in allowed {
        let words: Vec<&str> = name.split(' ').collect();
        let printed = dir.taktsim(&[&["describe"], &words[..]].concat());
        assert_eq!(printed.code, 0, "{name}");
    }
}

/// Every `--help` ends with the exit codes and what each means: the command's own, as
/// `describe` lists them, and all of them on `taktsim --help` (ADR-0052 §1).
#[test]
fn help_lists_the_exit_codes() {
    let dir = Dir::new();
    let description = describe();
    let codes = |help: &str| -> Vec<(i128, String)> {
        help.split("Exit codes:\n")
            .nth(1)
            .unwrap()
            .lines()
            .filter_map(|line| line.trim().split_once(' '))
            .map(|(code, meaning)| (code.parse().unwrap(), meaning.trim().to_owned()))
            .collect()
    };
    let table: Vec<(i128, String)> = description["exit_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (code_of(e), e["meaning"].as_str().unwrap().to_owned()))
        .collect();
    assert_eq!(codes(&dir.taktsim(&["--help"]).stdout), table);
    for listed in description["commands"].as_array().unwrap() {
        let name = listed["name"].as_str().unwrap();
        let mut args: Vec<&str> = name.split(' ').collect();
        args.push("--help");
        let own: Vec<i128> = listed["exit_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(code_of)
            .collect();
        let want: Vec<(i128, String)> = table
            .iter()
            .filter(|(code, _)| own.contains(code))
            .cloned()
            .collect();
        assert_eq!(codes(&dir.taktsim(&args).stdout), want, "{name}");
    }
}

/// `describe` and every committed schema say what a field is in their own words: no
/// decision record, section of the spec, issue or roadmap version, which a reader of the
/// schema does not have (ADR-0049 §6). `without_references` would leave out each it finds.
#[test]
fn descriptions_name_no_reference() {
    let mut printed = vec![(
        "describe".to_owned(),
        Dir::new().taktsim(&["describe", "all"]).stdout,
    )];
    for name in ["result-summary", "comparison-summary", "what-if-summary"] {
        let schema = Dir::new().taktsim(&["schema", name]).stdout;
        printed.push((name.to_owned(), schema));
    }
    for path in [
        ["model", "1.0.json"],
        ["checks", "1.json"],
        ["observations", "1.json"],
    ] {
        let file = repo(&["schemas", path[0], path[1]]);
        printed.push((path.join("/"), std::fs::read_to_string(file).unwrap()));
    }
    for (name, text) in printed {
        assert_eq!(
            taktsim_run::text::words::without_references(&text),
            text,
            "{name} names a reference"
        );
        for reference in ["ADR-", "§"] {
            assert!(!text.contains(reference), "{name} names {reference}");
        }
    }
}

/// Issue #133: `describe` lists the metrics a run reports, as the run names them and
/// in their units.
#[test]
fn describe_lists_the_metrics_a_run_reports() {
    let description = describe();
    let kinds = description["metrics"].as_array().unwrap();
    let kind = |name: &str| kinds.iter().find(|k| k["name"] == name);
    // Every metric of a run is of a listed kind, in its unit.
    let dir = Dir::new().with_line();
    let run = dir.taktsim(&["run", "line.yaml", "--seed", "1", "--format", "json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let metrics = run.json()["metrics"].as_array().unwrap().to_vec();
    assert_ne!(metrics.len(), 0);
    for metric in &metrics {
        let name = metric["name"].as_str().unwrap();
        let kpi = name.split('(').next().unwrap();
        let form = name.find('(').map_or_else(
            || name.to_owned(),
            |at| {
                let inside = &name[at + 1..name.len() - 1];
                format!("{kpi}({})", if inside.is_empty() { "" } else { "<id>" })
            },
        );
        let listed = kind(kpi).unwrap_or_else(|| panic!("{name} is not listed"));
        assert_eq!(listed["unit"], metric["unit"], "{name}");
        assert!(
            listed["forms"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f.as_str() == Some(form.as_str())),
            "{name}: {form}"
        );
    }
    // The comparable ones: `metric_kinds`'s unit test checks them against what
    // `checks.not_comparable` allows.
    assert_eq!(kind("throughput").unwrap()["comparable"], Json::Bool(true));
}

#[test]
fn describe_carries_its_format_version_and_schema() {
    let description = describe();
    assert_eq!(description["format"], "taktsim-describe/2");
    assert_eq!(description["package_version"], env!("CARGO_PKG_VERSION"));
    let schema = &description["schema"];
    let checker = Checker { root: schema };
    assert!(
        checker.valid(schema, &description),
        "it matches its own schema"
    );
    let names: BTreeSet<&str> = description["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert_eq!(
        names,
        BTreeSet::from([
            "calibrate",
            "check-data",
            "compare",
            "describe",
            "explain",
            "render",
            "run",
            "schema",
            "shapes",
            "stop-costs",
            "store list",
            "store remove",
            "store show",
            "sweep",
            "trace query",
            "validate",
            "view",
            "view focus",
            "what-if"
        ])
    );
    let run = command(&description, "run");
    assert_eq!(run["writes"], "a run in the run store");
    assert_eq!(command(&description, "validate")["writes"], "nothing");
    let flags: Vec<&str> = run["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect();
    for flag in [
        "<model>",
        "--seed",
        "--horizon",
        "--store",
        "--max-events",
        "--max-runs",
        "--max-seconds",
        "--threads",
        "--max-memory-mib",
        "--no-reuse",
        "--format",
    ] {
        assert!(flags.contains(&flag), "{flag}: {flags:?}");
    }
    let format = run["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "--format")
        .unwrap();
    assert_eq!(format["default"], "text");
    assert_eq!(
        format["allowed"],
        Json::Array(["text", "json", "json-summary"].map(Json::from).to_vec())
    );
    assert_eq!(format["type"], "enum");
    let no_reuse = run["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "--no-reuse")
        .unwrap();
    assert_eq!(no_reuse["type"], "boolean");
    assert_eq!(no_reuse["takes_value"], false);
    let model = &run["arguments"][0];
    assert_eq!(model["required"], true);
    assert_eq!(model["positional"], true);
}

/// `describe` names the schema of each result (ADR-0052 §1); what `run` and `validate`
/// print matches them.
#[test]
fn emitted_documents_match_the_schemas_in_describe() {
    let description = describe();
    let dir = Dir::new().with_line();
    let named = |name: &str| {
        let result = &command(&description, name)["result_schemas"][0];
        let words: Vec<&str> = result["schema_command"]
            .as_str()
            .unwrap()
            .split(' ')
            .collect();
        dir.taktsim(&words[1..]).json()
    };
    let run_schema = &named("run");
    let checker = Checker { root: run_schema };
    for args in [
        &["run", "line.yaml", "--format", "json"][..],
        &[
            "run",
            "line.yaml",
            "--format",
            "json",
            "--max-events",
            "5",
            "--no-reuse",
        ][..],
    ] {
        let outcome = dir.taktsim(args);
        assert!(checker.valid(run_schema, &outcome.json()), "{args:?}");
    }
    let validate_schema = &named("validate");
    let checker = Checker {
        root: validate_schema,
    };
    dir.write("bad.yaml", "format: \"1.0\"\n");
    for name in ["line.yaml", "bad.yaml", "nothing.yaml"] {
        let outcome = dir.taktsim(&["validate", name, "--format", "json"]);
        assert!(checker.valid(validate_schema, &outcome.json()), "{name}");
    }
}

/// Every line on stderr in JSON matches the error schema, whatever it is.
#[test]
fn error_lines_match_their_schema() {
    let schema = describe()["error_schema"].clone();
    let mut used = BTreeSet::new();
    keywords(&schema, &mut used);
    for word in used {
        assert!(
            VALIDATION.contains(&word.as_str()) || ANNOTATIONS.contains(&word.as_str()),
            "{word}"
        );
    }
    let checker = Checker { root: &schema };
    let dir = Dir::new().with_line();
    dir.write("unseeded.yaml", UNSEEDED);
    dir.write("exact.yaml", EXACT);
    dir.write("bad.yaml", "{a: 1}\n");
    std::fs::create_dir_all(dir.path().join("taken")).unwrap();
    dir.write("taken/store.json", "{\"store_format\": 99}");
    let cases: [&[&str]; 19] = [
        &["--format", "json"],
        &["nope", "--format", "json"],
        &["run", "--format", "json"],
        &["run", "line.yaml", "--bad", "--format", "json"],
        &["run", "line.yaml", "--seed", "x", "--format", "json"],
        &[
            "run",
            "line.yaml",
            "--seed",
            "1",
            "--seed",
            "2",
            "--format",
            "json",
        ],
        &[
            "run",
            "line.yaml",
            "--seed",
            "9007199254740992",
            "--format",
            "json",
        ],
        &["run", "line.yaml", "--horizon", "0s", "--format", "json"],
        &["run", "line.yaml", "--seed", "1..2000", "--format", "json"],
        &["run", "line.yaml", "--seed", "1..3", "--format", "json"],
        &["run", "line.yaml", "--threads", "0", "--format", "json"],
        &[
            "run",
            "line.yaml",
            "--max-memory-mib",
            "x",
            "--format",
            "json",
        ],
        &["run", "line.yaml", "--format", "json"],
        &["run", "unseeded.yaml", "--format", "json"],
        &["run", "exact.yaml", "--seed", "1", "--format", "json"],
        &["run", "bad.yaml", "--format", "json"],
        &["run", "line.yaml", "--store", "taken", "--format", "json"],
        &["validate", "nothing.yaml", "--format", "json"],
        &["schema", "nope", "--format", "json"],
    ];
    for args in cases {
        let outcome = dir.taktsim(args);
        let lines = outcome.lines();
        assert!(!lines.is_empty(), "{args:?}");
        for line in lines {
            assert!(checker.valid(&schema, &line), "{args:?}: {line}");
        }
    }
}

/// Each code on each command's list is reached, and nothing else is.
#[test]
fn documented_exit_codes() {
    let description = describe();
    let table: BTreeSet<i128> = description["exit_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(code_of)
        .collect();
    assert_eq!(table, BTreeSet::from([0, 1, 2, 3, 4, 5, 6, 7, 101]));

    let dir = Dir::new().with_line();
    dir.write("unseeded.yaml", UNSEEDED);
    let line_id_run = dir.taktsim(&["run", "line.yaml", "--format", "json", "--store", "st"]);
    let id = line_id_run.json()["runs"][0]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    // What an engine that changed its behaviour would find.
    let stored = dir
        .path()
        .join("st")
        .join("runs")
        .join(&id)
        .join("result.json");
    let hash = line_id_run.json()["runs"][0]["trace"]["stream_hash"]
        .as_str()
        .unwrap()
        .to_owned();
    let altered = std::fs::read_to_string(&stored)
        .unwrap()
        .replace(&hash, &"0".repeat(64));
    std::fs::write(&stored, altered).unwrap();
    dir.write("file", "x");

    let scenarios: [(&str, &[&str], i32); 12] = [
        ("describe", &["describe"], 0),
        ("describe", &["describe", "--bad"], 1),
        ("schema", &["schema", "model"], 0),
        ("schema", &["schema", "nope"], 1),
        ("validate", &["validate", "line.yaml"], 0),
        ("validate", &["validate", "unseeded.yaml", "--bad"], 1),
        ("validate", &["validate", "nothing.yaml"], 7),
        ("run", &["run", "line.yaml"], 0),
        ("run", &["run", "unseeded.yaml"], 1),
        (
            "run",
            &["run", "line.yaml", "--store", "st", "--no-reuse"],
            2,
        ),
        (
            "run",
            &["run", "line.yaml", "--max-events", "2", "--no-reuse"],
            3,
        ),
        ("run", &["run", "line.yaml", "--store", "file"], 7),
    ];
    let mut reached: BTreeSet<(&str, i128)> = BTreeSet::new();
    for (name, args, want) in scenarios {
        let outcome = dir.taktsim(args);
        assert_eq!(outcome.code, want, "{args:?}: {}", outcome.stderr);
        reached.insert((name, i128::from(want)));
    }
    // The invariant-violation path, which no input reaches: the `__test-panic`
    // feature, which `--all-features` and CI turn on, asks for it.
    let commands = ["describe", "schema", "validate", "run"];
    if cfg!(feature = "__test-panic") {
        let asked: [&[&str]; 4] = [
            &["describe"],
            &["schema", "model"],
            &["validate", "line.yaml"],
            &["run", "line.yaml"],
        ];
        for (name, args) in commands.into_iter().zip(asked) {
            let out = panicking(&dir, args);
            assert_eq!(out.code, 101, "{args:?}: {}", out.stderr);
            reached.insert((name, 101));
        }
    }
    let documented: BTreeSet<(&str, i128)> = ["describe", "schema", "validate", "run"]
        .into_iter()
        .flat_map(|name| {
            command(&description, name)["exit_codes"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |c| (name, code_of(c)))
        })
        .collect();
    // Exit 4 needs a signal: `a_signal_exits_4_with_the_finished_runs`, under unix. On
    // Windows the library's flag is tested instead, and the gap is stated in the PR.
    let mut elsewhere: BTreeSet<(&str, i128)> =
        BTreeSet::from([("describe", 7), ("schema", 7), ("run", 4)]);
    if !cfg!(feature = "__test-panic") {
        elsewhere.extend(commands.map(|name| (name, 101)));
    }
    let not_reached: BTreeSet<_> = documented.difference(&reached).copied().collect();
    assert_eq!(not_reached, elsewhere, "the rest are covered here");
    let not_documented: Vec<_> = reached.difference(&documented).collect();
    assert_eq!(not_documented.len(), 0, "{not_documented:?}");
}

/// The binary run in `dir` with a panic asked for, under `--format json`.
#[allow(clippy::unwrap_used)] // Test helper.
fn panicking(dir: &Dir, args: &[&str]) -> support::Outcome {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(args)
        .args(["--format", "json"])
        .current_dir(dir.path())
        .env("TAKTSIM_TEST_PANIC", "1")
        .output()
        .unwrap();
    support::Outcome {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// Every command can reach the invariant-violation path of ADR-0007, so each lists
/// 101 and the `internal.*` types (ADR-0024 §9: per command the codes it can give);
/// an agent that handles exactly what `describe` lists is not told it cannot happen.
#[test]
fn every_command_lists_the_invariant_violation_path() {
    let description = describe();
    for name in ["describe", "schema", "validate", "run"] {
        let exits = command(&description, name)["exit_codes"]
            .as_array()
            .unwrap();
        let internal = exits
            .iter()
            .find(|e| e["code"] == Json::from(101))
            .unwrap_or_else(|| panic!("{name} does not list 101"));
        assert_eq!(
            internal["error_types"],
            Json::Array(vec![Json::from("internal.*")]),
            "{name}"
        );
    }
    // The prefix decides the code (ADR-0047 §4): an `internal.*` error is a bug in
    // taktsim, exit 101 on every command, never listed under another code.
    for entry in description["commands"].as_array().unwrap() {
        for exit in entry["exit_codes"].as_array().unwrap() {
            if exit["code"] == Json::from(101) {
                continue;
            }
            for kind in exit["error_types"].as_array().unwrap() {
                assert!(
                    !kind.as_str().unwrap().starts_with("internal."),
                    "{} lists {kind} under {}",
                    entry["name"],
                    exit["code"]
                );
            }
        }
    }
    if cfg!(feature = "__test-panic") {
        let dir = Dir::new().with_line();
        for args in [
            &["describe"][..],
            &["schema", "model"][..],
            &["validate", "line.yaml"][..],
            &["run", "line.yaml"][..],
        ] {
            let out = panicking(&dir, args);
            assert_eq!(out.code, 101, "{args:?}");
            assert_eq!(out.lines()[0]["type"], "internal.panic", "{args:?}");
        }
    }
}

/// Stdout that cannot be written is an I/O failure, not a success that said nothing.
#[cfg(target_os = "linux")]
#[test]
fn a_stdout_that_cannot_be_written_exits_7() {
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    for args in [&["describe"][..], &["schema", "model"][..]] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_taktsim"))
            .args(args)
            .stdout(full.try_clone().unwrap())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(7), "{args:?}");
    }
}

/// Issue #181, finding 30: the `run.threads` line says how many replications ran at
/// once, never more than the list let run. Two seeds: the first runs alone, as
/// ADR-0025 §8's warm-up, and the second after it, so one at a time, however many
/// cores and `--threads` there are; ten seeds at most nine. Before, it said the
/// window, the cores here ("12 replications ran at once" for ten seeds).
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn the_threads_line_counts_what_ran_at_once() {
    let at_once = |seeds: &str| {
        let dir = Dir::new().with_line();
        let args = ["run", "line.yaml", "--seed", seeds, "--threads", "64"];
        let outcome = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        let line = outcome
            .lines()
            .into_iter()
            .find(|line| line["type"].as_str() == Some("run.threads"))
            .unwrap();
        line["message"]
            .as_str()
            .unwrap()
            .strip_suffix(" replications ran at once")
            .unwrap()
            .parse::<usize>()
            .unwrap()
    };
    assert_eq!(at_once("1..2"), 1);
    let ten = at_once("1..10");
    assert!((1..=9).contains(&ten), "{ten}");
}

/// Issue #162: `describe` lists every progress line that a run prints.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn describe_lists_the_progress_lines_of_a_run() {
    let dir = Dir::new().with_line();
    let description = dir.taktsim(&["describe", "run"]).json();
    let listed = description["commands"][0]["progress_types"].clone();
    let listed = listed.as_array().unwrap();
    let args = ["run", "line.yaml", "--seed", "1..2", "--no-traces"];
    let outcome = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let lines = outcome.lines();
    let printed: Vec<&Json> = lines
        .iter()
        .filter(|line| line["kind"].as_str() == Some("progress"))
        .map(|line| &line["type"])
        .collect();
    assert_eq!(printed.len(), 4, "{}", outcome.stderr);
    assert!(
        printed.iter().all(|line| listed.contains(line)),
        "{printed:?}"
    );
}

/// `--threads` and `--max-memory-mib` change how fast, never a byte of stdout; zero or
/// a word is an argument error, and one run warns that they are unused.
#[test]
fn parallel_flags_change_no_byte() {
    let list = ["run", "line.yaml", "--seed", "1..4", "--format", "json"];
    let one = Dir::new().with_line();
    let serial = one.taktsim(&[&list[..], &["--threads", "1"]].concat());
    assert_eq!(serial.code, 0, "{}", serial.stderr);
    let many = Dir::new().with_line();
    let parallel =
        many.taktsim(&[&list[..], &["--threads", "4", "--max-memory-mib", "4096"]].concat());
    assert_eq!(parallel.code, 0, "{}", parallel.stderr);
    // One machine, so even `provenance.platform` is the same.
    assert_eq!(serial.stdout, parallel.stdout);
    assert!(serial.stderr.contains("run.threads"), "{}", serial.stderr);

    let dir = Dir::new().with_line();
    for args in [
        &["run", "line.yaml", "--threads", "0", "--format", "json"][..],
        &[
            "run",
            "line.yaml",
            "--max-memory-mib",
            "0",
            "--format",
            "json",
        ][..],
        &["run", "line.yaml", "--threads", "many", "--format", "json"][..],
    ] {
        let outcome = dir.taktsim(args);
        assert_eq!(outcome.code, 1, "{args:?}");
        assert_eq!(outcome.stdout, "");
        let line = &outcome.lines()[0];
        assert!(
            line["type"].as_str().unwrap().starts_with("args."),
            "{line}"
        );
        assert_eq!(line["path"], args[2], "{line}");
    }
    let unused = dir.taktsim(&["run", "line.yaml", "--threads", "2", "--format", "json"]);
    assert_eq!(unused.code, 0, "{}", unused.stderr);
    let warned = unused
        .lines()
        .into_iter()
        .any(|line| line["type"] == "run.flag_unused" && line["path"] == "--threads");
    assert!(warned, "{}", unused.stderr);
}

#[test]
fn event_limit_is_partial_and_exits_3() {
    let dir = Dir::new().with_line();
    let outcome = dir.taktsim(&["run", "line.yaml", "--max-events", "5", "--format", "json"]);
    assert_eq!(outcome.code, 3, "{}", outcome.stderr);
    let result = outcome.json();
    assert_eq!(result["complete"], false);
    assert_eq!(result["stop_reason"], "event_limit");
    assert_eq!(result["experiment_id"], Json::Null);
    assert_eq!(result["runs"][0]["run_id"], Json::Null);
    assert_eq!(result["runs"][0]["trace"], Json::Null);
    assert_eq!(result["runs"][0]["seed"], Json::from(42));
    let runs = dir.path().join(".taktsim").join("runs");
    assert_eq!(std::fs::read_dir(runs).unwrap().count(), 0);
}

/// `schema all` and `schema model` print the committed bytes; a component type
/// prints its entry; each document has its schema.
#[test]
fn schema_prints_what_is_committed() {
    let dir = Dir::new();
    let committed = std::fs::read_to_string(repo(&["schemas", "model", "1.0.json"])).unwrap();
    for name in ["all", "model"] {
        assert_eq!(dir.taktsim(&["schema", name]).stdout, committed, "{name}");
    }
    let description = describe();
    assert_eq!(
        dir.taktsim(&["schema", "error"]).json(),
        description["error_schema"]
    );
    assert_eq!(
        dir.taktsim(&["schema", "describe"]).json(),
        description["schema"]
    );
    // The keys of a document come before the definitions it refers to (issue #181,
    // finding 3), so a reader whose shell cuts the text sees them.
    let result = dir.taktsim(&["schema", "result"]).stdout;
    assert!(result.find("\"properties\"") < result.find("\"$defs\""));
    for name in ["Buffer", "Machine", "Sink", "Source"] {
        let schema = dir.taktsim(&["schema", name]).json();
        assert_eq!(schema["properties"]["type"]["const"], name);
        let checker = Checker { root: &schema };
        let entry = Json::object([("id", Json::from("x")), ("type", Json::from(name))]);
        // A Sink needs nothing more; a Buffer and a Machine do.
        assert_eq!(
            checker.valid(&schema, &entry),
            matches!(name, "Sink" | "Source"),
            "{name}"
        );
    }
    let unknown = dir.taktsim(&["schema", "Conveyor", "--format", "json"]);
    assert_eq!(unknown.code, 1);
    assert_eq!(unknown.stdout, "");
    let line = &unknown.lines()[0];
    assert_eq!(line["type"], "args.unknown_schema");
    assert!(line["allowed"].as_str().unwrap().contains("Machine"));
}

/// A real SIGINT cuts the running replication; the finished ones count, the document
/// says `cancelled` and the exit code is 4 (ADR-0025 §9).
#[cfg(unix)]
#[allow(clippy::unwrap_used)] // Test helper.
fn interrupted(dir: &Dir, args: &[&str]) -> support::Outcome {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let child = Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(args)
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Once a replication is in the store, the handler is installed and the next one
    // runs.
    let runs = dir.path().join(".taktsim").join("runs");
    let started = Instant::now();
    while std::fs::read_dir(&runs).map_or(0, Iterator::count) == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(120),
            "no run finished"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let killed = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let output = child.wait_with_output().unwrap();
    support::Outcome {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// A list long enough to be interrupted in a test build.
#[cfg(unix)]
const SLOW: [&str; 9] = [
    "run",
    "line.yaml",
    "--seed",
    "1..3",
    "--horizon",
    "900h",
    "--format",
    "json",
    "--no-reuse",
];

#[cfg(unix)]
#[test]
fn a_signal_exits_4_with_the_finished_runs() {
    let dir = Dir::new().with_line();
    let outcome = interrupted(&dir, &SLOW);
    assert_eq!(outcome.code, 4, "{}", outcome.stderr);
    let result = outcome.json();
    assert_eq!(result["complete"], false);
    assert_eq!(result["stop_reason"], "cancelled");
    let counted = result["runs"].as_array().unwrap().len();
    assert!((1..3).contains(&counted), "{counted}");
    // Not kept: a cancelled document is not determined by the model and the run set.
    assert!(!dir.path().join(".taktsim").join("experiments").exists());
}

/// Running the same command again reuses the prefix and gives the bytes of a run that
/// was never interrupted.
#[cfg(unix)]
#[test]
fn interrupted_then_resumed_equals_uninterrupted() {
    let dir = Dir::new().with_line();
    let first = interrupted(&dir, &SLOW);
    assert_eq!(first.code, 4, "{}", first.stderr);
    let resumed = dir.taktsim(&SLOW[..8]);
    assert_eq!(resumed.code, 0, "{}", resumed.stderr);
    let fresh = Dir::new().with_line();
    let whole = fresh.taktsim(&SLOW[..8]);
    assert_eq!(whole.code, 0, "{}", whole.stderr);
    assert_eq!(resumed.stdout, whole.stdout);
}

/// Each command says what it is for, in one sentence of its own: a doc comment that
/// slips onto the next command shows as a second sentence here and leaves the first
/// command without one (the review of PR #116).
#[test]
fn every_command_has_a_purpose_of_its_own() {
    let description = describe();
    let purposes: Vec<(&str, &str)> = description["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["name"].as_str().unwrap(), c["purpose"].as_str().unwrap()))
        .collect();
    for (name, purpose) in &purposes {
        assert!(!purpose.is_empty(), "{name} has no purpose");
        let mut chars = purpose.chars().peekable();
        let mut second_sentence = false;
        while let Some(c) = chars.next() {
            if c == '.' && chars.next() == Some(' ') {
                second_sentence |= chars.peek().is_some_and(char::is_ascii_uppercase);
            }
        }
        assert!(!second_sentence, "{name}: {purpose}");
        for (other, theirs) in &purposes {
            assert!(
                name == other || !purpose.starts_with(theirs),
                "{name}'s purpose starts with {other}'s: {purpose}"
            );
        }
    }
    // `--help` lists every top-level command, the groups too, with a description.
    let help = Dir::new().taktsim(&["--help"]).stdout;
    let listed: Vec<&str> = help
        .split("Commands:\n")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap()
        .lines()
        .collect();
    assert!(listed.len() >= 8, "{help}");
    for line in listed {
        let mut words = line.split_whitespace();
        let name = words.next().unwrap();
        assert!(
            words.next().is_some(),
            "`{name}` has no description in --help"
        );
    }
}
