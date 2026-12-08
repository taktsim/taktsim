//! ADR-0042's coverage tests of the judgement over shifts, on seeded normal data: the
//! error rate of `differs` under the plant as the model and under extra independent
//! variation, and how often the spread warning fires. The cells, seeds and limits were
//! fixed in ADR-0042's "Tests" before the first run; a miss is a finding reported in
//! the pull request, never a reason to change them. ADR-0043 adds the width of the
//! interval when the plant is the model, and one printed cell.
//!
//! The data are those of the ADR's simulation (`benchmarks/statistics/adr-0042/
//! simulate.py`, `draw`): shift j's level μⱼ = 0.3 (j mod 2); each replication
//! μⱼ + a + uⱼ, with a a run effect and u the model's shift-to-shift variation, AR(1);
//! the plant μⱼ + a + uⱼ + dⱼ with its own a and u and its extra variation d, AR(1) of
//! its own; a constant model gives μⱼ in every replication. Arithmetic only, so these
//! run in the ordinary test jobs, on every target.

use taktsim_core::random::{Stream, StreamKey};
use taktsim_stats::{Probability, Shifts, Side, Verdict, judge, judge_over_shifts};

/// One cell: n replications against m shifts of one plant.
#[derive(Debug, Clone, Copy)]
struct Cell {
    m: usize,
    /// The model's shift-to-shift AR(1) coefficient.
    rho: f64,
    /// The run effect's standard deviation.
    run_sd: f64,
    /// The plant's extra variation: standard deviation and AR(1) coefficient.
    delta: f64,
    rho_d: f64,
    constant: bool,
}

const N: usize = 10;
const CASES: u32 = 2_000;

impl Cell {
    const fn model(m: usize) -> Self {
        Self {
            m,
            rho: 0.0,
            run_sd: 0.0,
            delta: 0.0,
            rho_d: 0.0,
            constant: false,
        }
    }

    const fn extra(m: usize, delta: f64, rho_d: f64) -> Self {
        Self {
            delta,
            rho_d,
            ..Self::model(m)
        }
    }
}

/// An AR(1) series of m values with stationary standard deviation `sd`.
fn ar1(stream: &mut Stream, m: usize, rho: f64, sd: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(m);
    let mut e = sd * stream.next_standard_normal();
    let keep = (1.0 - rho * rho).sqrt();
    for _ in 0..m {
        out.push(e);
        e = rho * e + keep * sd * stream.next_standard_normal();
    }
    out
}

/// The replications' values and the plant's, over the shifts.
fn draw(stream: &mut Stream, cell: Cell) -> (Vec<Vec<f64>>, Vec<f64>) {
    let mu: Vec<f64> = (0..cell.m)
        .map(|j| if j % 2 == 1 { 0.3 } else { 0.0 })
        .collect();
    let effect = |stream: &mut Stream| {
        if cell.run_sd > 0.0 {
            cell.run_sd * stream.next_standard_normal()
        } else {
            0.0
        }
    };
    let runs = (0..N)
        .map(|_| {
            if cell.constant {
                return mu.clone();
            }
            let a = effect(stream);
            let u = ar1(stream, cell.m, cell.rho, 1.0);
            mu.iter().zip(&u).map(|(level, u)| level + a + u).collect()
        })
        .collect();
    let a = if cell.constant { 0.0 } else { effect(stream) };
    let u = ar1(stream, cell.m, cell.rho, 1.0);
    let d = if cell.delta > 0.0 {
        ar1(stream, cell.m, cell.rho_d, cell.delta)
    } else {
        vec![0.0; cell.m]
    };
    let plant = (0..cell.m).map(|j| mu[j] + a + u[j] + d[j]).collect();
    (runs, plant)
}

#[allow(clippy::unwrap_used)] // test helper: 0.05 is a probability
fn alpha() -> Probability {
    Probability::new(0.05).unwrap()
}

/// Over `CASES` cases of `cell`, the comparisons that do not agree (threshold 0, k
/// values judged), and those that warn: by either test, by the ratio, by the runs.
#[allow(clippy::unwrap_used)] // a test
fn run(cell: Cell, purpose: &str, seed: u64, judged: u32) -> (u32, u32, u32, u32) {
    let mut stream = Stream::new(seed, StreamKey::new("over-shifts-coverage", purpose));
    let (mut failed, mut warned, mut ratio, mut runs_test) = (0, 0, 0, 0);
    for _ in 0..CASES {
        let (runs, plant) = draw(&mut stream, cell);
        let j =
            judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, alpha(), judged).unwrap();
        if !matches!(j.verdict(), Verdict::Agrees { .. }) {
            failed += 1;
        }
        if let Some(spread) = j.spread() {
            warned += u32::from(spread.warns());
            ratio += u32::from(spread.varies_more());
            runs_test += u32::from(spread.longer_runs());
        }
    }
    (failed, warned, ratio, runs_test)
}

/// 2,000 cases a cell, n = 10, threshold 0, k = 1 (ADR-0042, "Tests"). At most 140
/// fail (7 %) in the asserted cells; 140 at m = 3 and 320 at m = 2 with extra sd 3.5;
/// the correlated cells are printed. So is ADR-0043's cell of shifts that offset each
/// other within a run (AR(1) −0.5) with extra sd 1: ADR-0043's rule states about 9 %
/// there ("Choice"), so the cell is printed, not held to 7 %.
#[test]
fn both_spreads_keep_the_error_rate() {
    let asserted: [(&str, Cell, u32); 12] = [
        ("model m=9", Cell::model(9), 140),
        ("model m=29", Cell::model(29), 140),
        (
            "model AR(1) 0.5 m=9",
            Cell {
                rho: 0.5,
                ..Cell::model(9)
            },
            140,
        ),
        (
            "run effect m=9",
            Cell {
                run_sd: 1.0,
                ..Cell::model(9)
            },
            140,
        ),
        ("extra sd 1 m=9", Cell::extra(9, 1.0, 0.0), 140),
        ("extra sd 1 m=29", Cell::extra(29, 1.0, 0.0), 140),
        ("extra sd 3.5 m=9", Cell::extra(9, 3.5, 0.0), 140),
        ("extra sd 3.5 m=29", Cell::extra(29, 3.5, 0.0), 140),
        (
            "constant m=9",
            Cell {
                constant: true,
                ..Cell::model(9)
            },
            140,
        ),
        (
            "constant m=29",
            Cell {
                constant: true,
                ..Cell::model(29)
            },
            140,
        ),
        ("extra sd 3.5 m=3", Cell::extra(3, 3.5, 0.0), 140),
        ("extra sd 3.5 m=2", Cell::extra(2, 3.5, 0.0), 320),
    ];
    let printed: [(&str, Cell); 6] = [
        ("extra sd 1 correlated 0.5 m=9", Cell::extra(9, 1.0, 0.5)),
        ("extra sd 1 correlated 0.5 m=29", Cell::extra(29, 1.0, 0.5)),
        ("extra sd 1 correlated 0.8 m=9", Cell::extra(9, 1.0, 0.8)),
        ("extra sd 1 correlated 0.8 m=29", Cell::extra(29, 1.0, 0.8)),
        (
            "model AR(1) 0.8, extra sd 3.5",
            Cell {
                rho: 0.8,
                ..Cell::extra(9, 3.5, 0.0)
            },
        ),
        (
            "model AR(1) -0.5, extra sd 1 m=9",
            Cell {
                rho: -0.5,
                ..Cell::extra(9, 1.0, 0.0)
            },
        ),
    ];
    let mut misses = Vec::new();
    for (i, (name, cell, limit)) in asserted.iter().enumerate() {
        let (failed, ..) = run(*cell, name, 42_000 + i as u64, 1);
        println!("ADR-0042 §2, {name}: {failed} of {CASES} fail (at most {limit})");
        if failed > *limit {
            misses.push(format!("{name}: {failed} > {limit}"));
        }
    }
    for (i, (name, cell)) in printed.iter().enumerate() {
        let (failed, ..) = run(*cell, name, 42_100 + i as u64, 1);
        println!("ADR-0042 §2, {name}: {failed} of {CASES} fail (printed)");
    }
    assert!(misses.is_empty(), "{misses:?}");
}

/// n = 10, k = 4 (ADR-0042, "Tests"): on the model with independent shifts at m = 9,
/// at most 40 of 2,000 warn; with extra sd 3.5, independent, at m = 9 and 29, at least
/// 1,900 do. The autocorrelation test's rates are printed.
#[test]
fn the_spread_warning_is_rare_under_the_model() {
    let (_, warned, ratio, runs) = run(Cell::model(9), "warning model m=9", 45_000, 4);
    println!(
        "ADR-0042 §3, the model m=9: {warned} of {CASES} warn (ratio {ratio}, runs {runs}; at most 40)"
    );
    let mut misses = Vec::new();
    if warned > 40 {
        misses.push(format!("the model, m = 9: {warned} > 40"));
    }
    for (i, m) in [9, 29].into_iter().enumerate() {
        let name = format!("warning extra sd 3.5 m={m}");
        let (_, warned, ratio, runs) = run(Cell::extra(m, 3.5, 0.0), &name, 45_010 + i as u64, 4);
        println!(
            "ADR-0042 §3, extra sd 3.5 m={m}: {warned} of {CASES} warn (ratio {ratio}, runs {runs}; at least 1900)"
        );
        if warned < 1_900 {
            misses.push(format!("extra sd 3.5, m = {m}: {warned} < 1900"));
        }
    }
    for (i, (rho_d, m)) in [(0.5, 9), (0.8, 9), (0.5, 29), (0.8, 29)]
        .into_iter()
        .enumerate()
    {
        let name = format!("warning extra sd 1 correlated {rho_d} m={m}");
        let (_, warned, _, runs) = run(Cell::extra(m, 1.0, rho_d), &name, 45_020 + i as u64, 4);
        println!(
            "ADR-0042 §3, extra sd 1 correlated {rho_d} m={m}: {warned} warn, {runs} by the runs test (printed)"
        );
    }
    assert!(misses.is_empty(), "{misses:?}");
}

/// The value at quantile `q` of `values`, as ADR-0043's simulation takes it: the
/// ⌊q · len⌋-th of the sorted values.
fn quantile(values: &mut [f64], q: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    // A small non-negative count, exact as f64.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let at = ((q * values.len() as f64).floor() as usize).min(values.len() - 1);
    values[at]
}

/// The half-width over ADR-0037 §10's (each replication's mean against ȳ), in every
/// case of `cell`.
#[allow(clippy::unwrap_used)] // a test
fn width_ratios(cell: Cell, purpose: &str, seed: u64) -> Vec<f64> {
    let mut stream = Stream::new(seed, StreamKey::new("over-shifts-width", purpose));
    (0..CASES)
        .map(|_| {
            let (runs, plant) = draw(&mut stream, cell);
            #[allow(clippy::cast_precision_loss)] // a few shifts, exact as f64
            let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
            let means: Vec<f64> = runs.iter().map(|r| mean(r)).collect();
            let old = judge(
                Side::Values(&means),
                Side::Values(&[mean(&plant)]),
                0.0,
                alpha(),
                1,
            )
            .unwrap()
            .interval()
            .unwrap()
            .half_width();
            let new = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, alpha(), 1)
                .unwrap()
                .interval()
                .unwrap()
                .half_width();
            new / old
        })
        .collect()
}

/// ADR-0043's width bound: when the plant is the model, the interval over shifts is at
/// most 1.5 times ADR-0037 §10's at the median and 3 times at the 95th percentile, in
/// every cell, shifts that offset each other within a run (AR(1) −0.5) included, where
/// ADR-0042's rule alone reached 8.6 times. 2,000 cases a cell, n = 10, seeds from
/// 43,000.
#[test]
fn both_spreads_stay_narrow_under_the_model() {
    let cells: [(&str, Cell); 6] = [
        ("model m=9", Cell::model(9)),
        ("model m=29", Cell::model(29)),
        (
            "model AR(1) 0.5 m=9",
            Cell {
                rho: 0.5,
                ..Cell::model(9)
            },
        ),
        (
            "model AR(1) -0.5 m=9",
            Cell {
                rho: -0.5,
                ..Cell::model(9)
            },
        ),
        (
            "model AR(1) -0.5 m=29",
            Cell {
                rho: -0.5,
                ..Cell::model(29)
            },
        ),
        (
            "run effect m=9",
            Cell {
                run_sd: 1.0,
                ..Cell::model(9)
            },
        ),
    ];
    let mut misses = Vec::new();
    for (i, (name, cell)) in cells.iter().enumerate() {
        let mut ratios = width_ratios(*cell, name, 43_000 + i as u64);
        let median = quantile(&mut ratios, 0.5);
        let p95 = quantile(&mut ratios, 0.95);
        println!("ADR-0043, {name}: width ×{median:.2} median, ×{p95:.2} 95th percentile");
        if median > 1.5 || p95 > 3.0 {
            misses.push(format!("{name}: ×{median:.2}/×{p95:.2}"));
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}
