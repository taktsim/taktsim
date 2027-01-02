//! The `exceptions` section: what is different on one date (ADR-0074).
//!
//! An entry changes the hours of a shift of a calendar, closes it or adds one, or says how
//! many people of a group are missing. Whether the calendar has such a shift on that date,
//! and the group so many people, is the domain's to check
//! ([`Catalog::with_shifts`](crate::Catalog::with_shifts)).

use std::collections::BTreeMap;

use taktsim_units::instant::{Date, TimeOfDay};

use crate::component::ComponentRef;
use crate::decode::{Decode, Decoder, Fields, Record, Schemas};
use crate::error::{FieldPath, LoadErrorKind, Location, Place, Segment};
use crate::json::{Encode, Json};
use crate::syntax::{Node, Value};

/// The most exceptions of a model.
const MAX_EXCEPTIONS: usize = 65_535;

/// The most people that can be missing: the most that a group has.
const MAX_MISSING: u16 = 1_000;

/// The keys that say which hours a shift has.
const HOURS: [&str; 3] = ["from", "to", "breaks"];

impl Decode for TimeOfDay {
    const EXPECTED: &'static str = "a time of day `\"HH:MM\"`, quoted";
    const EXAMPLE: &'static str = "\"06:00\"";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let time = Self::parse(text);
        if time.is_none() {
            let kind = LoadErrorKind::InvalidTime {
                found: text.clone(),
            };
            cx.error(node.start(), kind);
        }
        time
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

impl Encode for TimeOfDay {
    fn encode(&self) -> Json {
        Json::from(self.to_string())
    }
}

impl Decode for Date {
    const EXPECTED: &'static str = "a date `\"YYYY-MM-DD\"`, quoted";
    const EXAMPLE: &'static str = "\"2026-04-03\"";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let date = Self::parse(text);
        if date.is_none() {
            let kind = LoadErrorKind::InvalidDate {
                found: text.clone(),
            };
            cx.error(node.start(), kind);
        }
        date
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from("^[0-9]{4}-[0-9]{2}-[0-9]{2}$")),
        ])
    }
}

impl Encode for Date {
    fn encode(&self) -> Json {
        Json::from(self.to_string())
    }
}

/// A break in a shift, on the local clock: a `to` at or before `from` is the next day.
///
/// ```
/// use taktsim_model::{Break, Format, decode_str};
///
/// let lunch: Break = decode_str("{from: \"12:00\", to: \"12:30\"}", Format::Yaml)?;
/// assert_eq!(lunch.from.minutes(), 720);
/// assert_eq!(lunch.to.to_string(), "12:30");
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Break {
    /// When it begins.
    pub from: TimeOfDay,
    /// When it ends.
    pub to: TimeOfDay,
}

impl Record for Break {
    const EXPECTED: &'static str = "a break such as `{from: \"09:00\", to: \"09:15\"}`";
    const EXAMPLE: &'static str = "{from: \"09:00\", to: \"09:15\"}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required::<TimeOfDay>("from");
        let to = fields.required::<TimeOfDay>("to");
        Some(Self {
            from: from?,
            to: to?,
        })
    }
}

impl Encode for Break {
    fn encode(&self) -> Json {
        Json::object([])
            .with("from", &self.from)
            .with("to", &self.to)
    }
}

/// A switch that is only ever on: a model says `true`, or leaves it out.
struct OnlyTrue;

impl Decode for OnlyTrue {
    const EXPECTED: &'static str = "`true`, or leave it out";
    const EXAMPLE: &'static str = "true";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Bool(true) => Some(Self),
            Value::Bool(false) => {
                cx.not_allowed(node, "false", Self::EXPECTED, Self::EXAMPLE);
                None
            }
            Value::Null
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::List(_)
            | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([("const", Json::from(true))])
    }
}

/// How many people are missing: 0 to [`MAX_MISSING`].
struct Missing(u16);

impl Decode for Missing {
    const EXPECTED: &'static str = "a whole number of people from 0 to 1000, such as `1`";
    const EXAMPLE: &'static str = "1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Int(number) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Ok(missing @ 0..=MAX_MISSING) = u16::try_from(*number) {
            return Some(Self(missing));
        }
        cx.not_allowed(
            node,
            number.to_string(),
            "from 0 to 1000 people",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("integer")),
            ("minimum", Json::from(0)),
            ("maximum", Json::from(u64::from(MAX_MISSING))),
        ])
    }
}

/// What is different on the date of an [`Exception`].
///
/// ```
/// use taktsim_model::Difference;
///
/// fn short(of: &Difference) -> u16 {
///     match of {
///         Difference::Missing(people) => *people,
///         Difference::Closed | Difference::Hours { .. } => 0,
///     }
/// }
/// assert_eq!(short(&Difference::Missing(1)), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    /// The shift does not take place.
    Closed,
    /// The shift has other hours. What is not written is as usual.
    Hours {
        /// When it begins.
        from: Option<TimeOfDay>,
        /// When it ends.
        to: Option<TimeOfDay>,
        /// All its breaks.
        breaks: Option<Vec<Break>>,
        /// Whether it takes place on this date only because of this entry.
        extra: bool,
    },
    /// So many people of the group are missing.
    Missing(u16),
}

/// One entry of `exceptions`: on `date`, a calendar or a group of people is different.
///
/// ```
/// fn dates(doc: &taktsim_model::Document) -> Vec<String> {
///     doc.exceptions().iter().map(|e| e.date().to_string()).collect()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Exception {
    date: Date,
    of: ComponentRef,
    shift: Option<String>,
    difference: Difference,
    place: Place,
    path: FieldPath,
    /// Where the value of each key was written, and under `breaks` each of them.
    values: BTreeMap<String, (Location, Vec<Location>)>,
}

impl Exception {
    /// The local date. A shift belongs to the date it usually starts on.
    ///
    /// ```
    /// fn is_monday(e: &taktsim_model::Exception) -> bool {
    ///     e.date().weekday() == taktsim_units::instant::Weekday::Monday
    /// }
    /// ```
    #[must_use]
    pub const fn date(&self) -> Date {
        self.date
    }

    /// The calendar, or for [`Difference::Missing`] the group of people.
    ///
    /// ```
    /// fn of(e: &taktsim_model::Exception) -> &str {
    ///     e.of().id()
    /// }
    /// ```
    #[must_use]
    pub const fn of(&self) -> &ComponentRef {
        &self.of
    }

    /// The name of the shift, if it is about one: otherwise it is about each of that date.
    ///
    /// ```
    /// fn is_about_all(e: &taktsim_model::Exception) -> bool {
    ///     e.shift().is_none()
    /// }
    /// ```
    #[must_use]
    pub fn shift(&self) -> Option<&str> {
        self.shift.as_deref()
    }

    /// What is different.
    ///
    /// ```
    /// fn is_closed(e: &taktsim_model::Exception) -> bool {
    ///     *e.difference() == taktsim_model::Difference::Closed
    /// }
    /// ```
    #[must_use]
    pub const fn difference(&self) -> &Difference {
        &self.difference
    }

    /// Where the entry was written.
    ///
    /// ```
    /// fn line(e: &taktsim_model::Exception) -> usize {
    ///     e.place().location().line()
    /// }
    /// ```
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// The entry's path, `exceptions[i]`.
    ///
    /// ```
    /// fn path(e: &taktsim_model::Exception) -> String {
    ///     e.path().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// Where the value of `key` was written, and its path, `exceptions[i].<key>`; with an
    /// `index`, those of that entry of its list. The place is the entry's if it has no such key.
    ///
    /// ```
    /// fn date_path(e: &taktsim_model::Exception) -> String {
    ///     e.value("date", None).1.to_string()
    /// }
    /// ```
    #[must_use]
    pub fn value(&self, key: &str, index: Option<usize>) -> (Place, FieldPath) {
        let path = self.path.child(Segment::Key(key.to_owned()));
        let written = self.values.get(key);
        let (at, path) = match index {
            Some(i) => (
                written.and_then(|(_, list)| list.get(i)),
                path.child(Segment::Index(i)),
            ),
            None => (written.map(|(at, _)| at), path),
        };
        let at = at.copied().unwrap_or(self.place.location());
        (Place::new(self.place.file().map(str::to_owned), at), path)
    }

    /// The key that names what it is about.
    const fn of_key(&self) -> &'static str {
        match self.difference {
            Difference::Closed | Difference::Hours { .. } => "calendar",
            Difference::Missing(_) => "group",
        }
    }
}

impl Encode for Exception {
    /// `{date, calendar, shift?, closed?, extra?, from?, to?, breaks?}` or
    /// `{date, group, shift?, missing}`.
    fn encode(&self) -> Json {
        let on = || Json::from(true);
        let json = Json::object([])
            .with("date", &self.date)
            .with(self.of_key(), &self.of);
        let json = match &self.shift {
            Some(shift) => json.with("shift", &Json::from(shift.as_str())),
            None => json,
        };
        match &self.difference {
            Difference::Closed => json.with("closed", &on()),
            Difference::Missing(people) => json.with("missing", &Json::from(u64::from(*people))),
            Difference::Hours {
                from,
                to,
                breaks,
                extra,
            } => json
                .with_optional("extra", extra.then(on).as_ref())
                .with_optional("from", from.as_ref())
                .with_optional("to", to.as_ref())
                .with_optional("breaks", breaks.as_ref()),
        }
    }
}

/// The JSON Schema of a mapping that has `key`.
fn has(key: &str) -> Json {
    Json::object([("required", Json::Array(vec![Json::from(key)]))])
}

/// The JSON Schema of a mapping that has at least one of `keys`.
fn has_any(keys: &[&str]) -> Json {
    Json::object([(
        "anyOf",
        Json::Array(keys.iter().map(|key| has(key)).collect()),
    )])
}

impl Record for Exception {
    const EXPECTED: &'static str = "an exception: a `date`, the `calendar` whose shift is different on it, or the `group` of \
         people some of whom are missing, and what is different";
    const EXAMPLE: &'static str = EXAMPLE;
    const SCHEMA_NAME: Option<&'static str> = Some("Exception");
    const DESCRIPTION: Option<&'static str> = Some(
        "What is different on one date. With `calendar`: a `shift` begins at another time \
         (`from`), ends at another (`to`) or has other `breaks`; it does not take place \
         (`closed: true`, without `shift` none of that date); or it takes place though the \
         pattern has none that day (`extra: true`). With `group`: so many of its people are \
         `missing`, in the named `shift` or in all that start that day.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let place = Place::new(
            fields.decoder().file().map(str::to_owned),
            fields.node().map_or(Location::new(1, 1), Node::start),
        );
        let path = fields.decoder().path().clone();
        let values = fields.node().map(values).unwrap_or_default();
        let date = fields.required::<Date>("date");
        let calendar = fields.optional::<ComponentRef>("calendar");
        let group = fields.optional::<ComponentRef>("group");
        let shift = fields.optional::<String>("shift");
        let closed = fields.optional::<OnlyTrue>("closed");
        let extra = fields.optional::<OnlyTrue>("extra");
        let from = fields.optional::<TimeOfDay>("from");
        let to = fields.optional::<TimeOfDay>("to");
        let breaks = fields.optional::<Vec<Break>>("breaks");
        let missing = fields.optional::<Missing>("missing");
        describe(fields);
        if !check_keys(fields) {
            return None;
        }
        let (calendar, group) = (calendar?, group?);
        let (closed, extra, missing) = (closed?, extra?, missing?);
        let (from, to, breaks) = (from?, to?, breaks?);
        let difference = match (missing, closed) {
            (Some(Missing(people)), _) => Difference::Missing(people),
            (None, Some(OnlyTrue)) => Difference::Closed,
            (None, None) => Difference::Hours {
                from,
                to,
                breaks,
                extra: extra.is_some(),
            },
        };
        Some(Self {
            date: date?,
            of: calendar.or(group)?,
            shift: shift?,
            difference,
            place,
            path,
            values,
        })
    }
}

/// Where the value of each key of `node`, a mapping, was written, and each entry of a list.
fn values(node: &Node) -> BTreeMap<String, (Location, Vec<Location>)> {
    let Value::Map(entries) = node.value() else {
        return BTreeMap::new();
    };
    entries
        .iter()
        .map(|entry| {
            let list = match entry.value().value() {
                Value::List(list) => list.iter().map(Node::start).collect(),
                Value::Null
                | Value::Bool(_)
                | Value::Int(_)
                | Value::Float(_)
                | Value::Str(_)
                | Value::Map(_) => Vec::new(),
            };
            (entry.key().to_owned(), (entry.value().start(), list))
        })
        .collect()
}

/// Says in the schema what the keys mean and which go together, as [`check_keys`] does.
fn describe(fields: &mut Fields<'_, '_>) {
    for (key, text) in [
        (
            "date",
            "The local date. A shift belongs to the date it usually starts on, also where its \
             exception begins after midnight.",
        ),
        (
            "calendar",
            "The ShiftCalendar whose shift is different on that date.",
        ),
        (
            "group",
            "The Operator some of whose people are missing on that date.",
        ),
        (
            "shift",
            "The name of the shift. It may be left out with `closed` and with `missing`, which \
             then hold for each shift that starts on that date.",
        ),
        ("closed", "The shift does not take place."),
        (
            "extra",
            "The shift takes place on that date, though its `days` do not name it or it is a \
             holiday. Without `from`, `to` or `breaks` as usual.",
        ),
        (
            "from",
            "When the shift begins on that date. In a shift over midnight, a time before its \
             usual end is on the day after.",
        ),
        (
            "to",
            "When the shift ends on that date; at or before its start is the day after.",
        ),
        (
            "breaks",
            "All breaks of the shift on that date, inside its hours; `[]` for none. Left out: \
             the usual ones, as far as they lie inside its hours.",
        ),
        (
            "missing",
            "How many people of the group are missing. 0: all of them are there.",
        ),
    ] {
        fields.describe_key(key, text);
    }
    fields.rule(Json::object([(
        "oneOf",
        Json::Array(vec![has("calendar"), has("group")]),
    )]));
    let all = |keys: &[&str]| {
        Json::object([(
            "required",
            Json::Array(keys.iter().map(|key| Json::from(*key)).collect()),
        )])
    };
    let none = |keys: &[&str]| Json::object([("not", has_any(keys))]);
    let both = |a: Json, b: Json| Json::object([("allOf", Json::Array(vec![a, b]))]);
    fields.rule(Json::object([
        ("if", has("group")),
        (
            "then",
            both(
                all(&["missing"]),
                none(&["closed", "extra", "from", "to", "breaks"]),
            ),
        ),
        (
            "else",
            both(
                none(&["missing"]),
                Json::object([(
                    "oneOf",
                    Json::Array(vec![
                        both(all(&["closed"]), none(&["extra", "from", "to", "breaks"])),
                        both(
                            both(all(&["shift"]), none(&["closed"])),
                            has_any(&["extra", "from", "to", "breaks"]),
                        ),
                    ]),
                )]),
            ),
        ),
    ]));
}

/// A valid entry, which the errors give as their example.
const EXAMPLE: &str = "{date: \"2026-03-06\", calendar: two-shift, shift: early, to: \"12:00\"}";

/// Whether the keys of the entry go together; if not, says so.
fn check_keys(fields: &mut Fields<'_, '_>) -> bool {
    let Some(node) = fields.node().cloned() else {
        return false;
    };
    let wrote = |key: &str| fields.entry(key).is_some();
    let first = |keys: &[&'static str]| keys.iter().copied().find(|key| wrote(key));
    let hours = || first(&HOURS);
    let (calendar, group) = (wrote("calendar"), wrote("group"));
    let day = "{date: \"2026-03-06\", group: fitters, missing: 1}";
    let refused = if calendar && group {
        Some((
            "`calendar` and `group`".to_owned(),
            "one of them: two entries for a date on which both are different",
            EXAMPLE,
        ))
    } else if !calendar && !group {
        Some((
            "neither `calendar` nor `group`".to_owned(),
            "the `calendar` whose shift is different, or the `group` whose people are missing",
            EXAMPLE,
        ))
    } else if group && !wrote("missing") {
        Some((
            "a `group` without `missing`".to_owned(),
            "`missing`, how many of its people are missing",
            day,
        ))
    } else if let (true, Some(key)) = (group, first(&["closed", "extra"]).or_else(hours)) {
        Some((
            format!("`group` and `{key}`"),
            "`missing` alone beside `group`: the hours of people are those of their calendar, \
             which has its own entry",
            day,
        ))
    } else if calendar && wrote("missing") {
        Some((
            "`calendar` and `missing`".to_owned(),
            "`missing` beside `group`, the Operator whose people are missing",
            day,
        ))
    } else if let (true, Some(key)) = (wrote("closed"), first(&["extra"]).or_else(hours)) {
        Some((
            format!("`closed` and `{key}`"),
            "`closed` alone: a shift that does not take place has no hours; one that ends early \
             has `to`",
            EXAMPLE,
        ))
    } else if calendar && !wrote("closed") && !wrote("extra") && hours().is_none() {
        Some((
            "nothing that is different".to_owned(),
            "`from`, `to` or `breaks` for other hours, `closed: true` or `extra: true`",
            EXAMPLE,
        ))
    } else if calendar && !wrote("closed") && !wrote("shift") {
        Some((
            "no `shift`".to_owned(),
            "the name of the `shift` that has other hours or is extra; only `closed` may be \
             about all of them",
            EXAMPLE,
        ))
    } else {
        None
    };
    let Some((found, allowed, example)) = refused else {
        return true;
    };
    fields.decoder().not_allowed(&node, found, allowed, example);
    false
}

/// The `exceptions` section, sorted by date, what it is about and the shift, so that the
/// order they are written in does not change the model.
#[derive(Debug, Clone, Default)]
pub(crate) struct Exceptions(pub(crate) Vec<Exception>);

impl Decode for Exceptions {
    const EXPECTED: &'static str = "the exceptions section: a list of exceptions";
    const EXAMPLE: &'static str =
        "[{date: \"2026-03-06\", calendar: two-shift, shift: early, to: \"12:00\"}]";
    const SCHEMA_NAME: Option<&'static str> = Some("Exceptions");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let mut list = Vec::<Exception>::decode(node, cx)?;
        if list.len() > MAX_EXCEPTIONS {
            cx.not_allowed(
                node,
                format!("{} exceptions", list.len()),
                "at most 65535 exceptions",
                "a list for a shorter time",
            );
            return None;
        }
        let mut seen: BTreeMap<(Date, &str), Vec<&Exception>> = BTreeMap::new();
        for (i, one) in list.iter().enumerate() {
            let id = one.of.id();
            let same_day = seen.entry((one.date, id)).or_default();
            // One without a shift is about each of that date.
            let other = same_day.iter().find(|other| {
                other.shift.is_none() || one.shift.is_none() || other.shift == one.shift
            });
            if let Some(other) = other {
                let kind = LoadErrorKind::NotAllowed {
                    found: format!(
                        "a second exception for `{id}` on {}, after that at {}",
                        one.date, other.place
                    ),
                    allowed: "one exception per date and shift: put what is different into one \
                              entry, or name the shift in each"
                        .to_owned(),
                    example: other.encode().to_string(),
                };
                cx.within(Segment::Index(i), |cx| {
                    cx.error(one.place.location(), kind);
                });
                return None;
            }
            same_day.push(one);
        }
        list.sort_by(|a, b| (a.date, a.of.id(), a.shift()).cmp(&(b.date, b.of.id(), b.shift())));
        Some(Self(list))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Exception>()),
            (
                "description",
                Json::from(
                    "What is different on single dates: shifts with other hours, closed or \
                     extra, and people who are missing. It is not part of the system hash, as \
                     a new week is not another line.",
                ),
            ),
        ])
    }
}
