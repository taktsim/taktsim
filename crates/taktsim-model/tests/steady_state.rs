//! Steady-state experiments in the model (ADR-0026 §1, §6): the warm-up rule is
//! read, normalized and hashed, and the rules between it, the type and the horizon
//! hold for a horizon given later too. The malformed spellings are in the corpus
//! (`data/malformed/experiment-warm-up-*.yaml`, `experiment-steady-state.yaml`).

mod support;

use support::catalog;
use taktsim_model::{Format, LoadErrorKind, Loader, Model, WarmUp};

fn model(experiment: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {experiment}\n\
         components: [{{id: source, type: Source, interarrival: 1min}}, {{id: cut, type: Machine, cycle_time: 42s}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, cut, sink]]\n"
    )
}

#[allow(clippy::unwrap_used)] // Test helper: the text is a valid model.
fn load(experiment: &str) -> Model {
    Loader::new(&catalog())
        .load_str(&model(experiment), Format::Yaml)
        .unwrap()
}

#[test]
fn both_rules_load_and_normalize() {
    let fixed = load("{type: steady_state, horizon: 8h, warm_up: 90min}");
    assert_eq!(
        fixed.document().experiment().warm_up(),
        Some(WarmUp::Fixed("1.5h".parse().unwrap()))
    );
    assert!(
        fixed
            .canonical_json()
            .contains(r#""experiment":{"horizon":"8h","type":"steady_state","warm_up":"90min"}"#),
        "{}",
        fixed.canonical_json()
    );
    let detected = load("{type: steady_state, horizon: 8h, warm_up: {detect: mser5}}");
    assert_eq!(
        detected.document().experiment().warm_up(),
        Some(WarmUp::Mser5)
    );
    assert!(
        detected
            .canonical_json()
            .contains(r#""warm_up":{"detect":"mser5"}"#),
        "{}",
        detected.canonical_json()
    );
    // A zero warm-up is a stated rule: the model starts in its steady state.
    let zero = load("{type: steady_state, horizon: 8h, warm_up: 0s}");
    assert_eq!(
        zero.document().experiment().warm_up(),
        Some(WarmUp::Fixed("0s".parse().unwrap()))
    );
    let terminating = load("{type: terminating, horizon: 8h}");
    assert_eq!(terminating.document().experiment().warm_up(), None);
}

/// The rule is part of how the model is run, so of the model hash, and not of the
/// system it describes (ADR-0020 §8).
#[test]
fn the_rule_is_in_the_model_hash_and_not_the_system_hash() {
    let models = [
        load("{type: terminating, horizon: 8h}"),
        load("{type: steady_state, horizon: 8h, warm_up: 0s}"),
        load("{type: steady_state, horizon: 8h, warm_up: 1h}"),
        load("{type: steady_state, horizon: 8h, warm_up: {detect: mser5}}"),
    ];
    for (i, a) in models.iter().enumerate() {
        for b in &models[i + 1..] {
            assert_ne!(a.hash(), b.hash());
            assert_eq!(a.system_hash(), b.system_hash());
        }
    }
}

#[test]
fn another_horizon_keeps_the_rules() {
    let fixed = load("{type: steady_state, horizon: 8h, warm_up: 2h}");
    assert!(fixed.with_horizon("3h".parse().unwrap()).is_ok());
    let errors = fixed.with_horizon("2h".parse().unwrap()).unwrap_err();
    let error = errors.first();
    assert_eq!(error.path().to_string(), "experiment.horizon");
    assert!(matches!(error.kind(), LoadErrorKind::NotAllowed { .. }));
    assert_eq!(error.kind().found().as_deref(), Some("2h"));
    assert_eq!(
        error.kind().allowed().as_deref(),
        Some("a horizon longer than the warm-up, 2h")
    );
    assert_eq!(error.kind().example().as_deref(), Some("4h"));

    let detected = load("{type: steady_state, horizon: 8h, warm_up: {detect: mser5}}");
    assert!(detected.with_horizon("0.001ms".parse().unwrap()).is_ok());
    let errors = detected
        .with_horizon("0.0005ms".parse().unwrap())
        .unwrap_err();
    assert_eq!(errors.first().path().to_string(), "experiment.horizon");
}

#[test]
fn errors_say_what_to_write() {
    let catalog = catalog();
    let loader = Loader::new(&catalog);
    let refused = |experiment: &str| {
        let errors = loader
            .load_str(&model(experiment), Format::Yaml)
            .unwrap_err();
        let error = errors.first().clone();
        (
            error.path().to_string(),
            error.kind().to_string(),
            error.kind().example(),
        )
    };
    let (path, message, example) = refused("{type: steady_state, horizon: 8h}");
    assert_eq!(path, "experiment.warm_up");
    assert!(message.contains("`warm_up: {detect: mser5}`"), "{message}");
    assert_eq!(example.as_deref(), Some("warm_up: {detect: mser5}"));

    let (path, message, example) = refused("{type: steady_state, horizon: 8h, warm_up: 9h}");
    assert_eq!(path, "experiment.warm_up");
    assert_eq!(
        message,
        "a warm-up of 9h in a horizon of 8h is not allowed; allowed: a warm-up shorter than \
         the horizon, 8h"
    );
    assert_eq!(example.as_deref(), Some("48min"));

    let (path, _, example) = refused("{type: terminating, horizon: 8h, warm_up: 1h}");
    assert_eq!(path, "experiment.warm_up");
    assert_eq!(example.as_deref(), Some("type: steady_state"));
}
