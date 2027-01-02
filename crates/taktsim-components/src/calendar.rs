//! `ShiftCalendar`: when working time begins and ends (ADR-0037 §1, §2, §6).
//!
//! A calendar is a component with no ports: it holds nothing and draws nothing. Its
//! pattern, read in the run's local time (§3), gives the shifts of the run; its one
//! timer is its next boundary, at which it writes a note and tells the components that
//! follow it whether working time begins or ends.

use std::collections::BTreeMap;

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{Component, ComponentError, ComponentId, Context, Delivery, Violation};
use taktsim_model::expr::ComponentId as ModelId;
use taktsim_model::{
    Break, ComponentParams, Decode, Decoder, Distribution, Encode, FieldPath, Fields, Findings,
    Json, LoadErrorKind, Location, Node, Place, Record, Schemas, Segment, Value,
};
use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp, Weekday};
use taktsim_units::{Ratio, SimDuration, SimTime};

use crate::clock;
use crate::dated::Dated;
use crate::flow::{Flow, FlowShared};
use crate::message::{CalendarStateNote, FlowMessage, ShiftRef};
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, Ports, Wiring};
use crate::state::CalendarState;

const MINUTES_PER_DAY: u32 = 24 * 60;
const NANOS_PER_MINUTE: u64 = 60_000_000_000;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const MINUTES_PER_WEEK: u32 = 7 * MINUTES_PER_DAY;

/// The most entries a pattern takes: an entry's number travels as a `u16` (§6).
pub(crate) const MAX_ENTRIES: usize = 65_535;
/// The longest shift name, in bytes, so a note always fits a record.
const MAX_NAME_BYTES: usize = 255;
/// The most shifts of one calendar that meet a run (§8).
pub(crate) const MAX_SHIFTS: u64 = 10_000;

/// `experiment.start` missing in a model with a calendar (ADR-0037 §3, R1).
pub(crate) fn missing_start() -> LoadErrorKind {
    LoadErrorKind::MissingField {
        field: "start",
        expected: "the calendar instant simulation time zero stands for: a model with a \
                   shift calendar says when its shifts are",
        example: "start: \"2026-03-02T06:00:00+01:00\"",
    }
}

/// A day of the week as a model writes it: `mon` to `sun`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Day(Weekday);

impl Decode for Day {
    const EXPECTED: &'static str = "a day of the week: mon, tue, wed, thu, fri, sat or sun";
    const EXAMPLE: &'static str = "mon";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Some(day) = Weekday::from_name(text) {
            return Some(Self(day));
        }
        let lower = text.to_ascii_lowercase();
        let suggestion = Weekday::ALL
            .iter()
            .find(|d| lower.starts_with(d.name()) || d.name().starts_with(lower.as_str()))
            .map(|d| d.name().to_owned());
        let kind = LoadErrorKind::UnknownValue {
            what: "day",
            found: text.clone(),
            allowed: Weekday::ALL.iter().map(|d| d.name().to_owned()).collect(),
            suggestion: suggestion.filter(|s| !text.is_empty() && s != text),
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        let names = Weekday::ALL.iter().map(|d| Json::from(d.name())).collect();
        Json::object([("enum", Json::Array(names))])
    }
}

/// `days`: at least one, each once, in week order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Days(Vec<Weekday>);

impl Decode for Days {
    const EXPECTED: &'static str = "a list of days such as `[mon, tue, wed, thu, fri]`";
    const EXAMPLE: &'static str = "[mon, tue, wed, thu, fri]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a shift's days",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let days = Vec::<Day>::decode(node, cx)?;
        let mut seen: Vec<Weekday> = Vec::new();
        for day in &days {
            if seen.contains(&day.0) {
                // At the list, whose example is the day once.
                let kind = LoadErrorKind::Repeated {
                    id: day.0.name().to_owned(),
                };
                cx.error(node.start(), kind);
                return None;
            }
            seen.push(day.0);
        }
        seen.sort();
        Some(Self(seen))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Day>()),
            ("minItems", Json::from(1)),
            ("uniqueItems", Json::from(true)),
            (
                "description",
                Json::from("The local days the shift starts on, each once."),
            ),
        ])
    }
}

impl Encode for Days {
    fn encode(&self) -> Json {
        Json::Array(self.0.iter().map(|d| Json::from(d.name())).collect())
    }
}

/// `holidays`: each date once, sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Holidays(Vec<Date>);

impl Decode for Holidays {
    const EXPECTED: &'static str = "a list of dates such as `[\"2026-04-03\"]`";
    const EXAMPLE: &'static str = "[\"2026-04-03\"]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(_) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let dates = Vec::<Date>::decode(node, cx)?;
        let mut seen: Vec<Date> = Vec::new();
        for date in &dates {
            if seen.contains(date) {
                // At the list, whose example is the date once, quoted.
                let kind = LoadErrorKind::Repeated {
                    id: format!("\"{date}\""),
                };
                cx.error(node.start(), kind);
                return None;
            }
            seen.push(*date);
        }
        seen.sort();
        Some(Self(seen))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Date>()),
            ("uniqueItems", Json::from(true)),
            (
                "description",
                Json::from(
                    "Local dates on which no shift starts: a shift begun the day before \
                     runs in full.",
                ),
            ),
        ])
    }
}

impl Encode for Holidays {
    fn encode(&self) -> Json {
        Json::Array(self.0.iter().map(|d| Json::from(d.to_string())).collect())
    }
}

/// How a planned stop counts in OEE (ADR-0041 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CountsAs {
    /// Planned downtime: the followers are `off`, outside planned time.
    PlannedDowntime,
    /// A loss: the followers are `stopped`, inside planned time.
    Loss,
}

impl CountsAs {
    const ALL: [Self; 2] = [Self::PlannedDowntime, Self::Loss];

    const fn as_str(self) -> &'static str {
        match self {
            Self::PlannedDowntime => "planned_downtime",
            Self::Loss => "loss",
        }
    }
}

impl Decode for CountsAs {
    const EXPECTED: &'static str = "how the stop counts in OEE: planned_downtime or loss";
    const EXAMPLE: &'static str = "loss";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Some(found) = Self::ALL.into_iter().find(|c| c.as_str() == text) {
            return Some(found);
        }
        let kind = LoadErrorKind::UnknownValue {
            what: "counts_as",
            found: text.clone(),
            allowed: Self::ALL.iter().map(|c| c.as_str().to_owned()).collect(),
            suggestion: Self::ALL
                .iter()
                .find(|c| c.as_str().starts_with(text.as_str()) && !text.is_empty())
                .map(|c| c.as_str().to_owned()),
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            (
                "enum",
                Json::Array(Self::ALL.iter().map(|c| Json::from(c.as_str())).collect()),
            ),
            (
                "description",
                Json::from(
                    "How the stop counts in OEE: `planned_downtime` (the default), outside \
                     planned time like a break, its followers `off`; or `loss`, inside \
                     planned time, its followers `stopped`.",
                ),
            ),
        ])
    }
}

impl Encode for CountsAs {
    fn encode(&self) -> Json {
        Json::from(self.as_str())
    }
}

/// A planned stop's name: of the component-id form, at most 255 bytes.
struct StopName(String);

impl Decode for StopName {
    const EXPECTED: &'static str = "a planned stop's name such as `clean`";
    const EXAMPLE: &'static str = "clean";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if ModelId::new(text).is_none() || text.len() > MAX_NAME_BYTES {
            let kind = LoadErrorKind::InvalidId {
                what: "planned stop name",
                found: text.clone(),
            };
            cx.error(node.start(), kind);
            return None;
        }
        Some(Self(text.clone()))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<taktsim_model::ComponentRef>()
            .with("maxLength", &255_u32)
            .with(
                "description",
                &"The stop's name, as a component id; once per pattern entry. The same name \
                  in two entries is the same stop on other days, and shares its streams.",
            )
    }
}

/// A planned stop's chance: above 0 % and at most 100 %.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StopChance(Ratio);

impl Decode for StopChance {
    const EXPECTED: &'static str = "a percentage above 0% and at most 100%, such as `30%`";
    const EXAMPLE: &'static str = "30%";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let share = Ratio::decode(node, cx)?;
        if share.as_percent() <= 0.0 || share.as_percent() > 100.0 {
            cx.not_allowed(
                node,
                share.to_string(),
                "a percentage above 0% and at most 100%: the share of the shift's \
                 occurrences in which the stop happens",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(share))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Ratio>().with(
            "description",
            &"The share of the shift's occurrences in which the stop happens, above 0% and \
              at most 100%, written with its unit. Absent, 100%.",
        )
    }
}

/// When in its window a stop begins: a bounded distribution, which the schema states;
/// the rule that refuses another is in [`PlannedStopSpec`]'s read, with the window's
/// length in its example.
struct StopStart(Distribution);

impl Decode for StopStart {
    const EXPECTED: &'static str = "a constant, or a `uniform` or `triangular` distribution";
    const EXAMPLE: &'static str = "{dist: uniform, min: 0s, max: 30min}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Distribution::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let duration = schemas.of::<SimDuration>();
        let dist = |name: &str, keys: &[&str]| {
            let mut properties = vec![("dist", Json::object([("const", Json::from(name))]))];
            properties.extend(keys.iter().map(|k| (*k, duration.clone())));
            let mut required = vec![Json::from("dist")];
            required.extend(keys.iter().map(|k| Json::from(*k)));
            Json::object([
                ("type", Json::from("object")),
                ("additionalProperties", Json::from(false)),
                ("properties", Json::object(properties)),
                ("required", Json::Array(required)),
            ])
        };
        Json::object([
            (
                "oneOf",
                Json::Array(vec![
                    duration.clone(),
                    dist("uniform", &["min", "max"]),
                    dist("triangular", &["min", "mode", "max"]),
                ]),
            ),
            (
                "description",
                Json::from(
                    "When in its window the stop begins, from the window's start: a constant, \
                     or a `uniform` or `triangular` distribution, at most the window's length. \
                     Absent, uniform over the whole window.",
                ),
            ),
        ])
    }
}

/// A planned stop as written (ADR-0041): it begins in `window`, `after` its start,
/// lasts `duration`, happens with `chance` and counts in OEE as `counts_as` says.
/// Written defaults stay written (ADR-0022 §1, N1).
#[derive(Debug, Clone, PartialEq)]
struct PlannedStopSpec {
    stop: String,
    window: Break,
    after: Option<Distribution>,
    duration: Distribution,
    chance: Option<Ratio>,
    counts_as: Option<CountsAs>,
}

impl PlannedStopSpec {
    /// How it counts in OEE: planned downtime when not written.
    fn counts(&self) -> CountsAs {
        self.counts_as.unwrap_or(CountsAs::PlannedDowntime)
    }

    /// Whether its chance is drawn: written below 100 %.
    fn draws_chance(&self) -> bool {
        self.chance.is_some_and(|c| c.as_percent() < 100.0)
    }

    /// Whether its start in the window is drawn: absent (uniform) or not a constant.
    fn draws_after(&self) -> bool {
        !matches!(self.after, Some(Distribution::Constant(_)))
    }

    /// Whether its duration is drawn.
    fn draws_duration(&self) -> bool {
        !matches!(self.duration, Distribution::Constant(_))
    }

    /// Whether it draws anything.
    fn draws_random(&self) -> bool {
        self.draws_chance() || self.draws_after() || self.draws_duration()
    }

    /// The window's length on the clock, in minutes.
    fn window_minutes(&self) -> u32 {
        forward(self.window.from, self.window.to)
    }

    /// The distribution of its start in the window: as written, or uniform over the
    /// whole window, which is the same as writing that uniform (ADR-0041 §12).
    fn after_distribution(&self) -> Distribution {
        self.after.unwrap_or(Distribution::Uniform {
            min: SimDuration::ZERO,
            max: minutes(self.window_minutes()),
        })
    }
}

/// `minutes` as a duration.
fn minutes(minutes: u32) -> SimDuration {
    SimDuration::from_nanos(u64::from(minutes) * NANOS_PER_MINUTE)
}

impl Record for PlannedStopSpec {
    const EXPECTED: &'static str = "a planned stop with `stop`, `window` and `duration`, and optionally `after`, \
         `chance` and `counts_as`";
    const EXAMPLE: &'static str =
        "{stop: clean, window: {from: \"12:00\", to: \"15:20\"}, duration: 20min}";
    const SCHEMA_NAME: Option<&'static str> = Some("PlannedStop");
    const DESCRIPTION: Option<&'static str> = Some(
        "A planned stop at a varying time: in each occurrence of its shift it \
         happens with `chance`, begins `after` the start of its `window` (uniform over the \
         window when absent; a constant, `uniform` or `triangular`), lasts `duration`, cut \
         at the shift's end, and counts in OEE as `counts_as` says.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let stop = fields.required::<StopName>("stop");
        let window = fields.required::<Break>("window");
        let after = fields.optional::<StopStart>("after");
        let duration = fields.required::<Distribution>("duration");
        let chance = fields.optional::<StopChance>("chance");
        let counts_as = fields.optional::<CountsAs>("counts_as");
        let spec = Self {
            stop: stop?.0,
            window: window?,
            after: after?.map(|a| a.0),
            duration: duration?,
            chance: chance?.map(|c| c.0),
            counts_as: counts_as?,
        };
        if spec.duration == Distribution::Constant(SimDuration::ZERO) {
            let node = fields.entry("duration").map(|e| e.value().clone());
            if let Some(node) = node {
                fields
                    .decoder()
                    .within(Segment::Key("duration".to_owned()), |cx| {
                        cx.not_allowed(
                            &node,
                            "0s",
                            "a duration above zero, or a distribution: a stop of no time is no \
                         stop",
                            "20min",
                        );
                    });
            }
            return None;
        }
        if let Some(after) = spec.after {
            let bounded = matches!(
                after,
                Distribution::Constant(_)
                    | Distribution::Uniform { .. }
                    | Distribution::Triangular { .. }
            );
            if !bounded {
                let node = fields.entry("after").map(|e| e.value().clone());
                if let Some(node) = node {
                    let length = spec.window_minutes();
                    fields
                        .decoder()
                        .within(Segment::Key("after".to_owned()), |cx| {
                            cx.not_allowed(
                                &node,
                                "an unbounded distribution",
                                "a constant, or a `uniform` or `triangular` distribution: the \
                             stop begins inside its window",
                                format!("{{dist: uniform, min: 0s, max: {length}min}}"),
                            );
                        });
                }
                return None;
            }
        }
        Some(spec)
    }
}

impl Encode for PlannedStopSpec {
    fn encode(&self) -> Json {
        Json::object([])
            .with("stop", &Json::from(self.stop.as_str()))
            .with("window", &self.window)
            .with_optional("after", self.after.as_ref())
            .with("duration", &self.duration)
            .with_optional("chance", self.chance.as_ref())
            .with_optional("counts_as", self.counts_as.as_ref())
    }
}

/// `planned_stops`: at least one, at most 65,535, each name once (ADR-0041 §11). The
/// written order stays: a stop's position is in the trace and in `--set` paths.
#[derive(Debug, Clone, PartialEq)]
struct PlannedStops(Vec<PlannedStopSpec>);

impl Decode for PlannedStops {
    const EXPECTED: &'static str = "a list of planned stops";
    const EXAMPLE: &'static str =
        "[{stop: clean, window: {from: \"12:00\", to: \"15:20\"}, duration: 20min}]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a shift's planned stops",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        if items.len() > MAX_ENTRIES {
            cx.not_allowed(
                node,
                format!("{} planned stops", items.len()),
                format!("at most {MAX_ENTRIES} planned stops in one pattern entry"),
                Self::EXAMPLE,
            );
            return None;
        }
        let stops = Vec::<PlannedStopSpec>::decode(node, cx)?;
        let mut seen: Vec<&str> = Vec::new();
        for stop in &stops {
            if seen.contains(&stop.stop.as_str()) {
                // At the list, whose example is each name once.
                let kind = LoadErrorKind::Repeated {
                    id: stop.stop.clone(),
                };
                cx.error(node.start(), kind);
                return None;
            }
            seen.push(&stop.stop);
        }
        Some(Self(stops))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<PlannedStopSpec>()),
            ("minItems", Json::from(1)),
            (
                "description",
                Json::from(
                    "Planned stops at varying times in this shift, each at most once per \
                     occurrence, in the order written.",
                ),
            ),
        ])
    }
}

impl Encode for PlannedStops {
    fn encode(&self) -> Json {
        Json::Array(self.0.iter().map(Encode::encode).collect())
    }
}

/// Minutes from `from` to `to` forward on the clock face, 1 to 1,440: a `to` at or
/// before `from` is the next day.
pub(crate) fn forward(from: TimeOfDay, to: TimeOfDay) -> u32 {
    let (a, b) = (u32::from(from.minutes()), u32::from(to.minutes()));
    if b > a {
        b - a
    } else {
        b + MINUTES_PER_DAY - a
    }
}

/// Minutes from `from` to `at`, 0 to 1,439: the first `at` at or after `from`.
fn since(from: TimeOfDay, at: TimeOfDay) -> u32 {
    (u32::from(at.minutes()) + MINUTES_PER_DAY - u32::from(from.minutes())) % MINUTES_PER_DAY
}

/// One entry of `pattern`. Breaks are kept in the order they occur, each as minutes
/// from the shift's start; planned stops in the order written.
#[derive(Debug, Clone, PartialEq)]
struct PatternEntry {
    shift: String,
    days: Days,
    from: TimeOfDay,
    to: TimeOfDay,
    breaks: Vec<Break>,
    planned_stops: Option<PlannedStops>,
}

impl PatternEntry {
    /// The shift's length in minutes.
    fn length(&self) -> u32 {
        forward(self.from, self.to)
    }

    /// Its planned stops, in the order written; none if it has no `planned_stops`.
    fn stops(&self) -> &[PlannedStopSpec] {
        self.planned_stops.as_ref().map_or(&[], |s| s.0.as_slice())
    }

    /// Checks each planned stop against the shift: its window inside it, from its
    /// start, and a constant or largest start inside the window (ADR-0041 §2, §11).
    fn check_stops(&self, fields: &mut Fields<'_, '_>) -> bool {
        let length = self.length();
        let items: Vec<&Node> = match fields.entry("planned_stops").map(|e| e.value().value()) {
            Some(Value::List(items)) => items.iter().collect(),
            _ => return true,
        };
        for (k, stop) in self.stops().iter().enumerate() {
            let Some(&item) = items.get(k) else { continue };
            let key = |name: &str| match item.value() {
                Value::Map(entries) => entries
                    .iter()
                    .find(|e| e.key() == name)
                    .map(|e| e.value().clone()),
                Value::Null
                | Value::Bool(_)
                | Value::Int(_)
                | Value::Float(_)
                | Value::Str(_)
                | Value::List(_) => None,
            };
            let begin = since(self.from, stop.window.from);
            let span = stop.window_minutes();
            let refusal = if stop.window.from == stop.window.to {
                Some((
                    "window",
                    format!("a window from {} to {}", stop.window.from, stop.window.to),
                    "a window whose `to` differs from its `from`".to_owned(),
                    inside_example(self.from, length),
                ))
            } else if begin + span > length {
                Some((
                    "window",
                    format!(
                        "a window from {} to {} in a shift from {} to {}",
                        stop.window.from, stop.window.to, self.from, self.to
                    ),
                    "a window inside its shift: from the shift's start at the earliest, to \
                     its end at the latest"
                        .to_owned(),
                    inside_example(self.from, length),
                ))
            } else {
                let largest = match stop.after {
                    Some(Distribution::Constant(c)) => Some(c),
                    Some(
                        Distribution::Uniform { max, .. } | Distribution::Triangular { max, .. },
                    ) => Some(max),
                    Some(_) | None => None,
                };
                let window = minutes(span);
                match largest {
                    Some(largest) if largest > window => Some((
                        "after",
                        format!("{largest} after the window's start"),
                        format!(
                            "at most the window's length, {span}min: the stop begins inside \
                             its window"
                        ),
                        if matches!(stop.after, Some(Distribution::Constant(_))) {
                            format!("{span}min")
                        } else {
                            format!("{{dist: uniform, min: 0s, max: {span}min}}")
                        },
                    )),
                    Some(at_end)
                        if at_end == window
                            && begin + span == length
                            && matches!(stop.after, Some(Distribution::Constant(_))) =>
                    {
                        Some((
                            "after",
                            format!("{at_end}, the shift's end"),
                            "a start before the shift's end: a stop that begins as its shift \
                             ends never has time"
                                .to_owned(),
                            format!("{}min", span.saturating_sub(1).max(1)),
                        ))
                    }
                    Some(_) | None => None,
                }
            };
            if let Some((field, found, allowed, example)) = refusal {
                let at = key(field).unwrap_or_else(|| item.clone());
                fields
                    .decoder()
                    .within(Segment::Key("planned_stops".to_owned()), |cx| {
                        cx.within(Segment::Index(k), |cx| {
                            cx.within(Segment::Key(field.to_owned()), |cx| {
                                cx.not_allowed(&at, found, allowed, example);
                            });
                        });
                    });
                return false;
            }
        }
        true
    }
}

/// A shift's name: of the component-id form, at most 255 bytes.
struct ShiftName(String);

impl Decode for ShiftName {
    const EXPECTED: &'static str = "a shift name such as `early`";
    const EXAMPLE: &'static str = "early";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if ModelId::new(text).is_none() || text.len() > MAX_NAME_BYTES {
            let kind = LoadErrorKind::InvalidId {
                what: "shift name",
                found: text.clone(),
            };
            cx.error(node.start(), kind);
            return None;
        }
        Some(Self(text.clone()))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        // A component id's form, and at most 255 bytes.
        schemas
            .of::<taktsim_model::ComponentRef>()
            .with("maxLength", &255_u32)
            .with(
                "description",
                &"The shift's name, as a component id; several entries may share it.",
            )
    }
}

impl Record for PatternEntry {
    const EXPECTED: &'static str = "a pattern entry with `shift`, `days`, `from` and `to`";
    const EXAMPLE: &'static str =
        "{shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\"}";
    const SCHEMA_NAME: Option<&'static str> = Some("ShiftPatternEntry");
    const DESCRIPTION: Option<&'static str> = Some(
        "One shift of the week: the days it starts on, its local start and end (an end at \
         or before the start is the next day) and its breaks.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let shift = fields.required::<ShiftName>("shift");
        let days = fields.required::<Days>("days");
        let from = fields.required::<TimeOfDay>("from");
        let to = fields.required::<TimeOfDay>("to");
        let breaks = fields.optional::<Vec<Break>>("breaks");
        let planned_stops = fields.optional::<PlannedStops>("planned_stops");
        let mut entry = Self {
            shift: shift?.0,
            days: days?,
            from: from?,
            to: to?,
            breaks: breaks?.unwrap_or_default(),
            planned_stops: planned_stops?,
        };
        let node = fields.node()?;
        if entry.from == entry.to {
            fields.decoder().not_allowed(
                node,
                format!("from {} to {}", entry.from, entry.to),
                "a shift whose `to` differs from its `from`; a day-long shift is two \
                 entries, `00:00` to `12:00` and `12:00` to `00:00`",
                "{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}",
            );
            return None;
        }
        let break_nodes: Vec<&Node> = match fields.entry("breaks").map(|e| e.value().value()) {
            Some(Value::List(items)) => items.iter().collect(),
            _ => Vec::new(),
        };
        if let Some((k, kind)) = broken_break((entry.from, entry.to), &entry.breaks) {
            let at = break_nodes.get(k).copied().unwrap_or(node);
            fields
                .decoder()
                .within(Segment::Key("breaks".to_owned()), |cx| {
                    cx.within(Segment::Index(k), |cx| cx.error(at.start(), kind));
                });
            return None;
        }
        let from = entry.from;
        entry.breaks.sort_by_key(|b| since(from, b.from));
        if !entry.check_stops(fields) {
            return None;
        }
        Some(entry)
    }
}

/// The first of `breaks` that a shift with these hours cannot have, with why: each lies
/// strictly inside it, and no two overlap.
pub(crate) fn broken_break(
    (from, to): (TimeOfDay, TimeOfDay),
    breaks: &[Break],
) -> Option<(usize, LoadErrorKind)> {
    let length = forward(from, to);
    let spans: Vec<(u32, u32)> = break_spans(from, breaks).collect();
    for (k, (&(begin, end), b)) in spans.iter().zip(breaks).enumerate() {
        if begin == 0 || end >= length {
            let kind = LoadErrorKind::NotAllowed {
                found: format!(
                    "a break from {} to {} in a shift from {from} to {to}",
                    b.from, b.to
                ),
                allowed: "a break that starts after its shift starts and ends before it ends; \
                          a break at either end is a shorter shift"
                    .to_owned(),
                example: inside_example(from, length),
            };
            return Some((k, kind));
        }
    }
    // In the order they occur; then no break may start before the one before ends.
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&k| spans[k].0);
    for pair in order.windows(2) {
        let (before, later) = (pair[0], pair[1]);
        if spans[later].0 < spans[before].1 {
            let k = before.max(later);
            let (b, o) = (breaks[k], breaks[before.min(later)]);
            let kind = LoadErrorKind::Overlap {
                found: format!("the break from {} to {}", b.from, b.to),
                other: format!("the break from {} to {}", o.from, o.to),
                example: format!(
                    "{{from: \"{}\", to: \"{}\"}}",
                    breaks[before].to,
                    add_minutes(breaks[before].to, 15)
                ),
            };
            return Some((k, kind));
        }
    }
    None
}

/// Each of `breaks` as minutes from `from`, its shift's start: begin and end.
pub(crate) fn break_spans(
    from: TimeOfDay,
    breaks: &[Break],
) -> impl Iterator<Item = (u32, u32)> + '_ {
    breaks.iter().map(move |b| {
        let begin = since(from, b.from);
        (begin, begin + forward(b.from, b.to))
    })
}

/// `from` plus `minutes`, on the clock face.
fn add_minutes(from: TimeOfDay, minutes: u32) -> TimeOfDay {
    let at = (u32::from(from.minutes()) + minutes) % MINUTES_PER_DAY;
    TimeOfDay::from_minutes(u16::try_from(at).unwrap_or(0)).unwrap_or(TimeOfDay::MIDNIGHT)
}

/// A break inside a shift starting at `from` and lasting `length` minutes, as an
/// example: a quarter of an hour from its middle, or less in a short shift.
fn inside_example(from: TimeOfDay, length: u32) -> String {
    let begin = (length / 2).max(1);
    let span = 15.min(length.saturating_sub(begin + 1)).max(1);
    format!(
        "{{from: \"{}\", to: \"{}\"}}",
        add_minutes(from, begin),
        add_minutes(from, begin + span)
    )
}

impl Encode for PatternEntry {
    fn encode(&self) -> Json {
        let value = Json::object([])
            .with("shift", &Json::from(self.shift.as_str()))
            .with("days", &self.days)
            .with("from", &self.from)
            .with("to", &self.to);
        let value = if self.breaks.is_empty() {
            value
        } else {
            value.with("breaks", &self.breaks)
        };
        value.with_optional("planned_stops", self.planned_stops.as_ref())
    }
}

/// `pattern`: at least one entry, at most 65,535, no two overlapping on the week.
#[derive(Debug, Clone, PartialEq)]
struct Pattern(Vec<PatternEntry>);

impl Decode for Pattern {
    const EXPECTED: &'static str = "a list of pattern entries";
    const EXAMPLE: &'static str =
        "[{shift: early, days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\"}]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a calendar's pattern",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        if items.len() > MAX_ENTRIES {
            cx.not_allowed(
                node,
                format!("{} entries", items.len()),
                format!("at most {MAX_ENTRIES} entries"),
                Self::EXAMPLE,
            );
            return None;
        }
        let entries = Vec::<PatternEntry>::decode(node, cx)?;
        // Every span on the week, from Monday 00:00, Sunday's night running into
        // Monday: sorted by start, none may begin before the one before ends.
        let mut spans: Vec<(u32, u32, usize, Weekday)> = Vec::new();
        for (j, entry) in entries.iter().enumerate() {
            for &day in &entry.days.0 {
                let begin =
                    u32::from(day.index()) * MINUTES_PER_DAY + u32::from(entry.from.minutes());
                spans.push((begin, begin + entry.length(), j, day));
            }
        }
        spans.sort_unstable();
        let pairs = spans.windows(2).map(|w| (w[0], w[1], 0)).chain(
            spans.last().zip(spans.first()).and_then(|(last, first)| {
                (spans.len() > 1 || last.1 > MINUTES_PER_WEEK).then_some((*last, *first, 1))
            }),
        );
        for (before, later, wrap) in pairs {
            let later_begin = later.0 + wrap * MINUTES_PER_WEEK;
            if later_begin < before.1 && !(wrap == 1 && before.2 == later.2 && before.3 == later.3)
            {
                let (j, other, day) = if before.2 >= later.2 {
                    (before.2, later, before.3)
                } else {
                    (later.2, before, later.3)
                };
                let entry = &entries[j];
                let o = &entries[other.2];
                let days: Vec<&str> = entry.days.0.iter().map(|d| d.name()).collect();
                let kind = LoadErrorKind::Overlap {
                    found: format!(
                        "`{}` on {day}, from {} to {}",
                        entry.shift, entry.from, entry.to
                    ),
                    other: format!("`{}` on {}, from {} to {}", o.shift, other.3, o.from, o.to),
                    // The entry, starting when the other ends.
                    example: format!(
                        "{{shift: {}, days: [{}], from: \"{}\", to: \"{}\"}}",
                        entry.shift,
                        days.join(", "),
                        o.to,
                        entry.to
                    ),
                };
                cx.within(Segment::Index(j), |cx| cx.error(items[j].start(), kind));
                return None;
            }
        }
        Some(Self(entries))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<PatternEntry>()),
            // At most `MAX_ENTRIES`: the loader says so; the schema's keywords stay
            // the ones every checker of ours reads.
            ("minItems", Json::from(1)),
        ])
    }
}

impl Encode for Pattern {
    fn encode(&self) -> Json {
        Json::Array(self.0.iter().map(Encode::encode).collect())
    }
}

/// A shift calendar (ADR-0037 §2): the shifts of the week in local time, and the
/// local dates on which none starts. A component with no edges; `shifts:` names the
/// components that follow it.
///
/// ```
/// use taktsim_components::ShiftCalendar;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     r#"
/// format: "1.0"
/// model: {name: m}
/// experiment: {type: terminating, horizon: 7d, start: "2026-03-23T00:00:00+01:00"}
/// components:
///   - {id: source, type: Source, interarrival: 1min}
///   - {id: sink, type: Sink}
///   - id: two-shift
///     type: ShiftCalendar
///     pattern:
///       - {shift: early, days: [fri, mon], from: "06:00", to: "14:00"}
///     holidays: ["2026-04-03"]
/// flow: [[source, sink]]
/// "#,
///     Format::Yaml,
/// )?;
/// assert!(model.canonical_json().contains(r#""days":["mon","fri"]"#));
/// assert!(model.document().components()[2].params::<ShiftCalendar>().is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ShiftCalendar {
    pattern: Pattern,
    holidays: Option<Holidays>,
}

impl Encode for ShiftCalendar {
    fn encode(&self) -> Json {
        Json::object([])
            .with("pattern", &self.pattern)
            .with_optional("holidays", self.holidays.as_ref())
    }
}

impl ComponentParams for ShiftCalendar {
    const TYPE: &'static str = "ShiftCalendar";
    const EXAMPLE: &'static str = "{id: two-shift, type: ShiftCalendar, pattern: [{shift: early, \
         days: [mon, tue, wed, thu, fri], from: \"06:00\", to: \"14:00\"}]}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let pattern = fields.required::<Pattern>("pattern");
        let holidays = fields.optional::<Holidays>("holidays");
        Some(Self {
            pattern: pattern?,
            holidays: holidays?,
        })
    }
}

impl ComponentType<Flow> for ShiftCalendar {
    const PORTS: Ports = Ports::None;
    const STATES: &'static [&'static str] = &CalendarState::NAMES;
    const CREATION: Creation = Creation::Never;
    const CALENDAR: bool = true;
    const SUMMARY: &'static [&'static str] = &["pattern", "holidays"];

    fn places(&self) -> u32 {
        1
    }

    /// A calendar draws only for a planned stop with a random chance, start or
    /// duration (ADR-0041 §3).
    fn draws_random(&self) -> bool {
        let Self {
            pattern,
            holidays: _,
        } = self;
        pattern
            .0
            .iter()
            .any(|e| e.stops().iter().any(PlannedStopSpec::draws_random))
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let Some(plan) = wiring.shared().calendar(wiring.id()).cloned() else {
            // The domain's check refuses a calendar without a start first.
            let mut findings = Findings::new();
            findings.error(
                &Place::new(None, Location::new(1, 1)),
                &FieldPath::from(vec![
                    Segment::Key("experiment".to_owned()),
                    Segment::Key("start".to_owned()),
                ]),
                missing_start(),
            );
            return Err(match findings.finish() {
                Err(errors) => BuildError::Model(Box::new(errors)),
                Ok(()) => BuildError::WrongParameters {
                    path: wiring.path().clone(),
                    type_name: Self::TYPE.to_owned(),
                    example: Self::EXAMPLE,
                },
            });
        };
        let sampler = |distribution: &Distribution| {
            distribution
                .sampler()
                .map_err(|source| BuildError::Distribution {
                    path: wiring.path().clone(),
                    source: Box::new(source),
                })
        };
        let mut draws = Vec::with_capacity(self.pattern.0.len());
        for entry in &self.pattern.0 {
            let mut stops = Vec::with_capacity(entry.stops().len());
            for spec in entry.stops() {
                let value_of = |distribution: &Distribution| {
                    if let Distribution::Constant(value) = distribution {
                        Ok(Drawn::Constant(*value))
                    } else {
                        sampler(distribution).map(Drawn::Random)
                    }
                };
                stops.push(StopDraw {
                    name: spec.stop.clone(),
                    chance: spec
                        .draws_chance()
                        .then(|| spec.chance.map_or(1.0, Ratio::as_fraction)),
                    after: value_of(&spec.after_distribution())?,
                    duration: value_of(&spec.duration)?,
                    counts: spec.counts(),
                });
            }
            draws.push(stops);
        }
        let points = plan
            .segments
            .iter()
            .map(|s| Point {
                at: s.at,
                note: s.note,
                condition: Condition::of(s.note.state()),
                edges: Vec::new(),
            })
            .collect();
        Ok(Box::new(CalendarBehaviour {
            names: self.pattern.0.iter().map(|e| e.shift.clone()).collect(),
            draws,
            told: if plan.starts_off() {
                Condition::Off
            } else {
                Condition::Working
            },
            noted: None,
            points,
            plan,
            drawn: 0,
            streams: BTreeMap::new(),
            taken: Vec::new(),
            followers: Vec::new(),
            at: 0,
            clock_end: wiring.clock_end().clone(),
            next: None,
        }))
    }
}

/// One shift of a run: an occurrence of a pattern entry on a local date (ADR-0037 §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Occurrence {
    /// Its entry in the pattern.
    pub(crate) entry: u16,
    /// The local date it starts on.
    pub(crate) date: Date,
    /// Its start and end.
    pub(crate) from: Timestamp,
    pub(crate) to: Timestamp,
    /// Its breaks, in order, none of zero length.
    pub(crate) breaks: Vec<(Timestamp, Timestamp)>,
    /// The window of each of its entry's planned stops, in the order written.
    pub(crate) stops: Vec<StopWindow>,
}

/// Where a planned stop of one shift may begin (ADR-0041 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StopWindow {
    /// The window's start on the local clock, its date and time of day, to which the
    /// drawn start is added before G1 places it.
    pub(crate) local_from: (Date, TimeOfDay),
    /// The window's start and end, as G1 places them.
    pub(crate) from: Timestamp,
    pub(crate) to: Timestamp,
}

/// The shifts of a calendar that meet a run, and the first boundary after it.
#[derive(Debug, Clone)]
pub(crate) struct Expansion {
    /// The shifts whose window meets the run's, numbered by position.
    pub(crate) shifts: Vec<Occurrence>,
    /// The first shift that starts at the run's end or later, if any comes.
    pub(crate) after: Option<Occurrence>,
}

/// More shifts meet the run than a result lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooManyShifts {
    /// How many, counted to one past the limit.
    pub(crate) count: u64,
    /// The longest horizon that fits: the start of the first shift past the limit.
    pub(crate) longest: SimDuration,
}

impl ShiftCalendar {
    /// The names of its entries, in pattern order.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.pattern.0.iter().map(|e| e.shift.as_str())
    }

    /// The entry at `place` of its pattern: its shift's name, and its usual hours.
    pub(crate) fn entry(&self, place: usize) -> Option<(&str, (TimeOfDay, TimeOfDay), &[Break])> {
        let entry = self.pattern.0.get(place)?;
        Some((&entry.shift, (entry.from, entry.to), &entry.breaks))
    }

    /// Whether it declares planned stops (ADR-0041 §8).
    pub(crate) fn has_planned_stops(&self) -> bool {
        self.pattern.0.iter().any(|e| !e.stops().is_empty())
    }

    /// Each of its planned stops by name, in pattern order and then as written, with
    /// whether it counts as a loss (ADR-0041 §5).
    pub(crate) fn stop_names(&self) -> impl Iterator<Item = (&str, bool)> {
        self.pattern.0.iter().flat_map(|e| {
            e.stops()
                .iter()
                .map(|s| (s.stop.as_str(), s.counts() == CountsAs::Loss))
        })
    }

    /// Whether one of its planned stops counts as a loss (ADR-0041 §5).
    pub(crate) fn has_loss_stops(&self) -> bool {
        self.pattern
            .0
            .iter()
            .any(|e| e.stops().iter().any(|s| s.counts() == CountsAs::Loss))
    }

    /// Whether `date` is a holiday.
    pub(crate) fn is_holiday(&self, date: Date) -> bool {
        self.holidays
            .as_ref()
            .is_some_and(|h| h.0.binary_search(&date).is_ok())
    }

    /// Its entries whose shift usually takes place on `date`: not on a holiday.
    pub(crate) fn usual(&self, date: Date) -> impl Iterator<Item = usize> + '_ {
        let weekday = (!self.is_holiday(date)).then(|| date.weekday());
        let entries = self.pattern.0.iter().enumerate();
        entries.filter_map(move |(j, entry)| entry.days.0.contains(&weekday?).then_some(j))
    }

    /// The shifts of `date` and its exceptions, in pattern order, none of zero length (G1).
    fn on(&self, date: Date, local: &LocalTime, dated: &Dated, out: &mut Vec<Occurrence>) {
        for (j, day) in dated.on(date, self) {
            let Some(entry) = self.pattern.0.get(j) else {
                continue;
            };
            // The local date and time `offset` minutes after `date`'s midnight.
            let reading = |offset: u32| {
                let days = i64::from(offset / MINUTES_PER_DAY);
                let minute = u16::try_from(offset % MINUTES_PER_DAY).unwrap_or(0);
                (
                    Date::from_days_since_epoch(date.days_since_epoch() + days),
                    TimeOfDay::from_minutes(minute).unwrap_or(TimeOfDay::MIDNIGHT),
                )
            };
            let at = |offset: u32| {
                let (day, time) = reading(offset);
                local.instant_of(day, time)
            };
            let (from, to) = (at(day.from), at(day.to));
            if from >= to {
                continue;
            }
            let breaks = day
                .breaks
                .iter()
                .map(|&(begin, end)| (at(begin), at(end)))
                .filter(|(begin, end)| begin < end)
                .collect();
            // A planned stop keeps its window, whatever the hours of the shift.
            let usual = u32::from(entry.from.minutes());
            let stops = entry
                .stops()
                .iter()
                .map(|spec| {
                    let begin = usual + since(entry.from, spec.window.from);
                    StopWindow {
                        local_from: reading(begin),
                        from: at(begin),
                        to: at(begin + spec.window_minutes()),
                    }
                })
                .collect();
            out.push(Occurrence {
                entry: u16::try_from(j).unwrap_or(u16::MAX),
                date,
                from,
                to,
                breaks,
                stops,
            });
        }
    }

    /// The shifts whose window meets the run from `start` over `horizon`, in time
    /// order, and the first shift start after it.
    ///
    /// # Errors
    ///
    /// [`TooManyShifts`] past [`MAX_SHIFTS`].
    pub(crate) fn expand(
        &self,
        local: &LocalTime,
        start: Timestamp,
        horizon: SimDuration,
        dated: &Dated,
    ) -> Result<Expansion, TooManyShifts> {
        let start_ns = i128::from(start.as_unix_nanos());
        let end_ns = start_ns + i128::from(horizon.as_nanos());
        let (first_date, _) = local.date_of(start);
        let end = Timestamp::from_unix_nanos(i64::try_from(end_ns).unwrap_or(i64::MAX));
        let (last_date, _) = local.date_of(end);
        let mut shifts = Vec::new();
        // An exception can let a shift over midnight begin on the day after its date.
        let mut date = first_date.previous().previous();
        let mut day = Vec::new();
        // Two dates more: where the clock goes back over midnight just before the end, the
        // next date has already begun once; a change of offset is below 48 hours.
        while date <= last_date.next().next() {
            day.clear();
            self.on(date, local, dated, &mut day);
            day.sort_by_key(|o| o.from);
            for occurrence in day.drain(..) {
                let from = i128::from(occurrence.from.as_unix_nanos());
                let to = i128::from(occurrence.to.as_unix_nanos());
                if from < end_ns && to > start_ns {
                    if shifts.len() as u64 >= MAX_SHIFTS {
                        let past = u64::try_from((from - start_ns).max(0)).unwrap_or(u64::MAX);
                        return Err(TooManyShifts {
                            count: MAX_SHIFTS + 1,
                            longest: SimDuration::from_nanos(past),
                        });
                    }
                    shifts.push(occurrence);
                }
            }
            date = date.next();
        }
        shifts.sort_by_key(|o| o.from);
        // The first shift after the run. A shift comes at least once a week, the first may
        // have begun already (above), and a holiday, an exception or a change of offset takes
        // one away.
        let holidays = self.holidays.as_ref().map_or(0, |h| h.0.len());
        let extra = 7 * (2 + holidays + dated.len() + LocalTime::MAX_CHANGES);
        let mut after = None;
        let mut date = last_date;
        for _ in 0..extra {
            day.clear();
            self.on(date, local, dated, &mut day);
            day.sort_by_key(|o| o.from);
            after = day
                .drain(..)
                .find(|o| i128::from(o.from.as_unix_nanos()) >= end_ns);
            if after.is_some() {
                break;
            }
            date = date.next();
        }
        Ok(Expansion { shifts, after })
    }
}

/// A planned stop that a run leaves out because it is due exactly when the run starts
/// (ADR-0041 §3), as [`stops_due_at_the_start`](crate::stops_due_at_the_start) finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct StopAtStart<'a> {
    /// The name of its shift.
    pub shift: &'a str,
    /// The place of its shift in the calendar's `pattern`, from 0.
    pub entry: usize,
    /// The name of the stop.
    pub stop: &'a str,
    /// Its place in the shift's `planned_stops`, from 0.
    pub index: usize,
    /// Its `after`, as written.
    pub after: SimDuration,
    /// An `after` a second longer, if the window has room for it: with it the stop can begin
    /// in the run.
    pub later: Option<SimDuration>,
}

impl ShiftCalendar {
    /// Its planned stops that are always due exactly at `start`, which a run over
    /// `horizon` leaves out (ADR-0041 §3). A stop with a random start is not among them:
    /// when it is due differs from run to run.
    pub(crate) fn stops_at_start(
        &self,
        local: &LocalTime,
        start: Timestamp,
        horizon: SimDuration,
        dated: &Dated,
    ) -> Vec<StopAtStart<'_>> {
        let Ok(expansion) = self.expand(local, start, horizon, dated) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (entry, pattern) in self.pattern.0.iter().enumerate() {
            for (index, spec) in pattern.stops().iter().enumerate() {
                let Some(Distribution::Constant(after)) = spec.after else {
                    continue;
                };
                // When the stop is due in each shift of this entry, `after` its window's
                // start, and the shift's hours: outside them it is never due, as where an
                // exception lets the shift begin later.
                let due = |after: SimDuration| {
                    expansion
                        .shifts
                        .iter()
                        .filter(move |o| usize::from(o.entry) == entry)
                        .filter_map(move |o| Some((o.stops.get(index)?, o)))
                        .filter(|(window, _)| window.from < window.to)
                        .map(move |(window, o)| {
                            let (day, time) = window.local_from;
                            (local.instant_after(day, time, after), o.from, o.to)
                        })
                };
                if !due(after).any(|(at, from, to)| at == start && from <= at && at < to) {
                    continue;
                }
                let second = after.as_nanos().saturating_add(NANOS_PER_SECOND);
                let later = Some(SimDuration::from_nanos(second))
                    .filter(|later| *later <= minutes(spec.window_minutes()))
                    .filter(|later| due(*later).all(|(at, _, to)| at < to));
                found.push(StopAtStart {
                    shift: &pattern.shift,
                    entry,
                    stop: &spec.stop,
                    index,
                    after,
                    later,
                });
            }
        }
        found
    }
}

/// When a planned stop of a calendar may come in one of its shifts (ADR-0041 §2), in
/// nanoseconds of simulation time: a run draws the moment and the length.
///
/// ```
/// let clean = taktsim_components::PlannedStopTime { from: 0, to: 90, longest: 30 };
/// assert!(clean.longest <= clean.to - clean.from);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedStopTime {
    /// The earliest that it begins.
    pub from: u64,
    /// The latest that it ends.
    pub to: u64,
    /// The longest that it takes.
    pub longest: u64,
}

/// One stretch of a calendar's run: from when, its state, and its shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stretch {
    /// Nanoseconds from time zero; the first is 0.
    pub(crate) at: u64,
    pub(crate) note: CalendarStateNote,
}

/// One shift of a calendar's run, in nanoseconds from time zero, for drawing its
/// planned stops when it begins (ADR-0041 §3).
#[derive(Debug, Clone)]
pub(crate) struct PlanShift {
    /// Its entry in the pattern.
    entry: u16,
    /// Its start, negative for a shift already under way at time zero, and its end.
    from: i128,
    to: i128,
    /// The window of each planned stop of its entry, as start and end from time zero,
    /// and the window's start on the local clock.
    stops: Vec<((Date, TimeOfDay), i128, i128)>,
}

/// What a calendar does in a run: its stretches from time zero, and the boundary
/// after the run.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    /// From time zero, each different from the one before; the first at 0.
    pub(crate) segments: Vec<Stretch>,
    /// The components that follow it, in the order of `shifts`, then `applies_to`.
    pub(crate) followers: Vec<String>,
    /// Its shifts that meet the run, in time order.
    shifts: Vec<PlanShift>,
    /// The run's local time, for placing a drawn start by G1.
    local: LocalTime,
    /// The instant of time zero, in nanoseconds since 1970.
    origin: i128,
}

impl Plan {
    /// When each planned stop of `calendar`, whose plan this is, may come in the run.
    pub(crate) fn planned_stops(&self, calendar: &ShiftCalendar) -> Vec<PlannedStopTime> {
        let time = |time: i128| u64::try_from(time.max(0)).unwrap_or(u64::MAX);
        let mut times = Vec::new();
        for shift in &self.shifts {
            let Some(entry) = calendar.pattern.0.get(usize::from(shift.entry)) else {
                continue;
            };
            for (spec, (_, begins, _)) in entry.stops().iter().zip(&shift.stops) {
                let (least, most) = spec.after_distribution().bounds();
                let most = most.unwrap_or_else(|| minutes(spec.window_minutes()));
                let from = (begins + i128::from(least.as_nanos())).max(shift.from);
                let latest = (begins + i128::from(most.as_nanos())).min(shift.to);
                let rest = shift.to - from;
                let longest = spec.duration.bounds().1;
                let longest = longest.map_or(rest, |time| rest.min(i128::from(time.as_nanos())));
                if longest > 0 && from <= latest {
                    times.push(PlannedStopTime {
                        from: time(from),
                        to: time((latest + longest).min(shift.to)),
                        longest: time(longest),
                    });
                }
            }
        }
        times
    }

    /// The stretches of `expansion` from `start`, read in `local` time.
    pub(crate) fn new(
        expansion: &Expansion,
        start: Timestamp,
        local: &LocalTime,
        followers: Vec<String>,
    ) -> Self {
        let start_ns = i128::from(start.as_unix_nanos());
        let signed = |t: Timestamp| i128::from(t.as_unix_nanos()) - start_ns;
        let rel = |t: Timestamp| u64::try_from(signed(t).max(0)).unwrap_or(u64::MAX);
        let off = CalendarStateNote::new(CalendarState::Off, None);
        let mut raw: Vec<(u64, Option<CalendarStateNote>)> = vec![(0, off)];
        let mut shifts = Vec::with_capacity(expansion.shifts.len());
        for (number, o) in expansion.shifts.iter().enumerate() {
            let shift = Some(ShiftRef {
                entry: o.entry,
                number: u32::try_from(number).unwrap_or(u32::MAX),
            });
            let working = CalendarStateNote::new(CalendarState::Working, shift);
            let resting = CalendarStateNote::new(CalendarState::Break, shift);
            raw.push((rel(o.from), working));
            for &(begin, end) in &o.breaks {
                raw.push((rel(begin), resting));
                raw.push((rel(end), working));
            }
            raw.push((rel(o.to), off));
            shifts.push(PlanShift {
                entry: o.entry,
                from: signed(o.from),
                to: signed(o.to),
                stops: o
                    .stops
                    .iter()
                    .map(|w| (w.local_from, signed(w.from), signed(w.to)))
                    .collect(),
            });
        }
        if let Some(after) = &expansion.after {
            let shift = Some(ShiftRef {
                entry: after.entry,
                number: u32::try_from(expansion.shifts.len()).unwrap_or(u32::MAX),
            });
            raw.push((
                rel(after.from),
                CalendarStateNote::new(CalendarState::Working, shift),
            ));
        }
        // A later stretch at the same time replaces the earlier: a shift that starts
        // as another ends, a break at time zero. Equal neighbours merge.
        let mut segments: Vec<Stretch> = Vec::new();
        for (at, note) in raw {
            let Some(note) = note else { continue };
            if let Some(last) = segments.last_mut()
                && last.at == at
            {
                last.note = note;
                if segments.len() > 1 && segments[segments.len() - 2].note == note {
                    segments.pop();
                }
                continue;
            }
            if segments.last().is_some_and(|last| last.note == note) {
                continue;
            }
            segments.push(Stretch { at, note });
        }
        Self {
            segments,
            followers,
            shifts,
            local: local.clone(),
            origin: start_ns,
        }
    }

    /// Whether the calendar's followers start off: not in working time at zero.
    pub(crate) fn starts_off(&self) -> bool {
        self.segments
            .first()
            .is_none_or(|s| s.note.state() != CalendarState::Working)
    }
}

/// What a calendar tells its followers they are (ADR-0041 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Condition {
    /// Working time.
    Working,
    /// Outside working time: between shifts, in a break, or in a planned stop that
    /// counts as planned downtime.
    Off,
    /// In a planned stop that counts as a loss, and in no break or downtime stop.
    Stopped,
}

impl Condition {
    /// The condition of a calendar state with no planned stop under way.
    const fn of(state: CalendarState) -> Self {
        match state {
            CalendarState::Working => Self::Working,
            CalendarState::Break | CalendarState::Off | CalendarState::PlannedStop => Self::Off,
        }
    }

    /// The one message that moves a follower from `self` to `to`, if they differ
    /// (ADR-0041 §4's table).
    const fn message_to(self, to: Self) -> Option<FlowMessage> {
        match (self, to) {
            (Self::Working | Self::Stopped, Self::Off) => Some(FlowMessage::OffBegins),
            (Self::Off, Self::Working) => Some(FlowMessage::OffEnds),
            (Self::Working | Self::Off, Self::Stopped) => Some(FlowMessage::StopBegins),
            (Self::Stopped, Self::Working) => Some(FlowMessage::StopEnds),
            (Self::Working, Self::Working)
            | (Self::Off, Self::Off)
            | (Self::Stopped, Self::Stopped) => None,
        }
    }
}

/// A planned stop begins or ends: its entry, its position, and which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edge {
    entry: u16,
    stop: u16,
    begins: bool,
}

/// One boundary of a calendar's run: its state from then, what its followers are, and
/// the planned stops that begin or end there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Point {
    at: u64,
    note: CalendarStateNote,
    condition: Condition,
    edges: Vec<Edge>,
}

/// A value of a planned stop: a constant, which draws nothing, or drawn.
enum Drawn {
    Constant(SimDuration),
    Random(DurationDistribution),
}

impl Drawn {
    const fn is_random(&self) -> bool {
        matches!(self, Self::Random(_))
    }

    /// The value: the constant, or a draw from `stream`; `None` past the clock.
    fn value(
        &self,
        stream: Option<&mut Stream>,
        name: &str,
    ) -> Result<Option<SimDuration>, ComponentError> {
        match self {
            Self::Constant(value) => Ok(Some(*value)),
            Self::Random(distribution) => clock::draw(distribution, stream_of(stream, name)?),
        }
    }
}

/// How one planned stop is drawn, from its written keys.
struct StopDraw {
    name: String,
    /// The chance as a fraction, if it is drawn.
    chance: Option<f64>,
    /// The start in the window.
    after: Drawn,
    duration: Drawn,
    counts: CountsAs,
}

/// The streams of one stop name (ADR-0041 §3), each taken only if some entry with the
/// name draws it.
#[derive(Default)]
struct NameStreams {
    chance: Option<Stream>,
    after: Option<Stream>,
    duration: Option<Stream>,
}

/// A planned stop the calendar took in the current shift, from time zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TakenStop {
    entry: u16,
    stop: u16,
    begin: u64,
    end: u64,
    counts: CountsAs,
    /// Its window, as G1 placed it, and its shift's end.
    window: (i128, i128),
    shift_end: i128,
}

/// A calendar at run time.
struct CalendarBehaviour {
    names: Vec<String>,
    /// How each planned stop of each entry is drawn.
    draws: Vec<Vec<StopDraw>>,
    plan: Plan,
    /// Its boundaries from time zero; a shift's are redrawn when it begins.
    points: Vec<Point>,
    /// How many of the plan's shifts have drawn their stops.
    drawn: usize,
    streams: BTreeMap<String, NameStreams>,
    /// The stops taken in the shift drawn last.
    taken: Vec<TakenStop>,
    followers: Vec<ComponentId>,
    /// The point it is at.
    at: usize,
    clock_end: ClockEnd,
    /// When its next boundary is, if one is scheduled.
    next: Option<SimTime>,
    /// What its followers were last told (or learnt at build).
    told: Condition,
    /// Its state as last noted; `None` before its start.
    noted: Option<CalendarStateNote>,
}

/// A stream that a stop draws from, or the error that it was never taken.
fn stream_of<'a>(
    stream: Option<&'a mut Stream>,
    name: &str,
) -> Result<&'a mut Stream, ComponentError> {
    stream.ok_or_else(|| ComponentError::Unexpected {
        state: "a planned stop drawing from a stream it did not take",
        event: name.to_owned(),
    })
}

impl CalendarBehaviour {
    fn current(&self) -> Option<&Point> {
        self.points.get(self.at)
    }

    /// Takes the streams of its planned stops: per name and purpose, where some entry
    /// with the name draws it (ADR-0041 §3).
    fn take_streams(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let mut needs: BTreeMap<&str, (bool, bool, bool)> = BTreeMap::new();
        for draw in self.draws.iter().flatten() {
            let need = needs.entry(draw.name.as_str()).or_default();
            need.0 |= draw.chance.is_some();
            need.1 |= draw.after.is_random();
            need.2 |= draw.duration.is_random();
        }
        for (name, (chance, after, duration)) in needs {
            let mut streams = NameStreams::default();
            if chance {
                streams.chance = Some(ctx.stream(&format!("planned_stop/{name}/chance"))?);
            }
            if after {
                streams.after = Some(ctx.stream(&format!("planned_stop/{name}/after"))?);
            }
            if duration {
                streams.duration = Some(ctx.stream(&format!("planned_stop/{name}/duration"))?);
            }
            self.streams.insert(name.to_owned(), streams);
        }
        Ok(())
    }

    /// Draws the planned stops of shift `index` as it begins, in written order, each
    /// value only where it is random, whether or not the stop happens (ADR-0041 §3),
    /// and redraws the shift's points.
    fn draw(&mut self, index: usize) -> Result<(), ComponentError> {
        let Some(shift) = self.plan.shifts.get(index).cloned() else {
            return Ok(());
        };
        let mut taken = Vec::new();
        let entry = usize::from(shift.entry);
        for (k, draw) in self.draws.get(entry).into_iter().flatten().enumerate() {
            let streams = self.streams.entry(draw.name.clone()).or_default();
            let happens = match draw.chance {
                Some(chance) => {
                    stream_of(streams.chance.as_mut(), &draw.name)?.next_open01() < chance
                }
                None => true,
            };
            let after = draw.after.value(streams.after.as_mut(), &draw.name)?;
            let duration = draw.duration.value(streams.duration.as_mut(), &draw.name)?;
            let Some(&(local_from, window_from, window_to)) = shift.stops.get(k) else {
                continue;
            };
            let (Some(after), true) = (after, happens) else {
                continue;
            };
            if duration == Some(SimDuration::ZERO) || window_from >= window_to {
                continue;
            }
            // `after` is at most the window's length (a load-time rule, §11), so the
            // reading lies in the shift. The run ends inside a timestamp's range (a
            // load-time rule, ADR-0036 §1), so a reading clamped at its end is at or past
            // the shift's end as placed, and is not taken: no stop inside the run is lost.
            let (day, time) = local_from;
            let begins = self.plan.local.instant_after(day, time, after);
            let begin = i128::from(begins.as_unix_nanos()) - self.plan.origin;
            if begin <= 0 || begin < shift.from || begin >= shift.to {
                continue;
            }
            let end = duration.map_or(shift.to, |d| {
                (begin + i128::from(d.as_nanos())).min(shift.to)
            });
            let at = |t: i128| u64::try_from(t).unwrap_or(u64::MAX);
            taken.push(TakenStop {
                entry: shift.entry,
                stop: u16::try_from(k).unwrap_or(u16::MAX),
                begin: at(begin),
                end: at(end),
                counts: draw.counts,
                window: (window_from, window_to),
                shift_end: shift.to,
            });
        }
        let from = u64::try_from(shift.from.max(0)).unwrap_or(u64::MAX);
        let to = u64::try_from(shift.to.max(0)).unwrap_or(u64::MAX);
        if !taken.is_empty() {
            self.redraw(from, to, &taken);
        }
        self.taken = taken;
        Ok(())
    }

    /// Rewrites the points of a shift from `from` to `to` with its taken stops: a break
    /// wins, a stop that counts as planned downtime beats one that counts as a loss
    /// (ADR-0041 §4). End notes come before begin notes at one instant.
    fn redraw(&mut self, from: u64, to: u64, taken: &[TakenStop]) {
        let lo = self.points.partition_point(|p| p.at < from);
        let hi = self.points.partition_point(|p| p.at < to);
        let old: Vec<Point> = self.points[lo..hi].to_vec();
        let mut times: Vec<u64> = old.iter().map(|p| p.at).collect();
        times.push(from);
        for stop in taken {
            times.push(stop.begin);
            if stop.end < to {
                times.push(stop.end);
            }
        }
        times.sort_unstable();
        times.dedup();
        let base_at = |t: u64| -> Option<&Point> {
            let i = old.partition_point(|p| p.at <= t);
            i.checked_sub(1).and_then(|i| old.get(i))
        };
        let edges_at = |t: u64| -> Vec<Edge> {
            let mut edges: Vec<Edge> = taken
                .iter()
                .filter(|s| s.end == t)
                .map(|s| Edge {
                    entry: s.entry,
                    stop: s.stop,
                    begins: false,
                })
                .collect();
            edges.extend(taken.iter().filter(|s| s.begin == t).map(|s| Edge {
                entry: s.entry,
                stop: s.stop,
                begins: true,
            }));
            edges
        };
        let mut fresh: Vec<Point> = Vec::with_capacity(times.len());
        for t in times {
            let Some(base) = base_at(t) else { continue };
            let under: Vec<CountsAs> = taken
                .iter()
                .filter(|s| s.begin <= t && t < s.end)
                .map(|s| s.counts)
                .collect();
            let (note, condition) = if base.note.state() != CalendarState::Working
                || under.is_empty()
            {
                (base.note, base.condition)
            } else {
                let note = CalendarStateNote::new(CalendarState::PlannedStop, base.note.shift())
                    .unwrap_or(base.note);
                if under.contains(&CountsAs::PlannedDowntime) {
                    (note, Condition::Off)
                } else {
                    (note, Condition::Stopped)
                }
            };
            let mut edges = if t == from {
                old.first().map(|p| p.edges.clone()).unwrap_or_default()
            } else {
                Vec::new()
            };
            edges.extend(edges_at(t));
            let before = fresh
                .last()
                .or_else(|| lo.checked_sub(1).and_then(|i| self.points.get(i)));
            if edges.is_empty()
                && before.is_some_and(|p| p.note == note && p.condition == condition)
                && t != from
            {
                continue;
            }
            fresh.push(Point {
                at: t,
                note,
                condition,
                edges,
            });
        }
        // A stop cut at the shift's end ends at the point there.
        let ends = edges_at(to);
        self.points.splice(lo..hi, fresh);
        if !ends.is_empty() {
            let at = self.points.partition_point(|p| p.at < to);
            if let Some(point) = self.points.get_mut(at)
                && point.at == to
            {
                let mut edges = ends;
                edges.append(&mut point.edges);
                point.edges = edges;
            }
        }
    }

    /// Writes what a point says: its stops' notes, its state if it changed, and the
    /// message that moves each follower to its condition.
    fn arrive(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let Some(point) = self.current().cloned() else {
            return Ok(());
        };
        for edge in &point.edges {
            ctx.note(&FlowMessage::PlannedStopEdge {
                entry: edge.entry,
                stop: edge.stop,
                begins: edge.begins,
            });
        }
        if self.noted != Some(point.note) {
            self.noted = Some(point.note);
            ctx.note(&FlowMessage::CalendarState(point.note));
        }
        if let Some(message) = self.told.message_to(point.condition) {
            for follower in &self.followers {
                ctx.send(*follower, message.clone())?;
            }
            self.told = point.condition;
        }
        Ok(())
    }

    /// Schedules the next boundary, if there is one; past the clock, none.
    fn schedule_next(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.next = None;
        let Some(next) = self.points.get(self.at + 1) else {
            return Ok(());
        };
        let now = ctx.now();
        let after = SimTime::from_nanos(next.at)
            .checked_duration_since(now)
            .ok();
        if let Some((_, ends)) =
            crate::clock::schedule(after, FlowMessage::CalendarTick, &self.clock_end, ctx)?
        {
            self.next = Some(ends);
        }
        Ok(())
    }

    /// Draws every shift that has begun by `t` and has not drawn yet.
    fn draw_until(&mut self, t: u64) -> Result<(), ComponentError> {
        while self
            .plan
            .shifts
            .get(self.drawn)
            .is_some_and(|s| s.from <= i128::from(t))
        {
            self.draw(self.drawn)?;
            self.drawn += 1;
        }
        Ok(())
    }
}

impl Component<FlowMessage> for CalendarBehaviour {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        for name in &self.plan.followers {
            self.followers.push(ctx.lookup(name)?);
        }
        for (entry, name) in self.names.iter().enumerate() {
            ctx.note(&FlowMessage::ShiftName {
                entry: u16::try_from(entry).unwrap_or(u16::MAX),
                name: name.clone(),
            });
        }
        for (entry, stops) in self.draws.iter().enumerate() {
            for (stop, draw) in stops.iter().enumerate() {
                ctx.note(&FlowMessage::PlannedStopName {
                    entry: u16::try_from(entry).unwrap_or(u16::MAX),
                    stop: u16::try_from(stop).unwrap_or(u16::MAX),
                    name: draw.name.clone(),
                });
            }
        }
        self.take_streams(ctx)?;
        self.draw_until(0)?;
        self.arrive(ctx)?;
        self.schedule_next(ctx)
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::CalendarTick => {
                let Some(next) = self.points.get(self.at + 1).map(|p| p.at) else {
                    return Ok(());
                };
                self.draw_until(next)?;
                self.at += 1;
                self.arrive(ctx)?;
                self.schedule_next(ctx)
            }
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
            | FlowMessage::StepDone
            | FlowMessage::Equipment(_)
            | FlowMessage::NextArrival
            | FlowMessage::Arrive(_)
            | FlowMessage::Accept
            | FlowMessage::Decline
            | FlowMessage::Offer
            | FlowMessage::Withdraw
            | FlowMessage::MachineState(_)
            | FlowMessage::SourceState(_)
            | FlowMessage::VariantName { .. }
            | FlowMessage::Status(_)
            | FlowMessage::OfferOf(_)
            | FlowMessage::Return(_)
            | FlowMessage::RouteDecision(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::Pick
            | FlowMessage::InspectionDecision(_)
            | FlowMessage::OffBegins
            | FlowMessage::OffEnds
            | FlowMessage::StopBegins
            | FlowMessage::StopEnds
            | FlowMessage::CalendarState(_)
            | FlowMessage::ShiftName { .. }
            | FlowMessage::Changeover { .. }
            | FlowMessage::PlannedStopEdge { .. }
            | FlowMessage::PlannedStopName { .. }
            | FlowMessage::MaterialName { .. }
            | FlowMessage::Assembled { .. }
            | FlowMessage::Pieces { .. }
            | FlowMessage::OrderName { .. }
            | FlowMessage::Released { .. }
            | FlowMessage::CycleStarted { .. }
            | FlowMessage::TaktStarted
            | FlowMessage::StationReport(_)
            | FlowMessage::TaktOver
            | FlowMessage::ExitOpen { .. }
            | FlowMessage::Advance
            | FlowMessage::LineState(_)
            | FlowMessage::LineStop { .. }
            | FlowMessage::StopDue
            | FlowMessage::StopOver
            | FlowMessage::StationStopName { .. }
            | FlowMessage::StationStop { .. }
            | FlowMessage::PeopleWanted { .. }
            | FlowMessage::PeopleReleased { .. }
            | FlowMessage::PeopleDue
            | FlowMessage::PersonGoes { .. }
            | FlowMessage::PeopleReturn { .. }
            | FlowMessage::WalkOver { .. }
            | FlowMessage::PersonArrived { .. }
            | FlowMessage::PeopleLeft { .. }
            | FlowMessage::GroupWorks { .. }
            | FlowMessage::PresenceDue
            | FlowMessage::PeopleThere { .. }
            | FlowMessage::AtStart { .. }
            | FlowMessage::PersonState(_)
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupTogether(_)
            | FlowMessage::SetupOver
            | FlowMessage::StartWork) => Err(ComponentError::Unexpected {
                state: "calendar",
                event: format!("{message:?}"),
            }),
        }
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        let Some(point) = self.current() else {
            return Err(Violation {
                invariant: "a calendar is in one of its stretches",
                detail: format!("stretch {} of {}", self.at, self.points.len()),
            });
        };
        let ahead = self.points.get(self.at + 1);
        if let (Some(next), Some(at)) = (ahead, self.next)
            && SimTime::from_nanos(next.at) != at
        {
            return Err(Violation {
                invariant: "a calendar's next boundary is the one its expansion gives",
                detail: format!("{} against {}", at.as_nanos(), next.at),
            });
        }
        if ahead.is_some_and(|next| next.at <= point.at) {
            return Err(Violation {
                invariant: "a calendar's next boundary is after its current one",
                detail: format!("stretch {}", self.at),
            });
        }
        if self.told != point.condition {
            return Err(Violation {
                invariant: "a calendar has told each follower the state it is in",
                detail: format!("in {:?}, told {:?}", point.note.state(), self.told),
            });
        }
        if self.noted.is_some_and(|noted| noted != point.note) {
            return Err(Violation {
                invariant: "the noted state is the one of the calendar's stretch",
                detail: format!("in {:?}, noted {:?}", point.note, self.noted),
            });
        }
        for stop in &self.taken {
            let begin = i128::from(stop.begin);
            let end = i128::from(stop.end);
            if begin < stop.window.0 || begin > stop.window.1 || begin <= 0 {
                return Err(Violation {
                    invariant: "a planned stop begins inside its window, after time zero",
                    detail: format!("stop {} of entry {} at {begin}", stop.stop, stop.entry),
                });
            }
            if end > stop.shift_end || end <= begin {
                return Err(Violation {
                    invariant: "a planned stop ends after it begins and by its shift's end",
                    detail: format!("stop {} of entry {} ends at {end}", stop.stop, stop.entry),
                });
            }
        }
        let now = point.at;
        let in_stop = self.taken.iter().any(|s| s.begin <= now && now < s.end);
        let wrong = match point.note.state() {
            CalendarState::PlannedStop => !in_stop,
            CalendarState::Working => in_stop,
            CalendarState::Break | CalendarState::Off => false,
        };
        if wrong {
            return Err(Violation {
                invariant: "a calendar is in `planned_stop` exactly when in no break and in a taken stop",
                detail: format!("{:?} at {now}", point.note.state()),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use taktsim_units::instant::UtcOffset;

    use super::*;

    fn time(text: &str) -> TimeOfDay {
        TimeOfDay::parse(text).unwrap()
    }

    fn entry(days: &[Weekday], from: &str, to: &str, breaks: &[(&str, &str)]) -> PatternEntry {
        PatternEntry {
            shift: "s".to_owned(),
            days: Days(days.to_vec()),
            from: time(from),
            to: time(to),
            breaks: breaks
                .iter()
                .map(|(f, t)| Break {
                    from: time(f),
                    to: time(t),
                })
                .collect(),
            planned_stops: None,
        }
    }

    /// A calendar off at 0 and working from 10 ns, waiting for that boundary.
    fn behaviour() -> CalendarBehaviour {
        let shift = Some(ShiftRef {
            entry: 0,
            number: 0,
        });
        let point = |at, state, shift| Point {
            at,
            note: CalendarStateNote::new(state, shift).unwrap(),
            condition: Condition::of(state),
            edges: Vec::new(),
        };
        CalendarBehaviour {
            names: vec!["s".to_owned()],
            draws: vec![Vec::new()],
            plan: Plan {
                segments: Vec::new(),
                followers: Vec::new(),
                shifts: Vec::new(),
                local: LocalTime::fixed(UtcOffset::from_minutes(0).unwrap()),
                origin: 0,
            },
            points: vec![
                point(0, CalendarState::Off, None),
                point(10, CalendarState::Working, shift),
            ],
            drawn: 0,
            streams: BTreeMap::new(),
            taken: Vec::new(),
            followers: Vec::new(),
            at: 0,
            clock_end: ClockEnd::default(),
            next: Some(SimTime::from_nanos(10)),
            told: Condition::Off,
            noted: None,
        }
    }

    /// `behaviour()` with one shift from 0 to 100 ns whose one stop, `s`, has a window
    /// from 10 to `window_end` ns, begins 5 ns in and lasts `duration`. A local reading
    /// is in whole minutes, so the window's local start is time zero's (1970-01-01
    /// 00:00 in UTC), and `after` 15 ns.
    fn with_stop(duration: SimDuration, window_end: i128) -> CalendarBehaviour {
        let mut c = behaviour();
        let zero = (Date::from_days_since_epoch(0), TimeOfDay::MIDNIGHT);
        c.plan.shifts = vec![PlanShift {
            entry: 0,
            from: 0,
            to: 100,
            stops: vec![(zero, 10, window_end)],
        }];
        c.draws = vec![vec![StopDraw {
            name: "s".to_owned(),
            chance: None,
            after: Drawn::Constant(SimDuration::from_nanos(15)),
            duration: Drawn::Constant(duration),
            counts: CountsAs::Loss,
        }]];
        c
    }

    /// ADR-0041 §2, §6: a stop whose duration is zero, or whose window shrank to
    /// nothing, is not taken; the same stop with time and a window is.
    #[test]
    fn a_zero_draw_takes_no_stop() {
        let mut c = with_stop(SimDuration::ZERO, 50);
        c.draw(0).unwrap();
        assert_eq!(c.taken, []);
        let mut c = with_stop(SimDuration::from_nanos(10), 10);
        c.draw(0).unwrap();
        assert_eq!(c.taken, [], "a window of no length");
        let mut c = with_stop(SimDuration::from_nanos(10), 50);
        c.draw(0).unwrap();
        assert_eq!(
            c.taken
                .iter()
                .map(|s| (s.begin, s.end, s.counts))
                .collect::<Vec<_>>(),
            [(15, 25, CountsAs::Loss)]
        );
        // A stop past its shift's end is cut there.
        let mut c = with_stop(SimDuration::from_nanos(1_000), 50);
        c.draw(0).unwrap();
        assert_eq!(c.taken[0].end, 100);
    }

    /// ADR-0041 §7: the invariants on taken stops.
    #[test]
    fn its_stop_invariants_catch_what_they_say() {
        let stop = TakenStop {
            entry: 0,
            stop: 0,
            begin: 5,
            end: 8,
            counts: CountsAs::PlannedDowntime,
            window: (5, 9),
            shift_end: 9,
        };
        let mut c = behaviour();
        c.taken = vec![stop];
        assert!(c.check_invariants().is_ok());
        c.taken[0].begin = 4;
        assert_eq!(
            violated(&c),
            "a planned stop begins inside its window, after time zero"
        );
        c.taken[0] = TakenStop { end: 10, ..stop };
        assert_eq!(
            violated(&c),
            "a planned stop ends after it begins and by its shift's end"
        );
        // Working at a time inside a taken stop.
        c.taken[0] = TakenStop {
            begin: 10,
            end: 12,
            window: (10, 12),
            shift_end: 12,
            ..stop
        };
        c.at = 1;
        c.next = None;
        c.told = Condition::Working;
        assert_eq!(
            violated(&c),
            "a calendar is in `planned_stop` exactly when in no break and in a taken stop"
        );
    }

    fn violated(c: &CalendarBehaviour) -> &'static str {
        c.check_invariants().unwrap_err().invariant
    }

    /// ADR-0037 §7, each invariant of the calendar.
    #[test]
    fn its_invariants_catch_what_they_say() {
        assert!(behaviour().check_invariants().is_ok());

        let mut c = behaviour();
        c.at = 2;
        assert_eq!(violated(&c), "a calendar is in one of its stretches");

        let mut c = behaviour();
        c.next = Some(SimTime::from_nanos(11));
        assert_eq!(
            violated(&c),
            "a calendar's next boundary is the one its expansion gives"
        );

        let mut c = behaviour();
        c.points[1].at = 0;
        c.next = Some(SimTime::from_nanos(0));
        assert_eq!(
            violated(&c),
            "a calendar's next boundary is after its current one"
        );

        let mut c = behaviour();
        c.told = Condition::Working;
        assert_eq!(
            violated(&c),
            "a calendar has told each follower the state it is in"
        );
        // In working time, having told it so.
        c.at = 1;
        c.next = None;
        assert!(c.check_invariants().is_ok());
        c.noted = Some(c.points[1].note);
        assert!(c.check_invariants().is_ok());
        c.noted = Some(c.points[0].note);
        assert_eq!(
            violated(&c),
            "the noted state is the one of the calendar's stretch"
        );
    }

    #[test]
    fn a_night_shift_and_its_break_belong_to_the_day_it_starts() {
        let e = entry(&[Weekday::Monday], "22:00", "06:00", &[("02:00", "02:30")]);
        assert_eq!(e.length(), 480);
        assert_eq!(
            break_spans(e.from, &e.breaks).collect::<Vec<_>>(),
            [(240, 270)]
        );
    }

    #[test]
    fn a_week_expands_in_local_time() {
        let calendar = ShiftCalendar {
            pattern: Pattern(vec![entry(
                &[Weekday::Monday, Weekday::Tuesday],
                "06:00",
                "14:00",
                &[("09:00", "09:15")],
            )]),
            holidays: Some(Holidays(vec![Date::parse("2026-03-24").unwrap()])),
        };
        let (start, _) = Timestamp::parse_rfc3339("2026-03-23T00:00:00+01:00").unwrap();
        let local = LocalTime::fixed(UtcOffset::from_minutes(60).unwrap());
        let horizon: SimDuration = "7d".parse().unwrap();
        let expansion = calendar
            .expand(&local, start, horizon, &Dated::default())
            .unwrap();
        assert_eq!(expansion.shifts.len(), 1, "Tuesday is a holiday");
        assert_eq!(expansion.shifts[0].from.to_string(), "2026-03-23T05:00:00Z");
        assert_eq!(
            expansion.after.as_ref().unwrap().from.to_string(),
            "2026-03-30T05:00:00Z"
        );
        let plan = Plan::new(&expansion, start, &local, Vec::new());
        let states: Vec<_> = plan
            .segments
            .iter()
            .map(|s| (s.at / 60_000_000_000, s.note.state()))
            .collect();
        assert_eq!(
            states,
            [
                (0, CalendarState::Off),
                (360, CalendarState::Working),
                (540, CalendarState::Break),
                (555, CalendarState::Working),
                (840, CalendarState::Off),
                (7 * 1440 + 360, CalendarState::Working),
            ]
        );
        assert!(plan.starts_off());
    }

    #[test]
    fn too_many_shifts_are_counted_to_the_limit() {
        let calendar = ShiftCalendar {
            pattern: Pattern(vec![entry(&Weekday::ALL, "00:00", "12:00", &[])]),
            holidays: None,
        };
        let (start, _) = Timestamp::parse_rfc3339("2026-01-01T00:00:00Z").unwrap();
        let local = LocalTime::fixed(UtcOffset::UTC);
        let fits: SimDuration = "10000d".parse().unwrap();
        assert_eq!(
            calendar
                .expand(&local, start, fits, &Dated::default())
                .unwrap()
                .shifts
                .len(),
            10_000
        );
        let more: SimDuration = "10001d".parse().unwrap();
        let err = calendar
            .expand(&local, start, more, &Dated::default())
            .unwrap_err();
        assert_eq!(err.longest, fits);
    }
}
