//! The `fill` section: the units that are in the system when the run starts (ADR-0076).
//!
//! An entry says at which buffer or station units are, of which material and variant, how
//! many, and how much of its cycle the unit at a station has left. Whether they fit there is
//! the domain's to check ([`Catalog::with_fill`](crate::Catalog::with_fill)).

use std::collections::BTreeMap;

use taktsim_units::SimDuration;

use crate::component::ComponentRef;
use crate::decode::{Decode, Decoder, Fields, Record, Schemas};
use crate::error::{FieldPath, Location, Place, Segment};
use crate::json::{Encode, Json};
use crate::syntax::{Node, Value};

/// The most entries of a model.
const MAX_ENTRIES: usize = 65_535;

/// The most units of one entry: more than any buffer needs, and few enough to create.
const MAX_UNITS: u32 = 1_000_000;

/// How many units an entry states: 1 to [`MAX_UNITS`].
struct Units(u32);

impl Decode for Units {
    const EXPECTED: &'static str = "a whole number of parts from 1, such as `12 parts`";
    const EXAMPLE: &'static str = "12 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = taktsim_units::Count::decode(node, cx)?;
        if let Ok(units @ 1..=MAX_UNITS) = u32::try_from(count.get()) {
            return Some(Self(units));
        }
        cx.not_allowed(
            node,
            count.to_string(),
            "from 1 to 1000000 parts",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<taktsim_units::Count>()
    }
}

/// The priority of units: 0 to 255.
struct Priority(u8);

impl Decode for Priority {
    const EXPECTED: &'static str = "a whole number from 0 to 255";
    const EXAMPLE: &'static str = "1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Int(number) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Ok(priority) = u8::try_from(*number) {
            return Some(Self(priority));
        }
        cx.not_allowed(node, number.to_string(), Self::EXPECTED, Self::EXAMPLE);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("integer")),
            ("minimum", Json::from(0)),
            ("maximum", Json::from(255)),
        ])
    }
}

/// One entry of `fill`: units that are at a component when the run starts.
///
/// ```
/// fn units(doc: &taktsim_model::Document) -> u64 {
///     doc.fill().iter().map(|entry| u64::from(entry.quantity())).sum()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Filled {
    at: ComponentRef,
    material: Option<ComponentRef>,
    variant: Option<ComponentRef>,
    quantity: u32,
    priority: u8,
    left: Option<SimDuration>,
    place: Place,
    path: FieldPath,
    /// Where the value of each key was written.
    values: BTreeMap<String, Location>,
}

impl Filled {
    /// The buffer or station where the units are.
    ///
    /// ```
    /// fn at(entry: &taktsim_model::Filled) -> &str {
    ///     entry.at().id()
    /// }
    /// ```
    #[must_use]
    pub const fn at(&self) -> &ComponentRef {
        &self.at
    }

    /// Their material, if the entry names one.
    ///
    /// ```
    /// fn material(entry: &taktsim_model::Filled) -> Option<&str> {
    ///     entry.material().map(|m| m.id())
    /// }
    /// ```
    #[must_use]
    pub const fn material(&self) -> Option<&ComponentRef> {
        self.material.as_ref()
    }

    /// Their variant, if the entry names one.
    ///
    /// ```
    /// fn variant(entry: &taktsim_model::Filled) -> Option<&str> {
    ///     entry.variant().map(|v| v.id())
    /// }
    /// ```
    #[must_use]
    pub const fn variant(&self) -> Option<&ComponentRef> {
        self.variant.as_ref()
    }

    /// How many they are: 1 where the entry does not say.
    ///
    /// ```
    /// fn is_one(entry: &taktsim_model::Filled) -> bool {
    ///     entry.quantity() == 1
    /// }
    /// ```
    #[must_use]
    pub const fn quantity(&self) -> u32 {
        self.quantity
    }

    /// Their priority: 0 where the entry does not say.
    ///
    /// ```
    /// fn is_usual(entry: &taktsim_model::Filled) -> bool {
    ///     entry.priority() == 0
    /// }
    /// ```
    #[must_use]
    pub const fn priority(&self) -> u8 {
        self.priority
    }

    /// The work that the cycle of the unit still needs when the run starts; `None` for a
    /// whole cycle.
    ///
    /// ```
    /// fn is_done(entry: &taktsim_model::Filled) -> bool {
    ///     entry.left() == Some(taktsim_units::SimDuration::ZERO)
    /// }
    /// ```
    #[must_use]
    pub const fn left(&self) -> Option<SimDuration> {
        self.left
    }

    /// Where the entry was written.
    ///
    /// ```
    /// fn line(entry: &taktsim_model::Filled) -> usize {
    ///     entry.place().location().line()
    /// }
    /// ```
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// The entry's path, `fill[i]`.
    ///
    /// ```
    /// fn path(entry: &taktsim_model::Filled) -> String {
    ///     entry.path().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// Where the value of `key` was written, and its path, `fill[i].<key>`; the place is the
    /// entry's if it has no such key.
    ///
    /// ```
    /// fn quantity_path(entry: &taktsim_model::Filled) -> String {
    ///     entry.value("quantity").1.to_string()
    /// }
    /// ```
    #[must_use]
    pub fn value(&self, key: &str) -> (Place, FieldPath) {
        let at = self
            .values
            .get(key)
            .copied()
            .unwrap_or(self.place.location());
        (
            Place::new(self.place.file().map(str::to_owned), at),
            self.path.child(Segment::Key(key.to_owned())),
        )
    }
}

impl Encode for Filled {
    /// `{at, material?, variant?, quantity, priority?, left?}`; a priority of 0 is the
    /// default and left out.
    fn encode(&self) -> Json {
        let priority = (self.priority > 0).then(|| Json::from(u64::from(self.priority)));
        let units = taktsim_units::Count::new(u64::from(self.quantity));
        Json::object([])
            .with("at", &self.at)
            .with_optional("material", self.material.as_ref())
            .with_optional("variant", self.variant.as_ref())
            .with("quantity", &units)
            .with_optional("priority", priority.as_ref())
            .with_optional("left", self.left.as_ref())
    }
}

impl Record for Filled {
    const EXPECTED: &'static str = "units that are in the system when the run starts: a mapping with `at`, the buffer or \
         station where they are";
    const EXAMPLE: &'static str = "{at: buf1, variant: light, quantity: 12 parts}";
    const SCHEMA_NAME: Option<&'static str> = Some("Filled");
    const DESCRIPTION: Option<&'static str> = Some(
        "Units that are at a Buffer or a station when the run starts. The entries of one place \
         are in the order in which the units came there.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let place = Place::new(
            fields.decoder().file().map(str::to_owned),
            fields.node().map_or(Location::new(1, 1), Node::start),
        );
        let path = fields.decoder().path().clone();
        let values = fields.node().map(values).unwrap_or_default();
        let at = fields.required::<ComponentRef>("at");
        let material = fields.optional::<ComponentRef>("material");
        let variant = fields.optional::<ComponentRef>("variant");
        let quantity = fields.optional::<Units>("quantity");
        let priority = fields.optional::<Priority>("priority");
        let left = fields.optional::<SimDuration>("left");
        for (key, text) in [
            (
                "at",
                "The Buffer, Machine, Assembly, Inspection or Split where the units are.",
            ),
            (
                "material",
                "Their material. Needed in a model with `materials` or `products`, and only \
                 there; at an Assembly, the product is the unit in its cycle, and a part lies beside it.",
            ),
            (
                "variant",
                "Their variant. Needed where the Sources give several.",
            ),
            ("quantity", "How many of them. Default `1 parts`."),
            (
                "priority",
                "Higher goes first, where a station or a buffer goes by priority. Default 0.",
            ),
            (
                "left",
                "How much working time the cycle of the unit at a station still needs; `0s` if \
                 it is finished. Left out: its whole cycle.",
            ),
        ] {
            fields.describe_key(key, text);
        }
        let (material, variant) = (material?, variant?);
        let (quantity, priority, left) = (quantity?, priority?, left?);
        Some(Self {
            at: at?,
            material,
            variant,
            quantity: quantity.map_or(1, |units| units.0),
            priority: priority.map_or(0, |priority| priority.0),
            left,
            place,
            path,
            values,
        })
    }
}

/// Where the value of each key of `node`, a mapping, was written.
fn values(node: &Node) -> BTreeMap<String, Location> {
    let Value::Map(entries) = node.value() else {
        return BTreeMap::new();
    };
    entries
        .iter()
        .map(|entry| (entry.key().to_owned(), entry.value().start()))
        .collect()
}

/// The `fill` section, in its own order: the units of one place come in that order.
#[derive(Debug, Clone, Default)]
pub(crate) struct Fill(pub(crate) Vec<Filled>);

impl Decode for Fill {
    const EXPECTED: &'static str = "the fill section: a list of units at their places";
    const EXAMPLE: &'static str = "[{at: buf1, variant: light, quantity: 12 parts}]";
    const SCHEMA_NAME: Option<&'static str> = Some("Fill");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let list = Vec::<Filled>::decode(node, cx)?;
        if list.len() > MAX_ENTRIES {
            cx.not_allowed(
                node,
                format!("{} entries", list.len()),
                "at most 65535 entries",
                "one entry for all alike units of a place, with their `quantity`",
            );
            return None;
        }
        Some(Self(list))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Filled>()),
            (
                "description",
                Json::from(
                    "The units that are in the system when the run starts; without it, it \
                     starts empty. It is not part of the system hash, as what lies in a line \
                     is not another line.",
                ),
            ),
        ])
    }
}
