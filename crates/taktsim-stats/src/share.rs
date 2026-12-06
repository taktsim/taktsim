//! The share of replications that reach a value, and its Clopper–Pearson interval
//! (ADR-0038 §9).
//!
//! For m of n at level 1 − α the lower bound is the α/2 quantile of Beta(m, n − m + 1),
//! 0 when m = 0; the upper bound is the 1 − α/2 quantile of Beta(m + 1, n − m), 1 when
//! m = n. Its coverage is at least 1 − α for every true share and every n. The quantiles
//! are found by bisection on the regularized incomplete beta function until the bracket
//! stops shrinking in `f64`, with `libm`'s functions only, so every target computes the
//! same bounds (ADR-0013).
//!
//! ```
//! use taktsim_stats::{ConfidenceLevel, clopper_pearson};
//!
//! let interval = clopper_pearson(17, 20, ConfidenceLevel::DEFAULT)?;
//! assert!((interval.lower() - 0.621_073).abs() < 1e-6);
//! assert!((interval.upper() - 0.967_929).abs() < 1e-6);
//! # Ok::<(), taktsim_stats::StatsError>(())
//! ```

use libm::{exp, lgamma, log, log1p};

use crate::student_t::beta_continued_fraction;
use crate::{ConfidenceLevel, Probability, StatsError};

/// A share's interval: lower and upper bounds at a level (ADR-0038 §9).
///
/// ```
/// use taktsim_stats::{ConfidenceLevel, clopper_pearson};
///
/// let interval = clopper_pearson(0, 20, ConfidenceLevel::DEFAULT)?;
/// assert_eq!(interval.lower(), 0.0);
/// assert_eq!(interval.level(), ConfidenceLevel::DEFAULT);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShareInterval {
    lower: f64,
    upper: f64,
    level: ConfidenceLevel,
}

impl ShareInterval {
    /// The lower bound.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, clopper_pearson};
    ///
    /// let interval = clopper_pearson(20, 20, ConfidenceLevel::DEFAULT)?;
    /// assert!((interval.lower() - 0.831_567).abs() < 1e-6);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn lower(&self) -> f64 {
        self.lower
    }

    /// The upper bound.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, clopper_pearson};
    ///
    /// let interval = clopper_pearson(0, 20, ConfidenceLevel::DEFAULT)?;
    /// assert!((interval.upper() - 0.168_433).abs() < 1e-6);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn upper(&self) -> f64 {
        self.upper
    }

    /// The level.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, clopper_pearson};
    ///
    /// let level = ConfidenceLevel::new(0.9)?;
    /// assert_eq!(clopper_pearson(3, 10, level)?.level(), level);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn level(&self) -> ConfidenceLevel {
        self.level
    }

    /// Whether `share` lies in the interval, bounds included.
    ///
    /// ```
    /// use taktsim_stats::{ConfidenceLevel, clopper_pearson};
    ///
    /// let interval = clopper_pearson(6, 20, ConfidenceLevel::DEFAULT)?;
    /// assert!(interval.contains(0.3));
    /// assert!(!interval.contains(0.9));
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub fn contains(&self, share: f64) -> bool {
        self.lower <= share && share <= self.upper
    }
}

/// The Clopper–Pearson interval of `reached` of `of` at `level` (ADR-0038 §9).
///
/// # Errors
///
/// [`StatsError::Zero`] for `of` = 0; [`StatsError::NotAProbability`] for `reached`
/// above `of`.
///
/// ```
/// use taktsim_stats::{ConfidenceLevel, clopper_pearson};
///
/// // One run with a seed: 2.5 % to 100 %, or 0 % to 97.5 %.
/// let one = clopper_pearson(1, 1, ConfidenceLevel::DEFAULT)?;
/// assert!((one.lower() - 0.025).abs() < 1e-15 && one.upper() == 1.0);
/// let none = clopper_pearson(0, 1, ConfidenceLevel::DEFAULT)?;
/// assert!(none.lower() == 0.0 && (none.upper() - 0.975).abs() < 1e-15);
/// assert!(clopper_pearson(1, 0, ConfidenceLevel::DEFAULT).is_err());
/// assert!(clopper_pearson(3, 2, ConfidenceLevel::DEFAULT).is_err());
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn clopper_pearson(
    reached: u32,
    of: u32,
    level: ConfidenceLevel,
) -> Result<ShareInterval, StatsError> {
    if of == 0 {
        return Err(StatsError::Zero {
            parameter: "of",
            example: "20",
        });
    }
    if reached > of {
        return Err(StatsError::NotAProbability {
            parameter: "reached / of",
            found: f64::from(reached) / f64::from(of),
            example: "17 of 20",
        });
    }
    let tail = Probability::new(level.alpha() / 2.0)?;
    let lower = lower_bound(reached, of, tail);
    // By symmetry, the upper bound of m of n is 1 − the lower bound of n − m of n.
    let upper = 1.0 - lower_bound(of - reached, of, tail);
    Ok(ShareInterval {
        lower,
        upper,
        level,
    })
}

/// The `tail` quantile of Beta(m, n − m + 1): the share p at which P(Bin(n, p) ≥ m) =
/// `tail`; 0 for m = 0. The bisection returns the bracket's lower end, so the bound is
/// never above the exact one by more than the last step's rounding.
fn lower_bound(m: u32, n: u32, tail: Probability) -> f64 {
    if m == 0 {
        return 0.0;
    }
    beta_quantile(f64::from(m), f64::from(n - m + 1), tail)
}

/// The quantile of Beta(`a`, `b`) at `p`: the x in (0, 1) with `I_x(a, b)` = p, by
/// bisection on [0, 1] until the midpoint equals an end of the bracket in `f64`; the
/// bracket's lower end is returned. `I_x` is increasing in x, so every step keeps the
/// root inside, and the number of steps is fixed by the numbers, not by a tolerance.
///
/// ```
/// use taktsim_stats::{Probability, beta_quantile};
///
/// // Beta(1, 1) is uniform: its quantile is p.
/// let q = beta_quantile(1.0, 1.0, Probability::new(0.3)?);
/// assert!((q - 0.3).abs() < 1e-15);
/// // Beta(2, 1) has I_x = x², so its median is √0.5.
/// let q = beta_quantile(2.0, 1.0, Probability::new(0.5)?);
/// assert!((q - 0.5_f64.sqrt()).abs() < 1e-15);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[must_use]
pub fn beta_quantile(a: f64, b: f64, p: Probability) -> f64 {
    let target = p.get();
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    loop {
        let mid = lo + (hi - lo) / 2.0;
        if mid <= lo || mid >= hi {
            return lo;
        }
        if regularized_incomplete_beta(a, b, mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
}

/// The regularized incomplete beta function `I_x(a, b)` for a, b > 0 and x in [0, 1]:
/// x^a (1 − x)^b / (a B(a, b)) times the continued fraction (Numerical Recipes'
/// `betai`), computed directly for x below (a + 1)/(a + b + 2) and through
/// 1 − `I_{1−x}(b, a)` above, where each fraction converges fast.
///
/// ```
/// use taktsim_stats::regularized_incomplete_beta;
///
/// // I_x(1, 1) = x; I_x(2, 1) = x²; I_x(a, b) + I_{1−x}(b, a) = 1.
/// assert!((regularized_incomplete_beta(1.0, 1.0, 0.25) - 0.25).abs() < 1e-15);
/// assert!((regularized_incomplete_beta(2.0, 1.0, 0.5) - 0.25).abs() < 1e-15);
/// let s = regularized_incomplete_beta(3.0, 5.0, 0.4) + regularized_incomplete_beta(5.0, 3.0, 0.6);
/// assert!((s - 1.0).abs() < 1e-15);
/// assert_eq!(regularized_incomplete_beta(3.0, 5.0, 0.0), 0.0);
/// assert_eq!(regularized_incomplete_beta(3.0, 5.0, 1.0), 1.0);
/// ```
#[must_use]
pub fn regularized_incomplete_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let complement = 1.0 - x;
    // ln of x^a (1 − x)^b / B(a, b).
    let ln_front = lgamma(a + b) - lgamma(a) - lgamma(b) + a * log(x) + b * log1p(-x);
    let front = exp(ln_front);
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_continued_fraction(a, b, x, complement) / a
    } else {
        1.0 - front * beta_continued_fraction(b, a, complement, x) / b
    }
}
