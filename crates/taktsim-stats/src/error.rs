//! The error type of this crate.

use taktsim_units::{Ratio, SimTime};

/// Why a statistic could not be computed.
///
/// Every variant names the parameter or input at fault, what was found and
/// what is allowed, and most carry one valid example, so a caller can turn
/// it into a field-path error with a fix hint (spec §5, Contracts). Nothing
/// in this crate panics on bad input; it returns one of these instead.
///
/// ```
/// use taktsim_stats::{ConfidenceLevel, StatsError, Summary};
///
/// let one = Summary::from_values(&[4.2])?;
/// let err = one.confidence_interval(ConfidenceLevel::DEFAULT).unwrap_err();
/// assert_eq!(err, StatsError::TooFewReplications { found: 1, required: 2 });
/// assert_eq!(
///     err.to_string(),
///     "a confidence interval needs at least 2 replications, found 1; \
///      run more replications, e.g. 10"
/// );
/// # Ok::<(), StatsError>(())
/// ```
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum StatsError {
    /// A probability or confidence level outside the open interval (0, 1).
    #[error(
        "`{parameter}` must be a number strictly between 0 and 1, found {found}; example: {example}"
    )]
    NotAProbability {
        /// The parameter, e.g. `level`.
        parameter: &'static str,
        /// The value found.
        found: f64,
        /// One valid value.
        example: &'static str,
    },
    /// A probability or miss probability so small that a quantile would
    /// overflow or a tail probability would vanish: below the smallest
    /// normal `f64` (for α, α/2 below it).
    #[error(
        "`{parameter}` = {found:e} is below the smallest supported value {smallest:e}; \
         example: {example}"
    )]
    TooSmall {
        /// The parameter, e.g. `alpha`.
        parameter: &'static str,
        /// The value found.
        found: f64,
        /// The smallest value allowed.
        smallest: f64,
        /// One valid value.
        example: &'static str,
    },
    /// A confidence level written as a percentage outside (0 %, 100 %).
    #[error(
        "`level` must be a percentage strictly between 0% and 100%, found {found}; example: 95%"
    )]
    LevelOutOfRange {
        /// The percentage found.
        found: Ratio,
    },
    /// A whole-number parameter that must be at least 1 is 0.
    #[error("`{parameter}` must be a whole number >= 1, found 0; example: {example}")]
    Zero {
        /// The parameter, e.g. `degrees_of_freedom`.
        parameter: &'static str,
        /// One valid value.
        example: &'static str,
    },
    /// A comparison's threshold below zero or not finite (ADR-0036 §7).
    #[error(
        "the threshold is {found}; allowed: a finite number of at least 0, in the value's unit; example: 0.5"
    )]
    InvalidThreshold {
        /// The threshold found.
        found: f64,
    },
    /// An input value is NaN or infinite.
    #[error("{what}: value {index} is {found}; only finite numbers are allowed")]
    NotFinite {
        /// The input, e.g. "replication results".
        what: &'static str,
        /// The position of the value in the input, from 0.
        index: usize,
        /// The value found.
        found: f64,
    },
    /// A table of values per replication and shift with a row of the wrong length
    /// (ADR-0042): every replication needs one value per measured shift.
    #[error(
        "{what}: replication {index} has {found} values; allowed: one per measured shift, {expected}; example: drop a replication without a value in every shift"
    )]
    UnequalLengths {
        /// The input, e.g. "the simulated values over shifts".
        what: &'static str,
        /// The replication, from 0.
        index: usize,
        /// The values it has.
        found: usize,
        /// The measured shifts.
        expected: usize,
    },
    /// The inputs are finite, but a derived value (a sum of squares, a
    /// half-width) overflows `f64`.
    #[error(
        "{what} overflows f64 at inputs of magnitude {found:e}; allowed: {allowed}; example: {example}"
    )]
    Overflow {
        /// What overflowed, e.g. "the sum of squared deviations".
        what: &'static str,
        /// The magnitude of the input that made it overflow, e.g. the
        /// largest value or the standard deviation.
        found: f64,
        /// What is allowed.
        allowed: &'static str,
        /// How to get there.
        example: &'static str,
    },
    /// Fewer replications than the statistic needs.
    #[error(
        "a confidence interval needs at least {required} replications, found {found}; \
         run more replications, e.g. 10"
    )]
    TooFewReplications {
        /// The number of replications found.
        found: u32,
        /// The smallest number that works.
        required: u32,
    },
    /// More replications than a [`Summary`](crate::Summary) can count.
    #[error(
        "a summary holds at most {max} replications, found {found}; \
         example: a budget of max_replications = 1000"
    )]
    TooManyReplications {
        /// The number of replications found.
        found: u64,
        /// The largest number allowed.
        max: u32,
    },
    /// A series too short for warm-up detection.
    #[error(
        "{what} needs at least {required} observations, found {found}; \
         record a longer series, e.g. 1000 observations"
    )]
    SeriesTooShort {
        /// The method, e.g. "MSER-5".
        what: &'static str,
        /// The number of observations found.
        found: usize,
        /// The smallest number that works.
        required: usize,
    },
    /// A relative precision of zero, which no finite number of replications
    /// reaches.
    #[error("`precision` must be above 0%, found {found}; example: 2%")]
    PrecisionNotPositive {
        /// The precision found.
        found: Ratio,
    },
    /// The minimum number of replications is below 2 or above the budget.
    #[error(
        "`min_replications` must be between 2 and the budget `max_replications` = {max}, \
         found {found}; example: 10 with max_replications 100"
    )]
    MinReplicationsOutOfRange {
        /// The minimum found.
        found: u32,
        /// The budget.
        max: u32,
    },
    /// A replication result arrived after the budget was used up.
    #[error(
        "the budget of {max} replications is used up; \
         raise `max_replications` to run more, e.g. {}",
        max.saturating_mul(2)
    )]
    BudgetExhausted {
        /// The budget.
        max: u32,
    },
    /// An observation window that does not end after it starts.
    #[error(
        "the window must end after it starts, found start {start} and end {end}; \
         example: start 0s, end 8h"
    )]
    EmptyWindow {
        /// The start found.
        start: SimTime,
        /// The end found.
        end: SimTime,
    },
    /// A warm-up that ends before the window starts or at or after it ends.
    #[error(
        "the warm-up must end in [{start}, {end}), the window without its end, \
         found {found}; example: {start}"
    )]
    WarmUpOutsideWindow {
        /// The end of the warm-up found.
        found: SimTime,
        /// The start of the window.
        start: SimTime,
        /// The end of the window.
        end: SimTime,
    },
    /// Times that decrease.
    #[error(
        "{what}: times must not decrease, but value {index} at {found} follows one at {previous}"
    )]
    TimesOutOfOrder {
        /// The input, e.g. "signal changes".
        what: &'static str,
        /// The position of the value in the input, from 0.
        index: usize,
        /// The time of the value before it.
        previous: SimTime,
        /// Its time.
        found: SimTime,
    },
    /// A signal without a value at the start of the statistics.
    #[error(
        "the signal has no value at {start}, where the statistics start; its first change is \
         {}; record its value at or before {start}",
        match first { Some(t) => format!("at {t}"), None => "missing".to_owned() }
    )]
    NoValueAtStart {
        /// Where the statistics start: the end of the warm-up.
        start: SimTime,
        /// The time of the first change, if there is one.
        first: Option<SimTime>,
    },
    /// A place that never creates anything created an item.
    #[error(
        "conservation: place {by} created item {item} at {time}, and its type declares that it \
         never creates; allowed: a place that creates; example: `Creation::HeldUntilFirstMove`"
    )]
    CreatedAtNoCreator {
        /// The item.
        item: u64,
        /// The place.
        by: u32,
        /// When.
        time: SimTime,
    },
    /// An item was created while one of that id is alive.
    #[error(
        "conservation: place {by} created item {item} at {time}, and that item is already \
         alive; allowed: an id that is not in use; example: a new id"
    )]
    ItemAlreadyAlive {
        /// The item.
        item: u64,
        /// The place.
        by: u32,
        /// When.
        time: SimTime,
    },
    /// A fact about an item that is not alive.
    #[error(
        "conservation: a fact about item {item} at place {at}, time {time}, and that item is \
         not alive; allowed: an item created and not yet disposed of; example: a created item"
    )]
    ItemNotAlive {
        /// The item.
        item: u64,
        /// The place the fact states, or `u32::MAX` if it states none.
        at: u32,
        /// When.
        time: SimTime,
    },
    /// A fact about an item at a place it is not at.
    #[error(
        "conservation: item {item} is at place {found}, and a fact at {time} states place \
         {stated}; allowed: the place the item is at; example: place {found}"
    )]
    ItemElsewhere {
        /// The item.
        item: u64,
        /// The place the fact states.
        stated: u32,
        /// The place the item is at.
        found: u32,
        /// When.
        time: SimTime,
    },
    /// A place the fold was not told about.
    #[error(
        "conservation: place {place} is not one of the {places} places of this fold; allowed: \
         a position below {places}; example: 0"
    )]
    UnknownPlace {
        /// The place found.
        place: u32,
        /// How many there are.
        places: usize,
    },
    /// A state beyond what the place declares.
    #[error(
        "place {place} stated state {state} and declares {states} states; allowed: a position \
         below {states}; example: 0"
    )]
    UnknownState {
        /// The place.
        place: u32,
        /// The state found.
        state: u16,
        /// How many it declares.
        states: u16,
    },
    /// A person beyond how many the group has (ADR-0068 §7).
    #[error(
        "person {person} of place {place}, which has {people}; allowed: a number below {people}; \
         example: 0"
    )]
    UnknownPerson {
        /// The place.
        place: u32,
        /// The person found.
        person: u16,
        /// How many it has.
        people: u16,
    },
    /// An outcome beyond what the place declares (ADR-0035 §8).
    #[error(
        "place {place} decided outcome {outcome} and declares {outcomes} outcomes; allowed: a \
         position below {outcomes}; example: 0"
    )]
    UnknownOutcome {
        /// The place.
        place: u32,
        /// The outcome found.
        outcome: u16,
        /// How many it declares.
        outcomes: u16,
    },
    /// A group the fold was not told about (ADR-0056 §3).
    #[error(
        "item {item} is of group {group}, and this fold has {groups} groups; allowed: a \
         position below {groups}; example: 0"
    )]
    UnknownGroup {
        /// The item.
        item: u64,
        /// The group found.
        group: u32,
        /// How many there are.
        groups: usize,
    },
}
