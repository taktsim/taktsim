//! The search of `calibrate` on generated lines whose true times are known (ADR-0073 §8,
//! spec §11, row v0.6): it finds them again, and its intervals hold them as often as stated.
//! The plant's days are runs of the line with its true times, on seeds that no fit uses. Lines,
//! checks, thresholds and seeds are those of `benchmarks/statistics/adr-0073`, fixed before this
//! code. The first test runs in the `statistics` job, in release (`ci/statistics-filter.sh`),
//! the other nightly (`nightly.yml`).

mod support;

use std::fmt::Write as _;

use support::TempDir;
use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, Ended, Fitted, search};
use taktsim_components::{Flow, Registry};
use taktsim_model::Format;
use taktsim_run::{ModelSource, RunRequest, run};
use taktsim_stats::{Probability, Side, Verdict, judge};

/// Days that are fitted.
const FITTED: u64 = 20;
/// Days after them, which judge the fit.
const HELD_OUT: u64 = 80;
/// Seeds of the search, as `--seed 1..20` has them.
const SEEDS: u64 = 20;
/// New seeds after them, which judge the fitted model (ADR-0073 §4).
const JUDGING: u64 = 200;
/// What a fit may spend in all, the judging seeds included (ADR-0073 §8).
const MAX_RUNS: u64 = 5_000;

/// A station's times, in seconds: of a cycle, of work between two stops, and of a stop.
type Times = [f64; 3];

/// A line to find again: its true times and those the fit starts with, per station.
struct Line {
    truth: Vec<Times>,
    start: Vec<Times>,
    /// The first of the seeds that make its days.
    days: u64,
}

/// Line number `i` of those that ADR-0073 §8 fixes.
#[allow(clippy::unwrap_used)] // Test helper.
fn committed(i: u64) -> Line {
    let table = include_str!("../../../benchmarks/statistics/adr-0073/lines.csv");
    let stations = table.lines().skip(1).filter_map(|row| {
        let (line, row) = row.split_once(',').unwrap();
        let of: Vec<f64> = row.split(',').map(|cell| cell.parse().unwrap()).collect();
        (line == i.to_string()).then(|| ([of[1], of[2], of[3]], [of[4], of[5], of[6]]))
    });
    let (truth, start) = stations.unzip();
    Line {
        truth,
        start,
        days: 1_000_000 + 1_000 * i,
    }
}

/// The line as a model file, 16 hours a day.
#[allow(clippy::unwrap_used)] // Test helper.
fn model(line: &[Times]) -> String {
    let mut components = String::new();
    let mut flow = String::from("source");
    for (i, [cycle, every, stop]) in line.iter().enumerate() {
        if i > 0 {
            writeln!(
                components,
                "  - {{id: r{i}, type: Buffer, capacity: 8 parts}}"
            )
            .unwrap();
            write!(flow, ", r{i}").unwrap();
        }
        writeln!(
            components,
            "  - id: m{i}\n    type: Machine\n    \
             cycle_time: {{dist: lognormal, mean: {cycle:.6}s, sigma: 0.1}}\n    stops:\n      \
             - {{stop: jam, every: {{running_time: {{dist: exponential, mean: {every:.6}s}}}}, \
             duration: {{dist: lognormal, mean: {stop:.6}s, sigma: 0.8}}}}"
        )
        .unwrap();
        write!(flow, ", m{i}").unwrap();
    }
    format!(
        "format: \"1.0\"\nmodel: {{name: generated}}\n\
         experiment: {{type: terminating, horizon: 16h}}\ncomponents:\n  \
         - {{id: source, type: Source}}\n{components}  - {{id: sink, type: Sink}}\n\
         flow:\n  - [{flow}, sink]\n"
    )
}

/// A value of the result that is checked, and how far off it may be: a share of the measured
/// value, or a plain difference.
struct Checked {
    metric: String,
    labels: Vec<(&'static str, &'static str)>,
    relative: f64,
    absolute: f64,
}

/// The parts per hour within 5 %, and of each station the number and the length of its stops
/// within 30 % and its share of work within 5 points: what a plant's log of stops and its
/// counters give.
fn checked(stations: usize) -> Vec<Checked> {
    let value = |metric: String, labels, relative, absolute| Checked {
        metric,
        labels,
        relative,
        absolute,
    };
    let mut all = vec![value("throughput(sink)".to_owned(), vec![], 0.05, 0.0)];
    for i in 0..stations {
        let jam = ("stop", "jam");
        let mean = ("statistic", "mean");
        all.push(value(format!("stops(m{i})"), vec![jam], 0.3, 0.0));
        all.push(value(
            format!("stop_length(m{i})"),
            vec![jam, mean],
            0.3,
            0.0,
        ));
        all.push(value(
            format!("state_shares(m{i})"),
            vec![("state", "busy")],
            0.0,
            0.05,
        ));
    }
    all
}

/// What each checked value is in each run of `line` with these seeds.
#[allow(clippy::unwrap_used)] // Test helper.
fn ran(
    registry: &Registry<Flow>,
    line: &[Times],
    checked: &[Checked],
    seeds: std::ops::Range<u64>,
) -> Vec<Vec<Option<f64>>> {
    let dir = TempDir::new();
    let seeds: Vec<u64> = seeds.collect();
    let request = RunRequest {
        seeds: &seeds,
        no_traces: true,
        ..RunRequest::new()
    };
    let text = model(line);
    let source = ModelSource::Text(&text, Format::Yaml);
    let result = run(registry, source, &request, &dir.store())
        .unwrap()
        .result;
    let values = |checked: &Checked| {
        let metric = result.metrics.iter().find(|m| m.name == checked.metric);
        let row = metric.unwrap().values.iter().find(|value| {
            checked.labels.iter().all(|(key, wanted)| {
                let labels = value.labels.as_ref();
                labels
                    .and_then(|labels| labels.get(*key))
                    .is_some_and(|found| found == wanted)
            })
        });
        let runs = &row.unwrap().per_replication.as_ref().unwrap().values;
        runs.iter()
            .map(|run| run.as_ref().and_then(|run| run.as_f64()))
            .collect()
    };
    checked.iter().map(values).collect()
}

/// A case: what was true, what was found and how the later days judge it.
struct Case {
    truth: Vec<f64>,
    found: Vec<f64>,
    fitted: Fitted,
    /// Every value is shown within its threshold, on the fitted days and on the later ones.
    calibrated: bool,
    /// A value differs from the later days.
    differs: bool,
}

/// Fits `line` and judges it on its later days.
#[allow(clippy::unwrap_used)] // Test helper.
fn case(registry: &Registry<Flow>, line: &Line) -> Case {
    let Line { truth, start, days } = line;
    let checked = checked(truth.len());
    let first = *days;
    let days = ran(registry, truth, &checked, first..first + FITTED);
    let later_days = first + FITTED..first + FITTED + HELD_OUT;
    let later = ran(registry, truth, &checked, later_days);

    let changed = |factors: &[f64]| -> Vec<Times> {
        let (by, _) = factors.as_chunks::<3>();
        let changed = start.iter().zip(by);
        changed
            .map(|(times, by)| [times[0] * by[0], times[1] * by[1], times[2] * by[2]])
            .collect()
    };
    let mut runs = 0;
    let bounds = vec![Bounds::new(0.5, 2.0).unwrap(); 3 * truth.len()];
    let fitted = search(&bounds, |factors| {
        runs += SEEDS;
        if runs > MAX_RUNS - JUDGING {
            return Ok(Answer::Stop);
        }
        let simulated = ran(registry, &changed(factors), &checked, 1..SEEDS + 1);
        let checks = simulated.iter().zip(&days).map(|(s, m)| Check::new(s, m));
        Ok::<_, CalibrateError>(Answer::Checks(checks.collect::<Result<_, _>>()?))
    })
    .unwrap();

    // Four significant digits, as `calibrate` writes them (ADR-0073 §2).
    let four = |time: f64| format!("{time:.3e}").parse::<f64>().unwrap();
    let found: Vec<Times> = changed(fitted.factors())
        .iter()
        .map(|times| times.map(four))
        .collect();
    let fresh = ran(registry, &found, &checked, SEEDS + 1..SEEDS + 1 + JUDGING);
    let verdicts: Vec<Verdict> = [&days, &later]
        .into_iter()
        .flat_map(|measured| {
            fresh
                .iter()
                .zip(measured)
                .zip(&checked)
                .map(|((simulated, measured), checked)| {
                    let simulated: Vec<f64> = simulated.iter().copied().flatten().collect();
                    let measured: Vec<f64> = measured.iter().copied().flatten().collect();
                    let days = f64::from(u32::try_from(measured.len()).unwrap());
                    let size = measured.iter().sum::<f64>() / days;
                    judge(
                        Side::Values(&simulated),
                        Side::Values(&measured),
                        checked.relative * size + checked.absolute,
                        Probability::new(0.05).unwrap(),
                        u32::try_from(fresh.len()).unwrap(),
                    )
                    .unwrap()
                    .verdict()
                })
        })
        .collect();
    let shown = Verdict::Agrees {
        shown_within_threshold: true,
    };
    Case {
        truth: truth.concat(),
        found: found.concat(),
        calibrated: fitted.ended() != Ended::Stopped
            && fitted.not_told().is_empty()
            && !fitted.at_bound().contains(&true)
            && verdicts.iter().all(|verdict| *verdict == shown),
        differs: verdicts[fresh.len()..].contains(&Verdict::Differs),
        fitted,
    }
}

/// How far each time is off, as a share: the cycle times, and the times of stops.
fn off(case: &Case) -> (f64, f64) {
    let mut worst = (0.0_f64, 0.0_f64);
    for (i, (found, truth)) in case.found.iter().zip(&case.truth).enumerate() {
        let off = (found / truth - 1.0).abs();
        if i % 3 == 0 {
            worst.0 = worst.0.max(off);
        } else {
            worst.1 = worst.1.max(off);
        }
    }
    worst
}

/// Fits line number `i`, prints what came of it, and says whether the line is found again
/// (ADR-0073 §8): every cycle time within 2 %, every time of a stop within 30 %, and
/// `calibrated`.
#[allow(clippy::unwrap_used, clippy::print_stderr)] // Test helper; the log has each line.
fn found_again(i: u64) -> (bool, Case) {
    let registry = taktsim_components::standard().unwrap();
    let case = case(&registry, &committed(i));
    let (cycle, stop) = off(&case);
    eprintln!(
        "line {i}: {} stations, {} evaluations, {}, score {:.1} to {:.2}, cycle times off by \
         {:.2} %, stops by {:.1} %, calibrated {}, found {:?}",
        case.truth.len() / 3,
        case.fitted.evaluations(),
        case.fitted.ended().as_str(),
        case.fitted.score_before(),
        case.fitted.score_after(),
        100.0 * cycle,
        100.0 * stop,
        case.calibrated,
        case.found,
    );
    (case.calibrated && cycle <= 0.02 && stop <= 0.3, case)
}

/// One line of each size, so that a pull request notices a search that went wrong.
#[test]
fn calibrate_finds_four_lines_again() {
    assert!((0..4).all(|i| found_again(i).0));
}

/// Spec §11, row v0.6, as ADR-0073 §8 fixes it. Of the first 20 lines at least 16 are found
/// again, within the budget. On all 200 the 95 % intervals hold at least 90 % of the true
/// values, for each kind of value. And `compare`'s claim on the days kept back (§4): it calls
/// the fitted model different on at most 21 lines, which is 5 % plus three standard errors.
#[test]
#[ignore = "nightly: 200 lines (nightly.yml)"]
fn calibrate_finds_200_lines_again() {
    let (mut held, mut values, mut differ) = ([0; 3], 0, 0);
    let (mut first, mut all_found) = (0, 0);
    for i in 0..200 {
        let (good, case) = found_again(i);
        all_found += i32::from(good);
        first += i32::from(good && i < 20);
        differ += i32::from(case.differs);
        let sure = case.fitted.certainty().unwrap();
        let all = case.fitted.factors().iter().zip(sure.intervals());
        for (at, (factor, (from, to))) in all.enumerate() {
            // The interval is of the factor; the true one is what makes the found time true.
            let truth = factor * case.truth[at] / case.found[at];
            held[at % 3] += i32::from(*from <= truth && truth <= *to);
            values += i32::from(at % 3 == 0);
        }
    }
    eprintln!(
        "{first} of the first 20 lines are found again, {all_found} of 200; {differ} differ; of \
         {values} each, the interval holds the true cycle time {}, time between stops {}, length \
         of a stop {}",
        held[0], held[1], held[2]
    );
    assert!(first >= 16, "{first} of 20");
    assert!(
        held.iter().all(|held| 10 * held >= 9 * values),
        "{held:?} of {values}"
    );
    assert!(differ <= 21, "{differ} of 200");
}
