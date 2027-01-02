//! The result document (ADR-0024 §3, §4): one document for every run, stored and
//! printed byte for byte the same. Readers ignore unknown keys, so later versions
//! can add fields; nothing here is shaped around a factory or a confidence
//! interval.

use std::collections::BTreeMap;

use taktsim_components::Kpi;
use taktsim_model::{
    Decode, Decoder, Encode, Fields, Json, ModelHash, Node, Record, Schemas, Segment, SystemHash,
    Value, record_schema,
};
use taktsim_stats::{
    ConfidenceInterval, ConfidenceLevel, ReplicationPlan, StatsError, clopper_pearson,
};
use taktsim_trace::TraceHash;
use taktsim_units::{Ratio, SimDuration};

use crate::diagnostic::Diagnostic;
use crate::id::{ExperimentId, RunId};
use crate::vocabulary::{MetricUnit, NoIntervalReason};
use crate::what_if_document::ShareIntervalEntry;

/// The format of a [`ResultDocument`]. A new major number only for a breaking
/// change.
///
/// ```
/// assert_eq!(taktsim_run::RESULT_FORMAT, "taktsim-result/1");
/// ```
pub const RESULT_FORMAT: &str = "taktsim-result/1";

/// The format of a [`ValidationReport`].
///
/// ```
/// assert_eq!(taktsim_run::VALIDATION_FORMAT, "taktsim-validation/1");
/// ```
pub const VALIDATION_FORMAT: &str = "taktsim-validation/1";

/// A key whose value is one fixed word: a document's format.
macro_rules! format_word {
    ($name:ident, $word:expr) => {
        struct $name;

        impl ::taktsim_model::Decode for $name {
            const EXPECTED: &'static str = $word;
            const EXAMPLE: &'static str = $word;

            fn decode(
                node: &::taktsim_model::Node,
                cx: &mut ::taktsim_model::Decoder,
            ) -> Option<Self> {
                if matches!(node.value(), ::taktsim_model::Value::Str(text) if text == $word) {
                    Some(Self)
                } else {
                    cx.wrong_type::<Self>(node);
                    None
                }
            }

            fn schema(_: &mut ::taktsim_model::Schemas) -> ::taktsim_model::Json {
                ::taktsim_model::Json::object([("const", ::taktsim_model::Json::from($word))])
            }
        }
    };
}

pub(crate) use format_word;

format_word!(ResultFormat, RESULT_FORMAT);
format_word!(ValidationFormat, VALIDATION_FORMAT);

/// Any JSON value, kept as it is: a model's normalized form, or a changed value.
pub(crate) struct AnyJson(pub(crate) Json);

impl Encode for AnyJson {
    fn encode(&self) -> Json {
        self.0.clone()
    }
}

impl Decode for AnyJson {
    const EXPECTED: &'static str = "a JSON value";
    const EXAMPLE: &'static str = "{name: line}";

    fn decode(node: &Node, _: &mut Decoder) -> Option<Self> {
        Some(Self(node.to_json()))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([])
    }
}

/// Gives each of `keys` its description in the schema.
pub(crate) fn describe_all(fields: &mut Fields<'_, '_>, keys: &[(&str, &str)]) {
    for (key, description) in keys {
        fields.describe_key(key, description);
    }
}

/// What `experiment_id` is, in a result and in its short form.
pub(crate) const EXPERIMENT_ID: &str = "The name of the result, which `compare`, `what-if` and `store show` take. Absent if a run is not kept. An experiment that was cut short can have one and not be in the store.";

/// A list with at least one entry.
struct NonEmpty<T>(Vec<T>);

impl<T: Decode> Decode for NonEmpty<T> {
    const EXPECTED: &'static str = "a list with at least one entry";
    const EXAMPLE: &'static str = "[a]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let list = Vec::<T>::decode(node, cx)?;
        if list.is_empty() {
            cx.not_allowed(node, "an empty list", Self::EXPECTED, Self::EXAMPLE);
            return None;
        }
        Some(Self(list))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<T>()),
            ("minItems", Json::from(1)),
        ])
    }
}

/// A SHA-256 as 64 lowercase hex digits.
pub(crate) struct Sha256<T>(pub(crate) T);

impl<T: std::str::FromStr> Decode for Sha256<T> {
    const EXPECTED: &'static str = "a SHA-256 as 64 lowercase hex digits";
    const EXAMPLE: &'static str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const SCHEMA_NAME: Option<&'static str> = Some("Sha256");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Ok(hash) = text.parse() {
            Some(Self(hash))
        } else {
            cx.not_allowed(node, text.clone(), Self::EXPECTED, Self::EXAMPLE);
            None
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from("^[0-9a-f]{64}$")),
        ])
    }
}

/// The result of a run: what ran, how it ended, and what it measured. `complete`
/// is the only field a reader uses to decide; `stop_reason` only explains.
///
/// ```
/// use taktsim_model::{Format, decode_str};
/// use taktsim_run::ResultDocument;
///
/// let text = r#"{
///   "format": "taktsim-result/1", "complete": false, "stop_reason": "event_limit",
///   "provenance": {
///     "engine": "taktsim-core", "engine_version": "0.1.0",
///     "package": "taktsim-components", "package_version": "0.1.0",
///     "model_hash": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
///     "system_hash": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
///     "platform": "x86_64-linux", "seeds": [42]
///   },
///   "runs": [{"complete": false, "stop_reason": "event_limit", "end_time": "1min",
///             "events": 3, "records": 5, "seed": 42}],
///   "metrics": [], "unreported": [],
///   "a_field_of_a_later_version": {"ignored": true}
/// }"#;
/// let result: ResultDocument = decode_str(text, Format::Json)?;
/// assert!(!result.complete);
/// assert_eq!(result.experiment_id, None);
/// assert_eq!(result.runs[0].seed, Some(42));
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ResultDocument {
    /// Whether the run, or the experiment, finished what was asked. If not, the
    /// numbers hold only for the stated `over` and must not be compared with a
    /// complete result.
    pub complete: bool,
    /// Present exactly when every entry of `runs` has a `run_id`.
    pub experiment_id: Option<ExperimentId>,
    /// Why it stopped: an open set of words, for explanation only.
    pub stop_reason: String,
    /// What it came from.
    pub provenance: Provenance,
    /// At least one.
    pub runs: Vec<RunEntry>,
    /// What it measured.
    pub metrics: Vec<Metric>,
    /// What the model declares that this result does not hold.
    pub unreported: Vec<Unreported>,
    /// The warm-up the KPIs leave out: present exactly for a steady-state experiment
    /// (ADR-0026 §5).
    pub warm_up: Option<WarmUpReport>,
    /// Each shift of each calendar that meets the KPI window, with its own metrics:
    /// present exactly when the model has a calendar (ADR-0037 §8).
    pub shifts: Option<Vec<ShiftEntry>>,
}

impl ResultDocument {
    /// The document as stored and printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// # use taktsim_model::{Format, decode_str};
    /// # let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    /// # let text = format!(r#"{{"format": "taktsim-result/1", "complete": true, "stop_reason": "horizon",
    /// #   "provenance": {{"engine": "e", "engine_version": "1", "package": "p", "package_version": "1",
    /// #     "model_hash": "{hash}", "system_hash": "{hash}", "platform": "x", "seeds": []}},
    /// #   "runs": [{{"complete": true, "stop_reason": "horizon", "end_time": "1h", "events": 0, "records": 0}}],
    /// #   "metrics": [], "unreported": []}}"#);
    /// # let result: taktsim_run::ResultDocument = decode_str(&text, Format::Json)?;
    /// let text = result.to_text();
    /// assert!(text.starts_with("{\n  \"complete\": true,\n"));
    /// assert!(text.ends_with("}\n"));
    /// assert_eq!(decode_str::<taktsim_run::ResultDocument>(&text, Format::Json)?, result);
    /// # Ok::<(), taktsim_model::LoadErrors>(())
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let outline = Self {
            complete: self.complete,
            experiment_id: self.experiment_id.clone(),
            stop_reason: self.stop_reason.clone(),
            provenance: self.provenance.clone(),
            runs: self.runs.clone(),
            metrics: Vec::new(),
            unreported: self.unreported.clone(),
            warm_up: self.warm_up.clone(),
            shifts: self.shifts.as_ref().map(|_| Vec::new()),
        };
        let mut text = String::new();
        write_object(&mut text, 0, &outline.encode(), |text, key| match key {
            "metrics" => {
                write_list(text, 1, &self.metrics, Metric::write);
                true
            }
            "shifts" => {
                let shifts = self.shifts.as_deref().unwrap_or_default();
                write_list(text, 1, shifts, ShiftEntry::write);
                true
            }
            _ => false,
        });
        text.push('\n');
        text
    }
}

/// Writes `outline`, an object at `depth`, as [`Json::to_pretty`] does; `list` writes the
/// value of a key itself, or returns `false`.
///
/// A result is written so, one row at a time: with a row per order, the JSON value of the
/// whole document takes many times the memory of its text (issue #219).
fn write_object(
    out: &mut String,
    depth: usize,
    outline: &Json,
    list: impl Fn(&mut String, &str) -> bool,
) {
    out.push('{');
    for (i, (key, value)) in outline.as_object().into_iter().flatten().enumerate() {
        out.push_str(if i > 0 { "," } else { "" });
        new_line(out, depth + 1);
        out.push_str(&Json::from(key.as_str()).to_pretty());
        out.push_str(": ");
        if !list(out, key) {
            write_value(out, depth + 1, value);
        }
    }
    new_line(out, depth);
    out.push('}');
}

/// Writes `items` as a list at `depth`, each with `write` one level deeper.
fn write_list<T>(
    out: &mut String,
    depth: usize,
    items: &[T],
    write: impl Fn(&T, &mut String, usize),
) {
    if items.is_empty() {
        out.push_str("[]");
        return;
    }
    out.push('[');
    for (i, item) in items.iter().enumerate() {
        out.push_str(if i > 0 { "," } else { "" });
        new_line(out, depth + 1);
        write(item, out, depth + 1);
    }
    new_line(out, depth);
    out.push(']');
}

/// Writes `value` at `depth`. A line end in its text is never part of a string, where it
/// is escaped.
fn write_value(out: &mut String, depth: usize, value: &Json) {
    for (i, line) in value.to_pretty().split('\n').enumerate() {
        if i > 0 {
            new_line(out, depth);
        }
        out.push_str(line);
    }
}

fn new_line(out: &mut String, depth: usize) {
    out.push('\n');
    out.extend(std::iter::repeat_n("  ", depth));
}

impl Encode for ResultDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &RESULT_FORMAT)
            .with("complete", &self.complete)
            .with_optional("experiment_id", self.experiment_id.as_ref())
            .with("stop_reason", &self.stop_reason)
            .with("provenance", &self.provenance)
            .with("runs", &self.runs)
            .with("metrics", &self.metrics)
            .with("unreported", &self.unreported)
            .with_optional("warm_up", self.warm_up.as_ref())
            .with_optional("shifts", self.shifts.as_ref())
    }
}

impl Record for ResultDocument {
    const EXPECTED: &'static str = "a result document";
    const EXAMPLE: &'static str = "{format: taktsim-result/1, complete: true}";
    const DESCRIPTION: Option<&'static str> =
        Some("The result of a run. Readers use `complete` to decide and ignore unknown keys.");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ResultFormat>("format");
        let complete = fields.required("complete");
        let experiment_id = fields.optional("experiment_id");
        let stop_reason = fields.required("stop_reason");
        let provenance = fields.required("provenance");
        let runs = fields.required::<NonEmpty<RunEntry>>("runs");
        let metrics = fields.required("metrics");
        let unreported = fields.required("unreported");
        let warm_up = fields.optional("warm_up");
        let shifts = fields.optional("shifts");
        describe_all(
            fields,
            &[
                (
                    "complete",
                    "Whether the run, or the experiment, finished what was asked. If not, the numbers hold only for the time in each `over`; do not compare them with a complete result.",
                ),
                ("experiment_id", EXPERIMENT_ID),
                (
                    "stop_reason",
                    "Why it stopped, such as `horizon`, `seeds_finished`, `precision_reached` or `event_limit`. An open word that only explains: decide by `complete`.",
                ),
                ("provenance", "What the result came from."),
                ("runs", "Each run the result counts, by seed."),
                (
                    "metrics",
                    "What the runs measured. Over several runs, each value is the mean over them.",
                ),
                (
                    "unreported",
                    "What the model declares in `observe` or `experiment.precision` and this result has no value for.",
                ),
                (
                    "warm_up",
                    "For a steady-state experiment: the time at the start that the KPIs leave out.",
                ),
                (
                    "shifts",
                    "For a model with a calendar: each shift of it that meets the time the KPIs cover, with its own metrics.",
                ),
            ],
        );
        format?;
        Some(Self {
            complete: complete?,
            experiment_id: experiment_id?,
            stop_reason: stop_reason?,
            provenance: provenance?,
            runs: runs?.0,
            metrics: metrics?,
            unreported: unreported?,
            warm_up: warm_up?,
            shifts: shifts?,
        })
    }
}

/// One shift of a run, or of every replication of an experiment (ADR-0037 §8): one
/// occurrence of one entry of a calendar's pattern, and every metric of the run folded
/// over its window. The shifts of one run are not independent of each other, since a
/// shift inherits the line the one before it left, so the spread between them is not
/// an accuracy statement: an interval comes only from the same shift across
/// replications.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::{Over, ShiftEntry};
///
/// let early = ShiftEntry {
///     calendar: "two-shift".into(),
///     shift: "early".into(),
///     number: 0,
///     date: "2026-03-23".into(),
///     from: "2026-03-23T06:00:00+01:00".into(),
///     to: "2026-03-23T14:00:00+01:00".into(),
///     over: Over::Window { from: "0s".parse()?, to: "8h".parse()? },
///     whole: true,
///     metrics: vec![],
///     unreported: vec![],
/// };
/// assert_eq!(early.encode()["over"]["to"], "8h");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ShiftEntry {
    /// The calendar's id.
    pub calendar: String,
    /// The name of its pattern entry.
    pub shift: String,
    /// Its number in the run for its calendar, from 0 in time order, counting every
    /// shift from time zero, so it does not depend on the warm-up.
    pub number: u32,
    /// The local date it starts on, `YYYY-MM-DD`.
    pub date: String,
    /// Its start, RFC 3339 with the local offset in force then.
    pub from: String,
    /// Its end, RFC 3339 with the local offset in force then.
    pub to: String,
    /// Its window in simulation time, cut to the run's KPI window.
    pub over: Over,
    /// `false` when the run's window cut it: `over` is then the part folded.
    pub whole: bool,
    /// Every metric of the run, folded over `over`.
    pub metrics: Vec<Metric>,
    /// What the model declares that has no value in this shift.
    pub unreported: Vec<Unreported>,
}

impl ShiftEntry {
    /// Writes it at `depth`, one row at a time.
    fn write(&self, out: &mut String, depth: usize) {
        let outline = Self {
            calendar: self.calendar.clone(),
            shift: self.shift.clone(),
            number: self.number,
            date: self.date.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            over: self.over,
            whole: self.whole,
            metrics: Vec::new(),
            unreported: self.unreported.clone(),
        };
        write_object(out, depth, &outline.encode(), |out, key| {
            let listed = key == "metrics";
            if listed {
                write_list(out, depth + 1, &self.metrics, Metric::write);
            }
            listed
        });
    }
}

impl Encode for ShiftEntry {
    fn encode(&self) -> Json {
        Json::object([])
            .with("calendar", &self.calendar)
            .with("shift", &self.shift)
            .with("number", &self.number)
            .with("date", &self.date)
            .with("from", &self.from)
            .with("to", &self.to)
            .with("over", &self.over)
            .with("whole", &self.whole)
            .with("metrics", &self.metrics)
            .with("unreported", &self.unreported)
    }
}

impl Record for ShiftEntry {
    const EXPECTED: &'static str = "one shift of a result";
    const EXAMPLE: &'static str =
        "{calendar: two-shift, shift: early, number: 0, date: 2026-03-23, whole: true}";
    const SCHEMA_NAME: Option<&'static str> = Some("ShiftEntry");
    const DESCRIPTION: Option<&'static str> = Some(
        "One shift of a calendar, with every metric of the run folded over its \
         window. The shifts of one run are not independent of each other, so the spread \
         between them is not an accuracy statement; a shift's interval comes only from the \
         same shift across replications.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let calendar = fields.required("calendar");
        let shift = fields.required("shift");
        let number = fields.required("number");
        let date = fields.required("date");
        let from = fields.required("from");
        let to = fields.required("to");
        let over = fields.required("over");
        let whole = fields.required("whole");
        let metrics = fields.required("metrics");
        let unreported = fields.required("unreported");
        describe_all(
            fields,
            &[
                ("calendar", "The calendar's id."),
                ("shift", "The shift's name in the calendar's pattern."),
                (
                    "number",
                    "The shift's number in the run, from 0 in time order for its calendar; shifts in the warm-up count too.",
                ),
                ("date", "The local date it starts on, YYYY-MM-DD."),
                ("from", "Its start, RFC 3339 with the local offset."),
                ("to", "Its end, RFC 3339 with the local offset."),
                (
                    "over",
                    "Its time from the start of the run, cut to the time the KPIs cover.",
                ),
                (
                    "whole",
                    "Whether all of the shift lies in the time the KPIs cover; if not, `over` is the part measured.",
                ),
                (
                    "metrics",
                    "The metrics of the run, over this shift; those of the orders are only over the whole run.",
                ),
                (
                    "unreported",
                    "What the model declares that has no value in this shift.",
                ),
            ],
        );
        Some(Self {
            calendar: calendar?,
            shift: shift?,
            number: number?,
            date: date?,
            from: from?,
            to: to?,
            over: over?,
            whole: whole?,
            metrics: metrics?,
            unreported: unreported?,
        })
    }
}

/// The warm-up a steady-state result leaves out of its KPIs (spec §6, ADR-0026 §5):
/// the rule, and where the KPIs' window starts. M7's counters still cover the whole
/// run, and each metric's `over` says which window it is over.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::WarmUpReport;
///
/// let fixed = WarmUpReport { rule: "fixed".into(), length: "2h".parse()?, mser5: None };
/// assert_eq!(fixed.encode().to_string(), r#"{"length":"2h","rule":"fixed"}"#);
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarmUpReport {
    /// How the warm-up was chosen: `fixed` or `mser5`, an open set of words.
    pub rule: String,
    /// Its length from time zero: where every KPI's window starts. For a run too short
    /// for MSER-5, the whole run, so no KPI has a value.
    pub length: SimDuration,
    /// What MSER-5 read and found, for the rule `mser5`.
    pub mser5: Option<Mser5Report>,
}

impl Encode for WarmUpReport {
    fn encode(&self) -> Json {
        Json::object([])
            .with("rule", &self.rule)
            .with("length", &self.length)
            .with_optional("mser5", self.mser5.as_ref())
    }
}

impl Record for WarmUpReport {
    const EXPECTED: &'static str = "the warm-up of a steady-state result";
    const EXAMPLE: &'static str = "{rule: fixed, length: 2h}";
    const SCHEMA_NAME: Option<&'static str> = Some("WarmUp");
    const DESCRIPTION: Option<&'static str> = Some(
        "The warm-up a steady-state result leaves out of its KPIs: `length` is where their \
         window starts.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let rule = fields.required("rule");
        let length = fields.required("length");
        let mser5 = fields.optional("mser5");
        describe_all(
            fields,
            &[
                (
                    "rule",
                    "How its length was chosen: `fixed`, by the model, or `mser5`, found in the runs. An open word.",
                ),
                (
                    "length",
                    "How long it is: the KPIs count from here. As long as the run if the run ended before the warm-up did or was too short to find it, and then no KPI has a value.",
                ),
                ("mser5", "With the rule `mser5`: what it read and found."),
            ],
        );
        Some(Self {
            rule: rule?,
            length: length?,
            mser5: mser5?,
        })
    }
}

/// What MSER-5 read and found (ADR-0014 §5, ADR-0026 §3, ADR-0030): the system WIP
/// averaged over each `interval`, the mean of that series over `replications` runs, and
/// the truncation point. An experiment's runs are its pilot, which it does not count,
/// and `pilot_seeds` names them; a run on its own reads itself. `deleted_batches` and
/// `at_search_limit` are left out when the series was too short to search.
///
/// ```
/// use taktsim_run::Mser5Report;
///
/// let found = Mser5Report {
///     series: "wip()".into(),
///     interval: "1.44min".parse()?,
///     replications: 10,
///     pilot_seeds: Some((1..=10).map(|j| (1 << 52) + j).collect()),
///     observations: 1000,
///     batches: 200,
///     deleted_batches: Some(34),
///     at_search_limit: Some(false),
/// };
/// assert!(found.deleted_batches.is_some_and(|d| d <= found.batches / 2));
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mser5Report {
    /// The series it read, as an observable: `wip()`, the system WIP.
    pub series: String,
    /// The length of the interval each observation averages over.
    pub interval: SimDuration,
    /// How many replications the series is the mean of.
    pub replications: u32,
    /// The seeds of those replications when the experiment does not count them, its
    /// pilot (ADR-0030); `None` when MSER-5 read the counted runs themselves: a run on
    /// its own, or an experiment that ended inside its pilot.
    pub pilot_seeds: Option<Vec<u64>>,
    /// The observations of the series: the complete intervals of the run.
    pub observations: u64,
    /// The complete batches of 5 observations.
    pub batches: u64,
    /// The batches the warm-up takes, d*; `None` if the series was too short.
    pub deleted_batches: Option<u64>,
    /// Whether d* lies at the end of the search, half the batches: the warm-up may be
    /// longer than this run can show. `None` if the series was too short.
    pub at_search_limit: Option<bool>,
}

impl Encode for Mser5Report {
    fn encode(&self) -> Json {
        Json::object([])
            .with("series", &self.series)
            .with("interval", &self.interval)
            .with("replications", &self.replications)
            .with_optional("pilot_seeds", self.pilot_seeds.as_ref())
            .with("observations", &self.observations)
            .with("batches", &self.batches)
            .with_optional("deleted_batches", self.deleted_batches.as_ref())
            .with_optional("at_search_limit", self.at_search_limit.as_ref())
    }
}

impl Record for Mser5Report {
    const EXPECTED: &'static str = "what MSER-5 read and found";
    const EXAMPLE: &'static str =
        "{series: wip(), interval: 1.44min, replications: 10, observations: 1000, batches: 200}";
    const SCHEMA_NAME: Option<&'static str> = Some("Mser5");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let series = fields.required("series");
        let interval = fields.required("interval");
        let replications = fields.required("replications");
        let pilot_seeds = fields.optional("pilot_seeds");
        let observations = fields.required("observations");
        let batches = fields.required("batches");
        let deleted_batches = fields.optional("deleted_batches");
        let at_search_limit = fields.optional("at_search_limit");
        describe_all(
            fields,
            &[
                (
                    "series",
                    "The series it read, as an observable: `wip()`, the units in the line.",
                ),
                ("interval", "The time each observation averages over."),
                ("replications", "How many runs the series is the mean of."),
                (
                    "pilot_seeds",
                    "The seeds of those runs if the experiment does not count them; absent if it read the counted runs.",
                ),
                ("observations", "How many observations the series has."),
                ("batches", "How many batches of 5 observations."),
                (
                    "deleted_batches",
                    "How many batches the warm-up takes; absent if the series was too short.",
                ),
                (
                    "at_search_limit",
                    "Whether the warm-up found is the longest one looked for, half the run: the true one may be longer. Absent if the series was too short.",
                ),
            ],
        );
        Some(Self {
            series: series?,
            interval: interval?,
            replications: replications?,
            pilot_seeds: pilot_seeds?,
            observations: observations?,
            batches: batches?,
            deleted_batches: deleted_batches?,
            at_search_limit: at_search_limit?,
        })
    }
}

/// What a result came from (spec §7 Layer 3). `platform` is the only field that
/// differs across targets.
///
/// ```
/// use taktsim_model::{Encode, ModelHash};
/// use taktsim_run::Provenance;
///
/// let provenance = Provenance {
///     engine: "taktsim-core".into(),
///     engine_version: "0.1.0".into(),
///     package: "taktsim-components".into(),
///     package_version: "0.1.0".into(),
///     model_hash: ModelHash::of(b"model"),
///     system_hash: "18c3cbaad4e836fd4c29a17ba0a88ff553dfb516a69886db10ed2efb09d89904".parse()?,
///     platform: "x86_64-linux".into(),
///     seeds: vec![42],
/// };
/// assert_eq!(provenance.encode()["seeds"][0], taktsim_model::Json::from(42));
/// # Ok::<(), taktsim_model::ParseHashError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    /// The engine's name.
    pub engine: String,
    /// The engine's version.
    pub engine_version: String,
    /// The domain package's name.
    pub package: String,
    /// The domain package's version.
    pub package_version: String,
    /// The model hash.
    pub model_hash: ModelHash,
    /// The system hash.
    pub system_hash: SystemHash,
    /// Where it ran, such as `x86_64-linux`.
    pub platform: String,
    /// The seeds used; empty for a model that draws nothing.
    pub seeds: Vec<u64>,
}

impl Encode for Provenance {
    fn encode(&self) -> Json {
        Json::object([])
            .with("engine", &self.engine)
            .with("engine_version", &self.engine_version)
            .with("package", &self.package)
            .with("package_version", &self.package_version)
            .with("model_hash", &self.model_hash.to_string())
            .with("system_hash", &self.system_hash.to_string())
            .with("platform", &self.platform)
            .with("seeds", &self.seeds)
    }
}

impl Record for Provenance {
    const EXPECTED: &'static str = "the provenance of a result";
    const EXAMPLE: &'static str = "{engine: taktsim-core, engine_version: 0.1.0}";
    const SCHEMA_NAME: Option<&'static str> = Some("Provenance");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let engine = fields.required("engine");
        let engine_version = fields.required("engine_version");
        let package = fields.required("package");
        let package_version = fields.required("package_version");
        let model_hash = fields.required::<Sha256<ModelHash>>("model_hash");
        let system_hash = fields.required::<Sha256<SystemHash>>("system_hash");
        let platform = fields.required("platform");
        let seeds = fields.required("seeds");
        describe_all(
            fields,
            &[
                ("engine", "The engine's name."),
                ("engine_version", "The engine's version."),
                (
                    "package",
                    "The name of the package the component types come from.",
                ),
                (
                    "package_version",
                    "That package's version; `package_version` of `taktsim describe` is the program's own.",
                ),
                (
                    "model_hash",
                    "The SHA-256 of the model as it ran, `--set` values included.",
                ),
                (
                    "system_hash",
                    "The SHA-256 of the line alone, without `model`, `experiment`, `observe`, `orders` and `exceptions`: equal for two results of the same line, also with other orders or exceptions.",
                ),
                (
                    "platform",
                    "Where it ran, such as `x86_64-linux`. No number depends on it.",
                ),
                (
                    "seeds",
                    "The seeds the result counts; empty for a model that draws nothing.",
                ),
            ],
        );
        Some(Self {
            engine: engine?,
            engine_version: engine_version?,
            package: package?,
            package_version: package_version?,
            model_hash: model_hash?.0,
            system_hash: system_hash?.0,
            platform: platform?,
            seeds: seeds?,
        })
    }
}

/// One run of a result. `run_id` and `trace` are present exactly when the run
/// reached its end and is in the store.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::RunEntry;
///
/// let partial = RunEntry {
///     complete: false,
///     stop_reason: "event_limit".into(),
///     end_time: "1min".parse()?,
///     events: 3,
///     records: 5,
///     run_id: None,
///     seed: Some(42),
///     trace: None,
/// };
/// assert_eq!(partial.encode()["run_id"], taktsim_model::Json::Null);
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEntry {
    /// Whether this run finished what was asked.
    pub complete: bool,
    /// Why it stopped.
    pub stop_reason: String,
    /// The simulation time at its end.
    pub end_time: SimDuration,
    /// Events delivered.
    pub events: u64,
    /// Records in its trace.
    pub records: u64,
    /// Its name in the store, if it is kept.
    pub run_id: Option<RunId>,
    /// Its seed; absent if it has none.
    pub seed: Option<u64>,
    /// Its trace, if it is kept.
    pub trace: Option<TraceRef>,
}

impl Encode for RunEntry {
    fn encode(&self) -> Json {
        Json::object([])
            .with("complete", &self.complete)
            .with("stop_reason", &self.stop_reason)
            .with("end_time", &self.end_time)
            .with("events", &self.events)
            .with("records", &self.records)
            .with_optional("run_id", self.run_id.as_ref())
            .with_optional("seed", self.seed.as_ref())
            .with_optional("trace", self.trace.as_ref())
    }
}

impl Record for RunEntry {
    const EXPECTED: &'static str = "one run of a result";
    const EXAMPLE: &'static str = "{complete: true, stop_reason: horizon, end_time: 8h}";
    const SCHEMA_NAME: Option<&'static str> = Some("RunEntry");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let complete = fields.required("complete");
        let stop_reason = fields.required("stop_reason");
        let end_time = fields.required("end_time");
        let events = fields.required("events");
        let records = fields.required("records");
        let run_id = fields.optional("run_id");
        let seed = fields.optional("seed");
        let trace = fields.optional("trace");
        describe_all(
            fields,
            &[
                ("complete", "Whether this run reached its end."),
                (
                    "stop_reason",
                    "Why it stopped: `horizon`; `drained`, no unit was left and nothing to happen; `standstill`, in a model with orders: units are left and nothing is left to happen; `event_limit`; `cancelled`. An open word that only explains.",
                ),
                ("end_time", "The simulation time at its end."),
                ("events", "How many events it processed."),
                ("records", "How many records its trace has."),
                (
                    "run_id",
                    "Its name in the store, which `trace query` takes; absent if it is not kept.",
                ),
                ("seed", "Its seed; absent for a model that draws nothing."),
                (
                    "trace",
                    "Where its trace is; absent if the run is not kept. The file may be gone from the store, after `--no-traces` for one.",
                ),
            ],
        );
        Some(Self {
            complete: complete?,
            stop_reason: stop_reason?,
            end_time: end_time?,
            events: events?,
            records: records?,
            run_id: run_id?,
            seed: seed?,
            trace: trace?,
        })
    }
}

/// Where a run's trace is and what it holds. `path` is relative to the store and
/// uses `/` on every target.
///
/// ```
/// use taktsim_run::TraceRef;
/// use taktsim_trace::TraceHash;
///
/// let trace = TraceRef {
///     path: "runs/id/trace.takt".into(),
///     bytes: 100,
///     trace_format: 4,
///     record_format: "taktsim-core/2".into(),
///     message_format: "taktsim-components/1".into(),
///     stream_hash: TraceHash::sha256(b""),
/// };
/// assert_eq!(trace.trace_format, u32::from(taktsim_trace::FORMAT_VERSION));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceRef {
    /// Where it is, below the store.
    pub path: String,
    /// Its size as it is stored, packed (ADR-0060).
    pub bytes: u64,
    /// The file format.
    pub trace_format: u32,
    /// The record format.
    pub record_format: String,
    /// The message format.
    pub message_format: String,
    /// The SHA-256 of its records.
    pub stream_hash: TraceHash,
}

impl Encode for TraceRef {
    fn encode(&self) -> Json {
        Json::object([])
            .with("path", &self.path)
            .with("bytes", &self.bytes)
            .with("trace_format", &self.trace_format)
            .with("record_format", &self.record_format)
            .with("message_format", &self.message_format)
            .with("stream_hash", &self.stream_hash.to_string())
    }
}

impl Record for TraceRef {
    const EXPECTED: &'static str = "a reference to a trace";
    const EXAMPLE: &'static str = "{path: runs/id/trace.takt, bytes: 100}";
    const SCHEMA_NAME: Option<&'static str> = Some("TraceRef");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let path = fields.required("path");
        let bytes = fields.required("bytes");
        let trace_format = fields.required("trace_format");
        let record_format = fields.required("record_format");
        let message_format = fields.required("message_format");
        let stream_hash = fields.required::<Sha256<ModelHash>>("stream_hash");
        describe_all(
            fields,
            &[
                (
                    "path",
                    "The file, relative to the store, with `/` on every system.",
                ),
                ("bytes", "Its size on disk."),
                ("trace_format", "The version of the file format."),
                ("record_format", "The version of its records."),
                (
                    "message_format",
                    "The version of the messages in its records.",
                ),
                (
                    "stream_hash",
                    "The SHA-256 of its records: equal for two runs that went the same way.",
                ),
            ],
        );
        Some(Self {
            path: path?,
            bytes: bytes?,
            trace_format: trace_format?,
            record_format: record_format?,
            message_format: message_format?,
            stream_hash: TraceHash::from_bytes(*stream_hash?.0.as_bytes()),
        })
    }
}

/// A measured quantity, over a window or at a time. `name` and `unit` are open
/// strings; `values` is one entry for a scalar and several, told apart by their
/// labels, for a table.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::{Accuracy, Metric, MetricValue, Over, Scalar};
///
/// let metric = Metric {
///     name: "delivered(sink)".into(),
///     unit: "items".into(),
///     over: Over::Window { from: "0s".parse()?, to: "8h".parse()? },
///     observables: vec![],
///     values: vec![MetricValue {
///         value: Scalar::Integer(639),
///         labels: None,
///         accuracy: vec![Accuracy::none(taktsim_run::NoIntervalReason::SingleReplication, "one replication has no interval")],
///         per_replication: None,
///     }],
/// };
/// assert_eq!(metric.encode()["values"][0]["value"], taktsim_model::Json::from(639));
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    /// Its name.
    pub name: String,
    /// Its one declared unit (ADR-0014 §6).
    pub unit: MetricUnit,
    /// What span it covers.
    pub over: Over,
    /// Every declared text this metric answers, sorted; left out when empty. One
    /// metric can answer several: `state_shares(cut)` and `state_shares(cut, weld)`.
    pub observables: Vec<String>,
    /// Its values, each with its own accuracy.
    pub values: Vec<MetricValue>,
}

impl Metric {
    /// Writes it at `depth`, one row at a time.
    fn write(&self, out: &mut String, depth: usize) {
        let outline = Self {
            name: self.name.clone(),
            unit: self.unit.clone(),
            over: self.over,
            observables: self.observables.clone(),
            values: Vec::new(),
        };
        write_object(out, depth, &outline.encode(), |out, key| {
            let listed = key == "values";
            if listed {
                write_list(out, depth + 1, &self.values, |value, out, depth| {
                    write_value(out, depth, &value.encode());
                });
            }
            listed
        });
    }
}

impl Encode for Metric {
    fn encode(&self) -> Json {
        Json::object([])
            .with("name", &self.name)
            .with("unit", &self.unit)
            .with("over", &self.over)
            .with_optional(
                "observables",
                (!self.observables.is_empty()).then_some(&self.observables),
            )
            .with("values", &self.values)
    }
}

impl Record for Metric {
    const EXPECTED: &'static str = "a metric";
    const EXAMPLE: &'static str = "{name: delivered(sink), unit: items}";
    const SCHEMA_NAME: Option<&'static str> = Some("Metric");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required("name");
        let unit = fields.required("unit");
        let over = fields.required("over");
        let observables = fields.optional::<Vec<String>>("observables");
        let values = fields.required::<NonEmpty<MetricValue>>("values");
        describe_all(
            fields,
            &[
                (
                    "name",
                    "Its name, such as `throughput(sink)`; `taktsim describe compare` lists the kinds.",
                ),
                ("unit", "The unit of all its values."),
                ("over", "The time it covers."),
                (
                    "observables",
                    "The texts of `observe` and `experiment.precision` it answers; absent if none.",
                ),
                (
                    "values",
                    "Its values: one, or several told apart by their `labels`.",
                ),
            ],
        );
        Some(Self {
            name: name?,
            unit: unit?,
            over: over?,
            observables: observables?.unwrap_or_default(),
            values: values?.0,
        })
    }
}

/// What span a metric covers.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::Over;
///
/// let at = Over::At { at: "8h".parse()? };
/// assert_eq!(at.encode()["at"], "8h");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// A window; a later warm-up is a `from` above `0s`.
    Window {
        /// Its start.
        from: SimDuration,
        /// Its end.
        to: SimDuration,
    },
    /// A reading at one time.
    At {
        /// The time.
        at: SimDuration,
    },
}

impl Encode for Over {
    fn encode(&self) -> Json {
        match self {
            Self::Window { from, to } => Json::object([]).with("from", from).with("to", to),
            Self::At { at } => Json::object([]).with("at", at),
        }
    }
}

/// The keys of an [`Over`].
struct OverKeys {
    from: Option<SimDuration>,
    to: Option<SimDuration>,
    at: Option<SimDuration>,
}

impl Record for OverKeys {
    const EXPECTED: &'static str = "`{from: 0s, to: 8h}` or `{at: 8h}`";
    const EXAMPLE: &'static str = "{from: 0s, to: 8h}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.optional("from");
        let to = fields.optional("to");
        let at = fields.optional("at");
        Some(Self {
            from: from?,
            to: to?,
            at: at?,
        })
    }
}

impl Decode for Over {
    const EXPECTED: &'static str = <OverKeys as Record>::EXPECTED;
    const EXAMPLE: &'static str = <OverKeys as Record>::EXAMPLE;
    const SCHEMA_NAME: Option<&'static str> = Some("Over");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let keys = OverKeys::decode(node, cx)?;
        match (keys.from, keys.to, keys.at) {
            (Some(from), Some(to), None) => Some(Self::Window { from, to }),
            (None, None, Some(at)) => Some(Self::At { at }),
            (Some(_) | None, Some(_) | None, Some(_) | None) => {
                cx.not_allowed(
                    node,
                    "another mix of `from`, `to` and `at`",
                    Self::EXPECTED,
                    Self::EXAMPLE,
                );
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let duration = schemas.of::<SimDuration>();
        let time = |key: &str| {
            let text = match key {
                "from" => "The start of the time covered, from the start of the run.",
                "to" => "The end of the time covered, from the start of the run.",
                _ => "The one moment it was read at, from the start of the run.",
            };
            duration.clone().with("description", &text)
        };
        // Other keys stay open (`Record::OPEN`), but the keys of the other shape
        // are refused, as `decode` refuses any other mix of the three.
        let shape = |keys: &[&str], refused: &[&str]| {
            Json::object([
                ("type", Json::from("object")),
                (
                    "required",
                    Json::Array(keys.iter().map(|k| Json::from(*k)).collect()),
                ),
                (
                    "properties",
                    Json::Object(
                        keys.iter()
                            .map(|k| ((*k).to_owned(), time(k)))
                            .chain(refused.iter().map(|k| ((*k).to_owned(), Json::from(false))))
                            .collect(),
                    ),
                ),
            ])
        };
        Json::object([(
            "oneOf",
            Json::Array(vec![
                shape(&["from", "to"], &["at"]),
                shape(&["at"], &["from", "to"]),
            ]),
        )])
    }
}

/// A metric's number: an exact count, a measured number, or a yes or no
/// (ADR-0015 lets an observable be declared as one).
///
/// ```
/// use taktsim_model::{Encode, Json};
/// use taktsim_run::Scalar;
///
/// assert_eq!(Scalar::Integer(3).encode(), Json::from(3));
/// assert_eq!(Scalar::Flag(true).encode(), Json::from(true));
/// assert_eq!(Scalar::Number(0.5).encode(), Json::from(0.5));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scalar {
    /// A count.
    Integer(u64),
    /// A number with a fraction.
    Number(f64),
    /// A yes or no.
    Flag(bool),
}

impl Scalar {
    /// A measured number, as a document reads it back: JSON has no `3.0`, so a whole
    /// number is an [`Integer`](Self::Integer), and a document equals its reading.
    ///
    /// ```
    /// use taktsim_run::Scalar;
    ///
    /// assert_eq!(Scalar::measured(0.5), Scalar::Number(0.5));
    /// assert_eq!(Scalar::measured(3.0), Scalar::Integer(3));
    /// assert_eq!(Scalar::measured(-1.0), Scalar::Number(-1.0));
    /// ```
    #[must_use]
    pub fn measured(x: f64) -> Self {
        // Below 2^64, a whole number is exactly that integer.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        if (0.0..18_446_744_073_709_551_616.0).contains(&x) && x.fract().to_bits() == 0 {
            Self::Integer(x as u64)
        } else {
            Self::Number(x)
        }
    }

    /// The number, to compute with; a yes or no has none.
    ///
    /// ```
    /// use taktsim_run::Scalar;
    ///
    /// assert_eq!(Scalar::Integer(3).as_f64(), Some(3.0));
    /// assert_eq!(Scalar::Flag(true).as_f64(), None);
    /// ```
    #[must_use]
    pub fn as_f64(self) -> Option<f64> {
        match self {
            // A count above 2^53 rounds, as any mean of it would.
            #[allow(clippy::cast_precision_loss)]
            Self::Integer(n) => Some(n as f64),
            Self::Number(x) => Some(x),
            Self::Flag(_) => None,
        }
    }
}

impl Encode for Scalar {
    fn encode(&self) -> Json {
        match self {
            Self::Integer(n) => n.encode(),
            Self::Number(x) => x.encode(),
            Self::Flag(b) => b.encode(),
        }
    }
}

impl Decode for Scalar {
    const EXPECTED: &'static str = "a number or a boolean";
    const EXAMPLE: &'static str = "42";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Int(n) => u64::try_from(*n).map_or(
                // A negative number is a measurement, not a count.
                f64::decode(node, cx).map(Self::Number),
                |n| Some(Self::Integer(n)),
            ),
            Value::Float(x) => Some(Self::Number(*x)),
            Value::Bool(b) => Some(Self::Flag(*b)),
            Value::Null | Value::Str(_) | Value::List(_) | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([(
            "anyOf",
            Json::Array(vec![
                Json::object([("type", Json::from("number"))]),
                Json::object([("type", Json::from("boolean"))]),
            ]),
        )])
    }
}

/// The labels that tell values of a table apart, so no reader splits a string.
pub(crate) struct Labels(pub(crate) BTreeMap<String, String>);

impl Decode for Labels {
    const EXPECTED: &'static str = "a mapping of text, such as `{resource: cut, state: busy}`";
    const EXAMPLE: &'static str = "{resource: cut, state: busy}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Map(entries) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let mut labels = BTreeMap::new();
        let mut valid = true;
        for entry in entries {
            let value = cx.within(Segment::Key(entry.key().to_owned()), |cx| {
                String::decode(entry.value(), cx)
            });
            match value {
                Some(value) => {
                    labels.insert(entry.key().to_owned(), value);
                }
                None => valid = false,
            }
        }
        valid.then_some(Self(labels))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            (
                "additionalProperties",
                Json::object([("type", Json::from("string"))]),
            ),
        ])
    }
}

/// One value of a metric, with its accuracy: at least one statement, which may be
/// that there is no error bound.
///
/// ```
/// use taktsim_run::{Accuracy, MetricValue, Scalar};
///
/// let value = MetricValue {
///     value: Scalar::Number(0.5),
///     labels: Some([("state".to_owned(), "busy".to_owned())].into()),
///     accuracy: vec![Accuracy::none(taktsim_run::NoIntervalReason::NoRandomDraws, "the model draws nothing")],
///     per_replication: None,
/// };
/// assert_eq!(value.accuracy.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct MetricValue {
    /// The number.
    pub value: Scalar,
    /// What tells it apart from the other values of its metric.
    pub labels: Option<BTreeMap<String, String>>,
    /// What can be said about its error.
    pub accuracy: Vec<Accuracy>,
    /// Each counted run's value, in the order of the document's `runs`: on every
    /// value of an experiment's document, and on no run's own (ADR-0033 §4).
    pub per_replication: Option<PerReplication>,
}

impl Encode for MetricValue {
    fn encode(&self) -> Json {
        let value = Json::object([])
            .with("value", &self.value)
            .with("accuracy", &self.accuracy)
            .with_optional("per_replication", self.per_replication.as_ref());
        match &self.labels {
            Some(labels) => value.with(
                "labels",
                &Json::Object(
                    labels
                        .iter()
                        .map(|(k, v)| (k.clone(), v.encode()))
                        .collect(),
                ),
            ),
            None => value,
        }
    }
}

impl Record for MetricValue {
    const EXPECTED: &'static str = "a value with its accuracy";
    const EXAMPLE: &'static str = "{value: 42, accuracy: [{kind: none, reason: r, detail: d}]}";
    const SCHEMA_NAME: Option<&'static str> = Some("MetricValue");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let value = fields.required("value");
        let labels = fields.optional::<Labels>("labels");
        let accuracy = fields.required::<NonEmpty<Accuracy>>("accuracy");
        let per_replication = fields.optional("per_replication");
        describe_all(
            fields,
            &[
                ("value", "The value; over several runs, their mean."),
                (
                    "labels",
                    "What tells this value from the others of its metric, such as `state: busy`; absent on a value for all of it.",
                ),
                ("accuracy", "What can be said about the value's error."),
                (
                    "per_replication",
                    "The value in each run; absent in a result of one run.",
                ),
            ],
        );
        Some(Self {
            value: value?,
            labels: labels?.map(|l| l.0),
            accuracy: accuracy?.0,
            per_replication: per_replication?,
        })
    }
}

/// The value of each counted run of an experiment for one row, the column its mean
/// and interval were computed from (ADR-0033 §4).
///
/// ```
/// use taktsim_model::{Encode, Json};
/// use taktsim_run::{Accuracy, PerReplication, Scalar};
///
/// let column = PerReplication {
///     values: vec![Some(Scalar::Number(0.5)), None, Some(Scalar::Integer(1))],
///     accuracy: vec![PerReplication::single()],
/// };
/// assert_eq!(column.encode()["values"][1], Json::Null);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct PerReplication {
    /// One entry per entry of the document's `runs`, in the same order; `None` where
    /// the row is undefined in that run.
    pub values: Vec<Option<Scalar>>,
    /// What each entry is: one replication's value first, then every entry of the
    /// value's own `accuracy` after its first.
    pub accuracy: Vec<Accuracy>,
}

impl PerReplication {
    /// What one entry is: one run's value, with no interval of its own.
    ///
    /// ```
    /// use taktsim_run::{AccuracyKind, PerReplication};
    ///
    /// assert!(matches!(PerReplication::single().kind, AccuracyKind::None { .. }));
    /// ```
    #[must_use]
    pub fn single() -> Accuracy {
        Accuracy::none(
            NoIntervalReason::SingleReplication,
            "each value is one run's; the interval beside it is over these",
        )
    }
}

impl Encode for PerReplication {
    fn encode(&self) -> Json {
        Json::object([])
            .with(
                "values",
                &Json::Array(
                    self.values
                        .iter()
                        .map(|v| v.as_ref().map_or(Json::Null, Encode::encode))
                        .collect(),
                ),
            )
            .with("accuracy", &self.accuracy)
    }
}

impl Record for PerReplication {
    const EXPECTED: &'static str = "each replication's value with its accuracy";
    const EXAMPLE: &'static str =
        "{values: [0.5, null], accuracy: [{kind: none, reason: single_replication, detail: d}]}";
    const SCHEMA_NAME: Option<&'static str> = Some("PerReplication");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let values = fields.required::<Vec<MaybeScalar>>("values");
        let accuracy = fields.required::<NonEmpty<Accuracy>>("accuracy");
        describe_all(
            fields,
            &[
                (
                    "values",
                    "One per entry of `runs`, in the same order; `null` where that run has no such value.",
                ),
                (
                    "accuracy",
                    "What can be said about the error of each of them.",
                ),
            ],
        );
        Some(Self {
            values: values?.into_iter().map(|v| v.0).collect(),
            accuracy: accuracy?.0,
        })
    }
}

/// A [`Scalar`], or `null` where a value is undefined.
struct MaybeScalar(Option<Scalar>);

impl Decode for MaybeScalar {
    const EXPECTED: &'static str = "a number, a boolean or null";
    const EXAMPLE: &'static str = "42";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Null => Some(Self(None)),
            Value::Int(_)
            | Value::Float(_)
            | Value::Bool(_)
            | Value::Str(_)
            | Value::List(_)
            | Value::Map(_) => Scalar::decode(node, cx).map(|s| Self(Some(s))),
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([(
            "anyOf",
            Json::Array(vec![
                Json::object([("type", Json::from("number"))]),
                Json::object([("type", Json::from("boolean"))]),
                Json::object([("type", Json::from("null"))]),
            ]),
        )])
    }
}

/// What can be said about a value's error (ADR-0024 §4).
///
/// ```
/// use taktsim_run::{Accuracy, AccuracyKind};
///
/// let none = Accuracy::none(taktsim_run::NoIntervalReason::SingleReplication, "one replication has no interval");
/// assert!(matches!(none.kind, AccuracyKind::None { .. }));
/// assert_eq!(none.target, None);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Accuracy {
    /// The statement.
    pub kind: AccuracyKind,
    /// The precision that was asked for.
    pub target: Option<AccuracyTarget>,
    /// Whether it was reached.
    pub reached: Option<bool>,
}

impl Accuracy {
    /// That there is no statement, and why.
    ///
    /// ```
    /// use taktsim_model::Encode;
    ///
    /// let none = taktsim_run::Accuracy::none(taktsim_run::NoIntervalReason::SingleReplication, "one replication has no interval");
    /// assert_eq!(none.encode()["kind"], "none");
    /// assert_eq!(none.encode()["reason"], "single_replication");
    /// ```
    #[must_use]
    pub fn none(reason: NoIntervalReason, detail: &str) -> Self {
        Self {
            kind: AccuracyKind::None {
                reason,
                detail: detail.to_owned(),
            },
            target: None,
            reached: None,
        }
    }

    /// That lead times cover delivered units only, while `units_inside` were still
    /// inside at the end (ADR-0025 §3): a second entry beside the first.
    ///
    /// ```
    /// use taktsim_model::Encode;
    ///
    /// let censored = taktsim_run::Accuracy::censored(7.0);
    /// assert_eq!(censored.encode()["kind"], "censored");
    /// assert_eq!(censored.encode()["units_inside"], taktsim_model::Json::from(7.0));
    /// ```
    #[must_use]
    pub fn censored(units_inside: f64) -> Self {
        Self {
            kind: AccuracyKind::Censored {
                units_inside,
                detail: "lead time covers delivered units only, so it understates while units \
                         are still inside at the end"
                    .to_owned(),
            },
            target: None,
            reached: None,
        }
    }

    /// Quality covers judged cycles only, and some of the cycles in the window were not
    /// judged by the end: `units` still inside carry `cycles` of them (ADR-0039 §4).
    ///
    /// ```
    /// use taktsim_run::{Accuracy, AccuracyKind};
    ///
    /// let entry = Accuracy::unjudged(2.0, Some(3));
    /// assert!(matches!(entry.kind, AccuracyKind::Censored { units_inside, .. } if units_inside == 2.0));
    /// // Over replications, the mean of the units, and no count of cycles.
    /// assert!(matches!(Accuracy::unjudged(0.5, None).kind, AccuracyKind::Censored { .. }));
    /// ```
    #[must_use]
    pub fn unjudged(units: f64, cycles: Option<u64>) -> Self {
        let detail = match cycles {
            Some(cycles) => format!(
                "quality covers judged cycles only: {cycles} cycles of units still inside, ahead \
                 of an inspection, were not judged by the end"
            ),
            None => "quality covers judged cycles only: some cycles of units still inside, ahead \
                     of an inspection, were not judged by the end of a run"
                .to_owned(),
        };
        Self {
            kind: AccuracyKind::Censored {
                units_inside: units,
                detail,
            },
            target: None,
            reached: None,
        }
    }

    /// Some orders were not complete, with `units` of them left, so the truth is larger
    /// than the value (ADR-0056 §5): the lateness of an open order is counted up to the
    /// end, and a lead time is over the complete ones.
    ///
    /// ```
    /// use taktsim_components::Kpi;
    /// use taktsim_run::{Accuracy, AccuracyKind};
    ///
    /// let entry = Accuracy::unfinished(4.0, Kpi::GroupLateness);
    /// assert!(matches!(entry.kind, AccuracyKind::Censored { units_inside, .. } if units_inside == 4.0));
    /// ```
    #[must_use]
    pub fn unfinished(units: f64, kpi: Kpi) -> Self {
        let detail = if kpi == Kpi::GroupLateness {
            "an order that is due and not complete counts up to the end, so its lateness is \
             larger than this"
        } else {
            "the time covers complete orders only: a released order that is not complete at the \
             end is left out"
        };
        Self {
            kind: AccuracyKind::Censored {
                units_inside: units,
                detail: detail.to_owned(),
            },
            target: None,
            reached: None,
        }
    }

    /// The share of the runs `reached` of `of` in which something happened, with its
    /// Clopper–Pearson interval at 95 % (ADR-0056 §5).
    ///
    /// # Errors
    ///
    /// As [`clopper_pearson`].
    ///
    /// ```
    /// use taktsim_run::{Accuracy, AccuracyKind};
    ///
    /// let entry = Accuracy::binomial(18, 20, false)?;
    /// assert!(matches!(entry.kind, AccuracyKind::Binomial { interval, .. } if interval.lower > 0.68));
    /// assert!(Accuracy::binomial(2, 1, false).is_err());
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    pub fn binomial(reached: u32, of: u32, sequential: bool) -> Result<Self, StatsError> {
        let interval = clopper_pearson(reached, of, ConfidenceLevel::DEFAULT)?;
        Ok(Self {
            kind: AccuracyKind::Binomial {
                interval: ShareIntervalEntry {
                    lower: interval.lower(),
                    upper: interval.upper(),
                    level: interval.level().level(),
                },
                stopping: sequential.then(|| SEQUENTIAL.to_owned()),
            },
            target: None,
            reached: None,
        })
    }

    /// The ideal time of `subject` is its mean time for some variant, since no key
    /// states it: performance is about 1 by construction (ADR-0039 §6).
    ///
    /// ```
    /// use taktsim_run::{Accuracy, AccuracyKind};
    ///
    /// let entry = Accuracy::ideal_time_not_stated("weld");
    /// assert!(matches!(entry.kind, AccuracyKind::IdealTimeNotStated { .. }));
    /// ```
    #[must_use]
    pub fn ideal_time_not_stated(subject: &str) -> Self {
        Self {
            kind: AccuracyKind::IdealTimeNotStated {
                detail: format!(
                    "no key states the ideal time of {subject} for every variant, so it is the \
                     mean time there: performance is about 1 by construction, above 1 in about \
                     half the runs, and says nothing about speed losses; state \
                     `ideal_cycle_time` to measure them"
                ),
            },
            target: None,
            reached: None,
        }
    }

    /// What can be said about a row over counted replications, in seed order, with
    /// `None` for a replication that left it undefined: the only way to a replicated
    /// value (ADR-0025 §5). `None` if no replication defines it.
    ///
    /// | Defined values | `value` | First statement |
    /// | --- | --- | --- |
    /// | at least 2, not all equal | mean | `sampling` |
    /// | at least 2, all equal | that value | `none`, `no_variation_observed` |
    /// | one, of one run | that value | `none`, `single_replication` |
    /// | one, of several runs | that value | `none`, `one_defined_value` |
    ///
    /// # Errors
    ///
    /// A [`StatsError`] if a value is not finite or the interval overflows.
    ///
    /// ```
    /// use taktsim_run::{Accuracy, AccuracyKind, AccuracyPlan};
    ///
    /// let fixed = AccuracyPlan::fixed();
    /// let row = Accuracy::from_replications(&[Some(1.0), Some(3.0)], &fixed)?.ok_or("defined")?;
    /// assert_eq!(row.value, 2.0);
    /// assert!(matches!(row.accuracy[0].kind, AccuracyKind::Sampling(_)));
    ///
    /// // Equal values say so, and never an interval of width zero.
    /// let same = Accuracy::from_replications(&[Some(4.0), Some(4.0)], &fixed)?.ok_or("defined")?;
    /// assert_eq!(same.value, 4.0);
    /// assert!(matches!(&same.accuracy[0].kind, AccuracyKind::None { reason, .. } if reason == "no_variation_observed"));
    ///
    /// assert_eq!(Accuracy::from_replications(&[None, None], &fixed)?, None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_replications(
        values: &[Option<f64>],
        plan: &AccuracyPlan,
    ) -> Result<Option<Replicated>, StatsError> {
        let defined: Vec<f64> = values.iter().filter_map(|value| *value).collect();
        let Some(first) = defined.first().copied() else {
            return Ok(None);
        };
        let runs = u32::try_from(values.len()).unwrap_or(u32::MAX);
        let count = u32::try_from(defined.len()).unwrap_or(u32::MAX);
        let undefined = runs - count;
        let enough = undefined == 0 && count >= plan.min_replications;
        let target = plan.target.map(|ratio| AccuracyTarget {
            relative: Some(ratio.as_fraction()),
        });
        let gamma = plan.target.map(Ratio::as_fraction);
        // The values themselves, not a standard deviation that rounding could hide.
        let all_equal = defined
            .iter()
            .all(|value| value.to_bits() == first.to_bits());
        let (value, mut statement) = if count >= 2 && !all_equal {
            let interval = ConfidenceInterval::from_values(&defined, plan.level)?;
            let mut sampling = SamplingInterval::from(&interval);
            sampling.stopping = plan.sequential.then(|| SEQUENTIAL.to_owned());
            let reached =
                gamma.map(|gamma| enough && interval.half_width() <= gamma * interval.mean().abs());
            let statement = Self {
                kind: AccuracyKind::Sampling(sampling),
                target: None,
                reached,
            };
            (interval.mean(), statement)
        } else if count >= 2 {
            let mut statement = Self::none(
                NoIntervalReason::NoVariationObserved,
                &format!(
                    "all {count} replications gave this value; an interval of width zero would \
                     not be certainty, since a rarer outcome may not have shown"
                ),
            );
            statement.reached = gamma.map(|_| enough);
            (first, statement)
        } else if runs == 1 {
            let mut statement = Self::none(
                NoIntervalReason::SingleReplication,
                "one replication has no interval; run several seeds",
            );
            statement.reached = gamma.map(|_| false);
            (first, statement)
        } else {
            let mut statement = Self::none(
                NoIntervalReason::OneDefinedValue,
                &format!(
                    "{runs} replications ran and one defines this value; more seeds may not \
                     help if the event that defines it is rare"
                ),
            );
            statement.reached = gamma.map(|_| false);
            (first, statement)
        };
        statement.target = target;
        let mut accuracy = vec![statement];
        if undefined > 0 {
            accuracy.push(Self {
                kind: AccuracyKind::PartlyUndefined {
                    undefined,
                    of: runs,
                    detail: "the value is over the runs that define it, so it is conditional on \
                             them and may differ from an unconditional mean"
                        .to_owned(),
                },
                target: None,
                reached: None,
            });
        }
        Ok(Some(Replicated { value, accuracy }))
    }
}

/// The word in a [`SamplingInterval`] of an experiment whose length depended on its
/// results.
const SEQUENTIAL: &str = "sequential";

/// The method of a [`Binomial`](AccuracyKind::Binomial) interval.
const CLOPPER_PEARSON: &str = "clopper_pearson";

/// How the replications of a row were asked for.
///
/// ```
/// use taktsim_run::AccuracyPlan;
///
/// let fixed = AccuracyPlan::fixed();
/// assert!(!fixed.sequential && fixed.target.is_none());
/// let targeted = AccuracyPlan::sequential().with_target("2%".parse()?);
/// assert!(targeted.sequential && targeted.target.is_some());
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccuracyPlan {
    /// Whether the number of replications depended on their results.
    pub sequential: bool,
    /// The relative half-width asked for this row.
    pub target: Option<Ratio>,
    /// The confidence level of an interval.
    pub level: ConfidenceLevel,
    /// n₀: below this, a target is not reached.
    pub min_replications: u32,
}

impl AccuracyPlan {
    /// A fixed list of seeds, at 95 %, with no target.
    ///
    /// ```
    /// assert_eq!(taktsim_run::AccuracyPlan::fixed().min_replications, 10);
    /// ```
    #[must_use]
    pub const fn fixed() -> Self {
        Self {
            sequential: false,
            target: None,
            level: ConfidenceLevel::DEFAULT,
            min_replications: ReplicationPlan::DEFAULT_MIN_REPLICATIONS,
        }
    }

    /// As [`fixed`](Self::fixed), for an experiment whose length depended on results.
    ///
    /// ```
    /// assert!(taktsim_run::AccuracyPlan::sequential().sequential);
    /// ```
    #[must_use]
    pub const fn sequential() -> Self {
        Self {
            sequential: true,
            ..Self::fixed()
        }
    }

    /// With this target.
    ///
    /// ```
    /// let plan = taktsim_run::AccuracyPlan::fixed().with_target("5%".parse()?);
    /// assert_eq!(plan.target.map(|t| t.to_string()).as_deref(), Some("5%"));
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub const fn with_target(self, target: Ratio) -> Self {
        Self {
            target: Some(target),
            ..self
        }
    }
}

/// A row over counted replications: its value and what can be said about it.
///
/// ```
/// use taktsim_run::{Accuracy, AccuracyPlan};
///
/// let row = Accuracy::from_replications(&[Some(5.0)], &AccuracyPlan::fixed())?.ok_or("defined")?;
/// assert_eq!(row.value, 5.0);
/// assert_eq!(row.accuracy.len(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Replicated {
    /// The value.
    pub value: f64,
    /// At least one statement.
    pub accuracy: Vec<Accuracy>,
}

/// The statement of an [`Accuracy`]. A kind this build does not know reads as no
/// statement, never as an error.
///
/// ```
/// use taktsim_model::{Format, decode_str};
/// use taktsim_run::{Accuracy, AccuracyKind};
///
/// let later: Accuracy = decode_str("{kind: discretization, order: 2}", Format::Yaml)?;
/// assert_eq!(later.kind, AccuracyKind::Unknown { kind: "discretization".into() });
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum AccuracyKind {
    /// A confidence interval over independent replications.
    Sampling(SamplingInterval),
    /// No statement, and why.
    None {
        /// Why.
        reason: NoIntervalReason,
        /// The same for a person.
        detail: String,
    },
    /// Lead time covers delivered units only, and some were still inside at the end.
    Censored {
        /// Units still inside at the end; over several runs, their mean.
        units_inside: f64,
        /// What follows from it, for a person.
        detail: String,
    },
    /// The share of replications in which something happened, such as an order on time,
    /// with its Clopper–Pearson interval (ADR-0056 §5).
    Binomial {
        /// The interval.
        interval: ShareIntervalEntry,
        /// `sequential` if the number of replications depended on the results, so the
        /// level is nominal.
        stopping: Option<String>,
    },
    /// Some replications left this row undefined.
    PartlyUndefined {
        /// How many.
        undefined: u32,
        /// Of how many that ran.
        of: u32,
        /// What follows from it, for a person.
        detail: String,
    },
    /// The ideal time performance is measured against is the mean time, since no key
    /// states it (ADR-0039 §6).
    IdealTimeNotStated {
        /// What follows from it, for a person.
        detail: String,
    },
    /// A kind this build does not know.
    Unknown {
        /// Its word.
        kind: String,
    },
}

/// A confidence interval as a result states it.
///
/// ```
/// use taktsim_run::SamplingInterval;
/// use taktsim_stats::{ConfidenceInterval, ConfidenceLevel};
///
/// let ci = ConfidenceInterval::from_values(&[98.0, 100.0, 102.0], ConfidenceLevel::DEFAULT)?;
/// let interval = SamplingInterval::from(&ci);
/// assert_eq!(interval.replications, 3);
/// assert_eq!(interval.mean, 100.0);
/// # Ok::<(), taktsim_stats::StatsError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SamplingInterval {
    /// The mean.
    pub mean: f64,
    /// The half-width.
    pub half_width: f64,
    /// The standard deviation of the replications.
    pub std_dev: f64,
    /// How many replications.
    pub replications: u32,
    /// The confidence level, such as 0.95.
    pub level: f64,
    /// `sequential` if the number of replications depended on the results, so the
    /// level is nominal: the t interval assumes a fixed number (ADR-0025 §7).
    pub stopping: Option<String>,
}

impl From<&ConfidenceInterval> for SamplingInterval {
    fn from(ci: &ConfidenceInterval) -> Self {
        Self {
            mean: ci.mean(),
            half_width: ci.half_width(),
            std_dev: ci.std_dev(),
            replications: ci.replications(),
            level: ci.level().level(),
            stopping: None,
        }
    }
}

impl From<&ConfidenceInterval> for Accuracy {
    fn from(ci: &ConfidenceInterval) -> Self {
        Self {
            kind: AccuracyKind::Sampling(ci.into()),
            target: None,
            reached: None,
        }
    }
}

impl Encode for SamplingInterval {
    fn encode(&self) -> Json {
        Json::object([])
            .with("mean", &self.mean)
            .with("half_width", &self.half_width)
            .with("std_dev", &self.std_dev)
            .with("replications", &self.replications)
            .with("level", &self.level)
            .with_optional("stopping", self.stopping.as_ref())
    }
}

impl Record for SamplingInterval {
    const EXPECTED: &'static str = "a confidence interval";
    const EXAMPLE: &'static str =
        "{mean: 100.0, half_width: 2.0, std_dev: 1.5, replications: 20, level: 0.95}";
    const SCHEMA_NAME: Option<&'static str> = Some("SamplingInterval");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let mean = fields.required("mean");
        let half_width = fields.required("half_width");
        let std_dev = fields.required("std_dev");
        let replications = fields.required("replications");
        let level = fields.required("level");
        let stopping = fields.optional("stopping");
        describe_all(
            fields,
            &[
                ("mean", "The middle of the interval."),
                ("half_width", "The interval is `mean` plus and minus this."),
                (
                    "std_dev",
                    "The standard deviation between the values it is over.",
                ),
                (
                    "replications",
                    "How many values it is over: one per run, or for measured data one per period.",
                ),
                ("level", "The confidence level, such as 0.95."),
                (
                    "stopping",
                    "`sequential` if the number of runs depended on the results: the level is then nominal.",
                ),
            ],
        );
        Some(Self {
            mean: mean?,
            half_width: half_width?,
            std_dev: std_dev?,
            replications: replications?,
            level: level?,
            stopping: stopping?,
        })
    }
}

/// The precision that was asked for: an object, so an absolute target can be added
/// without changing a reader of `relative`.
///
/// ```
/// use taktsim_model::Encode;
///
/// let target = taktsim_run::AccuracyTarget { relative: Some(0.02) };
/// assert_eq!(target.encode()["relative"], taktsim_model::Json::from(0.02));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccuracyTarget {
    /// The half-width as a fraction of the mean.
    pub relative: Option<f64>,
}

impl Encode for AccuracyTarget {
    fn encode(&self) -> Json {
        Json::object([]).with_optional("relative", self.relative.as_ref())
    }
}

impl Record for AccuracyTarget {
    const EXPECTED: &'static str = "a target such as `{relative: 0.02}`";
    const EXAMPLE: &'static str = "{relative: 0.02}";
    const SCHEMA_NAME: Option<&'static str> = Some("AccuracyTarget");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let relative = fields.optional("relative");
        fields.describe_key(
            "relative",
            "The half-width asked for, as a fraction of the mean.",
        );
        Some(Self {
            relative: relative?,
        })
    }
}

impl Encode for Accuracy {
    fn encode(&self) -> Json {
        let statement = match &self.kind {
            AccuracyKind::Sampling(interval) => Json::object([])
                .with("kind", &"sampling")
                .with("interval", interval),
            AccuracyKind::None { reason, detail } => Json::object([])
                .with("kind", &"none")
                .with("reason", reason)
                .with("detail", detail),
            AccuracyKind::Censored {
                units_inside,
                detail,
            } => Json::object([])
                .with("kind", &"censored")
                .with("units_inside", units_inside)
                .with("detail", detail),
            AccuracyKind::Binomial { interval, stopping } => Json::object([])
                .with("kind", &"binomial")
                .with("method", &CLOPPER_PEARSON)
                .with("share_interval", interval)
                .with_optional("stopping", stopping.as_ref()),
            AccuracyKind::PartlyUndefined {
                undefined,
                of,
                detail,
            } => Json::object([])
                .with("kind", &"partly_undefined")
                .with("undefined", undefined)
                .with("of", of)
                .with("detail", detail),
            AccuracyKind::IdealTimeNotStated { detail } => Json::object([])
                .with("kind", &"ideal_time_not_stated")
                .with("detail", detail),
            AccuracyKind::Unknown { kind } => Json::object([]).with("kind", kind),
        };
        statement
            .with_optional("target", self.target.as_ref())
            .with_optional("reached", self.reached.as_ref())
    }
}

/// The keys of an [`Accuracy`]. `interval`, `reason`, `detail`, `units_inside`,
/// `undefined` and `of` are read only under the kinds that define them: a kind
/// this build does not know may use the same keys in another shape, and still
/// reads as no statement (ADR-0024 §4).
struct AccuracyKeys {
    kind: String,
    interval: Option<SamplingInterval>,
    share: Option<ShareIntervalEntry>,
    stopping: Option<String>,
    reason: Option<NoIntervalReason>,
    detail: Option<String>,
    units_inside: Option<f64>,
    undefined: Option<u32>,
    of: Option<u32>,
    target: Option<AccuracyTarget>,
    reached: Option<bool>,
}

impl Record for AccuracyKeys {
    const EXPECTED: &'static str = "an accuracy statement";
    const EXAMPLE: &'static str = "{kind: none, reason: single_replication, detail: one run}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let kind = fields.required::<String>("kind");
        // Describing the schema has no kind; `schema` places these keys.
        let describing = fields.node().is_none();
        let under =
            |words: &[&str]| !describing && kind.as_deref().is_some_and(|k| words.contains(&k));
        let interval = if under(&["sampling"]) {
            fields.optional("interval")
        } else {
            Some(None)
        };
        let (share, stopping) = if under(&["binomial"]) {
            (
                fields.optional("share_interval"),
                fields.optional("stopping"),
            )
        } else {
            (Some(None), Some(None))
        };
        let reason = if under(&["none"]) {
            fields.optional("reason")
        } else {
            Some(None)
        };
        let detail = if under(&[
            "none",
            "censored",
            "partly_undefined",
            "ideal_time_not_stated",
        ]) {
            fields.optional("detail")
        } else {
            Some(None)
        };
        let units_inside = if under(&["censored"]) {
            fields.optional("units_inside")
        } else {
            Some(None)
        };
        let (undefined, of) = if under(&["partly_undefined"]) {
            (fields.optional("undefined"), fields.optional("of"))
        } else {
            (Some(None), Some(None))
        };
        let target = fields.optional("target");
        let reached = fields.optional("reached");
        describe_all(
            fields,
            &[
                (
                    "kind",
                    "`sampling`: a confidence interval over runs, or over periods of measured data. `none`: no interval, and `reason` says why. `binomial`: the interval of a share of runs. `censored`: units were still inside at the end, and the value would be another had they finished; `detail` says how. `partly_undefined`: some runs have no such value. `ideal_time_not_stated`: performance is about 1 by construction.",
                ),
                ("target", "The precision `experiment.precision` asks for."),
                ("reached", "Whether it was reached."),
            ],
        );
        Some(Self {
            kind: kind?,
            interval: interval?,
            share: share?,
            stopping: stopping?,
            reason: reason?,
            detail: detail?,
            units_inside: units_inside?,
            undefined: undefined?,
            of: of?,
            target: target?,
            reached: reached?,
        })
    }
}

impl Decode for Accuracy {
    const EXPECTED: &'static str = <AccuracyKeys as Record>::EXPECTED;
    const EXAMPLE: &'static str = <AccuracyKeys as Record>::EXAMPLE;
    const SCHEMA_NAME: Option<&'static str> = Some("Accuracy");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let keys = AccuracyKeys::decode(node, cx)?;
        let kind = match keys.kind.as_str() {
            "sampling" => keys.interval.map(AccuracyKind::Sampling),
            "binomial" => keys.share.map(|interval| AccuracyKind::Binomial {
                interval,
                stopping: keys.stopping,
            }),
            "none" => keys
                .reason
                .zip(keys.detail)
                .map(|(reason, detail)| AccuracyKind::None { reason, detail }),
            "censored" => keys
                .units_inside
                .zip(keys.detail)
                .map(|(units_inside, detail)| AccuracyKind::Censored {
                    units_inside,
                    detail,
                }),
            "partly_undefined" => match (keys.undefined, keys.of, keys.detail) {
                (Some(undefined), Some(of), Some(detail)) => Some(AccuracyKind::PartlyUndefined {
                    undefined,
                    of,
                    detail,
                }),
                (Some(_) | None, Some(_) | None, Some(_) | None) => None,
            },
            "ideal_time_not_stated" => keys
                .detail
                .map(|detail| AccuracyKind::IdealTimeNotStated { detail }),
            _ => Some(AccuracyKind::Unknown {
                kind: keys.kind.clone(),
            }),
        };
        let Some(kind) = kind else {
            cx.not_allowed(
                node,
                format!("`kind: {}` without its keys", keys.kind),
                "`interval` with `sampling`, `share_interval` with `binomial`, `reason` and `detail` with `none`, `units_inside` and \
                 `detail` with `censored`, `undefined`, `of` and `detail` with `partly_undefined`, \
                 `detail` with `ideal_time_not_stated`",
                Self::EXAMPLE,
            );
            return None;
        };
        Some(Self {
            kind,
            target: keys.target,
            reached: keys.reached,
        })
    }

    fn schema(schemas: &mut Schemas) -> Json {
        // Each kind's own keys are typed only under that kind, as `decode` reads
        // them, so the schema accepts a later kind that uses them otherwise.
        let when = |word: &str, keys: Vec<(&str, Json)>| {
            Json::object([
                (
                    "if",
                    Json::object([
                        ("required", Json::Array(vec![Json::from("kind")])),
                        (
                            "properties",
                            Json::object([("kind", Json::object([("const", Json::from(word))]))]),
                        ),
                    ]),
                ),
                (
                    "then",
                    Json::object([
                        (
                            "required",
                            Json::Array(keys.iter().map(|(k, _)| Json::from(*k)).collect()),
                        ),
                        ("properties", Json::object(keys)),
                    ]),
                ),
            ])
        };
        let sampling = when(
            "sampling",
            vec![("interval", schemas.of::<SamplingInterval>())],
        );
        let binomial = when(
            "binomial",
            vec![("share_interval", schemas.of::<ShareIntervalEntry>())],
        );
        let none = when(
            "none",
            vec![
                ("reason", schemas.of::<String>()),
                ("detail", schemas.of::<String>()),
            ],
        );
        let censored = when(
            "censored",
            vec![
                ("units_inside", schemas.of::<f64>()),
                ("detail", schemas.of::<String>()),
            ],
        );
        let partly_undefined = when(
            "partly_undefined",
            vec![
                ("undefined", schemas.of::<u32>()),
                ("of", schemas.of::<u32>()),
                ("detail", schemas.of::<String>()),
            ],
        );
        let ideal_time_not_stated = when(
            "ideal_time_not_stated",
            vec![("detail", schemas.of::<String>())],
        );
        let mut schema = <AccuracyKeys as Decode>::schema(schemas);
        // Declared on every kind, so a reader finds each key the document may hold,
        // but typed only in `allOf`, under its kind.
        if let Json::Object(keys) = &mut schema
            && let Some(Json::Object(properties)) = keys.get_mut("properties")
        {
            for key in [
                "interval",
                "share_interval",
                "method",
                "stopping",
                "reason",
                "detail",
                "units_inside",
                "undefined",
                "of",
            ] {
                properties.insert(
                    key.to_owned(),
                    Json::object([(
                        "description",
                        Json::from(
                            "Typed by the kind that defines it: `interval` under `sampling`, `share_interval`, `method` and `stopping` under `binomial`, `reason` under `none`, `units_inside` under `censored`, `undefined` and `of` under `partly_undefined`, and `detail` under `none`, `censored`, `partly_undefined` and `ideal_time_not_stated`.",
                        ),
                    )]),
                );
            }
        }
        schema
            .with(
                "description",
                &"What can be said about a value's error. Read a kind you do not know as no statement, never as an error.",
            )
            .with(
                "allOf",
                &Json::Array(vec![
                    sampling,
                    binomial,
                    none,
                    censored,
                    partly_undefined,
                    ideal_time_not_stated,
                ]),
            )
    }
}

/// What the model declares in `observe` or `experiment.precision` that a result
/// does not hold, stated in the result, where an agent reads it.
///
/// ```
/// use taktsim_model::Encode;
///
/// let missing = taktsim_run::Unreported { observable: "throughput(sink)".into(), reason: "not_computed".into() };
/// assert_eq!(missing.encode()["reason"], "not_computed");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreported {
    /// The declared text.
    pub observable: String,
    /// Why: an open set of words.
    pub reason: String,
}

impl Encode for Unreported {
    fn encode(&self) -> Json {
        Json::object([])
            .with("observable", &self.observable)
            .with("reason", &self.reason)
    }
}

impl Record for Unreported {
    const EXPECTED: &'static str = "a declared observable with a reason";
    const EXAMPLE: &'static str = "{observable: throughput(sink), reason: not_computed}";
    const SCHEMA_NAME: Option<&'static str> = Some("Unreported");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let observable = fields.required("observable");
        let reason = fields.required("reason");
        describe_all(
            fields,
            &[
                ("observable", "The text as the model declares it."),
                (
                    "reason",
                    "Why there is no value: `undefined`, nothing happened that it could measure, such as a lead time without a delivered unit. An open word.",
                ),
            ],
        );
        Some(Self {
            observable: observable?,
            reason: reason?,
        })
    }
}

/// What `validate` found (ADR-0024 §9). The hashes are present only when the model
/// is valid; `model` only when it is valid and `--set` was given (ADR-0038 §7).
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::ValidationReport;
///
/// let report = ValidationReport { valid: false, errors: vec![], warnings: vec![], model_hash: None, system_hash: None, model: None };
/// assert_eq!(report.encode()["format"], "taktsim-validation/1");
/// assert_eq!(report.failure_class(), None);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationReport {
    /// Whether the model is valid.
    pub valid: bool,
    /// Every problem found, in reading order.
    pub errors: Vec<Diagnostic>,
    /// What a valid model says and may not mean, such as a calendar that stops nothing
    /// (`model.unused_calendar`) or a Source with `releases: orders` that no order reaches
    /// (`model.source_without_orders`), or exceptions all on dates outside the run
    /// (`model.exceptions_outside_run`). It is valid all the same.
    pub warnings: Vec<Diagnostic>,
    /// The model hash of a valid model.
    pub model_hash: Option<ModelHash>,
    /// The system hash of a valid model.
    pub system_hash: Option<SystemHash>,
    /// The new version's normalized form, with `--set` (ADR-0038 §7): itself a valid
    /// model with the same hash, to save as a file.
    pub model: Option<Json>,
}

impl ValidationReport {
    /// The kind of failure, if there are errors: a file that cannot be read is an
    /// I/O failure, everything else invalid input.
    ///
    /// ```
    /// use taktsim_run::{Diagnostic, FailureClass, ValidationReport};
    ///
    /// let report = ValidationReport {
    ///     valid: false,
    ///     errors: vec![Diagnostic::error("model.io", "cannot read the file")],
    ///     warnings: vec![],
    ///     model_hash: None,
    ///     system_hash: None,
    ///     model: None,
    /// };
    /// assert_eq!(report.failure_class(), Some(FailureClass::Io));
    /// ```
    #[must_use]
    pub fn failure_class(&self) -> Option<crate::FailureClass> {
        if self.errors.is_empty() {
            None
        } else if self.errors.iter().any(|e| e.type_name == "model.io") {
            Some(crate::FailureClass::Io)
        } else {
            Some(crate::FailureClass::Invalid)
        }
    }

    /// The report as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// let report = taktsim_run::ValidationReport { valid: true, errors: vec![], warnings: vec![], model_hash: None, system_hash: None, model: None };
    /// assert!(report.to_text().ends_with("}\n"));
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for ValidationReport {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &VALIDATION_FORMAT)
            .with("valid", &self.valid)
            .with("errors", &self.errors)
            .with("warnings", &self.warnings)
            .with_optional(
                "model_hash",
                self.model_hash.map(|h| h.to_string()).as_ref(),
            )
            .with_optional(
                "system_hash",
                self.system_hash.map(|h| h.to_string()).as_ref(),
            )
            .with_optional("model", self.model.as_ref())
    }
}

impl Record for ValidationReport {
    const EXPECTED: &'static str = "a validation report";
    const EXAMPLE: &'static str = "{format: taktsim-validation/1, valid: true, errors: []}";
    const DESCRIPTION: Option<&'static str> =
        Some("What `taktsim validate` found. Readers ignore unknown keys.");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ValidationFormat>("format");
        let valid = fields.required("valid");
        let errors = fields.required("errors");
        let warnings = fields.optional("warnings");
        fields.describe_key(
            "warnings",
            "What a valid model says and may not mean, such as a calendar that no `shifts` entry names. It is valid all the same.",
        );
        let model_hash = fields.optional::<Sha256<ModelHash>>("model_hash");
        let system_hash = fields.optional::<Sha256<SystemHash>>("system_hash");
        let model = fields.optional::<AnyJson>("model");
        describe_all(
            fields,
            &[
                (
                    "valid",
                    "Whether the model is valid: true exactly when `errors` is empty.",
                ),
                ("errors", "Every error found."),
                (
                    "model_hash",
                    "The SHA-256 of the model, `--set` values included; absent if it is not valid.",
                ),
                (
                    "system_hash",
                    "The SHA-256 of the line alone, without `model`, `experiment`, `observe`, `orders` and `exceptions`; absent if the model is not valid.",
                ),
                (
                    "model",
                    "With `--set`, for a valid model: the new version in full, to save as a file.",
                ),
            ],
        );
        format?;
        Some(Self {
            valid: valid?,
            errors: errors?,
            warnings: warnings?.unwrap_or_default(),
            model_hash: model_hash?.map(|h| h.0),
            system_hash: system_hash?.map(|h| h.0),
            model: model?.map(|m| m.0),
        })
    }
}

/// The JSON Schema of a [`ResultDocument`].
///
/// ```
/// let schema = taktsim_run::result_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-result/1");
/// assert_eq!(schema["additionalProperties"], taktsim_model::Json::Null);
/// ```
#[must_use]
pub fn result_schema() -> Json {
    record_schema::<ResultDocument>().with("title", &RESULT_FORMAT)
}

/// The JSON Schema of a [`ValidationReport`].
///
/// ```
/// let schema = taktsim_run::validation_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-validation/1");
/// ```
#[must_use]
pub fn validation_schema() -> Json {
    record_schema::<ValidationReport>().with("title", &VALIDATION_FORMAT)
}

/// The JSON Schema of one line of stderr: a [`Diagnostic`] with what its type
/// promises. An `args.*` error always has a path, what was found, what is allowed
/// and an example; a `model.*` error a path, what was found and what is allowed.
///
/// ```
/// let schema = taktsim_run::diagnostic_schema();
/// assert_eq!(schema["properties"]["kind"]["enum"][0], "error");
/// assert_eq!(schema["required"][1], "type");
/// ```
#[must_use]
pub fn diagnostic_schema() -> Json {
    let when = |pattern: &str, then: &[&str]| {
        Json::object([
            (
                "if",
                Json::object([(
                    "properties",
                    Json::object([("type", Json::object([("pattern", Json::from(pattern))]))]),
                )]),
            ),
            (
                "then",
                Json::object([(
                    "required",
                    Json::Array(then.iter().map(|k| Json::from(*k)).collect()),
                )]),
            ),
        ])
    };
    record_schema::<Diagnostic>()
        .with("title", &"taktsim error line")
        .with(
            "allOf",
            &Json::Array(vec![
                when("^args\\.", &["path", "found", "allowed", "example"]),
                when("^model\\.", &["path", "found", "allowed"]),
                when("^set\\.", &["path", "found", "allowed"]),
                when("^what_if\\.", &["path", "found", "allowed", "example"]),
            ]),
        )
}
