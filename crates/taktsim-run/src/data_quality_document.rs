//! The report on a plant's data, `taktsim-data-quality/1` (ADR-0075 §4): an open record,
//! keys sorted, no time of day, host or path.

use taktsim_model::{Encode, Fields, Json, ModelHash, Record, record_schema};

use crate::comparison::{ChecksFileHash, record};
use crate::result::{Sha256, format_word};

/// The format of a [`DataQualityDocument`].
///
/// ```
/// assert_eq!(taktsim_run::DATA_QUALITY_FORMAT, "taktsim-data-quality/1");
/// ```
pub const DATA_QUALITY_FORMAT: &str = "taktsim-data-quality/1";

format_word!(DataQualityFormat, DATA_QUALITY_FORMAT);

record! {
    /// The file of observations.
    ///
    /// ```
    /// let file = taktsim_run::DataFile { rows: 1200, rows_checked: 900, sha256: "0".repeat(64) };
    /// assert!(file.rows_checked <= file.rows);
    /// ```
    pub struct DataFile ("the file of observations", "{rows: 1200, rows_checked: 900, sha256: \"0…\"}") {
        req rows: u64 => "The data rows of the file.",
        req rows_checked: u64 => "Those that some check names and that lie in a period: only these are judged.",
        req sha256: String => "The SHA-256 of the file.",
    }
}

record! {
    /// How much of the data of one check can be used.
    ///
    /// ```
    /// use taktsim_run::CheckQuality;
    ///
    /// fn is_whole(check: &CheckQuality) -> bool { check.score == 1.0 }
    /// ```
    pub struct CheckQuality ("the data of a check", "{index: 0, metric: throughput(sink), entity: Line 1, signals: [good], kind: events, rows: 900, faulty_rows: 9, seconds: 144000, seconds_lost: 0, score: 0.99, wanted: 0.98}") {
        req index: u64 => "The check's position in the checks file, from 0.",
        req metric: String => "Its metric, with its row in brackets, as a checks file writes it.",
        opt entity: Option<String> => "The entity of the rows it reads, as in the data; absent for a check of every order, whose rows each name one.",
        req signals: Vec<String> => "The signals of the rows it reads, as in the data.",
        req kind: String => "What its rows mean: `events`, `interval_counts`, `counter`, `held` or `reported`.",
        req rows: u64 => "Its rows in the periods.",
        req faulty_rows: u64 => "Those of them that cannot be used: without a value, with one that cannot be, or with a local time that came twice. One in a time that is lost already is not counted again.",
        req seconds: f64 => "The time of the periods; in a model with shift calendars, only the working time in them.",
        req seconds_lost: f64 => "How much of it the other faults spoil: each whole period that they leave without a value, and a time without rows in which a checked station worked on.",
        req score: f64 => "The share of `seconds` not lost, times the share of `rows` not faulty.",
        req wanted: f64 => "The least `score` that is enough: 0.98 where every row counts or divides the time, which are parts as `events`, stops and `state_shares`; 0.9 for all others.",
    }
}

record! {
    /// How many faults of one kind there are.
    ///
    /// ```
    /// let count = taktsim_run::FaultCount { kind: "missing_value".into(), count: 3 };
    /// assert_eq!(count.count, 3);
    /// ```
    pub struct FaultCount ("a count of faults", "{kind: missing_value, count: 3}") {
        req kind: String => "As in `faults`.",
        req count: u64 => "How many, those that `faults` leaves out included.",
    }
}

record! {
    /// One fault of the data and where it is.
    ///
    /// ```
    /// use taktsim_run::DataFault;
    ///
    /// fn place(fault: &DataFault) -> Option<u64> { fault.row }
    /// ```
    pub struct DataFault ("a fault of the data", "{kind: missing_value, certain: true, checks: [0], row: 812, message: row 812 has no value, fix: write the value}") {
        req kind: String => "`missing_value`, `implausible`, `ambiguous_local_time`, `overlapping_interval`, `counter_decreased`, `no_rows`, `gap`, `no_reading_at_bound`, `no_reported_value` or `unknown_at_start`; or `lengths_missing`, `quiet_period`, `silence`, `unchanged`, `repeated_row`, `order_without_rows`, `order_not_finished` or `order_not_in_model`, which can also be true of the plant. An open word.",
        req certain: bool => "Whether the data are wrong, or miss what a check needs, for sure. If not, only the plant can say: a line that stood still looks the same as a hole in the data.",
        req checks: Vec<u64> => "The positions of the checks that read these data.",
        opt entity: Option<String> => "Whose data; absent if no check has any.",
        opt signal: Option<String> => "Which signal.",
        opt row: Option<u64> => "The line of the file; of a stretch of time, the first row after it, or the last one in it if the value does not change.",
        opt other_row: Option<u64> => "The line it is at odds with; of a stretch of time, the one before it, or the first one in it.",
        opt from: Option<String> => "The start of the stretch of time.",
        opt to: Option<String> => "Its end.",
        opt seconds: Option<f64> => "How much of it lies in the periods; in a model with shift calendars, only the working time in them.",
        opt worked_on: Option<String> => "The station, by its `entity` in the data, whose states say that it worked on in this time. Only then does a `silence` or an `unchanged` lower the score.",
        opt period: Option<u32> => "The number of the period that has no value because of it.",
        req message: String => "What is wrong, in a sentence.",
        req fix: String => "What to do about it.",
    }
}

/// What is wrong with a plant's data, and how much of them can be used (ADR-0075 §4).
///
/// ```
/// use taktsim_run::DataQualityDocument;
///
/// fn rows(document: &DataQualityDocument) -> Vec<u64> {
///     document.faults.iter().filter_map(|fault| fault.row).collect()
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct DataQualityDocument {
    /// Whether the score of every check is at least what it wants.
    pub passed: bool,
    /// The score of the check that lacks the most, or has the least to spare, from 0 to 1.
    pub score: f64,
    /// The least score that is enough for that check.
    pub wanted: f64,
    /// The hash of the model.
    pub model_hash: ModelHash,
    /// The checks file.
    pub checks_file: ChecksFileHash,
    /// The data.
    pub observations: DataFile,
    /// One entry per check, in the order of the file.
    pub checks: Vec<CheckQuality>,
    /// How many faults of each kind there are.
    pub counts: Vec<FaultCount>,
    /// The first faults of each kind, up to 100.
    pub faults: Vec<DataFault>,
    /// The build's package version.
    pub taktsim_version: String,
}

impl DataQualityDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::DataQualityDocument;
    ///
    /// fn print(document: &DataQualityDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for DataQualityDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &DATA_QUALITY_FORMAT)
            .with("passed", &self.passed)
            .with("score", &self.score)
            .with("wanted", &self.wanted)
            .with("model_hash", &self.model_hash.to_string())
            .with("checks_file", &self.checks_file)
            .with("observations", &self.observations)
            .with("checks", &self.checks)
            .with("counts", &self.counts)
            .with("faults", &self.faults)
            .with("taktsim_version", &self.taktsim_version)
    }
}

impl Record for DataQualityDocument {
    const EXPECTED: &'static str = "a report on data";
    const EXAMPLE: &'static str = "{format: taktsim-data-quality/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("DataQuality");
    const DESCRIPTION: Option<&'static str> = Some(
        "What is wrong with a plant's data for the checks of a checks file, each fault with its place in the file, and how much of the data can be used. Nothing was simulated. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<DataQualityFormat>("format");
        let passed = fields.required("passed");
        let score = fields.required("score");
        let wanted = fields.required("wanted");
        let model_hash = fields.required::<Sha256<ModelHash>>("model_hash");
        let checks_file = fields.required("checks_file");
        let observations = fields.required("observations");
        let checks = fields.required("checks");
        let counts = fields.required("counts");
        let faults = fields.required("faults");
        let taktsim_version = fields.required("taktsim_version");
        fields.describe_key(
            "passed",
            "Whether the `score` of every check is at least its `wanted`: exit 0, otherwise 5. A `silence` or `unchanged` among `faults` can still be a hole: it lowers the score only if a station's states show that it worked on.",
        );
        fields.describe_key("score", "How much of the data can be used, from 0 to 1: the `score` of the check that lacks the most of its `wanted`, or has the least to spare, since a model fitted to one poor signal is a poor model.");
        fields.describe_key(
            "wanted",
            "The `wanted` of that check, so the command passes when `score` is at least this.",
        );
        fields.describe_key(
            "model_hash",
            "The model whose periods and components the checks name.",
        );
        fields.describe_key("checks_file", "The checks file.");
        fields.describe_key("observations", "The data.");
        fields.describe_key("checks", "One entry per check, in the order of the file.");
        fields.describe_key(
            "counts",
            "How many faults of each kind there are; empty if there is none.",
        );
        fields.describe_key("faults", "The faults, by kind and place, those that are certain first: at most 100 of each kind, the first ones.");
        fields.describe_key("taktsim_version", "The version that read the data.");
        format?;
        Some(Self {
            passed: passed?,
            score: score?,
            wanted: wanted?,
            model_hash: model_hash?.0,
            checks_file: checks_file?,
            observations: observations?,
            checks: checks?,
            counts: counts?,
            faults: faults?,
            taktsim_version: taktsim_version?,
        })
    }
}

/// The JSON Schema of a [`DataQualityDocument`].
///
/// ```
/// let schema = taktsim_run::data_quality_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-data-quality/1");
/// ```
#[must_use]
pub fn data_quality_schema() -> Json {
    record_schema::<DataQualityDocument>().with("title", &DATA_QUALITY_FORMAT)
}
