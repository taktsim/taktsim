//! `sweep` (ADR-0070): each setting is the run that `run` makes with that value, every two
//! are compared as `what-if` compares them, and the level is corrected for all of them.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)] // Helpers of tests.

mod support;

use std::cell::RefCell;
use std::num::{NonZeroU32, NonZeroU64};

use proptest::prelude::*;
use support::TempDir;
use taktsim_model::{Format, decode_str, parse_overrides};
use taktsim_run::{
    Budget, Ended, Failure, FailureClass, ModelSource, RunRequest, SeedSpec, Store, StoredId,
    SweepDocument, SweepRequest, SweepResponse, SweepRow, Vary, WhatIfRequest, list_store,
    parse_what_if_args, run, sweep, what_if,
};

/// Two stations and pallets that go round. With the seed of the model every time drawn.
const ROUND: &str = "format: \"1.0\"\nmodel: {name: round, seed: 1}\n\
    experiment: {type: terminating, horizon: 8h}\n\
    components: [{id: pallets, type: Equipment, count: 3, return_time: 40s}, {id: source, type: Source}, \
    {id: load, type: Machine, cycle_time: 20s, attaches: pallets}, \
    {id: weld, type: Machine, cycle_time: {dist: normal, mean: 60s, sd: 10s}, releases: pallets}, \
    {id: sink, type: Sink}]\nflow: [[source, load, weld, sink]]\n";

/// Two parts of one box each need a fixture until they are joined. With two fixtures both go
/// to the bodies, so that no lid gets one; with five the line always goes on.
const STUCK_WITH_TWO: &str = "format: \"1.0\"\nmodel: {name: box}\n\
    experiment: {type: terminating, horizon: 8h}\n\
    materials: [{id: body, unit: parts}, {id: lid, unit: parts}]\n\
    products: [{id: box, bom: [{material: body, qty: 1 parts}, {material: lid, qty: 1 parts}]}]\n\
    components: [{id: in-body, type: Source, material: body}, \
    {id: in-lid, type: Source, material: lid, interarrival: 10min}, \
    {id: fixtures, type: Equipment, count: 2}, \
    {id: fix-body, type: Machine, cycle_time: 1min, attaches: fixtures}, \
    {id: fix-lid, type: Machine, cycle_time: 1min, attaches: fixtures}, \
    {id: bodies, type: Buffer, capacity: 2 parts}, \
    {id: join, type: Assembly, cycle_time: 1min, produces: box}, \
    {id: clear, type: Machine, cycle_time: 1min, releases: fixtures}, {id: sink, type: Sink}]\n\
    flow: [[in-body, fix-body, bodies, join], [in-lid, fix-lid, join], [join, clear, sink]]\n";

fn ask(
    store: &Store,
    model: &str,
    vary: &str,
    metrics: &[&str],
    request: RunRequest<'_>,
) -> Result<SweepResponse, Failure> {
    let registry = taktsim_components::standard().unwrap();
    let vary = Vary::parse(vary).unwrap();
    let (metrics, _) = parse_what_if_args::<_, &str>(metrics, &[]).unwrap();
    let request = SweepRequest {
        vary: &vary,
        sets: &[],
        metrics: &metrics,
        run: request,
    };
    let source = ModelSource::Text(model, Format::Yaml);
    sweep(&registry, source, &request, store, &|_| {})
}

fn seeded(seeds: &[u64]) -> RunRequest<'_> {
    RunRequest {
        seeds,
        ..RunRequest::new()
    }
}

fn row<'d>(document: &'d SweepDocument, metric: &str) -> &'d SweepRow {
    document.rows.iter().find(|r| r.metric == metric).unwrap()
}

fn id_of(document: &SweepDocument, setting: usize) -> StoredId {
    document.settings[setting]
        .id
        .as_ref()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn each_setting_is_the_run_with_that_value() {
    let (dir, other) = (TempDir::new(), TempDir::new());
    let response = ask(
        &dir.store(),
        ROUND,
        "components.pallets.count=1..4",
        &[],
        seeded(&[1, 2, 3]),
    )
    .unwrap();
    let document = &response.result;
    assert!(document.complete);
    assert_eq!(response.ended, Ended::Complete);
    let registry = taktsim_components::standard().unwrap();
    for (i, setting) in document.settings.iter().enumerate() {
        let overrides =
            parse_overrides(&[format!("components.pallets.count={}", setting.value)]).unwrap();
        let request = RunRequest {
            overrides: &overrides,
            ..seeded(&[1, 2, 3])
        };
        let source = ModelSource::Text(ROUND, Format::Yaml);
        let alone = run(&registry, source, &request, &other.store())
            .unwrap()
            .result;
        assert_eq!(
            setting.id,
            alone.experiment_id.as_ref().map(ToString::to_string)
        );
        assert_eq!(setting.replications, 3);
        let of = |name: &str| alone.metrics.iter().find(|m| m.name == name).unwrap();
        let rate = &row(document, "throughput(sink)").values[i];
        assert_eq!(rate.value, of("throughput(sink)").values[0].value.as_f64());
        assert_eq!(rate.accuracy, of("throughput(sink)").values[0].accuracy);
    }
    // By hand: 20 s at `load`, 60 s at `weld` and 40 s back make 120 s a round, so 30 an hour
    // for each pallet until `weld` limits it.
    let rates: Vec<f64> = row(document, "throughput(sink)")
        .values
        .iter()
        .map(|v| v.value.unwrap() * 3600.0)
        .collect();
    assert!((rates[0] - 30.0).abs() < 0.5, "{rates:?}");
    assert!(rates[1] > 54.0 && rates[1] < 60.0, "{rates:?}");
    assert!((rates[3] - 60.0).abs() < 1.5, "{rates:?}");
}

#[test]
fn a_difference_is_the_what_if_of_the_two_settings() {
    let dir = TempDir::new();
    let store = dir.store();
    let seeds: Vec<u64> = (1..=6).collect();
    let metrics = ["throughput(sink)"];
    let two = ask(
        &store,
        ROUND,
        "components.pallets.count=2,3",
        &metrics,
        seeded(&seeds),
    )
    .unwrap()
    .result;
    let four = ask(
        &store,
        ROUND,
        "components.pallets.count=1..4",
        &metrics,
        seeded(&seeds),
    )
    .unwrap()
    .result;
    let registry = taktsim_components::standard().unwrap();
    let (selectors, targets) = parse_what_if_args::<_, &str>(&metrics, &[]).unwrap();
    let (base, other) = (id_of(&two, 0), id_of(&two, 1));
    let request = WhatIfRequest {
        base: &base,
        other: Some(&other),
        metrics: &selectors,
        targets: &targets,
    };
    let alone = what_if(&registry, &store, &request).unwrap().result;
    let (alone, two) = (&alone.values[0], &two.rows[0].differences[0]);
    assert_eq!(two.value, alone.difference.value);
    assert_eq!(two.accuracy, alone.difference.accuracy);
    assert_eq!(two.verdict, alone.verdict);
    assert_eq!(two.verdict_interval, alone.verdict_interval);
    assert_eq!(
        (&two.claim, &two.claim_reason),
        (&alone.claim, &alone.claim_reason)
    );

    // The same two among four: the same difference, its verdict read five times as strictly.
    // Of the six differences one is 0 in every run: with 3 pallets `weld` never waits, so a
    // fourth changes nothing.
    assert_eq!(four.rows[0].differences.len(), 6);
    assert_eq!(four.rows[0].differences[5].value, Some(0.0));
    assert_eq!(four.error_rate.judged, 5);
    assert_eq!(four.error_rate.per_difference, Some(0.05 / 5.0));
    let among = four.rows[0]
        .differences
        .iter()
        .find(|d| (d.base, d.other) == (1, 2))
        .unwrap();
    assert_eq!((among.value, &among.accuracy), (two.value, &two.accuracy));
    let width = |d: &taktsim_run::SweepDifference| {
        let read = d.verdict_interval.as_ref().unwrap();
        read.upper - read.lower
    };
    assert!(width(among) > width(two));
}

#[test]
fn every_two_settings_are_compared_and_the_best_is_named() {
    let dir = TempDir::new();
    let seeds: Vec<u64> = (1..=8).collect();
    let vary = "components.pallets.count=6,1,2,5";
    let document = ask(&dir.store(), ROUND, vary, &[], seeded(&seeds))
        .unwrap()
        .result;
    let names: Vec<&str> = document.rows.iter().map(|r| r.metric.as_str()).collect();
    assert_eq!(names, ["lead_time(sink)", "throughput(sink)"]);
    for row in &document.rows {
        let pairs: Vec<(u32, u32)> = row.differences.iter().map(|d| (d.base, d.other)).collect();
        assert_eq!(pairs, [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]);
    }
    let rate = row(&document, "throughput(sink)");
    // 5 and 6 pallets both keep `weld` busy: nothing tells them apart.
    let highest = rate.highest.as_ref().unwrap();
    assert!(matches!(highest.setting, 0 | 3), "{highest:?}");
    assert_eq!(highest.level_with, [3 - highest.setting]);
    let lowest = rate.lowest.as_ref().unwrap();
    assert_eq!((lowest.setting, lowest.level_with.len()), (1, 0));
    // Between 5 and 6 nothing differs in any run, so there is nothing to be wrong about.
    assert_eq!(document.error_rate.judged, 10);
}

#[test]
fn a_model_that_draws_nothing_has_exact_differences() {
    let dir = TempDir::new();
    let model = ROUND
        .replace(", seed: 1", "")
        .replace("{dist: normal, mean: 60s, sd: 10s}", "60s");
    let vary = "components.pallets.count=1,2,3";
    let document = ask(&dir.store(), &model, vary, &[], RunRequest::new())
        .unwrap()
        .result;
    let rate = row(&document, "throughput(sink)");
    let verdicts: Vec<&str> = rate
        .differences
        .iter()
        .map(|d| d.verdict.as_str())
        .collect();
    assert_eq!(verdicts[0], "higher");
    assert_eq!(rate.highest.as_ref().unwrap().setting, 1);
    assert_eq!(rate.highest.as_ref().unwrap().level_with, [2]);
    assert_eq!(document.error_rate.judged, 0);
    assert_eq!(document.error_rate.per_difference, None);
}

#[test]
fn one_run_each_shows_the_values_and_judges_nothing() {
    let dir = TempDir::new();
    let vary = "components.pallets.count=1,2";
    let response = ask(&dir.store(), ROUND, vary, &[], RunRequest::new()).unwrap();
    let rate = row(&response.result, "throughput(sink)");
    assert_eq!(rate.values.len(), 2);
    assert_eq!(rate.differences[0].verdict, "not_judged");
    assert_eq!((&rate.highest, &rate.lowest), (&None, &None));
    let warned: Vec<_> = response
        .warnings
        .iter()
        .map(|w| w.type_name.as_str())
        .collect();
    assert_eq!(warned, ["sweep.not_judged"]);
}

#[test]
fn a_setting_that_stands_still_is_said_and_the_others_go_on() {
    let dir = TempDir::new();
    let vary = "components.fixtures.count=2,5,6";
    let response = ask(&dir.store(), STUCK_WITH_TWO, vary, &[], RunRequest::new()).unwrap();
    let document = &response.result;
    assert_eq!(response.ended, Ended::Complete);
    assert!(document.complete);
    let failed = document.settings[0].failed.as_ref().unwrap();
    assert_eq!(failed.error, "run.standstill");
    assert!(failed.message.contains("fixtures"), "{}", failed.message);
    assert_eq!(document.settings[0].id, None);
    let rate = row(document, "throughput(sink)");
    let settings: Vec<u32> = rate.values.iter().map(|v| v.setting).collect();
    assert_eq!(settings, [1, 2]);
    assert_eq!(
        (rate.differences[0].base, rate.differences[0].other),
        (1, 2)
    );

    // All of them: the sweep has no answer, and says why in the run's own words.
    let vary = "components.clear.cycle_time=1min,2min";
    let failure = ask(&dir.store(), STUCK_WITH_TWO, vary, &[], RunRequest::new()).unwrap_err();
    assert_eq!(failure.class, FailureClass::RunFailed);
    assert_eq!(failure.diagnostics[0].type_name, "run.standstill");
}

#[test]
fn a_setting_that_is_refused_stops_all_before_any_runs() {
    let dir = TempDir::new();
    let store = dir.store();
    let refused = |vary: &str| {
        let failure = ask(&store, ROUND, vary, &[], RunRequest::new()).unwrap_err();
        assert_eq!(failure.class, FailureClass::Invalid);
        failure.diagnostics
    };
    let zero = refused("components.pallets.count=2,0");
    assert_eq!(zero.len(), 1);
    assert_eq!(zero[0].path.as_deref(), Some("components[0].count"));
    assert_eq!(zero[0].file.as_deref(), Some("--vary[1]"));

    // One wrong name is one error, not one per setting.
    let unknown = refused("components.pallet.count=2..6");
    assert_eq!(unknown.len(), 1, "{unknown:?}");
    assert_eq!(unknown[0].type_name, "set.unknown_component");
    assert_eq!(unknown[0].path.as_deref(), Some("--vary"));
    assert_eq!(
        unknown[0].example.as_deref(),
        Some("components.pallets.count=2,3,4,5,6")
    );

    let twice = refused("components.weld.cycle_time=60s,1min");
    assert_eq!(twice[0].type_name, "sweep.same_model");
    assert_eq!(twice[0].found.as_deref(), Some("60s, 1min"));
    assert_eq!(list_store(&store).unwrap().runs, []);
}

#[test]
fn a_wrong_metric_is_said_after_one_setting() {
    let dir = TempDir::new();
    let vary = Vary::parse("components.pallets.count=1..4").unwrap();
    let registry = taktsim_components::standard().unwrap();
    let (metrics, _) = parse_what_if_args::<_, &str>(&["speed(sink)"], &[]).unwrap();
    let request = SweepRequest {
        vary: &vary,
        sets: &[],
        metrics: &metrics,
        run: RunRequest::new(),
    };
    let said = RefCell::new(0);
    let failure = sweep(
        &registry,
        ModelSource::Text(ROUND, Format::Yaml),
        &request,
        &dir.store(),
        &|_| *said.borrow_mut() += 1,
    )
    .unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "what_if.unknown_metric");
    assert_eq!(failure.diagnostics[0].path.as_deref(), Some("--metric[0]"));
    assert_eq!(said.into_inner(), 1);
}

#[test]
fn a_setting_cut_short_is_shown_and_compared_with_no_other() {
    let dir = TempDir::new();
    let request = RunRequest {
        max_events: Some(2_000),
        ..RunRequest::new()
    };
    let vary = "experiment.horizon=10min,20min,40h";
    let response = ask(&dir.store(), ROUND, vary, &[], request).unwrap();
    assert_eq!(response.ended, Ended::EventLimit);
    let document = response.result;
    assert!(!document.complete);
    let complete: Vec<bool> = document.settings.iter().map(|s| s.complete).collect();
    assert_eq!(complete, [true, true, false]);
    assert_eq!(document.settings[2].id, None);
    let rate = row(&document, "throughput(sink)");
    assert_eq!((rate.values.len(), rate.differences.len()), (3, 1));
}

/// In steady state every setting may have found a warm-up of its own. All are counted from
/// one time, so a difference is that of two runs told to count from there.
#[test]
fn steady_settings_are_counted_from_one_time() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = ROUND.replace(
        "{type: terminating, horizon: 8h}",
        "{type: steady_state, horizon: 20h, warm_up: 30min}",
    );
    let seeds = [1, 2, 3, 4];
    let vary = "components.pallets.count=2,3,4";
    let metrics = ["throughput(sink)"];
    let own = ask(&store, &model, vary, &metrics, seeded(&seeds))
        .unwrap()
        .result;
    let told = model.replace("warm_up: 30min", "warm_up: 2h");
    let told = ask(&store, &told, vary, &metrics, seeded(&seeds))
        .unwrap()
        .result;
    let of = |d: &SweepDocument| -> Vec<(Option<f64>, String)> {
        d.rows[0]
            .differences
            .iter()
            .map(|x| (x.value, x.verdict.clone()))
            .collect()
    };
    assert_eq!(of(&own), of(&told));

    // Without a trace there is nothing to count again.
    let request = RunRequest {
        no_traces: true,
        ..seeded(&seeds)
    };
    let bare = TempDir::new();
    let bare = ask(&bare.store(), &model, vary, &metrics, request)
        .unwrap()
        .result;
    let first = &bare.rows[0].differences[0];
    assert_eq!(first.claim, "nominal");
    assert_eq!(first.claim_reason.as_deref(), Some("floor_not_applied"));
}

/// Where the 95 % is only what the method aims for, the plain text says so, in the words of
/// `what-if`, and of how many differences.
#[test]
fn a_verdict_that_may_be_less_sure_than_it_says_is_said_to_be() {
    let words =
        "95 % sure is what the method aims for on long runs, not what it is shown to give, so";
    let steady = ROUND.replace(
        "{type: terminating, horizon: 8h}",
        "{type: steady_state, horizon: 20h, warm_up: 2h}",
    );
    let seeds = [1, 2, 3, 4];
    let vary = "components.pallets.count=1,2,3";
    let text = |model: &str, vary: &str, metrics: &[&str], request: RunRequest<'_>| {
        let dir = TempDir::new();
        view(&ask(&dir.store(), model, vary, metrics, request).unwrap())
    };

    // Of the parts per hour and the lead time at three settings, the three of the lead time.
    let both = text(&steady, vary, &[], seeded(&seeds));
    assert!(
        both.contains(&format!("For 3 of the differences, {words} they may be less sure than they say: --details says what each assumes.")),
        "{both}"
    );
    let two = "components.pallets.count=1,2";
    let lead_time = ["lead_time(sink)[statistic=mean]"];
    let one = text(&steady, two, &lead_time, seeded(&seeds));
    assert!(
        one.contains(&format!("For this difference, {words} it may be less sure than it says: --details says what it assumes.")),
        "{one}"
    );

    // Runs that stopped when they were precise, also in an experiment that ends.
    let model = one_machine(
        "type: terminating, horizon: 8h, precision: {throughput(sink): 2%}",
        "{dist: exponential, mean: 60s}",
        "{dist: exponential, mean: 55s}",
    );
    let times = "components.a.cycle_time.mean=55s,80s";
    let precise = text(&model, times, &["throughput(sink)"], until_precise(300));
    assert!(precise.contains(words), "{precise}");

    // Nothing of it where the error rate is shown to hold; and where the settings are not
    // counted from one time, that has its own note.
    let held = text(ROUND, vary, &[], seeded(&seeds));
    assert!(held.contains("hold together 95 % sure"), "{held}");
    assert!(!held.contains("aims for"), "{held}");
    let early = steady.replace("warm_up: 2h", "warm_up: 30min");
    let request = RunRequest {
        no_traces: true,
        ..seeded(&seeds)
    };
    let bare = text(&early, vary, &[], request);
    let note = "may still hold how the line filled up, and its verdict is less sure than it says: run without --no-traces";
    assert!(bare.contains(note), "{bare}");
    assert!(!bare.contains("aims for"), "{bare}");
}

#[test]
fn the_document_is_the_same_again_and_reads_back() {
    let dir = TempDir::new();
    let vary = "components.pallets.count=1,2,3";
    let one = ask(&dir.store(), ROUND, vary, &[], seeded(&[1, 2])).unwrap();
    let again = ask(&dir.store(), ROUND, vary, &[], seeded(&[1, 2])).unwrap();
    assert_eq!(one.text, again.text);
    let read: SweepDocument = decode_str(&one.text, Format::Json).unwrap();
    assert_eq!(read, one.result);
}

#[test]
fn seeds_may_be_given_as_ranges() {
    let dir = TempDir::new();
    let specs: Vec<SeedSpec> = vec!["1..3".parse().unwrap()];
    let request = RunRequest {
        seed_specs: &specs,
        ..RunRequest::new()
    };
    let vary = "components.pallets.count=1,2";
    let document = ask(&dir.store(), ROUND, vary, &[], request).unwrap().result;
    assert!(document.settings.iter().all(|s| s.replications == 3));
}

#[test]
fn what_vary_takes_and_refuses() {
    let kind = |text: &str| {
        Vary::parse(text).unwrap_err().diagnostics[0]
            .type_name
            .clone()
    };
    for text in [
        "",
        "a.b",
        "=1,2",
        "a=1,,2",
        "a=1,",
        "a=6..2",
        "a=[2,3",
        "a='2,3",
        "a=2..",
        "a=2..6..2",
    ] {
        assert_eq!(kind(text), "sweep.syntax", "{text}");
    }
    for text in ["a=1", "a=3..3", "a=1..21", "a=0..18446744073709551615"] {
        assert_eq!(kind(text), "sweep.settings", "{text}");
    }
    // What a modeller types first, and it is told that a range is of whole numbers.
    for text in ["a=50s..60s", "a=0.5..1.5", "a=-2..2", "a=2..4,8"] {
        let failure = Vary::parse(text).unwrap_err();
        assert_eq!(failure.diagnostics[0].type_name, "sweep.syntax", "{text}");
        let message = &failure.diagnostics[0].message;
        assert!(message.contains("whole numbers"), "{message}");
    }
    for text in ["a=../b.csv,../c.csv", "a='1..2','2..3'"] {
        assert_eq!(Vary::parse(text).unwrap().values().len(), 2, "{text}");
    }
    let quoted = Vary::parse("components.\"a=b\".x='1,2',[3, 4],\"5\"").unwrap();
    assert_eq!(quoted.path(), "components.\"a=b\".x");
    assert_eq!(quoted.values(), ["'1,2'", "[3, 4]", "\"5\""]);
    assert_eq!(Vary::parse("a = 1 .. 3").unwrap().values(), ["1", "2", "3"]);
}

/// A Machine between a Buffer and a Sink, with the times and the experiment given.
fn one_machine(experiment: &str, interarrival: &str, cycle_time: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: one, seed: 1}}\nexperiment: {{{experiment}}}\n\
         components: [{{id: source, type: Source, interarrival: {interarrival}}}, \
         {{id: b, type: Buffer, capacity: 1000 parts}}, \
         {{id: a, type: Machine, cycle_time: {cycle_time}}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, b, a, sink]]\n"
    )
}

fn view(response: &SweepResponse) -> String {
    taktsim_run::text::sweep(response, taktsim_run::text::Detail::from_flag(false))
}

/// In a short run a slow machine finishes no part with some seeds, so the means are over
/// other seeds than the difference. The verdict counts.
#[test]
fn the_best_is_never_one_that_a_verdict_puts_behind() {
    let dir = TempDir::new();
    let model = one_machine(
        "type: terminating, horizon: 10min",
        "{dist: exponential, mean: 5min}",
        "{dist: lognormal, mean: 3min, sigma: 0.8}",
    );
    let seeds: Vec<u64> = (221..=230).collect();
    let vary = "components.a.cycle_time.mean=3min,8min";
    let metric = ["lead_time(sink)[statistic=mean]"];
    let response = ask(&dir.store(), &model, vary, &metric, seeded(&seeds)).unwrap();
    let row = &response.result.rows[0];
    // The two disagree: else this shows nothing.
    assert!(row.values[1].value < row.values[0].value);
    assert_eq!(row.differences[0].verdict, "higher");
    let lowest = row.lowest.as_ref().unwrap();
    assert_eq!((lowest.setting, lowest.level_with.len()), (0, 0));
    assert_eq!(row.highest.as_ref().unwrap().setting, 1);
    let text = view(&response);
    assert!(text.contains("is lowest at 3min, and at every other setting it is higher"));
    assert!(
        text.contains("need not have the best value in the table"),
        "{text}"
    );
}

fn until_precise(max_runs: u32) -> RunRequest<'static> {
    RunRequest {
        budget: Budget {
            max_runs: NonZeroU32::new(max_runs),
            max_seconds: NonZeroU64::new(600),
        },
        ..seeded(&[1400])
    }
}

/// Settings that ran until they were precise have different numbers of runs, and are
/// compared over the seeds that both have.
#[test]
fn the_best_agrees_with_the_verdicts_for_different_numbers_of_runs() {
    let dir = TempDir::new();
    let experiment = "type: terminating, horizon: 8h, precision: {throughput(sink): 2%}";
    let times = "{dist: exponential, mean: 60s}";
    let model = one_machine(experiment, times, "{dist: exponential, mean: 55s}");
    let vary = "components.a.cycle_time.mean=55s,55.5s,56s";
    let response = ask(
        &dir.store(),
        &model,
        vary,
        &["throughput(sink)"],
        until_precise(300),
    )
    .unwrap();
    let document = &response.result;
    let runs: std::collections::BTreeSet<u32> =
        document.settings.iter().map(|s| s.replications).collect();
    assert!(runs.len() > 1, "{runs:?}");
    let row = &document.rows[0];
    let highest = row.highest.as_ref().unwrap();
    for d in &row.differences {
        assert!(d.other != highest.setting || d.verdict != "lower", "{d:?}");
        assert!(d.base != highest.setting || d.verdict != "higher", "{d:?}");
    }
}

/// One that is stopped before it is precise is in the store, but is no answer.
#[test]
fn a_setting_whose_budget_ran_out_is_compared_with_no_other() {
    let dir = TempDir::new();
    let experiment = "type: terminating, horizon: 1h, precision: {throughput(sink): 0.01%}";
    let model = one_machine(experiment, "30s", "{dist: exponential, mean: 55s}");
    let vary = "components.a.cycle_time.mean=55s,80s";
    let response = ask(&dir.store(), &model, vary, &[], until_precise(12)).unwrap();
    assert_eq!(response.ended, Ended::BudgetExhausted);
    let document = &response.result;
    assert!(!document.complete);
    assert!(
        document
            .settings
            .iter()
            .all(|s| !s.complete && s.id.is_none())
    );
    assert!(
        document
            .rows
            .iter()
            .all(|row| row.values.len() == 2 && row.differences.is_empty())
    );
}

/// Whether a run is long enough for two parts more depends on its seed or not: a difference
/// that is the same in every run is not judged, and the setting is not called worse.
#[test]
fn a_setting_without_a_verdict_is_named() {
    let dir = TempDir::new();
    let model = "format: \"1.0\"\nmodel: {name: two, seed: 1}\n\
        experiment: {type: terminating, horizon: 1h}\n\
        components: [{id: source, type: Source}, {id: a, type: Machine, cycle_time: 60s}, \
        {id: b, type: Machine, cycle_time: {dist: normal, mean: 30s, sd: 3s}}, {id: sink, type: Sink}]\n\
        flow: [[source, a, b, sink]]\n";
    let vary = "components.a.cycle_time=40s,60s,70s";
    let metric = ["throughput(sink)"];
    let response = ask(&dir.store(), model, vary, &metric, seeded(&[1, 2, 3])).unwrap();
    let row = &response.result.rows[0];
    let highest = row.highest.as_ref().unwrap();
    let unjudged: Vec<u32> = row
        .differences
        .iter()
        .filter(|d| d.base == 0 && d.verdict == "not_judged")
        .map(|d| d.other)
        .collect();
    assert_eq!(unjudged, [1]);
    assert_eq!((highest.setting, &highest.not_judged), (0, &unjudged));
    let text = view(&response);
    assert!(
        text.contains(
            "highest at 40s; at 60s the difference is not judged, at the others it is lower."
        ),
        "{text}"
    );

    // Three runs each, and none of the two differs from run to run.
    let vary = "components.a.cycle_time=60s,50s";
    let response = ask(&dir.store(), model, vary, &metric, seeded(&[1, 2, 3])).unwrap();
    assert_eq!(response.result.rows[0].highest, None);
    let text = view(&response);
    assert!(!text.contains("one run each"), "{text}");
    assert!(
        text.contains("every pair differs by the same number"),
        "{text}"
    );
    assert_eq!(response.warnings.len(), 1);
    assert_eq!(response.warnings[0].example, None);
}

/// One setting that draws nothing does not take the common start from the others.
#[test]
fn a_setting_that_draws_nothing_leaves_the_others_their_window() {
    let dir = TempDir::new();
    let store = dir.store();
    let model = one_machine(
        "type: steady_state, horizon: 20h, warm_up: 0s",
        "60s",
        "50s",
    );
    let seeds: Vec<u64> = (1..=8).collect();
    let vary = "components.a.cycle_time=50s,{dist: lognormal, mean: 65s, sigma: 0.5},\
                {dist: lognormal, mean: 62s, sigma: 0.5}";
    let metrics = ["throughput(sink)"];
    let document = ask(&store, &model, vary, &metrics, seeded(&seeds))
        .unwrap()
        .result;
    let registry = taktsim_components::standard().unwrap();
    let (selectors, targets) = parse_what_if_args::<_, &str>(&metrics, &[]).unwrap();
    for d in &document.rows[0].differences {
        let at = |setting: u32| id_of(&document, usize::try_from(setting).unwrap());
        let (base, other) = (at(d.base), at(d.other));
        let request = WhatIfRequest {
            base: &base,
            other: Some(&other),
            metrics: &selectors,
            targets: &targets,
        };
        let alone = what_if(&registry, &store, &request).unwrap().result;
        assert_eq!(d.value, alone.values[0].difference.value, "{d:?}");
        assert_eq!(d.claim_reason, alone.values[0].claim_reason);
    }
}

/// A model that draws, although nothing differs, is not said to draw nothing; and a setting
/// that failed is not said to be the same.
#[test]
fn what_is_the_same_in_every_run_is_not_called_exact() {
    let dir = TempDir::new();
    let model = STUCK_WITH_TWO
        .replace("name: box}\n", "name: box, seed: 1}\n")
        .replace(
            "{id: fix-lid, type: Machine, cycle_time: 1min",
            "{id: fix-lid, type: Machine, cycle_time: {dist: lognormal, mean: 1min, sigma: 0.5}",
        );
    let vary = "components.fixtures.count=2,5,6";
    let response = ask(&dir.store(), &model, vary, &[], seeded(&[1, 2, 3, 4, 5])).unwrap();
    let text = view(&response);
    assert!(!text.contains("draws no random numbers"), "{text}");
    assert!(
        text.contains("is the same at every setting that has a result."),
        "{text}"
    );
    let highest = response.result.rows[0].highest.as_ref().unwrap();
    assert_eq!(
        (&highest.level_with, &highest.not_judged),
        (&vec![2], &vec![0])
    );
}

/// Two settings that draw nothing beside one that draws, one run each: the first two are
/// judged, and the notes say neither that all are exact nor that none is.
#[test]
fn settings_with_and_without_random_numbers_say_what_holds_for_which() {
    let dir = TempDir::new();
    let model = one_machine(
        "type: steady_state, horizon: 20h, warm_up: 0s",
        "60s",
        "50s",
    );
    let times = "50s,55s,{dist: lognormal, mean: 65s, sigma: 0.5}";
    let vary = format!("components.a.cycle_time={times}");
    let response = ask(&dir.store(), &model, &vary, &[], RunRequest::new()).unwrap();
    let text = view(&response);
    for wrong in ["The model draws no", "No setting is judged"] {
        assert!(!text.contains(wrong), "{text}");
    }
    for right in [
        "two settings that draw no random numbers is exact",
        "one run is not judged",
        "--seed 1..20",
    ] {
        assert!(text.contains(right), "{text}");
    }
}

/// A lead time needs a finished part. That the first setting, or every one, has none makes
/// the name no wrong one.
#[test]
fn a_value_that_did_not_come_about_is_no_wrong_metric() {
    let dir = TempDir::new();
    let store = dir.store();
    let short = RunRequest {
        max_events: Some(8),
        ..RunRequest::new()
    };
    let metric = ["lead_time(sink)[statistic=mean]", "scrapped(weld)"];
    let vary = "components.pallets.count=3,4";
    let response = ask(&store, ROUND, vary, &metric, short).unwrap();
    assert_eq!(response.ended, Ended::EventLimit);
    let rows: Vec<(&str, &str, usize)> = response
        .result
        .rows
        .iter()
        .map(|r| (r.metric.as_str(), r.unit.as_str(), r.values.len()))
        .collect();
    assert_eq!(
        rows,
        [("lead_time(sink)", "s", 0), ("scrapped(weld)", "items", 0)]
    );
    assert!(view(&response).contains("no value"));

    let model = one_machine(
        "type: terminating, horizon: 10min",
        "{dist: exponential, mean: 5min}",
        "{dist: lognormal, mean: 3min, sigma: 0.8}",
    );
    let seeds = [1, 2, 3, 4, 5];
    for (vary, setting) in [("600min,3min", 1), ("3min,600min", 0)] {
        let vary = format!("components.a.cycle_time.mean={vary}");
        let response = ask(&store, &model, &vary, &metric[..1], seeded(&seeds)).unwrap();
        let values = &response.result.rows[0].values;
        let with_value: Vec<u32> = values
            .iter()
            .filter(|v| v.value.is_some())
            .map(|v| v.setting)
            .collect();
        assert_eq!(with_value, [setting]);
    }

    // No setting finishes a part.
    let vary = "components.a.cycle_time.mean=500min,600min";
    let response = ask(&store, &model, vary, &metric[..1], seeded(&seeds)).unwrap();
    assert_eq!(response.ended, Ended::Complete);
    let warning = &response.warnings[0];
    assert_eq!(warning.type_name, "sweep.no_value");
    assert_eq!(warning.allowed, None);

    // What no run can have is still said after one setting.
    let vary = "components.pallets.count=3,4";
    for wrong in [
        "lead_time(weld)",
        "lead_time(sink)[statistic=men]",
        "scrapped(wled)",
    ] {
        let failure = ask(&store, ROUND, vary, &[wrong], RunRequest::new()).unwrap_err();
        assert_eq!(
            failure.diagnostics[0].type_name, "what_if.unknown_metric",
            "{wrong}"
        );
    }
}

/// A typo in a label looks like a product that never came, so it is said.
#[test]
fn a_label_that_no_setting_has_is_said() {
    let dir = TempDir::new();
    let vary = "components.pallets.count=3,4";
    for (i, wrong) in [
        "throughput(sink)[product=typo]",
        "throughput(sink)[prodct=x]",
        "scrapped(source)",
    ]
    .into_iter()
    .enumerate()
    {
        let mut metrics = vec!["throughput(sink)"; i];
        metrics.push(wrong);
        let request = seeded(&[1, 2]);
        let response = ask(&dir.store(), ROUND, vary, &metrics, request).unwrap();
        assert_eq!(response.ended, Ended::Complete);
        let said: Vec<_> = response
            .warnings
            .iter()
            .filter(|w| w.type_name == "sweep.no_value")
            .collect();
        assert_eq!(said.len(), 1, "{wrong}");
        assert_eq!(said[0].path, Some(format!("--metric[{i}]")));
        assert_eq!(said[0].found.as_deref(), Some(wrong));
        let allowed = wrong.contains('[').then_some("no label");
        assert_eq!(said[0].allowed.as_deref(), allowed, "{wrong}");
        let text = view(&response);
        assert!(
            text.contains(&format!("No setting has a value of `{wrong}`")),
            "{text}"
        );
    }
}

#[test]
fn both_ends_the_same_are_said_once() {
    let dir = TempDir::new();
    let metric = ["state_shares(load)"];
    let vary = "components.pallets.count=5,6";
    let response = ask(&dir.store(), ROUND, vary, &metric, seeded(&[1, 2, 3])).unwrap();
    let text = view(&response);
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("the same at every"))
        .collect();
    let mut once = lines.clone();
    once.dedup();
    assert_ne!(lines.first(), None);
    assert_eq!(lines, once);
}

#[test]
fn a_wrong_metric_is_said_also_when_no_setting_finishes() {
    let dir = TempDir::new();
    let request = RunRequest {
        max_events: Some(100),
        ..RunRequest::new()
    };
    let vary = "components.pallets.count=1,2";
    let failure = ask(&dir.store(), ROUND, vary, &["nope(x)"], request).unwrap_err();
    assert_eq!(failure.diagnostics[0].type_name, "what_if.unknown_metric");
    let short = ask(&dir.store(), ROUND, vary, &["throughput(sink)"], request).unwrap();
    assert_eq!(short.ended, Ended::EventLimit);
}

proptest! {
    /// Whatever is typed is taken or refused, and what is taken has 2 to 20 values.
    #[test]
    fn vary_never_fails_otherwise(text in "[a-c0-9=,.{}\\[\\]\"' é-]{0,40}") {
        if let Ok(vary) = Vary::parse(&text) {
            prop_assert!((2..=20).contains(&vary.values().len()));
            prop_assert!(vary.values().iter().all(|v| !v.is_empty()));
        }
    }
}
