//! The fixes the loop rules suggest (ADR-0023 §8). Each is built from the model's own
//! ids, and a fix that moves a return target is tried on the flow first, so that
//! following an error's example fixes that error.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use taktsim_model::{Component as Entry, ComponentRef, Document, Edge, Json, Segment};

use super::{LoopPart, StationFacts};

/// What each component of a document states, by id, with its type.
type Facts<'a> = BTreeMap<&'a str, (&'a str, StationFacts)>;

/// The most stations tried as a loop's return target, so that a large model that
/// breaks the rule is still checked quickly.
const MAX_TRIES: usize = 64;

/// The most ids a message lists before it counts the rest.
const MAX_NAMED: usize = 6;

/// A reference of a flow and the id it names instead, or `None` to leave it out.
pub(super) type Move<'r, 'a> = (&'r ComponentRef, Option<&'a str>);

/// A flow as ids, with some references naming other ids: what the loop rules read.
struct Sketch<'a> {
    /// Each edge: its sources, its targets, and whether it is a split.
    edges: Vec<(Vec<&'a str>, Vec<&'a str>, bool)>,
}

/// The targets of an edge in a sketch, `None` if they cannot be written so: an id
/// twice, or where the edge starts.
fn written<'a>(from: &[&str], to: Vec<&'a str>) -> Option<Vec<&'a str>> {
    let mut seen: Vec<&str> = Vec::with_capacity(to.len());
    for id in to {
        if seen.contains(&id) || from.contains(&id) {
            return None;
        }
        seen.push(id);
    }
    Some(seen)
}

impl<'a> Sketch<'a> {
    /// The flow of `document`, each reference in `moves` naming its new id, or left
    /// out for `None`. `None` if a move cannot be written so: it names a target twice
    /// on one edge, sends an edge to where it starts, leaves a `split` or a `choose`
    /// with one target, or is an inner id of a chain, where the next edge starts too.
    fn moved(document: &'a Document, moves: &[Move<'_, 'a>]) -> Option<Self> {
        let mut edges = Vec::with_capacity(document.flow().len());
        for edge in document.flow() {
            let from: Vec<&str> = edge.from().iter().map(ComponentRef::id).collect();
            if starts_where_moved(edge, moves.iter().map(|(at, _)| *at)) {
                return None;
            }
            let mut to: Vec<&str> = Vec::with_capacity(edge.to().len());
            let mut left_out = false;
            for target in edge.to() {
                match moves.iter().find(|(at, _)| std::ptr::eq(*at, target)) {
                    Some((_, None)) => left_out = true,
                    Some((_, Some(id))) => to.push(*id),
                    None => to.push(target.id()),
                }
            }
            let changed = moves
                .iter()
                .any(|(at, _)| edge.to().iter().any(|t| std::ptr::eq(*at, t)));
            let to = if changed { written(&from, to)? } else { to };
            let ruled = edge.split().is_some() || edge.choose().is_some();
            if left_out && (to.is_empty() || (ruled && to.len() < 2)) {
                return None;
            }
            edges.push((from, to, edge.split().is_some()));
        }
        Some(Self { edges })
    }

    /// The flow of `document` with `edge` going to `to` instead, as a split if
    /// `split`; `None` if those targets cannot be written so.
    fn rewritten(
        document: &'a Document,
        edge: &Edge,
        to: Vec<&'a str>,
        split: bool,
    ) -> Option<Self> {
        let mut to = Some(to);
        let mut edges = Vec::with_capacity(document.flow().len());
        for each in document.flow() {
            let from: Vec<&str> = each.from().iter().map(ComponentRef::id).collect();
            let (targets, is_split) = match to.take_if(|_| std::ptr::eq(each, edge)) {
                Some(new) => (written(&from, new)?, split),
                None => (
                    each.to().iter().map(ComponentRef::id).collect(),
                    each.split().is_some(),
                ),
            };
            edges.push((from, targets, is_split));
        }
        Some(Self { edges })
    }

    /// The part `id` is in, where every component reaches every other, with the
    /// targets of each component; no members if `id` is in no loop.
    fn part_of(&self, id: &'a str) -> (BTreeMap<&'a str, Vec<&'a str>>, BTreeSet<&'a str>) {
        let mut down: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut up: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (from, to, _) in &self.edges {
            for f in from {
                for t in to {
                    down.entry(f).or_default().push(t);
                    up.entry(t).or_default().push(f);
                }
            }
        }
        let ahead = reached(&down, id);
        let members: BTreeSet<&str> = reached(&up, id).intersection(&ahead).copied().collect();
        (down, members)
    }

    /// The gates of a part: members whose leaving edges are all exit edges.
    fn gates_of(&self, members: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
        let outside = |id: &&str| !members.contains(id);
        let mut gates: BTreeSet<&str> = members.clone();
        for (from, to, split) in &self.edges {
            let exit = to.iter().all(outside) || (*split && to.iter().any(outside));
            if !exit {
                for f in from {
                    gates.remove(f);
                }
            }
        }
        gates
    }

    /// Whether the loop through `target` keeps the rules `check_loops` reads: every
    /// cycle passes a gate, every way back and every new part enters at `target`,
    /// which takes returns, and every component states its places, which fit a count.
    fn loop_holds(&self, target: &'a str, facts: &Facts<'_>) -> bool {
        let (down, members) = self.part_of(target);
        if !members.contains(target) {
            return false;
        }
        let gates = self.gates_of(&members);
        for (from, to, _) in &self.edges {
            let back_or_new = from
                .iter()
                .any(|f| gates.contains(f) || !members.contains(f));
            if back_or_new && to.iter().any(|t| members.contains(t) && *t != target) {
                return false;
            }
        }
        let places = members.iter().try_fold(0_u64, |sum, id| {
            facts
                .get(id)
                .and_then(|(_, stated)| stated.places)
                .and_then(|places| sum.checked_add(places))
        });
        let takes_returns = facts
            .get(target)
            .is_some_and(|(_, stated)| stated.takes_returns);
        takes_returns && places.is_some() && acyclic(&down, &members, &gates)
    }

    /// How a change at `id` leaves its loop: [`Grade::Holds`] if `id` is in no loop or
    /// its loop keeps every rule, [`Grade::Gate`] if `id` is a gate of it, else
    /// [`Grade::Closed`].
    fn grade_around(&self, id: &'a str, facts: &Facts<'_>) -> Grade {
        let (_, members) = self.part_of(id);
        if !members.contains(id) {
            return Grade::Holds;
        }
        let gates = self.gates_of(&members);
        let mut back: BTreeSet<&str> = BTreeSet::new();
        for (from, to, _) in &self.edges {
            if from.iter().any(|f| gates.contains(f)) {
                back.extend(to.iter().copied().filter(|t| members.contains(t)));
            }
        }
        match back.iter().next() {
            Some(target) if back.len() == 1 && self.loop_holds(target, facts) => Grade::Holds,
            Some(_) | None if gates.contains(id) => Grade::Gate,
            Some(_) | None => Grade::Closed,
        }
    }
}

/// How well a fix for a loop without an exit leaves the loop, worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Grade {
    /// The component still closes a cycle without a gate.
    Closed,
    /// The component is a gate, though the loop may break another rule.
    Gate,
    /// The loop keeps every rule, or there is none.
    Holds,
}

/// Whether `edge` starts at a reference in `moved`: an inner id of a chain, so moving
/// it would move the start of the next edge too.
fn starts_where_moved<'r>(edge: &Edge, mut moved: impl Iterator<Item = &'r ComponentRef>) -> bool {
    moved.any(|at| edge.from().iter().any(|f| at.path() == f.path()))
}

/// How a loop without an exit ends, at the edge that keeps it closed.
pub(super) enum Ending<'a> {
    /// This reference names an id that ends a path instead.
    Replace(&'a ComponentRef),
    /// The edge becomes a split back to this reference, the rest leaving the loop.
    Split(&'a ComponentRef, String),
}

/// The fix for a loop without an exit that `edge`, from `from`, keeps closed: a
/// reference of it named `end` instead, or the edge as a split with one way back.
/// Each is tried on the flow, and the first that leaves the loop best is chosen.
pub(super) fn ending<'a>(
    document: &'a Document,
    part: &LoopPart<'_>,
    (from, edge): (&'a str, &'a Edge),
    end: &'a str,
    facts: &Facts<'_>,
) -> Option<Ending<'a>> {
    let inside: Vec<&ComponentRef> = edge
        .to()
        .iter()
        .filter(|to| part.members.contains(to.id()))
        .collect();
    let outside: Vec<&str> = edge
        .to()
        .iter()
        .map(ComponentRef::id)
        .filter(|id| !part.members.contains(id))
        .collect();
    // A chain is one entry for several edges: a split cannot replace one of them.
    let chain = edge
        .to()
        .first()
        .is_some_and(|to| matches!(to.path().segments(), [_, _, Segment::Index(_)]));
    let replace = |r: &'a ComponentRef| {
        let to: Vec<&str> = edge
            .to()
            .iter()
            .map(|t| if std::ptr::eq(t, r) { end } else { t.id() })
            .collect();
        let inner = document
            .flow()
            .iter()
            .any(|e| starts_where_moved(e, std::iter::once(r)));
        let sketch = (!inner)
            .then(|| Sketch::rewritten(document, edge, to, edge.split().is_some()))
            .flatten();
        (Ending::Replace(r), sketch)
    };
    let split = |r: &'a ComponentRef| {
        let outs: Vec<&str> = if outside.is_empty() {
            vec![end]
        } else {
            outside.clone()
        };
        let to: Vec<&str> = std::iter::once(r.id())
            .chain(outs.iter().copied())
            .collect();
        let text = split_back(edge, r.id(), &outs);
        (
            Ending::Split(r, text),
            Sketch::rewritten(document, edge, to, true),
        )
    };
    let mut candidates: Vec<(Ending<'a>, Option<Sketch<'a>>)> = Vec::new();
    if edge.split().is_some() {
        candidates.extend(inside.iter().map(|r| replace(r)));
    } else {
        if let ([only], []) = (inside.as_slice(), outside.as_slice()) {
            candidates.push(replace(only));
        }
        if !chain {
            candidates.extend(inside.iter().map(|r| split(r)));
        }
    }
    let grade = |sketch: &Option<Sketch<'_>>| {
        sketch
            .as_ref()
            .map_or(Grade::Closed, |s| s.grade_around(from, facts))
    };
    let best = candidates.iter().map(|(_, s)| grade(s)).max()?;
    candidates
        .into_iter()
        .find(|(_, s)| grade(s) == best)
        .map(|(ending, _)| ending)
}

/// The edge as a split: 5 % back to `back`, the rest shared among `outs`.
fn split_back(edge: &Edge, back: &str, outs: &[&str]) -> String {
    // Counts of targets, at most 1,024 (ADR-0023 §1): exact in an f64.
    let out = 95.0 / count(outs.len());
    let shares: Vec<(&str, f64)> = std::iter::once((back, 5.0))
        .chain(outs.iter().map(|id| (*id, out)))
        .collect();
    edge_text(edge, &format!("split: {}", shares_text(&shares)))
}

/// Everything `next` reaches from `start`; `start` only if a path comes back to it.
fn reached<'a>(next: &BTreeMap<&'a str, Vec<&'a str>>, start: &'a str) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(id) = stack.pop() {
        for &n in next.get(id).into_iter().flatten() {
            if seen.insert(n) {
                stack.push(n);
            }
        }
    }
    seen
}

/// Whether nothing goes round among `members` with the edges leaving `gates` left
/// out, by Kahn's algorithm.
fn acyclic(
    down: &BTreeMap<&str, Vec<&str>>,
    members: &BTreeSet<&str>,
    gates: &BTreeSet<&str>,
) -> bool {
    let inner = |id: &str| {
        let leaves = if gates.contains(id) {
            None
        } else {
            down.get(id)
        };
        leaves
            .into_iter()
            .flatten()
            .copied()
            .filter(|t| members.contains(t))
            .collect::<Vec<&str>>()
    };
    let mut indegree: BTreeMap<&str, usize> = members.iter().map(|m| (*m, 0)).collect();
    for id in members {
        for t in inner(id) {
            if let Some(n) = indegree.get_mut(t) {
                *n += 1;
            }
        }
    }
    let mut ready: Vec<&str> = indegree
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut done = 0;
    while let Some(id) = ready.pop() {
        done += 1;
        for t in inner(id) {
            if let Some(n) = indegree.get_mut(t) {
                *n -= 1;
                if *n == 0 {
                    ready.push(t);
                }
            }
        }
    }
    done == members.len()
}

/// Whether, with every reference in `backs` naming `candidate`, the loop through
/// `candidate` keeps the rules; `None` if `candidate` takes no returns, so is no
/// candidate at all.
fn fits(
    document: &Document,
    backs: &[&ComponentRef],
    candidate: &str,
    facts: &Facts<'_>,
) -> Option<bool> {
    let takes_returns = facts
        .get(candidate)
        .is_some_and(|(_, stated)| stated.takes_returns);
    if !takes_returns {
        return None;
    }
    let moves: Vec<Move<'_, '_>> = backs.iter().map(|r| (*r, Some(candidate))).collect();
    Some(Sketch::moved(document, &moves).is_some_and(|s| s.loop_holds(candidate, facts)))
}

/// The first station `next` reaches from `start`, nearest first and through what
/// `within` admits, with which the loop keeps the rules, after at most
/// [`MAX_TRIES`] that take returns.
fn nearest<'a>(
    next: &BTreeMap<&'a str, Vec<&'a str>>,
    start: &[&'a str],
    within: impl Fn(&str) -> bool,
    keeps: impl Fn(&'a str) -> Option<bool>,
) -> Option<&'a str> {
    let mut seen: BTreeSet<&str> = start.iter().copied().collect();
    let mut queue: VecDeque<&str> = start.iter().copied().collect();
    let mut tries = 0;
    while let Some(id) = queue.pop_front() {
        for &n in next.get(id).into_iter().flatten() {
            if !within(n) || !seen.insert(n) {
                continue;
            }
            queue.push_back(n);
            match keeps(n) {
                Some(true) => return Some(n),
                Some(false) => {
                    tries += 1;
                    if tries == MAX_TRIES {
                        return None;
                    }
                }
                None => {}
            }
        }
    }
    None
}

/// A station before the loop that every new part passes and that can take its
/// returns: the nearest with which, the ways back in `backs` sent to it, the loop
/// keeps the rules.
pub(super) fn return_target_before<'a>(
    document: &'a Document,
    part: &LoopPart<'a>,
    backs: &[&'a ComponentRef],
    facts: &Facts<'_>,
) -> Option<&'a str> {
    let mut up: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in document.flow() {
        for f in edge.from() {
            for t in edge.to() {
                up.entry(t.id()).or_default().push(f.id());
            }
        }
    }
    let start: Vec<&str> = part.members.iter().copied().collect();
    nearest(
        &up,
        &start,
        |id| !part.members.contains(id),
        |id| fits(document, backs, id, facts),
    )
}

/// A station of the loop after `target` that can take its returns: the nearest
/// with which, the ways back in `backs` sent to it, the loop keeps the rules.
pub(super) fn return_target_after<'a>(
    document: &'a Document,
    part: &LoopPart<'a>,
    target: &'a str,
    backs: &[&'a ComponentRef],
    facts: &Facts<'_>,
) -> Option<&'a str> {
    let mut down: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in document.flow() {
        for f in edge.from() {
            for t in edge.to() {
                down.entry(f.id()).or_default().push(t.id());
            }
        }
    }
    nearest(
        &down,
        &[target],
        |id| part.members.contains(id),
        |id| fits(document, backs, id, facts),
    )
}

/// Whether, with the moves of `entries` made, the loop through `target` keeps the
/// rules.
pub(super) fn entries_fit(
    document: &Document,
    entries: &[Move<'_, '_>],
    target: &str,
    facts: &Facts<'_>,
) -> bool {
    Sketch::moved(document, entries).is_some_and(|s| s.loop_holds(target, facts))
}

/// An id no component has, from `base`: `sink`, else `sink-2`, and so on.
pub(super) fn unused_id(document: &Document, base: &str) -> String {
    let taken = |id: &str| document.components().iter().any(|c| c.id() == id);
    let mut id = base.to_owned();
    let mut n = 1_u64;
    while taken(&id) {
        n += 1;
        id = format!("{base}-{n}");
    }
    id
}

/// `ids` for a message: "`a`", "`a` and `b`", "`a`, `b` and `c`", the rest counted
/// past [`MAX_NAMED`].
pub(super) fn names(ids: &[&str]) -> String {
    let quoted: Vec<String> = ids.iter().map(|id| format!("`{id}`")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] if quoted.len() <= MAX_NAMED => {
            format!("{} and {last}", first.join(", "))
        }
        _ => format!(
            "{} and {} more",
            quoted[..MAX_NAMED - 1].join(", "),
            quoted.len() - (MAX_NAMED - 1)
        ),
    }
}

/// The components of `part`, in the order the document lists them.
pub(super) fn members_named(document: &Document, part: &LoopPart<'_>) -> String {
    let ids: Vec<&str> = document
        .components()
        .iter()
        .map(Entry::id)
        .filter(|id| part.members.contains(id))
        .collect();
    names(&ids)
}

/// A percentage as a model writes it.
fn percent(value: f64) -> String {
    format!("{value}%")
}

/// `{a: 5%, b: 95%}`.
fn shares_text(shares: &[(&str, f64)]) -> String {
    let entries: Vec<String> = shares
        .iter()
        .map(|(id, share)| format!("{id}: {}", percent(*share)))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// The edge as an example, with `rest` after its `from`, and its condition as written.
fn edge_text(edge: &Edge, rest: &str) -> String {
    let from: Vec<&str> = edge.from().iter().map(ComponentRef::id).collect();
    let from = match from.as_slice() {
        [one] => (*one).to_owned(),
        many => format!("[{}]", many.join(", ")),
    };
    let when = edge.when_written().map_or_else(String::new, |(text, ..)| {
        format!(", when: {}", Json::from(text))
    });
    format!("{{from: {from}, {rest}{when}}}")
}

/// A count of targets as an `f64`, at least 1.
fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n.max(1)).unwrap_or(u32::MAX))
}

/// The targets of an edge without `left_out`, as a list.
pub(super) fn targets_without(edge: &Edge, left_out: &[&str]) -> String {
    let ids: Vec<&str> = edge
        .to()
        .iter()
        .map(ComponentRef::id)
        .filter(|id| !left_out.contains(id))
        .collect();
    format!("[{}]", ids.join(", "))
}

/// The shares of a split with the shares of `from` added to that of `into`; `None`
/// for an edge that is no split.
pub(super) fn merged(edge: &Edge, from: &[&str], into: &str) -> Option<String> {
    let split = edge.split()?;
    let moved: f64 = split
        .iter()
        .filter(|(to, _)| from.contains(&to.id()))
        .map(|(_, share)| share.as_percent())
        .sum();
    let shares: Vec<(&str, f64)> = split
        .iter()
        .filter(|(to, _)| !from.contains(&to.id()))
        .map(|(to, share)| {
            let extra = if to.id() == into { moved } else { 0.0 };
            (to.id(), share.as_percent() + extra)
        })
        .collect();
    Some(shares_text(&shares))
}

/// The edge with its ways back into the loop left out: to its one target outside, or
/// a split among them, the shares scaled back to 100 %.
pub(super) fn without_way_back(edge: &Edge, members: &BTreeSet<&str>) -> String {
    let out: Vec<&ComponentRef> = edge
        .to()
        .iter()
        .filter(|to| !members.contains(to.id()))
        .collect();
    let shares: Vec<(&str, f64)> = edge
        .split()
        .into_iter()
        .flatten()
        .filter(|(to, _)| !members.contains(to.id()))
        .map(|(to, share)| (to.id(), share.as_percent()))
        .collect();
    let total: f64 = shares.iter().map(|(_, share)| share).sum();
    match (out.as_slice(), shares.len()) {
        ([one], _) => edge_text(edge, &format!("to: {}", one.id())),
        (_, n) if n >= 2 && total > 0.0 => {
            let scaled: Vec<(&str, f64)> = shares
                .iter()
                .map(|(id, share)| (*id, share * 100.0 / total))
                .collect();
            edge_text(edge, &format!("split: {}", shares_text(&scaled)))
        }
        _ => {
            let ids: Vec<&str> = out.iter().map(|to| to.id()).collect();
            edge_text(edge, &format!("to: [{}]", ids.join(", ")))
        }
    }
}
