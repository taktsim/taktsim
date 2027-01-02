//! How sure the fitted factors are (ADR-0073 §3).

use libm::exp;
use taktsim_stats::{ConfidenceLevel, StudentT};

use crate::check::{Check, Places};
use crate::linear::{growth, normal, solve};
use crate::{Bounds, CalibrateError};

/// Keeps the equations solvable where two factors do the same. Far below what any check tells.
const TINY: f64 = 1e-6;

/// The most a factor's interval may widen because the other factors are free too. Beyond it the
/// checks do not tell it from them (ADR-0073 §3).
///
/// ```
/// assert_eq!(taktsim_calibrate::MOST_GROWTH, 10.0);
/// ```
pub const MOST_GROWTH: f64 = 10.0;

/// A limit is ruled out only if the equations read at least this share of the way to it, as a
/// logarithm, from what the model gives there. Less, and the checks have stopped reacting to
/// the factor on the way (ADR-0073 §3).
///
/// ```
/// assert_eq!(taktsim_calibrate::LEAST_OF_THE_WAY, 0.25);
/// ```
pub const LEAST_OF_THE_WAY: f64 = 0.25;

/// How sure each fitted factor is.
///
/// ```
/// use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, search};
///
/// let fitted = search(&[Bounds::new(0.5, 2.0)?], |f| {
///     let check = Check::new(&[Some(30.0 * f[0])], &[Some(32.0), Some(33.0), Some(34.0)])?;
///     Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
/// })?;
/// let (from, to) = fitted.certainty().unwrap().intervals()[0];
/// assert!(from < 1.1 && 1.1 < to); // 33 / 30, and how sure
/// # Ok::<(), CalibrateError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Certainty {
    told_by: Vec<Option<usize>>,
    growth: Vec<f64>,
    intervals: Vec<(f64, f64)>,
    stops_mattering: Vec<usize>,
    covariance: Vec<Vec<f64>>,
    slopes: Vec<Vec<f64>>,
    seen: Vec<Option<Seen>>,
}

/// Where a search saw what a factor does: two of its caller's answers, which differ in this
/// factor alone. A caller that kept more of its model than the checks can read there what else
/// the factor changes; see [`Certainty::growth_with`].
///
/// ```
/// use taktsim_calibrate::Seen;
///
/// let seen = Seen { from: 4, to: 6, moved: 0.0953 }; // a tenth more, as a logarithm
/// assert_ne!(seen.from, seen.to);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    /// The answer that the factor was changed in, counted from 0: that of the last place the
    /// slopes were read at.
    pub from: u32,
    /// The answer with this factor changed.
    pub to: u32,
    /// How far, as the difference of its logarithms.
    pub moved: f64,
}

/// The certainty as the slopes at the end have it, and what it takes to hold it against the
/// limits of the factors.
pub(crate) struct Estimate {
    pub(crate) certainty: Certainty,
    half_widths: Vec<f64>,
    /// Per check: what the factors do if its gap is one standard error more.
    moves: Vec<Vec<f64>>,
}

impl Estimate {
    /// From the checks at the end, and how each of them, in its standard errors, changes with
    /// the logarithm of each factor.
    pub(crate) fn new(
        at: &[f64],
        checks: &[Check],
        slopes: &[Vec<f64>],
        seen: &[Option<Seen>],
    ) -> Result<Self, CalibrateError> {
        let all: Vec<usize> = (0..at.len()).collect();
        let by_checks = normal(slopes, &all);
        let moves = moves(&by_checks, slopes);
        let covariance = covariance(&moves, all.len(), checks);
        let told_by: Vec<Option<usize>> = all.iter().map(|&i| most(slopes, i)).collect();
        let t = told_by
            .iter()
            .map(|&by| {
                let t = StudentT::new(degrees_of_freedom(checks, by))?;
                Ok(t.critical_value(ConfidenceLevel::DEFAULT))
            })
            .collect::<Result<Vec<f64>, CalibrateError>>()?;
        let growth: Vec<f64> = all.iter().map(|&i| growth(slopes, i)).collect();
        let half_width = |&i: &usize| {
            if growth[i].is_finite() {
                t[i] * covariance[i][i].sqrt()
            } else {
                f64::INFINITY
            }
        };
        let half_widths: Vec<f64> = all.iter().map(half_width).collect();
        let ends = at.iter().zip(&half_widths);
        Ok(Self {
            certainty: Certainty {
                told_by,
                growth,
                intervals: ends
                    .map(|(at, half)| (exp(at - half), exp(at + half)))
                    .collect(),
                stops_mattering: Vec::new(),
                covariance,
                slopes: slopes.to_vec(),
                seen: seen.to_vec(),
            },
            half_widths,
            moves,
        })
    }

    /// Takes the interval of factor `i` to `limit` if the checks `there`, with the factor at that
    /// limit, do not rule it out. Where a line stops answering, the slopes at the end say too
    /// much: their equations, given the change from `here`, then read a move that is no longer
    /// than the half-width, or less than a share of the `way` there, [`LEAST_OF_THE_WAY`].
    pub(crate) fn try_limit(
        &mut self,
        i: usize,
        (limit, way): (f64, f64),
        here: &[Check],
        there: &[Check],
    ) {
        let changes = here.iter().zip(there);
        let read: f64 = changes
            .zip(&self.moves)
            .map(|((here, there), moves)| here.in_errors(there.gap() - here.gap()) * moves[i])
            .sum();
        if read.abs() <= self.half_widths[i] || read / way < LEAST_OF_THE_WAY {
            self.leave_open(i, limit);
        }
    }

    /// Takes the interval of factor `i` to `limit`, which nothing rules out.
    pub(crate) fn leave_open(&mut self, i: usize, limit: f64) {
        let (from, to) = &mut self.certainty.intervals[i];
        *from = from.min(limit);
        *to = to.max(limit);
        if !self.certainty.stops_mattering.contains(&i) {
            self.certainty.stops_mattering.push(i);
        }
    }
}

impl Certainty {
    /// For each factor how many times wider its interval is because the other factors are free
    /// too: 1 if none of them does anything like it, without end if they can make up for it
    /// wholly, or if no check reacts to it. Neither the bounds nor the amount of data are in it.
    ///
    /// ```
    /// use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, search};
    ///
    /// // Two stations in turn, and only their sum is measured.
    /// let fitted = search(&[Bounds::new(0.5, 2.0)?; 2], |f| {
    ///     let sum = 30.0 * f[0] + 30.0 * f[1];
    ///     let check = Check::new(&[Some(sum - 1.0), Some(sum + 1.0)], &[Some(65.0), Some(67.0)])?;
    ///     Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    /// })?;
    /// assert_eq!(fitted.certainty().unwrap().growth(), [f64::INFINITY; 2]);
    /// assert_eq!(fitted.not_told(), [0, 1]); // each could be it
    /// # Ok::<(), CalibrateError>(())
    /// ```
    #[must_use]
    pub fn growth(&self) -> &[f64] {
        &self.growth
    }

    /// For each factor where the search saw last what it does; `None` if the model gave no value
    /// with it changed.
    ///
    /// ```
    /// # use taktsim_calibrate::Certainty;
    /// fn can_be_asked_for_more(sure: &Certainty) -> bool { sure.seen().iter().all(Option::is_some) }
    /// ```
    #[must_use]
    pub fn seen(&self) -> &[Option<Seen>] {
        &self.seen
    }

    /// The [`growth`](Self::growth) if there were `more` checks: for each how it, in its
    /// standard errors, changes with the logarithm of each factor. So a caller finds the check
    /// that would tell two factors apart.
    ///
    /// ```
    /// use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, search};
    ///
    /// // Two stations in turn, and only their sum is measured.
    /// let fitted = search(&[Bounds::new(0.5, 2.0)?; 2], |f| {
    ///     let sum = 30.0 * f[0] + 30.0 * f[1];
    ///     let check = Check::new(&[Some(sum - 1.0), Some(sum + 1.0)], &[Some(65.0), Some(67.0)])?;
    ///     Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    /// })?;
    /// let sure = fitted.certainty().unwrap();
    /// // A check of the first alone tells both.
    /// assert!(sure.growth_with(&[vec![30.0, 0.0]]).iter().all(|&growth| growth < 10.0));
    /// assert_eq!(sure.growth_with(&[]), sure.growth());
    /// # Ok::<(), CalibrateError>(())
    /// ```
    #[must_use]
    pub fn growth_with(&self, more: &[Vec<f64>]) -> Vec<f64> {
        let all: Vec<Vec<f64>> = self.slopes.iter().chain(more).cloned().collect();
        (0..self.growth.len()).map(|i| growth(&all, i)).collect()
    }

    /// Whether factor `i` is not told: its growth is above [`MOST_GROWTH`], or its interval
    /// covers all that it may be.
    pub(crate) fn not_told(&self, i: usize, bounds: Bounds) -> bool {
        let (from, to) = self.intervals[i];
        self.growth[i] > MOST_GROWTH || (from <= bounds.lower() && to >= bounds.upper())
    }

    /// Whether the interval of factor `i` reaches a bound.
    pub(crate) fn reaches(&self, i: usize, bounds: Bounds) -> bool {
        let (from, to) = self.intervals[i];
        from <= bounds.lower() || to >= bounds.upper()
    }

    /// For each factor the check, by position, that changes most with it, in its standard
    /// errors; `None` if none does.
    ///
    /// ```
    /// # use taktsim_calibrate::Certainty;
    /// fn because_of(sure: &Certainty, factor: usize) -> Option<usize> { sure.told_by()[factor] }
    /// ```
    #[must_use]
    pub fn told_by(&self) -> &[Option<usize>] {
        &self.told_by
    }

    /// For each factor its 95 % interval, from how much the periods and the runs differ among
    /// themselves. It goes to a bound that the checks do not rule out when the factor is tried
    /// there.
    ///
    /// ```
    /// # use taktsim_calibrate::Certainty;
    /// fn width(sure: &Certainty, factor: usize) -> f64 {
    ///     let (from, to) = sure.intervals()[factor];
    ///     to - from
    /// }
    /// ```
    #[must_use]
    pub fn intervals(&self) -> &[(f64, f64)] {
        &self.intervals
    }

    /// The factors, by position, with a bound that the slopes rule out and the model, tried
    /// there, does not: somewhere on the way the checks stop reacting to them, or the model gives
    /// no value there. The intervals of
    /// the other factors may then be too narrow as well, since they rest on the same slopes.
    /// Every factor whose interval reaches a bound, for whatever reason, is in
    /// [`Fitted::at_bound`](crate::Fitted::at_bound).
    ///
    /// ```
    /// # use taktsim_calibrate::Certainty;
    /// fn others_may_be_less_sure(sure: &Certainty) -> bool { !sure.stops_mattering().is_empty() }
    /// ```
    #[must_use]
    pub fn stops_mattering(&self) -> &[usize] {
        &self.stops_mattering
    }

    /// The covariance of the logarithms of the factors: how they depend on each other.
    ///
    /// ```
    /// # use taktsim_calibrate::Certainty;
    /// fn together(sure: &Certainty) -> f64 {
    ///     let c = sure.covariance();
    ///     c[0][1] / (c[0][0] * c[1][1]).sqrt()
    /// }
    /// ```
    #[must_use]
    pub fn covariance(&self) -> &[Vec<f64>] {
        &self.covariance
    }
}

/// The check that changes most with factor `i`.
fn most(slopes: &[Vec<f64>], i: usize) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (check, row) in slopes.iter().enumerate() {
        let size = row[i].abs();
        if size > best.map_or(0.0, |(_, most)| most) {
            best = Some((check, size));
        }
    }
    best.map(|(check, _)| check)
}

/// One less than the periods in which the check that tells most of a factor has a value, which
/// are all of them for most checks (ADR-0073 §3). Where it has a single one, its spread is that
/// of the runs, and so is their number, up to that of the periods if there are several.
fn degrees_of_freedom(checks: &[Check], told_by: Option<usize>) -> u32 {
    let values = told_by.and_then(|by| checks.get(by)).map_or(1, |check| {
        let (periods, all) = (check.measured().count, check.measured().values.len());
        match (periods, u32::try_from(all).unwrap_or(u32::MAX)) {
            (1, 1) => check.simulated().count,
            (1, all) => check.simulated().count.min(all),
            (periods, _) => periods,
        }
    });
    values.saturating_sub(1).max(1)
}

/// One side of a check.
type Side = fn(&Check) -> &Places;

/// One move per check: what the factors do if its gap is one standard error more. Empty if the
/// equations have no solution.
fn moves(by_checks: &[Vec<f64>], slopes: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let mut solvable = by_checks.to_vec();
    for (i, row) in solvable.iter_mut().enumerate() {
        row[i] += TINY;
    }
    let all: Option<Vec<_>> = slopes.iter().map(|row| solve(&solvable, row)).collect();
    all.unwrap_or_default()
}

/// How much the factors would change had other periods been measured, and other seeds run.
/// Each period moves them by H times what it is off the mean of all, `H = A⁻¹Jᵀ`; the spread of
/// these moves counts all checks of a period together, which hang together.
fn covariance(moves: &[Vec<f64>], factors: usize, checks: &[Check]) -> Vec<Vec<f64>> {
    let n = factors;
    if moves.is_empty() {
        return vec![vec![f64::INFINITY; n]; n];
    }
    let mut sum = vec![vec![0.0; n]; n];
    let sides: [(Side, Side); 2] = [
        (Check::measured, Check::simulated),
        (Check::simulated, Check::measured),
    ];
    for (side, other) in sides {
        let places = checks.first().map_or(0, |check| side(check).values.len());
        let count = f64::from(u32::try_from(places).unwrap_or(u32::MAX));
        for place in 0..places {
            let mut change = vec![0.0; n];
            for (check, moves) in checks.iter().zip(moves) {
                let here = side(check);
                if let Some(value) = here.values[place] {
                    let off = check.in_errors(value - here.mean);
                    let weight = count / f64::from(here.count);
                    add(&mut change, moves, off * weight);
                }
            }
            if places > 1 {
                add_square(&mut sum, &change, 1.0 / (count * (count - 1.0)));
            }
        }
        // A single value shows no spread; it is taken to vary as the other side does.
        for (check, moves) in checks.iter().zip(moves) {
            if side(check).count == 1 {
                let spread = check.in_errors(other(check).deviation);
                add_square(&mut sum, moves, spread * spread);
            }
        }
    }
    sum
}

fn add(to: &mut [f64], what: &[f64], times: f64) {
    for (to, what) in to.iter_mut().zip(what) {
        *to += what * times;
    }
}

/// Adds `of` · `of`ᵀ, `times` as much.
fn add_square(to: &mut [Vec<f64>], of: &[f64], times: f64) {
    for (row, a) in to.iter_mut().zip(of) {
        for (cell, b) in row.iter_mut().zip(of) {
            *cell += a * b * times;
        }
    }
}
