//! The numbers behind `what-if` (ADR-0038 §4, §5, §9): paired and Welch differences,
//! the verdict at the Bonferroni-corrected level, and the Clopper–Pearson interval of a
//! share.

use taktsim_core::random::{Stream, StreamKey};
use taktsim_stats::{
    ConfidenceLevel, DifferenceMethod, DifferenceVerdict, NoInterval, Probability, Side,
    beta_quantile, clopper_pearson, paired_difference, regularized_incomplete_beta, verdict,
    welch_difference,
};

#[allow(clippy::unwrap_used)] // test helper: 0.05 is a probability
fn alpha() -> Probability {
    Probability::new(0.05).unwrap()
}

fn some(values: &[f64]) -> Vec<Option<f64>> {
    values.iter().copied().map(Some).collect()
}

#[test]
fn the_paired_difference_on_hand_worked_values() {
    // d = 1, 2, 3, 2: d̄ = 2, s_d² = 2/3, standard error √(2/3)/2.
    let base = some(&[10.0, 20.0, 30.0, 40.0]);
    let other = some(&[11.0, 22.0, 33.0, 42.0]);
    let d = paired_difference(&base, &other).unwrap();
    assert_eq!(d.method(), DifferenceMethod::Paired);
    assert_eq!(d.value(), Some(2.0));
    assert_eq!(d.values(), &[1.0, 2.0, 3.0, 2.0]);
    assert_eq!(d.degrees_of_freedom(), Some(3));
    let se = d.standard_error().unwrap();
    assert!((se - (2.0_f64 / 3.0).sqrt() / 2.0).abs() < 1e-15, "{se}");
    // t(3, 0.975) = 3.182446305284263.
    let h = d.half_width(ConfidenceLevel::DEFAULT).unwrap().unwrap();
    assert!((h - 3.182_446_305_284_263 * se).abs() < 1e-12, "{h}");
}

#[test]
fn null_pairs_are_dropped_and_counted() {
    let base = [Some(1.0), None, Some(3.0), Some(4.0)];
    let other = [Some(2.0), Some(5.0), None, Some(6.0)];
    let d = paired_difference(&base, &other).unwrap();
    assert_eq!(d.dropped(), 2);
    assert_eq!(d.values(), &[1.0, 2.0]);
    assert_eq!(d.value(), Some(1.5));
    let d = paired_difference(&[None, None], &some(&[1.0, 2.0])).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::UndefinedInRun));
    assert_eq!(d.value(), None);
}

#[test]
fn the_welch_difference_on_hand_worked_values() {
    // x: 1, 2, 3 (mean 2, s² 1); y: 2, 4, 6, 8 (mean 5, s² 20/3).
    let d = welch_difference(
        Side::Values(&[1.0, 2.0, 3.0]),
        Side::Values(&[2.0, 4.0, 6.0, 8.0]),
    )
    .unwrap();
    assert_eq!(d.method(), DifferenceMethod::Welch);
    assert_eq!(d.value(), Some(3.0));
    let (a, b) = (1.0 / 3.0, 20.0 / 3.0 / 4.0);
    let se = d.standard_error().unwrap();
    assert!((se - f64::sqrt(a + b)).abs() < 1e-15, "{se}");
    // ν = (a + b)² / (a²/2 + b²/3) = 4.0 / 0.98148… = 4.075…: rounded down to 4.
    assert_eq!(d.degrees_of_freedom(), Some(4));
}

#[test]
fn welch_df_is_rounded_down() {
    // Equal variances and counts of 5: ν = 8 exactly.
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let y = [2.0, 3.0, 4.0, 5.0, 6.0];
    let d = welch_difference(Side::Values(&x), Side::Values(&y)).unwrap();
    assert_eq!(d.degrees_of_freedom(), Some(8));
    // One side with almost no spread: ν approaches n − 1 of the other from above, and
    // rounds down to it.
    let y = [2.0, 2.0, 2.0, 2.0, 2.000_001];
    let d = welch_difference(Side::Values(&x), Side::Values(&y)).unwrap();
    assert_eq!(d.degrees_of_freedom(), Some(4));
}

#[test]
fn one_side_exact_and_both_exact() {
    let d = welch_difference(Side::Exact(2.0), Side::Values(&[3.0, 5.0])).unwrap();
    assert_eq!(d.method(), DifferenceMethod::OneSideExact);
    assert_eq!(d.value(), Some(2.0));
    assert_eq!(d.degrees_of_freedom(), Some(1));
    assert!((d.standard_error().unwrap() - 1.0).abs() < 1e-15);
    let d = welch_difference(Side::Values(&[3.0, 5.0]), Side::Exact(2.0)).unwrap();
    assert_eq!(d.value(), Some(-2.0));
    let d = welch_difference(Side::Exact(2.0), Side::Exact(2.0)).unwrap();
    assert_eq!(d.method(), DifferenceMethod::Exact);
    assert_eq!(d.no_interval(), Some(NoInterval::NoRandomDraws));
    let judged = verdict(&d, 1, alpha()).unwrap();
    assert_eq!(judged.verdict(), DifferenceVerdict::NoSignificantDifference);
    let d = welch_difference(Side::Exact(2.0), Side::Exact(1.0)).unwrap();
    assert_eq!(
        verdict(&d, 1, alpha()).unwrap().verdict(),
        DifferenceVerdict::Lower
    );
}

#[test]
fn the_reasons_for_no_interval() {
    let same = some(&[1.0, 2.0, 3.0]);
    let d = paired_difference(&same, &same).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::NoVariationObserved));
    assert_eq!(d.value(), Some(0.0));
    let shifted = some(&[2.0, 3.0, 4.0]);
    let d = paired_difference(&same, &shifted).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::NoSpread));
    let judged = verdict(&d, 1, alpha()).unwrap();
    assert_eq!(
        judged.verdict(),
        DifferenceVerdict::NotJudged(NoInterval::NoSpread)
    );
    let d = paired_difference(&some(&[1.0]), &some(&[2.0])).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::TooFewPairs));
    let d = welch_difference(Side::Values(&[1.0]), Side::Values(&[2.0, 3.0])).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::SingleReplication));
    let d = welch_difference(Side::Values(&[]), Side::Values(&[2.0, 3.0])).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::UndefinedInRun));
    let d = welch_difference(Side::Values(&[4.0, 4.0]), Side::Exact(4.0)).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::NoVariationObserved));
    let d = welch_difference(Side::Values(&[4.0, 4.0]), Side::Values(&[5.0, 5.0])).unwrap();
    assert_eq!(d.no_interval(), Some(NoInterval::NoSpread));
    assert!(paired_difference(&[Some(f64::NAN)], &[Some(1.0)]).is_err());
    assert!(welch_difference(Side::Exact(f64::INFINITY), Side::Exact(1.0)).is_err());
}

/// §5's example table: 20 paired seeds, standard error 0.40.
#[test]
fn verdict_uses_the_corrected_level() {
    let a = 0.4 * 19.0_f64.sqrt();
    let base = vec![Some(0.0); 20];
    for (mean, at_one, at_eight) in [
        (1.5, DifferenceVerdict::Higher, DifferenceVerdict::Higher),
        (
            1.1,
            DifferenceVerdict::Higher,
            DifferenceVerdict::NoSignificantDifference,
        ),
    ] {
        let other: Vec<Option<f64>> = (0..20)
            .map(|i| Some(if i % 2 == 0 { mean - a } else { mean + a }))
            .collect();
        let d = paired_difference(&base, &other).unwrap();
        assert!((d.standard_error().unwrap() - 0.4).abs() < 1e-12);
        let h95 = d.half_width(ConfidenceLevel::DEFAULT).unwrap().unwrap();
        assert!((h95 - 0.837).abs() < 1e-3, "{h95}");
        let one = verdict(&d, 1, alpha()).unwrap();
        assert_eq!(one.verdict(), at_one);
        let one_interval = one.interval().unwrap();
        assert!((one_interval.half_width() - h95).abs() < 1e-15);
        let eight = verdict(&d, 8, alpha()).unwrap();
        assert_eq!(eight.verdict(), at_eight);
        let interval = eight.interval().unwrap();
        assert!(
            (interval.half_width() - 1.23).abs() < 5e-3,
            "{}",
            interval.half_width()
        );
        assert!((interval.level().level() - 0.99375).abs() < 1e-15);
        assert_eq!(interval.degrees_of_freedom(), 19);
    }
    // Lower, by symmetry.
    let other: Vec<Option<f64>> = (0..20)
        .map(|i| Some(if i % 2 == 0 { -1.5 - a } else { -1.5 + a }))
        .collect();
    let d = paired_difference(&base, &other).unwrap();
    assert_eq!(
        verdict(&d, 1, alpha()).unwrap().verdict(),
        DifferenceVerdict::Lower
    );
}

/// How many of `experiments` 95 % intervals of the difference cover `truth`.
#[allow(clippy::unwrap_used)] // test helper: every difference here has an interval
fn covered(
    purpose: &str,
    truth: f64,
    experiments: u64,
    mut difference: impl FnMut(&mut Stream) -> taktsim_stats::Difference,
) -> u64 {
    (0..experiments)
        .filter(|&seed| {
            let mut stream = Stream::new(seed, StreamKey::new("what-if-coverage", purpose));
            let d = difference(&mut stream);
            let h = d.half_width(ConfidenceLevel::DEFAULT).unwrap().unwrap();
            (d.value().unwrap() - truth).abs() <= h
        })
        .count()
        .try_into()
        .unwrap()
}

/// On normal values the paired t interval covers exactly 95 %, so each count of 1,000 is
/// Binomial(1000, 0.95): [930, 970] is ±2.9 standard deviations. Welch's is approximate
/// and, rounded down, slightly conservative.
#[test]
fn paired_and_welch_cover_on_normal_values() {
    let paired = covered("paired", 1.5, 1000, |stream| {
        let mut base = Vec::new();
        let mut other = Vec::new();
        for _ in 0..8 {
            let shared = 100.0 + 10.0 * stream.next_standard_normal();
            base.push(Some(shared + stream.next_standard_normal()));
            other.push(Some(shared + 1.5 + 2.0 * stream.next_standard_normal()));
        }
        paired_difference(&base, &other).unwrap()
    });
    let welch = covered("welch", -3.0, 1000, |stream| {
        let base: Vec<f64> = (0..6)
            .map(|_| 50.0 + stream.next_standard_normal())
            .collect();
        let other: Vec<f64> = (0..12)
            .map(|_| 47.0 + 4.0 * stream.next_standard_normal())
            .collect();
        welch_difference(Side::Values(&base), Side::Values(&other)).unwrap()
    });
    println!("paired {paired}, welch {welch} of 1000");
    assert!((930..=970).contains(&paired), "paired {paired}");
    assert!((930..=975).contains(&welch), "welch {welch}");
}

/// Computed by `tests/data/clopper_pearson.py` (exact binomial tails in 50-digit
/// decimals, bisected); m, n, lower, upper at 95 %.
const BOUNDS: [(u32, u32, f64, f64); 17] = [
    (0, 1, 0.0, 0.975),
    (1, 1, 0.025, 1.0),
    (0, 20, 0.0, 0.168_433_470_983_085_34),
    (6, 20, 0.118_931_590_405_727_68, 0.542_789_182_276_289_1),
    (17, 20, 0.621_073_173_454_686, 0.967_929_062_814_536_3),
    (20, 20, 0.831_566_529_016_914_6, 1.0),
    (3, 10, 0.066_739_511_177_734_47, 0.652_452_850_059_997_3),
    (1, 2, 0.012_579_117_093_425_05, 0.987_420_882_906_574_9),
    (5, 50, 0.033_275_093_589_022_475, 0.218_135_366_434_202_25),
    (25, 50, 0.355_272_997_129_907_73, 0.644_727_002_870_092_3),
    (
        1,
        100,
        0.000_253_146_032_977_420_64,
        0.054_459_385_392_080_66,
    ),
    (99, 100, 0.945_540_614_607_919_4, 0.999_746_853_967_022_6),
    (500, 1_000, 0.468_549_172_971_791_94, 0.531_450_827_028_208),
    (
        7,
        1_000,
        0.002_818_858_759_620_526,
        0.014_369_194_978_918_634,
    ),
    (
        50,
        100_000,
        0.000_371_131_701_783_494_1,
        0.000_659_135_195_869_371_9,
    ),
    (
        50_000,
        100_000,
        0.496_896_062_491_800_4,
        0.503_103_937_508_199_6,
    ),
    (
        99_990,
        100_000,
        0.999_816_104_154_623_3,
        0.999_952_045_104_861,
    ),
];

#[test]
fn clopper_pearson_matches_known_bounds() {
    // ADR-0038 §14's three, to the digits it gives.
    let i = clopper_pearson(17, 20, ConfidenceLevel::DEFAULT).unwrap();
    assert_eq!(
        (format!("{:.6}", i.lower()), format!("{:.6}", i.upper())),
        ("0.621073".to_owned(), "0.967929".to_owned())
    );
    let i = clopper_pearson(0, 20, ConfidenceLevel::DEFAULT).unwrap();
    assert_eq!(
        (i.lower(), format!("{:.6}", i.upper())),
        (0.0, "0.168433".to_owned())
    );
    let i = clopper_pearson(20, 20, ConfidenceLevel::DEFAULT).unwrap();
    assert_eq!(
        (format!("{:.6}", i.lower()), i.upper()),
        ("0.831567".to_owned(), 1.0)
    );
    for (m, n, lower, upper) in BOUNDS {
        let i = clopper_pearson(m, n, ConfidenceLevel::DEFAULT).unwrap();
        let close = |found: f64, want: f64| (found - want).abs() <= 1e-9 * want.max(1e-300);
        assert!(
            close(i.lower(), lower),
            "{m} of {n}: lower {} vs {lower}",
            i.lower()
        );
        assert!(
            close(i.upper(), upper),
            "{m} of {n}: upper {} vs {upper}",
            i.upper()
        );
    }
}

/// The binomial probabilities of 0..=n at share p, in f64.
fn binomial_pmf(n: u32, p: f64) -> Vec<f64> {
    let mut pmf = Vec::new();
    let mut c = 1.0_f64;
    for k in 0..=n {
        if k > 0 {
            c = c * f64::from(n - k + 1) / f64::from(k);
        }
        pmf.push(c * libm::pow(p, f64::from(k)) * libm::pow(1.0 - p, f64::from(n - k)));
    }
    pmf
}

/// The exact coverage, summed over every outcome, is at least 95 % for every share on a
/// grid and every n from 1 to 50 (ADR-0038 §9).
#[test]
fn clopper_pearson_covers_at_least_95_percent() {
    let mut lowest = (1.0_f64, 0_u32, 0.0_f64);
    for n in 1..=50_u32 {
        let intervals: Vec<_> = (0..=n)
            .map(|m| clopper_pearson(m, n, ConfidenceLevel::DEFAULT).unwrap())
            .collect();
        for step in 1..1000 {
            let p = f64::from(step) / 1000.0;
            let pmf = binomial_pmf(n, p);
            let coverage: f64 = intervals
                .iter()
                .zip(&pmf)
                .filter(|(interval, _)| interval.contains(p))
                .map(|(_, probability)| probability)
                .sum();
            if coverage < lowest.0 {
                lowest = (coverage, n, p);
            }
        }
    }
    println!(
        "lowest coverage {:.5} at n = {}, p = {}",
        lowest.0, lowest.1, lowest.2
    );
    assert!(lowest.0 >= 0.95 - 1e-12, "{lowest:?}");
}

/// The bounds are the same bits on every target (ADR-0013): pinned here.
#[test]
fn bisection_is_the_same_on_every_target() {
    let i = clopper_pearson(17, 20, ConfidenceLevel::DEFAULT).unwrap();
    let j = clopper_pearson(6, 20, ConfidenceLevel::DEFAULT).unwrap();
    let k = clopper_pearson(50, 100_000, ConfidenceLevel::DEFAULT).unwrap();
    let bits = [
        i.lower(),
        i.upper(),
        j.lower(),
        j.upper(),
        k.lower(),
        k.upper(),
    ]
    .map(f64::to_bits);
    assert_eq!(bits, PINNED, "{bits:#x?}");
}

const PINNED: [u64; 6] = [
    0x3fe3_dfd4_d90d_2560,
    0x3fee_f946_5eb4_5d16,
    0x3fbe_724c_fb40_fd76,
    0x3fe1_5e87_6b4f_f9ce,
    0x3f38_528e_858c_d207,
    0x3f45_993a_0e10_9c00,
];

#[test]
fn the_incomplete_beta_and_its_quantile() {
    // I_x(3, 2) = 4x³ − 3x⁴.
    for x in [0.1, 0.5, 0.9] {
        let want = 4.0 * x * x * x - 3.0 * x * x * x * x;
        assert!((regularized_incomplete_beta(3.0, 2.0, x) - want).abs() < 1e-15);
    }
    let p = Probability::new(0.2).unwrap();
    let q = beta_quantile(3.0, 2.0, p);
    assert!((regularized_incomplete_beta(3.0, 2.0, q) - 0.2).abs() < 1e-14);
}

#[test]
fn clopper_pearson_refuses_impossible_counts() {
    assert!(clopper_pearson(0, 0, ConfidenceLevel::DEFAULT).is_err());
    assert!(clopper_pearson(21, 20, ConfidenceLevel::DEFAULT).is_err());
}
