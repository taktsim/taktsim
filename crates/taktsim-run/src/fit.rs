//! The key `fit` of a checks file (ADR-0073 §1): which values of the model `calibrate` may
//! change, how far, and how many periods it keeps back to judge the result.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use taktsim_components::{CalendarShifts, Domain, FitNumber, FitValue, Kpi};
use taktsim_model::{
    Decode, Decoder, Document, Fields, Json, Location, Node, Override, Record, Schemas, Value,
    WarmUp,
};
use taktsim_units::Ratio;

use crate::checks::{Check, Periods, Place, at, first_names};
use crate::diagnostic::Diagnostic;

/// The fewest periods on each side: with one, nothing shows how much a period varies.
const FEWEST_PERIODS: usize = 2;

/// What may be fitted, in words.
const ALLOWED: &str = "a cycle or setup time, a stop's `every`, `duration` or the shape of its duration, `mtbf`, `mttr`, or a share of scrap or rework, above 0";

/// One path, or several that change together.
struct Paths(Vec<String>);

impl Decode for Paths {
    const EXPECTED: &'static str = "a path as `--set` takes it, or a list of paths";
    const EXAMPLE: &'static str = "components.weld.cycle_time";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        if let Value::List(items) = node.value() {
            if items.is_empty() {
                cx.not_allowed(node, "[]".to_owned(), "at least one path", Self::EXAMPLE);
                return None;
            }
            return Vec::decode(node, cx).map(Self);
        }
        if matches!(node.value(), Value::Str(_)) {
            return String::decode(node, cx).map(|path| Self(vec![path]));
        }
        cx.wrong_type::<Self>(node);
        None
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let one = schemas.of::<String>();
        let many = schemas.of::<Vec<String>>().with("minItems", &1_u32);
        Json::object([("anyOf", Json::Array(vec![one, many]))])
    }
}

/// An entry of `fit.values`, as written.
struct RawFitted {
    value: Vec<String>,
    within: Vec<f64>,
    value_at: Option<Location>,
    within_at: Option<Location>,
}

impl Record for RawFitted {
    const EXPECTED: &'static str = "a value to fit and its limits";
    const EXAMPLE: &'static str = "{value: components.weld.cycle_time, within: [0.5, 2]}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let (value_at, within_at) = (at(fields, "value"), at(fields, "within"));
        let value = fields.required::<Paths>("value");
        let within = fields.required("within");
        fields.describe_key("value", "What may change, as a path of `--set`; of several in a list, all change by the same factor. It may be a cycle or setup time, a stop's `every` or `duration`, `mtbf`, `mttr`, or a share of scrap or rework. One factor is fitted, so a distribution keeps its shape. The number that gives a stop's duration its shape (`sigma`, `cv` or `shape`) is read from the lengths of its stops instead.");
        fields.describe_key("within", "The smallest and the largest factor, such as `[0.5, 2]` for half to twice the value in the model. Plausible limits keep a fit from explaining the data with a value that no one would believe.");
        Some(Self {
            value: value?.0,
            within: within?,
            value_at,
            within_at,
        })
    }
}

/// `fit`, as written.
pub(crate) struct RawFit {
    held_out: u32,
    held_out_at: Option<Location>,
    values: Vec<RawFitted>,
    quality: Option<Ratio>,
    quality_at: Option<Location>,
    drift: Option<Ratio>,
}

impl Record for RawFit {
    const EXPECTED: &'static str = "what to fit: `held_out` and `values`";
    const EXAMPLE: &'static str =
        "{held_out: 5, values: [{value: components.weld.cycle_time, within: [0.5, 2]}]}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let held_out_at = at(fields, "held_out");
        let held_out = fields.required("held_out");
        let values = fields.required("values");
        let quality_at = at(fields, "quality");
        let quality = fields.optional("quality");
        let drift = fields.optional("drift");
        fields.describe_key("held_out", "How many of the last periods are kept back from the fit and judge it, at least 2; at least 2 others must be left to fit. `compare` then compares only these.");
        fields.describe_key("values", "The values that may change.");
        fields.describe_key("quality", "How much of the data must be usable, by the score of `taktsim check-data`; less is refused. When left out, 98% where every row counts or divides the time (parts as `events`, stops, `state_shares`), and 90% for the other checks. Of parts that a counter missed, a fit makes a longer cycle time, and no check can notice.");
        fields.describe_key("drift", "How far apart the intervals of a value may be between this fit and the one that made the model, as its certificate has it; more is the warning that the value has drifted. 10% when left out.");
        Some(Self {
            held_out: held_out?,
            held_out_at,
            values: values?,
            quality: quality?,
            quality_at,
            drift: drift?,
        })
    }
}

/// `fit`, checked against a model.
#[derive(Debug, Clone)]
pub(crate) struct Fit {
    /// The numbers of the periods that are fitted.
    pub(crate) fitted: BTreeSet<u32>,
    /// Those that are kept back.
    pub(crate) held_out: BTreeSet<u32>,
    pub(crate) values: Vec<Fitted>,
    /// The least score of the data, if the file states one.
    pub(crate) quality: Option<f64>,
    /// How far apart the intervals of two fits may be, if the file states it.
    pub(crate) drift: Option<f64>,
}

/// A value to fit, or several that change by one factor.
#[derive(Debug, Clone)]
pub(crate) struct Fitted {
    pub(crate) places: Vec<FittedPlace>,
    pub(crate) within: (f64, f64),
    /// For a number that gives a stop's duration its shape: the check of the stop's lengths.
    pub(crate) lengths: Option<usize>,
}

/// Where a fitted value stands in the model.
#[derive(Debug, Clone)]
pub(crate) struct FittedPlace {
    /// The path, as `--set` takes it.
    pub(crate) path: String,
    pub(crate) component: String,
    pub(crate) value: FitValue,
}

/// The error of a value that cannot be fitted.
struct Refused {
    message: String,
    found: String,
    allowed: String,
    example: Option<String>,
}

/// `raw` against the model, its periods and its checks; each problem goes to `errors`.
pub(crate) fn resolve<D: Domain>(
    raw: &RawFit,
    (document, periods, checks): (&Document, Option<&Periods>, &[Check]),
    (place, fit_at): (&Place<'_>, Option<Location>),
    errors: &mut Vec<Diagnostic>,
) -> Option<Fit> {
    let before = errors.len();
    let all = fittable::<D>(document);
    let mut values: Vec<Fitted> = Vec::new();
    for (i, entry) in raw.values.iter().enumerate() {
        let (fitted, refused) = entry_of(entry, &all, &values, checks);
        values.extend(fitted);
        errors.extend(refused.into_iter().map(|(key, refused)| {
            let at = match key {
                Key::Value => entry.value_at,
                Key::Within => entry.within_at,
            };
            let key = key.as_str();
            let (name, path) = (
                format!("checks.fit_{key}"),
                format!("fit.values[{i}].{key}"),
            );
            place
                .error(&name, refused.message, &path, at.or(fit_at))
                .found(refused.found)
                .allowed(refused.allowed)
                .example_if(refused.example)
        }));
    }
    let searched = values.iter().any(|value| value.lengths.is_none());
    if errors.len() == before && !searched {
        errors.push(
            place
                .error(
                    "checks.fit_value",
                    "`fit` names no value to search for: the shape of a stop's duration is read from the lengths of the stops, beside other values".to_owned(),
                    "fit.values",
                    fit_at,
                )
                .found(format!("{} values", values.len()))
                .allowed(ALLOWED)
                .example(format!(
                    "values: [{{{}, within: [0.5, 2]}}]",
                    example_of(all.iter().find(|place| place.value.shape.is_none()).map_or(&[], std::slice::from_ref))
                )),
        );
    }
    if let Some(check) = checks.iter().find(|check| check.order().is_some()) {
        errors.push(
            place
                .error(
                    "checks.fit_orders",
                    format!(
                        "`fit` and the check of `order_completion()`, checks[{}], cannot be in one file: orders are finished once, in one period, and a fit needs at least four periods",
                        check.index
                    ),
                    "fit",
                    fit_at,
                )
                .found("`fit` beside a check of `order_completion()`")
                .allowed("two checks files: one with `fit` and `periods`, one with the check of the orders")
                .example("periods: {every: 24h, count: 20}"),
        );
        return None;
    }
    if let Some(quality) = raw.quality.filter(|share| share.as_percent() > 100.0) {
        errors.push(
            place
                .error(
                    "checks.fit_quality",
                    "no data are more than whole, so none would ever be good enough".to_owned(),
                    "fit.quality",
                    raw.quality_at.or(fit_at),
                )
                .found(quality.to_string())
                .allowed("a share up to 100%; without it, what `taktsim check-data` wants")
                .example("quality: 95%"),
        );
    }
    let numbers = compared::<D>(document, periods);
    let held_out = usize::try_from(raw.held_out).unwrap_or(usize::MAX);
    let fitted = numbers.len().saturating_sub(held_out);
    if held_out < FEWEST_PERIODS || fitted < FEWEST_PERIODS {
        errors.push(too_few_periods(
            numbers.len(),
            fitted,
            raw,
            (place, raw.held_out_at.or(fit_at)),
        ));
    }
    if errors.len() > before {
        return None;
    }
    let (first, last) = numbers.split_at(fitted);
    Some(Fit {
        fitted: first.iter().copied().collect(),
        held_out: last.iter().copied().collect(),
        values,
        quality: raw.quality.map(|share| share.as_percent() / 100.0),
        drift: raw.drift.map(|share| share.as_percent() / 100.0),
    })
}

/// Too few periods on one side.
fn too_few_periods(
    all: usize,
    fitted: usize,
    raw: &RawFit,
    (place, at): (&Place<'_>, Option<Location>),
) -> Diagnostic {
    let (allowed, example) = if all >= 2 * FEWEST_PERIODS {
        (
            format!("2 to {} of the {all} periods", all - FEWEST_PERIODS),
            format!("held_out: {}", (all / 2).max(FEWEST_PERIODS)),
        )
    } else {
        (
                "at least 4 periods in `periods`, without those in `except`: 2 to fit and 2 to judge the fit".to_owned(),
                "periods: {every: 24h, count: 20}".to_owned(),
            )
    };
    place
                .error(
                    "checks.fit_periods",
                    format!(
                        "of {all} periods, {} would be fitted and {} would judge the fit; each needs at least {FEWEST_PERIODS}",
                        fitted,
                        raw.held_out
                    ),
                    "fit.held_out",
                    at,
                )
                .found(raw.held_out.to_string())
                .allowed(allowed)
                .example(example)
}

/// The key of an entry that a problem is with.
#[derive(Clone, Copy)]
enum Key {
    Value,
    Within,
}

impl Key {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Within => "within",
        }
    }
}

/// An entry of `fit.values` after those in `earlier`, and what is wrong with it.
fn entry_of(
    entry: &RawFitted,
    all: &[FittedPlace],
    earlier: &[Fitted],
    checks: &[Check],
) -> (Option<Fitted>, Vec<(Key, Refused)>) {
    let mut refused = Vec::new();
    let within = match *entry.within.as_slice() {
        [from, to]
            if (f64::MIN_POSITIVE..=1.0).contains(&from)
                && to >= 1.0
                && from < to
                && to.is_finite() =>
        {
            Some((from, to))
        }
        _ => None,
    };
    if within.is_none() {
        let written: Vec<String> = entry.within.iter().map(f64::to_string).collect();
        refused.push((
            Key::Within,
            Refused {
                message:
                    "the limits of a factor are two numbers around 1, the value as the model has it"
                        .to_owned(),
                found: format!("[{}]", written.join(", ")),
                allowed: "a number above 0 and at most 1, then a larger one of at least 1"
                    .to_owned(),
                example: Some("within: [0.5, 2]".to_owned()),
            },
        ));
    }
    let mut places = Vec::new();
    for written in &entry.value {
        let earlier = earlier.iter().flat_map(|fitted| &fitted.places);
        match place_of(written, all, earlier.chain(&places)) {
            Ok(place) => places.push(place),
            Err(problem) => refused.push((Key::Value, problem)),
        }
    }
    let full = |place: &FittedPlace| {
        let mut parts = place.value.parts.iter();
        parts.any(
            |part| matches!(part.number, FitNumber::Share(share) if share.as_percent() >= 100.0),
        )
    };
    if let Some((least, most)) = within.filter(|(least, _)| *least >= 1.0)
        && places.iter().any(full)
    {
        refused.push((
            Key::Within,
            Refused {
                message: "a share of 100 % cannot get larger, and the limits let it get no smaller"
                    .to_owned(),
                found: format!("[{least}, {most}]"),
                allowed: "a first number below 1".to_owned(),
                example: Some("within: [0.5, 1]".to_owned()),
            },
        ));
    }
    let lengths = lengths_of(&places, all, checks).unwrap_or_else(|problem| {
        refused.push((Key::Value, problem));
        None
    });
    let fitted = within.filter(|_| refused.is_empty()).map(|within| Fitted {
        places,
        within,
        lengths,
    });
    (fitted, refused)
}

/// The periods that are compared, by number: with a calendar, its whole shifts after a stated
/// warm-up.
fn compared<D: Domain>(document: &Document, periods: Option<&Periods>) -> Vec<u32> {
    match periods {
        None => vec![0],
        Some(Periods::Every { count, except, .. }) => {
            (0..*count).filter(|i| !except.contains(i)).collect()
        }
        Some(Periods::Calendar {
            calendar,
            shifts,
            except,
        }) => {
            let from = match document.experiment().warm_up() {
                Some(WarmUp::Fixed(length)) => i128::from(length.as_nanos()),
                Some(WarmUp::Mser5) | None => 0,
            };
            let to = i128::from(document.experiment().horizon().as_nanos());
            let calendars = D::calendars(document);
            let of = |c: &&CalendarShifts| &c.calendar == calendar;
            let named = calendars.iter().filter(of).flat_map(|c| &c.shifts);
            named
                .filter(|s| shifts.contains(&s.name) && !except.contains(&s.number))
                .filter(|s| s.start >= from && s.end <= to)
                .map(|s| s.number)
                .collect()
        }
    }
}

/// Every value of the model that can be fitted.
fn fittable<D: Domain>(document: &Document) -> Vec<FittedPlace> {
    let of = |component: &taktsim_model::Component| {
        let id = component.id().to_owned();
        D::fit_values(component)
            .into_iter()
            .map(move |value| FittedPlace {
                path: path_text(&id, &value.path),
                component: id.clone(),
                value,
            })
    };
    document.components().iter().flat_map(of).collect()
}

/// A path as `--set` takes it: a key with other signs than letters, digits, `_` and `-` in
/// brackets.
fn path_text(component: &str, keys: &[String]) -> String {
    let mut text = String::from("components");
    for key in std::iter::once(component).chain(keys.iter().map(String::as_str)) {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if !key.is_empty() && key.chars().all(plain) {
            let _ = write!(text, ".{key}");
        } else {
            let _ = write!(text, "[{}]", Json::from(key));
        }
    }
    text
}

/// The value to write in an entry.
fn example_of(all: &[FittedPlace]) -> String {
    let path = all
        .first()
        .map_or("components.weld.cycle_time", |place| place.path.as_str());
    format!("value: {}", Json::from(path))
}

/// The place that `written` names, which no value before it may.
fn place_of<'a>(
    written: &str,
    all: &[FittedPlace],
    mut earlier: impl Iterator<Item = &'a FittedPlace>,
) -> Result<FittedPlace, Refused> {
    let parsed = Override::parse(0, &format!("{written}=0"));
    let segments: Vec<String> = parsed
        .map(|set| set.segments().to_vec())
        .unwrap_or_default();
    let same = |place: &&FittedPlace| match segments.as_slice() {
        [first, id, keys @ ..] => {
            first == "components"
                && place.component.eq_ignore_ascii_case(id)
                && place.value.path == keys
        }
        _ => false,
    };
    let Some(place) = all.iter().find(same) else {
        // Of the same component, if there is one of that name.
        let of_component = all.iter().filter(|place| {
            segments
                .get(1)
                .is_some_and(|id| place.component.eq_ignore_ascii_case(id))
        });
        let mut names: Vec<&str> = of_component.map(|place| place.path.as_str()).collect();
        if names.is_empty() {
            names = all.iter().map(|place| place.path.as_str()).collect();
        }
        return Err(Refused {
            message: format!("{written} cannot be fitted"),
            found: written.to_owned(),
            allowed: if names.is_empty() {
                format!("{ALLOWED}; this model has none")
            } else {
                format!("{ALLOWED}, such as {}", first_names(&names))
            },
            example: (!all.is_empty()).then(|| {
                let of_it = all
                    .iter()
                    .find(|place| names.contains(&place.path.as_str()));
                example_of(of_it.map_or(all, std::slice::from_ref))
            }),
        });
    };
    if earlier.any(|other| other.path == place.path) {
        return Err(Refused {
            message: format!("{} is named twice", place.path),
            found: written.to_owned(),
            allowed: "each value once".to_owned(),
            example: None,
        });
    }
    Ok(place.clone())
}

/// The check whose rows give the shape of a stop's duration; `None` for values that are
/// searched for.
fn lengths_of(
    places: &[FittedPlace],
    all: &[FittedPlace],
    checks: &[Check],
) -> Result<Option<usize>, Refused> {
    let Some(place) = places.iter().find(|place| place.value.shape.is_some()) else {
        return Ok(None);
    };
    let path = &place.path;
    if places.len() > 1 {
        return Err(Refused {
            message: format!(
                "{path} cannot change together with another value: it is read from the lengths of its own stops"
            ),
            found: format!("{} paths", places.len()),
            allowed: "the shape of a stop's duration in an entry of its own".to_owned(),
            example: Some(example_of(std::slice::from_ref(place))),
        });
    }
    let stop = place.value.path.get(1).map_or("", String::as_str);
    if matches!(place.value.shape, Some((_, true))) {
        return Err(Refused {
            message: format!(
                "{path} cannot be read from the data: the stop waits for people, and a measured length has the wait in it"
            ),
            found: "a stop with `by`".to_owned(),
            allowed: "the shape of a stop that waits for nobody".to_owned(),
            example: None,
        });
    }
    let metric = format!("stop_length({})", place.component);
    let of_stop = |check: &Check| {
        check.kpi == Kpi::StopLengths
            && check.metric == metric
            && check.class.as_ref().is_some_and(|(_, name)| name == stop)
    };
    let duration = all.iter().find(|other| {
        other.component == place.component
            && place
                .value
                .path
                .split_last()
                .is_some_and(|(_, keys)| keys == other.value.path)
    });
    checks.iter().position(of_stop).map(Some).ok_or_else(|| Refused {
        message: format!("{path} is read from the lengths of the stops, and no check has them"),
        found: format!("no check of {metric} with the stop {stop}"),
        allowed: format!(
            "a check of `{metric}[stop={stop}]` beside it, or another value: the duration itself is searched for"
        ),
        example: duration.map(|place| example_of(std::slice::from_ref(place))),
    })
}
