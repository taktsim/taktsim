//! The `materials` and `products` sections: what a line buys, what it makes, and the
//! parts list of each product (ADR-0054 §1).
//!
//! The model crate reads the lists and checks them against each other. Which variants a
//! quantity may name, and what a component does with a list, is the domain's
//! ([`Catalog::with_materials`](crate::Catalog::with_materials)).

use std::collections::{BTreeMap, BTreeSet};

use taktsim_units::Count;

use crate::component::{ComponentRef, ID_PATTERN};
use crate::decode::{Decode, Decoder, Fields, Record, Schemas};
use crate::document::one_of;
use crate::error::{FieldPath, LoadErrorKind, Location, Place, Segment, suggest};
use crate::json::{Encode, Json};
use crate::syntax::{Node, Value};

/// The most of one material a unit may take, and the most parts of one list: all of them
/// are held and consumed at one instant.
const MAX_QUANTITY: u64 = 65_535;

/// The most ids of both sections together: a trace names each by a `u16`.
const MAX_MATERIALS: usize = 65_535;

/// The longest id of a material or a product, so its name always fits a trace record.
const MAX_ID_BYTES: usize = 255;

/// What a material is counted in. Only `parts` for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parts;

impl Decode for Parts {
    const EXPECTED: &'static str = "a unit: `parts`";
    const EXAMPLE: &'static str = "parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        one_of(node, cx, "unit", &[("parts", Self)])
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("enum", Json::Array(vec![Json::from("parts")])),
            ("description", Json::from("What it is counted in.")),
        ])
    }
}

impl Encode for Parts {
    fn encode(&self) -> Json {
        Json::from("parts")
    }
}

/// The id of a material or a product, as written.
#[derive(Debug, Clone)]
struct MaterialId(ComponentRef);

impl Decode for MaterialId {
    const EXPECTED: &'static str = "a material's id";
    const EXAMPLE: &'static str = "bolt";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let id = ComponentRef::read(node, cx, "material id")?;
        if id.id().len() > MAX_ID_BYTES {
            cx.not_allowed(
                node,
                format!("an id of {} bytes", id.id().len()),
                "an id of at most 255 bytes",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(id))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from(ID_PATTERN)),
            // An id is ASCII, so its bytes are its code points.
            ("maxLength", Json::from(MAX_ID_BYTES as u64)),
            (
                "description",
                Json::from("The id of a material or a product, of the form of a component id."),
            ),
        ])
    }
}

/// One entry of `materials`: something a line buys and is not told how to make.
///
/// ```
/// fn ids(doc: &taktsim_model::Document) -> Vec<&str> {
///     doc.materials().iter().map(taktsim_model::Material::id).collect()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Material {
    id: ComponentRef,
    unit: Parts,
}

impl Material {
    /// The id.
    ///
    /// ```
    /// fn id(material: &taktsim_model::Material) -> &str {
    ///     material.id()
    /// }
    /// ```
    #[must_use]
    pub fn id(&self) -> &str {
        self.id.id()
    }
}

impl Encode for Material {
    /// `{id, unit}`.
    fn encode(&self) -> Json {
        Json::object([])
            .with("id", &self.id)
            .with("unit", &self.unit)
    }
}

impl Record for Material {
    const EXPECTED: &'static str = "a material: a mapping with `id` and `unit`";
    const EXAMPLE: &'static str = "{id: bolt, unit: parts}";
    const SCHEMA_NAME: Option<&'static str> = Some("Material");
    const DESCRIPTION: Option<&'static str> =
        Some("Something the line buys. A Source names it in `material`.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let id = fields.required::<MaterialId>("id");
        let unit = fields.required::<Parts>("unit");
        Some(Self {
            id: id?.0,
            unit: unit?,
        })
    }
}

/// A quantity of a parts list: 0 to 65,535 parts. Where 0 is allowed is checked over the
/// whole line and the whole list.
#[derive(Debug, Clone, Copy)]
struct Quantity(Count);

impl Decode for Quantity {
    const EXPECTED: &'static str = "a count from 1 to 65535 parts, such as `6 parts`";
    const EXAMPLE: &'static str = "6 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = Count::decode(node, cx)?;
        if count.get() > MAX_QUANTITY {
            cx.not_allowed(
                node,
                count.to_string(),
                "at most 65535 parts: one unit takes all of them at one instant",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(count))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Count>().with(
            "description",
            &"How many one unit takes, from 1 to 65535 parts. `0 parts` is allowed where another \
              variant takes some, but not for the first material of the list.",
        )
    }
}

/// `qty_by_variant`, sorted by variant.
#[derive(Debug, Clone, Default)]
struct ByVariant(Vec<(ComponentRef, Count)>);

impl Decode for ByVariant {
    const EXPECTED: &'static str = "a mapping from variant to count, such as `{heavy: 8 parts}`";
    const EXAMPLE: &'static str = "{heavy: 8 parts}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Map(entries) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let mut quantities = Vec::with_capacity(entries.len());
        let mut ok = true;
        for entry in entries {
            let read = cx.within(Segment::Key(entry.key().to_owned()), |cx| {
                let quantity = Quantity::decode(entry.value(), cx);
                Some((ComponentRef::from_key(entry, cx)?, quantity?.0))
            });
            match read {
                Some(quantity) => quantities.push(quantity),
                None => ok = false,
            }
        }
        quantities.sort_by(|a, b| a.0.id().cmp(b.0.id()));
        ok.then_some(Self(quantities))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            ("propertyNames", schemas.of::<ComponentRef>()),
            ("additionalProperties", schemas.of::<Quantity>()),
            (
                "description",
                Json::from(
                    "How many a unit of a variant takes, instead of `qty`. Each is a variant some \
                     Source declares.",
                ),
            ),
        ])
    }
}

impl Encode for ByVariant {
    fn encode(&self) -> Json {
        Json::Object(
            self.0
                .iter()
                .map(|(variant, count)| (variant.id().to_owned(), count.encode()))
                .collect(),
        )
    }
}

/// One line of a product's `bom`: a material, and how many of it one unit takes.
///
/// ```
/// fn bolts_in_a_heavy_one(line: &taktsim_model::BomLine) -> u64 {
///     line.qty_of("heavy").get()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct BomLine {
    material: ComponentRef,
    qty: Count,
    by_variant: ByVariant,
}

impl BomLine {
    /// The material or product it takes.
    ///
    /// ```
    /// fn material(line: &taktsim_model::BomLine) -> &str {
    ///     line.material().id()
    /// }
    /// ```
    #[must_use]
    pub const fn material(&self) -> &ComponentRef {
        &self.material
    }

    /// How many a unit of a variant without its own number takes.
    ///
    /// ```
    /// fn qty(line: &taktsim_model::BomLine) -> u64 {
    ///     line.qty().get()
    /// }
    /// ```
    #[must_use]
    pub const fn qty(&self) -> Count {
        self.qty
    }

    /// The variants with their own number, sorted by name.
    ///
    /// ```
    /// fn variants(line: &taktsim_model::BomLine) -> Vec<&str> {
    ///     line.qty_by_variant().iter().map(|(variant, _)| variant.id()).collect()
    /// }
    /// ```
    #[must_use]
    pub fn qty_by_variant(&self) -> &[(ComponentRef, Count)] {
        &self.by_variant.0
    }

    /// How many a unit of `variant` takes.
    ///
    /// ```
    /// fn heavy(line: &taktsim_model::BomLine) -> u64 {
    ///     line.qty_of("heavy").get()
    /// }
    /// ```
    #[must_use]
    pub fn qty_of(&self, variant: &str) -> Count {
        self.by_variant
            .0
            .iter()
            .find(|(name, _)| name.id() == variant)
            .map_or(self.qty, |(_, count)| *count)
    }
}

impl Encode for BomLine {
    /// `{material, qty, qty_by_variant?}`.
    fn encode(&self) -> Json {
        let by_variant = (!self.by_variant.0.is_empty()).then_some(&self.by_variant);
        Json::object([])
            .with("material", &self.material)
            .with("qty", &self.qty)
            .with_optional("qty_by_variant", by_variant)
    }
}

impl Record for BomLine {
    const EXPECTED: &'static str = "a line of a parts list: a mapping with `material` and `qty`";
    const EXAMPLE: &'static str = "{material: bolt, qty: 6 parts}";
    const SCHEMA_NAME: Option<&'static str> = Some("BomLine");
    const DESCRIPTION: Option<&'static str> =
        Some("A material, or another product, and how many of it one unit takes.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let material = fields.required::<MaterialId>("material");
        let qty = fields.required::<Quantity>("qty");
        let by_variant = fields.optional::<ByVariant>("qty_by_variant");
        let (material, qty) = (material?.0, qty?.0);
        let by_variant = by_variant?.unwrap_or_default();
        if qty.get() == 0
            && by_variant.0.iter().all(|(_, count)| count.get() == 0)
            && let Some(entry) = fields.entry("qty")
        {
            fields
                .decoder()
                .within(Segment::Key("qty".to_owned()), |cx| {
                    cx.not_allowed(
                        entry.value(),
                        "0 parts for every variant",
                        "at least 1 part, for some variant if not for all; leave out a material \
                         that is never taken",
                        "1 parts",
                    );
                });
            return None;
        }
        Some(Self {
            material,
            qty,
            by_variant,
        })
    }
}

/// One entry of `products`: something a line makes, with its parts list.
///
/// ```
/// fn main_parts(doc: &taktsim_model::Document) -> Vec<&str> {
///     doc.products()
///         .iter()
///         .filter_map(|p| p.bom().first())
///         .map(|line| line.material().id())
///         .collect()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Product {
    id: ComponentRef,
    bom: Vec<BomLine>,
}

impl Product {
    /// The id.
    ///
    /// ```
    /// fn id(product: &taktsim_model::Product) -> &str {
    ///     product.id()
    /// }
    /// ```
    #[must_use]
    pub fn id(&self) -> &str {
        self.id.id()
    }

    /// The parts list, in the order written: the first line is the main part. At least
    /// one line, no material twice.
    ///
    /// ```
    /// fn lines(product: &taktsim_model::Product) -> usize {
    ///     product.bom().len()
    /// }
    /// ```
    #[must_use]
    pub fn bom(&self) -> &[BomLine] {
        &self.bom
    }
}

impl Encode for Product {
    /// `{bom, id}`, the list in the order written.
    fn encode(&self) -> Json {
        Json::object([]).with("bom", &self.bom).with("id", &self.id)
    }
}

impl Record for Product {
    const EXPECTED: &'static str = "a product: a mapping with `id` and `bom`";
    const EXAMPLE: &'static str = "{id: frame-assembly, bom: [{material: frame, qty: 1 parts}]}";
    const SCHEMA_NAME: Option<&'static str> = Some("Product");
    const DESCRIPTION: Option<&'static str> = Some(
        "Something the line makes: an Assembly names it in `produces`. Its parts list (`bom`) \
         may name another product, which another Assembly makes.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let id = fields.required::<MaterialId>("id");
        let bom = fields.required::<Vec<BomLine>>("bom");
        fields.rule(Json::object([(
            "properties",
            Json::object([("bom", Json::object([("minItems", Json::from(1))]))]),
        )]));
        fields.describe_key(
            "bom",
            "The parts list of one unit, each material once, at most 65535 parts in all. The \
             first line is the main part: the new unit takes over its variant, priority, due \
             date and release time.",
        );
        let bom = bom?;
        let start = fields.node().map_or(Location::new(1, 1), Node::start);
        let entry = fields.entry("bom");
        let mut ok = true;
        fields
            .decoder()
            .within(Segment::Key("bom".to_owned()), |cx| {
                let at = entry.map_or(start, |e| e.value().start());
                if bom.is_empty() {
                    let kind = LoadErrorKind::TooFew {
                        what: "a product's `bom`",
                        min: 1,
                        found: 0,
                        example: "[{material: frame, qty: 1 parts}]",
                    };
                    cx.error(at, kind);
                    ok = false;
                }
                ok &= check_lines(&bom, at, cx);
            });
        let id = id?.0;
        ok.then_some(Self { id, bom })
    }
}

/// Within one list: each material once, the main part in every variant, and a sum that
/// fits for every variant.
fn check_lines(bom: &[BomLine], at: Location, cx: &mut Decoder) -> bool {
    let mut ok = true;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (i, line) in bom.iter().enumerate() {
        let material = &line.material;
        if !seen.insert(material.id()) {
            ok = false;
            cx.within(Segment::Index(i), |cx| {
                cx.within(Segment::Key("material".to_owned()), |cx| {
                    let kind = LoadErrorKind::Repeated {
                        id: material.id().to_owned(),
                    };
                    cx.error(material.place().location(), kind);
                });
            });
        }
    }
    if let Some(main) = bom.first() {
        let zero = if main.qty.get() == 0 {
            Some((vec!["qty"], main.material.place().location()))
        } else {
            main.by_variant
                .0
                .iter()
                .find(|(_, count)| count.get() == 0)
                .map(|(variant, _)| {
                    (
                        vec!["qty_by_variant", variant.id()],
                        variant.place().location(),
                    )
                })
        };
        if let Some((keys, at)) = zero {
            ok = false;
            cx.within(Segment::Index(0), |cx| {
                let kind = LoadErrorKind::NotAllowed {
                    found: format!("0 parts of the main part `{}`", main.material.id()),
                    allowed: "at least 1 part: the first line of a `bom` is the main part, whose \
                              variant, priority and due date the new unit takes over. Put a \
                              material that every unit has first"
                        .to_owned(),
                    example: "1 parts".to_owned(),
                };
                within_keys(cx, &keys, |cx| cx.error(at, kind));
            });
        }
    }
    let variants: BTreeSet<Option<&str>> = std::iter::once(None)
        .chain(
            bom.iter()
                .flat_map(|line| &line.by_variant.0)
                .map(|(variant, _)| Some(variant.id())),
        )
        .collect();
    for variant in variants {
        // At most 65,535 lines of at most 65,535 each: no overflow.
        let total: u64 = bom
            .iter()
            .map(|line| variant.map_or(line.qty, |v| line.qty_of(v)).get())
            .fold(0, u64::saturating_add);
        if total > MAX_QUANTITY {
            ok = false;
            let of = variant.map_or_else(String::new, |v| format!(" for variant `{v}`"));
            let kind = LoadErrorKind::NotAllowed {
                found: format!("{total} parts in one unit{of}"),
                allowed: "at most 65535 parts in one unit: it takes all of them at one instant"
                    .to_owned(),
                example: "[{material: frame, qty: 1 parts}, {material: bolt, qty: 6 parts}]"
                    .to_owned(),
            };
            cx.error(at, kind);
            break;
        }
    }
    ok
}

/// Runs `report` with `keys` on the path.
fn within_keys(cx: &mut Decoder, keys: &[&str], report: impl FnOnce(&mut Decoder)) {
    match keys {
        [] => report(cx),
        [first, rest @ ..] => cx.within(Segment::Key((*first).to_owned()), |cx| {
            within_keys(cx, rest, report);
        }),
    }
}

/// The `materials` section, sorted by id.
#[derive(Debug, Clone, Default)]
pub(crate) struct Materials(pub(crate) Vec<Material>);

impl Decode for Materials {
    const EXPECTED: &'static str = "the materials section: a list of materials";
    const EXAMPLE: &'static str = "[{id: bolt, unit: parts}]";
    const SCHEMA_NAME: Option<&'static str> = Some("Materials");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let mut materials = Vec::<Material>::decode(node, cx)?;
        materials.sort_by(|a, b| a.id().cmp(b.id()));
        Some(Self(materials))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Material>()),
            (
                "description",
                Json::from(
                    "What the line buys. In a model with `materials` or `products`, every Source \
                     names its `material`. An id is unique across both.",
                ),
            ),
        ])
    }
}

/// The `products` section, sorted by id.
#[derive(Debug, Clone, Default)]
pub(crate) struct Products(pub(crate) Vec<Product>);

impl Decode for Products {
    const EXPECTED: &'static str = "the products section: a list of products";
    const EXAMPLE: &'static str = "[{id: frame-assembly, bom: [{material: frame, qty: 1 parts}]}]";
    const SCHEMA_NAME: Option<&'static str> = Some("Products");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let mut products = Vec::<Product>::decode(node, cx)?;
        products.sort_by(|a, b| a.id().cmp(b.id()));
        Some(Self(products))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Product>()),
            (
                "description",
                Json::from("What the line makes, each with its parts list."),
            ),
        ])
    }
}

/// An error of [`check`]: where, and what.
pub(crate) type Broken = (Place, FieldPath, LoadErrorKind);

/// The two sections against each other: every id once, ignoring case; every line of a
/// list names one; and no product contains itself.
pub(crate) fn check(materials: &[Material], products: &[Product]) -> Vec<Broken> {
    let mut broken = check_ids(materials, products);
    let ids: BTreeSet<&str> = materials
        .iter()
        .map(Material::id)
        .chain(products.iter().map(Product::id))
        .collect();
    for line in products.iter().flat_map(Product::bom) {
        let material = line.material();
        if !ids.contains(material.id()) {
            let kind = LoadErrorKind::UnknownValue {
                what: "material",
                found: material.id().to_owned(),
                allowed: ids.iter().map(|id| (*id).to_owned()).collect(),
                suggestion: suggest(material.id(), ids.iter().copied()),
            };
            broken.push((material.place().clone(), material.path().clone(), kind));
        }
    }
    broken.extend(check_containment(products));
    broken
}

fn check_ids(materials: &[Material], products: &[Product]) -> Vec<Broken> {
    let mut all: Vec<&ComponentRef> = materials
        .iter()
        .map(|m| &m.id)
        .chain(products.iter().map(|p| &p.id))
        .collect();
    let mut broken = Vec::new();
    if let Some(extra) = all.get(MAX_MATERIALS) {
        let kind = LoadErrorKind::NotAllowed {
            found: format!("{} materials and products", all.len()),
            allowed: "at most 65535 materials and products in a model".to_owned(),
            example: "[{id: bolt, unit: parts}]".to_owned(),
        };
        broken.push((extra.place().clone(), extra.path().clone(), kind));
    }
    // In the order written, so the later of two is the one reported.
    all.sort_by_key(|id| id.place().location());
    let mut seen: BTreeMap<String, &ComponentRef> = BTreeMap::new();
    for id in all {
        if let Some(first) = seen.get(&id.id().to_ascii_lowercase()) {
            let kind = LoadErrorKind::NotAllowed {
                found: format!(
                    "the id `{}`, after `{}` at {}",
                    id.id(),
                    first.id(),
                    first.place()
                ),
                allowed: "each id once across `materials` and `products`, ignoring case".to_owned(),
                example: format!("{}-2", id.id()),
            };
            broken.push((id.place().clone(), id.path().clone(), kind));
        } else {
            seen.insert(id.id().to_ascii_lowercase(), id);
        }
    }
    broken
}

/// No product contains itself, at any depth: each line that closes a circle is an error,
/// found by a walk without recursion, since a list may go deep.
fn check_containment(products: &[Product]) -> Vec<Broken> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mark {
        OnPath,
        Done,
    }
    let by_id: BTreeMap<&str, &Product> = products.iter().map(|p| (p.id(), p)).collect();
    let mut marks: BTreeMap<&str, Mark> = BTreeMap::new();
    let mut broken = Vec::new();
    for start in products {
        if marks.contains_key(start.id()) {
            continue;
        }
        marks.insert(start.id(), Mark::OnPath);
        let mut path: Vec<(&Product, usize)> = vec![(start, 0)];
        while let Some(top) = path.last_mut() {
            let (product, next) = *top;
            top.1 += 1;
            let Some(line) = product.bom.get(next) else {
                marks.insert(product.id(), Mark::Done);
                path.pop();
                continue;
            };
            let material = line.material();
            let Some(inner) = by_id.get(material.id()).copied() else {
                continue;
            };
            match marks.get(inner.id()) {
                None => {
                    marks.insert(inner.id(), Mark::OnPath);
                    path.push((inner, 0));
                }
                Some(Mark::Done) => {}
                Some(Mark::OnPath) => {
                    let circle: Vec<&str> = path
                        .iter()
                        .map(|(p, _)| p.id())
                        .skip_while(|id| *id != inner.id())
                        .chain([inner.id()])
                        .collect();
                    let kind = LoadErrorKind::NotAllowed {
                        found: format!("a product that contains itself: {}", circle.join(" -> ")),
                        allowed: "a parts list that ends in materials: no product contains \
                                  itself, at any depth"
                            .to_owned(),
                        example: "frame".to_owned(),
                    };
                    broken.push((material.place().clone(), material.path().clone(), kind));
                }
            }
        }
    }
    broken
}
