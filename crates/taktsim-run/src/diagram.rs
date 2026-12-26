//! `render`: the flow of a model as a Mermaid diagram (ADR-0033 §5).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use taktsim_components::{Domain, Ports, Registry};
use taktsim_model::{
    Document, Encode, Fields, Format, Json, Model, Override, Record, Segment, SystemHash,
    record_schema,
};

use crate::ModelSource;
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::result::{Sha256, format_word};

/// The format of a [`Diagram`].
///
/// ```
/// assert_eq!(taktsim_run::DIAGRAM_FORMAT, "taktsim-diagram/1");
/// ```
pub const DIAGRAM_FORMAT: &str = "taktsim-diagram/1";

format_word!(DiagramFormat, DIAGRAM_FORMAT);

/// The diagram language, `mermaid`; SVG may follow under another word.
const LANGUAGE: &str = "mermaid";

format_word!(Language, LANGUAGE);

/// The flow of a model as a diagram: a function of the system alone, so it carries
/// the system hash (ADR-0020), and the same model in YAML and in JSON gives the same
/// bytes.
///
/// ```
/// use taktsim_model::Encode;
///
/// let diagram = taktsim_run::Diagram {
///     system_hash: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".parse()?,
///     text: "flowchart LR\n".to_owned(),
/// };
/// assert_eq!(diagram.encode()["language"], "mermaid");
/// # Ok::<(), taktsim_model::ParseHashError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    /// The system hash of the model it shows.
    pub system_hash: SystemHash,
    /// The Mermaid text, ending with a line break.
    pub text: String,
}

impl Diagram {
    /// The document as printed: keys sorted, one line per key.
    ///
    /// ```
    /// let diagram = taktsim_run::Diagram {
    ///     system_hash: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".parse()?,
    ///     text: "flowchart LR\n".to_owned(),
    /// };
    /// assert!(diagram.to_text().contains("taktsim-diagram/1"));
    /// # Ok::<(), taktsim_model::ParseHashError>(())
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for Diagram {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &DIAGRAM_FORMAT)
            .with("language", &LANGUAGE)
            .with("system_hash", &self.system_hash.to_string())
            .with("text", &self.text)
    }
}

impl Record for Diagram {
    const EXPECTED: &'static str = "a diagram of a model";
    const EXAMPLE: &'static str = "{format: taktsim-diagram/1, language: mermaid}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The flow of a model as a diagram: `text` is Mermaid, a `flowchart LR`. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<DiagramFormat>("format");
        let language = fields.required::<Language>("language");
        let system_hash = fields.required::<Sha256<SystemHash>>("system_hash");
        let text = fields.required("text");
        format?;
        language?;
        Some(Self {
            system_hash: system_hash?.0,
            text: text?,
        })
    }
}

/// The JSON Schema of a [`Diagram`].
///
/// ```
/// let schema = taktsim_run::diagram_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-diagram/1");
/// ```
#[must_use]
pub fn diagram_schema() -> Json {
    record_schema::<Diagram>().with("title", &DIAGRAM_FORMAT)
}

/// Text in a quoted Mermaid label: `"`, `#`, `<`, `>`, `&` and the backtick as
/// entities, a line break as `<br/>` (ADR-0033 §5).
fn mermaid_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("#quot;"),
            '#' => out.push_str("#35;"),
            '<' => out.push_str("#lt;"),
            '>' => out.push_str("#gt;"),
            '&' => out.push_str("#amp;"),
            '`' => out.push_str("#96;"),
            '\n' => out.push_str("<br/>"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Whether `text` reads back as itself as a plain YAML scalar in flow style.
fn plain(text: &str) -> bool {
    let reserved = ["true", "false", "null", "~", "yes", "no", "on", "off"];
    !text.is_empty()
        && !reserved.iter().any(|r| r.eq_ignore_ascii_case(text))
        && text.parse::<f64>().is_err()
        && !text.starts_with([' ', '-', '?', '!', '&', '*', '|', '>', '%', '@'])
        && !text.ends_with(' ')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _.-/%+()'".contains(c))
}

/// A normalized value in YAML flow style, keys sorted: `{dist: lognormal, mean:
/// 42s, sigma: 0.08}`.
fn flow_yaml(value: &Json, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Integer(n) => {
            let _ = write!(out, "{n}");
        }
        Json::Float(x) => out.push_str(&taktsim_model::jcs::number_to_string(*x)),
        Json::String(s) if plain(s) => out.push_str(s),
        Json::String(s) => out.push_str(
            &taktsim_model::jcs::canonicalize(&Json::String(s.clone())).unwrap_or_default(),
        ),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                flow_yaml(item, out);
            }
            out.push(']');
        }
        Json::Object(map) => {
            out.push('{');
            for (i, (key, item)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(key);
                out.push_str(": ");
                flow_yaml(item, out);
            }
            out.push('}');
        }
    }
}

/// What a component follows besides its own keys: its station's dispatch rule, and
/// its calendar (ADR-0037 §12), and the line it is a station of (ADR-0057).
fn rule_lines<D: Domain>(document: &Document, id: &str) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some((_, rule)) = document
        .control()
        .dispatch()
        .iter()
        .find(|(r, _)| r.id() == id)
    {
        lines.push(format!("dispatch: {}", rule.as_str()));
    }
    if let Some(rule) = document
        .shifts()
        .iter()
        .find(|rule| rule.applies_to().iter().any(|r| r.id() == id))
    {
        lines.push(format!("calendar: {}", rule.calendar().id()));
    }
    // A station says which line it is in, as it says which calendar it follows.
    for line in document.components() {
        if D::members(document, line).iter().any(|member| member == id) {
            lines.push(format!("line: {}", line.id()));
        }
    }
    lines
}

/// The ways a parameter gives, such as `rework_to`, beside the edges of `flow`.
fn parameter_ways<D: Domain>(
    document: &Document,
    node: impl Fn(&str) -> String,
    text: &mut String,
) {
    for component in document.components() {
        // What a Line is made of says so itself (`rule_lines`).
        let members = D::members(document, component);
        let mut drawn = BTreeSet::new();
        for to in component.references() {
            if members.iter().any(|member| member == to.id()) {
                continue;
            }
            // The key it stands under, also in a list: `by` for `stops[0].by.of[1]`, whose
            // `of` says nothing by itself.
            let mut keys = to.path().segments().iter().rev().filter_map(|at| match at {
                Segment::Key(key) => Some(key.as_str()),
                Segment::Index(_) => None,
            });
            let label = keys.find(|key| *key != "of").unwrap_or_default();
            // Several stops that the same people clear are one way.
            if !drawn.insert((label, to.id())) {
                continue;
            }
            let (a, b) = (node(component.id()), node(to.id()));
            let _ = writeln!(text, "    {a} -.->|\"{}\"| {b}", mermaid_escape(label));
        }
    }
}

/// The diagram of `model` under `registry`'s types.
fn diagram_of<D: Domain>(registry: &Registry<D>, model: &Model) -> Result<String, Failure> {
    let document = model.document();
    let normalized = taktsim_model::parse(model.canonical_json(), Format::Json)
        .map_err(|e| {
            Failure::one(
                FailureClass::Internal,
                Diagnostic::error("internal.render", e.first().to_string()),
            )
        })?
        .to_json();
    let entries = normalized["components"].as_array().unwrap_or_default();
    let roles = registry.roles();
    let node = |id: &str| {
        document
            .components()
            .iter()
            .position(|c| c.id() == id)
            .map_or_else(|| "c_".to_owned(), |i| format!("c{i}"))
    };
    let mut text = String::from("flowchart LR\n");
    for (index, component) in document.components().iter().enumerate() {
        let mut lines = vec![component.id().to_owned(), component.type_name().to_owned()];
        let entry = entries
            .iter()
            .find(|e| e["id"].as_str() == Some(component.id()));
        for key in roles.summary(component.type_name()) {
            if let Some(value) = entry.map(|e| &e[*key]).filter(|v| **v != Json::Null) {
                parameter_lines(key, value, &mut lines);
            }
        }
        lines.extend(rule_lines::<D>(document, component.id()));
        let label = lines
            .iter()
            .map(|l| mermaid_escape(l))
            .collect::<Vec<_>>()
            .join("<br/>");
        let (open, close) = match roles.ports(component.type_name()) {
            Some(Ports::Inlet | Ports::Outlet) => ("([", "])"),
            Some(Ports::None) => ("{{", "}}"),
            Some(Ports::Both) | None => ("[", "]"),
        };
        let _ = writeln!(text, "    c{index}{open}\"{label}\"{close}");
    }
    let flow = document.flow();
    for (at, edge) in flow.iter().enumerate() {
        for from in edge.from() {
            let leaving: Vec<usize> = flow
                .iter()
                .enumerate()
                .filter(|(_, e)| e.from().iter().any(|f| f.id() == from.id()))
                .map(|(i, _)| i)
                .collect();
            let position = leaving
                .iter()
                .position(|i| *i == at)
                .filter(|_| leaving.len() >= 2)
                .map(|p| format!("{}.", p + 1));
            for to in edge.to() {
                let mut parts = Vec::new();
                if let Some(when) = edge.when() {
                    parts.push(format!("when {when}"));
                }
                if let Some(choose) = edge.choose() {
                    parts.push(format!("choose: {}", choose.as_str()));
                }
                if let Some((_, share)) = edge
                    .split()
                    .and_then(|shares| shares.iter().find(|(r, _)| r.id() == to.id()))
                {
                    parts.push(share.to_string());
                }
                let label = position
                    .iter()
                    .cloned()
                    .chain((!parts.is_empty()).then(|| parts.join(", ")))
                    .collect::<Vec<_>>()
                    .join(" ");
                let (a, b) = (node(from.id()), node(to.id()));
                if label.is_empty() {
                    let _ = writeln!(text, "    {a} --> {b}");
                } else {
                    let _ = writeln!(text, "    {a} -->|\"{}\"| {b}", mermaid_escape(&label));
                }
            }
        }
    }
    parameter_ways::<D>(document, node, &mut text);
    Ok(text)
}

/// The lines of the parameter `key`: one, or one for each entry of a list of mappings,
/// such as a calendar's shifts.
fn parameter_lines(key: &str, value: &Json, lines: &mut Vec<String>) {
    let each = match value.as_array() {
        Some(list @ [first, _, ..]) if first.as_object().is_some() => list,
        Some(_) | None => std::slice::from_ref(value),
    };
    for value in each {
        let mut line = format!("{key}: ");
        flow_yaml(value, &mut line);
        lines.push(line);
    }
}

/// The flow of the model as a Mermaid `flowchart LR` (ADR-0033 §5): one node per
/// component in model order, its shape from its type's ports, its label its id,
/// type and the parameters its type summarizes; one arrow per pair of an edge,
/// labelled with its condition, choice rule and share, numbered where a component
/// has two or more leaving entries; and one dotted arrow for each component a parameter
/// names, such as `rework_to`, labelled with its key, once for each key. Reads the model, writes nothing.
///
/// # Errors
///
/// A [`Failure`] with the model's errors, as [`validate`](crate::validate) reports
/// them: `Invalid` (exit 1), or `Io` (exit 7) for a file that cannot be read.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, render};
///
/// let registry = taktsim_components::standard()?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let diagram = render(&registry, ModelSource::Text(model, Format::Yaml))?;
/// assert!(diagram.text.starts_with("flowchart LR\n"));
/// assert!(diagram.text.contains("c1[\"cut<br/>Machine<br/>cycle_time: 1min\"]"));
/// assert!(diagram.text.contains("c1 --> c2"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn render<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
) -> Result<Diagram, Failure> {
    render_with(registry, source, &[])
}

/// The diagram of a model with `overrides` applied (`--set`, ADR-0038 §7): the new
/// version's, with its system hash.
///
/// # Errors
///
/// The loader's errors, and `set.*` at `--set[i]`: `Invalid` (exit 1), or `Io` (exit 7)
/// for a file that cannot be read.
///
/// ```
/// use taktsim_model::{Format, parse_overrides};
/// use taktsim_run::{ModelSource, render_with};
///
/// let registry = taktsim_components::standard()?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let sets = parse_overrides(&["components.cut.cycle_time=2min"])?;
/// let diagram = render_with(&registry, ModelSource::Text(model, Format::Yaml), &sets)?;
/// assert!(diagram.text.contains("cycle_time: 2min"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn render_with<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    overrides: &[Override],
) -> Result<Diagram, Failure> {
    let model = source
        .load(registry, overrides)
        .map_err(|errors| Failure::from_load(&errors))?;
    Ok(Diagram {
        system_hash: model.system_hash(),
        text: diagram_of(registry, &model)?,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::mermaid_escape;

    #[test]
    fn an_escaped_label_reads_so() {
        assert_eq!(mermaid_escape("a < \"b\" #1"), "a #lt; #quot;b#quot; #35;1");
    }

    /// Undoes [`mermaid_escape`], to show that it loses nothing.
    fn unescape(text: &str) -> String {
        text.replace("<br/>", "\n")
            .replace("#quot;", "\"")
            .replace("#lt;", "<")
            .replace("#gt;", ">")
            .replace("#amp;", "&")
            .replace("#96;", "`")
            .replace("#35;", "#")
    }

    proptest! {
        /// A label holds no `"`, `<`, `>`, `&` or backtick of its own, every `#` starts
        /// an entity, and the text can be read back.
        #[test]
        fn labels_are_escaped(text in "[a-z0-9 \"#<>&`'=.-]{0,40}") {
            let escaped = mermaid_escape(&text);
            let bare = escaped.replace("<br/>", "");
            for c in ['"', '<', '>', '&', '`'] {
                prop_assert!(!bare.contains(c), "{:?} -> {:?}", text, escaped);
            }
            for (at, _) in escaped.match_indices('#') {
                let rest = &escaped[at..];
                prop_assert!(
                    ["#quot;", "#35;", "#lt;", "#gt;", "#amp;", "#96;"].iter().any(|e| rest.starts_with(e)),
                    "{:?}", escaped
                );
            }
            prop_assert_eq!(unescape(&escaped), text);
        }
    }
}
