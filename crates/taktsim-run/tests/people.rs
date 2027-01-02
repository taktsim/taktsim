//! The results of a line whose people clear its stops (ADR-0068 §7), against values worked
//! out by hand from constant times.

mod support;

use support::{TempDir, run_text};
use taktsim_components::{Flow, FlowMessage, StationTask, standard};
use taktsim_core::{ComponentId, TraceRecord, TraceSink};
use taktsim_model::{Format, Loader};
use taktsim_run::text::{self, Detail};
use taktsim_run::{Metric, Moment, ResultDocument, RunRequest, UnstoredRequest, run_unstored};

/// Worked out by hand: one fitter who walks a minute. `a` jams at 10 min and
/// `b` at 11 min, each for 3 min. `a` waits from 10 to 11 min, `b` from 11 to 15 min.
const SHARED: &str = "format: \"1.0\"\nmodel: {name: m}\n\
    experiment: {type: terminating, horizon: 20min, start: \"2026-03-02T06:00:00Z\"}\n\
    components:\n\
    - {id: s1, type: Source}\n\
    - {id: s2, type: Source}\n\
    - {id: a, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 10min}, duration: 3min, by: fitter}]}\n\
    - {id: b, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 11min}, duration: 3min, by: fitter}]}\n\
    - {id: sink, type: Sink}\n\
    - {id: fitter, type: Operator, people: 1, walking_time: 1min}\n\
    flow: [[s1, a, sink], [s2, b, sink]]\n";

#[allow(clippy::unwrap_used)] // Test helper.
fn result(yaml: &str) -> ResultDocument {
    let dir = TempDir::new();
    let store = dir.store();
    run_text(yaml, &RunRequest::new(), &store).unwrap().result
}

/// The rows of `name`, as `label=value,…` and minutes of a run of `minutes`.
#[allow(clippy::unwrap_used)] // Test helper.
fn minutes(metrics: &[Metric], name: &str, minutes: f64) -> Vec<(String, f64)> {
    let metric = metrics.iter().find(|metric| metric.name == name).unwrap();
    let rows = metric.values.iter().map(|row| {
        let labels = row.labels.iter().flatten();
        let labels: Vec<String> = labels
            .filter(|(key, _)| !["resource", "calendar"].contains(&key.as_ref()))
            .map(|(_, value)| value.clone())
            .collect();
        (labels.join(" "), row.value.as_f64().unwrap() * minutes)
    });
    rows.filter(|(_, minutes)| *minutes != 0.0).collect()
}

fn assert_minutes(metrics: &[Metric], name: &str, of: f64, expected: &[(&str, f64)]) {
    let found = minutes(metrics, name, of);
    let same = found.len() == expected.len()
        && found
            .iter()
            .zip(expected)
            .all(|((a, x), (b, y))| a == b && (x - y).abs() < 1e-9);
    assert!(same, "{name}: {found:?}, not {expected:?}");
}

#[test]
fn two_machines_that_share_one_person_wait_as_worked_out_by_hand() {
    let result = result(SHARED);
    let metrics = &result.metrics;
    let of = |name: &str, expected: &[(&str, f64)]| assert_minutes(metrics, name, 20.0, expected);
    of(
        "state_shares(a)",
        &[("busy", 16.0), ("down", 3.0), ("unattended", 1.0)],
    );
    of(
        "state_shares(b)",
        &[("busy", 13.0), ("down", 3.0), ("unattended", 4.0)],
    );
    // He clears two jams and walks to each.
    of(
        "state_shares(fitter)",
        &[("busy", 6.0), ("walking", 2.0), ("free", 12.0)],
    );
    // A stop is as long as the machine stands still, with the wait (§4).
    assert_minutes(
        metrics,
        "stop_length(a)",
        1.0 / 60.0,
        &[("mean jam", 4.0), ("max jam", 4.0)],
    );
    assert_minutes(
        metrics,
        "stop_length(b)",
        1.0 / 60.0,
        &[("mean jam", 7.0), ("max jam", 7.0)],
    );
    of("stop_share(b)", &[("", 7.0), ("jam", 7.0)]);
    // The wait lowers the availability: 13 of 20 minutes.
    let oee = metrics.iter().find(|metric| metric.name == "oee(b)");
    let availability = oee.and_then(|metric| {
        let mut rows = metric.values.iter();
        rows.find(|row| {
            let mut labels = row.labels.iter().flatten();
            labels.any(|(_, value)| value == "availability")
        })
    });
    let availability = availability.and_then(|row| row.value.as_f64());
    assert!(availability.is_some_and(|x| (x - 13.0 / 20.0).abs() < 1e-12));
}

/// The shares of a group are of the time of all its people: with a second fitter both jams
/// are cleared at once, 8 of 40 minutes.
#[test]
fn a_group_shares_the_time_of_all_its_people() {
    let result = result(&SHARED.replace("people: 1", "people: 2"));
    let metrics = &result.metrics;
    for station in ["a", "b"] {
        let name = format!("state_shares({station})");
        let expected = [("busy", 16.0), ("down", 3.0), ("unattended", 1.0)];
        assert_minutes(metrics, &name, 20.0, &expected);
    }
    let expected = [("busy", 6.0), ("walking", 2.0), ("free", 32.0)];
    assert_minutes(metrics, "state_shares(fitter)", 40.0, &expected);
}

/// A group in shifts: the first ends at 12 min in the middle of the jam of `a`, the second is
/// there from 13 min on. `a` has 2 min left, and the walk starts again.
#[test]
fn the_shares_of_people_who_go_home() {
    let shifts = SHARED
        .replace(
            "components:\n",
            "components:\n\
             - {id: day, type: ShiftCalendar, pattern: [{shift: one, days: [mon], from: \"06:00\", to: \"06:12\"}, {shift: two, days: [mon], from: \"06:13\", to: \"06:20\"}]}\n",
        )
        .replace(
            "flow:",
            "shifts: [{calendar: day, applies_to: [fitter], work: pause}]\nflow:",
        );
    let result = result(&shifts);
    let metrics = &result.metrics;
    // 10 to 11 waiting, 11 to 12 cleared, 12 to 14 waiting, 14 to 16 cleared; then `b`, from
    // 17 to 20 min.
    let expected = [("busy", 14.0), ("down", 3.0), ("unattended", 3.0)];
    assert_minutes(metrics, "state_shares(a)", 20.0, &expected);
    let expected = [("busy", 11.0), ("down", 3.0), ("unattended", 6.0)];
    assert_minutes(metrics, "state_shares(b)", 20.0, &expected);
    let expected = [
        ("busy", 6.0),
        ("walking", 3.0),
        ("free", 10.0),
        ("off", 1.0),
    ];
    assert_minutes(metrics, "state_shares(fitter)", 20.0, &expected);
}

/// Tells the fitter's place and what `a` and `b` need, after every event at one of `times`.
struct Watch {
    moment: Moment<Flow>,
    said: Vec<String>,
}

impl TraceSink<FlowMessage> for Watch {
    #[allow(clippy::unwrap_used, clippy::panic)] // Test helper.
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        if let TraceRecord::Event { time, .. } = record
            && *time > self.moment.time()
        {
            let component = |at| self.moment.component(ComponentId::from_index(at)).unwrap();
            let [fitter] = component(5).people() else {
                panic!("one fitter");
            };
            let at = fitter.at.map(|(station, task)| (station.index(), task));
            let says = format!(
                "{} {at:?} since {}",
                fitter.state.unwrap_or("nothing"),
                fitter.since
            );
            let wants =
                [2, 3].map(|at| u8::from(component(at).wants() == Some(StationTask::Stop(0))));
            let says = format!("{says}, wanted {wants:?}");
            if self.said.last() != Some(&says) {
                self.said.push(says);
            }
        }
        self.moment.push(record).unwrap();
    }
}

#[test]
#[allow(clippy::unwrap_used)] // Test helper.
fn a_moment_says_where_each_person_is() {
    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(SHARED, Format::Yaml)
        .unwrap();
    let mut watch = Watch {
        moment: Moment::new(&registry, model.document()),
        said: Vec::new(),
    };
    run_unstored(&registry, &model, &UnstoredRequest::default(), &mut watch).unwrap();
    assert_eq!(
        watch.said,
        [
            "free None since 0s, wanted [0, 0]",
            "walking Some((2, Stop(0))) since 10min, wanted [1, 0]",
            "busy Some((2, Stop(0))) since 11min, wanted [1, 1]",
            "walking Some((3, Stop(0))) since 14min, wanted [0, 1]",
            "busy Some((3, Stop(0))) since 15min, wanted [0, 1]",
            "free None since 18min, wanted [0, 0]",
        ]
    );
}

#[test]
#[allow(clippy::unwrap_used)] // Test helper.
fn the_text_says_it_in_words() {
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(SHARED, &RunRequest::new(), &store).unwrap();
    let text = text::run(&response, &standard().unwrap(), Detail::Plain);
    for line in [
        "  a       working 80 % · waiting for people 5 % · broken down 15 %",
        "  b       working 65 % · waiting for people 20 % · broken down 15 %",
        "  fitter  working 30 % · walking 10 % · free 60 %",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

/// People who do not walk are busy or free, two states as a Source has. Both are said,
/// also of a group that is never free.
#[test]
#[allow(clippy::unwrap_used)] // Test helper.
fn the_text_says_what_people_do_who_do_not_walk() {
    let yaml = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 20min}\n\
        components:\n\
        - {id: s, type: Source}\n\
        - {id: a, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: 5min}, duration: 5min, by: fitter}]}\n\
        - {id: b, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {calendar_time: 1ms}, duration: 1h, by: mover}]}\n\
        - {id: sink, type: Sink}\n\
        - {id: fitter, type: Operator, people: 1}\n\
        - {id: mover, type: Operator, people: 1}\n\
        flow: [{from: s, to: [a, b]}, [a, sink], [b, sink]]\n";
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(yaml, &RunRequest::new(), &store).unwrap();
    let registry = standard().unwrap();
    let plain = text::run(&response, &registry, Detail::Plain);
    for line in [
        "  fitter  working 50 % · free 50 %",
        "  mover   working >99 % · free <1 %",
    ] {
        assert!(plain.contains(line), "{line}: {plain}");
    }
    let full = text::run(&response, &registry, Detail::Full);
    for line in ["fitter     50 %  50 %", "mover     >99 %  <1 %"] {
        assert!(full.contains(line), "{line}: {full}");
    }
}

/// One person who loads a machine without a walk is busy or free, and both are said.
#[test]
#[allow(clippy::unwrap_used)] // Test helper.
fn the_text_says_what_people_do_who_load() {
    let yaml = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 20min}\n\
        components:\n\
        - {id: s, type: Source}\n\
        - {id: a, type: Machine, cycle_time: 45s, load: {time: 15s, by: loader}}\n\
        - {id: b, type: Machine, cycle_time: 45s, cycle_by: worker}\n\
        - {id: sink, type: Sink}\n\
        - {id: loader, type: Operator, people: 1}\n\
        - {id: worker, type: Operator, people: 1}\n\
        flow: [{from: s, to: [a, b]}, [a, sink], [b, sink]]\n";
    let dir = TempDir::new();
    let store = dir.store();
    let response = run_text(yaml, &RunRequest::new(), &store).unwrap();
    let registry = standard().unwrap();
    let plain = text::run(&response, &registry, Detail::Plain);
    for line in [
        "  loader  working 25 % · free 75 %",
        "  worker  working 100 %",
    ] {
        assert!(plain.contains(line), "{line}: {plain}");
    }
    let full = text::run(&response, &registry, Detail::Full);
    for line in ["loader     25 %  75 %", "worker    100 %     –"] {
        assert!(full.contains(line), "{line}: {full}");
    }
}

/// Says after each record what `a` does, for which task, and since when.
struct Since {
    moment: Moment<Flow>,
    said: Vec<String>,
}

#[allow(clippy::unwrap_used)] // Test helper.
impl TraceSink<FlowMessage> for Since {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) {
        self.moment.push(record).unwrap();
        let a = self.moment.component(ComponentId::from_index(1)).unwrap();
        let state = a.state().map_or("nothing", |state| state.name);
        self.said
            .push(format!("{state} {:?} {}", a.wants(), a.held_since()));
    }
}

/// `a` waits for its loader from 105 s on, breaks down at 2 min, and waits for its repair
/// from then on, though it stood still before. The loader and fitter are at `b` meanwhile.
#[test]
#[allow(clippy::unwrap_used)] // Test helper.
fn a_wait_counts_from_when_it_is_for_this_task() {
    let yaml = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 3min}\n\
        components:\n\
        - {id: s, type: Source}\n\
        - {id: a, type: Machine, cycle_time: 90s, load: {time: 15s, by: hands}, mtbf: 2min, mttr: 1min, repair_by: hands}\n\
        - {id: b, type: Machine, cycle_time: 10min, cycle_by: hands}\n\
        - {id: sink, type: Sink}\n\
        - {id: hands, type: Operator, people: 1}\n\
        flow: [{from: s, to: [a, b]}, [a, sink], [b, sink]]\n";
    let registry = standard().unwrap();
    let model = Loader::new(registry.catalog())
        .load_str(yaml, Format::Yaml)
        .unwrap();
    let mut watch = Since {
        moment: Moment::new(&registry, model.document()),
        said: Vec::new(),
    };
    run_unstored(&registry, &model, &UnstoredRequest::default(), &mut watch).unwrap();
    assert!(
        watch
            .said
            .contains(&"unattended Some(Load) 105s".to_owned()),
        "{:?}",
        watch.said
    );
    assert_eq!(watch.said.last().unwrap(), "unattended Some(Repair) 2min");
}

/// A horizon of whole days from the start of a shift ends the run just as another shift begins.
/// The last work waits there for somebody who is missing in that shift too, or for two people
/// of whom one is: no stall, as they come back in a later shift (ADR-0074 §4).
#[test]
fn a_run_that_ends_as_a_shift_begins_waits_for_who_is_missing() {
    let line = |people: u32, by: &str| {
        let days = "days: [mon, tue, wed, thu, fri, sat, sun]";
        let entry =
            |day: u32| format!("- {{date: \"2026-03-{day:02}\", group: fitters, missing: 1}}\n");
        let missing = (2..=9).map(entry).collect::<Vec<_>>().concat();
        format!(
            "format: \"1.0\"\nmodel: {{name: m}}\n\
             experiment: {{type: terminating, horizon: 3d, start: \"2026-03-02T06:00:00+01:00\"}}\n\
             components:\n\
             - {{id: fitters, type: Operator, people: {people}}}\n\
             - {{id: two, type: ShiftCalendar, pattern: [{{shift: early, {days}, from: \"06:00\", \
             to: \"14:00\"}}, {{shift: late, {days}, from: \"14:00\", to: \"22:00\"}}]}}\n\
             - {{id: source, type: Source}}\n\
             - {{id: cut, type: Machine, cycle_time: 1h, stops: [{{stop: jam, every: \
             {{calendar_time: {{dist: exponential, mean: 4h}}}}, duration: 30min, by: {by}}}]}}\n\
             - {{id: sink, type: Sink}}\n\
             flow: [[source, cut, sink]]\n\
             shifts: [{{calendar: two, applies_to: [fitters], work: pause}}]\n\
             exceptions:\n{missing}"
        )
    };
    let stated = line(1, "fitters");
    // The same with 15 % missing by chance, and no exceptions.
    let drawn = stated.split("exceptions:").next().unwrap();
    let drawn = drawn
        .replace("people: 1", "people: 1, missing: 15%")
        .replace("horizon: 3d", "horizon: 7d");
    for yaml in [&stated, &line(2, "{of: fitters, people: 2}"), &drawn] {
        let dir = TempDir::new();
        let seeds: Vec<u64> = (1..=20).collect();
        let request = RunRequest {
            seeds: &seeds,
            ..RunRequest::new()
        };
        let ran = run_text(yaml, &request, &dir.store()).unwrap().result;
        assert!(ran.complete);
        let ended = |run: &taktsim_run::RunEntry| run.stop_reason == "horizon";
        assert!(ran.runs.iter().all(ended));
    }
}
