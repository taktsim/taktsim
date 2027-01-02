//! The comparison document, `taktsim-comparison/2` (ADR-0036 §8): an open record,
//! keys sorted, no time of day, host or path.

use taktsim_adapters::csv::Column;
use taktsim_model::{
    Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, Value, record_schema,
};
use taktsim_stats::{ConfidenceLevel, StatsError};
use taktsim_units::SimDuration;

use crate::diagnostic::Diagnostic;
use crate::result::{Accuracy, Over, Provenance, format_word};
use crate::vocabulary::MetricUnit;

/// The format of a [`ComparisonDocument`].
///
/// ```
/// assert_eq!(taktsim_run::COMPARISON_FORMAT, "taktsim-comparison/2");
/// ```
pub const COMPARISON_FORMAT: &str = "taktsim-comparison/2";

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

/// What `gaps_beyond_threshold` counts, in a comparison and in its short form.
pub(crate) const GAPS_BEYOND_THRESHOLD: &str = "How many values have a gap larger than their threshold, whatever their verdict. Alone, such a gap does not make the comparison fail: see `failed_because`.";

/// What `score` is, in a comparison and in its short form.
pub(crate) const SCORE: &str = "How far the model is from the data, over every value with a `score`: the root of the mean of their squares. About 1 is what chance alone makes; after a fit to the same data it goes towards 0 and proves nothing. Smaller is closer only between comparisons with the same data, the same checks and as many runs, in which the same values have a score: the same gap counts for less where the model varies more or ran less often. It judges nothing: see `passed`. Absent when no value has one.";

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
        fields.describe_key(
            "value",
            "The mean of the defined values, or the exact value; absent if none is defined.",
        );
        fields.describe_key("values", "One per run (simulated) or per compared period (measured), `null` where undefined; over calendar shifts, the measured side is one value, their mean.");
        fields.describe_key("accuracy", "What can be said about the value's error.");
        fields.describe_key(
            "undefined",
            "The measured side: each period without a value, with the reason.",
        );
        fields.describe_key("ignored", "The measured shares of a check with ignored codes: the seconds left out in each compared period.");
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
        req period: u32 => "The period's number, from 0.",
        req reason: String => "`no_rows`, `empty_window`, `no_events`, `gap`, `no_reading_at_bound`, `counter_decreased`, `no_reported_value`, `unknown_at_start`, `all_ignored`, `after_end` (an order finished after the run ends) or `readings_fall_short`; an open word.",
    }
}

record! {
    /// The gap between the two sides and its interval (ADR-0036 §7).
    ///
    /// ```
    /// let gap = taktsim_run::Gap { value: -5.3, half_width: Some(7.3), level: Some(0.95), degrees_of_freedom: Some(42), method: Some("welch".into()), spread_ratio: None, lower: Some(-12.6), upper: Some(2.0) };
    /// assert!(gap.value.abs() < gap.half_width.unwrap());
    /// ```
    pub struct Gap ("the gap of a compared value", "{value: -5.3}") {
        req value: f64 => "Simulated minus measured.",
        opt lower: Option<f64> => "The interval's lower end, `value` minus `half_width`: above 0, the model is higher than the data.",
        opt upper: Option<f64> => "The interval's upper end, `value` plus `half_width`: below 0, the model is lower than the data.",
        opt half_width: Option<f64> => "The interval's half-width, at `level`.",
        opt level: Option<f64> => "The interval's level: 1 less `error_rate.per_value`.",
        opt degrees_of_freedom: Option<u32> => "Its degrees of freedom; absent for `prediction_joint`, which has no t quantile.",
        opt method: Option<String> => "`welch`, `prediction_from_simulated`, `prediction_from_measured`, `measured_only`, `simulated_only`, over calendar shifts `prediction_both_spreads`, or, for the times of orders, which are judged together, `prediction_joint`.",
        opt spread_ratio: Option<f64> => "Over two or more calendar shifts: the plant's shift-to-shift spread over the model's, each around the model's shift levels; absent when the model's shifts do not vary within a run.",
    }
}

record! {
    /// A threshold as declared, and its value in the metric's unit.
    ///
    /// ```
    /// let threshold = taktsim_run::ThresholdEntry { relative: Some(0.03), absolute: None, value: Some(0.0005) };
    /// assert_eq!(threshold.relative, Some(0.03));
    /// ```
    pub struct ThresholdEntry ("a threshold", "{relative: 0.03, value: 0.0005}") {
        opt relative: Option<f64> => "A share of the measured value, as a fraction.",
        opt absolute: Option<f64> => "In the metric's unit.",
        opt value: Option<f64> => "The threshold in the metric's unit; absent for a relative one without a measured value.",
    }
}

record! {
    /// The data a check reads.
    ///
    /// ```
    /// let data = taktsim_run::DataEntry { entity: "Line 1".into(), signal: "good".into(), signals: None, kind: "events".into() };
    /// assert_eq!(data.kind, "events");
    /// ```
    pub struct DataEntry ("the data of a check", "{entity: \"Line 1\", signal: good, kind: events}") {
        req entity: String => "The entity, as in the data.",
        req signal: String => "The signal, as in the data; the first, when several are read as one.",
        opt signals: Option<Vec<String>> => "When several signals are read as one, such as the reasons a plant's list has for one kind of stop: all of them; absent for a check of one signal.",
        req kind: String => "`events`, `interval_counts`, `counter`, `held` or `reported`.",
    }
}

record! {
    /// Which row of the metric a value is.
    ///
    /// ```
    /// let row = taktsim_run::RowEntry { statistic: None, factor: None, label: None, code: Some(6), codes: Some(vec![6, 8]), states: Some(vec!["off".into()]) };
    /// assert_eq!(row.code, Some(6));
    /// ```
    pub struct RowEntry ("the row of a metric", "{code: 2, states: [idle, starved]}") {
        opt statistic: Option<String> => "A lead time's statistic.",
        opt factor: Option<String> => "An OEE check's factor: `availability`, `performance`, `quality` or `oee`.",
        opt label: Option<String> => "The row of one class, as a checks file writes it in brackets: `material=bolt`, `order=W10-1`.",
        opt code: Option<u64> => "A state code: the lowest, when several stand for the same states.",
        opt codes: Option<Vec<u64>> => "When several codes stand for the same states and are read as one row: all of them, in numeric order; absent for a row of one code.",
        opt states: Option<Vec<String>> => "The states the code stands for.",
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
    ///     data: DataEntry { entity: "Line 1".into(), signal: "good".into(), signals: None, kind: "events".into() },
    ///     row: RowEntry { statistic: None, factor: None, label: None, code: None, codes: None, states: None },
    ///     unit: "items/s".into(),
    ///     simulated: side.clone(),
    ///     measured: side,
    ///     gap: None,
    ///     threshold: ThresholdEntry { relative: Some(0.03), absolute: None, value: None },
    ///     verdict: "not_judged".into(),
    ///     over: None,
    ///     score: None,
    ///     gap_beyond_threshold: None,
    ///     differs_beyond: None,
    ///     reason: Some("no_measured_value".into()),
    ///     next_step: None,
    ///     per_shift: None,
    /// };
    /// assert_eq!(entry.verdict, "not_judged");
    /// ```
    pub struct CheckEntry ("a compared value", "{metric: throughput(sink), verdict: agrees}") {
        req metric: String => "The metric, as in the result.",
        req data: DataEntry => "The data it was compared with.",
        req row: RowEntry => "Which row of the metric.",
        req unit: MetricUnit => "The unit of the values, the result's base unit.",
        req simulated: SideEntry => "The simulated side.",
        req measured: SideEntry => "The measured side.",
        opt gap: Option<Gap> => "The gap and its interval; absent when a side has no value. Without an interval, only `value` is there.",
        req threshold: ThresholdEntry => "The threshold.",
        opt over: Option<Over> => "The window of each compared period, from the period's start; absent with calendar shifts, where it is the shift.",
        req verdict: String => "`agrees`: shown within the threshold. `differs`: the gap is beyond the threshold by more than chance explains. `cannot_tell_yet`: the data are too few to say, for the `reason`. `not_judged`: no interval could be formed, for the `reason`.",
        opt reason: Option<String> => "For `cannot_tell_yet`: `not_shown_within`, the interval is too wide for the threshold (the comparison can still pass); `readings_fall_short`, the data stop too early, or start too late, in every period with readings; or `too_few_readings`, fewer than 10 in the periods left (with either, the comparison fails). For `not_judged`: `no_spread`, `no_measured_value`, `undefined_in_run` or, for the time of an order, `too_few_runs`.",
        opt score: Option<f64> => "How far the model is from the data: the size of the gap in standard errors of both sides, the same measure for values of any unit. About 1 is what chance alone makes; 0 when every value on both sides is the same number. It judges nothing: the verdict rests on the threshold. Absent without an interval.",
        opt gap_beyond_threshold: Option<bool> => "Whether the gap itself is larger than the threshold; absent without a gap. True beside `cannot_tell_yet`, more data could show that the value differs, not that it agrees.",
        opt differs_beyond: Option<f64> => "For `not_shown_within`: how large a gap these data could not show.",
        opt next_step: Option<NextStep> => "For `cannot_tell_yet` and `not_judged`: which data would help, where any would.",
        opt per_shift: Option<Vec<ShiftValue>> => "With calendar periods, each compared shift with a defined measured value: shown, not judged; the verdict rests on the mean over them.",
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
        req number: u32 => "Its number in the run, as in the result's `shifts`.",
        req shift: String => "The name of its pattern entry.",
        req from: String => "Its start, with the local offset in force then.",
        req to: String => "Its end, with the local offset in force then.",
        req measured: f64 => "The value the data give over it: one value, so nothing can be said about its error.",
        opt simulated: Option<f64> => "The mean of its value across replications, or its exact value; absent if undefined in every replication.",
        req accuracy: Vec<Accuracy> => "What can be said about the error of `simulated`: its interval across replications.",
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
        req id: String => "The id as given.",
        req complete: bool => "The stored document's `complete`.",
        req stop_reason: String => "The stored document's `stop_reason`.",
        req replications: u32 => "The counted replications, 1 for one run.",
        req start: String => "The model's `experiment.start`.",
        req horizon: SimDuration => "The model's horizon.",
        req provenance: Provenance => "The stored result's provenance, copied whole.",
    }
}

record! {
    /// The observation file a run was compared with.
    ///
    /// ```
    /// let o = taktsim_run::ObservationsSummary { rows: 3, used: 2, unused: 1, readings: Some(2), sha256: "0".repeat(64), source_offsets: vec!["+01:00".into()] };
    /// assert_eq!(o.rows, o.used + o.unused);
    /// ```
    pub struct ObservationsSummary ("the observations compared with", "{rows: 3, used: 2, unused: 1}") {
        req rows: u64 => "Its data rows.",
        req used: u64 => "Rows read into a measured value.",
        req unused: u64 => "Rows not used, each counted under one reason in `unused`.",
        opt readings: Option<u64> => "For the checks of events and held values: their readings in the periods compared, not left out. Fewer than 10 are too few to judge them.",
        req sha256: String => "The file's SHA-256.",
        req source_offsets: Vec<String> => "The UTC offsets its timestamps were written in.",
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
        req observations: ObservationsSummary => "The observation file.",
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
        req sha256: String => "Its SHA-256.",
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
        req index: u32 => "Its number, from 0; with calendar periods, the shift's number in the run.",
        req from: String => "Its start, in the start's offset; a shift's in the offset in force then.",
        req to: String => "Its end, in the start's offset; a shift's in the offset in force then.",
        req rows: u64 => "The data rows in it.",
        opt shift: Option<String> => "With calendar periods, the name of the shift's pattern entry.",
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
        req stated: f64 => "How often a model that is right within its thresholds gets one `differs` or more, at most, over the whole comparison.",
        req judged: u32 => "The values judged with an interval, over which `stated` is shared, the times of all orders together as one: with more checks each verdict is stricter, so adding a check can change the others.",
        opt per_value: Option<f64> => "The share of `stated` each value gets, `stated` / `judged`; absent when no value was judged with an interval.",
        req correction: String => "`bonferroni`.",
        req assumes: Vec<String> => "The assumptions, in words.",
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
    /// How many values have each verdict; together, all of them.
    ///
    /// ```
    /// let counts = taktsim_run::Counts { agrees: 5, cannot_tell_yet: 2, differs: 1, not_judged: 0 };
    /// assert_eq!(counts.agrees + counts.cannot_tell_yet + counts.differs + counts.not_judged, 8);
    /// ```
    pub struct Counts ("the counts of verdicts", "{agrees: 1, cannot_tell_yet: 0, differs: 0, not_judged: 0}") {
        req agrees: u32 => "Values shown within their threshold.",
        req cannot_tell_yet: u32 => "Values the data are too few to decide.",
        req differs: u32 => "Values that differ.",
        req not_judged: u32 => "Values not judged.",
    }
}

record! {
    /// What would help to decide a value: more seeds, more periods or more readings, as
    /// fields a program can act on (ADR-0052).
    ///
    /// ```
    /// use taktsim_run::NextStep;
    ///
    /// let step = NextStep {
    ///     needs: vec!["more_seeds".into()],
    ///     seeds: Some(18),
    ///     seeds_are: Some("about".into()),
    ///     run_arguments: Some(vec!["--seed".into(), "1..18".into()]),
    ///     readings: None,
    /// };
    /// assert_eq!(step.needs, ["more_seeds"]);
    /// ```
    pub struct NextStep ("what would help to decide a value", "{needs: [more_seeds], seeds: 18, seeds_are: about, run_arguments: [\"--seed\", \"1..18\"]}") {
        req needs: Vec<String> => "What would help; one alone is not always enough: `more_seeds`, run the model with more seeds; `more_periods`, compare more periods or shifts; `more_readings`, data over the time in `readings`; `matching_entity`, the data have no row of the check's entity and signal, so name one they have; `matching_start`, all its rows lie outside the time the run covers, so set `experiment.start` to when they were taken; `longer_run`, the order is finished after the run ends, in the data or in the model; `varying_times`, the model's time for the order is the same in every run, so there is no spread to judge by. An open word.",
        opt seeds: Option<u64> => "How many seeds could show the value within its threshold, if the gap and the spreads stay where they are.",
        opt seeds_are: Option<String> => "How good `seeds` is: `about`, or `at_least` where only a lower bound is known.",
        opt run_arguments: Option<Vec<String>> => "For `more_seeds`: arguments that `taktsim run` accepts for this model, in place of the `--seed` it was run with. More than 1,000 seeds need a budget of runs and of seconds; the seconds are a suggestion, an hour.",
        opt readings: Option<CoverageWanted> => "For `more_readings`: the time compared, which the data should cover.",
    }
}

record! {
    /// The value a warning is about: its check and its row.
    ///
    /// ```
    /// use taktsim_run::{CheckRef, DataEntry, RowEntry};
    ///
    /// let of = CheckRef {
    ///     index: 1,
    ///     metric: "lead_time(sink)".into(),
    ///     row: RowEntry { statistic: Some("p90".into()), factor: None, label: None, code: None, codes: None, states: None },
    ///     data: DataEntry { entity: "Line 1".into(), signal: "lead_time".into(), signals: None, kind: "events".into() },
    /// };
    /// assert_eq!(of.row.statistic.as_deref(), Some("p90"));
    /// ```
    pub struct CheckRef ("the value a warning is about", "{index: 1, metric: lead_time(sink), row: {statistic: p90}}") {
        req index: u64 => "The place of its check in the checks file's checks, from 0.",
        req metric: String => "Its metric, as in the comparison's `checks`.",
        req row: RowEntry => "Its row, as in the comparison's `checks`; without keys when the warning is about every row of the check.",
        req data: DataEntry => "Its data, as in the comparison's `checks`.",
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
        req metric: String => "The metric.",
        req reason: String => "`no_code`.",
        req state: String => "The state named by no code.",
    }
}

record! {
    /// An order of the model that a check of every order left out.
    ///
    /// ```
    /// let n = taktsim_run::OrderNotCompared { metric: "order_completion()".into(), order: "W10-1".into(), reason: "no_row".into() };
    /// assert_eq!(n.reason, "no_row");
    /// ```
    pub struct OrderNotCompared ("an order not compared", "{metric: order_completion(), order: W10-1, reason: no_row}") {
        req metric: String => "The metric.",
        req order: String => "The order.",
        req reason: String => "`no_row`: no row of the data names it; an open word.",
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
        req reason: String => "Why its rows were not used; an open word.",
        req entity: String => "Their entity.",
        req signal: String => "Their signal.",
        req count: u64 => "How many.",
        req first_row: u64 => "The first row's line.",
        req last_row: u64 => "The last row's line.",
        opt code: Option<u64> => "For `ignored_code`: the code.",
        opt label: Option<String> => "For `ignored_code`: its label.",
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
    ///     periods_left_out: vec![0],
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
        req periods_left_out: Vec<u32> => "The numbers of the periods (or shifts) left out of the checks of events and held values, because `before_first` or `after_last` is more than twice `longest_between` and lies in them (`readings_fall_short`).",
        req checks_affected: Vec<CoverageCheck> => "The checks whose compared time reaches before the first or after the last reading, in the order of the checks file.",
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
    ///     data: DataEntry { entity: "Line 1".into(), signal: "good".into(), signals: None, kind: "events".into() },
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
impl Eq for RowEntry {}
impl Eq for CheckRef {}
impl Eq for NextStep {}

record! {
    /// Which periods were compared, if the checks file fits a model to some (ADR-0073 §1).
    ///
    /// ```
    /// let later = taktsim_run::FitPeriods { fitted: 20, held_out: 10, judged: "held_out".into() };
    /// assert_eq!(later.judged, "held_out");
    /// ```
    pub struct FitPeriods ("which periods were compared", "{fitted: 20, held_out: 10, judged: held_out}") {
        req fitted: u32 => "How many periods a fit uses: the first ones, without those in `except`.",
        req held_out: u32 => "How many it does not: the last ones.",
        req judged: String => "Which of them were compared: `held_out`, or `fitted` in the part of a calibration that looks at the periods it was fitted to.",
    }
}

/// The comparison of a stored run or experiment with measured data (ADR-0036 §8).
/// `passed` says whether the comparison failed, which a gap over its threshold that the
/// data do not settle does not do: `gaps_beyond_threshold` counts those too.
///
/// ```
/// use taktsim_run::ComparisonDocument;
///
/// fn decide(document: &ComparisonDocument) -> bool { document.passed }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ComparisonDocument {
    /// True exactly when `failed_because` is empty.
    pub passed: bool,
    /// What made it fail, each once: `differs`, `not_judged`, `readings_fall_short`,
    /// `too_few_readings`.
    pub failed_because: Vec<String>,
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
    /// How many values have a gap larger than their threshold, whatever their verdict;
    /// `None` in a document from before 0.4.
    pub gaps_beyond_threshold: Option<u32>,
    /// How far the model is from the data: the root of the mean of the squares of its
    /// values' scores; `None` when no value has one, and in a document from before 0.6.
    pub score: Option<f64>,
    /// Model rows not asked about.
    pub not_compared: Vec<NotCompared>,
    /// The orders that a check of every order left out; written only when there is one.
    pub orders_not_compared: Vec<OrderNotCompared>,
    /// Every unused row, in groups.
    pub unused: Vec<UnusedGroup>,
    /// Which part of the periods was compared; `None` unless the checks file has `fit`.
    pub fit_periods: Option<FitPeriods>,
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
            .with("failed_because", &self.failed_because)
            .with("compared", &self.compared)
            .with("against", &self.against)
            .with("checks_file", &self.checks_file)
            .with("periods", &self.periods)
            .with("error_rate", &self.error_rate)
            .with("checks", &self.checks)
            .with("counts", &self.counts)
            .with_optional("gaps_beyond_threshold", self.gaps_beyond_threshold.as_ref())
            .with_optional("score", self.score.as_ref())
            .with("not_compared", &self.not_compared)
            .with_optional(
                "orders_not_compared",
                (!self.orders_not_compared.is_empty()).then_some(&self.orders_not_compared),
            )
            .with("unused", &self.unused)
            .with_optional("fit_periods", self.fit_periods.as_ref())
            .with("taktsim_version", &self.taktsim_version)
            .with_optional(
                "warnings",
                (!self.warnings.is_empty()).then_some(&self.warnings),
            )
    }
}

impl Record for ComparisonDocument {
    const EXPECTED: &'static str = "a comparison";
    const EXAMPLE: &'static str = "{format: taktsim-comparison/2, passed: true}";
    const SCHEMA_NAME: Option<&'static str> = Some("Comparison");
    const DESCRIPTION: Option<&'static str> = Some(
        "The comparison of a stored run or experiment with measured data. `passed` is false when something is shown to be wrong or could not be judged; it is true too while a gap larger than its threshold is not shown yet, so read `gaps_beyond_threshold` beside it. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ComparisonFormat>("format");
        let passed = fields.required("passed");
        fields.describe_key(
            "passed",
            "True exactly when `failed_because` is empty; the exit code is then 0, otherwise 5.",
        );
        let failed_because = fields.required("failed_because");
        fields.describe_key("failed_because", "What made the comparison fail, each once: `differs` and `not_judged`, a value has that verdict; `readings_fall_short` and `too_few_readings`, a value cannot be told yet for that reason. An open word; empty when it passed.");
        let compared = fields.required("compared");
        let against = fields.required("against");
        let checks_file = fields.required("checks_file");
        let periods = fields.required("periods");
        fields.describe_key(
            "periods",
            "Every compared period or shift, with its number of data rows.",
        );
        let error_rate = fields.required("error_rate");
        let checks = fields.required("checks");
        fields.describe_key("checks", "One entry per value asked for, in the checks file's order, and within a check by code.");
        let counts = fields.required("counts");
        let gaps_beyond_threshold = fields.optional("gaps_beyond_threshold");
        let score = fields.optional("score");
        crate::result::describe_all(
            fields,
            &[
                ("compared", "The run or experiment."),
                ("against", "The measured data."),
                ("checks_file", "The checks file, by its hash."),
                (
                    "error_rate",
                    "How often, at most, a comparison of a correct model says `differs` for one value or more.",
                ),
                ("counts", "How many values have each verdict."),
                ("gaps_beyond_threshold", GAPS_BEYOND_THRESHOLD),
                ("score", SCORE),
            ],
        );
        let not_compared = fields.required("not_compared");
        fields.describe_key(
            "not_compared",
            "States of a compared component that no code of the checks file names.",
        );
        let orders_not_compared = fields.optional::<Vec<OrderNotCompared>>("orders_not_compared");
        fields.describe_key(
            "orders_not_compared",
            "The orders of the model that a check of every order left out, because no row of the data names them; absent when there is none.",
        );
        let unused = fields.required("unused");
        fields.describe_key("unused", "Every data row not used, in groups with one reason; `rows` of the observations is `used` plus these counts.");
        let fit_periods = fields.optional("fit_periods");
        fields.describe_key("fit_periods", "With `fit` in the checks file: which part of the periods was compared. The model is judged by periods that it was not fitted to.");
        let taktsim_version = fields.required("taktsim_version");
        fields.describe_key(
            "taktsim_version",
            "The version of the program that compared.",
        );
        let warnings = fields.optional::<Vec<Diagnostic>>("warnings");
        fields.describe_key(
            "warnings",
            "The comparison's warnings, as on stderr; absent when there is none.",
        );
        format?;
        Some(Self {
            passed: passed?,
            failed_because: failed_because?,
            compared: compared?,
            against: against?,
            checks_file: checks_file?,
            periods: periods?,
            error_rate: error_rate?,
            checks: checks?,
            counts: counts?,
            gaps_beyond_threshold: gaps_beyond_threshold?,
            score: score?,
            not_compared: not_compared?,
            orders_not_compared: orders_not_compared?.unwrap_or_default(),
            unused: unused?,
            fit_periods: fit_periods?,
            taktsim_version: taktsim_version?,
            warnings: warnings?.unwrap_or_default(),
        })
    }
}

/// The JSON Schema of a [`ComparisonDocument`].
///
/// ```
/// let schema = taktsim_run::comparison_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-comparison/2");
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
