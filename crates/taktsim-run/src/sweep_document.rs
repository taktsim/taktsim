//! The sweep document, `taktsim-sweep/1` (ADR-0070 §4): an open record, keys sorted, no
//! time of day, host or path.

use taktsim_model::{Encode, Fields, Json, Record, record_schema};

use crate::comparison::record;
use crate::result::{Accuracy, format_word};
use crate::vocabulary::{MetricUnit, NoIntervalReason};
use crate::what_if_document::{DifferenceAccuracy, LabelMap, VerdictIntervalEntry};

/// The format of a [`SweepDocument`].
///
/// ```
/// assert_eq!(taktsim_run::SWEEP_FORMAT, "taktsim-sweep/1");
/// ```
pub const SWEEP_FORMAT: &str = "taktsim-sweep/1";

format_word!(SweepFormat, SWEEP_FORMAT);

record! {
    /// Why a setting has no values: its run failed.
    ///
    /// ```
    /// let f = taktsim_run::SweepFailure { error: "run.standstill".into(), message: "from 3min on the line stands still for good".into() };
    /// assert_eq!(f.error, "run.standstill");
    /// ```
    pub struct SweepFailure ("why a run failed", "{error: run.standstill, message: the line stands still for good}") {
        req error: String => "The error's type, as `run` gives it for this setting.",
        req message: String => "What happened.",
    }
}

record! {
    /// One setting: a value, and the run or experiment of the model with it.
    ///
    /// ```
    /// use taktsim_run::SweepSetting;
    ///
    /// fn runs(setting: &SweepSetting) -> u32 { setting.replications }
    /// ```
    pub struct SweepSetting ("a setting", "{value: 4, complete: true, replications: 20}") {
        req value: String => "The value as given.",
        opt id: Option<String> => "The stored run or experiment, the same that `run` with `--set` and this value makes: for `store show`, `what-if`, `compare` and `view --run`. Absent for one that failed or was cut short.",
        req complete: bool => "Whether it finished what was asked. One that did not is compared with no other.",
        opt stop_reason: Option<String> => "Why it stopped, as in its result; absent for one that failed.",
        req replications: u32 => "The counted replications: 1 for one run, 0 for a setting that failed.",
        opt failed: Option<SweepFailure> => "Why there are no values, such as a line that stands still for good.",
    }
}

record! {
    /// A value at one setting.
    ///
    /// ```
    /// let v = taktsim_run::SweepValue { setting: 0, value: Some(0.0159), accuracy: vec![] };
    /// assert_eq!(v.setting, 0);
    /// ```
    pub struct SweepValue ("a value at a setting", "{setting: 0, value: 0.0159, accuracy: []}") {
        req setting: u32 => "Which entry of `settings`, from 0.",
        opt value: Option<f64> => "The value in that setting's own result; absent where it is undefined.",
        req accuracy: Vec<Accuracy> => "Its accuracy, as in that result.",
    }
}

record! {
    /// The difference of a value between two settings.
    ///
    /// ```
    /// use taktsim_run::SweepDifference;
    ///
    /// fn rises(d: &SweepDifference) -> bool { d.verdict == "higher" }
    /// ```
    pub struct SweepDifference ("a difference between two settings", "{base: 0, other: 1, accuracy: [], verdict: higher, claim: covered}") {
        req base: u32 => "The earlier of the two entries of `settings`, from 0.",
        req other: u32 => "The later one.",
        opt value: Option<f64> => "other − base, paired by seed; absent where a side is undefined.",
        req accuracy: Vec<DifferenceAccuracy> => "Its own 95 % interval, or why there is none.",
        req verdict: String => "`higher`, `lower`, `no_significant_difference` or `not_judged`: the other against the base, corrected for every difference of this sweep.",
        opt verdict_interval: Option<VerdictIntervalEntry> => "The interval the verdict read, wider than the difference's own; absent when it read none.",
        req claim: String => "`covered`: the error rate is shown to hold for this verdict; or `nominal`: it is what the method aims for.",
        opt claim_reason: Option<String> => "Why it is nominal, as in a what-if.",
    }
}

record! {
    /// The setting at one end of a value, by the verdicts: none says that another setting is
    /// farther out. Every other setting is in one of the two lists, or its verdict says that
    /// it is significantly lower (of the highest) or higher (of the lowest).
    ///
    /// ```
    /// // Of 2 to 6 pallets, 6 give the most, and 5 cannot be told from them.
    /// let highest = taktsim_run::SweepExtreme { setting: 4, level_with: vec![3], not_judged: vec![] };
    /// assert_eq!(highest.level_with, [3]);
    /// ```
    pub struct SweepExtreme ("an end of a sweep", "{setting: 4, level_with: [3], not_judged: []}") {
        req setting: u32 => "Which entry of `settings`, from 0: of those that no other is significantly beyond, the one with the highest (lowest) mean, the first of several.",
        req level_with: Vec<u32> => "The settings whose difference to it is not significant, in the order of `settings`. Not significant does not mean equal: more seeds can tell them apart.",
        req not_judged: Vec<u32> => "The settings of which nothing is known against it, in the order of `settings`: the difference is not judged, or there is none because one failed or was cut short.",
    }
}

record! {
    /// One value over all settings.
    ///
    /// ```
    /// use taktsim_run::SweepRow;
    ///
    /// fn at(row: &SweepRow) -> Vec<Option<f64>> { row.values.iter().map(|v| v.value).collect() }
    /// ```
    pub struct SweepRow ("a value over the settings", "{metric: throughput(sink), labels: {}, unit: items/s, values: [], differences: []}") {
        req metric: String => "The metric, as in the results.",
        req labels: LabelMap => "Which row of the metric; empty for its only row.",
        req unit: MetricUnit => "The unit, the results' base unit.",
        req values: Vec<SweepValue> => "One entry per setting whose result has this row, in the order of `settings`; empty for one asked for that no setting has, such as the lead time where no part was finished.",
        req differences: Vec<SweepDifference> => "One entry per two settings that finished, each earlier one with each later one.",
        opt highest: Option<SweepExtreme> => "The setting with the highest value, and those that cannot be told from it. Absent when no difference was judged, or when another is significantly higher than each, which can happen when not every two settings share the same seeds.",
        opt lowest: Option<SweepExtreme> => "The same for the lowest value.",
    }
}

record! {
    /// How often a verdict of this sweep is wrong.
    ///
    /// ```
    /// let r = taktsim_run::SweepErrorRate { stated: 0.05, judged: 20, per_difference: Some(0.0025), correction: "bonferroni".into(), scope: "one_sweep".into(), assumes: vec![] };
    /// assert_eq!(r.judged, 20);
    /// ```
    pub struct SweepErrorRate ("the error rate", "{stated: 0.05, judged: 20}") {
        req stated: f64 => "How often, at most, one or more of this sweep's `higher` and `lower` is wrong.",
        req judged: u32 => "The differences judged with an interval, of every two settings and every value: `stated` is shared over all of them, so that any two settings may be compared, also the best with the next, chosen after seeing them.",
        opt per_difference: Option<f64> => "The share of `stated` each difference gets; absent when none was judged with an interval.",
        req correction: String => "`bonferroni`.",
        req scope: String => "`one_sweep`: over several sweeps the rates add up.",
        req assumes: Vec<String> => "The assumptions, in words.",
    }
}

/// A model run with one value at several settings, side by side (ADR-0070 §4).
///
/// ```
/// use taktsim_run::SweepDocument;
///
/// fn values(document: &SweepDocument) -> Vec<&str> {
///     document.settings.iter().map(|s| s.value.as_str()).collect()
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SweepDocument {
    /// The path that was varied, in `--set`'s form.
    pub path: String,
    /// Whether every setting was run and finished or failed.
    pub complete: bool,
    /// One per value that was started, in the order given.
    pub settings: Vec<SweepSetting>,
    /// One per value compared.
    pub rows: Vec<SweepRow>,
    /// The claim about a wrong higher or lower.
    pub error_rate: SweepErrorRate,
    /// The build's package version.
    pub taktsim_version: String,
}

impl SweepDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::SweepDocument;
    ///
    /// fn print(document: &SweepDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }

    /// Whether a difference is not judged because a setting has only one run.
    pub(crate) fn needs_more_runs(&self) -> bool {
        let single = |setting: u32| {
            let setting = usize::try_from(setting).ok();
            let setting = setting.and_then(|at| self.settings.get(at));
            setting.is_some_and(|s| s.replications == 1)
        };
        self.rows.iter().flat_map(|row| &row.differences).any(|d| {
            let of = |reason: &NoIntervalReason| {
                matches!(
                    reason,
                    NoIntervalReason::SingleReplication | NoIntervalReason::TooFewPairs
                )
            };
            d.verdict == "not_judged"
                && (single(d.base) || single(d.other))
                && d.accuracy.iter().filter_map(|a| a.reason.as_ref()).any(of)
        })
    }
}

impl Encode for SweepDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &SWEEP_FORMAT)
            .with("path", &self.path)
            .with("complete", &self.complete)
            .with("settings", &self.settings)
            .with("rows", &self.rows)
            .with("error_rate", &self.error_rate)
            .with("taktsim_version", &self.taktsim_version)
    }
}

impl Record for SweepDocument {
    const EXPECTED: &'static str = "a sweep";
    const EXAMPLE: &'static str = "{format: taktsim-sweep/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("Sweep");
    const DESCRIPTION: Option<&'static str> = Some(
        "One model run with one value at several settings: for each setting the result of a run with that value, side by side, and the difference of every two settings, paired by seed, with a verdict corrected for all of them at once. Nothing passes or fails. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<SweepFormat>("format");
        let path = fields.required("path");
        let complete = fields.required("complete");
        let settings = fields.required("settings");
        let rows = fields.required("rows");
        let error_rate = fields.required("error_rate");
        let taktsim_version = fields.required("taktsim_version");
        fields.describe_key("path", "The path that was varied, in `--set`'s form.");
        fields.describe_key("complete", "Whether every setting was run and either finished or failed; false after a signal or a budget that ran out.");
        fields.describe_key(
            "settings",
            "One per value that was started, in the order given.",
        );
        fields.describe_key("rows", "One entry per value compared: by default the parts per hour and the mean lead time of each Sink, or what `--metric` asks for.");
        fields.describe_key("error_rate", "The claim about a wrong `higher` or `lower`.");
        fields.describe_key("taktsim_version", "The version that ran them.");
        format?;
        Some(Self {
            path: path?,
            complete: complete?,
            settings: settings?,
            rows: rows?,
            error_rate: error_rate?,
            taktsim_version: taktsim_version?,
        })
    }
}

/// The JSON Schema of a [`SweepDocument`].
///
/// ```
/// let schema = taktsim_run::sweep_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-sweep/1");
/// ```
#[must_use]
pub fn sweep_schema() -> Json {
    record_schema::<SweepDocument>().with("title", &SWEEP_FORMAT)
}
