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
        .join("../../benchmarks/compare/try-it")
        .join(name)
}

/// The "measured" week of docs/try-it.md step 14 is five runs of the step's line with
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
        "benchmarks/compare/try-it/week.csv is stale; write it again with\n  \
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-run --test compare -E 'test(the_try_it_week)'"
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
        "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, statistic: p90, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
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
        "  - {metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, statistic: p42, threshold: {relative: 5%}}\n",
        "checks.not_allowed",
        "checks[0].statistic",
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

#[test]
fn absolute_thresholds_read_in_the_metrics_unit() {
    let csv = "2026-03-02T06:30:00Z,Line,good,10,parts\n2026-03-02T06:40:00Z,Line,lead_time,90,s\n";
    let document = comparison(
        csv,
        &checks(
            "",
            "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {absolute: 6 parts/h}}\n  \
             - {metric: lead_time(sink), data: {entity: Line, signal: lead_time, kind: events}, statistic: p90, threshold: {absolute: 1.5min}}\n",
        ),
    );
    let thresholds: Vec<(Option<f64>, f64)> = document
        .checks
        .iter()
        .map(|c| (c.threshold.absolute, c.threshold.value))
        .collect();
    assert!(close(Some(thresholds[0].1), 6.0 / 3600.0), "{thresholds:?}");
    assert!(close(Some(thresholds[1].1), 90.0), "{thresholds:?}");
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
        ("another format", format!("format: taktsim-checks/9\n{ONE}"), "checks.format", "format"),
        ("no format", ONE.to_owned(), "checks.format", "format"),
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
               2026-03-02T14:40:00Z,Cut,state,1,1\n";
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
        assert!(matches!(verdict, "agrees" | "differs"), "{verdicts:?}");
    }
}
