//! What `validate`, `run` and the `store` commands say about a model that may not mean
//! what it says and about what the store holds (issue #181, findings 22 and 26 to 32), as
//! JSON and as text.

mod support;

use support::{Dir, Outcome};
use taktsim_model::Json;

const LINE: &str = "format: \"1.0\"\nmodel: {name: line}\n\
    experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00+01:00\"}\n\
    components:\n\
    - {id: source, type: Source, interarrival: {dist: exponential, mean: 5min}}\n\
    - {id: cut, type: Machine, cycle_time: 1min}\n\
    - {id: sink, type: Sink}\n";
const CALENDAR: &str = "- {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}\n";
const FLOW: &str = "flow: [[source, cut, sink]]\n";

fn dir() -> Dir {
    let dir = Dir::new();
    dir.write("line.yaml", &format!("{LINE}{FLOW}"));
    dir.write("hours.yaml", &format!("{LINE}{CALENDAR}{FLOW}"));
    dir
}

/// The command with `--format json`, which must exit with `code`.
fn json(dir: &Dir, args: &[&str], code: i32) -> Outcome {
    let args = [args, &["--format", "json"]].concat();
    let outcome = dir.taktsim(&args);
    assert_eq!(outcome.code, code, "{args:?}: {}", outcome.stderr);
    outcome
}

/// The line of type `name` on stderr, if there is one.
fn said(outcome: &Outcome, name: &str) -> Option<Json> {
    outcome.lines().into_iter().find(|l| l["type"] == name)
}

/// A forgotten `shifts` entry: `validate` and `run` warn, in the document and on stderr as
/// the format asks, and both still succeed.
#[test]
fn an_unused_calendar_is_a_warning_and_no_error() {
    let dir = dir();
    let name = "model.unused_calendar";
    let valid = json(&dir, &["validate", "hours.yaml"], 0);
    assert_eq!(valid.json()["valid"], Json::from(true));
    assert_eq!(valid.json()["warnings"][0]["type"], name);
    assert_eq!(said(&valid, name).unwrap()["path"], "components[3]");
    let short = dir.taktsim(&["validate", "hours.yaml", "--format", "json-summary"]);
    assert_eq!((short.code, short.stderr.as_str()), (0, ""));
    assert_eq!(short.stdout, valid.stdout);
    let text = dir.taktsim(&["validate", "hours.yaml"]);
    assert!(text.stdout.starts_with("valid"), "{}", text.stdout);
    assert!(
        text.stderr
            .starts_with(&format!("warning[{name}] components[3]: ")),
        "{}",
        text.stderr
    );
    let run = json(&dir, &["run", "hours.yaml", "--seed", "1"], 0);
    assert!(said(&run, name).is_some(), "{}", run.stderr);
    let quiet = json(&dir, &["validate", "line.yaml"], 0);
    assert_eq!(quiet.json()["warnings"], Json::Array(Vec::new()));
    assert_eq!(quiet.stderr, "");
}

/// In a model of several files, the warning points into the calendar's own.
#[test]
fn an_unused_calendar_of_an_included_file_is_found_there() {
    let dir = dir();
    dir.write("part.yaml", &format!("components:\n{CALENDAR}"));
    let model = format!("{LINE}{FLOW}include: [part.yaml]\n");
    dir.write("whole.yaml", &model);
    let valid = json(&dir, &["validate", "whole.yaml"], 0);
    let warning = said(&valid, "model.unused_calendar").unwrap();
    assert_eq!(warning["path"], "components[0]");
    assert!(warning["file"].as_str().unwrap().ends_with("part.yaml"));
    assert_eq!(warning["line"], Json::from(2));
}

/// A planned stop due just as the run starts, which the run leaves out (ADR-0041 §3):
/// `validate` and `run` name it and say what to write, and what they say to write works.
#[test]
fn a_stop_at_the_start_is_a_warning_and_no_error() {
    let dir = dir();
    let name = "model.stop_at_start";
    let model = |horizon: &str, start: &str, after: &str| {
        format!(
            "format: \"1.0\"\nmodel: {{name: line}}\n\
             experiment: {{type: terminating, horizon: {horizon}, start: \"2026-03-02T{start}+01:00\"}}\n\
             components:\n\
             - {{id: source, type: Source, interarrival: 5min}}\n\
             - {{id: cut, type: Machine, cycle_time: 1min}}\n\
             - {{id: sink, type: Sink}}\n\
             - id: day\n  type: ShiftCalendar\n  pattern:\n\
             \x20 - shift: late\n    days: [mon, tue]\n    from: \"14:00\"\n    to: \"22:00\"\n\
             \x20 - shift: early\n    days: [mon, tue]\n    from: \"06:00\"\n    to: \"14:00\"\n\
             \x20   planned_stops:\n\
             \x20   - {{stop: clean, window: {{from: \"06:00\", to: \"13:00\"}}, duration: 5min}}\n\
             \x20   - {{stop: handover, window: {{from: \"06:00\", to: \"06:10\"}}{after}, duration: 5min}}\n\
             {FLOW}shifts: [{{calendar: day, applies_to: [cut], work: pause}}]\n"
        )
    };
    let warning = |text: &str| {
        dir.write("stop.yaml", text);
        said(&json(&dir, &["validate", "stop.yaml"], 0), name)
    };

    let first = warning(&model("8h", "06:00:00", ", after: 0s")).unwrap();
    assert_eq!(
        first["path"],
        "components[3].pattern[1].planned_stops[1].after"
    );
    assert_eq!(first["found"], "0s");
    assert_eq!(first["example"], "after: 1s");
    let message = first["message"].as_str().unwrap();
    assert!(
        message.contains("`handover` of the shift `early` in the calendar `day`"),
        "{message}"
    );
    assert!(
        message.contains("the one at the start is left out"),
        "{message}"
    );
    let run = json(&dir, &["run", "stop.yaml", "--seed", "1"], 0);
    assert_eq!(said(&run, name).as_ref(), Some(&first));

    // Over two days only the first is left out, and the warning is the same.
    let two_days = warning(&model("2d", "06:00:00", ", after: 0s"));
    assert_eq!(two_days.as_ref(), Some(&first));

    // The run has the stop only as the warning says to write it: it begins and ends once.
    for (after, edges) in [(", after: 0s", 0), (", after: 1s", 2)] {
        dir.write("stop.yaml", &model("10min", "06:00:00", after));
        let run = json(&dir, &["run", "stop.yaml", "--seed", "1"], 0).json();
        let id = run["runs"][0]["run_id"].as_str().unwrap();
        let filter = "message == 'planned_stop_edge' and time < 9min";
        let args = ["trace", "query", id, "--filter", filter];
        let page = json(&dir, &args, 0).json();
        assert_eq!(page["records"].as_array().unwrap().len(), edges, "{page}");
    }

    // At the end of its window there is no room for a later start.
    let last = warning(&model("8h", "06:10:00", ", after: 10min")).unwrap();
    assert_eq!(last["example"], Json::Null);

    // Nothing is said where the run has the stop, where it is over, and where its start
    // is drawn.
    for (start, after) in [
        ("06:00:00", ", after: 1s"),
        ("05:59:00", ", after: 0s"),
        ("07:00:00", ", after: 0s"),
        ("06:00:00", ""),
    ] {
        let said = warning(&model("8h", start, after));
        assert_eq!(said, None, "{start}{after}");
    }
}

/// A Source with `releases: orders` that releases none (issue #292): `validate` and `run`
/// name it, in the file it is in, and both still succeed.
#[test]
fn a_source_without_orders_is_a_warning_and_no_error() {
    let dir = dir();
    let name = "model.source_without_orders";
    let parts = "components:\n\
        - {id: bottles, type: Source, material: bottle, releases: orders}\n\
        - id: lids\n  type: Source\n  material: lid\n  releases: orders\n";
    dir.write("parts.yaml", parts);
    let model = "format: \"1.0\"\nmodel: {name: cartons}\n\
        experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00+01:00\"}\n\
        materials: [{id: bottle, unit: parts}, {id: lid, unit: parts}]\n\
        products:\n\
        - {id: carton, bom: [{material: bottle, qty: 4 parts}, {material: lid, qty: 1 parts}]}\n\
        orders:\n\
        - {id: a, product: carton, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02\"}\n\
        components:\n\
        - {id: pack, type: Assembly, produces: carton, cycle_time: 1min}\n\
        - {id: sink, type: Sink}\n\
        flow: [[bottles, pack, sink], [lids, pack]]\n\
        include: [parts.yaml]\n";
    dir.write("cartons.yaml", model);
    let valid = json(&dir, &["validate", "cartons.yaml"], 0);
    assert_eq!(valid.json()["valid"], Json::from(true));
    let warning = said(&valid, name).unwrap();
    assert_eq!(warning["path"], "components[1].releases");
    assert!(warning["file"].as_str().unwrap().ends_with("parts.yaml"));
    assert_eq!(warning["line"], Json::from(6));
    let run = json(&dir, &["run", "cartons.yaml", "--seed", "1"], 0);
    assert_eq!(said(&run, name), Some(warning));
}

/// `run.store` counts the runs reused and kept, and says that nothing is kept of a run a
/// limit cut short.
#[test]
fn a_run_says_how_much_it_reused_and_kept() {
    let dir = dir();
    let cases: [(&[&str], i32, [u32; 2], &str); 6] = [
        (&["--seed", "1"], 0, [0, 1], "ran in the store "),
        (
            &["--seed", "1..4"],
            0,
            [1, 4],
            "reused 1 of 4 runs and ran 3 in the store ",
        ),
        (&["--seed", "1..4"], 0, [4, 4], "reused in the store "),
        (
            &["--seed", "9", "--max-events", "2"],
            3,
            [0, 0],
            "ran, and nothing is kept in the store ",
        ),
        (
            &["--seed", "7..9", "--max-events", "2"],
            3,
            [0, 0],
            "ran, and nothing is kept in the store ",
        ),
        // The first four are there, the others are cut short.
        (
            &["--seed", "4..6", "--max-events", "2"],
            3,
            [1, 1],
            "reused 1 of the runs in the store ",
        ),
    ];
    for (flags, code, [reused, kept], message) in cases {
        let run = json(&dir, &[&["run", "line.yaml"], flags].concat(), code);
        let line = said(&run, "run.store").unwrap();
        assert_eq!(line["runs_reused"], Json::from(reused), "{flags:?}");
        assert_eq!(line["runs_kept"], Json::from(kept), "{flags:?}");
        assert_eq!(
            line["reused"],
            Json::from(code == 0 && reused == kept),
            "{flags:?}"
        );
        let said = line["message"].as_str().unwrap();
        assert!(said.starts_with(message), "{flags:?}: {said}");
    }
}

/// A result names trace files; without them, `run` and `store show` say so on stderr and
/// the document stays the stored one.
#[test]
fn a_result_without_its_traces_says_so() {
    let dir = dir();
    let run = json(
        &dir,
        &["run", "line.yaml", "--seed", "1..2", "--no-traces"],
        0,
    );
    assert!(said(&run, "run.traces_missing").is_some(), "{}", run.stderr);
    let id = run.json()["experiment_id"].as_str().unwrap().to_owned();
    let shown = json(&dir, &["store", "show", &id], 0);
    assert_eq!(shown.stdout, run.stdout);
    let warning = said(&shown, "store.traces_missing").unwrap();
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains("2 of the 2 runs"),
        "{warning}"
    );
    json(
        &dir,
        &["run", "line.yaml", "--seed", "1..2", "--no-reuse"],
        0,
    );
    let whole = json(&dir, &["store", "show", &id], 0);
    assert_eq!((whole.stdout, whole.stderr.as_str()), (run.stdout, ""));
}

/// A directory without a run store is none, also if it is there: the one that holds the
/// store, one with other files, an empty one, and what a first write cut short left.
#[test]
fn a_directory_is_not_a_store() {
    let dir = dir();
    json(&dir, &["run", "line.yaml", "--seed", "1"], 0);
    std::fs::create_dir_all(dir.path().join("other/runs")).unwrap();
    dir.write("other/runs/notes.txt", "x");
    dir.write("other/plan.txt", "x");
    std::fs::create_dir_all(dir.path().join("empty")).unwrap();
    std::fs::create_dir_all(dir.path().join("begun/runs")).unwrap();
    for (place, removes) in [(".", 7), ("other", 7), ("empty", 0), ("begun", 0)] {
        let list = json(&dir, &["store", "list", "--store", place], 0);
        assert_eq!(list.json()["exists"], Json::from(false), "{place}");
        assert!(said(&list, "store.none_here").is_some(), "{place}");
        for part in ["experiments", "runs", "unreadable"] {
            assert_eq!(list.json()[part], Json::Array(Vec::new()), "{place}");
        }
        let remove = ["store", "remove", "--loose", "--store", place];
        let remove = json(&dir, &remove, removes);
        let name = if removes == 0 {
            "store.none_here"
        } else {
            "store.not_a_store"
        };
        assert!(said(&remove, name).is_some(), "{place}: {}", remove.stderr);
    }
}

/// Every output of `store` names the store, and a place without one is said to have none:
/// in the listing, for an unknown id and for a selection.
#[test]
fn a_wrong_store_is_named() {
    let dir = dir();
    json(&dir, &["run", "line.yaml", "--seed", "1"], 0);
    let here = json(&dir, &["store", "list"], 0);
    assert_eq!(here.stderr, "");
    assert_eq!(here.json()["exists"], Json::from(true));
    assert!(here.json()["store"].as_str().unwrap().ends_with(".taktsim"));
    let wrong = ["--store", "elsewhere"];
    let nowhere = json(&dir, &[&["store", "list"], &wrong[..]].concat(), 0);
    let place = nowhere.json()["store"].as_str().unwrap().to_owned();
    assert!(std::path::Path::new(&place).is_absolute(), "{place}");
    assert!(place.ends_with("elsewhere"), "{place}");
    assert_eq!(nowhere.json()["exists"], Json::from(false));
    let warning = said(&nowhere, "store.none_here").unwrap();
    assert_eq!(warning["store"], place.as_str());
    let text = dir.taktsim(&[&["store", "list"], &wrong[..]].concat());
    assert_eq!(text.stdout, format!("no run store at {place}\n"));
    assert_eq!(text.stderr, "");
    let selected = json(
        &dir,
        &[&["store", "remove", "--loose"], &wrong[..]].concat(),
        0,
    );
    assert!(said(&selected, "store.none_here").is_some());
    let id = here.json()["runs"][0]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let unknown = [&["store", "show", &id], &wrong[..]].concat();
    let line = said(&json(&dir, &unknown, 1), "store.unknown_id").unwrap();
    assert_eq!(line["store"], place.as_str());
    let text = dir.taktsim(&unknown);
    assert!(
        text.stderr.contains(&format!("store: {place}")),
        "{}",
        text.stderr
    );
    assert!(!dir.path().join("elsewhere").exists());
}

/// `store remove` needs an id or a selection, and takes the hash the listing prints.
#[test]
fn a_removal_takes_ids_or_a_selection() {
    let dir = dir();
    json(&dir, &["run", "line.yaml", "--seed", "1..2"], 0);
    json(&dir, &["run", "line.yaml", "--seed", "5"], 0);
    let none = said(
        &json(&dir, &["store", "remove"], 1),
        "args.missing_argument",
    )
    .unwrap();
    assert_eq!(none["path"], "<id>");
    let bad = json(&dir, &["store", "remove", "--model-hash", "12ab"], 1);
    assert_eq!(
        said(&bad, "args.invalid_value").unwrap()["path"],
        "--model-hash"
    );
    let listed = json(&dir, &["store", "list"], 0);
    let hash = listed.json()["experiments"][0]["model_hash"]
        .as_str()
        .unwrap()
        .to_owned();
    let dry = json(
        &dir,
        &["store", "remove", "--model-hash", &hash, "--dry-run"],
        0,
    );
    assert_eq!(dry.json()["dry_run"], Json::from(true));
    assert_eq!(json(&dir, &["store", "list"], 0).stdout, listed.stdout);
    let done = json(&dir, &["store", "remove", "--model-hash", &hash], 0);
    assert_eq!(done.json()["removed"], dry.json()["removed"]);
    assert_eq!(done.json()["removed"]["runs"].as_array().unwrap().len(), 3);
    let after = json(&dir, &["store", "list"], 0).json();
    assert_eq!(after["experiments"], Json::Array(Vec::new()));
    assert_eq!(after["runs"], Json::Array(Vec::new()));
}
