//! **An internal part of taktsim.** Use the `taktsim` command (crate
//! [`taktsim-cli`](https://crates.io/crates/taktsim-cli)); this crate's API may
//! change in any release before 1.0.
//!
//! The search that fits a model to measured data (spec §6; ADR-0073). For each value that may
//! change it looks for one factor, such that what the model gives comes as close as it can to
//! what was measured. It says how sure each factor is, and which ones the data cannot tell.
//!
//! It works on numbers only: [`search`] asks its caller for what the model gives with some
//! factors, and knows neither models nor files. It is a pure function of these answers, with
//! no randomness, no clock and no platform math (ADR-0013), so the same answers give the same
//! factors on every platform.
//!
//! Values are bare `f64`, as in `taktsim-stats` (ADR-0014): a gap is divided by its own
//! standard error, so the units do not matter.
//!
//! ```
//! use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, search};
//!
//! // A station makes 3,600 s / cycle time parts an hour. The model says 50 s.
//! let measured = [Some(89.0), Some(91.0), Some(90.0), Some(90.0)];
//! let fitted = search(&[Bounds::new(0.5, 2.0)?], |factors| {
//!     let parts = 3600.0 / (50.0 * factors[0]);
//!     let runs = [Some(parts - 1.0), Some(parts + 1.0)];
//!     Ok::<_, CalibrateError>(Answer::Checks(vec![Check::new(&runs, &measured)?]))
//! })?;
//! // 90 parts an hour are 40 s a part.
//! assert!((50.0 * fitted.factors()[0] - 40.0).abs() < 0.1);
//! assert!(fitted.score_after() < 0.1 && fitted.score_before() > 10.0);
//! # Ok::<(), CalibrateError>(())
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod bounds;
mod certainty;
mod check;
mod error;
mod linear;
mod search;

pub use bounds::Bounds;
pub use certainty::{Certainty, LEAST_OF_THE_WAY, MOST_GROWTH, Seen};
pub use check::Check;
pub use error::CalibrateError;
pub use search::{Answer, Ended, Fitted, search};
