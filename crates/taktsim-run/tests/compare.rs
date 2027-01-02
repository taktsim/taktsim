//! `compare` (ADR-0036): each kind of data against values worked out by hand, every
//! row used or listed once, provenance, determinism, and nothing written.

mod support;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use proptest::prelude::*;
use support::TempDir;
use taktsim_model::Format;
use taktsim_run::{
    CompareRequest, CompareResponse, ComparisonDocument, Failure, FailureClass, ModelSource,
    ObservationSource, RunId, RunRequest, Store, StoredId, compare, run,
};

/// Two machines and a buffer, drawing nothing, one hour from a start in UTC.
const MODEL: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
    components: [{id: source, type: Source, interarrival: 1min}, {id: cut, type: Machine, cycle_time: 30s}, \
    {id: buf, type: Buffer, capacity: 5 parts}, {id: weld, type: Machine, cycle_time: 40s}, {id: sink, type: Sink}]\n\
    flow: [[source, cut, buf, weld, sink]]\n";

const HEADER: &str = "timestamp,entity,signal,value,unit\n";

/// Runs `model` into `store`, giving its run id.
#[allow(clippy::unwrap_used)] // Test helper.
fn stored(store: &Store, model: &str) -> RunId {
    let registry = taktsim_components::standard().unwrap();
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &RunRequest::new(),
        store,
    )
    .unwrap();
    response.result.runs[0].run_id.clone().unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn compare_with(
    store: &Store,
    id: &RunId,
    csv: &str,
    checks: &str,
) -> Result<CompareResponse, Failure> {
    let registry = taktsim_components::standard().unwrap();
    let id = StoredId::Run(id.clone());
    compare(
        &registry,
        store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(csv),
            checks: ModelSource::Text(checks, Format::Yaml),
        },
    )
}

/// The comparison of `csv` under `checks` against a fresh run of `MODEL`.
#[allow(clippy::unwrap_used)] // Test helper.
fn comparison(csv: &str, checks: &str) -> ComparisonDocument {
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(&store, MODEL);
    let response = compare_with(&store, &id, &format!("{HEADER}{csv}"), checks).unwrap();
    assert_eq!(response.text, response.result.to_text());
    response.result
}

#[allow(clippy::unwrap_used)] // Test helper.
fn failure(csv: &str, checks: &str) -> Failure {
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(&store, MODEL);
    compare_with(&store, &id, &format!("{HEADER}{csv}"), checks).unwrap_err()
}

fn checks(periods: &str, entries: &str) -> String {
    format!("format: taktsim-checks/1\n{periods}checks:\n{entries}")
}

/// Each group of unused rows as `(reason, entity, signal, count)`.
fn unused(document: &ComparisonDocument) -> Vec<(String, String, String, u64)> {
    document
        .unused
        .iter()
        .map(|g| {
            (
                g.reason.clone(),
                g.entity.clone(),
                g.signal.clone(),
                g.count,
            )
        })
        .collect()
}

fn group(reason: &str, entity: &str, signal: &str, count: u64) -> (String, String, String, u64) {
    (reason.into(), entity.into(), signal.into(), count)
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-12)
}

#[test]
fn events_count_in_closed_windows_and_the_earlier_period() {
    // Periods every 2h, one hour each: [06:00, 07:00] and [08:00, 09:00].
    let csv = "2026-03-02T05:00:00Z,Line,good,1,parts\n\
               2026-03-02T06:30:00Z,Line,good,10,parts\n\
               2026-03-02T07:00:00Z,Line,good,20,parts\n\
               2026-03-02T07:30:00Z,Line,good,5,parts\n\
               2026-03-02T08:00:00Z,Line,good,30,parts\n\
               2026-03-02T09:00:00Z,Line,good,40,parts\n\
               2026-03-02T10:00:00Z,Line,good,2,parts\n\
               2026-03-02T08:10:00Z,M3,temperature,61,1\n\
               2026-03-02T08:20:00Z,Line,good,,parts\n\
               2026-03-02T08:30:00Z,Line,good,-3,parts\n";
    let document = comparison(
        csv,
        &checks(
            "periods: {every: 2h, count: 2}\n",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        ),
    );
    let values = &document.checks[0].measured.values;
    assert!(close(values[0], 30.0 / 3600.0), "{values:?}");
    assert!(close(values[1], 70.0 / 3600.0), "{values:?}");
    assert_eq!(document.against.observations.rows, 10);
    assert_eq!(document.against.observations.used, 4);
    assert_eq!(
        unused(&document),
        [
            group("missing_value", "Line", "good", 1),
            group("implausible", "Line", "good", 1),
            group("unmapped", "M3", "temperature", 1),
            group("before_start", "Line", "good", 1),
            group("after_end", "Line", "good", 1),
            group("between_periods", "Line", "good", 1),
        ]
    );
    let periods: Vec<(u32, &str, &str, u64)> = document
        .periods
        .iter()
        .map(|p| (p.index, p.from.as_str(), p.to.as_str(), p.rows))
        .collect();
    assert_eq!(
        periods,
        [
            (0, "2026-03-02T06:00:00Z", "2026-03-02T07:00:00Z", 2),
            (1, "2026-03-02T08:00:00Z", "2026-03-02T09:00:00Z", 5),
        ]
    );
}

#[test]
fn every_period_on_the_boundary_counts_in_the_earlier_one() {
    // `every` equal to the horizon: a row at 07:00 ends period 0, not starts period 1.
    let csv = "2026-03-02T06:30:00Z,Line,good,10,parts\n\
               2026-03-02T07:00:00Z,Line,good,20,parts\n\
               2026-03-02T07:30:00Z,Line,good,30,parts\n";
    let document = comparison(
        csv,
        &checks(
            "periods: {every: 1h, count: 2}\n",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        ),
    );
    let values = &document.checks[0].measured.values;
    assert!(close(values[0], 30.0 / 3600.0), "{values:?}");
    assert!(close(values[1], 30.0 / 3600.0), "{values:?}");
}

#[test]
fn interval_counts_must_cover_the_window_exactly() {
    let csv = "2026-03-02T06:30:00Z,Line,good,10,parts\n\
               2026-03-02T07:00:00Z,Line,good,20,parts\n\
               2026-03-02T08:15:00Z,Line,good,6,parts\n\
               2026-03-02T08:45:00Z,Line,good,5,parts\n";
    let document = comparison(
        csv,
        &checks(
            "periods: {every: 2h, count: 2}\n",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: interval_counts, interval: 30min, stamped: end}, threshold: {relative: 5%}}\n",
        ),
    );
    let measured = &document.checks[0].measured;
    assert!(close(measured.values[0], 30.0 / 3600.0), "{measured:?}");
    assert_eq!(measured.values[1], None);
    let undefined = measured.undefined.as_ref().unwrap();
    assert_eq!(
        (undefined[0].period, undefined[0].reason.as_str()),
        (1, "gap")
    );
    assert_eq!(
        unused(&document),
        [
            group("straddles_window", "Line", "good", 1),
            group("period_undefined", "Line", "good", 1),
        ]
    );
}

#[test]
fn a_counter_needs_both_bounds_and_never_decreases() {
    let csv = "2026-03-02T06:00:00Z,Line,count,100,parts\n\
               2026-03-02T06:30:00Z,Line,count,130,parts\n\
               2026-03-02T07:00:00Z,Line,count,160,parts\n\
               2026-03-02T08:00:00Z,Line,count,200,parts\n\
               2026-03-02T08:30:00Z,Line,count,190,parts\n\
               2026-03-02T09:00:00Z,Line,count,260,parts\n\
               2026-03-02T10:00:00Z,Line,count,300,parts\n\
               2026-03-02T10:30:00Z,Line,count,320,parts\n";
    let document = comparison(
        csv,
        &checks(
            "periods: {every: 2h, count: 3}\n",
            "  - {metric: throughput(sink), data: {entity: Line, signal: count, kind: counter}, threshold: {relative: 5%}}\n",
        ),
    );
    let measured = &document.checks[0].measured;
    assert!(close(measured.values[0], 60.0 / 3600.0), "{measured:?}");
    assert_eq!(&measured.values[1..], [None, None]);
    let reasons: Vec<(u32, &str)> = measured
        .undefined
        .as_ref()
        .unwrap()
        .iter()
        .map(|u| (u.period, u.reason.as_str()))
        .collect();
    assert_eq!(
        reasons,
        [(1, "counter_decreased"), (2, "no_reading_at_bound")]
    );
    assert_eq!(
        unused(&document),
        [group("period_undefined", "Line", "count", 5)]
    );
}

/// The state-share check of `ignored_codes_leave_their_time_out`.
const SHARES: &str = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
    states: {\"1\": busy, \"2\": [idle, starved], \"3\": down}, ignore_codes: {\"9\": break}, threshold: {absolute: 2%}}\n";

#[test]
fn ignored_codes_leave_their_time_out() {
    // 06:00-06:20 busy (held from 05:50), 06:20 idle for no time then down to 06:40,
    // a break to 06:50, busy to 07:00: 50 counted minutes.
    let csv = "2026-03-02T05:50:00Z,Cut,state,1,1\n\
               2026-03-02T06:20:00Z,Cut,state,2,1\n\
               2026-03-02T06:20:00Z,Cut,state,3,1\n\
               2026-03-02T06:40:00Z,Cut,state,9,1\n\
               2026-03-02T06:50:00Z,Cut,state,1,1\n";
    let document = comparison(csv, &checks("", SHARES));
    let shares: Vec<(Option<u64>, Option<f64>)> = document
        .checks
        .iter()
        .map(|c| (c.row.code, c.measured.values[0]))
        .collect();
    assert_eq!(shares.len(), 3);
    assert!(
        close(shares[0].1, 0.6) && shares[0].0 == Some(1),
        "{shares:?}"
    );
    assert!(
        close(shares[1].1, 0.0) && shares[1].0 == Some(2),
        "{shares:?}"
    );
    assert!(
        close(shares[2].1, 0.4) && shares[2].0 == Some(3),
        "{shares:?}"
    );
    assert_eq!(document.checks[0].measured.ignored, Some(vec![600.0]));
    assert!(
        document
            .error_rate
            .assumes
            .iter()
            .any(|a| a.contains("codes 9 of Cut")),
        "{:?}",
        document.error_rate.assumes
    );
    // The states of the type named by no code are listed, not failed.
    let not_compared: Vec<&str> = document
        .not_compared
        .iter()
        .map(|n| n.state.as_str())
        .collect();
    assert_eq!(not_compared, ["blocked", "setup"]);
}

/// A state-share row: its code, its codes when several, its first measured value.
type Row = (Option<u64>, Option<Vec<u64>>, Option<f64>);

/// ADR-0046 (issue #136): two codes that stand for the same states are one row, its
/// share the time under either; its code is the lowest, and `codes` lists both.
#[test]
fn codes_for_the_same_states_are_read_as_one() {
    // 06:00-06:20 busy (held from 05:50), down under code 3 to 06:30 and under code 8
    // to 06:40, a break to 06:50, busy to 07:00: 50 counted minutes, 20 of them down.
    let csv = "2026-03-02T05:50:00Z,Cut,state,1,1\n\
               2026-03-02T06:20:00Z,Cut,state,3,1\n\
               2026-03-02T06:30:00Z,Cut,state,8,1\n\
               2026-03-02T06:40:00Z,Cut,state,9,1\n\
               2026-03-02T06:50:00Z,Cut,state,1,1\n";
    // Code 8 is written before code 3, and the two lists name `down` alike.
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
        states: {\"1\": busy, \"8\": [down], \"2\": [idle, starved], \"3\": down}, ignore_codes: {\"9\": break}, threshold: {absolute: 2%}}\n";
    let document = comparison(csv, &checks("", entry));
    let rows: Vec<Row> = document
        .checks
        .iter()
        .map(|c| (c.row.code, c.row.codes.clone(), c.measured.values[0]))
        .collect();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        close(rows[0].2, 0.6) && rows[0].0 == Some(1) && rows[0].1.is_none(),
        "{rows:?}"
    );
    assert!(close(rows[1].2, 0.0) && rows[1].0 == Some(2), "{rows:?}");
    assert!(
        close(rows[2].2, 0.4) && rows[2].0 == Some(3) && rows[2].1 == Some(vec![3, 8]),
        "{rows:?}"
    );
    assert_eq!(document.checks[2].row.states, Some(vec!["down".to_owned()]));
    // Every row is used but the break, which is listed with its label: code 8 is
    // mapped.
    assert_eq!(document.against.observations.used, 4);
    assert!(document.unused.iter().all(|g| g.reason == "ignored_code"));
    let text = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full);
    assert!(
        text.contains("  state_shares(cut) codes 3, 8 (down): "),
        "{text}"
    );
    // The document reads back with the new key.
    let read =
        taktsim_model::decode_str::<ComparisonDocument>(&document.to_text(), Format::Json).unwrap();
    assert_eq!(read.checks[2].row.codes, Some(vec![3, 8]));
}

/// ADR-0046: a state under two codes with different states is still refused, and the
/// example shows how to read two codes as one.
#[test]
fn a_state_under_two_codes_with_different_states_is_refused() {
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
        states: {\"6\": idle, \"8\": [idle, starved]}, threshold: {absolute: 2%}}\n";
    let failure = failure("2026-03-02T06:00:00Z,Cut,state,6,1\n", &checks("", entry));
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "checks.duplicate");
    assert_eq!(line.path.as_deref(), Some("checks[0].states[\"8\"]"));
    assert_eq!(
        line.example.as_deref(),
        Some("states: {\"6\": idle, \"8\": idle}")
    );
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
        states: {\"6\": [idle, idle]}, threshold: {absolute: 2%}}\n";
    let twice = crate::failure("2026-03-02T06:00:00Z,Cut,state,6,1\n", &checks("", entry));
    let line = &twice.diagnostics[0];
    assert_eq!(line.type_name, "checks.duplicate");
    assert_eq!(line.message, "state `idle` is named twice under code 6");
    assert_eq!(line.example.as_deref(), Some("states: {\"6\": idle}"));
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
        states: {\"6\": [idle, starved, idle]}, threshold: {absolute: 2%}}\n";
    let twice = crate::failure("2026-03-02T06:00:00Z,Cut,state,6,1\n", &checks("", entry));
    assert_eq!(
        twice.diagnostics[0].example.as_deref(),
        Some("states: {\"6\": [idle, starved]}")
    );
}

/// The codes zero on both sides are one line per check, after its other values: two
/// adjacent checks each get their own line (issue #150), and a row of several codes
/// (ADR-0046) is kept apart from the others by `; `. Two checks of one metric cannot
/// occur: the checks file refuses them (`checks.duplicate`).
#[test]
fn zero_codes_are_one_line_per_check() {
    // Neither machine is ever down (no failures) nor blocked (each keeps up); both are
    // busy all hour in the data, which has a row in the hour for each.
    let mut csv = String::new();
    for time in ["05:50", "06:10", "06:20", "06:30", "06:40", "06:50"] {
        for entity in ["Cut", "Weld"] {
            let _ = writeln!(csv, "2026-03-02T{time}:00Z,{entity},state,1,1");
        }
    }
    let csv = csv.as_str();
    let states = "{\"1\": busy, \"2\": idle, \"3\": down, \"4\": blocked}";
    let entry = |id: &str, entity: &str, states: &str| {
        format!(
            "  - {{metric: state_shares({id}), data: {{entity: {entity}, signal: state, kind: held}}, \
             states: {states}, threshold: {{absolute: 2%}}}}\n"
        )
    };
    // `weld`'s `down` is under two codes, one row (ADR-0046).
    let merged = "{\"1\": busy, \"2\": idle, \"3\": down, \"8\": down, \"4\": blocked}";
    let both = format!(
        "{}{}",
        entry("cut", "Cut", states),
        entry("weld", "Weld", merged)
    );
    let document = comparison(csv, &checks("", &both));
    let text = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full);
    // Each check's folded line follows its last other value; `weld` is never idle
    // either, in the model and in the data.
    let lines: Vec<&str> = text.lines().collect();
    let folded = [
        (
            "  state_shares(cut) code 2 (idle)",
            "  state_shares(cut): codes 3 (down), 4 (blocked) are 0 on both sides",
        ),
        (
            "  state_shares(weld) code 1 (busy)",
            "  state_shares(weld): codes 2 (idle); 3, 8 (down); 4 (blocked) are 0 on both sides",
        ),
    ];
    for (before, line) in folded {
        let at = lines
            .iter()
            .position(|l| *l == line)
            .unwrap_or_else(|| panic!("{text}"));
        assert!(lines[at - 1].starts_with(before), "{text}");
    }
    assert!(!text.contains("code 3 (down): simulated"), "{text}");
    // The same metric twice is refused, so no two checks can share a line.
    let twice = format!(
        "{}{}",
        entry("cut", "Cut", states),
        entry("cut", "Weld", states)
    );
    let refused = failure(csv, &checks("", &twice));
    assert_eq!(refused.diagnostics[0].type_name, "checks.duplicate");
}

#[test]
fn an_ignored_row_is_unused_with_its_label() {
    let csv = "2026-03-02T05:50:00Z,Cut,state,1,1\n\
               2026-03-02T06:40:00Z,Cut,state,9,1\n\
               2026-03-02T06:50:00Z,Cut,state,1,1\n";
    let document = comparison(csv, &checks("", SHARES));
    let ignored: Vec<_> = document
        .unused
        .iter()
        .map(|g| {
            (
                g.reason.as_str(),
                g.code,
                g.label.as_deref(),
                g.count,
                g.first_row,
            )
        })
        .collect();
    assert_eq!(ignored, [("ignored_code", Some(9), Some("break"), 1, 3)]);
    assert_eq!(document.against.observations.used, 2);
}

/// A state share's rows come from `states`, not from a label (ADR-0047 §2): the
/// refusal says where they come from.
#[test]
fn a_state_label_on_state_shares_points_to_states() {
    let entry = "  - {metric: \"state_shares(cut)[state=busy]\", data: {entity: Cut, signal: state, kind: held}, \
        states: {\"1\": busy}, threshold: {absolute: 2%}}\n";
    let failure = failure("2026-03-02T06:00:00Z,Cut,state,1,1\n", &checks("", entry));
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "checks.not_allowed");
    assert_eq!(line.path.as_deref(), Some("checks[0].metric"));
    assert_eq!(line.found.as_deref(), Some("[state=busy]"));
    assert!(
        line.allowed
            .as_deref()
            .unwrap_or_default()
            .contains("`states`"),
        "{line:?}"
    );
    assert_eq!(line.example.as_deref(), Some("state_shares(cut)"));
}

#[test]
fn a_code_in_both_lists_is_refused() {
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
        states: {\"1\": busy}, ignore_codes: {\"1\": break}, threshold: {absolute: 2%}}\n";
    let failure = failure("2026-03-02T06:00:00Z,Cut,state,1,1\n", &checks("", entry));
    assert_eq!(failure.class, FailureClass::Invalid);
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "checks.duplicate");
    assert_eq!(line.path.as_deref(), Some("checks[0].ignore_codes[\"1\"]"));
}

#[test]
fn held_levels_are_time_weighted_and_need_a_value_at_the_start() {
    let entry = "  - {metric: wip(buf), data: {entity: Buffer, signal: level, kind: held}, threshold: {absolute: 1 parts}}\n";
    let csv = "2026-03-02T06:00:00Z,Buffer,level,2,parts\n\
               2026-03-02T06:30:00Z,Buffer,level,4,parts\n\
               2026-03-02T08:30:00Z,Buffer,level,1,parts\n";
    let document = comparison(csv, &checks("periods: {every: 2h, count: 3}\n", entry));
    let measured = &document.checks[0].measured;
    assert!(close(measured.values[0], 3.0), "{measured:?}");
    // Period 1 is held at 4 from 06:30 until 08:30, then 1: 2.5. Period 2 has no row.
    assert!(close(measured.values[1], 2.5), "{measured:?}");
    assert_eq!(measured.values[2], None);
    let undefined = measured.undefined.as_ref().unwrap();
    assert_eq!(
        (undefined[0].period, undefined[0].reason.as_str()),
        (2, "no_rows")
    );
    // Nothing at or before the start: the level is unknown.
    let csv = "2026-03-02T06:30:00Z,Buffer,level,4,parts\n";
    let document = comparison(csv, &checks("", entry));
    let undefined = document.checks[0].measured.undefined.clone().unwrap();
    assert_eq!(undefined[0].reason, "unknown_at_start");
    assert_eq!(document.checks[0].verdict, "not_judged");
    // No value judged with an interval: no level per value (ADR-0047 §3).
    assert_eq!(document.error_rate.judged, 0);
    assert_eq!(document.error_rate.per_value, None);
    assert!(
        !document.to_text().contains("per_value"),
        "{}",
        document.to_text()
    );
    assert_eq!(
        document.checks[0].reason.as_deref(),
        Some("no_measured_value")
    );
    assert_eq!(
        unused(&document),
        [group("period_undefined", "Buffer", "level", 1)]
    );
}

#[test]
fn rows_contradicting_the_checks_file_are_errors() {
    let entries = format!(
        "{SHARES}  - {{metric: throughput(sink), data: {{entity: Line, signal: good, kind: events}}, threshold: {{relative: 5%}}}}\n"
    );
    let failure = failure(
        "2026-03-02T06:00:00Z,Cut,state,7,1\n2026-03-02T06:10:00Z,Line,good,3,s\n",
        &checks("", &entries),
    );
    let lines: Vec<(&str, Option<&str>)> = failure
        .diagnostics
        .iter()
        .map(|d| (d.type_name.as_str(), d.path.as_deref()))
        .collect();
    assert_eq!(
        lines,
        [
            ("compare.unmapped_state", Some("observations[2].value")),
            ("compare.unit_mismatch", Some("observations[3].unit")),
        ]
    );
    assert!(
        failure
            .diagnostics
            .iter()
            .all(|d| d.example.is_some() && d.found.is_some())
    );
}

#[test]
fn a_malformed_csv_names_its_row_and_column() {
    let entry = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    let failure = failure(
        "2026-03-02T06:00:00,Line,good,3,parts\n",
        &checks("", entry),
    );
    assert_eq!(failure.class, FailureClass::Invalid);
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "observations.timestamp");
    assert_eq!(line.path.as_deref(), Some("observations[2].timestamp"));
    assert_eq!(line.line, Some(2));
}

#[test]
fn a_model_without_start_is_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(
        &store,
        &MODEL.replace(", start: \"2026-03-02T06:00:00Z\"", ""),
    );
    let entry = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    let failure = compare_with(&store, &id, HEADER, &checks("", entry)).unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    assert_eq!(failure.diagnostics[0].type_name, "compare.no_start");
}

/// The stored result of run `id`, to damage.
fn result_path(dir: &TempDir, id: &RunId) -> std::path::PathBuf {
    dir.path()
        .join("store")
        .join("runs")
        .join(id.as_str())
        .join("result.json")
}

#[allow(clippy::unwrap_used)] // Test helper.
fn refused(edit: impl Fn(&str) -> String) -> Failure {
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(&store, MODEL);
    let path = result_path(&dir, &id);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, edit(&text)).unwrap();
    let entry = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    compare_with(&store, &id, HEADER, &checks("", entry)).unwrap_err()
}

#[test]
fn a_result_without_provenance_is_refused() {
    let failure = refused(|text| {
        let mut json = taktsim_model::parse(text, Format::Json).unwrap().to_json();
        if let taktsim_model::Json::Object(map) = &mut json {
            map.remove("provenance");
        }
        json.to_pretty()
    });
    assert_eq!(failure.class, FailureClass::Invalid);
    assert_eq!(failure.diagnostics[0].type_name, "compare.provenance");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("<id>"));
    let failure = refused(|text| text.replacen("\"platform\":", "\"platform_was\":", 1));
    assert_eq!(failure.diagnostics[0].type_name, "compare.provenance");
}

#[test]
fn a_stored_result_that_is_not_its_run_exits_2() {
    // A wrong model hash, and a result filed under another run's id.
    let failure = refused(|text| {
        let at = text.find("\"model_hash\": \"").unwrap() + "\"model_hash\": \"".len();
        let digit = if &text[at..=at] == "0" { "1" } else { "0" };
        format!("{}{digit}{}", &text[..at], &text[at + 1..])
    });
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(failure.diagnostics[0].type_name, "run.stored_run_differs");
    let failure = refused(|text| text.replacen("\"seeds\": []", "\"seeds\": [3]", 1));
    assert_eq!(failure.class, FailureClass::RunFailed);
}

#[test]
fn an_unknown_id_is_refused() {
    let dir = TempDir::new();
    let store = dir.store();
    let id: RunId = format!("taktsim-core-{}", "a".repeat(64)).parse().unwrap();
    let failure = compare_with(&store, &id, HEADER, "format: taktsim-checks/1\n").unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "store.unknown_id");
}

/// Every file below `dir` with its bytes.
#[allow(clippy::unwrap_used)] // Test helper.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(path.display().to_string(), std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[test]
fn the_same_inputs_give_the_same_bytes_and_a_comparison_writes_nothing() {
    let csv = format!("{HEADER}2026-03-02T06:30:00Z,Line,good,10,parts\n");
    let entry = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    let mut texts = Vec::new();
    for _ in 0..2 {
        let dir = TempDir::new();
        let store = dir.store();
        let id = stored(&store, MODEL);
        let before = files(dir.path());
        let response = compare_with(&store, &id, &csv, &checks("", entry)).unwrap();
        assert_eq!(files(dir.path()), before, "compare wrote nothing");
        texts.push(response.text);
    }
    assert_eq!(texts[0], texts[1]);
}

#[test]
fn start_changes_no_stream() {
    let hash = |model: &str| {
        let dir = TempDir::new();
        let registry = taktsim_components::standard().unwrap();
        let response = run(
            &registry,
            ModelSource::Text(model, Format::Yaml),
            &RunRequest::new(),
            &dir.store(),
        )
        .unwrap();
        response.result.runs[0].trace.as_ref().unwrap().stream_hash
    };
    let without = MODEL.replace(", start: \"2026-03-02T06:00:00Z\"", "");
    let other = MODEL.replace("2026-03-02T06:00:00Z", "2031-01-01T00:00:00+05:30");
    assert_eq!(hash(MODEL), hash(&without));
    assert_eq!(hash(MODEL), hash(&other));
}

/// One generated row: minutes from the start, entity, signal and value.
fn row() -> impl Strategy<Value = (i64, usize, usize, Option<u8>)> {
    (
        -60_i64..360,
        0_usize..3,
        0_usize..3,
        proptest::option::weighted(0.9, 0_u8..12),
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// ADR-0036 §9: `rows = used + Σ count`, and each group holds rows of its entity
    /// and signal.
    #[test]
    fn every_row_is_used_or_listed_once(
        rows in proptest::collection::vec(row(), 0..60),
        every in 1_u32..4,
        count in 1_u32..4,
        except_first in proptest::bool::ANY,
    ) {
        const ENTITIES: [&str; 3] = ["Cut", "Line", "Buffer"];
        const SIGNALS: [&str; 3] = ["state", "good", "level"];
        let mut csv = HEADER.to_owned();
        let mut keys = Vec::new();
        for (minutes, e, s, value) in &rows {
            let t = 1_772_431_200 + minutes * 60; // 2026-03-02T06:00:00Z
            let stamp = taktsim_units::instant::Timestamp::from_unix_nanos(t * 1_000_000_000);
            let (unit, value) = match s {
                0 => ("1", value.map(|v| (v % 4 + 1).to_string())),
                _ => ("parts", value.map(|v| v.to_string())),
            };
            writeln!(csv, "{stamp},{},{},{},{unit}", ENTITIES[*e], SIGNALS[*s], value.unwrap_or_default()).unwrap();
            keys.push((ENTITIES[*e], SIGNALS[*s]));
        }
        let except = if except_first && count > 1 { ", except: [0]" } else { "" };
        let checks = checks(
            &format!("periods: {{every: {every}h, count: {count}{except}}}\n"),
            concat!(
                "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, states: {\"1\": busy, \"2\": idle, \"3\": down}, ignore_codes: {\"4\": break}, threshold: {absolute: 2%}}\n",
                "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
                "  - {metric: wip(buf), data: {entity: Buffer, signal: level, kind: held}, threshold: {absolute: 1 parts}}\n",
            ),
        );
        let dir = TempDir::new();
        let store = dir.store();
        let id = stored(&store, MODEL);
        let document = compare_with(&store, &id, &csv, &checks).unwrap().result;
        let o = &document.against.observations;
        let listed: u64 = document.unused.iter().map(|g| g.count).sum();
        prop_assert_eq!(o.rows, rows.len() as u64);
        prop_assert_eq!(o.rows, o.used + o.unused);
        prop_assert_eq!(o.unused, listed);
        // ADR-0052 §2: the counts are of every value, what fails is said, and no
        // value of fewer than ten readings is decided.
        let c = &document.counts;
        let all = c.agrees + c.cannot_tell_yet + c.differs + c.not_judged;
        let beyond = document.checks.iter().filter(|e| e.gap_beyond_threshold == Some(true));
        let beyond = u32::try_from(beyond.count()).unwrap();
        prop_assert_eq!(document.gaps_beyond_threshold, Some(beyond));
        prop_assert_eq!(all as usize, document.checks.len());
        prop_assert_eq!(document.passed, document.failed_because.is_empty());
        let decided = document.checks.iter().any(|e| {
            matches!(e.verdict.as_str(), "agrees" | "differs")
                || e.reason.as_deref() == Some("not_shown_within")
        });
        prop_assert!(!decided || o.readings >= Some(10), "{:?}", o.readings);
        for group in &document.unused {
            for line in [group.first_row, group.last_row] {
                let (entity, signal) = keys[usize::try_from(line).unwrap() - 2];
                prop_assert_eq!((entity, signal), (group.entity.as_str(), group.signal.as_str()));
            }
        }
    }
}

fn try_it(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/try-it/measured-week")
        .join(name)
}

/// The "measured" week of docs/try-it.md step 5 is five runs of the step's line with
/// the welder's mean cycle time 55 s instead of 45 s: the parameter the reader finds
/// and fixes.
/// Set `TAKTSIM_RECORD=1` to write it again after an intended engine change.
#[test]
fn the_try_it_week_is_recorded() {
    use support::observations::{TRY_IT, observations_csv};
    let model = std::fs::read_to_string(try_it("line.yaml")).unwrap();
    let plant = model.replace("mean: 45s", "mean: 55s");
    assert_ne!(plant, model);
    let registry = taktsim_components::standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let runs: Vec<RunId> = (101..=105)
        .map(|seed| {
            let request = RunRequest {
                seeds: &[seed],
                ..RunRequest::new()
            };
            let response = run(
                &registry,
                ModelSource::Text(&plant, Format::Yaml),
                &request,
                &store,
            )
            .unwrap();
            response.result.runs[0].run_id.clone().unwrap()
        })
        .collect();
    let offset = taktsim_units::instant::UtcOffset::from_minutes(60).unwrap();
    let csv = observations_csv(
        &registry,
        &store,
        &runs,
        "2026-03-02T05:00:00Z".parse().unwrap(),
        "24h".parse().unwrap(),
        taktsim_units::instant::SourceOffset::Known(offset),
        &TRY_IT,
    );
    let path = try_it("week.csv");
    if std::env::var_os("TAKTSIM_RECORD").is_some() {
        std::fs::write(&path, &csv).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == csv,
        "benchmarks/try-it/measured-week/week.csv is stale; write it again with\n  \
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-run --test compare -E 'test(the_try_it_week)'"
    );
}

/// The block of `docs/tutorial.md` whose first line is `# <name>`, that line included.
#[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
fn tutorial_block(name: &str) -> String {
    let page = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/tutorial.md"),
    )
    .unwrap()
    .replace("\r\n", "\n");
    let first = format!("# {name}\n");
    let start = page
        .find(&format!("```yaml\n{first}"))
        .unwrap_or_else(|| panic!("docs/tutorial.md has no block `{first}`"))
        + "```yaml\n".len();
    let end = start + page[start..].find("```").unwrap();
    page[start..end].to_owned()
}

/// The two CSV files of the agent tutorial (docs/tutorial.md, ADR-0044 §2): one run
/// each of the page's fitted model, the plant, over 2 to 13 March 2026 (seed 101) and
/// 16 to 27 March 2026 (seed 102). Set `TAKTSIM_RECORD=1` to write them again after an
/// intended engine change, or a change of the page's `fitted.yaml`.
#[test]
fn the_tutorial_data_is_recorded() {
    use support::observations::{TUTORIAL, observations_csv};
    let plant = tutorial_block("fitted.yaml");
    let registry = taktsim_components::standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let offset = taktsim_units::instant::UtcOffset::from_minutes(60).unwrap();
    let mut stale = Vec::new();
    for (file, start, seed) in [
        ("fit-weeks.csv", "2026-03-02T06:00:00+01:00", 101_u64),
        ("check-weeks.csv", "2026-03-16T06:00:00+01:00", 102),
    ] {
        let text = plant.replace("2026-03-02T06:00:00+01:00", start);
        let response = run(
            &registry,
            ModelSource::Text(&text, Format::Yaml),
            &RunRequest {
                seeds: &[seed],
                ..RunRequest::new()
            },
            &store,
        )
        .unwrap();
        let id: RunId = response.result.runs[0].run_id.clone().unwrap();
        let csv = observations_csv(
            &registry,
            &store,
            &[id],
            start.parse().unwrap(),
            "24h".parse().unwrap(),
            taktsim_units::instant::SourceOffset::Known(offset),
            &TUTORIAL,
        );
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../benchmarks/tutorial")
            .join(file);
        if std::env::var_os("TAKTSIM_RECORD").is_some() {
            std::fs::write(&path, &csv).unwrap();
        }
        if std::fs::read_to_string(&path).unwrap_or_default() != csv {
            stale.push(file);
        }
    }
    assert!(
        stale.is_empty(),
        "benchmarks/tutorial/{stale:?} stale; write them again with\n  \
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-run --test compare -E 'test(the_tutorial_data)'"
    );
}

/// Each case: what it is, the checks of the file, the error and its path.
const ENTRY_ERRORS: &[(&str, &str, &str, &str)] = &[
    (
        "an interval count without its interval",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: interval_counts}, threshold: {relative: 5%}}\n",
        "checks.missing_field",
        "checks[0].data.interval",
    ),
    (
        "a threshold missing",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}}\n",
        "checks.missing_field",
        "checks[0].threshold",
    ),
    (
        "a component the KPI does not take",
        "  - {metric: state_shares(buf), data: {entity: Buffer, signal: state, kind: held}, states: {\"1\": busy}, threshold: {absolute: 2%}}\n",
        "checks.not_accepted",
        "checks[0].metric",
    ),
    (
        "two components in one check",
        "  - {metric: \"wip(buf, weld)\", data: {entity: Buffer, signal: level, kind: held}, threshold: {absolute: 1 parts}}\n",
        "checks.not_comparable",
        "checks[0].metric",
    ),
    (
        "a state twice under one code",
        "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, states: {\"1\": busy, \"2\": [idle, idle]}, threshold: {absolute: 2%}}\n",
        "checks.duplicate",
        "checks[0].states[\"2\"]",
    ),
    (
        "a merged code also ignored",
        "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, states: {\"1\": busy, \"6\": down, \"8\": down}, ignore_codes: {\"8\": break}, threshold: {absolute: 2%}}\n",
        "checks.duplicate",
        "checks[0].ignore_codes[\"8\"]",
    ),
    (
        "a state under two codes",
        "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, states: {\"1\": busy, \"2\": [idle, busy]}, threshold: {absolute: 2%}}\n",
        "checks.duplicate",
        "checks[0].states[\"2\"]",
    ),
    (
        "a metric twice",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n  - {metric: throughput(sink), data: {entity: Line, signal: count, kind: counter}, threshold: {relative: 5%}}\n",
        "checks.duplicate",
        "checks[1].metric",
    ),
    (
        "a threshold with both keys",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%, absolute: 1 parts/h}}\n",
        "checks.not_allowed",
        "checks[0].threshold",
    ),
    (
        "a threshold with neither key",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {}}\n",
        "checks.not_allowed",
        "checks[0].threshold",
    ),
    (
        "a rate threshold in a duration",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {absolute: 30s}}\n",
        "checks.not_allowed",
        "checks[0].threshold.absolute",
    ),
    (
        "an interval on events",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events, interval: 1h}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].data.interval",
    ),
    (
        "a stamp on a counter",
        "  - {metric: throughput(sink), data: {entity: Line, signal: count, kind: counter, stamped: end}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].data.stamped",
    ),
    (
        "a statistic of a throughput",
        "  - {metric: \"throughput(sink)[statistic=p90]\", data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].metric",
    ),
    (
        "a label no lead time row has",
        "  - {metric: \"lead_time(sink)[state=busy]\", data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].metric",
    ),
    (
        "two statistics for one lead time",
        "  - {metric: \"lead_time(sink)[statistic=p90,statistic=p50]\", data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].metric",
    ),
    (
        "a row in brackets not closed",
        "  - {metric: \"lead_time(sink)[statistic=p90\", data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n",
        "checks.metric_syntax",
        "checks[0].metric",
    ),
    (
        "the statistic as its own key, as before ADR-0047",
        "  - {metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, statistic: p90, threshold: {relative: 5%}}\n",
        "checks.unknown_field",
        "checks[0].statistic",
    ),
    (
        "states of a throughput",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, states: {\"1\": busy}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].states",
    ),
    (
        "states read as events",
        "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: events}, states: {\"1\": busy}, threshold: {absolute: 2%}}\n",
        "checks.not_allowed",
        "checks[0].data.kind",
    ),
    (
        "an interval of no length",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: interval_counts, interval: 0s, stamped: end}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].data.interval",
    ),
    (
        "state shares without states",
        "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, threshold: {absolute: 2%}}\n",
        "checks.missing_field",
        "checks[0].states",
    ),
    (
        "ignored codes of a throughput",
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, ignore_codes: {\"9\": break}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].ignore_codes",
    ),
    (
        "a statistic no lead time has",
        "  - {metric: \"lead_time(sink)[statistic=p42]\", data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].metric",
    ),
];

/// The `checks.*` errors of ADR-0036 §3 and §11, each from one checks file: its name
/// and path, and what was found, what is allowed and an example.
#[test]
fn every_checks_error_names_its_field() {
    let mut wrong = Vec::new();
    for (name, entries, error, path) in ENTRY_ERRORS {
        let failure = failure("", &checks("", entries));
        let line = &failure.diagnostics[0];
        let complete = line.found.is_some() && line.allowed.is_some() && line.example.is_some();
        if failure.class != FailureClass::Invalid
            || line.type_name != *error
            || line.path.as_deref() != Some(path)
            || !complete
            || line.line.is_none()
        {
            wrong.push(format!("{name}: {line:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A check whose data are of a kind its KPI does not read gets errors that agree with
/// each other (issue #181, finding 35): none asks for the keys of a kind another
/// refuses, and following every example together gives a checks file that loads.
#[test]
fn errors_for_a_wrong_kind_of_data_agree() {
    /// What it is, the metric, the data written, each error as (path, example), and
    /// the data with the examples followed.
    type Case<'a> = (&'a str, &'a str, &'a str, &'a [(&'a str, &'a str)], &'a str);
    let cases: [Case; 4] = [
        (
            "a lead time reported",
            "lead_time(sink)",
            "{entity: Line, signal: lead_time, kind: reported}",
            &[("checks[0].data.kind", "events")],
            "{entity: Line, signal: lead_time, kind: events}",
        ),
        (
            "a lead time as events with the keys of interval counts",
            "lead_time(sink)",
            "{entity: Line, signal: lead_time, kind: events, interval: 1h, stamped: end}",
            &[
                (
                    "checks[0].data.interval",
                    "data: {entity: \"Line\", signal: \"lead_time\", kind: events}",
                ),
                (
                    "checks[0].data.stamped",
                    "data: {entity: \"Line\", signal: \"lead_time\", kind: events}",
                ),
            ],
            "{entity: \"Line\", signal: \"lead_time\", kind: events}",
        ),
        (
            "OEE as events",
            "oee(cut)",
            "{entity: Cut, signal: oee, kind: events}",
            &[
                ("checks[0].data.kind", "reported"),
                ("checks[0].data.interval", "interval: 15min"),
                ("checks[0].data.stamped", "stamped: end"),
            ],
            "{entity: Cut, signal: oee, kind: reported, interval: 15min, stamped: end}",
        ),
        (
            "a throughput reported, with an interval",
            "throughput(sink)",
            "{entity: Line, signal: good, kind: reported, interval: 1h, stamped: end}",
            &[("checks[0].data.kind", "interval_counts")],
            "{entity: Line, signal: good, kind: interval_counts, interval: 1h, stamped: end}",
        ),
    ];
    let entry = |metric: &str, data: &str| {
        let threshold = if metric.starts_with("oee") {
            "{absolute: 2%}"
        } else {
            "{relative: 5%}"
        };
        checks(
            "",
            &format!("  - {{metric: {metric}, data: {data}, threshold: {threshold}}}\n"),
        )
    };
    for (name, metric, data, expected, followed) in cases {
        let failure = failure("", &entry(metric, data));
        let errors: Vec<(&str, &str)> = failure
            .diagnostics
            .iter()
            .map(|d| {
                (
                    d.path.as_deref().unwrap_or_default(),
                    d.example.as_deref().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(errors, expected, "{name}");
        let dir = TempDir::new();
        let store = dir.store();
        let id = stored(&store, MODEL);
        let loaded = compare_with(&store, &id, HEADER, &entry(metric, followed));
        assert!(loaded.is_ok(), "{name}: {:?}", loaded.err());
    }
}

#[test]
fn absolute_thresholds_read_in_the_metrics_unit() {
    // Counts of 0 at both ends of the hour: the data cover it.
    let csv = "2026-03-02T06:00:00Z,Line,good,0,parts\n2026-03-02T06:30:00Z,Line,good,10,parts\n\
               2026-03-02T06:40:00Z,Line,lead_time,90,s\n2026-03-02T07:00:00Z,Line,good,0,parts\n";
    let document = comparison(
        csv,
        &checks(
            "",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {absolute: 6 parts/h}}\n  \
             - {metric: \"lead_time(sink)[statistic=p90]\", data: {entity: Line, signal: lead_time, kind: events}, threshold: {absolute: 1.5min}}\n",
        ),
    );
    let thresholds: Vec<(Option<f64>, Option<f64>)> = document
        .checks
        .iter()
        .map(|c| (c.threshold.absolute, c.threshold.value))
        .collect();
    assert!(close(thresholds[0].1, 6.0 / 3600.0), "{thresholds:?}");
    assert!(close(thresholds[1].1, 90.0), "{thresholds:?}");
    assert_eq!(document.checks[1].row.statistic.as_deref(), Some("p90"));
    assert!(close(document.checks[1].measured.values[0], 90.0));
}

#[test]
fn naive_timestamps_read_at_the_declared_offset() {
    let entry = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    // 07:30 at +01:00 is 06:30Z, inside the run; 05:30 at +01:00 is before it.
    let csv = "2026-03-02T07:30:00,Line,good,10,parts\n2026-03-02T05:30:00,Line,good,4,parts\n";
    let document = comparison(
        csv,
        &format!(
            "format: taktsim-checks/1\nobservations: {{naive_offset: \"+01:00\"}}\nchecks:\n{entry}"
        ),
    );
    assert!(close(document.checks[0].measured.values[0], 10.0 / 3600.0));
    assert_eq!(
        unused(&document),
        [group("before_start", "Line", "good", 1)]
    );
    assert_eq!(document.against.observations.source_offsets, ["+01:00"]);
}

#[test]
fn a_lead_time_without_deliveries_and_a_window_all_ignored_are_undefined() {
    let entries = "  - {metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, threshold: {relative: 5%}}\n\
                   \x20 - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, states: {\"1\": busy}, ignore_codes: {\"9\": break}, threshold: {absolute: 2%}}\n";
    // A delivery counted in the window gives the period rows; its lead time is not there.
    let entries = format!(
        "{entries}  - {{metric: throughput(sink), data: {{entity: Line, signal: good, kind: events}}, threshold: {{relative: 5%}}}}\n"
    );
    let csv = "2026-03-02T05:00:00Z,Cut,state,9,1\n2026-03-02T06:30:00Z,Line,good,1,parts\n";
    let document = comparison(csv, &checks("", &entries));
    let reasons: Vec<(&str, Vec<(u32, &str)>)> = document
        .checks
        .iter()
        .map(|c| {
            let undefined = c.measured.undefined.as_deref().unwrap_or_default();
            (
                c.metric.as_str(),
                undefined
                    .iter()
                    .map(|u| (u.period, u.reason.as_str()))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        reasons,
        [
            ("lead_time(sink)", vec![(0, "no_events")]),
            ("state_shares(cut)", vec![(0, "all_ignored")]),
            ("throughput(sink)", vec![]),
        ]
    );
}

/// The score of each value and of the model (ADR-0036 §7), by hand. The model draws
/// nothing: a part comes each minute and is delivered 70 s later, 58 in the hour.
#[test]
fn the_scores_by_hand() {
    let mut csv = String::new();
    for (hour, count, time) in [(6, 50, 82), (7, 56, 85), (8, 53, 88)] {
        let _ = writeln!(
            csv,
            "2026-03-02T{:02}:00:00Z,Line,hourly,{count},parts",
            hour + 1
        );
        for minute in [5, 20, 35, 50] {
            for (signal, seconds) in [("time", time), ("same", 70), ("far", 90)] {
                let _ = writeln!(
                    csv,
                    "2026-03-02T{hour:02}:{minute:02}:00Z,Line,{signal},{seconds},s"
                );
            }
        }
    }
    let lead = |statistic: &str, signal: &str| {
        format!(
            "  - {{metric: \"lead_time(sink)[statistic={statistic}]\", data: {{entity: Line, signal: {signal}, kind: events}}, threshold: {{relative: 1%}}}}\n"
        )
    };
    let entries = format!(
        "  - {{metric: throughput(sink), data: {{entity: Line, signal: hourly, kind: interval_counts, interval: 1h, stamped: end}}, threshold: {{relative: 50%}}}}\n{}{}{}",
        lead("mean", "time"),
        lead("p50", "same"),
        lead("p90", "far")
    );
    let document = comparison(&csv, &checks("periods: {every: 1h, count: 3}\n", &entries));
    let score = |i: usize| document.checks[i].score;
    assert!(close(document.checks[0].simulated.value, 58.0 / 3600.0));
    // Counts of 50, 56 and 53: 53 on average with a standard deviation of 3, so a standard
    // error of √3. Times of 82, 85 and 88 s: 85 on average, the same error.
    let (counts, times) = (5.0 / 3f64.sqrt(), 15.0 / 3f64.sqrt());
    assert!(close(score(0), counts), "{:?}", score(0));
    assert!(close(score(1), times), "{:?}", score(1));
    // The same number everywhere is no gap at all. Without a spread there is no score.
    assert_eq!((score(2), score(3)), (Some(0.0), None));
    assert_eq!(document.checks[3].reason.as_deref(), Some("no_spread"));
    // √((25/3 + 75 + 0) / 3).
    assert!(
        close(document.score, (250.0 / 9f64).sqrt()),
        "{:?}",
        document.score
    );
    // A wide threshold makes the first value agree, and leaves its score.
    let verdicts: Vec<&str> = document.checks.iter().map(|c| c.verdict.as_str()).collect();
    assert_eq!(verdicts, ["agrees", "differs", "agrees", "not_judged"]);
    let said = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full);
    assert!(
        said.contains("\nscore 5.3: how large the gaps are"),
        "{said}"
    );
    assert!(said.contains(", score 8.7: doesn't match"), "{said}");
    // With nothing judged there is no score.
    let none = comparison(
        &csv,
        &checks("periods: {every: 1h, count: 3}\n", &lead("p90", "far")),
    );
    assert_eq!((none.score, none.checks[0].score), (None, None));
    assert!(!none.to_text().contains("\"score\""));
}

/// B2 through `compare`: each malformed table of ADR-0017's fixtures is refused before
/// anything is compared, as `observations.*` with its row and column.
#[test]
fn every_malformed_fixture_of_adr_0017_is_refused() {
    let fixtures = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../taktsim-adapters/tests/fixtures");
    let mut names: Vec<String> = std::fs::read_dir(&fixtures)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("malformed_"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 6, "{names:?}");
    let entry = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    let dir = TempDir::new();
    let store = dir.store();
    let id = StoredId::Run(stored(&store, MODEL));
    let registry = taktsim_components::standard().unwrap();
    for name in names {
        let failure = compare(
            &registry,
            &store,
            &CompareRequest {
                id: &id,
                observations: ObservationSource::Path(&fixtures.join(&name)),
                checks: ModelSource::Text(&checks("", entry), Format::Yaml),
            },
        )
        .unwrap_err();
        assert_eq!(failure.class, FailureClass::Invalid, "{name}");
        let line = &failure.diagnostics[0];
        assert!(
            line.type_name.starts_with("observations."),
            "{name}: {line:?}"
        );
        assert!(
            line.path
                .as_deref()
                .is_some_and(|p| p.starts_with("observations")),
            "{name}: {line:?}"
        );
        assert!(
            line.found.is_some() && line.allowed.is_some(),
            "{name}: {line:?}"
        );
        assert!(
            line.file.as_deref().is_some_and(|f| f.ends_with(&name)),
            "{name}: {line:?}"
        );
    }
}

/// The rest of the `checks.*` errors, each from a whole checks file: the format, the
/// periods, metrics that cannot be compared, and values the decoder refuses.
#[test]
fn every_malformed_checks_file_names_its_field() {
    const ONE: &str = "checks:\n  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";
    let shares = |states: &str, ignore: &str| {
        format!(
            "format: taktsim-checks/1\nchecks:\n  - {{metric: state_shares(cut), data: {{entity: Cut, signal: state, kind: held}}, states: {states}, {ignore}threshold: {{absolute: 2%}}}}\n"
        )
    };
    let cases: Vec<(&str, String, &str, &str)> = vec![
        ("another format", format!("format: taktsim-checks/9\n{ONE}"), "checks.unsupported_format", "format"),
        ("no format", ONE.to_owned(), "checks.unsupported_format", "format"),
        (
            "periods that overlap",
            format!("format: taktsim-checks/1\nperiods: {{every: 30min, count: 2}}\n{ONE}"),
            "checks.periods",
            "periods.every",
        ),
        (
            "no period",
            format!("format: taktsim-checks/1\nperiods: {{every: 1h, count: 0}}\n{ONE}"),
            "checks.periods",
            "periods.count",
        ),
        (
            "a period left out twice",
            format!("format: taktsim-checks/1\nperiods: {{every: 1h, count: 3, except: [1, 1]}}\n{ONE}"),
            "checks.periods",
            "periods.except[1]",
        ),
        (
            "every period left out",
            format!("format: taktsim-checks/1\nperiods: {{every: 1h, count: 2, except: [0, 1]}}\n{ONE}"),
            "checks.periods",
            "periods.except",
        ),
        (
            "a metric that is not a KPI",
            "format: taktsim-checks/1\nchecks:\n  - {metric: \"sum(1)\", data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n".to_owned(),
            "checks.not_comparable",
            "checks[0].metric",
        ),
        (
            "a KPI that cannot be compared",
            "format: taktsim-checks/1\nchecks:\n  - {metric: utilization(cut), data: {entity: Cut, signal: state, kind: held}, threshold: {absolute: 2%}}\n".to_owned(),
            "checks.not_comparable",
            "checks[0].metric",
        ),
        (
            "an unknown component",
            "format: taktsim-checks/1\nchecks:\n  - {metric: throughput(sinq), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n".to_owned(),
            "checks.unknown_component",
            "checks[0].metric",
        ),
        ("an unknown state", shares("{\"1\": asleep}", ""), "checks.unknown_state", "checks[0].states[\"1\"]"),
        ("a code with a leading zero", shares("{\"01\": busy}", ""), "checks.not_allowed", "checks[0].states[\"01\"]"),
        ("states as a list", shares("[busy]", ""), "checks.wrong_type", "checks[0].states"),
        ("a state as a number", shares("{\"1\": 7}", ""), "checks.wrong_type", "checks[0].states[\"1\"]"),
        (
            "a label too long",
            shares("{\"1\": busy}", &format!("ignore_codes: {{\"9\": {}}}, ", "x".repeat(65))),
            "checks.not_allowed",
            "checks[0].ignore_codes[\"9\"]",
        ),
        (
            "an offset that is not one",
            format!("format: taktsim-checks/1\nobservations: {{naive_offset: \"+1h\"}}\n{ONE}"),
            "checks.not_allowed",
            "observations.naive_offset",
        ),
        (
            "an unknown kind",
            "format: taktsim-checks/1\nchecks:\n  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: tally}, threshold: {relative: 5%}}\n".to_owned(),
            "checks.not_allowed",
            "checks[0].data.kind",
        ),
        (
            "an entity too long",
            format!("format: taktsim-checks/1\nchecks:\n  - {{metric: throughput(sink), data: {{entity: {}, signal: good, kind: events}}, threshold: {{relative: 5%}}}}\n", "e".repeat(257)),
            "checks.not_allowed",
            "checks[0].data.entity",
        ),
        ("no checks", "format: taktsim-checks/1\nchecks: []\n".to_owned(), "checks.not_allowed", "checks"),
        ("not YAML", "format: [\n".to_owned(), "checks.yaml", "format[0]"),
    ];
    let mut wrong = Vec::new();
    for (name, file, error, path) in &cases {
        let failure = failure("", file);
        let line = &failure.diagnostics[0];
        if failure.class != FailureClass::Invalid
            || line.type_name != *error
            || line.path.as_deref() != Some(path)
            || line.found.is_none()
        {
            wrong.push(format!("{name}: {line:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A plant's codes mapped to `stopped` and `off` against a model with random planned
/// stops are judged (ADR-0041 §9): the shares have a spread across replications, so
/// neither is `not_judged` for `no_spread`, as a fixed break's would be.
#[test]
fn compare_judges_a_share_with_stops() {
    let model = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 16h, start: \"2026-03-02T06:00:00Z\"}\n\
        components:\n  - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon], \
        from: \"06:00\", to: \"22:00\", planned_stops: [\
        {stop: clean, window: {from: \"08:00\", to: \"12:00\"}, duration: {dist: exponential, mean: 30min}, counts_as: loss}, \
        {stop: unplanned, window: {from: \"13:00\", to: \"17:00\"}, duration: {dist: exponential, mean: 40min}}]}]}\n  \
        - {id: source, type: Source, interarrival: 30s}\n  - {id: cut, type: Machine, cycle_time: 1min}\n  \
        - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n\
        shifts:\n  - {calendar: day, applies_to: [cut], work: pause}\n";
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let seeds: Vec<u64> = (1..=10).collect();
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &RunRequest {
            seeds: &seeds,
            ..RunRequest::new()
        },
        &store,
    )
    .unwrap();
    let csv = "2026-03-02T06:00:00Z,Cut,state,1,1\n\
               2026-03-02T09:00:00Z,Cut,state,5,1\n\
               2026-03-02T09:30:00Z,Cut,state,1,1\n\
               2026-03-02T14:00:00Z,Cut,state,9,1\n\
               2026-03-02T14:40:00Z,Cut,state,1,1\n\
               2026-03-02T16:00:00Z,Cut,state,1,1\n\
               2026-03-02T17:00:00Z,Cut,state,1,1\n\
               2026-03-02T18:00:00Z,Cut,state,1,1\n\
               2026-03-02T19:00:00Z,Cut,state,1,1\n\
               2026-03-02T20:00:00Z,Cut,state,1,1\n";
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, \
        states: {\"1\": busy, \"5\": stopped, \"9\": \"off\"}, threshold: {absolute: 2%}}\n";
    let stored_id = StoredId::Experiment(response.result.experiment_id.clone().unwrap());
    let document = compare(
        &registry,
        &store,
        &CompareRequest {
            id: &stored_id,
            observations: ObservationSource::Text(&format!("{HEADER}{csv}")),
            checks: ModelSource::Text(&checks("", entry), Format::Yaml),
        },
    )
    .unwrap()
    .result;
    let verdicts: Vec<(Option<u64>, &str, Option<&str>)> = document
        .checks
        .iter()
        .map(|c| (c.row.code, c.verdict.as_str(), c.reason.as_deref()))
        .collect();
    for code in [5, 9] {
        let (_, verdict, reason) = verdicts
            .iter()
            .find(|(c, _, _)| *c == Some(code))
            .copied()
            .unwrap();
        assert_ne!(reason, Some("no_spread"), "{verdicts:?}");
        assert!(
            matches!(
                (verdict, reason),
                ("agrees" | "differs", None) | ("cannot_tell_yet", Some("not_shown_within"))
            ),
            "{verdicts:?}"
        );
    }
}

/// `MODEL`'s line on a calendar (ADR-0037 §10): on Monday 2 March 2026, `early` from
/// 06:00 to 08:00 with a break from 07:00 to 07:15, and `late` from 09:00 to 11:00, in a
/// run from 06:00 to 12:00 UTC. Shift 0 is early, shift 1 late; it draws nothing.
const CALENDAR: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: terminating, horizon: 6h, start: \"2026-03-02T06:00:00Z\"}\n\
    components: [{id: plan, type: ShiftCalendar, pattern: [\
    {shift: early, days: [mon], from: \"06:00\", to: \"08:00\", breaks: [{from: \"07:00\", to: \"07:15\"}]}, \
    {shift: late, days: [mon], from: \"09:00\", to: \"11:00\"}]}, \
    {id: source, type: Source, interarrival: 1min}, {id: cut, type: Machine, cycle_time: 30s}, \
    {id: buf, type: Buffer, capacity: 5 parts}, {id: weld, type: Machine, cycle_time: 40s}, {id: sink, type: Sink}]\n\
    flow: [[source, cut, buf, weld, sink]]\n\
    shifts: [{calendar: plan, applies_to: [cut, weld], work: pause}]\n";

const THROUGHPUT: &str = "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n";

/// The comparison of `csv` under `checks` against a fresh run of `model`, and that
/// run's result.
#[allow(clippy::unwrap_used)] // Test helper.
fn compared_with(
    model: &str,
    csv: &str,
    checks: &str,
) -> (ComparisonDocument, taktsim_run::ResultDocument) {
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let response = run(
        &registry,
        ModelSource::Text(model, Format::Yaml),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    let id = response.result.runs[0].run_id.clone().unwrap();
    let compared = compare_with(&store, &id, &format!("{HEADER}{csv}"), checks).unwrap();
    assert_eq!(compared.text, compared.result.to_text());
    (compared.result, response.result)
}

/// A metric's single value in a shift of a stored result.
#[allow(clippy::unwrap_used)] // Test helper.
fn shift_value(result: &taktsim_run::ResultDocument, number: u32, metric: &str) -> f64 {
    let shift = result
        .shifts
        .iter()
        .flatten()
        .find(|s| s.number == number)
        .unwrap();
    let metric = shift.metrics.iter().find(|m| m.name == metric).unwrap();
    metric.values[0].value.as_f64().unwrap()
}

/// The reason of a side's first accuracy statement, if it is none.
fn none_reason(accuracy: &[taktsim_run::Accuracy]) -> Option<&str> {
    accuracy.first().and_then(|a| match &a.kind {
        taktsim_run::AccuracyKind::None { reason, .. } => Some(reason.as_str()),
        taktsim_run::AccuracyKind::Sampling(_)
        | taktsim_run::AccuracyKind::Binomial { .. }
        | taktsim_run::AccuracyKind::Censored { .. }
        | taktsim_run::AccuracyKind::PartlyUndefined { .. }
        | taktsim_run::AccuracyKind::IdealTimeNotStated { .. }
        | taktsim_run::AccuracyKind::Unknown { .. } => None,
    })
}

/// The checks of `compare_shifts_by_hand`, judged on the plant's spread (ADR-0042 §4):
/// the measured and simulated values of its two shifts.
#[allow(clippy::unwrap_used)] // Test helper.
fn judged_on_the_plant(
    document: &ComparisonDocument,
    (early, late): (f64, f64),
    (sim_early, sim_late): (f64, f64),
) {
    let check = &document.checks[0];
    let gap = check.gap.as_ref().unwrap();
    assert_eq!(gap.method.as_deref(), Some("measured_only"));
    assert_eq!(gap.degrees_of_freedom, Some(1));
    let spread = ((early - sim_early) - (late - sim_late)).abs() / 2.0;
    let t = taktsim_stats::StudentT::new(1)
        .unwrap()
        .critical_value(taktsim_stats::ConfidenceLevel::DEFAULT);
    assert!(close(gap.half_width, t * spread), "{gap:?}");
    assert_eq!(gap.spread_ratio, None);
    assert_ne!(check.verdict, "not_judged");
    assert!(
        document
            .warnings
            .iter()
            .any(|w| w.type_name == "compare.measured_varies_more"
                && w.path.as_deref() == Some("checks[0]")
                && w.message.contains("the model holds this value constant")),
        "{:?}",
        document.warnings
    );
    assert!(
        document.error_rate.assumes.iter().any(|a| a
            .starts_with("throughput(sink): the model holds this value constant")
            && a.contains("with 2 shifts, measured up to 9 %")),
        "{:?}",
        document.error_rate.assumes
    );
}

/// Two shifts' counts: 10 + 5 in early, 7 between the two, 4 + 20 in late; the counts of 0
/// give both shifts together the ten readings a verdict needs.
const TWO_SHIFTS_BY_HAND: &str = "2026-03-02T06:30:00Z,Line,good,10,parts
2026-03-02T06:40:00Z,Line,good,0,parts
2026-03-02T06:50:00Z,Line,good,0,parts
2026-03-02T07:00:00Z,Line,good,0,parts
2026-03-02T07:59:00Z,Line,good,5,parts
2026-03-02T08:00:00Z,Line,good,7,parts
2026-03-02T09:00:00Z,Line,good,4,parts
2026-03-02T09:20:00Z,Line,good,0,parts
2026-03-02T09:40:00Z,Line,good,0,parts
2026-03-02T10:00:00Z,Line,good,20,parts
2026-03-02T10:20:00Z,Line,good,0,parts
";

/// Each shift is a window `[from, to)`: early's throughput is (10 + 5) parts / 2 h,
/// late's (4 + 20) / 2 h, and the measured value is one, their mean (ADR-0037 §10).
/// The simulated value is the mean of the same shifts' values in the run; a model
/// that draws nothing is judged on the plant's spread around it, `s_e` / √2 on one degree
/// of freedom, with the warning and its assumption (ADR-0042 §4; it was `no_spread`
/// before). Each shift is shown with its own values.
#[test]
fn compare_shifts_by_hand() {
    let (document, result) = compared_with(
        CALENDAR,
        TWO_SHIFTS_BY_HAND,
        &checks("periods: {calendar: plan}\n", THROUGHPUT),
    );
    let check = &document.checks[0];
    let (early, late) = (15.0 / 7200.0, 24.0 / 7200.0);
    assert_eq!(check.measured.values.len(), 1);
    assert!(close(check.measured.value, f64::midpoint(early, late)));
    assert_eq!(
        none_reason(&check.measured.accuracy),
        Some("single_realization")
    );
    let (sim_early, sim_late) = (
        shift_value(&result, 0, "throughput(sink)"),
        shift_value(&result, 1, "throughput(sink)"),
    );
    assert!(close(
        check.simulated.value,
        f64::midpoint(sim_early, sim_late)
    ));
    judged_on_the_plant(&document, (early, late), (sim_early, sim_late));
    let shown: Vec<(u32, &str, f64, Option<f64>)> = check
        .per_shift
        .iter()
        .flatten()
        .map(|s| (s.number, s.shift.as_str(), s.measured, s.simulated))
        .collect();
    assert_eq!(
        shown,
        [
            (0, "early", early, Some(sim_early)),
            (1, "late", late, Some(sim_late))
        ]
    );
    let periods: Vec<(u32, Option<&str>, &str, &str, u64)> = document
        .periods
        .iter()
        .map(|p| {
            (
                p.index,
                p.shift.as_deref(),
                p.from.as_str(),
                p.to.as_str(),
                p.rows,
            )
        })
        .collect();
    let shifts = result.shifts.as_deref().unwrap_or_default();
    assert_eq!(
        periods,
        [
            (
                0,
                Some("early"),
                shifts[0].from.as_str(),
                shifts[0].to.as_str(),
                5
            ),
            (
                1,
                Some("late"),
                shifts[1].from.as_str(),
                shifts[1].to.as_str(),
                5
            )
        ]
    );
    assert!(document.error_rate.assumes[0].starts_with("the measured shifts, together"));
    assert_eq!(
        unused(&document),
        [group("outside_shifts", "Line", "good", 1)]
    );
    let text = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Full);
    assert!(text.contains("over 2 shifts"), "{text}");
    // The values per shift are in the JSON document, and the text says where (#150);
    // what the verdict assumes is in the text too (#152).
    assert!(
        document.checks[0]
            .per_shift
            .as_ref()
            .is_some_and(|s| s.len() == 2)
    );
    assert!(!text.contains("shift 1 late: simulated"), "{text}");
    assert!(
        text.contains("each value per shift: with --format json, in checks[].per_shift"),
        "{text}"
    );
    // The document keeps its reference for a reader of the JSON; the text says the
    // reason alone (ADR-0049 §6, issue #172).
    assert!(document.error_rate.assumes[0].contains("(ADR-0027)"));
    assert!(!text.contains("ADR-"), "{text}");
    assert!(
        text.contains(&format!(
            "assumes:\n  - {}\n",
            taktsim_run::text::words::without_references(&document.error_rate.assumes[0])
        )),
        "{text}"
    );
}

/// Rows outside every compared shift are `outside_shifts`: between shifts, after the
/// last, and in a shift whose name is not compared; rows in a shift `except` leaves out
/// are `excepted_period`; before and after the run they are `before_start` and
/// `after_end`. A compared shift without rows is undefined and left out of the mean.
#[test]
fn outside_shifts_rows_are_unused() {
    let csv = "2026-03-02T05:30:00Z,Line,good,1,parts\n\
               2026-03-02T06:30:00Z,Line,good,10,parts\n\
               2026-03-02T08:30:00Z,Line,good,2,parts\n\
               2026-03-02T09:30:00Z,Line,good,6,parts\n\
               2026-03-02T11:30:00Z,Line,good,3,parts\n\
               2026-03-02T12:30:00Z,Line,good,4,parts\n";
    for (periods, early) in [
        (
            "periods: {calendar: plan, shifts: [late]}\n",
            vec![group("outside_shifts", "Line", "good", 3)],
        ),
        (
            "periods: {calendar: plan, except: [0]}\n",
            vec![
                group("excepted_period", "Line", "good", 1),
                group("outside_shifts", "Line", "good", 2),
            ],
        ),
    ] {
        let document = compared_with(CALENDAR, csv, &checks(periods, THROUGHPUT)).0;
        assert!(
            close(document.checks[0].measured.value, 6.0 / 7200.0),
            "{periods}"
        );
        assert_eq!(document.against.observations.used, 1, "{periods}");
        let mut expected = vec![
            group("before_start", "Line", "good", 1),
            group("after_end", "Line", "good", 1),
        ];
        expected.extend(early);
        assert_eq!(unused(&document), expected, "{periods}");
    }
    // Only late has rows: early is undefined, and the mean is late's alone.
    let document = compared_with(
        CALENDAR,
        "2026-03-02T09:00:00Z,Line,good,0,parts\n2026-03-02T09:30:00Z,Line,good,6,parts\n2026-03-02T11:00:00Z,Line,good,0,parts\n",
        &checks("periods: {calendar: plan}\n", THROUGHPUT),
    )
    .0;
    let check = &document.checks[0];
    assert!(close(check.measured.value, 6.0 / 7200.0));
    let undefined: Vec<(u32, &str)> = check
        .measured
        .undefined
        .iter()
        .flatten()
        .map(|u| (u.period, u.reason.as_str()))
        .collect();
    assert_eq!(undefined, [(0, "no_rows")]);
    let numbers: Vec<u32> = check.per_shift.iter().flatten().map(|s| s.number).collect();
    assert_eq!(numbers, [1]);
}

/// What the claim over shifts says of the start of the run: an empty line takes its first
/// shifts to fill, and one with a `fill` (ADR-0076) starts as the line did.
#[test]
fn a_filled_run_is_not_said_to_start_empty() {
    let filled = format!("{CALENDAR}fill: [{{at: buf, quantity: 3 parts}}]\n");
    for (model, says, never) in [
        (CALENDAR, "the run starts empty", "`fill`"),
        (&filled, "with the units of its `fill`", "empty"),
    ] {
        let periods = checks("periods: {calendar: plan}\n", THROUGHPUT);
        let document = compared_with(model, TWO_SHIFTS_BY_HAND, &periods).0;
        let first = &document.error_rate.assumes[0];
        assert!(first.contains(says) && !first.contains(never), "{first}");
    }
}

/// A plant's break code maps to `off` for a machine on a calendar, and its time is
/// compared: early holds busy 75 min, off 15 min and idle 30 min of 120, late busy and
/// idle an hour each, so the means are 0.5625, 0.375 and 0.0625. For a machine on no
/// calendar, `off` is a state it cannot enter.
#[test]
fn a_break_code_maps_to_off() {
    let entry = "  - {metric: state_shares(cut), data: {entity: Cut, signal: state, kind: held}, states: {\"1\": busy, \"2\": idle, \"6\": \"off\"}, threshold: {absolute: 2%}}\n";
    let csv = "2026-03-02T05:59:00Z,Cut,state,1,1\n\
               2026-03-02T07:00:00Z,Cut,state,6,1\n\
               2026-03-02T07:15:00Z,Cut,state,1,1\n\
               2026-03-02T07:30:00Z,Cut,state,2,1\n\
               2026-03-02T08:30:00Z,Cut,state,6,1\n\
               2026-03-02T09:00:00Z,Cut,state,1,1\n\
               2026-03-02T10:00:00Z,Cut,state,2,1\n";
    let document = compared_with(CALENDAR, csv, &checks("periods: {calendar: plan}\n", entry)).0;
    let means: Vec<(Option<u64>, Option<f64>)> = document
        .checks
        .iter()
        .map(|c| (c.row.code, c.measured.value))
        .collect();
    assert_eq!(means.len(), 3);
    for ((code, value), expected) in means.iter().zip([0.5625, 0.375, 0.0625]) {
        assert!(close(*value, expected), "code {code:?}: {value:?}");
    }
    let off: Vec<f64> = document.checks[2]
        .per_shift
        .iter()
        .flatten()
        .map(|s| s.measured)
        .collect();
    assert_eq!(off, [15.0 / 120.0, 0.0]);
    assert_eq!(
        unused(&document),
        [group("outside_shifts", "Cut", "state", 1)]
    );
    // MODEL's machines follow no calendar.
    let refused = failure("", &checks("", entry));
    let line = &refused.diagnostics[0];
    assert_eq!(line.type_name, "checks.unknown_state");
    assert_eq!(line.path.as_deref(), Some("checks[0].states[\"6\"]"));
    assert!(
        line.allowed.as_deref().is_some_and(|a| !a.contains("off")),
        "{line:?}"
    );
}

/// `MODEL` over Europe's autumn night: from 00:00 summer time on Sunday 25 October
/// 2026, back to +01:00 at 03:00 summer time, so 02:00 to 03:00 local happens twice.
fn autumn_model() -> String {
    MODEL.replace(
        "experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}",
        "experiment: {type: terminating, horizon: 6h, start: \"2026-10-25T00:00:00+02:00\", offset_changes: [\"2026-10-25T02:00:00+01:00\"]}",
    )
}

/// With `naive_offset: run`, a naive time is read in the run's local time: at +02:00
/// before the change and +01:00 after it. One in the repeated hour cannot be placed and
/// is unused, `ambiguous_local_time`, right after `implausible`; the rest is compared. A
/// missing value there is still `missing_value`; an implausible one is ambiguous, since
/// the reader flags implausible values of rows in its table, which have an instant.
#[test]
fn naive_local_time_in_the_repeated_hour_is_unused() {
    let model = autumn_model();
    assert_ne!(model, MODEL);
    let csv = "2026-10-25T01:30:00,Line,good,10,parts\n\
               2026-10-25T02:30:00,Line,good,7,parts\n\
               2026-10-25T02:40:00,Line,good,,parts\n\
               2026-10-25T02:50:00,Line,good,-1,parts\n\
               2026-10-25T01:40:00,Line,good,-1,parts\n\
               2026-10-25T03:30:00,Line,good,5,parts\n";
    let (document, _) = compared_with(
        &model,
        csv,
        &format!(
            "format: taktsim-checks/1\nobservations: {{naive_offset: run}}\nchecks:\n{THROUGHPUT}"
        ),
    );
    assert!(close(
        document.checks[0].measured.values[0],
        15.0 / 21_600.0
    ));
    assert_eq!(
        unused(&document),
        [
            group("missing_value", "Line", "good", 1),
            group("implausible", "Line", "good", 1),
            group("ambiguous_local_time", "Line", "good", 2),
        ]
    );
    let ambiguous = &document.unused[2];
    assert_eq!((ambiguous.first_row, ambiguous.last_row), (3, 5));
    assert_eq!(
        document.against.observations.source_offsets,
        ["+01:00", "+02:00"]
    );
}

/// A naive time in the hour Europe's spring change skips never showed on a clock: an
/// error with its row and column, `observations.missing_local_time`.
#[test]
fn naive_local_time_in_the_missing_hour_is_an_error() {
    let model = MODEL.replace(
        "experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}",
        "experiment: {type: terminating, horizon: 6h, start: \"2026-03-29T00:00:00+01:00\", offset_changes: [\"2026-03-29T03:00:00+02:00\"]}",
    );
    assert_ne!(model, MODEL);
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(&store, &model);
    let failure = compare_with(
        &store,
        &id,
        &format!(
            "{HEADER}2026-03-29T01:30:00,Line,good,3,parts\n2026-03-29T02:30:00,Line,good,3,parts\n"
        ),
        &format!(
            "format: taktsim-checks/1\nobservations: {{naive_offset: run}}\nchecks:\n{THROUGHPUT}"
        ),
    )
    .unwrap_err();
    assert_eq!(failure.class, FailureClass::Invalid);
    let line = &failure.diagnostics[0];
    assert_eq!(line.type_name, "observations.missing_local_time");
    assert_eq!(line.path.as_deref(), Some("observations[3].timestamp"));
    assert_eq!(line.line, Some(3));
    assert_eq!(line.found.as_deref(), Some("2026-03-29T02:30:00"));
    assert_eq!(failure.diagnostics.len(), 1);
}

/// Each error of calendar periods: what is wrong, the `periods` line, its type and path.
const CALENDAR_PERIODS_ERRORS: &[(&str, &str, &str, &str)] = &[
    (
        "calendar with every",
        "periods: {calendar: plan, every: 6h}\n",
        "checks.periods",
        "periods.every",
    ),
    (
        "calendar with count",
        "periods: {calendar: plan, count: 2}\n",
        "checks.periods",
        "periods.count",
    ),
    (
        "an unknown calendar",
        "periods: {calendar: plans}\n",
        "checks.unknown_calendar",
        "periods.calendar",
    ),
    (
        "an unknown shift",
        "periods: {calendar: plan, shifts: [night]}\n",
        "checks.periods",
        "periods.shifts[0]",
    ),
    (
        "a shift twice",
        "periods: {calendar: plan, shifts: [late, late]}\n",
        "checks.periods",
        "periods.shifts[1]",
    ),
    (
        "no shift",
        "periods: {calendar: plan, shifts: []}\n",
        "checks.periods",
        "periods.shifts",
    ),
    (
        "except out of range",
        "periods: {calendar: plan, except: [2]}\n",
        "checks.periods",
        "periods.except[0]",
    ),
    (
        "except twice",
        "periods: {calendar: plan, except: [0, 0]}\n",
        "checks.periods",
        "periods.except[1]",
    ),
    (
        "except leaving none",
        "periods: {calendar: plan, shifts: [late], except: [1]}\n",
        "checks.periods",
        "periods.except",
    ),
    (
        "every without count",
        "periods: {every: 6h}\n",
        "checks.missing_field",
        "periods.count",
    ),
    (
        "neither",
        "periods: {except: [0]}\n",
        "checks.missing_field",
        "periods.every",
    ),
];

/// `periods` with a calendar (ADR-0037 §11's row for the checks file): each error with
/// its path, what was found, what is allowed and an example naming the model's calendar.
#[test]
fn every_calendar_periods_error_names_its_field() {
    let mut wrong = Vec::new();
    for &(name, periods, error, path) in CALENDAR_PERIODS_ERRORS {
        let dir = TempDir::new();
        let store = dir.store();
        let id = stored(&store, CALENDAR);
        let Err(failure) = compare_with(&store, &id, HEADER, &checks(periods, THROUGHPUT)) else {
            wrong.push(format!("{name}: accepted"));
            continue;
        };
        let line = &failure.diagnostics[0];
        let complete = line.found.is_some() && line.allowed.is_some() && line.example.is_some();
        let example = error == "checks.missing_field"
            || line.example.as_deref() == Some("periods: {calendar: plan}");
        if failure.class != FailureClass::Invalid
            || line.type_name != error
            || line.path.as_deref() != Some(path)
            || !complete
            || !example
            || line.line.is_none()
        {
            wrong.push(format!("{name}: {line:?}"));
        }
    }
    // A run that ends at 10:30 cuts late: no whole shift is left once the result is read.
    let cut = CALENDAR.replace("horizon: 6h", "horizon: 270min");
    assert_ne!(cut, CALENDAR);
    let dir = TempDir::new();
    let store = dir.store();
    let id = stored(&store, &cut);
    let periods = "periods: {calendar: plan, shifts: [late]}\n";
    match compare_with(&store, &id, HEADER, &checks(periods, THROUGHPUT)) {
        Err(failure)
            if failure.diagnostics[0].type_name == "checks.periods"
                && failure.diagnostics[0].path.as_deref() == Some("periods")
                && failure.diagnostics[0].example.as_deref()
                    == Some("periods: {calendar: plan}")
                && failure.diagnostics[0].message.contains("shorter warm-up") => {}
        other => wrong.push(format!("late cut by the run's end: {other:?}")),
    }
    // A model without a calendar has none to name.
    let refused = failure("", &checks("periods: {calendar: plan}\n", THROUGHPUT));
    let line = &refused.diagnostics[0];
    if line.type_name != "checks.unknown_calendar"
        || !line
            .allowed
            .as_deref()
            .is_some_and(|a| a.contains("it has none"))
    {
        wrong.push(format!("no calendar: {line:?}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `CALENDAR` with parts arriving every 90 min on average, so that some replications
/// deliver nothing in a shift and its lead time is undefined there.
fn sparse_calendar() -> String {
    CALENDAR.replace(
        "{id: source, type: Source, interarrival: 1min}",
        "{id: source, type: Source, interarrival: {dist: exponential, mean: 90min}}",
    )
}

/// One row of a metric in a stored shift, per replication: the row with the label
/// `statistic: mean` for a lead time, the only row otherwise.
#[allow(clippy::unwrap_used)] // Test helper.
fn per_replication(
    result: &taktsim_run::ResultDocument,
    number: u32,
    metric: &str,
) -> Vec<Option<f64>> {
    let shift = result
        .shifts
        .iter()
        .flatten()
        .find(|s| s.number == number)
        .unwrap();
    let metric = shift.metrics.iter().find(|m| m.name == metric).unwrap();
    let row = metric
        .values
        .iter()
        .find(|v| {
            v.labels
                .as_ref()
                .is_none_or(|l| l.get("statistic").map(String::as_str) == Some("mean"))
        })
        .unwrap();
    row.per_replication
        .as_ref()
        .unwrap()
        .values
        .iter()
        .map(|v| v.and_then(taktsim_run::Scalar::as_f64))
        .collect()
}

/// Over several replications, each one's simulated value is its mean over the compared
/// shifts, read from the result's `per_replication` values of each shift; a replication
/// in which a shift of J is undefined is dropped and counted, `partly_undefined`
/// (ADR-0037 §10). Eight seeds, fixed here; with them, a lead time is undefined in some
/// shift of at least one replication.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn each_replication_is_its_mean_over_the_same_shifts() {
    let model = sparse_calendar();
    assert_ne!(model, CALENDAR);
    let dir = TempDir::new();
    let store = dir.store();
    let registry = taktsim_components::standard().unwrap();
    let seeds: Vec<u64> = (1..=8).collect();
    let response = run(
        &registry,
        ModelSource::Text(&model, Format::Yaml),
        &RunRequest {
            seeds: &seeds,
            ..RunRequest::new()
        },
        &store,
    )
    .unwrap();
    let id = StoredId::Experiment(response.result.experiment_id.clone().unwrap());
    let csv = format!(
        "{HEADER}2026-03-02T06:30:00Z,Line,good,1,parts\n2026-03-02T06:30:00Z,Line,lead_time,60,s\n\
         2026-03-02T09:30:00Z,Line,good,1,parts\n2026-03-02T09:30:00Z,Line,lead_time,70,s\n"
    );
    let entries = format!(
        "{THROUGHPUT}  - {{metric: lead_time(sink), data: {{entity: Line, signal: lead_time, kind: events}}, threshold: {{relative: 5%}}}}\n"
    );
    let document = compare(
        &registry,
        &store,
        &CompareRequest {
            id: &id,
            observations: ObservationSource::Text(&csv),
            checks: ModelSource::Text(
                &checks("periods: {calendar: plan}\n", &entries),
                Format::Yaml,
            ),
        },
    )
    .unwrap()
    .result;
    let mut dropped = 0;
    for (check, metric) in document
        .checks
        .iter()
        .zip(["throughput(sink)", "lead_time(sink)"])
    {
        let (early, late) = (
            per_replication(&response.result, 0, metric),
            per_replication(&response.result, 1, metric),
        );
        assert_eq!(early.len(), 8, "{metric}");
        let expected: Vec<Option<f64>> = early
            .iter()
            .zip(&late)
            .map(|(a, b)| Some(f64::midpoint((*a)?, (*b)?)))
            .collect();
        assert_eq!(check.simulated.values.len(), expected.len(), "{metric}");
        for (got, want) in check.simulated.values.iter().zip(&expected) {
            match want {
                Some(want) => assert!(close(*got, *want), "{metric}: {got:?} for {want}"),
                None => assert_eq!(*got, None, "{metric}"),
            }
        }
        let undefined = expected.iter().filter(|v| v.is_none()).count();
        let counted = check.simulated.accuracy.iter().any(|a| {
            matches!(
                &a.kind,
                taktsim_run::AccuracyKind::PartlyUndefined { undefined: u, of: 8, .. }
                    if usize::try_from(*u).unwrap() == undefined
            )
        });
        assert_eq!(
            counted,
            undefined > 0,
            "{metric}: {:?}",
            check.simulated.accuracy
        );
        dropped += undefined;
    }
    assert!(
        dropped > 0,
        "no replication left a lead time undefined in a shift"
    );
}

/// Issue #181: a value without data was told to get more readings, over dates the file
/// covers. More would not help a name the data do not have, or data of another week.
#[test]
fn data_that_do_not_match_the_check_say_what_to_change() {
    let entry = "  - {metric: wip(buf), data: {entity: Buffer, signal: level, kind: held}, threshold: {absolute: 1 parts}}\n";
    let cases = [
        (
            "2026-03-02T06:10:00Z,Bufer,level,2,parts\n",
            "matching_entity",
        ),
        (
            "2026-04-02T06:10:00Z,Buffer,level,2,parts\n",
            "matching_start",
        ),
        // In the run's time, but nothing at its start.
        (
            "2026-03-02T06:10:00Z,Buffer,level,2,parts\n",
            "more_readings",
        ),
    ];
    for (csv, need) in cases {
        let document = comparison(csv, &checks("", entry));
        let check = &document.checks[0];
        assert_eq!(check.reason.as_deref(), Some("no_measured_value"), "{csv}");
        let text = taktsim_run::text::comparison(&document, taktsim_run::text::Detail::Plain);
        let words = taktsim_run::text::words::not_checked(if need == "more_readings" {
            "no_measured_value"
        } else {
            need
        });
        assert!(text.contains(words), "{text}");
        let step = check.next_step.as_ref().unwrap();
        assert_eq!(step.needs, [need], "{csv}");
        assert_eq!(step.readings.is_some(), need == "more_readings", "{csv}");
    }
}

/// Issue #181: a threshold without its unit gets an example the metric takes.
#[test]
fn a_threshold_without_a_unit_names_the_unit() {
    for (metric, number, example) in [
        ("throughput(sink)", "5", "5 parts/h"),
        ("lead_time(sink)", "0.5", "30s"),
        ("wip(buf)", "1.5", "1.5 parts"),
    ] {
        let kind = if metric.starts_with("wip") {
            "held"
        } else {
            "events"
        };
        let entry = |threshold: &str| {
            let entry = format!(
                "  - {{metric: {metric}, data: {{entity: Line, signal: s, kind: {kind}}}, threshold: {{absolute: {threshold}}}}}\n"
            );
            checks("", &entry)
        };
        let failure = failure("", &entry(number));
        let line = &failure.diagnostics[0];
        assert_eq!(line.type_name, "checks.not_allowed", "{metric}");
        assert_eq!(line.path.as_deref(), Some("checks[0].threshold.absolute"));
        assert_eq!(line.found.as_deref(), Some(number));
        assert_eq!(line.example.as_deref(), Some(example), "{metric}");
        // The example is accepted.
        comparison("", &entry(example));
    }
}
