//! The rule behind "agrees" and "differs" (ADR-0036 §7), against concept page 14's
//! numbers, hand-worked cases, and seeded normal data on which the prediction intervals
//! are exact.

use taktsim_core::random::{Stream, StreamKey};
use taktsim_stats::{
    Basis, ConfidenceLevel, Method, NotJudged, Probability, Side, StatsError, StudentT, Verdict,
    basis, judge,
};

#[allow(clippy::unwrap_used)] // test helper: 0.05 is a probability
fn alpha() -> Probability {
    Probability::new(0.05).unwrap()
}

/// `count` values with exactly this sample mean and sample standard deviation: half
/// at `mean + d` and half at `mean − d` (and one at the mean for an odd count), with d
/// chosen so the sample variance is `sd²`.
fn values(count: u32, mean: f64, sd: f64) -> Vec<f64> {
    let n = f64::from(count);
    let pairs = count / 2;
    let d = sd * ((n - 1.0) / (2.0 * f64::from(pairs))).sqrt();
    let mut out = Vec::new();
    for _ in 0..pairs {
        out.push(mean + d);
        out.push(mean - d);
    }
    if count % 2 == 1 {
        out.push(mean);
    }
    out
}

/// The standard deviation behind a 95 % half-width over `count` values.
#[allow(clippy::unwrap_used)] // test helper: count ≥ 2
fn sd_of(half_width: f64, count: u32) -> f64 {
    let t = StudentT::new(count - 1)
        .unwrap()
        .critical_value(ConfidenceLevel::DEFAULT);
    half_width * f64::from(count).sqrt() / t
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Page 14: 20 observed shifts, 623.4 ± 5.7; three models of 30 runs each.
struct Page14 {
    name: &'static str,
    mean: f64,
    half_width: f64,
}

const OBSERVED: (f64, f64) = (623.4, 5.7);
const MODELS: [Page14; 3] = [
    Page14 {
        name: "lognormal",
        mean: 618.1,
        half_width: 4.8,
    },
    Page14 {
        name: "constant",
        mean: 630.8,
        half_width: 1.2,
    },
    Page14 {
        name: "exponential",
        mean: 594.2,
        half_width: 7.6,
    },
];

/// The threshold of the example: 2 % of the observed mean, 12.5 parts a shift.
fn two_percent() -> f64 {
    0.02 * OBSERVED.0
}

#[allow(clippy::unwrap_used)] // test helper
fn page_14_judgements(shifts: u32, threshold: f64) -> Vec<(&'static str, f64, f64, u32, Verdict)> {
    let measured = values(shifts, OBSERVED.0, sd_of(OBSERVED.1, 20));
    MODELS
        .iter()
        .map(|m| {
            let simulated = values(30, m.mean, sd_of(m.half_width, 30));
            let j = judge(
                Side::Values(&simulated),
                Side::Values(&measured),
                threshold,
                alpha(),
                1,
            )
            .unwrap();
            let interval = j.interval().unwrap();
            assert_eq!(interval.method(), Method::Welch);
            (
                m.name,
                round1(j.gap()),
                round1(interval.half_width()),
                interval.degrees_of_freedom(),
                j.verdict(),
            )
        })
        .collect()
}

const AGREES_SHOWN: Verdict = Verdict::Agrees {
    shown_within_threshold: true,
};
const AGREES_NOT_SHOWN: Verdict = Verdict::Agrees {
    shown_within_threshold: false,
};

#[test]
fn the_rule_on_page_14() {
    // Threshold 0: exactly the page's verdicts.
    assert_eq!(
        page_14_judgements(20, 0.0),
        [
            ("lognormal", -5.3, 7.3, 42, AGREES_NOT_SHOWN),
            ("constant", 7.4, 5.8, 20, Verdict::Differs),
            ("exponential", -29.2, 9.3, 47, Verdict::Differs),
        ]
    );
    // Threshold 2 %: the lognormal and the constant agree, not shown within (5.3 + 7.3
    // and 7.4 + 5.8 exceed 12.5); the exponential differs (29.2 > 12.5 + 9.3).
    assert_eq!(
        page_14_judgements(20, two_percent()),
        [
            ("lognormal", -5.3, 7.3, 42, AGREES_NOT_SHOWN),
            ("constant", 7.4, 5.8, 20, AGREES_NOT_SHOWN),
            ("exponential", -29.2, 9.3, 47, Verdict::Differs),
        ]
    );
}

#[test]
fn the_few_data_table_of_section_7() {
    // The same means, 3 observed shifts with the page's spread of one shift.
    assert_eq!(
        page_14_judgements(3, 0.0),
        [
            ("lognormal", -5.3, 31.9, 2, AGREES_NOT_SHOWN),
            ("constant", 7.4, 30.4, 2, AGREES_NOT_SHOWN),
            ("exponential", -29.2, 25.3, 3, Verdict::Differs),
        ]
    );
    // At 2 % the exponential model, wrong by 29 parts, agrees: the cost of the rule.
    assert_eq!(
        page_14_judgements(3, two_percent()),
        [
            ("lognormal", -5.3, 31.9, 2, AGREES_NOT_SHOWN),
            ("constant", 7.4, 30.4, 2, AGREES_NOT_SHOWN),
            ("exponential", -29.2, 25.3, 3, AGREES_NOT_SHOWN),
        ]
    );
}

#[test]
#[allow(clippy::unwrap_used)]
fn not_shown_within_states_how_large_a_gap_could_hide() {
    let simulated = values(30, 618.1, sd_of(4.8, 30));
    let measured = values(20, 623.4, sd_of(5.7, 20));
    let t = two_percent();
    let j = judge(
        Side::Values(&simulated),
        Side::Values(&measured),
        t,
        alpha(),
        1,
    )
    .unwrap();
    let h = j.interval().unwrap().half_width();
    assert_eq!(j.verdict(), AGREES_NOT_SHOWN);
    assert_eq!(j.differs_beyond(), Some(t + h));
    // Shown within, or differing: nothing to state.
    let wide = judge(
        Side::Values(&simulated),
        Side::Values(&measured),
        20.0,
        alpha(),
        1,
    )
    .unwrap();
    assert_eq!(wide.verdict(), AGREES_SHOWN);
    assert_eq!(wide.differs_beyond(), None);
}

#[test]
#[allow(clippy::unwrap_used)]
fn welch_df_is_rounded_down() {
    // s_x² / n = 1, s_y² / p = 1 with n = 3 and p = 5: df = 4 / (1/2 + 1/4) = 5.33.
    let simulated = values(3, 10.0, 3.0_f64.sqrt());
    let measured = values(5, 11.0, 5.0_f64.sqrt());
    let j = judge(
        Side::Values(&simulated),
        Side::Values(&measured),
        0.0,
        alpha(),
        1,
    )
    .unwrap();
    let interval = j.interval().unwrap();
    assert_eq!(interval.degrees_of_freedom(), 5);
    assert!((interval.standard_error() - 2.0_f64.sqrt()).abs() < 1e-12);
    let t5 = StudentT::new(5)
        .unwrap()
        .critical_value(ConfidenceLevel::DEFAULT);
    assert!((interval.half_width() - t5 * 2.0_f64.sqrt()).abs() < 1e-12);
    // One side without spread leaves the other side's count − 1.
    let flat = [10.0, 10.0, 10.0];
    let j = judge(
        Side::Values(&flat),
        Side::Values(&measured),
        0.0,
        alpha(),
        1,
    )
    .unwrap();
    assert_eq!(j.interval().unwrap().degrees_of_freedom(), 4);
}

#[test]
#[allow(clippy::unwrap_used)]
fn the_four_methods() {
    let cases: [(Side<'_>, Side<'_>, Method, f64, u32); 4] = [
        // s_x = 1, n = 4: s_x · √(1 + 1/4); n − 1.
        (
            Side::Values(&[1.0, 2.0, 2.0, 3.0]),
            Side::Values(&[2.5]),
            Method::PredictionFromSimulated,
            (2.0_f64 / 3.0).sqrt() * 1.25_f64.sqrt(),
            3,
        ),
        (
            Side::Values(&[2.5]),
            Side::Values(&[1.0, 2.0, 2.0, 3.0]),
            Method::PredictionFromMeasured,
            (2.0_f64 / 3.0).sqrt() * 1.25_f64.sqrt(),
            3,
        ),
        // s_y / √p.
        (
            Side::Exact(2.5),
            Side::Values(&[1.0, 2.0, 2.0, 3.0]),
            Method::MeasuredOnly,
            (2.0_f64 / 3.0).sqrt() / 2.0,
            3,
        ),
        (
            Side::Values(&[1.0, 2.0, 2.0, 3.0]),
            Side::Exact(2.5),
            Method::SimulatedOnly,
            (2.0_f64 / 3.0).sqrt() / 2.0,
            3,
        ),
    ];
    for (simulated, measured, method, se, df) in cases {
        assert_eq!(basis(simulated, measured), Basis::Interval(method));
        let j = judge(simulated, measured, 0.0, alpha(), 1).unwrap();
        let interval = j.interval().unwrap();
        assert_eq!(interval.method(), method);
        assert!((interval.standard_error() - se).abs() < 1e-12, "{method:?}");
        assert_eq!(interval.degrees_of_freedom(), df, "{method:?}");
        assert!((j.gap().abs() - 0.5).abs() < 1e-12);
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn zero_spread_is_not_judged() {
    let cases: [(Side<'_>, Side<'_>); 5] = [
        // One run against one period.
        (Side::Values(&[618.0]), Side::Values(&[623.0])),
        // Two values each, no spread on either side, different means: a standard error
        // of zero would read as certainty (ADR-0025 §6).
        (Side::Values(&[5.0, 5.0, 5.0]), Side::Values(&[6.0, 6.0])),
        // An exact model against one period.
        (Side::Exact(0.5), Side::Values(&[0.4])),
        (Side::Exact(0.5), Side::Values(&[0.4, 0.4])),
        (Side::Values(&[0.4]), Side::Exact(0.5)),
    ];
    for (simulated, measured) in cases {
        assert_eq!(
            basis(simulated, measured),
            Basis::NotJudged(NotJudged::NoSpread)
        );
        let j = judge(simulated, measured, 1.0, alpha(), 1).unwrap();
        assert_eq!(j.verdict(), Verdict::NotJudged(NotJudged::NoSpread));
        assert_eq!(j.interval(), None);
    }
    assert_eq!(
        basis(Side::Values(&[]), Side::Values(&[1.0, 2.0])),
        Basis::NotJudged(NotJudged::NoSimulatedValue)
    );
    assert_eq!(
        basis(Side::Values(&[1.0, 2.0]), Side::Values(&[])),
        Basis::NotJudged(NotJudged::NoMeasuredValue)
    );
}

#[test]
#[allow(clippy::unwrap_used)]
fn same_everywhere_agrees_without_an_interval() {
    // A state that never occurs on either side; an exact model matching exact data.
    for (simulated, measured) in [
        (
            Side::Values(&[0.0, 0.0, 0.0][..]),
            Side::Values(&[0.0, 0.0][..]),
        ),
        (Side::Exact(0.25), Side::Values(&[0.25][..])),
        (Side::Values(&[3.0][..]), Side::Values(&[3.0][..])),
    ] {
        assert_eq!(basis(simulated, measured), Basis::SameEverywhere);
        // Not counted in k: it judges even with k = 0.
        let j = judge(simulated, measured, 0.0, alpha(), 0).unwrap();
        assert_eq!(j.verdict(), AGREES_SHOWN);
        assert_eq!(j.interval(), None);
        assert_eq!(j.gap(), 0.0);
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn bonferroni_over_judged_values_only() {
    let simulated = [1.0, 2.0, 3.0, 4.0];
    let measured = [2.0, 3.0, 5.0];
    let at = |k: u32| {
        judge(
            Side::Values(&simulated),
            Side::Values(&measured),
            0.0,
            alpha(),
            k,
        )
        .unwrap()
        .interval()
        .unwrap()
    };
    let (one, eight) = (at(1), at(8));
    assert_eq!(one.level().alpha(), 0.05);
    assert_eq!(eight.level().alpha(), 0.00625);
    assert_eq!(one.standard_error(), eight.standard_error());
    let df = one.degrees_of_freedom();
    let t = |level: ConfidenceLevel| StudentT::new(df).unwrap().critical_value(level);
    assert!((one.half_width() - t(one.level()) * one.standard_error()).abs() < 1e-12);
    assert!((eight.half_width() - t(eight.level()) * eight.standard_error()).abs() < 1e-12);
    assert!(eight.half_width() > one.half_width());
    // k = 0 is not a count of values with an interval.
    assert!(matches!(
        judge(
            Side::Values(&simulated),
            Side::Values(&measured),
            0.0,
            alpha(),
            0
        ),
        Err(StatsError::Zero { .. })
    ));
}

#[test]
fn a_threshold_below_zero_or_not_finite_is_refused() {
    for threshold in [-0.1, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            judge(
                Side::Values(&[1.0, 2.0]),
                Side::Values(&[1.0, 3.0]),
                threshold,
                alpha(),
                1
            ),
            Err(StatsError::InvalidThreshold { .. })
        ));
    }
    assert!(matches!(
        judge(
            Side::Exact(f64::NAN),
            Side::Values(&[1.0, 3.0]),
            0.0,
            alpha(),
            1
        ),
        Err(StatsError::NotFinite { .. })
    ));
}

/// How often, in 4,000 seeded cases drawn from one normal distribution, the gap lies
/// within its 95 % half-width, for the side counts given (`None`: exact, the true mean).
#[allow(clippy::unwrap_used)] // test helper
fn covered(purpose: &str, n: Option<u32>, p: u32) -> u32 {
    let (mu, sigma) = (100.0, 15.0);
    let mut count = 0;
    for seed in 0..4_000 {
        let mut stream = Stream::new(seed, StreamKey::new("judge-coverage", purpose));
        let mut draw = |k: u32| -> Vec<f64> {
            (0..k)
                .map(|_| mu + sigma * stream.next_standard_normal())
                .collect()
        };
        let simulated = n.map(&mut draw);
        let measured = draw(p);
        let side = simulated.as_deref().map_or(Side::Exact(mu), Side::Values);
        let j = judge(side, Side::Values(&measured), 0.0, alpha(), 1).unwrap();
        if j.verdict() != Verdict::Differs {
            count += 1;
        }
    }
    count
}

/// For normal values the prediction intervals and the measured-only interval are
/// exact: the count is Binomial(4000, 0.95), mean 3800, standard deviation 13.8; the
/// window is ±3 standard deviations. With the normal quantile in place of t(4) the
/// coverage of n = 5 would be 87.8 %, far outside it.
#[test]
fn prediction_interval_is_exact_on_normal_values() {
    for (purpose, n, p) in [
        ("prediction-from-simulated", Some(5), 1),
        ("prediction-from-measured", Some(1), 5),
        ("measured-only", None, 5),
    ] {
        let count = covered(purpose, n, p);
        println!("{purpose}: {count} of 4000 within the interval");
        assert!((3759..=3841).contains(&count), "{purpose}: {count} of 4000");
    }
}
