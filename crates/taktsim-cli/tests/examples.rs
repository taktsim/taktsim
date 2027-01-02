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

/// The data and the checks of `calibrate`'s example: six days of eight hours, two of them held
/// out.
#[allow(clippy::unwrap_used)] // Test helper.
fn write_days_to_fit(dir: &Dir) {
    let mut csv = "timestamp,entity,signal,value,unit\n".to_owned();
    for day in 2..8 {
        for hour in 7..15 {
            let count = 50 + (day * hour) % 5;
            writeln!(
                csv,
                "2026-03-{day:02}T{hour:02}:00:00+01:00,Line,good,{count},parts"
            )
            .unwrap();
        }
    }
    dir.write("days.csv", &csv);
    dir.write(
        "fit.checks.yaml",
        "format: taktsim-checks/1\nperiods: {every: 24h, count: 6}\n\
         checks: [{metric: throughput(sink), data: {entity: Line, signal: good, kind: interval_counts, interval: 1h, stamped: end}, threshold: {relative: 50%}}]\n\
         fit: {held_out: 2, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}\n",
    );
}

#[test]
fn every_example_in_describe_runs() {
    let dir = Dir::new().with_line();
    let description = dir.taktsim(&["describe", "all"]).json();
    let commands = description["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 18);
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
         checks: [{metric: throughput(sink), data: {entity: Line, signal: good, kind: interval_counts, interval: 8h, stamped: end}, threshold: {relative: 50%}}]\n",
    );
    write_days_to_fit(&dir);
    let experiment_placeholder = format!("exp-{}", "0".repeat(64));
    // `what-if`'s second experiment.
    let second = dir
        .taktsim(&["run", "line.yaml", "--seed", "103..104", "--format", "json"])
        .json();
    let second = second["experiment_id"].as_str().unwrap().to_owned();
    let second_placeholder = format!("exp-{}", "1".repeat(64));
    // `view` goes on until it is ended, and `view focus` needs it: `view.rs` runs them.
    let of_view = |name: &Json| *name == "view" || *name == "view focus";
    for command in commands.iter().filter(|c| !of_view(&c["name"])) {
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
        // `check-data` needs a model with a start, and the names of the checks file.
        let example = if example.starts_with("taktsim check-data") {
            example.replace("line.yaml", "compare.yaml")
        } else if example.starts_with("taktsim calibrate") {
            example
                .replace("line.yaml", "compare.yaml")
                .replace("measured.csv", "days.csv")
                .replace("line.checks.yaml", "fit.checks.yaml")
        } else {
            example
        };
        // `stop-costs` needs the ten days before, each with its stops: step 32 of Explore more.
        let yesterday = Dir::new();
        let dir = if example.starts_with("taktsim stop-costs") {
            for (from, to) in [
                ("line.yaml", "line.yaml"),
                ("march.csv", "measured.csv"),
                ("line.checks.yaml", "line.checks.yaml"),
            ] {
                let from = repo(&["benchmarks", "try-it", "yesterday", from]);
                yesterday.write(to, &std::fs::read_to_string(from).unwrap());
            }
            &yesterday
        } else {
            &dir
        };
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
            // `store remove` offers no id: following it would remove a run nobody named.
            let offered = args[1] != "remove" || error_type != "store.unknown_id";
            let example = line["example"].as_str();
            assert_eq!(example.is_some(), offered, "{args:?}: {line}");
        }
    }
    // None of them changed the store.
    assert_eq!(
        dir.taktsim(&["store", "list", "--format", "json"]).stdout,
        before
    );
}

const FILTER_FLAG: &str = "--filter";
