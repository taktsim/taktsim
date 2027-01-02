//! The upper quantile of the chi-squared distribution, for the warning that the days of a
//! plant vary more than the runs of its model (ADR-0077 §4).
//!
//! The upper tail is the regularized incomplete gamma function Q(ν/2, x/2), from its series
//! below a + 1 and its continued fraction above (Numerical Recipes `gser`, `gcf`); the
//! quantile is found by bisection. Only `libm` and correctly rounded `f64` operations are
//! used (ADR-0013).

use libm::{exp, lgamma, log};

use crate::{Probability, StatsError};

/// Most terms of the series and of the fraction: a guard only.
const MAX_TERMS: u32 = 10_000;

/// Q(`shape`, `x`), the share of a gamma distribution of this shape above `x`.
fn upper_tail(shape: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    let scale = exp(shape * log(x) - x - lgamma(shape));
    if x < shape + 1.0 {
        1.0 - lower_series(shape, x) * scale
    } else {
        upper_fraction(shape, x) * scale
    }
}

/// The series of the lower tail, without its scale.
fn lower_series(shape: f64, x: f64) -> f64 {
    let (mut term, mut sum, mut n) = (1.0 / shape, 1.0 / shape, shape);
    for _ in 0..MAX_TERMS {
        n += 1.0;
        term *= x / n;
        sum += term;
        if term < sum * f64::EPSILON {
            break;
        }
    }
    sum
}

/// The continued fraction of the upper tail, without its scale, by Lentz's method.
fn upper_fraction(shape: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut below = x + 1.0 - shape;
    let mut up = 1.0 / TINY;
    let mut down = 1.0 / below;
    let mut value = down;
    for step in 1..=MAX_TERMS {
        let step = f64::from(step);
        let above = -step * (step - shape);
        below += 2.0;
        down = 1.0 / (above * down + below).max(TINY);
        up = (below + above / up).max(TINY);
        let change = down * up;
        value *= change;
        if (change - 1.0).abs() <= f64::EPSILON {
            break;
        }
    }
    value
}

/// The value that the share `q` of a chi-squared distribution with `df` degrees of freedom
/// lies above.
///
/// # Errors
///
/// [`StatsError`] for no degrees of freedom.
///
/// ```
/// use taktsim_stats::{Probability, chi_squared_upper_quantile};
///
/// let point = chi_squared_upper_quantile(9, Probability::new(0.05)?)?;
/// assert!((point - 16.919).abs() < 0.001);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn chi_squared_upper_quantile(df: u32, q: Probability) -> Result<f64, StatsError> {
    if df == 0 {
        // The same words as for Student's t.
        return crate::StudentT::new(0).map(|_| 0.0);
    }
    let (shape, q) = (f64::from(df) / 2.0, q.get());
    let (mut low, mut high) = (0.0, shape + 1.0);
    while upper_tail(shape, high) > q && high < f64::MAX / 4.0 {
        low = high;
        high *= 2.0;
    }
    // Each step halves the bracket: past this many there is no number between its ends.
    for _ in 0..200 {
        let middle = low + (high - low) / 2.0;
        if upper_tail(shape, middle) > q {
            low = middle;
        } else {
            high = middle;
        }
    }
    Ok(2.0 * high)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Upper points from the tables (NIST/SEMATECH e-Handbook, 1.3.6.7.4), and two that have
    /// a closed form: with 2 degrees of freedom the point is −2 ln q.
    #[test]
    fn the_points_are_those_of_the_tables() {
        for (df, q, expected) in [
            (1, 0.05, 3.841),
            (4, 0.05, 9.488),
            (9, 0.05, 16.919),
            (19, 0.05, 30.144),
            (100, 0.05, 124.342),
            (9, 0.95, 3.325),
            (30, 0.01, 50.892),
            (2, 0.05, -2.0 * log(0.05)),
            (2, 0.999, -2.0 * log(0.999)),
        ] {
            let found = chi_squared_upper_quantile(df, Probability::new(q).unwrap()).unwrap();
            assert!((found - expected).abs() < 6e-4, "{df} {q}: {found}");
        }
        assert!(chi_squared_upper_quantile(0, Probability::new(0.05).unwrap()).is_err());
    }
}
