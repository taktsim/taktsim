//! The metrics a run reports, by kind, for an agent writing a checks file before it
//! has a run (issue #133, ADR-0045): `taktsim describe` lists them under `metrics`.

use taktsim_components::{Domain, Kpi, Registry};
use taktsim_model::expr::Arity;
use taktsim_model::{Encode, Fields, Json, Record};

use crate::checks::is_comparable;
use crate::metrics::{ITEMS_AT_START, kpi_unit};
use crate::vocabulary::MetricUnit;

/// The counts a run reports beside the catalog's KPIs (`Fold::metrics` in
/// `metrics.rs`): `created` for a component with an outlet or one that created items,
/// `delivered` for one with an inlet or one that delivered, `scrapped` and `consumed`
/// only where they are not 0.
const COUNTS: [&str; 4] = ["created", "delivered", "scrapped", "consumed"];
/// The count of items alive at the end of a run, for the whole system.
const ITEMS_ALIVE: &str = "items_alive";

/// One kind of metric: how a run names it, what it takes, its unit, and whether
/// `compare` can check it against measured data.
///
/// ```
/// let kinds = taktsim_run::metric_kinds(&taktsim_components::standard()?);
/// let throughput = kinds.iter().find(|k| k.name == "throughput").ok_or("throughput")?;
/// assert_eq!(throughput.forms, ["throughput(<id>)"]);
/// assert_eq!(throughput.unit, "items/s");
/// assert!(throughput.comparable);
/// let lead_time = kinds.iter().find(|k| k.name == "lead_time").ok_or("lead_time")?;
/// assert!(lead_time.meaning.as_ref().is_some_and(|m| m.starts_with("From when the first station")));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricKind {
    /// Its name.
    pub name: String,
    /// How a run names a metric of this kind: `throughput(<id>)`, with `<id>` a
    /// component's id; `wip()` for the whole system; `items_alive`.
    pub forms: Vec<String>,
    /// The component types `<id>` may be; empty for no restriction by type. A run
    /// reports a metric only for a component that has it (the counts: see
    /// [`metric_kinds`]).
    pub takes: Vec<String>,
    /// The unit of its values.
    pub unit: MetricUnit,
    /// What its name does not say, where a reader could take it for something else: from
    /// when it counts, or over which time.
    pub meaning: Option<String>,
    /// Whether a checks file can name it, so that `compare` checks it (ADR-0036).
    pub comparable: bool,
    /// Whether a model can name it in `observe` and `experiment.precision`; one of the
    /// orders only in `observe`, in a model with `orders`.
    pub observable: bool,
}

impl Encode for MetricKind {
    fn encode(&self) -> Json {
        Json::object([])
            .with("name", &self.name)
            .with("forms", &self.forms)
            .with("takes", &self.takes)
            .with("unit", &self.unit)
            .with_optional("meaning", self.meaning.as_ref())
            .with("comparable", &self.comparable)
            .with("observable", &self.observable)
    }
}

impl Record for MetricKind {
    const EXPECTED: &'static str = "a kind of metric";
    const EXAMPLE: &'static str = "{name: throughput, forms: [\"throughput(<id>)\"], takes: [Sink], unit: items/s, comparable: true, observable: true}";
    const SCHEMA_NAME: Option<&'static str> = Some("MetricKind");
    const DESCRIPTION: Option<&'static str> = Some(
        "A kind of metric a run may report. `forms` are how a run names it, with `<id>` a component's id; `takes` the component types `<id>` may be, empty for no restriction by type; `meaning` what its name does not say, such as from when it counts. A run reports a metric only where it applies: `created` for a component with an outlet or one that created items, `delivered` for one with an inlet or one that delivered, `scrapped` and `consumed` only where not 0, `items_at_start` in a model with `fill`, whose units no `created` counts, a KPI for the components its `takes` admits. `comparable`: a checks file may name it. `observable`: a model may name it in `observe` and `experiment.precision`, those of orders (`order_on_time()` and the like) only in `observe`, in a model with `orders`.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required("name");
        let forms = fields.required("forms");
        let takes = fields.required("takes");
        let unit = fields.required("unit");
        let meaning = fields.optional("meaning");
        let comparable = fields.required("comparable");
        let observable = fields.required("observable");
        Some(Self {
            name: name?,
            forms: forms?,
            takes: takes?,
            unit: unit?,
            meaning: meaning?,
            comparable: comparable?,
            observable: observable?,
        })
    }
}

/// Every kind of metric a run of `registry`'s catalog reports: the engine's counts,
/// then the catalog's KPIs by name.
///
/// ```
/// let kinds = taktsim_run::metric_kinds(&taktsim_components::standard()?);
/// let names: Vec<&str> = kinds.iter().filter(|k| k.comparable).map(|k| k.name.as_str()).collect();
/// let comparable = [
///     "lead_time", "oee", "order_completion", "setup_share", "state_shares", "stop_length",
///     "stops", "throughput", "wip",
/// ];
/// assert_eq!(names, comparable);
/// let wip = kinds.iter().find(|k| k.name == "wip").ok_or("wip")?;
/// assert_eq!(wip.forms, ["wip(<id>)", "wip()"]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn metric_kinds<D: Domain>(registry: &Registry<D>) -> Vec<MetricKind> {
    let counts = COUNTS.into_iter().map(|name| MetricKind {
        name: name.to_owned(),
        forms: vec![format!("{name}(<id>)")],
        takes: vec![],
        unit: MetricUnit::Items,
        meaning: None,
        comparable: false,
        observable: false,
    });
    let whole = |name: &str| MetricKind {
        name: name.to_owned(),
        forms: vec![name.to_owned()],
        takes: vec![],
        unit: MetricUnit::Items,
        meaning: None,
        comparable: false,
        observable: false,
    };
    let at_start = whole(ITEMS_AT_START);
    let alive = whole(ITEMS_ALIVE);
    let kpis = registry.kpis().map(|(name, signature, kpi)| MetricKind {
        name: name.to_owned(),
        forms: forms(name, signature.arity()),
        takes: signature
            .accepts()
            .map(|types| types.iter().cloned().collect())
            .unwrap_or_default(),
        unit: kpi_unit(kpi),
        meaning: meaning(kpi).map(str::to_owned),
        comparable: is_comparable(kpi),
        observable: true,
    });
    counts.chain([at_start, alive]).chain(kpis).collect()
}

/// What a KPI's name does not say, for a reader who has only the program: what agents
/// took for a mistake in their model (issue #181). ADR-0025 §2 and §3, ADR-0022 §4,
/// ADR-0039 and ADR-0056 §5 define them.
const fn meaning(kpi: Kpi) -> Option<&'static str> {
    match kpi {
        Kpi::Transit => Some(
            "From when the first station or buffer takes a unit to its delivery, nights included. A trace's `age` also has the wait in the Source.",
        ),
        Kpi::AwaitingRelease => {
            Some("Units created that nothing has room for yet; not in `wip()` nor `lead_time`.")
        }
        Kpi::StateShares => Some(
            "Nights count, as `off`. `starved` waits for another station, `idle` for a Source with no station between. Of an Operator: of the time of all its people.",
        ),
        Kpi::InProgress => Some("Of the whole time, nights too; units in a cycle over places."),
        Kpi::Oee => Some("Of planned time, without `off`. Waiting and `setup` lower it."),
        Kpi::ChangeoverShare | Kpi::HeldUpShare => Some("Of planned time, without `off`."),
        Kpi::Stops => Some("Stops that began, one still under way at the end included."),
        Kpi::StopLengths => Some(
            "How long each stop that ended took, without `off` and planned stops of the calendar; one still under way has none.",
        ),
        Kpi::GroupCompletion => Some(
            "From the start of the run to when the last unit of an order has left. `compare` checks it against the plant's list, order by order.",
        ),
        Kpi::GroupLeadTime => Some("From the release date, not the first unit's start."),
        Kpi::Deliveries
        | Kpi::Occupancy
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Changeovers
        | Kpi::GroupStatuses
        | Kpi::GroupLateness
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLosses => None,
    }
}

/// How a run names a KPI called `name` that takes `arity` components: `name(<id>)` and
/// `name()` where one or none is allowed; otherwise, so that no kind has no form, the
/// fewest ids it takes, `name(<id>, <id>)`, with `, …` when it takes more.
fn forms(name: &str, arity: Arity) -> Vec<String> {
    let mut forms = Vec::new();
    if arity.allows(1) {
        forms.push(format!("{name}(<id>)"));
    }
    if arity.allows(0) {
        forms.push(format!("{name}()"));
    }
    if forms.is_empty() {
        let (fewest, more) = match arity {
            Arity::Exactly(n) => (n, ""),
            Arity::AtLeast(n) => (n, ", …"),
        };
        let ids = vec!["<id>"; fewest].join(", ");
        forms.push(format!("{name}({ids}{more})"));
    }
    forms
}

#[cfg(test)]
mod tests {
    use taktsim_model::expr::Arity;

    use super::{forms, metric_kinds};
    use crate::checks::comparable_names;
    use crate::metrics::is_of_orders;

    /// No kind is listed without a form, whatever its arity.
    #[test]
    fn every_kind_has_a_form() {
        let registry = taktsim_components::standard().unwrap();
        for kind in metric_kinds(&registry) {
            assert!(!kind.forms.is_empty(), "{}", kind.name);
        }
        assert_eq!(forms("pair", Arity::Exactly(2)), ["pair(<id>, <id>)"]);
        assert_eq!(forms("many", Arity::AtLeast(2)), ["many(<id>, <id>, …)"]);
        assert_eq!(forms("any", Arity::AtLeast(0)), ["any(<id>)", "any()"]);
        assert_eq!(forms("one", Arity::Exactly(1)), ["one(<id>)"]);
    }

    /// Issue #181, finding 18: a model that observes a kind loads exactly when `describe`
    /// marks it observable.
    #[test]
    fn the_observable_kinds_are_what_a_model_may_observe() {
        let registry = taktsim_components::standard().unwrap();
        let loader = taktsim_model::Loader::new(registry.catalog());
        let kpis: std::collections::BTreeMap<&str, _> =
            registry.kpis().map(|(name, _, kpi)| (name, kpi)).collect();
        for kind in metric_kinds(&registry) {
            let id = match kind.takes.first().map_or("Sink", String::as_str) {
                "Assembly" => "join",
                "Buffer" => "buffer",
                "Inspection" => "check",
                "Line" => "pair",
                "Machine" => "cut",
                "Source" => "source",
                _ => "sink",
            };
            let named = kind.forms[0].replace("<id>", id);
            let model = format!(
                "format: \"1.0\"\nmodel: {{name: m, seed: 1}}\nexperiment: {{type: terminating, horizon: 1h}}\nmaterials: [{{id: part, unit: parts}}]\nproducts: [{{id: unit, bom: [{{material: part, qty: 2 parts}}]}}]\ncomponents:\n  - {{id: source, type: Source, material: part, interarrival: 1min}}\n  - {{id: join, type: Assembly, produces: unit, cycle_time: 20s, stops: [{{stop: jam, every: {{cycles: 9}}, duration: 1min}}]}}\n  - {{id: cut, type: Machine, cycle_time: 40s}}\n  - {{id: press, type: Machine, cycle_time: 40s}}\n  - {{id: pair, type: Line, stations: [cut, press], takt: 50s}}\n  - {{id: buffer, type: Buffer, capacity: 5 parts}}\n  - {{id: check, type: Inspection, inspection_time: 10s, scrap_rate: 2%}}\n  - {{id: sink, type: Sink}}\nflow: [[source, cut, press, buffer, join, check, sink]]\nobserve: [\"{named}\"]\n"
            );
            // The metrics of orders need a list of them.
            let model = if kpis
                .get(kind.name.as_str())
                .is_some_and(|kpi| is_of_orders(*kpi))
            {
                model
                    .replace(
                        "horizon: 1h",
                        "horizon: 1h, start: \"2026-03-02T06:00:00Z\"",
                    )
                    .replace("interarrival: 1min", "releases: orders")
                    + "orders: [{id: a, product: unit, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-02\"}]\n"
            } else {
                model
            };
            let model = loader.load_str(&model, taktsim_model::Format::Yaml);
            assert_eq!(model.is_ok(), kind.observable, "{named}: {model:?}");
        }
    }

    /// Issue #133: the kinds `describe` marks comparable are those a checks file may
    /// name: what `checks.not_comparable` allows.
    #[test]
    fn the_comparable_kinds_are_what_a_checks_file_allows() {
        let registry = taktsim_components::standard().unwrap();
        let listed: Vec<String> = metric_kinds(&registry)
            .iter()
            .filter(|k| k.comparable)
            .map(|k| k.forms[0].clone())
            .collect();
        assert_eq!(listed.join(", "), comparable_names(&registry));
    }
}
