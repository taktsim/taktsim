//! `ShiftCalendar`: when working time begins and ends (ADR-0037 §1, §2, §6).
//!
//! A calendar is a component with no ports: it holds nothing and draws nothing. Its
//! pattern, read in the run's local time (§3), gives the shifts of the run; its one
//! timer is its next boundary, at which it writes a note and tells the components that
//! follow it whether working time begins or ends.

use taktsim_core::{Component, ComponentError, ComponentId, Context, Delivery, Violation};
use taktsim_model::expr::ComponentId as ModelId;
use taktsim_model::{
    ComponentParams, Decode, Decoder, Encode, FieldPath, Fields, Findings, Json, LoadErrorKind,
    Location, Node, Place, Record, Schemas, Segment, Value,
};
use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp, Weekday};
use taktsim_units::{SimDuration, SimTime};

use crate::flow::{Flow, FlowShared};
use crate::message::{CalendarStateNote, FlowMessage, ShiftRef};
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, Ports, Wiring};
use crate::state::CalendarState;

const MINUTES_PER_DAY: u32 = 24 * 60;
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

/// A time of day as a model writes it: `"HH:MM"`, quoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clock(TimeOfDay);

impl Decode for Clock {
    const EXPECTED: &'static str = "a time of day `\"HH:MM\"`, quoted";
    const EXAMPLE: &'static str = "\"06:00\"";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Some(time) = TimeOfDay::parse(text) {
            return Some(Self(time));
        }
        let kind = LoadErrorKind::InvalidTime {
            found: text.clone(),
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from("^([01][0-9]|2[0-3]):[0-5][0-9]$")),
            (
                "description",
                Json::from(
                    "A local time of day, 00:00 to 23:59; midnight at a shift's end is \
                     \"00:00\".",
                ),
            ),
        ])
    }
}

impl Encode for Clock {
    fn encode(&self) -> Json {
        Json::from(self.0.to_string())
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

/// A holiday: a quoted local date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Holiday(Date);

impl Decode for Holiday {
    const EXPECTED: &'static str = "a date `\"YYYY-MM-DD\"`, quoted";
    const EXAMPLE: &'static str = "\"2026-04-03\"";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Some(date) = Date::parse(text) {
            return Some(Self(date));
        }
        let kind = LoadErrorKind::InvalidDate {
            found: text.clone(),
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from("^[0-9]{4}-[0-9]{2}-[0-9]{2}$")),
        ])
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
        let dates = Vec::<Holiday>::decode(node, cx)?;
        let mut seen: Vec<Date> = Vec::new();
        for date in &dates {
            if seen.contains(&date.0) {
                // At the list, whose example is the date once, quoted.
                let kind = LoadErrorKind::Repeated {
                    id: format!("\"{}\"", date.0),
                };
                cx.error(node.start(), kind);
                return None;
            }
            seen.push(date.0);
        }
        seen.sort();
        Some(Self(seen))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Holiday>()),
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

/// A break as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BreakSpec {
    from: Clock,
    to: Clock,
}

impl Record for BreakSpec {
    const EXPECTED: &'static str = "a break such as `{from: \"09:00\", to: \"09:15\"}`";
    const EXAMPLE: &'static str = "{from: \"09:00\", to: \"09:15\"}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required::<Clock>("from");
        let to = fields.required::<Clock>("to");
        Some(Self {
            from: from?,
            to: to?,
        })
    }
}

impl Encode for BreakSpec {
    fn encode(&self) -> Json {
        Json::object([])
            .with("from", &self.from)
            .with("to", &self.to)
    }
}

/// Minutes from `from` to `to` forward on the clock face, 1 to 1,440: a `to` at or
/// before `from` is the next day.
fn forward(from: TimeOfDay, to: TimeOfDay) -> u32 {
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
/// from the shift's start.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PatternEntry {
    shift: String,
    days: Days,
    from: Clock,
    to: Clock,
    breaks: Vec<BreakSpec>,
}

impl PatternEntry {
    /// The shift's length in minutes.
    fn length(&self) -> u32 {
        forward(self.from.0, self.to.0)
    }

    /// Each break as minutes from the shift's start: begin and end.
    fn break_spans(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.breaks.iter().map(|b| {
            let begin = since(self.from.0, b.from.0);
            (begin, begin + forward(b.from.0, b.to.0))
        })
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
         or before the start is the next day) and its breaks (ADR-0037 §2).",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let shift = fields.required::<ShiftName>("shift");
        let days = fields.required::<Days>("days");
        let from = fields.required::<Clock>("from");
        let to = fields.required::<Clock>("to");
        let breaks = fields.optional::<Vec<BreakSpec>>("breaks");
        let mut entry = Self {
            shift: shift?.0,
            days: days?,
            from: from?,
            to: to?,
            breaks: breaks?.unwrap_or_default(),
        };
        let node = fields.node()?;
        if entry.from == entry.to {
            fields.decoder().not_allowed(
                node,
                format!("from {} to {}", entry.from.0, entry.to.0),
                "a shift whose `to` differs from its `from`; a day-long shift is two \
                 entries, `00:00` to `12:00` and `12:00` to `00:00`",
                "{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}",
            );
            return None;
        }
        let length = entry.length();
        let break_nodes: Vec<&Node> = match fields.entry("breaks").map(|e| e.value().value()) {
            Some(Value::List(items)) => items.iter().collect(),
            _ => Vec::new(),
        };
        let spans: Vec<(u32, u32)> = entry.break_spans().collect();
        for (k, &(begin, end)) in spans.iter().enumerate() {
            if begin == 0 || end >= length {
                let at = break_nodes.get(k).copied().unwrap_or(node);
                let b = entry.breaks[k];
                let found = format!(
                    "a break from {} to {} in a shift from {} to {}",
                    b.from.0, b.to.0, entry.from.0, entry.to.0
                );
                let example = inside_example(entry.from.0, length);
                fields
                    .decoder()
                    .within(Segment::Key("breaks".to_owned()), |cx| {
                        cx.within(Segment::Index(k), |cx| {
                            cx.not_allowed(
                                at,
                                found,
                                "a break that starts after its shift starts and ends before it \
                             ends; a break at either end is a shorter shift",
                                example,
                            );
                        });
                    });
                return None;
            }
        }
        // In the order they occur; then no break may start before the one before ends.
        let mut order: Vec<usize> = (0..spans.len()).collect();
        order.sort_by_key(|&k| spans[k].0);
        for pair in order.windows(2) {
            let (before, later) = (pair[0], pair[1]);
            if spans[later].0 < spans[before].1 {
                let k = before.max(later);
                let other = before.min(later);
                let at = break_nodes.get(k).copied().unwrap_or(node);
                let (b, o) = (entry.breaks[k], entry.breaks[other]);
                let kind = LoadErrorKind::Overlap {
                    found: format!("the break from {} to {}", b.from.0, b.to.0),
                    other: format!("the break from {} to {}", o.from.0, o.to.0),
                    example: format!(
                        "{{from: \"{}\", to: \"{}\"}}",
                        entry.breaks[before].to.0,
                        add_minutes(entry.breaks[before].to.0, 15)
                    ),
                };
                fields
                    .decoder()
                    .within(Segment::Key("breaks".to_owned()), |cx| {
                        cx.within(Segment::Index(k), |cx| cx.error(at.start(), kind));
                    });
                return None;
            }
        }
        entry.breaks = order.into_iter().map(|k| entry.breaks[k]).collect();
        Some(entry)
    }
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
        if self.breaks.is_empty() {
            value
        } else {
            value.with("breaks", &self.breaks)
        }
    }
}

/// `pattern`: at least one entry, at most 65,535, no two overlapping on the week.
#[derive(Debug, Clone, PartialEq, Eq)]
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
                    u32::from(day.index()) * MINUTES_PER_DAY + u32::from(entry.from.0.minutes());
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
                        entry.shift, entry.from.0, entry.to.0
                    ),
                    other: format!(
                        "`{}` on {}, from {} to {}",
                        o.shift, other.3, o.from.0, o.to.0
                    ),
                    // The entry, starting when the other ends.
                    example: format!(
                        "{{shift: {}, days: [{}], from: \"{}\", to: \"{}\"}}",
                        entry.shift,
                        days.join(", "),
                        o.to.0,
                        entry.to.0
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
#[derive(Debug, Clone, PartialEq, Eq)]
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

    fn places(&self) -> u32 {
        1
    }

    fn draws_random(&self) -> bool {
        let Self {
            pattern: _,
            holidays: _,
        } = self;
        false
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
        Ok(Box::new(CalendarBehaviour {
            names: self.pattern.0.iter().map(|e| e.shift.clone()).collect(),
            told_working: !plan.starts_off(),
            plan,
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
}

/// The shifts of a calendar that meet a run, and the first boundary after it.
#[derive(Debug, Clone)]
pub(crate) struct Expansion {
    /// The shifts whose window meets the run's, numbered by position.
    pub(crate) shifts: Vec<Occurrence>,
    /// The start and entry of the first shift after the run, if any comes.
    pub(crate) after: Option<(Timestamp, u16)>,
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

    /// Whether `date` is a holiday.
    fn is_holiday(&self, date: Date) -> bool {
        self.holidays
            .as_ref()
            .is_some_and(|h| h.0.binary_search(&date).is_ok())
    }

    /// The shifts that start on `date`, in pattern order, none of zero length (G1).
    fn on(&self, date: Date, local: &LocalTime, out: &mut Vec<Occurrence>) {
        if self.is_holiday(date) {
            return;
        }
        let weekday = date.weekday();
        for (j, entry) in self.pattern.0.iter().enumerate() {
            if !entry.days.0.contains(&weekday) {
                continue;
            }
            let at = |offset: u32| {
                let days = i64::from(offset / MINUTES_PER_DAY);
                let minute = u16::try_from(offset % MINUTES_PER_DAY).unwrap_or(0);
                local.instant_of(
                    Date::from_days_since_epoch(date.days_since_epoch() + days),
                    TimeOfDay::from_minutes(minute).unwrap_or(TimeOfDay::MIDNIGHT),
                )
            };
            let base = u32::from(entry.from.0.minutes());
            let from = at(base);
            let to = at(base + entry.length());
            if from >= to {
                continue;
            }
            let breaks = entry
                .break_spans()
                .map(|(begin, end)| (at(base + begin), at(base + end)))
                .filter(|(begin, end)| begin < end)
                .collect();
            out.push(Occurrence {
                entry: u16::try_from(j).unwrap_or(u16::MAX),
                date,
                from,
                to,
                breaks,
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
    ) -> Result<Expansion, TooManyShifts> {
        let start_ns = i128::from(start.as_unix_nanos());
        let end_ns = start_ns + i128::from(horizon.as_nanos());
        let (first_date, _) = local.date_of(start);
        let end = Timestamp::from_unix_nanos(i64::try_from(end_ns).unwrap_or(i64::MAX));
        let (last_date, _) = local.date_of(end);
        let mut shifts = Vec::new();
        let mut date = first_date.previous();
        let mut day = Vec::new();
        while date <= last_date {
            day.clear();
            self.on(date, local, &mut day);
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
        // The first shift after the run: within a week past the holidays.
        let extra = 8 + self.holidays.as_ref().map_or(0, |h| h.0.len());
        let mut after = None;
        let mut date = last_date;
        for _ in 0..extra {
            day.clear();
            self.on(date, local, &mut day);
            day.sort_by_key(|o| o.from);
            if let Some(next) = day
                .iter()
                .find(|o| i128::from(o.from.as_unix_nanos()) >= end_ns)
            {
                after = Some((next.from, next.entry));
                break;
            }
            date = date.next();
        }
        Ok(Expansion { shifts, after })
    }
}

/// One stretch of a calendar's run: from when, its state, and its shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stretch {
    /// Nanoseconds from time zero; the first is 0.
    pub(crate) at: u64,
    pub(crate) note: CalendarStateNote,
}

/// What a calendar does in a run: its stretches from time zero, and the boundary
/// after the run.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    /// From time zero, each different from the one before; the first at 0.
    pub(crate) segments: Vec<Stretch>,
    /// The components that follow it, in the order of `shifts`, then `applies_to`.
    pub(crate) followers: Vec<String>,
}

impl Plan {
    /// The stretches of `expansion` from `start`.
    pub(crate) fn new(expansion: &Expansion, start: Timestamp, followers: Vec<String>) -> Self {
        let start_ns = i128::from(start.as_unix_nanos());
        let rel = |t: Timestamp| {
            u64::try_from((i128::from(t.as_unix_nanos()) - start_ns).max(0)).unwrap_or(u64::MAX)
        };
        let off = CalendarStateNote::new(CalendarState::Off, None);
        let mut raw: Vec<(u64, Option<CalendarStateNote>)> = vec![(0, off)];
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
        }
        if let Some((after, entry)) = expansion.after {
            let shift = Some(ShiftRef {
                entry,
                number: u32::try_from(expansion.shifts.len()).unwrap_or(u32::MAX),
            });
            raw.push((
                rel(after),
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
        }
    }

    /// Whether the calendar's followers start off: not in working time at zero.
    pub(crate) fn starts_off(&self) -> bool {
        self.segments
            .first()
            .is_none_or(|s| s.note.state() != CalendarState::Working)
    }
}

/// A calendar at run time.
struct CalendarBehaviour {
    names: Vec<String>,
    plan: Plan,
    followers: Vec<ComponentId>,
    /// The stretch it is in.
    at: usize,
    clock_end: ClockEnd,
    /// When its next boundary is, if one is scheduled.
    next: Option<SimTime>,
    /// Whether its followers were last told that working time began (or learnt it at
    /// build), rather than that it ended.
    told_working: bool,
}

impl CalendarBehaviour {
    fn current(&self) -> Option<Stretch> {
        self.plan.segments.get(self.at).copied()
    }

    /// Schedules the next boundary, if there is one; past the clock, none.
    fn schedule_next(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.next = None;
        let Some(next) = self.plan.segments.get(self.at + 1) else {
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
        if let Some(segment) = self.current() {
            ctx.note(&FlowMessage::CalendarState(segment.note));
        }
        self.schedule_next(ctx)
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::CalendarTick => {
                let was = self.current().map(|s| s.note.state());
                self.at += 1;
                let Some(segment) = self.current() else {
                    return Ok(());
                };
                ctx.note(&FlowMessage::CalendarState(segment.note));
                let working = |s: Option<CalendarState>| s == Some(CalendarState::Working);
                let now_working = segment.note.state() == CalendarState::Working;
                if working(was) != now_working {
                    let message = if now_working {
                        FlowMessage::OffEnds
                    } else {
                        FlowMessage::OffBegins
                    };
                    for follower in &self.followers {
                        ctx.send(*follower, message.clone())?;
                    }
                    self.told_working = now_working;
                }
                self.schedule_next(ctx)
            }
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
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
            | FlowMessage::CalendarState(_)
            | FlowMessage::ShiftName { .. }
            | FlowMessage::Changeover { .. }) => Err(ComponentError::Unexpected {
                state: "calendar",
                event: format!("{message:?}"),
            }),
        }
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        let Some(segment) = self.current() else {
            return Err(Violation {
                invariant: "a calendar is in one of its stretches",
                detail: format!("stretch {} of {}", self.at, self.plan.segments.len()),
            });
        };
        let ahead = self.plan.segments.get(self.at + 1);
        if let (Some(next), Some(at)) = (ahead, self.next)
            && SimTime::from_nanos(next.at) != at
        {
            return Err(Violation {
                invariant: "a calendar's next boundary is the one its expansion gives",
                detail: format!("{} against {}", at.as_nanos(), next.at),
            });
        }
        if ahead.is_some_and(|next| next.at <= segment.at) {
            return Err(Violation {
                invariant: "a calendar's next boundary is after its current one",
                detail: format!("stretch {}", self.at),
            });
        }
        if self.told_working != (segment.note.state() == CalendarState::Working) {
            return Err(Violation {
                invariant: "a calendar has told each follower the state it is in",
                detail: format!(
                    "in {:?}, told working: {}",
                    segment.note.state(),
                    self.told_working
                ),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use taktsim_units::instant::UtcOffset;

    use super::*;

    fn time(text: &str) -> Clock {
        Clock(TimeOfDay::parse(text).unwrap())
    }

    fn entry(days: &[Weekday], from: &str, to: &str, breaks: &[(&str, &str)]) -> PatternEntry {
        PatternEntry {
            shift: "s".to_owned(),
            days: Days(days.to_vec()),
            from: time(from),
            to: time(to),
            breaks: breaks
                .iter()
                .map(|(f, t)| BreakSpec {
                    from: time(f),
                    to: time(t),
                })
                .collect(),
        }
    }

    /// A calendar off at 0 and working from 10 ns, waiting for that boundary.
    fn behaviour() -> CalendarBehaviour {
        let shift = Some(ShiftRef {
            entry: 0,
            number: 0,
        });
        let stretch = |at, state, shift| Stretch {
            at,
            note: CalendarStateNote::new(state, shift).unwrap(),
        };
        CalendarBehaviour {
            names: vec!["s".to_owned()],
            plan: Plan {
                segments: vec![
                    stretch(0, CalendarState::Off, None),
                    stretch(10, CalendarState::Working, shift),
                ],
                followers: Vec::new(),
            },
            followers: Vec::new(),
            at: 0,
            clock_end: ClockEnd::default(),
            next: Some(SimTime::from_nanos(10)),
            told_working: false,
        }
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
        c.plan.segments[1].at = 0;
        c.next = Some(SimTime::from_nanos(0));
        assert_eq!(
            violated(&c),
            "a calendar's next boundary is after its current one"
        );

        let mut c = behaviour();
        c.told_working = true;
        assert_eq!(
            violated(&c),
            "a calendar has told each follower the state it is in"
        );
        // In working time, having told it so.
        c.at = 1;
        c.next = None;
        assert!(c.check_invariants().is_ok());
    }

    #[test]
    fn a_night_shift_and_its_break_belong_to_the_day_it_starts() {
        let e = entry(&[Weekday::Monday], "22:00", "06:00", &[("02:00", "02:30")]);
        assert_eq!(e.length(), 480);
        assert_eq!(e.break_spans().collect::<Vec<_>>(), [(240, 270)]);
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
        let expansion = calendar.expand(&local, start, horizon).unwrap();
        assert_eq!(expansion.shifts.len(), 1, "Tuesday is a holiday");
        assert_eq!(expansion.shifts[0].from.to_string(), "2026-03-23T05:00:00Z");
        assert_eq!(
            expansion.after.unwrap().0.to_string(),
            "2026-03-30T05:00:00Z"
        );
        let plan = Plan::new(&expansion, start, Vec::new());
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
            calendar.expand(&local, start, fits).unwrap().shifts.len(),
            10_000
        );
        let more: SimDuration = "10001d".parse().unwrap();
        let err = calendar.expand(&local, start, more).unwrap_err();
        assert_eq!(err.longest, fits);
    }
}
