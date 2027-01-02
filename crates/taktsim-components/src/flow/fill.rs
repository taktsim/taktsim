//! The `fill` of a model (ADR-0076): whether the units it states can be where it states
//! them, and what the components put there at the start.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use taktsim_model::{Component as Entry, ComponentRef, Document, Filled, Findings};

use super::{
    Graph, StationFacts, attached_ways, kit_keys, materials, not_allowed, position_of, reworks,
    variant_names,
};
use crate::assembly::Assembly;
use crate::buffer::Buffer;
use crate::equipment::Equipment;
use crate::fill::{FillPlan, Stated, StatedPiece, StatedUnits};
use crate::inspection::Inspection;
use crate::line::Line;
use crate::message::ItemAttrs;
use crate::split::Split;

type Facts<'a> = BTreeMap<&'a str, (&'a str, StationFacts)>;

const ENTRY: &str = "{at: buf1, variant: light, quantity: 12 parts}";

/// `entry` as it would be without `key`, as an example.
fn without(entry: &Filled, key: &str) -> String {
    let quantity = (entry.quantity() > 1).then(|| format!("{} parts", entry.quantity()));
    let keys = [
        ("at", Some(entry.at().id())),
        ("material", entry.material().map(ComponentRef::id)),
        ("variant", entry.variant().map(ComponentRef::id)),
        ("quantity", quantity.as_deref()),
    ];
    let keys: Vec<String> = keys
        .into_iter()
        .filter(|(name, _)| *name != key)
        .filter_map(|(name, value)| Some(format!("{name}: {}", value?)))
        .collect();
    format!("{{{}}}", keys.join(", "))
}

/// What a unit of `entry` is; `None` if the entry does not say it, or names what the model
/// does not have.
pub(crate) fn stated_attrs(
    document: &Document,
    entry: &Filled,
    (variants, names): (&[String], &[String]),
) -> Option<ItemAttrs> {
    let material = match entry.material() {
        Some(written) => Some(materials::material_id(names, written.id())?),
        None if names.is_empty() => None,
        None => return None,
    };
    let variant = match entry.variant() {
        Some(written) => position_of(variants, written.id())?,
        None => match sole_variant(document, entry.material().map(ComponentRef::id), variants) {
            Ok(name) => position_of(variants, name)?,
            Err(_) => return None,
        },
    };
    let mut attrs = ItemAttrs::new(variant, entry.priority());
    attrs.material = material;
    Some(attrs)
}

/// The one variant that a unit, in a model with materials one of `material`, can have; or
/// all of them, if there are several.
fn sole_variant<'a>(
    document: &'a Document,
    material: Option<&'a str>,
    variants: &'a [String],
) -> Result<&'a str, Vec<&'a str>> {
    let names: Vec<&str> = match material {
        Some(material) => materials::variants_of(document, material)
            .into_iter()
            .collect(),
        None => variants.iter().map(String::as_str).collect(),
    };
    match names.as_slice() {
        [one] => Ok(one),
        _ => Err(names),
    }
}

/// What one component has room for, and what the entries have put there so far.
struct Room<'a> {
    component: &'a Entry,
    /// The places of its own, and the key that says so.
    places: u64,
    /// What an Assembly keeps beside them, by material.
    beside: BTreeMap<&'a str, u64>,
    /// How many units are there, and how many parts beside them.
    units: u64,
    parts: BTreeMap<&'a str, u64>,
    /// The variant of the first unit in a cycle; parts that lie beside are in none.
    first: Option<String>,
}

impl<'a> Room<'a> {
    fn of(document: &'a Document, facts: &Facts<'_>, component: &'a Entry) -> Option<Self> {
        let is_place = component.params::<Buffer>().is_some() || super::is_station(component);
        let (_, stated) = facts.get(component.id()).filter(|_| is_place)?;
        let mut beside = BTreeMap::new();
        if let Some(assembly) = component.params::<Assembly>() {
            let made = assembly.produces().id();
            let product = document.products().iter().find(|p| p.id() == made);
            let bom = product.map_or(&[][..], taktsim_model::Product::bom);
            // Those a unit can have, as far as the main part says.
            let variants = bom
                .first()
                .map(|main| materials::variants_of(document, main.material().id()))
                .unwrap_or_default();
            for line in bom {
                let most = variants.iter().map(|v| line.qty_of(v).get()).max();
                let most = most.unwrap_or_else(|| line.qty().get());
                beside.insert(line.material().id(), most);
            }
        }
        Some(Self {
            component,
            places: stated.places.unwrap_or(1),
            beside,
            units: 0,
            parts: BTreeMap::new(),
            first: None,
        })
    }

    /// Whether the units of an entry are parts that lie beside an Assembly.
    fn is_beside(&self, entry: &Filled) -> bool {
        let material = entry.material().map(ComponentRef::id);
        material.is_some_and(|material| self.beside.contains_key(material))
    }
}

fn quoted<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.into_iter().map(|n| format!("`{n}`")).collect();
    names.join(", ")
}

/// Checks each entry: that units can be there, of this material and variant, that there is
/// room for them, and that what is left of a cycle fits.
pub(super) fn check<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a Facts<'a>,
    findings: &mut Findings,
) {
    if document.fill().is_empty() {
        return;
    }
    let components: BTreeMap<&str, &Entry> =
        document.components().iter().map(|c| (c.id(), c)).collect();
    let arriving = super::variants_arriving(document, graph, facts);
    let there = materials_there(document, facts);
    let mut rooms: BTreeMap<&str, Room<'_>> = BTreeMap::new();
    for entry in document.fill() {
        // An id that no component has is reported as such.
        let Some(component) = components.get(entry.at().id()) else {
            continue;
        };
        let id = component.id();
        if !rooms.contains_key(id) {
            let Some(room) = Room::of(document, facts, component) else {
                not_allowed(
                    findings,
                    (entry.at().place(), entry.at().path()),
                    format!("`{id}`, a {}", component.type_name()),
                    "a Buffer, or a station: a Machine, an Assembly, an Inspection or a Split; \
                     units are nowhere else when a run starts",
                    &a_place(document),
                );
                continue;
            };
            rooms.insert(id, room);
        }
        let Some(room) = rooms.get_mut(id) else {
            continue;
        };
        if check_material(entry, document, there.get(id), findings)
            && let Some(variant) = check_variant(entry, document, arriving.get(id), findings)
        {
            check_room(entry, room, findings);
            check_left(entry, room, &variant, findings);
            if !room.is_beside(entry) {
                room.first.get_or_insert(variant);
            }
        }
    }
    if findings.is_empty() {
        check_lines(document, findings);
        check_pieces(document, graph, facts, findings);
    }
}

/// A Buffer or a station of the model, as an example of a place.
fn a_place(document: &Document) -> String {
    let mut components = document.components().iter();
    let place = components.find(|c| c.params::<Buffer>().is_some() || super::is_station(c));
    place.map_or("buf1", Entry::id).to_owned()
}

/// The materials that units at each component can be of: not what a Split gives, whose
/// pieces there are of one unit that is no more.
fn materials_there<'a>(
    document: &'a Document,
    facts: &'a Facts<'a>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let ids: Vec<&str> = document.material_ids().into_iter().collect();
    if ids.is_empty() {
        return BTreeMap::new();
    }
    let env = super::env_of_conditions(document, facts);
    let places = materials::at_each(document, facts, env.as_ref());
    document
        .components()
        .iter()
        .zip(places)
        .map(|(c, classes)| {
            let names: BTreeSet<&str> = match c.params::<Split>() {
                Some(split) => BTreeSet::from([split.takes().id()]),
                None => classes
                    .present
                    .iter()
                    .filter_map(|class| ids.get(usize::from(*class)).copied())
                    .collect(),
            };
            (c.id(), names)
        })
        .collect()
}

/// Whether the entry names a material exactly where the model has some, and one that can be
/// there.
fn check_material(
    entry: &Filled,
    document: &Document,
    there: Option<&BTreeSet<&str>>,
    findings: &mut Findings,
) -> bool {
    let at = entry.at().id();
    let has_materials = !document.material_ids().is_empty();
    match entry.material() {
        Some(written) if !has_materials => {
            not_allowed(
                findings,
                (entry.place(), entry.path()),
                format!(
                    "the material `{}` in a model without `materials`",
                    written.id()
                ),
                "no `material`: all units of this model are alike but for their variant",
                &without(entry, "material"),
            );
            false
        }
        Some(written) if there.is_none_or(|there| !there.contains(written.id())) => {
            let names = there.into_iter().flatten().copied();
            let example = names.clone().next().unwrap_or("frame").to_owned();
            not_allowed(
                findings,
                (written.place(), written.path()),
                format!("`{}`, which is never at `{at}`", written.id()),
                &format!("a material whose units can be at `{at}`: {}", quoted(names)),
                &example,
            );
            false
        }
        None if has_materials => {
            let names = there.into_iter().flatten().copied();
            let first = names.clone().next().unwrap_or("frame");
            not_allowed(
                findings,
                (entry.place(), entry.path()),
                format!("units at `{at}` without a `material`"),
                &format!("the `material` of the units; at `{at}`: {}", quoted(names)),
                &format!("{{at: {at}, material: {first}}}"),
            );
            false
        }
        Some(_) | None => true,
    }
}

/// The variant of the entry's units: one that those which come there can have, named
/// unless there is only one.
fn check_variant<'e>(
    entry: &'e Filled,
    document: &'e Document,
    arriving: Option<&BTreeSet<&str>>,
    findings: &mut Findings,
) -> Option<String> {
    let at = entry.at().id();
    let material = entry.material().map(ComponentRef::id);
    let possible: Vec<&str> = match material {
        Some(material) => materials::variants_of(document, material)
            .into_iter()
            .collect(),
        None => arriving.into_iter().flatten().copied().collect(),
    };
    let of = material.map_or_else(
        || format!("units at `{at}`"),
        |material| format!("units of `{material}`"),
    );
    let first = possible.first().copied().unwrap_or("default");
    let Some(named) = entry.variant() else {
        let all = variant_names(document);
        if let Ok(one) = sole_variant(document, material, &all) {
            return Some(one.to_owned());
        }
        not_allowed(
            findings,
            (entry.place(), entry.path()),
            format!("{of} without a `variant`"),
            &format!(
                "the `variant` of the units, as the Sources give several; {of} can have {}",
                quoted(possible.iter().copied())
            ),
            &format!("{{at: {at}, variant: {first}}}"),
        );
        return None;
    };
    if possible.contains(&named.id()) {
        return Some(named.id().to_owned());
    }
    not_allowed(
        findings,
        (named.place(), named.path()),
        format!("`{}`, which {of} never have", named.id()),
        &format!("one of {}", quoted(possible.iter().copied())),
        first,
    );
    None
}

/// Whether the units of an entry, with those of the entries before it, have a place each.
fn check_room(entry: &Filled, room: &mut Room<'_>, findings: &mut Findings) {
    let id = room.component.id();
    let more = u64::from(entry.quantity());
    let material = entry.material().map(ComponentRef::id);
    let part = material.and_then(|material| {
        let (name, places) = room.beside.get_key_value(material)?;
        Some((*name, *places))
    });
    let (before, places, what) = if let Some((name, places)) = part {
        let parts = room.parts.entry(name).or_default();
        let before = *parts;
        *parts += more;
        (
            before,
            places,
            format!("of `{name}` beside `{id}`, as many as one unit takes"),
        )
    } else {
        let before = room.units;
        room.units += more;
        (before, room.places, format!("in `{id}`, its `capacity`"))
    };
    if before + more <= places {
        return;
    }
    let found = if before == 0 {
        format!("{more} parts")
    } else {
        format!("{more} parts, with the {before} of the entries before it")
    };
    let allowed = format!("at most {places} parts {what}");
    let free = places.saturating_sub(before);
    if free == 0 {
        // The whole entry is too many.
        return not_allowed(
            findings,
            (entry.place(), entry.path()),
            found,
            &allowed,
            ENTRY,
        );
    }
    let (place, path) = entry.value("quantity");
    let example = format!("{free} parts");
    not_allowed(findings, (&place, &path), found, &allowed, &example);
}

/// Whether `left` is said of a unit in a cycle, and is no longer than that cycle.
fn check_left(entry: &Filled, room: &Room<'_>, variant: &str, findings: &mut Findings) {
    let Some(left) = entry.left() else {
        return;
    };
    let component = room.component;
    let id = component.id();
    let mut refuse = |found: String, allowed: &str| {
        let example = without(entry, "left");
        not_allowed(
            findings,
            (entry.place(), entry.path()),
            found,
            allowed,
            &example,
        );
    };
    if component.params::<Buffer>().is_some() {
        return refuse(
            format!("`left` of units in `{id}`, a Buffer"),
            "`left` only for the units of a station: in a Buffer nothing is worked on",
        );
    }
    if room.is_beside(entry) {
        return refuse(
            format!("`left` of parts that lie beside `{id}`"),
            "`left` only for the unit in the cycle of an Assembly, which is of its product",
        );
    }
    let constant = match component.params::<Inspection>() {
        Some(inspection) => inspection.constant_time(),
        None => super::machine_keys(component).and_then(|m| m.constant_time(variant)),
    };
    if let Some(whole) = constant.filter(|whole| left > *whole) {
        let (place, path) = entry.value("left");
        let allowed = format!("at most {whole}, the whole cycle at `{id}`");
        let (found, example) = (left.to_string(), whole.to_string());
        return not_allowed(findings, (&place, &path), found, &allowed, &example);
    }
    let first = room.first.as_deref().unwrap_or(variant);
    let changes = super::machine_keys(component).and_then(crate::machine::Machine::setup);
    if changes.is_some() && first != variant {
        refuse(
            format!("a cycle of `{variant}` under way beside one of `{first}`"),
            &format!(
                "units of one variant in their cycle at `{id}`, which has a `setup`; without \
                 `left` it changes over once the others are done"
            ),
        );
    }
}

/// The entries that hold a unit of a Line at one of its `stations`: all but the parts that
/// lie beside an Assembly for its main part.
fn units_in<'a>(
    document: &'a Document,
    line: &'a Line,
) -> impl Iterator<Item = (&'a Filled, &'a str)> {
    let stations = line.stations();
    document.fill().iter().filter_map(move |entry| {
        let station = stations.iter().find(|s| s.id() == entry.at().id())?;
        is_of_the_flow(document, entry).then_some((entry, station.id()))
    })
}

/// Whether the units of an entry are those that go through: not parts other than the main
/// one beside an Assembly.
fn is_of_the_flow(document: &Document, entry: &Filled) -> bool {
    let mut components = document.components().iter();
    let assembly = components
        .find(|c| c.id() == entry.at().id())
        .and_then(|c| c.params::<Assembly>());
    let (Some(assembly), Some(material)) = (assembly, entry.material()) else {
        return true;
    };
    let product = assembly.produces().id();
    let mut products = document.products().iter();
    let main = products
        .find(|p| p.id() == product)
        .and_then(|p| p.bom().first());
    material.id() == product || main.is_some_and(|main| main.material().id() == material.id())
}

/// The variant of an entry's units, written or the only one.
fn variant_of(document: &Document, entry: &Filled) -> Option<String> {
    if let Some(named) = entry.variant() {
        return Some(named.id().to_owned());
    }
    let all = variant_names(document);
    let material = entry.material().map(ComponentRef::id);
    sole_variant(document, material, &all)
        .ok()
        .map(str::to_owned)
}

/// A Line with a takt has one unit at a station, and one that changes over together is set
/// up for one variant.
fn check_lines(document: &Document, findings: &mut Findings) {
    for component in document.components() {
        let Some(line) = component.params::<Line>() else {
            continue;
        };
        let mut units: BTreeMap<&str, u64> = BTreeMap::new();
        let mut first: Option<String> = None;
        for (entry, station) in units_in(document, line) {
            let here = units.entry(station).or_default();
            *here += u64::from(entry.quantity());
            if line.is_paced() && *here > 1 {
                not_allowed(
                    findings,
                    (entry.place(), entry.path()),
                    format!("{here} units of the line at `{station}`"),
                    &format!(
                        "one unit at each station of `{}`, a Line with a `takt`: at an Assembly \
                         either its product or its main part",
                        component.id()
                    ),
                    &without(entry, "quantity"),
                );
                continue;
            }
            let Some(variant) = variant_of(document, entry) else {
                continue;
            };
            let set_up = first.get_or_insert_with(|| variant.clone());
            if line.setup().is_some() && *set_up != variant {
                let (place, path) = entry.value("variant");
                not_allowed(
                    findings,
                    (&place, &path),
                    format!("`{variant}` in a line with `{set_up}`"),
                    &format!(
                        "units of one variant in `{}`, whose stations change over together: \
                         between two variants it runs empty",
                        component.id()
                    ),
                    set_up,
                );
            }
        }
    }
}

/// The pieces that a unit of `entry` has: of each kind that units can have there one, and
/// of the kind its station `uses` one while its cycle is under way. An error names the kind
/// of which it could have several.
fn pieces_of(
    entry: &Filled,
    document: &Document,
    kinds: &[(&str, u16)],
    ways: &super::AttachedWays<'_>,
) -> Result<Vec<StatedPiece>, String> {
    let at = entry.at().id();
    let mut components = document.components().iter();
    let keys = components.find(|c| c.id() == at).and_then(kit_keys);
    let under_way = entry.left().is_some();
    let mut pieces = Vec::new();
    for (number, (kind, _)) in (0_u16..).zip(kinds) {
        let here = keys.is_some_and(|keys| keys.attached() == Some(kind));
        let has = if here {
            // Its cycle attaches it; before that it has none.
            u64::from(under_way)
        } else {
            ways.at(kind, at, entry.material().map(ComponentRef::id))
        };
        if has > 1 {
            return Err((*kind).to_owned());
        }
        if has == 1 {
            pieces.push(StatedPiece {
                kind: number,
                only_here: false,
            });
        }
        if under_way && keys.is_some_and(|keys| keys.used() == Some(kind)) {
            pieces.push(StatedPiece {
                kind: number,
                only_here: true,
            });
        }
    }
    Ok(pieces)
}

/// The equipment of the model in its order, with how many pieces there are.
fn equipment(document: &Document) -> Vec<(&str, u16)> {
    document
        .components()
        .iter()
        .filter_map(|c| Some((c.id(), c.params::<Equipment>()?.count())))
        .collect()
}

/// The units at the start have no more pieces of an Equipment than there are.
fn check_pieces<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a Facts<'a>,
    findings: &mut Findings,
) {
    let kinds = equipment(document);
    if kinds.is_empty() {
        return;
    }
    let ways = attached_ways(document, &graph.with_reworks(&reworks(graph, facts)), facts);
    let mut held = vec![0_u64; kinds.len()];
    for entry in document.fill() {
        let pieces = match pieces_of(entry, document, &kinds, &ways) {
            Ok(pieces) => pieces,
            Err(kind) => {
                not_allowed(
                    findings,
                    (entry.place(), entry.path()),
                    format!("a unit that has several of `{kind}`, of the parts it is made of"),
                    &format!(
                        "units before the Assembly that makes such a unit, or behind the station \
                         that `releases` its `{kind}`"
                    ),
                    ENTRY,
                );
                continue;
            }
        };
        for piece in pieces {
            let kind = usize::from(piece.kind);
            let (Some((name, count)), Some(held)) = (kinds.get(kind), held.get_mut(kind)) else {
                continue;
            };
            *held += u64::from(entry.quantity());
            if *held > u64::from(*count) {
                not_allowed(
                    findings,
                    (entry.place(), entry.path()),
                    format!("units that have {held} of `{name}`, with those of the entries before"),
                    &format!("units that have at most {count}, the `count` of `{name}`"),
                    ENTRY,
                );
            }
        }
    }
}

/// What the components of a valid model put in their places at the start.
pub(super) fn plan<'a>(
    document: &'a Document,
    graph: &Graph<'a>,
    facts: &'a Facts<'a>,
    (variants, names): (&[String], &[String]),
) -> FillPlan {
    let mut plan = FillPlan::default();
    if document.fill().is_empty() {
        return plan;
    }
    let kinds = equipment(document);
    let ways = attached_ways(document, &graph.with_reworks(&reworks(graph, facts)), facts);
    let mut places: BTreeMap<String, Stated> = BTreeMap::new();
    for entry in document.fill() {
        let Some(attrs) = stated_attrs(document, entry, (variants, names)) else {
            continue;
        };
        let pieces = pieces_of(entry, document, &kinds, &ways).unwrap_or_default();
        let mut components = document.components().iter();
        let assembly = components
            .find(|c| c.id() == entry.at().id())
            .and_then(|c| c.params::<Assembly>());
        let beside = assembly.zip(entry.material());
        let stated = places.entry(entry.at().id().to_owned()).or_default();
        if !pieces.is_empty() {
            stated.equipment = kinds.first().map(|(id, _)| (*id).to_owned());
        }
        stated.units.push(StatedUnits {
            count: entry.quantity(),
            attrs,
            left: entry.left(),
            beside: beside.is_some_and(|(a, material)| a.produces().id() != material.id()),
            pieces,
        });
    }
    for component in document.components() {
        let Some(line) = component.params::<Line>() else {
            continue;
        };
        let joint = line.setup().is_some();
        for (entry, station) in units_in(document, line) {
            plan.in_line.insert(station.to_owned());
            let Some(first) = line.stations().first().filter(|_| joint) else {
                continue;
            };
            if let Some(attrs) = stated_attrs(document, entry, (variants, names)) {
                plan.set_up.insert(first.id().to_owned(), attrs.variant);
            }
        }
    }
    plan.places = places
        .into_iter()
        .map(|(id, s)| (id, Arc::new(s)))
        .collect();
    plan
}
