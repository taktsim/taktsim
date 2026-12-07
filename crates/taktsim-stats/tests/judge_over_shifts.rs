//! The judgement over shifts (ADR-0042 §2 to §4): hand cases whose numbers come from the
//! ADR's reference simulation (`benchmarks/statistics/adr-0042/simulate.py`, its
//! `spreads`, `batched`, `_satterthwaite` and `judge(…, "B5", 0.05)`), ADR-0037 §10's
//! rule kept bit for bit where it holds, the edge cases, and a property: the interval
//! is never narrower than `prediction_from_simulated`'s.

use proptest::prelude::*;
use rstest::rstest;
use taktsim_stats::{
    Basis, Judgement, Method, NotJudged, Probability, Shifts, Side, StatsError, Verdict,
    basis_over_shifts, judge, judge_over_shifts,
};

#[allow(clippy::unwrap_used)] // test helper: 0.05 is a probability
fn alpha() -> Probability {
    Probability::new(0.05).unwrap()
}

fn mean(values: &[f64]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let count = values.len() as f64;
    (values.iter().sum::<f64>() + 0.0) / count
}

/// ADR-0037 §10's judgement: each replication's mean against ȳ, one value.
#[allow(clippy::unwrap_used)] // test helper
fn old(runs: &[Vec<f64>], plant: &[f64], threshold: f64) -> Judgement {
    let means: Vec<f64> = runs.iter().map(|r| mean(r)).collect();
    judge(
        Side::Values(&means),
        Side::Values(&[mean(plant)]),
        threshold,
        alpha(),
        1,
    )
    .unwrap()
}

#[allow(clippy::unwrap_used)] // test helper
fn over(runs: &[Vec<f64>], plant: &[f64]) -> Judgement {
    judge_over_shifts(Shifts::Replications(runs), plant, 0.0, alpha(), 1).unwrap()
}

fn close(found: f64, expected: f64) -> bool {
    ((found - expected) / expected).abs() < 1e-12
}

/// Four replications over five shifts; the plant varies far more than the model.
fn case_a() -> (Vec<Vec<f64>>, Vec<f64>) {
    (
        vec![
            vec![10.0, 11.0, 9.5, 10.5, 10.0],
            vec![10.4, 10.9, 9.3, 10.2, 10.6],
            vec![9.8, 11.2, 9.1, 10.8, 9.9],
            vec![10.1, 10.8, 8.8, 10.4, 10.3],
        ],
        vec![13.0, 7.5, 10.0, 12.5, 8.0],
    )
}

/// Three replications over m shifts, the same formula as the reference's `table`.
fn table(m: u32) -> (Vec<Vec<f64>>, Vec<f64>) {
    let runs = (0..3)
        .map(|i| {
            (0..m)
                .map(|j| 10.0 + f64::from((7 * i + 3 * j) % 5) * 0.3 - 0.6 + 0.2 * f64::from(j % 3))
                .collect()
        })
        .collect();
    let plant = (0..m)
        .map(|j| 10.0 + f64::from((5 * j) % 7) * 0.8 - 2.4)
        .collect();
    (runs, plant)
}

/// The hand cases: c > 0, `prediction_both_spreads`, its standard error, degrees of
/// freedom and half-width as the reference computes them. Five shifts take single
/// shifts; 16 too; 17 and 29 take ⌈√m⌉ = 5 and 6 batches.
#[rstest]
#[case::single_shifts(
    case_a(),
    1.225_520_297_669_524_3,
    3,
    3.900_152_543_368_563_3,
    8.854_548_196_158_817
)]
#[case::sixteen_shifts_are_single(
    table(16),
    0.400_403_442_376_144_67,
    11,
    0.881_282_034_719_502_1,
    2.871_120_571_019_848_6
)]
#[case::seventeen_shifts_are_batched(
    table(17),
    0.095_550_319_277_504_92,
    1,
    1.214_081_919_346_833_7,
    2.798_213_715_926_646
)]
#[case::twenty_nine_shifts_are_batched(
    table(29),
    0.074_875_958_771_879_6,
    4,
    0.207_888_989_229_176_67,
    2.860_807_966_680_433
)]
fn both_spreads_by_hand(
    #[case] data: (Vec<Vec<f64>>, Vec<f64>),
    #[case] standard_error: f64,
    #[case] degrees_of_freedom: u32,
    #[case] half_width: f64,
    #[case] ratio: f64,
) {
    let (runs, plant) = data;
    let j = over(&runs, &plant);
    let interval = j.interval().unwrap();
    assert_eq!(interval.method(), Method::PredictionBothSpreads);
    assert!(
        close(interval.standard_error(), standard_error),
        "{interval:?}"
    );
    assert_eq!(interval.degrees_of_freedom(), degrees_of_freedom);
    assert!(close(interval.half_width(), half_width), "{interval:?}");
    assert!(close(j.spread_ratio().unwrap(), ratio));
    assert_eq!(
        basis_over_shifts(Shifts::Replications(&runs), &plant),
        Basis::Interval(Method::PredictionBothSpreads)
    );
    // Wider than ADR-0037 §10's interval.
    let before = old(&runs, &plant, 0.0).interval().unwrap();
    assert!(interval.half_width() > before.half_width());
}

/// When the plant varies no more than the model (c ≤ 0), the judgement is ADR-0037
/// §10's, bit for bit; with one shift too; with one replication, `no_spread`.
#[rstest]
#[case::plant_as_steady_as_the_model(
    vec![vec![10.0, 12.0], vec![11.0, 10.0], vec![9.0, 11.0]],
    vec![10.5, 10.5],
    0.0
)]
#[case::differs(
    vec![vec![10.0, 12.0, 11.0], vec![11.0, 10.0, 13.0], vec![10.5, 11.0, 11.0]],
    vec![14.0, 14.6, 14.9],
    0.0
)]
#[case::one_shift(vec![vec![10.0], vec![11.0], vec![9.5]], vec![12.0], 0.5)]
fn the_old_rule_holds_bit_for_bit(
    #[case] runs: Vec<Vec<f64>>,
    #[case] plant: Vec<f64>,
    #[case] threshold: f64,
) {
    let j = judge_over_shifts(Shifts::Replications(&runs), &plant, threshold, alpha(), 1).unwrap();
    let before = old(&runs, &plant, threshold);
    assert_eq!(j.interval(), before.interval());
    assert_eq!(j.verdict(), before.verdict());
    assert_eq!(j.simulated(), before.simulated());
    assert_eq!(j.measured(), before.measured());
    assert_eq!(
        j.interval().map(|i| i.method()),
        Some(Method::PredictionFromSimulated)
    );
}

#[test]
fn one_replication_has_no_spread() {
    let runs = vec![vec![10.0, 11.0, 9.0]];
    let j = over(&runs, &[13.0, 7.0, 10.5]);
    assert_eq!(j.verdict(), Verdict::NotJudged(NotJudged::NoSpread));
    assert_eq!(j.spread(), None);
    assert_eq!(
        basis_over_shifts(Shifts::Replications(&runs), &[13.0, 7.0, 10.5]),
        Basis::NotJudged(NotJudged::NoSpread)
    );
    // A model that draws nothing, over one shift: no spread either.
    let exact = judge_over_shifts(Shifts::Exact(&[0.05]), &[0.07], 0.0, alpha(), 1).unwrap();
    assert_eq!(exact.verdict(), Verdict::NotJudged(NotJudged::NoSpread));
}

/// Two replications: c > 0, but t(1) is so large that `prediction_from_simulated`'s
/// half-width is wider; the floor's own method and degrees of freedom are reported.
#[test]
fn the_floor_reports_its_own_interval() {
    let runs = vec![
        vec![1.0, 1.2, 0.9, 1.1, 1.0, 1.3, 0.8, 1.0, 1.1],
        vec![1.4, 1.5, 1.3, 1.6, 1.4, 1.5, 1.2, 1.5, 1.4],
    ];
    let plant = [1.1, 2.5, 0.2, 2.4, 0.3, 2.5, 0.0, 2.3, 1.2];
    let j = over(&runs, &plant);
    let interval = j.interval().unwrap();
    assert_eq!(interval.method(), Method::PredictionFromSimulated);
    assert_eq!(interval.degrees_of_freedom(), 1);
    assert!(close(interval.half_width(), 4.157_027_410_725_064));
    assert_eq!(Some(interval), old(&runs, &plant, 0.0).interval());
    // The ratio is still shown, and warns.
    assert!(close(j.spread_ratio().unwrap(), 11.234_575_482_612_138));
    assert!(j.spread().unwrap().varies_more());
    // Before the level is known, the basis names the rule, not the floor.
    assert_eq!(
        basis_over_shifts(Shifts::Replications(&runs), &plant),
        Basis::Interval(Method::PredictionBothSpreads)
    );
}

/// A model that holds the value constant is judged on the plant's spread alone, over
/// single shifts: `s_e` / √m on m − 1 degrees of freedom.
#[test]
fn a_constant_model_is_judged_on_the_plant() {
    let plant = [0.04, 0.07, 0.05, 0.06];
    let e_mean = (-0.01 + 0.02 + 0.0 + 0.01) / 4.0;
    let s2: f64 = [-0.01_f64, 0.02, 0.0, 0.01]
        .iter()
        .map(|e| (e - e_mean) * (e - e_mean))
        .sum::<f64>()
        / 3.0;
    let exact = judge_over_shifts(Shifts::Exact(&[0.05; 4]), &plant, 0.0, alpha(), 1).unwrap();
    let interval = exact.interval().unwrap();
    assert_eq!(interval.method(), Method::MeasuredOnly);
    assert_eq!(interval.degrees_of_freedom(), 3);
    assert!((interval.standard_error() - (s2 / 4.0).sqrt()).abs() < 1e-15);
    let spread = exact.spread().unwrap();
    assert!(spread.model_constant() && spread.varies_more());
    assert_eq!(spread.ratio(), None);
    // Ten replications equal in every shift give the same.
    let runs = vec![vec![0.05; 4]; 10];
    let equal = over(&runs, &plant);
    assert_eq!(
        equal.interval().map(|i| i.method()),
        Some(Method::MeasuredOnly)
    );
    assert!((equal.interval().unwrap().standard_error() - (s2 / 4.0).sqrt()).abs() < 1e-15);
    assert!(equal.spread().unwrap().model_constant());
}

/// Shares that sum to 1 in floating point differ in the 17th digit across replications
/// (`s_x̄` ≈ 10⁻¹⁷): within rounding, the model is constant.
#[test]
fn a_constant_model_within_rounding_is_constant() {
    let base = 0.050_505_050_505_050_5;
    let runs: Vec<Vec<f64>> = (0..30)
        .map(|i| {
            let jitter = if i % 3 == 0 { f64::EPSILON / 32.0 } else { 0.0 };
            vec![base + jitter, base, base - jitter, base]
        })
        .collect();
    assert!(runs.iter().any(|r| r[0].to_bits() != base.to_bits()));
    let plant = [0.04, 0.07, 0.05, 0.06];
    let j = over(&runs, &plant);
    assert_eq!(j.interval().map(|i| i.method()), Some(Method::MeasuredOnly));
    assert!(j.spread().unwrap().model_constant());
    assert_eq!(j.spread_ratio(), None);
}

/// A plant that is constant too, but at another value: no spread on either side.
#[test]
fn a_constant_plant_against_another_constant_model_has_no_spread() {
    let j = judge_over_shifts(Shifts::Exact(&[0.05; 3]), &[0.06; 3], 0.0, alpha(), 1).unwrap();
    assert_eq!(j.verdict(), Verdict::NotJudged(NotJudged::NoSpread));
    let runs = vec![vec![0.05; 3]; 5];
    assert_eq!(
        over(&runs, &[0.06; 3]).verdict(),
        Verdict::NotJudged(NotJudged::NoSpread)
    );
    // The same value on both sides in every shift agrees, as the same number does.
    let same = judge_over_shifts(Shifts::Exact(&[0.05; 3]), &[0.05; 3], 0.0, alpha(), 1).unwrap();
    assert_eq!(
        same.verdict(),
        Verdict::Agrees {
            shown_within_threshold: true
        }
    );
    assert_eq!(same.interval(), None);
}

/// Every replication has the same mean over J, but its shifts vary (a fixed weekly
/// total): SE² = c when c > 0; `no_spread` when c ≤ 0.
#[test]
fn equal_means_with_varying_shifts() {
    let runs = vec![
        vec![10.0, 11.0, 9.0],
        vec![10.5, 10.0, 9.5],
        vec![9.5, 10.5, 10.0],
    ];
    // s²_r = 0.375 (n = 3, m = 3); the plant's e = (4, −4.5, 0.5), s²_e = 18.25.
    let j = over(&runs, &[14.0, 6.0, 10.0]);
    let interval = j.interval().unwrap();
    assert_eq!(interval.method(), Method::PredictionBothSpreads);
    let c: f64 = (18.25 - (1.0 + 1.0 / 3.0) * 0.375) / 3.0;
    assert!(close(interval.standard_error(), c.sqrt()));
    // ν from Satterthwaite without the first term.
    let (measured, model) = (18.25_f64 / 3.0, 4.0 / 3.0 * 0.375 / 3.0_f64);
    let terms = measured * measured / 2.0 + model * model / 4.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let nu = (c * c / terms).floor() as u32;
    assert_eq!(interval.degrees_of_freedom(), nu.max(1));
    // The plant as steady as the model: no spread.
    let steady = over(&runs, &[10.2, 10.3, 9.6]);
    assert_eq!(steady.verdict(), Verdict::NotJudged(NotJudged::NoSpread));
}

/// Each replication a constant offset across its shifts: c = `s²_e` / columns; no ratio;
/// the warning with the constant model's text (the model's shifts do not vary).
#[test]
fn constant_offsets_without_spread_within_a_run() {
    let runs = vec![vec![10.0; 3], vec![11.0; 3], vec![9.0; 3], vec![10.5; 3]];
    let plant = [12.0, 8.0, 10.0];
    let j = over(&runs, &plant);
    let interval = j.interval().unwrap();
    // s²_e = 4 over 3 shifts; s²_x̄ = Var(10, 11, 9, 10.5).
    let means = [10.0_f64, 11.0, 9.0, 10.5];
    let m = mean(&means);
    let sxb2 = means.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / 3.0;
    let se2 = 1.25 * sxb2 + 4.0 / 3.0;
    assert_eq!(interval.method(), Method::PredictionBothSpreads);
    assert!(close(interval.standard_error(), se2.sqrt()));
    let spread = j.spread().unwrap();
    assert_eq!(spread.ratio(), None);
    assert!(spread.varies_more() && !spread.model_constant());
}

/// Ragged tables and values that are not finite are refused; an empty side is not
/// judged, as ADR-0036 §7 says.
#[test]
fn bad_input_is_refused_and_empty_sides_are_not_judged() {
    let ragged = vec![vec![1.0, 2.0], vec![1.0]];
    assert_eq!(
        judge_over_shifts(Shifts::Replications(&ragged), &[1.0, 2.0], 0.0, alpha(), 1).unwrap_err(),
        StatsError::UnequalLengths {
            what: "the simulated values over shifts",
            index: 1,
            found: 1,
            expected: 2,
        }
    );
    assert!(judge_over_shifts(Shifts::Exact(&[1.0]), &[1.0, 2.0], 0.0, alpha(), 1).is_err());
    let nan = vec![vec![1.0, f64::NAN], vec![1.0, 2.0]];
    assert!(judge_over_shifts(Shifts::Replications(&nan), &[1.0, 2.0], 0.0, alpha(), 1).is_err());
    let runs = vec![vec![1.0, 2.0], vec![1.5, 2.5]];
    assert!(
        judge_over_shifts(
            Shifts::Replications(&runs),
            &[1.0, f64::INFINITY],
            0.0,
            alpha(),
            1
        )
        .is_err()
    );
    assert!(judge_over_shifts(Shifts::Replications(&runs), &[1.0, 2.0], -1.0, alpha(), 1).is_err());
    assert_eq!(
        over(&[], &[1.0, 2.0]).verdict(),
        Verdict::NotJudged(NotJudged::NoSimulatedValue)
    );
    assert_eq!(
        over(&runs, &[]).verdict(),
        Verdict::NotJudged(NotJudged::NoMeasuredValue)
    );
    assert_eq!(
        basis_over_shifts(Shifts::Replications(&ragged), &[1.0, 2.0]),
        Basis::NotJudged(NotJudged::NoSpread)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Over random tables, the half-width is never below ADR-0037 §10's.
    #[test]
    fn both_spreads_never_narrow_the_interval(
        (runs, plant) in (2_usize..12, 2_usize..40).prop_flat_map(|(n, m)| (
            proptest::collection::vec(proptest::collection::vec(-100.0_f64..100.0, m), n),
            proptest::collection::vec(-100.0_f64..100.0, m),
        )),
        judged in 1_u32..10,
    ) {
        let j = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, alpha(), judged).unwrap();
        let means: Vec<f64> = runs.iter().map(|r| mean(r)).collect();
        let before = judge(Side::Values(&means), Side::Values(&[mean(&plant)]), 0.0, alpha(), judged).unwrap();
        if let Some(b) = before.interval() {
            let a = j.interval().unwrap();
            prop_assert!(a.half_width() >= b.half_width(), "{a:?} < {b:?}");
        }
    }
}
