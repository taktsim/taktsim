//! Numbers for a person (ADR-0049 §3): a share in percent, a time in the largest
//! sensible unit, a number with the digits its error bar allows. The documents, the
//! store and `--format json` keep every digit; rounding happens only in a text view.
//!
//! Two roundings. With its `±` printed ([`number`], [`percent`], [`duration`]), a
//! value keeps the error bar's first significant digit, two if that digit is a 1.
//! Without it ([`rounded`], [`percent_rounded`], [`duration_rounded`]), as the plain
//! views print a value, it keeps only the place of the error bar's first digit, and
//! never more than three significant digits: the digits a reader can act on. Beside
//! measured data (`places_kept`), it keeps two digits at least.

use taktsim_units::{Ratio, SimDuration};

use crate::result::{Accuracy, AccuracyKind, SamplingInterval};
use crate::vocabulary::MetricUnit;

/// Nanoseconds in a second, a minute and an hour.
const SECOND: u64 = 1_000_000_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
/// The most decimal places a number is shown with, either way.
pub(crate) const MAX_DECIMALS: i32 = 12;
/// The most significant digits a value without its error bar keeps.
const PLAIN_DIGITS: i32 = 3;

/// The interval a statement gives, if it has a width above zero to print as a `±`.
pub(super) fn error_bar(statement: &Accuracy) -> Option<&SamplingInterval> {
    match &statement.kind {
        AccuracyKind::Sampling(interval)
            if interval.half_width > 0.0 && interval.half_width.is_finite() =>
        {
            Some(interval)
        }
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Binomial { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    }
}

/// The half-width of a value's interval, if it has one above zero.
pub(super) fn half_width(accuracy: &[Accuracy]) -> Option<f64> {
    accuracy.iter().find_map(error_bar).map(|i| i.half_width)
}

/// How a value of a unit is written for people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reads<'a> {
    /// In percent.
    Share,
    /// In the largest sensible unit of time.
    Time,
    /// Per hour; the words beside it say of what.
    Rate,
    /// As a number alone, where the words beside it say what is counted.
    Number,
    /// With its unit.
    Named(&'a str),
}

/// How a value in `unit` is written for people.
pub(super) fn reads(unit: &MetricUnit) -> Reads<'_> {
    match unit {
        MetricUnit::Share => Reads::Share,
        MetricUnit::Seconds => Reads::Time,
        MetricUnit::ItemsPerSecond => Reads::Rate,
        MetricUnit::Items | MetricUnit::Orders => Reads::Number,
        MetricUnit::Outcomes | MetricUnit::Setups | MetricUnit::Stops => {
            Reads::Named(unit.as_str())
        }
        MetricUnit::Other(word) if word.is_empty() || word == "1" => Reads::Number,
        MetricUnit::Other(_) if unit.per_second().is_some() => Reads::Rate,
        MetricUnit::Other(word) => Reads::Named(word),
    }
}

/// What a value in `unit` is multiplied by to print it: a share as percent, a rate per
/// hour.
pub(super) fn scale(unit: &MetricUnit) -> f64 {
    match reads(unit) {
        Reads::Share => 100.0,
        Reads::Rate => 3600.0,
        Reads::Time | Reads::Number | Reads::Named(_) => 1.0,
    }
}

/// The decimal places that show `half_width` to one significant digit, two if that
/// digit would be a 1: `0.96` → 1 (`1.0`), `14.05` → 0 (`14`), `61.8` → -1 (`60`).
/// Read from Rust's own decimal rendering, so no platform math is involved.
///
/// ```
/// use taktsim_run::text::numbers::decimals_for;
///
/// assert_eq!(decimals_for(0.96), Some(1));
/// assert_eq!(decimals_for(61.8), Some(-1));
/// ```
#[must_use]
pub fn decimals_for(half_width: f64) -> Option<i32> {
    let text = format!("{half_width:.1e}");
    let (mantissa, exponent) = text.split_once('e')?;
    let mantissa: f64 = mantissa.parse().ok()?;
    let exponent: i32 = exponent.parse().ok()?;
    let decimals = if mantissa < 2.0 {
        1 - exponent
    } else {
        -exponent
    };
    Some(decimals.clamp(-MAX_DECIMALS, MAX_DECIMALS))
}

/// The decimal place of the first significant digit of `x`: `1.3` → 0, `13` → -1,
/// `0.04` → 2, after rounding to that digit (`0.96` → 0). `None` for zero and for a
/// number that is not finite.
#[must_use]
pub(crate) fn first_digit(x: f64) -> Option<i32> {
    if x == 0.0 || !x.is_finite() {
        return None;
    }
    let text = format!("{:.0e}", x.abs());
    let (_, exponent) = text.split_once('e')?;
    let exponent: i32 = exponent.parse().ok()?;
    Some((-exponent).clamp(-MAX_DECIMALS, MAX_DECIMALS))
}

/// `x` with `decimals` places; a negative count rounds to tens, hundreds and so on.
#[must_use]
pub(crate) fn fixed(x: f64, decimals: i32) -> String {
    let text = if let Ok(places) = usize::try_from(decimals) {
        format!("{x:.places$}")
    } else {
        let mut step = 1.0_f64;
        for _ in 0..decimals.unsigned_abs() {
            step *= 10.0;
        }
        format!("{:.0}", (x / step).round() * step)
    };
    // No `-0` for a small negative number.
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
        Some(_) | None => text,
    }
}

/// `x` with up to `decimals` places and no trailing zeros: `95`, `0.1`, and `0`, not `-0`.
#[must_use]
pub(crate) fn trimmed(x: f64, decimals: u8) -> String {
    let text = fixed(x, i32::from(decimals));
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// A number without an error bar: whole from 100, one decimal from 1, otherwise one
/// significant digit, two if that digit would be a 1 (`0.9`, `0.012`).
///
/// ```
/// use taktsim_run::text::numbers::number_plain;
///
/// assert_eq!(number_plain(54.75), "54.8");
/// assert_eq!(number_plain(0.0123), "0.012");
/// ```
#[must_use]
pub fn number_plain(x: f64) -> String {
    let size = x.abs();
    if size == 0.0 {
        return "0".to_owned();
    }
    if !x.is_finite() {
        return x.to_string();
    }
    let text = if size >= 100.0 {
        fixed(x, 0)
    } else if size >= 1.0 {
        fixed(x, 1)
    } else {
        fixed(x, decimals_for(size).map_or(2, |d| d.max(0)))
    };
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

/// A number, with `± half_width` rounded to it if there is one.
///
/// ```
/// use taktsim_run::text::numbers::number;
///
/// assert_eq!(number(54.5875, Some(0.8627)), "54.6 ± 0.9");
/// assert_eq!(number(438.0, None), "438");
/// ```
#[must_use]
pub fn number(x: f64, half_width: Option<f64>) -> String {
    match half_width.and_then(|h| decimals_for(h).map(|d| (h, d))) {
        Some((h, d)) => format!("{} ± {}", fixed(x, d), fixed(h, d)),
        None => number_plain(x),
    }
}

/// The places a value without its error bar keeps: those of the error bar's first
/// digit, and no more than three significant digits of the value.
pub(crate) fn plain_places(x: f64, half_width: f64) -> Option<i32> {
    let by_error = first_digit(half_width)?;
    let by_size = first_digit(x).map_or(by_error, |d| d + PLAIN_DIGITS - 1);
    Some(by_error.min(by_size))
}

/// The places `x` keeps where `places` are asked for, as `compare` prints it: at least
/// two of its significant digits, whatever its error bar, and at most three. What was
/// counted is a fact of the data, and its reader knows it: 15 stops are not 20. `None`
/// for zero, which has no such digit.
pub(super) fn places_kept(x: f64, places: i32) -> Option<i32> {
    let most = first_digit(x)? + PLAIN_DIGITS - 1;
    let text = format!("{x:.1e}");
    let (_, exponent) = text.split_once('e')?;
    let least = (1 - exponent.parse::<i32>().ok()?).min(MAX_DECIMALS);
    Some(places.min(most).max(least))
}

/// A number without its error bar, as a plain view prints it: to the place of the
/// error bar's first digit and at most three significant digits; with no error bar,
/// as [`number_plain`].
///
/// ```
/// use taktsim_run::text::numbers::rounded;
///
/// assert_eq!(rounded(54.21, Some(1.04)), "54");
/// assert_eq!(rounded(54.21, Some(0.04)), "54.2");
/// assert_eq!(rounded(2.113, Some(0.16)), "2.1");
/// assert_eq!(rounded(54.21, None), "54.2");
/// ```
#[must_use]
pub fn rounded(x: f64, half_width: Option<f64>) -> String {
    match half_width
        .filter(|h| *h > 0.0)
        .and_then(|h| plain_places(x, h))
    {
        Some(places) => fixed(x, places),
        None => number_plain(x),
    }
}

/// A share in whole percent, `<1 %` and `>99 %` near the ends, or with an error bar.
///
/// ```
/// use taktsim_run::text::numbers::percent;
/// use taktsim_units::Ratio;
///
/// let share = |p: f64| Ratio::from_percent(p).unwrap();
/// assert_eq!(percent(share(60.87), Some(share(0.96))), "60.9 ± 1.0 %");
/// assert_eq!(percent(share(99.6), None), ">99 %");
/// ```
#[must_use]
pub fn percent(share: Ratio, half_width: Option<Ratio>) -> String {
    let p = share.as_percent();
    match half_width
        .map(Ratio::as_percent)
        .and_then(|h| decimals_for(h).map(|d| (h, d)))
    {
        Some((h, d)) => format!("{} ± {} %", fixed(p, d), fixed(h, d)),
        None => whole_percent(p),
    }
}

/// Percent `p` in whole percent, `<1 %` and `>99 %` near the ends.
fn whole_percent(p: f64) -> String {
    if p == 0.0 {
        "0 %".to_owned()
    } else if p > 0.0 && p < 1.0 {
        "<1 %".to_owned()
    } else if p > 99.0 && p < 100.0 {
        ">99 %".to_owned()
    } else {
        format!("{} %", fixed(p, 0))
    }
}

/// A share without its error bar, as a plain view prints it: in whole percent, `<1 %`
/// and `>99 %` near the ends, whatever its error bar. Coarser rounding could print
/// `0 %` for a value that is not, and a person reads a share in whole percent.
///
/// ```
/// use taktsim_run::text::numbers::percent_rounded;
///
/// assert_eq!(percent_rounded(0.6789), "68 %");
/// assert_eq!(percent_rounded(0.003), "<1 %");
/// assert_eq!(percent_rounded(0.0), "0 %");
/// ```
#[must_use]
pub fn percent_rounded(share: f64) -> String {
    whole_percent(share * 100.0)
}

/// A share in percent with `places` decimal places, whatever its size: for a value
/// that must not print as another does.
pub(crate) fn percent_places(share: f64, places: i32) -> String {
    format!("{} %", fixed(share * 100.0, places))
}

/// `n` rounded to a multiple of `step`, half up.
fn round_to(n: u64, step: u64) -> u64 {
    let rest = n % step;
    let down = n - rest;
    if rest >= step - rest {
        down.saturating_add(step)
    } else {
        down
    }
}

/// The step, in nanoseconds, of `decimals` places of a second.
fn step_of(decimals: i32) -> u64 {
    let exponent = u32::try_from(9 - decimals.clamp(-9, 9)).unwrap_or(0);
    10_u64.checked_pow(exponent).unwrap_or(1)
}

/// A time already rounded to `step` nanoseconds: `1 h 5 min`, `2 min 30 s`, `35 s`,
/// `1.3 s`.
fn compound(n: u64, step: u64) -> String {
    if n >= HOUR && step >= MINUTE {
        let minutes = round_to(n, MINUTE) / MINUTE;
        let (hours, minutes) = (minutes / 60, minutes % 60);
        return if minutes == 0 {
            format!("{hours} h")
        } else {
            format!("{hours} h {minutes} min")
        };
    }
    let seconds = |n: u64| {
        let places = (0..9_u8)
            .find(|&p| step >= step_of(i32::from(p)))
            .map_or(9, usize::from);
        let whole = n / SECOND;
        if places == 0 {
            return whole.to_string();
        }
        let fraction = format!("{:09}", n % SECOND);
        format!("{whole}.{}", fraction.get(..places).unwrap_or(&fraction))
    };
    // From an hour with a step under a minute, such as `1 h 0 min 30 s ± 2 s`: the
    // value keeps the seconds its error bar asks for, so the printed interval holds
    // the value the JSON states.
    if n >= HOUR {
        let (hours, rest) = (n / HOUR, n % HOUR);
        let (minutes, rest) = (rest / MINUTE, rest % MINUTE);
        return if rest == 0 && minutes == 0 {
            format!("{hours} h")
        } else if rest == 0 {
            format!("{hours} h {minutes} min")
        } else {
            format!("{hours} h {minutes} min {} s", seconds(rest))
        };
    }
    if n >= MINUTE {
        let rest = n % MINUTE;
        if rest == 0 {
            format!("{} min", n / MINUTE)
        } else {
            format!("{} min {} s", n / MINUTE, seconds(rest))
        }
    } else {
        format!("{} s", seconds(n))
    }
}

/// A time without an error bar: to the minute from an hour, to the second from ten
/// seconds, then a tenth of a second, then two significant digits.
///
/// ```
/// use taktsim_run::text::numbers::duration_plain;
/// use taktsim_units::SimDuration;
///
/// assert_eq!(duration_plain(SimDuration::from_secs_f64(150.09)?), "2 min 30 s");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[must_use]
pub fn duration_plain(time: SimDuration) -> String {
    let n = time.as_nanos();
    let step = if n == 0 {
        return "0 s".to_owned();
    } else if n >= HOUR {
        MINUTE
    } else if n >= 10 * SECOND {
        SECOND
    } else if n >= SECOND {
        SECOND / 10
    } else {
        // Two significant digits: one below the first.
        10_u64
            .checked_pow(n.ilog10().saturating_sub(1))
            .unwrap_or(1)
    };
    compound(round_to(n, step), step)
}

/// A time, with `± half_width` rounded to it if there is one.
///
/// ```
/// use taktsim_run::text::numbers::duration;
/// use taktsim_units::SimDuration;
///
/// let secs = |x: f64| SimDuration::from_secs_f64(x);
/// assert_eq!(duration(secs(12.34)?, Some(secs(0.5)?)), "12.3 s ± 0.5 s");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[must_use]
pub fn duration(time: SimDuration, half_width: Option<SimDuration>) -> String {
    let rounded = half_width.filter(|h| *h > SimDuration::ZERO).and_then(|h| {
        let step = step_of(decimals_for(h.as_secs_f64())?);
        let h = round_to(h.as_nanos(), step);
        Some((h, step))
    });
    match rounded {
        Some((h, step)) => format!(
            "{} ± {}",
            compound(round_to(time.as_nanos(), step), step),
            compound(h, step)
        ),
        None => duration_plain(time),
    }
}

/// A time without its error bar, as a plain view prints it: to the place of the error
/// bar's first digit and at most three significant digits of its seconds; with no
/// error bar, as [`duration_plain`].
///
/// ```
/// use taktsim_run::text::numbers::duration_rounded;
/// use taktsim_units::SimDuration;
///
/// let secs = |x: f64| SimDuration::from_secs_f64(x);
/// assert_eq!(duration_rounded(secs(140.19)?, Some(secs(13.0)?)), "2 min 20 s");
/// assert_eq!(duration_rounded(secs(248.43)?, None), "4 min 8 s");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[must_use]
pub fn duration_rounded(time: SimDuration, half_width: Option<SimDuration>) -> String {
    let places = half_width
        .filter(|h| *h > SimDuration::ZERO)
        .and_then(|h| plain_places(time.as_secs_f64(), h.as_secs_f64()));
    match places {
        Some(places) => {
            let step = step_of(places);
            compound(round_to(time.as_nanos(), step), step)
        }
        None => duration_plain(time),
    }
}

/// A time to `places` decimal places of a second (a negative count rounds to tens of
/// seconds and so on), in the largest sensible unit: for a value that must not print
/// as another does.
pub(crate) fn duration_places(time: SimDuration, places: i32) -> String {
    let step = step_of(places);
    compound(round_to(time.as_nanos(), step), step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_zeros_and_a_minus_before_zero_are_left_out() {
        for (x, decimals, said) in [
            (99.375, 4, "99.375"),
            (95.0, 4, "95"),
            (100.0, 0, "100"),
            (47.952_07, 6, "47.95207"),
            (-1e-17, 6, "0"),
            (-0.5, 6, "-0.5"),
        ] {
            assert_eq!(trimmed(x, decimals), said);
        }
    }

    fn secs(x: f64) -> SimDuration {
        SimDuration::from_secs_f64(x).unwrap()
    }

    fn share(x: f64) -> Ratio {
        Ratio::from_percent(x).unwrap()
    }

    #[test]
    fn an_error_bar_sets_the_digits() {
        assert_eq!(decimals_for(0.96), Some(1));
        assert_eq!(decimals_for(14.05), Some(0));
        assert_eq!(decimals_for(61.8), Some(-1));
        assert_eq!(decimals_for(0.0999), Some(2));
        assert_eq!(decimals_for(1e-300), Some(MAX_DECIMALS));
        assert_eq!(number(436.7, Some(6.9)), "437 ± 7");
        assert_eq!(number(54.5875, Some(0.8627)), "54.6 ± 0.9");
        assert_eq!(number(2.1928, Some(0.1812)), "2.19 ± 0.18");
        assert_eq!(number(1234.0, Some(61.8)), "1230 ± 60");
        assert_eq!(fixed(1234.0, -1), "1230");
        assert_eq!(fixed(-0.04, 1), "0.0");
        assert_eq!(fixed(-0.4, -1), "0");
    }

    #[test]
    fn a_number_without_an_error_bar_keeps_a_few_digits() {
        assert_eq!(number_plain(0.0), "0");
        assert_eq!(number_plain(438.0), "438");
        assert_eq!(number_plain(54.75), "54.8");
        assert_eq!(number_plain(2.0), "2");
        assert_eq!(number_plain(0.903), "0.9");
        assert_eq!(number_plain(0.0123), "0.012");
        assert_eq!(number_plain(-3.25), "-3.2");
        assert_eq!(number_plain(f64::NAN), "NaN");
    }

    #[test]
    fn shares_are_percent_with_the_ends_kept_honest() {
        assert_eq!(percent(share(60.83), None), "61 %");
        assert_eq!(percent(share(0.0), None), "0 %");
        assert_eq!(percent(share(0.4), None), "<1 %");
        assert_eq!(percent(share(99.6), None), ">99 %");
        assert_eq!(percent(share(100.0), None), "100 %");
        assert_eq!(percent(share(60.87), Some(share(0.96))), "60.9 ± 1.0 %");
        assert_eq!(percent(share(4.56), Some(share(1.23))), "4.6 ± 1.2 %");
    }

    #[test]
    fn times_are_in_the_largest_sensible_unit() {
        assert_eq!(duration_plain(secs(150.09)), "2 min 30 s");
        assert_eq!(duration_plain(secs(94.59)), "1 min 35 s");
        assert_eq!(duration_plain(secs(120.2)), "2 min");
        assert_eq!(duration_plain(secs(8.0 * 3600.0)), "8 h");
        assert_eq!(duration_plain(secs(3900.0)), "1 h 5 min");
        assert_eq!(duration_plain(secs(3599.7)), "1 h");
        assert_eq!(duration_plain(secs(46.36)), "46 s");
        assert_eq!(duration_plain(secs(1.25)), "1.3 s");
        assert_eq!(duration_plain(secs(0.0123)), "0.012 s");
        assert_eq!(duration_plain(SimDuration::from_nanos(7)), "0.000000007 s");
        assert_eq!(duration_plain(SimDuration::ZERO), "0 s");
        assert_eq!(
            duration(secs(144.95), Some(secs(14.05))),
            "2 min 25 s ± 14 s"
        );
        assert_eq!(
            duration(secs(260.85), Some(secs(61.79))),
            "4 min 20 s ± 1 min"
        );
        assert_eq!(duration(secs(12.34), Some(secs(0.5))), "12.3 s ± 0.5 s");
        assert_eq!(duration(secs(12.34), Some(SimDuration::ZERO)), "12 s");
        // From an hour, a value keeps the seconds its error bar asks for, so the
        // printed interval holds it: 3630 s is not shown as `1 h 1 min ± 2 s`.
        assert_eq!(
            duration(secs(3630.0), Some(secs(2.0))),
            "1 h 0 min 30 s ± 2 s"
        );
        assert_eq!(
            duration(secs(4360.0), Some(secs(20.0))),
            "1 h 12 min 40 s ± 20 s"
        );
        assert_eq!(duration(secs(7200.0), Some(secs(5.0))), "2 h ± 5 s");
        assert_eq!(
            duration(secs(3900.0), Some(secs(90.0))),
            "1 h 5 min ± 1 min 30 s"
        );
    }

    /// Without its error bar, a value keeps the place of the error bar's first digit
    /// and at most three significant digits (ADR-0049 §3).
    #[test]
    fn a_value_without_its_error_bar_keeps_the_digits_that_matter() {
        assert_eq!(first_digit(13.0), Some(-1));
        assert_eq!(first_digit(0.96), Some(0));
        assert_eq!(first_digit(0.0), None);
        assert_eq!(first_digit(1.3), Some(0));
        assert_eq!(first_digit(0.04), Some(2));
        assert_eq!(first_digit(-250.0), Some(-2));
        assert_eq!(first_digit(f64::NAN), None);
        // Parts an hour: 54.2 ± 1.0 and the measured 53.4 ± 3.8.
        assert_eq!(rounded(54.21, Some(1.04)), "54");
        assert_eq!(rounded(53.45, Some(3.85)), "53");
        // Three significant digits at most, however narrow the error bar.
        assert_eq!(rounded(1234.5, Some(0.01)), "1230");
        assert_eq!(rounded(0.012_34, Some(0.000_01)), "0.0123");
        assert_eq!(rounded(5.0, Some(0.0)), "5");
        // Shares: whole percent, the ends kept honest.
        assert_eq!(percent_rounded(0.241_913), "24 %");
        assert_eq!(percent_rounded(0.086_646), "9 %");
        assert_eq!(percent_rounded(0.817_52), "82 %");
        assert_eq!(percent_rounded(0.999_1), ">99 %");
        assert_eq!(percent_rounded(0.004), "<1 %");
        assert_eq!(percent_rounded(1.0), "100 %");
        // Times: the lead times of the measured week.
        assert_eq!(
            duration_rounded(secs(140.190_58), Some(secs(13.0))),
            "2 min 20 s"
        );
        assert_eq!(
            duration_rounded(secs(248.427_68), Some(secs(45.26))),
            "4 min 10 s"
        );
        assert_eq!(
            duration_rounded(secs(3.0 * 3600.0 + 125.0), Some(secs(0.5))),
            "3 h 2 min"
        );
        assert_eq!(
            duration_rounded(secs(12.345), Some(SimDuration::ZERO)),
            "12 s"
        );
    }

    /// Two digits are kept however wide the error bar, three at most however narrow.
    #[test]
    fn two_or_three_digits_are_kept_of_what_is_compared() {
        for (x, places, kept) in [
            (15.0, -1, Some(0)),
            (15.0, 0, Some(0)),
            (15.0, 4, Some(1)),
            // Its first digit rounds up to 100, its first two do not.
            (96.0, -1, Some(0)),
            (99.7, -2, Some(-1)),
            (123.0, -2, Some(-1)),
            (1234.5, 2, Some(-1)),
            (1.24, 0, Some(1)),
            (-0.034, 1, Some(3)),
            // What a rounding error leaves of a zero.
            (1e-17, 1, Some(MAX_DECIMALS)),
            (0.0, 1, None),
            (f64::NAN, 1, None),
        ] {
            assert_eq!(places_kept(x, places), kept, "{x} to {places} places");
        }
    }

    /// A value that must not print as another does keeps the places asked for.
    #[test]
    fn a_value_can_keep_more_places() {
        assert_eq!(percent_places(0.0904, 1), "9.0 %");
        assert_eq!(percent_places(0.0886, 1), "8.9 %");
        assert_eq!(duration_places(secs(220.44), 1), "3 min 40.4 s");
        assert_eq!(duration_places(secs(3630.0), 0), "1 h 0 min 30 s");
        assert_eq!(duration_places(secs(42.0), -1), "40 s");
    }
}
