//! What an error offers works where it points (ADR-0052 §3): its `example`, written at
//! its path, or its `fix`, done in order, removes the error and refuses nothing new
//! beside it, breaks no name used elsewhere, and loses nothing the modeller wrote that no
//! `remove` step names. Checked over a model of every component type with each of its values
//! broken in several ways, and over pairs of such changes. The test does the steps on
//! its own JSON tree, not with the loader's code.

mod support;

use proptest::prelude::*;
use support::registry;
use taktsim_model::{
    FixAction, Format, Json, LoadError, LoadErrorKind, LoadErrors, Loader, Segment, parse,
};

/// The component types of a line of one kind of part, and most optional parts.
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

/// Materials: parts joined, cut and sent to a bench beside the line.
const MATERIALS: &str = r#"
format: "1.0"
model: {name: panels, seed: 7}
experiment: {type: terminating, horizon: 8h}
materials:
  - {id: panel, unit: parts}
  - {id: board, unit: parts}
  - {id: strip, unit: parts}
  - {id: bolt, unit: parts}
products:
  - {id: shelf, bom: [{material: board, qty: 1 parts}, {material: bolt, qty: 4 parts}]}
components:
  - {id: panels, type: Source, material: panel, interarrival: 10min}
  - {id: saw, type: Split, takes: panel, gives: [{material: board, qty_mix: [{qty: 8 parts, share: 95%}, {qty: 7 parts, share: 5%}]}, {material: strip, qty: 2 parts}], cycle_time: 2min}
  - {id: bolts, type: Source, material: bolt}
  - {id: asm, type: Assembly, produces: shelf, cycle_time: 1min}
  - {id: look, type: Inspection, inspection_time: 10s, rework_rate: 5%, rework_to: bench}
  - {id: bench, type: Machine, cycle_time: 5min}
  - {id: done, type: Sink}
  - {id: strips, type: Sink}
flow:
  - [panels, saw]
  - {from: saw, to: asm, when: "material == 'board'"}
  - {from: saw, to: strips}
  - [bolts, asm, look, done]
  - [bench, look]
"#;

/// A paced line, with an Assembly in it.
const LINE: &str = r#"
format: "1.0"
model: {name: cars, seed: 7}
experiment: {type: terminating, horizon: 8h}
materials:
  - {id: body, unit: parts}
  - {id: engine, unit: parts}
products:
  - {id: car, bom: [{material: body, qty: 1 parts}, {material: engine, qty: 1 parts}]}
components:
  - {id: bodies, type: Source, material: body}
  - {id: engines, type: Source, material: engine}
  - {id: trim, type: Machine, cycle_time: 50s}
  - {id: marriage, type: Assembly, produces: car, cycle_time: 55s}
  - {id: final, type: Machine, cycle_time: 45s}
  - {id: line, type: Line, stations: [trim, marriage, final], takt: 60s}
  - {id: done, type: Sink}
flow:
  - [bodies, trim, marriage, final, done]
  - [engines, marriage]
"#;

/// A line that changes over as one, with a belt and a test in it.
const JOINT: &str = r#"
format: "1.0"
model: {name: boards, seed: 7}
experiment: {type: terminating, horizon: 8h, precision: {"setup_share(smt)": 5%}}
observe: ["setups(smt)"]
components:
  - {id: boards, type: Source, variants: {small: 70%, large: 30%}}
  - {id: printer, type: Machine, cycle_time: 20s, capacity: 2 parts}
  - {id: belt, type: Buffer, capacity: 5 parts}
  - {id: test, type: Inspection, inspection_time: 10s, scrap_rate: 1%}
  - {id: smt, type: Line, stations: [printer, belt, test], setup: {per_variant: 40min, matrix: [{from: large, to: small, time: 30min}]}}
  - {id: done, type: Sink}
flow:
  - [boards, printer, belt, test, done]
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

#[allow(clippy::unwrap_used)] // Test helper: the model is above.
fn materials() -> Json {
    parse(MATERIALS, Format::Yaml).unwrap().to_json()
}

#[allow(clippy::unwrap_used)] // Test helper: the model is above.
fn line() -> Json {
    parse(LINE, Format::Yaml).unwrap().to_json()
}

#[allow(clippy::unwrap_used)] // Test helper: the model is above.
fn joint() -> Json {
    parse(JOINT, Format::Yaml).unwrap().to_json()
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

/// The keys and single values of a document, each with its path and as text, sorted.
/// Shares count by their names alone: they are changed together.
fn leaves(document: &Json) -> Vec<(String, Vec<Segment>)> {
    let mut paths = Vec::new();
    places(document, &[], &mut paths);
    let mut out = Vec::new();
    let mut copy = document.clone();
    for path in paths {
        if let Some(Segment::Key(key)) = path.last() {
            out.push((format!("{key}:"), path.clone()));
        }
        match get_mut(&mut copy, &path) {
            None | Some(Json::Null | Json::Object(_) | Json::Array(_)) => {}
            Some(Json::String(text)) if text.ends_with('%') => {}
            Some(value) => out.push((value.to_string(), path)),
        }
    }
    out.sort();
    out
}

/// The ids of the components.
fn declared(document: &Json) -> Vec<String> {
    let mut document = document.clone();
    let Some(Json::Array(components)) =
        get_mut(&mut document, &[Segment::Key("components".to_owned())])
    else {
        return Vec::new();
    };
    components
        .iter_mut()
        .filter_map(|c| {
            get_mut(c, &[Segment::Key("id".to_owned())])?
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

/// Whether the value at `path`, a key's, held only single values in a list or a mapping,
/// and is of another shape now.
fn reshaped(document: &Json, repaired: &Json, path: &[Segment]) -> bool {
    let single = |v: &Json| {
        !matches!(v, Json::Object(o) if !o.is_empty())
            && !matches!(v, Json::Array(a) if !a.is_empty())
    };
    if path.len() < 2 || !matches!(path.last(), Some(Segment::Key(_))) {
        return false;
    }
    let (mut old, mut new) = (document.clone(), repaired.clone());
    match (get_mut(&mut old, path), get_mut(&mut new, path)) {
        (Some(Json::Object(old)), Some(new)) => {
            old.iter().all(|(_, v)| single(v)) && !matches!(new, Json::Object(_))
        }
        (Some(Json::Array(old)), Some(new)) => {
            old.iter().all(single) && !matches!(new, Json::Array(_))
        }
        _ => false,
    }
}

/// What the repair lost of `document`: at most one value may give way to another, and
/// what is below a path that a step removes.
fn lost(
    document: &Json,
    repaired: &Json,
    error: &LoadError,
    removed: &[Vec<Segment>],
) -> Option<String> {
    let after: Vec<String> = leaves(repaired).into_iter().map(|(text, _)| text).collect();
    // A list of one thing twice becomes that thing.
    let refused = error.path().segments();
    let list = matches!(error.kind(), LoadErrorKind::WrongType { .. });
    // A parameter in the wrong shape may be another value, if it keeps the names it gives.
    let reshaped = reshaped(document, repaired, refused);
    let names = [
        declared(document),
        vec!["red".to_owned(), "blue".to_owned()],
    ]
    .concat();
    let is_name = |text: &str| names.iter().any(|n| text.trim_matches(['"', ':']) == n);
    let mut left = after.clone();
    let mut gone = Vec::new();
    let mut before = leaves(document);
    before.sort_by_key(|(_, path)| path.starts_with(refused));
    let kept_apart = |text: &String, path: &[Segment]| {
        path.starts_with(refused) && (list && after.contains(text) || reshaped && !is_name(text))
    };
    for (text, path) in before {
        if removed.iter().any(|r| path.starts_with(r)) {
            continue;
        }
        if let Some(there) = left.iter().position(|a| *a == text) {
            left.swap_remove(there);
        } else if !kept_apart(&text, &path) {
            gone.push((text, path));
        }
    }
    // The one value lost must have another in its place, not a shorter list.
    let replaced = |path: &[Segment]| {
        let (mut old, mut new) = (document.clone(), repaired.clone());
        let (_, list) = path.split_last()?;
        match (get_mut(&mut old, list)?, get_mut(&mut new, list)?) {
            (Json::Array(old), Json::Array(new)) => Some(new.len() >= old.len()),
            _ => Some(true),
        }
    };
    if let [(text, path)] = gone.as_slice()
        && matches!(replaced(path), Some(false))
    {
        return Some(format!("takes {text} out of its list"));
    }
    (gone.len() > 1).then(|| format!("loses {gone:?}"))
}

/// What is wrong with what `error`, one of `before`, offers for `document`, which has
/// one mistake `only` or more.
fn wrong(document: &Json, before: &LoadErrors, error: &LoadError, only: bool) -> Option<String> {
    // Few enough steps to read.
    if error.fix().is_some_and(|steps| steps.len() > 8) {
        return Some("a fix of more than 8 steps".to_owned());
    }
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
    if let Some(lost) = lost(document, &repaired, error, &removed) {
        return Some(format!(
            "example {:?}, fix {:?}: {lost}",
            error.example(),
            error.fix()
        ));
    }
    let after = load(&repaired).err()?;
    let path = error.path().segments();
    // A misspelt key's content is checked only once it has its right name.
    let renamed: Vec<&[Segment]> = match error.fix() {
        Some([set, remove])
            if set.action() == FixAction::Set
                && remove.action() == FixAction::Remove
                && get_mut(&mut document.clone(), remove.path().segments()).as_deref()
                    == set.value() =>
        {
            vec![set.path().segments()]
        }
        _ => Vec::new(),
    };
    let ids = declared(document);
    let is_parameter = |path: &[Segment]| {
        matches!(path, [Segment::Key(section), Segment::Index(_), Segment::Key(key), ..]
            if section == "components" && key != "id" && key != "type")
    };
    let parameter = match error.fix() {
        Some(steps) => steps.iter().all(|s| is_parameter(s.path().segments())),
        None => is_parameter(path),
    };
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
        if renamed.iter().any(|to| at.starts_with(to)) {
            return false;
        }
        // A name the repair took away.
        if let LoadErrorKind::UnknownComponent { id, .. } = found.kind()
            && ids.contains(id)
        {
            return true;
        }
        // With one mistake in the model, any other error is the change's.
        if only && !known {
            return true;
        }
        // Of another component, when only a parameter of this one changed: a second mistake
        // that could not be checked before.
        if parameter && at.first() == path.first() && at.get(1) != path.get(1) {
            return false;
        }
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
fn check(document: &Json, name: &str, only: bool, failures: &mut Vec<String>) -> (usize, usize) {
    let Err(errors) = load(document) else {
        return (0, 0);
    };
    let mut offered = 0;
    for error in errors.iter() {
        offered += usize::from(error.example().is_some() || error.fix().is_some());
        if let Some(why) = wrong(document, &errors, error, only) {
            failures.push(format!("{name}: {error}\n  {why}"));
        }
    }
    (errors.len(), offered)
}

#[test]
fn the_model_itself_loads() {
    load(&model()).unwrap();
    load(&materials()).unwrap();
    load(&line()).unwrap();
    load(&joint()).unwrap();
}

/// Each value of the model, broken in each way.
#[test]
fn what_an_error_offers_works_for_every_value_broken() {
    every_value_broken(&model(), 85);
}

/// The same with materials, an Assembly, a Split and a repair bench. Fewer have an
/// offer: which way brings a material is the modeller's.
#[test]
fn what_an_error_offers_works_with_materials() {
    every_value_broken(&materials(), 60);
}

/// The same with a paced line, and one that changes over as one.
#[test]
fn what_an_error_offers_works_with_a_line() {
    every_value_broken(&line(), 60);
    every_value_broken(&joint(), 60);
}

/// Checks each offer for each value of `document` broken in each way, and that at least
/// `percent` of the errors have one.
fn every_value_broken(document: &Json, percent: usize) {
    let mut paths = Vec::new();
    places(document, &[], &mut paths);
    let (mut failures, mut errors, mut offered) = (Vec::new(), 0, 0);
    for path in &paths {
        for way in 0..WAYS {
            let Some(broken) = broken(document, path, way) else {
                continue;
            };
            let (n, with) = check(&broken, &format!("{path:?} way {way}"), true, &mut failures);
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
        offered * 100 >= errors * percent,
        "{offered} of {errors} errors have an example or a fix"
    );
}

#[allow(clippy::unwrap_used)] // Test helper: the edits are the tests' own.
/// The model with `edits`, each a value of its YAML in place of another.
fn edited(edits: &[(&str, &str)]) -> Json {
    let mut yaml = MODEL.to_owned();
    for (old, new) in edits {
        assert_eq!(yaml.matches(old).count(), 1, "{old}");
        yaml = yaml.replace(old, new);
    }
    parse(&yaml, Format::Yaml).unwrap().to_json()
}

#[allow(clippy::unwrap_used)] // Test helper: `document` is refused.
/// What the error at `path` offers, as text: its example, or the steps of its fix.
fn offer(document: &Json, path: &str) -> Option<String> {
    let errors = load(document).unwrap_err();
    let error = errors
        .iter()
        .find(|e| e.path().to_string() == path)
        .unwrap();
    assert_eq!(wrong(document, &errors, error, true), None);
    error.example().or_else(|| {
        let steps = error.fix()?.iter().map(|step| match step.value() {
            Some(value) => format!("set {} {value}", step.path()),
            None => format!("remove {}", step.path()),
        });
        Some(steps.collect::<Vec<_>>().join("; "))
    })
}

/// What the modeller wrote stays: no component takes another name or loses its
/// parameters, no variant becomes another, and an edge keeps its condition.
#[test]
fn an_offer_keeps_what_is_not_refused() {
    let rates = edited(&[("scrap_rate: 2%", "scrap_rate: 60%, rework_rate: 50%")]);
    let errors = load(&rates).unwrap_err();
    for error in errors.iter() {
        assert_eq!(wrong(&rates, &errors, error, true), None);
        let example = error.example().unwrap_or_default();
        assert!(!example.contains("qc-2"), "{example}");
    }

    let no_repair = edited(&[(", mttr: 10min", "")]);
    let told = offer(&no_repair, "components[3]").unwrap();
    assert!(
        told.contains("mttr") && !told.contains("weld-1-2"),
        "{told}"
    );

    let shares = edited(&[("blue: 40%", "blue: 30%")]);
    let told = offer(&shares, "components[0].variants").unwrap();
    assert!(told.contains("red") && told.contains("blue"), "{told}");
    assert!(!told.contains("basic"), "{told}");

    // One variant left, which must be every part; never the variants of a rule's sample.
    let one = r#"{"format": "1.0", "model": {"name": "m"},
        "experiment": {"type": "terminating", "horizon": "1h"},
        "components": [{"id": "source", "type": "Source", "variants": {"oak": "60%"}},
            {"id": "cut", "type": "Machine", "cycle_time": "42s", "mtbf": {"dist": "exponential", "mean": "6h"}, "mttrs": "25min"},
            {"id": "sink", "type": "Sink"}],
        "flow": [["source", "cut", "sink"]]}"#;
    let one = parse(one, Format::Json).unwrap().to_json();
    let told = offer(&one, "components[0].variants").unwrap();
    assert_eq!(told, "{oak: 100%}");
    // Beside a rule's sample but for a misspelt key, whose content is not the sample's.
    let errors = load(&one).unwrap_err();
    for error in errors.iter() {
        let fix = error.fix().unwrap_or_default();
        assert!(fix.iter().all(|step| {
            step.path().to_string() != "components[1].mttr"
                || step
                    .value()
                    .is_some_and(|v| v.to_string().contains("25min"))
        }));
    }

    // A second edge that takes every part: the one with a condition stays as it is.
    let twice = edited(&[(
        "{from: qc, split: {sink: 50%, other: 50%}}",
        "[qc, sink]\n  - [qc, other]",
    )]);
    let errors = load(&twice).unwrap_err();
    for error in errors.iter() {
        assert_eq!(wrong(&twice, &errors, error, true), None);
    }
}

/// The name that fits is offered, not the first that only gets the load further.
#[test]
fn an_offer_causes_no_error_elsewhere() {
    let cases = [
        // The id the flow uses and no component has.
        ("{id: source, ", "{", "components[0].id", Some("source")),
        ("to: qc}", "to: packing}", "flow[2].to", Some("qc")),
        // One too many: the closest id is there already, and no other can stand there.
        (
            "to: [weld-1, weld-2]",
            "to: [weld-1, weld-2, weld-9]",
            "flow[1].to[2]",
            Some("remove flow[1].to[2]"),
        ),
        // Without `blue`, times and a condition would name no variant.
        (
            "blue: 40%",
            "blue: 0%",
            "components[0].variants.blue",
            Some("40%"),
        ),
        // `cut` would lose its only edge.
        (
            "[source, cut, store]",
            "[cut, source, store]",
            "flow[0][1]",
            None,
        ),
    ];
    for (old, new, path, wanted) in cases {
        let told = offer(&edited(&[(old, new)]), path);
        assert_eq!(told.as_deref(), wanted, "{new}");
    }
}

/// A misspelt key keeps what is under it, whatever else is wrong there.
#[test]
fn a_misspelt_key_is_renamed_and_never_removed() {
    let cases = [
        ("\ncomponents:", "\ncomponent:", "component", "components"),
        ("\nflow:", "\nflows:", "flows", "flow"),
        (
            "cycle_time: 40s",
            "cycletime: 40",
            "components[1].cycletime",
            "components[1].cycle_time",
        ),
    ];
    for (old, new, wrong_key, key) in cases {
        for more in [None, Some(("capacity: 20 parts", "capacity: many"))] {
            let edits: Vec<_> = [(old, new)].into_iter().chain(more).collect();
            let document = edited(&edits);
            let told = offer(&document, wrong_key).unwrap();
            assert!(told.starts_with(&format!("set {key} ")), "{told}");
            assert!(told.ends_with(&format!("; remove {wrong_key}")), "{told}");
        }
    }
    // The key that is missing because of it is no reason to make a list up.
    let document = edited(&[("\ncomponents:", "\ncomponent:")]);
    let told = offer(&document, "components").unwrap();
    assert!(told.ends_with("; remove component"), "{told}");
}

/// A misspelt variant keeps its time under the right name: without it the model loads, and
/// the variant silently gets the time of the others. Where the right name is there too, or
/// no declared one is close, what to do is the modeller's, and nothing is offered.
#[test]
fn a_misspelt_variant_keeps_what_it_has() {
    let machine = "cycle_time_by_variant: {blue: 45s}";
    let test = "inspection_time: 20s";
    let time = |name: &str| format!("components[1].cycle_time_by_variant.{name}");
    let cases = [
        (
            machine,
            "cycle_time_by_variant: {bluee: 45s}",
            time("bluee"),
            Some(
                "set components[1].cycle_time_by_variant.blue 45s; remove components[1].cycle_time_by_variant.bluee",
            ),
        ),
        (
            machine,
            "cycle_time_by_variant: {blue: 45s, blu: 50s}",
            time("blu"),
            None,
        ),
        (
            machine,
            "cycle_time_by_variant: {violet: 45s}",
            time("violet"),
            None,
        ),
        (
            test,
            "inspection_time: 20s, inspection_time_by_variant: {redd: 5s, blue: 9s}",
            "components[5].inspection_time_by_variant.redd".to_owned(),
            Some(
                "set components[5].inspection_time_by_variant.red 5s; remove components[5].inspection_time_by_variant.redd",
            ),
        ),
        // The value is refused before the name is looked at: still no removal.
        (
            test,
            "inspection_time: 20s, inspection_time_by_variant: {redd: 5}",
            "components[5].inspection_time_by_variant.redd".to_owned(),
            None,
        ),
        (
            "scrap_rate: 2%",
            "scrap_rate: 2%, scrap_rate_by_variant: {redd: 5}",
            "components[5].scrap_rate_by_variant.redd".to_owned(),
            None,
        ),
        (
            machine,
            "cycle_time_by_variant: {\"blu e\": 45s}",
            "components[1].cycle_time_by_variant[\"blu e\"]".to_owned(),
            None,
        ),
        // As a value: the one meant, not the first there is.
        (
            "{from: blue, to: red, time: 1min}",
            "{from: blue, to: rad, time: 1min}",
            "components[1].setup.matrix[1].to".to_owned(),
            Some("red"),
        ),
    ];
    for (old, new, path, wanted) in cases {
        let document = edited(&[(old, new)]);
        let told = offer(&document, &path).map(|told| told.replace('"', ""));
        assert_eq!(told.as_deref(), wanted, "{new}");
    }

    // With the error inside the entry, the fix may write what is missing there; the name
    // comes to light after it. It takes nothing out.
    for time in ["{}", "{dist: expo}", "{dist: 5}"] {
        let with = format!("inspection_time: 20s, inspection_time_by_variant: {{redd: {time}}}");
        let errors = load(&edited(&[(test, &with)])).unwrap_err();
        let mut steps = errors.iter().filter_map(LoadError::fix).flatten();
        assert!(steps.all(|step| step.value().is_some()), "{errors}");
    }

    // Names that differ by a number or a letter are of different variants, and of two as
    // close as each other neither is the one meant.
    let cases = [
        ("v1: 60%, v2: 40%", "v3", None),
        ("type10: 60%, type20: 40%", "type30", None),
        ("housing10: 60%, cover: 40%", "housng30", None),
        ("panel2: 60%, cover: 40%", "panl2", Some("panel2")),
        ("a: 60%, b: 40%", "c", None),
        ("panel: 60%, pansl: 40%", "pansel", None),
        ("light: 60%, heavy: 40%", "hevy", Some("heavy")),
        ("light: 60%, V2: 40%", "v2", Some("V2")),
    ];
    for (shares, name, meant) in cases {
        let document = format!(
            "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
             components:\n  - {{id: source, type: Source, variants: {{{shares}}}}}\n\
             \x20 - {{id: cut, type: Machine, cycle_time: 40s, cycle_time_by_variant: {{{name}: 50s}}}}\n\
             \x20 - {{id: sink, type: Sink}}\nflow: [[source, cut, sink]]\n"
        );
        let document = parse(&document, Format::Yaml).unwrap().to_json();
        let map = "components[1].cycle_time_by_variant";
        let told = offer(&document, &format!("{map}.{name}")).map(|told| told.replace('"', ""));
        let wanted = meant.map(|meant| format!("set {map}.{meant} 50s; remove {map}.{name}"));
        assert_eq!(told, wanted, "{shares}, {name}");
    }
}

/// The work grows with the size of the model, not with its size times its errors: each
/// offer takes at least one load, and there are few of them here.
#[test]
fn a_large_model_with_many_errors_is_tried_a_few_times() {
    let machines = |prefix: &str, n: usize| -> String {
        let machine = |i| format!("  - {{id: {prefix}{i}, type: Machine, cycle_time: 40s}}\n");
        (0..n).map(machine).collect::<Vec<_>>().concat()
    };
    let head = "format: \"1.0\"\nmodel: {name: big}\nexperiment: {type: terminating, horizon: 1h}\n\
                components:\n  - {id: source, type: Source, interarrival: 1min}\n  - {id: sink, type: Sink}\n";
    let ids = |prefix: &str, n: usize| -> String {
        let ids: Vec<String> = (0..n).map(|i| format!("{prefix}{i}")).collect();
        ids.join(", ")
    };
    // Every id of a chain is unknown; and each of 300 machines leads to each of 300.
    let unknown = format!(
        "{head}{}flow:\n  - [source, {}, sink]\n",
        machines("m", 1_000),
        ids("x", 1_000)
    );
    let crossed = format!(
        "{head}{}{}flow:\n  - {{from: [{}], to: [{}], choose: shortest_queue}}\n  - [sink, a0]\n  - [b0, a0]\n",
        machines("a", 300),
        machines("b", 300),
        ids("a", 300),
        ids("b", 300)
    );
    for yaml in [unknown, crossed] {
        let errors = Loader::new(registry().catalog())
            .load_str(&yaml, Format::Yaml)
            .unwrap_err();
        let with = errors
            .iter()
            .filter(|e| e.example().is_some() || e.fix().is_some())
            .count();
        assert!(with <= 150, "{with} of {}", errors.len());
    }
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

/// An empty `split` beside another mistake is an error like any other: working out the
/// shares it could have crashed (a division by zero, found by the test below).
#[test]
fn an_empty_split_is_refused_without_a_crash() {
    for entry in [
        "{split: {}}",
        "{from: qc, split: {}, to: sink}",
        "{from: qc, split: {}, choose: x}",
    ] {
        let document = edited(&[("{from: qc, split: {sink: 50%, other: 50%}}", entry)]);
        let mut failures = Vec::new();
        let (errors, _) = check(&document, entry, false, &mut failures);
        assert!(errors > 0, "{entry}");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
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
        let failures = both_broken(model(), [(first, ways.0), (second, ways.1)]);
        prop_assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// The same with materials.
    #[test]
    fn what_an_error_offers_works_beside_another_error_with_materials(
        first in any::<prop::sample::Index>(),
        second in any::<prop::sample::Index>(),
        ways in (0..WAYS, 0..WAYS),
    ) {
        let failures = both_broken(materials(), [(first, ways.0), (second, ways.1)]);
        prop_assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

/// What is wrong with the offers for `document` with two of its values broken.
fn both_broken(mut document: Json, changes: [(prop::sample::Index, usize); 2]) -> Vec<String> {
    for (choice, way) in changes {
        let mut paths = Vec::new();
        places(&document, &[], &mut paths);
        if let Some(changed) = broken(&document, choice.get(&paths), way) {
            document = changed;
        }
    }
    let mut failures = Vec::new();
    check(&document, "a pair", false, &mut failures);
    failures
}
