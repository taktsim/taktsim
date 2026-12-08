//! Python bindings for taktsim: a thin one-to-one layer over the Rust API
//! (ADR-0005). `validate` and `run` come with the Python bindings, which left
//! v0.1 (the former M12) and are built when early users ask for them (roadmap,
//! "Later tiers").

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use pyo3::prelude::*;

/// The `taktsim` Python module.
#[pymodule]
fn taktsim(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))
}
