//! What the loader checks of materials, and what an Assembly is built from (ADR-0054 §1,
//! §3, §4): which materials reach each component, who supplies each line of a parts
//! list, and that two materials of one Assembly never share a way to it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use taktsim_model::expr::{Condition, Input, TypeEnv, Value, Values};
use taktsim_model::{
    ChoiceRule, Component as Entry, ComponentRef, Document, Edge, Findings, LoadErrorKind, Product,
    Segment,
};

use super::{Roles, StationFacts, add_names, entry_path, index_of, leaving_edges, not_allowed};
use crate::assembly::{Assembly, AssemblyPlan, LinePlan};
use crate::message::MaterialId;
use crate::params::MaterialRef;
use crate::run::{PlaceClasses, Ports};
use crate::source::Source;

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
    /// Follows each material from the Sources and each product from the Assemblies that
    /// make it. A condition on `material` is read; any other may hold.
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
        let made = assemblies(document);
        let mut supply = Self {
            flow: BTreeMap::new(),
            rework: BTreeMap::new(),
        };
        let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
        let mut leaves: Vec<(&str, &str)> = document
            .components()
            .iter()
            .filter_map(|c| Some((c.id(), c.params::<Source>()?.material()?.id())))
            .chain(made.iter().map(|(id, product)| (*id, *product)))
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

/// The product with this id.
fn product<'a>(document: &'a Document, id: &str) -> Option<&'a Product> {
    document.products().iter().find(|p| p.id() == id)
}

/// A component that gives out `material`, for an example: the first Source or Assembly
/// that does.
fn giver_of<'a>(document: &'a Document, material: &str) -> Option<&'a str> {
    let gives = |c: &Entry| {
        c.params::<Source>()
            .and_then(Source::material)
            .or_else(|| c.params::<Assembly>().map(Assembly::produces))
            .is_some_and(|given| given.id() == material)
    };
    let mut components = document.components().iter();
    components.find(|c| gives(c)).map(Entry::id)
}

/// The variants a unit of `material` can have: those of the Sources that give it, and of
/// the main part of a product that an Assembly makes (ADR-0054 §2).
fn variants_of<'a>(document: &'a Document, material: &'a str) -> BTreeSet<&'a str> {
    let made = assemblies(document);
    let mut names = BTreeSet::new();
    let mut next = Some(material);
    // No product contains itself, so this ends.
    while let Some(material) = next {
        for source in document
            .components()
            .iter()
            .filter_map(|c| c.params::<Source>())
            .filter(|s| s.material().is_some_and(|given| given.id() == material))
        {
            add_names(&mut names, source);
        }
        next = product(document, material)
            .filter(|p| made.values().any(|m| *m == p.id()))
            .and_then(|p| p.bom().first())
            .map(|line| line.material().id());
    }
    names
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
            let kind = LoadErrorKind::UnknownValue {
                what: "material",
                found: material.id().to_owned(),
                allowed: ids.iter().map(|id| (*id).to_owned()).collect(),
                suggestion: taktsim_model::suggest(material.id(), ids.iter().copied()),
            };
            findings.error(material.place(), material.path(), kind);
            false
        }
    }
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

/// The rules on who supplies an Assembly (ADR-0054 §4), for a model whose names and flow
/// hold: `gate_returns` are the ways back that enter a return lane.
pub(super) fn check_supply<'a>(
    document: &'a Document,
    roles: &Roles,
    facts: &'a Facts<'a>,
    env: Option<&TypeEnv>,
    gate_returns: &BTreeSet<(&str, &str)>,
    findings: &mut Findings,
) {
    let made = assemblies(document);
    if made.is_empty() {
        return;
    }
    let supply = Supply::new(document, facts, env);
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
        not_allowed(
            findings,
            (from.place(), &entry_path(from)),
            format!(
                "`{material}` and `{other}`, which `{id}` joins, sharing a way there: {}",
                path.join(" - ")
            ),
            "a separate supply for each material of an Assembly, up to its Sources: where two \
             share a station or a buffer, one can fill it while the Assembly waits for the other, \
             and nothing moves again. Give each its own, with its share of the time, and a \
             material used at two places a Source for each",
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
            PlaceClasses {
                present: numbers(present),
                consumed: numbers(consumed),
            }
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
