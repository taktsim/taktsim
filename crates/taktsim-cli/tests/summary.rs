//! `--format json-summary` (ADR-0052 §1; C13, C14): a stated part of the full document,
//! whose size does not grow with the seeds, and nothing said twice on stderr.

mod support;

#[path = "../../taktsim-model/tests/support/schema_checker.rs"]
mod schema_checker;

use schema_checker::Checker;
use support::{Dir, EXACT, INSPECTED, Outcome, PRECISE, ROUTED, STEADY, TARGET, repo};
use taktsim_model::Json;

/// Four orders on one machine, over an hour and a half.
const ORDERED: &str = "format: \"1.0\"\nmodel: {name: orders, seed: 1}\n\
    experiment: {type: terminating, start: \"2026-03-02T06:00:00Z\", horizon: 90min}\n\
    orders:\n\
    \x20 - {id: a, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-02T06:15\"}\n\
    \x20 - {id: b, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-02T07:15\"}\n\
    \x20 - {id: c, quantity: 9 parts, release: \"2026-03-02\", due: \"2026-03-02T07:20\"}\n\
    \x20 - {id: d, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-03\"}\n\
    components:\n\
    \x20 - {id: source, type: Source, releases: orders}\n\
    \x20 - {id: weld, type: Machine, cycle_time: 10min}\n\
    \x20 - {id: sink, type: Sink}\n\
    flow: [[source, weld, sink]]\n";

/// What an agent's shell shows of one output.
const CUT: usize = 30_000;

/// The entry of `value` at `key`, to change.
#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn at<'a>(value: &'a mut Json, key: &str) -> &'a mut Json {
    let Json::Object(map) = value else {
        panic!("not an object: {value}");
    };
    map.get_mut(key).unwrap_or_else(|| panic!("no `{key}`"))
}

/// Keeps only `keys` of an object; a key it lacks is no matter.
#[allow(clippy::panic)] // Test helper.
fn keep(value: &mut Json, keys: &[&str]) {
    let Json::Object(map) = value else {
        panic!("not an object: {value}");
    };
    map.retain(|key, _| keys.contains(&key.as_str()));
}

/// Applies `change` to each entry of the list at `key`, if there is one.
fn each(value: &mut Json, key: &str, change: impl Fn(&mut Json)) {
    let Json::Object(map) = value else {
        return;
    };
    if let Some(Json::Array(items)) = map.get_mut(key) {
        items.iter_mut().for_each(change);
    }
}

/// Applies `change` to the entry at `key`, if there is one.
fn within(value: &mut Json, key: &str, change: impl Fn(&mut Json)) {
    let Json::Object(map) = value else {
        return;
    };
    if let Some(inner) = map.get_mut(key) {
        change(inner);
    }
}

/// An accuracy statement without the sentence for a person and the numbers that repeat
/// or explain the interval.
fn short_accuracy(statement: &mut Json) {
    let Json::Object(map) = statement else {
        return;
    };
    map.remove("detail");
    map.remove("method");
    within(statement, "interval", |interval| {
        keep(
            interval,
            &[
                "half_width",
                "level",
                "replications",
                "stopping",
                "lower",
                "upper",
            ],
        );
    });
}

/// The part of a `run` document its summary is, written out from the ADR and not from
/// the code.
#[allow(clippy::unwrap_used)] // Test helper.
fn part_of_a_result(full: &Json) -> Json {
    let mut part = full.clone();
    keep(
        &mut part,
        &[
            "format",
            "complete",
            "stop_reason",
            "experiment_id",
            "provenance",
            "runs",
            "metrics",
            "unreported",
            "warm_up",
        ],
    );
    *at(&mut part, "format") = Json::from("taktsim-result-summary/1");
    if let Json::Object(map) = &mut part {
        let runs = u32::try_from(full["runs"].as_array().unwrap().len()).unwrap();
        map.insert("replications".to_owned(), Json::from(runs));
    }
    keep(at(&mut part, "provenance"), &["model_hash"]);
    if full["runs"].as_array().unwrap().len() == 1 {
        each(&mut part, "runs", |run| keep(run, &["run_id", "seed"]));
    } else if let Json::Object(map) = &mut part {
        map.remove("runs");
    }
    each(&mut part, "metrics", |metric| {
        keep(metric, &["name", "unit", "over", "values"]);
        each(metric, "values", |value| {
            keep(value, &["value", "labels", "accuracy"]);
            each(value, "accuracy", short_accuracy);
        });
    });
    only_the_late_orders(&mut part);
    within(&mut part, "warm_up", |warm_up| {
        within(warm_up, "mser5", |m| keep(m, &["at_search_limit"]));
    });
    part
}

/// Of the rows about one order, keeps those of `order_on_time()` and `order_lateness()` for the 20
/// worst orders not on time in every run, and counts the others (ADR-0056 §5).
#[allow(clippy::unwrap_used)] // Test helper.
fn only_the_late_orders(part: &mut Json) {
    let order = |value: &Json| Some(value["labels"]["order"].as_str()?.to_owned());
    let rows = |name: &str| -> Vec<(String, f64)> {
        let metrics = part["metrics"].as_array().unwrap();
        let of = metrics.iter().filter(|metric| metric["name"] == name);
        of.flat_map(|metric| metric["values"].as_array().unwrap())
            .filter_map(|value| Some((order(value)?, value["value"].as_f64().unwrap())))
            .collect()
    };
    let lateness = rows("order_lateness()");
    let by = |name: &str| lateness.iter().find(|(o, _)| o == name).unwrap().1;
    let mut late = rows("order_on_time()");
    late.retain(|(_, share)| *share < 1.0);
    // Stable, so orders as bad as each other stay in the order of the list.
    late.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .reverse()
            .then(by(&b.0).total_cmp(&by(&a.0)))
    });
    let more = u32::try_from(late.len().saturating_sub(20)).unwrap();
    late.truncate(20);
    let late: Vec<String> = late.into_iter().map(|(name, _)| name).collect();
    if let (Json::Object(map), 1..) = (&mut *part, more) {
        map.insert("more_late_orders".to_owned(), Json::from(more));
    }
    let Json::Array(metrics) = at(part, "metrics") else {
        return;
    };
    for metric in &mut *metrics {
        let told = metric["name"] == "order_on_time()" || metric["name"] == "order_lateness()";
        if let Json::Array(values) = at(metric, "values") {
            values.retain(|value| order(value).is_none_or(|o| told && late.contains(&o)));
        }
    }
    metrics.retain(|metric| !metric["values"].as_array().unwrap().is_empty());
}

/// Of two order lists, keeps the orders that differ, at most 20, says whether the shared
/// ones stand in another sequence, and counts the other differences (ADR-0052 §1).
#[allow(clippy::unwrap_used)] // Test helper.
fn only_the_changed_orders(part: &mut Json) {
    let Some(changes) = part["changes"].as_array() else {
        return;
    };
    let Some(index) = changes.iter().position(|c| c["path"] == "orders") else {
        return;
    };
    let list = |side: &str| changes[index][side].as_array().unwrap_or_default().to_vec();
    let (base, other) = (list("base"), list("other"));
    let mut names: Vec<String> = Vec::new();
    let mut shared: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    for (side, (own, theirs)) in [(&base, &other), (&other, &base)].into_iter().enumerate() {
        for order in own {
            let id = order["id"].as_str().unwrap().to_owned();
            let twin = theirs.iter().find(|o| o["id"] == order["id"]);
            if twin != Some(order) && !names.contains(&id) {
                names.push(id.clone());
            }
            if twin.is_some() {
                shared[side].push(id);
            }
        }
    }
    let more = u32::try_from(names.len().saturating_sub(20)).unwrap();
    names.truncate(20);
    let Json::Array(changes) = at(part, "changes") else {
        return;
    };
    for side in ["base", "other"] {
        within(&mut changes[index], side, |list| {
            let Json::Array(list) = list else { return };
            list.retain(|order| names.iter().any(|name| order["id"] == name.as_str()));
        });
    }
    if let (Json::Object(change), true) = (&mut changes[index], shared[0] != shared[1]) {
        change.insert("what".to_owned(), Json::from("order"));
    }
    if let (Json::Object(map), 1..) = (part, more) {
        map.insert("more_changed_orders".to_owned(), Json::from(more));
    }
}

/// The part of a `what-if` document its summary is.
fn part_of_a_what_if(full: &Json) -> Json {
    let mut part = full.clone();
    keep(
        &mut part,
        &[
            "format",
            "base",
            "other",
            "changes",
            "pairing",
            "values",
            "counts",
            "error_rate",
            "not_compared",
            "targets",
        ],
    );
    *at(&mut part, "format") = Json::from("taktsim-what-if-summary/1");
    only_the_changed_orders(&mut part);
    for side in ["base", "other"] {
        within(&mut part, side, |run| {
            within(run, "provenance", |p| keep(p, &["model_hash"]));
        });
    }
    within(&mut part, "pairing", |pairing| {
        keep(pairing, &["paired", "reason", "window"]);
    });
    within(&mut part, "error_rate", |rate| {
        keep(rate, &["stated", "judged", "covered", "nominal"]);
    });
    each(&mut part, "values", |value| {
        within(value, "base", |side| keep(side, &["value"]));
        within(value, "other", |side| keep(side, &["value"]));
        within(value, "difference", |difference| {
            keep(difference, &["value", "accuracy"]);
            each(difference, "accuracy", short_accuracy);
        });
        within(value, "verdict_interval", |interval| {
            keep(interval, &["lower", "upper", "level"]);
        });
    });
    each(&mut part, "targets", |target| {
        keep(target, &["target", "base", "other"]);
        for side in ["base", "other"] {
            within(target, side, |share| {
                each(share, "accuracy", short_accuracy);
            });
        }
    });
    part
}

/// The command as `json` and as `json-summary`, both with this exit code.
fn both(dir: &Dir, args: &[&str], code: i32) -> (Outcome, Outcome) {
    let full = dir.taktsim(&[args, &["--format", "json"]].concat());
    assert_eq!(full.code, code, "{args:?}: {}", full.stderr);
    let short = dir.taktsim(&[args, &["--format", "json-summary"]].concat());
    assert_eq!(short.code, code, "{args:?}: {}", short.stderr);
    (full, short)
}

#[allow(clippy::unwrap_used)] // Test helper.
fn experiment_id(outcome: &Outcome) -> String {
    outcome.json()["experiment_id"].as_str().unwrap().to_owned()
}

/// A line that gets further behind an order a minute, due in the reverse of the list.
fn many_orders(count: u32) -> String {
    orders_due(count, |i| 15 + count - i)
}

/// As many orders of two parts, the one at `i` due `due(i)` minutes after the start.
fn orders_due(count: u32, due: impl Fn(u32) -> u32) -> String {
    let order = |i: u32| {
        let due = 6 * 60 + due(i);
        let (hour, minute) = (due / 60, due % 60);
        format!(
            "\x20 - {{id: o{i}, quantity: 2 parts, release: \"2026-03-02\", \
             due: \"2026-03-02T{hour:02}:{minute:02}\"}}"
        )
    };
    let orders = (0..count).map(order).collect::<Vec<_>>().join("\n");
    format!(
        "format: \"1.0\"\nmodel: {{name: many-orders, seed: 1}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00Z\", horizon: 3h}}\n\
         orders:\n{orders}\ncomponents:\n\
         \x20 - {{id: source, type: Source, releases: orders}}\n\
         \x20 - {{id: weld, type: Machine, cycle_time: 1min}}\n\
         \x20 - {{id: sink, type: Sink}}\n\
         flow: [[source, weld, sink]]\n"
    )
}

/// A long list of late orders: the summary names the worst and counts the rest, and its
/// size does not follow the list.
#[test]
fn a_summary_names_the_twenty_worst_orders_and_counts_the_others() {
    let summary = |count| {
        let dir = Dir::new();
        dir.write("m.yaml", &many_orders(count));
        both(&dir, &["run", "m.yaml"], 0).1
    };
    let short = summary(60);
    let json = short.json();
    let metrics = json["metrics"].as_array().unwrap();
    let named: Vec<&str> = metrics
        .iter()
        .filter(|metric| metric["name"] == "order_lateness()")
        .flat_map(|metric| metric["values"].as_array().unwrap())
        .filter_map(|value| value["labels"]["order"].as_str())
        .collect();
    // Order i is done after 2 (i + 1) minutes and due after 75 - i: late from o25 on, and
    // the later in the list, the later it is.
    let worst: Vec<String> = (40..60).map(|i| format!("o{i}")).collect();
    assert_eq!(named, worst);
    assert_eq!(json["more_late_orders"].as_f64(), Some(15.0));
    let longer = summary(80).stdout.len();
    assert!(longer < short.stdout.len() + 200, "{longer}");
}

/// The orders `document` has a row of `name` for, with its value, in its order.
#[allow(clippy::unwrap_used)] // Test helper.
fn rows_of_orders(document: &Json, name: &str) -> Vec<(String, f64)> {
    let metrics = document["metrics"].as_array().unwrap();
    let of = metrics.iter().filter(|metric| metric["name"] == name);
    of.flat_map(|metric| metric["values"].as_array().unwrap())
        .filter_map(|value| {
            let order = value["labels"]["order"].as_str()?;
            Some((order.to_owned(), value["value"].as_f64().unwrap()))
        })
        .collect()
}

/// The share on time ranks before the lateness: here the 20 latest on average are not
/// the 20 late in the most runs, and the summary names the second.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_summary_ranks_orders_by_the_runs_they_are_late_in() {
    let dir = Dir::new();
    // Order i is done after 2 (i + 1) minutes on average, and less surely the later it is.
    let model = orders_due(60, |i| 2 * (i + 1) + (i * 7) % 13).replace(
        "cycle_time: 1min",
        "cycle_time: {dist: exponential, mean: 1min}",
    );
    dir.write("m.yaml", &model);
    let (full, short) = both(&dir, &["run", "m.yaml", "--seed", "1..20"], 0);
    let full = full.json();
    let summary = short.json();
    assert_eq!(summary, part_of_a_result(&full));

    let late: Vec<String> = rows_of_orders(&full, "order_on_time()")
        .into_iter()
        .filter(|(_, share)| *share < 1.0)
        .map(|(order, _)| order)
        .collect();
    let mut latest = rows_of_orders(&full, "order_lateness()");
    latest.retain(|(order, _)| late.contains(order));
    latest.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut latest: Vec<String> = latest.into_iter().take(20).map(|(o, _)| o).collect();
    let mut named: Vec<String> = rows_of_orders(&summary, "order_on_time()")
        .into_iter()
        .map(|(order, _)| order)
        .collect();
    assert_eq!(named.len(), 20);
    latest.sort();
    named.sort();
    assert_ne!(
        named, latest,
        "the case no longer tells the two rankings apart"
    );
}

/// Orders as late as each other are named in the order of the list, and 20 late orders
/// are all named, 21 not.
#[test]
fn a_summary_names_equal_orders_in_the_order_of_the_list() {
    for (count, more) in [(20, None), (21, Some(1.0))] {
        let dir = Dir::new();
        // Order i is done after 2 (i + 1) minutes, one minute late.
        dir.write("m.yaml", &orders_due(count, |i| 2 * i + 1));
        let summary = both(&dir, &["run", "m.yaml"], 0).1.json();
        let named: Vec<String> = rows_of_orders(&summary, "order_lateness()")
            .into_iter()
            .map(|(order, _)| order)
            .collect();
        let first: Vec<String> = (0..20).map(|i| format!("o{i}")).collect();
        assert_eq!(named, first, "{count}");
        assert_eq!(summary["more_late_orders"].as_f64(), more, "{count}");
    }
}

/// C13 for `run`, over the kinds of result: a list, one run, nothing drawn, a budget
/// spent, a target reached, a run cut short, a detected warm-up, shifts and rework.
#[test]
fn a_runs_summary_is_the_stated_part_of_its_document() {
    let schema = Dir::new().taktsim(&["schema", "result-summary"]).json();
    let checker = Checker { root: &schema };
    let fitted = tutorial_model();
    // Some orders late, some not, one open and one not due.
    let ordered = ORDERED.replace(
        "cycle_time: 10min",
        "cycle_time: {dist: exponential, mean: 10min}",
    );
    let long = many_orders(60);
    let long_drawn = long.replace(
        "cycle_time: 1min",
        "cycle_time: {dist: exponential, mean: 1min}",
    );
    let cases: [(&str, &[&str], i32); 14] = [
        (&long, &[], 0),
        (&long_drawn, &["--seed", "1..6"], 0),
        (ORDERED, &[], 0),
        (&ordered, &["--seed", "1..6"], 0),
        (support::LINE, &["--seed", "1..4"], 0),
        (support::LINE, &["--seed", "7"], 0),
        (support::LINE, &["--max-events", "5"], 3),
        (EXACT, &[], 0),
        (PRECISE, &["--max-runs", "12", "--max-seconds", "600"], 3),
        (TARGET, &["--max-runs", "60", "--max-seconds", "600"], 0),
        (STEADY, &["--seed", "1..3"], 0),
        (ROUTED, &["--seed", "1..3"], 0),
        (INSPECTED, &["--seed", "1..3"], 0),
        (&fitted, &["--seed", "1..2"], 0),
    ];
    for (model, extra, code) in cases {
        let dir = Dir::new();
        dir.write("m.yaml", model);
        let (full, short) = both(&dir, &[&["run", "m.yaml"], extra].concat(), code);
        let summary = short.json();
        assert_eq!(summary, part_of_a_result(&full.json()), "{model} {extra:?}");
        assert!(checker.valid(&schema, &summary), "{model} {extra:?}");
    }
}

/// C13: the size is the same for any number of seeds, but for the digits and for what an
/// accuracy statement says: ten seeds may all give a value that sixty tell apart.
#[test]
fn a_summarys_size_does_not_grow_with_the_seeds() {
    let dir = Dir::new().with_line();
    let mut shapes = Vec::new();
    for seeds in ["1..10", "1..60"] {
        let (full, short) = both(&dir, &["run", "line.yaml", "--seed", seeds], 0);
        let changed = dir.taktsim(&[
            "run",
            "line.yaml",
            "--seed",
            seeds,
            "--set",
            "components.buf1.capacity=9 parts",
            "--format",
            "json-summary",
        ]);
        let asked = [
            "what-if",
            &experiment_id(&full),
            &experiment_id(&changed),
            "--target",
            "delivered(sink) >= 600 parts",
        ];
        let (_, compared) = both(&dir, &asked, 0);
        shapes.push([short, compared].map(|summary| {
            let mut keys = keys_of(&summary.json());
            keys.retain(|path| !path.contains(".accuracy."));
            (keys, summary.stdout.len())
        }));
    }
    for (few, many) in shapes[0].iter().zip(&shapes[1]) {
        assert_eq!(few.0, many.0);
        assert!(few.1.abs_diff(many.1) < few.1 / 25, "{} {}", few.1, many.1);
    }
}

/// Every key path of a document, a list's entries by their place.
fn keys_of(value: &Json) -> Vec<String> {
    match value {
        Json::Object(map) => map
            .iter()
            .flat_map(|(key, inner)| {
                let below = keys_of(inner);
                std::iter::once(key.clone())
                    .chain(below.into_iter().map(move |path| format!("{key}.{path}")))
            })
            .collect(),
        Json::Array(items) => items
            .iter()
            .enumerate()
            .flat_map(|(i, item)| {
                keys_of(item)
                    .into_iter()
                    .map(move |path| format!("{i}.{path}"))
                    .chain(std::iter::once(i.to_string()))
            })
            .collect(),
        Json::Null | Json::Bool(_) | Json::Integer(_) | Json::Float(_) | Json::String(_) => {
            Vec::new()
        }
    }
}

/// C13 for `what-if`: paired, not paired, one run each, one side alone, exact, a
/// steady state, and targets.
#[test]
fn a_what_ifs_summary_is_the_stated_part_of_its_document() {
    let schema = Dir::new().taktsim(&["schema", "what-if-summary"]).json();
    let checker = Checker { root: &schema };
    let target = ["--target", "delivered(sink) >= 500 parts"];
    let bigger = "components.buf1.capacity=9 parts";
    let cases: [(&str, &str, &str, &str, bool); 6] = [
        (support::LINE, "1..4", "1..4", bigger, true),
        (support::LINE, "1..4", "11..14", bigger, true),
        (support::LINE, "1", "1", bigger, true),
        (support::LINE, "1..4", "1..4", bigger, false),
        (EXACT, "", "", "components.cut.cycle_time=2min", true),
        (
            STEADY,
            "1..3",
            "1..3",
            "components.queue.capacity=9 parts",
            true,
        ),
    ];
    for (model, base, other, set, with_other) in cases {
        let dir = Dir::new();
        dir.write("m.yaml", model);
        let run = |seeds: &str, extra: &[&str]| {
            let mut args = vec!["run", "m.yaml", "--format", "json"];
            if !seeds.is_empty() {
                args.extend(["--seed", seeds]);
            }
            args.extend(extra);
            let outcome = dir.taktsim(&args);
            assert_eq!(outcome.code, 0, "{}", outcome.stderr);
            experiment_id(&outcome)
        };
        let base_id = run(base, &[]);
        let other_id = run(other, &["--set", set]);
        let mut args = vec!["what-if", base_id.as_str()];
        if with_other {
            args.push(&other_id);
        }
        args.extend(target);
        let (full, short) = both(&dir, &args, 0);
        let summary = short.json();
        assert_eq!(summary, part_of_a_what_if(&full.json()), "{model} {base}");
        assert!(checker.valid(&schema, &summary), "{model} {base}");
        // What the document says is not said again on stderr (findings 33 and 34).
        assert_eq!(short.stderr, "", "{model} {base}");
    }
}

/// Two order lists that differ: the summary has the orders that do, not both lists, and
/// its size does not follow their length (issue #228).
#[test]
fn a_what_ifs_summary_holds_only_the_orders_that_differ() {
    let schema = Dir::new().taktsim(&["schema", "what-if-summary"]).json();
    let checker = Checker { root: &schema };
    let ids = |list: &Json| -> Vec<String> {
        let list = list.as_array().unwrap_or_default().iter();
        list.map(|order| order["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let named =
        |range: std::ops::Range<u32>| -> Vec<String> { range.map(|i| format!("o{i}")).collect() };
    let list = |count: u32| orders_due(count, |_| 170);
    // The lines of the orders are the only ones with a quantity.
    let edited = |count: u32, edit: &dyn Fn(&mut Vec<String>)| {
        let model = list(count);
        let (mut orders, rest): (Vec<String>, Vec<String>) = model
            .lines()
            .map(str::to_owned)
            .partition(|line| line.contains("quantity"));
        edit(&mut orders);
        let at = rest.iter().position(|line| line == "orders:").unwrap() + 1;
        [&rest[..at], &orders, &rest[at..]].concat().join("\n") + "\n"
    };
    let later = |line: &mut String| *line = line.replace("T08:50", "T08:55");
    let compare = |base: &str, other: &str| {
        let dir = Dir::new();
        let run = |name: &str, model: &str| {
            dir.write(name, model);
            experiment_id(&dir.taktsim(&["run", name, "--format", "json"]))
        };
        let (base, other) = (run("a.yaml", base), run("b.yaml", other));
        let (full, short) = both(&dir, &["what-if", &base, &other], 0);
        let summary = short.json();
        assert_eq!(summary, part_of_a_what_if(&full.json()));
        assert!(checker.valid(&schema, &summary));
        let change = summary["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|change| change["path"] == "orders")
            .unwrap()
            .clone();
        (change, summary, short.stdout.len())
    };

    // One due date: that order on both sides, however long the list.
    let one = |count| {
        let other = edited(count, &|orders| later(&mut orders[5]));
        compare(&list(count), &other)
    };
    let (change, summary, short) = one(10);
    assert_eq!(ids(&change["base"]), ["o5"]);
    assert_eq!(ids(&change["other"]), ["o5"]);
    assert_ne!(change["base"], change["other"]);
    assert_eq!(change["what"], Json::Null);
    assert_eq!(summary["more_changed_orders"], Json::Null);
    let long = one(80).2;
    assert!(long < short + 200, "{long} {short}");

    // 20 changed orders are all named, of 21 one is counted.
    for (changed, more) in [(20, None), (21, Some(1.0))] {
        let other = edited(30, &|orders| {
            orders.iter_mut().take(changed).for_each(later);
        });
        let (change, summary, _) = compare(&list(30), &other);
        assert_eq!(ids(&change["base"]), named(0..20), "{changed}");
        assert_eq!(ids(&change["other"]), named(0..20), "{changed}");
        assert_eq!(summary["more_changed_orders"].as_f64(), more, "{changed}");
    }

    // One order gone and 25 more: the base's come first.
    let other = edited(35, &|orders| drop(orders.remove(3)));
    let (change, summary, _) = compare(&list(10), &other);
    assert_eq!(ids(&change["base"]), ["o3"]);
    assert_eq!(ids(&change["other"]), named(10..29));
    assert_eq!(summary["more_changed_orders"].as_f64(), Some(6.0));

    // The same orders in another sequence: no order differs, and it is said.
    let other = edited(10, &|orders| orders.swap(2, 7));
    let (change, summary, _) = compare(&list(10), &other);
    assert_eq!(ids(&change["base"]), [""; 0]);
    assert_eq!(ids(&change["other"]), [""; 0]);
    assert_eq!(change["what"], "order");
    assert_eq!(summary["more_changed_orders"], Json::Null);

    // Another sequence and a changed order: both are said.
    let other = edited(10, &|orders| {
        orders.swap(2, 7);
        later(&mut orders[4]);
    });
    let (change, _, _) = compare(&list(10), &other);
    assert_eq!(ids(&change["base"]), ["o4"]);
    assert_eq!(ids(&change["other"]), ["o4"]);
    assert_eq!(change["what"], "order");

    // A list in one model only is shortened too.
    let without = support::LINE;
    let (change, summary, _) = compare(without, &list(30));
    assert_eq!(change["only_in"], "other");
    assert_eq!(change["base"], Json::Null);
    assert_eq!(ids(&change["other"]), named(0..20));
    assert_eq!(summary["more_changed_orders"].as_f64(), Some(10.0));
}

/// The tutorial's fitted model, from its page.
#[allow(clippy::unwrap_used)] // Test helper.
fn tutorial_model() -> String {
    let page = std::fs::read_to_string(repo(&["docs", "tutorial.md"]))
        .unwrap()
        .replace("\r\n", "\n");
    let from = page.find("# fitted.yaml\n").unwrap();
    let to = page[from..].find("```").unwrap() + from;
    page[from..to].to_owned()
}

/// C14: the summaries of the tutorial's results fit what an agent's shell shows, with
/// every value and without `--metric`; and so does a merged stdout and stderr parse.
#[test]
fn the_tutorials_summaries_are_short() {
    let dir = Dir::new();
    dir.write("fitted.yaml", &tutorial_model());
    let run = |extra: &[&str]| {
        let args = ["run", "fitted.yaml", "--seed", "1..10"];
        let args = [&args[..], extra, &["--format", "json-summary"]].concat();
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        assert_eq!(outcome.stderr, "");
        assert!(outcome.stdout.len() < CUT / 2, "{}", outcome.stdout.len());
        experiment_id(&outcome)
    };
    let base = run(&[]);
    let other = run(&["--set", "components.buffer.capacity=16 parts"]);
    let compared = dir.taktsim(&["what-if", &base, &other, "--format", "json-summary"]);
    assert_eq!(compared.code, 0, "{}", compared.stderr);
    assert!(compared.stdout.len() < CUT, "{}", compared.stdout.len());
    // A line per value: a reader that cuts long lines sees each.
    let longest = compared.stdout.lines().map(str::len).max().unwrap();
    assert!(longest < 2_000, "{longest}");
}

/// One run of an experiment is found by its seed, without running it again: the summary
/// of the experiment lists no run (issue #181, finding 5).
#[test]
fn one_seed_gives_the_id_of_a_stored_run() {
    let dir = Dir::new().with_line();
    let (full, short) = both(&dir, &["run", "line.yaml", "--seed", "1..3"], 0);
    assert_eq!(short.json()["runs"], Json::Null);
    let one = dir.taktsim(&["run", "line.yaml", "--seed", "2", "--format", "json"]);
    assert_eq!(one.lines()[0]["reused"], true);
    let one = dir.taktsim(&[
        "run",
        "line.yaml",
        "--seed",
        "2",
        "--format",
        "json-summary",
    ]);
    let id = &one.json()["runs"][0]["run_id"];
    assert_eq!(id, &full.json()["runs"][1]["run_id"]);
    let page = dir.taktsim(&[
        "trace",
        "query",
        id.as_str().unwrap(),
        "--limit",
        "1",
        "--format",
        "json-summary",
    ]);
    assert_eq!(page.code, 0, "{}", page.stderr);
}

/// Stderr holds what the full document does not say: a warning of `run`, and an error
/// with nothing on stdout; not the progress, nor the errors `validate` reports.
#[test]
fn stderr_holds_only_what_the_document_does_not_say() {
    let dir = Dir::new().with_line();
    dir.write("exact.yaml", EXACT);
    let unused = dir.taktsim(&[
        "run",
        "exact.yaml",
        "--seed",
        "1",
        "--format",
        "json-summary",
    ]);
    assert_eq!(unused.code, 0, "{}", unused.stderr);
    let types: Vec<Json> = unused.lines().iter().map(|l| l["type"].clone()).collect();
    assert_eq!(types, [Json::from("run.seed_unused")]);

    let refused = dir.taktsim(&["run", "none.yaml", "--format", "json-summary"]);
    assert_eq!((refused.code, refused.stdout.as_str()), (7, ""));
    assert_eq!(refused.lines()[0]["type"], "model.io");

    dir.write("bad.yaml", "format: \"1.0\"\n");
    let (full, short) = both(&dir, &["validate", "bad.yaml"], 1);
    assert_eq!(full.stdout, short.stdout);
    assert_ne!(full.stderr, "");
    assert_eq!(short.stderr, "");
}

/// A command without a summary prints its `json` document.
#[test]
fn the_other_commands_print_their_document() {
    let dir = Dir::new().with_line();
    let ran = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    let id = experiment_id(&ran);
    for args in [
        &["validate", "line.yaml"][..],
        &["render", "line.yaml"],
        &["store", "list"],
        &["store", "show", &id],
    ] {
        let (full, short) = both(&dir, args, 0);
        assert_eq!(full.stdout, short.stdout, "{args:?}");
    }
}

/// With `experiment.precision` one seed starts another experiment, so the summary of
/// several runs leads to no run id: `--format json` does, as the help says.
#[test]
fn a_precision_models_run_ids_are_in_the_full_document() {
    let dir = Dir::new();
    dir.write("target.yaml", TARGET);
    let budget = ["--max-runs", "50", "--max-seconds", "600"];
    let run = [&["run", "target.yaml"][..], &budget].concat();
    let (full, short) = both(&dir, &run, 0);
    assert_eq!(short.json()["runs"], Json::Null);
    let (other, _) = both(&dir, &[&run[..], &["--seed", "2"]].concat(), 0);
    assert_ne!(experiment_id(&other), experiment_id(&full));
    let help = dir.taktsim(&["describe", "trace", "query"]).json();
    let help = help["commands"][0]["arguments"][0]["help"]
        .as_str()
        .unwrap();
    assert!(help.contains("`experiment.precision`"), "{help}");
    let id = full.json()["runs"][1]["run_id"].clone();
    let page = dir.taktsim(&["trace", "query", id.as_str().unwrap(), "--limit", "1"]);
    assert_eq!(page.code, 0, "{}", page.stderr);
}

/// How to give two steady-state runs one window is in no document, so its warning stays.
#[test]
fn a_what_ifs_window_that_could_not_be_applied_is_still_said() {
    let dir = Dir::new();
    dir.write("steady.yaml", STEADY);
    let experiment = |warm_up: &str| {
        let set = format!("experiment.warm_up={warm_up}");
        let args = ["run", "steady.yaml", "--seed", "1..3", "--no-traces"];
        let run = dir.taktsim(&[&args[..], &["--set", &set, "--format", "json"]].concat());
        assert_eq!(run.code, 0, "{}", run.stderr);
        experiment_id(&run)
    };
    let asked = |a: &str, b: &str| {
        let (full, short) = both(&dir, &["what-if", a, b], 0);
        assert_eq!(short.stderr, full.stderr);
        assert_eq!(short.lines().len(), 1, "{}", short.stderr);
        short.lines()[0]["type"].clone()
    };
    let (short, longer) = (experiment("1h"), experiment("5h"));
    assert_eq!(asked(&short, &longer), "what_if.windows_differ");
    assert_eq!(asked(&short, &short), "what_if.floor_not_applied");
}
