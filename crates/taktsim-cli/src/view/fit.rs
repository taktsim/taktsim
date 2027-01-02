//! How well the line fits measured data, beside the line (ADR-0078): what the page shows of
//! the document of `calibrate` or `compare`. Nothing is judged here: every value, gap and
//! verdict is the document's.

use std::path::Path;

use taktsim_model::{Decode, Encode, Format, Json, Model, SystemHash, decode_str};
use taktsim_run::text::words::without_references;
use taktsim_run::{
    CALIBRATION_FORMAT, COMPARISON_FORMAT, CalibrationDocument, ComparisonDocument, Diagnostic,
    Failure, FailureClass,
};

use super::{Encoded, file_name, focus};

/// The argument that names the document.
const ARGUMENT: &str = "--fit";
/// The documents that it can be, for an error.
const ALLOWED: &str = "what `taktsim calibrate` or `taktsim compare` prints with `--format json`";
/// How to make one.
const EXAMPLE: &str = "taktsim calibrate line.yaml week.csv --checks line.checks.yaml --out line.fitted.yaml --format json > fit.json";
/// A warning about values that the page shows as not told yet, each with why.
const SAID_BY_THE_VALUES: &str = "compare.not_shown_within";
/// What a page needs of no side of a value: one number for each run and each period.
const ONE_BY_ONE: [&str; 3] = ["values", "undefined", "ignored"];

/// A document on how well a line fits, and which line that is.
pub(super) struct Fit {
    /// Its file, for a person.
    name: String,
    system: SystemHash,
    payload: Vec<u8>,
}

impl Fit {
    /// Reads the document that `args` name, if they name one.
    pub(super) fn read(path: Option<&Path>) -> Result<Option<Self>, Failure> {
        path.map(Self::of_file).transpose()
    }

    fn of_file(path: &Path) -> Result<Self, Failure> {
        let text = std::fs::read(path).map_err(|error| {
            let line = said(path, "view.fit_io", &error.to_string())
                .found(error.kind().to_string())
                .allowed("a file that can be read")
                .example(EXAMPLE);
            Failure::new(FailureClass::Io, vec![line])
        })?;
        let text = read_text(text).ok_or_else(|| no_report(path, "bytes that are no text"))?;
        let Some(document) = focus::json(&text) else {
            return Err(no_report(path, "no JSON"));
        };
        let fit = |(system, shown): (SystemHash, Json)| Self {
            name: file_name(path),
            system,
            payload: shown.to_string().into_bytes(),
        };
        match document["format"].as_str() {
            Some(CALIBRATION_FORMAT) => {
                let document: CalibrationDocument = decoded(path, &text)?;
                of_calibration(&document)
                    .map(fit)
                    .ok_or_else(|| not_judged(path, document.reason.as_deref()))
            }
            Some(COMPARISON_FORMAT) => Ok(fit(of_comparison(&decoded(path, &text)?))),
            Some(other) => Err(no_report(path, &format!("`{other}`"))),
            None => Err(no_report(path, "JSON without a `format`")),
        }
    }

    /// Whether the document is about this line, whatever its seeds, orders and dates.
    fn is_of(&self, model: &Model) -> bool {
        self.system == model.system_hash()
    }

    /// That it is about `model`, or the error for a page that shows `shown`.
    pub(super) fn check(&self, model: &Model, shown: &str) -> Result<(), Failure> {
        if self.is_of(model) {
            return Ok(());
        }
        let line = Diagnostic::error(
            "view.fit_of_another_model",
            format!(
                "{} is about another line than {shown}, so its values say nothing of this one",
                self.name
            ),
        )
        .at(ARGUMENT)
        .found(format!("the system hash {}", self.system))
        .allowed(format!(
            "a document about {shown}, {}: show the line as it was compared, with the same `--set`, or after `calibrate` the model that `--out` wrote",
            model.system_hash()
        ))
        .example("taktsim view line.fitted.yaml --fit fit.json");
        Err(Failure::new(FailureClass::Invalid, vec![line]))
    }

    /// What the page hears beside a recording of `model`: the document, or after an edit that
    /// it is about another line.
    pub(super) fn beside(&self, model: &Model) -> Vec<u8> {
        if self.is_of(model) {
            self.payload.clone()
        } else {
            let other = Json::object([]).with("other_line", &true);
            other.to_string().into_bytes()
        }
    }
}

/// The text of a file that a shell wrote: as UTF-8, or as Windows PowerShell writes what a
/// program prints, which is UTF-16.
fn read_text(bytes: Vec<u8>) -> Option<String> {
    if let Some(wide) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, []) = wide.as_chunks() else {
            return None;
        };
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        return String::from_utf16(&units).ok();
    }
    let text = String::from_utf8(bytes).ok()?;
    Some(text.trim_start_matches('\u{feff}').to_owned())
}

fn said(path: &Path, type_name: &str, what: &str) -> Diagnostic {
    let mut line = Diagnostic::error(type_name, format!("{}: {what}", path.display())).at(ARGUMENT);
    line.file = Some(path.display().to_string());
    line
}

fn no_report(path: &Path, found: &str) -> Failure {
    let what = "it does not say how well a model fits measured data";
    let line = said(path, "view.fit_format", what)
        .found(found)
        .allowed(ALLOWED)
        .example(EXAMPLE);
    Failure::new(FailureClass::Invalid, vec![line])
}

fn not_judged(path: &Path, reason: Option<&str>) -> Failure {
    let what = "`calibrate` ended before it judged a model, so there is nothing to show";
    let line = said(path, "view.fit_not_judged", what)
        .found(reason.unwrap_or("no comparison"))
        .allowed("a calibration with the verdict of a fitted model, also a rejected one")
        .example(EXAMPLE);
    Failure::new(FailureClass::Invalid, vec![line])
}

/// The whole document, or the first thing in it that is not as its format has it.
fn decoded<T: Decode>(path: &Path, text: &str) -> Result<T, Failure> {
    decode_str(text, Format::Json).map_err(|errors| {
        let first = Diagnostic::from(errors.first());
        let at = first
            .path
            .map_or_else(String::new, |path| format!("{path}: "));
        let found = format!("{at}{}", first.message);
        no_report(path, &found)
    })
}

/// Of a calibration the verdict, and the fitted model against both parts of the periods, those
/// held out first, and which values stopped at their limit; `None` if nothing was judged.
fn of_calibration(document: &CalibrationDocument) -> Option<(SystemHash, Json)> {
    let parts = [&document.held_out_periods, &document.fitted_periods];
    let judged: Vec<&ComparisonDocument> = parts.into_iter().flatten().collect();
    let system = judged.first()?.compared.provenance.system_hash;
    let parts = judged.into_iter().map(part);
    let stopped = document.stopped_at_limit().into_iter();
    let paths: Vec<String> = stopped
        .flat_map(|value| value.places.iter().map(|place| place.path.clone()))
        .collect();
    let shown = report(&document.taktsim_version, parts.collect())
        .with("verdict", &document.verdict)
        .with_optional("reason", document.reason.as_ref())
        .with("doubts", &count(document.data.perhaps_wrong.len()))
        .with_optional("at_limit", (!paths.is_empty()).then_some(&paths));
    Some((system, shown))
}

fn of_comparison(document: &ComparisonDocument) -> (SystemHash, Json) {
    let shown = report(&document.taktsim_version, vec![part(document)]);
    (document.compared.provenance.system_hash, shown)
}

/// The parts, and the version that judged them if it is another one.
fn report(version: &str, parts: Vec<Json>) -> Json {
    let other = (version != env!("CARGO_PKG_VERSION")).then(|| version.to_owned());
    Json::object([])
        .with("parts", &Encoded(Json::Array(parts)))
        .with_optional("made_with", other.as_ref())
}

/// The comparison with some periods, and which these are: each value as the document has it, without its numbers for
/// single runs, periods and shifts, and what the comparison warns of.
fn part(document: &ComparisonDocument) -> Json {
    let of_fit = document.fit_periods.as_ref();
    let which = match of_fit.map(|periods| periods.judged.as_str()) {
        Some(known @ ("held_out" | "fitted")) => known,
        Some(_) | None => "compared",
    };
    let checks = document.checks.iter().map(|check| {
        let Json::Object(mut check) = check.encode() else {
            return Json::Null;
        };
        check.remove("per_shift");
        for side in ["simulated", "measured"] {
            if let Some(Json::Object(side)) = check.get_mut(side) {
                side.retain(|key, _| !ONE_BY_ONE.contains(&key.as_str()));
            }
        }
        Json::Object(check)
    });
    let warnings = document
        .warnings
        .iter()
        .filter(|warning| warning.type_name != SAID_BY_THE_VALUES);
    let notes = warnings.map(|warning| {
        let of = warning.check.as_ref().map(|check| check.metric.clone());
        Json::object([])
            .with("message", &without_references(&warning.message))
            .with_optional("metric", of.as_ref())
    });
    let (checks, notes) = (checks.collect(), notes.collect());
    // When the first one starts, and when the last one starts and ends.
    let first = document.periods.first().map(|period| &period.from);
    let last = document.periods.last();
    let last = last.map(|period| vec![period.from.clone(), period.to.clone()]);
    Json::object([])
        .with("which", &which)
        .with("periods", &count(document.periods.len()))
        .with_optional("first", first)
        .with_optional("last", last.as_ref())
        .with(
            "shifts",
            &document.periods.iter().any(|period| period.shift.is_some()),
        )
        .with("runs", &document.compared.replications)
        .with("checks", &Encoded(Json::Array(checks)))
        .with("notes", &Encoded(Json::Array(notes)))
}

fn count(all: usize) -> u64 {
    u64::try_from(all).unwrap_or(u64::MAX)
}
