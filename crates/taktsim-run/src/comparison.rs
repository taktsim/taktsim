//! The comparison document, `taktsim-comparison/1` (ADR-0036 §8): an open record,
//! keys sorted, no time of day, host or path.

use taktsim_adapters::csv::Column;
use taktsim_model::{
    Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, Value, record_schema,
};
use taktsim_stats::{ConfidenceLevel, StatsError};
use taktsim_units::SimDuration;

use crate::diagnostic::Diagnostic;
use crate::result::{Accuracy, Provenance, format_word};

/// The format of a [`ComparisonDocument`].
///
/// ```
/// assert_eq!(taktsim_run::COMPARISON_FORMAT, "taktsim-comparison/1");
/// ```
pub const COMPARISON_FORMAT: &str = "taktsim-comparison/1";

format_word!(ComparisonFormat, COMPARISON_FORMAT);

/// A record whose keys are its fields' names: each `req` field is required, each
/// `opt` field an `Option`, left out when `None`. A field followed by `=> "…"` has that
/// text as its doc comment and as its description in the schema.
macro_rules! record {
    (
        $(#[$meta:meta])*
        pub struct $name:ident ($expected:literal, $example:literal) {
            $( $(#[$fmeta:meta])* $kind:ident $field:ident : $ty:ty $(=> $description:literal)? ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $( $(#[$fmeta])* $(#[doc = $description])? pub $field: $ty ),*
        }

        impl Encode for $name {
            fn encode(&self) -> Json {
                let json = Json::object([]);
                $( let json = record!(@encode $kind json, stringify!($field), self.$field); )*
                json
            }
        }

        impl Record for $name {
            const EXPECTED: &'static str = $expected;
            const EXAMPLE: &'static str = $example;
            const OPEN: bool = true;

            fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
                $( let $field = record!(@read $kind fields, stringify!($field)); )*
                $( $( fields.describe_key(stringify!($field), $description); )? )*
                Some(Self { $( $field: $field? ),* })
            }
        }
    };
    (@encode req $json:ident, $key:expr, $value:expr) => { $json.with($key, &$value) };
    (@encode opt $json:ident, $key:expr, $value:expr) => { $json.with_optional($key, $value.as_ref()) };
    (@read req $fields:ident, $key:expr) => { $fields.required($key) };
    (@read opt $fields:ident, $key:expr) => { $fields.optional($key) };
}

pub(crate) use record;

/// A number or `null`, in a list of values.
pub(crate) struct Maybe(pub(crate) Option<f64>);

impl Decode for Maybe {
    const EXPECTED: &'static str = "a number or null";
    const EXAMPLE: &'static str = "0.5";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Null => Some(Self(None)),
            Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::List(_)
            | Value::Map(_) => f64::decode(node, cx).map(|x| Self(Some(x))),
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([(
            "type",
            Json::Array(vec![Json::from("number"), Json::from("null")]),
        )])
    }
}

pub(crate) fn encode_values(values: &[Option<f64>]) -> Json {
    Json::Array(
        values
            .iter()
            .map(|v| v.map_or(Json::Null, Json::from))
            .collect(),
    )
}

/// The simulated or the measured side of one value.
///
/// ```
/// use taktsim_run::SideEntry;
///
/// let side = SideEntry { value: Some(2.0), values: vec![Some(1.0), Some(3.0), None], accuracy: vec![], undefined: None, ignored: None };
/// assert_eq!(side.values.iter().flatten().count(), 2);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SideEntry {
    /// The mean of the defined values, or the exact value; `None` if none is defined.
    pub value: Option<f64>,
    /// One per replication or per compared period, `None` where undefined.
    pub values: Vec<Option<f64>>,
    /// What can be said about its error (ADR-0024 §4).
    pub accuracy: Vec<Accuracy>,
    /// The measured side: each undefined period with its reason.
    pub undefined: Option<Vec<Undefined>>,
    /// The measured shares of a check with ignored codes: the seconds left out in each
    /// compared period (ADR-0036 §5).
    pub ignored: Option<Vec<f64>>,
}

impl Encode for SideEntry {
    fn encode(&self) -> Json {
        Json::object([])
            .with_optional("value", self.value.as_ref())
            .with("values", &encode_values(&self.values))
            .with("accuracy", &self.accuracy)
            .with_optional("undefined", self.undefined.as_ref())
            .with_optional("ignored", self.ignored.as_ref())
    }
}

impl Record for SideEntry {
    const EXPECTED: &'static str = "one side of a compared value";
    const EXAMPLE: &'static str = "{value: 0.5, values: [0.4, 0.6], accuracy: []}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let value = fields.optional("value");
        let values = fields.required::<Vec<Maybe>>("values");
        let accuracy = fields.required("accuracy");
        let undefined = fields.optional("undefined");
        let ignored = fields.optional("ignored");
        Some(Self {
            value: value?,
            values: values?.into_iter().map(|m| m.0).collect(),
            accuracy: accuracy?,
            undefined: undefined?,
            ignored: ignored?,
        })
    }
}

record! {
    /// A period whose measured value is undefined, and why (ADR-0036 §5).
    ///
    /// ```
    /// let undefined = taktsim_run::Undefined { period: 3, reason: "no_rows".into() };
    /// assert_eq!(undefined.reason, "no_rows");
    /// ```
    pub struct Undefined ("an undefined period", "{period: 3, reason: no_rows}") {
        /// The period's number, from 0.
        req period: u32,
        /// `no_rows`, `empty_window`, `no_events`, `gap`, `no_reading_at_bound`,
        /// `counter_decreased`, `no_reported_value`, `unknown_at_start` or `all_ignored`;
        /// an open word.
        req reason: String,
    }
}

record! {
    /// The gap between the two sides and its interval (ADR-0036 §7).
    ///
    /// ```
    /// let gap = taktsim_run::Gap { value: -5.3, half_width: Some(7.3), level: Some(0.95), degrees_of_freedom: Some(42), method: Some("welch".into()), spread_ratio: None };
    /// assert!(gap.value.abs() < gap.half_width.unwrap());
    /// ```
    pub struct Gap ("the gap of a compared value", "{value: -5.3}") {
        /// Simulated minus measured.
        req value: f64,
        /// The interval's half-width, at `level`.
        opt half_width: Option<f64>,
        /// The interval's level, 1 − α/k.
        opt level: Option<f64>,
        /// Its degrees of freedom.
        opt degrees_of_freedom: Option<u32>,
        /// `welch`, `prediction_from_simulated`, `prediction_from_measured`,
        /// `measured_only`, `simulated_only` or, over calendar shifts,
        /// `prediction_both_spreads` (ADR-0042 §2).
        opt method: Option<String>,
        /// Over two or more calendar shifts: the plant's shift-to-shift spread over the
        /// model's, each around the model's shift levels (ADR-0042 §3); absent when the
        /// model's shifts do not vary within a run.
        opt spread_ratio: Option<f64>,
    }
}

record! {
    /// A threshold as declared, and its value in the metric's unit.
    ///
    /// ```
    /// let threshold = taktsim_run::ThresholdEntry { relative: Some(0.03), absolute: None, value: 0.0005 };
    /// assert_eq!(threshold.relative, Some(0.03));
    /// ```
    pub struct ThresholdEntry ("a threshold", "{relative: 0.03, value: 0.0005}") {
        /// A share of the measured value, as a fraction.
        opt relative: Option<f64>,
        /// In the metric's unit.
        opt absolute: Option<f64>,
        /// In the metric's unit.
        req value: f64,
    }
}

record! {
    /// The data a check reads.
    ///
    /// ```
    /// let data = taktsim_run::DataEntry { entity: "Line 1".into(), signal: "good".into(), kind: "events".into() };
    /// assert_eq!(data.kind, "events");
    /// ```
    pub struct DataEntry ("the data of a check", "{entity: \"Line 1\", signal: good, kind: events}") {
        /// The entity, as in the data.
        req entity: String,
        /// The signal, as in the data.
        req signal: String,
        /// `events`, `interval_counts`, `counter` or `held`.
        req kind: String,
    }
}

record! {
    /// Which row of the metric a value is.
    ///
    /// ```
    /// let row = taktsim_run::RowEntry { statistic: None, factor: None, code: Some(6), codes: Some(vec![6, 8]), states: Some(vec!["off".into()]) };
    /// assert_eq!(row.code, Some(6));
    /// ```
    pub struct RowEntry ("the row of a metric", "{code: 2, states: [idle, starved]}") {
        /// A lead time's statistic.
        opt statistic: Option<String>,
        /// An OEE check's factor: `availability`, `performance`, `quality` or `oee`
        /// (ADR-0039 §10).
        opt factor: Option<String>,
        /// A state code: the lowest, when several stand for the same states.
        opt code: Option<u64>,
        /// When several codes stand for the same states and are read as one row: all of
        /// them, in numeric order (ADR-0046); absent for a row of one code.
        opt codes: Option<Vec<u64>>,
        /// The states the code stands for.
        opt states: Option<Vec<String>>,
    }
}

record! {
    /// One value asked for, judged or not.
    ///
    /// ```
    /// use taktsim_run::{CheckEntry, DataEntry, RowEntry, SideEntry, ThresholdEntry};
    ///
    /// let side = SideEntry { value: None, values: vec![], accuracy: vec![], undefined: None, ignored: None };
    /// let entry = CheckEntry {
    ///     metric: "throughput(sink)".into(),
    ///     data: DataEntry { entity: "Line 1".into(), signal: "good".into(), kind: "events".into() },
    ///     row: RowEntry { statistic: None, factor: None, code: None, codes: None, states: None },
    ///     unit: "items/s".into(),
    ///     simulated: side.clone(),
    ///     measured: side,
    ///     gap: None,
    ///     threshold: ThresholdEntry { relative: Some(0.03), absolute: None, value: 0.0 },
    ///     verdict: "not_judged".into(),
    ///     shown_within_threshold: None,
    ///     differs_beyond: None,
    ///     reason: Some("no_measured_value".into()),
    ///     per_shift: None,
    /// };
    /// assert_eq!(entry.verdict, "not_judged");
    /// ```
    pub struct CheckEntry ("a compared value", "{metric: throughput(sink), verdict: agrees}") {
        /// The metric, as in the result.
        req metric: String,
        /// The data it was compared with.
        req data: DataEntry,
        /// Which row of the metric.
        req row: RowEntry,
        /// The unit of the values, the result's base unit.
        req unit: String,
        /// The simulated side.
        req simulated: SideEntry,
        /// The measured side.
        req measured: SideEntry,
        /// The gap and its interval; `None` when neither side has a value.
        opt gap: Option<Gap>,
        /// The threshold.
        req threshold: ThresholdEntry,
        /// `agrees`, `differs` or `not_judged`.
        req verdict: String,
        /// Whether the whole interval lies within the threshold.
        opt shown_within_threshold: Option<bool>,
        /// For an agreement not shown within: how large a gap could have hidden.
        opt differs_beyond: Option<f64>,
        /// Why a value was not judged.
        opt reason: Option<String>,
        /// With calendar periods, each compared shift with a defined measured value:
        /// shown, not judged; the verdict rests on the mean over them (ADR-0037 §10).
        opt per_shift: Option<Vec<ShiftValue>>,
    }
}

record! {
    /// One compared shift of a value with calendar periods (ADR-0037 §10): its measured
    /// value and the simulated mean of the same shift across replications. Shown, not
    /// judged: the shifts of one run are not independent, so the verdict rests on their
    /// mean.
    ///
    /// ```
    /// let late = taktsim_run::ShiftValue {
    ///     number: 1,
    ///     shift: "late".into(),
    ///     from: "2026-03-23T14:00:00+01:00".into(),
    ///     to: "2026-03-23T22:00:00+01:00".into(),
    ///     measured: 0.021,
    ///     simulated: Some(0.023),
    ///     accuracy: vec![],
    /// };
    /// assert_eq!(late.shift, "late");
    /// ```
    pub struct ShiftValue ("one compared shift of a value", "{number: 1, shift: late, measured: 0.021}") {
        /// Its number in the run, as in the result's `shifts`.
        req number: u32,
        /// The name of its pattern entry.
        req shift: String,
        /// Its start, with the local offset in force then.
        req from: String,
        /// Its end, with the local offset in force then.
        req to: String,
        /// The value the data give over it.
        req measured: f64,
        /// The mean of its value across replications, or its exact value; `None` if
        /// undefined in every replication.
        opt simulated: Option<f64>,
        /// What can be said about the simulated mean's error (ADR-0024 §4): its interval
        /// across replications.
        req accuracy: Vec<Accuracy>,
    }
}

record! {
    /// What was compared: the stored run or experiment.
    ///
    /// ```
    /// use taktsim_run::Compared;
    ///
    /// fn replications(compared: &Compared) -> u32 { compared.replications }
    /// ```
    pub struct Compared ("what was compared", "{id: exp-…}") {
        /// The id as given.
        req id: String,
        /// The stored document's `complete`.
        req complete: bool,
        /// The stored document's `stop_reason`.
        req stop_reason: String,
        /// The counted replications, 1 for one run.
        req replications: u32,
        /// The model's `experiment.start`.
        req start: String,
        /// The model's horizon.
        req horizon: SimDuration,
        /// The stored result's provenance, copied whole.
        req provenance: Provenance,
    }
}

record! {
    /// The observation file a run was compared with.
    ///
    /// ```
    /// let o = taktsim_run::ObservationsSummary { rows: 3, used: 2, unused: 1, sha256: "0".repeat(64), source_offsets: vec!["+01:00".into()] };
    /// assert_eq!(o.rows, o.used + o.unused);
    /// ```
    pub struct ObservationsSummary ("the observations compared with", "{rows: 3, used: 2, unused: 1}") {
        /// Its data rows.
        req rows: u64,
        /// Rows read into a measured value.
        req used: u64,
        /// Rows not used, each counted under one reason in `unused`.
        req unused: u64,
        /// The file's SHA-256.
        req sha256: String,
        /// The UTC offsets its timestamps were written in.
        req source_offsets: Vec<String>,
    }
}

record! {
    /// What a run was compared with: in M15a, observations.
    ///
    /// ```
    /// use taktsim_run::Against;
    ///
    /// fn rows(against: &Against) -> u64 { against.observations.rows }
    /// ```
    pub struct Against ("what was compared with", "{observations: {rows: 3}}") {
        /// The observation file.
        req observations: ObservationsSummary,
    }
}

record! {
    /// The checks file's hash.
    ///
    /// ```
    /// let file = taktsim_run::ChecksFileHash { sha256: "0".repeat(64) };
    /// assert_eq!(file.sha256.len(), 64);
    /// ```
    pub struct ChecksFileHash ("the checks file", "{sha256: …}") {
        /// Its SHA-256.
        req sha256: String,
    }
}

record! {
    /// A compared period.
    ///
    /// ```
    /// let p = taktsim_run::PeriodEntry { index: 0, from: "2026-03-02T06:00:00+01:00".into(), to: "2026-03-02T14:00:00+01:00".into(), rows: 10, shift: None };
    /// assert_eq!(p.index, 0);
    /// ```
    pub struct PeriodEntry ("a compared period", "{index: 0}") {
        /// Its number, from 0; with calendar periods, the shift's number in the run.
        req index: u32,
        /// Its start, in the start's offset; a shift's in the offset in force then.
        req from: String,
        /// Its end, in the start's offset; a shift's in the offset in force then.
        req to: String,
        /// The data rows in it.
        req rows: u64,
        /// With calendar periods, the name of the shift's pattern entry (ADR-0037 §10).
        opt shift: Option<String>,
    }
}

record! {
    /// What is claimed about a wrong `differs` (ADR-0036 §7).
    ///
    /// ```
    /// let rate = taktsim_run::ErrorRate { stated: 0.05, judged: 8, per_value: Some(0.00625), correction: "bonferroni".into(), assumes: vec![] };
    /// assert_eq!(Some(rate.stated / f64::from(rate.judged)), rate.per_value);
    /// ```
    pub struct ErrorRate ("the error rate", "{stated: 0.05}") {
        /// The level for the whole comparison.
        req stated: f64,
        /// The values judged with an interval, k.
        req judged: u32,
        /// α/k; absent when no value was judged with an interval (ADR-0047 §3).
        opt per_value: Option<f64>,
        /// `bonferroni`.
        req correction: String,
        /// The assumptions, in words.
        req assumes: Vec<String>,
    }
}

/// The level of a whole comparison or what-if: α = 5 %, fixed (ADR-0036 §7, ADR-0038 §5).
pub(crate) const LEVEL: ConfidenceLevel = ConfidenceLevel::DEFAULT;

/// The level of each of `k` values judged with an interval, α/k (Bonferroni), or
/// `None` when no value was (ADR-0047 §3): the one rule of `error_rate.per_value` in
/// both documents.
pub(crate) fn per_value(k: u32) -> Result<Option<f64>, StatsError> {
    if k == 0 {
        return Ok(None);
    }
    LEVEL.bonferroni(k).map(|level| Some(level.alpha()))
}

record! {
    /// How many values agree, differ and were not judged.
    ///
    /// ```
    /// let counts = taktsim_run::Counts { agrees: 7, agrees_not_shown: 2, differs: 1, not_judged: 0 };
    /// assert!(counts.agrees_not_shown <= counts.agrees);
    /// ```
    pub struct Counts ("the counts of verdicts", "{agrees: 1, agrees_not_shown: 0, differs: 0, not_judged: 0}") {
        /// Values that agree.
        req agrees: u32,
        /// Of those, values not shown within their threshold.
        req agrees_not_shown: u32,
        /// Values that differ.
        req differs: u32,
        /// Values not judged.
        req not_judged: u32,
    }
}

record! {
    /// A model row the checks file could have asked about and did not.
    ///
    /// ```
    /// let n = taktsim_run::NotCompared { metric: "state_shares(weld)".into(), reason: "no_code".into(), state: "setup".into() };
    /// assert_eq!(n.reason, "no_code");
    /// ```
    pub struct NotCompared ("a row not compared", "{metric: state_shares(weld), reason: no_code, state: setup}") {
        /// The metric.
        req metric: String,
        /// `no_code`.
        req reason: String,
        /// The state named by no code.
        req state: String,
    }
}

record! {
    /// Rows not used, with one reason, entity and signal (ADR-0036 §9).
    ///
    /// ```
    /// let g = taktsim_run::UnusedGroup { reason: "unmapped".into(), entity: "M3".into(), signal: "temperature".into(), count: 2, first_row: 4, last_row: 9, code: None, label: None };
    /// assert!(g.first_row <= g.last_row);
    /// ```
    pub struct UnusedGroup ("a group of unused rows", "{reason: unmapped, entity: M3, signal: temperature, count: 2, first_row: 4, last_row: 9}") {
        /// Why its rows were not used; an open word.
        req reason: String,
        /// Their entity.
        req entity: String,
        /// Their signal.
        req signal: String,
        /// How many.
        req count: u64,
        /// The first row's line.
        req first_row: u64,
        /// The last row's line.
        req last_row: u64,
        /// For `ignored_code`: the code.
        opt code: Option<u64>,
        /// For `ignored_code`: its label.
        opt label: Option<String>,
    }
}

record! {
    /// How far the readings of the data reach across the time compared: the facts of a
    /// `compare.beyond_readings` warning (ADR-0051). Times are RFC 3339 in the offset of
    /// the run's start. Durations are seconds of compared time, as numbers, like every
    /// time in a comparison (`ignored`, a lead time's value): the compared time is the
    /// windows of the values that read their data as events or held values, in the
    /// periods where those values are defined.
    ///
    /// ```
    /// use taktsim_run::{Coverage, CoverageWanted};
    ///
    /// let coverage = Coverage {
    ///     readings: 3,
    ///     first: "2026-03-02T06:00:00+01:00".into(),
    ///     last: "2026-03-02T06:02:23+01:00".into(),
    ///     time_compared: 28_800.0,
    ///     before_first: 0.0,
    ///     after_last: 28_657.0,
    ///     longest_between: 87.0,
    ///     periods_compared: 5,
    ///     periods_without_readings: vec![1, 2, 3, 4],
    ///     checks_affected: vec![],
    ///     wanted: CoverageWanted {
    ///         from: "2026-03-02T06:00:00+01:00".into(),
    ///         to: "2026-03-06T14:00:00+01:00".into(),
    ///     },
    /// };
    /// // The warning speaks because an edge is longer than every time between two readings.
    /// assert!(coverage.after_last > coverage.longest_between);
    /// ```
    pub struct Coverage ("how far the readings reach", "{readings: 3, first: \"2026-03-02T06:00:00+01:00\", last: \"2026-03-02T06:02:23+01:00\"}") {
        req readings: u64 => "How many rows were read: rows with a plausible value of an entity and signal that some check names, wherever they lie in time.",
        req first: String => "The instant of the first reading, RFC 3339 in the offset of the run's start.",
        req last: String => "The instant of the last reading, RFC 3339 in the offset of the run's start.",
        req time_compared: f64 => "Seconds of compared time: the windows of the checks whose data are events or held values, in the periods where their values are defined, each moment counted once.",
        req before_first: f64 => "Seconds of compared time before the first reading.",
        req after_last: f64 => "Seconds of compared time after the last reading.",
        req longest_between: f64 => "Seconds of compared time between two readings that follow each other, the longest such stretch; 0 with fewer than two readings. The warning is given when `before_first` or `after_last` is longer than this.",
        req periods_compared: u32 => "How many periods (or shifts) are compared: the length of the comparison's periods.",
        req periods_without_readings: Vec<u32> => "The numbers of the compared periods (or shifts) without a reading of any checked entity and signal; each is left out of every value (`no_rows`).",
        req checks_affected: Vec<CoverageCheck> => "The checks whose values read compared time before the first or after the last reading, in the order of the checks file.",
        req wanted: CoverageWanted => "What to do next: readings of these checks' data over this time leave no compared time beyond them.",
    }
}

record! {
    /// A check whose values read compared time beyond the readings (ADR-0051).
    ///
    /// ```
    /// use taktsim_run::{CoverageCheck, DataEntry};
    ///
    /// let check = CoverageCheck {
    ///     index: 0,
    ///     metric: "throughput(sink)".into(),
    ///     data: DataEntry { entity: "Line 1".into(), signal: "good".into(), kind: "events".into() },
    /// };
    /// assert_eq!(check.data.kind, "events");
    /// ```
    pub struct CoverageCheck ("a check that reads beyond the readings", "{index: 0, metric: throughput(sink)}") {
        req index: u64 => "Its place in the checks file's checks, from 0.",
        req metric: String => "Its metric, as the checks file names it.",
        req data: DataEntry => "The data it reads: entity, signal and kind.",
    }
}

record! {
    /// The time readings are wanted over, so that no compared time lies beyond them
    /// (ADR-0051).
    ///
    /// ```
    /// let wanted = taktsim_run::CoverageWanted {
    ///     from: "2026-03-02T06:00:00+01:00".into(),
    ///     to: "2026-03-06T14:00:00+01:00".into(),
    /// };
    /// assert!(wanted.from < wanted.to);
    /// ```
    pub struct CoverageWanted ("the time readings are wanted over", "{from: \"2026-03-02T06:00:00+01:00\", to: \"2026-03-06T14:00:00+01:00\"}") {
        req from: String => "The first compared period's start, RFC 3339 in the offset of the run's start.",
        req to: String => "The last compared period's end, RFC 3339 in the offset of the run's start.",
    }
}

// Every number of a coverage is finite: seconds from whole nanoseconds, never NaN, so
// equality is an equivalence and a `Diagnostic`, which carries one, stays `Eq`.
impl Eq for Coverage {}
impl Eq for CoverageCheck {}
impl Eq for CoverageWanted {}
impl Eq for DataEntry {}

/// The comparison of a stored run or experiment with measured data (ADR-0036 §8).
/// `passed` is the only field a reader uses to decide.
///
/// ```
/// use taktsim_run::ComparisonDocument;
///
/// fn decide(document: &ComparisonDocument) -> bool { document.passed }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ComparisonDocument {
    /// True exactly when no value differs and every value was judged.
    pub passed: bool,
    /// What was compared.
    pub compared: Compared,
    /// What it was compared with.
    pub against: Against,
    /// The checks file.
    pub checks_file: ChecksFileHash,
    /// Every compared period.
    pub periods: Vec<PeriodEntry>,
    /// The claim about a wrong `differs`.
    pub error_rate: ErrorRate,
    /// One entry per value asked for, in the checks file's order.
    pub checks: Vec<CheckEntry>,
    /// The counts of verdicts.
    pub counts: Counts,
    /// Model rows not asked about.
    pub not_compared: Vec<NotCompared>,
    /// Every unused row, in groups.
    pub unused: Vec<UnusedGroup>,
    /// The comparing build's package version.
    pub taktsim_version: String,
    /// Every warning the comparison gives, as stderr shows them (ADR-0042 §6); written
    /// only when there is one.
    pub warnings: Vec<Diagnostic>,
}

impl ComparisonDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::ComparisonDocument;
    ///
    /// fn print(document: &ComparisonDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for ComparisonDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &COMPARISON_FORMAT)
            .with("passed", &self.passed)
            .with("compared", &self.compared)
            .with("against", &self.against)
            .with("checks_file", &self.checks_file)
            .with("periods", &self.periods)
            .with("error_rate", &self.error_rate)
            .with("checks", &self.checks)
            .with("counts", &self.counts)
            .with("not_compared", &self.not_compared)
            .with("unused", &self.unused)
            .with("taktsim_version", &self.taktsim_version)
            .with_optional(
                "warnings",
                (!self.warnings.is_empty()).then_some(&self.warnings),
            )
    }
}

impl Record for ComparisonDocument {
    const EXPECTED: &'static str = "a comparison";
    const EXAMPLE: &'static str = "{format: taktsim-comparison/1, passed: true}";
    const SCHEMA_NAME: Option<&'static str> = Some("Comparison");
    const DESCRIPTION: Option<&'static str> = Some(
        "The comparison of a stored run or experiment with measured data. `passed` is the only field a reader uses to decide. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ComparisonFormat>("format");
        let passed = fields.required("passed");
        let compared = fields.required("compared");
        let against = fields.required("against");
        let checks_file = fields.required("checks_file");
        let periods = fields.required("periods");
        let error_rate = fields.required("error_rate");
        let checks = fields.required("checks");
        let counts = fields.required("counts");
        let not_compared = fields.required("not_compared");
        let unused = fields.required("unused");
        let taktsim_version = fields.required("taktsim_version");
        let warnings = fields.optional::<Vec<Diagnostic>>("warnings");
        format?;
        Some(Self {
            passed: passed?,
            compared: compared?,
            against: against?,
            checks_file: checks_file?,
            periods: periods?,
            error_rate: error_rate?,
            checks: checks?,
            counts: counts?,
            not_compared: not_compared?,
            unused: unused?,
            taktsim_version: taktsim_version?,
            warnings: warnings?.unwrap_or_default(),
        })
    }
}

/// The JSON Schema of a [`ComparisonDocument`].
///
/// ```
/// let schema = taktsim_run::comparison_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-comparison/1");
/// ```
#[must_use]
pub fn comparison_schema() -> Json {
    record_schema::<ComparisonDocument>().with("title", &COMPARISON_FORMAT)
}

/// The JSON Schema of one row of an observation CSV (ADR-0017, ADR-0036 §11): its five
/// fields as strings; the header and dialect are in the description.
///
/// ```
/// let schema = taktsim_run::observations_schema();
/// assert_eq!(schema["required"].as_array().map(<[_]>::len), Some(5));
/// ```
#[must_use]
pub fn observations_schema() -> Json {
    let properties = Json::Object(
        Column::ALL
            .iter()
            .map(|column| {
                (
                    column.name().to_owned(),
                    Json::object([
                        ("type", Json::from("string")),
                        ("description", Json::from(column.allowed())),
                        ("examples", Json::Array(vec![Json::from(column.example())])),
                    ]),
                )
            })
            .collect(),
    );
    Json::object([
        (
            "$schema",
            Json::from("https://json-schema.org/draft/2020-12/schema"),
        ),
        ("title", Json::from("taktsim observations, one CSV row")),
        (
            "description",
            Json::from(
                "One data row of an observation CSV: UTF-8, RFC 4180, `,` between fields, `\\n` or `\\r\\n` between rows, an optional byte-order mark. The first line that is not blank is a header naming exactly the columns timestamp, entity, signal, value and unit, in any order. An empty value is a missing value.",
            ),
        ),
        ("type", Json::from("object")),
        ("properties", properties),
        (
            "required",
            Json::Array(Column::ALL.iter().map(|c| Json::from(c.name())).collect()),
        ),
        ("additionalProperties", Json::from(false)),
    ])
}

#[cfg(test)]
mod tests {
    use super::{LEVEL, per_value};

    /// One rule for both documents (ADR-0047 §3): α/k over the values judged with an
    /// interval, and none when k = 0.
    #[test]
    fn the_level_per_value_is_alpha_over_k_or_none() {
        assert_eq!(LEVEL.alpha(), 0.05);
        assert_eq!(per_value(0).unwrap(), None);
        assert_eq!(per_value(1).unwrap(), Some(0.05));
        assert_eq!(per_value(8).unwrap(), Some(0.05 / 8.0));
    }
}
