//! What the fuzz targets check (spec §7 Layer 2): random model files never
//! crash the loader or the engine; they are rejected at load, or their run
//! ends or aborts with a report. A panic here is a finding, and so is an
//! input that exceeds libFuzzer's limits on time or memory.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::sync::LazyLock;

use taktsim_components::{Flow, Registry, RunFailure, RunOptions};
use taktsim_core::{NoTrace, RunError};
use taktsim_model::{Format, LoadErrors, Loader, Model, expr};

/// The events a run may process: enough for every component of a small line to
/// act many times, few enough for hundreds of runs a second.
const MAX_EVENTS: u64 = 5_000;

static REGISTRY: LazyLock<Registry<Flow>> =
    LazyLock::new(|| taktsim_components::standard().expect("the standard catalog is valid"));

fn load(text: &str, format: Format) -> Result<Model, LoadErrors> {
    Loader::new(REGISTRY.catalog()).load_str(text, format)
}

/// Any bytes as a model file, read as YAML and as JSON: it loads, or every
/// error can be written out in full: its place, what was found, what is allowed
/// and the example or fix, which the loader has tried. A model that loads has a
/// canonical form that loads to the same hash (ADR-0002).
///
/// Bytes that are not UTF-8 are refused before the parser, by
/// `Loader::load_file`; they are skipped here.
///
/// # Panics
///
/// On a finding.
pub fn loader(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for format in [Format::Yaml, Format::Json] {
        match load(text, format) {
            Ok(model) => {
                let again = load(model.canonical_json(), Format::Json)
                    .expect("the canonical form of a model that loads also loads");
                assert_eq!(again.hash(), model.hash(), "the canonical form's hash");
            }
            Err(errors) => {
                for error in errors.iter() {
                    let kind = error.kind();
                    let _ = (
                        error.to_string(),
                        error.path().pointer(),
                        kind.found(),
                        kind.allowed(),
                        kind.example(),
                        error.example(),
                        error.fix(),
                    );
                }
            }
        }
    }
}

/// Any text as an expression (ADR-0009, ADR-0015 §7): it parses, and what it
/// prints parses back to the same text, or the error can be written out.
///
/// # Panics
///
/// On a finding.
pub fn expression(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    match expr::parse(text) {
        Ok(parsed) => {
            let printed = parsed.to_string();
            let again = expr::parse(&printed).expect("a printed expression parses");
            assert_eq!(again.to_string(), printed, "printing parses back");
        }
        Err(error) => {
            let _ = error.to_string();
        }
    }
}

/// Any model that loads, run with every runtime check on and a limit on
/// events: it is built, and its run ends, stops at a documented limit
/// (ADR-0022 §6, ADR-0028) or aborts with an invariant report.
///
/// # Panics
///
/// On a finding, such as a model that loads but cannot be built.
pub fn engine(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(model) = load(text, Format::Yaml) else {
        return;
    };
    let failure = REGISTRY
        .prepare(&model, RunOptions::new().seed(1).max_events(MAX_EVENTS))
        .expect("a model that loads can be built")
        .run(&mut NoTrace);
    match failure {
        Ok(_) | Err(RunFailure::ClockStopped { .. } | RunFailure::TooManyItems { .. }) => {}
        Err(RunFailure::Run(error))
            if matches!(
                *error,
                RunError::Invariant { .. } | RunError::Conservation { .. }
            ) => {}
        Err(other) => panic!("a run that neither ended nor gave an invariant report: {other}"),
    }
}
