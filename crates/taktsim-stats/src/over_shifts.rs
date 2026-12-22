//! The judgement of one value over the compared shifts of a calendar (ADR-0037 §10,
//! amended by ADR-0042 §2 to §4).
//!
//! The plant's shifts are one realization of a run, so the measured side is one value,
//! ȳ, their mean, and each replication's simulated value is its mean over the same
//! shifts, x̄ᵢ. ADR-0037 §10 judged ȳ as one more draw of x̄ᵢ
//! (`prediction_from_simulated`); ADR-0042 adds the plant's spread beyond the model's:
//!
//! - over m ≥ 2 shifts and n ≥ 2 replications, c = (`s²_e` − (1 + 1/n) `s²_r`) / columns,
//!   with `s²_r` the model's interaction mean square and `s²_e` the spread of the plant
//!   around the model's shift levels, over single shifts up to 16 shifts and over
//!   ⌈√m⌉ batches of consecutive shifts from 17; when c > 0, SE² = (1 + 1/n) `s²_x̄` + c,
//!   Satterthwaite's degrees of freedom but never fewer than columns − 1 (ADR-0043),
//!   method `prediction_both_spreads`, the half-width never below
//!   `prediction_from_simulated`'s (whose method and degrees of freedom are reported
//!   when it wins);
//! - a model that holds the value constant (it draws nothing, or its replications are
//!   equal within rounding in every shift) is judged on the plant's spread alone over
//!   the same columns, `measured_only`;
//! - with one shift, one replication, or c ≤ 0, ADR-0037 §10's rule holds unchanged.
//!
//! A spread counts as zero when its standard deviation is below 10⁻⁹ · max(1, |x̄|).
//!
//! ```
//! use taktsim_stats::{Method, Probability, Shifts, judge_over_shifts};
//!
//! // Four replications over three shifts, and a plant that varies far more from
//! // shift to shift than any replication does.
//! let runs = vec![
//!     vec![10.0, 11.0, 9.0],
//!     vec![10.4, 10.9, 9.3],
//!     vec![9.8, 11.2, 9.1],
//!     vec![10.1, 10.8, 8.8],
//! ];
//! let plant = [13.0, 7.5, 10.0];
//! let alpha = Probability::new(0.05)?;
//! let j = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, alpha, 1)?;
//! let interval = j.interval().unwrap();
//! assert_eq!(interval.method(), Method::PredictionBothSpreads);
//! assert!(j.spread_ratio().unwrap() > 5.0);
//! assert!(j.spread().unwrap().varies_more());
//! # Ok::<(), taktsim_stats::StatsError>(())
//! ```

use crate::f_dist::upper_quantile as f_upper_quantile;
use crate::judge::{GapInterval, whole_df};
use crate::student_t::normal_upper_quantile;
use crate::{
    Basis, ConfidenceLevel, Judgement, Method, NotJudged, Probability, Side, StatsError, Summary,
    basis, judge,
};

/// Up to this many shifts the spreads are taken over single shifts; from one more,
/// over ⌈√m⌉ batches of consecutive shifts (ADR-0042 §2).
const SINGLE_SHIFTS_UP_TO: usize = 16;

/// A standard deviation below this times max(1, |x̄|) counts as zero (ADR-0042 §2).
const ROUNDING: f64 = 1e-9;

/// The smallest spread ratio that warns (ADR-0042 §3).
const RATIO_FLOOR: f64 = 1.5;

/// The smallest gap in lag-1 autocorrelation that warns (ADR-0042 §3).
const RUNS_FLOOR: f64 = 0.3;

/// The simulated side over the compared shifts J, in J's order.
///
/// ```
/// use taktsim_stats::Shifts;
///
/// let runs = vec![vec![0.21, 0.24], vec![0.19, 0.22]];
/// assert!(matches!(Shifts::Replications(&runs), Shifts::Replications(r) if r.len() == 2));
/// assert!(matches!(Shifts::Exact(&[0.05, 0.05]), Shifts::Exact(_)));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shifts<'a> {
    /// One row per replication, each with one value per shift of J. Only replications
    /// with a value in every shift of J belong here.
    Replications(&'a [Vec<f64>]),
    /// The model draws nothing: its exact value in each shift of J.
    Exact(&'a [f64]),
}

/// The two spreads over shifts and the warning's tests (ADR-0042 §3): the plant's
/// shift-to-shift spread around the model's shift levels against the model's own.
///
/// ```
/// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
///
/// // A fixed break: every replication gives the same share in every shift.
/// let runs = vec![vec![0.05, 0.05, 0.05]; 10];
/// let plant = [0.04, 0.07, 0.05];
/// let j = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, Probability::new(0.05)?, 1)?;
/// let spread = j.spread().unwrap();
/// assert!(spread.model_constant() && spread.varies_more());
/// assert_eq!(spread.ratio(), None);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShiftSpread {
    measured: f64,
    simulated: f64,
    ratio: Option<f64>,
    lag1: Option<(f64, f64)>,
    varies_more: bool,
    longer_runs: bool,
    model_constant: bool,
}

impl ShiftSpread {
    /// The plant's standard deviation from shift to shift around the model's shift
    /// levels, `s_e`.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let j = judge_over_shifts(Shifts::Exact(&[1.0, 1.0]), &[1.0, 3.0], 0.0, Probability::new(0.05)?, 1)?;
    /// // e = (0, 2): a standard deviation of √2.
    /// assert!((j.spread().unwrap().measured_spread() - 2f64.sqrt()).abs() < 1e-15);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn measured_spread(&self) -> f64 {
        self.measured
    }

    /// The model's: √((1 + 1/n) `s²_r`), the spread a plant that is one more run of the
    /// model would show around the model's shift levels; 0 when the model's shifts do
    /// not vary within a run.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let j = judge_over_shifts(Shifts::Exact(&[1.0, 1.0]), &[1.0, 3.0], 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.spread().unwrap().simulated_spread(), 0.0);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn simulated_spread(&self) -> f64 {
        self.simulated
    }

    /// The ratio q = `s_e` / √((1 + 1/n) `s²_r`); `None` when the model's shifts do not
    /// vary within a run.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let runs = vec![vec![1.0, 2.0], vec![2.0, 1.0]];
    /// let j = judge_over_shifts(Shifts::Replications(&runs), &[1.5, 1.5], 0.0, Probability::new(0.05)?, 1)?;
    /// assert_eq!(j.spread().unwrap().ratio(), Some(0.0)); // the plant does not vary
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn ratio(&self) -> Option<f64> {
        self.ratio
    }

    /// The lag-1 autocorrelations around the model's shift levels: the plant's, and
    /// the model's pooled over its replications; `None` when either side does not vary.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let runs = vec![vec![1.0, 2.0, 1.5], vec![2.0, 1.0, 1.4], vec![1.6, 1.4, 1.2]];
    /// let j = judge_over_shifts(Shifts::Replications(&runs), &[1.0, 2.0, 1.2], 0.0, Probability::new(0.05)?, 1)?;
    /// let (plant, model) = j.spread().unwrap().lag1().unwrap();
    /// assert!(plant.abs() <= 1.0 && model.abs() <= 1.0);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn lag1(&self) -> Option<(f64, f64)> {
        self.lag1
    }

    /// The first test of the warning: the plant varies clearly more than the model,
    /// q² beyond the F quantile at α/(2k) and q ≥ 1.5; or the model's shifts do not
    /// vary within a run while the plant's do.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let j = judge_over_shifts(Shifts::Exact(&[1.0, 1.0]), &[1.0, 3.0], 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(j.spread().unwrap().varies_more());
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn varies_more(&self) -> bool {
        self.varies_more
    }

    /// The second test: the plant's lag-1 autocorrelation exceeds the model's by more
    /// than max(z(1 − α/(2k)) / √m, 0.3), so its shifts run in longer stretches.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let j = judge_over_shifts(Shifts::Exact(&[1.0, 1.0]), &[1.0, 3.0], 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(!j.spread().unwrap().longer_runs());
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn longer_runs(&self) -> bool {
        self.longer_runs
    }

    /// Whether `compare.measured_varies_more` warns: either test passes.
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let j = judge_over_shifts(Shifts::Exact(&[1.0, 1.0]), &[1.0, 1.0], 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(!j.spread().unwrap().warns()); // the plant does not vary either
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn warns(&self) -> bool {
        self.varies_more || self.longer_runs
    }

    /// Whether the model holds the value constant: it draws nothing, or its
    /// replications are equal within rounding in every shift (ADR-0042 §4).
    ///
    /// ```
    /// use taktsim_stats::{Probability, Shifts, judge_over_shifts};
    ///
    /// let j = judge_over_shifts(Shifts::Exact(&[1.0, 1.0]), &[1.0, 3.0], 0.0, Probability::new(0.05)?, 1)?;
    /// assert!(j.spread().unwrap().model_constant());
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    #[must_use]
    pub const fn model_constant(&self) -> bool {
        self.model_constant
    }
}

/// Judges the gap between the simulated values over the compared shifts and the
/// plant's values over the same shifts (`measured`, in J's order) against `threshold`,
/// at `alpha` for the whole comparison of `judged` values with an interval
/// (ADR-0037 §10, amended by ADR-0042). The warning's tests run at α/(2k) each.
///
/// # Errors
///
/// [`StatsError::NotFinite`] for a value that is not finite;
/// [`StatsError::InvalidThreshold`] for a threshold below 0 or not finite;
/// [`StatsError::UnequalLengths`] for a replication or an exact side without one value
/// per measured shift; [`StatsError::Zero`] for `judged` = 0 when an interval is
/// needed; [`StatsError::TooSmall`] when α/k is too small to compute;
/// [`StatsError::Overflow`] for values whose spreads overflow.
///
/// ```
/// use taktsim_stats::{Method, Probability, Shifts, judge_over_shifts};
///
/// let alpha = Probability::new(0.05)?;
/// // The plant varies as the model does: ADR-0037 §10's interval, unchanged.
/// let runs = vec![vec![10.0, 12.0], vec![11.0, 10.0], vec![9.0, 11.0]];
/// let j = judge_over_shifts(Shifts::Replications(&runs), &[10.5, 10.5], 0.0, alpha, 1)?;
/// assert_eq!(j.interval().unwrap().method(), Method::PredictionFromSimulated);
/// // A ragged table is refused.
/// let ragged = vec![vec![1.0, 2.0], vec![1.0]];
/// assert!(judge_over_shifts(Shifts::Replications(&ragged), &[1.0, 2.0], 0.0, alpha, 1).is_err());
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
pub fn judge_over_shifts(
    simulated: Shifts<'_>,
    measured: &[f64],
    threshold: f64,
    alpha: Probability,
    judged: u32,
) -> Result<Judgement, StatsError> {
    if !threshold.is_finite() || threshold < 0.0 {
        return Err(StatsError::InvalidThreshold { found: threshold });
    }
    let table = match Analysed::of(simulated, measured)? {
        Analysed::Old(old) => {
            return judge(old.side(), old.measured(), threshold, alpha, judged);
        }
        Analysed::Table(table) => table,
    };
    let level = || ConfidenceLevel::from_alpha(alpha.get())?.bonferroni(judged);
    let (x, y) = (table.simulated_mean()?, Some(table.old.ybar));
    let judgement = match table.rule() {
        Rule::Old => judge(
            table.old.side(),
            table.old.measured(),
            threshold,
            alpha,
            judged,
        )?,
        Rule::NoSpread => Judgement::of(x, y, Err(Some(NotJudged::NoSpread)), threshold),
        Rule::Same => Judgement::of(x, y, Err(None), threshold),
        Rule::Interval(method, standard_error, degrees_of_freedom) => {
            let interval = GapInterval::new(method, standard_error, degrees_of_freedom, level()?)?;
            let floor = match method {
                Method::PredictionBothSpreads if table.sxb2 > 0.0 => Some(judge(
                    table.old.side(),
                    table.old.measured(),
                    threshold,
                    alpha,
                    judged,
                )?),
                Method::PredictionBothSpreads
                | Method::Welch
                | Method::PredictionFromSimulated
                | Method::PredictionFromMeasured
                | Method::MeasuredOnly
                | Method::SimulatedOnly => None,
            };
            match floor {
                Some(old)
                    if old
                        .interval()
                        .is_some_and(|o| o.half_width() >= interval.half_width()) =>
                {
                    old
                }
                Some(_) | None => Judgement::of(x, y, Ok(interval), threshold),
            }
        }
    };
    Ok(judgement.with_spread(table.spread(alpha, judged)))
}

/// What a value over shifts can be judged on, before the level is known: the k of the
/// Bonferroni correction counts the values with an interval. Input that
/// [`judge_over_shifts`] refuses gives `NotJudged(NoSpread)`. Where the plant
/// varies more than the model, it says [`Method::PredictionBothSpreads`] even
/// when the judgement then finds the floor wider and reports the method of the
/// floor: k counts the values with an interval, not their methods.
///
/// ```
/// use taktsim_stats::{Basis, Method, NotJudged, Shifts, basis_over_shifts};
///
/// // A model that draws nothing, against shifts that vary: the plant's spread.
/// let b = basis_over_shifts(Shifts::Exact(&[0.05, 0.05, 0.05]), &[0.04, 0.07, 0.05]);
/// assert_eq!(b, Basis::Interval(Method::MeasuredOnly));
/// // One run: no spread, as before.
/// let one = vec![vec![1.0, 2.0, 3.0]];
/// assert_eq!(basis_over_shifts(Shifts::Replications(&one), &[1.0, 2.5, 3.0]), Basis::NotJudged(NotJudged::NoSpread));
/// ```
#[must_use]
pub fn basis_over_shifts(simulated: Shifts<'_>, measured: &[f64]) -> Basis {
    match Analysed::of(simulated, measured) {
        Err(_) => Basis::NotJudged(NotJudged::NoSpread),
        Ok(Analysed::Old(old)) => basis(old.side(), old.measured()),
        Ok(Analysed::Table(table)) => match table.rule() {
            Rule::Old => basis(table.old.side(), table.old.measured()),
            Rule::NoSpread => Basis::NotJudged(NotJudged::NoSpread),
            Rule::Same => Basis::SameEverywhere,
            Rule::Interval(method, ..) => Basis::Interval(method),
        },
    }
}

/// The spreads behind an interval of [`Method::PredictionBothSpreads`] (ADR-0042 §2),
/// which say how it would narrow with more replications, if they stayed as they are.
///
/// ```
/// use taktsim_stats::{BothSpreads, Probability, Shifts, judge_over_shifts};
///
/// let runs = vec![vec![1.0, 2.0, 1.4], vec![2.0, 1.0, 1.5], vec![1.6, 1.4, 1.9]];
/// let plant = [0.0, 4.0, 1.0];
/// let j = judge_over_shifts(Shifts::Replications(&runs), &plant, 0.0, Probability::new(0.05)?, 1)?;
/// let interval = j.interval().unwrap();
///
/// // Read back from the interval, each replication's mean and each shift's gap.
/// let means: Vec<f64> = runs.iter().map(|r| r.iter().sum::<f64>() / 3.0).collect();
/// let gaps: Vec<f64> = (0..3)
///     .map(|j| plant[j] - runs.iter().map(|r| r[j]).sum::<f64>() / 3.0)
///     .collect();
/// let spreads = BothSpreads::behind(interval.standard_error(), &means, &gaps).unwrap();
/// let (now, degrees) = spreads.with(3).unwrap();
/// assert!((now - interval.standard_error()).abs() < 1e-12);
/// assert_eq!(degrees, interval.degrees_of_freedom());
/// // The plant's own spread is left, however many run.
/// assert!(spreads.with(1_000_000).unwrap().0 > 1.0);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BothSpreads {
    /// `s²_x̄`.
    means: f64,
    /// `s²_r`.
    interaction: f64,
    /// `s²_e`, around the means of `replications` of them.
    measured: f64,
    replications: usize,
    columns: usize,
}

impl BothSpreads {
    /// The spreads behind an interval with this `standard_error`, given each
    /// replication's mean over the compared shifts and, per shift in time order, the
    /// measured value less the model's mean. `None` where they give no such interval.
    ///
    /// ```
    /// use taktsim_stats::BothSpreads;
    ///
    /// // One shift has no spread.
    /// assert_eq!(BothSpreads::behind(1.0, &[1.0, 2.0], &[0.5]), None);
    /// ```
    #[must_use]
    // Counts of replications and columns, far below 2⁵³: exact as f64.
    #[allow(clippy::cast_precision_loss)]
    pub fn behind(standard_error: f64, means: &[f64], gaps: &[f64]) -> Option<Self> {
        if means.len() < 2 || gaps.len() < 2 {
            return None;
        }
        let used = if gaps.len() > SINGLE_SHIFTS_UP_TO {
            batch_means(gaps, &batches(gaps.len()))
        } else {
            gaps.to_vec()
        };
        let (n, columns) = (means.len(), used.len());
        let inflate = 1.0 + 1.0 / n as f64;
        let (means, measured) = (variance(means), variance(&used));
        let c = standard_error * standard_error - inflate * means;
        let spreads = Self {
            means,
            interaction: ((measured - c * columns as f64) / inflate).max(0.0),
            measured,
            replications: n,
            columns,
        };
        spreads.with(n).map(|_| spreads)
    }

    /// The standard error and the degrees of freedom with `replications` of them;
    /// `None` if the plant would then vary no more than the model, so that another
    /// method judges.
    ///
    /// ```
    /// use taktsim_stats::BothSpreads;
    ///
    /// let spreads = BothSpreads::behind(1.2, &[1.0, 1.9], &[0.0, 2.0]).unwrap();
    /// assert!(spreads.with(20).unwrap().0 < spreads.with(2).unwrap().0);
    /// ```
    #[must_use]
    // Counts of replications and columns, far below 2⁵³: exact as f64.
    #[allow(clippy::cast_precision_loss)]
    pub fn with(self, replications: usize) -> Option<(f64, u32)> {
        let columns = self.columns as f64;
        let df = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        let n = replications as f64;
        let inflate = 1.0 + 1.0 / n;
        // `s²_e` holds the model's own spread around its means, s²_r/n, which more
        // replications take away. With as many as ran, the difference is exactly zero.
        let fewer = 1.0 / self.replications as f64 - 1.0 / n;
        let measured = self.measured - fewer * self.interaction;
        let c = (measured - inflate * self.interaction) / columns;
        if c.is_nan() || c <= 0.0 {
            return None;
        }
        let a = inflate * self.means;
        let se2 = a + c;
        let terms = [
            (a, n - 1.0),
            (measured / columns, columns - 1.0),
            (
                inflate * self.interaction / columns,
                (n - 1.0) * (columns - 1.0),
            ),
        ];
        let denominator: f64 = terms.iter().map(|(v, df)| v * v / df).sum();
        // Satterthwaite's ν, but never below columns − 1 (ADR-0043): when c is a small
        // difference of two large mean squares, ν alone falls to 1 or 2 and the interval
        // grows many times wider than the plant's spread warrants.
        let degrees = if denominator > 0.0 {
            whole_df(se2 * se2 / denominator).max(df(self.columns - 1))
        } else {
            df(replications.saturating_sub(1))
        };
        Some((se2.sqrt(), degrees))
    }
}

/// ADR-0037 §10's sides: each replication's mean over J, or the exact mean, against
/// ȳ, one value.
struct Old {
    means: Vec<f64>,
    exact: Option<f64>,
    /// ȳ, or nothing without a measured shift.
    measured: Vec<f64>,
    ybar: f64,
}

impl Old {
    fn side(&self) -> Side<'_> {
        self.exact.map_or(Side::Values(&self.means), Side::Exact)
    }

    fn measured(&self) -> Side<'_> {
        Side::Values(&self.measured)
    }
}

/// The mean as `compare` takes it, so ADR-0037 §10's sides are the same numbers as
/// before (ADR-0042 changes nothing where its old rule holds).
fn mean(values: &[f64]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    // At most a few thousand shifts or replications.
    let count = values.len() as f64;
    (values.iter().sum::<f64>() + 0.0) / count
}

/// The sample variance, for two or more values.
fn variance(values: &[f64]) -> f64 {
    let centre = mean(values);
    #[allow(clippy::cast_precision_loss)]
    // At most a few thousand shifts or replications: exact as f64.
    let count = values.len() as f64;
    values
        .iter()
        .map(|v| (v - centre) * (v - centre))
        .sum::<f64>()
        / (count - 1.0)
}

enum Analysed {
    /// No shift, or no replication: ADR-0037 §10's rule decides.
    Old(Old),
    Table(Table),
}

/// The spreads over some columns: single shifts, or batches of them.
#[derive(Debug, Clone, Copy)]
struct Columns {
    /// `s²_r`, the interaction mean square; 0 with one replication.
    interaction: f64,
    /// `s²_e`, the spread of the plant around the model's column levels.
    measured: f64,
    count: usize,
    /// The lag-1 sums of the model's residuals and of the plant's centred e:
    /// (Σ r r₊₁, Σ r², Σ e e₊₁, Σ e²).
    lags: (f64, f64, f64, f64),
}

impl Columns {
    /// Over the rows of `table` and the `plant`'s values, column for column.
    fn of(table: &[Vec<f64>], plant: &[f64]) -> Self {
        let (runs, columns) = (table.len(), plant.len());
        let rows: Vec<f64> = table.iter().map(|r| mean(r)).collect();
        let levels: Vec<f64> = (0..columns)
            .map(|j| mean(&table.iter().map(|r| r[j]).collect::<Vec<f64>>()))
            .collect();
        let grand = mean(&rows);
        let (mut ss, mut lag_r, mut sq_r) = (0.0, 0.0, 0.0);
        for (row, mean_i) in table.iter().zip(&rows) {
            let residuals: Vec<f64> = row
                .iter()
                .zip(&levels)
                .map(|(v, level)| v - mean_i - level + grand)
                .collect();
            let squares: f64 = residuals.iter().map(|r| r * r).sum();
            ss += squares;
            sq_r += squares;
            lag_r += residuals.windows(2).map(|w| w[0] * w[1]).sum::<f64>();
        }
        let around: Vec<f64> = plant
            .iter()
            .zip(&levels)
            .map(|(v, level)| v - level)
            .collect();
        let centre = mean(&around);
        let centred: Vec<f64> = around.iter().map(|v| v - centre).collect();
        let sq_e: f64 = centred.iter().map(|v| v * v).sum();
        let lag_e: f64 = centred.windows(2).map(|w| w[0] * w[1]).sum();
        #[allow(clippy::cast_precision_loss)]
        // Counts of replications and shifts, far below 2⁵³: exact as f64.
        let (nf, cf) = (runs as f64, columns as f64);
        Self {
            interaction: if runs >= 2 && columns >= 2 {
                ss / ((nf - 1.0) * (cf - 1.0))
            } else {
                0.0
            },
            measured: if columns >= 2 { sq_e / (cf - 1.0) } else { 0.0 },
            count: columns,
            lags: (lag_r, sq_r, lag_e, sq_e),
        }
    }

    /// The same with each spread whose standard deviation is below `tolerance` set to
    /// zero (ADR-0042 §2).
    fn rounded(mut self, tolerance: f64) -> Self {
        if self.interaction.sqrt() < tolerance {
            self.interaction = 0.0;
        }
        if self.measured.sqrt() < tolerance {
            self.measured = 0.0;
        }
        self
    }

    fn is_finite(&self) -> bool {
        self.interaction.is_finite() && self.measured.is_finite()
    }
}

/// b = ⌈√m⌉ batches of consecutive shifts, cut k at k·m/b rounded to the nearest
/// integer, a half to even (ADR-0042 §1): (first, end) of each.
fn batches(m: usize) -> Vec<(usize, usize)> {
    let mut b = 1;
    while b * b < m {
        b += 1;
    }
    let cut = |k: usize| {
        let (whole, rest) = ((k * m) / b, (k * m) % b);
        match (2 * rest).cmp(&b) {
            std::cmp::Ordering::Less => whole,
            std::cmp::Ordering::Greater => whole + 1,
            std::cmp::Ordering::Equal => whole + whole % 2,
        }
    };
    (0..b).map(|k| (cut(k), cut(k + 1))).collect()
}

/// The means of `values` over each batch.
fn batch_means(values: &[f64], parts: &[(usize, usize)]) -> Vec<f64> {
    parts
        .iter()
        .map(|&(first, end)| mean(&values[first..end]))
        .collect()
}

/// How a value over two or more shifts is judged.
enum Rule {
    /// ADR-0037 §10's rule, unchanged.
    Old,
    /// No interval: the replications' means agree within rounding and the plant adds
    /// no spread, or a constant plant against a different constant model.
    NoSpread,
    /// A constant model against a plant equal to it within rounding in every shift:
    /// agrees, with no interval, as the same number everywhere does.
    Same,
    /// An interval of this method, standard error and degrees of freedom.
    Interval(Method, f64, u32),
}

/// A value over m ≥ 1 shifts with n ≥ 1 replications (or an exact side).
struct Table {
    old: Old,
    n: usize,
    m: usize,
    /// `s²_x̄`, zero within rounding.
    sxb2: f64,
    /// Over single shifts.
    shift: Columns,
    /// Over the columns the rule takes: single shifts up to 16, batches from 17.
    used: Columns,
    /// The model holds the value constant (ADR-0042 §4).
    constant: bool,
    /// 10⁻⁹ · max(1, |x̄|): a standard deviation below it is zero.
    tolerance: f64,
}

impl Analysed {
    fn of(simulated: Shifts<'_>, measured: &[f64]) -> Result<Self, StatsError> {
        for (index, &value) in measured.iter().enumerate() {
            if !value.is_finite() {
                return Err(StatsError::NotFinite {
                    what: "the measured values over shifts",
                    index,
                    found: value,
                });
            }
        }
        let (rows, exact): (Vec<Vec<f64>>, bool) = match simulated {
            Shifts::Replications(rows) => (rows.to_vec(), false),
            Shifts::Exact([]) => (Vec::new(), false),
            Shifts::Exact(values) => (vec![values.to_vec()], true),
        };
        let mut index = 0;
        for row in &rows {
            for &value in row {
                if !value.is_finite() {
                    return Err(StatsError::NotFinite {
                        what: "the simulated values over shifts",
                        index,
                        found: value,
                    });
                }
                index += 1;
            }
        }
        let means: Vec<f64> = rows
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| mean(r))
            .collect();
        let ybar = if measured.is_empty() {
            0.0
        } else {
            mean(measured)
        };
        let old = Old {
            exact: exact.then(|| means.first().copied()).flatten(),
            means,
            measured: if measured.is_empty() {
                Vec::new()
            } else {
                vec![ybar]
            },
            ybar,
        };
        let m = measured.len();
        if rows.is_empty() || m == 0 {
            return Ok(Self::Old(old));
        }
        for (replication, row) in rows.iter().enumerate() {
            if row.len() != m {
                return Err(StatsError::UnequalLengths {
                    what: "the simulated values over shifts",
                    index: replication,
                    found: row.len(),
                    expected: m,
                });
            }
        }
        let n = rows.len();
        let xbar = mean(&old.means);
        let tolerance = ROUNDING * xbar.abs().max(1.0);
        let sxb2 = if n >= 2 { variance(&old.means) } else { 0.0 };
        let shift = Columns::of(&rows, measured).rounded(tolerance);
        let used = if m > SINGLE_SHIFTS_UP_TO {
            let parts = batches(m);
            let x: Vec<Vec<f64>> = rows.iter().map(|r| batch_means(r, &parts)).collect();
            Columns::of(&x, &batch_means(measured, &parts)).rounded(tolerance)
        } else {
            shift
        };
        if !(sxb2.is_finite() && shift.is_finite() && used.is_finite()) {
            let largest = rows
                .iter()
                .flatten()
                .chain(measured)
                .fold(0.0_f64, |a, v| a.max(v.abs()));
            return Err(StatsError::Overflow {
                what: "the spread over shifts",
                found: largest,
                allowed: "values whose squares stay finite",
                example: "values in the metric's base unit",
            });
        }
        let sxb2 = if sxb2.sqrt() < tolerance { 0.0 } else { sxb2 };
        let constant = exact || (n >= 2 && sxb2 == 0.0 && shift.interaction == 0.0);
        Ok(Self::Table(Table {
            old,
            n,
            m,
            sxb2,
            shift,
            used,
            constant,
            tolerance,
        }))
    }
}

impl Table {
    /// x̄, as `judge` takes it from the same sides.
    fn simulated_mean(&self) -> Result<Option<f64>, StatsError> {
        match self.old.exact {
            Some(exact) => Ok(Some(exact)),
            None => Ok(Summary::from_values(&self.old.means)?.mean()),
        }
    }

    // Counts of replications and columns, far below 2⁵³: exact as f64.
    #[allow(clippy::cast_precision_loss)]
    fn rule(&self) -> Rule {
        if self.m < 2 {
            return Rule::Old;
        }
        let used = self.used;
        let columns = used.count as f64;
        let df = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        if self.constant {
            if used.measured == 0.0 {
                // The plant constant around the model too: one number on each side.
                let gap = (mean(&self.old.means) - self.old.ybar).abs();
                return if self.shift.measured == 0.0 && gap < self.tolerance {
                    Rule::Same
                } else {
                    Rule::NoSpread
                };
            }
            return Rule::Interval(
                Method::MeasuredOnly,
                (used.measured / columns).sqrt(),
                df(used.count - 1),
            );
        }
        if self.n < 2 {
            return Rule::Old;
        }
        let spreads = BothSpreads {
            means: self.sxb2,
            interaction: used.interaction,
            measured: used.measured,
            replications: self.n,
            columns: used.count,
        };
        let Some((standard_error, degrees)) = spreads.with(self.n) else {
            let same = basis(self.old.side(), self.old.measured()) == Basis::SameEverywhere;
            return if self.sxb2 == 0.0 && !same {
                Rule::NoSpread
            } else {
                Rule::Old
            };
        };
        Rule::Interval(Method::PredictionBothSpreads, standard_error, degrees)
    }

    /// The spreads and the warning's tests at α/(2k) each (ADR-0042 §3).
    // Counts of replications and shifts, far below 2⁵³: exact as f64.
    #[allow(clippy::cast_precision_loss)]
    fn spread(&self, alpha: Probability, judged: u32) -> Option<ShiftSpread> {
        if self.m < 2 || (self.n < 2 && !self.constant) {
            return None;
        }
        let measured = self.shift.measured.sqrt();
        let flat = |simulated: f64| ShiftSpread {
            measured,
            simulated,
            ratio: None,
            lag1: None,
            varies_more: measured > 0.0,
            longer_runs: false,
            model_constant: self.constant,
        };
        if self.constant || self.shift.interaction == 0.0 {
            return Some(flat(0.0));
        }
        let n = self.n as f64;
        let model = (1.0 + 1.0 / n) * self.shift.interaction;
        let ratio = (self.shift.measured / model).sqrt();
        let level = alpha.get() / (2.0 * f64::from(judged.max(1)));
        let d1 = u32::try_from(self.m - 1).unwrap_or(u32::MAX);
        let d2 = u32::try_from((self.n - 1) * (self.m - 1)).unwrap_or(u32::MAX);
        let varies_more = ratio >= RATIO_FLOOR && ratio * ratio > f_upper_quantile(d1, d2, level);
        let (lag_r, sq_r, lag_e, sq_e) = self.shift.lags;
        let lag1 = (self.shift.measured > 0.0 && sq_r > 0.0).then(|| (lag_e / sq_e, lag_r / sq_r));
        let cut = (normal_upper_quantile(level) / (self.m as f64).sqrt()).max(RUNS_FLOOR);
        let longer_runs = lag1.is_some_and(|(plant, own)| plant - own > cut);
        Some(ShiftSpread {
            measured,
            simulated: model.sqrt(),
            ratio: Some(ratio),
            lag1,
            varies_more,
            longer_runs,
            model_constant: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_cut_half_to_even() {
        // m = 17: b = 5, cuts 0, 3.4→3, 6.8→7, 10.2→10, 13.6→14, 17.
        assert_eq!(
            batches(17),
            vec![(0, 3), (3, 7), (7, 10), (10, 14), (14, 17)]
        );
        // m = 18: b = 5, cuts 0, 3.6→4, 7.2→7, 10.8→11, 14.4→14, 18.
        assert_eq!(
            batches(18),
            vec![(0, 4), (4, 7), (7, 11), (11, 14), (14, 18)]
        );
        // m = 30: b = 6, cuts at 5k exactly.
        assert_eq!(batches(30).len(), 6);
        assert!(batches(30).iter().all(|(a, b)| b - a == 5));
        // m = 22: b = 5, cut 1 = 4.4 → 4, cut 2 = 8.8 → 9.
        assert_eq!(batches(22)[1], (4, 9));
        // A half rounds to even: m = 33, b = 6: cut 1 = 5.5 → 6, cut 3 = 16.5 → 16.
        let b33 = batches(33);
        assert_eq!(b33[0], (0, 6));
        assert_eq!(b33[2], (11, 16));
        for m in 17..200 {
            let parts = batches(m);
            assert_eq!(parts.first().map(|p| p.0), Some(0));
            assert_eq!(parts.last().map(|p| p.1), Some(m));
            let sizes: Vec<usize> = parts.iter().map(|(a, b)| b - a).collect();
            let (lo, hi) = (sizes.iter().min(), sizes.iter().max());
            assert!(
                hi.zip(lo).is_some_and(|(h, l)| h - l <= 1),
                "{m}: {sizes:?}"
            );
        }
    }
}
