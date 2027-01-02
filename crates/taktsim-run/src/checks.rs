//! The checks file, `taktsim-checks/1` (ADR-0036 §3): which signal of which entity is
//! which observable of which component, the periods, and how close is close enough.
//! Read with the model's decoder, then checked against the run's stored model.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_adapters::observation::{Dimension, NaiveTimestamps, Name, UtcOffset};
use taktsim_components::{CalendarShifts, Domain, Kpi, Registry};
use taktsim_model::expr::{ExprKind, parse as parse_expr};
use taktsim_model::{
    Component, Decode, Decoder, Document, Fields, Format, Json, LoadError, Location, Node, Record,
    Schemas, Segment, Value, decode_str, parse, record_schema, suggest_part,
};
use taktsim_units::{Rate, Ratio, SimDuration};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::facts::Places;
use crate::fit::{self, Fit, RawFit};
use crate::metrics::{FACTORS, ORDER, STOP};
use crate::result::format_word;
use crate::what_if::{MetricSelector, SELECTOR_GRAMMAR};

/// The format of a checks file.
///
/// ```
/// assert_eq!(taktsim_run::CHECKS_FORMAT, "taktsim-checks/1");
/// ```
pub const CHECKS_FORMAT: &str = "taktsim-checks/1";

format_word!(ChecksFormat, CHECKS_FORMAT);

/// The most periods a checks file may ask for.
const MAX_PERIODS: u32 = 10_000;

/// The statistics of a lead time a check may compare, with their percentile.
pub(crate) const STATISTICS: [(&str, Option<u8>); 7] = [
    ("mean", None),
    ("min", None),
    ("p50", Some(50)),
    ("p90", Some(90)),
    ("p95", Some(95)),
    ("p99", Some(99)),
    ("max", None),
];

/// `name(<id>)` with the first component of `document` that the KPI `name` takes, if
/// one does: an example of a metric that this model can compare.
fn metric_of_first<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    name: &str,
) -> Option<String> {
    metric_with_states(registry, document, name, &[])
}

/// The components among `candidates` that the KPI `name` takes, in their order.
fn taken_by<'a, D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    name: &str,
    candidates: impl Iterator<Item = &'a Component>,
) -> Vec<&'a Component> {
    match registry.kpis().find(|(kpi, _, _)| *kpi == name) {
        Some((_, signature, kpi)) => candidates
            .filter(|c| {
                let types = signature.accepts();
                types.is_none_or(|types| types.contains(c.type_name()))
                    && registry.needs_key(document, c, kpi).is_none()
            })
            .collect(),
        None => Vec::new(),
    }
}

/// The first of `taken` that has every state of `states`.
fn with_states<'a, D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    taken: &[&'a Component],
    states: &[&str],
) -> Option<&'a Component> {
    taken
        .iter()
        .find(|c| has_states(registry, document, c, states))
        .copied()
}

/// Whether `component` has every state of `states`.
fn has_states<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    component: &Component,
    states: &[&str],
) -> bool {
    let has = registry.roles().states_of(document, component);
    states.iter().all(|state| has.contains(state))
}

/// As [`metric_of_first`], for a component that has every state of `states`, so the
/// check's `states` stay valid; none if no component has them all.
fn metric_with_states<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    name: &str,
    states: &[&str],
) -> Option<String> {
    let taken = taken_by(registry, document, name, document.components().iter());
    let entry = with_states(registry, document, &taken, states)?;
    Some(format!("{name}({})", entry.id()))
}

/// For a metric written with several components, one of them alone: the first the KPI
/// takes that has every state of `states`; else the first component of the model that
/// does; none if no component does.
fn lone_metric<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    name: &str,
    args: &[String],
    states: &[&str],
) -> Option<String> {
    let written = taken_by(
        registry,
        document,
        name,
        args.iter()
            .filter_map(|id| document.components().iter().find(|c| c.id() == id.as_str())),
    );
    let in_model = taken_by(registry, document, name, document.components().iter());
    let fits = |c: &&&Component| has_states(registry, document, c, states);
    written
        .iter()
        .find(fits)
        .or_else(|| in_model.iter().find(fits))
        .map(|entry| format!("{name}({})", entry.id()))
}

/// `text` as a YAML scalar that reads back as that text: a JSON string.
fn quoted(text: &str) -> String {
    Json::from(text).to_string()
}

/// Where a value was written, if it was.
pub(crate) fn at(fields: &Fields<'_, '_>, key: &str) -> Option<Location> {
    fields.entry(key).map(|entry| entry.value().start())
}

/// A name as ADR-0017 allows it.
struct DataName(Name);

impl Decode for DataName {
    const EXPECTED: &'static str =
        "a name: 1 to 256 bytes of UTF-8, no control characters, no surrounding spaces";
    const EXAMPLE: &'static str = "Line 1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        match Name::new(text) {
            Ok(name) => Some(Self(name)),
            Err(error) => {
                cx.not_allowed(node, error.to_string(), Self::EXPECTED, Self::EXAMPLE);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("minLength", Json::from(1)),
            ("maxLength", Json::from(256)),
        ])
    }
}

/// `signal`: a name, or several that are read as one, such as the reasons a plant's list of
/// stops has for one kind (ADR-0067 §7).
struct SignalNames {
    names: Vec<Name>,
    /// Written as a list, which only the checks of stops take.
    listed: bool,
}

impl Decode for SignalNames {
    const EXPECTED: &'static str = "a name, or a list of names for a check of stops";
    const EXAMPLE: &'static str = "good";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(_) = node.value() else {
            return DataName::decode(node, cx).map(|name| Self {
                names: vec![name.0],
                listed: false,
            });
        };
        let names: Vec<Name> = Vec::<DataName>::decode(node, cx)?
            .into_iter()
            .map(|name| name.0)
            .collect();
        let twice = (1..names.len()).find(|&i| names[..i].contains(&names[i]));
        let found = match (names.len(), twice) {
            (0, _) => "an empty list".to_owned(),
            (_, Some(i)) => format!("`{}` twice", names[i].as_str()),
            (_, None) => {
                return Some(Self {
                    names,
                    listed: true,
                });
            }
        };
        cx.not_allowed(
            node,
            found,
            "at least one name, each once",
            "[jam, foil jam]",
        );
        None
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let name = DataName::schema(schemas);
        let list = Json::object([
            ("type", Json::from("array")),
            ("items", name.clone()),
            ("minItems", Json::from(1)),
        ]);
        Json::object([("anyOf", Json::Array(vec![name, list]))])
    }
}

/// A UTC offset: `Z` or `±hh:mm`.
fn parse_offset(text: &str) -> Option<UtcOffset> {
    if text == "Z" {
        return Some(UtcOffset::UTC);
    }
    let bytes = text.as_bytes();
    let [sign, h1, h2, b':', m1, m2] = *bytes else {
        return None;
    };
    let digit = |b: u8| b.is_ascii_digit().then(|| i16::from(b - b'0'));
    let hours = digit(h1)? * 10 + digit(h2)?;
    let minutes = digit(m1)? * 10 + digit(m2)?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    let total = hours * 60 + minutes;
    match sign {
        b'+' => UtcOffset::from_minutes(total),
        b'-' => UtcOffset::from_minutes(-total),
        _ => None,
    }
}

/// `observations.naive_offset`: a fixed offset, or `run` for the run's local time
/// (ADR-0037 §10).
enum NaiveOffset {
    At(UtcOffset),
    Run,
}

const NAIVE_OFFSET_PATTERN: &str = "^(run|Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$";

impl Decode for NaiveOffset {
    const EXPECTED: &'static str =
        "`run`, for the run's local time with its offset changes, or a UTC offset: `Z` or `±hh:mm`";
    const EXAMPLE: &'static str = "+01:00";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if text == "run" {
            return Some(Self::Run);
        }
        let parsed = parse_offset(text);
        if parsed.is_none() {
            cx.not_allowed(node, text.clone(), Self::EXPECTED, Self::EXAMPLE);
        }
        parsed.map(Self::At)
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from(NAIVE_OFFSET_PATTERN)),
        ])
    }
}

/// One word of a fixed set.
macro_rules! word {
    ($name:ident, $expected:expr, $example:expr, [$($word:literal => $variant:ident),+ $(,)?]) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $name {
            $($variant),+
        }

        impl $name {
            pub(crate) const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word),+
                }
            }
        }

        impl Decode for $name {
            const EXPECTED: &'static str = $expected;
            const EXAMPLE: &'static str = $example;

            fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
                let Value::Str(text) = node.value() else {
                    cx.wrong_type::<Self>(node);
                    return None;
                };
                match text.as_str() {
                    $($word => Some(Self::$variant),)+
                    other => {
                        cx.not_allowed(node, other, Self::EXPECTED, Self::EXAMPLE);
                        None
                    }
                }
            }

            fn schema(_: &mut Schemas) -> Json {
                Json::object([(
                    "enum",
                    Json::Array(vec![$(Json::from($word)),+]),
                )])
            }
        }
    };
}

word!(KindWord, "one of events, interval_counts, counter, held, reported", "events", [
    "events" => Events,
    "interval_counts" => IntervalCounts,
    "counter" => Counter,
    "held" => Held,
    "reported" => Reported,
]);

impl KindWord {
    /// The kind called `text`, if there is one.
    fn named(text: &str) -> Option<Self> {
        [
            Self::Events,
            Self::IntervalCounts,
            Self::Counter,
            Self::Held,
            Self::Reported,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == text)
    }
}

word!(Stamped, "start or end", "end", ["start" => Start, "end" => End]);

/// A state code as the data write it: a whole number in decimal, with no leading zero.
fn parse_code(text: &str) -> Option<u64> {
    let canonical = text == "0" || (!text.starts_with('0') && !text.is_empty());
    if canonical && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

const CODE_EXPECTED: &str = "a state code: a whole number in decimal, such as `2`";

/// A mapping with free keys, each a state code, read with `value` for each entry.
fn code_map<T>(
    node: &Node,
    cx: &mut Decoder,
    expected: &'static str,
    mut value: impl FnMut(&Node, &mut Decoder) -> Option<T>,
) -> Option<Vec<Keyed<T>>> {
    let Value::Map(entries) = node.value() else {
        let kind = taktsim_model::LoadErrorKind::WrongType {
            expected,
            example: "{\"1\": busy}",
            found: node.found(),
        };
        cx.error(node.start(), kind);
        return None;
    };
    let mut out = Vec::with_capacity(entries.len());
    let mut ok = true;
    for entry in entries {
        let read = cx.within(Segment::Key(entry.key().to_owned()), |cx| {
            let Some(code) = parse_code(entry.key()) else {
                let kind = taktsim_model::LoadErrorKind::NotAllowed {
                    found: entry.key().to_owned(),
                    allowed: CODE_EXPECTED.to_owned(),
                    example: "2".to_owned(),
                };
                cx.error(entry.key_start(), kind);
                return None;
            };
            Some(Keyed {
                code,
                at: entry.key_start(),
                value: value(entry.value(), cx)?,
            })
        });
        match read {
            Some(code) => out.push(code),
            None => ok = false,
        }
    }
    ok.then_some(out)
}

/// One entry of a mapping keyed by state code.
#[derive(Debug, Clone)]
struct Keyed<T> {
    code: u64,
    at: Location,
    value: T,
}

/// `states`: each code to one state name of the component's type or a list of them.
struct StateMap(Vec<Keyed<Vec<String>>>);

impl Decode for StateMap {
    const EXPECTED: &'static str =
        "a mapping from each state code to a state name or a list of state names";
    const EXAMPLE: &'static str = "{\"1\": busy, \"2\": [idle, starved]}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        code_map(node, cx, Self::EXPECTED, |value, cx| match value.value() {
            Value::Str(name) => Some(vec![name.clone()]),
            Value::List(_) => {
                let names = Vec::<String>::decode(value, cx)?;
                if names.is_empty() {
                    cx.not_allowed(
                        value,
                        "an empty list",
                        "at least one state name",
                        "[idle, starved]",
                    );
                    return None;
                }
                Some(names)
            }
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Map(_) => {
                cx.wrong_type::<String>(value);
                None
            }
        })
        .map(Self)
    }

    fn schema(_: &mut Schemas) -> Json {
        let name = Json::object([("type", Json::from("string"))]);
        Json::object([
            ("type", Json::from("object")),
            (
                "propertyNames",
                Json::object([("pattern", Json::from("^(0|[1-9][0-9]*)$"))]),
            ),
            (
                "additionalProperties",
                Json::object([(
                    "anyOf",
                    Json::Array(vec![
                        name.clone(),
                        Json::object([
                            ("type", Json::from("array")),
                            ("items", name),
                            ("minItems", Json::from(1)),
                        ]),
                    ]),
                )]),
            ),
        ])
    }
}

/// `ignore_codes`: each code to a short label of the user's.
struct IgnoreMap(Vec<Keyed<String>>);

impl Decode for IgnoreMap {
    const EXPECTED: &'static str =
        "a mapping from each state code to a label of 1 to 64 characters";
    const EXAMPLE: &'static str = "{\"8\": break}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        code_map(node, cx, Self::EXPECTED, |value, cx| {
            let label = String::decode(value, cx)?;
            let length = label.chars().count();
            if length == 0 || length > 64 {
                cx.not_allowed(value, label, "a label of 1 to 64 characters", "break");
                return None;
            }
            Some(label)
        })
        .map(Self)
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            (
                "propertyNames",
                Json::object([("pattern", Json::from("^(0|[1-9][0-9]*)$"))]),
            ),
            (
                "additionalProperties",
                Json::object([
                    ("type", Json::from("string")),
                    ("minLength", Json::from(1)),
                    ("maxLength", Json::from(64)),
                ]),
            ),
        ])
    }
}

/// `observations`: what belongs to the data.
struct RawObservations {
    naive_offset: Option<NaiveOffset>,
}

impl Record for RawObservations {
    const EXPECTED: &'static str = "how to read the data";
    const EXAMPLE: &'static str = "{naive_offset: \"+01:00\"}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let naive_offset = fields.optional::<NaiveOffset>("naive_offset");
        fields.describe_key("naive_offset", "How to read timestamps that have no UTC offset: in this one, `Z` or `±hh:mm`, or, with `run`, in the run's local time, which follows the model's `experiment.offset_changes`. Without it, such a timestamp is an error.");
        Some(Self {
            naive_offset: naive_offset?,
        })
    }
}

/// `periods`, as written: `every` and `count`, or `calendar` and `shifts` (ADR-0037
/// §10), with `except`.
struct RawPeriods {
    every: Option<SimDuration>,
    every_at: Option<Location>,
    count: Option<u32>,
    count_at: Option<Location>,
    calendar: Option<String>,
    calendar_at: Option<Location>,
    shifts: Option<Vec<String>>,
    shifts_at: Option<Location>,
    except: Vec<u32>,
    except_at: Option<Location>,
}

impl Record for RawPeriods {
    const EXPECTED: &'static str =
        "the periods to compare: `every` and `count`, or a `calendar` of the run's model";
    const EXAMPLE: &'static str = "{every: 24h, count: 10, except: [5, 6]}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let (every_at, count_at, calendar_at, shifts_at, except_at) = (
            at(fields, "every"),
            at(fields, "count"),
            at(fields, "calendar"),
            at(fields, "shifts"),
            at(fields, "except"),
        );
        fields.needs("every", &["count"]);
        fields.needs("count", &["every"]);
        fields.needs("shifts", &["calendar"]);
        let every = fields.optional("every");
        let count = fields.optional("count");
        let calendar = fields.optional("calendar");
        let shifts = fields.optional("shifts");
        let except = fields.optional("except");
        fields.describe_key("every", "The time from one period's start to the next, such as `24h`; the first starts at the model's `experiment.start`, and each is as long as the run.");
        fields.describe_key("count", "How many periods the data hold.");
        fields.describe_key("calendar", "Instead of `every` and `count`: the id of a ShiftCalendar of the model, whose shifts are the periods.");
        fields.describe_key(
            "shifts",
            "With `calendar`: the names of the shifts to compare; all when left out.",
        );
        fields.describe_key(
            "except",
            "Periods to leave out, by number from 0, such as a holiday. With `calendar`, the shift's number in the run, which also counts the shifts that `shifts` leaves out.",
        );
        Some(Self {
            every: every?,
            every_at,
            count: count?,
            count_at,
            calendar: calendar?,
            calendar_at,
            shifts: shifts?,
            shifts_at,
            except: except?.unwrap_or_default(),
            except_at,
        })
    }
}

/// `data`, as written.
struct RawData {
    /// Absent only where the metric has an entity of its own, an order's id.
    entity: Option<Name>,
    entity_at: Option<Location>,
    signal: SignalNames,
    signal_at: Option<Location>,
    kind: KindWord,
    kind_at: Option<Location>,
    interval: Option<SimDuration>,
    interval_at: Option<Location>,
    stamped: Option<Stamped>,
    stamped_at: Option<Location>,
}

impl Record for RawData {
    const EXPECTED: &'static str = "the entity, signal and kind of the rows";
    const EXAMPLE: &'static str = "{entity: \"Line 1\", signal: good, kind: events}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let (entity_at, signal_at, kind_at, interval_at, stamped_at) = (
            at(fields, "entity"),
            at(fields, "signal"),
            at(fields, "kind"),
            at(fields, "interval"),
            at(fields, "stamped"),
        );
        let entity = fields.optional::<DataName>("entity");
        let signal = fields.required::<SignalNames>("signal");
        let kind = fields.required("kind");
        let interval = fields.optional("interval");
        let stamped = fields.optional("stamped");
        fields.describe_key(
            "entity",
            "The `entity` of the rows to read, as in the data. Every check needs it but one of `order_completion()`, which finds each order under its id.",
        );
        fields.describe_key(
            "signal",
            "The `signal` of the rows to read, as in the data. For `stops` and `stop_length`: the reason the plant's list gives, or a list of those that are this kind of stop.",
        );
        fields.describe_key("kind", "What a row means. `events`: something happened then, a count of parts, one part's lead time, parts of an order finished, or a stop, from the timestamp on, with its length as the value. `interval_counts`: a count over `interval`. `counter`: a running total. `held`: a level or state that holds until the next row. `reported`: a figure the plant computed over `interval`.");
        fields.describe_key(
            "interval",
            "For `interval_counts` and `reported`: how long a time each row is about.",
        );
        fields.describe_key("stamped", "For `interval_counts` and `reported`: whether the timestamp is the `start` or the `end` of that time.");
        Some(Self {
            entity: entity?.map(|name| name.0),
            entity_at,
            signal: signal?,
            signal_at,
            kind: kind?,
            kind_at,
            interval: interval?,
            interval_at,
            stamped: stamped?,
            stamped_at,
        })
    }
}

/// `threshold`, as written: exactly one of `relative` and `absolute`.
struct RawThreshold {
    relative: Option<Ratio>,
    absolute: Option<String>,
    at: Option<Location>,
    absolute_at: Option<Location>,
}

impl Record for RawThreshold {
    const EXPECTED: &'static str = "a threshold: `{relative: 3%}` or `{absolute: 5 parts/h}`";
    const EXAMPLE: &'static str = "{relative: 3%}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let absolute_at = at(fields, "absolute");
        let relative = fields.optional("relative");
        let absolute = fields.optional::<AbsoluteText>("absolute");
        fields.describe_key("relative", "The largest gap that is still good enough, as a share of the measured value, such as `5%`. Give this or `absolute`, not both.");
        fields.describe_key("absolute", "The same as a value in the metric's unit, such as `5 parts/h`; for a share, in points, such as `2%`.");
        Some(Self {
            relative: relative?,
            absolute: absolute?.map(|AbsoluteText(text)| text),
            at: None,
            absolute_at,
        })
    }
}

/// An absolute threshold, as written. A number without its unit is read too, so that the
/// error can name the unit the metric takes (issue #181).
struct AbsoluteText(String);

impl Decode for AbsoluteText {
    const EXPECTED: &'static str = String::EXPECTED;
    const EXAMPLE: &'static str = "5 parts/h";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Str(text) => Some(Self(text.clone())),
            Value::Int(number) => Some(Self(number.to_string())),
            Value::Float(number) => Some(Self(number.to_string())),
            Value::Null | Value::Bool(_) | Value::List(_) | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        String::schema(schemas)
    }
}

/// The `metric` of a check, as written: text whose schema says what it names.
struct MetricText(String);

impl Decode for MetricText {
    const EXPECTED: &'static str = "a metric such as `throughput(sink)`, with its row in brackets: `lead_time(sink)[statistic=p90]`";
    const EXAMPLE: &'static str = "throughput(sink)";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        String::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        String::schema(schemas)
            .with(
                "description",
                &"A metric of a run, as its result names it: the KPI and its component, `name(<component id>)`, or `name()` for the whole system, and optionally its row in brackets, as `what-if --metric` writes it: `lead_time(<id>)[statistic=p90]` (mean, min, p50, p90, p95, p99 or max; mean if left out), `oee(<id>)[factor=availability]` (availability, performance, quality or oee; oee if left out), `throughput(<id>)[material=bolt]` (a material, in a model where two or more can reach that Sink; the total if left out), `stops(<id>)[stop=jam]` (all kinds together if left out), `stop_length(<id>)[stop=jam]` (their mean; `[stop=jam,statistic=max]` the longest), `order_completion()[order=W10-1]` (one order; every order that the data name if left out). `taktsim describe compare` lists the KPIs under `metrics`, with the component types each takes; those with `comparable: true` can be checked.",
            )
            .with(
                "examples",
                &vec![
                    "throughput(sink)",
                    "state_shares(weld)",
                    "lead_time(sink)[statistic=p90]",
                    "oee(weld)[factor=availability]",
                    "stops(weld)[stop=jam]",
                    "order_completion()",
                    "wip()",
                ],
            )
    }
}

/// One entry of `checks`, as written.
struct RawCheck {
    metric: String,
    metric_at: Option<Location>,
    data: RawData,
    states: Option<StateMap>,
    states_at: Option<Location>,
    ignore_codes: Option<IgnoreMap>,
    ignore_at: Option<Location>,
    threshold: RawThreshold,
}

impl RawCheck {
    /// The states its `states` names, each once.
    fn named_states(&self) -> Vec<&str> {
        let mut named: Vec<&str> = Vec::new();
        for entry in self.states.iter().flat_map(|StateMap(entries)| entries) {
            for state in &entry.value {
                if !named.contains(&state.as_str()) {
                    named.push(state.as_str());
                }
            }
        }
        named
    }
}

impl Record for RawCheck {
    const EXPECTED: &'static str = "a check: a metric, its data and its threshold";
    const EXAMPLE: &'static str = "{metric: throughput(sink), data: {entity: \"Line 1\", signal: good, kind: events}, threshold: {relative: 3%}}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let metric_at = at(fields, "metric");
        let states_at = at(fields, "states");
        let ignore_at = at(fields, "ignore_codes");
        let threshold_at = at(fields, "threshold");
        let metric = fields.required::<MetricText>("metric");
        let data = fields.required("data");
        let states = fields.optional("states");
        let ignore_codes = fields.optional("ignore_codes");
        let threshold = fields.required::<RawThreshold>("threshold");
        fields.describe_key(
            "data",
            "Which rows of the data measure it, and how to read them.",
        );
        fields.describe_key("states", "For `state_shares`: each code in the data, as text, and the model's state or states it stands for. A stop that waits for people is `unattended` until they are there: a code for the whole stop is `[down, unattended]`. A cycle that waits for equipment is `unequipped`.");
        fields.describe_key(
            "ignore_codes",
            "For `state_shares`: codes whose time is left out, each with a label of your own.",
        );
        fields.describe_key("threshold", "How close is close enough.");
        let mut threshold = threshold?;
        threshold.at = threshold_at;
        Some(Self {
            metric: metric?.0,
            metric_at,
            data: data?,
            states: states?,
            states_at,
            ignore_codes: ignore_codes?,
            ignore_at,
            threshold,
        })
    }
}

/// A list of checks with at least one entry.
struct CheckList(Vec<RawCheck>);

impl Decode for CheckList {
    const EXPECTED: &'static str = "a list of at least one check";
    const EXAMPLE: &'static str = <RawCheck as Record>::EXAMPLE;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let list = Vec::<RawCheck>::decode(node, cx)?;
        if list.is_empty() {
            cx.not_allowed(
                node,
                "an empty list",
                Self::EXPECTED,
                "[{metric: throughput(sink), …}]",
            );
            return None;
        }
        Some(Self(list))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<RawCheck>()),
            ("minItems", Json::from(1)),
        ])
    }
}

/// A checks file as written, before it is checked against a model.
struct ChecksFile {
    observations: Option<RawObservations>,
    periods: Option<RawPeriods>,
    periods_at: Option<Location>,
    checks: Vec<RawCheck>,
    fit: Option<RawFit>,
    fit_at: Option<Location>,
}

impl Record for ChecksFile {
    const EXPECTED: &'static str = "a checks file";
    const EXAMPLE: &'static str = "{format: taktsim-checks/1, checks: [{metric: throughput(sink), data: {entity: \"Line 1\", signal: good, kind: events}, threshold: {relative: 3%}}]}";
    const SCHEMA_NAME: Option<&'static str> = Some("Checks");
    const DESCRIPTION: Option<&'static str> = Some(
        "A checks file: which signal of which entity is which observable of which component, the periods to compare, and each value's threshold. Read by `taktsim compare --checks`.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let (periods_at, fit_at) = (at(fields, "periods"), at(fields, "fit"));
        let format = fields.required::<ChecksFormat>("format");
        let observations = fields.optional("observations");
        let periods = fields.optional("periods");
        let checks = fields.required::<CheckList>("checks");
        let fit = fields.optional("fit");
        fields.describe_key("observations", "How to read the data file.");
        fields.describe_key("periods", "The periods of the data to compare, each compared with one run of the model from its start or, with `calendar`, with the same shift of that run; without it, one period from the model's start.");
        fields.describe_key("checks", "What to compare. The values are judged at once at one error rate of 5 %, so each check added makes every verdict a little stricter, and may turn a `differs` or `agrees` into `cannot_tell_yet`.");
        fields.describe_key("fit", "What `taktsim calibrate` may change so that the model fits the data, and how many periods it keeps back to judge the result. With it `compare` compares only those.");
        format?;
        Some(Self {
            observations: observations?,
            periods: periods?,
            periods_at,
            checks: checks?.0,
            fit: fit?,
            fit_at,
        })
    }
}

/// The JSON Schema of a checks file.
///
/// ```
/// let schema = taktsim_run::checks_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-checks/1");
/// ```
#[must_use]
pub fn checks_schema() -> Json {
    record_schema::<ChecksFile>().with("title", &CHECKS_FORMAT)
}

/// How the rows of a check are read (ADR-0036 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DataKind {
    Events,
    IntervalCounts {
        /// The length of each interval, in nanoseconds.
        interval: u64,
        /// Whether a row is stamped at its interval's end.
        at_end: bool,
    },
    Counter,
    Held,
    /// A value the plant computed over the span of `interval` that ends (or starts) at
    /// the row's timestamp (ADR-0039 §10).
    Reported {
        /// The length of each span, in nanoseconds.
        interval: u64,
        /// Whether a row is stamped at its span's end.
        at_end: bool,
    },
}

impl DataKind {
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Events => "events",
            Self::IntervalCounts { .. } => "interval_counts",
            Self::Counter => "counter",
            Self::Held => "held",
            Self::Reported { .. } => "reported",
        }
    }

    /// The span `[lo, hi]` of a row at `t` of an interval count or a reported value.
    pub(crate) fn span(self, t: i128) -> Option<(i128, i128)> {
        match self {
            Self::IntervalCounts { interval, at_end } | Self::Reported { interval, at_end } => {
                let interval = i128::from(interval);
                let lo = if at_end { t - interval } else { t };
                Some((lo, lo + interval))
            }
            Self::Events | Self::Counter | Self::Held => None,
        }
    }
}

/// A threshold, in the metric's base unit or as a share of the measured value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Threshold {
    Relative(f64),
    Absolute(f64),
}

/// One row of a state-share check: its code, the states it stands for, and the other
/// codes that stand for the same states and are read with it (ADR-0046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StateCode {
    /// The lowest of its codes.
    pub(crate) code: u64,
    pub(crate) states: Vec<String>,
    /// Its other codes, in numeric order; empty for a row of one code.
    pub(crate) also: Vec<u64>,
}

impl StateCode {
    /// Whether `code` is one of its codes.
    pub(crate) fn has(&self, code: u64) -> bool {
        self.code == code || self.also.contains(&code)
    }

    /// All its codes, in numeric order, when there are two or more.
    pub(crate) fn merged(&self) -> Option<Vec<u64>> {
        (!self.also.is_empty()).then(|| {
            std::iter::once(self.code)
                .chain(self.also.iter().copied())
                .collect()
        })
    }
}

/// One check, checked against the model.
#[derive(Debug, Clone)]
pub(crate) struct Check {
    /// Its position in the file.
    pub(crate) index: usize,
    /// The metric's name in a result, e.g. `throughput(sink)`.
    pub(crate) metric: String,
    pub(crate) kpi: Kpi,
    /// For an order's completion, its id unless the check names another.
    pub(crate) entity: Name,
    /// The signals whose rows it reads together: one, but for stops with several reasons.
    pub(crate) signals: Vec<Name>,
    pub(crate) kind: DataKind,
    /// The codes, in numeric order; empty but for state shares.
    pub(crate) codes: Vec<StateCode>,
    /// The ignored codes and their labels.
    pub(crate) ignored: BTreeMap<u64, String>,
    /// The lead time's statistic: its word and percentile.
    pub(crate) statistic: Option<(&'static str, Option<u8>)>,
    /// An OEE check's factor, the label of its row (ADR-0039 §10); `oee` by default.
    pub(crate) factor: Option<&'static str>,
    /// For a throughput check: the class whose row it reads, with its dimension, such as
    /// a material (ADR-0054 §7); for a check of stops, `stop` and the kind (ADR-0067 §7);
    /// for one of orders, `order` and its id;
    /// `None` for the total.
    pub(crate) class: Option<(&'static str, String)>,
    /// Whether it is one order of a check of them all, which the data need not name
    /// (ADR-0036 §3).
    pub(crate) of_every_order: bool,
    /// For an OEE check: whether some variant of the component takes its mean time as
    /// its ideal time, since no key states one (ADR-0039 §3).
    pub(crate) ideal_not_stated: bool,
    /// For an OEE check: the names of the planned stops that count as a loss on the
    /// calendar the component follows, each once; `None` when it follows no calendar
    /// with planned stops (ADR-0041 §9).
    pub(crate) loss_stops: Option<Vec<String>>,
    pub(crate) threshold: Threshold,
    /// The states of the component named by no code.
    pub(crate) unnamed_states: Vec<&'static str>,
}

impl Check {
    /// The dimensions of its rows' units: a share is `%` or `1` (ADR-0039 §10).
    pub(crate) const fn dimensions(&self) -> &'static [Dimension] {
        match self.kpi {
            Kpi::Deliveries | Kpi::Occupancy => &[Dimension::Count],
            Kpi::StateShares => &[Dimension::Dimensionless],
            Kpi::Transit | Kpi::Stops | Kpi::StopLengths => &[Dimension::Duration],
            Kpi::Oee | Kpi::ChangeoverShare => &[Dimension::Ratio, Dimension::Dimensionless],
            // Parts of the order, or a flag.
            Kpi::GroupCompletion => &[Dimension::Count, Dimension::Dimensionless],
            // Not comparable: never in a checked file.
            Kpi::AwaitingRelease
            | Kpi::InProgress
            | Kpi::Outcomes
            | Kpi::OutcomeShares
            | Kpi::Changeovers
            | Kpi::HeldUpShare
            | Kpi::GroupStatuses
            | Kpi::GroupsOnTime
            | Kpi::GroupsOnTimeInFull
            | Kpi::GroupLateness
            | Kpi::GroupLeadTime
            | Kpi::GroupLosses => &[],
        }
    }

    /// Whether its rows may be in `dimension`.
    pub(crate) fn takes(&self, dimension: Dimension) -> bool {
        self.dimensions().contains(&dimension)
    }

    /// The order whose completion it checks.
    pub(crate) fn order(&self) -> Option<&str> {
        self.class
            .as_ref()
            .filter(|_| self.kpi == Kpi::GroupCompletion)
            .map(|(_, order)| order.as_str())
    }
}

/// The periods to compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Periods {
    /// `count` periods as long as the run, one every `every` (ADR-0036 §5).
    Every {
        /// From one period's start to the next, in nanoseconds.
        every: u64,
        count: u32,
        except: BTreeSet<u32>,
    },
    /// The shifts of a calendar of the run's model (ADR-0037 §10).
    Calendar {
        calendar: String,
        /// The names of its pattern entries compared: every name if none is written.
        shifts: BTreeSet<String>,
        /// Shift numbers of the run left out.
        except: BTreeSet<u32>,
    },
}

/// A checks file checked against a model.
#[derive(Debug, Clone)]
pub(crate) struct Checks {
    pub(crate) naive: NaiveTimestamps,
    pub(crate) periods: Periods,
    pub(crate) list: Vec<Check>,
    /// What to fit, if the file says so.
    pub(crate) fit: Option<Fit>,
    /// The checks file's bytes.
    pub(crate) bytes: Vec<u8>,
}

/// Where errors in the checks file point.
pub(crate) struct Place<'a> {
    file: Option<&'a str>,
}

impl Place<'_> {
    pub(crate) fn error(
        &self,
        type_name: &str,
        message: String,
        path: &str,
        at: Option<Location>,
    ) -> Diagnostic {
        let mut line = Diagnostic::error(type_name, message).at(path);
        line.file = self.file.map(str::to_owned);
        if let Some(at) = at {
            line.line = Some(at.line() as u64);
            line.column = Some(at.column() as u64);
        }
        line
    }

    fn load_error(&self, error: &LoadError) -> Diagnostic {
        let mut line = Diagnostic::from(error);
        line.type_name = line.type_name.replacen("model.", "checks.", 1);
        if line.path.as_deref() == Some("<model>") || line.path.as_deref() == Some("") {
            line.path = Some(if error.kind().is_io() {
                "--checks".to_owned()
            } else {
                "<checks>".to_owned()
            });
        }
        line.file = self.file.map(str::to_owned);
        line
    }
}

/// The comparable KPIs, for an error's `allowed`.
pub(crate) fn comparable_names<D: Domain>(registry: &Registry<D>) -> String {
    let names: Vec<String> = registry
        .kpis()
        .filter(|(_, _, kpi)| is_comparable(*kpi))
        .map(|(name, signature, _)| {
            // One of the whole line, such as a time of its orders, takes no component.
            let id = if signature.arity().allows(1) {
                "<id>"
            } else {
                ""
            };
            format!("{name}({id})")
        })
        .collect();
    names.join(", ")
}

pub(crate) const fn is_comparable(kpi: Kpi) -> bool {
    match kpi {
        Kpi::Deliveries
        | Kpi::StateShares
        | Kpi::Occupancy
        | Kpi::Transit
        | Kpi::Oee
        | Kpi::ChangeoverShare
        | Kpi::Stops
        | Kpi::StopLengths
        | Kpi::GroupCompletion => true,
        Kpi::AwaitingRelease
        | Kpi::InProgress
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Changeovers
        | Kpi::HeldUpShare
        | Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => false,
    }
}

/// The kinds of data a KPI takes.
const fn kinds_of(kpi: Kpi) -> &'static [&'static str] {
    match kpi {
        Kpi::Deliveries => &["events", "interval_counts", "counter"],
        Kpi::StateShares | Kpi::Occupancy => &["held"],
        Kpi::Transit | Kpi::Stops | Kpi::StopLengths | Kpi::GroupCompletion => &["events"],
        Kpi::Oee | Kpi::ChangeoverShare => &["reported"],
        Kpi::AwaitingRelease
        | Kpi::InProgress
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Changeovers
        | Kpi::HeldUpShare
        | Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => &[],
    }
}

/// Two checks, `first` and `index`, of one row of one metric.
fn duplicate(
    place: &Place<'_>,
    first: usize,
    (index, check): (usize, &RawCheck),
    resolved: &Check,
) -> Diagnostic {
    let row = match (&resolved.class, resolved.factor) {
        (Some((dimension, class)), _) if resolved.kpi == Kpi::StopLengths => {
            let statistic = resolved.statistic.map_or("mean", |(word, _)| word);
            format!("[{dimension}={class},statistic={statistic}]")
        }
        (Some((dimension, class)), _) => format!("[{dimension}={class}]"),
        (None, Some(factor)) => format!(" {factor}"),
        (None, None) => String::new(),
    };
    place
        .error(
            "checks.duplicate",
            format!(
                "checks {first} and {index} both compare {}{row}; two thresholds for one value would contradict each other",
                resolved.metric,
            ),
            &format!("checks[{index}].metric"),
            check.metric_at,
        )
        .found(resolved.metric.clone())
        .allowed("each metric, with its row, once")
        .example("one entry per metric")
}

/// `fit` against the model, and what does not go with the periods.
fn fit_of<D: Domain>(
    raw: &ChecksFile,
    document: &Document,
    (periods, checks): (Option<&Periods>, &[Check]),
    place: &Place<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Option<Fit> {
    let Some(fit) = &raw.fit else {
        errors.extend(orders_over_periods(
            checks,
            periods,
            place,
            raw.periods_at,
            document.experiment().horizon(),
        ));
        return None;
    };
    // `fit` says of a check of orders all there is to say. Periods that do not resolve have
    // their own error.
    if raw.periods.is_some() && periods.is_none() {
        return None;
    }
    fit::resolve::<D>(
        fit,
        (document, periods, checks),
        (place, raw.fit_at),
        errors,
    )
}

/// Reads and checks a checks file against `document`: every error of the first stage
/// that has any (decoding, then the checks against the model).
pub(crate) fn load_checks<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    text: &str,
    format: Format,
    file: Option<&str>,
    bytes: Vec<u8>,
) -> Result<Checks, Failure> {
    let place = Place { file };
    let invalid = |lines: Vec<Diagnostic>| Failure::new(FailureClass::Invalid, lines);
    let node = parse(text, format)
        .map_err(|errors| invalid(errors.iter().map(|e| place.load_error(e)).collect()))?;
    if let Value::Map(entries) = node.value() {
        let format_entry = entries.iter().find(|e| e.key() == "format");
        let found = format_entry.map(|e| match e.value().value() {
            Value::Str(text) => text.clone(),
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::List(_)
            | Value::Map(_) => e.value().found().to_string(),
        });
        if found.as_deref() != Some(CHECKS_FORMAT) {
            let at = format_entry.map_or_else(|| node.start(), |e| e.value().start());
            let found = found.unwrap_or_else(|| "no `format`".to_owned());
            return Err(invalid(vec![
                place
                    .error(
                        "checks.unsupported_format",
                        format!("this is not a checks file this build reads: format {found}"),
                        "format",
                        Some(at),
                    )
                    .found(found)
                    .allowed(CHECKS_FORMAT)
                    .example(format!("format: {CHECKS_FORMAT}")),
            ]));
        }
    }
    let raw = decode_str::<ChecksFile>(text, format)
        .map_err(|errors| invalid(errors.iter().map(|e| place.load_error(e)).collect()))?;
    let mut errors = Vec::new();
    let places = Places::of(registry, document);
    let calendars = D::calendars(document);
    let periods = resolve_periods(&raw, document, &calendars, &place, &mut errors);
    let mut checks = Vec::new();
    let mut seen = BTreeMap::new();
    for (index, check) in raw.checks.iter().enumerate() {
        if let Some(resolved) = resolve_check(
            registry,
            document,
            &places,
            index,
            check,
            &place,
            &mut errors,
        ) {
            let mut repeated = None;
            for resolved in each_order::<D>(document, resolved) {
                let key = (
                    resolved.metric.clone(),
                    resolved.statistic.map(|s| s.0),
                    resolved.factor,
                    resolved.class.clone(),
                );
                if let Some(first) = seen.insert(key, index) {
                    // A list of orders twice is one mistake, not one per order.
                    repeated
                        .get_or_insert_with(|| duplicate(&place, first, (index, check), &resolved));
                }
                checks.push(resolved);
            }
            errors.extend(repeated);
        }
    }
    let fit = fit_of::<D>(
        &raw,
        document,
        (periods.as_ref(), &checks),
        &place,
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(invalid(errors));
    }
    let naive = match raw.observations.and_then(|o| o.naive_offset) {
        None => NaiveTimestamps::Reject,
        Some(NaiveOffset::At(offset)) => NaiveTimestamps::AtOffset(offset),
        // Without `experiment.start` there is no local time; `compare` refuses such a
        // model before it reads the data (`compare.no_start`).
        Some(NaiveOffset::Run) => document
            .experiment()
            .local_time()
            .map_or(NaiveTimestamps::Reject, NaiveTimestamps::Local),
    };
    Ok(Checks {
        naive,
        periods: periods.unwrap_or(Periods::Every {
            every: document.experiment().horizon().as_nanos(),
            count: 1,
            except: BTreeSet::new(),
        }),
        list: checks,
        fit,
        bytes,
    })
}

/// A check of every order as one check for each, in the order of the list; any other check
/// as it is.
fn each_order<D: Domain>(document: &Document, check: Check) -> Vec<Check> {
    if !check.of_every_order {
        return vec![check];
    }
    D::groups(document)
        .into_iter()
        .filter_map(|group| {
            Some(Check {
                // An id is at most 255 bytes of letters, digits, `-`, `_` and `.`: a name.
                entity: Name::new(&group.name).ok()?,
                class: Some((ORDER, group.name)),
                ..check.clone()
            })
        })
        .collect()
}

/// `checks.periods` for a check of orders beside several periods, or the shifts of a
/// calendar: an order is finished once, in the one run that the model describes.
fn orders_over_periods(
    checks: &[Check],
    periods: Option<&Periods>,
    place: &Place<'_>,
    at: Option<Location>,
    horizon: SimDuration,
) -> Option<Diagnostic> {
    let several = match periods? {
        Periods::Every { count, .. } => *count > 1,
        Periods::Calendar { .. } => true,
    };
    let check = checks.iter().find(|check| check.order().is_some())?;
    several.then(|| {
        place
            .error(
                "checks.periods",
                format!(
                    "checks[{}] is about the times of orders, and an order is finished once, not in every period",
                    check.index
                ),
                "periods",
                at,
            )
            .found("`periods` beside a check of `order_completion()`")
            .allowed("no `periods` in a file with a check of `order_completion()`; the checks that need them go into a file of their own")
            .example(format!("periods: {{every: {horizon}, count: 1}}"))
    })
}

/// `periods` of ten windows that do not overlap in a run of `horizon`: every 24 h, or
/// every horizon in a run longer than a day.
fn periods_example(horizon: SimDuration) -> String {
    let every = if horizon > SimDuration::from_nanos(86_400_000_000_000) {
        horizon.to_string()
    } else {
        "24h".to_owned()
    };
    format!("periods: {{every: {every}, count: 10, except: [5, 6]}}")
}

fn resolve_periods(
    raw: &ChecksFile,
    document: &Document,
    calendars: &[CalendarShifts],
    place: &Place<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Option<Periods> {
    let periods = raw.periods.as_ref()?;
    if periods.calendar.is_some() {
        return resolve_calendar_periods(raw, periods, document, calendars, place, errors);
    }
    let horizon = document.experiment().horizon();
    let before = errors.len();
    let example = periods_example(horizon);
    let (Some(every), Some(count)) = (periods.every, periods.count) else {
        let (missing, beside) = if periods.every.is_none() {
            ("every", "count")
        } else {
            ("count", "every")
        };
        errors.push(
            place
                .error(
                    "checks.missing_field",
                    format!(
                        "`periods` needs `{missing}`: `every` and `count` go together, or `calendar` names the shifts of a calendar"
                    ),
                    &format!("periods.{missing}"),
                    raw.periods_at,
                )
                .found(if periods.every.is_none() && periods.count.is_none() {
                    "neither `every` nor `count`".to_owned()
                } else {
                    format!("`{beside}` without `{missing}`")
                })
                .allowed("`every` and `count`, or `calendar`")
                .example(example.as_str()),
        );
        return None;
    };
    let mut error =
        |path: &str, at: Option<Location>, found: String, allowed: String, message: String| {
            errors.push(
                place
                    .error("checks.periods", message, path, at.or(raw.periods_at))
                    .found(found)
                    .allowed(allowed)
                    .example(example.as_str()),
            );
        };
    if every < horizon {
        error(
            "periods.every",
            periods.every_at,
            every.to_string(),
            format!("at least the run's horizon, {horizon}, so periods do not overlap"),
            format!("periods every {every} would overlap: the run's horizon is {horizon}"),
        );
    }
    if count == 0 || count > MAX_PERIODS {
        error(
            "periods.count",
            periods.count_at,
            count.to_string(),
            format!("1 to {MAX_PERIODS}"),
            format!("{count} periods: allowed are 1 to {MAX_PERIODS}"),
        );
    }
    let mut except = BTreeSet::new();
    for (i, &number) in periods.except.iter().enumerate() {
        if number >= count || !except.insert(number) {
            error(
                &format!("periods.except[{i}]"),
                periods.except_at,
                number.to_string(),
                format!(
                    "a period number from 0 to {}, each once",
                    count.saturating_sub(1)
                ),
                format!("period {number} cannot be left out: it is out of range or listed twice"),
            );
        }
    }
    if count > 0 && except.len() as u64 >= u64::from(count) {
        error(
            "periods.except",
            periods.except_at,
            format!("{} of {count} periods", except.len()),
            "at least one period left to compare".to_owned(),
            "every period is left out".to_owned(),
        );
    }
    (errors.len() == before).then(|| Periods::Every {
        every: every.as_nanos(),
        count,
        except,
    })
}

/// `periods: {calendar, shifts, except}` against the calendars of the run's model
/// (ADR-0037 §10): exclusive with `every` and `count`; a calendar of the model; names of
/// its entries, each once; shift numbers of the run, each once, leaving one to compare.
#[allow(clippy::too_many_lines)] // One rule after another, each with its own message.
fn resolve_calendar_periods(
    raw: &ChecksFile,
    periods: &RawPeriods,
    document: &Document,
    calendars: &[CalendarShifts],
    place: &Place<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Option<Periods> {
    let id = periods.calendar.as_deref().unwrap_or_default();
    let before = errors.len();
    // A calendar of the model; a model without one compares periods of a length.
    let example = calendars.first().map_or_else(
        || periods_example(document.experiment().horizon()),
        |c| format!("periods: {{calendar: {}}}", c.calendar),
    );
    let error = |errors: &mut Vec<Diagnostic>,
                 path: &str,
                 at: Option<Location>,
                 found: String,
                 allowed: String,
                 message: String| {
        errors.push(
            place
                .error("checks.periods", message, path, at.or(raw.periods_at))
                .found(found)
                .allowed(allowed)
                .example(example.clone()),
        );
    };
    for (key, written, at) in [
        ("every", periods.every.is_some(), periods.every_at),
        ("count", periods.count.is_some(), periods.count_at),
    ] {
        if written {
            error(
                errors,
                &format!("periods.{key}"),
                at,
                format!("`{key}` beside `calendar`"),
                "`calendar` with `shifts` and `except`, or `every` and `count`, not both"
                    .to_owned(),
                format!(
                    "`periods` names the shifts of calendar {id}, so `{key}` has no meaning beside it"
                ),
            );
        }
    }
    let Some(calendar) = calendars.iter().find(|c| c.calendar == id) else {
        let ids: Vec<&str> = calendars.iter().map(|c| c.calendar.as_str()).collect();
        let allowed = if ids.is_empty() {
            "a calendar of the run's model; it has none, so compare periods with `every` and `count`".to_owned()
        } else {
            format!("a calendar of the run's model: {}", ids.join(", "))
        };
        errors.push(
            place
                .error(
                    "checks.unknown_calendar",
                    format!("the run's model has no calendar {id}"),
                    "periods.calendar",
                    periods.calendar_at.or(raw.periods_at),
                )
                .found(id)
                .allowed(allowed)
                .example(example),
        );
        return None;
    };
    let names = calendar.names.join(", ");
    let mut shifts = BTreeSet::new();
    match &periods.shifts {
        None => shifts.extend(calendar.names.iter().cloned()),
        Some(written) if written.is_empty() => error(
            errors,
            "periods.shifts",
            periods.shifts_at,
            "[]".to_owned(),
            format!("at least one of {names}; leave `shifts` out for all of them"),
            "`periods.shifts` names no shift".to_owned(),
        ),
        Some(written) => {
            for (i, name) in written.iter().enumerate() {
                if !calendar.names.contains(name) {
                    error(
                        errors,
                        &format!("periods.shifts[{i}]"),
                        periods.shifts_at,
                        name.clone(),
                        format!("a shift of calendar {id}: {names}"),
                        format!("calendar {id} has no shift {name}"),
                    );
                } else if !shifts.insert(name.clone()) {
                    error(
                        errors,
                        &format!("periods.shifts[{i}]"),
                        periods.shifts_at,
                        name.clone(),
                        format!("each shift of calendar {id} once"),
                        format!("shift {name} is listed twice"),
                    );
                }
            }
        }
    }
    let count = u32::try_from(calendar.shifts.len()).unwrap_or(u32::MAX);
    let mut except = BTreeSet::new();
    for (i, &number) in periods.except.iter().enumerate() {
        if number >= count || !except.insert(number) {
            let allowed = if count == 0 {
                format!("none: no shift of calendar {id} meets the run")
            } else {
                format!(
                    "a shift number of the run from 0 to {}, each once",
                    count - 1
                )
            };
            error(
                errors,
                &format!("periods.except[{i}]"),
                periods.except_at,
                number.to_string(),
                allowed,
                format!("shift {number} cannot be left out: it is out of range or listed twice"),
            );
        }
    }
    let left = calendar
        .shifts
        .iter()
        .filter(|s| shifts.contains(&s.name) && !except.contains(&s.number))
        .count();
    if errors.len() == before && left == 0 {
        error(
            errors,
            "periods.except",
            periods.except_at,
            format!(
                "{} of the run's {count} shifts of calendar {id} left out",
                except.len()
            ),
            "at least one shift left to compare".to_owned(),
            format!("no shift of calendar {id} is left to compare"),
        );
    }
    (errors.len() == before).then(|| Periods::Calendar {
        calendar: calendar.calendar.clone(),
        shifts,
        except,
    })
}

/// The metric's KPI name and component, from its canonical text.
pub(crate) fn metric_call(text: &str) -> Option<(String, Vec<String>)> {
    let expr = parse_expr(text).ok()?;
    let ExprKind::Call(call) = expr.into_kind() else {
        return None;
    };
    let args = call
        .args
        .iter()
        .map(|arg| arg.value.as_str().to_owned())
        .collect();
    Some((call.name.value.as_str().to_owned(), args))
}

#[allow(clippy::too_many_lines)] // One rule after another of ADR-0036 §3, in its order.
fn resolve_check<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    places: &Places,
    index: usize,
    raw: &RawCheck,
    place: &Place<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Option<Check> {
    let path = |key: &str| format!("checks[{index}].{key}");
    let before = errors.len();
    let selector = match MetricSelector::parse(&raw.metric) {
        Ok(selector) => selector,
        Err(error) => {
            errors.push(
                place
                    .error(
                        "checks.metric_syntax",
                        format!(
                            "`{}`: {} (at character {})",
                            raw.metric, error.reason, error.column
                        ),
                        &path("metric"),
                        raw.metric_at,
                    )
                    .found(raw.metric.clone())
                    .allowed(SELECTOR_GRAMMAR)
                    .example("lead_time(sink)[statistic=p90]"),
            );
            return None;
        }
    };
    let Some((name, args)) = metric_call(selector.name()) else {
        errors.push(
            place
                .error(
                    "checks.not_comparable",
                    format!("`{}` is not a KPI that can be compared", raw.metric),
                    &path("metric"),
                    raw.metric_at,
                )
                .found(raw.metric.clone())
                .allowed(comparable_names(registry))
                .example(
                    metric_of_first(registry, document, "throughput")
                        .unwrap_or_else(|| "throughput(sink)".to_owned()),
                ),
        );
        return None;
    };
    let kpi = registry
        .kpis()
        .find(|(kpi_name, _, _)| *kpi_name == name)
        .filter(|(_, _, kpi)| is_comparable(*kpi));
    let Some((_, signature, kpi)) = kpi else {
        errors.push(
            place
                .error(
                    "checks.not_comparable",
                    format!("`{name}` cannot be compared with data in this version"),
                    &path("metric"),
                    raw.metric_at,
                )
                .found(raw.metric.clone())
                .allowed(comparable_names(registry))
                .example(
                    metric_of_first(registry, document, "throughput")
                        .unwrap_or_else(|| "throughput(sink)".to_owned()),
                ),
        );
        return None;
    };
    let of_orders = kpi == Kpi::GroupCompletion;
    if of_orders && (!args.is_empty() || D::groups(document).is_empty()) {
        let (message, found, allowed) = if args.is_empty() {
            (
                format!("`{name}` needs a model with `orders`, and this one has none"),
                "a model without `orders`".to_owned(),
                "a metric of this model".to_owned(),
            )
        } else {
            (
                format!("`{name}` is about the orders of the whole line and takes no component"),
                raw.metric.clone(),
                format!("`{name}()`, or `{name}()[order=<id>]` for one order"),
            )
        };
        let example = if args.is_empty() {
            metric_of_first(registry, document, "throughput")
        } else {
            Some(format!("{name}()"))
        };
        errors.push(
            place
                .error(
                    "checks.not_accepted",
                    message,
                    &path("metric"),
                    raw.metric_at,
                )
                .found(found)
                .allowed(allowed)
                .example_if(example),
        );
        return None;
    }
    let allows_system = signature.arity().allows(0) && (kpi == Kpi::Occupancy || of_orders);
    let (subject, type_name) = match args.as_slice() {
        [] if allows_system => (String::new(), None),
        [id] => {
            let Some(entry) = document.components().iter().find(|c| c.id() == id) else {
                let ids: Vec<&str> = document
                    .components()
                    .iter()
                    .map(taktsim_model::Component::id)
                    .collect();
                errors.push(
                    place
                        .error(
                            "checks.unknown_component",
                            format!("the model has no component `{id}`"),
                            &path("metric"),
                            raw.metric_at,
                        )
                        .found(id.clone())
                        .allowed(ids.join(", "))
                        .example_if(metric_with_states(
                            registry,
                            document,
                            &name,
                            &raw.named_states(),
                        )),
                );
                return None;
            };
            let accepted = signature
                .accepts()
                .is_none_or(|types| types.contains(entry.type_name()));
            if !accepted {
                let types: Vec<&str> = signature
                    .accepts()
                    .map(|t| t.iter().map(String::as_str).collect())
                    .unwrap_or_default();
                errors.push(
                    place
                        .error(
                            "checks.not_accepted",
                            format!("`{name}` does not take `{id}`, a {}", entry.type_name()),
                            &path("metric"),
                            raw.metric_at,
                        )
                        .found(format!("{id}, a {}", entry.type_name()))
                        .allowed(format!("a component of type {}", types.join(", ")))
                        .example_if(metric_with_states(
                            registry,
                            document,
                            &name,
                            &raw.named_states(),
                        )),
                );
                return None;
            }
            if let Some(key) = registry.needs_key(document, entry, kpi) {
                errors.push(
                    place
                        .error(
                            "checks.not_accepted",
                            format!("`{name}` does not take `{id}`, which has no `{key}`"),
                            &path("metric"),
                            raw.metric_at,
                        )
                        .found(format!("{id}, a {} without `{key}`", entry.type_name()))
                        .allowed(format!("a {} with `{key}`", entry.type_name()))
                        .example_if(metric_with_states(
                            registry,
                            document,
                            &name,
                            &raw.named_states(),
                        )),
                );
                return None;
            }
            (id.clone(), Some(entry.type_name().to_owned()))
        }
        _ => {
            errors.push(
                place
                    .error(
                        "checks.not_comparable",
                        format!(
                            "`{}` names {} components; each check is one metric of one component",
                            raw.metric,
                            args.len()
                        ),
                        &path("metric"),
                        raw.metric_at,
                    )
                    .found(raw.metric.clone())
                    .allowed("one check per component")
                    .example_if(lone_metric(
                        registry,
                        document,
                        &name,
                        &args,
                        &raw.named_states(),
                    )),
            );
            return None;
        }
    };
    let metric = format!("{name}({subject})");
    let not_allowed =
        |key: &str, at: Option<Location>, found: String, allowed: String, example: &str| {
            place
                .error(
                    "checks.not_allowed",
                    format!("{}: {found} is not allowed for {metric}", path(key)),
                    &path(key),
                    at,
                )
                .found(found)
                .allowed(allowed)
                .example(example)
        };
    let missing = |key: &str, at: Option<Location>, allowed: &str, example: &str| {
        place
            .error(
                "checks.missing_field",
                format!("{} is required for {metric}", path(key)),
                &path(key),
                at,
            )
            .found(format!("no `{key}`"))
            .allowed(allowed)
            .example(example)
    };
    // The kind of data.
    let data = &raw.data;
    let first_signal = data.signal.names.first().map_or("", Name::as_str);
    if data.signal.listed && !matches!(kpi, Kpi::Stops | Kpi::StopLengths) {
        errors.push(not_allowed(
            "data.signal",
            data.signal_at,
            "a list".to_owned(),
            "one name: only a check of `stops` or `stop_length` reads several as one".to_owned(),
            &quoted(first_signal),
        ));
    }
    let kinds = kinds_of(kpi);
    // `interval` and `stamped` are judged against the kind the check will have once
    // its errors are followed: the kind written if the KPI reads it, else the kind
    // the error offers as its example. So the errors never ask for the keys of a
    // kind that the first one refuses (ADR-0036 §3: the KPI decides the kinds). The
    // kind offered keeps an `interval` or `stamped` written, where the KPI reads
    // such a kind.
    let has_interval = |kind: &str| matches!(kind, "interval_counts" | "reported");
    let written = data.interval.is_some() || data.stamped.is_some();
    let offered = kinds
        .iter()
        .find(|kind| has_interval(kind) == written)
        .or_else(|| kinds.first())
        .and_then(|kind| KindWord::named(kind))
        .unwrap_or(KindWord::Events);
    let checked_kind = if kinds.contains(&data.kind.as_str()) {
        data.kind
    } else {
        errors.push(not_allowed(
            "data.kind",
            data.kind_at,
            data.kind.as_str().to_owned(),
            kinds.join(", "),
            offered.as_str(),
        ));
        offered
    };
    // Where `interval` or `stamped` is refused, the example is a kind that has
    // them, if the KPI reads one, and otherwise the data without them.
    let without_interval = kinds.iter().find(|kind| has_interval(kind)).map_or_else(
        || {
            format!(
                "data: {{entity: {}, signal: {}, kind: {}}}",
                quoted(data.entity.as_ref().map_or("Line 1", Name::as_str)),
                quoted(first_signal),
                checked_kind.as_str()
            )
        },
        |kind| format!("kind: {kind}"),
    );
    let kind = match checked_kind {
        KindWord::IntervalCounts | KindWord::Reported => {
            if data.interval.is_none() {
                errors.push(missing(
                    "data.interval",
                    raw.metric_at,
                    "a duration above zero",
                    "interval: 15min",
                ));
            }
            if data.stamped.is_none() {
                errors.push(missing(
                    "data.stamped",
                    raw.metric_at,
                    "start or end",
                    "stamped: end",
                ));
            }
            if data.interval.is_some_and(|i| i.as_nanos() == 0) {
                errors.push(not_allowed(
                    "data.interval",
                    data.interval_at,
                    "0s".to_owned(),
                    "a duration above zero".to_owned(),
                    "15min",
                ));
            }
            let (interval, at_end) = (
                data.interval.map_or(0, SimDuration::as_nanos),
                data.stamped == Some(Stamped::End),
            );
            if checked_kind == KindWord::Reported {
                DataKind::Reported { interval, at_end }
            } else {
                DataKind::IntervalCounts { interval, at_end }
            }
        }
        KindWord::Events | KindWord::Counter | KindWord::Held => {
            if let Some(interval) = data.interval {
                errors.push(not_allowed(
                    "data.interval",
                    data.interval_at,
                    interval.to_string(),
                    "no `interval`: only interval_counts and reported have one".to_owned(),
                    &without_interval,
                ));
            }
            if let Some(stamped) = data.stamped {
                errors.push(not_allowed(
                    "data.stamped",
                    data.stamped_at,
                    stamped.as_str().to_owned(),
                    "no `stamped`: only interval_counts and reported have one".to_owned(),
                    &without_interval,
                ));
            }
            match checked_kind {
                KindWord::Events => DataKind::Events,
                KindWord::Counter => DataKind::Counter,
                KindWord::Held | KindWord::IntervalCounts | KindWord::Reported => DataKind::Held,
            }
        }
    };
    // States and ignored codes.
    // Without `off` for a component on no calendar (ADR-0037 §4, §10).
    let type_states: Vec<&'static str> = document
        .components()
        .iter()
        .find(|c| type_name.is_some() && c.id() == subject)
        .map_or_else(Vec::new, |entry| {
            registry.roles().states_of(document, entry)
        });
    let mut codes = Vec::new();
    let mut ignored = BTreeMap::new();
    let mut unnamed_states = Vec::new();
    if kpi == Kpi::StateShares {
        match &raw.states {
            None => errors.push(missing(
                "states",
                raw.metric_at,
                "a mapping from each state code to the states it stands for",
                "states: {\"1\": busy, \"2\": idle}",
            )),
            Some(StateMap(entries)) => {
                let mut named: BTreeMap<&str, u64> = BTreeMap::new();
                for entry in entries {
                    // A state twice in one code's list says nothing more: refused, with
                    // the list as it should read.
                    let mut once: Vec<&str> = Vec::new();
                    for state in &entry.value {
                        if !once.contains(&state.as_str()) {
                            once.push(state.as_str());
                        }
                    }
                    if once.len() < entry.value.len() {
                        let twice = entry
                            .value
                            .iter()
                            .enumerate()
                            .find(|(i, s)| entry.value[..*i].contains(s))
                            .map_or("", |(_, s)| s.as_str());
                        let list = if once.len() == 1 {
                            once.join("")
                        } else {
                            format!("[{}]", once.join(", "))
                        };
                        errors.push(
                            place
                                .error(
                                    "checks.duplicate",
                                    format!(
                                        "state `{twice}` is named twice under code {}",
                                        entry.code
                                    ),
                                    &path(&format!("states[\"{}\"]", entry.code)),
                                    Some(entry.at),
                                )
                                .found(twice.to_owned())
                                .allowed("each state once in a code's list")
                                .example(format!("states: {{\"{}\": {list}}}", entry.code)),
                        );
                        continue;
                    }
                    // Codes that stand for the same states are one row (ADR-0046).
                    let same: BTreeSet<&str> = entry.value.iter().map(String::as_str).collect();
                    if let Some(row) = codes.iter_mut().find(|c: &&mut StateCode| {
                        c.states.iter().map(String::as_str).collect::<BTreeSet<_>>() == same
                    }) {
                        row.also.push(entry.code);
                        continue;
                    }
                    for state in &entry.value {
                        let state_path = path(&format!("states[\"{}\"]", entry.code));
                        if !type_states.contains(&state.as_str()) {
                            errors.push(
                                place
                                    .error(
                                        "checks.unknown_state",
                                        format!("`{state}` is not a state of `{subject}`"),
                                        &state_path,
                                        Some(entry.at),
                                    )
                                    .found(state.clone())
                                    .allowed(type_states.join(", "))
                                    .example(type_states.first().copied().unwrap_or("busy")),
                            );
                        } else if let Some(first) = named.insert(state.as_str(), entry.code) {
                            errors.push(
                                place
                                    .error(
                                        "checks.duplicate",
                                        format!(
                                            "state `{state}` is named under codes {first} and {} with different states; codes that mean the same take the same states, and are read as one",
                                            entry.code
                                        ),
                                        &state_path,
                                        Some(entry.at),
                                    )
                                    .found(state.clone())
                                    .allowed("each state under one code, or the same states under several codes")
                                    .example(format!(
                                        "states: {{\"{first}\": {state}, \"{}\": {state}}}",
                                        entry.code
                                    )),
                            );
                        }
                    }
                    codes.push(StateCode {
                        code: entry.code,
                        states: entry.value.clone(),
                        also: Vec::new(),
                    });
                }
                unnamed_states = type_states
                    .iter()
                    .copied()
                    .filter(|s| !named.contains_key(s))
                    .collect();
            }
        }
        if let Some(IgnoreMap(entries)) = &raw.ignore_codes {
            for entry in entries {
                if codes.iter().any(|c| c.has(entry.code)) {
                    errors.push(
                        place
                            .error(
                                "checks.duplicate",
                                format!(
                                    "code {} is under both `states` and `ignore_codes`",
                                    entry.code
                                ),
                                &path(&format!("ignore_codes[\"{}\"]", entry.code)),
                                Some(entry.at),
                            )
                            .found(entry.code.to_string())
                            .allowed("a code under one of the two")
                            // A code under neither, so the example is under one; there
                            // are fewer codes than the range holds.
                            .example(format!(
                                "ignore_codes: {{\"{}\": break}}",
                                (8..u64::MAX)
                                    .find(|code| !codes.iter().any(|c| c.has(*code)))
                                    .unwrap_or(8)
                            )),
                    );
                }
                ignored.insert(entry.code, entry.value.clone());
            }
        }
        for row in &mut codes {
            row.also.push(row.code);
            row.also.sort_unstable();
            row.code = row.also.remove(0);
        }
        codes.sort_by_key(|c| c.code);
    } else {
        // The metric that has them, of a component of the model.
        let state_shares_example = format!(
            "metric: {}",
            metric_with_states(registry, document, "state_shares", &raw.named_states())
                .unwrap_or_else(|| "state_shares(<id>)".to_owned())
        );
        if raw.states.is_some() {
            errors.push(not_allowed(
                "states",
                raw.states_at,
                "states".to_owned(),
                "no `states`: only a state-share check has them".to_owned(),
                &state_shares_example,
            ));
        }
        if raw.ignore_codes.is_some() {
            errors.push(not_allowed(
                "ignore_codes",
                raw.ignore_at,
                "ignore_codes".to_owned(),
                "no `ignore_codes`: only a state-share check has them".to_owned(),
                &state_shares_example,
            ));
        }
    }
    // The row, in brackets after the metric (ADR-0047 §2): a lead time's statistic, an
    // OEE check's factor (ADR-0039 §10), a class that has a row of its own there, such as
    // a material (ADR-0054 §7); no other label picks a row of a check.
    let there = if kpi == Kpi::Deliveries {
        classes_at_place(registry, document, &subject)
    } else if matches!(kpi, Kpi::Stops | Kpi::StopLengths) {
        stops_of::<D>(document, &subject)
    } else if of_orders {
        let orders = D::groups(document).into_iter().map(|group| group.name);
        Some((ORDER, orders.collect()))
    } else {
        None
    };
    let label = match kpi {
        Kpi::Transit => Some("statistic"),
        Kpi::Oee => Some("factor"),
        Kpi::Deliveries | Kpi::Stops | Kpi::StopLengths | Kpi::GroupCompletion => {
            there.as_ref().map(|(dimension, _)| *dimension)
        }
        Kpi::Occupancy
        | Kpi::StateShares
        | Kpi::InProgress
        | Kpi::AwaitingRelease
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::ChangeoverShare
        | Kpi::Changeovers
        | Kpi::HeldUpShare
        | Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => None,
    };
    // The example of a row: its label and a value of it.
    let of_row = match (&there, label) {
        (Some((dimension, _)), _) => format!("[{dimension}={}]", first_class(there.as_ref())),
        (None, Some("statistic")) => "[statistic=p90]".to_owned(),
        (None, _) => "[factor=availability]".to_owned(),
    };
    let mut row: Option<&str> = None;
    let mut length: Option<&str> = None;
    for (key, value) in selector.labels() {
        if kpi == Kpi::StopLengths && key == "statistic" && length.is_none() {
            length = Some(value.as_str());
        } else if Some(key.as_str()) != label || row.is_some() {
            let allowed = match label {
                Some(label) if kpi == Kpi::StopLengths => {
                    format!(
                        "`{label}` and `statistic`: `[{label}={}]`",
                        first_class(there.as_ref())
                    )
                }
                Some(label) => format!("one label, `{label}`: `{of_row}`"),
                None if kpi == Kpi::StateShares => format!(
                    "no label: one check of `{metric}` compares every state, by the codes under `states`"
                ),
                None => format!("no label: `{metric}` has one row"),
            };
            errors.push(not_allowed(
                "metric",
                raw.metric_at,
                format!("[{key}={value}]"),
                allowed,
                &label.map_or_else(|| metric.clone(), |_| format!("{metric}{of_row}")),
            ));
        } else {
            row = Some(value.as_str());
        }
    }
    let statistic = if kpi == Kpi::Transit {
        let word = row.unwrap_or("mean");
        let found = STATISTICS.iter().find(|(w, _)| *w == word).copied();
        if found.is_none() {
            let words: Vec<&str> = STATISTICS.iter().map(|(w, _)| *w).collect();
            errors.push(not_allowed(
                "metric",
                raw.metric_at,
                format!("[statistic={word}]"),
                format!("a statistic: {}", words.join(", ")),
                &format!("{metric}[statistic=p90]"),
            ));
        }
        found
    } else if kpi == Kpi::StopLengths {
        if row.is_none() {
            errors.push(not_allowed(
                "metric",
                raw.metric_at,
                metric.clone(),
                "one kind of stop: lengths of different kinds have no common mean".to_owned(),
                &format!("{metric}{of_row}"),
            ));
        }
        let word = length.unwrap_or("mean");
        let found = STATISTICS
            .iter()
            .find(|(w, _)| *w == word && ["mean", "max"].contains(w))
            .copied();
        if found.is_none() {
            errors.push(not_allowed(
                "metric",
                raw.metric_at,
                format!("[statistic={word}]"),
                "a statistic: mean, max".to_owned(),
                &format!(
                    "{metric}[stop={},statistic=max]",
                    first_class(there.as_ref())
                ),
            ));
        }
        found
    } else {
        None
    };
    let factor = if kpi == Kpi::Oee {
        let word = row.unwrap_or("oee");
        let found = FACTORS.iter().copied().find(|f| *f == word);
        if found.is_none() {
            errors.push(not_allowed(
                "metric",
                raw.metric_at,
                format!("[factor={word}]"),
                format!("a factor: {}", FACTORS.join(", ")),
                &format!("{metric}[factor=availability]"),
            ));
        }
        found
    } else {
        None
    };
    let class = there.zip(row).and_then(|((dimension, classes), word)| {
        if classes.iter().any(|class| class == word) {
            return Some((dimension, word.to_owned()));
        }
        if dimension == ORDER {
            let close = suggest_part(word, classes.iter().map(String::as_str));
            let first = close.or_else(|| classes.first().cloned());
            errors.push(not_allowed(
                "metric",
                raw.metric_at,
                format!("[{dimension}={word}]"),
                format!("an order of the model: {}", first_names(&classes)),
                &format!("{metric}[{dimension}={}]", first.unwrap_or_default()),
            ));
            return None;
        }
        errors.push(not_allowed(
            "metric",
            raw.metric_at,
            format!("[{dimension}={word}]"),
            if dimension == STOP {
                format!("a stop of `{subject}`: {}", classes.join(", "))
            } else {
                format!(
                    "a {dimension} that can reach `{subject}`: {}",
                    classes.join(", ")
                )
            },
            &format!("{metric}{of_row}"),
        ));
        None
    });
    // Each order is its own entity; only a check of one can name another.
    let of_every_order = of_orders && row.is_none();
    let entity = match (&data.entity, &class) {
        (Some(entity), _) if of_every_order => {
            errors.push(not_allowed(
                "data.entity",
                data.entity_at,
                entity.as_str().to_owned(),
                "no `entity`: each order is found under its id; a check of one order may name another".to_owned(),
                &format!("data: {{signal: {}, kind: events}}", quoted(first_signal)),
            ));
            None
        }
        (Some(entity), _) => Some(entity.clone()),
        (None, Some((_, order))) if of_orders => Name::new(order).ok(),
        // One per order takes its place.
        (None, _) if of_orders => data.signal.names.first().cloned(),
        (None, _) => {
            errors.push(missing(
                "data.entity",
                raw.metric_at,
                "the `entity` of the rows, as in the data",
                "entity: \"Line 1\"",
            ));
            None
        }
    };
    let position = document.components().iter().position(|c| c.id() == subject);
    let oee_of = position.filter(|_| kpi == Kpi::Oee);
    let ideal_not_stated = oee_of.is_some_and(|position| places.ideal_not_stated(position));
    let loss_stops = oee_of
        .and_then(|position| document.components().get(position))
        .and_then(|entry| D::loss_stops(document, entry));
    let threshold = resolve_threshold(kpi, &raw.threshold, &path, place, errors);
    if errors.len() > before {
        return None;
    }
    Some(Check {
        index,
        metric,
        kpi,
        entity: entity?,
        signals: data.signal.names.clone(),
        kind,
        codes,
        ignored,
        statistic,
        factor,
        class,
        of_every_order,
        ideal_not_stated,
        loss_stops,
        threshold: threshold?,
        unnamed_states,
    })
}

/// The most names a message lists.
const NAMES_LISTED: usize = 10;

/// The first `names` as a list, and how many more there are.
pub(crate) fn first_names<T: AsRef<str>>(names: &[T]) -> String {
    let first = names.iter().take(NAMES_LISTED).map(AsRef::as_ref);
    let listed = first.collect::<Vec<&str>>().join(", ");
    match names.len().saturating_sub(NAMES_LISTED) {
        0 => listed,
        more => format!("{listed} and {more} more"),
    }
}

/// The first of the names, for an example.
fn first_class<'a>(there: Option<&'a (&'static str, Vec<String>)>) -> &'a str {
    let first = there.and_then(|(_, names)| names.first());
    first.map_or("", String::as_str)
}

/// The kinds of stop of the component `id`, by name in the order of the model.
fn stops_of<D: Domain>(document: &Document, id: &str) -> Option<(&'static str, Vec<String>)> {
    let entry = document.components().iter().find(|c| c.id() == id)?;
    let stops = D::own_stops(document, entry);
    Some((STOP, stops.into_iter().map(|stop| stop.name).collect()))
}

/// The `metric` with which a checks file reads the row of `metric` with these `labels`, if it can
/// read it. The states of a station are one check.
pub(crate) fn metric_to_check<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    (metric, labels): (&str, &BTreeMap<String, String>),
) -> Option<String> {
    let (name, of) = metric_call(metric)?;
    let kpi = registry.kpis().find(|(word, _, _)| *word == name)?.2;
    let label = |key: &str| labels.get(key).map(String::as_str);
    // One label beside the component's own.
    let alone = labels.keys().filter(|key| *key != "resource").count() == 1;
    let statistic = label("statistic").filter(|word| *word != "mean");
    let statistic = statistic.map(|word| ("statistic", word));
    let id = of.first()?;
    let of_class = |there: Option<(&'static str, Vec<String>)>| {
        let (dimension, names) = there?;
        let class = label(dimension)?;
        names
            .iter()
            .any(|name| name == class)
            .then_some((dimension, class))
    };
    let row: Vec<(&str, &str)> = match kpi {
        Kpi::StateShares => Vec::new(),
        Kpi::Occupancy | Kpi::ChangeoverShare | Kpi::Deliveries if labels.is_empty() => Vec::new(),
        Kpi::Transit => {
            let word = label("statistic")?;
            if !alone || !STATISTICS.iter().any(|(known, _)| *known == word) {
                return None;
            }
            statistic.into_iter().collect()
        }
        Kpi::Oee => {
            let factor = label("factor").filter(|_| alone)?;
            let factor = (factor != "oee").then_some(("factor", factor));
            factor.into_iter().collect()
        }
        Kpi::Deliveries => vec![of_class(classes_at_place(registry, document, id))?],
        Kpi::Stops if label(STOP).is_none() => Vec::new(),
        Kpi::Stops => vec![of_class(stops_of::<D>(document, id))?],
        Kpi::StopLengths => {
            let stop = of_class(stops_of::<D>(document, id))?;
            std::iter::once(stop).chain(statistic).collect()
        }
        Kpi::Occupancy
        | Kpi::ChangeoverShare
        | Kpi::GroupCompletion
        | Kpi::AwaitingRelease
        | Kpi::InProgress
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Changeovers
        | Kpi::HeldUpShare
        | Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => return None,
    };
    // A name with these signs cannot stand in the brackets.
    if row
        .iter()
        .any(|(_, value)| value.contains(['[', ']', '=', ',']))
    {
        return None;
    }
    Some(with_row(metric, &row))
}

/// `metric` with its row in brackets, as a checks file writes it.
pub(crate) fn with_row(metric: &str, row: &[(&str, &str)]) -> String {
    if row.is_empty() {
        return metric.to_owned();
    }
    let row: Vec<String> = row
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{metric}[{}]", row.join(","))
}

/// The metric of a check with its row in brackets, as a checks file writes it. What a check
/// reads when it names none, the mean and the whole OEE, is left out.
pub(crate) fn selector(check: &Check) -> String {
    let class = check.class.as_ref().filter(|_| !check.of_every_order);
    let class = class.map(|(dimension, class)| (*dimension, class.as_str()));
    let statistic = check.statistic.map(|(name, _)| ("statistic", name));
    let factor = check.factor.map(|factor| ("factor", factor));
    let row: Vec<(&str, &str)> = class
        .into_iter()
        .chain(statistic.filter(|(_, name)| *name != "mean"))
        .chain(factor.filter(|(_, factor)| *factor != "oee"))
        .collect();
    with_row(&check.metric, &row)
}

/// The classes with a row of their own at the component `id`, by name, and their
/// dimension: where not every class can be everywhere and two or more can be there
/// (ADR-0054 §7).
fn classes_at_place<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    id: &str,
) -> Option<(&'static str, Vec<String>)> {
    let position = document.components().iter().position(|c| c.id() == id)?;
    let there = D::classes_at(document, registry.roles())
        .into_iter()
        .next()?;
    let names = D::classes(document)
        .into_iter()
        .find_map(|(dimension, names)| (dimension == there.dimension).then_some(names))?;
    let present = &there.places.get(position)?.present;
    let mut classes: Vec<String> = present
        .iter()
        .filter_map(|class| names.get(usize::from(*class)).cloned())
        .collect();
    classes.sort_unstable();
    (classes.len() >= 2).then_some((there.dimension, classes))
}

/// A number of the things called `one`, where a fraction is allowed: `1.5 parts`.
pub(crate) fn parse_number(text: &str, one: &str) -> Option<f64> {
    let text = text.strip_suffix('s').unwrap_or(text);
    let number = text.strip_suffix(one)?.trim_end();
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    number.parse::<f64>().ok().filter(|x| x.is_finite())
}

fn resolve_threshold(
    kpi: Kpi,
    raw: &RawThreshold,
    path: &dyn Fn(&str) -> String,
    place: &Place<'_>,
    errors: &mut Vec<Diagnostic>,
) -> Option<Threshold> {
    match (raw.relative, &raw.absolute) {
        (Some(ratio), None) if kpi == Kpi::GroupCompletion => {
            errors.push(
                place
                    .error(
                        "checks.not_allowed",
                        "a share of the time since the run began says nothing about when an order is finished".to_owned(),
                        &path("threshold.relative"),
                        raw.at,
                    )
                    .found(ratio.to_string())
                    .allowed("`absolute`, a duration: d, h, min, s, ms")
                    .example("threshold: {absolute: 4h}"),
            );
            None
        }
        (Some(ratio), None) => Some(Threshold::Relative(ratio.as_fraction())),
        (None, Some(text)) => {
            let (value, allowed, example) = match kpi {
                Kpi::Deliveries => (
                    text.parse::<Rate>().ok().map(Rate::as_per_second),
                    "a rate: parts/s, parts/min or parts/h",
                    "5 parts/h",
                ),
                // A share in points, as a state share's (ADR-0039 §10).
                Kpi::StateShares | Kpi::Oee | Kpi::ChangeoverShare => (
                    text.parse::<Ratio>().ok().map(Ratio::as_fraction),
                    "a share in points: `2%`",
                    "2%",
                ),
                Kpi::Stops => (
                    parse_number(text, "stop"),
                    "a number of stops, a fraction allowed",
                    "2 stops",
                ),
                Kpi::Transit | Kpi::StopLengths | Kpi::GroupCompletion => (
                    text.parse::<SimDuration>()
                        .ok()
                        .map(SimDuration::as_secs_f64),
                    "a duration: d, h, min, s, ms",
                    "30s",
                ),
                Kpi::Occupancy
                | Kpi::AwaitingRelease
                | Kpi::InProgress
                | Kpi::Outcomes
                | Kpi::OutcomeShares
                | Kpi::Changeovers
                | Kpi::HeldUpShare
                | Kpi::GroupStatuses
                | Kpi::GroupsOnTime
                | Kpi::GroupsOnTimeInFull
                | Kpi::GroupLateness
                | Kpi::GroupLeadTime
                | Kpi::GroupLosses => (
                    parse_number(text, "part"),
                    "a number of parts, a fraction allowed",
                    "1.5 parts",
                ),
            };
            if value.is_none() {
                errors.push(
                    place
                        .error(
                            "checks.not_allowed",
                            format!("threshold {text} is not in the metric's dimension"),
                            &path("threshold.absolute"),
                            raw.absolute_at,
                        )
                        .found(text.clone())
                        .allowed(allowed)
                        .example(example),
                );
            }
            value.map(Threshold::Absolute)
        }
        (Some(_), Some(_)) | (None, None) => {
            errors.push(
                place
                    .error(
                        "checks.not_allowed",
                        "a threshold is `relative` or `absolute`, exactly one".to_owned(),
                        &path("threshold"),
                        raw.at,
                    )
                    .found(if raw.relative.is_some() {
                        "both `relative` and `absolute`"
                    } else {
                        "neither `relative` nor `absolute`"
                    })
                    .allowed("exactly one of `relative` and `absolute`")
                    .example("threshold: {relative: 3%}"),
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_and_codes_read_as_written() {
        assert_eq!(parse_offset("Z"), Some(UtcOffset::UTC));
        assert_eq!(parse_offset("+01:00").map(UtcOffset::minutes), Some(60));
        assert_eq!(parse_offset("-09:30").map(UtcOffset::minutes), Some(-570));
        assert_eq!(parse_offset("+24:00"), None);
        assert_eq!(parse_offset("01:00"), None);
        assert_eq!(parse_code("0"), Some(0));
        assert_eq!(parse_code("12"), Some(12));
        assert_eq!(parse_code("012"), None);
        assert_eq!(parse_code("-1"), None);
        assert_eq!(parse_code(""), None);
        assert_eq!(parse_number("1.5 parts", "part"), Some(1.5));
        assert_eq!(parse_number("2part", "part"), Some(2.0));
        assert_eq!(parse_number("-1 parts", "part"), None);
        assert_eq!(parse_number("parts", "part"), None);
    }

    /// Every row of a result that `calibrate` may advise to check gives a check that loads.
    #[test]
    fn a_row_to_check_is_one_that_the_file_may_have() {
        let registry = taktsim_components::standard().unwrap();
        let store = std::env::temp_dir().join(format!("taktsim-advised-{}", std::process::id()));
        let store = crate::Store::open(&store).unwrap();
        let mut advised = BTreeSet::new();
        for model in [
            "format: \"1.0\"\nmodel: {name: m, seed: 1}\n\
             experiment: {type: terminating, horizon: 8h}\n\
             components: [{id: source, type: Source}, \
             {id: cut, type: Machine, cycle_time: 1min, ideal_cycle_time: 50s, stops: [{stop: jam, every: {running_time: 30min}, duration: 2min}, {stop: tool-change, every: {cycles: 50}, duration: 5min, planned: true}]}, \
             {id: buf, type: Buffer, capacity: 5 parts}, {id: sink, type: Sink}]\n\
             flow: [[source, cut, buf, sink]]\n",
            include_str!("../../../benchmarks/models/three_level_assembly.yaml"),
        ] {
            let source = crate::ModelSource::Text(model, Format::Yaml);
            let request = crate::RunRequest {
                seeds: &[1],
                no_traces: true,
                ..crate::RunRequest::new()
            };
            let result = crate::run(&registry, source, &request, &store)
                .unwrap()
                .result;
            let model = source.load(&registry, &[]).unwrap();
            let document = model.document();
            for row in crate::what_if::rows_of(&result.metrics) {
                let named = (row.metric.name.as_str(), &row.labels);
                let Some(metric) = metric_to_check(&registry, document, named) else {
                    continue;
                };
                let (kpi, of) =
                    metric_call(&metric[..metric.find('[').unwrap_or(metric.len())]).unwrap();
                let kpi = registry.kpis().find(|(name, _, _)| *name == kpi).unwrap().2;
                let kind = kinds_of(kpi)[0];
                let states = if kpi == Kpi::StateShares {
                    let entry = document
                        .components()
                        .iter()
                        .find(|c| c.id() == of[0])
                        .unwrap();
                    let state = registry.roles().states_of(document, entry)[0];
                    format!(", states: {{\"1\": {state}}}")
                } else {
                    String::new()
                };
                let interval = match kind {
                    "reported" | "interval_counts" => ", interval: 1h, stamped: end",
                    _ => "",
                };
                let file = format!(
                    "format: taktsim-checks/1\nchecks: [{{metric: \"{metric}\", data: {{entity: A, signal: b, kind: {kind}{interval}}}{states}, threshold: {{relative: 5%}}}}]\n"
                );
                let loaded =
                    load_checks(&registry, document, &file, Format::Yaml, None, Vec::new());
                let loaded = loaded
                    .unwrap_or_else(|failure| panic!("{metric}: {:?}", failure.diagnostics[0]));
                assert_eq!(selector(&loaded.list[0]), metric);
                advised.insert(metric);
            }
        }
        std::fs::remove_dir_all(store.root()).unwrap();
        for one in [
            "throughput(sink)",
            "stops(cut)[stop=jam]",
            "stop_length(cut)[stop=tool-change]",
            "stop_length(cut)[stop=jam,statistic=max]",
            "state_shares(cut)",
            "wip(buf)",
            "lead_time(sink)",
            "oee(cut)[factor=availability]",
        ] {
            assert!(advised.contains(one), "{one} is not in {advised:?}");
        }
        assert!(!advised.contains("stop_length(cut)"));
    }
}
