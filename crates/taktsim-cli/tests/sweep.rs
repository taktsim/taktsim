//! `taktsim sweep` through the real binary (ADR-0070): the view a person reads, the
//! document, and how it ends.

mod support;

use support::pages::read;
use support::{Dir, repo};

fn dir() -> Dir {
    let dir = Dir::new();
    let line = read(&repo(&["benchmarks", "try-it", "equipment", "line.yaml"]));
    dir.write("line.yaml", &line);
    dir
}

const PALLETS: &str = "components.pallets.count=2..7";

/// The view: a line per setting, which one is best, and what may be concluded. `--details`
/// adds to it and changes no byte of the JSON.
#[test]
fn the_view_says_which_setting_is_best_and_which_cannot_be_told_from_it() {
    let dir = dir();
    let asked = ["sweep", "line.yaml", "--vary", PALLETS, "--seed", "1..5"];
    let view = dir.taktsim(&asked);
    assert_eq!(view.code, 0, "{}", view.stderr);
    insta::assert_snapshot!("sweep_pallets", view.stdout);
    let progress: Vec<&str> = view.stderr.lines().collect();
    assert_eq!(progress.len(), 6, "{progress:?}");
    assert_eq!(
        progress[1],
        "progress[sweep.setting]: components.pallets.count = 3: 5 runs (2 of 6)"
    );

    let details = dir.taktsim(&[&asked[..], &["--details"]].concat());
    assert!(details.stdout.starts_with(&view.stdout));
    assert!(
        details
            .stdout
            .contains("components.pallets.count = 2: exp-")
    );

    let json = dir.taktsim(&[&asked[..], &["--format", "json"]].concat());
    let short = dir.taktsim(&[&asked[..], &["--format", "json-summary"]].concat());
    assert_eq!(json.json()["format"], "taktsim-sweep/1");
    assert_eq!(json.stdout, short.stdout);
    // Nobody waits for the summary: no line on how far it is.
    assert_eq!(short.stderr, "");
}

/// A setting is a stored run like any other: `what-if` and `store show` take its id, and
/// `run` with that value finds it.
#[test]
fn a_setting_is_a_stored_run() {
    let dir = dir();
    let vary = "components.pallets.count=3,4";
    let swept = dir.taktsim(&[
        "sweep",
        "line.yaml",
        "--vary",
        vary,
        "--seed",
        "1..3",
        "--format",
        "json",
    ]);
    let document = swept.json();
    let id = |at: usize| {
        document["settings"][at]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let compared = dir.taktsim(&["what-if", &id(0), &id(1)]);
    assert_eq!(compared.code, 0, "{}", compared.stderr);
    assert!(
        compared.stdout.contains("pallets count"),
        "{}",
        compared.stdout
    );
    let set = "components.pallets.count=4";
    let alone = dir.taktsim(&[
        "run",
        "line.yaml",
        "--set",
        set,
        "--seed",
        "1..3",
        "--format",
        "json",
    ]);
    assert_eq!(alone.json()["experiment_id"].as_str(), Some(id(1).as_str()));
    assert!(alone.stderr.contains("\"reused\":true"), "{}", alone.stderr);
}

/// One run each: the values are shown, and nothing is called better.
#[test]
fn one_run_each_says_how_to_judge() {
    let dir = dir();
    let vary = "components.pallets.count=5,6";
    let view = dir.taktsim(&["sweep", "line.yaml", "--vary", vary]);
    assert_eq!(view.code, 0);
    assert!(
        view.stdout
            .contains("No setting is judged better than another")
            && view.stdout.contains("--seed 1..20"),
        "{}",
        view.stdout
    );
    assert!(!view.stdout.contains("highest"), "{}", view.stdout);
    let json = dir.taktsim(&["sweep", "line.yaml", "--vary", vary, "--format", "json"]);
    assert!(json.stderr.contains("sweep.not_judged"), "{}", json.stderr);
}

/// A run that is cut short ends the command with 3, as `run` ends.
#[test]
fn a_setting_cut_short_exits_3() {
    let dir = dir();
    let vary = "components.pallets.count=5,6";
    let view = dir.taktsim(&["sweep", "line.yaml", "--vary", vary, "--max-events", "1000"]);
    assert_eq!(view.code, 3);
    assert!(view.stdout.contains("(cut short)"), "{}", view.stdout);
}
