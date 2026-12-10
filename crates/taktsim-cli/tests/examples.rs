//! Every documented example accepted, every malformed one rejected with a
//! path-level JSON error and the documented exit code (roadmap M7, spec §7).

mod support;

use std::fmt::Write as _;
use std::path::PathBuf;

use support::{Dir, parse, repo};
use taktsim_model::Json;

/// Splits an example into its words as a shell does, without the binary's name: at
/// spaces, except inside double quotes, which are taken away. A filter is the one
/// value that holds spaces, so an agent can run each example as it stands.
#[allow(clippy::unwrap_used)] // Test helper.
fn words(example: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in example.chars() {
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
    assert!(!quoted, "{example}");
    if started {
        words.push(word);
    }
    assert_eq!(words.remove(0), "taktsim", "{example}");
    words
}

#[test]
fn every_example_in_describe_runs() {
    let dir = Dir::new().with_line();
    let description = dir.taktsim(&["describe"]).json();
    let commands = description["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 11);
    // A run id and an experiment id are known only after the run: the examples'
    // stand for these.
    let ran = dir
        .taktsim(&["run", "line.yaml", "--format", "json"])
        .json();
    let id = ran["runs"][0]["run_id"].as_str().unwrap().to_owned();
    let experiment = dir
        .taktsim(&["run", "line.yaml", "--seed", "101..102", "--format", "json"])
        .json();
    let experiment = experiment["experiment_id"].as_str().unwrap().to_owned();
    let placeholder = format!("taktsim-core-{}", "0".repeat(64));
    // `compare`'s example: an experiment of a model with a start, three measured shifts
    // and a checks file whose threshold they meet.
    dir.write(
        "compare.yaml",
        "format: \"1.0\"\nmodel: {name: compare}\n\
         experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}\n\
         components: [{id: source, type: Source}, \
         {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 1min, sigma: 0.2}}, {id: sink, type: Sink}]\n\
         flow: [[source, cut, sink]]\n",
    );
    let compared = dir
        .taktsim(&["run", "compare.yaml", "--seed", "1..10", "--format", "json"])
        .json();
    let compared = compared["experiment_id"].as_str().unwrap().to_owned();
    let mut csv = "timestamp,entity,signal,value,unit\n".to_owned();
    for (day, count) in [(2, 470), (3, 480), (4, 490)] {
        writeln!(
            csv,
            "2026-03-{day:02}T14:00:00+01:00,Line,good,{count},parts"
        )
        .unwrap();
    }
    dir.write("measured.csv", &csv);
    dir.write(
        "line.checks.yaml",
        "format: taktsim-checks/1\nperiods: {every: 24h, count: 3}\n\
         checks: [{metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 50%}}]\n",
    );
    let experiment_placeholder = format!("exp-{}", "0".repeat(64));
    // `what-if`'s second experiment.
    let second = dir
        .taktsim(&["run", "line.yaml", "--seed", "103..104", "--format", "json"])
        .json();
    let second = second["experiment_id"].as_str().unwrap().to_owned();
    let second_placeholder = format!("exp-{}", "1".repeat(64));
    for command in commands {
        let example = command["example"].as_str().unwrap();
        // `store remove` may come before `compare`: each has its own experiment.
        let stands_for = if example.starts_with("taktsim compare") {
            &compared
        } else {
            &experiment
        };
        let example = example
            .replace(&placeholder, &id)
            .replace(&experiment_placeholder, stands_for)
            .replace(&second_placeholder, &second);
        let words = words(&example);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&words);
        assert_eq!(outcome.code, 0, "{example}: {}", outcome.stderr);
        assert!(!outcome.stdout.is_empty(), "{example} prints a result");
    }
}

/// Each YAML block of a Markdown file, with the label of the panel it stands in:
/// the reader of `crates/taktsim-components/tests/docs_examples.rs`.
fn yaml_blocks(markdown: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    let mut label = String::new();
    for line in markdown.lines() {
        match (&mut current, line.trim_start()) {
            (None, "```yaml") => current = Some(String::new()),
            (Some(block), "```") => {
                blocks.push((label.clone(), std::mem::take(block)));
                current = None;
            }
            (Some(block), _) => {
                block.push_str(line);
                block.push('\n');
            }
            (None, text) => {
                if text.contains("ts-label") {
                    text.clone_into(&mut label);
                }
            }
        }
    }
    blocks
}

/// What a page's fragment needs around it to be a whole model, as in the reader
/// above; `None` for what is no list of components.
fn whole(block: &str) -> Option<String> {
    if block.starts_with("format:") {
        return Some(block.to_owned());
    }
    let list: Vec<&str> = block
        .lines()
        .skip_while(|line| *line == "components:")
        .take_while(|line| line.starts_with(' '))
        .collect();
    let ids: Vec<&str> = list
        .iter()
        .filter_map(|line| line.trim_start().strip_prefix("- id:"))
        .map(str::trim)
        .collect();
    if ids.is_empty() {
        return None;
    }
    Some(format!(
        "format: \"1.0\"\nmodel: {{name: fragment}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
         components:\n  - {{id: source, type: Source, interarrival: 1min}}\n{}\n  - {{id: sink, type: Sink}}\n\
         flow:\n  - [source, {}, sink]\n",
        list.join("\n"),
        ids.join(", ")
    ))
}

#[test]
fn every_yaml_block_of_the_docs_validates() {
    let dir = Dir::new();
    let mut pages: Vec<PathBuf> = std::fs::read_dir(repo(&["docs", "concepts"]))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    pages.sort();
    pages.push(repo(&["README.md"]));
    pages.push(repo(&["docs", "introduction.md"]));
    let (mut checked, mut waiting) = (0, 0);
    for page in &pages {
        let text = std::fs::read_to_string(page).unwrap();
        for (label, block) in yaml_blocks(&text) {
            let Some(model) = whole(&block) else {
                // `flow:` alone, or a section of a later tier.
                waiting += 1;
                continue;
            };
            if label.contains("v0.2") {
                waiting += 1;
                continue;
            }
            dir.write("block.yaml", &model);
            let outcome = dir.taktsim(&["validate", "block.yaml", "--format", "json"]);
            assert_eq!(
                outcome.code,
                0,
                "{}:\n{block}\n{}",
                page.display(),
                outcome.stderr
            );
            assert_eq!(outcome.json()["valid"], true);
            checked += 1;
        }
    }
    // The concept pages as counted in the components' reader, the README and the
    // introduction.
    assert!(checked >= 9, "{checked}");
    assert_eq!(waiting, 3);
}

/// The first model of the README and the introduction runs, not only validates.
#[test]
fn the_readme_and_the_introduction_run() {
    for page in [repo(&["README.md"]), repo(&["docs", "introduction.md"])] {
        let dir = Dir::new();
        let text = std::fs::read_to_string(&page).unwrap();
        let (_, block) = &yaml_blocks(&text)[0];
        dir.write("readme.yaml", block);
        let outcome = dir.taktsim(&["run", "readme.yaml", "--seed", "42", "--format", "json"]);
        assert_eq!(outcome.code, 0, "{}: {}", page.display(), outcome.stderr);
        assert_eq!(outcome.json()["complete"], true);
    }
}

/// The README says what `run` prints for its model today: counts from one seed, each
/// without an error bound, and throughput and WIP later (ADR-0024 §4). Once `run`
/// reports what the model observes, or gives a number an error bound, this fails
/// until the README says so.
#[test]
fn the_readme_says_what_run_reports() {
    let text = std::fs::read_to_string(repo(&["README.md"])).unwrap();
    let (_, block) = &yaml_blocks(&text)[0];
    let dir = Dir::new();
    dir.write("readme.yaml", block);
    let outcome = dir.taktsim(&["run", "readme.yaml", "--format", "json"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let result = outcome.json();
    // The prose as one line: a note's lines start with `>`.
    let prose = text
        .replace("\n>", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(!prose.contains("not built yet"), "`run` is built");
    let unreported: Vec<&str> = result["unreported"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["observable"].as_str().unwrap())
        .collect();
    assert_eq!(
        prose.contains("Throughput and WIP with confidence intervals come with replications"),
        unreported == ["throughput(sink)", "wip(buf1)"],
        "not reported: {unreported:?}"
    );
    let kinds: Vec<&str> = result["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["values"].as_array().unwrap())
        .flat_map(|v| v["accuracy"].as_array().unwrap())
        .map(|a| a["kind"].as_str().unwrap())
        .collect();
    assert_ne!(kinds.len(), 0, "the model reports some number");
    assert_eq!(
        prose.contains("each marked as having no error bound"),
        kinds.iter().all(|k| *k == "none"),
        "accuracy: {kinds:?}"
    );
}

#[test]
fn malformed_models_exit_1_with_a_path() {
    let corpus = repo(&["crates", "taktsim-components", "tests", "data", "malformed"]);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(corpus)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    assert!(paths.len() >= 40);
    let dir = Dir::new();
    for path in paths {
        let name = path.display().to_string();
        let outcome = dir.taktsim(&["validate", &name, "--format", "json"]);
        assert_eq!(outcome.code, 1, "{name}: {}", outcome.stderr);
        // The report on stdout, and each error on stderr.
        let report = outcome.json();
        assert_eq!(report["valid"], false, "{name}");
        assert_eq!(report["model_hash"], Json::Null, "{name}");
        let errors = report["errors"].as_array().unwrap();
        let lines = outcome.lines();
        assert_eq!(errors, lines.as_slice(), "{name}");
        assert_ne!(lines.len(), 0, "{name}");
        for line in &lines {
            assert_eq!(line["kind"], "error", "{name}");
            assert!(
                line["type"].as_str().unwrap().starts_with("model."),
                "{name}: {line}"
            );
            let at = line["path"].as_str().unwrap();
            assert!(!at.is_empty() && at != "(document)", "{name}: {line}");
            assert!(line["found"].as_str().is_some(), "{name}: {line}");
            assert!(line["allowed"].as_str().is_some(), "{name}: {line}");
            assert_eq!(line["file"].as_str(), Some(name.as_str()), "{name}");
            assert!(line["line"] != Json::Null, "{name}: {line}");
        }
        // `run` refuses it the same way, and nothing starts.
        let run = dir.taktsim(&["run", &name, "--format", "json"]);
        assert_eq!(run.code, 1, "{name}");
        assert_eq!(run.stdout, "", "{name}");
        assert_eq!(run.lines(), lines, "{name}");
    }
    assert!(dir.store_is_empty());
}

/// Invocations that are refused: the arguments, the error type and its path.
fn malformed() -> [(&'static [&'static str], &'static str, &'static str); 20] {
    [
        (&[], "args.missing_command", "<command>"),
        (&["simulate"], "args.unknown_command", "<command>"),
        (&["run"], "args.missing_argument", "<model>"),
        (&["validate"], "args.missing_argument", "<model>"),
        (&["schema"], "args.missing_argument", "<type>"),
        (
            &["run", "line.yaml", "extra"],
            "args.unknown_argument",
            "<model>",
        ),
        (
            &["run", "line.yaml", "--sed", "1"],
            "args.unknown_argument",
            "--sed",
        ),
        (
            &["run", "line.yaml", "--seed"],
            "args.invalid_value",
            "--seed",
        ),
        (
            &["run", "line.yaml", "--seed", "x"],
            "args.invalid_value",
            "--seed",
        ),
        (
            &["run", "line.yaml", "--seed", "-1"],
            "args.invalid_value",
            "--seed",
        ),
        // From M8, `--seed` repeats for a list; a seed twice is the mistake.
        (
            &["run", "line.yaml", "--seed", "1", "--seed", "1"],
            "run.duplicate_seed",
            "--seed",
        ),
        (
            &["run", "line.yaml", "--horizon", "1h", "--horizon", "2h"],
            "args.repeated",
            "--horizon",
        ),
        (
            &["run", "line.yaml", "--seed", "1..x"],
            "args.invalid_value",
            "--seed",
        ),
        (
            &["run", "line.yaml", "--seed", "5..1"],
            "run.seed_out_of_range",
            "--seed",
        ),
        (
            &["run", "line.yaml", "--seed", "0..9007199254740991"],
            "run.budget_too_large",
            "--seed",
        ),
        (
            &["run", "line.yaml", "--max-runs", "0"],
            "args.invalid_value",
            "--max-runs",
        ),
        (
            &["run", "line.yaml", "--seed", "1..20", "--max-runs", "19"],
            "run.budget_too_small",
            "--max-runs",
        ),
        (
            &["run", "line.yaml", "--horizon", "5"],
            "args.invalid_value",
            "--horizon",
        ),
        (
            &["run", "line.yaml", "--max-events", "x"],
            "args.invalid_value",
            "--max-events",
        ),
        (
            &["run", "line.yaml", "--format", "yaml"],
            "args.invalid_value",
            "--format",
        ),
    ]
}

/// Each of these exits 1 with an empty stdout and one typed line at its path.
#[test]
fn malformed_invocations_exit_1_at_their_path() {
    let dir = Dir::new().with_line();
    for (args, error_type, path) in malformed() {
        let mut args = args.to_vec();
        if !args.contains(&"--format") {
            args.extend(["--format", "json"]);
        }
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 1, "{args:?}: {}", outcome.stderr);
        assert_eq!(outcome.stdout, "", "{args:?}");
        let raw = outcome.stderr.lines().next().unwrap_or_default();
        // A bad `--format` has no format to speak in: the line is for a person.
        let line = if raw.starts_with('{') {
            parse(raw)
        } else {
            assert!(args.contains(&"yaml"), "{args:?}: {}", outcome.stderr);
            assert!(raw.contains(error_type) && raw.contains(path), "{raw}");
            continue;
        };
        assert_eq!(line["type"], error_type, "{args:?}: {line}");
        assert_eq!(line["path"], path, "{args:?}: {line}");
    }
    // No model file, a model of another kind: the file's problem, at the model.
    let missing = dir.taktsim(&["run", "nothing.yaml", "--format", "json"]);
    assert_eq!(missing.code, 7);
    assert_eq!(missing.lines()[0]["path"], "<model>");
    dir.write("model.txt", "x");
    let kind = dir.taktsim(&["run", "model.txt", "--format", "json"]);
    assert_eq!(kind.code, 1);
    assert_eq!(kind.lines()[0]["example"], "line-a.yaml");
    // A zero horizon and a seed beyond the exact range: refused, with an example.
    let zero = dir.taktsim(&["run", "line.yaml", "--horizon", "0s", "--format", "json"]);
    assert_eq!(zero.code, 1);
    assert_eq!(zero.lines()[0]["path"], "--horizon");
    let big = dir.taktsim(&[
        "run",
        "line.yaml",
        "--seed",
        "9007199254740992",
        "--format",
        "json",
    ]);
    assert_eq!(big.code, 1);
    assert_eq!(big.lines()[0]["type"], "run.seed_out_of_range");
}

/// ADR-0022's load rule (vocabulary, question 20 a): an on-demand Source fills at
/// most 65,535 buffer places, so 40,000 and 30,000 places behind one are refused
/// at the larger buffer's `capacity`. The CLI shows it as any model error: exit 1,
/// at its path, with the line and column, from `validate` and `run` alike.
#[test]
fn an_on_demand_source_filling_too_many_places_exits_1_at_the_capacity() {
    let model = repo(&[
        "crates",
        "taktsim-components",
        "tests",
        "data",
        "malformed",
        "flow-on-demand-buffers-too-large.yaml",
    ]);
    let name = model.display().to_string();
    let dir = Dir::new();
    for command in ["validate", "run"] {
        let outcome = dir.taktsim(&[command, &name, "--format", "json"]);
        assert_eq!(outcome.code, 1, "{command}: {}", outcome.stderr);
        let lines = outcome.lines();
        assert_eq!(lines.len(), 1, "{command}: {}", outcome.stderr);
        let line = &lines[0];
        assert_eq!(line["type"], "model.not_allowed", "{command}: {line}");
        assert_eq!(line["path"], "components[1].capacity", "{command}: {line}");
        assert_eq!(line["file"].as_str(), Some(name.as_str()), "{command}");
        assert_eq!(
            (line["line"].clone(), line["column"].clone()),
            (Json::from(6), Json::from(40)),
            "{command}: {line}"
        );
        assert!(line["found"].as_str().is_some(), "{command}: {line}");
        assert!(line["allowed"].as_str().is_some(), "{command}: {line}");
    }
    assert!(dir.store_is_empty());
}

/// A cycle time whose draws almost all round to 0 ns: a gamma of mean 1 s and cv
/// 10⁶, as in `taktsim-components`' `clock_stopped.rs`.
const CLOCK_STOPS: &str = "format: \"1.0\"\n\
model: {name: m, seed: 1}\n\
experiment: {type: terminating, horizon: 1h}\n\
components:\n\
  - {id: source, type: Source}\n\
  - {id: cut, type: Machine, cycle_time: {dist: gamma, mean: 1s, cv: 1000000}}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, cut, sink]\n";

/// ADR-0022 §6, ADR-0024 §9: a run whose clock stops moving, a component that
/// addressed more than 1,000,000 events to itself at one instant, is a failed run,
/// exit 2, `run.clock_stopped`, not `run.stalled` (no events left), and nothing is
/// kept. Its line names the component's entry and the instant, says what was found
/// and what is allowed, and gives one valid value, which does run.
#[test]
fn a_clock_that_stops_moving_exits_2_and_is_not_kept() {
    let dir = Dir::new();
    dir.write("m.yaml", CLOCK_STOPS);
    let outcome = dir.taktsim(&["run", "m.yaml", "--format", "json"]);
    assert_eq!(outcome.code, 2, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "");
    let lines = outcome.lines();
    assert_eq!(lines.len(), 1, "{}", outcome.stderr);
    let line = &lines[0];
    assert_eq!(line["kind"], "error", "{line}");
    assert_eq!(line["type"], "run.clock_stopped", "{line}");
    assert_eq!(line["path"], "components[1]", "{line}");
    assert_eq!(line["time"], "0s", "{line}");
    let found = line["found"].as_str().unwrap();
    assert!(
        found.starts_with("1000001 events `cut` addressed to itself at 0s"),
        "{found}"
    );
    assert!(
        line["allowed"]
            .as_str()
            .unwrap()
            .starts_with("at most 1000000 events"),
        "{line}"
    );
    let example = line["example"].as_str().unwrap();
    assert_eq!(example, "{dist: lognormal, mean: 42s, sigma: 0.08}");
    let runs = dir.path().join(".taktsim").join("runs");
    let kept = std::fs::read_dir(&runs).map_or(0, Iterator::count);
    assert_eq!(kept, 0, "a failed run is not kept");

    // The example, in place of the cycle time, runs.
    dir.write(
        "m.yaml",
        &CLOCK_STOPS.replace("{dist: gamma, mean: 1s, cv: 1000000}", example),
    );
    let fixed = dir.taktsim(&["run", "m.yaml", "--format", "json"]);
    assert_eq!(fixed.code, 0, "{}", fixed.stderr);
}

/// Sixteen Sources each releasing a batch of `first` (for `s00`) or 65,535 parts at
/// 1 h into one Machine: with 65,535, 1,048,560 items alive at once, past the limit
/// of 1,000,000 (ADR-0028). The model loads; each batch is within its own limit.
#[allow(clippy::unwrap_used)] // Test helper.
fn flood(first: &str) -> String {
    use std::fmt::Write as _;
    let (mut sources, mut edges) = (String::new(), String::new());
    for i in 0..16 {
        let batch = if i == 0 { first } else { "batch: 65535 parts" };
        writeln!(
            sources,
            "  - {{id: s{i:02}, type: Source, interarrival: 1h, {batch}}}"
        )
        .unwrap();
        writeln!(edges, "  - [s{i:02}, cut]").unwrap();
    }
    format!(
        "format: \"1.0\"\nmodel: {{name: m, seed: 1}}\nexperiment: {{type: terminating, horizon: 2h}}\n\
         components:\n{sources}  - {{id: cut, type: Machine, cycle_time: 1h}}\n  - {{id: sink, type: Sink}}\n\
         flow:\n{edges}  - [cut, sink]\n"
    )
}

/// ADR-0028: more than 1,000,000 items alive at once is a failed run, exit 2,
/// `run.too_many_items`, and nothing is kept. Its line names where the items pile
/// up, the instant and the count, says what was found and what is allowed, and
/// gives one value valid at its path, which then runs; the text says it once,
/// readably. `validate` is unchanged: the model loads. The items are in Sources'
/// batches, so the path is a Source and the example a `batch`.
#[test]
fn too_many_items_alive_exits_2_and_is_not_kept() {
    let dir = Dir::new();
    dir.write("m.yaml", &flood("batch: 65535 parts"));
    let validated = dir.taktsim(&["validate", "m.yaml", "--format", "json"]);
    assert_eq!(validated.code, 0, "{}", validated.stderr);

    let outcome = dir.taktsim(&["run", "m.yaml", "--format", "json"]);
    assert_eq!(outcome.code, 2, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "");
    let lines = outcome.lines();
    assert_eq!(lines.len(), 1, "{}", outcome.stderr);
    let line = &lines[0];
    assert_eq!(line["kind"], "error", "{line}");
    assert_eq!(line["type"], "run.too_many_items", "{line}");
    assert_eq!(line["path"], "components[0]", "{line}");
    assert_eq!(line["time"], "1h", "{line}");
    assert_eq!(line["items_alive"].as_f64(), Some(1_048_560.0), "{line}");
    assert_eq!(
        line["found"], "1048560 items alive at 1h, 65535 of them in `s00`; `s15` created the last",
        "{line}"
    );
    assert!(
        line["allowed"]
            .as_str()
            .unwrap()
            .starts_with("at most 1000000 items alive at once"),
        "{line}"
    );
    assert_eq!(line["example"], "batch: 1 parts", "{line}");
    assert!(
        line["message"]
            .as_str()
            .unwrap()
            .starts_with("1048560 items alive at 1h, more than the 1000000 a run allows"),
        "{line}"
    );
    assert_eq!(line["recent"], Json::Null, "{line}");
    let runs = dir.path().join(".taktsim").join("runs");
    let kept = std::fs::read_dir(&runs).map_or(0, Iterator::count);
    assert_eq!(kept, 0, "a failed run is not kept");

    let text = dir.taktsim(&["run", "m.yaml"]);
    assert_eq!(text.code, 2, "{}", text.stderr);
    assert!(
        text.stderr.starts_with(
            "error[run.too_many_items] components[0]: 1048560 items alive at 1h, more than the \
             1000000 a run allows at once; `s00` holds 65535 of them"
        ),
        "{}",
        text.stderr
    );
    assert!(
        text.stderr.contains("\n  example: batch: 1 parts\n"),
        "{}",
        text.stderr
    );

    // The example, in the entry at the path, runs.
    dir.write("m.yaml", &flood("batch: 1 parts"));
    let fixed = dir.taktsim(&["run", "m.yaml", "--format", "json"]);
    assert_eq!(fixed.code, 0, "{}", fixed.stderr);
}

/// What `validate` says of `model`: its exit code and its first error's type, if any.
#[allow(clippy::unwrap_used)] // Test helper.
fn validated(dir: &Dir, model: &str) -> (i32, Option<String>) {
    dir.write("page.yaml", model);
    let outcome = dir.taktsim(&["validate", "page.yaml", "--format", "json"]);
    let first = outcome
        .lines()
        .first()
        .map(|line| line["type"].as_str().unwrap().to_owned());
    (outcome.code, first)
}

/// Every model on the try-it page loads and runs, so a model there that stops loading
/// fails CI: its five whole models, and step 5's `experiment` in place of the first
/// one's. The mistakes the page asks for, written as changes to a valid model, are
/// refused as it says, step 7's steady-state run states the warm-up the page shows,
/// step 8's queue prints the lines the page compares with the formula, step 11's
/// query takes the run id as the text output prints it, and step 12's Inspection
/// prints the lines the page shows.
#[test]
fn every_model_on_the_try_it_page_runs() {
    let text = std::fs::read_to_string(repo(&["docs", "try-it.md"])).unwrap();
    let blocks: Vec<String> = yaml_blocks(&text).into_iter().map(|(_, b)| b).collect();
    let models: Vec<&String> = blocks.iter().filter(|b| b.starts_with("format:")).collect();
    let experiments: Vec<&String> = blocks
        .iter()
        .filter(|b| b.starts_with("experiment:"))
        .collect();
    let sources: Vec<&String> = blocks
        .iter()
        .filter(|b| b.starts_with("# all three files"))
        .collect();
    // A new block must be one of these three kinds, or this test must learn it.
    assert_eq!(
        (models.len(), experiments.len(), sources.len(), blocks.len()),
        (6, 2, 1, 9),
        "{blocks:?}"
    );
    let dir = Dir::new();
    for model in &models {
        assert_eq!(validated(&dir, model), (0, None), "{model}");
        let outcome = dir.taktsim(&["run", "page.yaml", "--format", "json"]);
        assert_eq!(outcome.code, 0, "{model}\n{}", outcome.stderr);
        assert_eq!(outcome.json()["complete"], true);
    }

    let line = models[0];
    let one_line = line.lines().find(|l| l.starts_with("experiment:")).unwrap();
    let precise = line.replace(&format!("{one_line}\n"), experiments[0]);
    assert_eq!(validated(&dir, &precise), (0, None), "{precise}");
    let outcome = dir.taktsim(&[
        "run",
        "page.yaml",
        "--max-runs",
        "200",
        "--max-seconds",
        "600",
        "--format",
        "json",
    ]);
    assert_eq!(outcome.code, 0, "{precise}\n{}", outcome.stderr);
    assert_eq!(outcome.json()["stop_reason"], "precision_reached");

    // Step 3: a typo in a key.
    let typo = line.replace(
        "cut, type: Machine, cycle_time",
        "cut, type: Machine, cycle_tme",
    );
    assert_ne!(&typo, line);
    let (code, _) = validated(&dir, &typo);
    assert_eq!(code, 1);
    let outcome = dir.taktsim(&["validate", "page.yaml", "--format", "json"]);
    assert!(
        outcome
            .lines()
            .iter()
            .any(|l| l["type"] == "model.unknown_field"),
        "{}",
        outcome.stderr
    );
    // Step 6: rework into the loop where new parts also enter it.
    let routed = models[1];
    let looped = routed.replace(
        "split: {cut: 5%, pack: 95%}",
        "split: {weld-1: 5%, pack: 95%}",
    );
    assert_ne!(&looped, routed);
    assert_eq!(
        validated(&dir, &looped),
        (1, Some("model.not_allowed".to_owned()))
    );

    // Step 7: twenty runs of the line that fills, and the warm-up the page shows.
    let fill = models[2];
    assert_eq!(validated(&dir, fill), (0, None), "{fill}");
    let outcome = dir.taktsim(&["run", "page.yaml", "--seed", "1..20"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let text = std::fs::read_to_string(repo(&["docs", "try-it.md"])).unwrap();
    let shown = text.lines().find(|l| l.starts_with("Warm-up ")).unwrap();
    assert!(
        outcome.stdout.lines().any(|l| l == shown),
        "the page shows `{shown}`, the run says:\n{}",
        outcome.stdout
    );
    // The changes it asks for: a terminating run, a fixed warm-up, and none.
    let terminating = fill
        .replace("type: steady_state", "type: terminating")
        .replace(", warm_up: {detect: mser5}", "");
    assert_eq!(validated(&dir, &terminating), (0, None), "{terminating}");
    let fixed = fill.replace("warm_up: {detect: mser5}", "warm_up: 4h");
    assert_eq!(validated(&dir, &fixed), (0, None), "{fixed}");
    let missing = fill.replace(", warm_up: {detect: mser5}", "");
    assert_ne!(&missing, fill);
    assert_eq!(
        validated(&dir, &missing),
        (1, Some("model.warm_up_required".to_owned()))
    );

    step_8_prints_what_the_page_compares(&dir, models[3], &text);
    step_10_prints_what_the_page_shows_for_each_order(&dir, line, sources[0], &text);
    step_11_queries_the_id_the_text_prints(&dir, line, &text);
    step_12_prints_what_the_page_shows(&dir, models[4], &text);
    step_15_prints_what_the_page_shows(&dir, models[5], &text);
    step_17_prints_what_the_page_shows(&dir, line, &text);
}

/// Step 17: twenty runs of step 2's line print the OEE table the page shows, and the
/// ideal time it asks for gives `weld` the row it shows (ADR-0039).
#[allow(clippy::unwrap_used)] // Test helper.
fn step_17_prints_what_the_page_shows(dir: &Dir, line: &str, page: &str) {
    let step = step_of(page, "17");
    let blocks: Vec<&str> = step
        .split("```text\n")
        .skip(1)
        .map(|block| block.split("```").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), 2, "{step}");
    let command = sh_commands(step);
    assert_eq!(command, ["taktsim run line.yaml --seed 1..20"]);
    assert_eq!(validated(dir, line), (0, None), "{line}");
    let outcome = dir.taktsim(&["run", "page.yaml", "--seed", "1..20"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(blocks[0].lines().count(), 4, "{}", blocks[0]);
    for shown in blocks[0].lines() {
        assert!(
            outcome.stdout.lines().any(|l| l == shown),
            "the page shows `{shown}`, the run says:\n{}",
            outcome.stdout
        );
    }
    // The page's reading of the machine table: `cut` is `idle` 35 % of the time.
    assert!(
        outcome
            .stdout
            .lines()
            .any(|l| l.starts_with("cut      34.6 ± 0.9 %")),
        "{}",
        outcome.stdout
    );
    assert!(step.contains("`cut` is `idle` 35 % of the time"));
    assert!(
        outcome.stdout.contains("Machine          idle "),
        "{}",
        outcome.stdout
    );
    // The notes say why performance is about 100 %.
    assert!(
        outcome
            .stdout
            .contains("Performance: no ideal time is stated"),
        "{}",
        outcome.stdout
    );
    // `ideal_cycle_time: 40s` beside `mttr: 10min`.
    let key = "ideal_cycle_time: 40s";
    assert!(step.contains(&format!("`{key}`")) && step.contains("`mttr: 10min`"));
    let ideal = line.replace("mttr: 10min}", &format!("mttr: 10min, {key}}}"));
    assert_ne!(ideal, line);
    assert_eq!(validated(dir, &ideal), (0, None), "{ideal}");
    let outcome = dir.taktsim(&["run", "page.yaml", "--seed", "1..20"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let row = blocks[1].trim_end();
    assert!(row.starts_with("weld ") && !row.contains('\n'), "{row}");
    assert!(
        outcome.stdout.lines().any(|l| l == row),
        "the page shows `{row}`, the run says:\n{}",
        outcome.stdout
    );
    // An ideal time above the mean is refused, as the page says.
    let above = line.replace("mttr: 10min}", "mttr: 10min, ideal_cycle_time: 50s}");
    assert_eq!(
        validated(dir, &above),
        (1, Some("model.not_allowed".to_owned()))
    );
}

/// Step 15: the line on two shifts prints the lines the page shows, and the three
/// changes it asks for do what it says (ADR-0037).
#[allow(clippy::unwrap_used)] // Test helper.
fn step_15_prints_what_the_page_shows(dir: &Dir, model: &str, page: &str) {
    assert_eq!(validated(dir, model), (0, None), "{model}");
    let outcome = dir.taktsim(&["run", "page.yaml"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let step = step_of(page, "15");
    // The first two `text` blocks are this run's; the third is the planned stop's
    // what-if, which `what_if.rs` checks.
    assert_eq!(step.matches("```text\n").count(), 3, "{step}");
    let shown: Vec<&str> = step
        .split("```text\n")
        .skip(1)
        .take(2)
        .flat_map(|block| block.split("```").next().unwrap().lines())
        .collect();
    assert_eq!(shown.len(), 7, "{shown:?}");
    for line in shown {
        assert!(
            outcome.stdout.lines().any(|l| l == line),
            "the page shows `{line}`, the run says:\n{}",
            outcome.stdout
        );
    }
    // Summer time from Sunday: the week ends at 7:00 summer time on Monday 30 March,
    // and the table gains that shift's first hour.
    let change = r#"offset_changes: ["2026-03-29T03:00:00+02:00"]"#;
    assert!(step.contains(&format!("`{change}`")));
    let start = r#"start: "2026-03-23T06:00:00+01:00""#;
    let summer = model.replace(start, &format!("{start}, {change}"));
    assert_ne!(summer, model);
    assert_eq!(validated(dir, &summer), (0, None), "{summer}");
    let outcome = dir.taktsim(&["run", "page.yaml"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let row = "10  early  2026-03-30 (part)";
    assert!(step.contains(&format!("`{row}`")));
    assert!(
        outcome.stdout.lines().any(|l| l.starts_with(row)),
        "{}",
        outcome.stdout
    );
    // A holiday on Wednesday takes its two shifts out of the table.
    let holiday = r#"holidays: ["2026-03-25"]"#;
    assert!(step.contains(&format!("`{holiday}`")));
    let free = model.replace(
        "    type: ShiftCalendar\n",
        &format!("    type: ShiftCalendar\n    {holiday}\n"),
    );
    assert_ne!(free, model);
    assert_eq!(validated(dir, &free), (0, None), "{free}");
    let outcome = dir.taktsim(&["run", "page.yaml"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(!outcome.stdout.contains("2026-03-25"), "{}", outcome.stdout);
    assert!(outcome.stdout.contains("2026-03-26"), "{}", outcome.stdout);
    // MSER-5 with a calendar is refused, with a fixed warm-up as the example.
    let detect = model.replace(
        "type: terminating, horizon: 7d",
        "type: steady_state, horizon: 7d, warm_up: {detect: mser5}",
    );
    assert_ne!(detect, model);
    assert_eq!(
        validated(dir, &detect),
        (1, Some("model.not_allowed".to_owned()))
    );
}

/// The run id as `run`'s text output prints it, on its last line, in full: what a
/// reader copies into `trace query`.
#[allow(clippy::unwrap_used)] // Test helper.
fn run_id_in_the_text(stdout: &str) -> String {
    let last = stdout.lines().last().unwrap();
    let id = last.strip_prefix("Run id: ").unwrap();
    assert!(id.starts_with("taktsim-core-") && id.len() == 77, "{last}");
    id.to_owned()
}

/// Step 11: the run id copied from the last line of the text output, as the page
/// says, opens the trace, and the query the page shows matches records (ADR-0033).
#[allow(clippy::unwrap_used)] // Test helper.
fn step_11_queries_the_id_the_text_prints(dir: &Dir, line: &str, page: &str) {
    let step = page.split("## 11. ").nth(1).unwrap();
    assert!(step.contains("`Run id: taktsim-core-…`"), "{step}");
    let filter = "kind == 'item_disposed' and age > 10min";
    assert!(step.contains(&format!("--filter \"{filter}\" --limit 3")));
    assert_eq!(validated(dir, line), (0, None), "{line}");
    let outcome = dir.taktsim(&["run", "page.yaml"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let id = run_id_in_the_text(&outcome.stdout);
    let json = dir.taktsim(&["run", "page.yaml", "--format", "json"]);
    assert_eq!(json.json()["runs"][0]["run_id"], id.as_str());
    let outcome = dir.taktsim(&["trace", "query", &id, "--filter", filter, "--limit", "3"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let found = outcome
        .stdout
        .lines()
        .filter(|l| l.contains(" item_disposed sink"))
        .count();
    assert_eq!(found, 3, "{}", outcome.stdout);
}

/// The text of step `n` of the try-it page, up to the next step.
#[allow(clippy::unwrap_used)] // Test helper.
fn step_of<'a>(page: &'a str, n: &str) -> &'a str {
    let start = format!("\n## {n}. ");
    page.split(start.as_str())
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap()
}

/// The command lines of the `sh` blocks of `step`, in order.
fn sh_commands(step: &str) -> Vec<String> {
    step.split("```sh\n")
        .skip(1)
        .filter_map(|block| block.split("```").next())
        .flat_map(str::lines)
        .map(str::to_owned)
        .collect()
}

/// Step 14: step 2's line with the start it adds is the one its recorded week was made
/// for, `benchmarks/compare/try-it/line.yaml`.
#[test]
fn step_14s_line_is_the_recorded_one() {
    let page = std::fs::read_to_string(repo(&["docs", "try-it.md"])).unwrap();
    let blocks: Vec<String> = yaml_blocks(&page).into_iter().map(|(_, b)| b).collect();
    let line = blocks.iter().find(|b| b.starts_with("format:")).unwrap();
    let start = blocks
        .iter()
        .filter(|b| b.starts_with("experiment:"))
        .nth(1)
        .unwrap();
    let one_line = line.lines().find(|l| l.starts_with("experiment:")).unwrap();
    let started = line.replace(&format!("{one_line}\n"), start);
    let recorded = std::fs::read_to_string(repo(&["benchmarks", "compare", "try-it", "line.yaml"]))
        .unwrap()
        .replace("\r\n", "\n");
    let recorded = recorded.split_once('\n').unwrap().1;
    assert_eq!(
        started, recorded,
        "step 14's line and benchmarks/compare/try-it/line.yaml"
    );
}

/// Steps 11 and 13, run as a reader who followed the page in order gets to them:
/// `line.yaml` holds step 5's precision target and the store holds steps 2, 4 and 5.
/// Each step says to put back step 2's `experiment:` line, and then every command
/// it gives runs, with the ids the reader copies.
#[test]
#[allow(clippy::too_many_lines)] // One walk through the page, in its order.
fn steps_11_and_13_run_from_the_state_the_page_leaves() {
    let page = std::fs::read_to_string(repo(&["docs", "try-it.md"])).unwrap();
    let blocks: Vec<String> = yaml_blocks(&page).into_iter().map(|(_, b)| b).collect();
    let line = blocks.iter().find(|b| b.starts_with("format:")).unwrap();
    let precision = blocks
        .iter()
        .find(|b| b.starts_with("experiment:"))
        .unwrap();
    let step_2_line = line.lines().find(|l| l.starts_with("experiment:")).unwrap();
    let dir = Dir::new();
    let ok = |args: &[&str]| {
        let outcome = dir.taktsim(args);
        assert_eq!(outcome.code, 0, "{args:?}: {}", outcome.stderr);
        outcome
    };
    // Steps 2, 4 and 5.
    dir.write("line.yaml", line);
    ok(&["run", "line.yaml"]);
    ok(&["run", "line.yaml", "--seed", "1..20"]);
    dir.write(
        "line.yaml",
        &line.replace(&format!("{step_2_line}\n"), precision),
    );
    ok(&[
        "run",
        "line.yaml",
        "--max-runs",
        "200",
        "--max-seconds",
        "600",
    ]);
    // As step 5 leaves it, step 13's experiment is refused: why both steps say to
    // put the line back.
    let refused = dir.taktsim(&[
        "run",
        "line.yaml",
        "--seed",
        "21..40",
        "--no-traces",
        "--format",
        "json",
    ]);
    assert_eq!(refused.code, 1, "{}", refused.stderr);
    assert_eq!(refused.lines()[0]["type"], "run.seed_list_with_precision");
    let (step_11, step_13) = (step_of(&page, "11"), step_of(&page, "13"));
    for step in [step_11, step_13] {
        assert!(step.contains(&format!("`{step_2_line}`")), "{step}");
    }
    dir.write("line.yaml", line);

    // Step 11: the run's id from the last line of the text, then each command.
    let id = run_id_in_the_text(&ok(&["run", "line.yaml"]).stdout);
    for command in sh_commands(step_11) {
        let command = command.replace("<id>", &id);
        let args = words(&command);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        ok(&args);
    }

    // Step 13: each command, with the id of the experiment of step 4 to remove.
    let experiment =
        ok(&["run", "line.yaml", "--seed", "1..20", "--format", "json"]).json()["experiment_id"]
            .as_str()
            .unwrap()
            .to_owned();
    for command in sh_commands(step_13) {
        let command = command.replace("<experiment-id>", &experiment);
        let args = words(&command);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        ok(&args);
    }
    // A run of the experiment without traces: `trace query` says how to get the
    // trace back, and that works.
    let seed_21 = "taktsim run line.yaml --seed 21";
    assert!(
        step_13.contains(&format!("`{seed_21}`, `Run id: …`")),
        "{step_13}"
    );
    let args = words(seed_21);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let id = run_id_in_the_text(&ok(&args).stdout);
    let gone = dir.taktsim(&["trace", "query", &id, "--format", "json"]);
    assert_eq!(gone.code, 1, "{}", gone.stderr);
    assert_eq!(gone.lines()[0]["type"], "trace.not_kept");
    let fix = words(gone.lines()[0]["example"].as_str().unwrap());
    let fix: Vec<&str> = fix.iter().map(String::as_str).collect();
    ok(&fix);
    ok(&["trace", "query", &id, "--limit", "1"]);
}

/// Step 12: line C prints the lines the page shows, its trace query finds the
/// Inspection's decisions and its diagram names `rework_to`; a retest loads, and
/// `rework_to: sink` is refused with `weld` as the fix (ADR-0035).
#[allow(clippy::unwrap_used)] // Test helper.
fn step_12_prints_what_the_page_shows(dir: &Dir, model: &str, page: &str) {
    assert_eq!(validated(dir, model), (0, None), "{model}");
    let outcome = dir.taktsim(&["run", "page.yaml"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let step = page.split("## 12. ").nth(1).unwrap();
    let shown = step
        .split("```text\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    assert_eq!(shown.lines().count(), 3, "{shown}");
    for line in shown.lines() {
        assert!(
            outcome.stdout.lines().any(|l| l == line),
            "the page shows `{line}`, the run says:\n{}",
            outcome.stdout
        );
    }
    // The query and the diagram the step asks for, with the id the text printed.
    let id = run_id_in_the_text(&outcome.stdout);
    let filter = "message == 'inspection_decision'";
    assert!(step.contains(&format!("--filter \"{filter}\" --limit 3")));
    let outcome = dir.taktsim(&["trace", "query", &id, "--filter", filter, "--limit", "3"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let decisions: Vec<&str> = outcome
        .stdout
        .lines()
        .filter(|l| l.contains(" decision qc"))
        .collect();
    assert_eq!(decisions.len(), 3, "{}", outcome.stdout);
    let outcome = dir.taktsim(&["render", "page.yaml"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.contains("rework_to: weld"),
        "{}",
        outcome.stdout
    );
    let retest = model.replace(
        "rework_to: weld}",
        "rework_to: weld, retest: {scrap_rate: 0%, rework_rate: 0%}}",
    );
    assert_ne!(retest, model);
    assert_eq!(validated(dir, &retest), (0, None), "{retest}");
    let sink = model.replace("rework_to: weld", "rework_to: sink");
    assert_ne!(sink, model);
    assert_eq!(
        validated(dir, &sink),
        (1, Some("model.not_allowed".to_owned()))
    );
    let outcome = dir.taktsim(&["validate", "page.yaml", "--format", "json"]);
    assert_eq!(outcome.lines()[0]["example"], "weld", "{}", outcome.stderr);
}

/// Step 10: the first line with the page's `weld` line, step 2's with a changeover,
/// and each of the three Sources the page gives; each run prints every line the page
/// shows for it, and counts in place of an order are refused (ADR-0034).
#[allow(clippy::unwrap_used)] // Test helper.
fn step_10_prints_what_the_page_shows_for_each_order(
    dir: &Dir,
    line: &str,
    sources: &str,
    page: &str,
) {
    let source = line.lines().find(|l| l.contains("id: source")).unwrap();
    let mut lines = sources.lines();
    let with_setup = with_the_pages_weld(line, &mut lines);
    let step = page.split("## 10. ").nth(1).unwrap();
    let mut seen = 0;
    while let (Some(comment), Some(replacement)) = (lines.next(), lines.next()) {
        let name = comment
            .strip_prefix("# ")
            .and_then(|c| c.split(':').next())
            .unwrap();
        let model = with_setup.replace(source, replacement);
        assert_eq!(validated(dir, &model), (0, None), "{model}");
        let outcome = dir.taktsim(&["run", "page.yaml", "--seed", "1..20"]);
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        let shown = step
            .split(&format!("For `{name}`"))
            .nth(1)
            .unwrap()
            .split("```text\n")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        assert!(shown.lines().count() >= 3, "{shown}");
        for line in shown.lines() {
            assert!(
                outcome.stdout.lines().any(|l| l == line),
                "{name}: the page shows `{line}`, the run says:\n{}",
                outcome.stdout
            );
        }
        if name == "even.yaml" {
            let counts = model.replace(
                "sequence: [large, small, small, large, small, small, large, small, small, small]",
                "sequence: {large: 3, small: 7}",
            );
            assert_ne!(counts, model);
            assert_eq!(validated(dir, &counts).0, 1, "{counts}");
        }
        seen += 1;
    }
    assert_eq!(seen, 3);
}

/// `line` with its `weld` line replaced by the one the next two `lines` of step 10's
/// block give for all three files: step 2's, with `setup: {per_variant: 30s}` added.
#[allow(clippy::unwrap_used)] // Test helper.
fn with_the_pages_weld<'a>(line: &str, lines: &mut impl Iterator<Item = &'a str>) -> String {
    let comment = lines.next().unwrap();
    assert!(comment.starts_with("# all three files: weld "), "{comment}");
    let weld = lines.next().unwrap();
    let old = line.lines().find(|l| l.contains("id: weld")).unwrap();
    assert_eq!(
        weld,
        old.replace("mttr: 10min}", "mttr: 10min, setup: {per_variant: 30s}}")
    );
    line.replace(old, weld)
}

/// Step 8: the M/M/1 queue, twenty runs; the run prints every line the page shows,
/// and the change the page asks for (slower machine, longer horizon) loads.
#[allow(clippy::unwrap_used)] // Test helper.
fn step_8_prints_what_the_page_compares(dir: &Dir, queue: &str, page: &str) {
    assert_eq!(validated(dir, queue), (0, None), "{queue}");
    let outcome = dir.taktsim(&["run", "page.yaml", "--seed", "1..20"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let step = page.split("## 8. ").nth(1).unwrap();
    let shown = step
        .split("```text\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    assert!(shown.lines().count() >= 5, "{shown}");
    for line in shown.lines() {
        assert!(
            outcome.stdout.lines().any(|l| l == line),
            "the page shows `{line}`, the run says:\n{}",
            outcome.stdout
        );
    }
    let slower = queue
        .replace("mean: 8s", "mean: 9s")
        .replace("horizon: 10h", "horizon: 48h");
    assert!(
        slower.contains("mean: 9s") && slower.contains("horizon: 48h"),
        "{slower}"
    );
    assert_eq!(validated(dir, &slower), (0, None), "{slower}");
}

/// B2 for `trace query` and `render` (ADR-0033 §8): the arguments, with `Q` for
/// `trace query {id}`, `{id}` for the run's id and the other words in braces for what
/// `malformed_reading_invocations_exit_at_their_path` finds; the error type; its path.
/// Every one exits 1.
fn malformed_reading() -> [(&'static [&'static str], &'static str, &'static str); 16] {
    const FILTER: &str = "--filter";
    const CURSOR: &str = "--cursor";
    // `Q` stands for `trace query {id}`.
    const Q: &str = "Q";
    const TQ: [&str; 2] = ["trace", "query"];
    [
        // The filter: syntax, type, field, component, a keyword's case.
        (&[Q, FILTER, "item =="], "trace.filter", FILTER),
        (&[Q, FILTER, "age > 20"], "trace.filter", FILTER),
        (&[Q, FILTER, "itme == 5"], "trace.filter", FILTER),
        (&[Q, FILTER, "component == 'grind'"], "trace.filter", FILTER),
        (
            &[Q, FILTER, "kind == 'note' AND item == 1"],
            "trace.filter",
            FILTER,
        ),
        // The limit, refused by the parser.
        (&[Q, "--limit", "0"], "args.invalid_value", "--limit"),
        (&[Q, "--limit", "10001"], "args.invalid_value", "--limit"),
        // The cursor: garbage, another filter, another run, an edited index, past the end.
        (&[Q, CURSOR, "garbage"], "trace.cursor", CURSOR),
        (
            &[Q, FILTER, "kind == 'note'", CURSOR, "{cursor}"],
            "trace.cursor",
            CURSOR,
        ),
        (
            &[Q, FILTER, "{filter}", CURSOR, "{other_cursor}"],
            "trace.cursor",
            CURSOR,
        ),
        (
            &[Q, FILTER, "{filter}", CURSOR, "{edited}"],
            "trace.cursor",
            CURSOR,
        ),
        (
            &[Q, FILTER, "{filter}", CURSOR, "{past}"],
            "trace.cursor",
            CURSOR,
        ),
        // The id: no such run, not an id at all.
        (&[TQ[0], TQ[1], "{unknown}"], "store.unknown_id", "<run-id>"),
        (&[TQ[0], TQ[1], "e-123"], "args.invalid_value", "<run-id>"),
        // A group with no command, and an invalid model to draw.
        (&["trace"], "args.missing_command", "<command>"),
        (&["render", "bad.yaml"], "model.missing_field", "experiment"),
    ]
}

/// The cursor `cursor` with its index set to `index`, its check unchanged.
fn with_index(cursor: &str, index: i128) -> String {
    let mut parts: Vec<String> = cursor.split('.').map(str::to_owned).collect();
    parts[1] = index.to_string();
    parts.join(".")
}

/// Each malformed reading invocation exits 1 with an empty stdout and one typed line
/// at its path, with an example.
#[test]
fn malformed_reading_invocations_exit_at_their_path() {
    let dir = Dir::new().with_line();
    let run = |seed: &str| {
        dir.taktsim(&["run", "line.yaml", "--seed", seed, "--format", "json"])
            .json()
    };
    let (ran, other) = (run("1"), run("2"));
    let id_of = |ran: &taktsim_model::Json| ran["runs"][0]["run_id"].as_str().unwrap().to_owned();
    let filter = "kind == 'item_disposed'";
    let cursor_of = |id: &str| {
        let page = dir.taktsim(&[
            "trace",
            "query",
            id,
            FILTER_FLAG,
            filter,
            "--limit",
            "2",
            "--format",
            "json",
        ]);
        page.json()["next_cursor"].as_str().unwrap().to_owned()
    };
    let (id, other_id) = (id_of(&ran), id_of(&other));
    let cursor = cursor_of(&id);
    let taktsim_model::Json::Integer(index) =
        taktsim_model::Json::from(cursor.split('.').nth(1).unwrap().parse::<u64>().unwrap())
    else {
        panic!("an index")
    };
    let taktsim_model::Json::Integer(records) = ran["runs"][0]["records"] else {
        panic!("a count")
    };
    let found = [
        ("{id}", id.clone()),
        ("{filter}", filter.to_owned()),
        ("{cursor}", cursor.clone()),
        ("{other_cursor}", cursor_of(&other_id)),
        ("{edited}", with_index(&cursor, index + 1)),
        ("{past}", with_index(&cursor, records + 5)),
        ("{unknown}", format!("taktsim-core-{}", "0".repeat(64))),
    ];
    dir.write("bad.yaml", "format: \"1.0\"\nmodel: {name: bad}\n");
    for (args, error_type, path) in malformed_reading() {
        let mut args: Vec<String> = args
            .iter()
            .flat_map(|w| {
                if *w == "Q" {
                    vec!["trace", "query", "{id}"]
                } else {
                    vec![*w]
                }
            })
            .map(|w| {
                found
                    .iter()
                    .find(|(k, _)| *k == w)
                    .map_or_else(|| (*w).to_owned(), |(_, v)| v.clone())
            })
            .collect();
        args.extend(["--format".to_owned(), "json".to_owned()]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 1, "{args:?}: {}", outcome.stderr);
        assert_eq!(outcome.stdout, "", "{args:?}");
        let line = &outcome.lines()[0];
        assert_eq!(line["type"], error_type, "{args:?}: {line}");
        assert_eq!(line["path"], path, "{args:?}: {line}");
        assert!(line["example"].as_str().is_some(), "{args:?}: {line}");
    }
    // A run kept without its trace is exit 1 at the id, with the command that gives
    // it back: `--no-reuse` into the same store, which compares and puts it in place
    // (ADR-0033 §7).
    let trace = dir
        .path()
        .join(".taktsim")
        .join("runs")
        .join(&id)
        .join("trace.takt");
    std::fs::remove_file(&trace).unwrap();
    let gone = dir.taktsim(&["trace", "query", &id, "--format", "json"]);
    assert_eq!(gone.code, 1, "{}", gone.stderr);
    assert_eq!(gone.lines()[0]["type"], "trace.not_kept");
    let example = gone.lines()[0]["example"].as_str().unwrap().to_owned();
    assert!(example.starts_with("taktsim run "), "{example}");
    let fix = words(&example);
    let fix: Vec<&str> = fix.iter().map(String::as_str).collect();
    assert!(fix.contains(&"--no-reuse"), "{example}");
    let again = dir.taktsim(&fix);
    assert_eq!(again.code, 0, "{example}: {}", again.stderr);
    assert!(trace.is_file(), "{example}");
    let page = dir.taktsim(&["trace", "query", &id, "--format", "json"]);
    assert_eq!(page.code, 0, "{}", page.stderr);
}

/// B2 for `store list`, `store show`, `store remove` and `run --no-traces` (ADR-0033
/// §8): the arguments, `{…}` for what `malformed_store_invocations_exit_with_their_code`
/// finds; the exit code; the error type; its path.
fn malformed_store() -> [(&'static [&'static str], u8, &'static str, &'static str); 13] {
    const UNKNOWN_RUN: &str = "{unknown_run}";
    const UNKNOWN_EXP: &str = "{unknown_experiment}";
    [
        // The id: none, not an id, unknown as a run and as an experiment.
        (&["store", "show"], 1, "args.missing_argument", "<id>"),
        (&["store", "show", "e-123"], 1, "args.invalid_value", "<id>"),
        (
            &["store", "show", UNKNOWN_RUN],
            1,
            "store.unknown_id",
            "<id>",
        ),
        (
            &["store", "show", UNKNOWN_EXP],
            1,
            "store.unknown_id",
            "<id>",
        ),
        (&["store", "remove"], 1, "args.missing_argument", "<id>"),
        (
            &["store", "remove", "{run}", "x"],
            1,
            "args.invalid_value",
            "<id>",
        ),
        (
            &["store", "remove", UNKNOWN_EXP],
            1,
            "store.unknown_id",
            "<id>",
        ),
        // A run its experiment counts.
        (
            &["store", "remove", "{counted}"],
            1,
            "store.run_in_experiment",
            "<id>",
        ),
        // A command the group lacks, and none.
        (&["store", "clean"], 1, "args.unknown_command", "<command>"),
        (&["store"], 1, "args.missing_command", "<command>"),
        (
            &["store", "list", "extra"],
            1,
            "args.unknown_argument",
            "<arguments>",
        ),
        // A directory that is not a store cannot have things moved out of it.
        (
            &["store", "remove", UNKNOWN_EXP, "--store", "notes"],
            7,
            "store.not_a_store",
            "--store",
        ),
        // `--no-traces` with a warm-up MSER-5 detects.
        (
            &["run", "detected.yaml", "--no-traces"],
            1,
            "run.no_traces_with_detected_warm_up",
            "--no-traces",
        ),
    ]
}

/// Each malformed store invocation exits with its documented code, an empty stdout
/// and one typed line at its path; an exit 1 has an example.
#[test]
fn malformed_store_invocations_exit_with_their_code() {
    let dir = Dir::new().with_line();
    let run = dir
        .taktsim(&["run", "line.yaml", "--seed", "1", "--format", "json"])
        .json();
    let experiment = dir
        .taktsim(&["run", "line.yaml", "--seed", "2..3", "--format", "json"])
        .json();
    let found = [
        (
            "{run}",
            run["runs"][0]["run_id"].as_str().unwrap().to_owned(),
        ),
        (
            "{counted}",
            experiment["runs"][0]["run_id"].as_str().unwrap().to_owned(),
        ),
        ("{unknown_run}", format!("taktsim-core-{}", "0".repeat(64))),
        ("{unknown_experiment}", format!("exp-{}", "0".repeat(64))),
    ];
    std::fs::create_dir_all(dir.path().join("notes")).unwrap();
    dir.write("notes/todo.txt", "not a store\n");
    let line = std::fs::read_to_string(dir.path().join("line.yaml")).unwrap();
    let detected = line.replace(
        "experiment: {type: terminating, horizon: 8h}",
        "experiment: {type: steady_state, horizon: 8h, warm_up: {detect: mser5}}",
    );
    assert_ne!(detected, line, "line.yaml is terminating over 8 h");
    dir.write("detected.yaml", &detected);
    let before = dir.taktsim(&["store", "list", "--format", "json"]).stdout;
    for (args, code, error_type, path) in malformed_store() {
        let mut args: Vec<String> = args
            .iter()
            .map(|w| {
                found
                    .iter()
                    .find(|(k, _)| k == w)
                    .map_or_else(|| (*w).to_owned(), |(_, v)| v.clone())
            })
            .collect();
        args.extend(["--format".to_owned(), "json".to_owned()]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&args);
        assert_eq!(
            outcome.code,
            i32::from(code),
            "{args:?}: {}",
            outcome.stderr
        );
        assert_eq!(outcome.stdout, "", "{args:?}");
        let line = &outcome.lines()[0];
        assert_eq!(line["type"], error_type, "{args:?}: {line}");
        assert_eq!(line["path"], path, "{args:?}: {line}");
        if code == 1 {
            assert!(line["example"].as_str().is_some(), "{args:?}: {line}");
        }
    }
    // None of them changed the store.
    assert_eq!(
        dir.taktsim(&["store", "list", "--format", "json"]).stdout,
        before
    );
}

const FILTER_FLAG: &str = "--filter";
