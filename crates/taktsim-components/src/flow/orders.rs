//! Which Source releases which order, and how many of its parts (ADR-0056 §2): the
//! loader's rules, and the plan a Source, the run's audit and the results share.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use taktsim_model::{
    Component as Entry, ComponentRef, Document, FieldPath, Findings, LoadErrorKind, Observable,
    Order, Place, Segment,
};
use taktsim_units::SimTime;

use super::{DEFAULT_VARIANT, not_allowed};
use crate::assembly::Assembly;
use crate::params::{VARIANT_NAME_RULE, is_variant_name};
use crate::run::ItemGroup;
use crate::source::{ReleaseRule, Source};

/// The most units one order may release.
const MAX_UNITS: u64 = u32::MAX as u64;

/// One order as its Source releases it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Release {
    /// Its place in the model's list.
    pub(crate) number: u32,
    pub(crate) id: String,
    pub(crate) variant: String,
    pub(crate) priority: u8,
    /// How many units the Source releases for it.
    pub(crate) units: u64,
    /// When the first may be released: the start of the run for an earlier date.
    pub(crate) from: SimTime,
    /// When it is due, as the rules of stations read it: the start of the run for an
    /// earlier date.
    pub(crate) due: SimTime,
}

/// What one Source releases: its orders by release date, then by place in the model's
/// list, and which of those whose date has come it starts first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) rule: ReleaseRule,
    pub(crate) orders: Vec<Release>,
}

impl Plan {
    /// The variants of its orders.
    pub(crate) fn variants(&self) -> BTreeSet<&str> {
        let orders = self.orders.iter();
        orders.map(|order| order.variant.as_str()).collect()
    }

    /// Where the order at `at` stands among those whose date has come: the least first.
    pub(crate) fn rank(&self, at: usize) -> (Reverse<u8>, usize) {
        let priority = match self.rule {
            ReleaseRule::ReleaseDate => 0,
            ReleaseRule::Priority => self.orders.get(at).map_or(0, |order| order.priority),
        };
        (Reverse(priority), at)
    }
}

/// An instant in nanoseconds from the start of the run, as a time on its clock.
fn on_clock(nanos: i128) -> SimTime {
    SimTime::from_nanos(u64::try_from(nanos.max(0)).unwrap_or(u64::MAX))
}

/// The release and due date of `order`, in nanoseconds from the start of the run;
/// negative before it. `None` in a model without a start, which the loader refuses.
fn dates(document: &Document, order: &Order) -> Option<(i128, i128)> {
    let experiment = document.experiment();
    let start = i128::from(experiment.start()?.instant().as_unix_nanos());
    let local = experiment.local_time()?;
    let from_start = |at: i64| i128::from(at) - start;
    Some((
        from_start(order.release().as_release(&local).as_unix_nanos()),
        from_start(order.due().as_due(&local).as_unix_nanos()),
    ))
}

/// The orders of `document` as groups of items, in the order of its list.
pub(super) fn groups(document: &Document) -> Vec<ItemGroup> {
    let releases = Releases::of(document);
    document
        .orders()
        .iter()
        .filter_map(|order| {
            // Every order has a Source and dates: the loader refused the rest.
            let (release, due) = dates(document, order)?;
            let (_, items) = releases.source_of(order).ok()?;
            Some(ItemGroup {
                name: order.id().id().to_owned(),
                items,
                release,
                due,
            })
        })
        .collect()
}

/// The variant of an order's parts.
fn variant_of(order: &Order) -> &str {
    order.variant().map_or(DEFAULT_VARIANT, ComponentRef::id)
}

/// Why no Source releases an order.
enum Unreleased {
    /// No way down the main parts to a material that a Source with orders gives.
    NoSource,
    /// More units than one order may release.
    TooMany,
}

/// The Sources that release orders, by what they give, and the way to them.
pub(super) struct Releases<'a> {
    document: &'a Document,
    /// By material; under `None` in a model without materials.
    sources: BTreeMap<Option<&'a str>, &'a str>,
    /// What some Assembly makes.
    made: BTreeSet<&'a str>,
}

/// The components that are Sources with `releases: orders`.
fn releasing(document: &Document) -> impl Iterator<Item = (&Entry, &Source)> {
    document.components().iter().filter_map(|c| {
        let source = c.params::<Source>()?;
        source.releases_orders().is_some().then_some((c, source))
    })
}

/// Where the Source `c` says `releases: orders`.
fn releases_at(c: &Entry, source: &Source) -> Place {
    source.releases_orders().map_or_else(
        || c.place().clone(),
        |at| Place::new(c.place().file().map(str::to_owned), at),
    )
}

/// The path of its `releases`.
fn releases_path(c: &Entry) -> FieldPath {
    c.path().child(Segment::Key("releases".to_owned()))
}

impl<'a> Releases<'a> {
    pub(super) fn of(document: &'a Document) -> Self {
        let mut sources = BTreeMap::new();
        for (c, source) in releasing(document) {
            sources
                .entry(source.material().map(ComponentRef::id))
                .or_insert(c.id());
        }
        let made = document.components().iter();
        Self {
            document,
            sources,
            made: made
                .filter_map(|c| Some(c.params::<Assembly>()?.produces().id()))
                .collect(),
        }
    }

    /// The Source that releases `order`, and how many units: down the main parts from
    /// what is ordered to the first material that such a Source gives.
    fn source_of(&self, order: &Order) -> Result<(&'a str, u64), Unreleased> {
        let mut units = order.quantity().get();
        let Some(mut material) = order.product().map(ComponentRef::id) else {
            let source = self.sources.get(&None).ok_or(Unreleased::NoSource)?;
            return Ok((*source, units));
        };
        let products = self.document.products();
        loop {
            if let Some(source) = self.sources.get(&Some(material)) {
                return Ok((*source, units));
            }
            // No product contains itself, so this ends.
            let main = products
                .iter()
                .find(|p| p.id() == material && self.made.contains(p.id()))
                .and_then(|p| p.bom().first())
                .ok_or(Unreleased::NoSource)?;
            units = units
                .checked_mul(main.qty_of(variant_of(order)).get())
                .filter(|units| *units <= MAX_UNITS)
                .ok_or(Unreleased::TooMany)?;
            material = main.material().id();
        }
    }

    /// The variants of the orders that `source` releases.
    pub(super) fn variants_of(&self, source: &str) -> BTreeSet<&'a str> {
        self.document
            .orders()
            .iter()
            .filter(|order| self.source_of(order).is_ok_and(|(id, _)| id == source))
            .map(variant_of)
            .collect()
    }
}

/// The Sources of `document` with `releases: orders` that release no order, each with where
/// it says so: every order is released by another, so such a Source makes nothing (issue
/// #292). The list of another week may name what it gives, so the model loads.
///
/// ```
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\n\
///      experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}\n\
///      materials: [{id: bottle, unit: parts}, {id: lid, unit: parts}]\n\
///      products:\n\
///      - {id: carton, bom: [{material: bottle, qty: 4 parts}, {material: lid, qty: 1 parts}]}\n\
///      orders:\n\
///      - {id: a, product: carton, quantity: 10 parts, release: \"2026-03-02\", due: \"2026-03-02\"}\n\
///      components:\n\
///      - {id: bottles, type: Source, material: bottle, releases: orders}\n\
///      - {id: lids, type: Source, material: lid, releases: orders}\n\
///      - {id: pack, type: Assembly, produces: carton, cycle_time: 1min}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[bottles, pack, sink], [lids, pack]]\n",
///     Format::Yaml,
/// )?;
/// let without = taktsim_components::sources_without_orders(model.document());
/// let [(source, place)] = without.as_slice() else { panic!("one Source") };
/// assert_eq!((source.id(), place.location().line()), ("lids", 11));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn sources_without_orders(document: &Document) -> Vec<(&Entry, Place)> {
    let releases = Releases::of(document);
    let orders = document.orders().iter();
    let used: BTreeSet<&str> = orders
        .filter_map(|order| releases.source_of(order).ok())
        .map(|(source, _)| source)
        .collect();
    releasing(document)
        .filter(|(c, _)| !used.contains(c.id()))
        .map(|(c, source)| (c, releases_at(c, source)))
        .collect()
}

/// What each Source with orders releases, by release date, then by place in the list, and
/// its rule.
pub(crate) fn plans(document: &Document) -> BTreeMap<String, Plan> {
    let releases = Releases::of(document);
    let mut plans: BTreeMap<String, Vec<(i128, Release)>> = BTreeMap::new();
    for (number, order) in document.orders().iter().enumerate() {
        // The loader refused every order without a Source, a start or a number.
        let (Ok((source, units)), Some((release, due)), Ok(number)) = (
            releases.source_of(order),
            dates(document, order),
            u32::try_from(number),
        ) else {
            continue;
        };
        let planned = Release {
            number,
            id: order.id().id().to_owned(),
            variant: variant_of(order).to_owned(),
            priority: order.priority(),
            units,
            from: on_clock(release),
            due: on_clock(due),
        };
        let plan = plans.entry(source.to_owned()).or_default();
        plan.push((release, planned));
    }
    // By the date as written, also before the start, where `from` is the start for all:
    // the oldest order of a backlog goes first. The sort is stable.
    let in_turn = |mut plan: Vec<(i128, Release)>| {
        plan.sort_by_key(|(release, _)| *release);
        plan.into_iter().map(|(_, order)| order).collect()
    };
    let rules: BTreeMap<&str, ReleaseRule> = releasing(document)
        .map(|(c, source)| (c.id(), source.release_rule()))
        .collect();
    plans
        .into_iter()
        .map(|(source, plan)| {
            let rule = rules.get(source.as_str()).copied().unwrap_or_default();
            let orders = in_turn(plan);
            (source, Plan { rule, orders })
        })
        .collect()
}

/// The observables of orders.
const OBSERVABLES: [&str; 7] = [
    "order_completion",
    "order_lateness",
    "order_lead_time",
    "order_on_time",
    "order_on_time_in_full",
    "order_scrapped",
    "order_status",
];

/// An observable of orders says nothing in a model without them, and takes no precision
/// (ADR-0056 §5).
fn check_observables(document: &Document, findings: &mut Findings) {
    let of_orders = |observable: &Observable| {
        let name = observable.text().split('(').next().unwrap_or_default();
        OBSERVABLES.contains(&name)
    };
    if document.orders().is_empty() {
        for (i, observable) in document.observe().iter().enumerate() {
            if of_orders(observable) {
                let path = FieldPath::default()
                    .child(Segment::Key("observe".to_owned()))
                    .child(Segment::Index(i));
                not_allowed(
                    findings,
                    (observable.place(), &path),
                    format!("`{}` in a model without `orders`", observable.text()),
                    "an observable of the line, such as `throughput(sink)`; those of orders need \
                     the section `orders`",
                    "orders: {from: orders/week-10.csv}",
                );
            }
        }
    }
    for precision in document.experiment().precision() {
        let observable = precision.observable();
        if of_orders(observable) {
            let path = FieldPath::default()
                .child(Segment::Key("experiment".to_owned()))
                .child(Segment::Key("precision".to_owned()))
                .child(Segment::Key(observable.text().to_owned()));
            not_allowed(
                findings,
                (observable.place(), &path),
                format!("a precision for `{}`", observable.text()),
                "a precision for an observable of the line, such as `throughput(sink)`; for \
                 those of orders, say how many seeds to run",
                "throughput(sink): 2%",
            );
        }
    }
}

/// The rules between `orders`, the Sources that release them and what is ordered.
pub(super) fn check(document: &Document, findings: &mut Findings) {
    check_observables(document, findings);
    let orders = document.orders();
    let mut sources = releasing(document).peekable();
    let Some(first) = orders.first() else {
        for (c, source) in sources {
            not_allowed(
                findings,
                (&releases_at(c, source), &releases_path(c)),
                "`releases: orders` in a model without `orders`".to_owned(),
                "a Source with `releases: orders` in a model with the section `orders`; one \
                 without makes a part whenever the next component takes one, or every \
                 `interarrival`",
                "orders: {from: orders/week-10.csv}",
            );
        }
        return;
    };
    if sources.peek().is_none() {
        not_allowed(
            findings,
            (first.id().place(), first.id().path()),
            "`orders` that no Source releases".to_owned(),
            "a Source with `releases: orders`",
            "releases: orders",
        );
        return;
    }
    let mut given: BTreeMap<Option<&str>, &str> = BTreeMap::new();
    for (c, source) in sources {
        let material = source.material().map(ComponentRef::id);
        if let Some(other) = given.insert(material, c.id()) {
            let what = material.map_or_else(String::new, |m| format!(" of `{m}`"));
            not_allowed(
                findings,
                (c.place(), c.path()),
                format!(
                    "`releases: orders` on `{}`, a second Source{what} beside `{other}`",
                    c.id()
                ),
                "one Source with `releases: orders`, or in a model with materials one for each \
                 material: which of two releases an order would not be said",
                "{id: source, type: Source, interarrival: 40s}",
            );
            return;
        }
    }
    let releases = Releases::of(document);
    let lists: BTreeMap<&str, &Source> = releasing(document).map(|(c, s)| (c.id(), s)).collect();
    for order in orders {
        check_order(order, &releases, &lists, findings);
    }
}

fn check_order(
    order: &Order,
    releases: &Releases<'_>,
    lists: &BTreeMap<&str, &Source>,
    findings: &mut Findings,
) {
    if let Some(variant) = order.variant()
        && !is_variant_name(variant.id())
    {
        let kind = LoadErrorKind::NotAllowed {
            found: variant.id().to_owned(),
            allowed: VARIANT_NAME_RULE.to_owned(),
            example: "heavy".to_owned(),
        };
        findings.error(variant.place(), variant.path(), kind);
        return;
    }
    let source = match releases.source_of(order) {
        Ok((source, _)) => source,
        Err(Unreleased::NoSource) => {
            // Present, or the one Source without a material would release it.
            let product = order.product().unwrap_or_else(|| order.id());
            let given: Vec<&str> = releases.sources.keys().copied().flatten().collect();
            not_allowed(
                findings,
                (product.place(), product.path()),
                format!("an order for `{}`, which no Source releases", product.id()),
                &format!(
                    "a material that a Source with `releases: orders` gives ({}), or a product \
                     that Assemblies make with it as the main part, the first line of `bom`. \
                     Where a Split comes between, order what goes into it",
                    given.join(", ")
                ),
                given.first().copied().unwrap_or("frame"),
            );
            return;
        }
        Err(Unreleased::TooMany) => {
            not_allowed(
                findings,
                (order.id().place(), &order.key_path("quantity")),
                format!(
                    "{} of `{}`, made from more than 4294967295 main parts",
                    order.quantity(),
                    order.product().unwrap_or_else(|| order.id())
                ),
                "an order made from at most 4294967295 main parts",
                "40 parts",
            );
            return;
        }
    };
    let Some(listed) = lists.get(source).and_then(|s| s.variant_list()) else {
        return;
    };
    let variant = variant_of(order);
    if !listed.contains(variant) {
        let (place, path) = order.variant().map_or_else(
            || (order.id().place(), order.key_path("variant")),
            |variant| (variant.place(), variant.path().clone()),
        );
        let kind = LoadErrorKind::UnknownValue {
            what: "variant",
            found: variant.to_owned(),
            allowed: listed.iter().cloned().collect(),
            suggestion: taktsim_model::suggest(variant, listed.iter().map(String::as_str)),
        };
        findings.error(place, &path, kind);
    }
}
