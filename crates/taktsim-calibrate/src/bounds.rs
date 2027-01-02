//! How far a value may go.

use libm::log;

use crate::CalibrateError;

/// The factors between which a value may change (ADR-0073 §1). 1, what the model states, is
/// always among them.
///
/// ```
/// use taktsim_calibrate::Bounds;
///
/// let half_to_double = Bounds::new(0.5, 2.0)?;
/// assert_eq!((half_to_double.lower(), half_to_double.upper()), (0.5, 2.0));
/// assert!(Bounds::new(0.0, 2.0).is_err());
/// assert!(Bounds::new(1.0, 1.0).is_err());
/// # Ok::<(), taktsim_calibrate::CalibrateError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    lower: f64,
    upper: f64,
    /// The whole number that the factor multiplies.
    whole: Option<f64>,
}

impl Bounds {
    /// Bounds from `lower` to `upper`.
    ///
    /// # Errors
    ///
    /// [`CalibrateError::Bounds`] unless 0 < `lower` ≤ 1 ≤ `upper`, both finite and not equal.
    ///
    /// ```
    /// use taktsim_calibrate::Bounds;
    ///
    /// assert!(Bounds::new(1.0, 1.5).is_ok()); // only longer
    /// assert!(Bounds::new(0.5, f64::INFINITY).is_err());
    /// ```
    pub fn new(lower: f64, upper: f64) -> Result<Self, CalibrateError> {
        // Positive and normal, so that its logarithm is finite. NaN fails every comparison.
        let right = (f64::MIN_POSITIVE..=1.0).contains(&lower)
            && upper >= 1.0
            && upper.is_finite()
            && lower < upper;
        if right {
            Ok(Self {
                lower,
                upper,
                whole: None,
            })
        } else {
            Err(CalibrateError::Bounds { lower, upper })
        }
    }

    /// The same bounds for a factor of the whole number `count`, such as the cycles between two
    /// stops: the model rounds the product, so a tenth more of 3 changes nothing, and the
    /// search tries one more instead. 0 is taken as no number.
    ///
    /// ```
    /// use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, search};
    ///
    /// let fitted = search(&[Bounds::new(0.5, 3.0)?.of_whole(3)], |f| {
    ///     let cycles = (3.0 * f[0]).round();
    ///     let check = Check::new(&[Some(cycles)], &[Some(4.9), Some(5.0), Some(5.1)])?;
    ///     Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    /// })?;
    /// assert_eq!((3.0 * fitted.factors()[0]).round(), 5.0);
    /// # Ok::<(), CalibrateError>(())
    /// ```
    #[must_use]
    pub fn of_whole(self, count: u32) -> Self {
        Self {
            whole: (count > 0).then_some(f64::from(count)),
            ..self
        }
    }

    /// The whole number that the factor multiplies.
    pub(crate) const fn whole(self) -> Option<f64> {
        self.whole
    }

    /// The smallest factor.
    ///
    /// ```
    /// # use taktsim_calibrate::Bounds;
    /// assert_eq!(Bounds::new(0.8, 1.2)?.lower(), 0.8);
    /// # Ok::<(), taktsim_calibrate::CalibrateError>(())
    /// ```
    #[must_use]
    pub const fn lower(self) -> f64 {
        self.lower
    }

    /// The largest factor.
    ///
    /// ```
    /// # use taktsim_calibrate::Bounds;
    /// assert_eq!(Bounds::new(0.8, 1.2)?.upper(), 1.2);
    /// # Ok::<(), taktsim_calibrate::CalibrateError>(())
    /// ```
    #[must_use]
    pub const fn upper(self) -> f64 {
        self.upper
    }

    /// The bounds as logarithms, in which the search counts: half and double are as far from 1.
    pub(crate) fn logs(self) -> (f64, f64) {
        (log(self.lower), log(self.upper))
    }
}
