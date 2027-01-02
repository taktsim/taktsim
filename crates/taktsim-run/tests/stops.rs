//! The results of a station's kinds of stop, and their comparison with a plant's list of
//! stops (ADR-0067 §6, §7), against values worked out by hand from constant times.

mod support;

use support::{TempDir, run_text};
use taktsim_components::{Flow, FlowMessage, standard};
use taktsim_core::{ComponentId, TraceRecord, TraceSink};
use taktsim_model::{Format, Loader};
use taktsim_run::text::{self, Detail};
use taktsim_run::{
    CompareRequest, ComparisonDocument, Failure, Metric, ModelSource, Moment, ObservationSource,
    ResultDocument, RunRequest, RunResponse, StoredId, compare,
};

/// An hour of `cut`, always with a unit: jams at 10, 28.5, 40.5 and 59 min, each of 2 min;
/// tool changes at 17 and 42.5 min, each of 5; the power out at 25 and 51.5 min, each time
/// for 1.5 (`each_kind_counts_its_own_way` in `taktsim-components` says why).
const MODEL: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
    components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min, stops: [\
    {stop: jam, every: {running_time: 10min}, duration: 2min}, \
    {stop: tool-change, every: {cycles: 15}, duration: 5min, planned: true}, \
    {stop: power, every: {calendar_time: 25min}, duration: 90s}]}, {id: sink, type: Sink}]\n\
    flow: [[source, cut, sink]]\n";

#[allow(clippy::unwrap_used)] // Test helper.
fn response(yaml: &str) -> RunResponse {
    let dir = TempDir::new();
    let store = dir.store();
    run_text(yaml, &RunRequest::new(), &store).unwrap()
}

fn result(yaml: &str) -> ResultDocument {
    response(yaml).result
}

/// The rows of `name`, as `label=value,…: number`.
#[allow(clippy::unwrap_used)] // Test helper.
fn rows(metrics: &[Metric], name: &str) -> Vec<(String, f64)> {
    let metric = metrics.iter().find(|metric| metric.name == name).unwrap();
    metric
        .values
        .iter()
        .map(|row| {
            let labels = row.labels.iter().flatten();
            let labels: Vec<String> = labels
                .filter(|(key, _)| *key != "resource")
                .map(|(key, value)| format!("{key}={value}"))
                .collect();
            (labels.join(","), row.value.as_f64().unwrap())
        })
        .collect()
}

fn assert_rows(metrics: &[Metric], name: &str, expected: &[(&str, f64)]) {
    let found = rows(metrics, name);
    let same = found.len() == expected.len()
        && found
            .iter()
            .zip(expected)
            .all(|((a, x), (b, y))| a == b && (x - y).abs() < 1e-12);
    assert!(same, "{name}: {found:?}, not {expected:?}");
}

#[test]
fn number_length_and_share_of_each_kind() {
    let response = response(MODEL);
    let result = &response.result;
    let metrics = &result.metrics;
    assert_rows(
        metrics,
        "stops(cut)",
        &[
            ("", 8.0),
            ("stop=jam", 4.0),
            ("stop=tool-change", 2.0),
            ("stop=power", 2.0),
        ],
    );
    // The jam under way at the end is one of the four, and has no length yet.
    assert_rows(
        metrics,
        "stop_length(cut)",
        &[
            ("statistic=mean,stop=jam", 120.0),
            ("statistic=max,stop=jam", 120.0),
            ("statistic=mean,stop=tool-change", 300.0),
            ("statistic=max,stop=tool-change", 300.0),
            ("statistic=mean,stop=power", 90.0),
            ("statistic=max,stop=power", 90.0),
        ],
    );
    assert_rows(
        metrics,
        "stop_share(cut)",
        &[
            ("", 20.0 / 60.0),
            ("stop=jam", 7.0 / 60.0),
            ("stop=tool-change", 10.0 / 60.0),
            ("stop=power", 3.0 / 60.0),
        ],
    );
    // A breakdown is `down`, a planned stop `stopped`, and both lower availability.
    let states = rows(metrics, "state_shares(cut)");
    let share = |state: &str| {
        let row = states.iter().find(|(l, _)| *l == format!("state={state}"));
        row.unwrap().1
    };
    assert!((share("down") - 10.0 / 60.0).abs() < 1e-12);
    assert!((share("stopped") - 10.0 / 60.0).abs() < 1e-12);
    let oee = rows(metrics, "oee(cut)");
    let availability = oee.iter().find(|(l, _)| l == "factor=availability");
    assert!((availability.unwrap().1 - 40.0 / 60.0).abs() < 1e-12);
    let text = text::run(&response, &standard().unwrap(), Detail::Plain);
    assert!(
        text.contains(
            "cut 33 % of planned time: tool-change 17 % (2 stops, average 5 min) · \
             jam 12 % (4 stops, average 2 min) · power 5 % (2 stops, average 1 min 30 s)"
        ),
        "{text}"
    );
}

/// A station with `mtbf` has its breakdowns in `state_shares`, as before, and none of the
/// new results.
#[test]
fn a_station_with_mtbf_has_no_new_results() {
    let result = result(&MODEL.replace(
        &MODEL[MODEL.find("stops: [").unwrap()..MODEL.find("}, {id: sink").unwrap()],
        "mtbf: 25min, mttr: 90s",
    ));
    let names: Vec<&str> = result.metrics.iter().map(|m| m.name.as_str()).collect();
    assert!(names.contains(&"state_shares(cut)"));
    assert!(
        !names.iter().any(|name| name.starts_with("stop")),
        "{names:?}"
    );
}

/// One stop of 30 min that begins 10 min before the shifts change, in the time of two
/// shifts of 8 h: it counts in the shift it began in, its length in the one it ended in,
/// and its time in both.
#[test]
fn a_stop_over_a_change_of_shift() {
    let result = result(
        "format: \"1.0\"\nmodel: {name: m}\n\
         experiment: {type: terminating, horizon: 16h, start: \"2026-03-02T06:00:00Z\"}\n\
         components: [{id: plan, type: ShiftCalendar, pattern: [\
         {shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}, \
         {shift: late, days: [mon], from: \"14:00\", to: \"22:00\"}]}, \
         {id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min, \
         stops: [{stop: jam, every: {calendar_time: 470min}, duration: 30min}]}, \
         {id: sink, type: Sink}]\n\
         flow: [[source, cut, sink]]\n\
         shifts: [{calendar: plan, applies_to: [cut], work: pause, failures: pause, repairs: pause}]\n",
    );
    let shifts = result.shifts.unwrap();
    let (early, late) = (&shifts[0].metrics, &shifts[1].metrics);
    assert_rows(early, "stops(cut)", &[("", 1.0), ("stop=jam", 1.0)]);
    assert_rows(late, "stops(cut)", &[("", 0.0), ("stop=jam", 0.0)]);
    let share = |metrics, minutes: f64| {
        let share = minutes / 480.0;
        assert_rows(
            metrics,
            "stop_share(cut)",
            &[("", share), ("stop=jam", share)],
        );
    };
    share(early, 10.0);
    share(late, 20.0);
    assert_rows(
        late,
        "stop_length(cut)",
        &[
            ("statistic=mean,stop=jam", 1800.0),
            ("statistic=max,stop=jam", 1800.0),
        ],
    );
}

/// Which stop holds the station up at each moment, and since when, also where one follows
/// another without a change of state.
#[test]
fn a_moment_names_the_stop_under_way() {
    struct Watching {
        moment: Moment<Flow>,
        stops: Vec<(String, Option<String>)>,
        since: Vec<String>,
    }
    impl TraceSink<FlowMessage> for Watching {
        fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
            self.moment.push(record).unwrap();
            let stop = self.moment.stopped_by(ComponentId::from_index(1));
            let stop = stop.map(|stop| stop.name.clone());
            if self.stops.last().map(|(_, last)| last) != Some(&stop) {
                let cut = self.moment.component(ComponentId::from_index(1)).unwrap();
                self.since.push(cut.held_since().to_string());
                self.stops.push((self.moment.time().to_string(), stop));
            }
        }
    }
    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(&MODEL.replace(", planned: true", ""), Format::Yaml)
        .unwrap();
    let mut watching = Watching {
        moment: Moment::new(&registry, model.document()),
        stops: Vec::new(),
        since: Vec::new(),
    };
    registry
        .prepare(&model, taktsim_components::RunOptions::new().seed(1))
        .unwrap()
        .run(&mut watching)
        .unwrap();
    let found: Vec<String> = watching
        .stops
        .iter()
        .map(|(time, stop)| format!("{time} {}", stop.as_deref().unwrap_or("-")))
        .collect();
    assert_eq!(
        found[..12],
        [
            "0s -",
            "10min jam",
            "12min -",
            "17min tool-change",
            "22min -",
            "25min power",
            "1590s -",
            "1710s jam",
            "1830s -",
            "2430s jam",
            "2550s -",
            "2550s tool-change",
        ]
    );
    // At 2550 s the jam ends and the tool change begins: `down` since 2430 s, held by the
    // tool change since 2550 s.
    let begins = |i: usize| (found[i].as_str(), watching.since[i].as_str());
    assert_eq!(begins(9), ("2430s jam", "2430s"));
    assert_eq!(begins(11), ("2550s tool-change", "2550s"));
}

/// `csv` against `checks`, one entry each line, for a run of `MODEL`.
fn compared(csv: &str, checks: &[&str]) -> Result<ComparisonDocument, Failure> {
    compared_with(MODEL, "", csv, checks)
}

/// The same for a run of `model`, with `periods` above the checks.
#[allow(clippy::unwrap_used)] // Test helper.
fn compared_with(
    model: &str,
    periods: &str,
    csv: &str,
    checks: &[&str],
) -> Result<ComparisonDocument, Failure> {
    let dir = TempDir::new();
    let store = dir.store();
    let run = run_text(model, &RunRequest::new(), &store).unwrap().result;
    let id = StoredId::Run(run.runs[0].run_id.clone().unwrap());
    let entries: Vec<String> = checks.iter().map(|c| format!("  - {{{c}}}\n")).collect();
    let checks = format!(
        "format: taktsim-checks/1\n{periods}checks:\n{}",
        entries.concat()
    );
    let request = CompareRequest {
        id: &id,
        observations: ObservationSource::Text(&format!(
            "timestamp,entity,signal,value,unit\n{csv}"
        )),
        checks: ModelSource::Text(&checks, Format::Yaml),
    };
    compare(&standard().unwrap(), &store, &request).map(|response| response.result)
}

/// The plant's list of one hour: a stop a row, from its start on, with its reason and how
/// long it took. The first jam began before the hour and ended in it, the last ended after
/// it.
const LIST: &str = "2026-03-02T05:59:00Z,Cut,jam,3,min\n\
    2026-03-02T06:10:00Z,Cut,jam,2,min\n\
    2026-03-02T06:20:00Z,Cut,foil jam,240,s\n\
    2026-03-02T06:30:00Z,Cut,blade,5,min\n\
    2026-03-02T06:40:00Z,Cut,cleaning,10,min\n\
    2026-03-02T06:58:00Z,Cut,jam,20,min\n";

#[test]
fn a_plants_list_of_stops_by_hand() {
    let data = "data: {entity: Cut, signal: [jam, foil jam], kind: events}";
    let document = compared(
        LIST,
        &[
            &format!("metric: \"stops(cut)[stop=jam]\", {data}, threshold: {{absolute: 1 stops}}"),
            &format!("metric: \"stop_length(cut)[stop=jam]\", {data}, threshold: {{absolute: 30s}}"),
            &format!("metric: \"stop_length(cut)[stop=jam,statistic=max]\", {data}, threshold: {{relative: 5%}}"),
            "metric: \"stops(cut)[stop=tool-change]\", data: {entity: Cut, signal: blade, kind: events}, threshold: {relative: 5%}",
            "metric: stops(cut), data: {entity: Cut, signal: [jam, foil jam, blade], kind: events}, threshold: {relative: 5%}",
        ],
    )
    .unwrap();
    let values: Vec<(Option<f64>, Option<f64>)> = document
        .checks
        .iter()
        .map(|check| (check.simulated.value, check.measured.value))
        .collect();
    // Begun in the hour: three jams and a blade. Ended in it: jams of 3, 2 and 4 min.
    assert_eq!(
        values,
        [
            (Some(4.0), Some(3.0)),
            (Some(120.0), Some(180.0)),
            (Some(120.0), Some(240.0)),
            (Some(2.0), Some(1.0)),
            (Some(8.0), Some(4.0)),
        ]
    );
    let jam = &document.checks[2];
    assert_eq!(jam.row.label.as_deref(), Some("stop=jam"));
    assert_eq!(jam.row.statistic.as_deref(), Some("max"));
    assert_eq!(jam.data.signal, "jam");
    assert_eq!(
        jam.data.signals.as_deref(),
        Some(&["jam".to_owned(), "foil jam".to_owned()][..])
    );
    assert_eq!(document.checks[3].data.signals, None);
    // A reason that no check names is listed.
    let unused: Vec<(&str, &str, u64)> = document
        .unused
        .iter()
        .map(|group| (group.reason.as_str(), group.signal.as_str(), group.count))
        .collect();
    assert_eq!(unused, [("unmapped", "cleaning", 1)]);
    let text = text::comparison(&document, Detail::Plain);
    assert!(text.contains("longest stop: jam"), "{text}");
}

/// A stop whose length nobody wrote down still came: it counts, also where it is the only row
/// of a period, and the average length leaves it out.
#[test]
#[allow(clippy::unwrap_used)] // Test.
fn a_stop_without_a_length_counts() {
    let list = LIST.replace("06:10:00Z,Cut,jam,2,", "06:10:00Z,Cut,jam,,");
    let data = "data: {entity: Cut, signal: [jam, foil jam], kind: events}";
    let number =
        &format!("metric: \"stops(cut)[stop=jam]\", {data}, threshold: {{absolute: 1 stops}}");
    let length =
        &format!("metric: \"stop_length(cut)[stop=jam]\", {data}, threshold: {{absolute: 30s}}");
    let measured = |list: &str, checks: &[&str]| -> Vec<Option<f64>> {
        let document = compared(list, checks).unwrap();
        document
            .checks
            .iter()
            .map(|check| check.measured.value)
            .collect()
    };
    // The jams that ended in the hour took 3 and 4 min.
    assert_eq!(measured(&list, &[number, length]), [Some(3.0), Some(210.0)]);
    let unused = |checks: &[&str]| {
        let document = compared(&list, checks).unwrap();
        let groups = document.unused.iter();
        groups
            .filter(|group| group.reason == "missing_value")
            .count()
    };
    assert_eq!((unused(&[number, length]), unused(&[length])), (0, 1));
    let only = list
        .lines()
        .filter(|row| !row.contains("cleaning"))
        .map(|row| {
            row.rsplit_once(',')
                .unwrap()
                .0
                .rsplit_once(',')
                .unwrap()
                .0
                .to_owned()
                + ",,min\n"
        })
        .collect::<String>();
    assert_eq!(measured(&only, &[number]), [Some(3.0)]);
}

/// Stops of 60, 20 and 60 min in two early shifts, the second to the very end of its
/// shift: it ended there, as the model counts it, and is not lost between the shifts.
#[test]
fn a_stop_to_the_end_of_a_shift_ended_in_it() {
    let document = compared_with(
        "format: \"1.0\"\nmodel: {name: m}\n\
         experiment: {type: terminating, horizon: 48h, start: \"2026-03-02T00:00:00Z\"}\n\
         components: [{id: plan, type: ShiftCalendar, pattern: [\
         {shift: early, days: [mon, tue], from: \"06:00\", to: \"14:00\"}]}, \
         {id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min, \
         stops: [{stop: jam, every: {calendar_time: 460min}, duration: 20min}]}, \
         {id: sink, type: Sink}]\n\
         flow: [[source, cut, sink]]\n\
         shifts: [{calendar: plan, applies_to: [cut], work: pause, failures: pause, repairs: pause}]\n",
        "periods: {calendar: plan}\n",
        "2026-03-02T09:00:00Z,Cut,jam,60,min\n\
         2026-03-02T13:40:00Z,Cut,jam,20,min\n\
         2026-03-03T07:00:00Z,Cut,jam,60,min\n",
        &["metric: \"stop_length(cut)[stop=jam]\", \
           data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}"],
    )
    .unwrap();
    // The model's one jam a shift is from 13:40 to 14:00 too.
    let check = &document.checks[0];
    assert_eq!(check.simulated.value, Some(1200.0));
    // 60 and 20 min on Monday, 60 on Tuesday: 40 and 60 a shift.
    let rows: Vec<u64> = document.periods.iter().map(|period| period.rows).collect();
    assert_eq!(rows, [2, 1]);
    assert_eq!(check.measured.value, Some(3000.0));
}

/// A reason that no row has counts as no stops, and the comparison says so, once for each,
/// with the reasons that no check names.
#[test]
fn a_reason_without_rows_is_said() {
    const NAMES_CUT: &str = "metric: stops(cut), data: {entity: Cut, signal: jam, kind: events}, \
                             threshold: {relative: 5%}";
    let data =
        "data: {entity: Cut, signal: [jam, foli jam], kind: events}, threshold: {relative: 5%}";
    let checks = [
        format!("metric: \"stops(cut)[stop=jam]\", {data}"),
        format!("metric: \"stop_length(cut)[stop=jam]\", {data}"),
    ];
    let list = LIST.replace("foil jam", "foil: jam");
    let texts = [checks[0].as_str(), checks[1].as_str()];
    let document = compared(&list, &texts).unwrap();
    let said: Vec<_> = document
        .warnings
        .iter()
        .filter(|w| w.type_name == "compare.reason_without_rows")
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].path.as_deref(), Some("checks[0].data.signal"));
    assert_eq!(said[0].found.as_deref(), Some("foli jam"));
    assert_eq!(
        said[0].allowed.as_deref(),
        Some("a reason the data have; no check names \"blade\", \"cleaning\", \"foil: jam\"")
    );
    // The closest, in quotes for its colon.
    let example = said[0].example.as_deref();
    assert_eq!(example, Some("signal: \"foil: jam\""));
    let text = text::comparison(&document, Detail::Plain);
    assert!(
        text.contains(
            "The data have no stop of Cut with the reason \"foli jam\", so it counts as none: \
             check its spelling, or leave it if there was no such stop; no check names \
             \"blade\", \"cleaning\", \"foil: jam\"."
        ),
        "{text}"
    );
    // A wrong machine is said once, as the machine. Another check names rows of the right one.
    let wrong = checks.clone().map(|check| check.replace("Cut", "cut"));
    let document = compared(LIST, &[&wrong[0], &wrong[1], NAMES_CUT]).unwrap();
    let said: Vec<_> = document
        .warnings
        .iter()
        .filter(|w| w.type_name == "compare.reason_without_rows")
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].path.as_deref(), Some("checks[0].data.entity"));
    assert_eq!(said[0].found.as_deref(), Some("cut"));
    assert_eq!(said[0].allowed.as_deref(), Some("\"Cut\""));
    assert_eq!(said[0].example.as_deref(), Some("entity: \"Cut\""));
    // No row at all is said by the periods, not by each reason.
    let empty = compared("", &texts).unwrap();
    let types: Vec<&str> = empty
        .warnings
        .iter()
        .map(|w| w.type_name.as_str())
        .collect();
    assert!(!types.contains(&"compare.reason_without_rows"), "{types:?}");
}

#[test]
fn every_error_of_a_check_of_stops_names_its_field() {
    let one = "data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 5%}";
    let with = |metric: &str| format!("metric: \"{metric}\", {one}");
    let several = |names: &str| {
        format!(
            "metric: stops(cut), data: {{entity: Cut, signal: {names}, kind: events}}, threshold: {{relative: 5%}}"
        )
    };
    let cases = [
        (with("stops(cut)[stop=jem]"), "checks[0].metric", "jam, tool-change, power"),
        (with("stops(cut)[stop=jam,statistic=max]"), "checks[0].metric", "one label, `stop`"),
        (with("stops(cut)[state=down]"), "checks[0].metric", "one label, `stop`"),
        (with("stop_length(cut)"), "checks[0].metric", "one kind of stop"),
        (with("stop_length(cut)[stop=jam,statistic=p90]"), "checks[0].metric", "mean, max"),
        (with("stop_length(cut)[stop=jam,stop=power]"), "checks[0].metric", "`stop` and `statistic`"),
        (with("stop_share(cut)"), "checks[0].metric", "stop_length(<id>)"),
        (with("stops(sink)"), "checks[0].metric", "Machine"),
        (several("[]"), "checks[0].data.signal", "at least one name"),
        (several("[jam, jam]"), "checks[0].data.signal", "each once"),
        (several("[1]"), "checks[0].data.signal[0]", "a name"),
        (several("jam").replace("events", "held"), "checks[0].data.kind", "events"),
        (several("jam").replace("relative: 5%", "absolute: 2 parts"), "checks[0].threshold.absolute", "a number of stops"),
        (
            "metric: throughput(sink), data: {entity: Cut, signal: [good, more], kind: events}, threshold: {relative: 5%}".to_owned(),
            "checks[0].data.signal",
            "one name",
        ),
    ];
    for (check, path, allowed) in cases {
        let failure = compared("", &[&check]).unwrap_err();
        let line = &failure.diagnostics[0];
        assert_eq!(line.path.as_deref(), Some(path), "{check}: {line:?}");
        let said = line.allowed.clone().unwrap();
        assert!(said.contains(allowed), "{check}: {said}");
        assert!(line.example.is_some(), "{check}: {line:?}");
    }
    let failure = compared(
        "2026-03-02T06:10:00Z,Cut,jam,2,parts\n",
        &[&with("stops(cut)")],
    );
    assert_eq!(
        failure.unwrap_err().diagnostics[0].type_name,
        "compare.unit_mismatch"
    );
}
