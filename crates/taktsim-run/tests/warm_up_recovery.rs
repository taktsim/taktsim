//! Warm-up recovery on a real model (ADR-0026 §7, acceptance criterion A3; ADR-0007):
//! on `benchmarks/models/fill_steady_state.yaml`, whose buffer is full after a known
//! L = 4 h, MSER-5 on the mean WIP of ten replications finds a truncation point in
//! [0.9 L, 2 L] in at least 95 of 100 seeded experiments.
//!
//! The model, the seeds, the count of experiments and the window are fixed in
//! ADR-0026 and never change. A count outside its window is a finding to report, not
//! a reason to change a seed. The runs go through `prepare`, `run_traced` to memory
//! and `detect_warm_up`, so a thousand store directories are not created;
//! `steady_state.rs` requires the store path to state the same warm-up.

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use taktsim_components::{Flow, Registry, RunOptions, standard};
use taktsim_model::{Loader, Model};
use taktsim_run::detect_warm_up;
use taktsim_units::SimDuration;

/// Experiments in the test.
const EXPERIMENTS: u64 = 100;
/// Replications per experiment: the pilot of a steady-state experiment.
const REPLICATIONS: u64 = 10;
/// The end of the transient: the buffer's 120 places fill at one part per two minutes.
const L_MINUTES: u64 = 240;
/// The fewest experiments that must land in the window.
const REQUIRED: usize = 95;

fn model_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/models/fill_steady_state.yaml")
}

#[allow(clippy::unwrap_used)] // Test helper.
fn model(registry: &Registry<Flow>) -> Model {
    Loader::new(registry.catalog())
        .load_file(&model_path())
        .unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn trace(registry: &Registry<Flow>, model: &Model, seed: u64) -> Vec<u8> {
    registry
        .prepare(model, RunOptions::new().seed(seed))
        .unwrap()
        .run_traced(Vec::new())
        .unwrap()
        .0
}

fn minutes(n: u64) -> SimDuration {
    SimDuration::from_nanos(n * 60_000_000_000)
}

/// The detected warm-up of experiment `i`, over seeds `10·i + 1` to `10·i + 10`.
#[allow(clippy::unwrap_used)] // Test helper.
fn detected(registry: &Registry<Flow>, model: &Model, i: u64, replications: u64) -> SimDuration {
    let traces: Vec<Vec<u8>> = (1..=replications)
        .map(|j| trace(registry, model, REPLICATIONS * i + j))
        .collect();
    let warm_up = detect_warm_up(registry, model, traces.iter().map(Vec::as_slice)).unwrap();
    let mser5 = warm_up.mser5.unwrap();
    assert_eq!(mser5.replications, u32::try_from(replications).unwrap());
    assert_eq!(mser5.at_search_limit, Some(false), "experiment {i}");
    warm_up.length
}

#[test]
fn a3_mser5_recovers_the_end_of_a_known_transient() {
    let registry = standard().unwrap();
    let model = model(&registry);
    let lengths: Vec<SimDuration> = (0..EXPERIMENTS)
        .into_par_iter()
        .map(|i| detected(&registry, &model, i, REPLICATIONS))
        .collect();
    let (low, high) = (minutes(L_MINUTES * 9 / 10), minutes(2 * L_MINUTES));
    let inside = lengths
        .iter()
        .filter(|length| (low..=high).contains(*length))
        .count();
    let mut sorted = lengths.clone();
    sorted.sort_unstable();
    eprintln!(
        "A3: {inside} of {EXPERIMENTS} in [{low}, {high}]; min {}, median {}, max {}",
        sorted[0],
        sorted[sorted.len() / 2],
        sorted[sorted.len() - 1]
    );
    assert!(inside >= REQUIRED, "{inside} of {EXPERIMENTS}: {lengths:?}");
}
