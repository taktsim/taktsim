//! The F distribution's upper quantile, for the spread warning over shifts
//! (ADR-0042 §3). Internal: nothing here is public.
//!
//! The upper tail is the regularized incomplete beta function,
//! P(F > f) = `I_y(d₂/2, d₁/2)` with y = d₂/(d₂ + d₁ f), so the quantile is the
//! y with `I_y(d₂/2, d₁/2)` = q, found as `StudentT` finds its own: a start from
//! the log-normal approximation of F, refined by Newton's method on ln of the
//! exact tail, safeguarded by bisection. Only `libm` and correctly rounded
//! `f64` operations are used (ADR-0013).

use libm::{exp, log};

use crate::beta::{density, regularized};
use crate::student_t::normal_upper_quantile;

/// Most Newton steps; a safeguarded step at least halves the bracket in
/// logarithmic terms, so this is never reached in practice.
const MAX_STEPS: u32 = 200;

/// The f with P(F > f) = `q` for the F distribution with `d1` and `d2` degrees
/// of freedom, both at least 1, and 0 < q < 1.
pub(crate) fn upper_quantile(d1: u32, d2: u32, q: f64) -> f64 {
    let (n1, n2) = (f64::from(d1), f64::from(d2));
    let (shape_a, shape_b) = (n2 / 2.0, n1 / 2.0);
    let z = if q <= 0.5 {
        normal_upper_quantile(q)
    } else {
        -normal_upper_quantile(1.0 - q)
    };
    // ln F is about normal with variance 2/d₁ + 2/d₂.
    let start = exp(z * (2.0 / n1 + 2.0 / n2).sqrt());
    let ln_q = log(q);
    // I_y(a, b) rises with y (`point`), so the root lies in (lo, hi).
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    let mut point = n2 / (n2 + n1 * start);
    for _ in 0..MAX_STEPS {
        let complement = 1.0 - point;
        let tail = regularized(shape_a, shape_b, point, complement);
        let ln_tail = log(tail);
        if ln_tail < ln_q {
            lo = point;
        } else {
            hi = point;
        }
        // h(y) = ln I_y(a, b) − ln q has h'(y) = density / I_y(a, b).
        let proposed =
            point - (ln_tail - ln_q) * tail / density(shape_a, shape_b, point, complement);
        let next = if proposed.is_finite() && proposed > lo && proposed < hi {
            proposed
        } else if lo > 0.0 {
            (lo * hi).sqrt()
        } else {
            hi / 2.0
        };
        if (next - point).abs() <= 4.0 * f64::EPSILON * point {
            point = next;
            break;
        }
        point = next;
    }
    n2 * (1.0 - point) / (n1 * point)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `f_quantiles`: (d₁, d₂, q, f) with P(F(d₁, d₂) > f) = q, computed with
    /// mpmath 1.3.0 at 60 digits by bisection on ln f of
    /// `log(betainc(d2/2, d1/2, 0, d2/(d2 + d1*f), regularized=True)) - log(q)`
    /// over [1e-30, 1e30], 400 steps (ADR-0042 §3, "Tests"):
    ///
    /// ```text
    /// from mpmath import betainc, log, mp, mpf
    /// mp.dps = 60
    /// def tail(d1, d2, f):
    ///     return betainc(mpf(d2) / 2, mpf(d1) / 2, 0, mpf(d2) / (d2 + d1 * f), regularized=True)
    /// def quantile(d1, d2, q):
    ///     lo, hi = mpf("1e-30"), mpf("1e30")
    ///     for _ in range(400):
    ///         mid = (lo * hi) ** mpf("0.5")
    ///         lo, hi = (mid, hi) if log(tail(d1, d2, mid)) > log(mpf(q)) else (lo, mid)
    ///     return (lo * hi) ** mpf("0.5")
    /// ```
    ///
    /// The cases cover the warning's use: d₁ = m − 1 and d₂ = (n − 1)(m − 1)
    /// for m from 2 to 43 shifts and n from 2 to 30 replications, at α/(2k) for
    /// k = 1, 4 and 8, and a few far tails and central levels.
    const REFERENCE: [(u32, u32, f64, f64); 16] = [
        (1, 1, 0.025, 647.789_011_477_845_3),
        (1, 9, 0.025, 7.209_283_247_522_018),
        (2, 18, 0.006_25, 6.817_750_819_927_383),
        (2, 58, 0.5, 0.701_497_247_220_922_1),
        (8, 72, 0.006_25, 2.970_235_974_334_457),
        (8, 72, 0.025, 2.373_716_481_087_907),
        (8, 8, 0.003_125, 8.642_873_057_495_033),
        (8, 232, 0.1, 1.696_835_535_305_555_7),
        (16, 144, 0.006_25, 2.242_282_666_287_423_5),
        (28, 252, 0.006_25, 1.876_885_919_257_910_2),
        (28, 812, 0.003_125, 1.915_742_270_807_598),
        (42, 1218, 0.006_25, 1.646_220_173_402_652_3),
        (42, 42, 0.9, 0.670_882_239_595_885_5),
        (4, 36, 1e-6, 13.230_313_173_492_998),
        (1, 29, 1e-10, 96.388_982_115_923_12),
        (100, 10_000, 0.025, 1.297_653_893_756_175_3),
    ];

    #[test]
    fn f_quantiles() {
        for (d1, d2, q, expected) in REFERENCE {
            let found = upper_quantile(d1, d2, q);
            let error = ((found - expected) / expected).abs();
            assert!(
                error < 1e-11,
                "F({d1}, {d2}) at {q}: {found} vs {expected}, {error:e}"
            );
        }
    }

    #[test]
    fn the_quantile_inverts_the_tail() {
        for (d1, d2, q) in [(3, 27, 0.01), (20, 380, 0.002), (1, 1, 0.4)] {
            let f = upper_quantile(d1, d2, q);
            let (n1, n2) = (f64::from(d1), f64::from(d2));
            let y = n2 / (n2 + n1 * f);
            let back = regularized(n2 / 2.0, n1 / 2.0, y, n1 * f / (n2 + n1 * f));
            assert!(((back - q) / q).abs() < 1e-12, "{d1} {d2} {q}: {back}");
        }
    }
}
