//! Every error's example is valid (issue #181, finding 36): spec §5 and ADR-0019
//! item 3 promise "one example of a valid value", so the example, written in the
//! place of what was refused, is accepted by what refused it.
//!
//! The test runs the real binary on inputs that fail: arguments of every command,
//! checks files, observation files, runs, stored runs and experiments, `what-if` and
//! `trace query`. For each error with an example it writes the example where the
//! error points and runs the same command again:
//!
//! - an example that is a command line (`taktsim …`) is run: it must parse (no
//!   `args.*` error) and must not give the error it is the example of; it may fail
//!   otherwise, since its ids and files are examples too;
//! - an example that is flags (`--seed 42`) replaces those flags in the command line;
//! - a value at a flag or an argument (`--horizon`, `<base>`, `--target[0]`) replaces
//!   what was typed there;
//! - a value at a path of a file (`checks[0].data.kind`, `observations[3].unit`)
//!   replaces the value there, or, written `key: value`, sets that key in the
//!   mapping the path is in or above; an unknown key is renamed to the example;
//! - an example for the checks file at a row of the data (`checks[0].ignore_codes:
//!   {"7": unknown}`) adds its entries to the checks file.
//!
//! The error must then be gone, with nothing refused at or below its path, and
//! nothing refused beside it (under the same parent) that the first run did not
//! refuse; an error elsewhere in the file is not counted. Paths are compared without
//! case, so `<OTHER>` (what `what-if` writes) and `<other>` (what `describe` and the
//! argument parser write) are one place.
//!
//! The examples it cannot write in are in [`BY_HAND`], each with the reason and how it
//! was checked instead. The model loader's own errors (`model.*`, `set.*`) are checked
//! the same way over every malformed model of the model and component crates. Theirs may
//! have a `fix` instead: its steps are done in order, and the same must hold. Those with
//! neither are in [`NEITHER`], each with its reason.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use support::{Dir, Outcome, parse, repo};
use taktsim_model::{Decode, Decoder, Format, Json, Node, Schemas, decode_str};
use taktsim_run::{ExperimentId, ResultDocument, RunId, RunIdInputs};

/// An error line as printed, with what the test needs of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Line {
    type_name: String,
    path: String,
    file: Option<String>,
    found: Option<String>,
    example: Option<String>,
    /// The steps of `fix`: the path, and the value to write, or none to remove.
    fix: Vec<(String, Option<String>)>,
    at: Option<(usize, usize)>,
}

/// A step of a fix, as printed.
#[allow(clippy::unwrap_used)] // Test helper.
fn step(step: &Json) -> (String, Option<String>) {
    let path = step["path"].as_str().unwrap().to_owned();
    let action = step["action"].as_str().unwrap();
    assert!(["set", "remove"].contains(&action), "{action}");
    (path, (action == "set").then(|| step["value"].to_string()))
}

/// The error lines of a run.
fn errors(outcome: &Outcome) -> Vec<Line> {
    outcome
        .stderr
        .lines()
        .map(parse)
        .filter(|line| line["kind"] == "error")
        .map(|line| {
            let text = |key: &str| line[key].as_str().map(str::to_owned);
            Line {
                type_name: text("type").unwrap_or_default(),
                path: text("path").unwrap_or_default(),
                file: text("file"),
                found: text("found"),
                example: text("example"),
                fix: line["fix"]
                    .as_array()
                    .map_or_else(Vec::new, |steps| steps.iter().map(step).collect()),
                at: match (&line["line"], &line["column"]) {
                    (Json::Integer(l), Json::Integer(c)) => {
                        usize::try_from(*l).ok().zip(usize::try_from(*c).ok())
                    }
                    _ => None,
                },
            }
        })
        .collect()
}

/// Any YAML or JSON value, as read.
struct Raw(Json);

impl Decode for Raw {
    const EXPECTED: &'static str = "anything";
    const EXAMPLE: &'static str = "{}";

    fn decode(node: &Node, _: &mut Decoder) -> Option<Self> {
        Some(Self(node.to_json()))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([])
    }
}

/// `text` as YAML, if it reads.
fn yaml(text: &str) -> Option<Json> {
    decode_str::<Raw>(text, Format::Yaml).ok().map(|raw| raw.0)
}

/// One step of an error's path.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Key(String),
    Index(usize),
}

/// `checks[0].states["2"]` as its steps; `None` for a path that is no place in a
/// document.
fn steps(path: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    let mut rest = path;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("[\"") {
            let end = after.find("\"]")?;
            steps.push(Step::Key(after[..end].to_owned()));
            rest = &after[end + 2..];
        } else if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']')?;
            steps.push(Step::Index(after[..end].parse().ok()?));
            rest = &after[end + 1..];
        } else {
            let rest_of = rest.strip_prefix('.').unwrap_or(rest);
            let end = rest_of.find(['.', '[']).unwrap_or(rest_of.len());
            if end == 0 {
                return None;
            }
            steps.push(Step::Key(rest_of[..end].to_owned()));
            rest = &rest_of[end..];
        }
    }
    Some(steps)
}

/// The value at `steps`, if there is one.
fn get<'a>(value: &'a Json, steps: &[Step]) -> Option<&'a Json> {
    steps
        .iter()
        .try_fold(value, |value, step| match (step, value) {
            (Step::Key(key), Json::Object(map)) => map.get(key),
            (Step::Index(index), Json::Array(list)) => list.get(*index),
            _ => None,
        })
}

/// Writes `new` at `steps`; the mapping or list it goes into must be there.
fn set(value: &mut Json, steps: &[Step], new: Json) -> Result<(), String> {
    let Some((final_step, parents)) = steps.split_last() else {
        *value = new;
        return Ok(());
    };
    let mut parent = value;
    for step in parents {
        parent = match (step, parent) {
            (Step::Key(key), Json::Object(map)) => map.get_mut(key),
            (Step::Index(index), Json::Array(list)) => list.get_mut(*index),
            _ => None,
        }
        .ok_or_else(|| format!("nothing at {step:?} of the path"))?;
    }
    match (final_step, parent) {
        (Step::Key(key), Json::Object(map)) => {
            map.insert(key.clone(), new);
            Ok(())
        }
        (Step::Index(index), Json::Array(list)) if *index < list.len() => {
            list[*index] = new;
            Ok(())
        }
        (Step::Index(index), Json::Array(list)) if *index == list.len() => {
            list.push(new);
            Ok(())
        }
        _ => Err("the path's parent is not a mapping or list".to_owned()),
    }
}

/// `key: value` where an example names the key it sets, as `interval: 15min`.
fn keyed(example: &str) -> Option<(String, Json)> {
    if example.trim_start().starts_with('{') {
        return None;
    }
    match yaml(example)? {
        Json::Object(map) if map.len() == 1 => map.into_iter().next(),
        Json::Null
        | Json::Bool(_)
        | Json::Integer(_)
        | Json::Float(_)
        | Json::String(_)
        | Json::Array(_)
        | Json::Object(_) => None,
    }
}

/// Writes `example` into `document` where `path` points. Returns the path the value
/// went to.
fn write_example(document: &mut Json, path: &[Step], example: &str) -> Result<Vec<Step>, String> {
    if let Some((key, value)) = keyed(example) {
        if path.last() == Some(&Step::Key(key.clone())) {
            set(document, path, value)?;
            return Ok(path.to_vec());
        }
        // The nearest mapping at or above the path's parent that has the key.
        for depth in (0..path.len()).rev() {
            let above = &path[..depth];
            if let Some(Json::Object(map)) = get(document, above)
                && map.contains_key(&key)
            {
                let mut at = above.to_vec();
                at.push(Step::Key(key));
                set(document, &at, value)?;
                return Ok(at);
            }
        }
        // Else in the path's parent, as a key the error found missing.
        let mut at = path[..path.len().saturating_sub(1)].to_vec();
        at.push(Step::Key(key));
        set(document, &at, value)?;
        return Ok(at);
    }
    let value = yaml(example).ok_or("the example is not one YAML value")?;
    set(document, path, value)?;
    Ok(path.to_vec())
}

/// `observations[3].unit` written into a CSV: the cell of that row and column, or
/// the whole row for an example that is one (a header).
fn write_csv(text: &str, path: &str, example: &str) -> Result<String, String> {
    let rest = path.strip_prefix("observations").ok_or("not a row")?;
    let (row, column) = match rest.strip_prefix('[') {
        Some(after) => {
            let end = after.find(']').ok_or("not a row")?;
            let row: usize = after[..end].parse().map_err(|_| "not a row")?;
            (row, after[end + 1..].strip_prefix('.').unwrap_or_default())
        }
        None => (1, ""),
    };
    let mut rows: Vec<String> = text.lines().map(str::to_owned).collect();
    let index = row.checked_sub(1).ok_or("row 0")?;
    if example.contains(',') || column.is_empty() {
        example.clone_into(rows.get_mut(index).ok_or("no such row")?);
    } else {
        let header: Vec<&str> = rows[0].split(',').collect();
        let at = match column.strip_prefix("field ") {
            Some(field) => field.parse::<usize>().map_err(|_| "no field")? - 1,
            None => header
                .iter()
                .position(|c| *c == column)
                .ok_or("no such column")?,
        };
        let line = rows.get_mut(index).ok_or("no such row")?;
        let mut cells: Vec<String> = line.split(',').map(str::to_owned).collect();
        example.clone_into(cells.get_mut(at).ok_or("no such cell")?);
        *line = cells.join(",");
    }
    Ok(rows.join("\n") + "\n")
}

/// The words of a command line, `"…"` kept as one.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            ' ' if !quoted => {
                if any {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(word);
    }
    words
}

/// What the example changes, to run again.
enum Fixed {
    /// A command line of its own.
    Invocation(Vec<String>),
    /// The same command with these arguments.
    Arguments(Vec<String>),
    /// The same command with this file written so.
    File {
        path: std::path::PathBuf,
        text: String,
    },
}

/// The byte offset of `line`:`column` (from 1, the column in characters) in `text`.
fn offset(text: &str, line: usize, column: usize) -> Option<usize> {
    let start: usize = text
        .split_inclusive('\n')
        .take(line.checked_sub(1)?)
        .map(str::len)
        .sum();
    let in_line = text.get(start..)?;
    let skip = in_line
        .char_indices()
        .nth(column.checked_sub(1)?)
        .map_or(in_line.len(), |(at, _)| at);
    Some(start + skip)
}

/// Whether `at` is inside `[…]` or `{…}`: YAML's flow style, where `,` ends a value.
fn in_flow(text: &str, at: usize) -> bool {
    let mut depth = 0_i32;
    let mut quote = None;
    for c in text[..at].chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth -= 1,
            (Some(_) | None, _) => {}
        }
    }
    depth > 0
}

/// The end of the YAML value that starts at `start`.
fn value_end(text: &str, start: usize) -> usize {
    let rest = &text[start..];
    // A tag or an anchor belongs to the value after it.
    if rest.starts_with(['&', '!'])
        && let Some(space) = rest.find(' ')
    {
        return value_end(text, start + space + 1);
    }
    let mut chars = rest.char_indices();
    match chars.next() {
        Some((_, '[' | '{')) => {
            let mut depth = 0_i32;
            let mut quote = None;
            for (at, c) in rest.char_indices() {
                match (quote, c) {
                    (Some(q), c) if c == q => quote = None,
                    (None, '"' | '\'') => quote = Some(c),
                    (None, '[' | '{') => depth += 1,
                    (None, ']' | '}') => {
                        depth -= 1;
                        if depth == 0 {
                            return start + at + 1;
                        }
                    }
                    (Some(_) | None, _) => {}
                }
            }
            text.len()
        }
        Some((_, q @ ('"' | '\''))) => chars
            .find(|(_, c)| *c == q)
            .map_or(text.len(), |(at, _)| start + at + 1),
        _ => {
            let flow = in_flow(text, start);
            let end = rest
                .char_indices()
                .find(|(at, c)| {
                    *c == '\n'
                        || (flow && matches!(c, ',' | ']' | '}'))
                        || (*c == '#' && rest[..*at].ends_with(' '))
                })
                .map_or(rest.len(), |(at, _)| at);
            start + rest[..end].trim_end().len()
        }
    }
}

/// Writes `example` into the model `text` at the error's place: in the place of the
/// value its line and column point at, of the key for an unknown key, or as a new
/// key of the mapping there for a missing one (ADR-0020: a model error points where
/// the value is or would be).
fn write_at(text: &str, line: &Line, example: &str) -> Result<String, String> {
    let path = steps(&line.path).unwrap_or_default();
    let last_key = match path.last() {
        Some(Step::Key(key)) => Some(key.clone()),
        _ => None,
    };
    if line.path == "(document)" {
        return Ok(format!("{example}\n"));
    }
    let (l, c) = line
        .at
        .ok_or("no line and column to write the example at")?;
    let start = offset(text, l, c).ok_or("no such line and column")?;
    let mut out = text.to_owned();
    if line.type_name.ends_with("unknown_field") {
        let end = start + text[start..].find(':').ok_or("no key there")?;
        out.replace_range(start..end, example);
        return Ok(out);
    }
    if line.type_name.ends_with("missing_field") {
        let key = last_key.ok_or("no key to add")?;
        let entry = match keyed(example) {
            Some(_) => example.to_owned(),
            None => format!("{key}: {example}"),
        };
        if text[start..].starts_with('{') {
            let empty = text[start + 1..].trim_start().starts_with('}');
            let sep = if empty { "" } else { ", " };
            out.insert_str(start + 1, &format!("{entry}{sep}"));
        } else {
            let indent = " ".repeat(c - 1);
            let line_start = start + 1 - c;
            out.insert_str(line_start, &format!("{indent}{entry}\n"));
        }
        return Ok(out);
    }
    let value = match (keyed(example), &last_key) {
        (Some((key, _)), Some(last)) if key == *last => example
            .split_once(':')
            .map_or(example, |(_, v)| v.trim())
            .to_owned(),
        _ => example.to_owned(),
    };
    // An expression's error points into it; the example is the whole scalar.
    let start = scalar_start(text, start);
    let end = if text[start..].starts_with(['"', '\'', '{', '[', '&', '!']) {
        value_end(text, start)
    } else {
        key_end(text, start).unwrap_or_else(|| value_end(text, start))
    };
    out.replace_range(start..end, &value);
    Ok(out)
}

/// The start of the plain or quoted scalar that `at` is in: back to its opening quote,
/// or to the `[`, `{`, `,`, `: ` or `- ` before it.
fn scalar_start(text: &str, at: usize) -> usize {
    if text[at..].starts_with(['{', '[', '"', '\'']) {
        return at;
    }
    let before = &text[..at];
    let line_start = before.rfind('\n').map_or(0, |n| n + 1);
    let line = &before[line_start..];
    // Inside quotes when an odd number of them come before on the line.
    for quote in ['"', '\''] {
        if line.matches(quote).count() % 2 == 1 {
            return line_start + line.rfind(quote).unwrap_or(0);
        }
    }
    let cut = [
        line.rfind(['[', '{', ',']),
        line.rfind(": ").map(|n| n + 1),
        line.rfind("- ").map(|n| n + 1),
    ]
    .into_iter()
    .flatten()
    .max()
    .map_or(0, |n| n + 1);
    let skip = line[cut..].len() - line[cut..].trim_start().len();
    line_start + cut + skip
}

/// The end of a plain scalar at `start` that is a key: where its `:` is, before the
/// value would end.
fn key_end(text: &str, start: usize) -> Option<usize> {
    let end = value_end(text, start);
    let colon = text[start..end].find(": ")?;
    Some(start + colon)
}

/// Takes the key or item at `steps` out.
fn remove(value: &mut Json, steps: &[Step]) -> Result<(), String> {
    let (last, parents) = steps.split_last().ok_or("the document itself")?;
    let mut holder = get(value, parents).cloned().ok_or("no such place")?;
    let there = match (last, &mut holder) {
        (Step::Key(key), Json::Object(map)) => map.remove(key).is_some(),
        (Step::Index(index), Json::Array(items)) if *index < items.len() => {
            items.remove(*index);
            true
        }
        _ => false,
    };
    if !there {
        return Err(format!("nothing at {last:?} to remove"));
    }
    set(value, parents, holder)
}

/// Does the steps of a loader's repair to a document: its example is one step.
fn repair(document: &mut Json, repairs: &[(String, Option<String>)]) -> Result<(), String> {
    for (path, value) in repairs {
        let at = steps(path).ok_or("the path is no place in a document")?;
        match value {
            Some(value) => set(document, &at, yaml(value).ok_or("not one YAML value")?)?,
            None => remove(document, &at)?,
        }
    }
    Ok(())
}

/// The override `text` (`components.m.cycle_time=42s`) after `repairs`, whose paths are
/// the model's: `None` if they take its value out, with a new override for each value
/// they write elsewhere.
fn repair_override(
    text: &str,
    repairs: &[(String, Option<String>)],
) -> Result<Vec<String>, String> {
    let (key, value) = text.split_once('=').ok_or("no =")?;
    let own = steps(key).ok_or("not a path")?;
    let mut value = Some(yaml(value).ok_or("not YAML")?);
    let mut others = Vec::new();
    for (path, new) in repairs {
        let mut at = steps(path).ok_or("not a path")?;
        // `components[2]` is `components.weld` in an override.
        if own[0] == Step::Key("components".to_owned()) {
            at[1] = own[1].clone();
        }
        let new = match new {
            Some(new) => Some(yaml(new).ok_or("not YAML")?),
            None => None,
        };
        if let Some(inner) = at.strip_prefix(own.as_slice()) {
            match (new, value.as_mut()) {
                (new, _) if inner.is_empty() => value = new,
                (Some(new), Some(value)) => set(value, inner, new)?,
                (None, Some(value)) => remove(value, inner)?,
                (_, None) => return Err("the value is gone".to_owned()),
            }
        } else {
            let new = new.ok_or("removes what the override did not write")?;
            let keys: Vec<&str> = at
                .iter()
                .map(|step| match step {
                    Step::Key(key) => Ok(key.as_str()),
                    Step::Index(_) => Err("no override writes there"),
                })
                .collect::<Result<_, _>>()?;
            others.push(format!("{}={new}", keys.join(".")));
        }
    }
    Ok(value
        .map(|value| format!("{key}={value}"))
        .into_iter()
        .chain(others)
        .collect())
}

/// Repairs what a `model.*` error is about, as ADR-0052 §3 says to: the example is the
/// value at the path, the steps of a fix are done in order.
fn repair_model(dir: &Dir, args: &[String], line: &Line) -> Result<Fixed, String> {
    let repairs = match &line.example {
        Some(example) => vec![(line.path.clone(), Some(example.clone()))],
        None => line.fix.clone(),
    };
    let name = line.file.clone().ok_or("no file")?;
    if let Some(index) = name
        .strip_prefix("--set[")
        .and_then(|rest| rest.strip_suffix(']'))
    {
        let index: usize = index.parse().map_err(|_| "no index")?;
        let at = flag_value(args, "--set", index).ok_or("no such --set")?;
        let mut fixed = args.to_vec();
        let overrides = repair_override(&fixed[at], &repairs)?;
        fixed.splice(
            at - 1..=at,
            overrides
                .into_iter()
                .flat_map(|text| ["--set".to_owned(), text]),
        );
        return Ok(Fixed::Arguments(fixed));
    }
    if let Some(setting) = name
        .strip_prefix("--vary[")
        .and_then(|rest| rest.strip_suffix(']'))
    {
        let setting: usize = setting.parse().map_err(|_| "no index")?;
        let at = flag_value(args, "--vary", 0).ok_or("no --vary")?;
        let mut fixed = args.to_vec();
        let (key, values) = args[at].split_once('=').ok_or("no =")?;
        let mut values: Vec<String> = values.split(',').map(str::to_owned).collect();
        let own = format!("{key}={}", values.get(setting).ok_or("no such setting")?);
        let repaired = repair_override(&own, &repairs)?;
        let [repaired] = repaired.as_slice() else {
            return Err("more than the value is changed".to_owned());
        };
        let (_, value) = repaired.split_once('=').ok_or("no =")?;
        value.clone_into(&mut values[setting]);
        fixed[at] = format!("{key}={}", values.join(","));
        return Ok(Fixed::Arguments(fixed));
    }
    let path = file_of(dir, args, &name).ok_or_else(|| format!("no file {name}"))?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let text = match (yaml(&text), &line.example) {
        (Some(mut document), _) => {
            repair(&mut document, &repairs)?;
            document.to_string()
        }
        // A file YAML does not read: the value is replaced in the text.
        (None, Some(example)) => write_at(&text, line, example)?,
        (None, None) => return Err("a fix for a file that does not parse".to_owned()),
    };
    Ok(Fixed::File { path, text })
}

/// The file an error names, below `dir`: as written, or beside the model it is part of.
fn file_of(dir: &Dir, args: &[String], name: &str) -> Option<std::path::PathBuf> {
    let direct = dir.path().join(name);
    if direct.exists() {
        return Some(direct);
    }
    args.iter()
        .filter(|arg| is_yaml(arg))
        .filter_map(|arg| Path::new(arg).parent())
        .map(|parent| dir.path().join(parent).join(name))
        .find(|path| path.exists())
}

/// The argument of `flag`, the `index`th time it is given.
fn flag_value(args: &[String], flag: &str, index: usize) -> Option<usize> {
    args.iter()
        .enumerate()
        .filter(|(_, word)| *word == flag)
        .nth(index)
        .map(|(at, _)| at + 1)
        .filter(|at| *at < args.len())
}

/// `args` with every flag of `fragment` (`--seed 1 --seed 2`) given as there.
fn with_fragment(args: &[String], fragment: &str) -> Vec<String> {
    let words = words(fragment);
    let flags: BTreeSet<&str> = words
        .iter()
        .filter(|w| w.starts_with("--"))
        .map(String::as_str)
        .collect();
    let mut fixed = Vec::new();
    let mut rest = args.iter().peekable();
    while let Some(word) = rest.next() {
        if flags.contains(word.as_str()) {
            if rest.peek().is_some_and(|next| !next.starts_with("--")) {
                rest.next();
            }
            continue;
        }
        fixed.push(word.clone());
    }
    fixed.extend(words);
    fixed
}

/// An example for the checks file at a row of the data (`checks[0].ignore_codes:
/// {"7": unknown}`): its entries added to the checks file.
fn add_to_checks(dir: &Dir, args: &[String], example: &str) -> Result<Option<Fixed>, String> {
    let Some((target, value)) = example
        .split_once(": ")
        .filter(|(target, _)| target.starts_with("checks["))
    else {
        return Ok(None);
    };
    let checks = flag_value(args, "--checks", 0).ok_or("no --checks")?;
    let path = dir.path().join(&args[checks]);
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut document = yaml(&text).ok_or("the checks file does not read as YAML")?;
    let steps = steps(target).ok_or("not a path")?;
    let value = match (get(&document, &steps), yaml(value).ok_or("not YAML")?) {
        (Some(Json::Object(old)), Json::Object(new)) => {
            let mut merged = old.clone();
            merged.extend(new);
            Json::Object(merged)
        }
        (_, new) => new,
    };
    set(&mut document, &steps, value)?;
    Ok(Some(Fixed::File {
        path,
        text: document.to_string(),
    }))
}

/// Writes the example of `line` where it points, for the run of `args` in `dir`.
fn fix(dir: &Dir, args: &[String], line: &Line, example: &str) -> Result<Fixed, String> {
    if let Some(rest) = example.strip_prefix("taktsim ") {
        return Ok(Fixed::Invocation(words(rest)));
    }
    if example.starts_with("--") {
        return Ok(Fixed::Arguments(with_fragment(args, example)));
    }
    let path = line.path.as_str();
    if path == "<command>" {
        return Err("a command is not a value: the example must be a command line".into());
    }
    if line.type_name.starts_with("model.") && !path.starts_with('<') {
        return repair_model(dir, args, line);
    }
    if path.starts_with("--") {
        let (flag, index) = match path.split_once('[') {
            Some((flag, rest)) => (
                flag,
                rest.trim_end_matches(']').parse().map_err(|_| "no index")?,
            ),
            None => (path, 0),
        };
        let mut fixed = args.to_vec();
        if let Some(at) = flag_value(args, flag, index).filter(|at| !args[*at].starts_with("--")) {
            example.clone_into(&mut fixed[at]);
        } else if let Some(at) = fixed.iter().position(|word| word == flag) {
            fixed.insert(at + 1, example.to_owned());
        } else {
            fixed.push(flag.to_owned());
            fixed.push(example.to_owned());
        }
        return Ok(Fixed::Arguments(fixed));
    }
    if (path.starts_with('<') && path.ends_with('>'))
        || (path.starts_with('[') && path.ends_with(']'))
    {
        let found = line.found.as_deref().unwrap_or("nothing");
        let mut fixed = args.to_vec();
        let at = fixed
            .iter()
            .position(|word| word == found)
            .ok_or("an argument that is missing: the example must be a command line")?;
        example.clone_into(&mut fixed[at]);
        return Ok(Fixed::Arguments(fixed));
    }
    if let Some(fixed) = add_to_checks(dir, args, example)? {
        return Ok(fixed);
    }
    let name = line
        .file
        .clone()
        .ok_or("no file and no argument to write the example in")?;
    let file = file_of(dir, args, &name).ok_or_else(|| format!("no file {name}"))?;
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let text = if Path::new(&name).extension().is_some_and(|e| e == "csv") {
        write_csv(&text, path, example)?
    } else {
        let steps = steps(path).ok_or("the path is no place in a document")?;
        let mut document = yaml(&text).ok_or("the file does not read as YAML")?;
        let renames_key = line.type_name.ends_with("unknown_field")
            || keyed(example).is_none()
                && matches!(steps.last(), Some(Step::Key(key)) if line.found.as_deref() == Some(key.as_str()) && key.chars().any(|c| !c.is_ascii_alphabetic()));
        if renames_key {
            rename_key(&mut document, &steps, example)?;
        } else {
            write_example(&mut document, &steps, example)?;
        }
        document.to_string()
    };
    Ok(Fixed::File { path: file, text })
}

/// Renames the key at `steps` to `new`, keeping its value.
fn rename_key(document: &mut Json, steps: &[Step], new: &str) -> Result<(), String> {
    let Some((Step::Key(old), parent)) = steps.split_last() else {
        return Err("not a key".into());
    };
    let value = get(document, steps).cloned().ok_or("no such key")?;
    let mut map = match get(document, parent) {
        Some(Json::Object(map)) => map.clone(),
        _ => return Err("not in a mapping".into()),
    };
    map.remove(old);
    map.insert(new.to_owned(), value);
    set(document, parent, Json::Object(map))
}

/// Whether two paths are the same, an argument's name in any case (`<BASE>`).
fn same_path(a: &str, b: &str) -> bool {
    a == b || (a.starts_with('<') && a.eq_ignore_ascii_case(b))
}

/// Whether `path` is `at` or below it.
fn at_or_below(path: &str, at: &str) -> bool {
    same_path(path, at)
        || path
            .strip_prefix(at)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
}

/// The path of the mapping or list `path` is in: `checks[0].data` of
/// `checks[0].data.kind`.
fn parent(path: &str) -> Option<&str> {
    let cut = path.rfind(['.', '['])?;
    Some(&path[..cut])
}

/// What is wrong with the example of `line`, if anything: runs the command again with
/// it written in.
#[allow(clippy::unwrap_used)] // Test helper.
fn check(dir: &Dir, args: &[String], before: &[Line], line: &Line) -> Option<String> {
    let example = line.example.as_deref();
    let fixed = match example.map_or_else(
        || repair_model(dir, args, line),
        |example| fix(dir, args, line, example),
    ) {
        Ok(fixed) => fixed,
        Err(why) => return Some(why),
    };
    let run = |args: &[String]| {
        let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
        // `--version` stands alone, and prints no error lines.
        if !args.contains(&"--format") && !args.contains(&"--version") {
            args.extend(["--format", "json"]);
        }
        errors(&dir.taktsim(&args))
    };
    let after = match fixed {
        // A command line of its own is run: it must parse, and must not give the error
        // it is the example of. It may fail otherwise (its ids and files are examples).
        Fixed::Invocation(words) => {
            let after = run(&words);
            let refused: Vec<&Line> = after
                .iter()
                .filter(|l| {
                    l.type_name.starts_with("args.")
                        || l.type_name == line.type_name && same_path(&l.path, &line.path)
                })
                .collect();
            return (!refused.is_empty())
                .then(|| format!("the command line is refused: {refused:?}"));
        }
        Fixed::Arguments(fixed) => run(&fixed),
        Fixed::File { path, text } => {
            let original = std::fs::read(&path).unwrap();
            std::fs::write(&path, text).unwrap();
            let after = run(args);
            std::fs::write(&path, original).unwrap();
            after
        }
    };
    judge(before, &after, line)
}

/// Where the thing now at `path` was before the steps of `fix`: an item taken out moved
/// the later ones up.
fn moved_back(path: &str, fix: &[(String, Option<String>)]) -> String {
    let mut path = path.to_owned();
    for (removed, _) in fix.iter().rev().filter(|(_, value)| value.is_none()) {
        let Some((list, gone)) = removed
            .strip_suffix(']')
            .and_then(|r| r.rsplit_once('['))
            .and_then(|(list, index)| Some((list, index.parse::<usize>().ok()?)))
        else {
            continue;
        };
        if let Some((index, rest)) = path
            .strip_prefix(list)
            .and_then(|r| r.strip_prefix('['))
            .and_then(|r| r.split_once(']'))
            && let Ok(index) = index.parse::<usize>()
            && index >= gone
        {
            path = format!("{list}[{}]{rest}", index + 1);
        }
    }
    path
}

/// The error of `line` is gone from its path, nothing at or below the path is
/// refused, and nothing new is refused beside it.
fn judge(before: &[Line], after: &[Line], line: &Line) -> Option<String> {
    let file = |l: &&Line| l.file == line.file;
    let parsing = line.type_name.starts_with("args.");
    let after: Vec<Line> = after
        .iter()
        .map(|l| Line {
            path: moved_back(&l.path, &line.fix),
            ..l.clone()
        })
        .collect();
    let still: Vec<&Line> = after
        .iter()
        .filter(file)
        .filter(|l| !parsing || l.type_name.starts_with("args."))
        .filter(|l| at_or_below(&l.path, &line.path))
        .collect();
    if !still.is_empty() {
        return Some(format!("still refused there: {still:?}"));
    }
    let beside = parent(&line.path).filter(|p| !p.is_empty());
    let new: Vec<&Line> = after
        .iter()
        .filter(file)
        .filter(|l| {
            beside.is_some_and(|p| l.path.len() > p.len() && at_or_below(&l.path, p))
                // What the fix took out is asked for.
                || line.fix.iter().any(|(at, value)| value.is_none() && *at == l.path)
        })
        .filter(|l| {
            !before
                .iter()
                .any(|b| b.type_name == l.type_name && b.path == l.path)
        })
        .collect();
    (!new.is_empty()).then(|| format!("refused anew beside it: {new:?}"))
}

/// One input that fails: the files it writes, then the arguments, in which `{E}`,
/// `{E2}`, `{R0}`, `{R1}`, `{R3}`, `{RL}` and `{RO}` stand for the ids [`setup`] stores, and
/// `{OLD}` for that of a run of an older version in the store `old`.
struct Case {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
    args: &'static [&'static str],
}

/// The model the stored runs are of: a date to compare at, two machines, a buffer.
const LINE: &str = "format: \"1.0\"\n\
model: {name: line, seed: 1}\n\
experiment: {type: terminating, horizon: 1d, start: \"2026-03-02T06:00:00+01:00\"}\n\
components:\n\
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}\n\
  - {id: cut, type: Machine, cycle_time: 40s}\n\
  - {id: buffer, type: Buffer, capacity: 5 parts}\n\
  - {id: weld, type: Machine, cycle_time: 45s}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, cut, buffer, weld, sink]\n";

/// A line that makes two orders, for the checks of when each was finished.
const ORDERS: &str = "format: \"1.0\"\n\
model: {name: orders, seed: 1}\n\
experiment: {type: terminating, start: \"2026-03-02T06:00:00+01:00\", horizon: 1d}\n\
orders:\n\
  - {id: A-1, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02\"}\n\
  - {id: A-2, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02\"}\n\
components:\n\
  - {id: source, type: Source, releases: orders}\n\
  - {id: cut, type: Machine, cycle_time: 45s}\n\
  - {id: sink, type: Sink}\n\
flow: [[source, cut, sink]]\n";

/// Stores the runs the cases name, and gives each placeholder its id.
#[allow(clippy::unwrap_used)] // Test helper.
fn setup(dir: &Dir) -> BTreeMap<&'static str, String> {
    dir.write("line.yaml", LINE);
    dir.write(
        "line2.yaml",
        &LINE.replace("cycle_time: 45s", "cycle_time: 44s"),
    );
    dir.write(
        "week.csv",
        "timestamp,entity,signal,value,unit\n2026-03-02T07:00:00+01:00,Line 1,good,5,parts\n",
    );
    let mut ids = BTreeMap::new();
    let stored = |args: &[&str]| {
        let outcome = dir.taktsim(args);
        assert_eq!(outcome.code, 0, "{args:?}: {}", outcome.stderr);
        outcome.json()
    };
    let first = stored(&["run", "line.yaml", "--seed", "1..2", "--format", "json"]);
    ids.insert("{E}", first["experiment_id"].as_str().unwrap().to_owned());
    ids.insert(
        "{R1}",
        first["runs"][0]["run_id"].as_str().unwrap().to_owned(),
    );
    let second = stored(&["run", "line2.yaml", "--seed", "1..2", "--format", "json"]);
    ids.insert("{E2}", second["experiment_id"].as_str().unwrap().to_owned());
    let untraced = stored(&[
        "run",
        "line.yaml",
        "--seed",
        "3",
        "--no-traces",
        "--format",
        "json",
    ]);
    ids.insert(
        "{R3}",
        untraced["runs"][0]["run_id"].as_str().unwrap().to_owned(),
    );
    dir.write("long.yaml", &LINE.replace("horizon: 1d", "horizon: 3d"));
    let long = stored(&["run", "long.yaml", "--seed", "1", "--format", "json"]);
    ids.insert(
        "{RL}",
        long["runs"][0]["run_id"].as_str().unwrap().to_owned(),
    );
    dir.write(
        "nostart.yaml",
        &LINE.replace(", start: \"2026-03-02T06:00:00+01:00\"", ""),
    );
    let unstarted = stored(&["run", "nostart.yaml", "--seed", "1", "--format", "json"]);
    ids.insert(
        "{R0}",
        unstarted["runs"][0]["run_id"].as_str().unwrap().to_owned(),
    );
    ids.insert("{OLD}", older_run(dir));
    dir.write("orders.yaml", ORDERS);
    let orders = stored(&["run", "orders.yaml", "--seed", "1", "--format", "json"]);
    ids.insert(
        "{RO}",
        orders["runs"][0]["run_id"].as_str().unwrap().to_owned(),
    );
    ids
}

/// A run in a store of its own, `old`, as version 0.1.0 would have stored it: its id holds the
/// version. In the store of the others it could be offered as the example of an id.
#[allow(clippy::unwrap_used)] // Test helper.
fn older_run(dir: &Dir) -> String {
    let args = ["run", "line.yaml", "--seed", "1", "--store", "old"];
    let outcome = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let result: ResultDocument = decode_str(&outcome.stdout, Format::Json).unwrap();
    let (ran, run) = (&result.provenance, &result.runs[0]);
    let (id, trace) = (run.run_id.clone().unwrap(), run.trace.as_ref().unwrap());
    let older = RunId::of(&RunIdInputs {
        engine: &ran.engine,
        engine_version: "0.1.0",
        record_format: &trace.record_format,
        package: &ran.package,
        package_version: &ran.package_version,
        message_format: &trace.message_format,
        model_hash: ran.model_hash,
        seed: Some(1),
    })
    .unwrap();
    let experiment = |run: &RunId| ExperimentId::over([run.clone()]).unwrap().to_string();
    let runs = dir.path().join("old").join("runs");
    let (from, to) = (runs.join(id.as_str()), runs.join(older.as_str()));
    std::fs::create_dir(&to).unwrap();
    std::fs::copy(from.join("model.json"), to.join("model.json")).unwrap();
    let text = std::fs::read_to_string(from.join("result.json")).unwrap();
    let version = |version: &str| format!("\"engine_version\": \"{version}\"");
    let text = text
        .replace(&version(&ran.engine_version), &version("0.1.0"))
        .replace(id.as_str(), older.as_str())
        .replace(&experiment(&id), &experiment(&older));
    std::fs::write(to.join("result.json"), text).unwrap();
    older.to_string()
}

/// A checks file around `checks`.
macro_rules! checks {
    ($entries:literal) => {
        concat!("format: taktsim-checks/1\nchecks:\n", $entries)
    };
}

/// A compare of the first stored run with `week.csv` under `c.yaml`.
const COMPARE: &[&str] = &["compare", "{R1}", "week.csv", "--checks", "c.yaml"];

/// A fit of `line.yaml` to `week.csv` under `c.yaml`, with few runs.
const CALIBRATE: &[&str] = &[
    "calibrate",
    "line.yaml",
    "week.csv",
    "--checks",
    "c.yaml",
    "--seed",
    "1..2",
    "--max-runs",
    "240",
    "--max-seconds",
    "60",
];

/// A line of an hour a day whose welder's stops are in `d.csv`, with `$start` in its
/// experiment and `$more` at its end.
macro_rules! stopped {
    ($start:literal, $more:literal) => {
        concat!(
            "format: \"1.0\"\nmodel: {name: stopped}\n",
            "experiment: {type: terminating, horizon: 1h",
            $start,
            "}\ncomponents:\n",
            "  - {id: source, type: Source}\n",
            "  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 1min, sd: 5s}, stops: [{stop: jam, every: {cycles: 50}, duration: 5min}, {stop: short, every: {cycles: 20}, duration: 30s}]}\n",
            "  - {id: sink, type: Sink}\n",
            "flow: [[source, weld, sink]]\n",
            $more
        )
    };
}

/// Two hours of it, each with its count, and a stop in the second.
const STOPS: &str = "timestamp,entity,signal,value,unit\n\
2026-03-02T06:59:00Z,Line,good,58,parts\n\
2026-03-02T07:10:00Z,Weld,jam,10,min\n\
2026-03-02T07:59:00Z,Line,good,50,parts\n";

/// Its checks file, with a day every `$every` and `$checks`.
macro_rules! stop_checks {
    ($every:literal, $checks:literal) => {
        concat!(
            "format: taktsim-checks/1\nperiods: {every: ",
            $every,
            ", count: 2}\nchecks:\n",
            $checks
        )
    };
}

/// A `stop-costs` of them.
macro_rules! stop_costs {
    ($name:literal, $model:expr, $checks:expr, [$($more:literal),*]) => {
        Case {
            name: $name,
            files: &[("d.yaml", $model), ("d.csv", STOPS), ("d.checks.yaml", $checks)],
            args: &["stop-costs", "d.yaml", "d.csv", "--checks", "d.checks.yaml" $(, $more)*],
        }
    };
}

/// The line with its start, and the checks that fit it.
const STOPPED: &str = stopped!(", start: \"2026-03-02T06:00:00Z\"", "");
const STOP_CHECKS: &str = stop_checks!(
    "1h",
    "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n  - {metric: \"stops(weld)[stop=jam]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n"
);

/// The cases beside the corpora of malformed models.
const CASES: &[Case] = &[
    // Arguments, for every command (ADR-0019 item 3).
    Case {
        name: "no command",
        files: &[],
        args: &[],
    },
    Case {
        name: "an unknown command",
        files: &[],
        args: &["bogus"],
    },
    Case {
        name: "trace without its command",
        files: &[],
        args: &["trace"],
    },
    Case {
        name: "store without its command",
        files: &[],
        args: &["store"],
    },
    Case {
        name: "store with an unknown command",
        files: &[],
        args: &["store", "bogus"],
    },
    Case {
        name: "schema without a name",
        files: &[],
        args: &["schema"],
    },
    Case {
        name: "an unknown schema",
        files: &[],
        args: &["schema", "Bufer"],
    },
    Case {
        name: "validate without a model",
        files: &[],
        args: &["validate"],
    },
    Case {
        name: "run without a model",
        files: &[],
        args: &["run"],
    },
    Case {
        name: "render without a model",
        files: &[],
        args: &["render"],
    },
    Case {
        name: "check-data without anything",
        files: &[],
        args: &["check-data"],
    },
    Case {
        name: "check-data without checks",
        files: &[],
        args: &["check-data", "line.yaml", "week.csv"],
    },
    Case {
        name: "compare without anything",
        files: &[],
        args: &["compare"],
    },
    Case {
        name: "compare without checks",
        files: &[],
        args: &["compare", "{R1}", "week.csv"],
    },
    Case {
        name: "compare without observations",
        files: &[],
        args: &["compare", "{R1}", "--checks", "c.yaml"],
    },
    Case {
        name: "compare with --checks and no value",
        files: &[],
        args: &["compare", "{R1}", "week.csv", "--checks"],
    },
    Case {
        name: "compare of an id that is no id",
        files: &[],
        args: &["compare", "x", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "what-if without anything",
        files: &[],
        args: &["what-if"],
    },
    Case {
        name: "what-if of a base that is no id",
        files: &[],
        args: &["what-if", "B", "{E}"],
    },
    Case {
        name: "what-if of another that is no id",
        files: &[],
        args: &["what-if", "{E}", "exp-1234"],
    },
    Case {
        name: "what-if asking nothing",
        files: &[],
        args: &["what-if", "{E}"],
    },
    Case {
        name: "what-if of one with a metric",
        files: &[],
        args: &["what-if", "{E}", "--metric", "throughput(sink)"],
    },
    Case {
        name: "sweep without anything",
        files: &[],
        args: &["sweep"],
    },
    Case {
        name: "sweep without a value to vary",
        files: &[],
        args: &["sweep", "line.yaml"],
    },
    Case {
        name: "explain without an id",
        files: &[],
        args: &["explain"],
    },
    Case {
        name: "trace query without an id",
        files: &[],
        args: &["trace", "query"],
    },
    Case {
        name: "trace query of an id that is no id",
        files: &[],
        args: &["trace", "query", "x"],
    },
    Case {
        name: "trace query with a limit of 0",
        files: &[],
        args: &["trace", "query", "{R1}", "--limit", "0"],
    },
    Case {
        name: "trace query with a limit too large",
        files: &[],
        args: &["trace", "query", "{R1}", "--limit", "10001"],
    },
    Case {
        name: "store show without an id",
        files: &[],
        args: &["store", "show"],
    },
    Case {
        name: "store show of an id that is no id",
        files: &[],
        args: &["store", "show", "1"],
    },
    Case {
        name: "store remove without an id",
        files: &[],
        args: &["store", "remove"],
    },
    Case {
        name: "store remove of an id that is no id",
        files: &[],
        args: &["store", "remove", "1"],
    },
    Case {
        name: "an unknown flag",
        files: &[],
        args: &["run", "line.yaml", "--formt", "json"],
    },
    Case {
        name: "an unknown flag of store list",
        files: &[],
        args: &["store", "list", "--bogus"],
    },
    Case {
        name: "an argument too many",
        files: &[],
        args: &["validate", "line.yaml", "line2.yaml"],
    },
    Case {
        name: "an argument to describe",
        files: &[],
        args: &["describe", "x"],
    },
    Case {
        name: "a flag twice",
        files: &[],
        args: &["run", "line.yaml", "--horizon", "1h", "--horizon", "2h"],
    },
    Case {
        name: "a wrong duration",
        files: &[],
        args: &["run", "line.yaml", "--horizon", "x"],
    },
    Case {
        name: "a negative duration",
        files: &[],
        args: &["run", "line.yaml", "--horizon", "-5s"],
    },
    Case {
        name: "a wrong seed",
        files: &[],
        args: &["run", "line.yaml", "--seed", "x"],
    },
    Case {
        name: "a negative seed",
        files: &[],
        args: &["run", "line.yaml", "--seed", "-1"],
    },
    Case {
        name: "no runs",
        files: &[],
        args: &["run", "line.yaml", "--max-runs", "0"],
    },
    Case {
        name: "no seconds",
        files: &[],
        args: &["run", "line.yaml", "--max-seconds", "0"],
    },
    Case {
        name: "no threads",
        files: &[],
        args: &["run", "line.yaml", "--threads", "0"],
    },
    Case {
        name: "no memory",
        files: &[],
        args: &["run", "line.yaml", "--max-memory-mib", "0"],
    },
    Case {
        name: "a wrong event count",
        files: &[],
        args: &["run", "line.yaml", "--max-events", "x"],
    },
    Case {
        name: "a wrong format",
        files: &[],
        args: &["validate", "line.yaml", "--format", "yaml"],
    },
    Case {
        name: "a flag without its value",
        files: &[],
        args: &["run", "line.yaml", "--seed"],
    },
    Case {
        name: "--version with more",
        files: &[],
        args: &["--version", "run"],
    },
    // Overrides (ADR-0031 §4).
    Case {
        name: "an override without =",
        files: &[],
        args: &["validate", "line.yaml", "--set", "x"],
    },
    Case {
        name: "an override of an unknown component",
        files: &[],
        args: &[
            "validate",
            "line.yaml",
            "--set",
            "components.nosuch.capacity=4 parts",
        ],
    },
    Case {
        name: "an override of an unknown key",
        files: &[],
        args: &[
            "validate",
            "line.yaml",
            "--set",
            "components.buffer.colour=red",
        ],
    },
    Case {
        name: "an override of flow",
        files: &[],
        args: &["validate", "line.yaml", "--set", "flow=[]"],
    },
    Case {
        name: "an override below a value",
        files: &[],
        args: &[
            "validate",
            "line.yaml",
            "--set",
            "components.buffer.capacity.x=1",
        ],
    },
    Case {
        name: "two overrides of one key",
        files: &[],
        args: &[
            "validate",
            "line.yaml",
            "--set",
            "components.buffer.capacity=4 parts",
            "--set",
            "components.buffer=1",
        ],
    },
    Case {
        name: "an override of a wrong value",
        files: &[],
        args: &[
            "validate",
            "line.yaml",
            "--set",
            "components.buffer.capacity=x",
        ],
    },
    Case {
        name: "an override of an unknown section",
        files: &[],
        args: &["validate", "line.yaml", "--set", "flows.x=1"],
    },
    // Run (ADR-0024, ADR-0025).
    Case {
        name: "a model that states no seed",
        files: &[("unseeded.yaml", support::UNSEEDED)],
        args: &["run", "unseeded.yaml"],
    },
    Case {
        name: "a seed out of range",
        files: &[],
        args: &["run", "line.yaml", "--seed", "9007199254740992"],
    },
    Case {
        name: "a seed twice",
        files: &[],
        args: &["run", "line.yaml", "--seed", "1", "--seed", "1"],
    },
    Case {
        name: "a range backwards",
        files: &[],
        args: &["run", "line.yaml", "--seed", "5..1"],
    },
    Case {
        name: "a precision without a budget",
        files: &[("precise.yaml", support::PRECISE)],
        args: &["run", "precise.yaml"],
    },
    Case {
        name: "a precision with a list of seeds",
        files: &[("precise.yaml", support::PRECISE)],
        args: &["run", "precise.yaml", "--seed", "1..3", "--max-runs", "10"],
    },
    Case {
        name: "a precision with too small a budget",
        files: &[("precise.yaml", support::PRECISE)],
        args: &[
            "run",
            "precise.yaml",
            "--max-runs",
            "1",
            "--max-seconds",
            "10",
        ],
    },
    Case {
        name: "a precision with only --max-runs",
        files: &[("precise.yaml", support::PRECISE)],
        args: &["run", "precise.yaml", "--max-runs", "10"],
    },
    Case {
        name: "a list of seeds too long",
        files: &[],
        args: &["run", "line.yaml", "--seed", "1..100001"],
    },
    Case {
        name: "a long list without budgets",
        files: &[],
        args: &["run", "line.yaml", "--seed", "1..1001"],
    },
    Case {
        name: "a list longer than --max-runs",
        files: &[],
        args: &["run", "line.yaml", "--seed", "1..20", "--max-runs", "10"],
    },
    Case {
        name: "a detected warm-up without traces",
        files: &[("steady.yaml", support::STEADY)],
        args: &["run", "steady.yaml", "--no-traces", "--seed", "1"],
    },
    // Compare: checks files (ADR-0036 §3).
    Case {
        name: "a checks file of another format",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/2\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    Case {
        name: "a checks file without a format",
        files: &[(
            "c.yaml",
            "checks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    Case {
        name: "a checks file that is not YAML",
        files: &[("c.yaml", "format: [\n")],
        args: COMPARE,
    },
    Case {
        name: "a metric of no syntax",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: \"lead_time(sink)[statistic=p90\", data: {entity: Line 1, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a metric that cannot be compared",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: wip(buffer), data: {entity: B, signal: level, kind: held}, threshold: {absolute: 1 parts}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "an unknown metric",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: speed(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "an unknown component",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(snk), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a misspelt component of a state share",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(wled), data: {entity: W, signal: st, kind: held}, states: {\"1\": busy, \"2\": idle}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "two components of a state share",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: \"state_shares(source, weld)\", data: {entity: W, signal: st, kind: held}, states: {\"1\": busy}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a component the metric does not take",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(buffer), data: {entity: B, signal: state, kind: held}, states: {\"1\": busy}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "two components",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: \"throughput(sink, weld)\", data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a metric twice",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n  - {metric: throughput(sink), data: {entity: Line 1, signal: count, kind: counter}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a wrong kind",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: lead_time(sink), data: {entity: Line 1, signal: lead_time, kind: reported}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "an interval on events",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: lead_time(sink), data: {entity: Line 1, signal: lead_time, kind: events, interval: 1h, stamped: end}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "an interval count without its interval",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: interval_counts}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "an interval of no length",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: interval_counts, interval: 0s, stamped: end}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "no threshold",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a threshold without its unit",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a misspelt threshold",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, treshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a threshold with both keys",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%, absolute: 1 parts/h}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a threshold with neither key",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a threshold in the wrong unit",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {absolute: 30s}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a statistic of a throughput",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: \"throughput(sink)[statistic=p90]\", data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a statistic no lead time has",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: \"lead_time(sink)[statistic=p42]\", data: {entity: Line 1, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "states of a throughput",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, states: {\"1\": busy}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "ignored codes of a throughput",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, ignore_codes: {\"9\": break}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "state shares without states",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "an unknown state",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": bussy}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a state twice under one code",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": busy, \"2\": [idle, idle]}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a state under two codes",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": busy, \"2\": [idle, busy]}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a code both read and ignored",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": busy, \"8\": idle}, ignore_codes: {\"8\": break}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "a code that is no code",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"01\": busy}, threshold: {absolute: 2%}}\n"
            ),
        )],
        args: COMPARE,
    },
    Case {
        name: "periods that overlap",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 1h, count: 5}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    Case {
        name: "periods shorter than a run of three days",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 1d, count: 5}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: &["compare", "{RL}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "periods of a calendar in a model without one",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {calendar: day}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: &["compare", "{RL}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "periods with no count",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 1d, count: 0}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    Case {
        name: "periods excepting one not there",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 1d, count: 2, except: [7]}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    Case {
        name: "periods of an unknown calendar",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {calendar: day}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    Case {
        name: "an unknown key",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\ncolour: red\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: COMPARE,
    },
    // Compare: observations (ADR-0017, ADR-0036 §4).
    Case {
        name: "a header with a wrong column",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
                ),
            ),
            ("o.csv", "timestamp,entity,signl,value,unit\n"),
        ],
        args: &["compare", "{R1}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "rows that cannot be read",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
                ),
            ),
            (
                "o.csv",
                "timestamp,entity,signal,value,unit\nx,Line 1,good,5,parts\n2026-03-02T07:00:00+01:00,Line 1,good,5,kg\n2026-03-02T07:00:00+01:00,Line 1,good,x,parts\n2026-03-02T07:00:00+01:00,,good,5,parts\n2026-03-02T07:00:00+01:00,Line 1,good,5\n",
            ),
        ],
        args: &["compare", "{R1}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "rows in the wrong unit",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
                ),
            ),
            (
                "o.csv",
                "timestamp,entity,signal,value,unit\n2026-03-02T07:00:00+01:00,Line 1,good,5,s\n",
            ),
        ],
        args: &["compare", "{R1}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a state code not named",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: state_shares(weld), data: {entity: Weld, signal: state, kind: held}, states: {\"1\": busy, \"2\": [idle, starved, blocked, down]}, threshold: {absolute: 2%}}\n"
                ),
            ),
            (
                "o.csv",
                "timestamp,entity,signal,value,unit\n2026-03-02T06:00:00+01:00,Weld,state,7,1\n",
            ),
        ],
        args: &["compare", "{R1}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a report twice",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: oee(weld), data: {entity: Weld, signal: oee, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n"
                ),
            ),
            (
                "o.csv",
                "timestamp,entity,signal,value,unit\n2026-03-02T07:00:00+01:00,Weld,oee,50,%\n2026-03-02T07:00:00+01:00,Weld,oee,60,%\n",
            ),
        ],
        args: &["compare", "{R1}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a model without a start",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: &["compare", "{R0}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "data for a model without a start",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: &[
            "check-data",
            "nostart.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
        ],
    },
    // A fit (ADR-0073).
    Case {
        name: "calibrate without anything",
        files: &[],
        args: &["calibrate"],
    },
    Case {
        name: "calibrate without checks",
        files: &[],
        args: &["calibrate", "line.yaml", "week.csv"],
    },
    Case {
        name: "calibrate without a budget",
        files: &[],
        args: &["calibrate", "line.yaml", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a fit of no value that is",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle, within: [0.5, 2]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit of a value that is no number to fit",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.buffer.capacity, within: [0.5, 2]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit within limits the wrong way round",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [2, 0.5]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit that holds no period out",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 0, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit of too few periods",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 3}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "calibrate without what may change",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit with one seed",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: &[
            "calibrate",
            "line.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fit with too few runs",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: &[
            "calibrate",
            "line.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "100",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fit to data with holes",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit that asks for more than all data",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, quality: 200%, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: CALIBRATE,
    },
    Case {
        name: "a fit of stops with a day without any row",
        files: &[
            (
                "m.yaml",
                "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1d, start: \"2026-03-02T06:00:00+01:00\"}\ncomponents:\n  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.5}}]}\n  - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n",
            ),
            (
                "stops.csv",
                "timestamp,entity,signal,value,unit\n2026-03-02T09:10:00+01:00,Cut,jam,90,s\n2026-03-02T09:20:00+01:00,Cut,jam,90,s\n2026-03-02T09:30:00+01:00,Cut,jam,90,s\n2026-03-03T09:10:00+01:00,Cut,jam,90,s\n2026-03-03T09:20:00+01:00,Cut,jam,90,s\n2026-03-03T09:30:00+01:00,Cut,jam,90,s\n2026-03-05T09:10:00+01:00,Cut,jam,90,s\n2026-03-05T09:20:00+01:00,Cut,jam,90,s\n2026-03-05T09:30:00+01:00,Cut,jam,90,s\n2026-03-06T09:10:00+01:00,Cut,jam,90,s\n2026-03-06T09:20:00+01:00,Cut,jam,90,s\n2026-03-06T09:30:00+01:00,Cut,jam,90,s\n2026-03-07T09:10:00+01:00,Cut,jam,90,s\n2026-03-07T09:20:00+01:00,Cut,jam,90,s\n2026-03-07T09:30:00+01:00,Cut,jam,90,s\n2026-03-08T09:10:00+01:00,Cut,jam,90,s\n2026-03-08T09:20:00+01:00,Cut,jam,90,s\n2026-03-08T09:30:00+01:00,Cut,jam,90,s\n2026-03-09T09:10:00+01:00,Cut,jam,90,s\n2026-03-09T09:20:00+01:00,Cut,jam,90,s\n2026-03-09T09:30:00+01:00,Cut,jam,90,s\n",
            ),
            (
                "c.yaml",
                "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: \"stops(cut)[stop=jam]\", data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 50%}}\nfit: {held_out: 3, values: [{value: components.cut.stops.jam.every, within: [0.5, 2]}]}\n",
            ),
        ],
        args: &[
            "calibrate",
            "m.yaml",
            "stops.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fitted model over a file",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: &[
            "calibrate",
            "line.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
            "--out",
            "line2.yaml",
        ],
    },
    Case {
        name: "a fitted model of no format",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: &[
            "calibrate",
            "line.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
            "--out",
            "fitted.txt",
        ],
    },
    Case {
        name: "a fit of a shape without the lengths of stops",
        files: &[
            (
                "m.yaml",
                "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1d, start: \"2026-03-02T06:00:00+01:00\"}\ncomponents:\n  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.5}}]}\n  - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n",
            ),
            (
                "c.yaml",
                "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.cut.stops.jam.duration.sigma, within: [0.5, 2]}]}\n",
            ),
        ],
        args: &[
            "calibrate",
            "m.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fit of a model with a detected warm-up",
        files: &[
            (
                "m.yaml",
                "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: steady_state, horizon: 1d, warm_up: {detect: mser5}, start: \"2026-03-02T06:00:00+01:00\"}\ncomponents:\n  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.5}}]}\n  - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n",
            ),
            (
                "c.yaml",
                "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}\n",
            ),
        ],
        args: &[
            "calibrate",
            "m.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fit of a model with a precision",
        files: &[
            (
                "m.yaml",
                "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1d, precision: {throughput(sink): 1%}, start: \"2026-03-02T06:00:00+01:00\"}\ncomponents:\n  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.5}}]}\n  - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n",
            ),
            (
                "c.yaml",
                "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}\n",
            ),
        ],
        args: &[
            "calibrate",
            "m.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fit of a model with recorded stops",
        files: &[
            (
                "m.yaml",
                "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1d, start: \"2026-03-02T06:00:00+01:00\"}\ncomponents:\n  - {id: source, type: Source}\n  - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.5}}]}\n  - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\nrecorded: [{at: cut, times: []}]\n",
            ),
            (
                "c.yaml",
                "format: taktsim-checks/1\nperiods: {every: 24h, count: 8}\nchecks:\n  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\nfit: {held_out: 3, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}\n",
            ),
        ],
        args: &[
            "calibrate",
            "m.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
            "--seed",
            "1..2",
            "--max-runs",
            "240",
            "--max-seconds",
            "60",
        ],
    },
    Case {
        name: "a fit beside a list of orders",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 24h, count: 1}\nchecks:\n  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 30min}}\nfit: {held_out: 2, values: [{value: components.cut.cycle_time, within: [0.5, 2]}]}\n",
        )],
        args: &[
            "check-data",
            "orders.yaml",
            "week.csv",
            "--checks",
            "c.yaml",
        ],
    },
    // A sweep (ADR-0070).
    Case {
        name: "a sweep of no syntax",
        files: &[],
        args: &["sweep", "line.yaml", "--vary", "components.weld.cycle_time"],
    },
    Case {
        name: "a sweep of one setting",
        files: &[],
        args: &[
            "sweep",
            "line.yaml",
            "--vary",
            "components.weld.cycle_time=30s",
        ],
    },
    Case {
        name: "a sweep of one model twice",
        files: &[],
        args: &[
            "sweep",
            "line.yaml",
            "--vary",
            "components.weld.cycle_time=60s,1min",
        ],
    },
    Case {
        name: "a sweep of a component that is not there",
        files: &[],
        args: &[
            "sweep",
            "line.yaml",
            "--vary",
            "components.wedl.cycle_time=30s,40s",
        ],
    },
    Case {
        name: "a sweep of a value that is not allowed",
        files: &[],
        args: &[
            "sweep",
            "line.yaml",
            "--vary",
            "components.weld.cycle_time=30s,-1s",
        ],
    },
    Case {
        name: "a sweep by an unknown metric",
        files: &[],
        args: &[
            "sweep",
            "line.yaml",
            "--vary",
            "components.weld.cycle_time=30s,40s",
            "--metric",
            "speed(sink)",
        ],
    },
    // What to change first (ADR-0071).
    Case {
        name: "explain a metric that selects several values",
        files: &[],
        args: &["explain", "{E}", "--metric", "state_shares(weld)"],
    },
    Case {
        name: "explain a metric that is better neither way",
        files: &[],
        args: &["explain", "{E}", "--metric", "utilization(weld)"],
    },
    Case {
        name: "explain an unknown metric",
        files: &[],
        args: &["explain", "{E}", "--metric", "speed(sink)"],
    },
    Case {
        name: "explain a run of another version",
        files: &[],
        args: &["explain", "{OLD}", "--store", "old"],
    },
    // What each stop of a day cost (ADR-0077).
    stop_costs!(
        "stop costs without a start",
        stopped!("", ""),
        STOP_CHECKS,
        []
    ),
    stop_costs!(
        "stop costs of a model that lists stops",
        stopped!(
            ", start: \"2026-03-02T06:00:00Z\"",
            "recorded: [{at: weld, times: []}]\n"
        ),
        STOP_CHECKS,
        []
    ),
    stop_costs!(
        "stop costs of a day without data",
        STOPPED,
        STOP_CHECKS,
        ["--day", "2026-03-09"]
    ),
    stop_costs!(
        "stop costs of no day",
        STOPPED,
        STOP_CHECKS,
        ["--day", "Tuesday"]
    ),
    stop_costs!(
        "stop costs of a date with two days",
        STOPPED,
        STOP_CHECKS,
        ["--day", "2026-03-02"]
    ),
    stop_costs!(
        "stop costs with an unknown kind drawn",
        STOPPED,
        STOP_CHECKS,
        ["--drawn", "weld"]
    ),
    stop_costs!(
        "stop costs with an unknown stop left out",
        STOPPED,
        STOP_CHECKS,
        ["--without", "5"]
    ),
    stop_costs!(
        "stop costs by one seed",
        STOPPED,
        STOP_CHECKS,
        ["--seed", "4"]
    ),
    stop_costs!(
        "stop costs by an unknown count",
        STOPPED,
        STOP_CHECKS,
        ["--metric", "throughput(weld)"]
    ),
    stop_costs!(
        "stop costs without a count",
        STOPPED,
        stop_checks!(
            "1h",
            "  - {metric: \"stops(weld)[stop=jam]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n"
        ),
        []
    ),
    stop_costs!(
        "stop costs without stops",
        STOPPED,
        stop_checks!(
            "1h",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n"
        ),
        []
    ),
    stop_costs!(
        "stop costs with a reason for two kinds",
        STOPPED,
        stop_checks!(
            "1h",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n  - {metric: \"stops(weld)[stop=jam]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n  - {metric: \"stops(weld)[stop=short]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n"
        ),
        []
    ),
    stop_costs!(
        "stop costs of a line that works between days",
        STOPPED,
        stop_checks!(
            "2h",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n  - {metric: \"stops(weld)[stop=jam]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n"
        ),
        []
    ),
    Case {
        name: "stop costs of data with a mistyped year",
        files: &[
            (
                "d.yaml",
                concat!(
                    "format: \"1.0\"\nmodel: {name: stopped}\n",
                    "experiment: {type: terminating, horizon: 1d, start: \"2026-03-02T00:00:00Z\"}\ncomponents:\n",
                    "  - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon, tue], from: \"06:00\", to: \"08:00\"}]}\n",
                    "  - {id: source, type: Source}\n",
                    "  - {id: weld, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {cycles: 50}, duration: 5min}]}\n",
                    "  - {id: sink, type: Sink}\n",
                    "flow: [[source, weld, sink]]\n",
                    "shifts: [{calendar: day, applies_to: [weld], work: pause, repairs: pause}]\n"
                ),
            ),
            (
                "d.csv",
                "timestamp,entity,signal,value,unit\n\
                 2026-03-02T06:59:00Z,Line,good,58,parts\n\
                 2062-03-02T07:10:00Z,Weld,jam,10,min\n",
            ),
            (
                "d.checks.yaml",
                concat!(
                    "format: taktsim-checks/1\nperiods: {calendar: day}\nchecks:\n",
                    "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
                    "  - {metric: \"stops(weld)[stop=jam]\", data: {entity: Weld, signal: jam, kind: events}, threshold: {relative: 50%}}\n"
                ),
            ),
        ],
        args: &["stop-costs", "d.yaml", "d.csv", "--checks", "d.checks.yaml"],
    },
    // What-if (ADR-0038).
    Case {
        name: "a what-if metric of no syntax",
        files: &[],
        args: &["what-if", "{E}", "{E2}", "--metric", "throughput(sink)[x"],
    },
    Case {
        name: "a what-if metric without another",
        files: &[],
        args: &[
            "what-if",
            "{E}",
            "--target",
            "throughput(sink) >= 5 parts/h",
            "--metric",
            "throughput(sink)",
        ],
    },
    Case {
        name: "a what-if metric with labels no row has",
        files: &[],
        args: &[
            "what-if",
            "{E}",
            "{E2}",
            "--metric",
            "state_shares(weld)[state=bussy]",
        ],
    },
    Case {
        name: "an unknown what-if metric",
        files: &[],
        args: &["what-if", "{E}", "{E2}", "--metric", "speed(sink)"],
    },
    Case {
        name: "a target of no syntax",
        files: &[],
        args: &["what-if", "{E}", "--target", "throughput(sink)"],
    },
    Case {
        name: "a target in the wrong unit",
        files: &[],
        args: &["what-if", "{E}", "--target", "throughput(sink) >= 5 s"],
    },
    Case {
        name: "a target of no row",
        files: &[],
        args: &["what-if", "{E}", "--target", "state_shares(weld) <= 10%"],
    },
    Case {
        name: "a target of an unknown metric",
        files: &[],
        args: &["what-if", "{E}", "--target", "speed(sink) >= 5 parts/h"],
    },
    // Trace and store (ADR-0033).
    Case {
        name: "a filter of no syntax",
        files: &[],
        args: &["trace", "query", "{R1}", "--filter", "kind =="],
    },
    Case {
        name: "a filter of an unknown field",
        files: &[],
        args: &["trace", "query", "{R1}", "--filter", "colour == 'red'"],
    },
    Case {
        name: "a cursor that is no cursor",
        files: &[],
        args: &["trace", "query", "{R1}", "--cursor", "x"],
    },
    Case {
        name: "a trace not kept",
        files: &[],
        args: &["trace", "query", "{R3}"],
    },
    Case {
        name: "a trace of an experiment",
        files: &[],
        args: &["trace", "query", "{E}"],
    },
    Case {
        name: "a trace of an unknown run",
        files: &[],
        args: &[
            "trace",
            "query",
            "taktsim-core-0000000000000000000000000000000000000000000000000000000000000000",
        ],
    },
    Case {
        name: "store show of an unknown id",
        files: &[],
        args: &[
            "store",
            "show",
            "exp-0000000000000000000000000000000000000000000000000000000000000000",
        ],
    },
    Case {
        name: "store remove of an unknown id",
        files: &[],
        args: &[
            "store",
            "remove",
            "exp-0000000000000000000000000000000000000000000000000000000000000000",
        ],
    },
    Case {
        name: "what-if of an unknown id",
        files: &[],
        args: &[
            "what-if",
            "exp-0000000000000000000000000000000000000000000000000000000000000000",
            "{E2}",
        ],
    },
    Case {
        name: "store remove of a run of an experiment",
        files: &[],
        args: &["store", "remove", "{R1}"],
    },
    Case {
        name: "compare of an unknown id",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: &[
            "compare",
            "taktsim-core-0000000000000000000000000000000000000000000000000000000000000000",
            "week.csv",
            "--checks",
            "c.yaml",
        ],
    },
    Case {
        name: "a list of orders under another signal",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 30min}}\n"
                ),
            ),
            (
                "o.csv",
                "timestamp,entity,signal,value,unit\n2026-03-02T07:00:00+01:00,A-1,done,5,parts\n",
            ),
        ],
        args: &["compare", "{RO}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a list of orders under other names",
        files: &[
            (
                "c.yaml",
                checks!(
                    "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 30min}}\n"
                ),
            ),
            (
                "o.csv",
                "timestamp,entity,signal,value,unit\n2026-03-02T07:00:00+01:00,Order A-1,finished,5,parts\n",
            ),
        ],
        args: &["compare", "{RO}", "o.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a list of orders without a signal",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: order_completion(), data: {kind: events}, threshold: {absolute: 30min}}\n"
            ),
        )],
        args: &["compare", "{RO}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a relative threshold of a time in the run",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {relative: 5%}}\n"
            ),
        )],
        args: &["compare", "{RO}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a list of orders with an entity",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: order_completion(), data: {entity: Line 1, signal: finished, kind: events}, threshold: {absolute: 30min}}\n"
            ),
        )],
        args: &["compare", "{RO}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "a list of orders over two periods",
        files: &[(
            "c.yaml",
            "format: taktsim-checks/1\nperiods: {every: 1d, count: 2}\nchecks:\n  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 30min}}\n",
        )],
        args: &["compare", "{RO}", "week.csv", "--checks", "c.yaml"],
    },
    Case {
        name: "an order the model does not have",
        files: &[(
            "c.yaml",
            checks!(
                "  - {metric: \"order_completion()[order=A-7]\", data: {signal: finished, kind: events}, threshold: {absolute: 30min}}\n"
            ),
        )],
        args: &["compare", "{RO}", "week.csv", "--checks", "c.yaml"],
    },
];

/// The examples this test does not write in, each with why and how it was checked
/// instead: `(case, error type, reason)`. The case must still give the error.
const BY_HAND: &[(&str, &str, &str)] = &[
    (
        "a fit beside a list of orders",
        "checks.fit_orders",
        "the fix is a second checks file; the example is the `periods` of the one with `fit`",
    ),
    (
        "a fit of a model with a precision",
        "calibrate.precision",
        "the fix is to take `precision` out of the model; the example is the flag that then \
         says how many runs",
    ),
    (
        "a metric twice",
        "checks.duplicate",
        "the fix is to remove one of the two entries, so no value at `checks[1].metric` is \
         valid; the example says so in words",
    ),
    (
        "states of a throughput",
        "checks.not_allowed",
        "the fix is to leave `states` out; the example names the metric that has them, with a \
         component of the model (`metric: state_shares(cut)`), checked to load with its data \
         as `held`",
    ),
    (
        "ignored codes of a throughput",
        "checks.not_allowed",
        "as for `states`: the fix is to leave `ignore_codes` out",
    ),
    (
        "a report twice",
        "compare.repeated_report",
        "the fix is to remove one of the two rows; the example says so in words, and no \
         other timestamp would be measured data",
    ),
    (
        "a model without a start",
        "compare.no_start",
        "the example is the `experiment` of the run's model, a file this command does not \
         read; checked by hand to load and to run",
    ),
    (
        "a detected warm-up without traces",
        "run.no_traces_with_detected_warm_up",
        "the example is the model's `warm_up`, a file the error does not name; checked by hand \
         to run with `--no-traces`",
    ),
    (
        "stop costs without a count",
        "stop_costs.metric",
        "the example is a check more, which the list takes as it stands; the test of the same name in `taktsim-run` has it",
    ),
    (
        "stop costs without stops",
        "stop_costs.no_stops",
        "the same",
    ),
    (
        "stop costs with a reason for two kinds",
        "stop_costs.reason_twice",
        "the fix is to take the reason out of one of the two checks, as the example's list has it once",
    ),
    (
        "stop costs of data with a mistyped year",
        "stop_costs.far_row",
        "the fix is the year in the data; the example is the flag that says which day is meant, and the test of `taktsim-run` asks with it",
    ),
    (
        "stop costs of a line that works between days",
        "stop_costs.time_between_days",
        "the example names a calendar, which this model has not",
    ),
];

/// The loader's errors that have neither an example nor a fix, over the same models: a
/// change that makes one lose what it offers fails here. In each, `allowed` says what
/// is needed.
const NEITHER: &[&str] = &[
    // Which way brings a material to an Assembly, or a Source of its own for one, is the
    // modeller's: another edge or component, no value.
    "components/assembly-edge-that-brings-nothing.yaml: model.not_allowed",
    "components/assembly-line-without-supplier.yaml: model.not_allowed",
    "components/assembly-pair-not-the-only-way.yaml: model.not_allowed",
    "components/assembly-pair-with-a-condition.yaml: model.not_allowed",
    "components/assembly-pair-with-a-split.yaml: model.not_allowed",
    "components/assembly-part-on-a-way-back.yaml: model.not_allowed",
    "components/assembly-part-sent-back.yaml: model.not_allowed",
    "components/assembly-shared-by-rework.yaml: model.not_allowed",
    "components/assembly-shared-station.yaml: model.not_allowed",
    "components/assembly-supplier-of-another-material.yaml: model.not_allowed",
    "components/assembly-two-materials-over-one-edge.yaml: model.not_allowed",
    // The section it needs is missing.
    "components/assembly-without-products.yaml: model.not_allowed",
    // More than one value of the window would change: which is the modeller's.
    "components/calendar-planned-stop-window-outside.yaml: model.not_allowed",
    // Which of the two is meant is the modeller's to say.
    "components/equipment-in-two-keys.yaml: model.not_allowed",
    // A component no edge enters or leaves: only the modeller knows where it belongs.
    "components/flow-machine-not-entered.yaml: model.not_allowed",
    "components/flow-machine-not-left.yaml: model.not_allowed",
    "components/flow-sink-not-entered.yaml: model.not_allowed",
    "components/flow-source-not-left.yaml: model.not_allowed",
    // A shorter line, or another flow around it: which stations it has is the modeller's.
    "components/line-entered-in-the-middle.yaml: model.not_allowed",
    "components/line-main-part-of-another-supplier.yaml: model.not_allowed",
    "components/line-main-part-of-two.yaml: model.not_allowed",
    "components/line-none-possible.yaml: model.not_allowed",
    "components/line-one-station.yaml: model.too_few",
    "components/line-return-to-the-middle.yaml: model.not_allowed",
    "components/line-setup-from-a-buffer.yaml: model.not_allowed",
    "components/line-setup-over-a-source.yaml: model.not_allowed",
    "components/line-station-of-two-places.yaml: model.not_allowed",
    "components/line-station-twice.yaml: model.not_allowed",
    "components/line-stations-in-two-lines.yaml: model.not_allowed",
    "components/line-that-branches.yaml: model.not_allowed",
    "components/line-that-sends-back.yaml: model.not_allowed",
    "components/line-that-skips-a-station.yaml: model.not_allowed",
    "components/line-with-a-buffer.yaml: model.not_allowed",
    // No Source declares a variant to name.
    "components/machine-matrix-default-only.yaml: model.not_allowed",
    // Another id would be free, but the parts lists and stations name this one.
    "components/materials-id-of-a-product.yaml: model.not_allowed",
    // What the materials are would be made up.
    "components/materials-not-a-list.yaml: model.wrong_type",
    // Orders without a Source for them, a second one, or an endless experiment: what else
    // the line should be is the modeller's.
    "components/orders-second-source.yaml: model.not_allowed",
    "components/orders-steady-state.yaml: model.not_allowed",
    "components/orders-without-a-source.yaml: model.not_allowed",
    // Two lines that differ, or a sum over the limit: which count is meant is the
    // modeller's.
    "components/products-bom-material-twice.yaml: model.repeated",
    "components/products-bom-sum-too-large.yaml: model.not_allowed",
    // A variant that no Source declares, and no declared one is close: without its entry
    // the model loads and may say something else, so it is not offered.
    "components/products-bom-variant-unknown.yaml: model.unknown_value",
    // Two keys that exclude each other: which stays is the modeller's.
    "components/source-sequence-with-batch.yaml: model.not_allowed",
    "components/source-sequence-with-variants.yaml: model.not_allowed",
    // The same for a Split: its ways, its counts and the shares of its counts.
    "components/split-edge-of-another-material.yaml: model.not_allowed",
    "components/split-edge-that-brings-nothing.yaml: model.not_allowed",
    "components/split-gives-material-twice.yaml: model.repeated",
    "components/split-gives-nothing-for-declared-variants.yaml: model.not_allowed",
    "components/split-gives-sum-too-large.yaml: model.not_allowed",
    "components/split-gives-variant-unknown.yaml: model.unknown_value",
    // Two errors at one entry: with either one repaired the other still stands there.
    "components/split-loop-every-piece-back.yaml: model.not_allowed",
    "components/split-loop-every-piece-of-a-variant-back.yaml: model.not_allowed",
    // A mix needs two counts or more: the other one is the modeller's.
    "components/split-mix-count-twice.yaml: model.not_allowed",
    "components/split-mix-of-one.yaml: model.too_few",
    "components/split-mix-share-zero.yaml: model.not_allowed",
    // `qty` and `qty_mix` exclude each other.
    "components/split-mix-with-qty.yaml: model.not_allowed",
    // Another way for the pieces, or the sections a Split needs.
    "components/split-piece-sent-back.yaml: model.not_allowed",
    "components/split-pieces-meet-again.yaml: model.not_allowed",
    "components/split-two-materials-over-one-edge.yaml: model.not_allowed",
    "components/split-without-materials.yaml: model.not_allowed",
    // `stops` and `mtbf`, or two counts of one stop, exclude each other.
    "components/stops-beside-mtbf.yaml: model.not_allowed",
    "components/stops-every-two-counts.yaml: model.not_allowed",
    // Another id would be free, but no edge would name the component then.
    "model/component-case-clash.yaml: model.case_clash",
    "model/component-duplicate-id.yaml: model.duplicate_id",
    // A made-up component, which the flow does not name.
    "model/component-not-map.yaml: model.wrong_type",
    // `rework_to` names no component of the model, so a `rework_rate` beside it is
    // refused as well.
    "model/component-reference-unknown.yaml: model.not_allowed",
    // `mtbf` without `mttr`, and `mtbf` is refused as well.
    "model/component-several-errors.yaml: model.not_allowed",
    // A made-up list of components would not fit the flow.
    "model/components-empty.yaml: model.too_few",
    "model/components-missing.yaml: model.missing_field",
    "model/components-not-list.yaml: model.wrong_type",
    // No model there, and a whole one would be made up.
    "model/empty.yaml: model.empty",
    // As above: the component would have no edge.
    "model/include-case-clash-across-files.yaml: model.case_clash",
    "model/include-duplicate-id-across-files.yaml: model.duplicate_id",
    // No other file to include is known.
    "model/include-extension.yaml: model.include_path",
    "model/include-missing-file.yaml: model.io",
    "model/include-parent-directory.yaml: model.include_path",
    // The model has no calendar to name.
    "model/include-unknown-section.yaml: model.unknown_component",
    "model/not-a-mapping.yaml: model.wrong_type",
    "model/shifts-unhonoured.yaml: model.unknown_component",
    // Below, the text itself is not YAML as models use it: a value at a path does not
    // change that.
    "model/yaml-anchor-alias.yaml: model.alias",
    "model/yaml-anchor-alias.yaml: model.anchor",
    "model/yaml-duplicate-key.yaml: model.duplicate_key",
    "model/yaml-merge-key.yaml: model.merge_key",
    "model/yaml-non-string-key.yaml: model.non_string_key",
    "model/yaml-syntax.yaml: model.yaml",
    "model/yaml-too-deep.yaml: model.too_deep",
    "model/yaml-two-documents.yaml: model.multiple_documents",
    // An edge after one that takes every part, or a loop without an exit: which stays,
    // or where the exit is, is the modeller's.
    "routing/edge-after-unconditional.yaml: model.not_allowed",
    "routing/edge-after-unconditional.yaml: model.not_allowed",
    "routing/loop-no-exit.yaml: model.not_allowed",
    "routing/loop-two-return-targets.yaml: model.not_allowed",
    // Without the entry the shares no longer make 100 %.
    "routing/priority-mix-twice.yaml: model.not_allowed",
    "routing/priority-mix-zero-share.yaml: model.not_allowed",
    // As in a parts list: no declared variant is close.
    "routing/variant-time-unknown.yaml: model.not_allowed",
    // Needs an Inspection in the flow; without the condition the next edge is never used.
    "routing/when-quality-without-inspection.yaml: model.not_allowed",
    "routing/when-reworks-without-inspection.yaml: model.not_allowed",
];

/// The error types the command-level cases must reach, each with an example checked:
/// a case that stops giving its error fails here rather than passing unchecked.
const REACHED: &[&str] = &[
    "args.invalid_value",
    "args.metric_without_other",
    "args.missing_argument",
    "args.missing_command",
    "args.nothing_asked",
    "args.repeated",
    "args.unknown_argument",
    "args.unknown_command",
    "args.unknown_schema",
    "calibrate.budget_too_small",
    "calibrate.data_quality",
    "calibrate.no_fit",
    "calibrate.out",
    "calibrate.quiet_periods",
    "calibrate.recorded",
    "calibrate.too_few_seeds",
    "calibrate.warm_up_detected",
    "check_data.no_start",
    "checks.bare_share",
    "checks.duplicate",
    "checks.fit_periods",
    "checks.fit_quality",
    "checks.fit_value",
    "checks.fit_within",
    "checks.metric_syntax",
    "checks.missing_field",
    "checks.not_accepted",
    "checks.not_allowed",
    "checks.not_comparable",
    "checks.periods",
    "checks.unknown_calendar",
    "checks.unknown_component",
    "checks.unknown_field",
    "checks.unknown_state",
    "checks.unsupported_format",
    "compare.no_order_in_data",
    "compare.unit_mismatch",
    "compare.unmapped_state",
    "explain.metric_rows",
    "explain.no_direction",
    "explain.other_version",
    "observations.field_count",
    "observations.header",
    "observations.missing_column",
    "observations.name",
    "observations.timestamp",
    "observations.unit",
    "observations.unknown_column",
    "observations.value",
    "run.budget_too_large",
    "run.budget_too_small",
    "run.duplicate_seed",
    "run.no_budget",
    "run.no_seed",
    "run.seed_list_with_precision",
    "run.seed_out_of_range",
    "stop_costs.day",
    "stop_costs.drawn",
    "stop_costs.metric",
    "stop_costs.no_day",
    "stop_costs.no_start",
    "stop_costs.one_seed",
    "stop_costs.recorded",
    "stop_costs.several_days",
    "stop_costs.without",
    "store.run_in_experiment",
    "store.unknown_id",
    "sweep.settings",
    "sweep.syntax",
    "trace.cursor",
    "trace.filter",
    "trace.not_kept",
    "what_if.metric_syntax",
    "what_if.target_rows",
    "what_if.target_syntax",
    "what_if.target_unit",
    "what_if.unknown_metric",
];

/// Whether `file` is named as a YAML file.
fn is_yaml(file: &str) -> bool {
    Path::new(file)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("yaml"))
}

/// Every file of a corpus directory, with its subdirectories, below `name` in `dir`.
#[allow(clippy::unwrap_used)] // Test helper.
fn copy_corpus(from: &Path, dir: &Path, name: &str) -> Vec<String> {
    let mut models = Vec::new();
    let to = dir.join(name);
    std::fs::create_dir_all(&to).unwrap();
    let mut entries: Vec<_> = std::fs::read_dir(from)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for entry in entries {
        let file = entry.file_name().unwrap().to_string_lossy().into_owned();
        if entry.is_dir() {
            copy_corpus(&entry, dir, &format!("{name}/{file}"));
        } else {
            std::fs::copy(&entry, to.join(&file)).unwrap();
            if is_yaml(&file) {
                models.push(format!("{name}/{file}"));
            }
        }
    }
    models
}

/// Whether an error type is the model loader's: `model.*`, and `set.*`, which the
/// loader gives for an override.
fn of_the_loader(type_name: &str) -> bool {
    type_name.starts_with("model.") || type_name.starts_with("set.")
}

/// What checking the examples found.
struct Found {
    /// One line per example refused.
    wrong: Vec<String>,
    /// The error types whose examples were checked.
    checked: BTreeSet<String>,
    /// How many examples and fixes were checked.
    count: usize,
    /// The errors with neither.
    neither: BTreeSet<String>,
}

/// Runs each of `runs` and checks the example of every error of the types `include`
/// takes.
fn check_all(dir: &Dir, runs: &[(String, Vec<String>)], include: impl Fn(&str) -> bool) -> Found {
    let mut found = Found {
        wrong: Vec::new(),
        checked: BTreeSet::new(),
        count: 0,
        neither: BTreeSet::new(),
    };
    for (name, args) in runs {
        if let Some(case) = CASES.iter().find(|c| c.name == name) {
            for (file, text) in case.files {
                dir.write(file, text);
            }
        }
        let mut with_format: Vec<&str> = args.iter().map(String::as_str).collect();
        with_format.extend(["--format", "json"]);
        let before = errors(&dir.taktsim(&with_format));
        for (case, type_name, _) in BY_HAND.iter().filter(|(case, ..)| case == name) {
            assert!(
                before.iter().any(|l| l.type_name == *type_name),
                "{case} no longer gives {type_name}: {before:?}"
            );
        }
        for line in &before {
            let by_hand = BY_HAND
                .iter()
                .any(|(case, type_name, _)| case == name && *type_name == line.type_name);
            if line.example.is_none() && line.fix.is_empty() && include(&line.type_name) {
                found
                    .neither
                    .insert(format!("{name}: {} at {}", line.type_name, line.path));
                continue;
            }
            if line.example.is_none() && line.fix.is_empty() || by_hand || !include(&line.type_name)
            {
                continue;
            }
            found.count += 1;
            found.checked.insert(line.type_name.clone());
            if let Some(why) = check(dir, args, &before, line) {
                found.wrong.push(format!(
                    "{name}: {} at {}, example {:?}, fix {:?}: {why}",
                    line.type_name, line.path, line.example, line.fix
                ));
            }
        }
    }
    found
}

/// The cases, with the stored ids in place of their placeholders.
fn case_runs(dir: &Dir) -> Vec<(String, Vec<String>)> {
    let ids = setup(dir);
    let sweep = metric_sweep(dir, &ids["{R1}"]);
    CASES
        .iter()
        .map(|case| {
            let args = case
                .args
                .iter()
                .map(|arg| {
                    ids.iter()
                        .fold((*arg).to_owned(), |arg, (key, id)| arg.replace(key, id))
                })
                .collect();
            (case.name.to_owned(), args)
        })
        .chain(sweep)
        .collect()
}

/// A check of each KPI, written right but for the components of its metric.
const SWEPT: &[(&str, &str)] = &[
    (
        "throughput",
        "data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}",
    ),
    (
        "lead_time",
        "data: {entity: Line 1, signal: lead, kind: events}, threshold: {relative: 5%}",
    ),
    (
        "wip",
        "data: {entity: B, signal: wip, kind: held}, threshold: {relative: 5%}",
    ),
    (
        "state_shares",
        "data: {entity: W, signal: st, kind: held}, states: {\"1\": busy, \"2\": idle, \"3\": blocked}, threshold: {absolute: 2%}",
    ),
    (
        "oee",
        "data: {entity: W, signal: oee, kind: reported, interval: 15min, stamped: end}, threshold: {absolute: 2%}",
    ),
    (
        "setup_share",
        "data: {entity: W, signal: setup, kind: reported, interval: 15min, stamped: end}, threshold: {absolute: 2%}",
    ),
];

/// The components a swept metric is written with: misspelt, each of the model's, and
/// pairs.
const SWEPT_ARGUMENTS: &[&str] = &[
    "wled",
    "source",
    "cut",
    "buffer",
    "weld",
    "sink",
    "source, weld",
    "weld, source",
    "buffer, cut",
    "sink, weld",
    "source, sink",
];

/// An example of a checks file that depends on the rest of its entry (the metric's
/// example on the check's `states`, its kind, its threshold) is only checked in the
/// entries a case writes. This writes one entry of each KPI with each of
/// [`SWEPT_ARGUMENTS`], so every metric error is met beside every kind of entry.
fn metric_sweep(dir: &Dir, run: &str) -> Vec<(String, Vec<String>)> {
    let mut runs = Vec::new();
    for (kpi, rest) in SWEPT {
        for (n, arguments) in SWEPT_ARGUMENTS.iter().enumerate() {
            let file = format!("sweep-{kpi}-{n}.yaml");
            dir.write(
                &file,
                &format!(
                    "format: taktsim-checks/1\nchecks:\n  - {{metric: \"{kpi}({arguments})\", {rest}}}\n"
                ),
            );
            runs.push((
                format!("{kpi}({arguments})"),
                ["compare", run, "week.csv", "--checks", &file]
                    .map(str::to_owned)
                    .to_vec(),
            ));
        }
    }
    runs
}

/// The example of an id the store does not hold is an id the command it is offered for
/// takes, whichever id sorts first (issue #181, finding 36). Each store here holds only
/// ids its command refuses, so an offer of any held id is caught, in whatever order the
/// ids' hashes put them: there must be no example, and `allowed` says what is needed.
/// The cases of [`CASES`] check the same in a store that holds ids of every kind.
#[test]
#[allow(clippy::unwrap_used)] // Test helper.
fn an_unknown_id_is_offered_only_an_id_its_command_takes() {
    let dir = Dir::new();
    setup(&dir);
    let checks = checks!(
        "  - {metric: throughput(sink), data: {entity: Line 1, signal: good, kind: events}, threshold: {relative: 5%}}\n"
    );
    dir.write("c.yaml", checks);
    let fill = |store: &str, args: &[&str]| {
        let mut all = args.to_vec();
        all.extend(["--store", store, "--format", "json"]);
        let outcome = dir.taktsim(&all);
        assert_eq!(outcome.code, 0, "{all:?}: {}", outcome.stderr);
    };
    // `compare` refuses a run or an experiment whose model has no `experiment.start`.
    fill("no-start", &["run", "nostart.yaml", "--seed", "1"]);
    fill("no-start", &["run", "nostart.yaml", "--seed", "1..2"]);
    // `trace query` refuses a run without its trace, and any experiment.
    fill(
        "no-trace",
        &["run", "line.yaml", "--seed", "1..2", "--no-traces"],
    );
    fill(
        "no-trace",
        &["run", "line.yaml", "--seed", "3", "--no-traces"],
    );
    let unknown_experiment = "exp-2222222222222222222222222222222222222222222222222222222222222222";
    let unknown_run =
        "taktsim-core-2222222222222222222222222222222222222222222222222222222222222222";
    let cases: [(&str, Vec<&str>); 3] = [
        (
            "no-start",
            vec![
                "compare",
                unknown_experiment,
                "week.csv",
                "--checks",
                "c.yaml",
            ],
        ),
        (
            "no-start",
            vec!["compare", unknown_run, "week.csv", "--checks", "c.yaml"],
        ),
        ("no-trace", vec!["trace", "query", unknown_run]),
    ];
    for (store, args) in cases {
        let mut all = args.clone();
        all.extend(["--store", store, "--format", "json"]);
        let refused = errors(&dir.taktsim(&all));
        let line = refused
            .iter()
            .find(|l| l.type_name == "store.unknown_id")
            .unwrap_or_else(|| panic!("{all:?}: {refused:?}"));
        assert_eq!(
            line.example, None,
            "{all:?} offers an id that the command refuses"
        );
    }
}

/// Every example of a command's own errors, from the arguments to the checks file,
/// the observations, the store, `what-if` and `trace query`, is accepted where it
/// points (issue #181, finding 36).
#[test]
fn every_command_error_example_is_accepted_where_it_points() {
    let dir = Dir::new();
    let runs = case_runs(&dir);
    let found = check_all(&dir, &runs, |t| !of_the_loader(t));
    assert!(
        found.wrong.is_empty(),
        "{} of {} examples refused:\n{}",
        found.wrong.len(),
        found.count,
        found.wrong.join("\n")
    );
    let reached: BTreeSet<String> = REACHED.iter().map(|t| (*t).to_owned()).collect();
    assert_eq!(
        found.checked, reached,
        "the error types whose examples were checked"
    );
}

/// The same for the model loader's errors, over every malformed model of the model and
/// component crates and the overrides above.
///
/// 85 of these examples were refused where they point before the loader tried each one
/// on the model (issue #181, finding 36; ADR-0052 §3).
#[test]
fn every_model_error_example_is_accepted_where_it_points() {
    let dir = Dir::new();
    let mut runs = case_runs(&dir);
    for (from, name) in [
        (
            repo(&["crates", "taktsim-model", "tests", "data", "malformed"]),
            "model",
        ),
        (
            repo(&["crates", "taktsim-components", "tests", "data", "malformed"]),
            "components",
        ),
        (
            repo(&[
                "crates",
                "taktsim-components",
                "tests",
                "data",
                "routing_malformed",
            ]),
            "routing",
        ),
    ] {
        for model in copy_corpus(&from, dir.path(), name) {
            runs.push((model.clone(), vec!["validate".to_owned(), model]));
        }
    }
    let found = check_all(&dir, &runs, of_the_loader);
    assert!(
        found.wrong.is_empty(),
        "{} of {} examples refused:\n{}",
        found.wrong.len(),
        found.count,
        found.wrong.join("\n")
    );
    let neither: Vec<&str> = found
        .neither
        .iter()
        .map(|line| line.split_once(" at ").map_or(line.as_str(), |(e, _)| e))
        .collect();
    assert_eq!(neither, NEITHER, "errors with neither an example nor a fix");
}
