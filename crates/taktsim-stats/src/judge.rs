//! The rule behind "agrees" and "differs" (ADR-0036 §7): a simulated value against a
//! measured one, with a declared threshold, at an error rate corrected for the number of
//! values judged.
//!
//! The gap is D = x̄ − ȳ, simulated minus measured. Its standard error combines both
//! sides: Welch's when both have two or more values, a prediction interval when one side
//! has a single value, the measured side alone when the model draws nothing. The
//! half-width is h = t(df, 1 − α/2k) × the standard error, Bonferroni over the k values
//! judged. A value **differs** when the whole interval lies beyond the threshold T,
//! |D| > T + h; otherwise it **agrees**, and is *shown within* its threshold when the
//! whole interval lies inside, |D| + h ≤ T.
//!
//! ```
//! use taktsim_stats::{Basis, Method, Probability, Side, Verdict, judge};
//!
//! // Ten replications against five measured shifts, threshold 0: the gap is far
//! // beyond what chance explains.
//! let simulated = [618.0, 625.0, 611.0, 630.0, 622.0, 615.0, 619.0, 627.0, 612.0, 621.0];
//! let measured = [590.0, 596.0, 588.0, 601.0, 593.0];
//! let alpha = Probability::new(0.05)?;
//! let judgement = judge(Side::Values(&simulated), Side::Values(&measured), 0.0, alpha, 1)?;
//! assert_eq!(judgement.verdict(), Verdict::Differs);
//! let interval = judgement.interval().unwrap();
//! assert_eq!(interval.method(), Method::Welch);
//! assert!(judgement.gap() > interval.half_width());
//!
//! // The same data with a threshold of 40 parts: the model is shown within it.
//! let judgement = judge(Side::Values(&simulated), Side::Values(&measured), 40.0, alpha, 1)?;
//! assert_eq!(judgement.verdict(), Verdict::Agrees { shown_within_threshold: true });
//! assert!(matches!(
//!     taktsim_stats::basis(Side::Values(&simulated), Side::Values(&measured)),
//!     Basis::Interval(_)
//! ));
//! # Ok::<(), taktsim_stats::StatsError>(())
//! ```

use crate::over_shifts::ShiftSpread;
use crate::{ConfidenceLevel, Probability, StatsError, StudentT, Summary};

/// One side of a comparison: its values, or one exact value with no spread (a model
/// that draws nothing, ADR-0024 §4).
///
/// ```
/// use taktsim_stats::Side;
///
/// let replications = [0.21, 0.24, 0.19];
/// assert!(matches!(Side::Values(&replications), Side::Values(v) if v.len() == 3));
/// assert!(matches!(Side::Exact(0.5), Side::Exact(_)));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side<'a> {
    /// One value per replication or per measured period.
    Values(&'a [f64]),
    /// An exact value: the model draws nothing, so every replication gives it.
    Exact(f64),
}

impl Side<'_> {
    /// The mean, if there is a value.
    fn mean(self, summary: Option<&Summary>) -> Option<f64> {
        match self {
            Self::Values(_) => summary.and_then(Summary::mean),
            Self::Exact(value) => Some(value),
        }
    }

    /// Whether every value is `value`.
    fn all_equal_to(self, value: f64) -> bool {
        match self {
            #[allow(clippy::float_cmp)] // The same number, exactly: no tolerance (ADR-0036 §7).
            Self::Values(values) => values.iter().all(|v| *v == value),
            #[allow(clippy::float_cmp)] // The same number, exactly.
            Self::Exact(exact) => exact == value,
        }
    }

    /// The first value, if any.
    fn first(self) -> Option<f64> {
        match self {
            Self::Values(values) => values.first().copied(),
            Self::Exact(value) => Some(value),
        }
    }
}

/// How the gap's interval is formed (ADR-0036 §7, `gap.method`).
///
/// ```
/// use taktsim_stats::Method;
///
/// assert_eq!(Method::Welch.as_str(), "welch");
/// assert_eq!(Method::MeasuredOnly.as_str(), "measured_only");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// Both sides have two or more values: `√(s_x²/n + s_y²/p)`, Welch–Satterthwaite's
    /// degrees of freedom rounded down.
    Welch,
    /// One measured value against two or more simulated: `s_x · √(1 + 1/n)`, n − 1.
    PredictionFromSimulated,
    /// One simulated value against two or more measured: `s_y · √(1 + 1/p)`, p − 1.
    PredictionFromMeasured,
    /// An exact simulated value against two or more measured: `s_y / √p`, p − 1.
    MeasuredOnly,
    /// Two or more simulated values against an exact measured one: `s_x / √n`, n − 1.
    /// `compare` never measures an exact value; this keeps the rule symmetric.
    SimulatedOnly,
    /// Over two or more calendar shifts (ADR-0042 §2): the replications' means against
    /// the plant's mean, `√((1 + 1/n) s_x̄² + c)` with c the plant's spread beyond the
    /// model's, Satterthwaite's degrees of freedom, at least columns − 1 (ADR-0043). See
    /// [`judge_over_shifts`].
    ///
    /// [`judge_over_shifts`]: crate::judge_over_shifts
    PredictionBothSpreads,
    /// One measured value of each order of a list, all judged together: `s_x · √(1 + 1/n)`
    /// times a factor read from the runs in place of the t quantile. See [`JointFactor`].
    ///
    /// [`JointFactor`]: crate::JointFactor
    PredictionJoint,
}

impl Method {
    /// The word in the comparison document.
    ///
    /// ```
    /// use taktsim_stats::Method;
    ///
    /// assert_eq!(Method::PredictionFromSimulated.as_str(), "prediction_from_simulated");
    /// assert_eq!(Method::PredictionBothSpreads.as_str(), "prediction_both_spreads");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Welch => "welch",
            Self::PredictionFromSimulated => "prediction_from_simulated",
            Self::PredictionFromMeasured => "prediction_from_measured",
            Self::MeasuredOnly => "measured_only",
            Self::SimulatedOnly => "simulated_only",
            Self::PredictionBothSpreads => "prediction_both_spreads",
            Self::PredictionJoint => "prediction_joint",
        }
    }
}

/// Why no interval exists for a gap (ADR-0036 §7): the value is not judged, and the
/// comparison does not pass.
///
/// ```
/// use taktsim_stats::NotJudged;
///
/// assert_eq!(NotJudged::NoSpread.as_str(), "no_spread");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotJudged {
    /// Neither side has two values with a spread, or the standard error is zero, which
    /// would read as certainty.
    NoSpread,
    /// The simulated side has no value.
    NoSimulatedValue,
    /// The measured side has no value.
    NoMeasuredValue,
}

impl NotJudged {
    /// The reason's word.
    ///
    /// ```
    /// use taktsim_stats::NotJudged;
    ///
    /// assert_eq!(NotJudged::NoMeasuredValue.as_str(), "no_measured_value");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoSpread => "no_spread",
            Self::NoSimulatedValue => "no_simulated_value",
            Self::NoMeasuredValue => "no_measured_value",
        }
    }
}

/// What a gap can be judged on, before the level is known: an interval by one of the
/// methods, the same number everywhere, or nothing. The values with an interval are the
/// k of the Bonferroni correction.
///
/// ```
/// use taktsim_stats::{Basis, Method, NotJudged, Side, basis};
///
/// assert_eq!(basis(Side::Exact(2.0), Side::Values(&[2.0, 2.0])), Basis::SameEverywhere);
/// assert_eq!(basis(Side::Values(&[1.0]), Side::Values(&[1.5])), Basis::NotJudged(NotJudged::NoSpread));
/// assert_eq!(
///     basis(Side::Values(&[1.0, 1.2]), Side::Values(&[1.5])),
///     Basis::Interval(Method::PredictionFromSimulated)
/// );
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// An interval exists, formed by this method.
    Interval(Method),
    /// Every simulated and every measured value is the same number: the value agrees
    /// with no interval, and is not counted in k.
    SameEverywhere,
    /// No interval exists.
    NotJudged(NotJudged),
}

/// The basis of a gap between `simulated` and `measured`.
///
/// ```
/// use taktsim_stats::{Basis, Method, Side, basis};
///
/// let b = basis(Side::Exact(0.25), Side::Values(&[0.2, 0.3, 0.25]));
/// assert_eq!(b, Basis::Interval(Method::MeasuredOnly));
/// ```
#[must_use]
pub fn basis(simulated: Side<'_>, measured: Side<'_>) -> Basis {
    match spread(simulated, measured) {
        Ok(Formed::Interval { method, .. }) => Basis::Interval(method),
        Ok(Formed::SameEverywhere) => Basis::SameEverywhere,
        Err(reason) => Basis::NotJudged(reason),
    }
}

/// The gap's interval (ADR-0036 §7, `gap`).
///
/// ```
/// use taktsim_stats::{Method, Probability, Side, judge};
///
/// let j = judge(Side::Values(&[1.0, 2.0, 3.0]), Side::Values(&[2.0, 4.0]), 0.0, Probability::new(0.05)?, 2)?;
/// let i = j.interval().unwrap();
/// assert_eq!(i.method(), Method::Welch);
/// assert_eq!(i.level().level(), 0.975);
/// assert!(i.half_width() > 0.0 && i.standard_error() > 0.0);
/// assert!(i.degrees_of_freedom() >= 1);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GapInterval {
    method: Method,
    standard_error: f64,
    degrees_of_freedom: u32,
    level: ConfidenceLevel,
    half_width: f64,
}

impl GapInterval {
    /// The interval of `method` with this standard error and degrees of freedom, at
    /// `level`: its half-width is t(ν, 1 − α/2) times the standard error.
    pub(crate) fn new(
        method: Method,
        standard_error: f64,
        degrees_of_freedom: u32,
        level: ConfidenceLevel,
    ) -> Result<Self, StatsError> {
        let t = StudentT::new(degrees_of_freedom)?.critical_value(level);
        Ok(Self::with_factor(
            method,
            standard_error,
            degrees_of_freedom,
            level,
            t,
        ))
    }

    /// The interval whose half-width is `factor` times the standard error.
    pub(crate) fn with_factor(
        method: Method,
        standard_error: f64,
        degrees_of_freedom: u32,
        level: ConfidenceLevel,
        factor: f64,
    ) -> Self {
        Self {
            method,
            standard_error,
            degrees_of_freedom,
            level,
            half_width: factor * standard_error,
        }
    }

    /// How the interval is formed.
    ///
    /// ```
    /// use taktsim_stats::{Method, Probability, Side, judge};
    ///
    /// let j = judge(Side::Exact(1.0), Side::Values(&[1.0, 2.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.interval().map(|i| i.method()), Some(Method::MeasuredOnly));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn method(&self) -> Method {
        self.method
    }

    /// The standard error of the gap.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// // s_y = 1, p = 2: s_y / √p.
    /// let j = judge(Side::Exact(1.0), Side::Values(&[1.0, 2.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// let se = j.interval().map(|i| i.standard_error()).unwrap();
    /// assert!((se - 0.5).abs() < 1e-15);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn standard_error(&self) -> f64 {
        self.standard_error
    }

    /// The whole degrees of freedom of the t quantile; of [`Method::PredictionJoint`],
    /// which has no t quantile, those of the spread.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Exact(1.0), Side::Values(&[1.0, 2.0, 4.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.interval().map(|i| i.degrees_of_freedom()), Some(2));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn degrees_of_freedom(&self) -> u32 {
        self.degrees_of_freedom
    }

    /// The level of the interval, 1 − α/k.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Exact(1.0), Side::Values(&[1.0, 2.0]), 0.0, Probability::new(0.05)?, 8)?;
    /// assert_eq!(j.interval().map(|i| i.level().alpha()), Some(0.00625));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn level(&self) -> ConfidenceLevel {
        self.level
    }

    /// The half-width h.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Exact(1.0), Side::Values(&[1.0, 2.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// // t(1, 0.975) = 12.706… times 0.5.
    /// let h = j.interval().map(|i| i.half_width()).unwrap();
    /// assert!((h - 6.353_102).abs() < 1e-6);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn half_width(&self) -> f64 {
        self.half_width
    }
}

/// A value's verdict (ADR-0036 §7).
///
/// ```
/// use taktsim_stats::Verdict;
///
/// assert_eq!(Verdict::Differs.as_str(), "differs");
/// assert_eq!(Verdict::Agrees { shown_within_threshold: true }.as_str(), "agrees");
/// assert_eq!(Verdict::Agrees { shown_within_threshold: false }.as_str(), "cannot_tell_yet");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Chance and the threshold together explain the gap. `shown_within_threshold`:
    /// the whole interval lies inside the threshold.
    Agrees {
        /// |D| + h ≤ T.
        shown_within_threshold: bool,
    },
    /// The whole interval lies beyond the threshold: |D| > T + h.
    Differs,
    /// No interval exists.
    NotJudged(NotJudged),
}

impl Verdict {
    /// The verdict's word in the comparison document: `agrees` only when it is shown
    /// (ADR-0052 §2).
    ///
    /// ```
    /// use taktsim_stats::{NotJudged, Verdict};
    ///
    /// assert_eq!(Verdict::NotJudged(NotJudged::NoSpread).as_str(), "not_judged");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agrees {
                shown_within_threshold: true,
            } => "agrees",
            Self::Agrees {
                shown_within_threshold: false,
            } => "cannot_tell_yet",
            Self::Differs => "differs",
            Self::NotJudged(_) => "not_judged",
        }
    }
}

/// The judgement of one value: the gap, its interval if one exists, and the verdict.
///
/// ```
/// use taktsim_stats::{NotJudged, Probability, Side, Verdict, judge};
///
/// let j = judge(Side::Values(&[3.0]), Side::Values(&[2.0]), 0.5, Probability::new(0.05)?, 1)?;
/// assert_eq!(j.verdict(), Verdict::NotJudged(NotJudged::NoSpread));
/// assert_eq!(j.gap(), 1.0);
/// assert_eq!(j.interval(), None);
/// assert_eq!(j.differs_beyond(), None);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Judgement {
    simulated: Option<f64>,
    measured: Option<f64>,
    interval: Option<GapInterval>,
    threshold: f64,
    verdict: Verdict,
    spread: Option<ShiftSpread>,
}

impl Judgement {
    /// The judgement of x̄ against ȳ with `interval`, or with `reason` when there is
    /// none (`None`: the same number everywhere, which agrees).
    pub(crate) fn of(
        simulated: Option<f64>,
        measured: Option<f64>,
        interval: Result<GapInterval, Option<NotJudged>>,
        threshold: f64,
    ) -> Self {
        let (interval, verdict) = match interval {
            Err(Some(reason)) => (None, Verdict::NotJudged(reason)),
            Err(None) => (
                None,
                Verdict::Agrees {
                    shown_within_threshold: true,
                },
            ),
            Ok(interval) => {
                let gap = match (simulated, measured) {
                    (Some(x), Some(y)) => (x - y).abs(),
                    _ => 0.0,
                };
                let verdict = if gap > threshold + interval.half_width {
                    Verdict::Differs
                } else {
                    Verdict::Agrees {
                        shown_within_threshold: gap + interval.half_width <= threshold,
                    }
                };
                (Some(interval), verdict)
            }
        };
        Self {
            simulated,
            measured,
            interval,
            threshold,
            verdict,
            spread: None,
        }
    }

    /// The same judgement with the spreads over shifts attached.
    pub(crate) const fn with_spread(mut self, spread: Option<ShiftSpread>) -> Self {
        self.spread = spread;
        self
    }

    /// The simulated mean, x̄, if the simulated side has a value.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Values(&[1.0, 3.0]), Side::Values(&[2.0, 2.5]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.simulated(), Some(2.0));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn simulated(&self) -> Option<f64> {
        self.simulated
    }

    /// The measured mean, ȳ, if the measured side has a value.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Values(&[1.0, 3.0]), Side::Values(&[2.0, 2.5]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.measured(), Some(2.25));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn measured(&self) -> Option<f64> {
        self.measured
    }

    /// The gap D = x̄ − ȳ, or 0 when a side has no value.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Values(&[1.0, 3.0]), Side::Values(&[2.0, 2.5]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.gap(), -0.25);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn gap(&self) -> f64 {
        match (self.simulated, self.measured) {
            (Some(x), Some(y)) => x - y,
            _ => 0.0,
        }
    }

    /// The score: how large the gap is, in standard errors of both sides together. Unlike a
    /// verdict it is one measure for values of any unit, whatever their thresholds and
    /// however many are judged. About 1 is what chance alone makes of a right model. 0 when
    /// both sides are the same number everywhere; `None` when the value is not judged. Always a
    /// finite number: one too large for an `f64` is `f64::MAX`.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// // The gap is 1.5 − 3 and the standard error s_y / √p = √0.5 / √2 = 0.5.
    /// let j = judge(Side::Exact(1.5), Side::Values(&[2.5, 3.5]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert!((j.score().unwrap() - 3.0).abs() < 1e-12);
    /// let one_each = judge(Side::Values(&[1.0]), Side::Values(&[2.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(one_each.score(), None);
    /// let huge = judge(Side::Values(&[70.0, 71.0]), Side::Values(&[f64::MAX]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(huge.score(), Some(f64::MAX));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn score(&self) -> Option<f64> {
        match self.verdict {
            Verdict::NotJudged(_) => None,
            Verdict::Agrees { .. } | Verdict::Differs => Some(
                self.interval
                    // `min` also takes the largest number where the division gives none.
                    .map_or(0.0, |i| (self.gap().abs() / i.standard_error).min(f64::MAX)),
            ),
        }
    }

    /// The gap's interval, if one exists.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Exact(2.0), Side::Values(&[2.0, 2.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(j.interval().is_none()); // the same number everywhere
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn interval(&self) -> Option<GapInterval> {
        self.interval
    }

    /// The verdict.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, Verdict, judge};
    ///
    /// let j = judge(Side::Exact(2.0), Side::Values(&[2.0, 2.0]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.verdict(), Verdict::Agrees { shown_within_threshold: true });
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn verdict(&self) -> Verdict {
        self.verdict
    }

    /// For an agreement not shown within its threshold: T + h, the largest gap these
    /// data could not show (ADR-0036 §7). `None` otherwise.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Values(&[1.0, 3.0]), Side::Values(&[2.0, 2.5]), 0.1, Probability::new(0.05)?, 1)?;
    /// let beyond = j.differs_beyond().unwrap();
    /// assert!(beyond > 0.1);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn differs_beyond(&self) -> Option<f64> {
        match (self.verdict, self.interval) {
            (
                Verdict::Agrees {
                    shown_within_threshold: false,
                },
                Some(interval),
            ) => Some(self.threshold + interval.half_width),
            (Verdict::Agrees { .. } | Verdict::Differs | Verdict::NotJudged(_), _) => None,
        }
    }

    /// Over two or more calendar shifts: the plant's shift-to-shift spread over the
    /// model's, each around the model's shift levels (ADR-0042 §3, `gap.spread_ratio`).
    /// `None` from [`judge`], over one shift, and when the model's shifts do not vary
    /// within a run.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let runs = vec![vec![10.0, 11.0, 9.0], vec![10.5, 10.0, 9.5], vec![9.5, 10.5, 10.0]];
    /// let j = judge_over_shifts(Shifts::Replications(&runs), &[14.0, 6.0, 10.0], 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(j.spread_ratio().unwrap() > 3.0);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn spread_ratio(&self) -> Option<f64> {
        self.spread.and_then(|s| s.ratio())
    }

    /// Over two or more calendar shifts: the two spreads and the warning's tests
    /// (ADR-0042 §3). `None` from [`judge`] and over one shift.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Side, judge};
    ///
    /// let j = judge(Side::Values(&[1.0, 3.0]), Side::Values(&[2.0, 2.5]), 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(j.spread().is_none());
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn spread(&self) -> Option<ShiftSpread> {
        self.spread
    }
}

/// Judges the gap between `simulated` and `measured` against `threshold` (in the
/// value's unit, at least 0), at `alpha` for the whole comparison of `judged` values
/// with an interval (Bonferroni: each at α/k). ADR-0036 §7.
///
/// # Errors
///
/// [`StatsError::NotFinite`] for a value that is not finite;
/// [`StatsError::InvalidThreshold`] for a threshold below 0 or not finite;
/// [`StatsError::Zero`] for `judged` = 0 when an interval is needed;
/// [`StatsError::TooSmall`] when α/k is too small to compute.
///
/// ```
/// use taktsim_stats::{Probability, Side, judge};
///
/// let alpha = Probability::new(0.05)?;
/// assert!(judge(Side::Values(&[1.0, 2.0]), Side::Values(&[1.5, 2.5]), 0.0, alpha, 0).is_err());
/// assert!(judge(Side::Values(&[f64::NAN]), Side::Values(&[1.0]), 0.0, alpha, 1).is_err());
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn judge(
    simulated: Side<'_>,
    measured: Side<'_>,
    threshold: f64,
    alpha: Probability,
    judged: u32,
) -> Result<Judgement, StatsError> {
    if !threshold.is_finite() || threshold < 0.0 {
        return Err(StatsError::InvalidThreshold { found: threshold });
    }
    let (sim_summary, meas_summary) = (summary(simulated)?, summary(measured)?);
    let x = simulated.mean(sim_summary.as_ref());
    let y = measured.mean(meas_summary.as_ref());
    let interval = match spread(simulated, measured) {
        Err(reason) => Err(Some(reason)),
        Ok(Formed::SameEverywhere) => Err(None),
        Ok(Formed::Interval {
            method,
            standard_error,
            degrees_of_freedom,
        }) => {
            let level = ConfidenceLevel::from_alpha(alpha.get())?.bonferroni(judged)?;
            Ok(GapInterval::new(
                method,
                standard_error,
                degrees_of_freedom,
                level,
            )?)
        }
    };
    Ok(Judgement::of(x, y, interval, threshold))
}

/// The summary of a side's values; `None` for an exact side.
fn summary(side: Side<'_>) -> Result<Option<Summary>, StatsError> {
    match side {
        Side::Values(values) => Summary::from_values(values).map(Some),
        Side::Exact(value) if value.is_finite() => Ok(None),
        Side::Exact(value) => Err(StatsError::NotFinite {
            what: "the exact value",
            index: 0,
            found: value,
        }),
    }
}

/// What the spread of the two sides allows.
enum Formed {
    Interval {
        method: Method,
        standard_error: f64,
        degrees_of_freedom: u32,
    },
    SameEverywhere,
}

/// The count and variance of a side: `None` count for an exact side.
fn moments(side: Side<'_>) -> (Option<u32>, f64) {
    match side {
        Side::Values(values) => {
            let summary = Summary::from_values(values).unwrap_or_default();
            (Some(summary.count()), summary.variance().unwrap_or(0.0))
        }
        Side::Exact(_) => (None, 0.0),
    }
}

fn spread(simulated: Side<'_>, measured: Side<'_>) -> Result<Formed, NotJudged> {
    let (n, sx2) = moments(simulated);
    let (p, sy2) = moments(measured);
    if n == Some(0) {
        return Err(NotJudged::NoSimulatedValue);
    }
    if p == Some(0) {
        return Err(NotJudged::NoMeasuredValue);
    }
    if let Some(first) = simulated.first()
        && simulated.all_equal_to(first)
        && measured.all_equal_to(first)
    {
        return Ok(Formed::SameEverywhere);
    }
    let (method, se2, df) = match (n, p) {
        (Some(n), Some(p)) if n >= 2 && p >= 2 => {
            let (a, b) = (sx2 / f64::from(n), sy2 / f64::from(p));
            let df = welch_df(a, b, n, p);
            (Method::Welch, a + b, df)
        }
        (Some(n), Some(1)) if n >= 2 => (
            Method::PredictionFromSimulated,
            sx2 * (1.0 + 1.0 / f64::from(n)),
            n - 1,
        ),
        (Some(1), Some(p)) if p >= 2 => (
            Method::PredictionFromMeasured,
            sy2 * (1.0 + 1.0 / f64::from(p)),
            p - 1,
        ),
        (None, Some(p)) if p >= 2 => (Method::MeasuredOnly, sy2 / f64::from(p), p - 1),
        (Some(n), None) if n >= 2 => (Method::SimulatedOnly, sx2 / f64::from(n), n - 1),
        _ => return Err(NotJudged::NoSpread),
    };
    if se2 <= 0.0 || df == 0 {
        return Err(NotJudged::NoSpread);
    }
    Ok(Formed::Interval {
        method,
        standard_error: se2.sqrt(),
        degrees_of_freedom: df,
    })
}

/// Welch–Satterthwaite's degrees of freedom for the variances `a` and `b` of the two
/// means, over `n` and `p` values, rounded down, since [`StudentT`] takes whole numbers
/// (ADR-0036 §7). When there is an interval it is at least 1, and a side with no spread
/// leaves the other side's count − 1. When there is none it is 0, which no t
/// distribution takes: fewer than two values on a side, or both variances zero.
///
/// ```
/// use taktsim_stats::welch_df;
///
/// // Equal parts over 10 and 5 values: (1 + 1)² / (1/9 + 1/4) = 11.08…, so 11.
/// assert_eq!(welch_df(1.0, 1.0, 10, 5), 11);
/// // No spread on one side leaves the other's count − 1.
/// assert_eq!(welch_df(0.0, 1.0, 10, 5), 4);
/// assert_eq!(welch_df(1.0, 1.0, 1, 5), 0);
/// ```
#[must_use]
pub fn welch_df(a: f64, b: f64, n: u32, p: u32) -> u32 {
    let (Some(n1), Some(p1)) = (
        n.checked_sub(1).filter(|m| *m > 0),
        p.checked_sub(1).filter(|m| *m > 0),
    ) else {
        return 0;
    };
    let denominator = a * a / f64::from(n1) + b * b / f64::from(p1);
    if denominator <= 0.0 {
        // Both variances zero: the standard error is zero, which is no spread.
        return 0;
    }
    whole_df((a + b) * (a + b) / denominator)
}

/// Satterthwaite's degrees of freedom `df`, rounded down, at least 1.
pub(crate) fn whole_df(df: f64) -> u32 {
    let df = df.floor();
    if df.is_nan() || df < 1.0 {
        1
    } else if df >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // A whole number in [1, u32::MAX) after the checks above.
        let whole = df as u32;
        whole
    }
}
