//! `--set <PATH>=<VALUE>`: one value of a model changed without a second file
//! (ADR-0038 §7).
//!
//! An override names a value by a path whose first segment is `model`, `experiment` or
//! `components`; after `components` comes a component's id, then its keys, and after a
//! station's `stops` the name of a kind of stop (ADR-0067 §1). The value is
//! one YAML node in flow style. Overrides apply to each file's parsed tree before that
//! file is decoded, so every rule of the loader applies to the new version, and the same
//! edit in the file gives the same model hash.

use std::fmt;

use crate::error::{FieldPath, LoadError, LoadErrorKind, LoadErrors, Remedy, Segment};
use crate::syntax::{self, Entry, Format, Node, Value};

/// Sections of the model that are its shape: a second file is clearer (ADR-0038 §7).
const NOT_SETTABLE: [&str; 5] = ["format", "include", "flow", "control", "observe"];

/// The list of a component whose entries a path names by one of their keys.
const NAMED_LIST: (&str, &str) = ("stops", "stop");

/// Sections an override can start with.
const SETTABLE: [&str; 3] = ["model", "experiment", "components"];

/// What is wrong with an override (`set.*`, ADR-0038 §12).
///
/// ```
/// use taktsim_model::OverrideProblem;
///
/// let problem = OverrideProblem::NotSettable { path: "flow".into() };
/// assert_eq!(problem.name(), "set.not_settable");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OverrideProblem {
    /// No `=`, an empty path, a malformed segment, or a value that is not one YAML
    /// node in flow style.
    #[error("`{found}` is not an override: {reason}")]
    Syntax {
        /// The text, or the part of it at fault.
        found: String,
        /// What is wrong.
        reason: String,
    },
    /// A path to the model's shape, or to a component's `id` or `type`.
    #[error("`{path}` cannot be set: it is the shape of the model; edit the file instead")]
    NotSettable {
        /// The path.
        path: String,
    },
    /// No component with this id in the model file or its includes.
    #[error("there is no component `{id}` in the model or its includes")]
    UnknownComponent {
        /// The id named.
        id: String,
        /// The ids in the model, in order.
        ids: Vec<String>,
    },
    /// The id is written twice (ignoring case): the override would have to guess.
    #[error("the component id `{id}` is written more than once; the override applies to neither")]
    AmbiguousComponent {
        /// The id named.
        id: String,
    },
    /// A key on the way to the value is absent, and only the last key can be added.
    #[error("`{at}` has no key `{key}`; set the whole mapping instead")]
    NoSuchKey {
        /// The absent key.
        key: String,
        /// Where it was looked for.
        at: String,
        /// The keys there.
        keys: Vec<String>,
        /// The path of the whole mapping to set, with an example value.
        fix: String,
    },
    /// No entry of this name in a list whose entries a path names: a station's `stops`.
    #[error("the model has no `{path}`")]
    NoSuchEntry {
        /// The entry's path.
        path: String,
        /// The names there, in order.
        names: Vec<String>,
        /// The same override of an entry that is there.
        fix: String,
    },
    /// The path goes through a value that is not a mapping.
    #[error("`{at}` is not a mapping, so it has no key `{key}`")]
    NotAMapping {
        /// The key asked for.
        key: String,
        /// The value's path.
        at: String,
        /// What it is.
        found: String,
    },
    /// Two overrides of one path, or of a path and a key below it; or `--horizon` with
    /// an override of `experiment.horizon`.
    #[error("`{path}` overlaps {other}")]
    Overlap {
        /// This override's path.
        path: String,
        /// What it overlaps, e.g. `--set[0]` or `--horizon`.
        other: String,
    },
}

impl OverrideProblem {
    /// The error's stable word in the `set.*` namespace (ADR-0038 §12).
    ///
    /// ```
    /// use taktsim_model::OverrideProblem;
    ///
    /// let problem = OverrideProblem::Overlap { path: "a".into(), other: "--horizon".into() };
    /// assert_eq!(problem.name(), "set.overlap");
    /// ```
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Syntax { .. } => "set.syntax",
            Self::NotSettable { .. } => "set.not_settable",
            Self::UnknownComponent { .. } => "set.unknown_component",
            Self::AmbiguousComponent { .. } => "set.ambiguous_component",
            Self::NoSuchKey { .. } | Self::NoSuchEntry { .. } => "set.no_such_key",
            Self::NotAMapping { .. } => "set.not_a_mapping",
            Self::Overlap { .. } => "set.overlap",
        }
    }

    /// What was found, as text.
    ///
    /// ```
    /// use taktsim_model::OverrideProblem;
    ///
    /// let problem = OverrideProblem::AmbiguousComponent { id: "weld".into() };
    /// assert_eq!(problem.found().as_deref(), Some("weld"));
    /// ```
    #[must_use]
    pub fn found(&self) -> Option<String> {
        Some(match self {
            Self::Syntax { found, .. } | Self::NotAMapping { found, .. } => found.clone(),
            Self::NotSettable { path }
            | Self::Overlap { path, .. }
            | Self::NoSuchEntry { path, .. } => path.clone(),
            Self::UnknownComponent { id, .. } | Self::AmbiguousComponent { id } => id.clone(),
            Self::NoSuchKey { key, .. } => key.clone(),
        })
    }

    /// What is allowed, as text.
    ///
    /// ```
    /// use taktsim_model::OverrideProblem;
    ///
    /// let problem = OverrideProblem::UnknownComponent { id: "x".into(), ids: vec!["a".into(), "b".into()] };
    /// assert_eq!(problem.allowed().as_deref(), Some("a, b"));
    /// ```
    #[must_use]
    pub fn allowed(&self) -> Option<String> {
        Some(match self {
            Self::Syntax { .. } => "<PATH>=<VALUE>: a path starting with model, experiment or \
                                    components, then one YAML node in flow style, such as \
                                    components.buffer.capacity=40 parts"
                .to_owned(),
            Self::NotSettable { .. } => "a path under model, experiment or components.<id>, \
                                         other than a component's id or type"
                .to_owned(),
            Self::UnknownComponent { ids, .. } => ids.join(", "),
            Self::AmbiguousComponent { .. } => "an id written once in the model".to_owned(),
            Self::NoSuchKey { keys, .. } | Self::NoSuchEntry { names: keys, .. } => {
                if keys.is_empty() {
                    "no keys here".to_owned()
                } else {
                    keys.join(", ")
                }
            }
            Self::NotAMapping { .. } => "a path through mappings only".to_owned(),
            Self::Overlap { .. } => {
                "each path once, and no path below another: leave one of the two out".to_owned()
            }
        })
    }

    /// One valid value.
    ///
    /// ```
    /// use taktsim_model::OverrideProblem;
    ///
    /// let problem = OverrideProblem::NotSettable { path: "flow".into() };
    /// assert_eq!(problem.example().as_deref(), Some("components.buffer.capacity=40 parts"));
    /// ```
    #[must_use]
    pub fn example(&self) -> Option<String> {
        Some(match self {
            Self::Syntax { .. } | Self::NotSettable { .. } | Self::Overlap { .. } => {
                "components.buffer.capacity=40 parts".to_owned()
            }
            Self::UnknownComponent { ids, .. } => format!(
                "components.{}.<key>=<value>",
                ids.first().map_or("buffer", String::as_str)
            ),
            Self::AmbiguousComponent { id } => format!("{id}-2"),
            Self::NoSuchKey { fix, .. } | Self::NoSuchEntry { fix, .. } => fix.clone(),
            Self::NotAMapping { at, .. } => format!("{at}=<value>"),
        })
    }
}

/// A path segment as written: a key, or a component's id after `components`.
pub(crate) fn path_text(segments: &[String]) -> String {
    let mut out = String::new();
    for (i, segment) in segments.iter().enumerate() {
        if is_plain_segment(segment) {
            if i > 0 {
                out.push('.');
            }
            out.push_str(segment);
        } else {
            out.push('[');
            out.push_str(&crate::json::Json::String(segment.clone()).to_string());
            out.push(']');
        }
    }
    out
}

/// Whether a segment is written without brackets: letters, digits, `_` and single `-`
/// between them, starting with a letter or `_` (the form of an id, ADR-0020 §6).
pub(crate) fn is_plain_segment(text: &str) -> bool {
    let mut previous_dash = true;
    let mut chars = text.chars();
    let starts = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    starts
        && text.chars().all(|c| {
            let ok = c.is_ascii_alphanumeric() || c == '_' || (c == '-' && !previous_dash);
            previous_dash = c == '-';
            ok
        })
        && !text.ends_with('-')
}

/// One override, parsed: `--set <PATH>=<VALUE>` (ADR-0038 §7).
///
/// ```
/// use taktsim_model::Override;
///
/// let set = Override::parse(0, "components.buffer.capacity=40 parts")?;
/// assert_eq!(set.segments(), ["components", "buffer", "capacity"]);
/// assert_eq!(set.path(), "components.buffer.capacity");
/// assert_eq!(set.index(), 0);
/// # Ok::<(), taktsim_model::LoadError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Override {
    index: usize,
    segments: Vec<String>,
    value: Node,
    value_text: String,
}

impl Override {
    /// Parses the override at position `index` among those given (`--set[index]`).
    /// Expression keys under `experiment.precision` are made canonical (ADR-0015 §5).
    ///
    /// # Errors
    ///
    /// `set.syntax` or `set.not_settable`, at `--set[index]`.
    ///
    /// ```
    /// use taktsim_model::Override;
    ///
    /// assert!(Override::parse(0, "experiment.horizon").is_err());
    /// assert!(Override::parse(0, "flow=[[a, b]]").is_err());
    /// let set = Override::parse(1, r#"experiment.precision["throughput( sink )"]=2%"#)?;
    /// assert_eq!(set.path(), r#"experiment.precision["throughput(sink)"]"#);
    /// # Ok::<(), taktsim_model::LoadError>(())
    /// ```
    pub fn parse(index: usize, text: &str) -> Result<Self, LoadError> {
        let fail = |problem| override_error(index, problem);
        let (mut segments, value_text) = split(text).map_err(fail)?;
        let first = segments.first().map_or("", String::as_str);
        if NOT_SETTABLE.contains(&first) {
            return Err(fail(OverrideProblem::NotSettable {
                path: path_text(&segments),
            }));
        }
        if !SETTABLE.contains(&first) {
            return Err(fail(OverrideProblem::Syntax {
                found: first.to_owned(),
                reason: "a path starts with model, experiment or components".to_owned(),
            }));
        }
        if first == "components" {
            match segments.get(2).map(String::as_str) {
                None if segments.len() == 1 => {
                    return Err(fail(OverrideProblem::Syntax {
                        found: path_text(&segments),
                        reason: "after components comes a component's id, then its key".to_owned(),
                    }));
                }
                None | Some("id" | "type") => {
                    return Err(fail(OverrideProblem::NotSettable {
                        path: path_text(&segments),
                    }));
                }
                Some(_) => {}
            }
        }
        if segments.len() >= 3
            && segments[0] == "experiment"
            && segments[1] == "precision"
            && let Ok(expr) = crate::expr::parse(&segments[2])
        {
            segments[2] = expr.to_string();
        }
        let value = parse_value(value_text).map_err(fail)?;
        Ok(Self {
            index,
            segments,
            value,
            value_text: value_text.to_owned(),
        })
    }

    /// Its position among the overrides given: the `i` of `--set[i]`.
    ///
    /// ```
    /// let set = taktsim_model::Override::parse(3, "model.name=b")?;
    /// assert_eq!(set.index(), 3);
    /// # Ok::<(), taktsim_model::LoadError>(())
    /// ```
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// The path's segments: a section, then keys (after `components`, an id first).
    ///
    /// ```
    /// let set = taktsim_model::Override::parse(0, "experiment.horizon=10h")?;
    /// assert_eq!(set.segments(), ["experiment", "horizon"]);
    /// # Ok::<(), taktsim_model::LoadError>(())
    /// ```
    #[must_use]
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// The path as text, in the form `--set` reads.
    ///
    /// ```
    /// let set = taktsim_model::Override::parse(0, r#"components["weld-1"].cycle_time=40s"#)?;
    /// assert_eq!(set.path(), "components.weld-1.cycle_time");
    /// # Ok::<(), taktsim_model::LoadError>(())
    /// ```
    #[must_use]
    pub fn path(&self) -> String {
        path_text(&self.segments)
    }

    /// The value as written.
    pub(crate) fn value_text(&self) -> &str {
        &self.value_text
    }

    /// Whether this override and the path `segments` overlap: one is the other, or lies
    /// below it. Component ids compare ignoring case.
    ///
    /// ```
    /// let set = taktsim_model::Override::parse(0, "experiment={type: terminating, horizon: 1h}")?;
    /// assert!(set.overlaps(&["experiment", "horizon"]));
    /// assert!(!set.overlaps(&["model", "name"]));
    /// # Ok::<(), taktsim_model::LoadError>(())
    /// ```
    #[must_use]
    pub fn overlaps<S: AsRef<str>>(&self, segments: &[S]) -> bool {
        let n = self.segments.len().min(segments.len());
        self.segments[..n]
            .iter()
            .zip(&segments[..n])
            .enumerate()
            .all(|(i, (a, b))| {
                if i == 1 && self.segments[0] == "components" {
                    a.eq_ignore_ascii_case(b.as_ref())
                } else {
                    a == b.as_ref()
                }
            })
    }

    /// The component id an override of `components.<id>.…` names.
    fn component(&self) -> Option<&str> {
        (self.segments[0] == "components").then(|| self.segments[1].as_str())
    }

    /// The keys below the component (or below the root, for `model` and `experiment`).
    fn keys(&self) -> &[String] {
        if self.component().is_some() {
            &self.segments[2..]
        } else {
            &self.segments
        }
    }
}

/// Parses every override in order, then refuses overlaps (`set.overlap`).
///
/// # Errors
///
/// Every `set.*` error found, each at its `--set[i]`.
///
/// ```
/// use taktsim_model::parse_overrides;
///
/// let sets = parse_overrides(&["model.name=b", "experiment.horizon=1h"])?;
/// assert_eq!(sets.len(), 2);
/// let errors = parse_overrides(&["experiment.horizon=1h", "experiment={type: terminating, horizon: 2h}"]).unwrap_err();
/// assert_eq!(errors.first().kind().name(), "set.overlap");
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
pub fn parse_overrides<S: AsRef<str>>(texts: &[S]) -> Result<Vec<Override>, LoadErrors> {
    let mut errors = Vec::new();
    let mut parsed: Vec<Override> = Vec::new();
    for (index, text) in texts.iter().enumerate() {
        match Override::parse(index, text.as_ref()) {
            Ok(set) => {
                if let Some(earlier) = parsed.iter().find(|p| p.overlaps(set.segments())) {
                    errors.push(override_error(
                        index,
                        OverrideProblem::Overlap {
                            path: set.path(),
                            other: format!("--set[{}] ({})", earlier.index, earlier.path()),
                        },
                    ));
                } else {
                    parsed.push(set);
                }
            }
            Err(error) => errors.push(error),
        }
    }
    // An example that fits any model, whatever the other overrides set.
    let example = ["model.name=line-b", "model.seed=42", "model.time_unit=s"]
        .into_iter()
        .find(|text| {
            Override::parse(0, text)
                .is_ok_and(|set| !parsed.iter().any(|p| p.overlaps(set.segments())))
        });
    for error in &mut errors {
        error.set_remedy(match (error.kind().name(), example) {
            ("set.overlap", _) | (_, None) => Remedy::Nothing,
            (_, Some(text)) => Remedy::Example(text.to_owned()),
        });
    }
    LoadErrors::from_vec(errors).map_or(Ok(parsed), Err)
}

/// A `set.*` error at `--set[index]`.
fn override_error(index: usize, problem: OverrideProblem) -> LoadError {
    LoadError::new(
        None,
        None,
        FieldPath::default(),
        LoadErrorKind::Override { index, problem },
    )
}

/// The path segments and the value text: the path ends at the first `=` outside
/// brackets.
fn split(text: &str) -> Result<(Vec<String>, &str), OverrideProblem> {
    let syntax = |found: &str, reason: &str| OverrideProblem::Syntax {
        found: found.to_owned(),
        reason: reason.to_owned(),
    };
    let mut segments = Vec::new();
    let mut rest = text;
    let mut expect_segment = true;
    loop {
        if let Some(after) = rest.strip_prefix('=') {
            if expect_segment || segments.is_empty() {
                return Err(syntax(text, "the path is empty or ends with `.`"));
            }
            return Ok((segments, after));
        }
        if let Some(after) = rest.strip_prefix('[') {
            let (key, after) = bracketed(after).ok_or_else(|| {
                syntax(
                    rest,
                    "a key in brackets is a quoted string, such as [\"throughput(sink)\"]",
                )
            })?;
            segments.push(key);
            rest = after;
            expect_segment = false;
            continue;
        }
        if !expect_segment {
            match rest.strip_prefix('.') {
                Some(after) => {
                    rest = after;
                    expect_segment = true;
                    continue;
                }
                None if rest.is_empty() => {
                    return Err(syntax(text, "no `=`: write <PATH>=<VALUE>"));
                }
                None => return Err(syntax(rest, "expected `.`, `[` or `=` after a key")),
            }
        }
        let end = rest.find(['.', '[', '=']).unwrap_or(rest.len());
        let segment = &rest[..end];
        if segment.is_empty() {
            return Err(syntax(text, "an empty segment"));
        }
        if !segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(syntax(
                segment,
                "a key without brackets has letters, digits, `_` and `-` only; write others as [\"key\"]",
            ));
        }
        segments.push(segment.to_owned());
        rest = &rest[end..];
        expect_segment = false;
        if rest.is_empty() {
            return Err(syntax(text, "no `=`: write <PATH>=<VALUE>"));
        }
    }
}

/// A JSON string followed by `]`: the key, and the text after the bracket.
fn bracketed(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?;
    let mut escaped = false;
    for (i, c) in body.char_indices() {
        match (escaped, c) {
            (true, _) => escaped = false,
            (false, '\\') => escaped = true,
            (false, '"') => {
                let quoted = &text[..i + 2];
                let after = text[i + 2..].strip_prefix(']')?;
                let node = syntax::parse(quoted, Format::Json).ok()?;
                return match node.value() {
                    Value::Str(key) => Some((key.clone(), after)),
                    Value::Null
                    | Value::Bool(_)
                    | Value::Int(_)
                    | Value::Float(_)
                    | Value::List(_)
                    | Value::Map(_) => None,
                };
            }
            (false, _) => {}
        }
    }
    None
}

/// One YAML node in flow style: a scalar, a flow mapping or a flow sequence.
fn parse_value(text: &str) -> Result<Node, OverrideProblem> {
    let syntax = |reason: String| OverrideProblem::Syntax {
        found: text.to_owned(),
        reason,
    };
    if text.contains(['\n', '\r']) {
        return Err(syntax("the value is one line".to_owned()));
    }
    let node = syntax::parse(text, Format::Yaml).map_err(|errors| {
        let reason = errors
            .first()
            .map_or_else(|| "not YAML".to_owned(), |e| e.kind.to_string());
        syntax(format!("the value is not one YAML node: {reason}"))
    })?;
    let flow = match node.value() {
        Value::List(_) => text.trim_start().starts_with('['),
        Value::Map(_) => text.trim_start().starts_with('{'),
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => true,
    };
    if flow {
        Ok(node)
    } else {
        Err(syntax(
            "a mapping or a list is written in flow style, such as {dist: exponential, mean: 12.5s}"
                .to_owned(),
        ))
    }
}

/// Where an applied override's value now stands: errors at or below this path, in this
/// file, are the override's.
#[derive(Debug, Clone)]
pub(crate) struct Applied {
    pub(crate) index: usize,
    pub(crate) file: Option<String>,
    pub(crate) path: FieldPath,
}

/// The state of the overrides during one load.
#[derive(Debug)]
pub(crate) struct Pending<'a> {
    overrides: &'a [Override],
    /// For each override of a component: whether a file held its id.
    found: Vec<bool>,
    pub(crate) applied: Vec<Applied>,
    /// The component ids of every file read, in order, for `set.unknown_component`.
    ids: Vec<String>,
}

impl<'a> Pending<'a> {
    pub(crate) fn new(overrides: &'a [Override]) -> Self {
        Self {
            overrides,
            found: vec![false; overrides.len()],
            applied: Vec::new(),
            ids: Vec::new(),
        }
    }

    /// Applies to the tree of the model file (`main`) or of an include every override
    /// that belongs there; returns the errors.
    pub(crate) fn apply(
        &mut self,
        root: &mut Node,
        file: Option<&str>,
        main: bool,
    ) -> Vec<LoadError> {
        let mut errors = Vec::new();
        let ids = component_ids(root);
        self.ids.extend(ids.iter().map(|(_, id)| id.clone()));
        for (slot, set) in self.overrides.iter().enumerate() {
            let place = match set.component() {
                None if main => Target::Root,
                None => continue,
                Some(id) => {
                    let matches: Vec<usize> = ids
                        .iter()
                        .filter(|(_, other)| other.eq_ignore_ascii_case(id))
                        .map(|(position, _)| *position)
                        .collect();
                    match (matches.as_slice(), self.found[slot]) {
                        ([], _) => continue,
                        ([position], false) => Target::Component(*position),
                        _ => {
                            self.found[slot] = true;
                            errors.push(override_error(
                                set.index,
                                OverrideProblem::AmbiguousComponent { id: id.to_owned() },
                            ));
                            continue;
                        }
                    }
                }
            };
            if let Target::Component(_) = place {
                self.found[slot] = true;
            }
            match set_in(root, place, set) {
                Ok(path) => self.applied.push(Applied {
                    index: set.index,
                    file: file.map(str::to_owned),
                    path,
                }),
                Err(problem) => errors.push(override_error(set.index, problem)),
            }
        }
        errors
    }

    /// `model.stop_not_drawn` for every override of a value of stops that `recorded` keeps
    /// from being drawn: it would change nothing (ADR-0077 §1). Who ends a stop, and whether
    /// it is planned, is read of a recorded one too.
    pub(crate) fn stops_not_drawn(&self, recorded: &[crate::recorded::Recorded]) -> Vec<LoadError> {
        let not_drawn = |set: &Override| -> Option<String> {
            let id = set.component()?;
            let mut of_it = recorded
                .iter()
                .filter(|entry| entry.at().id().eq_ignore_ascii_case(id))
                .peekable();
            let at = of_it.peek()?.at().id().to_owned();
            let keys: Vec<&str> = set.keys().iter().map(String::as_str).collect();
            let drawn: Vec<&str> = of_it
                .filter(|entry| entry.is_drawn())
                .filter_map(crate::recorded::Recorded::stop)
                .collect();
            let without_effect = match keys.as_slice() {
                ["mtbf" | "mttr", ..] => true,
                ["stops"] => drawn.is_empty(),
                ["stops", kind, "every" | "duration", ..] => !drawn.contains(kind),
                _ => false,
            };
            without_effect.then_some(at)
        };
        let sets = self.applied.iter().filter_map(|applied| {
            let set = self
                .overrides
                .iter()
                .find(|set| set.index == applied.index)?;
            let kind = LoadErrorKind::StopNotDrawn {
                path: set.path(),
                at: not_drawn(set)?,
            };
            Some(LoadError::new(
                applied.file.clone(),
                None,
                applied.path.clone(),
                kind,
            ))
        });
        sets.collect()
    }

    /// `set.unknown_component` for every override whose component no file holds.
    pub(crate) fn unknown(&self) -> Vec<LoadError> {
        self.overrides
            .iter()
            .zip(&self.found)
            .filter_map(|(set, found)| match (set.component(), found) {
                (Some(id), false) => Some(override_error(
                    set.index,
                    OverrideProblem::UnknownComponent {
                        id: id.to_owned(),
                        ids: self.ids.clone(),
                    },
                )),
                (Some(_), true) | (None, _) => None,
            })
            .collect()
    }
}

/// Where an override applies in a file's tree.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// The root mapping (`model.*`, `experiment.*`).
    Root,
    /// The component at this position of `components`.
    Component(usize),
}

/// The position and id of each entry of a tree's `components` list, read from each
/// entry's `id` scalar as written.
fn component_ids(root: &Node) -> Vec<(usize, String)> {
    let Value::Map(entries) = root.value() else {
        return Vec::new();
    };
    let Some(list) = entries.iter().find(|e| e.key() == "components") else {
        return Vec::new();
    };
    let Value::List(items) = list.value().value() else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(position, item)| {
            let Value::Map(fields) = item.value() else {
                return None;
            };
            let id = fields.iter().find(|f| f.key() == "id")?;
            match id.value().value() {
                Value::Str(text) => Some((position, text.clone())),
                Value::Int(n) => Some((position, n.to_string())),
                Value::Null | Value::Bool(_) | Value::Float(_) | Value::List(_) | Value::Map(_) => {
                    None
                }
            }
        })
        .collect()
}

/// Sets the override's value in `root`; returns the decoded path of the value.
fn set_in(root: &mut Node, target: Target, set: &Override) -> Result<FieldPath, OverrideProblem> {
    let (mut node, mut path, mut shown) = match target {
        Target::Root => (root, FieldPath::default(), Vec::new()),
        Target::Component(position) => {
            let Some(item) = component_at(root, position) else {
                // The list was read just before: always there.
                return Err(OverrideProblem::Syntax {
                    found: set.path(),
                    reason: "the component could not be read".to_owned(),
                });
            };
            let path = FieldPath::from(vec![
                Segment::Key("components".to_owned()),
                Segment::Index(position),
            ]);
            (item, path, set.segments[..2].to_vec())
        }
    };
    let keys = set.keys();
    let under_precision = |depth: usize| {
        set.component().is_none()
            && depth == 2
            && set.segments[0] == "experiment"
            && set.segments[1] == "precision"
    };
    for (depth, key) in keys.iter().enumerate() {
        let last = depth + 1 == keys.len();
        let at = path_text(&shown);
        let named = set.component().is_some() && depth > 0 && keys[depth - 1] == NAMED_LIST.0;
        if named && matches!(node.value(), Value::List(_)) {
            let (position, item) = named_entry(node, key)
                .map_err(|names| no_such_entry(names, &shown, &keys[depth..], set))?;
            path.push(Segment::Index(position));
            shown.push(key.clone());
            if last {
                *item = set.value.clone();
                return Ok(path);
            }
            node = item;
            continue;
        }
        let found = node.found().to_string();
        let Value::Map(entries) = node.value_mut() else {
            return Err(OverrideProblem::NotAMapping {
                key: key.clone(),
                at: if at.is_empty() {
                    "(document)".to_owned()
                } else {
                    at
                },
                found,
            });
        };
        let canonical = under_precision(depth);
        let position = entries.iter().position(|e| {
            if canonical {
                crate::expr::parse(e.key()).map_or(e.key() == key, |x| x.to_string() == *key)
            } else {
                e.key() == key
            }
        });
        let written = position.map_or_else(|| key.clone(), |p| entries[p].key().to_owned());
        path.push(Segment::Key(written.clone()));
        shown.push(written);
        match (position, last) {
            (Some(p), true) => {
                *entries[p].value_mut() = set.value.clone();
                return Ok(path);
            }
            (None, true) => {
                entries.push(Entry::new(
                    key.clone(),
                    set.value.start(),
                    set.value.clone(),
                ));
                return Ok(path);
            }
            (Some(p), false) => node = entries[p].value_mut(),
            (None, false) => {
                let keys_here = entries.iter().map(|e| e.key().to_owned()).collect();
                return Err(OverrideProblem::NoSuchKey {
                    key: key.clone(),
                    at: if at.is_empty() {
                        "(document)".to_owned()
                    } else {
                        at
                    },
                    keys: keys_here,
                    fix: format!(
                        "{}={}",
                        path_text(&shown),
                        nested(&keys[depth + 1..], &set.value_text)
                    ),
                });
            }
        }
    }
    // A path of one section, such as `model={name: b}`: the section itself.
    Err(OverrideProblem::Syntax {
        found: set.path(),
        reason: "the path names no key".to_owned(),
    })
}

/// The error for `keys`, whose first is none of the `names` of the list at `list`; its fix
/// is the same override of the closest name.
fn no_such_entry(
    names: Vec<String>,
    list: &[String],
    keys: &[String],
    set: &Override,
) -> OverrideProblem {
    let asked = keys.first().map_or("", String::as_str);
    let close = crate::error::suggest(asked, names.iter().map(String::as_str));
    let name = close.as_ref().or(names.first());
    let path = |name: &str, rest: &[String]| {
        let mut segments = list.to_vec();
        segments.push(name.to_owned());
        segments.extend_from_slice(rest);
        path_text(&segments)
    };
    let rest = keys.get(1..).unwrap_or_default();
    let there = path(name.map_or("<name>", String::as_str), rest);
    OverrideProblem::NoSuchEntry {
        path: path(asked, &[]),
        fix: format!("{there}={}", set.value_text),
        names,
    }
}

/// The entry called `key` of a list whose entries a path names, and its position; the
/// names there if none is.
fn named_entry<'n>(list: &'n mut Node, key: &str) -> Result<(usize, &'n mut Node), Vec<String>> {
    let mut names = Vec::new();
    if let Value::List(items) = list.value_mut() {
        for (position, item) in items.iter_mut().enumerate() {
            let name = name_of(item);
            if name.as_deref() == Some(key) {
                return Ok((position, item));
            }
            names.extend(name);
        }
    }
    Err(names)
}

/// The name of an entry of the list whose entries a path names.
fn name_of(item: &Node) -> Option<String> {
    let Value::Map(entries) = item.value() else {
        return None;
    };
    let name = entries.iter().find(|e| e.key() == NAMED_LIST.1)?;
    match name.value().value() {
        Value::Str(text) => Some(text.clone()),
        Value::Null
        | Value::Bool(_)
        | Value::Int(_)
        | Value::Float(_)
        | Value::List(_)
        | Value::Map(_) => None,
    }
}

/// `value` below `keys`, in flow style: `{detect: mser5}` for the keys `[detect]`.
fn nested(keys: &[String], value: &str) -> String {
    keys.iter().rev().fold(value.to_owned(), |inner, key| {
        let key = if is_plain_segment(key) {
            key.clone()
        } else {
            crate::json::Json::String(key.clone()).to_string()
        };
        format!("{{{key}: {inner}}}")
    })
}

/// The entry at `position` of the root's `components` list.
fn component_at(root: &mut Node, position: usize) -> Option<&mut Node> {
    let Value::Map(entries) = root.value_mut() else {
        return None;
    };
    let list = entries.iter_mut().find(|e| e.key() == "components")?;
    let Value::List(items) = list.value_mut().value_mut() else {
        return None;
    };
    items.get_mut(position)
}

impl fmt::Display for Override {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}=…", self.path())
    }
}
