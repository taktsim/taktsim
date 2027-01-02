//! The search on functions whose best factors are known (ADR-0073 §2, §3).

use proptest::prelude::*;
use taktsim_calibrate::{Answer, Bounds, CalibrateError, Certainty, Check, Ended, Fitted, search};
use taktsim_core::random::{Stream, StreamKey};

/// Two runs around `value`, and the periods `measured`.
#[allow(clippy::unwrap_used)] // Test helper.
fn around(value: f64, spread: f64, measured: &[f64]) -> Check {
    let measured: Vec<Option<f64>> = measured.iter().copied().map(Some).collect();
    Check::new(&[Some(value - spread), Some(value + spread)], &measured).unwrap()
}

#[allow(clippy::unwrap_used)] // Test helper.
fn half_to_double(count: usize) -> Vec<Bounds> {
    vec![Bounds::new(0.5, 2.0).unwrap(); count]
}

/// Two stations and a stop: the count of the slower one, and each station's share of working.
/// The factors are those of both cycle times, and of the share of time lost.
fn line(f: &[f64]) -> [f64; 3] {
    let (first, second, lost) = (40.0 * f[0], 42.0 * f[1], 0.1 * f[2]);
    let count = 3600.0 * (1.0 - lost) / first.max(second);
    [count, count * first / 3600.0, lost]
}

#[allow(clippy::unwrap_used)] // Test helper.
fn fit_line(truth: [f64; 3], checks: usize) -> Fitted {
    let plant = line(&truth);
    search(&half_to_double(3), |f| {
        let made = line(f).into_iter().zip(plant).take(checks);
        let checks = made
            .map(|(model, plant)| around(model, 0.01 * plant, &[0.99 * plant, 1.01 * plant]))
            .collect();
        Ok::<_, CalibrateError>(Answer::Checks(checks))
    })
    .unwrap()
}

#[test]
fn a_line_is_found_again_across_a_change_of_its_slowest_station() {
    // The model starts with the second station as the slower one; in the plant it is the first.
    let fitted = fit_line([1.3, 1.0, 1.5], 3);
    assert_eq!(fitted.ended(), Ended::Settled);
    assert!(fitted.score_after() < 0.1, "{}", fitted.score_after());
    assert!((fitted.factors()[0] - 1.3).abs() < 0.01);
    assert!((fitted.factors()[2] - 1.5).abs() < 0.03);
    // The other station is not the slowest any more, so no check knows its time.
    let told_by = fitted.certainty().map(Certainty::told_by).unwrap();
    assert_eq!(told_by[1], None);
    assert_eq!(fitted.not_told(), [1]);
}

#[test]
fn a_factor_that_nothing_depends_on_stays() {
    let fitted = search(&half_to_double(2), |f| {
        let check = around(10.0 * f[0], 0.1, &[11.9, 12.1]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    assert_eq!(fitted.factors()[1].to_bits(), 1.0_f64.to_bits());
    let sure = fitted.certainty().unwrap();
    assert_eq!(sure.told_by(), [Some(0), None]);
    assert_eq!(fitted.not_told(), [1]);
}

#[test]
fn fewer_checks_than_factors_never_tell_all() {
    let fitted = fit_line([1.1, 1.2, 1.0], 2);
    assert_ne!(fitted.not_told(), [0_usize; 0]);
}

/// A fast station beside a slow one: below 1.5 times its time nothing changes any more. Only the
/// parts are measured. The search may end where they still change a little, and the slope there
/// claims more than the checks know; the lower bound, tried, is not ruled out (ADR-0073 §3).
#[test]
fn a_factor_that_stops_mattering_is_not_sure() {
    let parts = |factor: f64| 100.0 - 20.0 * (factor - 1.5).max(0.0);
    let days = [99.0, 99.4, 99.2, 99.3, 99.1];
    let fitted = search(&[Bounds::new(0.5, 4.0).unwrap()], |f| {
        let check = around(parts(1.9 * f[0]), 0.5, &days);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    let (from, to) = fitted.certainty().unwrap().intervals()[0];
    assert!(from <= 0.5 && to < 1.5, "{from} to {to}");
    assert_eq!(fitted.at_bound(), [true]);
    assert_eq!(fitted.certainty().unwrap().stops_mattering(), [0]);
    assert_eq!(fitted.not_told(), [0_usize; 0]);
}

/// As before, but the search ends where the parts still change well beyond the noise: at the lower
/// bound they have changed by more than the half-width, and yet by only a small part of what the
/// slope there would make of such a way. So that bound is not ruled out either.
#[test]
fn a_bound_of_which_little_is_read_is_not_ruled_out() {
    // Flat up to 1, then falling. The plant is at 1.1; a change as far as 0.5 is 0.693 or more.
    let parts = |factor: f64| 100.0 - 20.0 * (factor - 1.0).max(0.0);
    let fitted_to = |parts: &dyn Fn(f64) -> f64| {
        search(&half_to_double(1), |f| {
            let check = around(parts(f[0]), 0.1, &[97.9, 98.1, 98.0, 97.95, 98.05]);
            Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
        })
        .unwrap()
    };
    let flat = fitted_to(&parts);
    let (from, to) = flat.certainty().unwrap().intervals()[0];
    assert!(from <= 0.5 && to < 1.2, "{from} to {to}");
    assert_eq!(flat.certainty().unwrap().stops_mattering(), [0]);
    // The same slope all the way: the bound is ruled out.
    let straight = fitted_to(&|factor| 100.0 - 20.0 * (factor - 1.0));
    let (from, _) = straight.certainty().unwrap().intervals()[0];
    assert!(from > 1.0, "{from}");
    assert_eq!(straight.at_bound(), [false]);
}

/// A check whose two sides never vary has no measure for its gap: the other one decides.
#[test]
fn a_check_without_spread_does_not_steer() {
    let fitted = search(&half_to_double(1), |f| {
        let never = Check::new(&[Some(f[0]); 2], &[Some(0.6); 2])?;
        let varies = around(10.0 * f[0], 0.1, &[11.9, 12.1]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![never, varies]))
    })
    .unwrap();
    assert!((fitted.factors()[0] - 1.2).abs() < 0.01);
    assert_eq!(fitted.certainty().unwrap().told_by(), [Some(1)]);
}

/// A value that few periods tell only roughly is told: the interval is wide, and no more.
#[test]
fn a_rough_value_is_told() {
    let fitted = search(&half_to_double(1), |f| {
        let check = around(8.0 * f[0], 1.0, &[6.0, 11.0, 9.0, 5.0, 10.0, 8.0, 7.0]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    let (from, to) = fitted.certainty().unwrap().intervals()[0];
    assert!(to / from > 1.5, "{from} to {to}");
    assert_eq!(fitted.certainty().unwrap().stops_mattering(), [0_usize; 0]);
    assert_eq!(fitted.not_told(), [0_usize; 0]);
}

/// Two factors that only come as their product are never told apart, wherever the truth lies and
/// whatever the last bit says. The third is told.
#[test]
fn two_factors_that_do_the_same_are_never_told() {
    let mut random = Stream::new(74, StreamKey::new("plants", "truth"));
    let mut between = |low: f64, high: f64| low + (high - low) * random.next_open01();
    let made = |product: f64, other: f64| {
        let (first, second) = (40.0 * product, 42.0 * other);
        let count = 3600.0 / first.max(second);
        [count, count * first / 3600.0, count * second / 3600.0]
    };
    // As rough as a plant's days, and as sharp as a check can be.
    for spread in [0.01, 1e-5] {
        for case in 0..2000 {
            let (product, other) = (between(0.7, 1.5), between(0.7, 1.5));
            let plant = made(product, other);
            let fitted = search(&half_to_double(3), |f| {
                let checks = made(f[0] * f[1], f[2]).into_iter().zip(plant);
                let checks = checks.map(|(model, plant)| {
                    let off = spread * plant;
                    around(model, off, &[plant - off, plant + off])
                });
                Ok::<_, CalibrateError>(Answer::Checks(checks.collect()))
            })
            .unwrap();
            assert_eq!(
                fitted.not_told(),
                [0, 1],
                "case {case}, spread {spread}: {product} and {other}"
            );
        }
    }
}

/// The growth alone: both checks are so sharp that the intervals are narrow, and yet each factor
/// can nearly make up for the other.
#[test]
fn a_growth_above_ten_is_not_told_however_narrow_the_interval() {
    let fitted = search(&half_to_double(2), |f| {
        let together = around(f[0] * f[1], 1e-4, &[0.9999, 1.0001, 1.0]);
        let nearly = around(f[0] * (f[1] + 0.05), 1e-4, &[1.0499, 1.0501, 1.05]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![together, nearly]))
    })
    .unwrap();
    let sure = fitted.certainty().unwrap();
    assert!(
        sure.growth()
            .iter()
            .all(|growth| (20.0..100.0).contains(growth)),
        "{:?}",
        sure.growth()
    );
    let narrow = |(from, to): &(f64, f64)| *from > 0.9 && *to < 1.1;
    assert!(
        sure.intervals().iter().all(narrow),
        "{:?}",
        sure.intervals()
    );
    assert_eq!(fitted.not_told(), [0, 1]);
}

/// The interval alone: no other factor is there, but the days differ so much that the factor may
/// be anything within its bounds.
#[test]
fn an_interval_over_all_of_the_bounds_is_not_told() {
    let fitted = search(&half_to_double(1), |f| {
        let check = around(8.0 * f[0], 0.1, &[2.0, 14.0, 5.0, 18.0, 1.0]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    let growth = fitted.certainty().unwrap().growth()[0];
    assert!((growth - 1.0).abs() < 1e-12, "{growth}");
    assert_eq!(fitted.not_told(), [0]);
}

/// A bound of which more than a quarter of the way is read, but no more than the half-width, is
/// not ruled out: below 0.72 nothing changes, so at 0.5 the equations read 0.267 of 0.693, and
/// the half-width is about 0.375.
#[test]
fn a_bound_within_the_half_width_as_read_is_not_ruled_out() {
    let fitted = search(&half_to_double(1), |f| {
        let check = around(10.0 * f[0].max(0.72), 0.1, &[6.0, 14.0, 10.0, 8.0, 12.0]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    let (from, to) = fitted.certainty().unwrap().intervals()[0];
    assert_eq!(from.to_bits(), 0.5_f64.to_bits());
    assert!((to - 1.455).abs() < 0.01, "{to}");
    assert_eq!(fitted.certainty().unwrap().stops_mattering(), [0]);
}

/// A bound at which the model gives no value is not ruled out.
#[test]
fn a_bound_without_a_value_is_not_ruled_out() {
    let fitted = search(&half_to_double(1), |f| {
        if f[0] < 0.6 {
            return Ok(Answer::NoValue);
        }
        let check = around(10.0 * f[0], 0.1, &[9.9, 10.1, 10.0]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    let (from, to) = fitted.certainty().unwrap().intervals()[0];
    assert!(from.to_bits() == 0.5_f64.to_bits() && to < 1.1, "{to}");
    assert_eq!(fitted.at_bound(), [true]);
    assert_eq!(fitted.not_told(), [0_usize; 0]);
}

/// The check that says most about a factor is the one with the larger slope in its own errors,
/// not the one with the larger number.
#[test]
fn told_by_counts_in_standard_errors() {
    let fitted = search(&half_to_double(1), |f| {
        let vague = around(1000.0 * f[0], 100.0, &[900.0, 1100.0]);
        let sharp = around(f[0], 0.001, &[0.999, 1.001]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![vague, sharp]))
    })
    .unwrap();
    assert_eq!(fitted.certainty().unwrap().told_by(), [Some(1)]);
}

#[test]
fn factors_that_do_not_run_are_a_step_too_far() {
    // Nothing runs beyond 1.25; the best there is, 1.2, lies just before it.
    let mut refused = 0;
    let fitted = search(&half_to_double(1), |f| {
        if f[0] > 1.25 {
            refused += 1;
            return Ok(Answer::NoValue);
        }
        let check = around(10.0 * f[0] * f[0], 0.05, &[14.35, 14.45]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    assert!(refused > 0);
    assert!((fitted.factors()[0] - 1.2).abs() < 0.01);
    assert_eq!(fitted.certainty().unwrap().told_by(), [Some(0)]);
}

#[test]
fn a_factor_without_any_neighbour_that_runs_stays() {
    let fitted = search(&half_to_double(1), |f| {
        if f[0].to_bits() != 1.0_f64.to_bits() {
            return Ok(Answer::NoValue);
        }
        Ok::<_, CalibrateError>(Answer::Checks(vec![around(10.0, 0.1, &[11.9, 12.1])]))
    })
    .unwrap();
    assert_eq!((fitted.factors(), fitted.evaluations()), (&[1.0][..], 3));
    assert_eq!(fitted.certainty().unwrap().told_by(), [None]);
    assert_eq!(fitted.not_told(), [0]);
}

#[test]
fn a_factor_goes_no_farther_than_its_bound_and_the_other_makes_up_for_it() {
    // The product is 2; the first may only reach 1.2.
    let bounds = [
        Bounds::new(0.8, 1.2).unwrap(),
        Bounds::new(0.5, 3.0).unwrap(),
    ];
    let fitted = search(&bounds, |f| {
        let product = around(f[0] * f[1], 0.01, &[1.99, 2.01]);
        let first = around(f[0], 0.01, &[1.49, 1.51]);
        Ok::<_, CalibrateError>(Answer::Checks(vec![product, first]))
    })
    .unwrap();
    assert_eq!(fitted.factors()[0].to_bits(), 1.2_f64.to_bits());
    assert!((fitted.factors()[1] - 2.0 / 1.2).abs() < 0.01);
    assert_eq!(fitted.at_bound(), [true, false]);
}

#[test]
fn a_stop_keeps_the_best_so_far() {
    let truth = [1.3, 1.0, 1.5];
    let whole = fit_line(truth, 3);
    let plant = line(&truth);
    for budget in 1..whole.evaluations() {
        let mut left = budget;
        let fitted = search(&half_to_double(3), |f| {
            if left == 0 {
                return Ok(Answer::Stop);
            }
            left -= 1;
            let made = line(f).into_iter().zip(plant);
            let checks = made.map(|(m, p)| around(m, 0.01 * p, &[0.99 * p, 1.01 * p]));
            Ok::<_, CalibrateError>(Answer::Checks(checks.collect()))
        })
        .unwrap();
        assert_eq!(fitted.ended(), Ended::Stopped);
        assert!(fitted.score_after() <= fitted.score_before());
        // A search that did not end says nothing of how sure it is.
        assert_eq!(
            (fitted.certainty(), fitted.not_told()),
            (None, &[0, 1, 2][..])
        );
    }
}

#[test]
fn an_error_of_the_caller_comes_back() {
    #[derive(Debug, PartialEq)]
    enum Mine {
        Disk,
        Search(CalibrateError),
    }
    impl From<CalibrateError> for Mine {
        fn from(error: CalibrateError) -> Self {
            Self::Search(error)
        }
    }
    let found = search(&half_to_double(1), |_| Err(Mine::Disk));
    assert_eq!(found, Err(Mine::Disk));
    let none = search(&[], |_| Err(Mine::Disk));
    assert_eq!(none, Err(Mine::Search(CalibrateError::NothingToFit)));
}

#[test]
fn answers_have_to_be_alike() {
    let one = around(1.0, 0.1, &[1.0, 2.0]);
    let longer = around(1.0, 0.1, &[1.0, 2.0, 3.0]);
    let answers = |second: Vec<Check>| {
        let mut next = vec![second, vec![one.clone(), one.clone()]];
        search(&half_to_double(1), |_| {
            Ok(Answer::Checks(next.pop().unwrap_or_default()))
        })
    };
    let uneven = |index, found_runs, found_periods| {
        Err(CalibrateError::Uneven {
            index,
            found_runs,
            found_periods,
            checks: 2,
            runs: 2,
            periods: 2,
        })
    };
    assert_eq!(answers(vec![]), Err(CalibrateError::NoChecks));
    assert_eq!(answers(vec![one.clone()]), uneven(1, 0, 0));
    assert_eq!(answers(vec![one.clone(); 3]), uneven(2, 2, 2));
    assert_eq!(answers(vec![one.clone(), longer]), uneven(1, 2, 3));
}

/// The interval of a mean is the one everybody knows: with a constant model, x̄ ± t · s/√p.
#[test]
fn the_interval_by_hand() {
    let measured = [1.01, 0.99, 1.02, 0.98].map(Some);
    let fitted = search(&half_to_double(1), |f| {
        let check = Check::new(&[Some(f[0]), Some(f[0])], &measured)?;
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    let (from, to) = fitted.certainty().unwrap().intervals()[0];
    // s = √(0.001/3), s/√4 = 0.0091287, t(3) = 3.18245: 0.029052. The slope is taken over a
    // tenth, 0.1/log(1.1) = 1.0492, so the logarithm's half-width is 0.027690.
    assert!((from - 0.97269).abs() < 1e-4, "{from}");
    assert!((to - 1.02808).abs() < 1e-4, "{to}");
}

/// What the interval of one factor is with these runs, as far as they are off it, and periods.
#[allow(clippy::unwrap_used)] // Test helper.
fn interval(runs: &[f64], periods: &[Option<f64>]) -> (f64, f64) {
    let fitted = search(&half_to_double(1), |f| {
        let runs: Vec<Option<f64>> = runs.iter().map(|off| Some(f[0] + off)).collect();
        let check = Check::new(&runs, periods)?;
        Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    })
    .unwrap();
    fitted.certainty().unwrap().intervals()[0]
}

#[test]
fn the_interval_by_hand_where_values_are_missing() {
    let close = |(from, to): (f64, f64), half: f64| {
        let (lower, upper) = (libm::exp(-half), libm::exp(half));
        assert!((from - lower).abs() < 1e-4, "{from}, not {lower}");
        assert!((to - upper).abs() < 1e-4, "{to}, not {upper}");
    };
    // The logarithm's half-widths, over the slope 1.0492 as above. Four of five periods: each
    // counts 5/4, so the variance is 0.001 · (5/4)² / (5 · 4), and t(3) = 3.18245.
    let four = [Some(1.01), None, Some(0.99), Some(1.02), Some(0.98)];
    close(interval(&[0.0, 0.0], &four), 0.026_810);
    // One period: it is taken to vary as the runs do, s² = 0.0008. With the runs' s²/2 that is
    // 0.0012, and t(1) = 12.7062.
    close(interval(&[-0.02, 0.02], &[Some(1.0)]), 0.419_52);
    // One run, which varies as the periods do, s² = 0.001/3: s² + s²/4, and t(3).
    let periods = [1.01, 0.99, 1.02, 0.98].map(Some);
    close(interval(&[0.0], &periods), 0.061_915);
}

/// A factor is as sure as the periods in which its own check has a value allow, however many the
/// other checks have: t(2) = 4.3027 for three, and not t(9).
#[test]
fn a_factor_counts_the_periods_of_its_own_check() {
    let seldom: Vec<Option<f64>> = [1.02, 0.98, 1.0]
        .map(Some)
        .into_iter()
        .chain([None; 7])
        .collect();
    let daily = [Some(1.02), Some(0.98)].repeat(5);
    let fitted = search(&half_to_double(2), |f| {
        let checks = vec![
            Check::new(&[Some(f[0]); 2], &seldom)?,
            Check::new(&[Some(f[1]); 2], &daily)?,
        ];
        Ok::<_, CalibrateError>(Answer::Checks(checks))
    })
    .unwrap();
    let half = |i: usize| {
        let (from, to) = fitted.certainty().unwrap().intervals()[i];
        libm::log(to / from) / 2.0
    };
    let error = |i: usize| fitted.certainty().unwrap().covariance()[i][i].sqrt();
    assert!((half(0) / error(0) - 4.3027).abs() < 1e-3);
    assert!((half(1) / error(1) - 2.2622).abs() < 1e-3);
}

/// The same factors, to the last bit, on every platform (design principle 3). They change only
/// with an intended change of the search.
#[test]
fn a_search_gives_the_same_bits_everywhere() {
    let fitted = fit_line([1.23, 0.91, 1.37], 3);
    let bits = |values: &[f64]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let (from, to) = fitted.certainty().unwrap().intervals()[0];
    assert_eq!(
        bits(fitted.factors()),
        [
            4_608_218_258_001_735_237,
            4_607_428_147_399_030_569,
            4_608_848_784_751_782_110
        ]
    );
    assert_eq!(
        bits(&[fitted.score_after(), from, to]),
        [
            4_553_386_157_765_228_601,
            4_602_678_819_172_646_912,
            4_609_532_749_397_410_417
        ]
    );
    assert_eq!(fitted.evaluations(), 21);
}

/// 1,000 plants of 10 periods, each with two checks that vary together: the 95 % intervals hold
/// the true factors in 93 to 97 % of them (spec §6). Seeds fixed when the test was written.
#[test]
fn intervals_hold_the_truth_as_often_as_they_say() {
    let mut random = Stream::new(73, StreamKey::new("plants", "noise"));
    let mut held = [0; 2];
    for _ in 0..1000 {
        let days: Vec<(f64, f64)> = (0..10)
            .map(|_| {
                let shared = random.next_standard_normal();
                (shared, 0.6 * shared + 0.8 * random.next_standard_normal())
            })
            .collect();
        let first: Vec<f64> = days.iter().map(|d| 1.1 * 0.95 + 0.02 * d.0).collect();
        let second: Vec<f64> = days.iter().map(|d| 0.95 + 0.02 * d.1).collect();
        let fitted = search(&half_to_double(2), |f| {
            let checks = vec![
                around(f[0] * f[1], 1e-6, &first),
                around(f[1], 1e-6, &second),
            ];
            Ok::<_, CalibrateError>(Answer::Checks(checks))
        })
        .unwrap();
        let intervals = fitted.certainty().unwrap().intervals();
        for (i, truth) in [1.1, 0.95].into_iter().enumerate() {
            held[i] += i32::from(intervals[i].0 <= truth && truth <= intervals[i].1);
        }
    }
    println!("held the truth: {held:?} of 1000");
    assert!(
        held.iter().all(|held| (930..=970).contains(held)),
        "{held:?}"
    );
}

/// The truth of the third factor is out of reach, and the other two creep along the line on which
/// both stations are equally slow. The search gives up after its most rounds, and then no factor
/// counts as told.
#[test]
fn a_search_that_creeps_ends_and_tells_nothing() {
    let truth = [
        1.386_528_896_280_022_8,
        0.449_542_095_122_565_43,
        2.072_022_556_842_934_5,
    ];
    let fitted = fit_line(truth, 3);
    assert_eq!(fitted.ended(), Ended::Stopped);
    assert!(fitted.evaluations() < 300, "{}", fitted.evaluations());
    assert!(fitted.score_after() < fitted.score_before());
    assert_eq!(fitted.certainty(), None);
    assert_eq!(fitted.not_told(), [0, 1, 2]);
}

proptest! {
    /// Wherever the truth lies, the search ends within the bounds, no worse than it began, and
    /// gives the same again.
    #[test]
    fn a_search_never_makes_it_worse_and_repeats_itself(
        truth in prop::array::uniform3(0.4_f64..2.5),
        checks in 1_usize..=3,
    ) {
        let fitted = fit_line(truth, checks);
        prop_assert!(fitted.score_after() <= fitted.score_before());
        prop_assert!(fitted.factors().iter().all(|f| (0.5..=2.0).contains(f)));
        let inside = |((from, to), f): (&(f64, f64), &f64)| from <= f && f <= to;
        prop_assert!(fitted.not_told().len() >= 3 - checks);
        // About one in ten thousand has too many rounds; see the test above.
        prop_assert_eq!(fitted.certainty().is_none(), fitted.ended() == Ended::Stopped);
        if let Some(sure) = fitted.certainty() {
            prop_assert!(sure.intervals().iter().zip(fitted.factors()).all(inside));
        }
        prop_assert_eq!(&fitted, &fit_line(truth, checks));
    }
}
