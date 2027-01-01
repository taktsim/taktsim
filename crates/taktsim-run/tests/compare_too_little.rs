//! ADR-0052 §2, C15: data files cut after some hours, and complete ones, of a busy line
//! and of a slow one. A file cut in the middle of a shift never makes `compare` refuse
//! a correct model more often than was measured when the two rules for too little data
//! were chosen (PR #193, from the same seeds), a wrong model is still found from whole
//! shifts, and the text says of every value what the JSON says.

mod support;

use support::TempDir;
use support::observations::{TRY_IT, observations_csv};
use taktsim_components::{Flow, Registry};
use taktsim_model::Format;
use taktsim_run::text::words::Verdict;
use taktsim_run::text::{Detail, comparison};
use taktsim_run::{
    CompareRequest, ComparisonDocument, ModelSource, ObservationSource, RunId, RunRequest, Store,
    StoredId, compare, run,
};
use taktsim_units::SimDuration;
use taktsim_units::instant::{SourceOffset, Timestamp, UtcOffset};

/// The line of the Try it page: about 170 readings an hour.
const BUSY: &str = include_str!("../../../benchmarks/try-it/measured-week/line.yaml");
const BUSY_CHECKS: &str = include_str!("../../../benchmarks/try-it/measured-week/line.checks.yaml");

/// A line with about five readings an hour, so that a long silence is ordinary.
const SLOW: &str = r#"
format: "1.0"
model: {name: slow-line, seed: 1}
experiment: {type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 25min}}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 15min, sd: 3min}, mtbf: {dist: exponential, mean: 4h}, mttr: 20min}
  - {id: sink, type: Sink}
flow:
  - [source, weld, sink]
"#;
const SLOW_CHECKS: &str = r#"
format: taktsim-checks/1
checks:
  - metric: throughput(sink)
    data: {entity: Line 1, signal: good, kind: events}
    threshold: {relative: 5%}
  - metric: state_shares(weld)
    data: {entity: Weld, signal: state, kind: held}
    states: {"1": busy, "2": idle, "3": starved, "4": blocked, "5": down}
    threshold: {absolute: 5%}
"#;

/// Runs `model` with `seeds` into `store`: the experiment, and its runs in seed order.
#[allow(clippy::unwrap_used)] // Test helper.
fn ran(
    registry: &Registry<Flow>,
    store: &Store,
    model: &str,
    seeds: &[u64],
) -> (StoredId, Vec<RunId>) {
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    let source = ModelSource::Text(model, Format::Yaml);
    let result = run(registry, source, &request, store).unwrap().result;
    let runs = result.runs.iter().map(|r| r.run_id.clone().unwrap());
    let runs = runs.collect();
    (StoredId::Experiment(result.experiment_id.unwrap()), runs)
}

/// The runs `runs` as one CSV, a shift a day from Monday 2026-03-02 06:00.
#[allow(clippy::unwrap_used)] // Test helper.
fn csv(registry: &Registry<Flow>, store: &Store, runs: &[RunId]) -> String {
    let start: Timestamp = "2026-03-02T05:00:00Z".parse().unwrap();
    let day: SimDuration = "24h".parse().unwrap();
    let offset = SourceOffset::Known(UtcOffset::from_minutes(60).unwrap());
    observations_csv(registry, store, runs, start, day, offset, &TRY_IT)
}

/// The header and the rows of `csv` up to `minutes` of shift time, the shifts of 8 h
/// laid end to end.
#[allow(clippy::unwrap_used)] // Test helper.
fn cut(csv: &str, minutes: u32) -> String {
    let (days, rest) = ((minutes - 1) / 480, (minutes - 1) % 480 + 1);
    let end = format!(
        "2026-03-{:02}T{:02}:{:02}:00",
        2 + days,
        6 + rest / 60,
        rest % 60
    );
    let (header, rows) = csv.split_once('\n').unwrap();
    let kept = rows.lines().filter(|row| row[..19] <= *end);
    let mut text = format!("{header}\n");
    for row in kept {
        text.push_str(row);
        text.push('\n');
    }
    text
}

/// The comparison of `id` with `csv`, after checking that the text says what the JSON
/// says.
#[allow(clippy::unwrap_used)] // Test helper.
fn compared(
    registry: &Registry<Flow>,
    store: &Store,
    id: &StoredId,
    csv: &str,
    checks: &str,
) -> ComparisonDocument {
    let request = CompareRequest {
        id,
        observations: ObservationSource::Text(csv),
        checks: ModelSource::Text(checks, Format::Yaml),
    };
    let document = compare(registry, store, &request).unwrap().result;
    says_the_same(&document);
    document
}

/// Each value stands in the text under the heading of its verdict in the document, the
/// counts are those of the values, and what fails the comparison is what the values say.
#[allow(clippy::unwrap_used)] // Test helper.
fn says_the_same(document: &ComparisonDocument) {
    let text = comparison(document, Detail::Plain);
    let of = |verdict: &str| {
        let n = document.checks.iter().filter(|c| c.verdict == verdict);
        n.count()
    };
    let mut values = 0;
    for (verdict, counted) in [
        ("agrees", document.counts.agrees),
        ("cannot_tell_yet", document.counts.cannot_tell_yet),
        ("differs", document.counts.differs),
        ("not_judged", document.counts.not_judged),
    ] {
        // No check here is of an order, so the cause is always the data.
        let cause = match verdict {
            "cannot_tell_yet" => ": too little data to decide",
            _ => "",
        };
        let heading = format!("\n{}{cause}\n", Verdict::of(verdict).heading());
        let printed = text.split_once(&heading).map_or(0, |(_, rest)| {
            rest.lines().take_while(|l| l.starts_with("  ")).count()
        });
        assert_eq!(printed, of(verdict), "{verdict}:\n{text}");
        assert_eq!(u32::try_from(printed).unwrap(), counted, "{verdict}");
        values += printed;
    }
    assert_eq!(values, document.checks.len());
    let too_little = document
        .checks
        .iter()
        .any(|c| c.verdict == "cannot_tell_yet" && c.measured.value.is_none());
    let fails = of("differs") + of("not_judged") > 0 || too_little;
    assert_eq!(document.passed, !fails, "{text}");
    assert_eq!(document.failed_because.is_empty(), !fails, "{text}");
}

fn refused(document: &ComparisonDocument) -> bool {
    document.checks.iter().any(|c| c.verdict == "differs")
}

/// Ten weeks of the busy line, cut after some hours, against a model that is correct
/// (weld 55 s) and one that is not (45 s).
#[test]
fn a_busy_lines_cut_file_refuses_no_correct_model() {
    const WEEKS: u32 = 10;
    let registry = taktsim_components::standard().unwrap();
    let correct = BUSY.replace("mean: 45s, sd: 5s", "mean: 55s, sd: 5s");
    assert_ne!(correct, BUSY);
    let dir = TempDir::new();
    let store = dir.store();
    let simulated: Vec<u64> = (1..=10).collect();
    let (right, _) = ran(&registry, &store, &correct, &simulated);
    let (wrong, _) = ran(&registry, &store, BUSY, &simulated);
    let measured: Vec<u64> = (1001..).take(5 * WEEKS as usize).collect();
    let (_, runs) = ran(&registry, &store, &correct, &measured);
    let weeks: Vec<String> = runs
        .chunks(5)
        .map(|week| csv(&registry, &store, week))
        .collect();
    // Minutes in the file, and whether the wrong model must be found in every week: it
    // is once the file holds one whole shift, except over two shifts, where the
    // interval of two values is wide. 481 minutes is one shift and the first readings
    // of the next.
    for (minutes, found) in [
        (60, Some(0)),
        (450, Some(0)),
        (481, Some(WEEKS)),
        (720, Some(WEEKS)),
        (1200, None),
        (2400, Some(WEEKS)),
    ] {
        let (mut refusals, mut caught) = (0, 0);
        for week in &weeks {
            let file = cut(week, minutes);
            let of = |id| refused(&compared(&registry, &store, id, &file, BUSY_CHECKS));
            refusals += u32::from(of(&right));
            caught += u32::from(of(&wrong));
        }
        println!("busy, {minutes} min: correct refused {refusals}, wrong found {caught}");
        assert_eq!(refusals, 0, "{minutes} min");
        if let Some(found) = found {
            assert_eq!(caught, found, "{minutes} min");
        } else {
            assert!(caught > 0, "{minutes} min");
        }
    }
}

/// Two hundred shifts of the slow line, each its own file, cut and complete, against the
/// correct model.
#[test]
fn a_slow_lines_file_refuses_a_correct_model_no_more_often_than_measured() {
    let registry = taktsim_components::standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let (id, _) = ran(&registry, &store, SLOW, &(1..=10).collect::<Vec<_>>());
    let (_, runs) = ran(&registry, &store, SLOW, &(1001..=1200).collect::<Vec<_>>());
    let shifts: Vec<String> = runs
        .iter()
        .map(|run| {
            let csv = csv(&registry, &store, std::slice::from_ref(run));
            let rows = csv.split_inclusive('\n');
            rows.filter(|row| !row.contains(",lead_time,")).collect()
        })
        .collect();
    for (minutes, most) in [(60, 0), (120, 0), (240, 0), (360, 12), (420, 6), (480, 1)] {
        let (mut refusals, mut set_aside) = (0, 0);
        for shift in &shifts {
            let file = cut(shift, minutes);
            let document = compared(&registry, &store, &id, &file, SLOW_CHECKS);
            refusals += u32::from(refused(&document));
            set_aside += u32::from(
                document
                    .checks
                    .iter()
                    .all(|c| c.verdict == "cannot_tell_yet" && c.measured.value.is_none()),
            );
        }
        println!("slow, {minutes} min: refused {refusals}, set aside {set_aside} of 200");
        assert!(refusals <= most, "{minutes} min: {refusals} of 200");
        if minutes == 480 {
            assert!(set_aside <= 3, "{set_aside} complete shifts set aside");
        }
    }
}
