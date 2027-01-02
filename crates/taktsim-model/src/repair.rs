//! What repairs a load error: an example that works where the error points, or the
//! steps of a fix (ADR-0052 §3).
//!
//! A rule knows one valid value of its kind, not whether that value fits the model at
//! hand: `{from: qc, to: pack}` is an edge, but not in a model without `qc`. So the
//! loader tries. For each error this module lists candidates in order of preference
//! (the rule's own value, the same with the model's ids and variants, then changes such
//! as removing a repeated entry), writes each into the document as read, and loads it
//! again. The first that removes the error and refuses nothing new is the error's
//! example, or its fix. Without one, it is the change after which the fewest errors come
//! to light that the loader could not check for before, if none of them is about what the
//! change wrote or took away. If there is none, the error has neither.
//!
//! What the modeller wrote stays. A value replaces a refused one, but no entry, name or
//! list item goes with it unless a step of the fix says `remove`, and a misspelt key,
//! the name of a variant included, keeps its content.
//!
//! The work is bounded by counts, never by time, so the same file gives the same
//! errors on every machine.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{
    Ambiguity, FieldPath, FixAction, FixStep, LoadError, LoadErrorKind, Remedy, Segment,
    edit_distance, suggest,
};
use crate::overrides::{Applied, Override, OverrideProblem, path_text};
use crate::syntax::{self, Entry, Format, Node, Value};

/// The most candidates tried for one error, and for all errors of a load.
const TRIALS_PER_ERROR: usize = 80;
const TRIALS: usize = 600;

/// The most nodes and edges read by all trials together: what bounds the work on a large
/// model. An entry of the flow from several components to several has an edge for each
/// pair. A trial counts once more for each thousand errors, which it reports again. An
/// error whose trials have run out has neither an example nor a fix.
const WORK: usize = 1_000_000;

/// The most ids and variants a candidate is built from.
const NAMES: usize = 8;

/// The component ids, variants and materials the rules' own examples use: names to
/// replace by the model's.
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
const SAMPLE_MATERIALS: [&str; 4] = ["board", "bolt", "frame", "panel"];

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
    /// The error is gone, and nothing new is refused.
    Works,
    /// The error is gone and the load came further, where this many errors come to light
    /// that have nothing to do with the change.
    Further(usize),
    /// The error is gone and nothing new is refused beside it, but something elsewhere is.
    Elsewhere,
    /// It does not help; what is refused at the path now, or at the first item of the list
    /// there, and the keys missing beside it.
    Fails {
        there: Vec<LoadErrorKind>,
        first_item: Vec<LoadErrorKind>,
        missing: Vec<LoadError>,
    },
}

/// Whether a change is one to the flow, to which components and materials there are, or to
/// what goes where: what comes to light after it, such as a component no edge enters, may
/// be its own doing.
fn connects(edit: &Edit) -> bool {
    const NAMING: [&str; 6] = ["gives", "id", "material", "produces", "takes", "type"];
    match edit.path().segments() {
        [Segment::Key(section), rest @ ..] => match rest {
            _ if ["flow", "materials", "products"].contains(&&**section) => true,
            [] | [Segment::Index(_)] => section == "components",
            [Segment::Index(_), Segment::Key(key), ..] => {
                section == "components" && NAMING.contains(&&**key)
            }
            _ => false,
        },
        _ => false,
    }
}

/// Keeps `remedy` as the best so far if fewer errors come to light after it.
fn fewer(best: &mut Option<(usize, Remedy)>, errors: usize, remedy: impl FnOnce() -> Remedy) {
    if best.as_ref().is_none_or(|(least, _)| errors < *least) {
        *best = Some((errors, remedy()));
    }
}

/// The texts and keys that are in what `edits` write or in what was there, but not in
/// both.
fn touched(tree: &Node, edits: &[Edit]) -> BTreeSet<String> {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for edit in edits {
        let old = get(tree, edit.path().segments());
        let key = edit.path().segments().last().and_then(|s| match s {
            Segment::Key(key) => Some(key.clone()),
            Segment::Index(_) => None,
        });
        if let Some(old) = old {
            strings(old, &mut before);
            before.extend(key.clone());
        }
        if let Edit::Set(_, value) = edit {
            strings(value, &mut after);
            after.extend(key);
        }
    }
    let before: BTreeSet<String> = before.into_iter().collect();
    let after: BTreeSet<String> = after.into_iter().collect();
    before.symmetric_difference(&after).cloned().collect()
}

/// The names of the model at hand.
struct Names {
    /// Component ids: one of each type first.
    ids: Vec<String>,
    declared: BTreeSet<String>,
    /// Ids the flow uses and no component has.
    undeclared: Vec<String>,
    variants: Vec<String>,
    /// All variants that Sources and orders name.
    made: BTreeSet<String>,
    /// The ids of `materials` and `products`: the first, and all.
    materials: Vec<String>,
    listed: BTreeSet<String>,
    /// Ids used as a material or a product that neither section has.
    unlisted: Vec<String>,
}

/// Gives each of `errors` the example or the fix that works for it.
pub(crate) fn repair(errors: &mut [LoadError], subject: &Subject<'_>) {
    let work: usize = subject
        .files
        .iter()
        .filter_map(|(_, tree)| tree.as_ref())
        .map(|tree| count(tree).saturating_add(edges(tree)))
        .fold(0, usize::saturating_add);
    let baseline = (subject.load)(Trial::Baseline);
    // Each unknown name is compared with every name allowed, in every load.
    let compared = baseline.errors.iter().map(|error| {
        if let LoadErrorKind::UnknownValue { allowed, .. } = error.kind() {
            allowed.len()
        } else {
            0
        }
    });
    let work = compared.fold(work, usize::saturating_add);
    let known = baseline
        .errors
        .iter()
        .map(|e| (e.file(), e.path().clone(), e.kind().name()))
        .collect();
    let found = baseline
        .errors
        .iter()
        .map(|e| (e.path().clone(), e.kind().found()))
        .collect();
    let mut repairer = Repairer {
        subject,
        names: Names::of(subject),
        baseline: &baseline,
        known,
        found,
        left: TRIALS.min(
            WORK / work
                .saturating_mul(1_000 + baseline.errors.len())
                .div_ceil(1_000)
                .max(1),
        ),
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
    /// The path of each, and what it found.
    found: BTreeSet<(FieldPath, Option<String>)>,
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
        if let Some((to, fix)) = self.misspelt(error, tree) {
            // The other key is there too, with content of its own: which stays is the
            // modeller's.
            let Some(to) = to else {
                return Remedy::Nothing;
            };
            return if self.renames(error, file, &fix, &to) {
                Remedy::Fix(fix.iter().map(Edit::step).collect())
            } else {
                Remedy::Nothing
            };
        }
        let (mut examples, mut fixes) = self.candidates(error, tree);
        examples.retain(|c| self.names.keeps(tree, path, &c.value));
        // Without its entry a variant silently gets what the others have, and the name may
        // be a misspelt one that no rule has looked at yet.
        let entry = (1..=path.segments().len())
            .map(|n| &path.segments()[..n])
            .find(|segments| is_by_variant(segments));
        fixes.retain(|fix| {
            let writes = fix.iter().any(|edit| matches!(edit, Edit::Set(..)));
            let takes_it = |edit: &Edit| {
                let gone = edit.path().segments();
                is_by_variant(gone) || entry.is_some_and(|entry| entry.starts_with(gone))
            };
            writes || !fix.iter().any(takes_it)
        });
        let mut further = None;
        if let Some(text) = self.first_example(error, file, &mut examples, &mut fixes, &mut further)
        {
            return Remedy::Example(text);
        }
        for fix in fixes.iter().filter(|fix| !fix.is_empty()) {
            let steps = || Remedy::Fix(fix.iter().map(Edit::step).collect());
            match self.judge(error, file, fix) {
                Some(Verdict::Works) => return steps(),
                Some(Verdict::Further(n)) => fewer(&mut further, n, steps),
                Some(Verdict::Elsewhere | Verdict::Fails { .. }) | None => {}
            }
        }
        further.map_or(Remedy::Nothing, |(_, remedy)| remedy)
    }

    /// The change of a misspelt key to the one meant, with its content, and where that
    /// is: for the key itself, and for the key that is missing because of it. No place if
    /// both keys are there.
    fn misspelt(&self, error: &LoadError, tree: &Node) -> Option<(Option<FieldPath>, Vec<Edit>)> {
        let path = error.path();
        let (from, meant) = if let LoadErrorKind::UnknownField { suggestion, .. } = error.kind() {
            (path.clone(), suggestion.clone()?)
        } else if let LoadErrorKind::MissingField { field, .. } = error.kind() {
            let close = self.baseline.errors.iter().find(|other| {
                other.file() == error.file()
                    && parent(other.path()) == parent(path)
                    && matches!(other.kind(), LoadErrorKind::UnknownField { suggestion, .. }
                        if suggestion.as_deref() == Some(*field))
            })?;
            (close.path().clone(), (*field).to_owned())
        } else {
            // Without a close name, whether to correct or to declare it is the modeller's.
            let name = undeclared_variant(error)?;
            let Some(meant) = self.names.variant_meant(name) else {
                return Some((None, Vec::new()));
            };
            (path.clone(), meant.to_owned())
        };
        let to = parent(&from).child(Segment::Key(meant.clone()));
        Some(renamed(tree, &from, &meant).map_or((None, Vec::new()), |fix| (Some(to), fix)))
    }

    /// Whether `fix`, which gives a misspelt key's content its right key `to`, removes
    /// `error`. An error inside the content was there before, unseen; one the loader
    /// comes to only now is not the change's either.
    fn renames(&mut self, error: &LoadError, file: usize, fix: &[Edit], to: &FieldPath) -> bool {
        let Some(mut outcome) = self.tried(file, fix) else {
            return false;
        };
        outcome
            .errors
            .retain(|e| e.file() != error.file() || !below(e.path(), to));
        outcome.stage = outcome.stage.max(self.baseline.stage);
        // What is left elsewhere is about the content, under its right name at last.
        !matches!(self.verdict(error, fix, &outcome), Verdict::Fails { .. })
    }

    /// The first of `examples` that works. An example refused at the path adds the
    /// example of what refuses it; one that only lacks keys beside it adds a fix that
    /// writes them too. `further` keeps the best of those that only get further.
    fn first_example(
        &mut self,
        error: &LoadError,
        file: usize,
        examples: &mut Vec<Candidate>,
        fixes: &mut Vec<Vec<Edit>>,
        further: &mut Option<(usize, Remedy)>,
    ) -> Option<String> {
        let path = error.path();
        // An id close to one of the model: that one is meant, or none.
        let meant = matches!(error.kind(), LoadErrorKind::UnknownComponent { suggestion, .. }
            if suggestion.is_some());
        let mut completed = Vec::new();
        let mut next = 0;
        while let Some(candidate) = examples.get(next).cloned() {
            next += 1;
            let edit = [Edit::Set(path.clone(), candidate.value.clone())];
            match self.judge(error, file, &edit) {
                Some(Verdict::Works) => return Some(candidate.text),
                Some(Verdict::Further(n)) => {
                    fewer(further, n, || Remedy::Example(candidate.text.clone()));
                }
                Some(Verdict::Fails {
                    there,
                    first_item,
                    missing,
                }) => {
                    // A list of what its rule says an item is.
                    let of_one = first_item
                        .iter()
                        .flat_map(|kind| samples(kind, &path.child(Segment::Index(0))).0)
                        .map(|item| Candidate::of(&list(vec![item.value])));
                    let of_one: Vec<Candidate> = of_one
                        .flat_map(|c| self.names.fitted(&c.value).into_iter().chain([c]))
                        .collect();
                    for kind in there.into_iter().filter(|_| !meant) {
                        // Where a component is named: any of the model's.
                        let ids = if matches!(kind, LoadErrorKind::UnknownComponent { .. }) {
                            self.names.ids.as_slice()
                        } else {
                            &[]
                        };
                        let ids = ids.iter().map(|id| Candidate::text(id));
                        for more in ids.chain(samples(&kind, path).0) {
                            let tree = self.subject.files[file].1.as_ref();
                            if !examples.iter().any(|c| c.text == more.text)
                                && tree.is_some_and(|t| self.names.keeps(t, path, &more.value))
                            {
                                examples.push(more);
                            }
                        }
                    }
                    let tree = self.subject.files[file].1.as_ref();
                    for more in of_one {
                        if !examples.iter().any(|c| c.text == more.text)
                            && tree.is_some_and(|t| self.names.keeps(t, path, &more.value))
                        {
                            examples.push(more);
                        }
                    }
                    if !missing.is_empty() {
                        completed.push(complete(&edit[0], &missing));
                    }
                }
                Some(Verdict::Elsewhere) | None => {}
            }
        }
        completed.append(fixes);
        *fixes = completed;
        None
    }

    /// Loads the file with `edits` and judges what came of `error`; `None` if a change
    /// does not apply or no trial is left.
    fn judge(&mut self, error: &LoadError, file: usize, edits: &[Edit]) -> Option<Verdict> {
        let outcome = self.tried(file, edits)?;
        Some(self.verdict(error, edits, &outcome))
    }

    /// What loading the file with `edits` gives.
    fn tried(&mut self, file: usize, edits: &[Edit]) -> Option<Outcome> {
        let mut tree = self.subject.files[file].1.clone()?;
        if self.left == 0 || self.left_here == 0 || !edits.iter().all(|e| e.apply(&mut tree)) {
            return None;
        }
        self.left -= 1;
        self.left_here -= 1;
        Some((self.subject.load)(Trial::Edits(file, edits)))
    }

    fn verdict(&self, error: &LoadError, edits: &[Edit], after: &Outcome) -> Verdict {
        let path = error.path();
        let mut scopes: Vec<&FieldPath> = edits.iter().map(Edit::path).collect();
        let parent = parent(path);
        if !parent.segments().is_empty() {
            scopes.push(&parent);
        }
        let (mut there, mut missing, mut beside, mut elsewhere) = (vec![], vec![], false, 0);
        let mut first_item = Vec::new();
        let tree = self
            .subject
            .files
            .iter()
            .find(|(name, _)| name.as_deref() == error.file())
            .and_then(|(_, tree)| tree.as_ref());
        let touched = tree.map(|tree| touched(tree, edits)).unwrap_or_default();
        for found in &after.errors {
            let same_file = found.file() == error.file();
            let at = before_edits(found.path(), if same_file { edits } else { &[] });
            if same_file && below(&at, path) {
                if at == *path {
                    there.push(found.kind().clone());
                } else if at == path.child(Segment::Index(0)) {
                    first_item.push(found.kind().clone());
                }
                beside = true;
                continue;
            }
            let known = (found.file(), at, found.kind().name());
            let text = found.kind().found();
            // About a name or value the change wrote or took away, such as an id that is
            // now used twice, or not at all.
            let about_it = text.as_ref().is_some_and(|text| {
                text.split(|c: char| !(c.is_alphanumeric() || "_-.%:".contains(c)))
                    .any(|word| touched.contains(word))
            });
            let is_known = self.known.contains(&known);
            if about_it && !(is_known && self.found.contains(&(known.1.clone(), text))) {
                beside = true;
                if matches!(found.kind(), LoadErrorKind::MissingField { .. }) {
                    missing.push(found.clone());
                }
                continue;
            }
            if is_known {
                continue;
            }
            // By a check the load did not reach before, at the parent itself, or at another
            // component when only parameters of this one change: an error of its own, such
            // as a component that no edge enters.
            let within = |edit: &Edit| {
                matches!(edit.path().segments(),
                    [Segment::Key(section), Segment::Index(_), Segment::Key(key), ..]
                        if section == "components" && key != "id" && key != "type")
            };
            let same = known.1.segments().get(..2) == path.segments().get(..2);
            let other_entry = !same && edits.iter().all(within);
            // Where the change itself wrote or removed something, it is about that.
            let its_own = edits.iter().any(|edit| below(&known.1, edit.path()));
            let next =
                after.stage > self.baseline.stage && !its_own && (known.1 == parent || other_entry);
            let beside_it = |scope: &&FieldPath| below(found.path(), scope) && !next;
            // A file an example names must be there.
            if found.kind().is_io() || same_file && scopes.iter().any(beside_it) {
                beside = true;
                if matches!(found.kind(), LoadErrorKind::MissingField { .. }) {
                    missing.push(found.clone());
                }
            } else {
                elsewhere += 1;
            }
        }
        // Refused before the load came as far as it did: the change broke something else.
        if beside || after.stage < self.baseline.stage {
            Verdict::Fails {
                there,
                first_item,
                missing,
            }
        } else if elsewhere == 0 {
            Verdict::Works
        } else if after.stage <= self.baseline.stage || edits.iter().any(connects) {
            Verdict::Elsewhere
        } else {
            Verdict::Further(elsewhere)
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
            OverrideProblem::NoSuchKey { fix, .. } | OverrideProblem::NoSuchEntry { fix, .. } => {
                vec![fix.clone()]
            }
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
            LoadErrorKind::UnknownField { allowed, .. } => {
                // A section of its own name may be the whole line.
                if path.segments().len() > 1 || here.is_none_or(is_scalar) {
                    fixes.push(remove);
                }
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
                fixes.extend(written_twice(tree, path));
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
            | LoadErrorKind::StopNotDrawn { .. }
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
        // A close one is meant, or the entry is one too many; else any that can stand there.
        let ids = close
            .into_iter()
            .chain(self.names.ids.iter().filter(|_| close.is_none()));
        let is_key = match path.segments().last() {
            Some(Segment::Key(key)) => error.kind().found().as_ref() == Some(key),
            Some(Segment::Index(_)) | None => false,
        };
        if !is_key {
            values.extend(ids.filter_map(|id| Candidate::read(id)));
            // One too many in a list that names others.
            if let ([.., Segment::Index(_)], Some(Value::List(items))) = (
                path.segments(),
                get(tree, parent(path).segments()).map(Node::value),
            ) && path.segments().len() > 3
                && items.len() > 1
            {
                fixes.push(vec![Edit::Remove(path.clone())]);
            }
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
        // One of a few words: which one depends on the keys beside it.
        let words: Option<Vec<&str>> = match error.path().segments() {
            // A new id of a material: none of the names there are.
            segments if is_material_id(segments) => Some(Vec::new()),
            [Segment::Key(section), Segment::Index(_), Segment::Key(key)]
                if section == "components" && key == "type" =>
            {
                Some(self.subject.types.clone())
            }
            [.., Segment::Key(key)] if key == "dist" => {
                Some(crate::distribution::DISTRIBUTIONS.to_vec())
            }
            _ => {
                if let LoadErrorKind::UnknownValue { allowed, .. } = kind {
                    Some(allowed.iter().map(String::as_str).collect())
                } else {
                    None
                }
            }
        };
        if let Some(words) = words {
            return words.into_iter().map(Candidate::text).collect();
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

    /// What to write at the path itself, `own` being the rule's example: the value there
    /// in the shape wanted, the example, and values that go with the model.
    fn written(
        &self,
        error: &LoadError,
        tree: &Node,
        own: &[Candidate],
        values: &mut Vec<Candidate>,
    ) {
        let path = error.path();
        let here = get(tree, path.segments());
        // A name written with a space or the like: the same name as an id.
        let is_name =
            matches!(error.kind(), LoadErrorKind::InvalidId { .. }) || own.iter().any(is_variant);
        if let Some(Value::Str(text)) = here.map(Node::value).filter(|_| is_name) {
            values.extend(as_id(text).map(|id| Candidate::text(&id)));
        }
        // The text with the name or sign the message suggests.
        if let LoadErrorKind::Expression { text, error } | LoadErrorKind::Condition { text, error } =
            error.kind()
            && let Some(new) = error.replacement()
            && text.get(error.span().range()).is_some()
        {
            let mut text = text.clone();
            text.replace_range(error.span().range(), &new);
            values.push(Candidate::text(&text));
        }
        // A list where the one thing in it is wanted, and the other way round.
        if let (LoadErrorKind::WrongType { .. }, Some(item)) =
            (error.kind(), here.and_then(only_item))
        {
            values.push(Candidate::of(item));
        }
        if let (LoadErrorKind::WrongType { .. }, Some(item)) = (error.kind(), here)
            && own
                .iter()
                .any(|s| matches!(s.value.value(), Value::List(_)))
        {
            values.push(Candidate::of(&list(vec![item.clone()])));
        }
        for sample in own {
            // With the model's own names first: another mistake may hide that the sample's
            // are none of them.
            values.extend(self.names.fitted(&sample.value));
            values.push(sample.clone());
        }
        match path.segments() {
            // An id the flow uses and no component has.
            [Segment::Key(section), Segment::Index(_), Segment::Key(key)]
                if section == "components" && key == "id" =>
            {
                let missing = self.names.undeclared.iter();
                values.splice(0..0, missing.map(|id| Candidate::text(id)));
            }
            // Where the flow names a component.
            [Segment::Key(section), _, Segment::Index(_)]
            | [Segment::Key(section), _, Segment::Key(_), Segment::Index(_)]
                if section == "flow" =>
            {
                values.extend(self.names.ids.iter().map(|id| Candidate::text(id)));
            }
            [Segment::Key(section), _, Segment::Key(key)]
                if section == "flow" && (key == "from" || key == "to") =>
            {
                values.extend(self.names.ids.iter().map(|id| Candidate::text(id)));
            }
            segments if is_material_id(segments) => {
                let free = |id: &String| !names_one(&self.names.materials, id);
                let new = (2..=NAMES).map(|n| format!("material-{n}")).find(free);
                values.extend(new.map(|id| Candidate::text(&id)));
                let used = self.names.unlisted.iter();
                values.splice(0..0, used.map(|id| Candidate::text(id)));
            }
            // A material that is used and not listed.
            [Segment::Key(section), Segment::Index(_)] if section == "materials" => {
                let used = self.names.unlisted.iter();
                values.splice(
                    0..0,
                    used.filter_map(|id| Candidate::read(&format!("{{id: {id}, unit: parts}}"))),
                );
            }
            // Where a station names what it takes or makes.
            [.., Segment::Key(key)] if ["material", "produces", "takes"].contains(&&**key) => {
                values.extend(self.names.materials.iter().map(|id| Candidate::text(id)));
            }
            _ => {}
        }
        if own.iter().any(is_variant) {
            values.extend(self.names.variants.iter().map(|v| Candidate::text(v)));
        }
        values.extend(self.of_the_model(error, here));
        if own.iter().any(|s| is_quantity(&s.value)) {
            values.extend(beside(tree, path));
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
        let is_name = own
            .iter()
            .any(|s| matches!(error.kind(), LoadErrorKind::InvalidId { .. }) || is_variant(s));
        self.written(error, tree, &own, values);
        fixes.extend(misnamed(error, tree));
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
        if let Some(Value::Map(shares)) = here.map(Node::value)
            && (are_shares(shares) || is_lone_variant(segments, shares))
        {
            values.splice(0..0, made_whole(shares).iter().map(Candidate::of));
        }
        fixes.extend(
            other
                .drain(..)
                .filter(|fix| fix.iter().all(|e| self.names.adds(tree, e, error))),
        );
        fixes.extend(swapped(tree, path));
        fixes.extend(last_share(here, path));
        for sample in &own {
            if flow_entry.as_ref() == Some(path) {
                fixes.extend(self.names.rewritten(here, path, &sample.value));
            }
            fixes.extend(borrowed(here, path, &sample.value));
            fixes.extend(dropped(error, here, &sample.value));
            fixes.extend(nudged(here, path, &sample.value));
        }
        fixes.extend(levelled(here, path));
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
            // The example is the whole of something around the path: an entry, a list.
            for value in std::iter::once(sample.clone()).chain(self.names.fitted(&sample.value)) {
                let wider = around(tree, path, &value.value).into_iter();
                fixes.extend(
                    wider.filter(|fix| fix.iter().all(|e| self.names.adds(tree, e, error))),
                );
            }
        }
        // An optional part with nothing else in it, such as an empty `setup`.
        let alone = |depth: &usize| match get(tree, &segments[..*depth]).map(Node::value) {
            Some(Value::Map(entries)) => entries
                .iter()
                .all(|e| Some(&Segment::Key(e.key().to_owned())) == segments.get(*depth)),
            Some(Value::List(items)) => items.len() <= 1,
            Some(
                Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_),
            )
            | None => false,
        };
        fixes.extend(
            (3..segments.len())
                .rev()
                .take_while(alone)
                .map(|depth| vec![Edit::Remove(FieldPath::from(segments[..depth].to_vec()))]),
        );
    }
}

/// Whether a node is one value, not a list or a mapping with something in it.
fn is_scalar(node: &Node) -> bool {
    match node.value() {
        Value::List(items) => items.is_empty(),
        Value::Map(entries) => entries.is_empty(),
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => true,
    }
}

/// Whether a value is a number or one with a unit, such as `40s`: what a rule may refuse
/// for its size.
fn is_quantity(node: &Node) -> bool {
    match node.value() {
        Value::Int(_) | Value::Float(_) => true,
        Value::Str(text) => text.trim().starts_with(|c: char| c.is_ascii_digit()),
        Value::Null | Value::Bool(_) | Value::List(_) | Value::Map(_) => false,
    }
}

/// Whether each value of a mapping is a share, such as `60%`.
fn are_shares(entries: &[Entry]) -> bool {
    entries.len() > 1
        && entries
            .iter()
            .all(|e| is_quantity(e.value()) && str_of(e.value()).is_some_and(|t| t.ends_with('%')))
}

/// Whether these are the `variants` of a Source with one share, which must be all of it.
fn is_lone_variant(segments: &[Segment], entries: &[Entry]) -> bool {
    matches!(segments.last(), Some(Segment::Key(key)) if key == "variants")
        && entries.len() == 1
        && entries.iter().all(|e| percent_of(e.value()).is_some())
}

/// The one thing in a list, if it holds no other.
fn only_item(list: &Node) -> Option<&Node> {
    let Value::List(items) = list.value() else {
        return None;
    };
    let (first, rest) = items.split_first()?;
    let text = flow_text(first);
    rest.iter().all(|i| flow_text(i) == text).then_some(first)
}

/// How many quantities differ from `old` to `new`; `None` if anything else does.
fn changed(old: &Node, new: &Node) -> Option<usize> {
    match (old.value(), new.value()) {
        (Value::Map(old), Value::Map(new)) => {
            let shares = are_shares(old);
            let after: BTreeMap<&str, &Node> = new.iter().map(|e| (e.key(), e.value())).collect();
            old.iter().try_fold(0, |sum, entry| {
                let after = after.get(entry.key())?;
                let here = changed(entry.value(), after)?;
                Some(if shares { 0 } else { sum + here })
            })
        }
        (Value::List(old), Value::List(new)) => {
            let mut after: BTreeMap<String, usize> = BTreeMap::new();
            for item in new {
                *after.entry(flow_text(item)).or_default() += 1;
            }
            // Each as often as it was.
            let mut kept = |item: &Node| {
                let left = after.get_mut(&flow_text(item)).filter(|left| **left > 0);
                left.map(|left| *left -= 1).is_some()
            };
            old.iter().all(&mut kept).then_some(0)
        }
        (_, Value::List(items)) => items
            .iter()
            .any(|item| flow_text(item) == flow_text(old))
            .then_some(0),
        _ if flow_text(old) == flow_text(new) => Some(0),
        _ if is_quantity(old) && is_quantity(new) => Some(1),
        (Value::Null, _) => Some(0),
        _ => None,
    }
}

/// Whether a path is that of the id of a material or a product.
fn is_material_id(segments: &[Segment]) -> bool {
    matches!(segments, [Segment::Key(section), Segment::Index(_), Segment::Key(key)]
        if (section == "materials" || section == "products") && key == "id")
}

/// Whether a path is that of what one variant has of its own, such as its time in
/// `cycle_time_by_variant`: its last key is the variant's name.
fn is_by_variant(segments: &[Segment]) -> bool {
    matches!(segments, [.., Segment::Key(map), Segment::Key(_)] if map.ends_with("_by_variant"))
}

/// The variant `error` is about, if no Source declares it and it has something of its own.
fn undeclared_variant(error: &LoadError) -> Option<&str> {
    let segments = error.path().segments();
    let Some(Segment::Key(name)) = segments.last().filter(|_| is_by_variant(segments)) else {
        return None;
    };
    let is_it = if let LoadErrorKind::UnknownValue { found, .. } = error.kind() {
        found == name
    } else if let LoadErrorKind::NotAllowed { example, .. } = error.kind() {
        // Another rule refuses the value there, and its example is one, not a name.
        Candidate::read(example)
            .is_some_and(|c| str_of(&c.value).is_some() && !is_quantity(&c.value))
    } else {
        false
    };
    is_it.then_some(name)
}

/// Whether one of `names` is `id`, ignoring case.
fn names_one(names: &[String], id: &str) -> bool {
    names.iter().any(|name| name.eq_ignore_ascii_case(id))
}

/// Whether a sample is the name of a variant.
fn is_variant(sample: &Candidate) -> bool {
    str_of(&sample.value).is_some_and(|t| SAMPLE_VARIANTS.contains(&t))
}

/// For a missing key, one beside it with a close name, given the right one: a misspelt
/// key that no other error names.
fn misnamed(error: &LoadError, tree: &Node) -> Vec<Vec<Edit>> {
    let LoadErrorKind::MissingField { field, .. } = error.kind() else {
        return Vec::new();
    };
    let parent = parent(error.path());
    let Some(Value::Map(entries)) = get(tree, parent.segments()).map(Node::value) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| suggest(e.key(), [*field]).is_some())
        .filter_map(|e| {
            let from = parent.child(Segment::Key(e.key().to_owned()));
            renamed(tree, &from, field)
        })
        .collect()
}

/// Values for `path` that go with the ones beside it: the share left of 100 %, a time of
/// day a quarter of an hour before or after another, and each other quantity as it is,
/// doubled and halved.
fn beside(tree: &Node, path: &FieldPath) -> Vec<Candidate> {
    let around = get(tree, parent(path).segments()).map(Node::value);
    let (Some(Value::Map(entries)), Some(Segment::Key(key))) = (around, path.segments().last())
    else {
        return Vec::new();
    };
    let others: Vec<&str> = entries
        .iter()
        .filter(|e| e.key() != key)
        .filter_map(|e| str_of(e.value()))
        .collect();
    let percents: Option<Vec<f64>> = others
        .iter()
        .map(|t| t.trim().strip_suffix('%')?.trim().parse().ok())
        .collect();
    if let Some(percents) = percents.filter(|p| !p.is_empty()) {
        let rest = 100.0 - percents.iter().sum::<f64>();
        return (rest > 0.0)
            .then(|| Candidate::text(&format!("{}%", decimal(rest))))
            .into_iter()
            .collect();
    }
    let mut out = Vec::new();
    for other in others.into_iter().take(NAMES) {
        if let Some(minutes) = minutes_of(other) {
            let near = [minutes + 15, minutes - 15].into_iter();
            out.extend(
                near.filter(|m| (0..24 * 60).contains(m))
                    .map(|m| Candidate::text(&format!("{:02}:{:02}", m / 60, m % 60))),
            );
            continue;
        }
        let unit = other.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let number: Option<f64> = other[..other.len() - unit.len()].parse().ok();
        if let Some(number) = number {
            out.extend([1.0, 2.0, 0.5].map(|by| {
                let text = format!("{}{unit}", decimal(number * by));
                Candidate::text(&text)
            }));
        }
    }
    out
}

/// The minutes since midnight of a time of day such as `06:00`.
fn minutes_of(text: &str) -> Option<i32> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.len() != 2 || minutes.len() != 2 {
        return None;
    }
    Some(hours.parse::<i32>().ok()? * 60 + minutes.parse::<i32>().ok()?)
}

/// A number as a person writes it, with at most six decimals.
fn decimal(number: f64) -> String {
    let text = format!("{number:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Each quantity of the mapping at `path` as `sample` has it, one at a time.
fn nudged(here: Option<&Node>, path: &FieldPath, sample: &Node) -> Vec<Vec<Edit>> {
    let (Some(Value::Map(there)), Value::Map(entries)) = (here.map(Node::value), sample.value())
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| {
            is_quantity(e.value())
                && there
                    .iter()
                    .any(|t| t.key() == e.key() && is_quantity(t.value()))
        })
        .map(|e| {
            let at = path.child(Segment::Key(e.key().to_owned()));
            vec![Edit::Set(at, e.value().clone())]
        })
        .collect()
}

/// Each quantity of the mapping at `path` as another one of it, the last first: a `max`
/// below its `mode`, or an ideal time above the mean.
fn levelled(here: Option<&Node>, path: &FieldPath) -> Vec<Vec<Edit>> {
    let Some(Value::Map(entries)) = here.map(Node::value) else {
        return Vec::new();
    };
    let quantities: Vec<&Entry> = entries
        .iter()
        .filter(|e| is_quantity(e.value()))
        .take(NAMES)
        .collect();
    quantities
        .iter()
        .rev()
        .flat_map(|e| {
            let at = path.child(Segment::Key(e.key().to_owned()));
            quantities
                .iter()
                .filter(|other| flow_text(other.value()) != flow_text(e.value()))
                .map(move |other| vec![Edit::Set(at.clone(), other.value().clone())])
        })
        .take(TRIALS_PER_ERROR / 2)
        .collect()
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

/// The chain `path` is in, ended there: each later component taken out.
fn cut_after(tree: &Node, path: &FieldPath) -> Option<Vec<Edit>> {
    let [entry @ .., Segment::Index(at)] = path.segments() else {
        return None;
    };
    let Value::List(chain) = get(tree, entry)?.value() else {
        return None;
    };
    let chain_at = FieldPath::from(entry.to_vec());
    (entry.len() == 2 && *at > 0 && at + 1 < chain.len()).then(|| {
        (at + 1..chain.len())
            .rev()
            .map(|i| Edit::Remove(chain_at.child(Segment::Index(i))))
            .collect()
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

/// The one key of the entry at an error that the message names, taken out, if `sample`,
/// the rule's version of the entry, does without it. Of two that exclude each other,
/// which stays is the modeller's.
fn dropped(error: &LoadError, here: Option<&Node>, sample: &Node) -> Option<Vec<Edit>> {
    let (Value::Map(old), Value::Map(new)) = (here?.value(), sample.value()) else {
        return None;
    };
    let found = error.kind().found()?;
    let mut named = old
        .iter()
        .map(Entry::key)
        .filter(|key| found.contains(&format!("`{key}`")));
    let key = named.next().filter(|_| named.next().is_none())?;
    new.iter().all(|entry| entry.key() != key).then(|| {
        let at = error.path().child(Segment::Key(key.to_owned()));
        vec![Edit::Remove(at)]
    })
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
            variants_named(component, &mut add);
            let Some(id) = text_at(component, "id") else {
                continue;
            };
            if types.insert(text_at(component, "type")) {
                ids.push(id.to_owned());
            } else {
                rest.push(id.to_owned());
            }
        }
        for (_, tree) in subject.files {
            let products = tree.as_ref().map(|tree| list_at(tree, "products"));
            for product in products.into_iter().flatten() {
                quantities_by_variant(product).for_each(&mut add);
            }
        }
        let mut made = BTreeSet::new();
        for tree in subject.files.iter().filter_map(|(_, t)| t.as_ref()) {
            let mut add = |name: &str| {
                made.insert(name.to_owned());
            };
            for component in components(tree) {
                variants_made(component, &mut add);
            }
            let orders = list_at(tree, "orders").iter();
            orders
                .filter_map(|order| text_at(order, "variant"))
                .for_each(add);
        }
        let declared: BTreeSet<String> = ids.iter().chain(&rest).cloned().collect();
        let mut undeclared = Vec::new();
        for tree in subject.files.iter().filter_map(|(_, t)| t.as_ref()) {
            in_flow(tree, &mut undeclared);
        }
        undeclared.retain(|id| !declared.contains(id));
        undeclared.truncate(NAMES);
        ids.truncate(NAMES);
        rest.truncate(NAMES);
        ids.append(&mut rest);
        let mut materials: Vec<String> = subject
            .files
            .iter()
            .filter_map(|(_, tree)| tree.as_ref())
            .flat_map(|tree| ["materials", "products"].map(|section| child(tree, section)))
            .filter_map(|section| match section?.value() {
                Value::List(entries) => Some(entries),
                Value::Null
                | Value::Bool(_)
                | Value::Int(_)
                | Value::Float(_)
                | Value::Str(_)
                | Value::Map(_) => None,
            })
            .flatten()
            .filter_map(|entry| text_at(entry, "id").map(str::to_owned))
            .collect();
        let mut unlisted = Vec::new();
        for tree in subject.files.iter().filter_map(|(_, t)| t.as_ref()) {
            materials_used(tree, &mut unlisted);
        }
        let listed: BTreeSet<String> = materials.iter().cloned().collect();
        unlisted.retain(|id| !listed.contains(id));
        unlisted.truncate(NAMES);
        materials.truncate(NAMES);
        Self {
            ids,
            declared,
            undeclared,
            variants,
            made,
            materials,
            listed,
            unlisted,
        }
    }

    /// The variant that is meant by `name`, which none has: the one it differs from by
    /// case, or the only closest one. Short names, and names that differ in a number,
    /// such as `v3` and `v2`, are of two variants and not one of them misspelt.
    fn variant_meant(&self, name: &str) -> Option<&str> {
        let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
        let mut same = self.made.iter().filter(|v| v.eq_ignore_ascii_case(name));
        if let Some(variant) = same.next() {
            return same.next().is_none().then_some(variant);
        }
        let length = name.chars().count();
        if length < 4 {
            return None;
        }
        let mut close: Vec<(usize, &String)> = self
            .made
            .iter()
            .map(|variant| (edit_distance(name, variant), variant))
            .filter(|(distance, _)| *distance <= length / 3)
            .collect();
        close.sort();
        match close[..] {
            [(least, _), (next, _), ..] if least == next => None,
            [(_, variant), ..] => (digits(variant) == digits(name)).then_some(variant),
            [] => None,
        }
    }

    /// Whether `new` at `path`, in the place of what an error refuses, loses nothing else
    /// the modeller wrote: one value may be another; an entry or a list keeps its keys,
    /// names and items, and at most one of its quantities changes, or its shares. A
    /// parameter written in the wrong shape, such as counts for an order of release, may
    /// be another value, if that keeps the components and variants it names.
    fn keeps(&self, tree: &Node, path: &FieldPath, new: &Node) -> bool {
        let Some(old) = get(tree, path.segments()).filter(|old| !is_scalar(old)) else {
            return true;
        };
        if only_item(old).is_some_and(|item| flow_text(item) == flow_text(new))
            || changed(old, new).is_some_and(|quantities| quantities <= 1)
        {
            return true;
        }
        let in_shape = matches!(
            (old.value(), new.value()),
            (Value::List(_), Value::List(_)) | (Value::Map(_), Value::Map(_))
        );
        let mut said = Vec::new();
        strings(old, &mut said);
        let flat = match old.value() {
            Value::List(items) => items.iter().all(is_scalar),
            Value::Map(entries) => entries.iter().all(|e| is_scalar(e.value())),
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => true,
        };
        let is_parameter =
            path.segments().len() > 1 && matches!(path.segments().last(), Some(Segment::Key(_)));
        let mut after = Vec::new();
        strings(new, &mut after);
        let after: BTreeSet<String> = after.into_iter().collect();
        is_parameter
            && flat
            && !in_shape
            && said
                .iter()
                .filter(|name| {
                    self.declared.contains(*name)
                        || self.variants.contains(name)
                        || self.listed.contains(*name)
                })
                .all(|name| after.contains(name))
    }

    /// The edge at `path` made into `sample`, key by key, such as its `to` into a `split`:
    /// what it lacks set, then what `sample` has no place for removed. `None` if a value
    /// they share differs, or if a component that goes is not named again. Only for edges:
    /// they have a handful of keys, each a rule's own, and the rule built `sample` from this
    /// one.
    fn rewritten(&self, here: Option<&Node>, path: &FieldPath, sample: &Node) -> Option<Vec<Edit>> {
        let (Value::Map(old), Value::Map(new)) = (here?.value(), sample.value()) else {
            return None;
        };
        let at = |entry: &Entry| path.child(Segment::Key(entry.key().to_owned()));
        let (mut sets, mut removes, mut gone) = (Vec::new(), Vec::new(), Vec::new());
        for entry in new {
            match old.iter().find(|o| o.key() == entry.key()) {
                Some(kept) if flow_text(kept.value()) != flow_text(entry.value()) => return None,
                Some(_) => {}
                None => sets.push(Edit::Set(at(entry), entry.value().clone())),
            }
        }
        for entry in old {
            if new.iter().all(|n| n.key() != entry.key()) {
                strings(entry.value(), &mut gone);
                removes.push(Edit::Remove(at(entry)));
            }
        }
        let mut said = Vec::new();
        strings(sample, &mut said);
        let said: BTreeSet<String> = said.into_iter().collect();
        let named = |name: &String| !self.declared.contains(name) || said.contains(name);
        (!sets.is_empty() && !removes.is_empty() && gone.iter().all(named)).then(|| {
            sets.append(&mut removes);
            sets
        })
    }

    /// Whether a change writes something new, or over nothing it does not keep.
    fn adds(&self, tree: &Node, edit: &Edit, error: &LoadError) -> bool {
        match edit {
            Edit::Set(at, value) if at == error.path() => self.keeps(tree, at, value),
            Edit::Set(at, value) => get(tree, at.segments())
                .is_none_or(|old| changed(old, value).is_some_and(|quantities| quantities <= 1)),
            Edit::Remove(_) => true,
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
        let foreign_materials: Vec<&String> = words
            .iter()
            .filter(|w| SAMPLE_MATERIALS.contains(&w.as_str()) && !self.materials.contains(w))
            .collect();
        let mut out = Vec::new();
        if changed {
            out.push(Candidate::of(&sample));
        }
        if !foreign_materials.is_empty() {
            for materials in choices(&self.materials, foreign_materials.len())
                .into_iter()
                .take(NAMES)
            {
                let names: Vec<(&str, &str)> = foreign_materials
                    .iter()
                    .zip(materials)
                    .map(|(old, new)| (old.as_str(), new))
                    .collect();
                out.extend(replaced(&sample, &names).as_ref().map(Candidate::of));
            }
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
                out.extend(replaced(&sample, &names).as_ref().map(Candidate::of));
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
    let texts: Vec<&str> = items.iter().map(str_of).collect::<Option<_>>()?;
    // A section's list, such as a chain of the flow, has an order of its own.
    if at.segments().first() == Some(&Segment::Key("flow".to_owned())) {
        return None;
    }
    // One written twice goes by a step that says so.
    let mut seen = BTreeSet::new();
    let again: Vec<usize> = (0..texts.len())
        .filter(|i| !seen.insert(texts[*i]))
        .collect();
    if !again.is_empty() {
        let remove = |i: usize| Edit::Remove(at.child(Segment::Index(i)));
        return Some(again.into_iter().rev().map(remove).collect());
    }
    let sorted = seen.into_iter().map(str_node).collect();
    Some(vec![Edit::Set(at, list(sorted))])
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
            // The items of a part of one leave the chain, as steps that say so.
            let item = |i: usize| Edit::Remove(entry.child(Segment::Index(i)));
            if *at == 1 && chain.len() > 2 {
                return vec![vec![item(0)]];
            }
            if at + 1 == chain.len() && chain.len() > 2 {
                return vec![vec![item(*at)]];
            }
            if chain.len() == 2 {
                return vec![remove];
            }
            let (before, after) = chain.split_at(*at);
            let edits = [(before, *index), (after, next)].map(|(part, at)| {
                Edit::Set(
                    FieldPath::from(vec![Segment::Key("flow".to_owned()), Segment::Index(at)]),
                    list(part.to_vec()),
                )
            });
            vec![edits.to_vec()]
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
/// naming it are cut there. `None` if one of them says more than where units go, such as a
/// condition, or goes where `edge` does not: that would be lost.
fn merged(tree: &Node, edge: &Node) -> Option<Vec<Edit>> {
    let from = text_at(edge, "from")?;
    let targets: Vec<&str> = match child(edge, "to")?.value() {
        Value::List(items) => items.iter().filter_map(str_of).collect(),
        Value::Str(one) => vec![one],
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Map(_) => {
            return None;
        }
    };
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
                let goes = |i: usize| str_of(&chain[i + 1]).is_some_and(|t| targets.contains(&t));
                if !(0..chain.len()).filter(|i| leaves(*i)).all(goes) {
                    return None;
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
            Value::Map(keys) if text_at(entry, "from") == Some(from) => {
                let mut to = Vec::new();
                strings(child(entry, "to")?, &mut to);
                if keys.len() > 2 || !to.iter().all(|t| targets.contains(&t.as_str())) {
                    return None;
                }
                Vec::new()
            }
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
    let splits = made_whole(shares);
    if *path == at {
        values.splice(0..0, splits.iter().map(Candidate::of));
        return Vec::new();
    }
    splits
        .into_iter()
        .map(|split| vec![Edit::Set(at.clone(), split)])
        .collect()
}

/// The number of a share such as `5%`.
fn percent_of(share: &Node) -> Option<f64> {
    let text = str_of(share)?.trim().strip_suffix('%')?;
    text.trim().parse().ok()
}

/// The last `share` of a list of entries made to fit the others, above 0.
fn last_share(here: Option<&Node>, path: &FieldPath) -> Option<Vec<Edit>> {
    let Value::List(entries) = here?.value() else {
        return None;
    };
    let shares: Option<Vec<f64>> = entries
        .iter()
        .map(|entry| child(entry, "share").and_then(percent_of))
        .collect();
    let shares = shares?;
    let (_, others) = shares.split_last()?;
    let rest = 100.0 - others.iter().sum::<f64>();
    (rest > 0.0 && others.iter().all(|x| *x > 0.0)).then(|| {
        let at = path
            .child(Segment::Index(others.len()))
            .child(Segment::Key("share".to_owned()));
        vec![Edit::Set(at, str_node(&format!("{}%", decimal(rest))))]
    })
}

/// The same names with the last share made to fit, then with even shares.
fn made_whole(shares: &[Entry]) -> Vec<Node> {
    let written: Vec<f64> = shares
        .iter()
        .map(|s| percent_of(s.value()).unwrap_or(0.0))
        .collect();
    let with = |percents: Vec<String>| {
        let entries = shares
            .iter()
            .zip(percents)
            .map(|(s, percent)| Entry::new(s.key().to_owned(), s.key_start(), str_node(&percent)));
        Node::new(Value::Map(entries.collect()), at_start(), at_start())
    };
    let percent = |x: f64| format!("{}%", decimal(x));
    let mut splits = Vec::new();
    if let Some((_, others)) = written.split_last() {
        let rest = 100.0 - others.iter().sum::<f64>();
        if rest > 0.0 && others.iter().all(|x| *x > 0.0) {
            let all = others.iter().copied().chain([rest]).map(percent).collect();
            splits.push(with(all));
        }
    }
    // An empty `split` has no names to share among.
    if shares.is_empty() {
        return splits;
    }
    let (each, over) = (100 / shares.len(), 100 % shares.len());
    if each > 0 {
        let even = (0..shares.len()).map(|i| format!("{}%", each + usize::from(i < over)));
        splits.push(with(even.collect()));
    }
    splits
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

/// How many edges the flow of a file has: one for each pair of an entry.
fn edges(root: &Node) -> usize {
    let Some(Value::List(entries)) = child(root, "flow").map(Node::value) else {
        return 0;
    };
    let names = |entry: &Node, key: &str| match child(entry, key).map(Node::value) {
        Some(Value::List(items)) => items.len(),
        Some(Value::Map(entries)) => entries.len(),
        Some(_) => 1,
        None => 0,
    };
    entries
        .iter()
        .map(|entry| {
            let to = names(entry, "to").max(names(entry, "split"));
            names(entry, "from").saturating_mul(to)
        })
        .fold(0, usize::saturating_add)
}

/// A component that another repeats word for word, taken out.
fn written_twice(tree: &Node, id: &FieldPath) -> Option<Vec<Edit>> {
    let entry = parent(id);
    let text = flow_text(get(tree, entry.segments())?);
    let same = components(tree)
        .iter()
        .filter(|other| flow_text(other) == text);
    (same.count() > 1).then(|| vec![Edit::Remove(entry)])
}

/// The ids the flow of a file names.
fn in_flow(root: &Node, out: &mut Vec<String>) {
    let Some(Value::List(entries)) = child(root, "flow").map(Node::value) else {
        return;
    };
    for entry in entries {
        if let Value::List(chain) = entry.value() {
            out.extend(chain.iter().filter_map(str_of).map(str::to_owned));
            continue;
        }
        for key in ["from", "to"] {
            if let Some(ids) = child(entry, key) {
                strings(ids, out);
            }
        }
        if let Some(Value::Map(targets)) = child(entry, "split").map(Node::value) {
            out.extend(targets.iter().map(|target| target.key().to_owned()));
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|id| seen.insert(id.clone()));
}

/// The entries of the list at `key` of a mapping, none if it is no list.
fn list_at<'n>(entry: &'n Node, key: &str) -> &'n [Node] {
    match child(entry, key).map(Node::value) {
        Some(Value::List(items)) => items,
        Some(
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::Map(_),
        )
        | None => &[],
    }
}

/// The lines of what a Split gives, or of a product's parts list.
fn lines_of(entry: &Node) -> impl Iterator<Item = &Node> {
    list_at(entry, "gives").iter().chain(list_at(entry, "bom"))
}

/// Gives `add` each variant a Source makes.
fn variants_made(component: &Node, add: &mut impl FnMut(&str)) {
    match child(component, "variants").map(Node::value) {
        Some(Value::Map(shares)) => shares.iter().for_each(|share| add(share.key())),
        Some(Value::List(names)) => names.iter().filter_map(str_of).for_each(&mut *add),
        Some(Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_))
        | None => {}
    }
    if let Some(Value::List(runs)) = child(component, "sequence").map(Node::value) {
        for run in runs {
            if let Some(name) = str_of(run).or_else(|| text_at(run, "variant")) {
                add(name);
            }
        }
    }
}

/// Gives `add` each variant a component names: those a Source makes, and those with a time,
/// a changeover or a quantity of their own, declared somewhere or meant to be.
fn variants_named(component: &Node, add: &mut impl FnMut(&str)) {
    variants_made(component, add);
    if let Some(Value::Map(times)) = child(component, "cycle_time_by_variant").map(Node::value) {
        for time in times {
            add(time.key());
        }
    }
    quantities_by_variant(component).for_each(&mut *add);
    if let Some(Value::List(changes)) = child(component, "setup")
        .and_then(|setup| child(setup, "matrix"))
        .map(Node::value)
    {
        let ends = changes
            .iter()
            .flat_map(|change| [text_at(change, "from"), text_at(change, "to")]);
        ends.flatten()
            .filter(|name| *name != "default")
            .for_each(&mut *add);
    }
}

/// The variants that the lines of `entry` give a quantity of their own.
fn quantities_by_variant(entry: &Node) -> impl Iterator<Item = &str> {
    lines_of(entry)
        .filter_map(|line| match child(line, "qty_by_variant")?.value() {
            Value::Map(quantities) => Some(quantities),
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::List(_) => None,
        })
        .flatten()
        .map(Entry::key)
        .filter(|name| *name != "default")
}

/// The ids a file uses for materials and products, each once: what is made and used up by
/// its components, and what its parts lists name.
fn materials_used(root: &Node, out: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for entry in components(root).iter().chain(list_at(root, "products")) {
        let own = ["material", "takes", "produces"].map(|key| text_at(entry, key));
        let listed = lines_of(entry).map(|line| text_at(line, "material"));
        for id in own.into_iter().chain(listed).flatten() {
            if seen.insert(id.to_owned()) {
                out.push(id.to_owned());
            }
        }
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
    fn collect<'n>(node: &'n Node, seen: &mut BTreeSet<&'n str>, out: &mut Vec<String>) {
        match node.value() {
            Value::Str(text) => {
                if seen.insert(text) {
                    out.push(text.clone());
                }
            }
            Value::List(items) => items.iter().for_each(|i| collect(i, seen, out)),
            Value::Map(entries) => {
                for entry in entries {
                    if seen.insert(entry.key()) {
                        out.push(entry.key().to_owned());
                    }
                    collect(entry.value(), seen, out);
                }
            }
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) => {}
        }
    }
    collect(node, &mut BTreeSet::new(), out);
}

/// `node` with each text and key of `names` replaced; `None` if a mapping then has a key
/// twice, which no file may.
fn replaced(node: &Node, names: &[(&str, &str)]) -> Option<Node> {
    let name = |text: &str| {
        names
            .iter()
            .find(|(old, _)| *old == text)
            .map_or(text, |(_, new)| *new)
            .to_owned()
    };
    let value = match node.value() {
        Value::Str(text) => Value::Str(name(text)),
        Value::List(items) => Value::List(
            items
                .iter()
                .map(|i| replaced(i, names))
                .collect::<Option<_>>()?,
        ),
        Value::Map(entries) => {
            let mut keys = BTreeSet::new();
            let entries = entries.iter().map(|e| {
                let (key, value) = (name(e.key()), replaced(e.value(), names)?);
                let first = keys.insert(key.clone());
                first.then(|| Entry::new(key, e.key_start(), value))
            });
            Value::Map(entries.collect::<Option<_>>()?)
        }
        other @ (Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_)) => other.clone(),
    };
    Some(Node::new(value, node.start(), node.end()))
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
