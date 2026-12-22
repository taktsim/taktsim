//! What a valid model says and may not mean is a warning of `validate` and of `run`
//! (ADR-0052; issue #181, finding 22).

mod support;

use support::TempDir;
use taktsim_components::standard;
use taktsim_model::{Format, parse_overrides};
use taktsim_run::{ModelSource, RunRequest, ValidationReport, run, validate, validate_with};

/// A line with the calendar `day` and an unused one, `spare`; `shifts` is its section.
fn line(shifts: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: hours, seed: 1}}\n\
         experiment: {{type: terminating, horizon: 2d, start: \"2026-03-02T06:00:00+01:00\"}}\n\
         components:\n\
         - {{id: source, type: Source}}\n\
         - {{id: weld, type: Machine, cycle_time: 5min}}\n\
         - {{id: sink, type: Sink}}\n\
         - {{id: day, type: ShiftCalendar, pattern: [{{shift: early, days: [mon, tue], from: \"06:00\", to: \"14:00\"}}]}}\n\
         {shifts}flow:\n- [source, weld, sink]\n"
    )
}

#[test]
fn a_calendar_no_shifts_entry_names_is_a_warning() {
    let registry = standard().unwrap();
    let unused = line("");
    let report = validate(&registry, ModelSource::Text(&unused, Format::Yaml));
    assert!(report.valid);
    let [warning] = report.warnings.as_slice() else {
        panic!("one warning: {:?}", report.warnings);
    };
    assert_eq!(warning.type_name, "model.unused_calendar");
    assert_eq!(warning.path.as_deref(), Some("components[3]"));
    assert_eq!(warning.found.as_deref(), Some("day"));
    // What `allowed` says removes it.
    let used = line("shifts:\n- {calendar: day, applies_to: [weld], work: pause}\n");
    let quiet = validate(&registry, ModelSource::Text(&used, Format::Yaml));
    assert!(quiet.valid);
    assert_eq!(quiet.warnings, []);
    // A new version says it too, and so does the run, before its other warnings.
    let sets = parse_overrides(&["components.weld.cycle_time=6min"]).unwrap();
    let set = validate_with(&registry, ModelSource::Text(&unused, Format::Yaml), &sets);
    assert_eq!(set.warnings, report.warnings);
    let dir = TempDir::new();
    for seeds in [&[][..], &[3]] {
        let request = RunRequest {
            seeds,
            ..RunRequest::new()
        };
        let source = ModelSource::Text(&unused, Format::Yaml);
        let response = run(&registry, source, &request, &dir.store()).unwrap();
        assert_eq!(response.warnings[0], *warning);
    }
}

/// An invalid model has errors and no warnings, and a report without the key, as 0.2
/// wrote it, still reads.
#[test]
fn a_report_without_warnings_reads() {
    let registry = standard().unwrap();
    let report = validate(&registry, ModelSource::Text("{}", Format::Json));
    assert!(!report.valid);
    assert_eq!(report.warnings, []);
    let text = report.to_text().replace("  \"warnings\": []\n", "");
    let text = text.replace("\"valid\": false,\n}", "\"valid\": false\n}");
    assert!(!text.contains("warnings"), "{text}");
    let read = taktsim_model::decode_str::<ValidationReport>(&text, Format::Json).unwrap();
    assert_eq!(read, report);
}
