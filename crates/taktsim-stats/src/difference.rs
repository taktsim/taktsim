//! The difference between two designs, other − base, and its verdict (ADR-0038 §4, §5).
//!
//! Paired by seed when both ran the same seeds (common random numbers): the mean d̄ of
//! dᵢ = yᵢ − xᵢ, its standard error `s_d/√n` with n − 1 degrees of freedom. Unpaired
//! otherwise: ȳ − x̄ with Welch's standard error and Welch–Satterthwaite's degrees of
//! freedom rounded down. A side that draws nothing has one exact value. The stated
//! accuracy is the 95 % interval; the verdict uses the interval at 1 − α/k, Bonferroni
//! over the k values judged at once.
//!
//! ```
//! use taktsim_stats::{DifferenceVerdict, Probability, paired_difference, verdict};
//!
//! let base = [Some(10.0), Some(12.0), Some(11.0), Some(13.0)];
//! let other = [Some(11.1), Some(13.0), Some(12.2), Some(13.9)];
//! let difference = paired_difference(&base, &other)?;
//! assert!((difference.value().unwrap() - 1.05).abs() < 1e-12);
//! let judged = verdict(&difference, 1, Probability::new(0.05)?)?;
//! assert_eq!(judged.verdict(), DifferenceVerdict::Higher);
//! # Ok::<(), taktsim_stats::StatsError>(())
//! ```

use crate::judge::welch_df;
use crate::{ConfidenceLevel, Probability, Side, StatsError, StudentT, Summary};

/// How a difference is formed (ADR-0038 §4, `difference.accuracy[].kind`).
///
/// ```
/// use taktsim_stats::DifferenceMethod;
///
/// assert_eq!(DifferenceMethod::Paired.as_str(), "paired");
/// assert_eq!(DifferenceMethod::OneSideExact.as_str(), "one_side_exact");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DifferenceMethod {
    /// Paired by seed: d̄, `s_d/√n`, n − 1.
    Paired,
    /// Unpaired, each side two or more values: ȳ − x̄, `√(s_x²/n_x + s_y²/n_y)`,
    /// Welch–Satterthwaite rounded down.
    Welch,
    /// One side exact (it draws nothing), the other replicated: s/√n of the replicated
    /// side, n − 1.
    OneSideExact,
    /// Both sides exact: the difference is exact for the two models.
    Exact,
}

impl DifferenceMethod {
    /// The method's word in the what-if document.
    ///
    /// ```
    /// use taktsim_stats::DifferenceMethod;
    ///
    /// assert_eq!(DifferenceMethod::Welch.as_str(), "welch");
    /// assert_eq!(DifferenceMethod::Exact.as_str(), "exact");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Paired => "paired",
            Self::Welch => "welch",
            Self::OneSideExact => "one_side_exact",
            Self::Exact => "exact",
        }
    }
}

/// Why a difference has no interval (ADR-0038 §4): the value is not judged from an
/// interval.
///
/// ```
/// use taktsim_stats::NoInterval;
///
/// assert_eq!(NoInterval::NoVariationObserved.as_str(), "no_variation_observed");
/// assert_eq!(NoInterval::TooFewPairs.as_str(), "too_few_pairs");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoInterval {
    /// Every pair's difference is 0, or every value on both sides is the same number:
    /// the difference is 0, stated without an interval.
    NoVariationObserved,
    /// Every pair differs by the same number other than 0, or a standard error of 0:
    /// a zero-width interval would read as certainty.
    NoSpread,
    /// Paired, fewer than two pairs defined on both sides.
    TooFewPairs,
    /// Unpaired, a side with one value: its spread is unknown.
    SingleReplication,
    /// The value is defined in no run of one side.
    UndefinedInRun,
    /// Both sides draw nothing: the difference is exact.
    NoRandomDraws,
    /// A share of a few yes-or-no answers per run, such as orders on time, over runs that
    /// are not paired: a t interval is then wrong too often (ADR-0056 §5).
    UnpairedShare,
}

impl NoInterval {
    /// The reason's word.
    ///
    /// ```
    /// use taktsim_stats::NoInterval;
    ///
    /// assert_eq!(NoInterval::UndefinedInRun.as_str(), "undefined_in_run");
    /// assert_eq!(NoInterval::NoRandomDraws.as_str(), "no_random_draws");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoVariationObserved => "no_variation_observed",
            Self::NoSpread => "no_spread",
            Self::TooFewPairs => "too_few_pairs",
            Self::SingleReplication => "single_replication",
            Self::UndefinedInRun => "undefined_in_run",
            Self::NoRandomDraws => "no_random_draws",
            Self::UnpairedShare => "unpaired_share",
        }
    }
}

/// The spread of a difference: a standard error with its degrees of freedom, or why
/// there is none.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spread {
    Interval {
        standard_error: f64,
        degrees_of_freedom: u32,
    },
    None(NoInterval),
}

/// A difference other − base, with what its interval needs (ADR-0038 §4).
///
/// ```
/// use taktsim_stats::{DifferenceMethod, NoInterval, Side, welch_difference};
///
/// let d = welch_difference(Side::Exact(3.0), Side::Exact(5.0))?;
/// assert_eq!(d.value(), Some(2.0));
/// assert_eq!(d.method(), DifferenceMethod::Exact);
/// assert_eq!(d.no_interval(), Some(NoInterval::NoRandomDraws));
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    value: Option<f64>,
    method: DifferenceMethod,
    spread: Spread,
    values: Vec<f64>,
    dropped: u32,
}

impl Difference {
    /// The difference: d̄ over the pairs, or ȳ − x̄; `None` when a side has no value.
    ///
    /// ```
    /// use taktsim_stats::paired_difference;
    ///
    /// let d = paired_difference(&[None, None], &[Some(1.0), Some(2.0)])?;
    /// assert_eq!(d.value(), None);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn value(&self) -> Option<f64> {
        self.value
    }

    /// How the difference is formed.
    ///
    /// ```
    /// use taktsim_stats::{DifferenceMethod, paired_difference};
    ///
    /// let d = paired_difference(&[Some(1.0), Some(2.0)], &[Some(1.5), Some(2.0)])?;
    /// assert_eq!(d.method(), DifferenceMethod::Paired);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn method(&self) -> DifferenceMethod {
        self.method
    }

    /// The same difference of a share of a few yes-or-no answers per run, such as orders
    /// on time: without its interval if its runs are not paired (ADR-0056 §5).
    ///
    /// ```
    /// use taktsim_stats::{NoInterval, Side, paired_difference, welch_difference};
    ///
    /// let (base, other) = ([0.5, 1.0, 1.0], [0.0, 0.5, 0.5]);
    /// let d = welch_difference(Side::Values(&base), Side::Values(&other))?.of_shares();
    /// assert_eq!(d.no_interval(), Some(NoInterval::UnpairedShare));
    /// let paired = paired_difference(&[Some(0.5), Some(1.0)], &[Some(0.0), Some(1.0)])?;
    /// assert_eq!(paired.of_shares().no_interval(), None);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn of_shares(self) -> Self {
        let paired = self.method == DifferenceMethod::Paired;
        match self.spread {
            Spread::Interval { .. } if !paired => Self {
                spread: Spread::None(NoInterval::UnpairedShare),
                ..self
            },
            Spread::Interval { .. } | Spread::None(_) => self,
        }
    }

    /// Why there is no interval, if there is none.
    ///
    /// ```
    /// use taktsim_stats::{NoInterval, paired_difference};
    ///
    /// let d = paired_difference(&[Some(1.0), Some(2.0)], &[Some(1.0), Some(2.0)])?;
    /// assert_eq!(d.no_interval(), Some(NoInterval::NoVariationObserved));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn no_interval(&self) -> Option<NoInterval> {
        match self.spread {
            Spread::Interval { .. } => None,
            Spread::None(reason) => Some(reason),
        }
    }

    /// The standard error, when an interval exists.
    ///
    /// ```
    /// use taktsim_stats::paired_difference;
    ///
    /// // Differences 1 and 3: s_d = √2, n = 2, so s_d/√n = 1.
    /// let d = paired_difference(&[Some(0.0), Some(0.0)], &[Some(1.0), Some(3.0)])?;
    /// assert!((d.standard_error().unwrap() - 1.0).abs() < 1e-15);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn standard_error(&self) -> Option<f64> {
        match self.spread {
            Spread::Interval { standard_error, .. } => Some(standard_error),
            Spread::None(_) => None,
        }
    }

    /// The whole degrees of freedom of the t quantile, when an interval exists.
    ///
    /// ```
    /// use taktsim_stats::paired_difference;
    ///
    /// let d = paired_difference(&[Some(0.0); 3], &[Some(1.0), Some(3.0), Some(2.5)])?;
    /// assert_eq!(d.degrees_of_freedom(), Some(2));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn degrees_of_freedom(&self) -> Option<u32> {
        match self.spread {
            Spread::Interval {
                degrees_of_freedom, ..
            } => Some(degrees_of_freedom),
            Spread::None(_) => None,
        }
    }

    /// For a paired difference, one dᵢ = yᵢ − xᵢ per pair defined on both sides, in the
    /// order given; empty otherwise.
    ///
    /// ```
    /// use taktsim_stats::paired_difference;
    ///
    /// let d = paired_difference(&[Some(1.0), None, Some(2.0)], &[Some(1.5), Some(9.0), Some(2.0)])?;
    /// assert_eq!(d.values(), &[0.5, 0.0]);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// For a paired difference, how many pairs were dropped because a side is undefined
    /// (`partly_undefined`).
    ///
    /// ```
    /// use taktsim_stats::paired_difference;
    ///
    /// let d = paired_difference(&[Some(1.0), None, Some(2.0)], &[Some(1.5), Some(9.0), None])?;
    /// assert_eq!(d.dropped(), 2);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn dropped(&self) -> u32 {
        self.dropped
    }

    /// The half-width of the interval at `level`, t(df, 1 − α/2) × the standard error,
    /// when an interval exists.
    ///
    /// # Errors
    ///
    /// None in practice: the degrees of freedom are at least 1.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, paired_difference};
    ///
    /// let d = paired_difference(&[Some(0.0), Some(0.0)], &[Some(1.0), Some(3.0)])?;
    /// // t(1, 0.975) = 12.706… times a standard error of 1.
    /// let h = d.half_width(ConfidenceLevel::DEFAULT)?.unwrap();
    /// assert!((h - 12.706_204_736).abs() < 1e-8);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    pub fn half_width(&self, level: ConfidenceLevel) -> Result<Option<f64>, StatsError> {
        match self.spread {
            Spread::Interval {
                standard_error,
                degrees_of_freedom,
            } => Ok(Some(
                StudentT::new(degrees_of_freedom)?.critical_value(level) * standard_error,
            )),
            Spread::None(_) => Ok(None),
        }
    }
}

/// Whether every value is `value`, exactly: no tolerance (ADR-0038 §4).
fn all_equal(values: &[f64], value: f64) -> bool {
    #[allow(clippy::float_cmp)] // The same number, exactly.
    values.iter().all(|v| *v == value)
}

fn checked(values: &[f64], what: &'static str) -> Result<Summary, StatsError> {
    Summary::from_values(values).map_err(|e| {
        if let StatsError::NotFinite { index, found, .. } = e {
            StatsError::NotFinite { what, index, found }
        } else {
            e
        }
    })
}

/// The paired difference over seeds both sides ran, `base[i]` and `other[i]` of one seed
/// (ADR-0038 §3, §4). A pair with `None` on either side is dropped and counted. The two
/// slices are paired in order up to the shorter one's length.
///
/// # Errors
///
/// [`StatsError::NotFinite`] for a value that is not finite.
///
/// ```
/// use taktsim_stats::{NoInterval, paired_difference};
///
/// let d = paired_difference(&[Some(1.0)], &[Some(2.0)])?;
/// assert_eq!(d.value(), Some(1.0));
/// assert_eq!(d.no_interval(), Some(NoInterval::TooFewPairs));
/// let d = paired_difference(&[Some(1.0), Some(2.0)], &[Some(2.0), Some(3.0)])?;
/// assert_eq!(d.no_interval(), Some(NoInterval::NoSpread));
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn paired_difference(
    base: &[Option<f64>],
    other: &[Option<f64>],
) -> Result<Difference, StatsError> {
    let n = base.len().min(other.len());
    let (base, other) = (&base[..n], &other[..n]);
    let mut values = Vec::with_capacity(n);
    let mut dropped = 0_u32;
    for (x, y) in base.iter().zip(other) {
        match (x, y) {
            (Some(x), Some(y)) => values.push(y - x),
            (None, _) | (_, None) => dropped = dropped.saturating_add(1),
        }
    }
    let defined = |side: &[Option<f64>]| side.iter().flatten().copied().collect::<Vec<f64>>();
    checked(&defined(base), "the base's values")?;
    checked(&defined(other), "the other's values")?;
    let summary = checked(&values, "the paired differences")?;
    let undefined = base.iter().all(Option::is_none) || other.iter().all(Option::is_none);
    let (value, spread) = if undefined {
        (None, Spread::None(NoInterval::UndefinedInRun))
    } else if values.len() < 2 {
        (summary.mean(), Spread::None(NoInterval::TooFewPairs))
    } else if all_equal(&values, 0.0) {
        (Some(0.0), Spread::None(NoInterval::NoVariationObserved))
    } else {
        let mean = summary.mean();
        match (summary.std_dev(), values.first()) {
            (Some(s), Some(first)) if s > 0.0 && !all_equal(&values, *first) => {
                let count = summary.count();
                (
                    mean,
                    Spread::Interval {
                        standard_error: s / f64::from(count).sqrt(),
                        degrees_of_freedom: count - 1,
                    },
                )
            }
            _ => (mean, Spread::None(NoInterval::NoSpread)),
        }
    };
    Ok(Difference {
        value,
        method: DifferenceMethod::Paired,
        spread,
        values,
        dropped,
    })
}

/// The unpaired difference other − base (ADR-0038 §4): Welch's when both sides have two
/// or more values, the replicated side's standard error when the other is exact, exact
/// when both are. Each side holds only its defined values.
///
/// # Errors
///
/// [`StatsError::NotFinite`] for a value that is not finite.
///
/// ```
/// use taktsim_stats::{DifferenceMethod, NoInterval, Side, welch_difference};
///
/// let d = welch_difference(Side::Values(&[1.0, 2.0, 3.0]), Side::Values(&[2.0, 4.0]))?;
/// assert_eq!(d.method(), DifferenceMethod::Welch);
/// assert_eq!(d.value(), Some(1.0));
/// let d = welch_difference(Side::Values(&[1.0]), Side::Values(&[2.0, 4.0]))?;
/// assert_eq!(d.no_interval(), Some(NoInterval::SingleReplication));
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn welch_difference(base: Side<'_>, other: Side<'_>) -> Result<Difference, StatsError> {
    let moments = |side: Side<'_>, what| -> Result<Option<Summary>, StatsError> {
        match side {
            Side::Values(values) => checked(values, what).map(Some),
            Side::Exact(value) if value.is_finite() => Ok(None),
            Side::Exact(value) => Err(StatsError::NotFinite {
                what,
                index: 0,
                found: value,
            }),
        }
    };
    let (x, y) = (
        moments(base, "the base's values")?,
        moments(other, "the other's values")?,
    );
    let mean = |side: Side<'_>, summary: Option<&Summary>| match side {
        Side::Values(_) => summary.and_then(Summary::mean),
        Side::Exact(value) => Some(value),
    };
    let (mx, my) = (mean(base, x.as_ref()), mean(other, y.as_ref()));
    let method = match (base, other) {
        (Side::Exact(_), Side::Exact(_)) => DifferenceMethod::Exact,
        (Side::Exact(_), Side::Values(_)) | (Side::Values(_), Side::Exact(_)) => {
            DifferenceMethod::OneSideExact
        }
        (Side::Values(_), Side::Values(_)) => DifferenceMethod::Welch,
    };
    let (Some(mx), Some(my)) = (mx, my) else {
        return Ok(Difference {
            value: None,
            method,
            spread: Spread::None(NoInterval::UndefinedInRun),
            values: Vec::new(),
            dropped: 0,
        });
    };
    let value = my - mx;
    let same_everywhere = [base, other].iter().all(|side| match side {
        Side::Values(values) => all_equal(values, mx),
        #[allow(clippy::float_cmp)] // The same number, exactly.
        Side::Exact(v) => *v == mx,
    });
    let spread = if method == DifferenceMethod::Exact {
        Spread::None(NoInterval::NoRandomDraws)
    } else if same_everywhere {
        Spread::None(NoInterval::NoVariationObserved)
    } else {
        unpaired_spread(x.as_ref(), y.as_ref())
    };
    let value = if spread == Spread::None(NoInterval::NoVariationObserved) {
        0.0
    } else {
        value
    };
    Ok(Difference {
        value: Some(value),
        method,
        spread,
        values: Vec::new(),
        dropped: 0,
    })
}

/// The spread of an unpaired difference, `None` for an exact side.
fn unpaired_spread(x: Option<&Summary>, y: Option<&Summary>) -> Spread {
    let part = |summary: &Summary| (summary.count(), summary.variance().unwrap_or(0.0));
    let (base, other) = (x.map(part), y.map(part));
    if [base, other].iter().flatten().any(|(count, _)| *count < 2) {
        return Spread::None(NoInterval::SingleReplication);
    }
    let (se2, df) = match (base, other) {
        (Some((count_x, var_x)), Some((count_y, var_y))) => {
            let (a, b) = (var_x / f64::from(count_x), var_y / f64::from(count_y));
            (a + b, welch_df(a, b, count_x, count_y))
        }
        (Some((count, var)), None) | (None, Some((count, var))) => {
            (var / f64::from(count), count - 1)
        }
        (None, None) => return Spread::None(NoInterval::NoRandomDraws),
    };
    if se2 > 0.0 && df > 0 {
        Spread::Interval {
            standard_error: se2.sqrt(),
            degrees_of_freedom: df,
        }
    } else {
        Spread::None(NoInterval::NoSpread)
    }
}

/// A value's verdict in a what-if (ADR-0038 §5).
///
/// ```
/// use taktsim_stats::{DifferenceVerdict, NoInterval};
///
/// assert_eq!(DifferenceVerdict::Higher.as_str(), "higher");
/// assert_eq!(DifferenceVerdict::NotJudged(NoInterval::TooFewPairs).as_str(), "not_judged");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DifferenceVerdict {
    /// The other run's value is higher, beyond what chance explains for k values at
    /// once: d̄ − h > 0.
    Higher,
    /// Lower: d̄ + h < 0.
    Lower,
    /// The verdict interval contains 0. Not "the same".
    NoSignificantDifference,
    /// No interval, for this reason.
    NotJudged(NoInterval),
}

impl DifferenceVerdict {
    /// The verdict's word in the what-if document.
    ///
    /// ```
    /// use taktsim_stats::DifferenceVerdict;
    ///
    /// assert_eq!(DifferenceVerdict::NoSignificantDifference.as_str(), "no_significant_difference");
    /// assert_eq!(DifferenceVerdict::Lower.as_str(), "lower");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Higher => "higher",
            Self::Lower => "lower",
            Self::NoSignificantDifference => "no_significant_difference",
            Self::NotJudged(_) => "not_judged",
        }
    }
}

/// The interval a verdict reads: at level 1 − α/k (ADR-0038 §5, `verdict_interval`).
///
/// ```
/// use taktsim_stats::{Probability, paired_difference, verdict};
///
/// let d = paired_difference(&[Some(0.0); 3], &[Some(1.0), Some(3.0), Some(2.0)])?;
/// let i = verdict(&d, 2, Probability::new(0.05)?)?.interval().unwrap();
/// assert_eq!(i.level().alpha(), 0.025);
/// assert_eq!(i.degrees_of_freedom(), 2);
/// assert!((i.lower() + i.upper() - 4.0).abs() < 1e-12);
/// assert!(i.half_width() > 0.0);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerdictInterval {
    level: ConfidenceLevel,
    half_width: f64,
    center: f64,
    degrees_of_freedom: u32,
}

impl VerdictInterval {
    /// The level, 1 − α/k.
    ///
    /// ```
    /// use taktsim_stats::{Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(0.0); 2], &[Some(1.0), Some(3.0)])?;
    /// let i = verdict(&d, 1, Probability::new(0.05)?)?.interval().unwrap();
    /// assert_eq!(i.level().level(), 0.95);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn level(&self) -> ConfidenceLevel {
        self.level
    }

    /// The half-width h = t(df, 1 − α/2k) × the standard error.
    ///
    /// ```
    /// use taktsim_stats::{Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(0.0); 2], &[Some(1.0), Some(3.0)])?;
    /// let i = verdict(&d, 1, Probability::new(0.05)?)?.interval().unwrap();
    /// assert!((i.half_width() - 12.706_204_736).abs() < 1e-8);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn half_width(&self) -> f64 {
        self.half_width
    }

    /// d̄ − h.
    ///
    /// ```
    /// use taktsim_stats::{Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(0.0); 2], &[Some(1.0), Some(3.0)])?;
    /// let i = verdict(&d, 1, Probability::new(0.05)?)?.interval().unwrap();
    /// assert!(i.lower() < 0.0);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn lower(&self) -> f64 {
        self.center - self.half_width
    }

    /// d̄ + h.
    ///
    /// ```
    /// use taktsim_stats::{Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(0.0); 2], &[Some(1.0), Some(3.0)])?;
    /// let i = verdict(&d, 1, Probability::new(0.05)?)?.interval().unwrap();
    /// assert!(i.upper() > 2.0);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn upper(&self) -> f64 {
        self.center + self.half_width
    }

    /// The degrees of freedom of the t quantile.
    ///
    /// ```
    /// use taktsim_stats::{Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(0.0); 2], &[Some(1.0), Some(3.0)])?;
    /// let i = verdict(&d, 1, Probability::new(0.05)?)?.interval().unwrap();
    /// assert_eq!(i.degrees_of_freedom(), 1);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn degrees_of_freedom(&self) -> u32 {
        self.degrees_of_freedom
    }
}

/// A verdict and the interval it read, if any.
///
/// ```
/// use taktsim_stats::{DifferenceVerdict, Probability, Side, verdict, welch_difference};
///
/// let d = welch_difference(Side::Exact(1.0), Side::Exact(1.5))?;
/// let judged = verdict(&d, 1, Probability::new(0.05)?)?;
/// assert_eq!(judged.verdict(), DifferenceVerdict::Higher);
/// assert_eq!(judged.interval(), None);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DifferenceJudgement {
    verdict: DifferenceVerdict,
    interval: Option<VerdictInterval>,
}

impl DifferenceJudgement {
    /// The verdict.
    ///
    /// ```
    /// use taktsim_stats::{DifferenceVerdict, Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(1.0); 2], &[Some(1.0); 2])?;
    /// let judged = verdict(&d, 1, Probability::new(0.05)?)?;
    /// assert_eq!(judged.verdict(), DifferenceVerdict::NoSignificantDifference);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn verdict(&self) -> DifferenceVerdict {
        self.verdict
    }

    /// The verdict interval, when the verdict read one.
    ///
    /// ```
    /// use taktsim_stats::{Probability, paired_difference, verdict};
    ///
    /// let d = paired_difference(&[Some(1.0); 2], &[Some(1.0); 2])?;
    /// assert_eq!(verdict(&d, 1, Probability::new(0.05)?)?.interval(), None);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn interval(&self) -> Option<VerdictInterval> {
        self.interval
    }
}

/// The verdict on `difference`, judged with `judged` values at once at the error rate
/// `alpha` (ADR-0038 §5): h = t(df, 1 − α/2k) × the standard error; higher when
/// d̄ − h > 0, lower when d̄ + h < 0, no significant difference otherwise. Without an
/// interval: an exact difference is higher or lower when it is not 0, a difference with
/// no variation observed is no significant difference, and any other is not judged.
///
/// # Errors
///
/// [`StatsError::Zero`] for `judged` = 0 when the difference has an interval;
/// [`StatsError::TooSmall`] when α/k is too small to compute.
///
/// ```
/// use taktsim_stats::{DifferenceVerdict, Probability, paired_difference, verdict};
///
/// // §5's example: d̄ = +1.1, standard error 0.40, 20 pairs.
/// let base = [Some(0.0); 20];
/// let other: Vec<Option<f64>> = (0..20).map(|i| Some(if i % 2 == 0 { 1.1 - 1.7436 } else { 1.1 + 1.7436 })).collect();
/// let d = paired_difference(&base, &other)?;
/// let alpha = Probability::new(0.05)?;
/// assert_eq!(verdict(&d, 1, alpha)?.verdict(), DifferenceVerdict::Higher);
/// assert_eq!(verdict(&d, 8, alpha)?.verdict(), DifferenceVerdict::NoSignificantDifference);
/// assert!(verdict(&d, 0, alpha).is_err());
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn verdict(
    difference: &Difference,
    judged: u32,
    alpha: Probability,
) -> Result<DifferenceJudgement, StatsError> {
    let value = difference.value.unwrap_or(0.0);
    let exact_call = |interval| DifferenceJudgement {
        verdict: if value > 0.0 {
            DifferenceVerdict::Higher
        } else if value < 0.0 {
            DifferenceVerdict::Lower
        } else {
            DifferenceVerdict::NoSignificantDifference
        },
        interval,
    };
    match difference.spread {
        Spread::None(NoInterval::NoRandomDraws) if difference.value.is_some() => {
            Ok(exact_call(None))
        }
        Spread::None(NoInterval::NoVariationObserved) => Ok(DifferenceJudgement {
            verdict: DifferenceVerdict::NoSignificantDifference,
            interval: None,
        }),
        Spread::None(reason) => Ok(DifferenceJudgement {
            verdict: DifferenceVerdict::NotJudged(reason),
            interval: None,
        }),
        Spread::Interval {
            standard_error,
            degrees_of_freedom,
        } => {
            let level = ConfidenceLevel::from_alpha(alpha.get())?.bonferroni(judged)?;
            let half_width =
                StudentT::new(degrees_of_freedom)?.critical_value(level) * standard_error;
            let interval = VerdictInterval {
                level,
                half_width,
                center: value,
                degrees_of_freedom,
            };
            Ok(DifferenceJudgement {
                verdict: if value - half_width > 0.0 {
                    DifferenceVerdict::Higher
                } else if value + half_width < 0.0 {
                    DifferenceVerdict::Lower
                } else {
                    DifferenceVerdict::NoSignificantDifference
                },
                interval: Some(interval),
            })
        }
    }
}
