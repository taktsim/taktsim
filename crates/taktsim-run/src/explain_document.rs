//! The document of `explain`, `taktsim-explain/1` (ADR-0071 §4): an open record, keys
//! sorted, no time of day, host or path.

use taktsim_model::{Encode, Fields, Json, Record, record_schema};

use crate::comparison::record;
use crate::result::{Accuracy, format_word};
use crate::sweep_document::SweepFailure;
use crate::vocabulary::MetricUnit;
use crate::what_if_document::{DifferenceAccuracy, LabelMap, VerdictIntervalEntry};

/// The format of an [`ExplainDocument`].
///
/// ```
/// assert_eq!(taktsim_run::EXPLAIN_FORMAT, "taktsim-explain/1");
/// ```
pub const EXPLAIN_FORMAT: &str = "taktsim-explain/1";

format_word!(ExplainFormat, EXPLAIN_FORMAT);

record! {
    /// One value of the model that a change sets.
    ///
    /// ```
    /// let v = taktsim_run::ExplainValue { path: "components.cut.cycle_time".into(), from: "50s".into(), to: "45s".into() };
    /// assert_eq!(format!("{}={}", v.path, v.to), "components.cut.cycle_time=45s");
    /// ```
    pub struct ExplainValue ("a value a change sets", "{path: components.cut.cycle_time, from: 50s, to: 45s}") {
        req path: String => "Its path, in `--set`'s form.",
        req from: String => "The value in the model that was explained.",
        req to: String => "The value that was tried: `--set <path>=<to>` makes the change.",
    }
}

record! {
    /// What a change gains against the model as it is.
    ///
    /// ```
    /// use taktsim_run::ExplainGain;
    ///
    /// fn helps(gain: &ExplainGain) -> bool { gain.verdict == "better" }
    /// ```
    pub struct ExplainGain ("a gain", "{value: 0.0005, accuracy: [], verdict: better, claim: covered}") {
        opt value: Option<f64> => "With the change − as it is, paired by seed, in the metric's unit: for a metric where less is better, a gain is below zero. Absent where a side is undefined.",
        req accuracy: Vec<DifferenceAccuracy> => "Its own 95 % interval, or why there is none.",
        req verdict: String => "`better`, `worse`, `no_significant_difference` or `not_judged`, corrected for all that this answer judges.",
        opt verdict_interval: Option<VerdictIntervalEntry> => "The interval the verdict read, wider than the gain's own; absent when it read none.",
        req claim: String => "`covered`: the error rate is shown to hold for this verdict; or `nominal`: it is what the method aims for.",
        opt claim_reason: Option<String> => "Why it is nominal, as in a what-if.",
    }
}

record! {
    /// A value of the run that was explained, which shows what a change is about.
    ///
    /// ```
    /// use taktsim_run::ExplainEvidence;
    ///
    /// fn is_a_share(e: &ExplainEvidence) -> bool { e.unit == "share" }
    /// ```
    pub struct ExplainEvidence ("a value of the run", "{metric: state_shares(cut), labels: {resource: cut, state: busy}, unit: share, value: 0.8, accuracy: []}") {
        req metric: String => "The metric, as in the result.",
        req labels: LabelMap => "Which row of the metric; empty for its only row.",
        req unit: MetricUnit => "The unit, the results' base unit.",
        opt value: Option<f64> => "The value in the run that was explained; absent where it is undefined.",
        req accuracy: Vec<Accuracy> => "Its accuracy, as in that result.",
    }
}

record! {
    /// One change that was tried.
    ///
    /// ```
    /// use taktsim_run::ExplainChange;
    ///
    /// fn leads(change: &ExplainChange) -> bool { change.standing == "leading" }
    /// ```
    pub struct ExplainChange ("a change that was tried", "{component: cut, what: cycle_time, values: [{path: components.cut.cycle_time, from: 50s, to: 45s}], replications: 20, standing: leading, behind: [], evidence: []}") {
        req component: String => "The component it changes.",
        req what: String => "What gets better there, by the key of the model: `cycle_time`, `inspection_time`, `load`, `unload`, `setup`, `mttr`, `stops`, `scrap_rate`, `rework_rate`, `takt`, `interarrival`, `walking_time` and `return_time` a tenth lower; `people`, `count` and `capacity` a tenth higher, by one at least. An open word.",
        opt of: Option<String> => "Which one, where there are several: the kind of stop.",
        req values: Vec<ExplainValue> => "The values it sets, all at once.",
        opt id: Option<String> => "The stored run or experiment with the change, the same that `run` with these values as `--set` makes: for `store show`, `what-if` and `view --run`. Absent for one that failed.",
        req replications: u32 => "The counted replications; 0 for one that failed.",
        opt failed: Option<SweepFailure> => "Why there is no value, such as a line that stands still for good.",
        opt value: Option<f64> => "The metric with the change; absent where it is undefined.",
        req accuracy: Vec<Accuracy> => "Its accuracy, as in that result.",
        opt gain: Option<ExplainGain> => "What it gains; absent for one that failed or has no such value.",
        req standing: String => "`leading`: no other change is significantly better. The change that brings most, of those tried and judged, is one of the leading ones: that holds at the error rate stated. `behind`: another is significantly better. `not_judged`: nothing is known against the others. `failed`: its run failed.",
        req behind: Vec<u32> => "The entries of `changes`, from 0, that are significantly better than this one.",
        req evidence: Vec<ExplainEvidence> => "What the run that was explained shows of it, such as how long the station works.",
    }
}

record! {
    /// Changes that were not tried, for one reason.
    ///
    /// ```
    /// let n = taktsim_run::ExplainNotTried { reason: "no_time_lost".into(), count: 1, changes: vec!["cut setup".into()] };
    /// assert_eq!(n.count, 1);
    /// ```
    pub struct ExplainNotTried ("changes not tried", "{reason: no_time_lost, count: 1, changes: [cut setup]}") {
        req reason: String => "`no_time_lost`: the run shows that nothing is lost there, such as a changeover that never came or people nobody waited for. `budget`: `--max-changes` or `--max-seconds` ended before it; those for which the run shows the largest share, such as of time, go first. `not_allowed`: the model with it does not load, such as one place more than a station may have. `recorded`: it is a value of stops that `recorded` of the model lists, so the runs do not draw them. `too_many_runs`: under a precision target it was not as precise after ten times the runs of the base.",
        req count: u32 => "How many.",
        req changes: Vec<String> => "The first 20 of them: the component, what gets better and which one.",
    }
}

record! {
    /// How often this answer is wrong.
    ///
    /// ```
    /// let r = taktsim_run::ExplainErrorRate { stated: 0.05, judged: 39, per_difference: Some(0.05 / 39.0), correction: "bonferroni".into(), scope: "one_answer".into(), assumes: vec![] };
    /// assert_eq!(r.judged, 39);
    /// ```
    pub struct ExplainErrorRate ("the error rate", "{stated: 0.05, judged: 39}") {
        req stated: f64 => "How often, at most, a `better` or `worse` of this answer is wrong, or the change that brings most of those tried is not among the leading ones.",
        req judged: u32 => "The differences over which `stated` is shared: each of the changes with the model as it is, and the one that truly brings most with each other, 2 n − 1 for n changes; 0 if none has an interval.",
        opt per_difference: Option<f64> => "The share of `stated` each difference gets; absent when none has an interval.",
        req correction: String => "`bonferroni`.",
        req scope: String => "`one_answer`: over several answers the rates add up.",
        req assumes: Vec<String> => "The assumptions, in words.",
    }
}

/// What to change first in a model, by one metric (ADR-0071 §4).
///
/// ```
/// use taktsim_run::ExplainDocument;
///
/// fn first(document: &ExplainDocument) -> Option<&str> {
///     (document.answer == "one").then(|| document.changes[0].component.as_str())
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ExplainDocument {
    /// The stored run or experiment that was explained.
    pub base: String,
    /// The metric that is to get better.
    pub metric: String,
    /// Which row of it.
    pub labels: LabelMap,
    /// Its unit.
    pub unit: MetricUnit,
    /// Which way is better: `higher` or `lower`.
    pub better: String,
    /// Its value today.
    pub value: Option<f64>,
    /// That value's accuracy.
    pub accuracy: Vec<Accuracy>,
    /// The counted replications of the base.
    pub replications: u32,
    /// Whether every change that was to be tried was.
    pub complete: bool,
    /// Why it ended.
    pub stop_reason: String,
    /// What the changes say together.
    pub answer: String,
    /// The changes tried, the best first.
    pub changes: Vec<ExplainChange>,
    /// The changes not tried, by reason.
    pub not_tried: Vec<ExplainNotTried>,
    /// The claim about a wrong answer.
    pub error_rate: ExplainErrorRate,
    /// The build's package version.
    pub taktsim_version: String,
}

impl ExplainDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::ExplainDocument;
    ///
    /// fn print(document: &ExplainDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for ExplainDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &EXPLAIN_FORMAT)
            .with("base", &self.base)
            .with("metric", &self.metric)
            .with("labels", &self.labels)
            .with("unit", &self.unit)
            .with("better", &self.better)
            .with_optional("value", self.value.as_ref())
            .with("accuracy", &self.accuracy)
            .with("replications", &self.replications)
            .with("complete", &self.complete)
            .with("stop_reason", &self.stop_reason)
            .with("answer", &self.answer)
            .with("changes", &self.changes)
            .with("not_tried", &self.not_tried)
            .with("error_rate", &self.error_rate)
            .with("taktsim_version", &self.taktsim_version)
    }
}

impl Record for ExplainDocument {
    const EXPECTED: &'static str = "what to change first";
    const EXAMPLE: &'static str = "{format: taktsim-explain/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("Explain");
    const DESCRIPTION: Option<&'static str> = Some(
        "What to change first in a model that was run: small changes of it, each run with the same seeds, the best first, with what each gains, whether they can be told apart, and what the run shows of each. The model is not changed. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ExplainFormat>("format");
        let base = fields.required("base");
        let metric = fields.required("metric");
        let labels = fields.required("labels");
        let unit = fields.required("unit");
        let better = fields.required("better");
        let value = fields.optional("value");
        let accuracy = fields.required("accuracy");
        let replications = fields.required("replications");
        let complete = fields.required("complete");
        let stop_reason = fields.required("stop_reason");
        let answer = fields.required("answer");
        let changes = fields.required("changes");
        let not_tried = fields.required("not_tried");
        let error_rate = fields.required("error_rate");
        let taktsim_version = fields.required("taktsim_version");
        for (key, words) in DESCRIBED {
            fields.describe_key(key, words);
        }
        format?;
        Some(Self {
            base: base?,
            metric: metric?,
            labels: labels?,
            unit: unit?,
            better: better?,
            value: value?,
            accuracy: accuracy?,
            replications: replications?,
            complete: complete?,
            stop_reason: stop_reason?,
            answer: answer?,
            changes: changes?,
            not_tried: not_tried?,
            error_rate: error_rate?,
            taktsim_version: taktsim_version?,
        })
    }
}

const DESCRIBED: [(&str, &str); 15] = [
    ("base", "The stored run or experiment that was explained."),
    (
        "metric",
        "The metric that is to get better, as in the results.",
    ),
    ("labels", "Which row of the metric; empty for its only row."),
    ("unit", "The unit, the results' base unit."),
    ("better", "Which way is better: `higher` or `lower`."),
    (
        "value",
        "Its value in the base; absent where it is undefined.",
    ),
    ("accuracy", "The accuracy of that value."),
    (
        "replications",
        "The counted replications of the base: each change has the same seeds.",
    ),
    (
        "complete",
        "Whether every change that was to be tried was; false after a signal or when `--max-seconds` ran out.",
    ),
    (
        "stop_reason",
        "`all_tried`, `budget_exhausted`, `event_limit` or `cancelled`. An open word that only explains: decide by `complete`.",
    ),
    (
        "answer",
        "`one`: the first change brings most of those tried, but for any that is not judged. `several`: one of the leading changes does, and they cannot be told apart. `none`: no change is shown to be better than the model as it is. `not_judged`: nothing can be said, as with one run of a model that draws random numbers; or a change gains, but the same in every run, so nothing says how sure that is.",
    ),
    (
        "changes",
        "The changes tried: the leading ones, then the others, each by what it gains; if `answer` is `not_judged`, those first that gain but are not judged, unless they are `leading`.",
    ),
    ("not_tried", "The changes that were not tried, by reason."),
    ("error_rate", "The claim about a wrong answer."),
    ("taktsim_version", "The version that ran them."),
];

/// The JSON Schema of an [`ExplainDocument`].
///
/// ```
/// let schema = taktsim_run::explain_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-explain/1");
/// ```
#[must_use]
pub fn explain_schema() -> Json {
    record_schema::<ExplainDocument>().with("title", &EXPLAIN_FORMAT)
}
