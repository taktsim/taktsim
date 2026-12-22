//! `stop_share` and the states of a paced line on whole runs (ADR-0057 §5, §6): one line
//! with constant times, counted by hand.

mod support;

use support::{TempDir, run_text};
use taktsim_model::Format;
use taktsim_run::text::{Detail, run as text_of, what_if as text_of_what_if};
use taktsim_run::{
    ModelSource, RunRequest, RunResponse, Store, StoredId, WhatIfRequest, parse_what_if_args,
    render, what_if,
};

/// The line moves at 60, 130 and 210 s: b, with 70 s, holds it from 120 to 130 and from 190
/// to 200, and c, with 80 s, from 190 to 210. In 250 s it is stopped for 30, by b for 20 and
/// by c for 20.
const LINE: &str = "\
format: \"1.0\"
model: {name: paced}
experiment: {type: terminating, horizon: 250s, precision: {\"stop_share(final)\": 5%}}
components:
  - {id: source, type: Source}
  - {id: a, type: Machine, cycle_time: 50s}
  - {id: b, type: Machine, cycle_time: 70s}
  - {id: c, type: Machine, cycle_time: 80s}
  - {id: final, type: Line, stations: [a, b, c], takt: 60s}
  - {id: sink, type: Sink}
flow:
  - [source, a, b, c, sink]
";

#[allow(clippy::unwrap_used)] // Test helper.
fn stored(yaml: &str, store: &Store) -> RunResponse {
    run_text(yaml, &RunRequest::new(), store).unwrap()
}

#[test]
fn stop_share_has_a_total_and_a_row_per_station() {
    let dir = TempDir::new();
    let response = stored(LINE, &dir.store());
    let row = |name: &str, key: &str| -> Vec<(Option<String>, f64, bool)> {
        let metrics = &response.result.metrics;
        let metric = metrics.iter().find(|m| m.name == name).unwrap();
        let rows = metric.values.iter().map(|v| {
            let labels = v.labels.as_ref();
            assert!(labels.is_none_or(|l| l["resource"] == "final"));
            (
                labels.map(|l| l[key].clone()),
                v.value.as_f64().unwrap(),
                v.accuracy[0].target.is_some(),
            )
        });
        rows.collect()
    };
    let named = |name: &str| Some(name.to_owned());
    assert_eq!(
        row("stop_share(final)", "station"),
        [
            (None, 30.0 / 250.0, true),
            (named("a"), 0.0, false),
            (named("b"), 20.0 / 250.0, false),
            (named("c"), 20.0 / 250.0, false),
        ]
    );
    assert_eq!(
        row("state_shares(final)", "state"),
        [
            (named("running"), 220.0 / 250.0, false),
            (named("overrun"), 30.0 / 250.0, false),
            (named("blocked"), 0.0, false),
            (named("empty"), 0.0, false),
            (named("down"), 0.0, false),
        ]
    );

    let registry = taktsim_components::standard().unwrap();
    let text = text_of(&response, &registry, Detail::Plain);
    for line in [
        "Line stopped               final 12 % of planned time: b 8 % · c 8 %",
        "final  running 88 % · waiting for a late station 12 %",
        "a      working 76 % · waiting for the line to move 24 %",
    ] {
        assert!(text.lines().any(|l| l.trim() == line), "{line}\n{text}");
    }
}

/// Without `--metric` a what-if judges the total, and a station's row on request.
#[test]
fn a_what_if_judges_the_total() {
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let ids = [LINE.to_owned(), LINE.replace("80s", "60s")].map(|yaml| {
        let run = stored(&yaml, &store).result.runs[0].run_id.clone();
        StoredId::Run(run.unwrap())
    });
    let ask = |metrics: &[&str]| {
        let (metrics, targets) = parse_what_if_args::<&str, &str>(metrics, &[]).unwrap();
        let request = WhatIfRequest {
            base: &ids[0],
            other: Some(&ids[1]),
            metrics: &metrics,
            targets: &targets,
        };
        what_if(&registry, &store, &request).unwrap()
    };
    let shares: Vec<_> = ask(&[]).result.values;
    let shares: Vec<_> = shares
        .iter()
        .filter(|v| v.metric.starts_with("stop_share"))
        .collect();
    assert_eq!(shares.len(), 1);
    assert!(shares[0].labels.0.is_empty());
    let text = text_of_what_if(&ask(&["stop_share(final)[station=c]"]), Detail::Plain);
    assert!(text.contains("line stopped by c"), "{text}");
}

/// A Line stands beside the flow, and each of its stations names it.
#[test]
fn a_diagram_shows_the_line_and_its_stations() {
    let registry = taktsim_components::standard().unwrap();
    let text = render(&registry, ModelSource::Text(LINE, Format::Yaml))
        .unwrap()
        .text;
    for line in [
        "c1[\"a<br/>Machine<br/>cycle_time: 50s<br/>line: final\"]",
        "c4{{\"final<br/>Line<br/>stations: [a, b, c]<br/>takt: 1min\"}}",
    ] {
        assert!(text.contains(line), "{text}");
    }
    assert!(!text.contains("-.->"), "{text}");
}
