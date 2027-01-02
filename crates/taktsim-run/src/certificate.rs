//! The certificate of a fitted model, `taktsim-certificate/1` (ADR-0073 §6): a file beside the
//! model that says how it was fitted and judged, what `run` reads in it, and whether a value
//! has drifted since the fit before.

use std::fs::{self, File};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use taktsim_components::{Domain, Registry};
use taktsim_core::{ENGINE_NAME, ENGINE_VERSION};
use taktsim_model::{
    Encode, Fields, Format, Json, Model, Override, Record, decode_str, record_schema,
};
use taktsim_trace::{RECORD_FORMAT, TraceMessage};
use taktsim_units::instant::Date;

use crate::ModelSource;
use crate::calibration_document::{CalibratedValue, CalibrationDocument, CalibrationPeriods};
use crate::comparison::{RowEntry, ThresholdEntry, record};
use crate::diagnostic::Diagnostic;
use crate::result::format_word;
use crate::vocabulary::MetricUnit;

/// The format of a [`Certificate`].
///
/// ```
/// assert_eq!(taktsim_run::CERTIFICATE_FORMAT, "taktsim-certificate/1");
/// ```
pub const CERTIFICATE_FORMAT: &str = "taktsim-certificate/1";

format_word!(CertificateFormat, CERTIFICATE_FORMAT);

/// A value that is further apart between two fits than this has drifted, if the checks file does
/// not say otherwise (ADR-0073 §6).
pub(crate) const DRIFT: f64 = 0.1;

/// No certificate is larger: one of a hundred values and a thousand checks has 300 kB.
const MOST_BYTES: u64 = 16 * 1024 * 1024;

/// The verdicts a certificate can have.
const VERDICTS: [&str; 2] = ["calibrated", "partially_calibrated"];

record! {
    /// What a model's results depend on beside the model: the versions in a run's id.
    ///
    /// ```
    /// use taktsim_run::CertifiedVersions;
    ///
    /// fn same(a: &CertifiedVersions, b: &CertifiedVersions) -> bool { a == b }
    /// ```
    pub struct CertifiedVersions ("the versions of a fit", "{engine: taktsim-core, engine_version: 0.6.0, package: taktsim-components, package_version: 0.6.0, record_format: taktsim-trace-record/1, message_format: taktsim-components-message/1}") {
        req engine: String => "The engine.",
        req engine_version: String => "Its version.",
        req package: String => "The package of components.",
        req package_version: String => "Its version.",
        req record_format: String => "The format of its trace records.",
        req message_format: String => "The format of its messages.",
    }
}

impl CertifiedVersions {
    fn here<D: Domain>() -> Self {
        Self {
            engine: ENGINE_NAME.to_owned(),
            engine_version: ENGINE_VERSION.to_owned(),
            package: D::PACKAGE.to_owned(),
            package_version: D::PACKAGE_VERSION.to_owned(),
            record_format: RECORD_FORMAT.to_owned(),
            message_format: <D::Message as TraceMessage>::FORMAT.to_owned(),
        }
    }
}

record! {
    /// How far the fitted model is from one value of the periods held out.
    ///
    /// ```
    /// use taktsim_run::CertifiedCheck;
    ///
    /// fn is_shown(check: &CertifiedCheck) -> bool { check.verdict == "agrees" }
    /// ```
    pub struct CertifiedCheck ("a check of the periods held out", "{metric: throughput(sink), row: {}, unit: parts/s, gap: 0.0002, threshold: {relative: 0.03}, verdict: agrees}") {
        req metric: String => "The metric.",
        req row: RowEntry => "Which row of it.",
        req unit: MetricUnit => "The unit of `gap`.",
        opt gap: Option<f64> => "Simulated minus measured.",
        req threshold: ThresholdEntry => "How large a gap may be.",
        req verdict: String => "As in `compare`.",
    }
}

/// How a model was fitted and judged, in a file beside it (ADR-0073 §6).
///
/// ```
/// use taktsim_run::Certificate;
///
/// fn is_shown_to_match(certificate: &Certificate) -> bool { certificate.verdict == "calibrated" }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Certificate {
    /// `calibrated` or `partially_calibrated`.
    pub verdict: String,
    /// Why it is not `calibrated`.
    pub reason: Option<String>,
    /// The day of the fit.
    pub date: String,
    /// The hash of the fitted model's system.
    pub system_hash: String,
    /// The versions it was made with.
    pub versions: CertifiedVersions,
    /// The SHA-256 of the file of observations.
    pub observations: String,
    /// The SHA-256 of the checks file.
    pub checks_file: String,
    /// How many periods were fitted and how many held out.
    pub periods: CalibrationPeriods,
    /// The fitted values.
    pub values: Vec<CalibratedValue>,
    /// The gaps to the periods held out.
    pub checks: Vec<CertifiedCheck>,
    /// The stored experiment that judged the model.
    pub experiment: String,
}

impl Certificate {
    /// The certificate of a fit, on `date` (`YYYY-MM-DD`); `None` for a model that was not
    /// judged or was rejected.
    pub(crate) fn of<D: Domain>(document: &CalibrationDocument, date: &str) -> Option<Self> {
        let judged = document.held_out_periods.as_ref()?;
        if !document.passed() {
            return None;
        }
        let checks = judged.checks.iter().map(|entry| CertifiedCheck {
            metric: entry.metric.clone(),
            row: entry.row.clone(),
            unit: entry.unit.clone(),
            gap: entry.gap.as_ref().map(|gap| gap.value),
            threshold: entry.threshold.clone(),
            verdict: entry.verdict.clone(),
        });
        Some(Self {
            verdict: document.verdict.clone(),
            reason: document.reason.clone(),
            date: date.to_owned(),
            system_hash: document.inputs.fitted_system_hash.clone()?,
            versions: CertifiedVersions::here::<D>(),
            observations: document.inputs.observations.clone(),
            checks_file: document.inputs.checks_file.clone(),
            periods: document.periods.clone(),
            values: document.values.clone(),
            checks: checks.collect(),
            experiment: document.experiment.clone()?,
        })
    }

    /// The certificate as written: keys sorted, `\n` line ends.
    ///
    /// ```
    /// fn print(certificate: &taktsim_run::Certificate) -> String { certificate.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }

    /// The certificate beside the model at `model`: `None` if there is none.
    ///
    /// # Errors
    ///
    /// A warning that names the file, if it cannot be read or is no certificate.
    pub(crate) fn beside(model: &Path) -> Result<Option<Self>, Box<Diagnostic>> {
        let file = certificate_file(model);
        let unreadable = |why: String| {
            let mut line = Diagnostic::warning(
                "run.certificate_unreadable",
                format!(
                    "the model's certificate cannot be read, so nothing is known of how it was fitted: {why}"
                ),
            );
            line.file = Some(file.display().to_string());
            Box::new(line)
        };
        let text = match text_of(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(unreadable(error.to_string())),
        };
        let read: Self = decode_str(&text, Format::Json).map_err(|errors| {
            // It repeats what it found, which may hold what moves a terminal.
            let first = errors.iter().next().map(ToString::to_string);
            unreadable(
                first
                    .unwrap_or_default()
                    .replace(char::is_control, "\u{fffd}"),
            )
        })?;
        match read.fault() {
            Some(fault) => Err(unreadable(fault.to_owned())),
            None => Ok(Some(read)),
        }
    }

    /// What is wrong with the words that `run` prints from it. Who shares a model shares its
    /// certificate, so they are only what `calibrate` writes.
    fn fault(&self) -> Option<&'static str> {
        let version = &self.versions.package_version;
        let plain = |c: char| c.is_ascii_alphanumeric() || ".-+".contains(c);
        if !VERDICTS.contains(&self.verdict.as_str()) {
            Some("its `verdict` is neither `calibrated` nor `partially_calibrated`")
        } else if Date::parse(&self.date).is_none() {
            Some("its `date` is no day such as 2027-01-02")
        } else if !version.chars().all(plain) {
            Some("its `versions.package_version` is no version such as 0.6.0")
        } else {
            None
        }
    }
}

/// The text of the file, if it is one: a run is not to wait for a pipe, nor to read for ever.
fn text_of(file: &Path) -> std::io::Result<String> {
    let too = |why: &str| std::io::Error::new(ErrorKind::InvalidData, why);
    if !fs::metadata(file)?.is_file() {
        return Err(too("it is no file"));
    }
    let mut text = String::new();
    File::open(file)?
        .take(MOST_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MOST_BYTES {
        return Err(too("it is larger than any certificate"));
    }
    Ok(text)
}

impl Encode for Certificate {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &CERTIFICATE_FORMAT)
            .with("verdict", &self.verdict)
            .with_optional("reason", self.reason.as_ref())
            .with("date", &self.date)
            .with("system_hash", &self.system_hash)
            .with("versions", &self.versions)
            .with("observations", &self.observations)
            .with("checks_file", &self.checks_file)
            .with("periods", &self.periods)
            .with("values", &self.values)
            .with("checks", &self.checks)
            .with("experiment", &self.experiment)
    }
}

impl Record for Certificate {
    const EXPECTED: &'static str = "a certificate";
    const EXAMPLE: &'static str = "{format: taktsim-certificate/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("Certificate");
    const DESCRIPTION: Option<&'static str> = Some(
        "How a model was fitted to measured data and judged by data kept back, in a file beside it: `line.certificate.json` for `line.yaml`. `taktsim calibrate` writes it and `taktsim run` reads it. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<CertificateFormat>("format");
        let verdict = fields.required("verdict");
        let reason = fields.optional("reason");
        let date = fields.required("date");
        let system_hash = fields.required("system_hash");
        let versions = fields.required("versions");
        let observations = fields.required("observations");
        let checks_file = fields.required("checks_file");
        let periods = fields.required("periods");
        let values = fields.required("values");
        let checks = fields.required("checks");
        let experiment = fields.required("experiment");
        for (key, words) in DESCRIBED {
            fields.describe_key(key, words);
        }
        format?;
        Some(Self {
            verdict: verdict?,
            reason: reason?,
            date: date?,
            system_hash: system_hash?,
            versions: versions?,
            observations: observations?,
            checks_file: checks_file?,
            periods: periods?,
            values: values?,
            checks: checks?,
            experiment: experiment?,
        })
    }
}

const DESCRIBED: [(&str, &str); 11] = [
    (
        "verdict",
        "`calibrated`: on every value the model was shown to match the data, those held out too. `partially_calibrated`: nothing in the data contradicted it, for the `reason`; it can still be off. A rejected model has no certificate.",
    ),
    (
        "reason",
        "Why it is not `calibrated`, as in the calibration.",
    ),
    (
        "date",
        "The day of the fit, in UTC. It alone differs between two fits of the same files.",
    ),
    (
        "system_hash",
        "Of the fitted model. If the model has another one, it was changed after the fit, and the certificate no longer holds.",
    ),
    (
        "versions",
        "What it was made with. With any other version the same model can give other results, and the certificate no longer holds.",
    ),
    ("observations", "The SHA-256 of the file of observations."),
    ("checks_file", "The SHA-256 of the checks file."),
    (
        "periods",
        "How many periods were fitted and how many judged the result.",
    ),
    (
        "values",
        "The fitted values with their intervals, as in the calibration.",
    ),
    (
        "checks",
        "How far the fitted model is from each value of the periods held out.",
    ),
    ("experiment", "The stored experiment that judged the model."),
];

/// The JSON Schema of a [`Certificate`].
///
/// ```
/// let schema = taktsim_run::certificate_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-certificate/1");
/// ```
#[must_use]
pub fn certificate_schema() -> Json {
    record_schema::<Certificate>().with("title", &CERTIFICATE_FORMAT)
}

/// Where the certificate of a model file is: beside it.
///
/// ```
/// use std::path::Path;
///
/// let file = taktsim_run::certificate_file(Path::new("line.fitted.yaml"));
/// assert_eq!(file, Path::new("line.fitted.certificate.json"));
/// ```
#[must_use]
pub fn certificate_file(model: &Path) -> PathBuf {
    model.with_extension("certificate.json")
}

/// What a run of `source` with `overrides` can say of how the model was fitted (ADR-0073 §6):
/// the progress line `run.certificate` with its verdict, or `run.no_certificate`; the
/// warning `run.certificate_stale` if the model or the program is another one; or
/// `run.certificate_unreadable`. Nothing for a model that is no file or does not load.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, certificate_says};
///
/// let registry = taktsim_components::standard()?;
/// let text = ModelSource::Text("format: \"1.0\"", Format::Yaml);
/// assert_eq!(certificate_says(&registry, text, &[]), None);
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
#[must_use]
pub fn certificate_says<D: Domain>(
    registry: &Registry<D>,
    source: ModelSource<'_>,
    overrides: &[Override],
) -> Option<Diagnostic> {
    let ModelSource::Path(path) = source else {
        return None;
    };
    let certificate = match Certificate::beside(path) {
        Ok(Some(certificate)) => certificate,
        Ok(None) => {
            return Some(Diagnostic::progress(
                "run.no_certificate",
                "the model has no certificate: nothing says that it was fitted to measured data",
            ));
        }
        Err(line) => return Some(*line),
    };
    let model = source.load(registry, &[]).ok()?;
    let changed = match overrides {
        [] => false,
        _ => source.load(registry, overrides).ok()?.system_hash() != model.system_hash(),
    };
    Some(said(
        &certificate,
        &model,
        &CertifiedVersions::here::<D>(),
        changed,
        &certificate_file(path),
    ))
}

fn said(
    certificate: &Certificate,
    model: &Model,
    here: &CertifiedVersions,
    changed: bool,
    file: &Path,
) -> Diagnostic {
    let date = &certificate.date;
    let stale = |why: String| {
        let mut line = Diagnostic::warning(
            "run.certificate_stale",
            format!(
                "the model's certificate of {date} no longer holds: {why}; `taktsim calibrate` makes a new one"
            ),
        );
        line.file = Some(file.display().to_string());
        line
    };
    if certificate.system_hash != model.system_hash().to_string() {
        return stale(
            "this is not the model that was fitted: it was changed since, or is another one"
                .to_owned(),
        );
    }
    if &certificate.versions != here {
        return stale(format!(
            "it was fitted with taktsim {}, and this is {}",
            certificate.versions.package_version, here.package_version
        ));
    }
    let words = if certificate.verdict == "calibrated" {
        "calibrated: it matches measured data that it was not fitted to"
    } else {
        "partially calibrated: nothing in the data kept back to check it speaks against it, but that does not prove it right"
    };
    let set = if changed {
        ". That holds for the file: `--set` changed the model that ran"
    } else {
        ""
    };
    Diagnostic::progress(
        "run.certificate",
        format!("the model is {words} (fitted on {date}){set}"),
    )
}

/// The values that `now` has more than `drift` apart from the fit that made the model it
/// started from: a warning each.
pub(crate) fn drifted(
    before: &Certificate,
    model: &Model,
    now: &[CalibratedValue],
    drift: f64,
) -> Vec<Diagnostic> {
    // The values in the certificate are those in the model only if nobody changed it since.
    if before.system_hash != model.system_hash().to_string() {
        return Vec::new();
    }
    now.iter()
        .filter_map(|value| {
            let paths = |value: &CalibratedValue| {
                value.places.iter().map(|place| place.path.clone()).collect::<Vec<_>>()
            };
            let was = before.values.iter().find(|was| paths(was) == paths(value))?;
            // Both as shares of the value in the model, which the fit before made.
            let (from, to) = ends(was)?;
            let (from, to) = (from / was.factor, to / was.factor);
            let (now_from, now_to) = ends(value)?;
            let apart = (now_from / to).max(from / now_to);
            (apart > 1.0 + drift).then(|| {
                let place = value.places.first();
                let size = place.and_then(|place| place.size.as_ref());
                let change = size.map_or_else(
                    || format!("{:.2} times as much", value.factor),
                    |size| format!("{} then and {} now", size.before, size.after),
                );
                let path = place.map_or("", |place| place.path.as_str());
                Diagnostic::warning(
                    "calibrate.drifted",
                    format!(
                        "the value of `{path}` has drifted since the fit of {}: {change}, and even the intervals of both are more than {:.0} % apart, so the plant may have changed",
                        before.date,
                        drift * 100.0
                    ),
                )
                .at(path)
            })
        })
        .collect()
}

/// The ends of the interval of a value that the data tell. At a limit of `within` the search
/// stopped, and the truth may lie anywhere beyond: that end is open.
fn ends(value: &CalibratedValue) -> Option<(f64, f64)> {
    let ([from, to], [least, most]) = (value.interval.as_deref()?, value.within.as_slice()) else {
        return None;
    };
    (value.told == Some(true)).then(|| {
        let open = value.reaches_limit;
        (
            if open && from <= least { 0.0 } else { *from },
            if open && to >= most {
                f64::INFINITY
            } else {
                *to
            },
        )
    })
}
