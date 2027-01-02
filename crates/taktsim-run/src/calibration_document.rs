//! The document of `calibrate`, `taktsim-calibration/1` (ADR-0073 §5): an open record, keys
//! sorted, no time of day, host or path.

use taktsim_model::{Encode, Fields, Json, Record, record_schema};

use crate::comparison::{ComparisonDocument, RowEntry, record};
use crate::data_quality_document::DataFault;
use crate::result::format_word;
use crate::vocabulary::MetricUnit;

/// The format of a [`CalibrationDocument`].
///
/// ```
/// assert_eq!(taktsim_run::CALIBRATION_FORMAT, "taktsim-calibration/1");
/// ```
pub const CALIBRATION_FORMAT: &str = "taktsim-calibration/1";

format_word!(CalibrationFormat, CALIBRATION_FORMAT);

record! {
    /// One number with its interval, as text with its unit.
    ///
    /// ```
    /// let t = taktsim_run::FittedSize { before: "50s".into(), after: "41.2s".into(), from: Some("40.8s".into()), to: Some("41.7s".into()) };
    /// assert_eq!(t.after, "41.2s");
    /// ```
    pub struct FittedSize ("a fitted number", "{before: 50s, after: 41.2s, from: 40.8s, to: 41.7s}") {
        req before: String => "In the model that was given.",
        req after: String => "In the fitted one.",
        opt from: Option<String> => "The lower end of its 95 % interval; absent without one.",
        opt to: Option<String> => "The upper end.",
    }
}

record! {
    /// One place of the model with a fitted value.
    ///
    /// ```
    /// let p = taktsim_run::FittedPlaceEntry { path: "components.cut.cycle_time".into(), before: "50s".into(), after: "41.2s".into(), size: None };
    /// assert_eq!(format!("{}={}", p.path, p.after), "components.cut.cycle_time=41.2s");
    /// ```
    pub struct FittedPlaceEntry ("a place with a fitted value", "{path: components.cut.cycle_time, before: 50s, after: 41.2s}") {
        req path: String => "Its path, in `--set`'s form.",
        req before: String => "The whole value in the model that was given, a distribution as JSON.",
        req after: String => "The value in the fitted model: `--set <path>=<after>` makes the change. Its numbers have four significant digits. A stop's duration has its fitted shape in it, which then needs no `--set` of its own.",
        opt size: Option<FittedSize> => "The number in it that says how large it is, such as a distribution's mean; absent where there are several, as in a matrix of setup times.",
    }
}

record! {
    /// A check, by its metric and row.
    ///
    /// ```
    /// use taktsim_run::ToldBy;
    ///
    /// fn is_a_rate(by: &ToldBy) -> bool { by.metric.starts_with("throughput(") }
    /// ```
    pub struct ToldBy ("a check", "{metric: throughput(sink), row: {}}") {
        req metric: String => "The metric.",
        req row: RowEntry => "Which row of it.",
    }
}

record! {
    /// A fitted value, or several that changed by one factor.
    ///
    /// ```
    /// use taktsim_run::CalibratedValue;
    ///
    /// fn sure(value: &CalibratedValue) -> bool { value.told == Some(true) && !value.reaches_limit }
    /// ```
    pub struct CalibratedValue ("a fitted value", "{places: [], factor: 0.82, within: [0.5, 2], told: true, reaches_limit: false}") {
        req places: Vec<FittedPlaceEntry> => "Where it stands in the model.",
        req factor: f64 => "What it was multiplied by, before rounding.",
        req within: Vec<f64> => "The limits of the factor, from the checks file.",
        opt interval: Option<Vec<f64>> => "The 95 % interval of the factor; absent if the search ended too early to tell.",
        opt told: Option<bool> => "Whether the data tell it. If not, `factor` is a guess, those of the others may be too, and no model is written. Absent if the search ended before that was known.",
        req reaches_limit: bool => "Whether the factor or its interval reaches a limit of `within`: the truth may lie beyond. The intervals of the other values may then be too narrow as well.",
        opt growth: Option<f64> => "How many times wider its interval is because the other values are free too; above 10 the checks do not tell it from them. Absent if no check reacts to it or others can make up for it wholly, and for a shape.",
        opt told_by: Option<ToldBy> => "The check that says most about it; absent if none reacts to it.",
        opt from_lengths: Option<u32> => "For the number that gives a stop's duration its shape: from how many lengths of stops it was read.",
        opt would_tell: Option<String> => "For a value that is not told: the `metric` of a check, as a checks file writes it, that would tell it from the others, by what it did in the runs made here.",
    }
}

record! {
    /// What one check says before and after the fit, on the seeds of the search.
    ///
    /// ```
    /// use taktsim_run::CalibratedCheck;
    ///
    /// fn closer(check: &CalibratedCheck) -> bool { check.score_after < check.score_before }
    /// ```
    pub struct CalibratedCheck ("a check before and after", "{metric: throughput(sink), row: {}, unit: parts/s, measured: 0.02, before: 0.018, score_before: 9.1, after: 0.02, score_after: 0.3}") {
        req metric: String => "The metric.",
        req row: RowEntry => "Which row of it.",
        req unit: MetricUnit => "The unit of `measured`, `before` and `after`.",
        req measured: f64 => "The mean of the fitted periods.",
        req before: f64 => "The mean of the runs of the model that was given.",
        opt score_before: Option<f64> => "The gap in its standard errors, as `compare` counts it; about 1 is what chance makes. Absent where neither side varies, so that nothing measures the gap.",
        req after: f64 => "The mean of the runs with the values found.",
        opt score_after: Option<f64> => "Its gap, likewise.",
    }
}

record! {
    /// What `check-data` says of the file.
    ///
    /// ```
    /// use taktsim_run::CalibrationData;
    ///
    /// fn is_sure(data: &CalibrationData) -> bool { data.perhaps_wrong.is_empty() }
    /// ```
    pub struct CalibrationData ("the quality of the data", "{score: 0.99, wanted: 0.98, perhaps_wrong: []}") {
        req score: f64 => "The share of the data that can be used, as `taktsim check-data` states it.",
        req wanted: f64 => "The least that is enough: `fit.quality`, or the `wanted` of that check in `taktsim check-data`.",
        req perhaps_wrong: Vec<DataFault> => "What may be wrong with the data, only the plant can say, and the score leaves out, such as a day without a row. If it is a hole in the data, the values are fitted to a plant that stood still.",
    }
}

record! {
    /// How the periods were divided.
    ///
    /// ```
    /// let periods = taktsim_run::CalibrationPeriods { fitted: 20, held_out: 10 };
    /// assert!(periods.fitted > periods.held_out);
    /// ```
    pub struct CalibrationPeriods ("how the periods were divided", "{fitted: 20, held_out: 10}") {
        req fitted: u32 => "The periods that the values were fitted to, the first ones.",
        req held_out: u32 => "The last ones, kept back. The fitted model is judged on both parts.",
    }
}

record! {
    /// The seeds and runs of a calibration.
    ///
    /// ```
    /// let runs = taktsim_run::CalibrationRuns { seeds: vec![1, 2], sets_of_values: 30, search: 60, judging: 200, first_judging_seed: Some(3) };
    /// assert_eq!(runs.search, 60);
    /// ```
    pub struct CalibrationRuns ("seeds and runs", "{seeds: [1, 2], sets_of_values: 30, search: 60, judging: 200, first_judging_seed: 3}") {
        req seeds: Vec<u64> => "The seeds of the search; empty for a model that draws nothing.",
        req sets_of_values: u32 => "With how many sets of values the model was run.",
        req search: u32 => "The runs of the search; none is stored.",
        req judging: u32 => "The runs that judged the fitted model; 0 if it was not judged.",
        opt first_judging_seed: Option<u64> => "The first of the new seeds that judged it.",
    }
}

record! {
    /// What was read, by its SHA-256.
    ///
    /// ```
    /// use taktsim_run::CalibrationInputs;
    ///
    /// fn same(a: &CalibrationInputs, b: &CalibrationInputs) -> bool { a == b }
    /// ```
    pub struct CalibrationInputs ("hashes", "{system_hash: \"0…\", observations: \"0…\", checks_file: \"0…\"}") {
        req system_hash: String => "Of the model that was given.",
        opt fitted_system_hash: Option<String> => "Of the fitted model; absent if it was not judged.",
        req observations: String => "Of the file of observations.",
        req checks_file: String => "Of the checks file.",
    }
}

/// A model fitted to measured data, and how well it then matches them (ADR-0073 §5).
///
/// ```
/// use taktsim_run::CalibrationDocument;
///
/// fn may_be_used(document: &CalibrationDocument) -> bool {
///     matches!(document.verdict.as_str(), "calibrated" | "partially_calibrated")
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CalibrationDocument {
    /// The verdict.
    pub verdict: String,
    /// Why it is not `calibrated`.
    pub reason: Option<String>,
    /// How the search ended.
    pub search_ended: String,
    /// What was used up, `runs` or `seconds`, if the budget ended it.
    pub budget_spent: Option<String>,
    /// The fitted values, in the order of the checks file.
    pub values: Vec<CalibratedValue>,
    /// The score of the model that was given.
    pub score_before: Option<f64>,
    /// The score with the values found.
    pub score_after: Option<f64>,
    /// What each check says before and after.
    pub checks: Vec<CalibratedCheck>,
    /// How many periods were fitted and held out.
    pub periods: CalibrationPeriods,
    /// The comparison with the periods it was fitted to.
    pub fitted_periods: Option<ComparisonDocument>,
    /// The comparison with those held out.
    pub held_out_periods: Option<ComparisonDocument>,
    /// The stored experiment of the fitted model.
    pub experiment: Option<String>,
    /// The quality of the data.
    pub data: CalibrationData,
    /// Seeds and runs.
    pub runs: CalibrationRuns,
    /// The hashes of what was read.
    pub inputs: CalibrationInputs,
    /// The engine's version.
    pub engine_version: String,
    /// The build's package version.
    pub taktsim_version: String,
}

impl CalibrationDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::CalibrationDocument;
    ///
    /// fn print(document: &CalibrationDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }

    /// The values of a rejected model that went as far as `within` let them: a wider limit, or
    /// what the model lacks, may be why it does not match the data. None for another verdict.
    ///
    /// ```
    /// use taktsim_run::CalibrationDocument;
    ///
    /// fn may_go_on(document: &CalibrationDocument) -> bool { !document.stopped_at_limit().is_empty() }
    /// ```
    #[must_use]
    pub fn stopped_at_limit(&self) -> Vec<&CalibratedValue> {
        let at_limit = |value: &&CalibratedValue| {
            let far = |limit: &f64| (value.factor / limit - 1.0).abs() < 1e-9;
            value.within.iter().any(far)
        };
        if self.reason.as_deref() == Some("differs") {
            self.values.iter().filter(at_limit).collect()
        } else {
            Vec::new()
        }
    }

    /// Whether the fitted model may be used: the verdict is `calibrated` or
    /// `partially_calibrated`.
    ///
    /// ```
    /// use taktsim_run::CalibrationDocument;
    ///
    /// fn exit_code(document: &CalibrationDocument) -> u8 { if document.passed() { 0 } else { 5 } }
    /// ```
    #[must_use]
    pub fn passed(&self) -> bool {
        matches!(self.verdict.as_str(), "calibrated" | "partially_calibrated")
    }
}

impl Encode for CalibrationDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &CALIBRATION_FORMAT)
            .with("verdict", &self.verdict)
            .with_optional("reason", self.reason.as_ref())
            .with("search_ended", &self.search_ended)
            .with_optional("budget_spent", self.budget_spent.as_ref())
            .with("values", &self.values)
            .with_optional("score_before", self.score_before.as_ref())
            .with_optional("score_after", self.score_after.as_ref())
            .with("checks", &self.checks)
            .with("periods", &self.periods)
            .with_optional("fitted_periods", self.fitted_periods.as_ref())
            .with_optional("held_out_periods", self.held_out_periods.as_ref())
            .with_optional("experiment", self.experiment.as_ref())
            .with("data", &self.data)
            .with("runs", &self.runs)
            .with("inputs", &self.inputs)
            .with("engine_version", &self.engine_version)
            .with("taktsim_version", &self.taktsim_version)
    }
}

impl Record for CalibrationDocument {
    const EXPECTED: &'static str = "a calibration";
    const EXAMPLE: &'static str = "{format: taktsim-calibration/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("Calibration");
    const DESCRIPTION: Option<&'static str> = Some(
        "A model fitted to measured data: what was changed and how sure each value is, and how the fitted model compares with the periods it was fitted to and with those held out. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<CalibrationFormat>("format");
        let verdict = fields.required("verdict");
        let reason = fields.optional("reason");
        let search_ended = fields.required("search_ended");
        let budget_spent = fields.optional("budget_spent");
        let values = fields.required("values");
        let score_before = fields.optional("score_before");
        let score_after = fields.optional("score_after");
        let checks = fields.required("checks");
        let periods = fields.required("periods");
        let fitted_periods = fields.optional("fitted_periods");
        let held_out_periods = fields.optional("held_out_periods");
        let experiment = fields.optional("experiment");
        let data = fields.required("data");
        let runs = fields.required("runs");
        let inputs = fields.required("inputs");
        let engine_version = fields.required("engine_version");
        let taktsim_version = fields.required("taktsim_version");
        for (key, words) in DESCRIBED {
            fields.describe_key(key, words);
        }
        format?;
        Some(Self {
            verdict: verdict?,
            reason: reason?,
            search_ended: search_ended?,
            budget_spent: budget_spent?,
            values: values?,
            score_before: score_before?,
            score_after: score_after?,
            checks: checks?,
            periods: periods?,
            fitted_periods: fitted_periods?,
            held_out_periods: held_out_periods?,
            experiment: experiment?,
            data: data?,
            runs: runs?,
            inputs: inputs?,
            engine_version: engine_version?,
            taktsim_version: taktsim_version?,
        })
    }
}

const DESCRIBED: [(&str, &str); 17] = [
    (
        "verdict",
        "`calibrated`: every value is shown within its threshold, on the fitted and on the held-out periods. `partially_calibrated`: nothing differs, but not all is shown, so the model can still be off. `rejected`: a value differs. `cannot_tell_yet`: nothing can be said. Exit code 0 for the first two, else 5, or 3 when the budget ended it and 4 after a signal. An open word.",
    ),
    (
        "reason",
        "Why it is not `calibrated`, the first that applies: `not_told_apart` (the data do not tell a value), `budget` (`--max-runs` or `--max-seconds` ended it), `cancelled`, `not_settled` (the search still moved after its 50 rounds), `differs`, `not_judged`, `too_few_readings`, `readings_fall_short`, `reaches_limit` (an interval reaches a limit of `within`), `not_shown_within`. With the first four nothing was judged and no model is written. An open word.",
    ),
    (
        "search_ended",
        "`settled`: the next step would change next to nothing. `no_better_step`: no step makes the gaps smaller. `not_settled`: 50 rounds were not enough. `budget`, `cancelled`: it was stopped. An open word.",
    ),
    (
        "budget_spent",
        "If the budget ended it, which part was used up: `runs` (`--max-runs`, less the 200 that judge) or `seconds` (`--max-seconds`, less the time that those are expected to take). An open word.",
    ),
    ("values", "The fitted values, in the order of `fit.values`."),
    (
        "score_before",
        "How far the model that was given is from the data: the root of the mean of the squares of the checks' scores. About 1 is what chance alone makes; it proves nothing. Absent when no check has one.",
    ),
    ("score_after", "The same with the values found."),
    (
        "checks",
        "What each check says before and after, on the seeds of the search.",
    ),
    (
        "periods",
        "How many periods were fitted and how many held out. The fitted model is judged on both.",
    ),
    (
        "fitted_periods",
        "The comparison with the periods the model was fitted to, as `compare` makes it; absent if nothing was judged.",
    ),
    ("held_out_periods", "The comparison with those held out."),
    (
        "experiment",
        "The stored experiment of the fitted model that was judged, for `compare`, `store show` and `what-if`.",
    ),
    ("data", "What `taktsim check-data` says of the data."),
    ("runs", "Seeds and runs."),
    ("inputs", "What was read, by its hash."),
    ("engine_version", "The engine that ran the models."),
    ("taktsim_version", "The version that fitted them."),
];

/// The JSON Schema of a [`CalibrationDocument`].
///
/// ```
/// let schema = taktsim_run::calibration_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-calibration/1");
/// ```
#[must_use]
pub fn calibration_schema() -> Json {
    record_schema::<CalibrationDocument>().with("title", &CALIBRATION_FORMAT)
}
