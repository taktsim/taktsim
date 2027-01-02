//! The text views, for people (ADR-0049). Every client that prints a result for a
//! person prints it from here, so no client holds logic of its own (spec §3): the
//! answer first, plain words from one vocabulary ([`words`]), the units people use
//! with the digits that matter ([`numbers`]), nothing said twice, and the technical
//! lines only with [`Detail::Full`]. The JSON documents are not touched: they keep
//! every digit and every internal name.

mod calibrate;
mod compare;
mod data_quality;
mod explain;
pub mod numbers;
mod orders;
mod progress;
mod run;
mod stop_costs;
mod sweep;
mod views;
mod what_if;
pub mod words;

pub use calibrate::calibrate;
pub use compare::{comparison, comparison_says};
pub use data_quality::data_quality;
pub(crate) use data_quality::share_below;
pub use explain::{explain, explain_says};
pub use progress::{run_ended, run_store};
pub use run::{run, run_says};
pub use stop_costs::stop_costs;
pub use sweep::{sweep, sweep_says};
pub(crate) use views::size_text;
pub use views::{removal, shapes_check, store_listing, trace_page, validation};
pub use what_if::{what_if, what_if_says};
pub(crate) use words::count;

/// How much a text view prints (ADR-0049 §5): the plain view, or the plain view and
/// the technical lines (`--details`).
///
/// ```
/// use taktsim_run::text::Detail;
///
/// assert_ne!(Detail::Plain, Detail::Full);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Detail {
    /// The answer, the values in plain words and the notes that change what they mean.
    Plain,
    /// The same, and the technical lines: internal names, every interval, the advice,
    /// the assumptions and progress.
    Full,
}

impl Detail {
    /// `Full` when `details` is set, as `--details` sets it.
    ///
    /// ```
    /// use taktsim_run::text::Detail;
    ///
    /// assert_eq!(Detail::from_flag(true), Detail::Full);
    /// ```
    #[must_use]
    pub const fn from_flag(details: bool) -> Self {
        if details { Self::Full } else { Self::Plain }
    }
}
