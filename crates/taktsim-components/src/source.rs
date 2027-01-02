//! Source: where parts come from (spec §4, ADR-0022 §7).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{
    Component, ComponentError, ComponentId, Context, Delivery, ItemId, Ledger, Violation,
};
use taktsim_model::{
    ComponentParams, ComponentRef, Decode, Decoder, Distribution, Encode, Fields, Json,
    LoadErrorKind, Location, Node, Record, Schemas, Segment, Value,
};
use taktsim_units::{Count, Ratio, SimTime};

use crate::clock::{self, Timer};
use crate::flow::{Flow, FlowShared, Plan, StationFacts, variant_id};
use crate::kept::KeptQueue;
use crate::message::{FlowMessage, ItemAttrs, MaterialId, OfferedUnit, SourceStateNote, VariantId};
use crate::params::{
    Interarrival, MAX_NAME, MaterialRef, Units, VARIANT_NAME_RULE, VariantRef, draws,
    is_variant_name,
};
use crate::port::Outlet;
use crate::quality::SHARE_TOLERANCE;
use crate::route::{Part, Route, split_target};
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, Ports, WaitRoles, Wiring};
use crate::sequence::{Cursor, VariantSequence};
use crate::state::SourceState;

/// The variants of a Source with their shares, sorted by name, and where the
/// mapping is written, for a check over the whole model.
#[derive(Debug, Clone)]
pub(crate) struct VariantMix {
    shares: BTreeMap<String, Ratio>,
    at: Location,
}

impl Decode for VariantMix {
    const EXPECTED: &'static str =
        "a mapping from variant to share, such as `{basic: 80%, premium: 20%}`";
    const EXAMPLE: &'static str = "{basic: 80%, premium: 20%}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Map(entries) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if entries.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a Source's variants",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let mut shares = BTreeMap::new();
        let mut ok = true;
        for entry in entries {
            let name = entry.key();
            cx.within(Segment::Key(name.to_owned()), |cx| {
                if !is_variant_name(name) {
                    // The key is what is wrong, so the example is a name.
                    let kind = LoadErrorKind::NotAllowed {
                        found: name.to_owned(),
                        allowed: VARIANT_NAME_RULE.to_owned(),
                        example: "basic".to_owned(),
                    };
                    cx.error(entry.key_start(), kind);
                    ok = false;
                    return;
                }
                let Some(share) = Ratio::decode(entry.value(), cx) else {
                    ok = false;
                    return;
                };
                if share.as_percent() <= 0.0 {
                    cx.not_allowed(
                        entry.value(),
                        share.to_string(),
                        "a share above 0%; leave out a variant that is never made",
                        "20%",
                    );
                    ok = false;
                    return;
                }
                shares.insert(name.to_owned(), share);
            });
        }
        if !ok {
            return None;
        }
        let total: f64 = shares.values().map(|s| s.as_percent()).sum();
        if (total - 100.0).abs() > SHARE_TOLERANCE {
            cx.not_allowed(
                node,
                format!("shares summing to {total}%"),
                "shares summing to 100%",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self {
            shares,
            at: node.start(),
        })
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            ("minProperties", Json::from(1)),
            // A name is ASCII, so its bytes are its code points.
            (
                "propertyNames",
                schemas
                    .of::<taktsim_model::ComponentRef>()
                    .with("maxLength", &Json::from(MAX_NAME as u64)),
            ),
            ("additionalProperties", schemas.of::<Ratio>()),
            (
                "description",
                Json::from(
                    "The share of each variant, each above 0 %, summing to 100 %. One variant and \
                     one priority per batch. Default: one variant, `default`.",
                ),
            ),
        ])
    }
}

impl Encode for VariantMix {
    fn encode(&self) -> Json {
        Json::Object(
            self.shares
                .iter()
                .map(|(name, share)| (name.clone(), share.encode()))
                .collect(),
        )
    }
}

/// A Source's `priority`: 0 to 255, higher goes first.
#[derive(Debug, Clone, Copy)]
struct Priority(u8);

impl Decode for Priority {
    const EXPECTED: &'static str = "a whole number from 0 to 255";
    const EXAMPLE: &'static str = "1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Int(number) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let Ok(priority) = u8::try_from(*number) else {
            cx.not_allowed(node, number.to_string(), Self::EXPECTED, Self::EXAMPLE);
            return None;
        };
        Some(Self(priority))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("integer")),
            ("minimum", Json::from(0)),
            ("maximum", Json::from(255)),
            (
                "description",
                Json::from(
                    "The priority of its parts in a buffer with the `priority` discipline: higher \
                     goes first, default 0.",
                ),
            ),
        ])
    }
}

impl Encode for Priority {
    fn encode(&self) -> Json {
        u32::from(self.0).encode()
    }
}

/// The variants of a Source with `releases: orders`, sorted by name (ADR-0056 §2).
#[derive(Debug, Clone)]
struct VariantList {
    names: BTreeSet<String>,
    at: Location,
}

impl VariantList {
    const EXAMPLE: &'static str = "[light, heavy]";
}

/// `variants`: shares drawn at random, or the plain list beside `releases: orders`.
#[derive(Debug, Clone)]
enum Variants {
    Mix(VariantMix),
    List(VariantList),
}

impl Decode for Variants {
    const EXPECTED: &'static str = VariantMix::EXPECTED;
    const EXAMPLE: &'static str = VariantMix::EXAMPLE;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(entries) = node.value() else {
            return VariantMix::decode(node, cx).map(Self::Mix);
        };
        // Whether a list may stand here, and an empty one, depends on `releases` beside it.
        let mut names = BTreeSet::new();
        let mut ok = true;
        for (i, entry) in entries.iter().enumerate() {
            cx.within(Segment::Index(i), |cx| {
                let Some(name) = VariantRef::decode(entry, cx) else {
                    ok = false;
                    return;
                };
                if !names.insert(name.0.id().to_owned()) {
                    let kind = LoadErrorKind::Repeated {
                        id: name.0.id().to_owned(),
                    };
                    cx.error(entry.start(), kind);
                    ok = false;
                }
            });
        }
        ok.then(|| {
            Self::List(VariantList {
                names,
                at: node.start(),
            })
        })
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let list = Json::object([
            ("type", Json::from("array")),
            (
                "items",
                schemas
                    .of::<VariantRef>()
                    .with("description", &"A variant that its orders may name."),
            ),
            ("minItems", Json::from(1)),
            ("uniqueItems", Json::from(true)),
            (
                "description",
                Json::from(
                    "Only with `releases: orders`: the variants its orders may name, so that times \
                     by variant may name one that no order of this list has. Default: those the \
                     orders name.",
                ),
            ),
        ]);
        Json::object([(
            "oneOf",
            Json::Array(vec![VariantMix::schema(schemas), list]),
        )])
    }
}

impl Encode for Variants {
    fn encode(&self) -> Json {
        match self {
            Self::Mix(mix) => mix.encode(),
            Self::List(list) => Json::Array(
                list.names
                    .iter()
                    .map(|name| Json::from(name.as_str()))
                    .collect(),
            ),
        }
    }
}

/// `releases`: what a Source takes its parts from. Only `orders` for now.
#[derive(Debug, Clone, Copy)]
struct Releases {
    at: Location,
}

impl Decode for Releases {
    const EXPECTED: &'static str = "what it releases: `orders`";
    const EXAMPLE: &'static str = "orders";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let text = String::decode(node, cx)?;
        if text == "orders" {
            return Some(Self { at: node.start() });
        }
        let kind = LoadErrorKind::UnknownValue {
            what: "list to release",
            suggestion: taktsim_model::suggest(&text, ["orders"]),
            found: text,
            allowed: vec!["orders".to_owned()],
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("enum", Json::Array(vec![Json::from("orders")])),
            (
                "description",
                Json::from(
                    "Take its parts from the section `orders`: exactly as many as are ordered, by \
                     release date, then in the order of the list (or by `release_rule`), each \
                     order in full before the next and none before its release date. They carry their order's variant, \
                     priority and due date, so `interarrival`, `batch`, `sequence`, `priority`, \
                     `priority_mix` and `due_in` do not go with it.",
                ),
            ),
        ])
    }
}

impl Encode for Releases {
    fn encode(&self) -> Json {
        Json::from("orders")
    }
}

/// `release_rule`: which order a Source with `releases: orders` starts next, of those
/// whose release date has come (ADR-0056 §2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ReleaseRule {
    /// The earliest release date, then the order of the list.
    #[default]
    ReleaseDate,
    /// The highest priority, then as [`ReleaseDate`](Self::ReleaseDate).
    Priority,
}

impl ReleaseRule {
    const ALL: [Self; 2] = [Self::ReleaseDate, Self::Priority];

    const fn as_str(self) -> &'static str {
        match self {
            Self::ReleaseDate => "release_date",
            Self::Priority => "priority",
        }
    }
}

impl Decode for ReleaseRule {
    const EXPECTED: &'static str = "release_date or priority";
    const EXAMPLE: &'static str = "priority";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let text = crate::params::text(node, cx, Self::EXAMPLE)?;
        if let Some(rule) = Self::ALL.into_iter().find(|rule| rule.as_str() == text) {
            return Some(rule);
        }
        let words = Self::ALL.map(Self::as_str);
        let kind = LoadErrorKind::UnknownValue {
            what: "release rule",
            suggestion: taktsim_model::suggest(&text, words),
            found: text,
            allowed: words.map(str::to_owned).to_vec(),
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            (
                "enum",
                Json::Array(Self::ALL.map(|rule| Json::from(rule.as_str())).to_vec()),
            ),
            (
                "description",
                Json::from(
                    "Which order starts next, of those whose release date has come: the earliest \
                     release date, or the highest `priority`, then the earliest release date; \
                     then the order of the list. An order that has started is given out in full \
                     first. Needs `releases: orders`. Default release_date.",
                ),
            ),
        ])
    }
}

impl Encode for ReleaseRule {
    fn encode(&self) -> Json {
        self.as_str().into()
    }
}

/// One entry of `priority_mix`.
#[derive(Debug, Clone, Copy)]
struct PriorityShare {
    priority: Priority,
    share: Ratio,
}

impl Record for PriorityShare {
    const EXPECTED: &'static str = "a priority and its share, such as `{priority: 1, share: 20%}`";
    const EXAMPLE: &'static str = "{priority: 1, share: 20%}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let priority = fields.required("priority");
        let share = fields.required("share");
        Some(Self {
            priority: priority?,
            share: share?,
        })
    }
}

impl Encode for PriorityShare {
    fn encode(&self) -> Json {
        Json::object([])
            .with("priority", &self.priority)
            .with("share", &self.share)
    }
}

/// `priority_mix`: at least two entries, distinct priorities, shares above 0 %
/// summing to 100 %, sorted by priority (ADR-0023 §7). A list, because the keys of a
/// JSON mapping are text and a priority is a number.
#[derive(Debug, Clone)]
struct PriorityMix(Vec<PriorityShare>);

impl Decode for PriorityMix {
    const EXPECTED: &'static str = "a list of priorities with shares, such as `[{priority: 1, share: 20%}, {priority: 0, share: 80%}]`";
    const EXAMPLE: &'static str = "[{priority: 1, share: 20%}, {priority: 0, share: 80%}]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.len() < 2 {
            let kind = LoadErrorKind::TooFew {
                what: "a priority_mix",
                min: 2,
                found: items.len(),
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let mut entries = Vec::<PriorityShare>::decode(node, cx)?;
        let mut ok = true;
        for (i, entry) in entries.iter().enumerate() {
            if entries[..i]
                .iter()
                .any(|e| e.priority.0 == entry.priority.0)
            {
                cx.within(Segment::Index(i), |cx| {
                    cx.not_allowed(
                        &items[i],
                        format!("the priority {} twice", entry.priority.0),
                        "each priority once",
                        Self::EXAMPLE,
                    );
                });
                ok = false;
            }
            if entry.share.as_percent() <= 0.0 {
                cx.within(Segment::Index(i), |cx| {
                    cx.not_allowed(
                        &items[i],
                        entry.share.to_string(),
                        "a share above 0%; leave out a priority that never occurs",
                        Self::EXAMPLE,
                    );
                });
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        let total: f64 = entries.iter().map(|e| e.share.as_percent()).sum();
        if (total - 100.0).abs() > SHARE_TOLERANCE {
            cx.not_allowed(
                node,
                format!("shares summing to {total}%"),
                "shares summing to 100%",
                Self::EXAMPLE,
            );
            return None;
        }
        entries.sort_by_key(|e| e.priority.0);
        Some(Self(entries))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<PriorityShare>()),
            ("minItems", Json::from(2)),
            (
                "description",
                Json::from(
                    "The share of each priority, instead of `priority`, each above 0 %, summing to \
                     100 %. One priority per batch.",
                ),
            ),
        ])
    }
}

impl Encode for PriorityMix {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

/// `due_in`: the time from a part's creation to its due date. Zero is allowed.
#[derive(Debug, Clone, Copy)]
struct DueIn(Distribution);

impl Decode for DueIn {
    const EXPECTED: &'static str = Distribution::EXPECTED;
    const EXAMPLE: &'static str = "{dist: uniform, min: 2h, max: 8h}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Distribution::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Distribution>().with(
            "description",
            &"The due date of its parts, from creation. Needs `interarrival`: an on-demand part \
              is created when it is accepted, so a rule would rank it by a date it does not yet \
              have. Absent, or a date past the end of the clock (about 584 years): no due date.",
        )
    }
}

impl Encode for DueIn {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

/// `type: Source`: where parts come from.
///
/// `interarrival` is the time between batches, counted from the last part of
/// the batch leaving; absent, the Source makes a part whenever the next
/// component takes one. `batch` (default `1 parts`) needs `interarrival`.
/// `variants` gives the shares of each variant, `priority` (0 to 255, default
/// 0) the priority of its parts, or `priority_mix` the share of each priority.
/// `due_in`, which needs `interarrival`, gives their due date from creation; a
/// date past the end of the clock is no due date. `sequence`, instead of
/// `variants` and without `batch`, gives the order its variants are released in,
/// repeating from the first entry, with nothing drawn (ADR-0034). `material` says what
/// its parts are, in a model with `materials` or `products` (ADR-0054 §1).
/// `releases: orders` takes its parts from the section `orders` instead, with
/// `variants` a plain list if there is one, and `release_rule` which order starts next
/// (ADR-0056 §2).
///
/// ```
/// use taktsim_components::Source;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source, interarrival: 40s, batch: 2 parts, variants: {premium: 20%, basic: 80%}, priority: 1}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// let source = model.document().components()[0].params::<Source>();
/// assert!(source.is_some_and(|s| !s.on_demand()));
/// assert!(model.canonical_json().contains(r#""variants":{"basic":"80%","premium":"20%"}"#));
///
/// // "3 large in every 10, evenly spaced", written out; runs merge when normalized.
/// let ordered = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source, interarrival: 40s, sequence: [large, small, small, large, small, small, large, small, {variant: small, count: 2 parts}]}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// assert!(ordered.canonical_json().contains(
///     r#""sequence":["large",{"count":"2 parts","variant":"small"},"large",{"count":"2 parts","variant":"small"},"large",{"count":"3 parts","variant":"small"}]"#
/// ));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Source {
    interarrival: Option<Distribution>,
    batch: Option<Count>,
    variants: Option<Variants>,
    sequence: Option<VariantSequence>,
    priority: Option<Priority>,
    priority_mix: Option<PriorityMix>,
    due_in: Option<DueIn>,
    material: Option<ComponentRef>,
    releases: Option<Releases>,
    release_rule: Option<ReleaseRule>,
}

impl Source {
    /// What its parts are, as written; `None` in a model without materials.
    pub(crate) const fn material(&self) -> Option<&ComponentRef> {
        self.material.as_ref()
    }

    /// Where it says that it takes its parts from the section `orders`, if it does.
    pub(crate) fn releases_orders(&self) -> Option<Location> {
        self.releases.map(|releases| releases.at)
    }

    /// Which of its orders starts next.
    pub(crate) fn release_rule(&self) -> ReleaseRule {
        self.release_rule.unwrap_or_default()
    }

    /// The variants its orders may name, where it says so.
    pub(crate) const fn variant_list(&self) -> Option<&BTreeSet<String>> {
        match &self.variants {
            Some(Variants::List(list)) => Some(&list.names),
            Some(Variants::Mix(_)) | None => None,
        }
    }

    /// The shares of its variants.
    const fn mix(&self) -> Option<&VariantMix> {
        match &self.variants {
            Some(Variants::Mix(mix)) => Some(mix),
            Some(Variants::List(_)) | None => None,
        }
    }

    /// Whether it makes a part when the next component takes one: no `interarrival`.
    /// One with `releases: orders` does so while an order is released.
    ///
    /// ```
    /// use taktsim_components::Source;
    /// use taktsim_model::{Format, Loader};
    ///
    /// let registry = taktsim_components::standard()?;
    /// let model = Loader::new(registry.catalog()).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
    ///      flow: [[source, cut, sink]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let source = model.document().components()[0].params::<Source>();
    /// assert!(source.is_some_and(Source::on_demand));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn on_demand(&self) -> bool {
        self.interarrival.is_none()
    }

    /// The names of the variants it makes, sorted: those of its `variants`, or
    /// the names in its `sequence`; `None` if it declares none.
    pub(crate) fn variant_names(&self) -> Option<impl Iterator<Item = &str>> {
        let shares = self.mix().map(|mix| mix.shares.keys());
        let listed = self.variant_list();
        let sequence = self.sequence.as_ref().map(VariantSequence::names);
        if shares.is_none() && sequence.is_none() && listed.is_none() {
            return None;
        }
        Some(
            shares
                .into_iter()
                .flatten()
                .chain(listed.into_iter().flatten())
                .chain(sequence.into_iter().flatten())
                .map(String::as_str),
        )
    }

    /// The key that declares its variants, where it is written and a valid value
    /// of it; `None` if it declares none.
    pub(crate) fn variants_at(&self) -> Option<(&'static str, Location, &'static str)> {
        self.variants
            .as_ref()
            .map(|variants| match variants {
                Variants::Mix(mix) => ("variants", mix.at, VariantMix::EXAMPLE),
                Variants::List(list) => ("variants", list.at, VariantList::EXAMPLE),
            })
            .or_else(|| {
                self.sequence
                    .as_ref()
                    .map(|s| ("sequence", s.at(), VariantSequence::EXAMPLE))
            })
    }
}

impl Encode for Source {
    fn encode(&self) -> Json {
        Json::object([])
            .with_optional("interarrival", self.interarrival.as_ref())
            .with_optional("batch", self.batch.as_ref())
            .with_optional("variants", self.variants.as_ref())
            .with_optional("sequence", self.sequence.as_ref())
            .with_optional("priority", self.priority.as_ref())
            .with_optional("priority_mix", self.priority_mix.as_ref())
            .with_optional("due_in", self.due_in.as_ref())
            .with_optional("material", self.material.as_ref())
            .with_optional("releases", self.releases.as_ref())
            .with_optional("release_rule", self.release_rule.as_ref())
    }
}

impl ComponentParams for Source {
    const TYPE: &'static str = "Source";
    const EXAMPLE: &'static str =
        "{id: source, type: Source, interarrival: {dist: exponential, mean: 40s}}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let interarrival = fields.optional::<Interarrival>("interarrival");
        let batch = fields.optional::<Units>("batch");
        let variants = fields.optional::<Variants>("variants");
        let sequence = fields.optional("sequence");
        let priority = fields.optional("priority");
        let priority_mix = fields.optional("priority_mix");
        let due_in = fields.optional("due_in");
        let material = fields.optional::<MaterialRef>("material");
        let releases = fields.optional::<Releases>("releases");
        let release_rule = fields.optional::<ReleaseRule>("release_rule");
        fields.needs("batch", &["interarrival"]);
        fields.needs("due_in", &["interarrival"]);
        fields.needs("release_rule", &["releases"]);
        if !releases_alone(fields) {
            return None;
        }
        // Two keys that no value of either alone could fix: reported at the
        // Source, whose entry the example is, as for `batch` below (ADR-0034 §7).
        if fields.entry("sequence").is_some()
            && fields.entry("variants").is_some()
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                "`sequence` together with `variants`",
                "one of them: a stated order, or shares drawn at random",
                "{id: source, type: Source, interarrival: 1min, sequence: [large, small, small]}",
            );
            return None;
        }
        // Before the rule on `batch` alone, whose fix would not be this one.
        if fields.entry("batch").is_some()
            && fields.entry("sequence").is_some()
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                "`batch` together with `sequence`",
                "`sequence` makes one part at a time; for parts of one variant in a row write a \
                 run such as `{variant: large, count: 4 parts}`",
                "{id: source, type: Source, interarrival: 1min, sequence: [{variant: large, count: 4 parts}, small]}",
            );
            return None;
        }
        // Reported at the Source, whose entry the example is: no value of
        // `batch` alone would be valid.
        if fields.entry("batch").is_some()
            && fields.entry("interarrival").is_none()
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                "a batch on a Source without `interarrival`",
                "`batch` together with `interarrival`: an on-demand Source makes one part at a \
                 time",
                "{id: source, type: Source, interarrival: 40s, batch: 2 parts}",
            );
            return None;
        }
        if let Some(entry) = fields.entry("due_in")
            && fields.entry("interarrival").is_none()
        {
            let cx = fields.decoder();
            cx.within(Segment::Key("due_in".to_owned()), |cx| {
                cx.not_allowed(
                    entry.value(),
                    "a due date on a Source without `interarrival`",
                    "`due_in` together with `interarrival`: an on-demand part is created when it \
                     is accepted, so a rule would rank it by a date it does not yet have, and \
                     counting from the offer would measure time blocked, not an order's age",
                    "{id: source, type: Source, interarrival: 40s, due_in: 8h}",
                );
            });
            return None;
        }
        if let Some(entry) = fields.entry("priority_mix")
            && fields.entry("priority").is_some()
        {
            let cx = fields.decoder();
            cx.within(Segment::Key("priority_mix".to_owned()), |cx| {
                cx.not_allowed(
                    entry.value(),
                    "`priority_mix` together with `priority`",
                    "one of them: one priority for every part, or the share of each",
                    "{id: source, type: Source, priority_mix: [{priority: 1, share: 20%}, {priority: 0, share: 80%}]}",
                );
            });
            return None;
        }
        Some(Self {
            interarrival: interarrival?.map(|i| i.0),
            batch: batch?.map(|b| b.0),
            variants: variants?,
            sequence: sequence?,
            priority: priority?,
            priority_mix: priority_mix?,
            due_in: due_in?,
            material: material?.map(|m| m.0),
            releases: releases?,
            release_rule: release_rule?,
        })
    }
}

/// What does not go with `releases: orders`, since its orders say it; and a plain list of
/// `variants`, which goes only with it. Whether the keys fit.
fn releases_alone(fields: &mut Fields<'_, '_>) -> bool {
    let example = "{id: source, type: Source, releases: orders}";
    let Some(node) = fields.node() else {
        return true;
    };
    let is_list = |fields: &Fields<'_, '_>| {
        fields
            .entry("variants")
            .map(|entry| matches!(entry.value().value(), Value::List(_)))
    };
    let listed = is_list(fields);
    if fields.entry("releases").is_none() {
        if fields.entry("release_rule").is_some() {
            fields.decoder().not_allowed(
                node,
                "`release_rule` on a Source without `releases: orders`",
                "`release_rule` together with `releases: orders`: it says which order starts next",
                "{id: source, type: Source, releases: orders, release_rule: priority}",
            );
            return false;
        }
        if listed == Some(true)
            && let Some(entry) = fields.entry("variants")
        {
            fields
                .decoder()
                .within(Segment::Key("variants".to_owned()), |cx| {
                    // A list goes with orders, which say how many of each.
                    cx.wrong_type::<VariantMix>(entry.value());
                });
            return false;
        }
        return true;
    }
    if let Some(entry) = fields.entry("variants") {
        let kind = match entry.value().value() {
            Value::List(variants) if variants.is_empty() => Some(LoadErrorKind::TooFew {
                what: "a Source's variants",
                min: 1,
                found: 0,
                example: VariantList::EXAMPLE,
            }),
            // One value is refused where it is read.
            Value::List(_)
            | Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_) => None,
            Value::Map(_) => Some(LoadErrorKind::WrongType {
                expected: "a list of the variants its orders may name, such as `[light, heavy]`, \
                           or no `variants`: beside `releases: orders` they have no shares",
                example: VariantList::EXAMPLE,
                found: entry.value().found(),
            }),
        };
        if let Some(kind) = kind {
            let variants = Segment::Key("variants".to_owned());
            fields
                .decoder()
                .within(variants, |cx| cx.error(entry.value().start(), kind));
            return false;
        }
    }
    let beside = [
        "interarrival",
        "batch",
        "sequence",
        "priority",
        "priority_mix",
        "due_in",
    ]
    .into_iter()
    .find(|key| fields.entry(key).is_some());
    let Some(key) = beside else {
        return true;
    };
    fields.decoder().not_allowed(
        node,
        format!("`{key}` together with `releases: orders`"),
        "`releases: orders` without it: the orders say how many parts come, when, in which order \
         and with which priority and due date",
        example,
    );
    false
}

impl ComponentType<Flow> for Source {
    const PORTS: Ports = Ports::Outlet;
    const STATES: &'static [&'static str] = &SourceState::NAMES;
    const WAIT_ROLES: WaitRoles = WaitRoles {
        items: &[],
        room: Some(SourceState::Blocked.as_str()),
        members: None,
        people: None,
        equipment: None,
    };
    const FOLLOWS_CALENDAR: bool = true;
    /// A part is released when it leaves: ADR-0022 §7.
    const CREATION: Creation = Creation::HeldUntilFirstMove;
    const HOLD_FEWER: Option<&'static str> = Some("batch: 1 parts");
    const SUMMARY: &'static [&'static str] = &[
        "material",
        "releases",
        "interarrival",
        "variants",
        "sequence",
        "batch",
    ];

    /// It does no work.
    fn places(&self) -> u32 {
        1
    }

    fn draws_random(&self) -> bool {
        let Self {
            interarrival,
            batch: _,
            variants,
            // An order draws nothing (ADR-0034 §4).
            sequence: _,
            priority: _,
            priority_mix,
            due_in,
            material: _,
            // A list of orders neither.
            releases: _,
            release_rule: _,
        } = self;
        let shares = match variants {
            Some(Variants::Mix(mix)) => mix.shares.len(),
            Some(Variants::List(_)) | None => 0,
        };
        interarrival.as_ref().is_some_and(draws)
            || shares >= 2
            || priority_mix.as_ref().is_some_and(|mix| mix.0.len() >= 2)
            || due_in.as_ref().is_some_and(|due| draws(&due.0))
    }

    fn facts(&self) -> StationFacts {
        StationFacts {
            routes: true,
            ..StationFacts::default()
        }
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let interarrival =
            self.interarrival
                .map(|d| d.sampler())
                .transpose()
                .map_err(|source| BuildError::Distribution {
                    path: wiring.path().clone(),
                    source: Box::new(source),
                })?;
        let shared = wiring.shared();
        let default = [("default", 1.0)];
        let mut mix = Vec::new();
        let mut names = Vec::new();
        let mut sequence = None;
        let mut orders = None;
        if self.releases.is_some() {
            let none = Plan::default();
            let plan = shared.releases(wiring.id()).unwrap_or(&none);
            // The names it may give, whether an order of this list has them or not.
            let given: BTreeSet<&str> = self
                .variant_names()
                .map_or_else(|| plan.variants(), Iterator::collect);
            for name in given {
                names.push((variant_id(shared, name, wiring.path())?, name.to_owned()));
            }
            orders = Some(OrderBook::new(plan, |name| {
                variant_id(shared, name, wiring.path())
            })?);
        } else if let Some(order) = &self.sequence {
            // An order: no shares, no draw; its names noted sorted, as for shares.
            for name in order.names() {
                names.push((variant_id(shared, name, wiring.path())?, name.clone()));
            }
            let mut runs = Vec::new();
            for (name, count) in order.runs() {
                runs.push((variant_id(shared, name, wiring.path())?, count));
            }
            sequence = Some(Cursor::new(runs));
        } else {
            let mut cumulative = 0.0;
            let declared: Vec<(&str, f64)> = self.mix().map_or_else(
                || default.to_vec(),
                |m| {
                    m.shares
                        .iter()
                        .map(|(name, share)| (name.as_str(), share.as_fraction()))
                        .collect()
                },
            );
            for (name, fraction) in declared {
                let id = variant_id(shared, name, wiring.path())?;
                cumulative += fraction;
                mix.push((id, cumulative));
                names.push((id, name.to_owned()));
            }
        }
        let (mut priorities, mut priority_shares, mut total) = (Vec::new(), Vec::new(), 0.0);
        for entry in self.priority_mix.iter().flat_map(|mix| mix.0.iter()) {
            total += entry.share.as_fraction();
            priorities.push(entry.priority.0);
            priority_shares.push(total);
        }
        let due_in = self
            .due_in
            .map(|d| d.0.sampler())
            .transpose()
            .map_err(|source| BuildError::Distribution {
                path: wiring.path().clone(),
                source: Box::new(source),
            })?;
        Ok(Box::new(SourceBehaviour {
            interarrival,
            interval_stream: None,
            variant_stream: None,
            batch: self.batch.map_or(1, Count::get),
            mix,
            sequence,
            orders,
            names,
            material: shared.source_material(wiring.id()),
            priority: self.priority.map_or(0, |p| p.0),
            priorities,
            priority_shares,
            priority_stream: None,
            due_in,
            due_stream: None,
            downstream: wiring.downstream().to_vec(),
            clock_end: wiring.clock_end().clone(),
            outlet: Outlet::new(shared.route_table(wiring.id())),
            held: KeptQueue::default(),
            next: None,
            drawn: 0,
            created: 0,
            emitted: 0,
            noted: None,
            ledger: Ledger::new(),
            interval: Timer::Never,
            outside: shared.follow(wiring.id()).is_some_and(|f| f.starts_off),
            stopped: false,
            created_at_close: 0,
            giving: false,
        }))
    }
}

/// The orders a Source gives out, one after the other (ADR-0056 §2).
struct OrderBook {
    plan: Plan,
    /// The variant of each order of the plan.
    variants: Vec<VariantId>,
    /// The first order whose release date had not come when it last looked.
    waiting: usize,
    /// The orders before it that have not started, by rank.
    ready: BTreeSet<(Reverse<u8>, usize)>,
    /// The one being given out.
    current: Option<usize>,
    /// How many of its units are.
    given: u64,
    /// The wait for the next release date. The Source's calendar does not stop it: dates
    /// are dates.
    wait: Timer,
}

impl OrderBook {
    fn new(
        plan: &Plan,
        variant: impl Fn(&str) -> Result<VariantId, BuildError>,
    ) -> Result<Self, BuildError> {
        let variants = plan
            .orders
            .iter()
            .map(|order| variant(&order.variant))
            .collect::<Result<_, BuildError>>()?;
        Ok(Self {
            plan: plan.clone(),
            variants,
            waiting: 0,
            ready: BTreeSet::new(),
            current: None,
            given: 0,
            wait: Timer::Never,
        })
    }

    /// The order whose unit is next: the one being given out, or the first of those whose
    /// date has come.
    fn next(&self) -> Option<usize> {
        self.current
            .or_else(|| self.ready.first().map(|(_, at)| *at))
    }

    /// Takes in the orders whose release date has come by `now`.
    fn admit(&mut self, now: SimTime) {
        while self
            .plan
            .orders
            .get(self.waiting)
            .is_some_and(|order| order.from <= now)
        {
            self.ready.insert(self.plan.rank(self.waiting));
            self.waiting += 1;
        }
    }

    /// Counts one unit of the next order, and returns the order's number.
    fn give(&mut self, now: SimTime) -> Option<u32> {
        let at = self.next()?;
        if self.current.is_none() {
            self.ready.pop_first();
            self.current = Some(at);
            self.given = 0;
        }
        let order = self.plan.orders.get(at)?;
        let number = order.number;
        self.given += 1;
        if self.given >= order.units {
            self.current = None;
            self.admit(now);
        }
        Some(number)
    }

    /// Starts the wait for the next release date, if there is one to wait for: with
    /// orders in hand only where a later one may go before them.
    fn wait(
        &mut self,
        clock_end: &ClockEnd,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let now = ctx.now();
        if self.wait.is_running() {
            return Ok(());
        }
        self.admit(now);
        let waits = match self.plan.rule {
            ReleaseRule::ReleaseDate => self.next().is_none(),
            ReleaseRule::Priority => true,
        };
        if waits && let Some(order) = self.plan.orders.get(self.waiting) {
            let after = order.from.checked_duration_since(now)?;
            self.wait = Timer::start(Some(after), FlowMessage::NextArrival, clock_end, ctx)?;
        }
        Ok(())
    }
}

/// A part drawn ahead at an on-demand Source: it has no item yet, and a due date only
/// from an order (ADR-0023 §7).
#[derive(Debug, Clone, Copy)]
struct NextPart {
    attrs: ItemAttrs,
    route: Route,
    since: SimTime,
    number: u64,
    /// Of which order it is, by its place in the book.
    order: Option<usize>,
}

impl NextPart {
    const fn offered(&self) -> OfferedUnit {
        OfferedUnit {
            item: None,
            variant: self.attrs.variant,
            priority: self.attrs.priority,
            due: self.attrs.due(),
            since: self.since,
        }
    }
}

/// A Source at run time.
struct SourceBehaviour {
    interarrival: Option<DurationDistribution>,
    interval_stream: Option<Stream>,
    /// Taken with two or more variants.
    variant_stream: Option<Stream>,
    batch: u64,
    /// Each variant with its cumulative fraction, in the order of its name; empty
    /// with a `sequence`.
    mix: Vec<(VariantId, f64)>,
    /// With `sequence`: where it is in the order (ADR-0034 §5).
    sequence: Option<Cursor>,
    /// With `releases: orders`: what is left of its orders. Its parts are on demand.
    orders: Option<OrderBook>,
    names: Vec<(VariantId, String)>,
    /// What its parts are, with its name; `None` in a model without materials.
    material: Option<(MaterialId, String)>,
    priority: u8,
    /// With `priority_mix`: the priorities and their cumulative fractions, sorted by
    /// priority.
    priorities: Vec<u8>,
    priority_shares: Vec<f64>,
    priority_stream: Option<Stream>,
    /// With `due_in`: when a part is due, from creation.
    due_in: Option<DurationDistribution>,
    due_stream: Option<Stream>,
    downstream: Vec<String>,
    /// Where it says that its next interval ends past the clock.
    clock_end: ClockEnd,
    outlet: Outlet,
    /// Created and not yet released, in creation order.
    held: KeptQueue<Part>,
    /// The next part of an on-demand Source whose route or rule needs to be known
    /// before the part exists: drawn ahead, created when accepted (ADR-0023 §6).
    next: Option<NextPart>,
    /// How many such parts it drew: what names one.
    drawn: u64,
    created: u64,
    emitted: u64,
    noted: Option<SourceStateNote>,
    /// What `held` took in and let go of, for the engine's check (ADR-0029).
    ledger: Ledger,
    /// The interval under way; it stands still while off (ADR-0037 §5).
    interval: Timer,
    /// Outside working time: its calendar is not working.
    outside: bool,
    /// Outside working time in a planned stop that counts as a loss: `stopped`
    /// (ADR-0041 §5).
    stopped: bool,
    /// Parts created when working time last ended, for the invariant that none is
    /// created outside it.
    created_at_close: u64,
    /// Whether a part was to be had on demand when it last settled.
    giving: bool,
}

impl SourceBehaviour {
    /// A release date has come.
    fn release_date(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let mut first = None;
        if let Some(book) = &mut self.orders {
            book.wait = Timer::Never;
            book.wait(&self.clock_end, ctx)?;
            first = book.next();
        }
        if self.outlet.is_routed() && self.next.is_none_or(|next| next.order != first) {
            // None was offered, or one of an order that now goes later.
            if let Some(late) = self.next.take() {
                self.outlet.unroute(late.route);
            }
            self.draw_next(ctx.now())?;
        }
        Ok(())
    }

    /// Its next batch, which waits here until it is taken.
    fn make_batch(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.interval = Timer::Never;
        let now = ctx.now();
        let mut attrs = self.next_attrs()?;
        attrs.set_due(self.next_due(now)?);
        for _ in 0..self.batch {
            let item = ctx.create_item();
            self.created += 1;
            let route = self.outlet.route(attrs)?;
            let part = Part {
                item,
                attrs,
                since: now,
                route,
            };
            self.held.push_back(part, &mut self.ledger);
        }
        Ok(())
    }

    /// The attributes of the next part or batch: the `variant` stream against
    /// cumulative fractions over sorted names, the last name taking what
    /// rounding leaves (ADR-0022 §8); with a `sequence`, its next entry, and no
    /// draw (ADR-0034 §5).
    fn next_attrs(&mut self) -> Result<ItemAttrs, ComponentError> {
        let material = self.material.as_ref().map(|(id, _)| *id);
        if let Some(book) = &self.orders {
            // Asked only while there is an order to give out (`gives`).
            let next = book.next();
            let variant = next.and_then(|at| book.variants.get(at));
            let order = next.and_then(|at| book.plan.orders.get(at));
            let (order, variant) =
                order
                    .zip(variant)
                    .ok_or_else(|| ComponentError::Unexpected {
                        state: "a source whose orders are all given out",
                        event: "a part".to_owned(),
                    })?;
            let mut attrs = ItemAttrs::new(*variant, order.priority);
            attrs.set_due(Some(order.due));
            attrs.material = material;
            return Ok(attrs);
        }
        let variant = if let Some(order) = self.sequence.as_mut() {
            order
                .next_variant()
                .ok_or_else(|| ComponentError::Unexpected {
                    state: "a source with an empty sequence",
                    event: "NextArrival".to_owned(),
                })?
        } else {
            let draw = self.variant_stream.as_mut().map(Stream::next_open01);
            let chosen = draw
                .and_then(|u| self.mix.iter().find(|(_, up_to)| u < *up_to))
                .or_else(|| self.mix.last())
                .ok_or_else(|| ComponentError::Unexpected {
                    state: "a source without variants",
                    event: "NextArrival".to_owned(),
                })?;
            chosen.0
        };
        let priority = match self.priority_stream.as_mut() {
            Some(stream) => {
                let at = split_target(&self.priority_shares, stream.next_open01());
                self.priorities.get(at).copied().unwrap_or(self.priority)
            }
            None => self.priority,
        };
        let mut attrs = ItemAttrs::new(variant, priority);
        attrs.material = material;
        Ok(attrs)
    }

    /// Whether it makes a part when one is taken: without `interarrival` always, but
    /// with orders only while one is released and has units left.
    fn gives(&self) -> bool {
        self.interarrival.is_none()
            && self
                .orders
                .as_ref()
                .is_none_or(|book| book.next().is_some())
    }

    /// Creates the part an `Accept` takes at an on-demand Source, and says which order
    /// it is of.
    fn create_on_demand(&mut self, ctx: &mut Context<'_, FlowMessage>) -> ItemId {
        let item = ctx.create_item();
        self.created += 1;
        self.emitted += 1;
        if let Some(order) = self.orders.as_mut().and_then(|book| book.give(ctx.now())) {
            ctx.note(&FlowMessage::Released { item, order });
        }
        item
    }

    /// A batch's due date: its creation plus one draw. A date past the end of the
    /// clock is no due date, so it sorts last like a part without one, and the run
    /// goes on (ADR-0023 §7, as ADR-0022 §6 does for every other draw). The draw
    /// takes its place in the stream either way.
    fn next_due(&mut self, now: SimTime) -> Result<Option<SimTime>, ComponentError> {
        let (Some(distribution), Some(stream)) = (&self.due_in, self.due_stream.as_mut()) else {
            return Ok(None);
        };
        let Some(after) = clock::draw(distribution, stream)? else {
            return Ok(None);
        };
        Ok(now.checked_add(after).ok())
    }

    /// Draws the next part of an on-demand Source with routes: its variant and
    /// priority, and its route, which is decided when it is about to be offered.
    fn draw_next(&mut self, now: SimTime) -> Result<(), ComponentError> {
        if !self.gives() {
            self.next = None;
            return Ok(());
        }
        let attrs = self.next_attrs()?;
        let route = self.outlet.route(attrs)?;
        self.next = Some(NextPart {
            attrs,
            route,
            since: now,
            number: self.drawn,
            order: self.orders.as_ref().and_then(OrderBook::next),
        });
        self.drawn += 1;
        Ok(())
    }

    /// Starts the next interval, if the Source has intervals. Past the end of the
    /// clock, no part comes any more.
    fn next_interval(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if let (Some(distribution), Some(stream)) =
            (&self.interarrival, self.interval_stream.as_mut())
        {
            let after = clock::draw(distribution, stream)?;
            self.interval = Timer::start(after, FlowMessage::NextArrival, &self.clock_end, ctx)?;
            if self.outside {
                // Drawn at once, and held paused until working time begins.
                self.interval.pause(ctx)?;
            }
        }
        Ok(())
    }

    /// Offers while it has something to give; writes a note if anything
    /// changed.
    fn settle(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let gives = self.gives();
        self.giving = gives;
        if self.outside {
            // Off: it offers nothing (ADR-0037 §5).
            self.outlet.withdraw(ctx)?;
        } else if self.outlet.is_routed() {
            let (outlet, held, next) = (&mut self.outlet, &self.held, self.next);
            outlet.settle_routed(ctx, |asking| {
                if let Some(next) = next.filter(|next| asking.wants(next.route)) {
                    return Some((next.offered(), next.number));
                }
                held.iter()
                    .find(|part| asking.wants(part.route))
                    .map(|part| (part.offered(), part.item.as_u64()))
            })?;
        } else if gives || !self.held.is_empty() {
            self.outlet.offer(ctx)?;
        } else {
            self.outlet.withdraw(ctx)?;
        }
        let note = self.note();
        if self.noted != Some(note) {
            self.noted = Some(note);
            ctx.note(&FlowMessage::SourceState(note));
        }
        Ok(())
    }

    /// What it is doing, from what it holds and its calendar.
    fn note(&self) -> SourceStateNote {
        let state = if self.outside && self.stopped {
            SourceState::Stopped
        } else if self.outside {
            SourceState::Off
        } else if self.held.is_empty() {
            SourceState::Waiting
        } else {
            SourceState::Blocked
        };
        // At most 65,535 parts (`batch`).
        let held = u32::try_from(self.held.len()).unwrap_or(u32::MAX);
        SourceStateNote { state, held }
    }
}

impl SourceBehaviour {
    /// Answers an `Accept`: with a part, or with `Decline` if there is none for it.
    fn accepted(
        &mut self,
        from: ComponentId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let position = self.outlet.accepted(from, ctx)?;
        if self.interarrival.is_none() {
            return if self.outside || !self.gives() {
                // Off, or its last order was given out while this was on its way: on
                // demand it creates nothing.
                Ok(ctx.send(from, FlowMessage::Decline)?)
            } else {
                self.give_on_demand(position, from, ctx)
            };
        }
        let Some(part) = self.give(position, ctx.now()) else {
            return Ok(ctx.send(from, FlowMessage::Decline)?);
        };
        self.emitted += 1;
        self.outlet.leaving(part.route, position, part.item, ctx);
        ctx.transfer(part.item, from, FlowMessage::Arrive(part.attrs))?;
        if self.held.is_empty() {
            self.next_interval(ctx)?;
        }
        Ok(())
    }

    /// What an `Accept` from the target at `position` gets at a timed Source: the
    /// first part, or the first meant for that target when routed; nothing if the unit
    /// it was told of has gone (ADR-0023 §6).
    fn give(&mut self, position: usize, now: SimTime) -> Option<Part> {
        if self.outside {
            return None;
        }
        if !self.outlet.is_routed() {
            return self.held.pop_front(&mut self.ledger);
        }
        let held = &self.held;
        let gone = self.outlet.answers_a_unit_gone(position, |token| {
            held.iter().any(|p| p.item.as_u64() == token)
        });
        if gone {
            return None;
        }
        let at = held
            .iter()
            .position(|p| self.outlet.meant_for(p.route, position, now))?;
        self.held.remove(at, &mut self.ledger)
    }

    /// Gives the station that accepted at `position` a part on demand, and waits for the
    /// next release date if that was the last one released.
    fn give_on_demand(
        &mut self,
        position: usize,
        to: ComponentId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if self.outlet.is_routed() {
            self.accept_drawn(position, to, ctx)?;
        } else {
            // The part exists from this moment.
            let attrs = self.next_attrs()?;
            let item = self.create_on_demand(ctx);
            self.outlet.leaving(Route::default(), position, item, ctx);
            ctx.transfer(item, to, FlowMessage::Arrive(attrs))?;
        }
        match &mut self.orders {
            Some(book) => book.wait(&self.clock_end, ctx),
            None => Ok(()),
        }
    }

    /// An `Accept` at an on-demand Source with routes: the part drawn ahead is created
    /// now, if it is meant for this target and the one it was told of, and the next is
    /// drawn.
    fn accept_drawn(
        &mut self,
        position: usize,
        from: ComponentId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let next = self.next;
        let usable = next.filter(|part| {
            self.outlet.meant_for(part.route, position, ctx.now())
                && !self
                    .outlet
                    .answers_a_unit_gone(position, |token| token == part.number)
        });
        let Some(part) = usable else {
            ctx.send(from, FlowMessage::Decline)?;
            return Ok(());
        };
        let item = self.create_on_demand(ctx);
        self.outlet.leaving(part.route, position, item, ctx);
        ctx.transfer(item, from, FlowMessage::Arrive(part.attrs))?;
        self.draw_next(ctx.now())
    }
}

impl Component<FlowMessage> for SourceBehaviour {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.outlet.connect(&self.downstream, ctx)?;
        if self.interarrival.is_some() {
            self.interval_stream = Some(ctx.stream("interarrival")?);
        }
        // Never with a `sequence`, whose `mix` is empty (ADR-0034 §4).
        if self.sequence.is_none() && self.mix.len() > 1 {
            self.variant_stream = Some(ctx.stream("variant")?);
        }
        if !self.priorities.is_empty() {
            self.priority_stream = Some(ctx.stream("priority")?);
        }
        if self.due_in.is_some() {
            self.due_stream = Some(ctx.stream("due_in")?);
        }
        for (id, name) in &self.names {
            ctx.note(&FlowMessage::VariantName {
                id: *id,
                name: name.clone(),
            });
        }
        if let Some((id, name)) = &self.material {
            ctx.note(&FlowMessage::MaterialName {
                id: *id,
                name: name.clone(),
            });
        }
        if let Some(book) = &mut self.orders {
            for order in &book.plan.orders {
                ctx.note(&FlowMessage::OrderName {
                    order: order.number,
                    id: order.id.clone(),
                });
            }
            book.wait(&self.clock_end, ctx)?;
        }
        self.next_interval(ctx)?;
        if self.interarrival.is_none() && self.outlet.is_routed() {
            self.draw_next(ctx.now())?;
        }
        self.settle(ctx)
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::NextArrival if self.orders.is_some() => self.release_date(ctx)?,
            FlowMessage::NextArrival => self.make_batch(ctx)?,
            FlowMessage::Status(status) => self.outlet.status(d.from, status, ctx.now()),
            // Working time ends at `OffBegins` or `StopBegins`; between `off` and
            // `stopped` nothing changes but the state (ADR-0041 §4).
            FlowMessage::OffBegins | FlowMessage::StopBegins => {
                if !self.outside {
                    self.outside = true;
                    self.created_at_close = self.created;
                    self.interval.pause(ctx)?;
                }
                self.stopped = matches!(d.message, FlowMessage::StopBegins);
            }
            FlowMessage::OffEnds | FlowMessage::StopEnds => {
                self.outside = false;
                self.stopped = false;
                self.outlet.repaired();
                self.interval
                    .resume(FlowMessage::NextArrival, &self.clock_end, ctx)?;
            }
            FlowMessage::Accept => self.accepted(d.from, ctx)?,
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
            | FlowMessage::StepDone
            | FlowMessage::Equipment(_)
            | FlowMessage::Arrive(_)
            | FlowMessage::Decline
            | FlowMessage::Offer
            | FlowMessage::Withdraw
            | FlowMessage::MachineState(_)
            | FlowMessage::SourceState(_)
            | FlowMessage::VariantName { .. }
            | FlowMessage::OfferOf(_)
            | FlowMessage::Return(_)
            | FlowMessage::RouteDecision(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::InspectionDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::Pick
            | FlowMessage::CalendarTick
            | FlowMessage::CalendarState(_)
            | FlowMessage::ShiftName { .. }
            | FlowMessage::Changeover { .. }
            | FlowMessage::PlannedStopEdge { .. }
            | FlowMessage::PlannedStopName { .. }
            | FlowMessage::MaterialName { .. }
            | FlowMessage::Assembled { .. }
            | FlowMessage::Pieces { .. }
            | FlowMessage::OrderName { .. }
            | FlowMessage::Released { .. }
            | FlowMessage::CycleStarted { .. }
            | FlowMessage::TaktStarted
            | FlowMessage::StationReport(_)
            | FlowMessage::TaktOver
            | FlowMessage::ExitOpen { .. }
            | FlowMessage::Advance
            | FlowMessage::LineState(_)
            | FlowMessage::LineStop { .. }
            | FlowMessage::StopDue
            | FlowMessage::StopOver
            | FlowMessage::StationStopName { .. }
            | FlowMessage::StationStop { .. }
            | FlowMessage::PeopleWanted { .. }
            | FlowMessage::PeopleReleased { .. }
            | FlowMessage::PeopleDue
            | FlowMessage::PersonGoes { .. }
            | FlowMessage::PeopleReturn { .. }
            | FlowMessage::WalkOver { .. }
            | FlowMessage::PersonArrived { .. }
            | FlowMessage::PeopleLeft { .. }
            | FlowMessage::GroupWorks { .. }
            | FlowMessage::PresenceDue
            | FlowMessage::PeopleThere { .. }
            | FlowMessage::AtStart { .. }
            | FlowMessage::PersonState(_)
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupTogether(_)
            | FlowMessage::SetupOver
            | FlowMessage::StartWork) => {
                return Err(ComponentError::Unexpected {
                    state: "source",
                    event: format!("{message:?}"),
                });
            }
        }
        self.settle(ctx)
    }

    fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
        for part in self.held.iter() {
            visit(part.item);
        }
    }

    fn ledger(&mut self) -> Option<&mut Ledger> {
        Some(&mut self.ledger)
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        let held = self.held.len() as u64;
        if self.created != self.emitted + held {
            return Err(Violation {
                invariant: "created = emitted + held",
                detail: format!(
                    "{} created, {} emitted, {held} held",
                    self.created, self.emitted
                ),
            });
        }
        if held > self.batch {
            return Err(Violation {
                invariant: "held <= batch",
                detail: format!("{held} held, batch {}", self.batch),
            });
        }
        if self.interarrival.is_none() && held != 0 {
            return Err(Violation {
                invariant: "on demand => held = 0",
                detail: format!("{held} held"),
            });
        }
        if self.noted.is_some_and(|noted| noted != self.note()) {
            return Err(Violation {
                invariant: "the noted state is what the Source holds implies",
                detail: format!("{held} held, noted {:?}", self.noted),
            });
        }
        if self.outside {
            if self.interval.is_running() {
                return Err(Violation {
                    invariant: "while off, a Source's interval does not run",
                    detail: format!("{held} held"),
                });
            }
            if self.created != self.created_at_close {
                return Err(Violation {
                    invariant: "while off, a Source creates nothing",
                    detail: format!(
                        "{} created since working time ended",
                        self.created - self.created_at_close
                    ),
                });
            }
            if self.outlet.any_offered() {
                return Err(Violation {
                    invariant: "while off, a Source offers nothing",
                    detail: format!("{held} held"),
                });
            }
        }
        if !self.outside && (held > 0 || self.giving) && !self.outlet.parts_offered() {
            return Err(Violation {
                invariant: "held > 0 or on demand => offer outstanding",
                detail: format!("{held} held"),
            });
        }
        if let Some(first) = self.held.front()
            && self.held.iter().any(|p| {
                p.attrs.priority != first.attrs.priority || p.attrs.due() != first.attrs.due()
            })
        {
            return Err(Violation {
                invariant: "a batch has one priority and one due date",
                detail: format!("{held} held"),
            });
        }
        if let Some(order) = &self.sequence {
            order.check()?;
        }
        if self.orders.is_some() && !self.giving && self.outlet.any_offered() {
            return Err(Violation {
                invariant: "a Source offers nothing while no order is released",
                detail: format!("{} created", self.created),
            });
        }
        if self.outside {
            return Ok(());
        }
        self.outlet.check_standing_offers()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(on_demand: bool) -> SourceBehaviour {
        let distribution = DurationDistribution::constant(taktsim_units::SimDuration::ZERO);
        SourceBehaviour {
            interarrival: (!on_demand).then_some(distribution),
            interval_stream: None,
            variant_stream: None,
            batch: 1,
            mix: vec![(VariantId::new(0), 1.0)],
            sequence: None,
            orders: None,
            names: Vec::new(),
            material: None,
            priority: 0,
            priorities: Vec::new(),
            priority_shares: Vec::new(),
            priority_stream: None,
            due_in: None,
            due_stream: None,
            downstream: Vec::new(),
            clock_end: ClockEnd::default(),
            outlet: Outlet::default(),
            held: KeptQueue::default(),
            next: None,
            drawn: 0,
            created: 0,
            emitted: 0,
            noted: None,
            ledger: Ledger::new(),
            interval: Timer::Never,
            outside: false,
            stopped: false,
            created_at_close: 0,
            giving: on_demand,
        }
    }

    fn hold(s: &mut SourceBehaviour, n: u64) {
        let attrs = ItemAttrs::new(VariantId::new(0), 0);
        let part = Part {
            item: ItemId::from_raw(n),
            attrs,
            since: SimTime::START,
            route: Route::default(),
        };
        s.held.push_back(part, &mut s.ledger);
    }

    #[test]
    fn its_invariants_catch_what_they_say() {
        let mut s = source(false);
        assert!(s.check_invariants().is_ok());
        s.created = 1;
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "created = emitted + held");

        let mut s = source(false);
        s.noted = Some(s.note());
        assert!(s.check_invariants().is_ok());
        s.created = 1;
        hold(&mut s, 0);
        let v = s.check_invariants().unwrap_err();
        assert_eq!(
            v.invariant,
            "the noted state is what the Source holds implies"
        );

        let mut s = source(false);
        s.created = 2;
        hold(&mut s, 0);
        hold(&mut s, 1);
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "held <= batch");

        let mut s = source(true);
        s.created = 1;
        hold(&mut s, 0);
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "on demand => held = 0");

        let mut s = source(false);
        s.created = 1;
        hold(&mut s, 0);
        s.outlet = Outlet::with_unoffered_target();
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "held > 0 or on demand => offer outstanding");

        let mut s = source(true);
        s.outlet = Outlet::with_unoffered_target();
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "held > 0 or on demand => offer outstanding");
    }

    /// ADR-0037 §7: while off, the interval stands still, nothing is created and
    /// nothing offered; a part held stays held, with no offer.
    #[test]
    fn its_calendar_invariants_catch_what_they_say() {
        let off = |s: &mut SourceBehaviour| {
            s.outside = true;
            s.created_at_close = s.created;
            s.outlet = Outlet::with_unoffered_target();
        };
        let mut s = source(false);
        s.created = 1;
        hold(&mut s, 0);
        off(&mut s);
        assert!(s.check_invariants().is_ok());

        let mut s = source(false);
        off(&mut s);
        s.interval = Timer::Running {
            event: taktsim_core::EventId::from_raw(1),
            ends: SimTime::START,
        };
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "while off, a Source's interval does not run");

        let mut s = source(false);
        off(&mut s);
        s.created = 1;
        hold(&mut s, 0);
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "while off, a Source creates nothing");

        let mut s = source(false);
        s.created = 1;
        hold(&mut s, 0);
        off(&mut s);
        s.outlet = Outlet::with_offered_target();
        let v = s.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "while off, a Source offers nothing");
    }

    #[test]
    fn a_source_without_variants_cannot_choose_one() {
        let mut s = source(false);
        s.mix.clear();
        assert!(s.next_attrs().is_err());
    }

    /// Each variant takes the draws from the cumulative fraction before it up
    /// to, not including, its own: a draw on a boundary goes to the next name.
    /// The boundary is reachable: `{a: 60%, b: 40%}` puts it at 0.6, an odd
    /// multiple of 2^-53, which `next_open01` returns for one mantissa.
    #[test]
    fn a_draw_on_a_boundary_goes_to_the_next_variant() {
        let key = taktsim_core::random::StreamKey::new("source", "variant");
        let draw = Stream::new(7, key).next_open01();
        let choose = |boundary: f64| {
            let mut s = source(false);
            s.mix = vec![(VariantId::new(0), boundary), (VariantId::new(1), 1.0)];
            s.variant_stream = Some(Stream::new(7, key));
            s.next_attrs().unwrap().variant
        };
        assert_eq!(choose(draw), VariantId::new(1));
        assert_eq!(choose(draw.next_up()), VariantId::new(0));
        assert_eq!(choose(draw.next_down()), VariantId::new(1));
    }
}
