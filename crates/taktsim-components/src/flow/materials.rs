//! What the loader checks of materials, and what an Assembly is built from (ADR-0054 §1,
//! §3, §4; ADR-0055 §3): which materials reach each component, who supplies each line of a
//! parts list, that two materials of one Assembly never share a way to it, and that a
//! Split gets only what it takes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use taktsim_model::expr::{Condition, Input, TypeEnv, Value, Values};
use taktsim_model::{
    ChoiceRule, Component as Entry, ComponentRef, Document, Edge, Findings, LoadErrorKind, Product,
    Segment,
};

use super::{
    Graph, Roles, StationFacts, add_names, declared_variants, entry_path, index_of, leaving_edges,
    not_allowed,
};
use crate::assembly::{Assembly, AssemblyPlan, LinePlan};
use crate::inspection::Inspection;
use crate::message::MaterialId;
use crate::params::MaterialRef;
use crate::run::{PlaceClasses, Ports};
use crate::source::Source;
use crate::split::{GivenLine, Split, SplitPlan};

type Facts<'a> = BTreeMap<&'a str, (&'a str, StationFacts)>;

/// The materials that reach a component, by the component they come from.
type Brought<'a> = BTreeMap<(&'a str, &'a str), BTreeSet<&'a str>>;

/// The position of `name` in the sorted ids of materials and products.
pub(crate) fn material_id(materials: &[String], name: &str) -> Option<MaterialId> {
    index_of(materials, name).map(MaterialId::new)
}

/// A unit of which only the material is known.
struct OfMaterial<'a>(&'a str);

impl Values for OfMaterial<'_> {
    fn value(&self, input: &Input) -> Option<Value<'_>> {
        (input.as_str() == "material").then_some(Value::Text(self.0))
    }
}

/// The product each Assembly makes, by its id.
fn assemblies(document: &Document) -> BTreeMap<&str, &str> {
    document
        .components()
        .iter()
        .filter_map(|c| Some((c.id(), c.params::<Assembly>()?.produces().id())))
        .collect()
}

/// What each component that makes one thing of another gives out, whatever reaches it:
/// an Assembly its product, a Split its pieces.
fn transformers(document: &Document) -> BTreeMap<&str, Vec<&str>> {
    document
        .components()
        .iter()
        .filter_map(|c| {
            let given = match (c.params::<Assembly>(), c.params::<Split>()) {
                (Some(assembly), _) => vec![assembly.produces().id()],
                (None, Some(split)) => split.given(document),
                (None, None) => return None,
            };
            Some((c.id(), given))
        })
        .collect()
}

/// Which materials can go where (ADR-0054 §4): over the flow edges, as `from` and `to`,
/// and to each target of a `rework_to`.
struct Supply<'a> {
    /// Over each flow edge.
    flow: Brought<'a>,
    /// Over each `rework_to`.
    rework: Brought<'a>,
}

/// One leaving edge: its condition, and its targets.
type Leaving<'a> = (Option<Condition>, Vec<&'a str>);

impl<'a> Supply<'a> {
    /// Follows each material from the Sources, each product from the Assemblies that make
    /// it and each piece from the Splits that give it. A condition on `material` is read; any other may hold.
    fn new(document: &'a Document, facts: &'a Facts<'a>, env: Option<&TypeEnv>) -> Self {
        let mut leaving: BTreeMap<&str, Vec<Leaving<'a>>> = BTreeMap::new();
        for (id, edges) in leaving_edges(document) {
            let edges = edges
                .into_iter()
                .map(|(edge, _)| {
                    let when = edge
                        .when()
                        .zip(env)
                        .and_then(|(expr, env)| Condition::new(expr, env).ok());
                    (when, edge.to().iter().map(ComponentRef::id).collect())
                })
                .collect();
            leaving.insert(id, edges);
        }
        let made = transformers(document);
        let mut supply = Self {
            flow: BTreeMap::new(),
            rework: BTreeMap::new(),
        };
        let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
        let mut leaves: Vec<(&str, &str)> = document
            .components()
            .iter()
            .filter_map(|c| Some((c.id(), c.params::<Source>()?.material()?.id())))
            .chain(
                made.iter()
                    .flat_map(|(id, given)| given.iter().map(|m| (*id, *m))),
            )
            .collect();
        while let Some((id, material)) = leaves.pop() {
            if !seen.insert((id, material)) {
                continue;
            }
            for (when, targets) in leaving.get(id).into_iter().flatten() {
                let holds = when.as_ref().map_or(Some(true), |c| {
                    c.eval_known(&OfMaterial(material)).unwrap_or(None)
                });
                if holds == Some(false) {
                    continue;
                }
                for to in targets {
                    supply.flow.entry((id, to)).or_default().insert(material);
                    if !made.contains_key(to) {
                        leaves.push((to, material));
                    }
                }
                if holds == Some(true) {
                    break;
                }
            }
            if let Some(to) = facts.get(id).and_then(|(_, f)| f.rework_to.as_ref()) {
                supply
                    .rework
                    .entry((id, to.id()))
                    .or_default()
                    .insert(material);
                if !made.contains_key(to.id()) {
                    leaves.push((to.id(), material));
                }
            }
        }
        supply
    }

    /// The materials that come over the edges from `from` to `to`.
    fn over(&self, from: &'a str, to: &'a str) -> Vec<&'a str> {
        let materials = self.flow.get(&(from, to));
        materials.into_iter().flatten().copied().collect()
    }
}

/// What comes over each edge that enters an Assembly, in a model with materials.
pub(super) fn brought_to_assemblies<'a>(
    document: &'a Document,
    facts: &'a Facts<'a>,
) -> BTreeMap<(&'a str, &'a str), Vec<&'a str>> {
    let made = assemblies(document);
    if made.is_empty() {
        return BTreeMap::new();
    }
    let env = super::env_of_conditions(document, facts);
    let supply = Supply::new(document, facts, env.as_ref());
    supply
        .flow
        .into_iter()
        .filter(|((_, to), _)| made.contains_key(to))
        .map(|(edge, materials)| (edge, materials.into_iter().collect()))
        .collect()
}

/// The product with this id.
fn product<'a>(document: &'a Document, id: &str) -> Option<&'a Product> {
    document.products().iter().find(|p| p.id() == id)
}

/// A component that gives out `material`, for an example: the first Source, Assembly or
/// Split that does.
fn giver_of<'a>(document: &'a Document, material: &str) -> Option<&'a str> {
    let gives = |c: &Entry| {
        c.params::<Source>()
            .and_then(Source::material)
            .or_else(|| c.params::<Assembly>().map(Assembly::produces))
            .is_some_and(|given| given.id() == material)
            || c.params::<Split>()
                .is_some_and(|split| split.given(document).contains(&material))
    };
    let mut components = document.components().iter();
    components.find(|c| gives(c)).map(Entry::id)
}

/// The variants a unit of `material` can have: those of the Sources that give it, of the
/// main part of a product that an Assembly makes (ADR-0054 §2), and of the unit that a
/// Split takes to give it (ADR-0055 §2).
pub(super) fn variants_of<'a>(document: &'a Document, material: &'a str) -> BTreeSet<&'a str> {
    let made = assemblies(document);
    let releases = super::orders::Releases::of(document);
    let mut names = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut open = vec![material];
    while let Some(material) = open.pop() {
        if !seen.insert(material) {
            continue;
        }
        for c in document.components() {
            let gives = |source: &Source| source.material().is_some_and(|m| m.id() == material);
            if c.params::<Source>().is_some_and(gives) {
                add_names(&mut names, c, &releases);
            }
            let gives = |split: &&Split| split.given(document).contains(&material);
            if let Some(split) = c.params::<Split>().filter(gives) {
                open.push(split.takes().id());
            }
        }
        open.extend(
            product(document, material)
                .filter(|p| made.values().any(|m| *m == p.id()))
                .and_then(|p| p.bom().first())
                .map(|line| line.material().id()),
        );
    }
    names
}

/// The variants the units that come to each component can have, by the materials that do.
pub(super) fn variants_there<'a>(
    document: &'a Document,
    facts: &'a Facts<'a>,
    env: Option<&TypeEnv>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let supply = Supply::new(document, facts, env);
    let mut there: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for ((_, to), materials) in supply.flow.iter().chain(&supply.rework) {
        let names = materials.iter().flat_map(|m| variants_of(document, m));
        there.entry(to).or_default().extend(names);
    }
    there
}

/// Each edge that enters `id`, with the reference to what it comes from.
fn entering<'a>(
    document: &'a Document,
    id: &str,
) -> impl Iterator<Item = (&'a Edge, &'a ComponentRef)> {
    document
        .flow()
        .iter()
        .filter(move |edge| edge.to().iter().any(|to| to.id() == id))
        .flat_map(|edge| edge.from().iter().map(move |from| (edge, from)))
}

/// Names in backquotes, joined by commas.
fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.into_iter().map(|n| format!("`{n}`")).collect();
    names.join(", ")
}

/// The rules on materials that need no walk of the flow: a model has them throughout or
/// not at all, and every name is known. Whether they hold.
pub(super) fn check_names(document: &Document, findings: &mut Findings) -> bool {
    let ids = document.material_ids();
    let mut ok = true;
    for c in document.components() {
        if let Some(source) = c.params::<Source>() {
            ok &= check_source(c, source, &ids, findings);
        } else if let Some(assembly) = c.params::<Assembly>() {
            ok &= check_product(document, assembly.produces(), findings);
        } else if let Some(split) = c.params::<Split>() {
            ok &= check_split(document, c, split, &ids, findings);
        }
    }
    ok
}

/// A Source names a material where the model has any, and only there.
fn check_source(c: &Entry, source: &Source, ids: &[&str], findings: &mut Findings) -> bool {
    match (source.material(), ids.is_empty()) {
        (None, true) => true,
        (None, false) => {
            let kind = LoadErrorKind::MissingField {
                field: "material",
                expected: <MaterialRef as taktsim_model::Decode>::EXPECTED,
                example: <MaterialRef as taktsim_model::Decode>::EXAMPLE,
            };
            let path = c.path().child(Segment::Key("material".to_owned()));
            findings.error(c.place(), &path, kind);
            false
        }
        (Some(material), true) => {
            not_allowed(
                findings,
                (material.place(), material.path()),
                format!(
                    "`material: {}` in a model without `materials` or `products`",
                    material.id()
                ),
                "`material` in a model with one of these sections, where every Source names its \
                 own; leave it out otherwise",
                "materials: [{id: bolt, unit: parts}]",
            );
            false
        }
        (Some(material), false) => {
            if ids.binary_search(&material.id()).is_ok() {
                return true;
            }
            unknown_material(material, ids, findings);
            false
        }
    }
}

fn unknown_material(material: &ComponentRef, ids: &[&str], findings: &mut Findings) {
    let kind = LoadErrorKind::UnknownValue {
        what: "material",
        found: material.id().to_owned(),
        allowed: ids.iter().map(|id| (*id).to_owned()).collect(),
        suggestion: taktsim_model::suggest(material.id(), ids.iter().copied()),
    };
    findings.error(material.place(), material.path(), kind);
}

/// A Split takes and gives materials of the model, not the same one, and says what it
/// gives where its product does not (ADR-0055 §2).
fn check_split(
    document: &Document,
    c: &Entry,
    split: &Split,
    ids: &[&str],
    findings: &mut Findings,
) -> bool {
    let takes = split.takes();
    if ids.is_empty() {
        not_allowed(
            findings,
            (takes.place(), takes.path()),
            format!(
                "`takes: {}` in a model without `materials` or `products`",
                takes.id()
            ),
            "a Split in a model with one of these sections, which names what it takes and what it \
             gives, and where every Source names its material",
            "materials: [{id: panel, unit: parts}, {id: board, unit: parts}]",
        );
        return false;
    }
    let given = split.gives().unwrap_or_default();
    let mut ok = true;
    for material in std::iter::once(takes).chain(given.iter().map(GivenLine::material)) {
        if ids.binary_search(&material.id()).is_err() {
            unknown_material(material, ids, findings);
            ok = false;
        }
    }
    let variants = declared_variants(document);
    for (i, line) in given.iter().enumerate() {
        let material = line.material();
        if !line.gives_any(&variants) {
            let path = c.path().child(Segment::Key("gives".to_owned()));
            not_allowed(
                findings,
                (c.place(), &path.child(Segment::Index(i))),
                format!("0 parts of `{}` for every variant", material.id()),
                "at least 1 part, for some variant that a Source declares; leave out a material \
                 that no unit gives",
                &format!("{{material: {}, qty: 1 parts}}", material.id()),
            );
            ok = false;
        }
        if material.id() == takes.id() {
            let other = ids.iter().find(|id| **id != takes.id());
            not_allowed(
                findings,
                (material.place(), material.path()),
                format!("`{}`, which `{}` also takes", material.id(), c.id()),
                "a material other than the one it takes: a piece is something else than the unit \
                 it came from",
                other.copied().unwrap_or("board"),
            );
            ok = false;
        }
    }
    if ok && split.gives().is_none() && product(document, takes.id()).is_none() {
        let kind = LoadErrorKind::MissingField {
            field: "gives",
            expected: "what one unit becomes, since the material it takes is no product with a \
                       parts list to give back",
            example: "[{material: board, qty: 8 parts}]",
        };
        let path = c.path().child(Segment::Key("gives".to_owned()));
        findings.error(c.place(), &path, kind);
        ok = false;
    }
    ok
}

/// An Assembly makes a product of the model.
fn check_product(document: &Document, produces: &ComponentRef, findings: &mut Findings) -> bool {
    if product(document, produces.id()).is_some() {
        return true;
    }
    let known: Vec<&str> = document.products().iter().map(Product::id).collect();
    if known.is_empty() {
        not_allowed(
            findings,
            (produces.place(), produces.path()),
            format!(
                "`produces: {}` in a model without `products`",
                produces.id()
            ),
            "a product of the section `products`, whose parts list says what one unit takes",
            "products: [{id: frame-assembly, bom: [{material: frame, qty: 1 parts}]}]",
        );
    } else {
        let kind = LoadErrorKind::UnknownValue {
            what: "product",
            found: produces.id().to_owned(),
            allowed: known.iter().map(|id| (*id).to_owned()).collect(),
            suggestion: taktsim_model::suggest(produces.id(), known.iter().copied()),
        };
        findings.error(produces.place(), produces.path(), kind);
    }
    false
}

/// The rules on what reaches an Assembly or a Split (ADR-0054 §4, ADR-0055 §3), for a model whose names and flow
/// hold: `gate_returns` are the ways back that enter a return lane.
pub(super) fn check_supply<'a>(
    document: &'a Document,
    roles: &Roles,
    facts: &'a Facts<'a>,
    env: Option<&TypeEnv>,
    gate_returns: &BTreeSet<(&str, &str)>,
    findings: &mut Findings,
) {
    if transformers(document).is_empty() {
        return;
    }
    let made = assemblies(document);
    let supply = Supply::new(document, facts, env);
    for c in document.components() {
        if let Some(split) = c.params::<Split>() {
            check_taken(document, (c, split), (&supply, facts), findings);
        }
    }
    let ways = Ways::new(document, roles, facts);
    for c in document.components() {
        let Some(product) = made.get(c.id()).and_then(|id| product(document, id)) else {
            continue;
        };
        let brought = check_brought(document, (c, product), (&supply, gate_returns), findings);
        check_reworked((c, product), (&supply, facts), findings);
        let Some(brought) = brought else {
            continue;
        };
        let ok = check_lines_supplied(document, (c, product), &brought, findings);
        let group = parallel(document, &made, c.id());
        // Parallel Assemblies share their supply: one report for all of them.
        if ok && group.first() == Some(&c.id()) {
            check_separate(document, c.id(), &group, &brought, &ways, findings);
        }
    }
}

/// Every edge and every return into a Split brings what it takes and nothing else
/// (ADR-0055 §3).
fn check_taken<'a>(
    document: &'a Document,
    (c, split): (&'a Entry, &Split),
    (supply, facts): (&Supply<'a>, &Facts<'_>),
    findings: &mut Findings,
) {
    let (id, takes) = (c.id(), split.takes().id());
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (_, from) in entering(document, id) {
        let materials = supply.over(from.id(), id);
        if !seen.insert(from.id()) || materials == [takes] {
            continue;
        }
        let brings = if materials.is_empty() {
            "nothing".to_owned()
        } else {
            named(materials.iter().copied())
        };
        not_allowed(
            findings,
            (from.place(), &entry_path(from)),
            format!(
                "an edge from `{}` that brings {brings} to `{id}`",
                from.id()
            ),
            &format!(
                "an edge that brings `{takes}`, which `{id}` takes, and nothing else. Lead any \
                 other material past it; a piece to be reworked goes to a station after `{id}`"
            ),
            &format!("[{}, {id}]", giver_of(document, takes).unwrap_or(from.id())),
        );
    }
    for ((from, to), materials) in &supply.rework {
        if *to != id || materials.iter().all(|m| *m == takes) {
            continue;
        }
        let Some(target) = facts.get(from).and_then(|(_, f)| f.rework_to.as_ref()) else {
            continue;
        };
        not_allowed(
            findings,
            (target.place(), target.path()),
            format!(
                "`rework_to: {to}` on `{from}`, which sends back {}",
                named(materials.iter().copied())
            ),
            &format!(
                "a station that works on what `{from}` inspects: the Split `{to}` takes only \
                 `{takes}`"
            ),
            "weld",
        );
    }
}

/// Where a reworked part passes a Split on its way back, what returns is a new piece,
/// with no reworks: a limit on them or a rate for a retest would start anew, and a rework
/// rate of 100 % would never end (ADR-0055 §3).
pub(super) fn check_reworks_past_a_split(
    document: &Document,
    graph: &Graph<'_>,
    findings: &mut Findings,
) {
    let is_split = |c: &&Entry| c.params::<Split>().is_some();
    let splits: Vec<&str> = document
        .components()
        .iter()
        .filter(is_split)
        .map(Entry::id)
        .collect();
    for c in document.components() {
        let Some(inspection) = c.params::<Inspection>() else {
            continue;
        };
        let Some(to) = inspection.reworks_to() else {
            continue;
        };
        let onward = graph.reached(to.id(), |id| id != c.id());
        let Some(split) = splits.iter().find(|split| {
            (**split == to.id() || onward.contains(**split))
                && graph.reached(split, |id| id != c.id()).contains(c.id())
        }) else {
            continue;
        };
        for keys in inspection.for_the_same_part() {
            let rate = keys
                .first()
                .is_some_and(|key| key.starts_with("rework_rate"));
            let way = format!(
                "on `{}`, whose rework comes back through the Split `{split}`",
                c.id()
            );
            let of_variant = keys.get(1).map_or(String::new(), |v| format!(" for `{v}`"));
            let (found, allowed) = if rate {
                (
                    format!("a rework rate of 100%{of_variant} {way}"),
                    "a rework rate below 100%: what comes back from a Split is a new piece, so \
                     each would be sent back again, for ever",
                )
            } else {
                (
                    format!("`{}` {way}", keys.join(".")),
                    "neither `retest` nor `max_reworks` there: what comes back from a Split is a \
                     new piece with no reworks, so they would start anew with it. Leave it out",
                )
            };
            let example = format!(
                "{{id: {}, type: Inspection, inspection_time: 40s, rework_rate: 5%, rework_to: {}}}",
                c.id(),
                to.id()
            );
            // At the entry, which the example is.
            not_allowed(findings, (c.place(), c.path()), found, allowed, &example);
        }
    }
}

/// Rule 2: each component with an edge to the Assembly brings it one material, and that
/// is in the list. The material of each supplier, or `None` if the rule is broken.
fn check_brought<'a>(
    document: &'a Document,
    (c, product): (&'a Entry, &'a Product),
    (supply, gate_returns): (&Supply<'a>, &BTreeSet<(&str, &str)>),
    findings: &mut Findings,
) -> Option<BTreeMap<&'a str, &'a str>> {
    let takes: Vec<&str> = product.bom().iter().map(|l| l.material().id()).collect();
    let mut brought = BTreeMap::new();
    let mut ok = true;
    for (_, from) in entering(document, c.id()) {
        if brought.contains_key(from.id()) {
            continue;
        }
        let materials = supply.over(from.id(), c.id());
        let returns = gate_returns.contains(&(from.id(), c.id()));
        let (found, allowed) = match (returns, materials.as_slice()) {
            (false, [material]) if takes.contains(material) => {
                brought.insert(from.id(), *material);
                continue;
            }
            (true, materials) if materials.iter().all(|m| *m == product.id()) => continue,
            (true, materials) => (
                format!(
                    "a way back from `{}` that brings {} to `{}`",
                    from.id(),
                    named(materials.iter().copied()),
                    c.id()
                ),
                format!(
                    "only its own product, `{}`, coming back to an Assembly: a returned unit \
                     gets another cycle and takes no parts",
                    product.id()
                ),
            ),
            (false, []) => (
                format!(
                    "an edge from `{}` that brings `{}` nothing",
                    from.id(),
                    c.id()
                ),
                format!(
                    "an edge that brings one material of `{}`: {}; no Source and no condition \
                     lets any through here",
                    product.id(),
                    named(takes.iter().copied())
                ),
            ),
            (false, [material]) => (
                format!(
                    "an edge from `{}` that brings `{material}` to `{}`",
                    from.id(),
                    c.id()
                ),
                format!(
                    "a material that the `bom` of `{}` lists: {}. A unit to be reworked comes \
                     back by an Inspection's `rework_to`",
                    product.id(),
                    named(takes.iter().copied())
                ),
            ),
            (false, several) => (
                format!(
                    "an edge from `{}` that brings {} to `{}`",
                    from.id(),
                    named(several.iter().copied()),
                    c.id()
                ),
                "one material from each component with an edge to an Assembly: give each material \
                 its own way there"
                    .to_owned(),
            ),
        };
        ok = false;
        // The first line that something gives, so that the example names what is there.
        let giver = takes.iter().find_map(|m| giver_of(document, m));
        let example = format!("[{}, {}]", giver.unwrap_or(from.id()), c.id());
        not_allowed(
            findings,
            (from.place(), &entry_path(from)),
            found,
            &allowed,
            &example,
        );
    }
    ok.then_some(brought)
}

/// Rule 2 for a `rework_to`: only the Assembly's own product comes back by it.
fn check_reworked(
    (c, product): (&Entry, &Product),
    (supply, facts): (&Supply<'_>, &Facts<'_>),
    findings: &mut Findings,
) {
    for ((from, to), materials) in &supply.rework {
        if *to != c.id() || materials.iter().all(|m| *m == product.id()) {
            continue;
        }
        let stated = facts.get(from).and_then(|(_, f)| f.rework_to.as_ref());
        let Some(target) = stated else {
            continue;
        };
        not_allowed(
            findings,
            (target.place(), target.path()),
            format!(
                "`rework_to: {to}` on `{from}`, which sends back {}",
                named(materials.iter().copied())
            ),
            &format!(
                "a station that works on what `{from}` inspects: only its own product, `{}`, \
                 comes back to the Assembly `{to}`",
                product.id()
            ),
            "weld",
        );
    }
}

/// Rule 1: every line of the list has a supplier.
fn check_lines_supplied(
    document: &Document,
    (c, product): (&Entry, &Product),
    brought: &BTreeMap<&str, &str>,
    findings: &mut Findings,
) -> bool {
    let mut ok = true;
    for line in product.bom() {
        let material = line.material().id();
        if brought.values().any(|m| *m == material) {
            continue;
        }
        ok = false;
        not_allowed(
            findings,
            (c.place(), c.path()),
            format!("no edge entering `{}` that brings `{material}`", c.id()),
            &format!(
                "an edge to `{}` for every material of `{}`: a Source with `material: \
                 {material}`, or the end of its own way there",
                c.id(),
                product.id()
            ),
            &giver_of(document, material).map_or_else(
                || format!("{{id: {material}-source, type: Source, material: {material}}}"),
                |giver| format!("[{giver}, {}]", c.id()),
            ),
        );
    }
    ok
}

/// The Assemblies that count as one with `id`: those that make one product and are all
/// the targets of every edge that enters any of them, each a `first_free` edge that is
/// the only one to leave its supplier (ADR-0054 §4).
fn parallel<'a>(
    document: &'a Document,
    made: &BTreeMap<&'a str, &'a str>,
    id: &'a str,
) -> BTreeSet<&'a str> {
    let alone = BTreeSet::from([id]);
    let targets =
        |edge: &'a Edge| -> BTreeSet<&'a str> { edge.to().iter().map(ComponentRef::id).collect() };
    let Some((first, _)) = entering(document, id).next() else {
        return alone;
    };
    let members = targets(first);
    let one_product = members
        .iter()
        .all(|m| made.contains_key(m) && made.get(m) == made.get(id));
    if members.len() < 2 || !one_product {
        return alone;
    }
    let leaving = leaving_edges(document);
    let shared = document
        .flow()
        .iter()
        .filter(|edge| edge.to().iter().any(|to| members.contains(to.id())))
        .all(|edge| {
            targets(edge) == members
                && edge.when().is_none()
                && edge.split().is_none()
                && matches!(edge.choose(), None | Some(ChoiceRule::FirstFree))
                && edge
                    .from()
                    .iter()
                    .all(|from| leaving.get(from.id()).is_some_and(|edges| edges.len() == 1))
        });
    if shared { members } else { alone }
}

/// The flow and every `rework_to`, in either direction, without the Sinks.
struct Ways<'a>(BTreeMap<&'a str, Vec<&'a str>>);

impl<'a> Ways<'a> {
    fn new(document: &'a Document, roles: &Roles, facts: &'a Facts<'a>) -> Self {
        let is_sink = |id: &str| {
            facts
                .get(id)
                .is_some_and(|(type_name, _)| roles.ports(type_name) == Some(Ports::Inlet))
        };
        let mut ways: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut join = |a: &'a str, b: &'a str| {
            if !is_sink(a) && !is_sink(b) {
                ways.entry(a).or_default().push(b);
                ways.entry(b).or_default().push(a);
            }
        };
        for edge in document.flow() {
            for from in edge.from() {
                for to in edge.to() {
                    join(from.id(), to.id());
                }
            }
        }
        for (id, (_, stated)) in facts {
            if let Some(to) = &stated.rework_to {
                join(id, to.id());
            }
        }
        Self(ways)
    }

    /// A shortest path from `start`, not through `out`, to the first component `wanted`
    /// holds for.
    fn path(
        &self,
        start: &'a str,
        out: &BTreeSet<&str>,
        wanted: impl Fn(&str) -> bool,
    ) -> Option<Vec<&'a str>> {
        let mut from: BTreeMap<&str, &str> = BTreeMap::from([(start, start)]);
        let mut next = VecDeque::from([start]);
        while let Some(id) = next.pop_front() {
            if wanted(id) {
                let mut path = vec![id];
                let mut at = id;
                while at != start {
                    at = from.get(at).copied()?;
                    path.push(at);
                }
                path.reverse();
                return Some(path);
            }
            for to in self.0.get(id).into_iter().flatten() {
                if !out.contains(to) && !from.contains_key(to) {
                    from.insert(to, id);
                    next.push_back(to);
                }
            }
        }
        None
    }
}

/// Rule 3, separate supply: with the Assembly and all Sinks taken out, no path joins the
/// suppliers of two of its materials, so it can never wait for one that waits behind the
/// other.
fn check_separate(
    document: &Document,
    id: &str,
    group: &BTreeSet<&str>,
    brought: &BTreeMap<&str, &str>,
    ways: &Ways<'_>,
    findings: &mut Findings,
) {
    // Each supplier in the order written, against every other.
    for (_, from) in entering(document, id) {
        let Some(material) = brought.get(from.id()) else {
            continue;
        };
        let joined = ways.path(from.id(), group, |other| {
            brought.get(other).is_some_and(|m| m != material)
        });
        let Some(path) = joined else {
            continue;
        };
        let other = path.last().and_then(|last| brought.get(last));
        let other = other.copied().unwrap_or_default();
        let is_split = |c: &Entry| c.params::<Split>().is_some() && path.contains(&c.id());
        let by_split = if document.components().iter().any(is_split) {
            "; so two that one Split gives cannot meet again in one product"
        } else {
            ""
        };
        not_allowed(
            findings,
            (from.place(), &entry_path(from)),
            format!(
                "`{material}` and `{other}`, which `{id}` joins, sharing a way there: {}",
                path.join(" - ")
            ),
            &format!(
                "a separate supply for each material of an Assembly, up to its Sources: where two \
                 share a station or a buffer, one can fill it while the Assembly waits for the \
                 other, and nothing moves again{by_split}. Give each its own, with its share of \
                 the time, and a material used at two places a Source for each"
            ),
            &format!(
                "[{}, {id}]",
                giver_of(document, material).unwrap_or(material)
            ),
        );
        return;
    }
}

/// The materials that can be at each component, in document order, and those consumed
/// there (ADR-0054 §7).
pub(super) fn at_each<'a>(
    document: &'a Document,
    facts: &'a Facts<'a>,
    env: Option<&TypeEnv>,
) -> Vec<PlaceClasses> {
    let ids: Vec<String> = document
        .material_ids()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let numbers = |names: BTreeSet<&str>| -> Vec<u16> {
        names
            .iter()
            .filter_map(|name| index_of(&ids, name))
            .collect()
    };
    let supply = Supply::new(document, facts, env);
    let mut there: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for ((_, to), materials) in supply.flow.iter().chain(&supply.rework) {
        there.entry(to).or_default().extend(materials);
    }
    document
        .components()
        .iter()
        .map(|c| {
            let mut present = there.remove(c.id()).unwrap_or_default();
            let mut consumed = BTreeSet::new();
            if let Some(source) = c.params::<Source>() {
                present.extend(source.material().map(ComponentRef::id));
            }
            if let Some(assembly) = c.params::<Assembly>() {
                let id = assembly.produces().id();
                let list = product(document, id).map_or(&[][..], Product::bom);
                consumed.extend(list.iter().map(|line| line.material().id()));
                present.extend(consumed.iter().copied().chain([id]));
            }
            let mut given = BTreeSet::new();
            if let Some(split) = c.params::<Split>() {
                given.extend(split.given(document));
                present.extend(given.iter().copied().chain([split.takes().id()]));
            }
            PlaceClasses {
                present: numbers(present),
                consumed: numbers(consumed),
                given: numbers(given),
            }
        })
        .collect()
}

/// What each Split of a flow takes and gives, by id (ADR-0055 §2).
pub(super) fn split_plans(
    document: &Document,
    (variants, materials): (&[String], &[String]),
) -> BTreeMap<String, SplitPlan> {
    document
        .components()
        .iter()
        .filter_map(|c| {
            let material = |name: &str| material_id(materials, name);
            let plan = c.params::<Split>()?.plan(document, variants, material)?;
            Some((c.id().to_owned(), plan))
        })
        .collect()
}

/// What a flow's Assemblies are built from, by id (ADR-0054 §3). A supplier that brings
/// no line of the list is left out: the check at load reports it.
pub(super) fn plans<'a>(
    document: &'a Document,
    facts: &'a Facts<'a>,
    env: Option<&TypeEnv>,
    gate_returns: &BTreeSet<(&str, &str)>,
    (variants, materials): (&[String], &[String]),
) -> BTreeMap<String, AssemblyPlan> {
    let made = assemblies(document);
    if made.is_empty() {
        return BTreeMap::new();
    }
    let supply = Supply::new(document, facts, env);
    let mut plans = BTreeMap::new();
    for (id, name) in made {
        let Some((product, number)) = product(document, name).zip(material_id(materials, name))
        else {
            continue;
        };
        let mut lines = Vec::with_capacity(product.bom().len());
        // Those a new unit can have: more parts than any of them takes are never kept.
        let of_units = product
            .bom()
            .first()
            .map(|main| variants_of(document, main.material().id()))
            .unwrap_or_default();
        for line in product.bom() {
            let material = line.material().id();
            let Some(number) = material_id(materials, material) else {
                continue;
            };
            let mut suppliers: Vec<String> = Vec::new();
            for (_, from) in entering(document, id) {
                if !gate_returns.contains(&(from.id(), id))
                    && supply.over(from.id(), id) == [material]
                    && !suppliers.iter().any(|known| known == from.id())
                {
                    suppliers.push(from.id().to_owned());
                }
            }
            lines.push(LinePlan {
                material: number,
                qty: line.qty().get(),
                by_variant: line
                    .qty_by_variant()
                    .iter()
                    .filter_map(|(variant, count)| {
                        let id = index_of(variants, variant.id())?;
                        Some((crate::message::VariantId::new(id), count.get()))
                    })
                    .collect(),
                places: of_units
                    .iter()
                    .map(|variant| line.qty_of(variant).get())
                    .max()
                    .unwrap_or_else(|| line.qty().get()),
                suppliers,
            });
        }
        plans.insert(
            id.to_owned(),
            AssemblyPlan {
                product: number,
                name: name.to_owned(),
                lines,
            },
        );
    }
    plans
}
