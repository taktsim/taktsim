//! The loop rules' errors (ADR-0023 §8) suggest a fix built from the model's own ids:
//! each example, written where its error's path points, makes that error go away,
//! and the model loads when nothing else is wrong with it (issue #71).

mod support;

use std::path::Path;

use support::{document, load, model_files, registry, try_load, with_example};
use taktsim_components::{
    BuildError, ComponentType, Creation, Flow, FlowMessage, FlowShared, Ports, StationFacts, Wiring,
};
use taktsim_core::{Component, ComponentError, Context, Delivery};
use taktsim_model::{ComponentParams, Encode, Fields, Format, Json, LoadError, LoadErrors, Loader};

/// Whether `error` is one of the loop rules'.
fn is_loop_error(error: &LoadError) -> bool {
    error
        .kind()
        .found()
        .is_some_and(|found| found.contains("loop"))
}

/// The one loop error of `yaml`.
#[allow(clippy::panic)] // Test helper: a model without one fails the test.
fn loop_error(loader: &Loader<'_>, yaml: &str) -> LoadError {
    let errors = loader
        .load_str(yaml, Format::Yaml)
        .err()
        .unwrap_or_else(|| panic!("loaded:\n{yaml}"));
    let mut loop_errors = errors.iter().filter(|e| is_loop_error(e));
    let first = loop_errors.next().unwrap_or_else(|| panic!("{errors}"));
    assert!(loop_errors.next().is_none(), "{errors}");
    first.clone()
}

/// `yaml` with the example of `error` in place, which loads.
#[allow(clippy::panic)] // Test helper: an example that does not fix fails the test.
fn fixed(loader: &Loader<'_>, yaml: &str, error: &LoadError) -> String {
    let fixed = with_example(yaml, error);
    if let Err(errors) = loader.load_str(&fixed, Format::Yaml) {
        panic!("{error}\nthe example in place:\n{fixed}\n{errors}");
    }
    fixed
}

#[test]
fn every_loop_error_of_the_corpus_is_fixed_by_its_example() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let data = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data");
    let mut paths: Vec<_> = model_files(&data.join("routing_malformed"))
        .into_iter()
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("loop-")
        })
        .collect();
    paths.push(data.join("malformed").join("flow-loop.yaml"));
    assert_eq!(paths.len(), 8);
    let mut checked = 0;
    for path in &paths {
        let text = std::fs::read_to_string(path).unwrap();
        let errors: LoadErrors = loader.load_str(&text, Format::Yaml).unwrap_err();
        for error in errors.iter().filter(|e| is_loop_error(e)) {
            checked += 1;
            let after = with_example(&text, error);
            let name = path.file_name().unwrap().to_string_lossy();
            match loader.load_str(&after, Format::Yaml) {
                Ok(_) => {}
                // Its second error, an edge after one that takes every part, is not a
                // loop rule's: the example fixes the loop, not that.
                Err(left) if name == "loop-no-exit.yaml" => {
                    assert!(!left.iter().any(is_loop_error), "{name}: {left}");
                }
                Err(left) => panic!("{name}: {error}\nthe example in place:\n{after}\n{left}"),
            }
        }
    }
    assert_eq!(checked, 8);
}

const ISSUE_71: &str = "format: \"1.0\"
model: {name: rework}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: 1min, variants: {basic: 80%, premium: 20%}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: weld-1, type: Machine, cycle_time: 70s}
  - {id: weld-2, type: Machine, cycle_time: 70s}
  - {id: qc, type: Machine, cycle_time: 30s}
  - {id: paint, type: Machine, cycle_time: 50s}
  - {id: pack, type: Machine, cycle_time: 20s}
  - {id: sink, type: Sink}
flow:
  - [source, cut]
  - {from: cut, to: [weld-1, weld-2], choose: shortest_queue}
  - {from: [weld-1, weld-2], to: qc}
  - {from: qc, to: paint, when: \"variant == 'premium'\"}
  - {from: qc, split: {weld-1: 5%, pack: 95%}}
  - [paint, pack, sink]
";

/// Two welders feeding `qc`, and rework back to one of them: the way back moves to
/// `cut`, where every new part passes, which no change to the feeding edge could do.
#[test]
fn the_issue_71_model_is_told_to_send_its_rework_to_cut() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let error = loop_error(&loader, ISSUE_71);
    assert_eq!(error.path().to_string(), "flow[4].split[\"weld-1\"]");
    assert_eq!(error.kind().example().as_deref(), Some("cut"));
    let found = error.kind().found().unwrap();
    assert_eq!(
        found,
        "new parts entering the loop of `weld-1` and `qc` at `qc` (`weld-2` -> `qc`, flow[2]), \
         rather than at its return target `weld-1`"
    );
    let allowed = error.kind().allowed().unwrap();
    assert!(
        allowed.ends_with(
            "Every new part passes `cut`: send the way back to `cut` instead of `weld-1`"
        ),
        "{allowed}"
    );
    let after = fixed(&loader, ISSUE_71, &error);
    assert!(
        after.contains("  - {from: qc, split: {cut: 5%, pack: 95%}}\n"),
        "{after}"
    );
}

/// Parts from a second Source enter beside the return target: no station before the
/// loop sees every new part, so the feeding edge goes to the return target.
#[test]
fn an_edge_entering_beside_the_target_is_sent_to_it() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: other, type: Source, interarrival: 1min}\n  \
         - {id: weld, type: Machine, cycle_time: 1min}\n  \
         - {id: qc, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, weld, qc]\n  - [other, qc]\n  - {from: qc, split: {weld: 5%, sink: 95%}}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[1][1]");
    assert_eq!(error.kind().example().as_deref(), Some("weld"));
    assert_eq!(
        error.kind().found().unwrap(),
        "an edge from `other` entering the loop of `weld` and `qc` at `qc`, rather than at its \
         return target `weld`"
    );
    assert!(
        error
            .kind()
            .allowed()
            .unwrap()
            .ends_with("send this edge to `weld` instead of `qc`")
    );
    fixed(&loader, &yaml, &error);
}

/// An edge that feeds the return target and a later station of the loop: the later
/// one is left out, so all its parts enter at the return target.
#[test]
fn an_entry_on_an_edge_to_the_target_is_left_out() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let components = "  - {id: source, type: Source, interarrival: 1min}\n  \
                      - {id: other, type: Source, interarrival: 1min}\n  \
                      - {id: p, type: Machine, cycle_time: 1min}\n  \
                      - {id: m, type: Machine, cycle_time: 1min}\n  \
                      - {id: x, type: Machine, cycle_time: 1min}\n  \
                      - {id: q, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}";
    let yaml = document(
        "1h",
        components,
        "  - [source, m]\n  - [other, p]\n  \
         - {from: p, to: [m, q, x], choose: shortest_queue}\n  \
         - [m, q]\n  - {from: q, split: {m: 5%, sink: 95%}}\n  - [x, sink]",
    );
    // `choose` keeps two targets once `q` is left out.
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[2].to");
    assert_eq!(error.kind().example().as_deref(), Some("[m, x]"));
    assert!(
        error
            .kind()
            .allowed()
            .unwrap()
            .ends_with("leave `q` out of this edge, which goes to `m` already"),
        "{error}"
    );
    fixed(&loader, &yaml, &error);
    // In a split, the share moves to the return target.
    let split = yaml.replace(
        "{from: p, to: [m, q, x], choose: shortest_queue}",
        "{from: p, split: {m: 40%, q: 30%, x: 30%}}",
    );
    let error = loop_error(&loader, &split);
    assert_eq!(error.path().to_string(), "flow[2].split");
    assert_eq!(error.kind().example().as_deref(), Some("{m: 70%, x: 30%}"));
    fixed(&loader, &split, &error);
}

/// When neither fix holds, the error still names the components and says so.
#[test]
fn an_entry_no_one_change_fixes_says_so() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: other, type: Source, interarrival: 1min}\n  \
         - {id: weld-1, type: Machine, cycle_time: 1min}\n  \
         - {id: weld-2, type: Machine, cycle_time: 1min}\n  \
         - {id: qc, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, weld-1]\n  - [other, weld-2]\n  - {from: [weld-1, weld-2], to: qc}\n  \
         - {from: qc, split: {weld-1: 5%, sink: 95%}}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[2].to");
    assert_eq!(error.kind().example().as_deref(), Some("weld-1"));
    assert!(
        error
            .kind()
            .found()
            .unwrap()
            .starts_with("an edge from `weld-2` entering the loop"),
        "{error}"
    );
    assert!(
        error
            .kind()
            .allowed()
            .unwrap()
            .contains("No one change found does it"),
        "{error}"
    );
}

/// A loop with no component that ends a path anywhere: the example is a Sink to add.
#[test]
fn a_loop_in_a_model_without_an_end_is_told_to_add_one() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let components = "  - {id: source, type: Source, interarrival: 1min}\n  \
                      - {id: m, type: Machine, cycle_time: 1min}\n  \
                      - {id: q, type: Machine, cycle_time: 1min}";
    let yaml = document("1h", components, "  - [source, m, q]\n  - {from: q, to: m}");
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[1].to");
    assert_eq!(error.kind().example().as_deref(), Some("sink"));
    let allowed = error.kind().allowed().unwrap();
    assert!(allowed.contains("`{id: sink, type: Sink}`"), "{allowed}");
    assert!(
        allowed.contains("`{from: q, split: {m: 5%, sink: 95%}}`"),
        "{allowed}"
    );
    // The example in place and the Sink added, it loads.
    let after =
        with_example(&yaml, &error).replace("flow:\n", "  - {id: sink, type: Sink}\nflow:\n");
    load(&after);
}

/// A way back to a second station is sent to the return target, by name when the
/// split does not name it yet; the corpus has the case where the shares merge.
#[test]
fn a_second_return_target_is_renamed_to_the_first() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: m, type: Machine, cycle_time: 1min}\n  \
         - {id: k, type: Machine, cycle_time: 1min}\n  \
         - {id: q, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, m, k, q]\n  \
         - {from: q, split: {m: 5%, sink: 95%}, when: \"priority > 0\"}\n  \
         - {from: q, split: {k: 5%, sink: 95%}}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[2].split.k");
    assert_eq!(error.kind().example().as_deref(), Some("m"));
    assert_eq!(
        error.kind().found().unwrap(),
        "a way back from `q` to `k` in the loop of `m`, `k` and `q`, whose return target is `m`"
    );
    fixed(&loader, &yaml, &error);
    // Where the split names it already, the shares become one.
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("routing_malformed")
        .join("loop-two-return-targets.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let error = loop_error(&loader, &text);
    assert_eq!(error.path().to_string(), "flow[1].split");
    assert_eq!(error.kind().example().as_deref(), Some("{a: 90%, m: 10%}"));
    fixed(&loader, &text, &error);
}

#[test]
fn a_way_back_to_a_buffer_goes_to_the_machine_after_it() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("routing_malformed")
        .join("loop-return-to-a-buffer.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let error = loop_error(&loader, &text);
    assert_eq!(error.path().to_string(), "flow[1].split.b");
    assert_eq!(error.kind().example().as_deref(), Some("m"));
    assert!(error.kind().allowed().unwrap().ends_with(": here `m`"));
    fixed(&loader, &text, &error);
}

#[test]
fn an_edge_that_leaves_the_loop_too_becomes_a_split() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min, variants: {red: 50%, blue: 50%}}\n  \
         - {id: m, type: Machine, cycle_time: 1min}\n  \
         - {id: q, type: Machine, cycle_time: 1min}\n  \
         - {id: a, type: Sink}\n  - {id: b, type: Sink}",
        "  - [source, m, q]\n  - {from: q, to: [m, a, b], when: \"variant == 'red'\"}\n  \
         - {from: q, to: a}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[1]");
    assert_eq!(
        error.kind().example().as_deref(),
        Some("{from: q, split: {m: 5%, a: 47.5%, b: 47.5%}, when: \"variant == 'red'\"}")
    );
    fixed(&loader, &yaml, &error);
}

/// A station of a domain's own: `places` says how many places it states, and it
/// takes returns.
#[derive(Debug)]
struct Wide;

impl Encode for Wide {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl ComponentParams for Wide {
    const TYPE: &'static str = "Wide";
    const EXAMPLE: &'static str = "{id: w, type: Wide}";

    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self)
    }
}

/// A station of a domain's own that states nothing.
#[derive(Debug)]
struct Bare;

impl Encode for Bare {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl ComponentParams for Bare {
    const TYPE: &'static str = "Bare";
    const EXAMPLE: &'static str = "{id: b, type: Bare}";

    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self)
    }
}

struct Quiet;

impl Component<FlowMessage> for Quiet {
    fn handle(
        &mut self,
        _: Delivery<'_, FlowMessage>,
        _: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        Ok(())
    }
}

impl ComponentType<Flow> for Wide {
    const STATION: bool = true;
    const PORTS: Ports = Ports::Both;
    const STATES: &'static [&'static str] = &[];
    const CREATION: Creation = Creation::Never;

    fn places(&self) -> u32 {
        1
    }

    fn facts(&self) -> StationFacts {
        StationFacts {
            routes: true,
            places: Some(u64::MAX),
            takes_returns: true,
            ..StationFacts::default()
        }
    }

    fn build(
        &self,
        _: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        Ok(Box::new(Quiet))
    }
}

impl ComponentType<Flow> for Bare {
    const STATION: bool = true;
    const PORTS: Ports = Ports::Both;
    const STATES: &'static [&'static str] = &[];
    const CREATION: Creation = Creation::Never;

    fn places(&self) -> u32 {
        1
    }

    fn build(
        &self,
        _: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        Ok(Box::new(Quiet))
    }
}

#[test]
fn a_loop_whose_places_do_not_fit_is_told_to_leave_the_way_back_out() {
    let registry = taktsim_components::standard()
        .unwrap()
        .with::<Wide>()
        .unwrap();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: w1, type: Wide}\n  - {id: w2, type: Wide}\n  - {id: sink, type: Sink}",
        "  - [source, w1, w2]\n  - {from: w2, split: {w1: 5%, sink: 95%}}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[1]");
    assert_eq!(
        error.kind().example().as_deref(),
        Some("{from: w2, to: sink}")
    );
    assert!(
        error
            .kind()
            .allowed()
            .unwrap()
            .contains("fewer places in the loop of `w1` and `w2`")
    );
    fixed(&loader, &yaml, &error);
}

#[test]
fn a_loop_member_without_places_is_offered_a_machine_of_its_id() {
    let registry = taktsim_components::standard()
        .unwrap()
        .with::<Bare>()
        .unwrap();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: m, type: Machine, cycle_time: 1min}\n  - {id: p, type: Bare}\n  \
         - {id: g, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, m, p, g]\n  - {from: g, split: {m: 5%, sink: 95%}}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "components[2]");
    assert_eq!(
        error.kind().example().as_deref(),
        Some("{id: p, type: Machine, cycle_time: 45s}")
    );
    fixed(&loader, &yaml, &error);
}

/// The fixes ADR-0023 §8 names load: the example of the issue, and the rework loop
/// with a `when` before its split.
#[test]
fn the_fixes_the_rule_names_load() {
    load(&ISSUE_71.replace("{weld-1: 5%, pack: 95%}", "{cut: 5%, pack: 95%}"));
    assert!(try_load(ISSUE_71).is_err());
}

/// An edge that leaves the loop already is not blamed for it: the edge that keeps
/// the loop closed is, and its fix is no split it already is.
#[test]
fn the_edge_that_keeps_a_loop_closed_is_blamed() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min, variants: {red: 50%, blue: 50%}}\n  \
         - {id: m, type: Machine, cycle_time: 1min}\n  \
         - {id: q, type: Machine, cycle_time: 1min}\n  - {id: a, type: Sink}",
        "  - [source, m, q]\n  \
         - {from: q, split: {m: 5%, a: 95%}, when: \"variant == 'red'\"}\n  \
         - {from: q, to: m}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[2].to");
    assert_eq!(error.kind().example().as_deref(), Some("a"));
    assert_eq!(
        error.kind().found().unwrap(),
        "a loop without an exit: m -> q -> m"
    );
    fixed(&loader, &yaml, &error);
}

/// A first-free edge with two ways back into the loop: the split keeps one, the
/// one with which the loop keeps every rule, and the edge is blamed once.
#[test]
fn an_edge_with_two_ways_back_becomes_a_split_with_one() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: m, type: Machine, cycle_time: 1min}\n  \
         - {id: r, type: Machine, cycle_time: 1min}\n  \
         - {id: c, type: Machine, cycle_time: 1min}\n  \
         - {id: q, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, m, r, c, q]\n  - {from: q, to: [m, r, c, sink]}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[1]");
    assert_eq!(
        error.kind().example().as_deref(),
        Some("{from: q, split: {m: 5%, sink: 95%}}")
    );
    fixed(&loader, &yaml, &error);
}

/// A split that stays in the loop gets a target outside in place of the way back
/// that would leave the loop with a second return target. Here `r` is then entered
/// by nothing, which the model is told next; no loop rule is broken.
#[test]
fn a_split_that_stays_in_the_loop_gets_a_target_outside() {
    let registry = registry();
    let loader = Loader::new(registry.catalog());
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 1min}\n  \
         - {id: m, type: Machine, cycle_time: 1min}\n  \
         - {id: q, type: Machine, cycle_time: 1min}\n  \
         - {id: r, type: Machine, cycle_time: 1min}\n  - {id: sink, type: Sink}",
        "  - [source, m, q]\n  - {from: q, split: {m: 5%, r: 95%}}\n  \
         - {from: r, split: {m: 5%, sink: 95%}}",
    );
    let error = loop_error(&loader, &yaml);
    assert_eq!(error.path().to_string(), "flow[1].split.r");
    assert_eq!(error.kind().example().as_deref(), Some("sink"));
    assert!(
        error
            .kind()
            .allowed()
            .unwrap()
            .contains("so the split from `q` has a target outside the loop"),
        "{error}"
    );
    let left = loader
        .load_str(&with_example(&yaml, &error), Format::Yaml)
        .unwrap_err();
    assert!(!left.iter().any(is_loop_error), "{left}");
}

/// The kind of a loop error, by what it found.
fn kind_of(error: &LoadError) -> &'static str {
    let found = error.kind().found().unwrap_or_default();
    if found.starts_with("a loop without an exit") {
        "no exit"
    } else if found.starts_with("a way back from") {
        "two return targets"
    } else if found.starts_with("new parts entering") || found.starts_with("an edge from") {
        "entered beside"
    } else if found.starts_with("a loop returning to") {
        "return target"
    } else {
        "other"
    }
}

/// The `flow` entry, or component, an error is about: the first two segments of its
/// path.
fn entry_of(error: &LoadError) -> Vec<String> {
    error
        .path()
        .segments()
        .iter()
        .take(2)
        .map(|s| format!("{s:?}"))
        .collect()
}

/// How the gate of [`line`] leaves: 0, a split back; 1, that split behind a `when`
/// and an edge back after it; 2, a first-free edge back and out; 3, an edge back
/// behind a `when` and one out; 4, a split back to two stations.
fn gate_edges(gate: usize, back: usize, kind: u8) -> Vec<String> {
    let g = format!("m{gate}");
    let b = format!("m{back}");
    match kind {
        1 => vec![
            format!("  - {{from: {g}, split: {{{b}: 10%, sink: 90%}}, when: \"priority > 0\"}}"),
            format!("  - {{from: {g}, to: {b}}}"),
        ],
        2 => vec![format!("  - {{from: {g}, to: [{b}, sink]}}")],
        3 => vec![
            format!("  - {{from: {g}, to: {b}, when: \"priority > 0\"}}"),
            format!("  - {{from: {g}, to: sink}}"),
        ],
        4 if gate > 1 => {
            let other = (back + 1) % gate;
            vec![format!(
                "  - {{from: {g}, split: {{{b}: 5%, m{other}: 5%, sink: 90%}}}}"
            )]
        }
        _ => vec![format!("  - {{from: {g}, split: {{{b}: 10%, sink: 90%}}}}")],
    }
}

/// A line of machines `m0`..: each leaves by one first-free edge to later machines
/// or the Sink, but the gate, which goes back to `m<back>` as `kind` says
/// ([`gate_edges`]). `m<back>` may be a Buffer, and a second Source may feed any
/// machine, which can enter the loop beside its return target.
fn line(
    targets: &[u16],
    (gate, back, kind): (usize, usize, u8),
    buffer: bool,
    other: Option<usize>,
) -> String {
    let n = targets.len();
    let mut components = vec!["  - {id: source, type: Source, interarrival: 1min}".to_owned()];
    let mut flow = vec!["  - [source, m0]".to_owned()];
    if let Some(k) = other {
        components.push("  - {id: other, type: Source, interarrival: 1min}".to_owned());
        flow.push(format!("  - [other, m{k}]"));
    }
    let mut leaving: Vec<Vec<String>> = vec![Vec::new(); n];
    let mut entered = vec![false; n];
    entered[0] = true;
    if let Some(k) = other {
        entered[k] = true;
    }
    for (i, mask) in targets.iter().enumerate() {
        if buffer && i == back {
            components.push(format!("  - {{id: m{i}, type: Buffer, capacity: 2 parts}}"));
        } else {
            components.push(format!("  - {{id: m{i}, type: Machine, cycle_time: 1min}}"));
        }
        if i == gate {
            continue;
        }
        for (j, was) in entered.iter_mut().enumerate().skip(i + 1) {
            if mask & (1 << j) != 0 {
                leaving[i].push(format!("m{j}"));
                *was = true;
            }
        }
    }
    let unentered: Vec<String> = (1..n)
        .filter(|j| !entered[*j])
        .map(|j| format!("m{j}"))
        .collect();
    leaving[0].extend(unentered);
    components.push("  - {id: sink, type: Sink}".to_owned());
    for (i, targets) in leaving.iter().enumerate() {
        if i == gate {
            flow.extend(gate_edges(gate, back, kind));
        } else if targets.is_empty() {
            flow.push(format!("  - {{from: m{i}, to: [sink]}}"));
        } else {
            flow.push(format!("  - {{from: m{i}, to: [{}]}}", targets.join(", ")));
        }
    }
    document("1h", &components.join("\n"), &flow.join("\n"))
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        cases: 512,
        rng_seed: proptest::test_runner::RngSeed::Fixed(71),
        ..proptest::prelude::ProptestConfig::default()
    })]

    /// Each loop error's example, unless it says no one change was found, leaves no
    /// error of its kind at its entry; the only error, but a loop without an exit, it
    /// makes the model load. The
    /// gate breaks every loop rule in turn: no exit, two return targets, a Buffer as
    /// return target, and new parts entering beside it.
    #[test]
    fn a_loop_error_is_fixed_by_its_example(
        targets in proptest::collection::vec(0_u16..u16::MAX, 2..7),
        gate in 0_usize..64,
        back in 0_usize..64,
        kind in 0_u8..5,
        buffer in proptest::bool::weighted(0.2),
        other in proptest::option::of(0_usize..64),
    ) {
        // Each index taken into its range: the gate after `m0`, the way back before it.
        let n = targets.len();
        let gate = 1 + gate % (n - 1);
        let back = back % gate;
        let other = other.map(|k| 1 + k % (n - 1));
        let yaml = line(&targets, (gate, back, kind), buffer, other);
        let registry = registry();
        let loader = Loader::new(registry.catalog());
        let Err(errors) = loader.load_str(&yaml, Format::Yaml) else {
            return Ok(());
        };
        for error in errors.iter() {
            proptest::prop_assert!(is_loop_error(error), "{yaml}\n{errors}");
            if error.kind().allowed().unwrap().contains("No one change") {
                continue;
            }
            let after = with_example(&yaml, error);
            match loader.load_str(&after, Format::Yaml) {
                Ok(_) => {}
                Err(left) => {
                    // A loop without an exit hides the loop's other rules until it has
                    // one, so only its fix may bring an error of another kind to light.
                    let alone = errors.len() == 1 && kind_of(error) != "no exit";
                    proptest::prop_assert!(!alone, "{error}\n{after}\n{left}");
                    let same = left.iter().any(|e| {
                        kind_of(e) == kind_of(error) && entry_of(e) == entry_of(error)
                    });
                    proptest::prop_assert!(!same, "{error}\n{after}\n{left}");
                }
            }
        }
    }
}
