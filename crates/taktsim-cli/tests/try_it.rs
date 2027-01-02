//! The Try it pages, `docs/try-it.md` (the main tour) and `docs/try-it-more.md`
//! (explore more), followed as a reader follows them: every file they show is the file
//! of `benchmarks/try-it/`, every model there runs (or, named `mistake`, is refused),
//! every command of a step runs in the step's folder with the exit code the page
//! states, and every output line the page shows is one the commands printed. Steps 5
//! and 8 of the tour are followed in `compare.rs`; step 6 of the tour and steps 5, 8
//! and 9 of explore more in `what_if.rs`.

mod support;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use regex::Regex;
use support::pages::{self, Page, folder_files, folders, read, walk, walk_with};
use support::{Dir, repo};

/// The steps of both pages, by title: a step added to a page fails
/// `the_pages_have_the_steps_these_tests_follow` until it is listed here and followed
/// by a test, here or in the files named above.
const STEPS: [(Page, &str); 42] = [
    (Page::Tour, "Install"),
    (Page::Tour, "Model a small line and run it"),
    (Page::Tour, "Watch the line run"),
    (Page::Tour, "Twenty runs and an error bar"),
    (
        Page::Tour,
        "Compare the model with a week measured on the line",
    ),
    (Page::Tour, "A bigger buffer: does it help, or is it noise?"),
    (Page::Tour, "Two shifts, breaks and a planned stop"),
    (Page::Tour, "The OEE, and the plant's own figure"),
    (Page::Tour, "Hand the task to an AI agent"),
    (Page::Tour, "Tell us"),
    (Page::More, "Run until the answer is precise enough"),
    (Page::More, "Leave out the hours a line takes to fill"),
    (Page::More, "Check taktsim against a textbook formula"),
    (Page::More, "Send parts different ways"),
    (Page::More, "Variants in a planned order"),
    (Page::More, "Scrap and rework"),
    (Page::More, "Summer time and holidays on a shift calendar"),
    (Page::More, "Two ways to count a planned stop"),
    (Page::More, "More from a what-if"),
    (Page::More, "Ask a run what happened inside it"),
    (Page::More, "See what is stored, and free the space"),
    (Page::More, "A line of 1,000 machines"),
    (Page::More, "Join parts into a product"),
    (Page::More, "Cut a panel into boards"),
    (Page::More, "A week of orders"),
    (Page::More, "A line where all stations move together"),
    (Page::More, "A line that changes over as one"),
    (Page::More, "Machines that look like yours"),
    (Page::More, "Several kinds of stop"),
    (Page::More, "Who comes when a machine stops"),
    (Page::More, "One person for several machines"),
    (Page::More, "How many pallets?"),
    (Page::More, "What to change first"),
    (Page::More, "Take a run with you"),
    (Page::More, "A Friday that ends at noon"),
    (Page::More, "When somebody is ill"),
    (Page::More, "A Monday that starts with parts in the line"),
    (Page::More, "What is wrong with the data"),
    (Page::More, "When was each order finished?"),
    (Page::More, "Let the data set the time"),
    (Page::More, "See where the model and the plant differ"),
    (Page::More, "What each stop of yesterday cost"),
];

#[test]
fn the_pages_have_the_steps_these_tests_follow() {
    let mut found = Vec::new();
    for page in Page::ALL {
        for (i, step) in page.steps().into_iter().enumerate() {
            assert_eq!(step.number as usize, i + 1, "{}", step.name());
            found.push((page, step.title));
        }
    }
    let expected: Vec<(Page, String)> = STEPS.iter().map(|(p, t)| (*p, (*t).to_owned())).collect();
    assert_eq!(found, expected);
    // Each step is followed by a test: one of the three files names it.
    let tests: String = ["try_it.rs", "compare.rs", "what_if.rs"]
        .iter()
        .map(|f| read(&repo(&["crates", "taktsim-cli", "tests", f])))
        .collect();
    for page in Page::ALL {
        for step in page.steps() {
            let call = format!("{page:?}.step({})", step.number);
            let call = format!("Page::{call}");
            // `step(1)` followed by `)` or `;`, so that `step(10)` is not it.
            let named = [")", ";"]
                .iter()
                .any(|end| tests.contains(&format!("{call}{end}")));
            assert!(named, "{} has no test: `{call}`", step.name());
        }
    }
}

/// Every step has the same shape: it opens with one sentence on what you will see (or
/// have), and asks one "Look for" question, at most one "Why:" line; the tour's last
/// step, "Tell us", asks where to report instead.
#[test]
fn every_step_has_the_same_shape() {
    for page in Page::ALL {
        for step in page.steps() {
            let name = step.name();
            let last = page == Page::Tour && step.title == "Tell us";
            let first = step.text.trim_start().lines().next().unwrap();
            if last {
                assert!(step.text.contains("\"I tried"), "{name}");
                assert!(step.text.contains("issues/new/choose"), "{name}");
                continue;
            }
            assert!(
                first.starts_with("You'll see ") || first.starts_with("You'll have "),
                "{name} opens with `{first}`"
            );
            assert_eq!(step.text.matches("**Look for:**").count(), 1, "{name}");
            assert!(step.text.matches("\nWhy: ").count() <= 1, "{name}");
        }
    }
    // The tour links explore more, which links back.
    assert!(Page::Tour.text().contains("(try-it-more.md)"));
    assert!(Page::More.text().contains("(try-it.md)"));
    let template = repo(&[".github", "ISSUE_TEMPLATE", "tried-it.yml"]);
    assert!(read(&template).starts_with("name: I tried it\n"));
}

/// The pages are for someone meeting taktsim for the first time: their prose names no
/// decision record, CI, milestone, issue number, test or snapshot, and no version.
/// (The source's HTML comments, for whoever adds a step, may.)
#[test]
fn the_pages_speak_to_a_newcomer() {
    let process = Regex::new(
        r"(?i)\bADRs?\b|ADR-\d|\bCI\b|\bM\d+[a-z]?\b|#\d|\bsnapshots?\b|\btests?\b|milestone|\bv\d+\.\d|\bPR\b|pull request",
    )
    .unwrap();
    for page in Page::ALL {
        let prose = pages::prose(&page.text());
        let found: Vec<&str> = process.find_iter(&prose).map(|m| m.as_str()).collect();
        assert!(found.is_empty(), "docs/{}: {found:?}", page.file());
    }
}

/// The last `benchmarks/try-it/<folder>/<file>` that `prose` names.
#[allow(clippy::unwrap_used)] // Test helper.
fn named_file(prose: &str) -> Option<String> {
    let path = Regex::new(r"`benchmarks/try-it/([a-z0-9-]+/[a-z0-9.-]+)`").unwrap();
    path.captures_iter(prose).last().map(|c| c[1].to_owned())
}

/// Where a page links a file of `benchmarks/try-it/` to download.
const DOWNLOAD: &str = "https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/";

/// Each file block of a page is the file the prose before it names: a model or a
/// checks file whole and to the byte; a table whole, or its first lines (at least two)
/// and a last line `…`, after a link to download the file, so that nobody saves the
/// lines shown as the file.
#[test]
fn every_file_shown_is_the_file_in_benchmarks() {
    let mut shown = 0;
    for page in Page::ALL {
        for step in page.steps() {
            for block in step.blocks() {
                if !["yaml", "csv"].contains(&block.fence.as_str()) {
                    continue;
                }
                let name = step.name();
                let file = named_file(&block.before)
                    .unwrap_or_else(|| panic!("{name}: a file shown without its path"));
                let parts: Vec<&str> = std::iter::once("benchmarks")
                    .chain(std::iter::once("try-it"))
                    .chain(file.split('/'))
                    .collect();
                let text = read(&repo(&parts));
                let extension = Path::new(&file).extension().and_then(|e| e.to_str());
                if block.fence == "yaml" {
                    assert_eq!(extension, Some("yaml"), "{name}: {file}");
                    assert_eq!(block.body, text, "{name}: benchmarks/try-it/{file}");
                } else {
                    assert_eq!(extension, Some("csv"), "{name}: {file}");
                    match block.body.strip_suffix("…\n") {
                        None => assert_eq!(block.body, text, "{name}: benchmarks/try-it/{file}"),
                        Some(first) => {
                            assert!(first.lines().count() >= 2, "{name}: {file}");
                            assert!(
                                first.ends_with('\n')
                                    && text.starts_with(first)
                                    && first.len() < text.len(),
                                "{name}: benchmarks/try-it/{file}"
                            );
                            assert!(
                                block.before.contains(&format!("]({DOWNLOAD}{file})")),
                                "{name}: the first lines of {file} without a link to download it"
                            );
                        }
                    }
                }
                shown += 1;
            }
        }
    }
    assert!(shown >= 15, "{shown}");
}

/// Every file of `benchmarks/try-it/` is named on a page, so a reader can find it, and
/// every file a page names is there; each step's folder is one of them.
#[test]
fn every_file_in_benchmarks_is_on_a_page() {
    let path = Regex::new(r"`benchmarks/try-it/([a-z0-9-]+/[a-z0-9.-]+)`").unwrap();
    let mut named = BTreeSet::new();
    for page in Page::ALL {
        for m in path.captures_iter(&page.text()) {
            named.insert(m[1].to_owned());
        }
        for step in page.steps() {
            if let Some(folder) = step.folder() {
                assert!(folders().contains(&folder), "{}: {folder}", step.name());
            }
        }
    }
    let mut there = BTreeSet::new();
    for folder in folders() {
        for (file, _) in folder_files(&folder) {
            there.insert(format!("{folder}/{file}"));
        }
    }
    assert_eq!(named, there);
    // Every link to download a file is to a file that is there.
    let link = Regex::new(&format!(r"\]\({}([^)]+)\)", regex::escape(DOWNLOAD))).unwrap();
    let mut linked = 0;
    for page in Page::ALL {
        for m in link.captures_iter(&page.text()) {
            assert!(there.contains(&m[1]), "docs/{}: {}", page.file(), &m[1]);
            linked += 1;
        }
    }
    assert_eq!(linked, 7);
}

/// Every model of `benchmarks/try-it/` loads and runs to the end; a file named
/// `mistake` is refused instead, as its step shows. The line of 1,000 machines runs one
/// hour of its fifty here.
#[test]
fn every_model_in_benchmarks_runs() {
    let dir = Dir::new();
    let mut models = 0;
    for folder in folders() {
        for (file, path) in folder_files(&folder) {
            let extension = Path::new(&file).extension().and_then(|e| e.to_str());
            if extension != Some("yaml") || file.contains(".checks.") || file.contains(".shapes.") {
                continue;
            }
            dir.write("model.yaml", &read(&path));
            // An order list lies beside its model.
            for (list, path) in folder_files(&folder) {
                if read(&path).starts_with("id,") {
                    dir.write(&list, &read(&path));
                }
            }
            let validated = dir.taktsim(&["validate", "model.yaml", "--format", "json"]);
            if file.starts_with("mistake") {
                assert_eq!(validated.code, 1, "{folder}/{file}: {}", validated.stdout);
                continue;
            }
            assert_eq!(validated.code, 0, "{folder}/{file}: {}", validated.stderr);
            let mut args = vec!["run", "model.yaml", "--format", "json"];
            if file == "big.yaml" {
                args.extend(["--horizon", "1h", "--no-traces"]);
            } else if read(&path).contains("precision:") {
                args.extend(["--max-runs", "200", "--max-seconds", "600"]);
            }
            let ran = dir.taktsim(&args);
            assert_eq!(ran.code, 0, "{folder}/{file}: {}", ran.stderr);
            assert_eq!(ran.json()["complete"], true, "{folder}/{file}");
            models += 1;
        }
    }
    assert_eq!(models, 33);
}

/// A file of `benchmarks/try-it/`.
fn file(folder: &str, name: &str) -> String {
    read(&repo(&["benchmarks", "try-it", folder, name]))
}

/// `text` with `from` replaced by `to`, once, after checking it is there.
fn changed(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "`{from}` in\n{text}");
    text.replacen(from, to, 1)
}

/// Where a page says a file is another with one change ("the same line, with …"), it
/// is, and where it says to copy a file of an earlier step, the copy is that file.
#[test]
fn a_file_said_to_be_another_with_one_change_is() {
    let line = file("first-line", "line.yaml");
    let one_line = "experiment: {type: terminating, horizon: 8h}";
    let started = changed(
        &line,
        one_line,
        r#"experiment: {type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}"#,
    );
    assert_eq!(file("measured-week", "line.yaml"), started);
    assert_eq!(file("oee", "line.yaml"), started);
    assert_eq!(file("store", "line.yaml"), line);
    assert_eq!(
        file("first-line", "mistake.yaml"),
        changed(
            &line,
            "cut, type: Machine, cycle_time",
            "cut, type: Machine, cycle_tme"
        )
    );
    assert_eq!(
        file("precision", "line.yaml"),
        changed(
            &line,
            one_line,
            "experiment:\n  type: terminating\n  horizon: 8h\n  precision: { throughput(sink): 2% }"
        )
    );
    let source = "{id: source, type: Source, interarrival: {dist: exponential, mean: 50s}";
    let setup = changed(
        &line,
        "mttr: 10min}",
        "mttr: 10min, setup: {per_variant: 30s}}",
    );
    for (name, release) in [
        (
            "even.yaml",
            "sequence: [large, small, small, large, small, small, large, small, small, small]",
        ),
        ("shares.yaml", "variants: {large: 30%, small: 70%}"),
        (
            "campaign.yaml",
            "sequence: [{variant: large, count: 30 parts}, {variant: small, count: 70 parts}]",
        ),
    ] {
        assert_eq!(
            file("variants", name),
            changed(&setup, source, &format!("{source}, {release}")),
            "{name}"
        );
    }
    assert_eq!(
        file("routing", "mistake.yaml"),
        changed(
            &file("routing", "routed.yaml"),
            "split: {cut: 5%, pack: 95%}",
            "to: [cut, pack]"
        )
    );
    assert_eq!(
        file("shifts", "shifts-downtime.yaml"),
        changed(
            &file("shifts", "shifts.yaml"),
            "counts_as: loss",
            "counts_as: planned_downtime"
        )
    );
}

// The main tour.

/// Tour step 1: no output claimed; the command it gives prints the version, and the
/// crate it builds from a checkout is there.
#[test]
fn tour_1_install() {
    let step = Page::Tour.step(1);
    assert_eq!(step.commands(), ["taktsim --version"]);
    assert!(step.blocks().iter().all(|b| b.fence == "sh"));
    assert!(step.text.contains("(install.md)"));
    assert!(
        step.text
            .contains("`cargo install --path crates/taktsim-cli`")
    );
    assert!(repo(&["crates", "taktsim-cli", "Cargo.toml"]).is_file());
    let version = Dir::new().taktsim(&["--version"]);
    assert_eq!(version.code, 0);
    assert!(version.stdout.starts_with("taktsim "), "{}", version.stdout);
}

/// Tour step 2: the first line validates and runs as shown, and the typo is refused
/// with the error shown, an unknown key at its place. The run prints its answer first,
/// nothing on stderr, and its id last (ADR-0049 §5, §7, §10).
#[test]
fn tour_2_model_a_small_line_and_run_it() {
    let walk = walk(&Page::Tour.step(2));
    assert!(
        walk.output("taktsim validate line.yaml")
            .stdout
            .starts_with("valid ")
    );
    let run = walk.output("taktsim run line.yaml");
    assert!(
        run.stdout.starts_with("In 8 h, first-line made 438 parts"),
        "{}",
        run.stdout
    );
    assert_eq!(run.stderr, "");
    assert_eq!(walk.runs.len(), 1, "{}", run.stdout);
    let typo = walk
        .dir
        .taktsim(&["validate", "mistake.yaml", "--format", "json"]);
    assert_eq!(typo.code, 1);
    assert!(
        typo.lines()
            .iter()
            .any(|l| l["type"] == "model.unknown_field"),
        "{}",
        typo.stderr
    );
}

/// What `taktsim view` says when the page is up, its two lines. The command
/// goes on until it is ended, which this does.
#[allow(clippy::unwrap_used)] // Test helper.
fn view_says(dir: &Dir, args: &[&str]) -> Vec<String> {
    let mut view = Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(args)
        .arg("--no-open")
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let said = BufReader::new(view.stdout.take().unwrap());
    let said = said.lines().take(2).map(Result::unwrap).collect();
    view.kill().unwrap();
    view.wait().unwrap();
    said
}

/// When `component` last changed its state before the welder's first repair, 48 min
/// into step 2's line, and to what.
#[allow(clippy::unwrap_used)] // Test helper.
fn last_state(dir: &Dir, set: &[&str], component: &str) -> (f64, String) {
    let ran = dir.taktsim(&[&["run", "line.yaml", "--format", "json"], set].concat());
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    let ran = ran.json();
    let id = ran["runs"][0]["run_id"].as_str().unwrap();
    let filter =
        format!("component == '{component}' and message == 'machine_state' and time < 48min");
    let args = [
        "trace", "query", id, "--filter", &filter, "--limit", "10000",
    ];
    let page = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    assert_eq!(page.code, 0, "{}", page.stderr);
    let page = page.json();
    let last = page["records"].as_array().unwrap().last().unwrap();
    let time = last["time"].as_str().unwrap().strip_suffix('s').unwrap();
    let state = last["state"].as_str().unwrap().to_owned();
    (time.parse().unwrap(), state)
}

/// Tour step 3: `taktsim view` says the two lines shown, with whichever port is free;
/// the welder breaks down at the time the page gives, and the cutter gets stuck behind a
/// full buffer of 5 but not behind one of 40. What the browser shows is tested in
/// `viewer/`.
#[test]
fn tour_3_watch_the_line_run() {
    let step = Page::Tour.step(3);
    assert_eq!(step.commands(), ["taktsim view line.yaml"]);
    let dir = Dir::new();
    dir.write("line.yaml", &file("first-line", "line.yaml"));
    let port = Regex::new(r":\d+/$").unwrap();
    let said: Vec<String> = view_says(&dir, &["view", "line.yaml"])
        .iter()
        .map(|line| port.replace(line, ":8300/").into_owned())
        .collect();
    let blocks = step.blocks();
    let shown = blocks.iter().find(|b| b.fence == "text").unwrap();
    assert_eq!(said, shown.body.lines().collect::<Vec<_>>());

    let (broke, state) = last_state(&dir, &[], "weld");
    assert_eq!(state, "down");
    assert!((broke - 2281.9).abs() < 0.1, "{broke}");
    assert!(step.text.contains("The clock shows 00:38:01"));
    let (stuck, state) = last_state(&dir, &[], "cut");
    assert_eq!(state, "blocked");
    // docs/what-it-can-do.md: "just under six minutes later".
    assert!((340.0..360.0).contains(&(stuck - broke)), "{stuck}");
    let set = ["--set", "components.buffer.capacity=40 parts"];
    let (broke_then, state) = last_state(&dir, &set, "weld");
    assert_eq!(state, "down");
    assert!((broke_then - broke).abs() < 0.1, "{broke_then}");
    let (_, state) = last_state(&dir, &set, "cut");
    assert_ne!(state, "blocked");
}

/// Tour step 4: twenty runs print the error bars shown; the same command again answers
/// the same, from the store; and the JSON has each seed's own value.
#[test]
fn tour_4_twenty_runs_and_an_error_bar() {
    let walk = walk(&Page::Tour.step(4));
    let first = &walk.output("taktsim run line.yaml --seed 1..20").stdout;
    let again = walk.ok(&["run", "line.yaml", "--seed", "1..20"]);
    assert_eq!(&again.stdout, first);
    let json = walk.ok(&["run", "line.yaml", "--seed", "1..20", "--format", "json"]);
    assert!(
        json.stdout.contains("\"per_replication\""),
        "{}",
        json.stdout
    );
}

/// Tour step 7: the week on two shifts prints the machine and shift rows shown, with
/// the cleaning stop in the calendar's line, and the calendar's own word for it in the
/// details.
#[test]
fn tour_7_two_shifts_breaks_and_a_planned_stop() {
    let walk = walk(&Page::Tour.step(7));
    let run = &walk.output("taktsim run shifts.yaml").stdout;
    assert!(run.contains("  two-shift  working time "), "{run}");
    assert!(run.contains(" · in a planned stop "), "{run}");
    let details = walk.ok(&["run", "shifts.yaml", "--details"]);
    assert!(
        details.stdout.contains("planned_stop"),
        "{}",
        details.stdout
    );
}

/// Tour step 9: the four files it names are the tutorial's, and the task names the page.
#[test]
fn tour_9_hand_the_task_to_an_ai_agent() {
    let step = Page::Tour.step(9);
    assert_eq!(step.commands(), Vec::<String>::new());
    for name in ["line.md", "fit-weeks.csv", "check-weeks.csv", "task.md"] {
        assert!(step.text.contains(&format!("`{name}`")), "{name}");
        assert!(repo(&["benchmarks", "tutorial", name]).is_file(), "{name}");
    }
    let task = read(&repo(&["benchmarks", "tutorial", "task.md"]));
    assert!(task.contains("`docs/try-it.md`"), "{task}");
    assert!(task.contains(&format!("\"{}\"", step.title)), "{task}");
    // What the reader gives the agent: everything below the `---` line.
    assert!(
        step.prose()
            .contains("everything in `task.md` below the `---` line")
    );
    assert!(task.contains("everything below the `---` line"), "{task}");
    assert_eq!(task.matches("\n---\n").count(), 1, "{task}");
}

/// Tour step 10: asks, and runs nothing.
#[test]
fn tour_10_tell_us() {
    let step = Page::Tour.step(10);
    assert!(step.blocks().is_empty());
}

// Explore more.

/// Explore more, step 1: refused without limits, then precise in 10 runs; the 1 % its
/// question asks for is reached too.
#[test]
fn more_1_run_until_the_answer_is_precise_enough() {
    let step = Page::More.step(1);
    let walk = walk(&step);
    let one = r#"--set "experiment.precision={throughput(sink): 1%}""#;
    assert!(step.text.contains(&format!("`{one}`")));
    let ran = walk.ok(&[
        "run",
        "line.yaml",
        "--max-runs",
        "200",
        "--max-seconds",
        "600",
        "--set",
        "experiment.precision={throughput(sink): 1%}",
        "--format",
        "json",
    ]);
    assert_eq!(ran.json()["stop_reason"], "precision_reached");
}

/// Explore more, step 2: the warm-up found, a fixed one, the empty start counted, and
/// none at all refused, as shown.
#[test]
fn more_2_leave_out_the_hours_a_line_takes_to_fill() {
    let walk = walk(&Page::More.step(2));
    let missing = walk.dir.taktsim(&[
        "validate",
        "fill.yaml",
        "--set",
        "experiment={type: steady_state, horizon: 24h}",
        "--format",
        "json",
    ]);
    assert_eq!(missing.lines()[0]["type"], "model.warm_up_required");
}

/// Explore more, step 3: the queue at 80 % and at 90 % prints the lines the page
/// compares with the formula.
#[test]
fn more_3_check_taktsim_against_a_textbook_formula() {
    walk(&Page::More.step(3));
}

/// Explore more, step 4: the routed line prints the rows shown, and a way back that
/// states no share is refused as shown.
#[test]
fn more_4_send_parts_different_ways() {
    let walk = walk(&Page::More.step(4));
    let refused = walk
        .dir
        .taktsim(&["validate", "mistake.yaml", "--format", "json"]);
    assert_eq!(refused.lines()[0]["type"], "model.not_allowed");
}

/// Explore more, step 6: the inspection prints the lines shown; a retest runs;
/// `rework_to: sink` is refused with `weld` as the fix; the diagram names `rework_to`;
/// and the run's trace holds the inspection's decisions.
#[test]
fn more_6_scrap_and_rework() {
    let walk = walk(&Page::More.step(6));
    let render = &walk.output("taktsim render inspected.yaml").stdout;
    assert!(render.contains("rework_to: weld"), "{render}");
    let sink = walk.dir.taktsim(&[
        "validate",
        "inspected.yaml",
        "--set",
        "components.qc.rework_to=sink",
        "--format",
        "json",
    ]);
    assert_eq!(sink.lines()[0]["type"], "model.not_allowed");
    assert_eq!(sink.lines()[0]["example"], "weld");
    let id = &walk.runs[0];
    let filter = "message == 'inspection_decision'";
    let decisions = walk.ok(&["trace", "query", id, "--filter", filter, "--limit", "3"]);
    let found = decisions
        .stdout
        .lines()
        .filter(|l| l.contains(" decision qc"))
        .count();
    assert_eq!(found, 3, "{}", decisions.stdout);
}

/// Explore more, step 7: summer time adds the part of Monday's shift shown, the holiday
/// takes Wednesday out, and a detected warm-up is refused with a fixed one as the fix.
#[test]
fn more_7_summer_time_and_holidays_on_a_shift_calendar() {
    let walk = walk(&Page::More.step(7));
    let free = &walk.ran[1].outcome.stdout;
    assert!(walk.ran[1].line.contains("holidays"));
    assert!(!free.contains("2026-03-25"), "{free}");
    assert!(free.contains("2026-03-26"), "{free}");
    let detect = walk.dir.taktsim(&[
        "validate",
        "shifts.yaml",
        "--set",
        "experiment.type=steady_state",
        "--set",
        "experiment.warm_up={detect: mser5}",
        "--format",
        "json",
    ]);
    assert_eq!(detect.lines()[0]["type"], "model.not_allowed");
}

/// Explore more, step 10: the run id as the text prints it opens the trace, the query
/// shown finds the parts that waited longest, and `render` draws the line.
#[test]
fn more_10_ask_a_run_what_happened_inside_it() {
    let step = Page::More.step(10);
    assert!(step.text.contains("`Run id: taktsim-core-…`"));
    let walk = walk(&step);
    let id = &walk.runs[0];
    assert!(id.starts_with("taktsim-core-") && id.len() == 77, "{id}");
    let json = walk.ok(&["run", "line.yaml", "--format", "json"]);
    assert_eq!(json.json()["runs"][0]["run_id"], id.as_str());
    // A misspelt word in a filter is refused at its place.
    let typo = walk.dir.taktsim(&[
        "trace",
        "query",
        id,
        "--filter",
        "knd == 'item_disposed'",
        "--format",
        "json",
    ]);
    assert_eq!(typo.lines()[0]["type"], "trace.filter");
    // The other filters it names read the same trace.
    for filter in ["item == 37", "component == 'weld' and state == 'down'"] {
        assert!(
            step.text.contains(&format!("`--filter \"{filter}\"`")),
            "{filter}"
        );
        walk.ok(&["trace", "query", id, "--filter", filter, "--limit", "3"]);
    }
}

/// The size `store list` gives for the experiment of `id`, in KiB.
#[allow(clippy::unwrap_used)] // Test helper.
fn stored_kib(listing: &str, id: &str) -> u64 {
    let line = listing.lines().find(|l| l.starts_with(id)).unwrap();
    let kib = line.split(" · ").find(|f| f.ends_with(" KiB")).unwrap();
    kib.trim_end_matches(" KiB").parse().unwrap()
}

/// Explore more, step 11: the listing shown; without traces, less than half the
/// space; `trace query` on such a run is refused with a command that brings its trace
/// back, which works; one run of an experiment cannot be removed; the experiment can.
#[test]
fn more_11_see_what_is_stored_and_free_the_space() {
    let walk = walk(&Page::More.step(11));
    let listing = &walk.output("taktsim store list").stdout;
    let (traced, bare) = (&walk.experiments[0], &walk.experiments[1]);
    // Run again before it is removed, the experiment answers with the same id.
    assert_eq!(walk.experiments.len(), 3);
    assert_eq!(&walk.experiments[2], bare);
    assert!(
        stored_kib(listing, bare) * 2 < stored_kib(listing, traced),
        "{listing}"
    );
    // The one run outside both experiments is what `--loose` names and then removes.
    let dry = &walk.output("taktsim store remove --loose --dry-run").stdout;
    assert_eq!(dry.matches("would remove run ").count(), 1, "{dry}");
    assert!(dry.ends_with("; nothing is removed\n"), "{dry}");
    let done = &walk.output("taktsim store remove --loose").stdout;
    let gone = dry
        .lines()
        .next()
        .unwrap()
        .replace("would remove", "removed");
    assert!(done.starts_with(&gone), "{done}");
    // The experiment is removed by now: computed again, the same.
    let again = walk.ok(&["run", "line.yaml", "--seed", "21..40", "--no-traces"]);
    assert!(again.stdout.ends_with(&format!("Experiment id: {bare}\n")));
    // The run without its trace: the error's example gives it back.
    let id = &walk.runs[0];
    let gone = walk
        .dir
        .taktsim(&["trace", "query", id, "--format", "json"]);
    assert_eq!(gone.lines()[0]["type"], "trace.not_kept");
    let fix = pages::shell_words(gone.lines()[0]["example"].as_str().unwrap());
    assert_eq!(fix[0], "taktsim");
    let fix: Vec<&str> = fix[1..].iter().map(String::as_str).collect();
    walk.ok(&fix);
    walk.ok(&["trace", "query", id, "--limit", "1"]);
    let one = walk
        .dir
        .taktsim(&["store", "remove", id, "--format", "json"]);
    assert_eq!(one.code, 1, "{}", one.stderr);
    assert_eq!(one.lines()[0]["type"], "store.run_in_experiment");
}

/// Explore more, step 12: the line has the 1,000 components the page says, the slowest
/// machines on paper take 44 s, and it runs; one hour of its fifty here.
#[test]
fn more_12_a_line_of_1000_machines() {
    let step = Page::More.step(12);
    let model = file("big-line", "big.yaml");
    assert_eq!(model.matches("\n  - {id: ").count(), 1000);
    let slowest = Regex::new(r"mean: (\d+)s, sigma")
        .unwrap()
        .captures_iter(&model)
        .map(|c| c[1].parse::<u32>().unwrap())
        .max();
    assert_eq!(slowest, Some(44));
    assert!(step.text.contains("(44 s)"));
    walk_with(&step, |mut words| {
        words.extend(["--horizon".to_owned(), "1h".to_owned()]);
        words
    });
}

/// Explore more, step 13: the Assembly prints the lines shown, with fast bolts and slow
/// ones; without bolts the model is refused; and a vehicle takes the bolts the page says.
#[test]
fn more_13_join_parts_into_a_product() {
    let walk = walk(&Page::More.step(13));
    let run = walk.ok(&["run", "frames.yaml", "--format", "json"]).json();
    let consumed = run["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "consumed(join)")
        .unwrap();
    let of = |material: &str| {
        let values = consumed["values"].as_array().unwrap();
        let row = values.iter().find(|v| v["labels"]["material"] == material);
        row.unwrap()["value"].as_f64().unwrap()
    };
    let bolts = of("bolt") / of("frame");
    assert!((6.0..=8.0).contains(&bolts), "{bolts}");
}

#[test]
fn more_14_cut_a_panel_into_boards() {
    let walk = walk(&Page::More.step(14));
    let run = walk.ok(&["run", "panels.yaml", "--format", "json"]).json();
    let rows = |name: &str| {
        let metrics = run["metrics"].as_array().unwrap();
        let metric = metrics.iter().find(|m| m["name"] == name).unwrap();
        metric["values"].as_array().unwrap()
    };
    let of = |material: &str| {
        let row = rows("created(saw)")
            .iter()
            .find(|v| v["labels"]["material"] == material);
        row.unwrap()["value"].as_f64().unwrap()
    };
    let panels = rows("consumed(saw)")[0]["value"].as_f64().unwrap();
    assert!((7.0..=8.0).contains(&(of("board") / panels)));
    assert!((of("offcut") - 2.0 * panels).abs() < 0.5);
}

/// Explore more, step 15: the orders the page calls late by plan and late by bad luck
/// are, and with a second welder every order is on time in every run.
#[test]
fn more_15_a_week_of_orders() {
    let walk = walk(&Page::More.step(15));
    let on_time = |id: &str| {
        let shown = walk.ok(&["store", "show", id, "--format", "json"]).json();
        let metrics = shown["metrics"].as_array().unwrap();
        let metric = metrics
            .iter()
            .find(|m| m["name"] == "order_on_time()")
            .unwrap();
        let values = metric["values"].as_array().unwrap();
        let rows = values.iter().filter_map(|v| {
            let order = v["labels"]["order"].as_str()?;
            Some((order.to_owned(), v["value"].as_f64().unwrap()))
        });
        rows.collect::<std::collections::BTreeMap<_, _>>()
    };
    let one_welder = on_time(&walk.experiments[0]);
    assert!(one_welder["W10-02"] < 0.5, "{one_welder:?}");
    assert!((one_welder["W10-05"] - 0.95).abs() < 1e-9, "{one_welder:?}");
    let two_welders = on_time(&walk.experiments[1]);
    assert_eq!(two_welders.len(), 10);
    assert!(two_welders.values().all(|share| *share >= 1.0));
    // By priority the urgent order is always on time, and the one it passes is not.
    let by_priority = on_time(&walk.experiments[2]);
    assert!(by_priority["W10-02"] >= 1.0, "{by_priority:?}");
    assert!(by_priority["W10-01"] < 0.5, "{by_priority:?}");
    let ids = [walk.experiments[0].as_str(), walk.experiments[1].as_str()];
    let metric = "order_lateness()[order=W10-02]";
    let one = walk.ok(&["what-if", ids[0], ids[1], "--metric", metric]);
    assert!(one.stdout.contains("order W10-02"), "{}", one.stdout);
    let details = walk.ok(&["run", "line.yaml", "--seed", "1..20", "--details"]);
    for number in 1..=10 {
        let order = format!("W10-{number:02}");
        assert!(details.stdout.contains(&order), "{order}");
    }
}

/// Explore more, step 29: the two orders the plant made in another sequence are the ones
/// found, and the orders only one side has are named.
#[test]
fn more_29_when_was_each_order_finished() {
    let walk = walk(&Page::More.step(29));
    let id = walk.experiments[0].as_str();
    let compared = walk.dir.taktsim(&[
        "compare",
        id,
        "finished.csv",
        "--checks",
        "finished.checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(compared.code, 5, "{}", compared.stderr);
    let document = compared.json();
    let verdicts: Vec<(&str, &str)> = document["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let order = c["row"]["label"].as_str().unwrap();
            (order, c["verdict"].as_str().unwrap())
        })
        .collect();
    let expected = [
        ("order=J-01", "agrees"),
        ("order=J-02", "agrees"),
        ("order=J-03", "agrees"),
        ("order=J-04", "differs"),
        ("order=J-05", "differs"),
    ];
    assert_eq!(verdicts, expected);
    // J-04 is late in the plant, J-05 early.
    let gap = |i: usize| document["checks"][i]["gap"]["value"].as_f64().unwrap();
    assert!(gap(3) < 0.0 && gap(4) > 0.0, "{} {}", gap(3), gap(4));
    assert_eq!(document["orders_not_compared"][0]["order"], "J-06");
    assert_eq!(document["unused"][0]["entity"], "J-07");
}

/// Explore more, step 16: the station the page says stops the line most does, and
/// below the longest work time a shorter takt gives almost nothing.
#[test]
fn more_16_a_line_where_all_stations_move_together() {
    let walk = walk(&Page::More.step(16));
    let value = |id: &str, name: &str, station: Option<&str>| {
        let shown = walk.ok(&["store", "show", id, "--format", "json"]).json();
        let metrics = shown["metrics"].as_array().unwrap();
        let metric = metrics.iter().find(|m| m["name"] == name).unwrap();
        let values = metric["values"].as_array().unwrap();
        let row = values
            .iter()
            .find(|v| v["labels"]["station"].as_str() == station);
        row.unwrap()["value"].as_f64().unwrap()
    };
    let ids = &walk.experiments;
    let stopped = |station| value(&ids[0], "stop_share(final)", station);
    for other in [
        "trim", "wiring", "cockpit", "glass", "seats", "doors", "fluids",
    ] {
        assert!(stopped(Some("marriage")) > stopped(Some(other)), "{other}");
    }
    assert!(stopped(Some("marriage")) < stopped(None));
    let made = |run: usize| value(&ids[run], "throughput(finished)", None) * 3600.0;
    assert!(made(1) - made(0) > 3.0);
    assert!((made(2) - made(1)).abs() < 0.2);
}

/// Explore more, step 17: the larger lots are the line with two counts changed, and give
/// more than the quicker changeover, which gives more than the line as it is.
#[test]
fn more_17_a_line_that_changes_over_as_one() {
    let line = file("joint-changeover", "line.yaml");
    let lots = changed(
        &changed(&line, "count: 60 parts", "count: 120 parts"),
        "count: 40 parts",
        "count: 80 parts",
    );
    assert_eq!(file("joint-changeover", "big-lots.yaml"), lots);
    let walk = walk(&Page::More.step(17));
    let made: Vec<f64> = walk
        .experiments
        .iter()
        .map(|id| {
            let shown = walk.ok(&["store", "show", id, "--format", "json"]).json();
            let metrics = shown["metrics"].as_array().unwrap();
            let name = "throughput(finished)";
            let metric = metrics.iter().find(|m| m["name"] == name).unwrap();
            metric["values"][0]["value"].as_f64().unwrap() * 3600.0
        })
        .collect();
    assert!(
        made[0] + 5.0 < made[2] && made[2] + 2.0 < made[1],
        "{made:?}"
    );
}

/// Each machine and each product of the toaster line has a shape of its own.
#[test]
fn explore_step_18_machines_that_look_like_yours() {
    let walk = walk(&Page::More.step(18));
    let check = walk
        .dir
        .taktsim(&["shapes", "toaster-line.yaml", "--format", "json"])
        .json();
    for (kind, count) in [("stations", 12), ("units", 13)] {
        let all = check[kind].as_array().unwrap();
        assert_eq!(all.len(), count, "{kind}");
        for one in all {
            assert!(
                one["shape"].as_str().is_some() || one["has_shape"] == true,
                "{one}"
            );
        }
    }
    assert!(check["warnings"].as_array().unwrap().is_empty(), "{check}");

    // The page opens at 135 min: soon after, the winder stops, waits for a fitter, is
    // repaired and goes on.
    let args = ["run", "toaster-line.yaml", "--format", "json"];
    let ran = walk.dir.taktsim(&args).json();
    let id = ran["runs"][0]["run_id"].as_str().unwrap();
    let filter = "component == 'wind' and message == 'machine_state' \
                  and time > 134.8min and time < 136min";
    let args = ["trace", "query", id, "--filter", filter, "--format", "json"];
    let page = walk.dir.taktsim(&args).json();
    let mut states: Vec<_> = page["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| record["state"].as_str().unwrap())
        .collect();
    states.dedup();
    assert_eq!(states, ["busy", "unattended", "down", "busy"]);
}

/// Explore more, step 19: the kinds of stop add up to the press's own time stopped, and
/// one of them, named in `--set`, is what the page changes.
#[test]
fn more_19_several_kinds_of_stop() {
    let walk = walk(&Page::More.step(19));
    let shown = |run: usize| {
        let id = &walk.experiments[run];
        walk.ok(&["store", "show", id, "--format", "json"]).json()
    };
    let before = shown(0);
    let metrics = before["metrics"].as_array().unwrap();
    let shares = metrics.iter().find(|m| m["name"] == "stop_share(press)");
    let values = shares.unwrap()["values"].as_array().unwrap();
    let value = |v: &taktsim_model::Json| v["value"].as_f64().unwrap();
    let (kinds, total): (Vec<_>, Vec<_>) = values
        .iter()
        .partition(|v| v["labels"]["stop"].as_str().is_some());
    assert_eq!((kinds.len(), total.len()), (3, 1));
    let sum: f64 = kinds.iter().map(|v| value(v)).sum();
    assert!((sum - value(total[0])).abs() < 1e-9);
    // The file edited as the page's `--set` says gives the same runs.
    let line = file("stops", "line.yaml");
    walk.dir
        .write("line.yaml", &changed(&line, "mean: 25min", "mean: 12min"));
    let edited = walk.ok(&["run", "line.yaml", "--seed", "1..100", "--format", "json"]);
    assert_eq!(
        edited.json()["experiment_id"].as_str().unwrap(),
        walk.experiments[1]
    );
}

/// Explore more, step 20: with one fitter each press waits for more than the way, and the
/// second fitter of the page's `--set` takes about half of the wait, as the page says.
#[test]
fn more_20_who_comes_when_a_machine_stops() {
    let walk = walk(&Page::More.step(20));
    let share = |run: usize, id: &str, state: &str| state_share(&walk, run, id, state).unwrap();
    for press in ["press-a", "press-b"] {
        let one = share(0, press, "unattended");
        let two = share(1, press, "unattended");
        assert!(two > 0.4 * one && two < 0.6 * one, "{press}: {one}, {two}");
    }
    assert!(share(0, "fitters", "free") > 0.5);
}

/// Explore more, step 21: one person is never free while the lathes wait for them a fifth of
/// the shift; a second one brings a fifth more parts and is free with the first for a good
/// part of it.
#[test]
fn more_21_one_person_for_several_machines() {
    let walk = walk(&Page::More.step(21));
    let share = |run: usize, id: &str, state: &str| state_share(&walk, run, id, state).unwrap();
    assert!(share(0, "workers", "free") < 0.01);
    for lathe in ["lathe-a", "lathe-b", "lathe-c"] {
        assert!((share(0, lathe, "unattended") - 0.2).abs() < 0.02);
        assert!(share(1, lathe, "unattended") < 0.05);
        let more = share(1, lathe, "busy") / share(0, lathe, "busy");
        assert!(more > 1.17 && more < 1.24, "{more}");
    }
    assert!(share(1, "workers", "free") > 0.4);
}

/// Explore more, step 22: each pallet up to the fifth brings more, the sixth a little, and
/// from there on nothing shows.
#[test]
fn more_22_how_many_pallets() {
    let walk = walk(&Page::More.step(22));
    let json = walk.ok(&[
        "sweep",
        "line.yaml",
        "--vary",
        "components.pallets.count=2..8",
        "--seed",
        "1..20",
        "--format",
        "json",
    ]);
    let document = json.json();
    let mut rows = document["rows"].as_array().unwrap().iter();
    let rate = rows.find(|r| r["metric"] == "throughput(done)").unwrap();
    let verdict = |base: f64, other: f64| {
        let mut all = rate["differences"].as_array().unwrap().iter();
        let of = |d: &&taktsim_model::Json| {
            d["base"].as_f64() == Some(base) && d["other"].as_f64() == Some(other)
        };
        all.find(of).unwrap()["verdict"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for setting in [0.0, 1.0, 2.0, 3.0] {
        assert_eq!(verdict(setting, setting + 1.0), "higher", "{setting}");
    }
    assert_eq!(verdict(4.0, 5.0), "no_significant_difference");
    assert_eq!(verdict(4.0, 6.0), "no_significant_difference");
}

/// Explore more, step 23: one more pallet brings most, although the presses are busiest, and a
/// part gets through sooner with quicker presses.
#[test]
fn more_23_what_to_change_first() {
    let walk = walk(&Page::More.step(23));
    let said = |more: &[&str]| {
        let args = ["explain", &walk.experiments[0], "--format", "json"];
        walk.ok(&[&args[..], more].concat()).json()
    };
    let first = |document: &taktsim_model::Json| {
        let first = &document["changes"][0];
        let of = |key: &str| first[key].as_str().unwrap().to_owned();
        (of("component"), of("what"))
    };
    let rate = said(&[]);
    assert_eq!(rate["answer"], "one");
    assert_eq!(first(&rate), ("pallets".to_owned(), "count".to_owned()));
    for press in ["press-a", "press-b"] {
        let busy = state_share(&walk, 0, press, "busy").unwrap();
        assert!(busy > 0.8, "{press}: {busy}");
    }
    let lead = said(&["--metric", "lead_time(done)"]);
    assert_eq!(lead["better"], "lower");
    assert_ne!(first(&lead).0, "pallets");
}

/// A share of `state_shares(<id>)` in the experiment of the walk's run `run`.
fn state_share(walk: &pages::Walk, run: usize, id: &str, state: &str) -> Option<f64> {
    let shown = walk.ok(&["store", "show", &walk.experiments[run], "--format", "json"]);
    let result = shown.json();
    let name = format!("state_shares({id})");
    let mut metrics = result["metrics"].as_array()?.iter();
    let shares = metrics.find(|m| m["name"] == name.as_str())?;
    let mut values = shares["values"].as_array()?.iter();
    values.find(|v| v["labels"]["state"] == state)?["value"].as_f64()
}

/// Explore more, step 24: the page is written, and says what it holds.
#[test]
fn more_24_take_a_run_with_you() {
    walk(&Page::More.step(24));
}

/// Explore more, step 28: the report names the rows that are wrong in the page's file, the
/// missing hour among them, and says nothing of the week it was made from.
#[test]
fn more_28_what_is_wrong_with_the_data() {
    let walk = walk(&Page::More.step(28));
    let checked = |data: &str| {
        let args = ["check-data", "line.yaml", data];
        let checks = ["--checks", "line.checks.yaml", "--format", "json"];
        walk.dir.taktsim(&[&args[..], &checks].concat())
    };
    let report = checked("monday.csv");
    assert_eq!(report.code, 5, "{}", report.stderr);
    let report = report.json();
    let counts: Vec<(&str, f64)> = report["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["kind"].as_str().unwrap(), c["count"].as_f64().unwrap()))
        .collect();
    assert_eq!(
        counts,
        [
            ("missing_value", 1.0),
            ("implausible", 1.0),
            ("silence", 2.0),
            ("repeated_row", 26.0)
        ]
    );
    walk.dir
        .write("week.csv", &file("measured-week", "week.csv"));
    let week = checked("week.csv");
    assert_eq!(week.code, 0, "{}", week.stdout);
    assert_eq!(week.json()["faults"].as_array().unwrap().len(), 0);
    // And the whole week, in which the welder broke down twice within half an hour.
    let checks = file("measured-week", "line.checks.yaml");
    walk.dir.write("week.checks.yaml", &checks);
    let args = ["check-data", "line.yaml", "week.csv", "--checks"];
    let week = walk
        .dir
        .taktsim(&[&args[..], &["week.checks.yaml"]].concat());
    assert_eq!(week.code, 0, "{}", week.stdout);
    assert!(
        week.stdout.contains("nothing wrong found"),
        "{}",
        week.stdout
    );
}

/// Explore more, step 25: Wednesday's early shift, with one fitter of two, is the slowest,
/// Friday has one shift of six hours, and half a shift of 120 h of two people is missing.
#[test]
fn more_25_a_friday_that_ends_at_noon() {
    let walk = walk(&Page::More.step(25));
    let missing = state_share(&walk, 0, "fitters", "missing").unwrap();
    // One of two from 06:00 to 14:00, without the break, which is time off for both.
    assert!((missing - 7.5 / 240.0).abs() < 1e-9, "{missing}");
    let shown = walk.ok(&["store", "show", &walk.experiments[0], "--format", "json"]);
    let shown = shown.json();
    let shifts = shown["shifts"].as_array().unwrap();
    assert_eq!(shifts.len(), 9);
    let made = |shift: &taktsim_model::Json| {
        let mut metrics = shift["metrics"].as_array().unwrap().iter();
        let made = metrics.find(|m| m["name"] == "throughput(boxes)").unwrap();
        made["values"].as_array().unwrap()[0]["value"]
            .as_f64()
            .unwrap()
    };
    let slowest = shifts.iter().min_by(|a, b| made(a).total_cmp(&made(b)));
    let slowest = slowest.unwrap();
    assert_eq!(slowest["date"], "2026-03-04");
    assert_eq!(slowest["shift"], "early");
    let last = shifts.last().unwrap();
    assert_eq!(last["date"], "2026-03-06");
    assert!(last["to"].as_str().unwrap().contains("T12:00:00"), "{last}");
}

/// Explore more, step 26: 15 % are missing on top of Wednesday morning's one of two. By hand, 65.5
/// hours of each fitter's week are working time, and of these 131 the draws decide 116. In 100
/// weeks, two people with some 2 stretches of 5 shifts each are about 400 draws, whose share
/// is 15 ± 2 %, so the state is within 3 × 0.01 of what it is by hand.
#[test]
fn more_26_when_somebody_is_ill() {
    let walk = walk(&Page::More.step(26));
    let missing = state_share(&walk, 0, "fitters", "missing").unwrap();
    let by_hand = (7.5 + 0.15 * 116.0) / 240.0;
    assert!((missing - by_hand).abs() < 0.03, "{missing} {by_hand}");
}

/// Explore more, step 27: the 22 parts that were in the line come off it by ten, and the
/// result says that they were there.
#[test]
fn more_27_a_monday_that_starts_with_parts_in_the_line() {
    let walk = walk(&Page::More.step(27));
    let value = |run: usize, name: &str| {
        let shown = walk.ok(&["store", "show", &walk.experiments[run], "--format", "json"]);
        let shown = shown.json();
        let mut metrics = shown["metrics"].as_array().unwrap().iter();
        let metric = metrics.find(|m| m["name"] == name)?;
        metric["values"].as_array().unwrap()[0]["value"].as_f64()
    };
    assert_eq!(value(0, "items_at_start"), None);
    assert_eq!(value(1, "items_at_start"), Some(22.0));
    let more = value(1, "delivered(truck)").unwrap() - value(0, "delivered(truck)").unwrap();
    assert!((21.0..=22.0).contains(&more), "{more}");
}

/// Explore more, step 30: the welder's time is found in the week (it was made with 55 s), only
/// that number changes, and a model changed afterwards has a certificate that no longer holds.
#[test]
fn more_30_let_the_data_set_the_time() {
    let walk = walk(&Page::More.step(30));
    let given = file("measured-week", "line.yaml");
    let fitted = read(&walk.dir.path().join("line.fitted.yaml"));
    let changed = given.lines().zip(fitted.lines()).filter(|(a, b)| a != b);
    assert_eq!(changed.count(), 1, "{fitted}");
    let document = walk.dir.path().join("line.fitted.certificate.json");
    let certificate: taktsim_run::Certificate =
        taktsim_model::decode_str(&read(&document), taktsim_model::Format::Json).unwrap();
    let interval = certificate.values[0].interval.clone().unwrap();
    let truth = 55.0 / 45.0;
    assert!(
        interval[0] < truth && truth < interval[1],
        "{interval:?} holds {truth}"
    );
    let other = fitted.replace("40s", "41s");
    assert_ne!(other, fitted);
    walk.dir.write("line.fitted.yaml", &other);
    let ran = walk.ok(&["run", "line.fitted.yaml"]);
    assert!(
        ran.stderr.contains("run.certificate_stale"),
        "{}",
        ran.stderr
    );
}

/// Explore more, step 31: the page opens with the document of each comparison, of which the
/// first has one value that does not match and the second has none. `view` goes on until it
/// is ended, so here it saves the page.
#[test]
fn more_31_see_where_the_model_and_the_plant_differ() {
    let step = Page::More.step(31);
    let walk = walk_with(&step, |mut words| {
        if words[0] == "view" {
            let page = format!("{}.html", words[3]);
            words.extend(["--save".to_owned(), page]);
        }
        words
    });
    let differ = |file: &str| {
        let text = std::fs::read_to_string(walk.dir.path().join(file)).unwrap();
        let document = taktsim_model::parse(&text, taktsim_model::Format::Json).unwrap();
        let document = document.to_json();
        let checks = document["checks"].as_array().unwrap().iter();
        let differ = checks.filter(|check| check["verdict"] == "differs");
        differ
            .map(|check| check["row"]["states"][0].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(differ("gap.json"), ["starved"]);
    assert_eq!(differ("again.json"), Vec::<String>::new());
    for page in ["gap.json.html", "again.json.html"] {
        assert!(walk.dir.path().join(page).exists(), "{page}");
    }
}

/// Explore more, step 32: the missing wire took 24 min, a part a minute, and nobody had named
/// it. Without it the day misses about as many; with it, it is explained, and it is the worst.
#[test]
fn more_32_what_each_stop_of_yesterday_cost() {
    let walk = walk(&Page::More.step(32));
    let of = |checks: &str| {
        let args = [
            "stop-costs",
            "line.yaml",
            "march.csv",
            "--checks",
            checks,
            "--format",
            "json",
        ];
        walk.ok(&args).json()
    };
    let (before, after) = (of("line.checks.yaml"), of("wire.checks.yaml"));
    assert_eq!(before["answer"], "missing");
    assert_eq!(before["unused_names"][0]["signal"], "no wire");
    let (lower, upper) = (&before["missing"]["lower"], &before["missing"]["upper"]);
    let wire = after["stops"][0]["cost"]["value"].as_f64().unwrap();
    assert!(
        lower.as_f64().unwrap() < wire && wire < upper.as_f64().unwrap(),
        "{wire}"
    );
    assert!((22.0..=25.0).contains(&wire), "{wire}");
    assert_eq!(after["answer"], "explained");
    assert_eq!(after["stops"][0]["reason"], "no wire");
}
