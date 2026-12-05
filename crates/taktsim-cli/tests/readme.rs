//! The README's 30-second example (roadmap M13, A8, ADR-0031 §1). Everything it
//! runs is read from `README.md` itself, so the example CI times is the one people
//! read, and a change to either fails here.
//!
//! In every test job (debug):
//! - the README's Rust block is `examples/readme.rs`, byte for byte;
//! - its commands are `taktsim validate` and `taktsim run` on its model, both run,
//!   and the output the README shows is what `run` prints;
//! - the Rust program runs and prints what the README says it prints.
//!
//! `a8_the_readme_example_runs_in_under_a_second` is ignored here: CI's `readme` job
//! runs it in a release build on every tier-1 target (ADR-0007: the release
//! binary, run only, excluding the build; ADR-0010: median of at least 10 runs).

mod support;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use regex::Regex;
use support::{Dir, Outcome, repo};

/// The README's example, as the README writes it.
struct Readme {
    /// The whole text, its line ends normalized.
    text: String,
    /// The one YAML block: the model.
    model: String,
    /// The one `sh` block of `taktsim` commands, each without the binary's name
    /// and without its comment.
    commands: Vec<Vec<String>>,
    /// The one Rust block.
    rust: String,
    /// The one `text` block: what `run` prints.
    output: String,
}

/// Each fenced block of `markdown` whose info string is `lang`, in order.
fn blocks(markdown: &str, lang: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current: Option<String> = None;
    let mut inside_other = false;
    for line in markdown.lines() {
        let fence = line.trim_start().strip_prefix("```");
        match (&mut current, fence) {
            (None, Some(info)) if !inside_other => {
                if info.trim() == lang {
                    current = Some(String::new());
                } else {
                    inside_other = true;
                }
            }
            (None, Some(_)) => inside_other = false,
            (Some(block), Some(_)) => {
                found.push(std::mem::take(block));
                current = None;
            }
            (Some(block), None) => {
                block.push_str(line);
                block.push('\n');
            }
            (None, None) => {}
        }
    }
    found
}

/// The one block of `lang` that `keep` accepts.
#[allow(clippy::panic)] // Test helper: a README without it fails the test.
fn one(markdown: &str, lang: &str, keep: impl Fn(&str) -> bool) -> String {
    let mut kept: Vec<String> = blocks(markdown, lang)
        .into_iter()
        .filter(|b| keep(b))
        .collect();
    match kept.len() {
        1 => kept.remove(0),
        n => panic!("the README has {n} such `{lang}` blocks, not one"),
    }
}

/// A line of a `sh` block without its comment.
fn command_part(line: &str) -> &str {
    line.split('#').next().unwrap_or("").trim()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn readme() -> Readme {
    let text = std::fs::read_to_string(repo(&["README.md"]))
        .unwrap()
        .replace("\r\n", "\n");
    let model = one(&text, "yaml", |_| true);
    let commands = one(&text, "sh", |block| {
        block
            .lines()
            .map(command_part)
            .filter(|l| !l.is_empty())
            .all(|l| l.starts_with("taktsim "))
    });
    let commands = commands
        .lines()
        .map(command_part)
        .filter(|l| !l.is_empty())
        .map(|l| l.split_whitespace().skip(1).map(str::to_owned).collect())
        .collect();
    let rust = one(&text, "rust", |_| true);
    let output = one(&text, "text", |_| true);
    Readme {
        text,
        model,
        commands,
        rust,
        output,
    }
}

/// A fresh directory with the README's model saved as its commands name it.
fn dir_with_model(readme: &Readme) -> Dir {
    let dir = Dir::new();
    dir.write("line-a.yaml", &readme.model);
    dir
}

/// The README's commands, run in `dir`.
fn run_commands(readme: &Readme, dir: &Dir) -> Vec<Outcome> {
    readme
        .commands
        .iter()
        .map(|words| {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            dir.taktsim(&words)
        })
        .collect()
}

/// `examples/readme.rs`, built beside the binary: cargo builds a package's examples
/// with its tests, and puts them in `examples/` of the same profile directory.
fn example_binary() -> PathBuf {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_taktsim"));
    let dir = bin.parent().map(PathBuf::from).unwrap_or_default();
    dir.join("examples")
        .join(format!("readme{}", std::env::consts::EXE_SUFFIX))
}

/// The Rust program, run in `dir` with no argument, as the README runs it.
#[allow(clippy::unwrap_used)] // Test helper.
fn run_example(dir: &Dir) -> Outcome {
    let binary = example_binary();
    assert!(
        binary.is_file(),
        "{} is missing: build it with `cargo build -p taktsim-cli --example readme` \
         (and `--release` for the timing test)",
        binary.display()
    );
    let output = Command::new(&binary)
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Outcome {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn the_readme_rust_block_is_examples_readme_rs() {
    let example =
        std::fs::read_to_string(repo(&["crates", "taktsim-cli", "examples", "readme.rs"]))
            .unwrap()
            .replace("\r\n", "\n");
    assert_eq!(readme().rust, example);
}

#[test]
fn the_readme_commands_validate_and_run_its_model() {
    let readme = readme();
    assert_eq!(
        readme.commands,
        [["validate", "line-a.yaml"], ["run", "line-a.yaml"]]
    );
    let dir = dir_with_model(&readme);
    let outcomes = run_commands(&readme, &dir);
    for outcome in &outcomes {
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    }
    assert!(
        outcomes[0].stdout.starts_with("valid "),
        "{}",
        outcomes[0].stdout
    );
    // Every line the README shows, in the order it shows them.
    let printed: Vec<&str> = outcomes[1].stdout.lines().map(str::trim_end).collect();
    let mut at = 0;
    for line in readme.output.lines().map(str::trim_end) {
        let found = printed[at..].iter().position(|p| *p == line);
        assert!(
            found.is_some(),
            "the README shows `{line}`; `run` prints:\n{}",
            outcomes[1].stdout
        );
        at += found.unwrap_or(0) + 1;
    }
    assert!(!dir.store_is_empty(), "the run is kept in the store");
}

/// The README quotes the delivered count of twenty seeds.
#[test]
fn the_readme_quotes_twenty_seeds() {
    let readme = readme();
    let dir = dir_with_model(&readme);
    let outcome = dir.taktsim(&["run", "line-a.yaml", "--seed", "1..20"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let delivered = Regex::new(r"[0-9]+ ± [0-9]+ items delivered").unwrap();
    let quoted = delivered
        .find(&outcome.stdout)
        .map(|m| format!("`{}`", m.as_str()));
    assert!(
        quoted
            .as_ref()
            .is_some_and(|q| readme.text.contains(q.as_str())),
        "the README should quote {quoted:?}"
    );
}

#[test]
fn the_readme_rust_example_prints_what_the_readme_says() {
    let readme = readme();
    let dir = dir_with_model(&readme);
    let outcome = run_example(&dir);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let lines: Vec<&str> = outcome.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{}", outcome.stdout);
    for line in lines {
        assert!(
            readme.text.contains(&format!("`{line}`")),
            "the README should quote `{line}`"
        );
    }
    assert!(!dir.store_is_empty(), "the run is kept in the store");
}

/// The median, the fastest, the slowest and the first of `times`.
fn spread(times: &[Duration]) -> (Duration, Duration, Duration, Duration) {
    let mut sorted = times.to_vec();
    sorted.sort();
    let n = sorted.len();
    let median = if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2
    };
    (median, sorted[0], sorted[n - 1], times[0])
}

/// Runs of each half of the example; ADR-0010 asks for at least 10.
const RUNS: usize = 10;

/// A8 (spec §11): "README example runs in under 1 s from the CLI and from Rust".
/// Each run starts in a fresh directory with an empty store, so the model really
/// runs; the CLI's time covers both its commands, the program's its whole process.
/// Both medians must be under a second.
#[test]
#[ignore = "timed in release by CI's readme job (ADR-0031 §1)"]
fn a8_the_readme_example_runs_in_under_a_second() {
    // A debug build would time something users never run (ADR-0007): the binary
    // and the program must be the release profile's.
    let profile = PathBuf::from(env!("CARGO_BIN_EXE_taktsim"));
    assert!(
        profile.parent().is_some_and(|d| d.ends_with("release")),
        "time the release build: cargo nextest run --release -p taktsim-cli --test readme \
         --run-ignored ignored-only (found {})",
        profile.display()
    );
    let readme = readme();
    let mut cli = Vec::with_capacity(RUNS);
    let mut rust = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let dir = dir_with_model(&readme);
        let start = Instant::now();
        let outcomes = run_commands(&readme, &dir);
        cli.push(start.elapsed());
        for outcome in &outcomes {
            assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        }

        let dir = dir_with_model(&readme);
        let start = Instant::now();
        let outcome = run_example(&dir);
        rust.push(start.elapsed());
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    }
    let limit = Duration::from_secs(1);
    let mut report = String::from(
        "| target | example | median (ms) | min | max | first run |\n| --- | --- | --- | --- | --- | --- |\n",
    );
    let target = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
    for (name, times) in [
        ("CLI: validate + run", &cli),
        ("Rust: examples/readme.rs", &rust),
    ] {
        let (median, min, max, first) = spread(times);
        let _ = writeln!(
            report,
            "| {target} | {name} | {:.1} | {:.1} | {:.1} | {:.1} |",
            ms(median),
            ms(min),
            ms(max),
            ms(first)
        );
    }
    // ci/readme-timing.sh takes the table from the log: its lines start with `| `.
    eprint!("{report}");
    assert!(
        spread(&cli).0 < limit,
        "CLI median not under 1 s:\n{report}"
    );
    assert!(
        spread(&rust).0 < limit,
        "Rust median not under 1 s:\n{report}"
    );
}

/// A duration in milliseconds, for the report.
fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
