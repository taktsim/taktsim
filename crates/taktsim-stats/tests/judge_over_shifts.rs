//! The judgement over shifts (ADR-0042 §2 to §4): hand cases whose numbers come from the
//! ADR's reference simulation (`benchmarks/statistics/adr-0042/simulate.py`, its
//! `spreads`, `batched`, `_satterthwaite` and `judge(…, "B5", 0.05)`), ADR-0037 §10's
//! rule kept bit for bit where it holds, the edge cases, and a property: the interval
//! is never narrower than `prediction_from_simulated`'s.

use proptest::prelude::*;
use rstest::rstest;
use taktsim_stats::{
    Basis, BothSpreads, Judgement, Method, NotJudged, Probability, Shifts, Side, StatsError,
    Verdict, basis_over_shifts, judge, judge_over_shifts,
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
    4,
    3.402_589_831_785_090_4,
    8.854_548_196_158_817
)]
#[case::sixteen_shifts_are_single(
    table(16),
    0.400_403_442_376_144_67,
    15,
    0.853_439_735_293_202_4,
    2.871_120_571_019_848_6
)]
#[case::seventeen_shifts_are_batched(
    table(17),
    0.095_550_319_277_504_92,
    4,
    0.265_290_216_258_114_6,
    2.798_213_715_926_646
)]
#[case::twenty_nine_shifts_are_batched(
    table(29),
    0.074_875_958_771_879_6,
    5,
    0.192_474_779_544_847_12,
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

/// The packing line's case 17: the press's down share in each of 9 shifts, per
/// replication.
const PACKING_RUNS: [[f64; 9]; 10] = [
    [
        0.143_895_697_735_972_22,
        0.004_814_138_462_395_833,
        0.016_008_246_287_5,
        0.030_750_592_064_375,
        0.041_377_445_238_576_39,
        0.026_434_665_441_631_946,
        0.006_087_163_888_055_556,
        0.000_328_720_399_131_944_47,
        0.0,
    ],
    [
        0.031_093_229_807_187_5,
        0.017_554_541_205_798_61,
        0.0,
        0.0,
        0.093_044_965_303_298_62,
        0.0,
        0.0,
        0.0,
        0.0,
    ],
    [
        0.009_659_069_121_944_445,
        0.039_911_642_047_743_06,
        0.007_580_524_450_138_889,
        0.047_134_539_778_368_054,
        0.004_713_253_322_048_611_5,
        0.010_861_674_402_083_334,
        0.082_230_316_106_805_56,
        0.082_382_614_744_826_39,
        0.021_706_052_566_145_835,
    ],
    [
        0.0,
        0.039_768_304_044_201_39,
        0.0,
        0.029_867_705_974_548_61,
        0.062_635_758_301_666_66,
        0.016_430_993_524_618_055,
        0.094_963_834_071_284_73,
        0.007_951_231_352_430_555,
        0.006_725_128_554_270_834,
    ],
    [
        0.019_498_013_392_673_61,
        0.176_788_519_113_472_2,
        0.006_326_050_695,
        0.016_161_208_966_180_556,
        0.008_055_661_467_118_055,
        0.0,
        0.034_753_608_630_208_335,
        0.023_172_987_417_5,
        0.051_964_015_296_979_166,
    ],
    [
        0.0,
        0.019_281_496_452_222_224,
        0.004_978_350_008_715_278,
        0.027_031_374_145_347_22,
        0.056_794_904_974_618_05,
        0.005_516_919_138_506_944,
        0.079_802_542_366_701_4,
        0.054_968_343_598_715_275,
        0.0,
    ],
    [
        0.0,
        0.044_340_881_662_013_89,
        0.004_992_797_611_909_722,
        0.038_280_625_512_951_39,
        0.032_034_203_142_187_5,
        0.018_246_861_514_062_5,
        0.040_298_354_407_430_556,
        0.058_981_333_433_923_61,
        0.0,
    ],
    [
        0.0,
        0.0,
        0.099_908_718_791_006_95,
        0.066_356_342_338_402_78,
        0.044_442_174_126_527_775,
        0.014_541_428_382_812_5,
        0.0,
        0.024_053_319_259_548_612,
        0.033_810_617_306_388_89,
    ],
    [
        0.061_039_693_466_701_39,
        0.029_450_858_721_215_28,
        0.0,
        0.025_565_796_460_729_17,
        0.005_319_603_565_520_833,
        0.004_412_208_185_312_5,
        0.010_133_977_573_263_888,
        0.0,
        0.032_529_884_567_083_334,
    ],
    [
        0.043_321_993_621_180_555,
        0.0,
        0.021_312_411_733_402_78,
        0.063_332_851_010_173_61,
        0.012_716_704_378_819_445,
        0.050_375_792_825_069_446,
        0.012_061_507_667_881_945,
        0.073_492_019_512_152_78,
        0.028_571_552_267_361_112,
    ],
];

/// The same share in one more run of the packing line, the plant.
const PACKING_PLANT: [f64; 9] = [
    0.093_346_466_472_951_39,
    0.006_775_000_177_812_5,
    0.021_610_755_771_423_61,
    0.049_365_047_828_784_724,
    0.048_772_045_089_444_445,
    0.087_331_626_776_562_5,
    0.010_319_908_486_041_666,
    0.092_621_590_143_784_72,
    0.007_320_164_356_562_5,
];

/// ADR-0043's regression: the packing line of `benchmarks/statistics/adr-0043`, case 17,
/// the press's down share over 9 shifts, 10 replications against one more run of the
/// same model. c is barely positive (`s²_e` / ((1 + 1/n) `s²_r`) = 1.15), Satterthwaite
/// gives ν = 1, and ADR-0042's rule alone made the half-width 0.65 against a value near
/// 0.03, 27 times ADR-0037 §10's. With ν ≥ columns − 1 = 8 it is 1.24 times. Numbers
/// from ADR-0043's reference (`simulate.py`, `judge(…, "Fc", 0.05 / 6)`).
#[test]
fn a_barely_positive_c_keeps_the_interval_narrow() {
    let runs: Vec<Vec<f64>> = PACKING_RUNS.iter().map(|r| r.to_vec()).collect();
    let plant = PACKING_PLANT;
    let j = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, alpha(), 6).unwrap();
    let interval = j.interval().unwrap();
    assert_eq!(interval.method(), Method::PredictionBothSpreads);
    assert_eq!(interval.degrees_of_freedom(), 8);
    assert!(
        close(interval.standard_error(), 0.008_513_202_910_029_499),
        "{interval:?}"
    );
    assert!(
        close(interval.half_width(), 0.029_616_404_443_652_52),
        "{interval:?}"
    );
    // The width bound: at most 1.5 times ADR-0037 §10's interval at the same level.
    let means: Vec<f64> = runs.iter().map(|r| mean(r)).collect();
    let before = judge(
        Side::Values(&means),
        Side::Values(&[mean(&plant)]),
        0.0,
        alpha(),
        6,
    )
    .unwrap();
    let before = before.interval().unwrap().half_width();
    assert!(close(before, 0.023_926_470_803_700_046));
    assert!(
        interval.half_width() <= 1.5 * before,
        "{interval:?} against {before}"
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
    // ν from Satterthwaite without the first term, never below columns − 1 = 2
    // (ADR-0043).
    let (measured, model) = (18.25_f64 / 3.0, 4.0 / 3.0 * 0.375 / 3.0_f64);
    let terms = measured * measured / 2.0 + model * model / 4.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let nu = (c * c / terms).floor() as u32;
    assert_eq!(interval.degrees_of_freedom(), nu.max(2));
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

/// `BothSpreads` read back from an interval gives that interval again, over single shifts
/// and over batches of them, and the plant's part stays however many replications run.
#[test]
fn both_spreads_are_read_back_from_their_interval() {
    for shifts in [2_usize, 9, 16, 17, 40] {
        let value = |i: usize, j: usize| f64::from(u32::try_from((i * 7 + j * 5) % 11).unwrap());
        let runs: Vec<Vec<f64>> = (0..12)
            .map(|i| (0..shifts).map(|j| value(i, j) / 100.0).collect())
            .collect();
        let plant: Vec<f64> = (0..shifts)
            .map(|j| if j * j % 3 == 0 { 0.0 } else { 3.0 })
            .collect();
        let j = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, alpha(), 1).unwrap();
        let interval = j.interval().unwrap();
        assert_eq!(interval.method(), Method::PredictionBothSpreads);
        let means: Vec<f64> = runs.iter().map(|r| mean(r)).collect();
        let gaps: Vec<f64> = (0..shifts)
            .map(|j| plant[j] - mean(&runs.iter().map(|r| r[j]).collect::<Vec<_>>()))
            .collect();
        let spreads = BothSpreads::behind(interval.standard_error(), &means, &gaps).unwrap();
        let (now, degrees) = spreads.with(12).unwrap();
        assert!(close(now, interval.standard_error()), "{shifts} shifts");
        assert_eq!(degrees, interval.degrees_of_freedom(), "{shifts} shifts");
        let (many, _) = spreads.with(1_000_000).unwrap();
        assert!(many > 0.5 * now, "{shifts} shifts: {many}");
        // More replications take only from the interval, never add to it.
        let errors: Vec<f64> = [12, 13, 20, 100, 1_000]
            .iter()
            .map(|n| spreads.with(*n).unwrap().0)
            .collect();
        assert!(errors.windows(2).all(|w| w[1] < w[0]), "{errors:?}");
    }
    assert_eq!(BothSpreads::behind(1.0, &[1.0], &[0.0, 1.0]), None);
    // The plant varies no more than the model: another method judges.
    assert_eq!(BothSpreads::behind(0.1, &[1.0, 1.0], &[0.0, 0.0]), None);
}
