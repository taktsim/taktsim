//! The error type of this crate.

use taktsim_stats::StatsError;

/// Why a search could not be made.
///
/// Every variant says what was found, what is allowed and one valid example, or how to get
/// there.
///
/// ```
/// use taktsim_calibrate::{Bounds, CalibrateError};
///
/// let err = Bounds::new(1.2, 2.0).unwrap_err();
/// assert_eq!(err, CalibrateError::Bounds { lower: 1.2, upper: 2.0 });
/// assert!(err.to_string().contains("example: 0.5 and 2"));
/// ```
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum CalibrateError {
    /// Bounds of a factor that do not hold 1, the value the model starts with, or that leave
    /// no room.
    #[error(
        "the bounds of a factor are {lower} and {upper}; allowed: a number above 0 and at most \
         1, and a larger one of at least 1; example: 0.5 and 2"
    )]
    Bounds {
        /// The lower bound found.
        lower: f64,
        /// The upper bound found.
        upper: f64,
    },
    /// Nothing may change.
    #[error("no value may change; allowed: at least one; example: one factor from 0.5 to 2")]
    NothingToFit,
    /// A check without a single value on one side.
    #[error(
        "a check has no {side} value; allowed: at least one on each side; example: leave the \
         check out, or answer `NoValue`"
    )]
    NoValue {
        /// `simulated` or `measured`.
        side: &'static str,
    },
    /// An answer without checks.
    #[error("an answer has no checks; allowed: at least one; example: the parts per hour")]
    NoChecks,
    /// The checks of one answer differ in number, runs or periods from each other or from
    /// those of the first answer.
    #[error(
        "check {index} has {found_runs} runs and {found_periods} periods, or is one too many or \
         too few; allowed: in every answer {checks} checks of {runs} runs and {periods} periods; \
         example: an empty place for a run without a value"
    )]
    Uneven {
        /// The check, from 0.
        index: usize,
        /// The runs it has.
        found_runs: usize,
        /// The periods it has.
        found_periods: usize,
        /// The checks of the first answer.
        checks: usize,
        /// Their runs.
        runs: usize,
        /// Their periods.
        periods: usize,
    },
    /// The model as it is gives no values to compare, or was stopped before it did.
    #[error(
        "the model gives no value to start from; allowed: a model that runs and has a value for \
         each check; example: the model that `compare` can judge"
    )]
    NoStart,
    /// A value that is not finite, or a spread that cannot be computed.
    #[error(transparent)]
    Stats(#[from] StatsError),
}
