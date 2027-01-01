//! `taktsim explain` through the real binary (ADR-0071): the view a person reads, the
//! document, and how it ends.

mod support;

use support::pages::read;
use support::{Dir, repo};

/// The folder with the line of two presses and one fitter, and the id of its run with
/// `seeds`.
fn dir(seeds: &str) -> (Dir, String) {
    let dir = Dir::new();
    let line = read(&repo(&["benchmarks", "try-it", "people", "line.yaml"]));
    dir.write("line.yaml", &line);
    let ran = dir.taktsim(&["run", "line.yaml", "--seed", seeds, "--format", "json"]);
    let document = ran.json();
    let id = document["experiment_id"]
        .as_str()
        .or_else(|| document["runs"][0]["run_id"].as_str());
    let id = id.unwrap_or_default().to_owned();
    (dir, id)
}

/// The view: the changes with what each gains, the answer, what the run shows of the first,
/// and what may be concluded. `--details` adds to it, and changes no byte of the JSON.
#[test]
fn the_view_says_what_to_change_first_and_why() {
    let (dir, id) = dir("1..10");
    let asked = ["explain", &id];
    let view = dir.taktsim(&asked);
    assert_eq!(view.code, 0, "{}", view.stderr);
    insta::assert_snapshot!("explain_presses", view.stdout);
    assert!(
        view.stderr.starts_with("progress[explain.change]: "),
        "{}",
        view.stderr
    );

    let details = dir.taktsim(&[&asked[..], &["--details"]].concat());
    assert!(details.stdout.starts_with(&view.stdout));
    insta::assert_snapshot!(
        "explain_presses_details",
        details.stdout[view.stdout.len()..].to_owned()
    );

    let json = dir.taktsim(&[&asked[..], &["--format", "json"]].concat());
    let short = dir.taktsim(&[&asked[..], &["--format", "json-summary"]].concat());
    assert_eq!(json.json()["format"], "taktsim-explain/1");
    assert_eq!(json.stdout, short.stdout);
    // Nobody waits for the summary: no line on how far it is.
    assert_eq!(short.stderr, "");
}

/// One run says nothing for sure, and the view says how to ask better.
#[test]
fn one_run_says_how_to_judge() {
    let (dir, id) = dir("1");
    let view = dir.taktsim(&["explain", &id, "--max-changes", "2"]);
    assert_eq!(view.code, 0, "{}", view.stderr);
    insta::assert_snapshot!("explain_one_run", view.stdout);
    let json = dir.taktsim(&["explain", &id, "--max-changes", "2", "--format", "json"]);
    assert!(
        json.stderr.contains("explain.not_judged"),
        "{}",
        json.stderr
    );
}

/// `--set` takes each value as the document writes it, and `run` finds that run.
#[test]
fn a_change_can_be_run_again() {
    let (dir, id) = dir("1..3");
    let json = dir.taktsim(&["explain", &id, "--format", "json"]);
    let document = json.json();
    for change in document["changes"].as_array().unwrap_or_default() {
        let mut args = vec!["run".to_owned(), "line.yaml".to_owned()];
        for value in change["values"].as_array().unwrap_or_default() {
            args.push("--set".to_owned());
            args.push(format!(
                "{}={}",
                value["path"].as_str().unwrap_or_default(),
                value["to"].as_str().unwrap_or_default()
            ));
        }
        args.extend(["--seed", "1..3", "--format", "json"].map(str::to_owned));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let again = dir.taktsim(&args);
        assert_eq!(again.json()["experiment_id"], change["id"], "{args:?}");
        assert!(again.stderr.contains("\"reused\":true"), "{}", again.stderr);
    }
}

/// A budget that ends it exits with 3, as `run` ends, and names what was not tried.
#[test]
fn a_spent_budget_exits_3() {
    let (dir, id) = dir("1..400");
    let view = dir.taktsim(&["explain", &id, "--max-seconds", "1"]);
    assert_eq!(view.code, 3, "{}", view.stderr);
    assert!(
        view.stdout.contains("since it ended early"),
        "{}",
        view.stdout
    );
}

/// Every change is run, so what `run` says of the model and of a seed or a flag that changes
/// nothing, `explain` says too: `describe` lists those warnings with its own.
#[test]
fn what_the_model_warns_of_is_said_and_described() {
    let dir = Dir::new();
    dir.write(
        "calendar.yaml",
        "format: \"1.0\"\nmodel: {name: calendar, seed: 7}\n\
         experiment: {type: terminating, horizon: 8h, start: \"2027-01-04T06:00:00+01:00\"}\n\
         components:\n\
         - {id: early, type: ShiftCalendar, \
         pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}\n\
         - {id: source, type: Source}\n\
         - {id: cut, type: Machine, cycle_time: 60s}\n\
         - {id: sink, type: Sink}\n\
         flow: [[source, cut, sink]]\n",
    );
    let ran = dir.taktsim(&["run", "calendar.yaml", "--format", "json"]);
    let id = ran.json()["runs"][0]["run_id"].as_str().unwrap().to_owned();
    let explain = ["explain", &id, "--max-seconds", "60", "--format", "json"];
    let said = dir.taktsim(&explain).stderr;
    let described = dir.taktsim(&["describe", "explain", "--format", "json"]);
    for warning in [
        "model.unused_calendar",
        "run.seed_unused",
        "run.flag_unused",
    ] {
        let quoted = format!("\"{warning}\"");
        assert!(said.contains(&quoted), "{warning}: {said}");
        assert!(described.stdout.contains(&quoted), "{warning}");
    }
    for warning in ["model.stop_at_start", "model.source_without_orders"] {
        assert!(described.stdout.contains(warning), "{warning}");
    }
}
