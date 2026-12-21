//! What an error offers works where it points (ADR-0052 §3): its `example`, written at
//! its path, or its `fix`, done in order, removes the error and refuses nothing new
//! beside it. Checked over a model of every component type with each of its values
//! broken in several ways, and over pairs of such changes. The test does the steps on
//! its own JSON tree, not with the loader's code.

mod support;

use proptest::prelude::*;
use support::registry;
use taktsim_model::{FixAction, Format, Json, LoadError, LoadErrors, Loader, Segment, parse};

/// Every component type, and most optional parts.
const MODEL: &str = r#"
format: "1.0"
model: {name: line, seed: 7}
experiment: {type: steady_state, horizon: 14d, warm_up: 7d, start: "2026-03-02T06:00:00+01:00", offset_changes: ["2026-03-29T03:00:00+02:00"], precision: {throughput(sink): 5%}}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 60s}, variants: {red: 60%, blue: 40%}}
  - {id: cut, type: Machine, cycle_time: 40s, cycle_time_by_variant: {blue: 45s}, setup: {matrix: [{from: red, to: blue, time: 2min}, {from: blue, to: red, time: 1min}]}}
  - {id: store, type: Buffer, capacity: 20 parts, discipline: fifo}
  - {id: weld-1, type: Machine, cycle_time: {dist: uniform, min: 60s, max: 90s}, mtbf: {dist: exponential, mean: 4h}, mttr: 10min}
  - {id: weld-2, type: Machine, cycle_time: {dist: lognormal, mean: 80s, sigma: 0.1}}
  - {id: qc, type: Inspection, inspection_time: 20s, scrap_rate: 2%}
  - {id: sink, type: Sink}
  - {id: other, type: Sink}
  - {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon, tue], from: "06:00", to: "14:00", breaks: [{from: "09:00", to: "09:15"}]}], holidays: ["2026-03-03"]}
flow:
  - [source, cut, store]
  - {from: store, to: [weld-1, weld-2], choose: shortest_queue}
  - {from: [weld-1, weld-2], to: qc}
  - {from: qc, to: other, when: "variant == 'blue'"}
  - {from: qc, split: {sink: 50%, other: 50%}}
observe: [throughput(sink), lead_time(sink)]
control: {dispatch: {weld-1: fifo}}
shifts:
  - {calendar: day, applies_to: [cut, weld-1], work: pause, repairs: pause, failures: pause}
"#;

fn load(document: &Json) -> Result<(), LoadErrors> {
    Loader::new(registry().catalog())
        .load_str(&document.to_string(), Format::Json)
        .map(|_| ())
}

#[allow(clippy::unwrap_used)] // Test helper: the model is above.
fn model() -> Json {
    parse(MODEL, Format::Yaml).unwrap().to_json()
}

/// The path of every value below the document.
fn places(value: &Json, at: &[Segment], out: &mut Vec<Vec<Segment>>) {
    let below: Vec<(Segment, &Json)> = match value {
        Json::Object(map) => map
            .iter()
            .map(|(k, v)| (Segment::Key(k.clone()), v))
            .collect(),
        Json::Array(list) => list
            .iter()
            .enumerate()
            .map(|(i, v)| (Segment::Index(i), v))
            .collect(),
        Json::Null | Json::Bool(_) | Json::Integer(_) | Json::Float(_) | Json::String(_) => {
            Vec::new()
        }
    };
    for (segment, value) in below {
        let path = [at, &[segment]].concat();
        out.push(path.clone());
        places(value, &path, out);
    }
}

fn get_mut<'a>(value: &'a mut Json, path: &[Segment]) -> Option<&'a mut Json> {
    path.iter()
        .try_fold(value, |value, segment| match (segment, value) {
            (Segment::Key(key), Json::Object(map)) => map.get_mut(key),
            (Segment::Index(index), Json::Array(list)) => list.get_mut(*index),
            _ => None,
        })
}

/// Writes `new` at `path`, or takes what is there out; `false` if there is no place.
fn change(document: &mut Json, path: &[Segment], new: Option<Json>) -> bool {
    let Some((last, parents)) = path.split_last() else {
        return false;
    };
    match (last, get_mut(document, parents), new) {
        (Segment::Key(key), Some(Json::Object(map)), Some(new)) => {
            map.insert(key.clone(), new);
            true
        }
        (Segment::Key(key), Some(Json::Object(map)), None) => map.remove(key).is_some(),
        (Segment::Index(index), Some(Json::Array(items)), Some(new)) if *index < items.len() => {
            items[*index] = new;
            true
        }
        (Segment::Index(index), Some(Json::Array(items)), Some(new)) if *index == items.len() => {
            items.push(new);
            true
        }
        (Segment::Index(index), Some(Json::Array(items)), None) if *index < items.len() => {
            items.remove(*index);
            true
        }
        _ => false,
    }
}

/// The ways a value is broken.
const WAYS: usize = 12;

/// `document` with the value at `path` broken the `way`th way, where that applies.
fn broken(document: &Json, path: &[Segment], way: usize) -> Option<Json> {
    let mut out = document.clone();
    let old = get_mut(&mut out, path)?.clone();
    let text = |t: &str| Some(Json::from(t));
    let new = match way {
        0 => None,
        1 => text("nobody"),
        2 => text("0s"),
        3 => Some(Json::from(-1)),
        4 => Some(Json::Array(Vec::new())),
        5 => Some(Json::object([])),
        6 => Some(Json::Array(vec![old.clone(), old])),
        7 => text("cut"),
        8 => text("0%"),
        9 => text("two words"),
        // Under a misspelt key, or twice in its list.
        10 => {
            let (Segment::Key(key), parents) = path.split_last()? else {
                return None;
            };
            let mut other = parents.to_vec();
            other.push(Segment::Key(format!("{key}s")));
            change(&mut out, &other, Some(old));
            None
        }
        _ => {
            let (Segment::Index(_), parents) = path.split_last()? else {
                return None;
            };
            let Json::Array(list) = get_mut(&mut out, parents)? else {
                return None;
            };
            list.push(old);
            return Some(out);
        }
    };
    change(&mut out, path, new).then_some(out)
}

/// What is wrong with what `error`, one of `before`, offers for `document`.
fn wrong(document: &Json, before: &LoadErrors, error: &LoadError) -> Option<String> {
    let mut repaired = document.clone();
    let mut removed: Vec<Vec<Segment>> = Vec::new();
    if let Some(example) = error.example() {
        let value = match parse(&example, Format::Yaml) {
            Ok(node) => node.to_json(),
            Err(why) => return Some(format!("the example {example} does not read: {why}")),
        };
        if !change(&mut repaired, error.path().segments(), Some(value)) {
            return Some(format!("no place for the example {example}"));
        }
    } else {
        for step in error.fix()? {
            assert_eq!(step.action() == FixAction::Set, step.value().is_some());
            let path = step.path().segments().to_vec();
            if !change(&mut repaired, &path, step.value().cloned()) {
                return Some(format!("no place for {step:?}"));
            }
            if step.action() == FixAction::Remove {
                removed.push(path);
            }
        }
    }
    let after = load(&repaired).err()?;
    let path = error.path().segments();
    let parent = &path[..path.len() - 1];
    let refused = after.iter().find(|found| {
        // An item taken out moved the later ones up.
        let mut at = found.path().segments().to_vec();
        for gone in removed.iter().rev() {
            if let Some((Segment::Index(index), list)) = gone.split_last()
                && at.starts_with(list)
                && let Some(Segment::Index(now)) = at.get_mut(list.len())
                && *now >= *index
            {
                *now += 1;
            }
        }
        let known = before.iter().any(|b| {
            b.path().segments() == at.as_slice() && b.kind().name() == found.kind().name()
        });
        let beside = !parent.is_empty() && at.len() > parent.len() && at.starts_with(parent);
        at.starts_with(path) || (beside && !known)
    })?;
    Some(format!(
        "example {:?}, fix {:?}: {refused}",
        error.example(),
        error.fix()
    ))
}

/// The errors of `document` whose example or fix does not work, and how many errors
/// have one.
fn check(document: &Json, name: &str, failures: &mut Vec<String>) -> (usize, usize) {
    let Err(errors) = load(document) else {
        return (0, 0);
    };
    let mut offered = 0;
    for error in errors.iter() {
        offered += usize::from(error.example().is_some() || error.fix().is_some());
        if let Some(why) = wrong(document, &errors, error) {
            failures.push(format!("{name}: {error}\n  {why}"));
        }
    }
    (errors.len(), offered)
}

#[test]
fn the_model_itself_loads() {
    load(&model()).unwrap();
}

/// Each value of the model, broken in each way.
#[test]
fn what_an_error_offers_works_for_every_value_broken() {
    let document = model();
    let mut paths = Vec::new();
    places(&document, &[], &mut paths);
    let (mut failures, mut errors, mut offered) = (Vec::new(), 0, 0);
    for path in &paths {
        for way in 0..WAYS {
            let Some(broken) = broken(&document, path, way) else {
                continue;
            };
            let (n, with) = check(&broken, &format!("{path:?} way {way}"), &mut failures);
            errors += n;
            offered += with;
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {errors}:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
    // A loader that offers nothing would pass the check above.
    assert!(
        offered * 100 >= errors * 85,
        "{offered} of {errors} errors have an example or a fix"
    );
}

/// The work is bounded: of a thousand errors the first have an example, the rest neither.
#[test]
fn only_so_many_errors_of_a_large_model_are_tried() {
    let machines: Vec<String> = (0..1_000)
        .map(|i| format!("  - {{id: m{i}, type: Machine, cycle_time: fast}}\n"))
        .collect();
    let machines = machines.concat();
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: big}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
         components:\n  - {{id: source, type: Source, interarrival: 1min}}\n{machines}  \
         - {{id: sink, type: Sink}}\nflow:\n  - [source, m0, sink]\n"
    );
    let errors = Loader::new(registry().catalog())
        .load_str(&yaml, Format::Yaml)
        .unwrap_err();
    assert_eq!(errors.len(), 1_000);
    let with = errors.iter().filter(|e| e.example().is_some()).count();
    assert!((50..1_000).contains(&with), "{with}");
    assert!(errors.iter().take(with).all(|e| e.example().is_some()));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// Two values broken at once: the errors of one are there while the other is repaired.
    #[test]
    fn what_an_error_offers_works_beside_another_error(
        first in any::<prop::sample::Index>(),
        second in any::<prop::sample::Index>(),
        ways in (0..WAYS, 0..WAYS),
    ) {
        let mut document = model();
        for (choice, way) in [(first, ways.0), (second, ways.1)] {
            let mut paths = Vec::new();
            places(&document, &[], &mut paths);
            if let Some(changed) = broken(&document, choice.get(&paths), way) {
                document = changed;
            }
        }
        let mut failures = Vec::new();
        check(&document, "a pair", &mut failures);
        prop_assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
