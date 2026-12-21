//! What repairs a load error: an example that works where the error points, or the
//! steps of a fix (ADR-0052 §3).
//!
//! A rule knows one valid value of its kind, not whether that value fits the model at
//! hand: `{from: qc, to: pack}` is an edge, but not in a model without `qc`. So the
//! loader tries. For each error this module lists candidates in order of preference
//! (the rule's own value, the same with the model's ids and variants, then changes such
//! as removing a repeated entry), writes each into the document as read, and loads it
//! again. The first that removes the error and refuses nothing new beside it is the
//! error's example, or its fix. If none does, the error has neither.
//!
//! The work is bounded by counts, never by time, so the same file gives the same
//! errors on every machine.

use std::collections::BTreeSet;

use crate::error::{
    Ambiguity, FieldPath, FixAction, FixStep, LoadError, LoadErrorKind, Remedy, Segment,
};
use crate::overrides::{Applied, Override, OverrideProblem, path_text};
use crate::syntax::{self, Entry, Format, Node, Value};

/// The most candidates tried for one error, and for all errors of a load.
const TRIALS_PER_ERROR: usize = 80;
const TRIALS: usize = 600;

/// The most nodes read by all trials together: what bounds the work on a large model.
/// A trial counts once more for each thousand errors, since an unknown id is compared with
/// every id for one that is close. An error whose trials have run out has neither an
/// example nor a fix.
const NODES: usize = 2_000_000;

/// The most ids and variants a candidate is built from.
const NAMES: usize = 8;

/// The component ids and variants the rules' own examples use: names to replace by the
/// model's.
const SAMPLE_IDS: [&str; 12] = [
    "buffer",
    "cut",
    "inspect",
    "m",
    "pack",
    "qc",
    "sink",
    "source",
    "two-shift",
    "weld",
    "weld-1",
    "weld-2",
];
const SAMPLE_VARIANTS: [&str; 4] = ["basic", "large", "premium", "small"];

/// One change to a file's tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Edit {
    /// Writes a value at a path: over the one there, as a new key, or as the next item
    /// of a list.
    Set(FieldPath, Node),
    /// Takes the key or item at a path out.
    Remove(FieldPath),
}

impl Edit {
    const fn path(&self) -> &FieldPath {
        match self {
            Self::Set(path, _) | Self::Remove(path) => path,
        }
    }

    /// Applies the change; `false` if its place is not there.
    pub(crate) fn apply(&self, root: &mut Node) -> bool {
        let Some((last, parents)) = self.path().segments().split_last() else {
            return match self {
                Self::Set(_, value) => {
                    *root = value.clone();
                    true
                }
                Self::Remove(_) => false,
            };
        };
        let Some(parent) = get_mut(root, parents) else {
            return false;
        };
        match (last, parent.value_mut(), self) {
            (Segment::Key(key), Value::Map(entries), Self::Set(_, value)) => {
                if let Some(entry) = entries.iter_mut().find(|e| e.key() == key) {
                    *entry.value_mut() = value.clone();
                } else {
                    entries.push(Entry::new(key.clone(), value.start(), value.clone()));
                }
                true
            }
            (Segment::Key(key), Value::Map(entries), Self::Remove(_)) => {
                let before = entries.len();
                entries.retain(|e| e.key() != key);
                entries.len() < before
            }
            (Segment::Index(index), Value::List(items), Self::Set(_, value)) => {
                if let Some(item) = items.get_mut(*index) {
                    *item = value.clone();
                    true
                } else if *index == items.len() {
                    items.push(value.clone());
                    true
                } else {
                    false
                }
            }
            (Segment::Index(index), Value::List(items), Self::Remove(_)) => {
                let there = *index < items.len();
                if there {
                    items.remove(*index);
                }
                there
            }
            (
                Segment::Key(_) | Segment::Index(_),
                Value::Null
                | Value::Bool(_)
                | Value::Int(_)
                | Value::Float(_)
                | Value::Str(_)
                | Value::List(_)
                | Value::Map(_),
                Self::Set(..) | Self::Remove(_),
            ) => false,
        }
    }

    fn step(&self) -> FixStep {
        match self {
            Self::Set(path, value) => {
                FixStep::new(FixAction::Set, path.clone(), Some(value.to_json()))
            }
            Self::Remove(path) => FixStep::new(FixAction::Remove, path.clone(), None),
        }
    }
}

/// What a trial changes.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Trial<'t> {
    /// Nothing: what the document as read gives, syntax errors aside.
    Baseline,
    /// These changes to one file.
    Edits(usize, &'t [Edit]),
    /// These overrides in place of those given.
    Overrides(&'t [Override]),
}

/// What loading a trial gave.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// Its errors, each with its real file: not the override that wrote the value.
    pub(crate) errors: Vec<LoadError>,
    /// How far the load came: a later stage checks what an earlier one could not.
    pub(crate) stage: u8,
    /// Where each override's value stands.
    pub(crate) applied: Vec<Applied>,
}

/// The document an error is about.
pub(crate) struct Subject<'s> {
    /// Each file as read, after the overrides: its name and tree.
    pub(crate) files: &'s [(Option<String>, Option<Node>)],
    /// The component types there are.
    pub(crate) types: Vec<&'static str>,
    pub(crate) overrides: &'s [Override],
    /// Loads a trial.
    pub(crate) load: &'s dyn Fn(Trial<'_>) -> Outcome,
}

/// What a candidate is worth.
enum Verdict {
    /// The error is gone, and nothing new is refused where the load came as far as it did.
    Works,
    /// The error is gone and nothing new is refused beside it, but something elsewhere is.
    Elsewhere,
    /// It does not help; what is refused at the path now, and the keys missing beside it.
    Fails {
        there: Vec<LoadErrorKind>,
        missing: Vec<LoadError>,
    },
}

/// The names of the model at hand.
struct Names {
    /// Component ids: one of each type first.
    ids: Vec<String>,
    declared: BTreeSet<String>,
    variants: Vec<String>,
}

/// Gives each of `errors` the example or the fix that works for it.
pub(crate) fn repair(errors: &mut [LoadError], subject: &Subject<'_>) {
    let nodes: usize = subject
        .files
        .iter()
        .filter_map(|(_, tree)| tree.as_ref())
        .map(count)
        .sum();
    let baseline = (subject.load)(Trial::Baseline);
    let known = baseline
        .errors
        .iter()
        .map(|e| (e.file(), e.path().clone(), e.kind().name()))
        .collect();
    let mut repairer = Repairer {
        subject,
        names: Names::of(subject),
        baseline: &baseline,
        known,
        left: TRIALS.min(NODES / (nodes + nodes * baseline.errors.len() / 1_000).max(1)),
        left_here: 0,
    };
    // An anchor that an alias names cannot go alone.
    let aliased: Vec<Option<String>> = errors
        .iter()
        .filter(|e| matches!(e.kind(), LoadErrorKind::Alias))
        .map(|e| e.file().map(str::to_owned))
        .collect();
    for error in errors {
        if matches!(error.kind(), LoadErrorKind::Anchor)
            && aliased.iter().any(|file| file.as_deref() == error.file())
        {
            error.set_remedy(Remedy::Nothing);
            continue;
        }
        repairer.left_here = TRIALS_PER_ERROR;
        let remedy = repairer.remedy(error);
        error.set_remedy(remedy);
    }
}

struct Repairer<'s> {
    subject: &'s Subject<'s>,
    names: Names,
    baseline: &'s Outcome,
    /// The file, path and type of each error of the baseline.
    known: BTreeSet<(Option<&'s str>, FieldPath, &'static str)>,
    /// Trials left for the load, and for this error.
    left: usize,
    left_here: usize,
}

/// A value to write where the error points, with its text.
#[derive(Debug, Clone)]
struct Candidate {
    text: String,
    value: Node,
}

impl Repairer<'_> {
    fn remedy(&mut self, error: &LoadError) -> Remedy {
        if self.left == 0 {
            return Remedy::Nothing;
        }
        if let LoadErrorKind::Override { index, problem } = error.kind() {
            return self.override_remedy(*index, problem);
        }
        let Some(file) = self
            .subject
            .files
            .iter()
            .position(|(name, _)| name.as_deref() == error.file())
        else {
            return Remedy::Nothing;
        };
        let Some(tree) = self.subject.files[file].1.as_ref() else {
            return Remedy::Nothing;
        };
        let path = error.path();
        if path.segments().is_empty() {
            return Remedy::Nothing;
        }
        let (mut examples, mut fixes) = self.candidates(error, tree);
        if let Some(text) = self.first_example(error, file, &mut examples, &mut fixes) {
            return Remedy::Example(text);
        }
        for fix in fixes {
            if !fix.is_empty() && matches!(self.judge(error, file, &fix), Some(Verdict::Works)) {
                return Remedy::Fix(fix.iter().map(Edit::step).collect());
            }
        }
        Remedy::Nothing
    }

    /// The first of `examples` that works. An example refused at the path adds the
    /// example of what refuses it; one that only lacks keys beside it adds a fix that
    /// writes them too.
    fn first_example(
        &mut self,
        error: &LoadError,
        file: usize,
        examples: &mut Vec<Candidate>,
        fixes: &mut Vec<Vec<Edit>>,
    ) -> Option<String> {
        let path = error.path();
        let mut fallback = None;
        let mut completed = Vec::new();
        let mut next = 0;
        while let Some(candidate) = examples.get(next).cloned() {
            next += 1;
            let edit = [Edit::Set(path.clone(), candidate.value.clone())];
            match self.judge(error, file, &edit) {
                Some(Verdict::Works) => return Some(candidate.text),
                Some(Verdict::Elsewhere) => {
                    fallback.get_or_insert(candidate.text);
                }
                Some(Verdict::Fails { there, missing }) => {
                    for kind in there {
                        for more in samples(&kind, path).0 {
                            if !examples.iter().any(|c| c.text == more.text) {
                                examples.push(more);
                            }
                        }
                    }
                    if !missing.is_empty() {
                        completed.push(complete(&edit[0], &missing));
                    }
                }
                None => {}
            }
        }
        completed.append(fixes);
        *fixes = completed;
        fallback
    }

    /// Loads the file with `edits` and judges what came of `error`; `None` if a change
    /// does not apply or no trial is left.
    fn judge(&mut self, error: &LoadError, file: usize, edits: &[Edit]) -> Option<Verdict> {
        let mut tree = self.subject.files[file].1.clone()?;
        if self.left == 0 || self.left_here == 0 || !edits.iter().all(|e| e.apply(&mut tree)) {
            return None;
        }
        self.left -= 1;
        self.left_here -= 1;
        let outcome = (self.subject.load)(Trial::Edits(file, edits));
        Some(self.verdict(error, edits, &outcome))
    }

    fn verdict(&self, error: &LoadError, edits: &[Edit], after: &Outcome) -> Verdict {
        let path = error.path();
        let mut scopes: Vec<&FieldPath> = edits.iter().map(Edit::path).collect();
        let parent = parent(path);
        if !parent.segments().is_empty() {
            scopes.push(&parent);
        }
        let (mut there, mut missing, mut beside, mut elsewhere) = (vec![], vec![], false, false);
        for found in &after.errors {
            let same_file = found.file() == error.file();
            let at = before_edits(found.path(), if same_file { edits } else { &[] });
            if same_file && below(&at, path) {
                if at == *path {
                    there.push(found.kind().clone());
                }
                beside = true;
                continue;
            }
            let known = (found.file(), at, found.kind().name());
            if self.known.contains(&known) {
                continue;
            }
            // At the parent itself, by a check the load did not reach before: another
            // error of the entry, such as a component that no edge enters.
            let next = after.stage > self.baseline.stage && known.1 == parent;
            let beside_it = |scope: &&FieldPath| below(found.path(), scope) && !next;
            // A file an example names must be there.
            if found.kind().is_io() || same_file && scopes.iter().any(beside_it) {
                beside = true;
                if matches!(found.kind(), LoadErrorKind::MissingField { .. }) {
                    missing.push(found.clone());
                }
            } else {
                elsewhere = true;
            }
        }
        // Refused before the load came as far as it did: the change broke something else.
        if beside || after.stage < self.baseline.stage {
            Verdict::Fails { there, missing }
        } else if elsewhere && after.stage <= self.baseline.stage {
            Verdict::Elsewhere
        } else {
            Verdict::Works
        }
    }

    /// The remedy of a `set.*` error: another text for the override.
    fn override_remedy(&mut self, index: usize, problem: &OverrideProblem) -> Remedy {
        let Some(slot) = self
            .subject
            .overrides
            .iter()
            .position(|o| o.index() == index)
        else {
            return Remedy::Nothing;
        };
        let given = &self.subject.overrides[slot];
        for text in self.override_texts(given, problem) {
            let Ok(set) = Override::parse(index, &text) else {
                continue;
            };
            let overlaps = self
                .subject
                .overrides
                .iter()
                .any(|o| o.index() != index && o.overlaps(set.segments()));
            if overlaps || self.left == 0 || self.left_here == 0 {
                continue;
            }
            self.left -= 1;
            self.left_here -= 1;
            let mut overrides = self.subject.overrides.to_vec();
            overrides[slot] = set;
            let outcome = (self.subject.load)(Trial::Overrides(&overrides));
            if self.override_works(index, &outcome) {
                return Remedy::Example(text);
            }
        }
        Remedy::Nothing
    }

    /// Whether the override at `index` is accepted, and nothing new is refused where the
    /// load came as far as it did.
    fn override_works(&self, index: usize, after: &Outcome) -> bool {
        let own = |e: &LoadError| {
            e.override_index() == Some(index)
                || after.applied.iter().any(|a| {
                    a.index == index && a.file.as_deref() == e.file() && below(e.path(), &a.path)
                })
        };
        let known = |e: &LoadError| {
            self.baseline.errors.iter().any(|b| {
                b.file() == e.file()
                    && b.path() == e.path()
                    && b.kind().name() == e.kind().name()
                    && b.override_index() == e.override_index()
            })
        };
        !after.errors.iter().any(own)
            && (after.stage > self.baseline.stage || after.errors.iter().all(known))
    }

    /// Overrides to try in place of `given`, the best first.
    fn override_texts(&self, given: &Override, problem: &OverrideProblem) -> Vec<String> {
        match problem {
            // The same change of a component the model has: the closest id, then others.
            OverrideProblem::UnknownComponent { id, ids } => {
                let close = crate::error::suggest(id, ids.iter().map(String::as_str));
                close
                    .iter()
                    .chain(&self.names.ids)
                    .map(|id| {
                        let mut segments = given.segments().to_vec();
                        segments[1].clone_from(id);
                        format!("{}={}", path_text(&segments), given.value_text())
                    })
                    .collect()
            }
            OverrideProblem::NoSuchKey { fix, .. } => vec![fix.clone()],
            // The value there as it is: what an override of it looks like.
            OverrideProblem::NotAMapping { .. } => (1..given.segments().len())
                .rev()
                .filter_map(|n| {
                    let value = self.value_of(&given.segments()[..n])?;
                    Some(format!(
                        "{}={}",
                        path_text(&given.segments()[..n]),
                        flow_text(value)
                    ))
                })
                .collect(),
            // Which of the two entries is meant is not for the loader to guess; the
            // others are refused before a model is read.
            OverrideProblem::AmbiguousComponent { .. }
            | OverrideProblem::Syntax { .. }
            | OverrideProblem::NotSettable { .. }
            | OverrideProblem::Overlap { .. } => Vec::new(),
        }
    }

    /// The value an override's path names, in whichever file has it.
    fn value_of(&self, segments: &[String]) -> Option<&Node> {
        self.subject.files.iter().find_map(|(_, tree)| {
            let mut node = tree.as_ref()?;
            let mut keys = segments;
            if segments.first().is_some_and(|s| s == "components") {
                let id = segments.get(1)?;
                node = components(node).iter().find(|c| {
                    text_at(c, "id").is_some_and(|found| found.eq_ignore_ascii_case(id))
                })?;
                keys = &segments[2..];
            }
            keys.iter().try_fold(node, |node, key| child(node, key))
        })
    }

    /// What to try for `error`, the best first: values to write at its path, then changes.
    fn candidates(&self, error: &LoadError, tree: &Node) -> (Vec<Candidate>, Vec<Vec<Edit>>) {
        let path = error.path();
        let here = get(tree, path.segments());
        let mut values = Vec::new();
        let mut fixes: Vec<Vec<Edit>> = Vec::new();
        let remove = vec![Edit::Remove(path.clone())];
        let rename = |key: &str| renamed(tree, path, key);
        match error.kind() {
            LoadErrorKind::UnknownField {
                suggestion,
                allowed,
                ..
            } => {
                fixes.extend(suggestion.as_deref().and_then(rename));
                fixes.push(remove);
                // Where one is required: under each key allowed there.
                fixes.extend(allowed.iter().filter_map(|key| rename(key)));
            }
            LoadErrorKind::Repeated { .. } => {
                // Named at the list: the item that repeats is one of these.
                if let Some(Value::List(items)) = here.map(Node::value) {
                    fixes.extend(
                        (0..items.len())
                            .rev()
                            .take(NAMES)
                            .map(|i| vec![Edit::Remove(path.child(Segment::Index(i)))]),
                    );
                } else {
                    fixes.push(remove);
                }
            }
            LoadErrorKind::DuplicateObservable { .. }
            | LoadErrorKind::DuplicateInclude { .. }
            | LoadErrorKind::IncludeSelf { .. }
            | LoadErrorKind::NestedInclude => fixes.push(remove),
            LoadErrorKind::DuplicateEdge { .. } => fixes.extend(without_edge(tree, path)),
            LoadErrorKind::UnknownComponent { suggestion, .. } => {
                self.of_an_unknown_id(error, suggestion.as_ref(), tree, &mut values, &mut fixes);
            }
            LoadErrorKind::DuplicateId { id, .. } | LoadErrorKind::CaseClash { id, .. } => {
                values.extend(Candidate::read(&self.names.unused(id)));
            }
            LoadErrorKind::Tag { .. } | LoadErrorKind::Anchor => {
                values.extend(here.map(Candidate::of));
            }
            LoadErrorKind::Ambiguous { text, reading } => {
                if *reading == Ambiguity::Number {
                    values.extend(plain_number(text));
                    values.extend(Candidate::read("12"));
                }
                values.push(Candidate::text(text));
            }
            LoadErrorKind::NotFinite { .. } | LoadErrorKind::IntegerRange { .. } => {
                values.extend(samples(error.kind(), path).0);
                values.extend(["1", "0.1"].iter().filter_map(|t| Candidate::read(t)));
            }
            LoadErrorKind::IncludePath { path: written, .. } => {
                values.push(Candidate::text(&clean_path(written)));
            }
            LoadErrorKind::Io { .. }
            | LoadErrorKind::NotUtf8 { .. }
            | LoadErrorKind::Yaml { .. }
            | LoadErrorKind::Json { .. }
            | LoadErrorKind::TooDeep { .. }
            | LoadErrorKind::Empty
            | LoadErrorKind::MultipleDocuments
            | LoadErrorKind::Alias
            | LoadErrorKind::MergeKey
            | LoadErrorKind::ComplexKey
            | LoadErrorKind::NonStringKey { .. }
            | LoadErrorKind::DuplicateKey { .. }
            | LoadErrorKind::IncludeUnavailable
            | LoadErrorKind::Normalize { .. }
            | LoadErrorKind::Override { .. } => {}
            LoadErrorKind::WrongType { .. }
            | LoadErrorKind::MissingField { .. }
            | LoadErrorKind::UnknownValue { .. }
            | LoadErrorKind::Unit(_)
            | LoadErrorKind::Distribution(_)
            | LoadErrorKind::Expression { .. }
            | LoadErrorKind::Condition { .. }
            | LoadErrorKind::BareShare { .. }
            | LoadErrorKind::NotAllowed { .. }
            | LoadErrorKind::UnsupportedFormat { .. }
            | LoadErrorKind::InvalidId { .. }
            | LoadErrorKind::TooFew { .. }
            | LoadErrorKind::SelfLoop { .. }
            | LoadErrorKind::NotAnObservable { .. }
            | LoadErrorKind::WarmUpRequired
            | LoadErrorKind::IncludeHash { .. }
            | LoadErrorKind::InvalidStart { .. }
            | LoadErrorKind::StartOutOfRange { .. }
            | LoadErrorKind::InvalidTime { .. }
            | LoadErrorKind::InvalidDate { .. }
            | LoadErrorKind::Overlap { .. }
            | LoadErrorKind::InvalidOffsetChange { .. }
            | LoadErrorKind::TooManyShifts { .. } => {
                self.of_a_value(error, tree, &mut values, &mut fixes);
            }
        }
        (values, fixes)
    }

    /// Candidates for a reference to no component: the closest id, then the others, as
    /// the value or as the key it is; then the entry left out.
    fn of_an_unknown_id(
        &self,
        error: &LoadError,
        close: Option<&String>,
        tree: &Node,
        values: &mut Vec<Candidate>,
        fixes: &mut Vec<Vec<Edit>>,
    ) {
        let path = error.path();
        let ids = close.into_iter().chain(&self.names.ids);
        let is_key = match path.segments().last() {
            Some(Segment::Key(key)) => error.kind().found().as_ref() == Some(key),
            Some(Segment::Index(_)) | None => false,
        };
        if !is_key {
            values.extend(ids.filter_map(|id| Candidate::read(id)));
            return;
        }
        fixes.extend(ids.filter_map(|id| renamed(tree, path, id)));
        // No other component can stand there: the entry goes.
        if let [Segment::Key(section), Segment::Index(_), ..] = path.segments()
            && section == "flow"
        {
            let entry = FieldPath::from(path.segments()[..2].to_vec());
            fixes.extend(split_whole(tree, &entry, path, values));
        }
        if !protected(path.segments()) {
            fixes.push(vec![Edit::Remove(path.clone())]);
        }
    }

    /// Values made of the model's own types, variants and ids, for the rules that take one.
    fn of_the_model(&self, error: &LoadError, here: Option<&Node>) -> Vec<Candidate> {
        let names = &self.names;
        let kind = error.kind();
        if matches!(kind, LoadErrorKind::MissingField { field: "type", .. }) {
            let types = self.subject.types.iter();
            return types.filter_map(|t| Candidate::read(t)).collect();
        }
        if matches!(kind, LoadErrorKind::Condition { .. }) {
            let of_variants = names.variants.iter().map(|v| format!("variant == '{v}'"));
            return of_variants
                .chain(["priority == 1".to_owned()])
                .map(|text| Candidate::text(&text))
                .collect();
        }
        let refused = matches!(
            kind,
            LoadErrorKind::NotAllowed { .. } | LoadErrorKind::SelfLoop { .. }
        );
        match here.and_then(str_of).filter(|_| refused) {
            // A reference: another component.
            Some(id) if names.declared.contains(id) => names
                .ids
                .iter()
                .filter(|other| *other != id)
                .filter_map(|id| Candidate::read(id))
                .collect(),
            Some(_) => names.variants.iter().map(|v| Candidate::text(v)).collect(),
            None => Vec::new(),
        }
    }

    /// Candidates for an error about a value: the rule's own example as it is, with the
    /// model's names, and in the entry around the path; then the entry without what the
    /// rule refuses.
    fn of_a_value(
        &self,
        error: &LoadError,
        tree: &Node,
        values: &mut Vec<Candidate>,
        fixes: &mut Vec<Vec<Edit>>,
    ) {
        let path = error.path();
        let segments = path.segments();
        let here = get(tree, segments);
        let (own, mut other) = samples(error.kind(), path);
        // A name written with a space or the like: the same name as an id.
        let named = |s: &Candidate| {
            matches!(error.kind(), LoadErrorKind::InvalidId { .. })
                || str_of(&s.value).is_some_and(|t| SAMPLE_VARIANTS.contains(&t))
        };
        let is_name = own.iter().any(named);
        if let Some(Value::Str(text)) = here.map(Node::value).filter(|_| is_name) {
            values.extend(as_id(text).map(|id| Candidate::text(&id)));
        }
        // One item where a list is wanted.
        if let (LoadErrorKind::WrongType { .. }, Some(item)) = (error.kind(), here)
            && own
                .iter()
                .any(|s| matches!(s.value.value(), Value::List(_)))
        {
            values.push(Candidate::of(&list(vec![item.clone()])));
        }
        for sample in &own {
            values.push(sample.clone());
            values.extend(self.names.fitted(&sample.value));
        }
        values.extend(self.of_the_model(error, here));
        // A key that is refused, such as a target of a `split`: the rule's name for it.
        if let Some(Segment::Key(key)) = segments.last() {
            let new = if let LoadErrorKind::NotAllowed { example, .. } = error.kind() {
                as_id(key).filter(|_| is_name).or(Some(example.clone()))
            } else if let LoadErrorKind::UnknownValue {
                found, suggestion, ..
            } = error.kind()
                && found == key
            {
                suggestion.clone()
            } else {
                None
            };
            fixes.extend(new.and_then(|new| renamed(tree, path, &new)));
        }
        let flow_entry = match segments {
            [Segment::Key(section), Segment::Index(_), ..] if section == "flow" => {
                Some(FieldPath::from(segments[..2].to_vec()))
            }
            _ => None,
        };
        if let Some(entry) = &flow_entry {
            fixes.extend(split_whole(tree, entry, path, values));
            for sample in &own {
                fixes.extend(merged(tree, &sample.value));
            }
        }
        fixes.append(&mut other);
        fixes.extend(swapped(tree, path));
        fixes.extend(sorted(tree, path));
        // Without what is refused, before anything made up.
        if !protected(segments) {
            fixes.push(vec![Edit::Remove(path.clone())]);
        }
        if let Some(entry) = &flow_entry {
            for key in ["choose", "when", "to", "split"] {
                let key = entry.child(Segment::Key(key.to_owned()));
                if key != *path && get(tree, key.segments()).is_some() {
                    fixes.push(vec![Edit::Remove(key)]);
                }
            }
            fixes.extend(cut_after(tree, path));
            fixes.extend(without_edge(tree, path));
        }
        for sample in &own {
            fixes.extend(borrowed(here, path, &sample.value));
            // The example is the whole of something around the path: an entry, a list.
            for value in std::iter::once(sample.clone()).chain(self.names.fitted(&sample.value)) {
                fixes.extend(around(tree, path, &value.value));
            }
        }
        // An optional part around it, such as an empty `setup`.
        fixes.extend(
            (3..segments.len())
                .rev()
                .map(|depth| vec![Edit::Remove(FieldPath::from(segments[..depth].to_vec()))]),
        );
    }
}

/// The value at `path` under another key, in place of this one, if that key is free.
fn renamed(tree: &Node, path: &FieldPath, key: &str) -> Option<Vec<Edit>> {
    let value = get(tree, path.segments())?;
    let to = parent(path).child(Segment::Key(key.to_owned()));
    get(tree, to.segments())
        .is_none()
        .then(|| vec![Edit::Set(to, value.clone()), Edit::Remove(path.clone())])
}

/// `min` and `max` of a distribution, each with the other's value, for a pair the wrong
/// way round.
fn swapped(tree: &Node, path: &FieldPath) -> Option<Vec<Edit>> {
    let at = parent(path);
    let entry = get(tree, at.segments())?;
    let (min, max) = (child(entry, "min")?, child(entry, "max")?);
    let key = |key: &str| at.child(Segment::Key(key.to_owned()));
    Some(vec![
        Edit::Set(key("min"), max.clone()),
        Edit::Set(key("max"), min.clone()),
    ])
}

/// The chain `path` is in, ended there.
fn cut_after(tree: &Node, path: &FieldPath) -> Option<Vec<Edit>> {
    let [entry @ .., Segment::Index(at)] = path.segments() else {
        return None;
    };
    let Value::List(chain) = get(tree, entry)?.value() else {
        return None;
    };
    (entry.len() == 2 && *at > 0 && at + 1 < chain.len()).then(|| {
        vec![Edit::Set(
            FieldPath::from(entry.to_vec()),
            list(chain[..=*at].to_vec()),
        )]
    })
}

/// Each key that `sample` has and the mapping at `path` lacks, with the sample's value.
fn borrowed(here: Option<&Node>, path: &FieldPath, sample: &Node) -> Vec<Vec<Edit>> {
    let (Some(Value::Map(there)), Value::Map(entries)) = (here.map(Node::value), sample.value())
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| there.iter().all(|t| t.key() != e.key()))
        .map(|e| {
            let at = path.child(Segment::Key(e.key().to_owned()));
            vec![Edit::Set(at, e.value().clone())]
        })
        .collect()
}

/// What is never removed to repair an error: a section, a component, or its id. It is
/// more likely that something is missing around it than that it is not wanted.
fn protected(segments: &[Segment]) -> bool {
    match segments {
        [] | [_] => true,
        [Segment::Key(section), Segment::Index(_)] => section == "components",
        [Segment::Key(section), Segment::Index(_), Segment::Key(key)] => {
            section == "components" && (key == "id" || key == "type")
        }
        _ => false,
    }
}

impl Candidate {
    /// `text` as a value, if it is one.
    fn read(text: &str) -> Option<Self> {
        let value = syntax::parse(text, Format::Yaml).ok()?;
        Some(Self {
            text: text.to_owned(),
            value,
        })
    }

    fn of(value: &Node) -> Self {
        Self {
            text: flow_text(value),
            value: value.clone(),
        }
    }

    /// `text` as text, in quotes where YAML would read something else.
    fn text(text: &str) -> Self {
        Self::of(&str_node(text))
    }
}

impl Names {
    fn of(subject: &Subject<'_>) -> Self {
        let (mut ids, mut rest, mut types) = (Vec::new(), Vec::new(), BTreeSet::new());
        let mut variants: Vec<String> = Vec::new();
        let mut add = |name: &str| {
            if !variants.iter().any(|v| v == name) && variants.len() < NAMES {
                variants.push(name.to_owned());
            }
        };
        for component in subject
            .files
            .iter()
            .filter_map(|(_, t)| t.as_ref())
            .flat_map(components)
        {
            if let Some(Value::Map(shares)) = child(component, "variants").map(Node::value) {
                for share in shares {
                    add(share.key());
                }
            }
            if let Some(Value::List(runs)) = child(component, "sequence").map(Node::value) {
                for run in runs {
                    if let Some(name) = str_of(run).or_else(|| text_at(run, "variant")) {
                        add(name);
                    }
                }
            }
            let Some(id) = text_at(component, "id") else {
                continue;
            };
            if types.insert(text_at(component, "type")) {
                ids.push(id.to_owned());
            } else {
                rest.push(id.to_owned());
            }
        }
        let declared = ids.iter().chain(&rest).cloned().collect();
        ids.truncate(NAMES);
        rest.truncate(NAMES);
        ids.append(&mut rest);
        Self {
            ids,
            declared,
            variants,
        }
    }

    /// `id` with a number the model does not use, ignoring case.
    fn unused(&self, id: &str) -> String {
        let taken = |id: &str| self.declared.iter().any(|d| d.eq_ignore_ascii_case(id));
        (2..=self.declared.len() + 2)
            .map(|n| format!("{id}-{n}"))
            .find(|id| !taken(id))
            .unwrap_or_else(|| format!("{id}-2"))
    }

    /// `sample` with its made-up names replaced by the model's: a new id for an entry
    /// that takes a used one, each choice of components and variants for the others.
    fn fitted(&self, sample: &Node) -> Vec<Candidate> {
        if !matches!(sample.value(), Value::List(_) | Value::Map(_)) {
            return Vec::new();
        }
        let mut sample = sample.clone();
        let own_id = text_at(&sample, "id")
            .filter(|id| self.declared.contains(*id))
            .map(|id| self.unused(id));
        let changed = own_id.is_some();
        if let Some(id) = own_id
            && let Value::Map(entries) = sample.value_mut()
            && let Some(entry) = entries.iter_mut().find(|e| e.key() == "id")
        {
            *entry.value_mut() = str_node(&id);
        }
        let mut words = Vec::new();
        strings(&sample, &mut words);
        let foreign_ids: Vec<&String> = words
            .iter()
            .filter(|w| SAMPLE_IDS.contains(&w.as_str()) && !self.declared.contains(*w))
            .collect();
        let foreign_variants: Vec<&String> = words
            .iter()
            .filter(|w| SAMPLE_VARIANTS.contains(&w.as_str()) && !self.variants.contains(w))
            .collect();
        let mut out = Vec::new();
        if changed {
            out.push(Candidate::of(&sample));
        }
        if foreign_ids.is_empty() && foreign_variants.is_empty() {
            return out;
        }
        for ids in choices(&self.ids, foreign_ids.len()) {
            for variants in choices(&self.variants, foreign_variants.len()) {
                if out.len() >= TRIALS_PER_ERROR / 2 {
                    return out;
                }
                let names: Vec<(&str, &str)> = foreign_ids
                    .iter()
                    .zip(ids.iter().copied())
                    .chain(foreign_variants.iter().zip(variants.iter().copied()))
                    .map(|(old, new)| (old.as_str(), new))
                    .collect();
                out.push(Candidate::of(&replaced(&sample, &names)));
            }
        }
        // A list of names may need only one.
        if let Value::List(items) = sample.value()
            && items.iter().all(|i| str_of(i).is_some())
            && !foreign_ids.is_empty()
        {
            out.extend(
                self.ids
                    .iter()
                    .map(|id| Candidate::of(&list(vec![str_node(id)]))),
            );
        }
        out
    }
}

/// Every way to choose `n` different names of `from`, in order; one empty choice for
/// `n` = 0. At most [`TRIALS_PER_ERROR`].
fn choices(from: &[String], n: usize) -> Vec<Vec<&str>> {
    let mut out: Vec<Vec<&str>> = vec![Vec::new()];
    for _ in 0..n {
        out = out
            .iter()
            .flat_map(|chosen| {
                from.iter()
                    .map(String::as_str)
                    .filter(|name| !chosen.contains(name))
                    .map(|name| chosen.iter().copied().chain([name]).collect())
            })
            .take(TRIALS_PER_ERROR)
            .collect();
    }
    out
}

/// The rule's own example as a value for the path, or, where it is written `key: value`
/// for another key, as a change of that key.
fn samples(kind: &LoadErrorKind, path: &FieldPath) -> (Vec<Candidate>, Vec<Vec<Edit>>) {
    let Some(sample) = kind.example().and_then(|text| Candidate::read(&text)) else {
        return (Vec::new(), Vec::new());
    };
    let Value::Map(entries) = sample.value.value() else {
        return (vec![sample], Vec::new());
    };
    let [entry] = entries.as_slice() else {
        return (vec![sample], Vec::new());
    };
    if sample.text.starts_with('{') {
        return (vec![sample], Vec::new());
    }
    if path.segments().last() == Some(&Segment::Key(entry.key().to_owned())) {
        let text = sample
            .text
            .split_once(':')
            .map_or_else(|| flow_text(entry.value()), |(_, v)| v.trim().to_owned());
        let value = entry.value().clone();
        return (vec![Candidate { text, value }], Vec::new());
    }
    let beside = (0..path.segments().len())
        .rev()
        .map(|depth| {
            let at = FieldPath::from(path.segments()[..depth].to_vec());
            vec![Edit::Set(
                at.child(Segment::Key(entry.key().to_owned())),
                entry.value().clone(),
            )]
        })
        .collect();
    (Vec::new(), beside)
}

/// `edit`, then each key it leaves missing, with that key's own example.
fn complete(edit: &Edit, missing: &[LoadError]) -> Vec<Edit> {
    let mut edits = vec![edit.clone()];
    for error in missing {
        if let Some(value) = samples(error.kind(), error.path()).0.into_iter().next() {
            edits.push(Edit::Set(error.path().clone(), value.value));
        }
    }
    edits
}

/// `value` in the place of something around `path` that has its shape: a list for a
/// list, a mapping for one it shares a key with.
fn around(tree: &Node, path: &FieldPath, value: &Node) -> Vec<Vec<Edit>> {
    let segments = path.segments();
    (1..segments.len())
        .rev()
        .filter(|depth| !protected(&segments[..*depth]))
        .filter(|depth| {
            match (
                get(tree, &segments[..*depth]).map(Node::value),
                value.value(),
            ) {
                (Some(Value::List(_)), Value::List(_)) => true,
                (Some(Value::Map(there)), Value::Map(new)) => {
                    new.iter().any(|n| there.iter().any(|t| t.key() == n.key()))
                }
                _ => false,
            }
        })
        .map(|depth| {
            vec![Edit::Set(
                FieldPath::from(segments[..depth].to_vec()),
                value.clone(),
            )]
        })
        .collect()
}

/// The list of texts `path` is an item of, in order: for entries that must be sorted.
fn sorted(tree: &Node, path: &FieldPath) -> Option<Vec<Edit>> {
    let (Some(Segment::Index(_)), at) = (path.segments().last(), parent(path)) else {
        return None;
    };
    let Value::List(items) = get(tree, at.segments())?.value() else {
        return None;
    };
    let texts: BTreeSet<&str> = items.iter().map(str_of).collect::<Option<_>>()?;
    // A section's list, such as a chain of the flow, has an order of its own.
    (at.segments().first() != Some(&Segment::Key("flow".to_owned()))).then(|| {
        vec![Edit::Set(
            at,
            list(texts.into_iter().map(str_node).collect()),
        )]
    })
}

/// The flow without the edge at `path`: the target taken out of its list, the chain cut
/// there, or the entry left out.
fn without_edge(tree: &Node, path: &FieldPath) -> Vec<Vec<Edit>> {
    let segments = path.segments();
    let (Some(entry), Some(Segment::Index(index))) = (segments.get(..2), segments.get(1)) else {
        return Vec::new();
    };
    let entry = FieldPath::from(entry.to_vec());
    let remove = vec![Edit::Remove(entry.clone())];
    let next = match child(tree, "flow").map(Node::value) {
        Some(Value::List(entries)) => entries.len(),
        _ => return Vec::new(),
    };
    match (
        get(tree, entry.segments()).map(Node::value),
        segments.get(2),
    ) {
        (Some(Value::List(chain)), Some(Segment::Index(at))) if *at > 0 && *at < chain.len() => {
            let (before, after) = chain.split_at(*at);
            let kept: Vec<Node> = [before, after]
                .into_iter()
                .filter(|part| part.len() > 1)
                .map(|part| list(part.to_vec()))
                .collect();
            if kept.is_empty() {
                return vec![remove];
            }
            let places = [*index, next];
            let edits = kept.into_iter().zip(places).map(|(part, at)| {
                Edit::Set(
                    FieldPath::from(vec![Segment::Key("flow".to_owned()), Segment::Index(at)]),
                    part,
                )
            });
            vec![edits.collect()]
        }
        (Some(Value::Map(_)), Some(_)) => {
            let mut fixes = Vec::new();
            if segments.len() > 3 {
                fixes.push(vec![Edit::Remove(path.clone())]);
            }
            fixes.push(remove);
            fixes
        }
        _ => vec![remove],
    }
}

/// `edge` (`{from: x, to: [a, b]}`) in place of every edge that leaves `x`: the entries
/// naming it are cut there.
fn merged(tree: &Node, edge: &Node) -> Option<Vec<Edit>> {
    let from = text_at(edge, "from")?;
    child(edge, "to")?;
    let Value::List(entries) = child(tree, "flow")?.value() else {
        return None;
    };
    let at = |index| FieldPath::from(vec![Segment::Key("flow".to_owned()), Segment::Index(index)]);
    let (mut sets, mut removes, mut appended) = (Vec::new(), Vec::new(), Vec::new());
    let mut placed = false;
    for (index, entry) in entries.iter().enumerate() {
        let pieces = match entry.value() {
            Value::List(chain) => {
                let leaves = |i: usize| i + 1 < chain.len() && str_of(&chain[i]) == Some(from);
                if !(0..chain.len()).any(leaves) {
                    continue;
                }
                let (mut pieces, mut start) = (Vec::new(), 0);
                for i in 0..chain.len() {
                    if leaves(i) || i + 1 == chain.len() {
                        if i > start {
                            pieces.push(list(chain[start..=i].to_vec()));
                        }
                        start = i + 1;
                    }
                }
                pieces
            }
            Value::Map(_) if text_at(entry, "from") == Some(from) => Vec::new(),
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::Map(_) => continue,
        };
        let mut pieces = pieces.into_iter();
        match pieces.next() {
            Some(first) => sets.push(Edit::Set(at(index), first)),
            None if !placed => {
                placed = true;
                sets.push(Edit::Set(at(index), edge.clone()));
            }
            None => removes.push(Edit::Remove(at(index))),
        }
        appended.extend(pieces);
    }
    if !placed {
        appended.push(edge.clone());
    }
    let appended = appended
        .into_iter()
        .enumerate()
        .map(|(n, piece)| Edit::Set(at(entries.len() + n), piece));
    Some(
        sets.into_iter()
            .chain(appended)
            .chain(removes.into_iter().rev())
            .collect(),
    )
}

/// For a `split` whose shares do not add up: the same targets with the last share made
/// to fit, or even shares. As a value where the path is the split, as a change else.
fn split_whole(
    tree: &Node,
    entry: &FieldPath,
    path: &FieldPath,
    values: &mut Vec<Candidate>,
) -> Vec<Vec<Edit>> {
    let at = entry.child(Segment::Key("split".to_owned()));
    let Some(Value::Map(shares)) = get(tree, at.segments()).map(Node::value) else {
        return Vec::new();
    };
    // One target is an edge with `to`.
    let one = |target: &Entry| {
        let to = entry.child(Segment::Key("to".to_owned()));
        vec![vec![
            Edit::Remove(at.clone()),
            Edit::Set(to, str_node(target.key())),
        ]]
    };
    if let [only] = shares.as_slice() {
        return one(only);
    }
    // A share of a target: that target is left out.
    if path.segments().len() == at.segments().len() + 1 && below(path, &at) {
        let last = path.segments().last();
        let kept: Vec<&Entry> = shares
            .iter()
            .filter(|s| last != Some(&Segment::Key(s.key().to_owned())))
            .collect();
        return match kept.as_slice() {
            [only] => one(only),
            _ => vec![vec![Edit::Remove(path.clone())]],
        };
    }
    let written: Vec<f64> = shares
        .iter()
        .map(|s| {
            str_of(s.value())
                .and_then(|t| t.trim().strip_suffix('%'))
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0.0)
        })
        .collect();
    let with = |percents: Vec<String>| {
        let entries = shares
            .iter()
            .zip(percents)
            .map(|(s, percent)| Entry::new(s.key().to_owned(), s.key_start(), str_node(&percent)));
        Node::new(Value::Map(entries.collect()), at_start(), at_start())
    };
    let percent = |x: f64| {
        let text = format!("{x:.6}");
        format!("{}%", text.trim_end_matches('0').trim_end_matches('.'))
    };
    let mut splits = Vec::new();
    if let Some((_, others)) = written.split_last() {
        let rest = 100.0 - others.iter().sum::<f64>();
        if rest > 0.0 && others.iter().all(|x| *x > 0.0) {
            let all = others.iter().copied().chain([rest]).map(percent).collect();
            splits.push(with(all));
        }
    }
    let (each, over) = (100 / shares.len(), 100 % shares.len());
    if each > 0 {
        let even = (0..shares.len()).map(|i| format!("{}%", each + usize::from(i < over)));
        splits.push(with(even.collect()));
    }
    if *path == at {
        values.splice(0..0, splits.iter().map(Candidate::of));
        return Vec::new();
    }
    splits
        .into_iter()
        .map(|split| vec![Edit::Set(at.clone(), split)])
        .collect()
}

/// `012`, `+1`, `.5`, `1_000` as the number meant, if it is a decimal one.
fn plain_number(text: &str) -> Option<Candidate> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.strip_prefix('+').unwrap_or(text)),
    };
    let digits = digits.replace('_', "");
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let digits = digits.trim_start_matches('0').trim_end_matches('.');
    let digits = if digits.is_empty() || digits.starts_with(['.', 'e', 'E']) {
        format!("0{digits}")
    } else {
        digits.to_owned()
    };
    let text = format!("{sign}{digits}");
    syntax::is_json_number(&text)
        .then(|| Candidate::read(&text))
        .flatten()
}

/// `Early shift` as an id, `Early-shift`; `None` for one that is an id already.
fn as_id(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .collect();
    let id = words.join("-");
    let id = if id.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{id}")
    } else {
        id
    };
    (!id.is_empty() && id != text).then_some(id)
}

/// An include path as it may be written: `/` between directories, no empty or `.`
/// segment. What it still breaks is refused again.
fn clean_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let kept: Vec<&str> = path
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    kept.join("/")
}

/// Whether `path` is `at` or below it.
fn below(path: &FieldPath, at: &FieldPath) -> bool {
    path.segments().starts_with(at.segments())
}

fn parent(path: &FieldPath) -> FieldPath {
    let segments = path.segments();
    FieldPath::from(segments[..segments.len().saturating_sub(1)].to_vec())
}

/// Where the thing now at `path` was before `edits`: an item removed moved the later
/// ones up.
fn before_edits(path: &FieldPath, edits: &[Edit]) -> FieldPath {
    let mut segments = path.segments().to_vec();
    for edit in edits.iter().rev() {
        if let Edit::Remove(removed) = edit
            && let Some((Segment::Index(gone), list)) = removed.segments().split_last()
            && segments.starts_with(list)
            && let Some(Segment::Index(at)) = segments.get_mut(list.len())
            && *at >= *gone
        {
            *at += 1;
        }
    }
    FieldPath::from(segments)
}

fn get<'n>(root: &'n Node, segments: &[Segment]) -> Option<&'n Node> {
    segments
        .iter()
        .try_fold(root, |node, segment| match (segment, node.value()) {
            (Segment::Key(key), Value::Map(_)) => child(node, key),
            (Segment::Index(index), Value::List(items)) => items.get(*index),
            _ => None,
        })
}

fn get_mut<'n>(root: &'n mut Node, segments: &[Segment]) -> Option<&'n mut Node> {
    segments
        .iter()
        .try_fold(root, |node, segment| match (segment, node.value_mut()) {
            (Segment::Key(key), Value::Map(entries)) => entries
                .iter_mut()
                .find(|e| e.key() == key)
                .map(Entry::value_mut),
            (Segment::Index(index), Value::List(items)) => items.get_mut(*index),
            _ => None,
        })
}

/// The value of `key` in a mapping.
fn child<'n>(node: &'n Node, key: &str) -> Option<&'n Node> {
    let Value::Map(entries) = node.value() else {
        return None;
    };
    entries.iter().find(|e| e.key() == key).map(Entry::value)
}

fn str_of(node: &Node) -> Option<&str> {
    if let Value::Str(text) = node.value() {
        Some(text)
    } else {
        None
    }
}

fn text_at<'n>(node: &'n Node, key: &str) -> Option<&'n str> {
    child(node, key).and_then(str_of)
}

/// The entries of a file's `components`.
fn components(root: &Node) -> &[Node] {
    match child(root, "components").map(Node::value) {
        Some(Value::List(items)) => items,
        _ => &[],
    }
}

fn count(node: &Node) -> usize {
    match node.value() {
        Value::List(items) => 1 + items.iter().map(count).sum::<usize>(),
        Value::Map(entries) => 1 + entries.iter().map(|e| count(e.value())).sum::<usize>(),
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => 1,
    }
}

/// The place of a value the loader made up.
const fn at_start() -> crate::error::Location {
    crate::error::Location::new(1, 1)
}

fn str_node(text: &str) -> Node {
    Node::new(Value::Str(text.to_owned()), at_start(), at_start())
}

fn list(items: Vec<Node>) -> Node {
    Node::new(Value::List(items), at_start(), at_start())
}

/// Every text and key in `node`, each once, in order.
fn strings(node: &Node, out: &mut Vec<String>) {
    let mut add = |text: &str| {
        if !out.iter().any(|t| t == text) {
            out.push(text.to_owned());
        }
    };
    match node.value() {
        Value::Str(text) => add(text),
        Value::List(items) => items.iter().for_each(|i| strings(i, out)),
        Value::Map(entries) => {
            for entry in entries {
                strings(&str_node(entry.key()), out);
                strings(entry.value(), out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) => {}
    }
}

/// `node` with each text and key of `names` replaced.
fn replaced(node: &Node, names: &[(&str, &str)]) -> Node {
    let name = |text: &str| {
        names
            .iter()
            .find(|(old, _)| *old == text)
            .map_or(text, |(_, new)| *new)
            .to_owned()
    };
    let value = match node.value() {
        Value::Str(text) => Value::Str(name(text)),
        Value::List(items) => Value::List(items.iter().map(|i| replaced(i, names)).collect()),
        Value::Map(entries) => Value::Map(
            entries
                .iter()
                .map(|e| Entry::new(name(e.key()), e.key_start(), replaced(e.value(), names)))
                .collect(),
        ),
        other @ (Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_)) => other.clone(),
    };
    Node::new(value, node.start(), node.end())
}

/// `node` in YAML's flow style, as a person writes it: text without quotes where every
/// YAML parser reads the same text.
pub(crate) fn flow_text(node: &Node) -> String {
    match node.value() {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Float(_) => node.to_json().to_string(),
        Value::Str(text) => scalar_text(text),
        Value::List(items) => {
            let items: Vec<String> = items.iter().map(flow_text).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Map(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|e| format!("{}: {}", scalar_text(e.key()), flow_text(e.value())))
                .collect();
            format!("{{{}}}", entries.join(", "))
        }
    }
}

/// `text` plain if that reads back as the same text inside a list, else in quotes.
fn scalar_text(text: &str) -> String {
    let quoted = || crate::json::Json::String(text.to_owned()).to_string();
    let unsafe_char = |c: char| c.is_control() || matches!(c, ',' | '[' | ']' | '{' | '}' | '#');
    if text.contains(unsafe_char) || text.contains(": ") || text.ends_with(':') {
        return quoted();
    }
    let reads_back = syntax::parse(&format!("[{text}]"), Format::Yaml).is_ok_and(|node| {
        matches!(node.value(), Value::List(items)
            if matches!(items.as_slice(), [only] if str_of(only) == Some(text)))
    });
    if reads_back {
        text.to_owned()
    } else {
        quoted()
    }
}
