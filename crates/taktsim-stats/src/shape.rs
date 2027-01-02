//! The number that gives a distribution its shape, from measured lengths (ADR-0073 §1): the
//! value with which they are likeliest, whatever their mean.

/// A shape read from data, and how sure it is.
///
/// ```
/// use taktsim_stats::ShapeEstimate;
///
/// fn interval(found: &ShapeEstimate) -> (f64, f64) {
///     let wide = libm::exp(1.96 * found.log_error());
///     (found.value() / wide, found.value() * wide)
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeEstimate {
    value: f64,
    log_error: f64,
}

impl ShapeEstimate {
    /// The likeliest value.
    ///
    /// ```
    /// let found = taktsim_stats::lognormal_sigma(&[1.0, libm::exp(2.0)]).unwrap();
    /// assert!((found.value() - 1.0).abs() < 1e-12);
    /// ```
    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }

    /// The standard error of its logarithm, for many data.
    ///
    /// ```
    /// let found = taktsim_stats::lognormal_sigma(&[1.0, 2.0]).unwrap();
    /// assert_eq!(found.log_error(), 0.5); // √(1 / (2 · 2))
    /// ```
    #[must_use]
    pub const fn log_error(&self) -> f64 {
        self.log_error
    }
}

/// The logarithms of `data`, their mean, and how many there are.
struct Logs {
    of: Vec<f64>,
    mean: f64,
    count: f64,
}

/// `None` if there are fewer than two different values, which show no shape, or one is no length.
fn logs(data: &[f64]) -> Option<Logs> {
    let usable = data.iter().all(|&value| value.is_finite() && value > 0.0);
    let differ = data.iter().any(|value| value.total_cmp(&data[0]).is_ne());
    if !(usable && differ) {
        return None;
    }
    let of: Vec<f64> = data.iter().map(|&value| libm::log(value)).collect();
    let count = f64::from(u32::try_from(of.len()).unwrap_or(u32::MAX));
    let mean = of.iter().sum::<f64>() / count;
    Some(Logs { of, mean, count })
}

/// `sigma` of a lognormal distribution: how far the logarithms of `data` spread.
///
/// `None` without two different values, or with one that is not a finite number above 0.
///
/// ```
/// use taktsim_stats::lognormal_sigma;
///
/// assert_eq!(lognormal_sigma(&[3.0, 3.0]), None); // no spread, no shape
/// assert_eq!(lognormal_sigma(&[0.0, 3.0]), None);
/// ```
#[must_use]
pub fn lognormal_sigma(data: &[f64]) -> Option<ShapeEstimate> {
    logs(data).map(|logs| {
        let squares: f64 = logs
            .of
            .iter()
            .map(|x| (x - logs.mean) * (x - logs.mean))
            .sum();
        ShapeEstimate {
            value: (squares / logs.count).sqrt(),
            log_error: (1.0 / (2.0 * logs.count)).sqrt(),
        }
    })
}

/// `cv` of a gamma distribution, its standard deviation over its mean.
///
/// `None` without two different values, or with one that is not a finite number above 0.
///
/// ```
/// let found = taktsim_stats::gamma_cv(&[0.5, 1.0, 1.5, 3.0]).unwrap();
/// assert!(found.value() > 0.5 && found.value() < 0.8);
/// ```
#[must_use]
pub fn gamma_cv(data: &[f64]) -> Option<ShapeEstimate> {
    let logs = logs(data)?;
    let mean = data.iter().sum::<f64>() / logs.count;
    // ln k − ψ(k) falls from without end to 0 as the shape k grows.
    let wanted = libm::log(mean) - logs.mean;
    let k = falls_to(wanted, |k| libm::log(k) - digamma(k))?;
    let information = k * k * trigamma(k) - k;
    Some(ShapeEstimate {
        value: (1.0 / k).sqrt(),
        // cv = k^(−½): half as much as ln k.
        log_error: 0.5 * (1.0 / (logs.count * information)).sqrt(),
    })
}

/// `shape` of a Weibull distribution.
///
/// `None` without two different values, or with one that is not a finite number above 0.
///
/// ```
/// let found = taktsim_stats::weibull_shape(&[0.5, 1.0, 1.5, 3.0]).unwrap();
/// assert!(found.value() > 1.0 && found.value() < 2.5);
/// ```
#[must_use]
pub fn weibull_shape(data: &[f64]) -> Option<ShapeEstimate> {
    /// 6/π²: the variance of ln k is this over the number of values.
    const SIX_OVER_PI_SQUARED: f64 = 0.607_927_101_854_026_6;
    let logs = logs(data)?;
    let most = logs.of.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // 1/k = Σ xᵏ ln x / Σ xᵏ − mean ln x, over the largest value, so that no power overflows.
    let below = |k: f64| {
        let (mut sum, mut weighted) = (0.0, 0.0);
        for &x in &logs.of {
            let power = libm::exp(k * (x - most));
            sum += power;
            weighted += power * (x - most);
        }
        1.0 / k - (weighted / sum - (logs.mean - most))
    };
    falls_to(0.0, below).map(|k| ShapeEstimate {
        value: k,
        log_error: (SIX_OVER_PI_SQUARED / logs.count).sqrt(),
    })
}

/// Where the falling `f` is `wanted`, between a thousandth and a million, by halving; `None` if
/// it is not in there.
fn falls_to(wanted: f64, f: impl Fn(f64) -> f64) -> Option<f64> {
    let (mut low, mut high) = (libm::log(1e-3), libm::log(1e6));
    let above = |at: f64| f(libm::exp(at)) > wanted;
    if !above(low) || above(high) {
        return None;
    }
    // 2⁻⁶⁰ of 21 is below the last bit of the result.
    for _ in 0..60 {
        let middle = f64::midpoint(low, high);
        if above(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(libm::exp(f64::midpoint(low, high)))
}

/// From here on the series below are exact to about twelve digits.
const LARGE: f64 = 12.0;

/// ψ, the derivative of ln Γ.
fn digamma(x: f64) -> f64 {
    let (mut x, mut sum) = (x, 0.0);
    while x < LARGE {
        sum -= 1.0 / x;
        x += 1.0;
    }
    let y = 1.0 / (x * x);
    let series = y * (1.0 / 12.0 - y * (1.0 / 120.0 - y * (1.0 / 252.0 - y / 240.0)));
    sum + libm::log(x) - 0.5 / x - series
}

/// ψ', the derivative of ψ.
fn trigamma(x: f64) -> f64 {
    let (mut x, mut sum) = (x, 0.0);
    while x < LARGE {
        sum += 1.0 / (x * x);
        x += 1.0;
    }
    let y = 1.0 / (x * x);
    let series = 1.0 / 6.0 - y * (1.0 / 30.0 - y * (1.0 / 42.0 - y / 30.0));
    sum + 1.0 / x + 0.5 * y + series * y / x
}

#[cfg(test)]
mod tests {
    use super::*;

    use core::f64::consts::EULER_GAMMA as GAMMA;

    #[test]
    fn the_gamma_functions_have_their_known_values() {
        let pi_squared = core::f64::consts::PI * core::f64::consts::PI;
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-11, "{a}, not {b}");
        close(digamma(1.0), -GAMMA);
        close(digamma(0.5), -GAMMA - 2.0 * core::f64::consts::LN_2);
        close(trigamma(1.0), pi_squared / 6.0);
        close(trigamma(0.5), pi_squared / 2.0);
    }

    /// Values at equal steps of the distribution function give its shape back.
    #[test]
    fn a_shape_is_found_again() {
        let steps: Vec<f64> = (0..20_000)
            .map(|i| (f64::from(i) + 0.5) / 20_000.0)
            .collect();
        // Weibull: x = (−ln(1 − u))^(1/k). With k = 1 it is exponential, a gamma with cv 1.
        let weibull = |k: f64| -> Vec<f64> {
            let of = |u: &f64| libm::pow(-libm::log(1.0 - u), 1.0 / k);
            steps.iter().map(of).collect()
        };
        for k in [0.5, 1.0, 3.0] {
            let found = weibull_shape(&weibull(k)).unwrap().value();
            assert!((found / k - 1.0).abs() < 1e-3, "{found}, not {k}");
        }
        let found = gamma_cv(&weibull(1.0)).unwrap();
        assert!((found.value() - 1.0).abs() < 1e-3, "{found:?}");
        // The unit does not matter.
        let data = [1.0, 2.0, 5.0, 9.0];
        let minutes = data.map(|x| x * 60.0);
        for shape in [lognormal_sigma, gamma_cv, weibull_shape] {
            let (a, b) = (shape(&data), shape(&minutes));
            assert!((a.unwrap().value() / b.unwrap().value() - 1.0).abs() < 1e-12);
        }
    }

    /// The likelihood has its top there: a little beside it is less likely.
    #[test]
    fn a_gamma_shape_is_the_likeliest() {
        let data = [0.3, 0.9, 1.1, 2.0, 4.2, 0.7];
        let cv = gamma_cv(&data).unwrap().value();
        let mean = data.iter().sum::<f64>() / 6.0;
        let likely = |cv: f64| -> f64 {
            let k = 1.0 / (cv * cv);
            let scale = mean / k;
            data.iter()
                .map(|x| {
                    (k - 1.0) * libm::log(*x) - x / scale - k * libm::log(scale) - libm::lgamma(k)
                })
                .sum()
        };
        assert!(likely(cv) > likely(cv * 1.01) && likely(cv) > likely(cv * 0.99));
    }

    #[test]
    fn no_shape_without_spread_or_with_a_length_of_zero() {
        for shape in [lognormal_sigma, gamma_cv, weibull_shape] {
            assert_eq!(shape(&[2.0; 5]), None);
            assert_eq!(shape(&[]), None);
            assert_eq!(shape(&[1.0, 0.0]), None);
            assert_eq!(shape(&[1.0, f64::NAN]), None);
        }
    }
}
