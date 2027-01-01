//! Many times of one plant against many runs of a model, judged together (ADR-0036 §7):
//! when each order of a list was finished.
//!
//! Each order happens once, so the plant gives one value of it. The times of a run hang
//! together, and they are far from normal: an order that just misses the end of a shift
//! is finished the next morning. A t interval for each, corrected by Bonferroni, then says
//! "differs" of a right model in 11 to 17 % of the lists, where 5 % is stated. So the runs
//! themselves say how far a list strays:
//!
//! 1. Each run is held against the others: for every order, its distance from the mean of
//!    the other runs, over their standard deviation × √(1 + 1/(n − 1)). The run's score is
//!    the largest over its orders.
//! 2. The factor q is the ⌈(1 − α)(n + 1)⌉-th smallest score. If the plant is like one more
//!    run of the model, its score is above q with a probability close to α. It is not
//!    exactly α: a run is scored against n − 1 others, the plant against n.
//! 3. The half-width of an order is q · s · √(1 + 1/n), from its own n values.
//!
//! The list must hold every order that is asked for, also those that the plant has no time
//! of: which orders a run finishes is part of how it strays.
//!
//! With fewer than 1/α − 1 runs there is no such score, and nothing is judged.

use crate::judge::{GapInterval, Judgement, Method};
use crate::{ConfidenceLevel, StatsError, Summary};

/// The factor q of a list of values that one run gives together.
///
/// ```
/// use taktsim_stats::{ConfidenceLevel, JointFactor, Verdict};
///
/// // 19 runs, the fewest at 95 %, of a list of two orders, in hours.
/// let first: Vec<Option<f64>> = (0..19).map(|i| Some(4.0 + 0.1 * f64::from(i % 5))).collect();
/// let second: Vec<Option<f64>> = (0..19).map(|i| Some(9.0 + 0.1 * f64::from(i % 7))).collect();
/// let level = ConfidenceLevel::from_alpha(0.05)?;
/// let joint = JointFactor::of(&[&first, &second], level)?.ok_or("enough runs")?;
/// assert!(joint.factor() > 1.0);
///
/// let runs: Vec<f64> = first.iter().flatten().copied().collect();
/// assert_eq!(joint.judge(&runs, 6.0, 0.5)?.verdict(), Verdict::Differs);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointFactor {
    factor: f64,
    level: ConfidenceLevel,
}

impl JointFactor {
    /// The fewest runs that can judge a list at `level`: 1/α − 1, rounded up.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, JointFactor};
    ///
    /// assert_eq!(JointFactor::fewest_runs(ConfidenceLevel::DEFAULT), 19);
    /// assert_eq!(JointFactor::fewest_runs(ConfidenceLevel::DEFAULT.bonferroni(6)?), 119);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn fewest_runs(level: ConfidenceLevel) -> usize {
        // Less a hair, so that 1/0.05 is 20 whatever its last bit.
        let runs = (1.0 / level.alpha() - 1.0 - ROUNDING).ceil().max(1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // At least 1; beyond `usize`, the largest, which no list of runs reaches.
        let runs = runs as usize;
        runs
    }

    /// The factor at `level` of `list`: for each value asked for, what each run gave, in
    /// one order of the runs, `None` where a run has none. A run that has no value at all
    /// does not count.
    ///
    /// `None` with fewer than [`fewest_runs`](Self::fewest_runs), or when too many runs
    /// stand alone: a value that only one run varies in has no spread among the others.
    ///
    /// # Errors
    ///
    /// [`StatsError::NotFinite`] for a value that is not finite.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, JointFactor};
    ///
    /// let few = [Some(1.0), Some(2.0), Some(3.0)];
    /// assert_eq!(JointFactor::of(&[&few], ConfidenceLevel::DEFAULT)?, None);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    pub fn of(list: &[&[Option<f64>]], level: ConfidenceLevel) -> Result<Option<Self>, StatsError> {
        let runs = list.iter().map(|values| values.len()).max().unwrap_or(0);
        let mut scores: Vec<Option<f64>> = vec![None; runs];
        for values in list {
            let defined: Vec<f64> = values.iter().flatten().copied().collect();
            let whole = Summary::from_values(&defined)?;
            for (score, value) in scores.iter_mut().zip(*values) {
                if let Some(value) = *value {
                    let distance = from_the_others(&defined, &whole, value)?;
                    *score = Some(score.map_or(distance, |score| score.max(distance)));
                }
            }
        }
        let mut scores: Vec<f64> = scores.into_iter().flatten().collect();
        if scores.len() < Self::fewest_runs(level) {
            return Ok(None);
        }
        scores.sort_by(f64::total_cmp);
        let rank = ((1.0 - level.alpha()) * (count(scores.len()) + 1.0) - ROUNDING).ceil();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // Between 1 and the number of scores.
        let rank = (rank.max(1.0) as usize).min(scores.len());
        let factor = scores.get(rank - 1).copied();
        Ok(factor
            .filter(|factor| factor.is_finite())
            .map(|factor| Self { factor, level }))
    }

    /// q, which takes the place of the t quantile.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, JointFactor};
    ///
    /// let runs: Vec<Option<f64>> = (0..40).map(|i| Some(f64::from(i % 10))).collect();
    /// let joint = JointFactor::of(&[&runs], ConfidenceLevel::DEFAULT)?;
    /// // The runs at 0 and at 9 are furthest from the others.
    /// assert!(joint.is_some_and(|joint| (1.5..1.7).contains(&joint.factor())));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn factor(&self) -> f64 {
        self.factor
    }

    /// Judges one value of the list: what the runs gave, without those that have none,
    /// against the plant's one value.
    ///
    /// # Errors
    ///
    /// [`StatsError::NotFinite`] for a value that is not finite,
    /// [`StatsError::InvalidThreshold`] for a threshold below 0 or not finite, and the
    /// error of [`Summary`] for fewer than two runs.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, JointFactor, Method, Verdict};
    ///
    /// let runs: Vec<f64> = (0..40).map(|i| f64::from(i % 10)).collect();
    /// let list: Vec<Option<f64>> = runs.iter().copied().map(Some).collect();
    /// let joint = JointFactor::of(&[&list], ConfidenceLevel::DEFAULT)?.ok_or("enough")?;
    /// let judged = joint.judge(&runs, 5.0, 10.0)?;
    /// assert_eq!(judged.verdict(), Verdict::Agrees { shown_within_threshold: true });
    /// assert_eq!(judged.interval().map(|i| i.method()), Some(Method::PredictionJoint));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn judge(
        &self,
        runs: &[f64],
        measured: f64,
        threshold: f64,
    ) -> Result<Judgement, StatsError> {
        if !threshold.is_finite() || threshold < 0.0 {
            return Err(StatsError::InvalidThreshold { found: threshold });
        }
        let measured = Summary::from_values(&[measured])?.mean();
        let summary = Summary::from_values(runs)?;
        let Some(spread) = summary.std_dev().filter(|s| *s > 0.0) else {
            return Err(StatsError::Zero {
                parameter: "the spread of the runs",
                example: "two runs with different values",
            });
        };
        let n = count(runs.len());
        let interval = GapInterval::with_factor(
            Method::PredictionJoint,
            spread * (1.0 + 1.0 / n).sqrt(),
            summary.count().saturating_sub(1),
            self.level,
            self.factor,
        );
        Ok(Judgement::of(
            summary.mean(),
            measured,
            Ok(interval),
            threshold,
        ))
    }
}

/// What rounding may add to a count of runs, far below one run.
const ROUNDING: f64 = 1e-9;

/// The share of the squares that `value` must leave to the others for their spread to be
/// read by subtraction; below it, it is worked out anew.
const LEFT_TO_THE_OTHERS: f64 = 1e-6;

/// How far `value`, one of `all`, lies from the mean of the others, in their standard
/// deviations × √(1 + 1/(n − 1)): infinite where the others do not vary and it is not
/// what they are, and with fewer than two others.
fn from_the_others(all: &[f64], whole: &Summary, value: f64) -> Result<f64, StatsError> {
    let n = count(all.len());
    let (Some(mean), Some(variance)) = (whole.mean(), whole.variance()) else {
        return Ok(f64::INFINITY);
    };
    if n < 3.0 {
        return Ok(f64::INFINITY);
    }
    // Without one value: the mean moves by d/(n − 1), the squares fall by d²·n/(n − 1).
    let d = value - mean;
    let squares = variance * (n - 1.0);
    let mut distance = d.abs() * n / (n - 1.0);
    let mut left = squares - d * d * n / (n - 1.0);
    if left <= squares * LEFT_TO_THE_OTHERS {
        let mut others = all.to_vec();
        if let Some(at) = others.iter().position(|v| v.to_bits() == value.to_bits()) {
            others.swap_remove(at);
        }
        // All the same: no spread, and no rounding error in their mean either.
        if let Some(&first) = others.first()
            && others.iter().all(|v| v.to_bits() == first.to_bits())
        {
            let same = value.to_bits() == first.to_bits();
            return Ok(if same { 0.0 } else { f64::INFINITY });
        }
        let others = Summary::from_values(&others)?;
        distance = (value - others.mean().unwrap_or(mean)).abs();
        left = others.variance().unwrap_or(0.0) * (n - 2.0);
    }
    let error = (left / (n - 2.0) * (1.0 + 1.0 / (n - 1.0))).sqrt();
    Ok(if error > 0.0 {
        distance / error
    } else {
        f64::INFINITY
    })
}

/// A count as a number. Counts here are runs, far below 2⁵³.
#[allow(clippy::cast_precision_loss)] // Below 2⁵³, so exact.
fn count(n: usize) -> f64 {
    n as f64
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::JointFactor;
    use crate::{ConfidenceLevel, StatsError};

    fn listed(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    /// 2, 4, 6 and 20 at 75 %, whose fewest runs are 3: the third of four scores, rank
    /// ⌈0.75 × 5⌉ = 4, is that of 20 against 2, 4 and 6: 16 / (2 √(4/3)) = 6.928….
    #[test]
    fn the_factor_of_four_runs_by_hand() {
        let level = ConfidenceLevel::new(0.75).unwrap();
        assert_eq!(JointFactor::fewest_runs(level), 3);
        let runs = listed(&[2.0, 4.0, 6.0, 20.0]);
        let joint = JointFactor::of(&[&runs], level).unwrap().unwrap();
        assert!(
            (joint.factor() - 48.0_f64.sqrt()).abs() < 1e-12,
            "{joint:?}"
        );
    }

    /// A run that alone differs has no spread among the others; while such runs are few
    /// enough the factor passes them over, and otherwise there is none.
    #[test]
    fn runs_that_stand_alone_need_company() {
        let level = ConfidenceLevel::DEFAULT;
        let alone = |n: usize| {
            let mut runs = vec![1.0; n];
            runs[0] = 50_000.0;
            listed(&runs)
        };
        let steady: Vec<f64> = (0..20).map(|i| f64::from(i % 4)).collect();
        // Of 20 runs, rank 20 is the one that stands alone.
        let of = |list: &[&[Option<f64>]]| JointFactor::of(list, level).unwrap();
        assert_eq!(of(&[&alone(20), &listed(&steady)]), None);
        // Of 40, rank 39 is not.
        let steady: Vec<f64> = (0..40).map(|i| f64::from(i % 4)).collect();
        assert!(of(&[&alone(40), &listed(&steady)]).is_some());
    }

    /// An outlier large enough to drown the spread of the others in rounding is worked out
    /// from the others themselves.
    #[test]
    fn a_far_run_is_held_against_the_others_as_they_are() {
        let level = ConfidenceLevel::new(0.75).unwrap();
        let runs = listed(&[1.0, 2.0, 3.0, 1e9]);
        let joint = JointFactor::of(&[&runs], level).unwrap().unwrap();
        let by_hand = (1e9 - 2.0) / (4.0_f64 / 3.0).sqrt();
        assert!((joint.factor() / by_hand - 1.0).abs() < 1e-12, "{joint:?}");
    }

    #[test]
    fn runs_without_a_value_do_not_count() {
        let mut runs = listed(&(0..19).map(f64::from).collect::<Vec<_>>());
        let of = |runs: &[Option<f64>]| JointFactor::of(&[runs], ConfidenceLevel::DEFAULT).unwrap();
        let whole = of(&runs);
        assert!(whole.is_some());
        runs.push(None);
        assert_eq!(of(&runs), whole);
        runs[0] = None;
        assert_eq!(of(&runs), None);
        assert_eq!(of(&[Some(1.0), Some(2.0)]), None);
        // An order that only two runs finish has one other to stand against.
        let mut rare = vec![None; 19];
        (rare[3], rare[4]) = (Some(1.0), Some(2.0));
        assert_eq!(of(&rare), None);
    }

    #[test]
    fn what_cannot_be_judged_is_an_error() {
        let level = ConfidenceLevel::DEFAULT;
        let bad = vec![Some(f64::NAN); 20];
        assert!(matches!(
            JointFactor::of(&[&bad], level),
            Err(StatsError::NotFinite { .. })
        ));
        let runs = listed(&(0..20).map(f64::from).collect::<Vec<_>>());
        let joint = JointFactor::of(&[&runs], level).unwrap().unwrap();
        assert!(matches!(
            joint.judge(&[1.0, 2.0], 1.0, -1.0),
            Err(StatsError::InvalidThreshold { .. })
        ));
        assert!(matches!(
            joint.judge(&[1.0, 1.0], 1.0, 0.0),
            Err(StatsError::Zero { .. })
        ));
        assert!(joint.judge(&[1.0, 2.0], f64::INFINITY, 0.0).is_err());
    }

    proptest! {
        /// The factor does not depend on the unit, the zero or the order of the runs, and a
        /// longer list strays no less.
        #[test]
        fn the_factor_has_no_unit(
            first in proptest::collection::vec(0.0..1e5_f64, 25),
            second in proptest::collection::vec(0.0..1e5_f64, 25),
        ) {
            let level = ConfidenceLevel::DEFAULT;
            let of = |list: &[&[Option<f64>]]| {
                JointFactor::of(list, level).unwrap().map(|j| j.factor())
            };
            let (a, b) = (listed(&first), listed(&second));
            let both = of(&[&a, &b]).unwrap();
            prop_assert!(both >= of(&[&a]).unwrap());
            let hours: Vec<f64> = first.iter().map(|v| v / 3600.0 + 7.0).collect();
            let scaled = of(&[&listed(&hours), &b]).unwrap();
            prop_assert!((scaled / both - 1.0).abs() < 1e-6, "{scaled} {both}");
            let back = |v: &[Option<f64>]| v.iter().rev().copied().collect::<Vec<_>>();
            let turned = of(&[&back(&a), &back(&b)]).unwrap();
            prop_assert!((turned / both - 1.0).abs() < 1e-9);
        }
    }
}
