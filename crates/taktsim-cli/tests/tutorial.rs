//! The agent tutorial, `docs/tutorial.md` (roadmap M19, B1, ADR-0044): the page run
//! as an agent would run it, knowing only the binary's name.
//!
//! - Every file the tutorial writes is the page's block that names it on its first
//!   line (`# line.yaml`); the data are `benchmarks/tutorial/`'s CSV files.
//! - Every command, flag and schema it uses is looked up in `describe`'s output by the
//!   words of its purpose or help, and the test fails with the word it missed.
//! - Every `taktsim` command on the page names a command of `describe` and only flags
//!   that command lists.
//! - Every line of the page's `text` blocks is printed by one of the commands.
//!
//! The data are recorded by `the_tutorial_data_is_recorded` (taktsim-run's `compare`
//! tests) from the page's `fitted.yaml`.

mod support;

use support::manual::{Manual, documents_exit, flag, json_format, words};
use support::{Dir, Outcome, parse_yaml, repo};
use taktsim_model::Json;

/// The tutorial page, its line ends normalized.
struct Page(String);

impl Page {
    #[allow(clippy::unwrap_used)] // Test helper.
    fn load() -> Self {
        let text = std::fs::read_to_string(repo(&["docs", "tutorial.md"])).unwrap();
        Self(text.replace("\r\n", "\n"))
    }

    /// Each fenced block: its info string and its text.
    fn blocks(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut current: Option<(String, String)> = None;
        for line in self.0.lines() {
            let fence = line.strip_prefix("```");
            match (&mut current, fence) {
                (None, Some(info)) => current = Some((info.trim().to_owned(), String::new())),
                (Some(_), Some(_)) => found.extend(current.take()),
                (Some((_, text)), None) => {
                    text.push_str(line);
                    text.push('\n');
                }
                (None, None) => {}
            }
        }
        found
    }

    /// The block whose first line is `# <name>`, that line included.
    fn file(&self, name: &str) -> String {
        let first = format!("# {name}\n");
        let mut named: Vec<String> = self
            .blocks()
            .into_iter()
            .filter(|(_, text)| text.starts_with(&first))
            .map(|(_, text)| text)
            .collect();
        assert_eq!(
            named.len(),
            1,
            "the page has {} blocks `{first}`",
            named.len()
        );
        named.remove(0)
    }

    /// Every `taktsim` command on the page, in its `sh` blocks and in its prose, as
    /// the words a shell would pass.
    fn commands(&self) -> Vec<Vec<String>> {
        let mut found = Vec::new();
        let mut prose = String::new();
        let mut inside = false;
        for line in self.0.lines() {
            if line.starts_with("```") {
                inside = !inside;
            } else if !inside {
                prose.push_str(line);
                prose.push('\n');
            }
        }
        for (info, text) in self.blocks() {
            if info == "sh" {
                found.extend(
                    text.lines()
                        .filter(|l| l.starts_with("taktsim "))
                        .map(shell_words),
                );
            }
        }
        for (i, piece) in prose.split('`').enumerate() {
            if i % 2 == 1 && piece.starts_with("taktsim ") {
                found.push(shell_words(&piece.replace('\n', " ")));
            }
        }
        found
    }

    /// The lines the page shows as output: those of its `text` blocks.
    fn shown(&self) -> Vec<String> {
        self.blocks()
            .into_iter()
            .filter(|(info, _)| info == "text")
            .flat_map(|(_, text)| text.lines().map(str::to_owned).collect::<Vec<_>>())
            .filter(|l| !l.trim().is_empty())
            .collect()
    }
}

/// `line` split as a shell splits it: quotes kept together and removed, and a
/// placeholder in angle brackets one word.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut angle = false;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') if !angle => {
                quote = Some(c);
                started = true;
            }
            (None, '<') => {
                angle = true;
                word.push(c);
                started = true;
            }
            (None, '>') if angle => {
                angle = false;
                word.push(c);
            }
            (None, c) if c.is_whitespace() && !angle => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => {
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

/// The binary in `dir`, everything it prints kept in `printed`.
struct Agent<'a> {
    dir: &'a Dir,
    printed: String,
}

impl Agent<'_> {
    fn taktsim(&mut self, args: &[&str]) -> Outcome {
        let outcome = self.dir.taktsim(args);
        self.printed.push_str(&outcome.stdout);
        self.printed.push_str(&outcome.stderr);
        outcome
    }
}

/// Every `taktsim` command on the page is a command of `describe`, with only flags
/// it lists (ADR-0044 §3): a rename the page does not follow fails here.
#[test]
fn every_tutorial_command_is_in_describe() {
    let dir = Dir::new();
    let manual = Manual(dir.taktsim(&["describe"]).json());
    let commands = Page::load().commands();
    assert!(commands.len() >= 12, "{commands:?}");
    let mut seen = Vec::new();
    for words in &commands {
        let two = words.get(1..3).map(|w| w.join(" "));
        let (command, name) = match two.as_deref().and_then(|n| manual.named(n)) {
            Some(c) => (c, two.clone().unwrap()),
            None => (
                manual
                    .named(&words[1])
                    .unwrap_or_else(|| panic!("`{}` is not a command of describe", words[1])),
                words[1].clone(),
            ),
        };
        for word in words.iter().filter(|w| w.starts_with("--")) {
            assert!(
                command["arguments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a["name"].as_str() == Some(word)),
                "`{name}` has no flag `{word}`"
            );
        }
        seen.push(name);
    }
    for needed in [
        "describe",
        "schema",
        "validate",
        "render",
        "run",
        "trace query",
        "compare",
        "what-if",
    ] {
        assert!(
            seen.iter().any(|s| s == needed),
            "the page never runs `{needed}`"
        );
    }
}

/// Steps 3 to 5: the schemas, the first model, a mistake fixed from its error, and
/// the diagram.
#[allow(clippy::unwrap_used)] // Test helper.
fn writes_the_first_model(agent: &mut Agent, manual: &Manual, page: &Page) {
    let schema = manual.command("json schema");
    let validate = manual.command("check a model");
    let reference = validate["input_schemas"][0]["schema_command"]
        .as_str()
        .unwrap();
    let model_schema: Vec<&str> = reference.split_whitespace().skip(1).collect();
    let printed = agent.taktsim(&model_schema);
    assert_eq!(printed.code, 0, "{}", printed.stderr);
    let machine = agent.taktsim(&[words(schema)[0], "Machine"]).json();
    assert!(machine["properties"]["cycle_time"].as_object().is_some());

    let line = page.file("line.yaml");
    agent.dir.write("line.yaml", &line);
    let [format, json] = json_format(validate);
    let name = words(validate)[0];
    let checked = agent.taktsim(&[name, "line.yaml", format, json]);
    assert_eq!(checked.code, 0, "{}", checked.stderr);
    assert_eq!(checked.json()["valid"], true);

    let broken = line.replace("capacity: 8 parts", "capacity: 8");
    assert_ne!(broken, line);
    agent.dir.write("broken.yaml", &broken);
    let refused = agent.taktsim(&[name, "broken.yaml", format, json]);
    assert_eq!(refused.code, 1);
    assert!(documents_exit(validate, 1));
    let error = &refused.lines()[0];
    assert_eq!(error["path"], "components[3].capacity");
    let fix = error["example"].as_str().unwrap();
    agent.dir.write(
        "broken.yaml",
        &broken.replace("capacity: 8}", &format!("capacity: {fix}}}")),
    );
    assert_eq!(agent.taktsim(&[name, "broken.yaml"]).code, 0);
    agent.dir.write("broken.yaml", &broken);
    agent.taktsim(&[name, "broken.yaml"]);

    let render = manual.command("mermaid");
    let drawn = agent.taktsim(&[words(render)[0], "line.yaml"]);
    assert_eq!(drawn.code, 0, "{}", drawn.stderr);
    assert!(drawn.stdout.starts_with("flowchart LR"), "{}", drawn.stdout);
}

/// The ids of a run of `model` with `extra` flags over ten seeds: the experiment's
/// and its first run's. Run once as text, as a person reads it, and once as JSON.
#[allow(clippy::unwrap_used)] // Test helper.
fn runs(agent: &mut Agent, manual: &Manual, model: &str, extra: &[&str]) -> (String, String) {
    let run = manual.command("run a model");
    let mut args = vec![words(run)[0], model, flag(run, "seed"), "1..10"];
    args.extend(extra);
    let ran = agent.taktsim(&args);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    args.extend(json_format(run));
    let result = agent.taktsim(&args).json();
    assert_eq!(result["complete"], true);
    (
        result["experiment_id"].as_str().unwrap().to_owned(),
        result["runs"][0]["run_id"].as_str().unwrap().to_owned(),
    )
}

/// The comparison of `id` with `csv`, as text and as its JSON document.
fn compares(agent: &mut Agent, manual: &Manual, id: &str, csv: &str) -> (i32, Json) {
    let compare = manual.command("measured data");
    let mut args = vec![
        words(compare)[0],
        id,
        csv,
        flag(compare, "the checks file"),
        "line.checks.yaml",
    ];
    let text = agent.taktsim(&args);
    args.extend(json_format(compare));
    let json = agent.taktsim(&args);
    assert_eq!(text.code, json.code);
    assert!(documents_exit(compare, json.code), "{}", json.code);
    (json.code, json.json())
}

/// A value of the comparison: its check's metric and, for a share, the code.
#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn value<'a>(document: &'a Json, metric: &str, code: Option<f64>) -> &'a Json {
    document["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["metric"].as_str() == Some(metric) && c["row"]["code"].as_f64() == code)
        .unwrap_or_else(|| panic!("no value {metric} {code:?}"))
}

/// Step 7: the checks file from the schema, the metric names from `describe`, the
/// comparison that fails, and the packing time read from the measured side.
#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn fits_on_the_first_weeks(agent: &mut Agent, manual: &Manual, page: &Page, id: &str) -> f64 {
    let compare = manual.command("measured data");
    let schemas: Vec<&str> = compare["input_schemas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["schema_command"].as_str().unwrap())
        .collect();
    let mut checks_schema = Json::Null;
    for reference in schemas {
        let printed = agent.taktsim(&reference.split_whitespace().skip(1).collect::<Vec<_>>());
        assert_eq!(printed.code, 0, "{}", printed.stderr);
        if reference.ends_with("checks") {
            checks_schema = printed.json();
        }
    }
    let checks = page.file("line.checks.yaml");
    let file = parse_yaml(&checks);
    let top = checks_schema["properties"].as_object().unwrap();
    let entry = checks_schema["properties"]["checks"]["items"]["properties"]
        .as_object()
        .unwrap();
    for key in file.as_object().unwrap().keys() {
        assert!(top.contains_key(key), "the checks schema has no `{key}`");
    }
    let mut metrics = Vec::new();
    for check in file["checks"].as_array().unwrap() {
        for key in check.as_object().unwrap().keys() {
            assert!(entry.contains_key(key), "a check has no `{key}`");
        }
        metrics.push(check["metric"].as_str().unwrap().to_owned());
    }

    // The names: the checks schema points to `describe`, whose `metrics` lists each
    // kind, its forms and the component types it takes (ADR-0045).
    let pointer = entry["metric"]["description"].as_str().unwrap();
    assert!(pointer.contains("describe"), "{pointer}");
    let model = parse_yaml(&page.file("line.yaml"));
    let types: Vec<(&str, &str)> = model["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_str().unwrap(), c["type"].as_str().unwrap()))
        .collect();
    for metric in &metrics {
        let (kind, rest) = metric.split_once('(').unwrap();
        let id = rest.trim_end_matches(')');
        let listed = manual.0["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == kind)
            .unwrap_or_else(|| panic!("describe lists no metric `{kind}`"));
        assert_eq!(listed["comparable"], true, "{metric}");
        let form = format!("{kind}(<id>)");
        assert!(
            listed["forms"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f.as_str() == Some(form.as_str())),
            "{metric}"
        );
        let (_, of) = types.iter().find(|(c, _)| *c == id).unwrap();
        assert!(
            listed["takes"].as_array().unwrap().is_empty()
                || listed["takes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t.as_str() == Some(of)),
            "{metric}: a {of}"
        );
    }

    agent.dir.write("line.checks.yaml", &checks);
    let (code, document) = compares(agent, manual, id, "fit-weeks.csv");
    assert_eq!(code, 5, "{}", document.to_pretty());
    let differ: Vec<String> = document["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["verdict"] == "differs")
        .map(|c| {
            format!(
                "{} {}",
                c["metric"].as_str().unwrap(),
                c["row"]["code"].to_pretty()
            )
        })
        .collect();
    assert_eq!(differ, ["state_shares(pack) 1", "state_shares(pack) 3"]);
    let busy = value(&document, "state_shares(pack)", Some(1.0))["measured"]["value"]
        .as_f64()
        .unwrap();
    let packed = value(&document, "throughput(packed)", None)["measured"]["value"]
        .as_f64()
        .unwrap();
    busy / packed
}

/// Steps 8 and 9: the fitted model on weeks it was not fitted on, its start moved
/// with `--set` (unquoted, the date is refused), and the what-if.
fn checks_and_asks(agent: &mut Agent, manual: &Manual) {
    let run = manual.command("run a model");
    let set = flag(run, "a value changed");
    let unquoted = agent.taktsim(&[
        words(run)[0],
        "fitted.yaml",
        set,
        "experiment.start=2026-03-16T06:00:00+01:00",
        flag(run, "seed"),
        "1..10",
    ]);
    assert_eq!(unquoted.code, 1, "{}", unquoted.stderr);
    let start = "experiment.start=\"2026-03-16T06:00:00+01:00\"";
    let (on_check, _) = runs(agent, manual, "fitted.yaml", &[set, start]);
    let (code, document) = compares(agent, manual, &on_check, "check-weeks.csv");
    assert_eq!(
        (code, &document["passed"]),
        (0, &Json::from(true)),
        "{}",
        document.to_pretty()
    );

    // Step 9: the what-if.
    let (bigger, _) = runs(
        agent,
        manual,
        "fitted.yaml",
        &[set, start, set, "components.buffer.capacity=16 parts"],
    );
    let what_if = manual.command("paired by seed");
    let mut args = words(what_if);
    args.extend([
        on_check.as_str(),
        bigger.as_str(),
        flag(what_if, "a value to judge"),
        "throughput(packed)",
    ]);
    let answered = agent.taktsim(&args);
    assert_eq!(answered.code, 0, "{}", answered.stderr);
    // The answer first, in plain words, and no reference (ADR-0049 §6).
    assert!(
        answered
            .stdout
            .starts_with("No significant difference: packed parts per hour, "),
        "{}",
        answered.stdout
    );
    assert!(!answered.stdout.contains("(v0."), "{}", answered.stdout);
}

/// The whole tutorial, from `describe` alone (ADR-0044 §3).
#[test]
fn the_tutorial_uses_only_describe() {
    let dir = Dir::new();
    let page = Page::load();
    for csv in ["fit-weeks.csv", "check-weeks.csv"] {
        let data = std::fs::read_to_string(repo(&["benchmarks", "tutorial", csv])).unwrap();
        dir.write(csv, &data);
    }
    let mut agent = Agent {
        dir: &dir,
        printed: String::new(),
    };
    let described = agent.taktsim(&["describe"]);
    assert_eq!(described.code, 0);
    let manual = Manual(described.json());

    writes_the_first_model(&mut agent, &manual, &page);

    // Step 6: ten seeds, and one breakdown in a run's trace.
    let (datasheet, first_run) = runs(&mut agent, &manual, "line.yaml", &[]);
    let query = manual.command("page of the records");
    let mut args = words(query);
    args.extend([
        first_run.as_str(),
        flag(query, "which records"),
        "component == 'press' and state == 'down'",
        flag(query, "most records"),
        "2",
    ]);
    let breakdowns = agent.taktsim(&args);
    assert_eq!(breakdowns.code, 0, "{}", breakdowns.stderr);

    // Step 7: fit, from the data.
    let seconds = fits_on_the_first_weeks(&mut agent, &manual, &page, &datasheet);
    let fitted_time = format!("mean: {seconds:.0}s");
    assert_eq!(fitted_time, "mean: 50s", "{seconds}");
    let fitted = page.file("fitted.yaml");
    assert_eq!(
        fitted,
        page.file("line.yaml")
            .replace("# line.yaml", "# fitted.yaml")
            .replace("mean: 40s", &fitted_time),
        "fitted.yaml is line.yaml with the packing time from the data"
    );
    agent.dir.write("fitted.yaml", &fitted);
    let validate = manual.command("check a model");
    let set = flag(validate, "a value changed");
    let [format, json] = json_format(validate);
    let changed = agent
        .taktsim(&[
            words(validate)[0],
            "line.yaml",
            set,
            "components.pack.cycle_time.mean=50s",
            format,
            json,
        ])
        .json();
    // The file, read back the same way: a value set to what it already is.
    let written = agent
        .taktsim(&[
            words(validate)[0],
            "fitted.yaml",
            set,
            "components.pack.cycle_time.mean=50s",
            format,
            json,
        ])
        .json();
    assert!(changed["model"].as_object().is_some());
    assert_eq!(
        changed["model"], written["model"],
        "--set returns the fitted model"
    );
    let (on_fit, _) = runs(&mut agent, &manual, "fitted.yaml", &[]);
    let (code, document) = compares(&mut agent, &manual, &on_fit, "fit-weeks.csv");
    assert_eq!(
        (code, &document["passed"]),
        (0, &Json::from(true)),
        "{}",
        document.to_pretty()
    );

    // Steps 8 and 9.
    checks_and_asks(&mut agent, &manual);

    // Every output line the page shows was printed.
    let missing: Vec<String> = page
        .shown()
        .into_iter()
        .filter(|line| !agent.printed.contains(line.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "the page shows lines no command printed: {missing:#?}"
    );
}
