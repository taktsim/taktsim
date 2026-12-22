//! `render` (ADR-0033 §5): every reference model's diagram is a snapshot; the diagram
//! is a function of the system alone, the same from YAML and from JSON; labels are
//! escaped so no text of a model breaks out of its quotes.

use std::path::{Path, PathBuf};

use proptest::prelude::*;
use taktsim_components::standard;
use taktsim_model::{Format, Loader};
use taktsim_run::{Diagram, FailureClass, ModelSource, mermaid_escape, render};

fn repo(parts: &[&str]) -> PathBuf {
    parts.iter().fold(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        |p, q| p.join(q),
    )
}

/// The YAML files of a directory of the repository, sorted.
#[allow(clippy::unwrap_used)] // Test helper.
fn yaml_files(dir: &[&str]) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(repo(dir))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
        .map(|p| (p.file_stem().unwrap().to_str().unwrap().to_owned(), p))
        .collect();
    files.sort();
    files
}

#[allow(clippy::unwrap_used)] // Test helper.
fn diagram(text: &str, format: Format) -> Diagram {
    render(&standard().unwrap(), ModelSource::Text(text, format)).unwrap()
}

#[test]
fn every_reference_diagram_is_a_snapshot() {
    let registry = standard().unwrap();
    for (stem, path) in yaml_files(&["benchmarks", "models"]) {
        let diagram = render(&registry, ModelSource::Path(&path)).unwrap();
        insta::assert_snapshot!(format!("diagram_{stem}"), diagram.text);
    }
}

/// Neither the horizon, nor the seed, nor the name is in the diagram: it carries the
/// system hash, and two models of one system give one diagram.
#[test]
fn the_diagram_is_a_function_of_the_system() {
    let path = repo(&["benchmarks", "models", "chain.yaml"]);
    let text = std::fs::read_to_string(path).unwrap();
    let other = text
        .replace("seed: 42", "seed: 7")
        .replace("horizon: 8h", "horizon: 2h")
        .replace("name: chain", "name: other");
    assert_ne!(text, other);
    let (a, b) = (diagram(&text, Format::Yaml), diagram(&other, Format::Yaml));
    assert_eq!(a, b);
    let model = Loader::new(standard().unwrap().catalog())
        .load_str(&text, Format::Yaml)
        .unwrap();
    assert_eq!(a.system_hash, model.system_hash());
    let changed = text.replace("cycle_time: 45s", "cycle_time: 46s");
    assert_ne!(diagram(&changed, Format::Yaml).text, a.text);
}

/// The same model in YAML and in its canonical JSON gives the same bytes.
#[test]
fn yaml_and_json_give_one_diagram() {
    let registry = standard().unwrap();
    for (stem, path) in yaml_files(&["benchmarks", "models"]) {
        let model = Loader::new(registry.catalog()).load_file(&path).unwrap();
        let yaml = render(&registry, ModelSource::Path(&path)).unwrap();
        let json = diagram(model.canonical_json(), Format::Json);
        assert_eq!(yaml.to_text(), json.to_text(), "{stem}");
    }
}

/// The routing words: a condition, a choice rule, a split's shares, the dispatch
/// rule, and the position of each leaving entry.
#[test]
fn edges_carry_their_routing_words() {
    let text = "format: \"1.0\"\nmodel: {name: routed, seed: 1}\n\
        experiment: {type: terminating, horizon: 8h}\n\
        components:\n\
        - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, variants: {basic: 80%, premium: 20%}}\n\
        - {id: cut, type: Machine, cycle_time: 40s}\n\
        - {id: weld-1, type: Machine, cycle_time: 70s}\n\
        - {id: weld-2, type: Machine, cycle_time: 70s}\n\
        - {id: qc, type: Machine, cycle_time: 20s}\n\
        - {id: paint, type: Machine, cycle_time: 3min}\n\
        - {id: pack, type: Machine, cycle_time: 30s}\n\
        - {id: sink, type: Sink}\n\
        flow:\n\
        - [source, cut]\n\
        - {from: cut, to: [weld-1, weld-2], choose: shortest_queue}\n\
        - {from: [weld-1, weld-2], to: qc}\n\
        - {from: qc, to: paint, when: \"variant == 'premium'\"}\n\
        - {from: qc, split: {cut: 5%, pack: 95%}}\n\
        - [paint, pack, sink]\n";
    let diagram = diagram(text, Format::Yaml);
    insta::assert_snapshot!("diagram_routed", diagram.text);
    let text = &diagram.text;
    assert!(
        text.contains("c1 -->|\"choose: shortest_queue\"| c2"),
        "{text}"
    );
    assert!(
        text.contains("c4 -->|\"1. when variant == 'premium'\"| c5"),
        "{text}"
    );
    assert!(text.contains("c4 -->|\"2. 5%\"| c1"), "{text}");
    assert!(text.contains("c4 -->|\"2. 95%\"| c6"), "{text}");
    assert!(
        text.contains("variants: {basic: 80%, premium: 20%}"),
        "{text}"
    );
}

/// `rework_to` is a dotted arrow beside the edges of `flow`, so a repair bench hangs
/// together with its line (ADR-0053).
#[test]
fn rework_to_is_a_dotted_arrow() {
    let text = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
        components:\n- {id: source, type: Source}\n\
        - {id: test, type: Inspection, inspection_time: 40s, rework_rate: 8%, rework_to: repair}\n\
        - {id: repair, type: Machine, cycle_time: 5min}\n- {id: pack, type: Sink}\n\
        flow: [[source, test, pack], [repair, test]]\n";
    let arrows: Vec<String> = diagram(text, Format::Yaml)
        .text
        .lines()
        .filter(|line| line.contains("> ") || line.contains(">|"))
        .filter(|line| !line.contains('['))
        .map(|line| line.trim().to_owned())
        .collect();
    assert_eq!(
        arrows,
        [
            "c0 --> c1",
            "c1 --> c3",
            "c2 --> c1",
            "c1 -.->|\"rework_to\"| c2"
        ]
    );
}

/// What decides how a line runs is in its diagram: each shift of a calendar on its own
/// line and its holidays, each variant's own time, and the way back of rework, which is
/// not in `flow` (issue #181, finding 24).
#[test]
fn hours_times_per_variant_and_rework_are_in_the_diagram() {
    let text = "format: \"1.0\"\nmodel: {name: hours, seed: 1}\n\
        experiment: {type: terminating, horizon: 7d, start: \"2026-03-02T06:00:00+01:00\"}\n\
        components:\n\
        - {id: source, type: Source, interarrival: 5min, variants: {large: 50%, small: 50%}}\n\
        - {id: weld, type: Machine, cycle_time_by_variant: {large: 4min, small: 2min}}\n\
        - {id: check, type: Inspection, inspection_time: 1min, rework_rate: 5%, rework_to: weld}\n\
        - {id: sink, type: Sink}\n\
        - {id: week, type: ShiftCalendar, holidays: [\"2026-03-04\"], pattern: [{shift: early, days: [mon, tue], from: \"06:00\", to: \"14:00\"}, {shift: late, days: [mon], from: \"14:00\", to: \"22:00\"}]}\n\
        shifts:\n\
        - {calendar: week, applies_to: [weld], work: pause}\n\
        flow:\n\
        - [source, weld, check, sink]\n";
    let diagram = diagram(text, Format::Yaml);
    insta::assert_snapshot!("diagram_hours", diagram.text);
    let text = &diagram.text;
    for part in [
        "cycle_time_by_variant: {large: 4min, small: 2min}",
        "shift: early",
        "shift: late",
        "holidays: [2026-03-04]",
        "calendar: week",
        "c2 -.->|\"rework_to\"| c1",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// An invalid model is exit 1 with its `model.*` errors, as `validate` gives them.
#[test]
fn an_invalid_model_gives_its_errors() {
    let failure = render(
        &standard().unwrap(),
        ModelSource::Text("format: \"1.0\"\n", Format::Yaml),
    )
    .unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    assert!(failure.diagnostics[0].type_name.starts_with("model."));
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

    /// A condition with `<` and a quoted text stays inside its edge's label.
    #[test]
    fn a_condition_stays_in_its_label(priority in 0_i64..100) {
        let text = format!(
            "format: \"1.0\"\nmodel: {{name: m, seed: 1}}\nexperiment: {{type: terminating, horizon: 1h}}\n\
             components:\n\
             - {{id: source, type: Source, priority: 3}}\n\
             - {{id: a, type: Machine, cycle_time: 1min}}\n\
             - {{id: b, type: Machine, cycle_time: 1min}}\n\
             - {{id: sink, type: Sink}}\n\
             flow:\n\
             - [source, a]\n\
             - {{from: a, to: b, when: \"priority < {priority} and priority >= 0\"}}\n\
             - {{from: a, to: sink}}\n\
             - [b, sink]\n"
        );
        let diagram = render(&standard().unwrap(), ModelSource::Text(&text, Format::Yaml)).unwrap();
        prop_assert!(diagram.text.contains("c1 -->|\"2.\"| c3"), "{}", diagram.text);
        let line = diagram.text.lines().find(|l| l.contains("when")).unwrap().to_owned();
        prop_assert!(line.contains(&format!("priority #lt; {priority} and priority #gt;= 0")), "{}", line);
        prop_assert_eq!(line.matches('"').count(), 2, "{}", line);
    }
}

/// A Source's planned order of variants (ADR-0034) is written in its box.
#[test]
fn a_sequence_is_in_its_source_box() {
    let text = "format: \"1.0\"\nmodel: {name: planned}\n\
        experiment: {type: terminating, horizon: 1h}\n\
        components:\n\
        - {id: source, type: Source, interarrival: 1min, sequence: [large, {variant: small, count: 2 parts}]}\n\
        - {id: sink, type: Sink}\n\
        flow: [[source, sink]]\n";
    let diagram = diagram(text, Format::Yaml);
    let source = diagram.text.lines().nth(1).unwrap();
    assert!(source.contains("<br/>sequence: [large, {"), "{source}");
    assert!(source.contains("small"), "{source}");
}
