//! One value that the model gives and the plant measured.

use taktsim_stats::{Probability, Side, Summary, Verdict, judge};

use crate::CalibrateError;

/// A standard error is taken as no smaller than this share of the value. Else a value that hardly
/// varies would outweigh all others.
const SMALLEST_ERROR: f64 = 1e-4;

/// What the model gives for one value and what was measured: one number per run, and one per
/// period. A run or a period without the value, such as the length of a stop that never came,
/// has an empty place, so that the places of two checks are the same run or period.
///
/// ```
/// use taktsim_calibrate::Check;
///
/// let check = Check::new(&[Some(10.0), Some(12.0)], &[Some(9.0), None, Some(10.0)])?;
/// assert_eq!(check.gap(), 1.5);
/// // The root of 2/2 + 0.5/2, as in `compare` (ADR-0036 §7).
/// assert!((check.standard_error() - 1.118).abs() < 1e-3);
/// assert!((check.score() - 1.342).abs() < 1e-3);
/// # Ok::<(), taktsim_calibrate::CalibrateError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    simulated: Places,
    measured: Places,
    standard_error: f64,
    compared: Option<f64>,
}

/// One side of a check.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Places {
    pub(crate) values: Vec<Option<f64>>,
    /// How many of them there are, at least one.
    pub(crate) count: u32,
    pub(crate) mean: f64,
    /// 0 for a single value.
    pub(crate) deviation: f64,
}

impl Places {
    fn new(values: &[Option<f64>], side: &'static str) -> Result<Self, CalibrateError> {
        let there: Vec<f64> = values.iter().copied().flatten().collect();
        let summary = Summary::from_values(&there)?;
        let mean = summary.mean().ok_or(CalibrateError::NoValue { side })?;
        Ok(Self {
            values: values.to_vec(),
            count: summary.count(),
            mean,
            deviation: summary.std_dev().unwrap_or(0.0),
        })
    }

    fn there(&self) -> Vec<f64> {
        self.values.iter().copied().flatten().collect()
    }
}

impl Check {
    /// The check of `simulated`, one place per run, against `measured`, one per period.
    ///
    /// # Errors
    ///
    /// [`CalibrateError::NoValue`] if a side has no value at all, and
    /// [`CalibrateError::Stats`] for a value that is not finite.
    ///
    /// ```
    /// use taktsim_calibrate::Check;
    ///
    /// assert!(Check::new(&[None], &[Some(1.0)]).is_err());
    /// assert!(Check::new(&[Some(f64::NAN)], &[Some(1.0)]).is_err());
    /// ```
    pub fn new(
        simulated: &[Option<f64>],
        measured: &[Option<f64>],
    ) -> Result<Self, CalibrateError> {
        let simulated = Places::new(simulated, "simulated")?;
        let measured = Places::new(measured, "measured")?;
        // The standard error of `compare`'s rule. Neither the level nor the threshold is in it.
        let judged = judge(
            Side::Values(&simulated.there()),
            Side::Values(&measured.there()),
            0.0,
            Probability::new(0.05)?,
            1,
        )?;
        let found = judged.interval().map_or(0.0, |i| i.standard_error());
        let size = simulated.mean.abs().max(measured.mean.abs());
        let gap = simulated.mean - measured.mean;
        let compared = match judged.verdict() {
            Verdict::NotJudged(_) => None,
            Verdict::Agrees { .. } | Verdict::Differs if found > 0.0 => Some(gap.abs() / found),
            Verdict::Agrees { .. } | Verdict::Differs => (gap == 0.0).then_some(0.0),
        };
        Ok(Self {
            compared,
            standard_error: if found > 0.0 {
                found.max(SMALLEST_ERROR * size)
            } else {
                0.0
            },
            simulated,
            measured,
        })
    }

    /// The simulated mean less the measured one.
    ///
    /// ```
    /// # use taktsim_calibrate::Check;
    /// assert_eq!(Check::new(&[Some(3.0)], &[Some(5.0), Some(6.0)])?.gap(), -2.5);
    /// # Ok::<(), taktsim_calibrate::CalibrateError>(())
    /// ```
    #[must_use]
    pub fn gap(&self) -> f64 {
        self.simulated.mean - self.measured.mean
    }

    /// The standard error of the gap: the one of `compare`'s rule (ADR-0036 §7), and at least a
    /// ten-thousandth of the value. 0 if neither side varies: then there is no measure for the
    /// gap, and the check does not steer the search (ADR-0073 §2).
    ///
    /// ```
    /// # use taktsim_calibrate::Check;
    /// let hardly = Check::new(&[Some(100.0); 2], &[Some(99.0), Some(99.0001)])?;
    /// assert_eq!(hardly.standard_error(), 0.01);
    /// let never = Check::new(&[Some(100.0); 3], &[Some(99.0); 3])?;
    /// assert_eq!((never.standard_error(), never.score()), (0.0, 0.0));
    /// # Ok::<(), taktsim_calibrate::CalibrateError>(())
    /// ```
    #[must_use]
    pub const fn standard_error(&self) -> f64 {
        self.standard_error
    }

    /// How far the model is off: the size of the gap in standard errors (ADR-0073 §2); 0 if
    /// neither side varies.
    ///
    /// ```
    /// # use taktsim_calibrate::Check;
    /// assert_eq!(Check::new(&[Some(0.0); 2], &[Some(0.0); 2])?.score(), 0.0);
    /// # Ok::<(), taktsim_calibrate::CalibrateError>(())
    /// ```
    #[must_use]
    pub fn score(&self) -> f64 {
        self.in_errors(self.gap()).abs()
    }

    /// The score as `compare` counts it (ADR-0036 §7), for people: without the smallest
    /// standard error that steers the search, and `None` where nothing measures the gap.
    ///
    /// ```
    /// # use taktsim_calibrate::Check;
    /// let hardly = Check::new(&[Some(100.0); 2], &[Some(99.0), Some(99.0001)])?;
    /// assert!((hardly.score() - 100.0).abs() < 0.01);
    /// assert!((hardly.score_in_compare().unwrap() - 19_999.0).abs() < 1.0);
    /// let never = Check::new(&[Some(100.0); 3], &[Some(99.0); 3])?;
    /// assert_eq!(never.score_in_compare(), None);
    /// let same = Check::new(&[Some(99.0); 3], &[Some(99.0); 3])?;
    /// assert_eq!(same.score_in_compare(), Some(0.0));
    /// # Ok::<(), taktsim_calibrate::CalibrateError>(())
    /// ```
    #[must_use]
    pub const fn score_in_compare(&self) -> Option<f64> {
        self.compared
    }

    /// `difference` in standard errors of this check; 0 without one.
    pub(crate) fn in_errors(&self, difference: f64) -> f64 {
        if self.standard_error > 0.0 {
            difference / self.standard_error
        } else {
            0.0
        }
    }

    pub(crate) const fn simulated(&self) -> &Places {
        &self.simulated
    }

    pub(crate) const fn measured(&self) -> &Places {
        &self.measured
    }
}
