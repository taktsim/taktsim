//! The times of orders in `compare` (ADR-0036 §3, §5, §7): against values worked out by
//! hand, with every order and every row of the plant's list accounted for, and how often a
//! right model is refused.

mod support;

use rstest::rstest;
use support::TempDir;
use taktsim_core::random::{Stream, StreamKey};
use taktsim_model::Format;
use taktsim_run::text::{self, Detail};
use taktsim_run::{
    CheckEntry, CompareRequest, CompareResponse, Failure, ModelSource, ObservationSource,
    RunRequest, Store, StoredId, compare, run,
};
use taktsim_stats::{ConfidenceLevel, JointFactor, Verdict};

const HEADER: &str = "timestamp,entity,signal,value,unit\n";

/// One machine after a Source of orders, from 06:00 in UTC to 10:00. With 10 min a part,
/// A (3 parts) is finished at 06:30 and B (2 parts) at 06:50; C (30 parts) would be at
/// 11:50, after the end.
fn line(cycle_time: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: orders, seed: 1}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00Z\", horizon: 4h}}\n\
         orders:\n\
         \x20 - {{id: A, quantity: 3 parts, release: \"2026-03-02\", due: \"2026-03-02\"}}\n\
         \x20 - {{id: B, quantity: 2 parts, release: \"2026-03-02\", due: \"2026-03-02\"}}\n\
         \x20 - {{id: C, quantity: 30 parts, release: \"2026-03-02\", due: \"2026-03-02\"}}\n\
         components:\n\
         \x20 - {{id: source, type: Source, releases: orders}}\n\
         \x20 - {{id: weld, type: Machine, cycle_time: {cycle_time}}}\n\
         \x20 - {{id: sink, type: Sink}}\n\
         flow: [[source, weld, sink]]\n"
    )
}

const EXACT: &str = "10min";
const VARIES: &str = "{dist: normal, mean: 10min, sd: 1min}";

const ALL: &str = "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 5min}}\n";

fn checks(entries: &str) -> String {
    format!("format: taktsim-checks/1\nchecks:\n{entries}")
}

#[allow(clippy::unwrap_used)] // Test helper.
fn stored(store: &Store, model: &str, seeds: &[u64]) -> StoredId {
    let registry = taktsim_components::standard().unwrap();
    let request = RunRequest {
        seeds,
        ..RunRequest::new()
    };
    let result = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &request,
        store,
    )
    .unwrap()
    .result;
    result.experiment_id.map_or_else(
        || StoredId::Run(result.runs[0].run_id.clone().unwrap()),
        StoredId::Experiment,
    )
}

#[allow(clippy::unwrap_used)] // Test helper.
fn compared(
    model: &str,
    seeds: &[u64],
    rows: &str,
    checks: &str,
) -> Result<CompareResponse, Failure> {
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(&store, model, seeds);
    compare(
        &taktsim_components::standard().unwrap(),
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&format!("{HEADER}{rows}")),
            checks: ModelSource::Text(checks, Format::Yaml),
        },
    )
}

/// The entry of one order.
#[allow(clippy::panic)] // Test helper.
fn order<'a>(response: &'a CompareResponse, id: &str) -> &'a CheckEntry {
    let label = format!("order={id}");
    response
        .result
        .checks
        .iter()
        .find(|e| e.row.label.as_deref() == Some(label.as_str()))
        .unwrap_or_else(|| panic!("no {id}: {}", response.text))
}

fn needs(entry: &CheckEntry) -> Vec<&str> {
    let step = entry.next_step.iter();
    step.flat_map(|s| s.needs.iter().map(String::as_str))
        .collect()
}

/// A model that draws nothing. The plant finished A at 06:30, as the model: no gap. It
/// finished B at 06:52, in two deliveries: 50 − 52 min = −120 s, with no spread to judge
/// it by. It finished C at 09:00, and the model does not before the run ends.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_times_of_an_exact_model_match_those_worked_out_by_hand() {
    let response = compared(
        &line(EXACT),
        &[],
        "2026-03-02T07:30:00+01:00,A,finished,3,parts\n\
         2026-03-02T06:41:00Z,B,finished,1,parts\n\
         2026-03-02T06:52:00Z,B,finished,1,parts\n\
         2026-03-02T09:00:00Z,C,finished,1,1\n",
        &checks(ALL),
    )
    .unwrap();
    let a = order(&response, "A");
    assert_eq!(
        (a.simulated.value, a.measured.value),
        (Some(1800.0), Some(1800.0))
    );
    assert_eq!((a.verdict.as_str(), a.unit.as_str()), ("agrees", "s"));
    assert_eq!(
        (a.data.entity.as_str(), a.data.signal.as_str()),
        ("A", "finished")
    );

    let b = order(&response, "B");
    assert_eq!(
        (b.simulated.value, b.measured.value),
        (Some(3000.0), Some(3120.0))
    );
    assert_eq!(b.gap.as_ref().map(|g| g.value), Some(-120.0));
    assert_eq!(
        (b.verdict.as_str(), b.reason.as_deref()),
        ("not_judged", Some("no_spread"))
    );
    assert_eq!(b.gap_beyond_threshold, Some(false));
    assert_eq!(needs(b), ["varying_times"]);

    let c = order(&response, "C");
    assert_eq!(
        (c.simulated.value, c.measured.value),
        (None, Some(10_800.0))
    );
    assert_eq!(c.reason.as_deref(), Some("undefined_in_run"));
    assert_eq!(needs(c), ["longer_run"]);

    assert_eq!(response.result.against.observations.used, 4);
    assert_eq!(response.result.error_rate.judged, 0);
    assert!(!response.passed);
    let said = text::comparison(&response.result, Detail::Full);
    for line in [
        "order A finished after",
        "the model's times never vary",
        "not finished before the run ends",
    ] {
        assert!(said.contains(line), "{line}\n{said}");
    }
    assert!(!said.contains("more periods"), "{said}");
}

/// A and B over 19 seeds, the fewest that judge them at 5 %: then the run that strays
/// furthest from the others sets the factor. It is worked out here anew from the values of
/// the runs, one run left out at a time.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn the_runs_themselves_say_how_far_a_list_strays() {
    let seeds: Vec<u64> = (1..=19).collect();
    // The plant finished B 40 min later than the model, far beyond what its runs do.
    let response = compared(
        &line(VARIES),
        &seeds,
        "2026-03-02T06:30:30Z,A,finished,3,parts\n2026-03-02T07:30:00Z,B,finished,2,parts\n",
        &checks(ALL),
    )
    .unwrap();
    let (a, b) = (order(&response, "A"), order(&response, "B"));
    let mean = |v: &[f64]| v.iter().sum::<f64>() / f64::from(u32::try_from(v.len()).unwrap());
    let spread = |v: &[f64]| {
        let m = mean(v);
        let squares: f64 = v.iter().map(|x| (x - m) * (x - m)).sum();
        (squares / f64::from(u32::try_from(v.len() - 1).unwrap())).sqrt()
    };
    let runs =
        |e: &CheckEntry| -> Vec<f64> { e.simulated.values.iter().flatten().copied().collect() };
    let mut factor: f64 = 0.0;
    for values in [runs(a), runs(b)] {
        assert_eq!(values.len(), 19);
        for i in 0..19 {
            let mut others = values.clone();
            let one = others.remove(i);
            let error = spread(&others) * (1.0 + 1.0 / 18.0_f64).sqrt();
            factor = factor.max((one - mean(&others)).abs() / error);
        }
    }
    for entry in [a, b] {
        let values = runs(entry);
        let half = factor * spread(&values) * (1.0 + 1.0 / 19.0_f64).sqrt();
        let gap = entry.gap.as_ref().unwrap();
        assert!(
            (gap.half_width.unwrap() - half).abs() < 1e-6,
            "{gap:?} {half}"
        );
        assert!((gap.value - (mean(&values) - entry.measured.value.unwrap())).abs() < 1e-9);
        assert_eq!(gap.method.as_deref(), Some("prediction_joint"));
        assert_eq!(gap.degrees_of_freedom, None);
        assert_eq!(gap.level, Some(0.95));
    }
    assert_eq!(b.verdict, "differs");
    assert_ne!(a.verdict, "differs");
    // Both orders together are one of the values judged.
    assert_eq!(response.result.error_rate.judged, 1);
    assert_eq!(response.result.failed_because, ["differs"]);
}

/// One seed fewer cannot judge a list, and the next step names seeds that can.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn too_few_runs_say_how_many_would_do() {
    let seeds: Vec<u64> = (1..=18).collect();
    let rows = "2026-03-02T06:30:30Z,A,finished,3,parts\n";
    let response = compared(&line(VARIES), &seeds, rows, &checks(ALL)).unwrap();
    let a = order(&response, "A");
    assert_eq!(
        (a.verdict.as_str(), a.reason.as_deref()),
        ("not_judged", Some("too_few_runs"))
    );
    let step = a.next_step.as_ref().unwrap();
    assert_eq!(
        (step.seeds, step.seeds_are.as_deref()),
        (Some(19), Some("at_least"))
    );
    assert_eq!(step.run_arguments.as_deref().unwrap(), ["--seed", "1..95"]);
    let said = text::comparison(&response.result, Detail::Plain);
    assert!(
        said.contains("too few runs of the model to judge by: run more seeds"),
        "{said}"
    );

    // One run alone has no spread at all.
    let response = compared(&line(VARIES), &[1], rows, &checks(ALL)).unwrap();
    let a = order(&response, "A");
    assert_eq!(a.reason.as_deref(), Some("no_spread"));
    assert_eq!(needs(a), ["more_seeds"]);
}

/// Seeds enough: an order within its threshold agrees; one whose threshold is tighter than
/// the model's own spread cannot be told, and the advice names no period and, with enough
/// runs, no seeds, but the threshold that these runs do show.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_wide_threshold_is_shown_and_a_tight_one_is_not() {
    let seeds: Vec<u64> = (1..=95).collect();
    let rows = "2026-03-02T06:30:10Z,A,finished,3,parts\n2026-03-02T06:50:10Z,B,finished,2,parts\n";
    let with = |a: &str| {
        checks(&format!(
            "  - {{metric: \"order_completion()[order=A]\", data: {{signal: finished, kind: events}}, threshold: {{absolute: {a}}}}}\n  - {{metric: \"order_completion()[order=B]\", data: {{signal: finished, kind: events}}, threshold: {{absolute: 1h}}}}\n"
        ))
    };
    let response = compared(&line(VARIES), &seeds, rows, &with("1s")).unwrap();
    assert!(response.passed, "{}", response.text);
    assert_eq!(order(&response, "B").verdict, "agrees");
    let a = order(&response, "A");
    assert_eq!(a.reason.as_deref(), Some("not_shown_within"));
    assert_eq!(a.next_step, None);
    let warning = &response.warnings[0];
    assert_eq!(warning.type_name, "compare.not_shown_within");
    assert!(!warning.message.contains("period"), "{}", warning.message);
    let said = text::comparison(&response.result, Detail::Plain);
    assert!(!said.contains("More data would decide"), "{said}");
    assert!(
        said.contains("\nMore data would not decide 1 order under"),
        "{said}"
    );
    // The threshold of the example is accepted, and is shown.
    let example = warning.example.as_deref().unwrap();
    let wider = example
        .trim_start_matches("threshold: {absolute: ")
        .trim_end_matches('}');
    let response = compared(&line(VARIES), &seeds, rows, &with(wider)).unwrap();
    assert_eq!(order(&response, "A").verdict, "agrees", "{wider}");
}

/// The plant's list names A alone: B and C are listed as not compared, with one warning,
/// and do not fail the comparison. An order asked for by its id does.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn an_order_the_data_do_not_name_is_said() {
    let rows = "2026-03-02T06:30:00Z,A,finished,3,parts\n\
                2026-03-02T07:00:00Z,X9,finished,3,parts\n\
                2026-03-02T11:00:00Z,X10,finished,3,parts\n";
    let response = compared(&line(EXACT), &[], rows, &checks(ALL)).unwrap();
    assert!(response.passed, "{}", response.text);
    let left: Vec<_> = response
        .result
        .orders_not_compared
        .iter()
        .map(|n| (n.metric.as_str(), n.order.as_str(), n.reason.as_str()))
        .collect();
    let all = "order_completion()";
    assert_eq!(left, [(all, "B", "no_row"), (all, "C", "no_row")]);
    assert_eq!(response.result.not_compared, []);
    assert_eq!(response.warnings.len(), 2);
    assert_eq!(
        response.warnings[0].type_name,
        "compare.orders_without_rows"
    );
    // The model does not finish C in time either, so its silence says nothing.
    let without = "2 of the 3 orders have no row in the data and are not compared: B, C; most runs of the model finish B before they end, so if the plant did not, the model may be too fast";
    assert_eq!(response.warnings[0].message, without);
    // The orders of the plant that the model does not have are rows not used. One that was
    // finished during the run is said too.
    let unused = response.result.unused.iter();
    let unused: Vec<_> = unused
        .map(|g| (g.reason.as_str(), g.entity.as_str()))
        .collect();
    assert_eq!(unused, [("unmapped", "X10"), ("unmapped", "X9")]);
    assert_eq!(
        response.warnings[1].type_name,
        "compare.orders_not_in_model"
    );
    let named_there = "1 name in the data is no order of the model and is not compared: X9";
    assert_eq!(response.warnings[1].message, named_there);
    let said = text::comparison(&response.result, Detail::Plain);
    assert!(said.contains(&format!("\n{named_there}.\n")), "{said}");
    assert!(said.contains("the model may be too fast.\n"), "{said}");

    let asked = "  - {metric: \"order_completion()[order=B]\", data: {signal: finished, kind: events}, threshold: {absolute: 5min}}\n";
    let response = compared(&line(EXACT), &[], rows, &checks(asked)).unwrap();
    let b = order(&response, "B");
    assert_eq!(
        (b.verdict.as_str(), b.reason.as_deref()),
        ("not_judged", Some("no_measured_value"))
    );
    assert_eq!(needs(b), ["matching_entity"]);
}

/// What a row does not say about an order: one finished after the run ends wants a longer
/// run, whatever was delivered before; a value of 0 finishes nothing; a missing value is no
/// time, but the order is not silently left out.
#[rstest]
#[case("2026-03-02T09:00:00Z,B,finished,1,parts\n2026-03-02T11:00:00Z,B,finished,1,parts\n", "after_end", "longer_run", &["after_end"])]
#[case("2026-03-02T09:00:00Z,B,finished,0,1\n", "no_events", "more_readings", &["period_undefined"])]
#[case("2026-03-02T09:00:00Z,B,finished,,parts\n", "no_events", "more_readings", &["missing_value"])]
#[allow(clippy::unwrap_used)] // Test.
fn an_order_without_a_time_is_not_judged(
    #[case] rows: &str,
    #[case] undefined: &str,
    #[case] need: &str,
    #[case] unused: &[&str],
) {
    let rows = format!("2026-03-02T06:30:00Z,A,finished,3,parts\n{rows}");
    let response = compared(&line(EXACT), &[], &rows, &checks(ALL)).unwrap();
    let b = order(&response, "B");
    assert_eq!(
        b.reason.as_deref(),
        Some("no_measured_value"),
        "{}",
        response.text
    );
    assert_eq!(b.measured.undefined.as_ref().unwrap()[0].reason, undefined);
    assert_eq!(needs(b), [need]);
    let reasons: Vec<&str> = response
        .result
        .unused
        .iter()
        .map(|g| g.reason.as_str())
        .collect();
    for reason in unused {
        assert!(reasons.contains(reason), "{reasons:?}");
    }
    let o = &response.result.against.observations;
    let listed: u64 = response.result.unused.iter().map(|g| g.count).sum();
    assert_eq!(o.rows, o.used + listed);
}

/// A list of another week is a start to correct, not a run to make longer.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_list_of_another_time_wants_another_start() {
    let rows = "2026-03-09T06:30:00Z,A,finished,3,parts\n2026-03-09T06:50:00Z,B,finished,2,parts\n";
    let response = compared(&line(EXACT), &[], rows, &checks(ALL)).unwrap();
    for id in ["A", "B"] {
        assert_eq!(needs(order(&response, id)), ["matching_start"]);
    }
}

/// One order under another name in the plant's system, beside a check of another metric,
/// which the rows of orders do not disturb.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn an_order_may_have_another_name_in_the_data() {
    let response = compared(
        &line(EXACT),
        &[],
        "2026-03-02T06:30:00Z,4711/10,done,1,1\n2026-03-02T10:00:00Z,Line,good,24,parts\n",
        &checks(
            "  - {metric: \"order_completion()[order=A]\", data: {entity: 4711/10, signal: done, kind: events}, threshold: {absolute: 5min}}\n  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        ),
    )
    .unwrap();
    let a = order(&response, "A");
    assert_eq!(
        (a.verdict.as_str(), a.data.entity.as_str()),
        ("agrees", "4711/10")
    );
    assert_eq!(response.result.checks[1].metric, "throughput(sink)");
    // One reading of events: the order's row is none.
    assert_eq!(response.result.against.observations.readings, Some(1));
}

/// Each mistake in the checks file, with its path.
#[rstest]
#[case::entity(
    "  - {metric: order_completion(), data: {entity: Line, signal: finished, kind: events}, threshold: {absolute: 5min}}\n",
    "checks.not_allowed",
    "checks[0].data.entity"
)]
#[case::kind(
    "  - {metric: order_completion(), data: {signal: finished, kind: counter}, threshold: {absolute: 5min}}\n",
    "checks.not_allowed",
    "checks[0].data.kind"
)]
#[case::component(
    "  - {metric: order_completion(sink), data: {signal: finished, kind: events}, threshold: {absolute: 5min}}\n",
    "checks.not_accepted",
    "checks[0].metric"
)]
#[case::unknown_order(
    "  - {metric: \"order_completion()[order=D]\", data: {signal: finished, kind: events}, threshold: {absolute: 5min}}\n",
    "checks.not_allowed",
    "checks[0].metric"
)]
#[case::label(
    "  - {metric: \"order_completion()[statistic=max]\", data: {signal: finished, kind: events}, threshold: {absolute: 5min}}\n",
    "checks.not_allowed",
    "checks[0].metric"
)]
#[case::relative(
    "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {relative: 5%}}\n",
    "checks.not_allowed",
    "checks[0].threshold.relative"
)]
#[case::dimension(
    "  - {metric: order_completion(), data: {signal: finished, kind: events}, threshold: {absolute: 5 parts}}\n",
    "checks.not_allowed",
    "checks[0].threshold.absolute"
)]
#[case::other_metric(
    "  - {metric: order_lateness(), data: {signal: finished, kind: events}, threshold: {absolute: 5min}}\n",
    "checks.not_comparable",
    "checks[0].metric"
)]
#[case::missing_entity(
    "  - {metric: throughput(sink), data: {signal: good, kind: events}, threshold: {relative: 5%}}\n",
    "checks.missing_field",
    "checks[0].data.entity"
)]
#[allow(clippy::unwrap_used)] // Test.
fn a_wrong_check_names_its_field(#[case] entry: &str, #[case] error: &str, #[case] path: &str) {
    let failure = compared(&line(EXACT), &[], "", &checks(entry)).unwrap_err();
    let lines = failure.diagnostics;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(
        (lines[0].type_name.as_str(), lines[0].path.as_deref()),
        (error, Some(path))
    );
    assert!(lines[0].found.is_some() && lines[0].allowed.is_some() && lines[0].example.is_some());
}

#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_list_twice_or_over_periods_is_refused_once() {
    let twice = checks(&format!("{ALL}{ALL}"));
    let failure = compared(&line(EXACT), &[], "", &twice).unwrap_err();
    assert_eq!(failure.diagnostics.len(), 1);
    assert_eq!(failure.diagnostics[0].type_name, "checks.duplicate");

    let periods = |periods: &str| format!("format: taktsim-checks/1\n{periods}\nchecks:\n{ALL}");
    let rows = "2026-03-02T06:30:00Z,A,finished,3,parts\n";
    let failure = compared(
        &line(EXACT),
        &[],
        rows,
        &periods("periods: {every: 24h, count: 2}"),
    )
    .unwrap_err();
    let line_ = &failure.diagnostics[0];
    assert_eq!(
        (line_.type_name.as_str(), line_.path.as_deref()),
        ("checks.periods", Some("periods"))
    );
    // Its example is accepted.
    let example = line_.example.clone().unwrap();
    assert!(
        compared(&line(EXACT), &[], rows, &periods(&example))
            .unwrap()
            .passed
    );
}

/// A model without orders has no such times.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_model_without_orders_is_said() {
    let model = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
        components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
        flow: [[source, sink]]\n";
    let failure = compared(model, &[], "", &checks(ALL)).unwrap_err();
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "checks.not_accepted");
    assert!(
        line.message.contains("needs a model with `orders`"),
        "{}",
        line.message
    );
}

/// Data that name none of the orders are a mistake in the names, not a list of orders that
/// could not be checked: the error says what the data have.
#[rstest]
#[case(
    "2026-03-02T06:30:00Z,A,done,3,parts\n",
    "checks[0].data.signal",
    "signal: \"done\""
)]
#[case(
    "2026-03-02T06:30:00Z,Line,finished,3,parts\n",
    "observations[2].entity",
    "A"
)]
#[case(
    "2026-03-02T06:30:00Z,A,good,,parts\n2026-03-02T06:30:00Z,Line,finished,,parts\n",
    "checks[0].data.signal",
    "signal: \"good\""
)]
#[case(
    "2026-03-02T06:30:00Z,Line,good,3,parts\n2026-03-02T06:31:00Z,W,finished,,parts\n",
    "observations[3].entity",
    "A"
)]
#[case(
    "2026-03-02T06:30:00Z,Line,good,3,parts\n",
    "observations[2].entity",
    "A"
)]
#[case("", "observations", "2026-03-02T14:00:00+01:00,A,finished,1,1")]
#[allow(clippy::unwrap_used)] // Test.
fn data_without_any_of_the_orders_are_refused(
    #[case] rows: &str,
    #[case] path: &str,
    #[case] example: &str,
) {
    let failure = compared(&line(EXACT), &[], rows, &checks(ALL)).unwrap_err();
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "compare.no_order_in_data");
    assert_eq!(
        (line.path.as_deref(), line.example.as_deref()),
        (Some(path), Some(example))
    );
}

/// A week of orders on a line that works one shift a day and breaks down, where an order
/// that just misses the end of a shift is finished the next morning.
const WEEK: &str = include_str!("../../../benchmarks/try-it/orders/line.yaml");
const WEEK_ORDERS: &str = include_str!("../../../benchmarks/try-it/orders/week.csv");

/// The stated error rate (spec §7, B5), for a list of orders: over 1,000 seeded cases, a
/// model is refused against one more run of itself in at most 5 % plus three standard
/// errors, 70 of 1,000, with a threshold of 0. And a plant whose orders all take 10 % longer
/// is found in at least 800 of 1,000. The limits were set before the test was first run
/// with these seeds.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_right_model_is_refused_no_more_often_than_stated() {
    const RUNS: usize = 400;
    let dir = TempDir::new();
    let store = dir.store();
    let path = dir.path().join("line.yaml");
    std::fs::write(&path, WEEK).unwrap();
    std::fs::write(dir.path().join("week.csv"), WEEK_ORDERS).unwrap();
    let seeds: Vec<u64> = (1..=RUNS as u64).collect();
    let request = RunRequest {
        seeds: &seeds,
        no_traces: true,
        ..RunRequest::new()
    };
    let registry = taktsim_components::standard().unwrap();
    let result = run(&registry, ModelSource::Path(&path), &request, &store)
        .unwrap()
        .result;
    let times: Vec<Vec<Option<f64>>> = result
        .metrics
        .iter()
        .find(|m| m.name == "order_completion()")
        .unwrap()
        .values
        .iter()
        .filter(|v| v.labels.as_ref().unwrap().contains_key("order"))
        .map(|v| {
            let values = &v.per_replication.as_ref().unwrap().values;
            values
                .iter()
                .map(|v| v.and_then(taktsim_run::Scalar::as_f64))
                .collect()
        })
        .collect();
    assert_eq!(times.len(), 10);

    let mut stream = Stream::new(45, StreamKey::new("plant", "pick"));
    let (mut refused, mut found) = (0, 0);
    for _ in 0..1_000 {
        // 60 runs for the model and one for the plant, drawn without replacement.
        let mut picked: Vec<usize> = (0..RUNS).collect();
        for i in 0..61 {
            let j = i + usize::try_from(stream.next_u64() % (RUNS - i) as u64).unwrap();
            picked.swap(i, j);
        }
        let plant = picked[60];
        // As `compare` does: factor and judging use the orders that half of the runs finish,
        // the factor also those that the plant did not.
        let orders: Vec<(Vec<Option<f64>>, Option<f64>)> = times
            .iter()
            .map(|order| {
                let runs = picked[..60].iter().map(|&i| order[i]).collect();
                (runs, order[plant])
            })
            .filter(|(runs, _): &(Vec<Option<f64>>, _)| runs.iter().flatten().count() >= 30)
            .collect();
        let series: Vec<&[Option<f64>]> = orders.iter().map(|(runs, _)| runs.as_slice()).collect();
        let joint = JointFactor::of(&series, ConfidenceLevel::DEFAULT)
            .unwrap()
            .unwrap();
        let differs = |factor: f64| {
            orders.iter().any(|(runs, plant)| {
                let Some(plant) = plant else { return false };
                let runs: Vec<f64> = runs.iter().flatten().copied().collect();
                let judged = joint.judge(&runs, plant * factor, 0.0).unwrap();
                judged.verdict() == Verdict::Differs
            })
        };
        refused += usize::from(differs(1.0));
        found += usize::from(differs(1.1));
    }
    assert!(refused <= 70, "{refused} of 1,000");
    assert!(found >= 800, "{found} of 1,000");
}

/// Orders beside another value share the 5 % with it: two values, each at 2.5 %, so the
/// orders need 39 runs. With one fewer they are not judged and take no share.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn orders_beside_another_check_are_one_more_value() {
    let rows = "2026-03-02T06:30:30Z,A,finished,3,parts\n\
                2026-03-02T06:50:30Z,B,finished,2,parts\n\
                2026-03-02T06:00:00Z,Line,good,24,parts\n";
    let with = checks(&format!(
        "{ALL}  - {{metric: throughput(sink), data: {{entity: Line, signal: good, kind: interval_counts, interval: 4h, stamped: start}}, threshold: {{relative: 50%}}}}\n"
    ));
    for (runs, judged, level) in [(38, 1, 0.95), (39, 2, 0.975)] {
        let seeds: Vec<u64> = (1..=runs).collect();
        let response = compared(&line(VARIES), &seeds, rows, &with).unwrap();
        assert_eq!(response.result.error_rate.judged, judged, "{runs}");
        let of_the_line = response.result.checks.last().unwrap();
        assert_eq!(
            of_the_line.gap.as_ref().unwrap().level,
            Some(level),
            "{runs}"
        );
        let a = order(&response, "A");
        if judged == 1 {
            assert_eq!(a.reason.as_deref(), Some("too_few_runs"));
            assert_eq!(a.next_step.as_ref().unwrap().seeds, Some(39));
        } else {
            assert_eq!(a.gap.as_ref().unwrap().level, Some(level));
        }
    }
}

/// A model that draws, but not for A, gives A the same time in every run: no seed gives
/// it a spread.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn an_order_whose_time_never_varies_wants_no_seeds() {
    let model = line(VARIES)
        .replace(
            "cycle_time: {dist",
            "cycle_time: 10min, cycle_time_by_variant: {any: {dist",
        )
        .replace("sd: 1min}", "sd: 1min}}")
        .replace("{id: A, ", "{id: A, variant: fixed, ")
        .replace("{id: B, ", "{id: B, variant: any, ")
        .replace("{id: C, ", "{id: C, variant: any, ")
        .replace(
            "releases: orders",
            "releases: orders, variants: [fixed, any]",
        );
    let seeds: Vec<u64> = (1..=19).collect();
    let rows = "2026-03-02T06:31:00Z,A,finished,3,parts\n2026-03-02T06:50:00Z,B,finished,2,parts\n";
    let response = compared(&model, &seeds, rows, &checks(ALL)).unwrap();
    let a = order(&response, "A");
    assert_eq!(a.reason.as_deref(), Some("no_spread"), "{}", response.text);
    assert_eq!(needs(a), ["varying_times"]);
    assert_eq!(a.next_step.as_ref().unwrap().run_arguments, None);
}

/// An order that the plant finished before the run starts, beside one within it.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn an_order_finished_before_the_start_wants_another_start() {
    let rows = "2026-03-02T05:30:00Z,A,finished,3,parts\n2026-03-02T06:50:00Z,B,finished,2,parts\n";
    let response = compared(&line(EXACT), &[], rows, &checks(ALL)).unwrap();
    assert_eq!(needs(order(&response, "A")), ["matching_start"]);
}

/// 24 orders that are all worked on at once, each for 8 h more or less, in a run that ends
/// after `horizon`.
fn crowd(horizon: &str) -> String {
    let orders: Vec<String> = (0..24)
        .map(|i| {
            format!(
                " - {{id: O{i}, quantity: 1 parts, release: \"2026-03-02\", due: \"2026-03-02\"}}\n"
            )
        })
        .collect();
    let orders = orders.concat();
    format!(
        "format: \"1.0\"\nmodel: {{name: crowd, seed: 1}}\n\
         experiment: {{type: terminating, start: \"2026-03-02T06:00:00Z\", horizon: {horizon}}}\n\
         orders:\n{orders}components:\n\
         \x20 - {{id: source, type: Source, releases: orders}}\n\
         \x20 - {{id: oven, type: Machine, capacity: 24 parts, cycle_time: {{dist: normal, mean: 8h, sd: 30min}}}}\n\
         \x20 - {{id: sink, type: Sink}}\n\
         flow: [[source, oven, sink]]\n"
    )
}

/// An order that few runs finish before the end has no time to compare: the mean of those
/// few is not when the model finishes it. One that most runs finish is judged on them, and
/// the text says on how many.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn an_order_that_few_runs_finish_is_not_judged() {
    let seeds: Vec<u64> = (1..=40).collect();
    let rows: Vec<String> = (0..24)
        .map(|i| format!("2026-03-02T12:50:00Z,O{i},finished,1,parts\n"))
        .collect();
    let rows = rows.concat();
    let loose = checks(&ALL.replace("5min", "5h"));
    // At 7 h 10 min about one run in twenty has finished an order.
    let response = compared(&crowd("430min"), &seeds, &rows, &loose).unwrap();
    assert!(!response.passed);
    let said = text::comparison(&response.result, Detail::Plain);
    let mut some = 0;
    for entry in &response.result.checks {
        let finished = entry.simulated.values.iter().flatten().count();
        assert_eq!(entry.verdict, "not_judged", "{finished}");
        assert_eq!(entry.reason.as_deref(), Some("undefined_in_run"));
        assert_eq!(needs(entry), ["longer_run"]);
        if finished > 0 {
            some += 1;
            let why = format!("finished in only {finished} of 40 runs before the end");
            assert!(said.contains(&why), "{why}\n{said}");
        }
    }
    assert!(some > 0, "{said}");
    assert!(
        said.contains("let the model run longer (`experiment.horizon`)"),
        "{said}"
    );
    assert_eq!(response.result.error_rate.judged, 0);

    // At 8 h 30 min about five in six have.
    let response = compared(&crowd("510min"), &seeds, &rows, &loose).unwrap();
    assert!(response.passed, "{}", response.text);
    let said = text::comparison(&response.result, Detail::Plain);
    assert!(
        said.contains("before the end; the model's time is that of the runs that do: O"),
        "{said}"
    );
}

/// The stated error rate through `compare` itself, where each run finishes about half of
/// the orders before the end: 1,000 lists, each one more run of the model, against 250
/// experiments of 40 runs of their own, with a threshold of 0. Which orders a run finishes
/// is chance too; a factor read only from those that the plant finished refuses 8 to 10 %.
/// The limit is that of the test above.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_list_of_the_orders_that_were_finished_in_time_is_refused_no_more_often() {
    const RUNS: u64 = 40;
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let model = crowd("8h");
    let run_of = |seeds: &[u64]| {
        let request = RunRequest {
            seeds,
            no_traces: true,
            ..RunRequest::new()
        };
        run(
            &registry,
            ModelSource::Text(&model, Format::Yaml),
            &request,
            &store,
        )
        .unwrap()
        .result
    };
    let plants: Vec<u64> = (100_001..=101_000).collect();
    let plants = run_of(&plants);
    let completion = plants
        .metrics
        .iter()
        .find(|m| m.name == "order_completion()");
    let orders = completion.unwrap().values.iter();
    let orders: Vec<_> = orders
        .filter_map(|v| {
            Some((
                v.labels.as_ref()?.get("order")?,
                v.per_replication.as_ref()?,
            ))
        })
        .collect();
    assert_eq!(orders.len(), 24);
    let start = 6 * 3600;
    let zero = checks(&ALL.replace("5min", "0s"));
    let (mut refused, mut judged) = (0, 0);
    let mut model_runs = None;
    for plant in 0..1_000_usize {
        if plant % 4 == 0 {
            let first = plant as u64 / 4 * RUNS;
            let seeds: Vec<u64> = (first + 1..=first + RUNS).collect();
            model_runs = run_of(&seeds).experiment_id;
        }
        let id = StoredId::Experiment(model_runs.clone().unwrap());
        let mut rows = HEADER.to_owned();
        for (order, runs) in &orders {
            if let Some(time) = runs.values[plant].and_then(taktsim_run::Scalar::as_f64) {
                rows.push_str(&row(start, time, order));
            }
        }
        let request = CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&rows),
            checks: ModelSource::Text(&zero, Format::Yaml),
        };
        let response = compare(&registry, &store, &request).unwrap();
        judged += usize::from(response.result.error_rate.judged == 1);
        refused += usize::from(response.result.counts.differs > 0);
    }
    // In the others the plant finished only orders that fewer than half of the runs do.
    assert!(judged >= 990, "{judged} of 1,000");
    assert!(refused <= 70, "{refused} of 1,000");
}

/// A row that says that `order` was finished `time` seconds after `start`, seconds of
/// 2 March 2026 in UTC.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Below a day.
fn row(start: u64, time: f64, order: &str) -> String {
    let nanos = (time * 1e9).round() as u64;
    let (secs, nanos) = (start + nanos / 1_000_000_000, nanos % 1_000_000_000);
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    format!("2026-03-02T{h:02}:{m:02}:{s:02}.{nanos:09}Z,{order},finished,1,parts\n")
}
