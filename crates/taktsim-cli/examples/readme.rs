//! The README's example from Rust: check the model, then run it, as
//! `taktsim validate` and `taktsim run` do.

use std::io::Write;
use std::path::PathBuf;

use taktsim_run::{ModelSource, RunRequest, Store, run, validate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("line-a.yaml"), PathBuf::from);
    let registry = taktsim_components::standard()?;
    let model = ModelSource::Path(&path);

    // Mistakes come back as data: the field, what was found, and the fix.
    let report = validate(&registry, model);
    if !report.valid {
        return Err(report.to_text().into());
    }

    // One run, kept in the nearest `.taktsim/` store, as the CLI keeps it.
    let store = Store::discover(&std::env::current_dir()?)?;
    let response = run(&registry, model, &RunRequest::new(), &store)?;

    // What the model's `observe:` list asks for.
    let mut out = std::io::stdout().lock();
    for metric in &response.result.metrics {
        if metric.observables.is_empty() {
            continue;
        }
        for value in &metric.values {
            let number = value.value.as_f64().unwrap_or(f64::NAN);
            writeln!(out, "{}: {number:.4} {}", metric.name, metric.unit)?;
        }
    }
    Ok(())
}
