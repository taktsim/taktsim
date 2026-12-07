//! The regularized incomplete beta function `I_x(a, b)`, behind Student's t
//! (ADR-0014), the Clopper–Pearson interval (ADR-0038) and the F distribution
//! of the spread warning (ADR-0042 §3).
//!
//! Only `libm` and correctly rounded `f64` operations are used, so every value
//! is the same on every platform (ADR-0013).

use libm::{exp, lgamma, log};

/// Most terms of the continued fraction, a guard only: where it is used it
/// converges in a few dozen terms (at most 50 in a prototype over ν ≤ 10⁷ for
/// Student's t).
const MAX_FRACTION_TERMS: u32 = 10_000;

/// The continued fraction of `I_x(a, b)` (Numerical Recipes `betacf`, modified
/// Lentz), with `complement` = 1 − x given separately so its first term,
/// 1 − (a + b)x/(a + 1) = ((a + 1)(1 − x) + (1 − b)x)/(a + 1), has no
/// cancellation. It converges fast for x below (a + 1)/(a + b + 2).
pub(crate) fn continued_fraction(a: f64, b: f64, x: f64, complement: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let guard = |v: f64| if v.abs() < TINY { TINY } else { v };
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    // Lentz's C, D and the value of the fraction so far.
    let mut lentz_c = 1.0;
    let mut lentz_d = 1.0 / guard((qap * complement + (1.0 - b) * x) / qap);
    let mut value = lentz_d;
    for step in 1..=MAX_FRACTION_TERMS {
        let m = f64::from(step);
        let m2 = 2.0 * m;
        let even = m * (b - m) * x / ((qam + m2) * (a + m2));
        lentz_d = 1.0 / guard(1.0 + even * lentz_d);
        lentz_c = guard(1.0 + even / lentz_c);
        value *= lentz_d * lentz_c;
        let odd = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        lentz_d = 1.0 / guard(1.0 + odd * lentz_d);
        lentz_c = guard(1.0 + odd / lentz_c);
        let delta = lentz_d * lentz_c;
        value *= delta;
        if (delta - 1.0).abs() <= f64::EPSILON {
            break;
        }
    }
    value
}

/// ln B(a, b) = ln Γ(a) + ln Γ(b) − ln Γ(a + b), for a, b > 0.
pub(crate) fn ln_beta(a: f64, b: f64) -> f64 {
    lgamma(a) + lgamma(b) - lgamma(a + b)
}

/// `I_x(a, b)` for a, b > 0 and 0 ≤ x ≤ 1, with `complement` = 1 − x given
/// separately so neither loses digits. The continued fraction is evaluated on
/// the side where it converges fast: directly for x below (a + 1)/(a + b + 2),
/// otherwise as 1 − `I_{1−x}(b, a)`.
pub(crate) fn regularized(a: f64, b: f64, x: f64, complement: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if complement <= 0.0 {
        return 1.0;
    }
    let front = exp(a * log(x) + b * log(complement) - ln_beta(a, b));
    if x * (a + b + 2.0) < a + 1.0 {
        front * continued_fraction(a, b, x, complement) / a
    } else {
        1.0 - front * continued_fraction(b, a, complement, x) / b
    }
}

/// The beta density x^(a−1) (1 − x)^(b−1) / B(a, b), for 0 < x < 1.
pub(crate) fn density(a: f64, b: f64, x: f64, complement: f64) -> f64 {
    exp((a - 1.0) * log(x) + (b - 1.0) * log(complement) - ln_beta(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_error(found: f64, expected: f64) -> f64 {
        ((found - expected) / expected).abs()
    }

    #[test]
    fn closed_forms() {
        // I_x(1, 1) = x; I_x(a, 1) = xᵃ; I_x(1, b) = 1 − (1 − x)ᵇ.
        for x in [0.01, 0.3, 0.5, 0.7, 0.99] {
            let c = 1.0 - x;
            assert!(relative_error(regularized(1.0, 1.0, x, c), x) < 1e-14);
            assert!(relative_error(regularized(3.0, 1.0, x, c), x * x * x) < 1e-13);
            let expected = 1.0 - c * c;
            assert!(relative_error(regularized(1.0, 2.0, x, c), expected) < 1e-13);
        }
        assert!(regularized(2.0, 3.0, 0.0, 1.0).abs() < f64::MIN_POSITIVE);
        assert!((regularized(2.0, 3.0, 1.0, 0.0) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn symmetry() {
        // I_x(a, b) = 1 − I_{1−x}(b, a), on both branches.
        for (a, b, x) in [(2.5, 7.0, 0.2), (4.0, 36.0, 0.05), (14.0, 3.5, 0.9)] {
            let left = regularized(a, b, x, 1.0 - x);
            let right = 1.0 - regularized(b, a, 1.0 - x, x);
            assert!((left - right).abs() < 1e-14, "{a} {b} {x}");
        }
    }

    #[test]
    fn the_density_is_the_derivative() {
        let (a, b, x, step) = (4.0, 18.0, 0.15, 1e-6);
        let slope = (regularized(a, b, x + step, 1.0 - x - step)
            - regularized(a, b, x - step, 1.0 - x + step))
            / (2.0 * step);
        assert!(relative_error(density(a, b, x, 1.0 - x), slope) < 1e-8);
    }
}
