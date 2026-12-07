//! `compare` with the kind `reported`: a plant's OEE and setup share against the
//! model's (ADR-0039 §10, ADR-0041 §9). Each row's span is worked out by hand in the
//! test; the simulated side is read from the stored result, never recomputed.

mod support;

use std::fmt::Write as _;

use support::TempDir;
use taktsim_model::Format;
use taktsim_run::{
    CompareRequest, ComparisonDocument, Failure, FailureClass, ModelSource, ObservationSource,
    ResultDocument, RunRequest, Scalar, StoredId, compare, run,
};

const HEADER: &str = "timestamp,entity,signal,value,unit\n";

/// A part a minute through a machine of 30 s, three days from Monday 06:00 UTC: it
/// draws nothing, so each side is exact.
const DAYS: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: terminating, horizon: 24h, start: \"2026-03-02T06:00:00Z\"}\n\
    components: [{id: source, type: Source, interarrival: 1min}, {id: cut, type: Machine, cycle_time: 30s}, \
    {id: sink, type: Sink}]\n\
    flow: [[source, cut, sink]]\n";

/// Shifts `a` 06:00 to 08:00, `b` 09:00 to 11:00, `c` 12:00 to 14:00 and `x` 14:00 to
/// 15:00 on Monday 2 March 2026; the run's window is 07:00 to 15:00 (a warm-up of 1 h),
/// so `a` is cut (`whole: false`). Times are drawn, so the replications differ.
const SHIFTS: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: steady_state, horizon: 9h, warm_up: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
    components: [{id: plan, type: ShiftCalendar, pattern: [\
    {shift: a, days: [mon], from: \"06:00\", to: \"08:00\"}, \
    {shift: b, days: [mon], from: \"09:00\", to: \"11:00\"}, \
    {shift: c, days: [mon], from: \"12:00\", to: \"14:00\"}, \
    {shift: x, days: [mon], from: \"14:00\", to: \"15:00\"}]}, \
    {id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, \
    {id: cut, type: Machine, cycle_time: {dist: exponential, mean: 40s}}, {id: sink, type: Sink}]\n\
    flow: [[source, cut, sink]]\n\
    shifts: [{calendar: plan, applies_to: [cut], work: pause}]\n";

/// Runs `model` over `seeds` (one run for one seed or none) and compares `csv` under `checks`
/// with it.
#[allow(clippy::unwrap_used)] // Test helper.
fn compared(
    model: &str,
    seeds: &[u64],
    csv: &str,
    checks: &str,
) -> (Result<ComparisonDocument, Failure>, ResultDocument) {
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &RunRequest {
            seeds,
            ..RunRequest::new()
        },
        &store,
    )
    .unwrap();
    let id = match &response.result.experiment_id {
        Some(id) if seeds.len() > 1 => StoredId::Experiment(id.clone()),
        Some(_) | None => StoredId::Run(response.result.runs[0].run_id.clone().unwrap()),
    };
    let compared = compare(
        &registry,
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&format!("{HEADER}{csv}")),
            checks: ModelSource::Text(checks, Format::Yaml),
        },
    )
    .map(|response| {
        assert_eq!(response.text, response.result.to_text());
        response.result
    });
    (compared, response.result)
}

fn checks(periods: &str, entries: &str) -> String {
    format!("format: taktsim-checks/1\n{periods}checks:\n{entries}")
}

/// A check of `metric` on the signal `signal` of `Cut`, reported over `interval`.
fn reported(metric: &str, extra: &str, signal: &str, interval: &str, stamped: &str) -> String {
    format!(
        "  - {{metric: {metric}, {extra}data: {{entity: Cut, signal: {signal}, kind: reported, interval: {interval}, stamped: {stamped}}}, threshold: {{absolute: 2%}}}}\n"
    )
}

/// Each group of unused rows as `(reason, signal, count)`.
fn unused(document: &ComparisonDocument) -> Vec<(String, String, u64)> {
    document
        .unused
        .iter()
        .map(|g| (g.reason.clone(), g.signal.clone(), g.count))
        .collect()
}

fn group(reason: &str, signal: &str, count: u64) -> (String, String, u64) {
    (reason.into(), signal.into(), count)
}

/// The reasons the measured side is undefined, by period.
fn undefined(document: &ComparisonDocument, check: usize) -> Vec<(u32, String)> {
    document.checks[check]
        .measured
        .undefined
        .iter()
        .flatten()
        .map(|u| (u.period, u.reason.clone()))
        .collect()
}

/// The value of a factor of `oee(cut)`, or of `setup_share(cut)` for `None`, in `metrics`.
#[allow(clippy::unwrap_used)] // Test helper.
fn row<'a>(
    metrics: &'a [taktsim_run::Metric],
    factor: Option<&str>,
) -> &'a taktsim_run::MetricValue {
    let name = if factor.is_some() {
        "oee(cut)"
    } else {
        "setup_share(cut)"
    };
    let metric = metrics.iter().find(|m| m.name == name).unwrap();
    metric
        .values
        .iter()
        .find(|v| {
            v.labels
                .as_ref()
                .and_then(|l| l.get("factor"))
                .map(String::as_str)
                == factor
        })
        .unwrap()
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-12)
}

/// A daily figure stamped at the start of its day, or at its end, belongs to that day,
/// though with `every` equal to the horizon a timestamp on the boundary of two days
/// would count in the earlier one (ADR-0036 §5): each day's figure is compared with its
/// own day, the last day is defined, and no row is unused or `no_rows`. `61 %` reads as
/// the share nearest 0.61.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn reported_rows_are_placed_by_their_span() {
    for (stamped, first) in [("start", 2), ("end", 3)] {
        let mut csv = String::new();
        for d in 0..3 {
            writeln!(csv, "2026-03-0{}T06:00:00Z,Cut,oee,{},%", first + d, 61 + d).unwrap();
        }
        let entries = reported("oee(cut)", "", "oee", "24h", stamped);
        let (document, result) = compared(
            DAYS,
            &[],
            &csv,
            &checks("periods: {every: 24h, count: 3}\n", &entries),
        );
        let document = document.unwrap();
        let check = &document.checks[0];
        assert_eq!(
            check.measured.values,
            [Some(61.0 / 100.0), Some(62.0 / 100.0), Some(63.0 / 100.0)],
            "{stamped}"
        );
        assert_eq!(undefined(&document, 0), [], "{stamped}");
        assert_eq!(unused(&document), [], "{stamped}");
        assert_eq!(document.against.observations.used, 3, "{stamped}");
        let rows: Vec<u64> = document.periods.iter().map(|p| p.rows).collect();
        assert_eq!(rows, [1, 1, 1], "{stamped}");
        // The simulated side is the run's `oee` row, exact.
        let oee = row(&result.metrics, Some("oee")).value.as_f64();
        assert_eq!(check.simulated.value, oee, "{stamped}");
        assert_eq!(check.row.factor.as_deref(), Some("oee"));
        assert_eq!(check.data.kind, "reported");
        assert_eq!(check.unit, "share");
    }
}

/// A row whose span is no compared window is unused (ADR-0039 §10): a span of a period
/// `except` leaves out is `excepted_period`; one that starts at another time, or is a
/// day past the last period or before the first, is `span_mismatch`. A period whose
/// rows of other checks are there, but none spans it for this check, is
/// `no_reported_value`; one without any row is `no_rows`.
#[test]
fn a_span_that_is_no_window_is_unused() {
    let csv = "2026-03-03T06:00:00Z,Cut,oee,61,%\n\
               2026-03-04T06:00:00Z,Cut,oee,62,%\n\
               2026-03-03T18:00:00Z,Cut,oee,63,%\n\
               2026-03-07T06:00:00Z,Cut,oee,64,%\n\
               2026-03-02T06:00:00Z,Cut,oee,65,%\n\
               2026-03-05T06:00:00Z,Cut,availability,0.9,1\n";
    let entries = format!(
        "{}{}",
        reported("oee(cut)", "", "oee", "24h", "end"),
        reported(
            "oee(cut)",
            "factor: availability, ",
            "availability",
            "24h",
            "end"
        ),
    );
    let (document, _) = compared(
        DAYS,
        &[],
        csv,
        &checks("periods: {every: 24h, count: 4, except: [1]}\n", &entries),
    );
    let document = document.unwrap();
    assert_eq!(document.checks[0].measured.values, [Some(0.61), None, None]);
    assert_eq!(
        undefined(&document, 0),
        [
            (2, "no_reported_value".to_owned()),
            (3, "no_rows".to_owned())
        ]
    );
    assert_eq!(
        unused(&document),
        [
            group("excepted_period", "oee", 1),
            group("span_mismatch", "oee", 3)
        ]
    );
    assert_eq!(document.against.observations.used, 2);
}

/// With calendar periods, a row whose span is a shift not compared is `outside_shifts`:
/// a shift the run's window cut, and one whose name is not compared; a span that is no
/// shift's is `span_mismatch`.
#[test]
fn a_span_of_a_shift_not_compared_is_outside_shifts() {
    let csv = "2026-03-02T08:00:00Z,Cut,setup,1,%\n\
               2026-03-02T15:00:00Z,Cut,setup,2,%\n\
               2026-03-02T13:30:00Z,Cut,setup,3,%\n\
               2026-03-02T10:00:00Z,Cut,setup,4,%\n";
    let entries = format!(
        "{}{}",
        reported("setup_share(cut)", "", "setup", "2h", "end"),
        reported("oee(cut)", "", "oee", "1h", "end"),
    );
    let (document, _) = compared(
        SHIFTS,
        &[1],
        csv,
        &checks("periods: {calendar: plan, shifts: [a, b, c]}\n", &entries),
    );
    let document = document.unwrap();
    // `oee` rows lie on the hour; the `setup` row at 15:00 is `x`'s span only for a
    // check of 1 h, so for the 2 h check it is no shift's.
    assert_eq!(
        unused(&document),
        [
            group("outside_shifts", "setup", 1),
            group("span_mismatch", "setup", 3)
        ]
    );
    let (document, _) = compared(
        SHIFTS,
        &[1],
        "2026-03-02T15:00:00Z,Cut,oee,50,%\n2026-03-02T11:00:00Z,Cut,oee,60,%\n",
        &checks(
            "periods: {calendar: plan, shifts: [a, b, c]}\n",
            &reported("oee(cut)", "", "oee", "1h", "end"),
        ),
    );
    let document = document.unwrap();
    assert_eq!(
        unused(&document),
        [
            group("outside_shifts", "oee", 1),
            group("span_mismatch", "oee", 1)
        ]
    );
}

/// Two rows of one entity and signal with the same span contradict each other: an
/// error at the later row's timestamp, naming the earlier row (ADR-0039 §10).
#[test]
fn two_reports_for_one_span_are_refused() {
    let csv = "2026-03-03T06:00:00Z,Cut,oee,61,%\n\
               2026-03-04T06:00:00Z,Cut,oee,62,%\n\
               2026-03-03T06:00:00Z,Cut,oee,61,%\n";
    let (failure, _) = compared(
        DAYS,
        &[],
        csv,
        &checks(
            "periods: {every: 24h, count: 2}\n",
            &reported("oee(cut)", "", "oee", "24h", "end"),
        ),
    );
    let failure = failure.unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    let line = &failure.diagnostics[0];
    assert_eq!(failure.diagnostics.len(), 1);
    assert_eq!(line.type_name, "compare.repeated_report");
    assert_eq!(line.path.as_deref(), Some("observations[4].timestamp"));
    assert_eq!(line.line, Some(4));
    assert!(line.message.contains("as row 2 does"), "{}", line.message);
    assert!(
        line.found
            .as_deref()
            .is_some_and(|f| f.contains("rows 2 and 4"))
    );
    assert!(line.example.is_some() && line.allowed.is_some());
}

/// A share is `%` or `1`; another unit is `compare.unit_mismatch` (ADR-0039 §10).
#[test]
fn a_reported_share_is_in_percent_or_one() {
    let entries = reported("oee(cut)", "", "oee", "24h", "end");
    let file = checks("", &entries);
    let (document, _) = compared(DAYS, &[], "2026-03-03T06:00:00Z,Cut,oee,0.5,1\n", &file);
    assert_eq!(document.unwrap().checks[0].measured.values, [Some(0.5)]);
    let (failure, _) = compared(DAYS, &[], "2026-03-03T06:00:00Z,Cut,oee,5,parts\n", &file);
    let failure = failure.unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "compare.unit_mismatch");
    assert_eq!(
        failure.diagnostics[0].allowed.as_deref(),
        Some("%, 1"),
        "{:?}",
        failure.diagnostics[0]
    );
}

/// The simulated values of a factor of `oee(cut)` in shift `number`, per replication.
#[allow(clippy::unwrap_used)] // Test helper.
fn per_replication(result: &ResultDocument, number: u32, factor: &str) -> Vec<f64> {
    let shift = result
        .shifts
        .iter()
        .flatten()
        .find(|s| s.number == number)
        .unwrap();
    row(&shift.metrics, Some(factor))
        .per_replication
        .as_ref()
        .unwrap()
        .values
        .iter()
        .map(|v| v.and_then(Scalar::as_f64).unwrap())
        .collect()
}

/// A plant's OEE per shift and its availability, against five replications (seeds
/// fixed here): the measured value is the mean over the whole compared shifts, `b` and
/// `c`; each replication's simulated value its mean over the same shifts, of the row of
/// the check's factor (ADR-0037 §10). The cut shift `a` is not compared, so its row is
/// unused. The comparison states the conventions an OEE figure must share.
#[test]
fn a_reported_oee_is_compared_per_shift() {
    let csv = "2026-03-02T08:00:00Z,Cut,oee,55,%\n\
               2026-03-02T11:00:00Z,Cut,oee,70,%\n\
               2026-03-02T14:00:00Z,Cut,oee,80,%\n\
               2026-03-02T11:00:00Z,Cut,availability,0.9,1\n\
               2026-03-02T14:00:00Z,Cut,availability,0.85,1\n";
    let entries = format!(
        "{}{}",
        reported("oee(cut)", "", "oee", "2h", "end"),
        reported(
            "oee(cut)",
            "factor: availability, ",
            "availability",
            "2h",
            "end"
        ),
    );
    let seeds = [1, 2, 3, 4, 5];
    let (document, result) = compared(
        SHIFTS,
        &seeds,
        csv,
        &checks("periods: {calendar: plan, shifts: [a, b, c]}\n", &entries),
    );
    let document = document.unwrap();
    let shifts: Vec<(u32, Option<&str>, u64)> = document
        .periods
        .iter()
        .map(|p| (p.index, p.shift.as_deref(), p.rows))
        .collect();
    assert_eq!(shifts, [(1, Some("b"), 2), (2, Some("c"), 2)]);
    for (check, factor, measured) in [
        (&document.checks[0], "oee", f64::midpoint(0.70, 0.80)),
        (
            &document.checks[1],
            "availability",
            f64::midpoint(0.9, 0.85),
        ),
    ] {
        assert_eq!(check.row.factor.as_deref(), Some(factor));
        assert!(close(check.measured.value, measured), "{factor}");
        let (b, c) = (
            per_replication(&result, 1, factor),
            per_replication(&result, 2, factor),
        );
        assert_eq!(check.simulated.values.len(), seeds.len(), "{factor}");
        for ((got, b), c) in check.simulated.values.iter().zip(&b).zip(&c) {
            assert!(close(*got, f64::midpoint(*b, *c)), "{factor}: {got:?}");
        }
        assert_ne!(check.reason.as_deref(), Some("no_spread"), "{factor}");
    }
    assert_eq!(unused(&document), [group("outside_shifts", "oee", 1)]);
    let assumes = &document.error_rate.assumes;
    for line in [
        "planned time is time not off: breaks and time between shifts are outside it, overtime inside it (ADR-0039 §1)",
        "a scrap or rework counts against every station that worked on the unit since its last inspection (ADR-0039 §4)",
        "the ideal time of cut is its mean cycle time, so performance is about 1 by construction (ADR-0039 §3)",
    ] {
        assert_eq!(
            assumes.iter().filter(|a| *a == line).count(),
            1,
            "{line}: {assumes:?}"
        );
    }
    assert!(
        !assumes.iter().any(|a| a.starts_with("planned stops")),
        "{assumes:?}"
    );
    let text = taktsim_run::comparison_text(&document);
    assert!(text.contains("oee(cut) availability"), "{text}");
}

/// The `assumes` lines follow the factors compared (ADR-0039 §10): availability alone
/// needs only planned time; quality the scrap rule; performance the ideal time, unless
/// a key states it. A setup share needs none of them.
#[test]
fn the_assumptions_follow_the_factors() {
    let lines = |model: &str, entries: &str| -> Vec<String> {
        let (document, _) = compared(model, &[], "", &checks("", entries));
        document.unwrap().error_rate.assumes
    };
    let of = |factor: &str| {
        reported(
            "oee(cut)",
            &format!("factor: {factor}, "),
            "f",
            "24h",
            "end",
        )
    };
    // The second word of each line: planned *time*, a *scrap*, the *ideal* time.
    assert_eq!(words(&lines(DAYS, &of("availability"))), ["time"]);
    assert_eq!(words(&lines(DAYS, &of("quality"))), ["time", "scrap"]);
    assert_eq!(words(&lines(DAYS, &of("performance"))), ["time", "ideal"]);
    assert_eq!(words(&lines(DAYS, &of("oee"))), ["time", "scrap", "ideal"]);
    let stated = DAYS.replace(
        "cycle_time: 30s}",
        "cycle_time: 30s, ideal_cycle_time: 25s}",
    );
    assert_ne!(stated, DAYS);
    assert_eq!(words(&lines(&stated, &of("oee"))), ["time", "scrap"]);
    let share = reported("setup_share(cut)", "", "setup", "24h", "end");
    assert_eq!(words(&lines(DAYS, &share)), Vec::<&str>::new());
}

/// The second word of each line of ADR-0039 §10.
fn words(lines: &[String]) -> Vec<&str> {
    lines
        .iter()
        .filter(|l| l.contains("(ADR-0039 §"))
        .map(|l| l.split(' ').nth(1).unwrap_or_default())
        .collect()
}

/// Each case: what it is, the checks of the file, the error and its path.
const ERRORS: &[(&str, &str, &str, &str)] = &[
    (
        "a factor of a throughput",
        "  - {metric: throughput(sink), factor: oee, data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].factor",
    ),
    (
        "a factor of a setup share",
        "  - {metric: setup_share(cut), factor: quality, data: {entity: Cut, signal: s, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n",
        "checks.not_allowed",
        "checks[0].factor",
    ),
    (
        "a factor OEE has not",
        "  - {metric: oee(cut), factor: speed, data: {entity: Cut, signal: s, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n",
        "checks.not_allowed",
        "checks[0].factor",
    ),
    (
        "a factor twice",
        "  - {metric: oee(cut), factor: quality, data: {entity: Cut, signal: q, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n  - {metric: oee(cut), factor: quality, data: {entity: Cut, signal: r, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n",
        "checks.duplicate",
        "checks[1].metric",
    ),
    (
        "the default factor written and left out",
        "  - {metric: oee(cut), data: {entity: Cut, signal: q, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n  - {metric: oee(cut), factor: oee, data: {entity: Cut, signal: r, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 2%}}\n",
        "checks.duplicate",
        "checks[1].metric",
    ),
    (
        "OEE read as events",
        "  - {metric: oee(cut), data: {entity: Cut, signal: s, kind: events}, threshold: {absolute: 2%}}\n",
        "checks.not_allowed",
        "checks[0].data.kind",
    ),
    (
        "a throughput reported",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: reported, interval: 1h, stamped: end}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].data.kind",
    ),
    (
        "a report without its interval",
        "  - {metric: oee(cut), data: {entity: Cut, signal: s, kind: reported, stamped: end}, threshold: {absolute: 2%}}\n",
        "checks.missing_field",
        "checks[0].data.interval",
    ),
    (
        "a report without its stamp",
        "  - {metric: oee(cut), data: {entity: Cut, signal: s, kind: reported, interval: 1h}, threshold: {absolute: 2%}}\n",
        "checks.missing_field",
        "checks[0].data.stamped",
    ),
    (
        "a share threshold as a rate",
        "  - {metric: setup_share(cut), data: {entity: Cut, signal: s, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 5 parts/h}}\n",
        "checks.not_allowed",
        "checks[0].threshold.absolute",
    ),
    (
        "the number of setups",
        "  - {metric: setups(cut), data: {entity: Cut, signal: s, kind: reported, interval: 1h, stamped: end}, threshold: {absolute: 1 parts}}\n",
        "checks.not_comparable",
        "checks[0].metric",
    ),
];

/// `factor_only_for_oee` and the other errors of the kind and key (ADR-0039 §10): each
/// names its field, what was found, what is allowed and an example.
#[test]
fn factor_only_for_oee() {
    let mut wrong = Vec::new();
    for (name, entries, error, path) in ERRORS {
        let (failure, _) = compared(DAYS, &[], "", &checks("", entries));
        let Err(failure) = failure else {
            wrong.push(format!("{name}: accepted"));
            continue;
        };
        let line = &failure.diagnostics[0];
        let complete = line.found.is_some() && line.allowed.is_some() && line.example.is_some();
        if failure.class != FailureClass::Invalid
            || line.type_name != *error
            || line.path.as_deref() != Some(path)
            || !complete
        {
            wrong.push(format!("{name}: {line:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A factor or share the model holds constant meets ADR-0042 §4: with no Inspection,
/// quality is 1 in every shift of every replication, and with no setups the setup share
/// is 0, while the plant's figures vary from shift to shift. Each is judged on the
/// plant's spread alone, `measured_only`, not left `not_judged` for `no_spread`, with
/// the warning `compare.measured_varies_more` and the assumption it rests on.
#[test]
fn a_share_the_model_holds_constant_is_judged_on_the_plants_spread() {
    let csv = "2026-03-02T11:00:00Z,Cut,quality,99,%\n\
               2026-03-02T14:00:00Z,Cut,quality,97,%\n\
               2026-03-02T11:00:00Z,Cut,setup,1,%\n\
               2026-03-02T14:00:00Z,Cut,setup,3,%\n";
    let entries = format!(
        "{}{}",
        reported("oee(cut)", "factor: quality, ", "quality", "2h", "end"),
        reported("setup_share(cut)", "", "setup", "2h", "end"),
    );
    let (document, result) = compared(
        SHIFTS,
        &[1, 2, 3, 4, 5],
        csv,
        &checks("periods: {calendar: plan, shifts: [a, b, c]}\n", &entries),
    );
    let document = document.unwrap();
    for (c, (factor, held, measured)) in [
        (Some("quality"), 1.0, f64::midpoint(0.99, 0.97)),
        (None, 0.0, f64::midpoint(0.01, 0.03)),
    ]
    .into_iter()
    .enumerate()
    {
        // The model's value is the same in each compared shift of every replication.
        for number in [1, 2] {
            let shift = result
                .shifts
                .iter()
                .flatten()
                .find(|s| s.number == number)
                .unwrap();
            let values = row(&shift.metrics, factor)
                .per_replication
                .as_ref()
                .unwrap();
            assert!(
                values
                    .values
                    .iter()
                    .all(|v| v.and_then(Scalar::as_f64) == Some(held)),
                "{factor:?} in shift {number}"
            );
        }
        let check = &document.checks[c];
        assert_eq!(check.simulated.value, Some(held), "{factor:?}");
        assert!(close(check.measured.value, measured), "{factor:?}");
        let method = check.gap.as_ref().and_then(|g| g.method.as_deref());
        assert_eq!(method, Some("measured_only"), "{factor:?}: {check:?}");
        assert_ne!(check.verdict, "not_judged", "{factor:?}: {check:?}");
        let warned = document.warnings.iter().any(|w| {
            w.type_name == "compare.measured_varies_more"
                && w.path.as_deref() == Some(&format!("checks[{c}]"))
        });
        assert!(warned, "{factor:?}: {:?}", document.warnings);
    }
    assert!(
        document.error_rate.assumes.iter().any(|a| a.starts_with(
            "oee(cut) quality, setup_share(cut): the model holds this value constant"
        )),
        "{:?}",
        document.error_rate.assumes
    );
}

/// The `assumes` lines come in one order: how the values are judged (the shifts, a
/// value the model holds constant), then what the two sides are taken to mean (an OEE
/// figure's conventions).
#[test]
fn the_assumptions_come_in_one_order() {
    let csv = "2026-03-02T11:00:00Z,Cut,quality,99,%\n2026-03-02T14:00:00Z,Cut,quality,97,%\n";
    let (document, _) = compared(
        SHIFTS,
        &[1, 2, 3],
        csv,
        &checks(
            "periods: {calendar: plan, shifts: [a, b, c]}\n",
            &reported("oee(cut)", "factor: quality, ", "quality", "2h", "end"),
        ),
    );
    let assumes = document.unwrap().error_rate.assumes;
    let kinds: Vec<&str> = assumes
        .iter()
        .map(|a| {
            if a.starts_with("the measured shifts") {
                "shifts"
            } else if a.starts_with("oee(cut) quality: the model holds this value constant") {
                "constant"
            } else if a.starts_with("planned time") {
                "planned time"
            } else if a.starts_with("a scrap or rework") {
                "scrap"
            } else {
                "other"
            }
        })
        .collect();
    assert_eq!(
        kinds,
        ["shifts", "constant", "planned time", "scrap"],
        "{assumes:?}"
    );
}

/// The stops a comparison names are those that count as a loss on the calendar the
/// checked component follows, each once, in the calendar's order (ADR-0041 §9): none
/// to name for a component on no calendar or on one without planned stops, and "none"
/// for one whose stops are all planned downtime.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn loss_stops_are_those_of_the_calendar_followed() {
    use taktsim_components::{Domain, Flow};
    let stop = |name: &str, from: &str, counts: &str| {
        let to = later(from);
        format!(
            "{{stop: {name}, window: {{from: \"{from}\", to: \"{to}\"}}, after: 0s, duration: 10min, counts_as: {counts}}}"
        )
    };
    let calendar = |id: &str, stops: [String; 2]| {
        format!(
            "{{id: {id}, type: ShiftCalendar, pattern: [\
             {{shift: early, days: [mon], from: \"06:00\", to: \"10:00\", planned_stops: [{}]}}, \
             {{shift: late, days: [mon], from: \"12:00\", to: \"16:00\", planned_stops: [{}]}}]}}",
            stops[0], stops[1]
        )
    };
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: m}}\n\
         experiment: {{type: terminating, horizon: 12h, start: \"2026-03-02T06:00:00Z\"}}\n\
         components: [{}, {}, {}, {{id: source, type: Source, interarrival: 1min}}, \
         {{id: cut, type: Machine, cycle_time: 30s}}, {{id: weld, type: Machine, cycle_time: 30s}}, \
         {{id: pack, type: Machine, cycle_time: 30s}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, cut, weld, pack, sink]]\n\
         shifts: [{{calendar: one, applies_to: [cut], work: pause}}, \
         {{calendar: two, applies_to: [weld], work: pause}}, \
         {{calendar: three, applies_to: [pack], work: pause}}]\n",
        calendar(
            "one",
            [
                stop("wash", "07:00", "loss"),
                stop("meeting", "13:00", "planned_downtime")
            ]
        ),
        calendar(
            "two",
            [
                stop("clean", "07:00", "loss"),
                stop("clean", "13:00", "loss")
            ]
        ),
        calendar(
            "three",
            [
                stop("meeting", "07:00", "planned_downtime"),
                stop("meeting", "13:00", "planned_downtime")
            ]
        ),
    );
    let registry = taktsim_components::standard().unwrap();
    let loader = taktsim_model::Loader::new(registry.catalog());
    let model = loader.load_str(&yaml, Format::Yaml).unwrap();
    let document = model.document();
    let of = |id: &str| {
        let entry = document.components().iter().find(|c| c.id() == id).unwrap();
        Flow::loss_stops(document, entry)
    };
    assert_eq!(of("cut"), Some(vec!["wash".to_owned()]));
    assert_eq!(of("weld"), Some(vec!["clean".to_owned()]));
    assert_eq!(of("pack"), Some(vec![]));
    assert_eq!(of("source"), None);
    let plain = loader.load_str(DAYS, Format::Yaml).unwrap();
    let cut = &plain.document().components()[1];
    assert_eq!(Flow::loss_stops(plain.document(), cut), None);

    // A comparison of `cut` and `weld` names the stops of both calendars, of `pack` none.
    let lines = |ids: &[&str]| -> Vec<String> {
        let entries: String = ids
            .iter()
            .map(|id| reported(&format!("oee({id})"), "", id, "12h", "end"))
            .collect();
        let (document, _) = compared(&yaml, &[], "", &checks("", &entries));
        document
            .unwrap()
            .error_rate
            .assumes
            .into_iter()
            .filter(|l| l.starts_with("planned stops"))
            .collect()
    };
    let line = |names: &str| {
        vec![format!(
            "planned stops are outside planned time, except those that count as a loss: {names} (ADR-0041 §5)"
        )]
    };
    assert_eq!(lines(&["cut", "weld"]), line("wash, clean"));
    assert_eq!(lines(&["pack"]), line("none"));
}

/// An hour after `hh:mm`.
fn later(clock: &str) -> String {
    let hour: u32 = clock[..2].parse().unwrap_or_default();
    format!("{:02}{}", hour + 1, &clock[2..])
}

fn try_it(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/compare/try-it")
        .join(name)
}

/// The welder's OEE and availability "as the plant reports them", for docs/try-it.md
/// step 18: five runs of step 14's line, one per day from Monday 2 March 2026, in which
/// the plant counts the welder's speed against a rated 40 s (`ideal_cycle_time: 40s`),
/// each figure rounded to a tenth of a point and stamped at the shift's end, 14:00.
/// Set `TAKTSIM_RECORD=1` to write it again after an intended engine change.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn the_try_it_oee_is_recorded() {
    let model = std::fs::read_to_string(try_it("line.yaml")).unwrap();
    let plant = model.replace("mttr: 10min}", "mttr: 10min, ideal_cycle_time: 40s}");
    assert_ne!(plant, model);
    let registry = taktsim_components::standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let mut csv = HEADER.to_owned();
    for (day, seed) in (101..=105).enumerate() {
        let response = run(
            &registry,
            ModelSource::Text(&plant, Format::Yaml),
            &RunRequest {
                seeds: &[seed],
                ..RunRequest::new()
            },
            &store,
        )
        .unwrap();
        let metric = response
            .result
            .metrics
            .iter()
            .find(|m| m.name == "oee(weld)")
            .unwrap();
        for signal in ["oee", "availability"] {
            let value = metric
                .values
                .iter()
                .find(|v| {
                    v.labels
                        .as_ref()
                        .and_then(|l| l.get("factor"))
                        .map(String::as_str)
                        == Some(signal)
                })
                .and_then(|v| v.value.as_f64())
                .unwrap();
            writeln!(
                csv,
                "2026-03-0{}T14:00:00+01:00,Weld,{signal},{:.1},%",
                day + 2,
                value * 100.0
            )
            .unwrap();
        }
    }
    let path = try_it("oee.csv");
    if std::env::var_os("TAKTSIM_RECORD").is_some() {
        std::fs::write(&path, &csv).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == csv,
        "benchmarks/compare/try-it/oee.csv is stale; write it again with\n  \
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-run --test compare_reported -E 'test(the_try_it_oee)'"
    );
}
