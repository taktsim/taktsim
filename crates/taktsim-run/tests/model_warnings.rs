//! What a valid model says and may not mean is a warning of `validate` and of `run`
//! (ADR-0052; issue #181, finding 22; issue #292).

mod support;

use support::TempDir;
use taktsim_components::standard;
use taktsim_model::{Format, parse_overrides};
use taktsim_run::{
    ModelSource, RunRequest, RunResponse, ValidationReport, run, validate, validate_with,
};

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

/// Crates of 2 cartons, each of 4 bottles and 1 lid, and one order for `product`; `lids`
/// is what the Source of the lids says beyond its material.
fn cartons(product: &str, lids: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: cartons}}\n\
         experiment: {{type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}}\n\
         materials: [{{id: bottle, unit: parts}}, {{id: lid, unit: parts}}]\n\
         products:\n\
         - {{id: carton, bom: [{{material: bottle, qty: 4 parts}}, {{material: lid, qty: 1 parts}}]}}\n\
         - {{id: crate, bom: [{{material: carton, qty: 2 parts}}]}}\n\
         orders:\n\
         - {{id: a, product: {product}, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02\"}}\n\
         components:\n\
         - {{id: bottles, type: Source, material: bottle, releases: orders}}\n\
         - {{id: lids, type: Source, material: lid{lids}}}\n\
         - {{id: pack, type: Assembly, produces: carton, cycle_time: 1min}}\n\
         - {{id: load, type: Assembly, produces: crate, cycle_time: 1min}}\n\
         - {{id: sink, type: Sink}}\n\
         flow: [[bottles, pack, load, sink], [lids, pack]]\n"
    )
}

/// The lids are not the main part of a carton, so no order reaches their Source and every
/// carton waits for one: the warning names the Source, where the run says only that nothing
/// more could move.
#[test]
fn a_source_that_releases_no_order_is_a_warning() {
    let registry = standard().unwrap();
    let warned = |text: &str| {
        let report = validate(&registry, ModelSource::Text(text, Format::Yaml));
        assert!(report.valid, "{:?}", report.errors);
        report.warnings
    };
    let idle = cartons("crate", ", releases: orders");
    let warnings = warned(&idle);
    let [warning] = warnings.as_slice() else {
        panic!("one warning: {warnings:?}");
    };
    assert_eq!(warning.type_name, "model.source_without_orders");
    assert_eq!(warning.path.as_deref(), Some("components[1].releases"));
    assert_eq!(warning.line, Some(12));
    assert!(warning.message.contains("`lids`"), "{}", warning.message);

    let dir = TempDir::new();
    let ran = |text: &str| {
        let source = ModelSource::Text(text, Format::Yaml);
        run(&registry, source, &RunRequest::new(), &dir.store()).unwrap()
    };
    let delivered = |response: &RunResponse| {
        let mut metrics = response.result.metrics.iter();
        let metric = metrics.find(|m| m.name == "delivered(sink)")?;
        metric.values.first()?.value.as_f64()
    };
    let response = ran(&idle);
    assert_eq!(response.warnings.first(), Some(warning));
    assert_eq!(delivered(&response), Some(0.0));

    // Both ways out that `allowed` names remove it: no `releases`, with which the crates
    // are made, and an order for the lid.
    let made = cartons("crate", "");
    assert_eq!(warned(&made), []);
    let response = ran(&made);
    assert_eq!(response.warnings, []);
    assert_eq!(delivered(&response), Some(5.0));
    let second = "- {id: b, product: lid, quantity: 5 parts, release: \"2026-03-02\", due: \"2026-03-02\"}\n";
    let ordered = idle.replace("components:\n", &format!("{second}components:\n"));
    assert_eq!(warned(&ordered), []);

    // An order for lids alone leaves the bottles out.
    let paths: Vec<_> = warned(&cartons("lid", ", releases: orders"))
        .into_iter()
        .map(|w| w.path)
        .collect();
    assert_eq!(paths, [Some("components[0].releases".to_owned())]);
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

/// Exceptions of which none is in the run, as when the year is mistyped, are a warning at the
/// first date; with one in the run, there is none. The run goes from Monday 2 March 2026 at
/// 06:00 to Wednesday at 06:00, and a shift of two dates before may reach into it.
#[test]
fn exceptions_that_are_all_outside_the_run_are_a_warning() {
    let registry = standard().unwrap();
    let warnings = |dates: &[&str], horizon: &str| {
        let mut text = line("shifts:\n- {calendar: day, applies_to: [weld], work: pause}\n")
            .replace("horizon: 2d", &format!("horizon: {horizon}"))
            .replace("[mon, tue]", "[mon, tue, wed, thu, fri, sat, sun]");
        if !dates.is_empty() {
            text.push_str("exceptions:\n");
        }
        for date in dates {
            text.push_str("- {date: \"");
            text.push_str(date);
            text.push_str("\", calendar: day, closed: true}\n");
        }
        let report = validate(&registry, ModelSource::Text(&text, Format::Yaml));
        assert!(report.valid, "{:?}", report.errors);
        report.warnings
    };
    let wrong_year = warnings(&["2025-03-03", "2025-03-04"], "2d");
    let [warning] = wrong_year.as_slice() else {
        panic!("one warning: {wrong_year:?}");
    };
    assert_eq!(warning.type_name, "model.exceptions_outside_run");
    assert_eq!(warning.path.as_deref(), Some("exceptions[0].date"));
    assert_eq!(warning.found.as_deref(), Some("2025-03-03"));
    assert!(warning.line.is_some() && warning.column.is_some());
    let allowed = warning.allowed.as_deref().unwrap();
    assert!(
        allowed.starts_with("a date from 2026-03-02 to 2026-03-04"),
        "{allowed}"
    );
    for quiet in [
        &[][..],
        &["2025-03-03", "2026-03-04"],
        &["2026-03-02"],
        &["2026-02-28"],
    ] {
        assert_eq!(warnings(quiet, "2d"), [], "{quiet:?}");
    }
    for outside in ["2026-02-27", "2026-03-05"] {
        assert_eq!(warnings(&[outside], "2d").len(), 1, "{outside}");
    }
    // Until midnight, the run has nothing of Tuesday.
    assert_eq!(warnings(&["2026-03-03"], "18h").len(), 1);
    assert_eq!(warnings(&["2026-03-03"], "19h"), []);
}

/// A station with recorded stops draws none of its own: a kind without an entry is named,
/// since it may have been forgotten; and so is a list of which nothing is in the run.
#[test]
fn recorded_stops_that_say_less_than_they_seem_are_warnings() {
    let registry = standard().unwrap();
    let warnings = |recorded: &str| -> Vec<(String, String)> {
        let text = line("shifts:\n- {calendar: day, applies_to: [weld], work: pause, repairs: pause}\n")
            .replace("cycle_time: 5min", "cycle_time: 5min, stops: [{stop: jam, every: {cycles: 9}, duration: 4min}, {stop: tool, every: {cycles: 90}, duration: 9min}]");
        let text = format!("{text}recorded:\n{recorded}");
        let report = validate(&registry, ModelSource::Text(&text, Format::Yaml));
        assert!(report.valid, "{:?}", report.errors);
        let said = report.warnings.into_iter();
        said.map(|w| (w.type_name, w.path.unwrap_or_default()))
            .collect()
    };
    let jam = |from: &str| {
        format!(
            "- {{at: weld, stop: jam, times: [{{from: \"{from}T07:00:00+01:00\", lasts: 9min}}]}}\n"
        )
    };
    let of = |type_name: &str, path: &str| (type_name.to_owned(), path.to_owned());
    let tool = "- {at: weld, stop: tool, times: []}\n";
    let missing = warnings(&jam("2026-03-02"));
    assert_eq!(missing, [of("model.stops_not_drawn", "recorded[0].at")]);
    assert_eq!(warnings(&(jam("2026-03-02") + tool)), []);
    assert_eq!(
        warnings(&(jam("2026-03-02") + "- {at: weld, stop: tool, drawn: true}\n")),
        []
    );
    let outside = warnings(&(jam("2025-03-02") + tool));
    assert_eq!(
        outside,
        [of("model.recorded_outside_run", "recorded[0].times")]
    );
}
