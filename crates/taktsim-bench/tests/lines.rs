//! The lines of the release measurements (ADR-0031): the committed reference
//! line and the big line of the Try it pages are what the generator writes, the
//! 1,000-component model really has 1,000 components, and the text never depends
//! on anything but its inputs.

use std::path::Path;

use taktsim_bench::lines::{self, LARGE_COMPONENTS, LineLengthError, REFERENCE_COMPONENTS};
use taktsim_units::SimDuration;

#[allow(clippy::unwrap_used)] // Test helper.
fn hours(h: u64) -> SimDuration {
    SimDuration::from_secs(h * 3600).unwrap()
}

/// A model file under `benchmarks/`, without its leading comment.
#[allow(clippy::unwrap_used)] // Test helper.
fn committed(folders_and_file: &[&str]) -> String {
    let path = ["..", "..", "benchmarks"]
        .iter()
        .chain(folders_and_file)
        .fold(
            Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf(),
            |p, q| p.join(q),
        );
    let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let mut kept = String::new();
    for line in text.lines().skip_while(|l| l.starts_with('#')) {
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

#[test]
fn the_committed_reference_line_is_the_generated_one() {
    let generated = lines::line(REFERENCE_COMPONENTS, hours(8)).unwrap();
    assert_eq!(committed(&["models", "line_20.yaml"]), generated);
    let model = lines::load(&generated).unwrap();
    assert_eq!(model.document().components().len(), 20);
    assert_eq!(
        model.document().experiment().horizon().as_nanos(),
        8 * 3600 * 1_000_000_000
    );
}

/// Issue #173: a reader of the Try it pages downloads this file instead of generating it.
#[test]
fn the_big_line_of_the_try_it_pages_is_the_generated_one() {
    let generated = lines::line(LARGE_COMPONENTS, hours(50)).unwrap();
    // Not `assert_eq!`: a failure would print both 98 KB texts.
    assert!(
        committed(&["try-it", "big-line", "big.yaml"]) == generated,
        "benchmarks/try-it/big-line/big.yaml is not what `lines::line` writes for {LARGE_COMPONENTS} components over 50 h"
    );
}

#[test]
fn the_large_line_has_1000_components_of_the_right_kinds() {
    let text = lines::line(LARGE_COMPONENTS, hours(50)).unwrap();
    let model = lines::load(&text).unwrap();
    let components = model.document().components();
    assert_eq!(components.len(), 1_000);
    let count = |kind: &str| components.iter().filter(|c| c.type_name() == kind).count();
    assert_eq!(
        (
            count("Source"),
            count("Buffer"),
            count("Machine"),
            count("Sink")
        ),
        (1, 499, 499, 1)
    );
    // Every third of the 499 machines fails now and then.
    assert_eq!(text.matches("mtbf:").count(), 166);
    // One flow through every component, in order.
    let flow = text.split("flow:\n").nth(1).unwrap();
    assert_eq!(flow.matches(", ").count(), 999);
}

#[test]
fn a_line_is_the_same_text_every_time() {
    assert_eq!(
        lines::line(LARGE_COMPONENTS, hours(50)),
        lines::line(LARGE_COMPONENTS, hours(50))
    );
}

#[test]
fn the_shortest_line_has_four_components() {
    let text = lines::line(4, hours(1)).unwrap();
    assert_eq!(lines::load(&text).unwrap().document().components().len(), 4);
    assert!(text.ends_with("flow:\n  - [source, buffer-1, machine-1, sink]\n"));
}

#[test]
fn odd_and_short_lengths_are_refused() {
    for found in [0, 1, 2, 3, 5, 21, 999] {
        assert_eq!(
            lines::line(found, hours(1)),
            Err(LineLengthError { found }),
            "{found}"
        );
    }
}

#[test]
fn the_cycle_times_stay_between_38_and_44_seconds() {
    let text = lines::line(LARGE_COMPONENTS, hours(1)).unwrap();
    for mean in 38..=44 {
        assert!(text.contains(&format!("mean: {mean}s, sigma")), "{mean}");
    }
    for mean in [37, 45] {
        assert!(!text.contains(&format!("mean: {mean}s, sigma")), "{mean}");
    }
}
