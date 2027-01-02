//! The schemas a client prints by name (ADR-0024 §10): the CLI's `taktsim schema`
//! and any other client pick them here, the same way.

use taktsim_model::Json;

use crate::admin::{removal_schema, store_listing_schema};
use crate::diagram::diagram_schema;
use crate::query::trace_page_schema;
use crate::result::{diagnostic_schema, result_schema, validation_schema};

/// The names [`schema_named`] answers besides the component types, in the order
/// they are listed.
///
/// ```
/// assert_eq!(taktsim_run::SCHEMA_NAMES[0], "all");
/// ```
pub const SCHEMA_NAMES: [&str; 25] = [
    "all",
    "model",
    "result",
    "validation",
    "error",
    "trace-page",
    "diagram",
    "store-listing",
    "removal",
    "checks",
    "observations",
    "layout",
    "shapes",
    "shapes-check",
    "data-quality",
    "comparison",
    "what-if",
    "sweep",
    "explain",
    "calibration",
    "certificate",
    "stop-costs",
    "result-summary",
    "comparison-summary",
    "what-if-summary",
];

/// The component types of the model schema `model`, in its order.
fn component_entries(model: &Json) -> impl Iterator<Item = (&str, &Json)> {
    model["$defs"]["Component"]["oneOf"]
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| Some((entry["properties"]["type"]["const"].as_str()?, entry)))
}

/// The sections of a model file that have a schema of their own (issue #181): the
/// top-level keys of the model schema `model`, in its order, but for `format`, a fixed
/// word, and `model`, the name of the whole schema.
fn sections(model: &Json) -> impl Iterator<Item = (&str, &Json)> {
    model["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, schema)| (key.as_str(), schema))
        .filter(|(key, _)| !["format", "model"].contains(key))
}

/// A part of the model schema `model` as a schema of its own, with only the `$defs` it
/// reaches.
fn part(model: &Json, name: &str, schema: &Json) -> Json {
    schema
        .clone()
        .with("$schema", &"https://json-schema.org/draft/2020-12/schema")
        .with("title", &name)
        .with("$defs", &reached_defs(schema, &model["$defs"]))
}

/// The schema called `name`, given the model schema `model` of a package (for the
/// standard catalog, `taktsim_components::standard_schema`): `all` and `model` give
/// `model` itself; `result`, `validation`, `error`, `trace-page`, `diagram`,
/// `store-listing` and `removal` the documents of this crate;
/// a component type its entry of `$defs.Component`, and a section of a model file, such
/// as `orders`, what stands under that key, each with only the `$defs` its references
/// reach, directly or through each other (ADR-0045 §4). `None` for any
/// other name; [`schema_names`] lists those there are.
///
/// ```
/// use taktsim_run::schema_named;
///
/// let model = taktsim_components::standard_schema()?;
/// let machine = schema_named(&model, "Machine").ok_or("a type")?;
/// assert_eq!(machine["title"], "Machine");
/// assert!(machine["$defs"]["Distribution"].as_object().is_some());
/// // Only what Machine reaches: not the other components' entries.
/// assert!(machine["$defs"]["Component"].as_object().is_none());
/// let orders = schema_named(&model, "orders").ok_or("a section")?;
/// assert!(orders["$defs"]["Order"].as_object().is_some());
/// assert_eq!(schema_named(&model, "all"), Some(model.clone()));
/// assert_eq!(schema_named(&model, "Conveyor"), None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn schema_named(model: &Json, name: &str) -> Option<Json> {
    match name {
        "all" | "model" => Some(model.clone()),
        "result" => Some(result_schema()),
        "validation" => Some(validation_schema()),
        "error" => Some(diagnostic_schema()),
        "trace-page" => Some(trace_page_schema()),
        "diagram" => Some(diagram_schema()),
        "store-listing" => Some(store_listing_schema()),
        "removal" => Some(removal_schema()),
        "checks" => Some(crate::checks::checks_schema()),
        "observations" => Some(crate::comparison::observations_schema()),
        "layout" => Some(crate::layout::layout_schema()),
        "shapes" => Some(crate::shapes::shapes_schema()),
        "shapes-check" => Some(crate::shapes::shapes_check_schema()),
        "data-quality" => Some(crate::data_quality_document::data_quality_schema()),
        "comparison" => Some(crate::comparison::comparison_schema()),
        "what-if" => Some(crate::what_if_document::what_if_schema()),
        "sweep" => Some(crate::sweep_document::sweep_schema()),
        "calibration" => Some(crate::calibration_document::calibration_schema()),
        "certificate" => Some(crate::certificate::certificate_schema()),
        "explain" => Some(crate::explain_document::explain_schema()),
        "stop-costs" => Some(crate::stop_costs_document::stop_costs_schema()),
        "result-summary" => Some(crate::summary::result_summary_schema()),
        "comparison-summary" => Some(crate::summary::comparison_summary_schema()),
        "what-if-summary" => Some(crate::summary::what_if_summary_schema()),
        name => component_entries(model)
            .chain(sections(model))
            .find(|(found, _)| *found == name)
            .map(|(_, schema)| part(model, name, schema)),
    }
}

/// The entries of `defs` that `from` reaches through `$ref: "#/$defs/<name>"`,
/// directly or through each other, in the order of `defs`.
fn reached_defs(from: &Json, defs: &Json) -> Json {
    let Some(all) = defs.as_object() else {
        return Json::object([]);
    };
    let mut reached = std::collections::BTreeSet::new();
    let mut todo = Vec::new();
    refs(from, &mut todo);
    while let Some(name) = todo.pop() {
        if let Some(def) = all.get(&name)
            && reached.insert(name)
        {
            refs(def, &mut todo);
        }
    }
    Json::Object(
        all.iter()
            .filter(|(name, _)| reached.contains(*name))
            .map(|(name, def)| (name.clone(), def.clone()))
            .collect(),
    )
}

/// Pushes onto `out` the name of every local `$defs` reference in `value`.
fn refs(value: &Json, out: &mut Vec<String>) {
    match value {
        Json::Object(entries) => {
            for (key, inner) in entries {
                match (key.as_str(), inner) {
                    ("$ref", Json::String(target)) => {
                        if let Some(name) = target.strip_prefix("#/$defs/") {
                            out.push(name.to_owned());
                        }
                    }
                    _ => refs(inner, out),
                }
            }
        }
        Json::Array(items) => {
            for item in items {
                refs(item, out);
            }
        }
        Json::Null | Json::Bool(_) | Json::Integer(_) | Json::Float(_) | Json::String(_) => {}
    }
}

/// Every name [`schema_named`] answers for the model schema `model`:
/// [`SCHEMA_NAMES`], then its component types and the sections of a model file, each in
/// its order.
///
/// ```
/// let model = taktsim_components::standard_schema()?;
/// let names = taktsim_run::schema_names(&model);
/// assert_eq!(names[..25], taktsim_run::SCHEMA_NAMES);
/// assert_eq!(names[25..36], ["Assembly", "Buffer", "Equipment", "Inspection", "Line", "Machine", "Operator", "ShiftCalendar", "Sink", "Source", "Split"]);
/// assert!(names[36..].contains(&"orders"));
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
#[must_use]
pub fn schema_names(model: &Json) -> Vec<&str> {
    SCHEMA_NAMES
        .into_iter()
        .chain(
            component_entries(model)
                .chain(sections(model))
                .map(|(name, _)| name),
        )
        .collect()
}
