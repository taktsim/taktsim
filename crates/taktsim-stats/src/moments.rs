//! The mean and the variance of a few values, added up in their order.
//!
//! [`Summary`](crate::Summary) takes one value at a time and keeps a running mean, whose
//! last digit can be another. Results and comparisons are stored with the digits of these
//! two, so the one does not stand in for the other.

/// The mean of `values`: their sum, added in their order, by their number. `None`
/// without a value, and never a negative zero.
///
/// ```
/// use taktsim_stats::mean;
///
/// assert_eq!(mean(&[1.0, 2.0, 6.0]), Some(3.0));
/// assert_eq!(mean(&[]), None);
/// ```
#[must_use]
pub fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| mean_of_some(values))
}

/// The sample variance of `values`, with the divisor n − 1, around their [`mean`]. `None`
/// below two values.
///
/// ```
/// use taktsim_stats::variance;
///
/// assert_eq!(variance(&[1.0, 3.0]), Some(2.0));
/// assert_eq!(variance(&[1.0]), None);
/// ```
#[must_use]
pub fn variance(values: &[f64]) -> Option<f64> {
    (values.len() >= 2).then(|| variance_of_some(values))
}

/// The root of the mean of the squares of `values`: of the scores of a model's values, its
/// score ([`Judgement::score`](crate::Judgement::score)). `None` without a value. Of finite
/// values it is finite, also where their squares are not.
///
/// ```
/// use taktsim_stats::root_mean_square;
///
/// // (1 + 49) / 2 = 25.
/// assert_eq!(root_mean_square(&[1.0, 7.0]), Some(5.0));
/// assert_eq!(root_mean_square(&[]), None);
/// assert_eq!(root_mean_square(&[1e200, 1e200]), Some(1e200));
/// ```
#[must_use]
pub fn root_mean_square(values: &[f64]) -> Option<f64> {
    let of = |scale: f64| {
        let squares: Vec<f64> = values.iter().map(|v| (v / scale) * (v / scale)).collect();
        mean(&squares).map(|m| m.sqrt() * scale)
    };
    let root = of(1.0)?;
    if root.is_finite() {
        return Some(root);
    }
    of(values.iter().fold(0.0, |most, v| v.abs().max(most)))
}

/// [`mean`] where there is a value.
pub(crate) fn mean_of_some(values: &[f64]) -> f64 {
    (values.iter().sum::<f64>() + 0.0) / number(values.len())
}

/// [`variance`] where there are two values.
pub(crate) fn variance_of_some(values: &[f64]) -> f64 {
    let centre = mean_of_some(values);
    let squares: f64 = values.iter().map(|v| (v - centre) * (v - centre)).sum();
    squares / (number(values.len()) - 1.0)
}

#[allow(clippy::cast_precision_loss)] // A count of runs, shifts or periods: exact.
fn number(count: usize) -> f64 {
    count as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sum_is_in_the_order_of_the_values() {
        // 1e16 + 1 is 1e16, so the order shows.
        assert_eq!(mean(&[1e16, 1.0, -1e16]), Some(0.0));
        assert_eq!(mean(&[1e16, -1e16, 3.0]), Some(1.0));
    }

    #[test]
    fn a_mean_of_zero_has_no_sign() {
        let zero = mean(&[-0.0, -0.0]).unwrap();
        assert!(zero.is_sign_positive());
    }

    #[test]
    fn a_variance_by_hand() {
        // Mean 5; squares 9 + 1 + 1 + 1 + 0 + 0 + 4 + 16 = 32, by 7.
        let values = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0];
        assert_eq!(variance(&values), Some(32.0 / 7.0));
        assert_eq!(variance(&[]), None);
    }
}
