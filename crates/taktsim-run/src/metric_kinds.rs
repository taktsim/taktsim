//! The metrics a run reports, by kind, for an agent writing a checks file before it
//! has a run (issue #133): `taktsim describe` lists them under `metrics`.

use taktsim_components::{Domain, Registry};
use taktsim_model::{Encode, Fields, Json, Record};

use crate::checks::is_comparable;
use crate::metrics::{ITEMS, kpi_unit};

/// The counts every run reports for each component that has them, besides the
/// catalog's KPIs (`Fold::metrics` in `metrics.rs`).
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
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricKind {
    /// Its name.
    pub name: String,
    /// How a run names a metric of this kind: `throughput(<id>)`, with `<id>` a
    /// component's id; `wip()` for the whole system; `items_alive`.
    pub forms: Vec<String>,
    /// The component types `<id>` may be; empty for any type.
    pub takes: Vec<String>,
    /// The unit of its values.
    pub unit: String,
    /// Whether a checks file can name it, so that `compare` checks it (ADR-0036).
    pub comparable: bool,
}

impl Encode for MetricKind {
    fn encode(&self) -> Json {
        Json::object([])
            .with("name", &self.name)
            .with("forms", &self.forms)
            .with("takes", &self.takes)
            .with("unit", &self.unit)
            .with("comparable", &self.comparable)
    }
}

impl Record for MetricKind {
    const EXPECTED: &'static str = "a kind of metric";
    const EXAMPLE: &'static str = "{name: throughput, forms: [\"throughput(<id>)\"], takes: [Sink], unit: items/s, comparable: true}";
    const SCHEMA_NAME: Option<&'static str> = Some("MetricKind");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required("name");
        let forms = fields.required("forms");
        let takes = fields.required("takes");
        let unit = fields.required("unit");
        let comparable = fields.required("comparable");
        Some(Self {
            name: name?,
            forms: forms?,
            takes: takes?,
            unit: unit?,
            comparable: comparable?,
        })
    }
}

/// Every kind of metric a run of `registry`'s catalog reports: the engine's counts,
/// then the catalog's KPIs by name.
///
/// ```
/// let kinds = taktsim_run::metric_kinds(&taktsim_components::standard()?);
/// let names: Vec<&str> = kinds.iter().filter(|k| k.comparable).map(|k| k.name.as_str()).collect();
/// assert_eq!(names, ["lead_time", "oee", "setup_share", "state_shares", "throughput", "wip"]);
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
        unit: ITEMS.to_owned(),
        comparable: false,
    });
    let alive = MetricKind {
        name: ITEMS_ALIVE.to_owned(),
        forms: vec![ITEMS_ALIVE.to_owned()],
        takes: vec![],
        unit: ITEMS.to_owned(),
        comparable: false,
    };
    let kpis = registry.kpis().map(|(name, signature, kpi)| {
        let arity = signature.arity();
        let mut forms = Vec::new();
        if arity.allows(1) {
            forms.push(format!("{name}(<id>)"));
        }
        if arity.allows(0) {
            forms.push(format!("{name}()"));
        }
        MetricKind {
            name: name.to_owned(),
            forms,
            takes: signature
                .accepts()
                .map(|types| types.iter().cloned().collect())
                .unwrap_or_default(),
            unit: kpi_unit(kpi).to_owned(),
            comparable: is_comparable(kpi),
        }
    });
    counts.chain([alive]).chain(kpis).collect()
}

#[cfg(test)]
mod tests {
    use super::metric_kinds;
    use crate::checks::comparable_names;

    /// Issue #133: the kinds `describe` marks comparable are those a checks file may
    /// name: what `checks.not_comparable` allows.
    #[test]
    fn the_comparable_kinds_are_what_a_checks_file_allows() {
        let registry = taktsim_components::standard().unwrap();
        let listed: Vec<String> = metric_kinds(&registry)
            .iter()
            .filter(|k| k.comparable)
            .map(|k| format!("{}(<id>)", k.name))
            .collect();
        assert_eq!(listed.join(", "), comparable_names(&registry));
    }
}
