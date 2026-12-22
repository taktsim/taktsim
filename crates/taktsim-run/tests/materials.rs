//! The results of a model with materials (ADR-0054 §7) on whole runs with constant times,
//! counted by hand in the comment by each test; what `compare` accepts; and what a person
//! reads.

mod support;

use support::{TempDir, run_text};
use taktsim_model::Format;
use taktsim_run::{
    Budget, CompareRequest, Failure, Metric, ModelSource, ObservationSource, ResultDocument,
    RunRequest, StoredId, compare, render,
};

/// A frame, on demand, and two bolts, one every 10 s, make a vehicle in 15 s. The start
/// is at the second bolt: 20, 40 … 600 s, 30 in all, and 29 are delivered, 15 s later.
const LINE: &str = r#"
format: "1.0"
model: {name: line}
experiment: {type: terminating, horizon: 10min, start: "2026-03-02T06:00:00Z"}
materials:
  - {id: frame, unit: parts}
  - {id: bolt, unit: parts}
products:
  - id: vehicle
    bom:
      - {material: frame, qty: 1 parts}
      - {material: bolt, qty: 2 parts}
components:
  - {id: frames, type: Source, material: frame}
  - {id: bolts, type: Source, material: bolt, interarrival: 10s}
  - {id: spare, type: Source, material: bolt, interarrival: 1min}
  - {id: asm, type: Assembly, produces: vehicle, cycle_time: 15s}
  - {id: sink, type: Sink}
flow:
  - [frames, asm, sink]
  - [bolts, asm]
  - [spare, sink]
"#;

#[allow(clippy::unwrap_used)] // Test helper.
fn result(model: &str) -> ResultDocument {
    let dir = TempDir::new();
    run_text(model, &RunRequest::new(), &dir.store())
        .unwrap()
        .result
}

/// The rows of `name`: each one's label, or `""` for the total, and value.
#[allow(clippy::unwrap_used)] // Test helper.
fn rows(result: &ResultDocument, name: &str) -> Vec<(String, f64)> {
    let metric: &Metric = result.metrics.iter().find(|m| m.name == name).unwrap();
    metric
        .values
        .iter()
        .map(|v| {
            let labels = v.labels.iter().flatten();
            let labels: Vec<String> = labels.map(|(k, v)| format!("{k}={v}")).collect();
            (labels.join(","), v.value.as_f64().unwrap())
        })
        .collect()
}

fn assert_rows(result: &ResultDocument, name: &str, expected: &[(&str, f64)]) {
    let found = rows(result, name);
    let same = found.len() == expected.len()
        && found
            .iter()
            .zip(expected)
            .all(|((a, x), (b, y))| a == b && (x - y).abs() < 1e-9);
    assert!(same, "{name}: {found:?}, expected {expected:?}");
}

/// Bolts: the first of each pair waits 10 s, so half a bolt on average. Frames: one
/// always waits. Vehicles: 29 of 15 s in 600 s.
#[test]
fn a_row_per_material() {
    let r = result(LINE);
    assert_rows(
        &r,
        "consumed(asm)",
        &[
            ("", 90.0),
            ("material=bolt", 60.0),
            ("material=frame", 30.0),
        ],
    );
    let vehicles = 29.0 * 15.0 / 600.0;
    let levels = [
        ("", 1.5 + vehicles),
        ("material=bolt", 0.5),
        ("material=frame", 1.0),
        ("material=vehicle", vehicles),
    ];
    assert_rows(&r, "wip(asm)", &levels);
    // A spare bolt is delivered the instant it is created.
    assert_rows(&r, "wip()", &levels);
    // Bolts and vehicles can reach the Sink, frames cannot.
    assert_rows(
        &r,
        "throughput(sink)",
        &[
            ("", 39.0 / 600.0),
            ("material=bolt", 10.0 / 600.0),
            ("material=vehicle", 29.0 / 600.0),
        ],
    );
    assert_rows(&r, "utilization(asm)", &[("", vehicles)]);
}

/// A vehicle has been in the system since its frame was released: 20 s as a frame, but
/// for the first, and 15 s in the cycle.
#[test]
fn a_products_lead_time_starts_with_its_main_part() {
    let alone = LINE
        .replace(
            "  - {id: spare, type: Source, material: bolt, interarrival: 1min}\n",
            "",
        )
        .replace("  - [spare, sink]\n", "");
    let r = result(&alone);
    let times = rows(&r, "lead_time(sink)");
    for statistic in ["mean", "min", "max"] {
        let wanted = format!("statistic={statistic}");
        let (_, value) = times.iter().find(|(label, _)| *label == wanted).unwrap();
        assert!((value - 35.0).abs() < 1e-9, "{times:?}");
    }
    // One material reaches this Sink: no row beside the total.
    assert_rows(&r, "throughput(sink)", &[("", 29.0 / 600.0)]);
}

/// After a warm-up of 5 min, `consumed` still counts the whole run and the levels the
/// window alone; over several seeds each row has its own interval.
#[test]
fn windows_and_experiments_have_the_same_rows() {
    let steady = LINE.replace(
        "type: terminating, horizon: 10min",
        "type: steady_state, warm_up: 5min, horizon: 10min",
    );
    let r = result(&steady);
    assert_eq!(rows(&r, "consumed(asm)").len(), 3);
    let levels = rows(&r, "wip(asm)");
    assert!((levels[1].1 - 0.5).abs() < 1e-9, "{levels:?}");
    let random = LINE.replace(
        "interarrival: 10s",
        "interarrival: {dist: exponential, mean: 10s}",
    );
    let dir = TempDir::new();
    let request = RunRequest {
        seeds: &[1, 2, 3],
        ..RunRequest::new()
    };
    let r = run_text(&random, &request, &dir.store()).unwrap().result;
    for (metric, count) in [
        ("consumed(asm)", 3),
        ("wip()", 4),
        ("wip(asm)", 4),
        ("throughput(sink)", 3),
    ] {
        let found = rows(&r, metric);
        assert_eq!(found.len(), count, "{metric}: {found:?}");
        let parts: f64 = found[1..].iter().map(|(_, value)| value).sum();
        assert!((found[0].1 - parts).abs() < 1e-9, "{metric}: {found:?}");
    }
}

/// A precision covers the total alone, so a rare material does not decide how many runs
/// are enough.
#[test]
fn a_row_per_material_is_no_target() {
    let model = LINE
        .replace("interarrival: 10s", "interarrival: {dist: exponential, mean: 10s}")
        .replace(
            "start: \"2026-03-02T06:00:00Z\"}",
            "start: \"2026-03-02T06:00:00Z\", precision: {\"wip(asm)\": 50%, \"throughput(sink)\": 50%}}",
        );
    let dir = TempDir::new();
    let request = RunRequest {
        seeds: &[1],
        budget: Budget {
            max_runs: std::num::NonZeroU32::new(100),
            max_seconds: std::num::NonZeroU64::new(60),
        },
        ..RunRequest::new()
    };
    let r = run_text(&model, &request, &dir.store()).unwrap().result;
    for name in ["wip(asm)", "throughput(sink)"] {
        let metric = r.metrics.iter().find(|m| m.name == name).unwrap();
        for value in &metric.values {
            let target = value.accuracy.iter().any(|a| a.target.is_some());
            assert_eq!(target, value.labels.is_none(), "{name}: {value:?}");
        }
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn compared(model: &str, metrics: &[&str]) -> Result<taktsim_run::ComparisonDocument, Failure> {
    use std::fmt::Write as _;
    let dir = TempDir::new();
    let store = dir.store();
    let run = run_text(model, &RunRequest::new(), &store).unwrap().result;
    let id = StoredId::Run(run.runs[0].run_id.clone().unwrap());
    let mut checks = "format: taktsim-checks/1\nchecks:\n".to_owned();
    for metric in metrics {
        writeln!(
            checks,
            "  - {{metric: \"{metric}\", data: {{entity: Dock, signal: bolts, kind: events}}, threshold: {{relative: 5%}}}}"
        )
        .unwrap();
    }
    compare(
        &taktsim_components::standard().unwrap(),
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(
                "timestamp,entity,signal,value,unit\n\
                 2026-03-02T06:00:00Z,Dock,bolts,0,parts\n\
                 2026-03-02T06:05:00Z,Dock,bolts,5,parts\n\
                 2026-03-02T06:10:00Z,Dock,bolts,5,parts\n",
            ),
            checks: ModelSource::Text(&checks, Format::Yaml),
        },
    )
    .map(|response| response.result)
}

#[test]
fn compare_reads_the_row_of_a_material() {
    let document = compared(
        LINE,
        &["throughput(sink)[material=bolt]", "throughput(sink)"],
    )
    .unwrap();
    let [bolts, total] = &document.checks[..] else {
        panic!("{document:?}");
    };
    assert_eq!(bolts.metric, "throughput(sink)");
    assert_eq!(bolts.row.label.as_deref(), Some("material=bolt"));
    assert_eq!(total.row.label, None);
    let value = |side: &taktsim_run::SideEntry| side.values[0].unwrap();
    assert!((value(&bolts.simulated) - 10.0 / 600.0).abs() < 1e-12);
    assert!((value(&bolts.measured) - 10.0 / 600.0).abs() < 1e-12);
    assert!((value(&total.simulated) - 39.0 / 600.0).abs() < 1e-12);
    let text = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Plain);
    assert!(text.contains("arts per hour [material=bolt]"), "{text}");
}

#[test]
fn compare_refuses_a_row_that_is_not_there() {
    let alone = LINE
        .replace("  - [spare, sink]\n", "  - [spare, other]\n")
        .replace(
            "  - {id: sink, type: Sink}\n",
            "  - {id: sink, type: Sink}\n  - {id: other, type: Sink}\n",
        );
    for (model, metric, found, allowed, example) in [
        (
            LINE,
            "throughput(sink)[material=frame]",
            "[material=frame]",
            "a material that can reach `sink`: bolt, vehicle",
            "throughput(sink)[material=bolt]",
        ),
        (
            LINE,
            "throughput(sink)[variant=light]",
            "[variant=light]",
            "one label, `material`: `[material=bolt]`",
            "throughput(sink)[material=bolt]",
        ),
        (
            alone.as_str(),
            "throughput(sink)[material=vehicle]",
            "[material=vehicle]",
            "no label: `throughput(sink)` has one row",
            "throughput(sink)",
        ),
    ] {
        let failure = compared(model, &[metric]).unwrap_err();
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "checks.not_allowed", "{line:?}");
        assert_eq!(line.path.as_deref(), Some("checks[0].metric"));
        assert_eq!(line.found.as_deref(), Some(found));
        assert_eq!(line.allowed.as_deref(), Some(allowed));
        assert!(
            line.example.as_deref().unwrap().contains(example),
            "{line:?}"
        );
        // The example is one it takes.
        compared(model, &[example]).unwrap();
    }
    let twice = ["throughput(sink)[material=bolt]"; 2];
    let failure = compared(LINE, &twice).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "checks.duplicate");
}

#[test]
fn a_person_reads_the_parts_used_and_a_diagram_shows_the_product() {
    let dir = TempDir::new();
    let response = run_text(LINE, &RunRequest::new(), &dir.store()).unwrap();
    let registry = taktsim_components::standard().unwrap();
    let text = taktsim_run::text::run(&response, &registry, taktsim_run::text::Detail::Plain);
    assert!(text.contains("asm 90 parts: bolt 60 · frame 30"), "{text}");
    let diagram = render(&registry, ModelSource::Text(LINE, Format::Yaml)).unwrap();
    let diagram = diagram.to_text();
    assert!(
        diagram.contains("asm<br/>Assembly<br/>produces: vehicle"),
        "{diagram}"
    );
    assert!(diagram.contains("material: bolt"), "{diagram}");
}

/// Panels on demand, cut in 20 s into two boards and a frame. The sander takes 5 s a board,
/// so the second board leaves the cut 5 s after the first, and a panel is cut every 25 s:
/// from 0, 25 … 575 s, 24 in 10 min.
const CUT: &str = r#"
format: "1.0"
model: {name: cut, seed: 1}
experiment: {type: terminating, horizon: 10min}
materials:
  - {id: panel, unit: parts}
  - {id: board, unit: parts}
  - {id: frame, unit: parts}
components:
  - {id: panels, type: Source, material: panel}
  - id: cut
    type: Split
    takes: panel
    gives: [{material: board, qty: 2 parts}, {material: frame, qty: 1 parts}]
    cycle_time: 20s
  - {id: sand, type: Machine, cycle_time: 5s}
  - {id: boards, type: Sink}
  - {id: frames, type: Sink}
flow:
  - [panels, cut]
  - {from: cut, when: "material == 'frame'", to: frames}
  - {from: cut, to: sand}
  - [sand, boards]
"#;

/// Of the last boards one is delivered at 600 s and one is still sanded. A board or a
/// frame has been in the system since its panel was released.
#[test]
fn a_row_per_material_a_split_gives() {
    let r = result(CUT);
    assert_rows(
        &r,
        "created(cut)",
        &[
            ("", 72.0),
            ("material=board", 48.0),
            ("material=frame", 24.0),
        ],
    );
    assert_rows(&r, "consumed(cut)", &[("", 24.0)]);
    let (panels, boards) = (24.0 * 20.0 / 600.0, 24.0 * 5.0 / 600.0);
    assert_rows(
        &r,
        "wip(cut)",
        &[
            ("", panels + boards),
            ("material=board", boards),
            ("material=frame", 0.0),
            ("material=panel", panels),
        ],
    );
    assert_rows(&r, "utilization(cut)", &[("", panels)]);
    assert_rows(&r, "throughput(boards)", &[("", 47.0 / 600.0)]);
    assert_rows(&r, "throughput(frames)", &[("", 24.0 / 600.0)]);
    let row = |name: &str, statistic: &str| {
        let wanted = format!("statistic={statistic}");
        let rows = rows(&r, name).into_iter();
        rows.filter(|(label, _)| *label == wanted)
            .map(|(_, value)| value)
            .sum::<f64>()
    };
    for statistic in ["min", "mean", "max"] {
        assert!((row("lead_time(frames)", statistic) - 20.0).abs() < 1e-9);
    }
    assert!((row("lead_time(boards)", "min") - 25.0).abs() < 1e-9);
    assert!((row("lead_time(boards)", "max") - 30.0).abs() < 1e-9);
}

/// What an inspection finds in a board counts against the sander, not against the cut or
/// the wash before it: their unit was good once it was taken apart (ADR-0055 §6).
#[test]
fn a_cycle_before_a_split_is_good_once_the_unit_is_taken_apart() {
    let model = CUT
        .replace(
            "  - {id: boards, type: Sink}\n",
            "  - {id: wash, type: Machine, cycle_time: 1s}\n  \
             - {id: check, type: Inspection, inspection_time: 1s, scrap_rate: 50%}\n  \
             - {id: boards, type: Sink}\n",
        )
        .replace("[panels, cut]", "[panels, wash, cut]")
        .replace("[sand, boards]", "[sand, check, boards]");
    let r = result(&model);
    let quality = |id: &str| {
        rows(&r, &format!("oee({id})"))
            .into_iter()
            .find(|(label, _)| label.split(',').any(|l| l == "factor=quality"))
            .unwrap()
            .1
    };
    assert!((quality("wash") - 1.0).abs() < 1e-12);
    assert!((quality("cut") - 1.0).abs() < 1e-12);
    assert!(quality("sand") < 0.8);
}

#[test]
fn a_person_reads_what_a_split_gave() {
    let dir = TempDir::new();
    let response = run_text(CUT, &RunRequest::new(), &dir.store()).unwrap();
    let registry = taktsim_components::standard().unwrap();
    let text = taktsim_run::text::run(&response, &registry, taktsim_run::text::Detail::Plain);
    assert!(
        text.contains("Taken apart") && text.contains("cut 24 parts into board 48 · frame 24"),
        "{text}"
    );
    let diagram = render(&registry, ModelSource::Text(CUT, Format::Yaml)).unwrap();
    let diagram = diagram.to_text();
    assert!(
        diagram.contains("cut<br/>Split<br/>takes: panel"),
        "{diagram}"
    );
}
