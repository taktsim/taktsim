//! The values of a model that a fit changes (ADR-0073): with other factors as overrides, as
//! the document states them, and in the text of the model's file.

use taktsim_calibrate::{Bounds, CalibrateError};
use taktsim_components::{Domain, FitNumber, FitPart, FitShape, FitStep, Registry};
use taktsim_model::{Format, Json, Loader, Location, Model, Node, Value, parse};
use taktsim_stats::{ShapeEstimate, gamma_cv, lognormal_sigma, weibull_shape};
use taktsim_units::SimDuration;

use crate::calibration_document::{FittedPlaceEntry, FittedSize};
use crate::diagnostic::Diagnostic;
use crate::fit::{Fit, Fitted, FittedPlace};
use crate::text::count;

/// The fewest lengths of stops that give a shape: with ten, `sigma` is known to within half of
/// it at best.
const FEWEST_LENGTHS: usize = 10;

/// The two-sided 95 % point of the normal distribution.
const Z: f64 = 1.959_963_984_540_054;

/// The shape of a stop's duration, read from the lengths of its stops.
pub(crate) struct Shape {
    pub(crate) factor: f64,
    /// The 95 % interval of the factor.
    pub(crate) interval: (f64, f64),
    pub(crate) count: u32,
}

/// The shape that `value` names, from the lengths of the stops.
pub(crate) fn shape_of(value: &Fitted, lengths: &[f64]) -> Result<Shape, Box<Diagnostic>> {
    // `fit::resolve` lets a shape stand alone in its entry.
    let place = value.places.first();
    let of = place.and_then(|place| {
        let (shape, _) = place.value.shape?;
        let part = place.value.parts.first()?;
        Some((place, shape, size(part.number)))
    });
    // A stop shorter than the plant's clock ticks says nothing of the shape.
    let lengths: Vec<f64> = lengths.iter().copied().filter(|&x| x > 0.0).collect();
    let found: Option<ShapeEstimate> =
        of.filter(|_| lengths.len() >= FEWEST_LENGTHS)
            .and_then(|(_, shape, _)| match shape {
                FitShape::LogNormal => lognormal_sigma(&lengths),
                FitShape::Gamma => gamma_cv(&lengths),
                FitShape::Weibull => weibull_shape(&lengths),
            });
    let (Some((_, _, before)), Some(found)) = (of, found) else {
        let path = place.map_or("", |place| place.path.as_str());
        return Err(Box::new(Diagnostic::error(
            "calibrate.too_few_stops",
            format!(
                "{path} is read from the lengths of the stops, and the fitted periods have {}; at least {FEWEST_LENGTHS} of different length are needed",
                if lengths.len() < FEWEST_LENGTHS {
                    format!("only {}", count(lengths.len(), "stop", "stops"))
                } else {
                    format!("{} stops of one length", lengths.len())
                }
            ),
        )
        .at("fit.values")
        .found(count(lengths.len(), "stop", "stops"))
        .allowed(format!("at least {FEWEST_LENGTHS} stops, not all of one length"))
        .example("fit more periods, or leave this entry out")));
    };
    let (least, most) = value.within;
    let factor = found.value() / before;
    let wide = libm::exp(Z * found.log_error());
    Ok(Shape {
        factor: factor.clamp(least, most),
        interval: (
            (factor / wide).clamp(least, most),
            (factor * wide).clamp(least, most),
        ),
        count: u32::try_from(lengths.len()).unwrap_or(u32::MAX),
    })
}

/// What a fit changes, by the entries of `fit.values`.
pub(crate) struct Changes {
    values: Vec<Fitted>,
}

/// A place with another value.
struct Changed<'a> {
    place: &'a FittedPlace,
    value: Json,
}

impl Changes {
    pub(crate) fn of(fit: &Fit) -> Self {
        Self {
            values: fit.values.clone(),
        }
    }

    /// The limits of the factor of entry `i`: those of the checks file, and no share above 100 %.
    pub(crate) fn bounds(&self, i: usize) -> Result<Bounds, CalibrateError> {
        let (least, most) = self.values[i].within;
        let parts = self.values[i].places.iter().flat_map(|p| &p.value.parts);
        let most = parts.fold(most, |most, part| match part.number {
            FitNumber::Share(share) => most.min(100.0 / share.as_percent()),
            FitNumber::Time(_) | FitNumber::Count(_) | FitNumber::Plain(_) => most,
        });
        // Of several numbers the smallest: what moves it by one moves the others too.
        let counts = self.values[i].places.iter().flat_map(|p| &p.value.parts);
        let fewest = counts
            .filter_map(|part| match part.number {
                FitNumber::Count(count) => Some(count),
                FitNumber::Time(_) | FitNumber::Share(_) | FitNumber::Plain(_) => None,
            })
            .min();
        let fewest = fewest.map_or(0, |count| u32::try_from(count).unwrap_or(u32::MAX));
        Ok(Bounds::new(least, most)?.of_whole(fewest))
    }

    /// The overrides that multiply each entry by its factor, `rounded` to four significant
    /// digits for the model that is judged and written.
    pub(crate) fn overrides(&self, factors: &[f64], rounded: bool) -> Vec<String> {
        self.changed(factors, rounded)
            .iter()
            .map(|one| format!("{}={}", one.place.path, text(&one.value)))
            .collect()
    }

    /// Each place with its new value, a shape inside the duration that changes too: one
    /// override cannot set what another sets a part of.
    fn changed(&self, factors: &[f64], rounded: bool) -> Vec<Changed<'_>> {
        let mut changed: Vec<Changed<'_>> = Vec::new();
        let mut shapes: Vec<Changed<'_>> = Vec::new();
        for (value, &factor) in self.values.iter().zip(factors) {
            for place in &value.places {
                let one = Changed {
                    place,
                    value: scaled(place, factor, rounded),
                };
                if value.lengths.is_some() {
                    shapes.push(one);
                } else {
                    changed.push(one);
                }
            }
        }
        for shape in shapes {
            let keys = &shape.place.value.path;
            let whole = changed.iter_mut().find(|other| {
                other.place.component == shape.place.component
                    && keys
                        .split_last()
                        .is_some_and(|(_, of)| of == other.place.value.path)
            });
            match (whole, keys.last()) {
                (Some(whole), Some(key)) => {
                    let value = std::mem::replace(&mut whole.value, Json::Null);
                    whole.value = value.with(key, &shape.value);
                }
                _ => changed.push(shape),
            }
        }
        changed
    }

    /// How the document states entry `i`.
    pub(crate) fn places(
        &self,
        i: usize,
        factors: &[f64],
        interval: Option<(f64, f64)>,
    ) -> Vec<FittedPlaceEntry> {
        let factor = factors[i];
        let changed = self.changed(factors, true);
        let entry = |place: &FittedPlace| {
            let main = main_part(&place.value.parts);
            let at = |factor: f64, part: &FitPart| times(part.number, factor, true);
            let whole = changed.iter().find(|one| one.place.path == place.path);
            let after = whole.map_or_else(|| scaled(place, factor, true), |one| one.value.clone());
            FittedPlaceEntry {
                path: place.path.clone(),
                before: text(&place.value.from),
                after: text(&after),
                size: main.map(|part| FittedSize {
                    before: part.number.to_string(),
                    after: text(&at(factor, part)),
                    from: interval.map(|(from, _)| text(&at(from, part))),
                    to: interval.map(|(_, to)| text(&at(to, part))),
                }),
            }
        };
        self.values[i].places.iter().map(entry).collect()
    }
}

/// The number that says how large a value is: its only one, or a distribution's mean.
fn main_part(parts: &[FitPart]) -> Option<&FitPart> {
    match parts {
        [only] => Some(only),
        several => several.iter().find(|part| {
            matches!(part.path.last(), Some(FitStep::Key(key)) if key == "mean")
                && several
                    .iter()
                    .filter(|p| p.path.last() == part.path.last())
                    .count()
                    == 1
        }),
    }
}

/// A value as `--set` takes it.
fn text(value: &Json) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

const fn size(number: FitNumber) -> f64 {
    match number {
        FitNumber::Plain(number) => number,
        #[allow(clippy::cast_precision_loss)] // Counts of cycles, far below 2^53.
        FitNumber::Count(count) => count as f64,
        FitNumber::Time(_) | FitNumber::Share(_) => 1.0,
    }
}

/// `value` to four significant digits.
fn four_digits(value: f64) -> f64 {
    format!("{value:.3e}").parse().unwrap_or(value)
}

/// `number`, `factor` times as large.
fn times(number: FitNumber, factor: f64, rounded: bool) -> Json {
    let round = |value: f64| if rounded { four_digits(value) } else { value };
    match number {
        FitNumber::Time(time) => Json::from(time_times(time, factor, rounded)),
        FitNumber::Count(count) => {
            #[allow(clippy::cast_precision_loss)] // Counts of cycles, far below 2^53.
            let value = libm::round(round(count as f64 * factor)).max(1.0);
            #[allow(clippy::cast_possible_truncation)] // Whole, and far below 2^53.
            Json::Integer(value as i128)
        }
        FitNumber::Share(share) => {
            let percent = round(share.as_percent() * factor).min(100.0);
            Json::from(format!("{percent}%"))
        }
        FitNumber::Plain(number) => Json::Float(round(number * factor)),
    }
}

/// A time, in seconds below ten minutes, in minutes below ten hours and otherwise in hours, so
/// that four digits read well.
fn time_times(time: SimDuration, factor: f64, rounded: bool) -> String {
    if time == SimDuration::ZERO {
        return time.to_string();
    }
    let seconds = time.as_secs_f64() * factor;
    let (size, unit) = if seconds < 600.0 {
        (1.0, "s")
    } else if seconds < 36_000.0 {
        (60.0, "min")
    } else {
        (3_600.0, "h")
    };
    let text = format!("{}{unit}", four_digits(seconds / size));
    // Below a microsecond the digits can be finer than a model's time is.
    let is_a_time = |text: &str| {
        text.parse::<SimDuration>()
            .is_ok_and(|t| t > SimDuration::ZERO)
    };
    if rounded && is_a_time(&text) {
        return text;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )] // A positive number of nanoseconds; the cast stops at the largest.
    let nanos = libm::round(time.as_nanos() as f64 * factor).max(1.0) as u64;
    SimDuration::from_nanos(nanos).to_string()
}

/// The value at `place` with its numbers `factor` times as large.
fn scaled(place: &FittedPlace, factor: f64, rounded: bool) -> Json {
    let mut value = place.value.from.clone();
    for part in &place.value.parts {
        if let Some(number) = inside(&mut value, &part.path) {
            *number = times(part.number, factor, rounded);
        }
    }
    value
}

fn inside<'a>(value: &'a mut Json, path: &[FitStep]) -> Option<&'a mut Json> {
    let mut at = value;
    for step in path {
        at = match (at, step) {
            (Json::Object(entries), FitStep::Key(key)) => entries.get_mut(key)?,
            (Json::Array(items), FitStep::Index(i)) => items.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(at)
}

/// The text of a fitted model.
pub(crate) struct FittedText {
    pub(crate) text: String,
    /// Why it is not the text that was given with other numbers, but the whole model anew.
    pub(crate) anew: Option<&'static str>,
}

/// The fitted model as a file.
pub(crate) struct FittedModel<'a> {
    /// The text that was given, if it could be read.
    pub(crate) given: Option<(&'a str, Format)>,
    /// The file it is for, whose name says the format.
    pub(crate) out: Option<&'a std::path::Path>,
    pub(crate) changes: &'a Changes,
    pub(crate) factors: &'a [f64],
    /// The model that was judged, which the file has to be.
    pub(crate) judged: &'a Model,
}

impl FittedModel<'_> {
    /// The text that was given with only the fitted numbers replaced; or the whole model, in
    /// one file, where that is not the same model: with an include, or in another format.
    pub(crate) fn text<D: Domain>(&self, registry: &Registry<D>) -> FittedText {
        let wanted = self.out.and_then(Format::from_path);
        let same_format = |format: &Format| wanted.is_none_or(|wanted| wanted == *format);
        let given = self.given.filter(|(_, format)| same_format(format));
        if let Some((text, format)) = given
            && let Some(edited) = self.edited(text, format)
        {
            let loaded = Loader::new(registry.catalog()).load_str(&edited, format);
            if loaded.is_ok_and(|model| model.hash() == self.judged.hash()) {
                return FittedText {
                    text: edited,
                    anew: None,
                };
            }
        }
        let whole = self.judged.canonical_json();
        let mut text = parse(whole, Format::Json)
            .map_or_else(|_| whole.to_owned(), |node| node.to_json().to_pretty());
        text.push('\n');
        FittedText {
            text,
            anew: Some(if given.is_some() {
                "the one given is in several files"
            } else {
                "the new file has another format"
            }),
        }
    }

    /// `text` with other numbers, if each of them stands in it.
    fn edited(&self, text: &str, format: Format) -> Option<String> {
        let root = parse(text, format).ok()?;
        let lines = Lines::of(text);
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for (value, &factor) in self.changes.values.iter().zip(self.factors) {
            for place in &value.places {
                let mut node = component(&root, &place.component)?;
                for key in &place.value.path {
                    node = entry(node, key)?;
                }
                for part in &place.value.parts {
                    let mut number = node;
                    for step in &part.path {
                        number = match step {
                            FitStep::Key(key) => entry(number, key)?,
                            FitStep::Index(i) => {
                                let Value::List(items) = number.value() else {
                                    return None;
                                };
                                items.get(*i)?
                            }
                        };
                    }
                    let (from, to) = (lines.offset(number.start())?, lines.offset(number.end())?);
                    let quoted = text.get(from..to)?.starts_with(['"', '\'']);
                    let new = times(part.number, factor, true);
                    let new = match new.as_str() {
                        Some(plain) if !quoted && format == Format::Yaml => plain.to_owned(),
                        _ => new.to_string(),
                    };
                    edits.push((from, to, new));
                }
            }
        }
        // From the end, so that no edit moves the next. An anchor used twice is one edit.
        edits.sort_unstable();
        edits.dedup();
        let mut text = text.to_owned();
        for (from, to, new) in edits.iter().rev() {
            text.replace_range(*from..*to, new);
        }
        Some(text)
    }
}

/// The component `id` in the tree of a model file.
fn component<'a>(root: &'a Node, id: &str) -> Option<&'a Node> {
    let Value::List(components) = entry(root, "components")?.value() else {
        return None;
    };
    components
        .iter()
        .find(|component| is(component, "id", |found| found.eq_ignore_ascii_case(id)))
}

/// Whether `node` has `key` with a text like this.
fn is(node: &Node, key: &str, like: impl Fn(&str) -> bool) -> bool {
    let value = entry(node, key).map(Node::value);
    matches!(value, Some(Value::Str(found)) if like(found))
}

/// The entry of a mapping, or in a list of stops the one of this name.
fn entry<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    match node.value() {
        Value::Map(entries) => entries
            .iter()
            .find(|entry| entry.key() == key)
            .map(taktsim_model::Entry::value),
        Value::List(items) => items
            .iter()
            .find(|item| is(item, "stop", |found| found == key)),
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => None,
    }
}

/// Where the lines of a text begin.
struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn of(text: &'a str) -> Self {
        let after = text.match_indices('\n').map(|(at, _)| at + 1);
        Self {
            text,
            starts: std::iter::once(0).chain(after).collect(),
        }
    }

    /// The byte at `location`, whose column counts characters.
    fn offset(&self, location: Location) -> Option<usize> {
        let start = *self.starts.get(location.line().checked_sub(1)?)?;
        let before = location.column().checked_sub(1)?;
        let line = self.text.get(start..)?;
        let bytes: usize = line.chars().take(before).map(char::len_utf8).sum();
        Some(start + bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column counts characters, and some of them have three bytes.
    #[test]
    fn a_number_is_found_behind_any_letters() {
        let text = "{\"first\": 1,\n \"Säge 鋸\": 2, \"b\": \"60s\"}";
        let root = parse(text, Format::Json).unwrap();
        let number = entry(&root, "b").unwrap();
        let lines = Lines::of(text);
        let (from, to) = (lines.offset(number.start()), lines.offset(number.end()));
        assert_eq!(&text[from.unwrap()..to.unwrap()], "\"60s\"");
    }
}
