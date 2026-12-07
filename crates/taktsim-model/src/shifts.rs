//! The `shifts` section and `experiment.offset_changes` (ADR-0037 §1, §3).
//!
//! The model crate learns no day, time or break: `shifts` holds references and three
//! words, as `control` does (ADR-0023 §2), and the domain that honours it
//! ([`Catalog::with_shifts`](crate::Catalog::with_shifts)) checks what the ids name.

use taktsim_units::instant::{LocalTime, LocalTimeError, SourceOffset, Timestamp, UtcOffset};

use crate::component::ComponentRef;
use crate::decode::{Decode, Decoder, Fields, Record, Schemas};
use crate::document::Start;
use crate::error::{FieldPath, LoadErrorKind, Location, Place, Segment};
use crate::json::{Encode, Json};
use crate::syntax::{Node, Value};

/// What a resource does with a cycle or changeover under way when working time ends
/// (`shifts[i].work`, ADR-0037 §5).
///
/// ```
/// use taktsim_model::{Format, WorkRule, decode_str};
///
/// assert_eq!(decode_str::<WorkRule>("finish", Format::Yaml)?, WorkRule::Finish);
/// assert_eq!(WorkRule::Pause.as_str(), "pause");
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkRule {
    /// The timer stops, and runs on when working time begins again.
    Pause,
    /// Work under way runs to its end; nothing new starts.
    Finish,
}

impl WorkRule {
    /// Both, in the order of the documents.
    pub const ALL: [Self; 2] = [Self::Pause, Self::Finish];

    /// The word in a model.
    ///
    /// ```
    /// assert_eq!(taktsim_model::WorkRule::Finish.as_str(), "finish");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Finish => "finish",
        }
    }
}

impl Encode for WorkRule {
    fn encode(&self) -> Json {
        self.as_str().into()
    }
}

impl Decode for WorkRule {
    const EXPECTED: &'static str =
        "what work under way does when working time ends: pause or finish";
    const EXAMPLE: &'static str = "pause";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let options = Self::ALL.map(|r| (r.as_str(), r));
        crate::document::one_of(node, cx, "work rule", &options)
    }

    fn schema(_: &mut Schemas) -> Json {
        let words = Self::ALL.iter().map(|r| Json::from(r.as_str())).collect();
        Json::object([
            ("enum", Json::Array(words)),
            (
                "description",
                Json::from(
                    "A cycle or changeover under way when working time ends: `pause` stops \
                     its timer until working time begins again, `finish` runs it to its end.",
                ),
            ),
        ])
    }
}

/// What a clock keyed to a calendar does while its resource is off: a repair, or the
/// up-time to the next failure (`shifts[i].repairs`, `.failures`, ADR-0037 §5).
///
/// ```
/// use taktsim_model::{ClockRule, Format, decode_str};
///
/// assert_eq!(decode_str::<ClockRule>("continue", Format::Yaml)?, ClockRule::Continue);
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClockRule {
    /// The clock stands still exactly while the resource is off.
    Pause,
    /// The clock runs on.
    Continue,
}

impl ClockRule {
    /// Both, in the order of the documents.
    pub const ALL: [Self; 2] = [Self::Pause, Self::Continue];

    /// The word in a model.
    ///
    /// ```
    /// assert_eq!(taktsim_model::ClockRule::Continue.as_str(), "continue");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Continue => "continue",
        }
    }
}

impl Encode for ClockRule {
    fn encode(&self) -> Json {
        self.as_str().into()
    }
}

impl Decode for ClockRule {
    const EXPECTED: &'static str = "what a clock does while off: pause or continue";
    const EXAMPLE: &'static str = "pause";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let options = Self::ALL.map(|r| (r.as_str(), r));
        crate::document::one_of(node, cx, "clock rule", &options)
    }

    fn schema(_: &mut Schemas) -> Json {
        let words = Self::ALL.iter().map(|r| Json::from(r.as_str())).collect();
        Json::object([
            ("enum", Json::Array(words)),
            (
                "description",
                Json::from(
                    "A repair or the up-time clock while the resource is off: `pause` \
                     stands it still, `continue` lets it run.",
                ),
            ),
        ])
    }
}

/// One entry of `shifts`: a calendar, the components that follow it, and what they do
/// with work under way, repairs and the up-time clock when working time ends (ADR-0037
/// §1). Which keys are required is the domain's to check, since it depends on what the
/// components are.
///
/// ```
/// fn followers(doc: &taktsim_model::Document) -> Vec<&str> {
///     doc.shifts().iter().flat_map(|s| s.applies_to().iter().map(|r| r.id())).collect()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct ShiftRule {
    calendar: ComponentRef,
    applies_to: Vec<ComponentRef>,
    work: Option<WorkRule>,
    repairs: Option<ClockRule>,
    failures: Option<ClockRule>,
    place: Place,
    path: FieldPath,
}

impl ShiftRule {
    /// The calendar's id.
    ///
    /// ```
    /// fn calendar(rule: &taktsim_model::ShiftRule) -> &str {
    ///     rule.calendar().id()
    /// }
    /// ```
    #[must_use]
    pub const fn calendar(&self) -> &ComponentRef {
        &self.calendar
    }

    /// The components that follow it, in the order written: at least one.
    ///
    /// ```
    /// fn count(rule: &taktsim_model::ShiftRule) -> usize {
    ///     rule.applies_to().len()
    /// }
    /// ```
    #[must_use]
    pub fn applies_to(&self) -> &[ComponentRef] {
        &self.applies_to
    }

    /// `work`, if written.
    ///
    /// ```
    /// fn finishes(rule: &taktsim_model::ShiftRule) -> bool {
    ///     rule.work() == Some(taktsim_model::WorkRule::Finish)
    /// }
    /// ```
    #[must_use]
    pub const fn work(&self) -> Option<WorkRule> {
        self.work
    }

    /// `repairs`, if written.
    ///
    /// ```
    /// fn repairs(rule: &taktsim_model::ShiftRule) -> Option<taktsim_model::ClockRule> {
    ///     rule.repairs()
    /// }
    /// ```
    #[must_use]
    pub const fn repairs(&self) -> Option<ClockRule> {
        self.repairs
    }

    /// `failures`, if written.
    ///
    /// ```
    /// fn failures(rule: &taktsim_model::ShiftRule) -> Option<taktsim_model::ClockRule> {
    ///     rule.failures()
    /// }
    /// ```
    #[must_use]
    pub const fn failures(&self) -> Option<ClockRule> {
        self.failures
    }

    /// Where the entry was written.
    ///
    /// ```
    /// fn line(rule: &taktsim_model::ShiftRule) -> usize {
    ///     rule.place().location().line()
    /// }
    /// ```
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// The entry's path, `shifts[i]`.
    ///
    /// ```
    /// fn path(rule: &taktsim_model::ShiftRule) -> String {
    ///     rule.path().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// The path of one of its keys, `shifts[i].<key>`.
    ///
    /// ```
    /// fn work_path(rule: &taktsim_model::ShiftRule) -> String {
    ///     rule.key_path("work").to_string()
    /// }
    /// ```
    #[must_use]
    pub fn key_path(&self, key: &str) -> FieldPath {
        let mut segments = self.path.segments().to_vec();
        segments.push(Segment::Key(key.to_owned()));
        FieldPath::from(segments)
    }
}

impl Encode for ShiftRule {
    /// `{calendar, applies_to, work?, repairs?, failures?}`.
    fn encode(&self) -> Json {
        Json::object([])
            .with("calendar", &self.calendar)
            .with("applies_to", &self.applies_to)
            .with_optional("work", self.work.as_ref())
            .with_optional("repairs", self.repairs.as_ref())
            .with_optional("failures", self.failures.as_ref())
    }
}

impl Record for ShiftRule {
    const EXPECTED: &'static str =
        "a shift rule: a mapping with `calendar`, `applies_to` and the rules that act";
    const EXAMPLE: &'static str = "{calendar: two-shift, applies_to: [cut], work: pause}";
    const SCHEMA_NAME: Option<&'static str> = Some("ShiftRule");
    const DESCRIPTION: Option<&'static str> = Some(
        "The components that follow a calendar, and what they do when working time ends \
         (ADR-0037 §1): `work` where a component does work, `repairs` and `failures` where \
         one can fail.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let place = Place::new(
            fields.decoder().file().map(str::to_owned),
            fields.node().map_or(Location::new(1, 1), Node::start),
        );
        let path = fields.decoder().path().clone();
        let calendar = fields.required::<ComponentRef>("calendar");
        let applies_to = fields.required::<Vec<ComponentRef>>("applies_to");
        // At least one id, as the check below says.
        fields.rule(Json::object([(
            "properties",
            Json::object([("applies_to", Json::object([("minItems", Json::from(1))]))]),
        )]));
        let work = fields.optional::<WorkRule>("work");
        let repairs = fields.optional::<ClockRule>("repairs");
        let failures = fields.optional::<ClockRule>("failures");
        let applies_to = applies_to?;
        if applies_to.is_empty() {
            let at = fields
                .entry("applies_to")
                .map_or(place.location(), |e| e.value().start());
            let kind = LoadErrorKind::TooFew {
                what: "`applies_to`",
                min: 1,
                found: 0,
                example: "[cut]",
            };
            fields
                .decoder()
                .within(Segment::Key("applies_to".to_owned()), |cx| {
                    cx.error(at, kind);
                });
            return None;
        }
        Some(Self {
            calendar: calendar?,
            applies_to,
            work: work?,
            repairs: repairs?,
            failures: failures?,
            place,
            path,
        })
    }
}

/// The `shifts` section: its entries in the order written, which is the order of the
/// calendar's messages (ADR-0037 §6).
#[derive(Debug, Clone, Default)]
pub(crate) struct Shifts(pub(crate) Vec<ShiftRule>);

impl Decode for Shifts {
    const EXPECTED: &'static str = "the shifts section: a list of shift rules";
    const EXAMPLE: &'static str = "[{calendar: two-shift, applies_to: [cut], work: pause}]";
    const SCHEMA_NAME: Option<&'static str> = Some("Shifts");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Vec::<ShiftRule>::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<ShiftRule>()),
            (
                "description",
                Json::from(
                    "Which components follow which shift calendar, and what they do when \
                     working time ends (ADR-0037 §1).",
                ),
            ),
        ])
    }
}

/// One entry of `experiment.offset_changes`: the instant from which local time has the
/// offset it is written with (ADR-0037 §3). Its text is canonical as a start's.
///
/// ```
/// use taktsim_model::{Format, OffsetChange, decode_str};
///
/// let change: OffsetChange = decode_str("\"2026-03-29T03:00:00+02:00\"", Format::Yaml)?;
/// assert_eq!(change.instant().to_string(), "2026-03-29T01:00:00Z");
/// assert_eq!(change.offset().minutes(), 120);
/// assert_eq!(change.to_string(), "2026-03-29T03:00:00+02:00");
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OffsetChange(Start);

impl OffsetChange {
    /// The instant of the change.
    ///
    /// ```
    /// fn instant(c: taktsim_model::OffsetChange) -> taktsim_units::instant::Timestamp {
    ///     c.instant()
    /// }
    /// ```
    #[must_use]
    pub const fn instant(self) -> Timestamp {
        self.0.instant()
    }

    /// The offset from then on.
    ///
    /// ```
    /// fn offset(c: taktsim_model::OffsetChange) -> i16 {
    ///     c.offset().minutes()
    /// }
    /// ```
    #[must_use]
    pub const fn offset(self) -> UtcOffset {
        self.0.offset()
    }
}

impl std::fmt::Display for OffsetChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl Encode for OffsetChange {
    /// The canonical text.
    fn encode(&self) -> Json {
        Json::from(self.0.to_string())
    }
}

impl Decode for OffsetChange {
    const EXPECTED: &'static str =
        "an offset change: an RFC 3339 date-time with its new UTC offset, quoted";
    const EXAMPLE: &'static str = "\"2026-03-29T03:00:00+02:00\"";
    const SCHEMA_NAME: Option<&'static str> = Some("OffsetChange");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        match text.parse::<Start>() {
            Ok(start) => Some(Self(start)),
            Err(reason) => {
                let kind = LoadErrorKind::InvalidOffsetChange {
                    found: text.clone(),
                    reason,
                };
                cx.error(node.start(), kind);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from(crate::document::START_PATTERN)),
            (
                "description",
                Json::from(
                    "The instant from which local time has the offset written with it \
                     (ADR-0037 §3): an RFC 3339 date-time with `Z` or `±hh:mm`.",
                ),
            ),
        ])
    }
}

/// The local time of an experiment: its start's offset, then each change (ADR-0037 §3).
pub(crate) fn local_time(
    start: Start,
    changes: &[OffsetChange],
) -> Result<LocalTime, LocalTimeError> {
    let changes: Vec<(Timestamp, UtcOffset)> =
        changes.iter().map(|c| (c.instant(), c.offset())).collect();
    LocalTime::new(start.instant(), start.offset(), &changes)
}

/// The error of offset changes that do not fit `start`, with the index of the change it
/// is about, or `None` when they fit.
fn offset_change_error(
    start: Start,
    changes: &[OffsetChange],
) -> Option<(Option<usize>, LoadErrorKind)> {
    let error = match local_time(start, changes) {
        Ok(_) => return None,
        Err(LocalTimeError::TooMany { count }) => (
            None,
            LoadErrorKind::NotAllowed {
                found: format!("{count} offset changes"),
                allowed: format!("at most {} offset changes", LocalTime::MAX_CHANGES),
                example: "[\"2026-03-29T03:00:00+02:00\"]".to_owned(),
            },
        ),
        Err(LocalTimeError::NotAfter { index }) => (
            Some(index),
            LoadErrorKind::NotAllowed {
                found: changes[index].to_string(),
                allowed: format!(
                    "an instant after {}",
                    index
                        .checked_sub(1)
                        .map_or_else(|| format!("the start, {start}"), |i| changes[i].to_string())
                ),
                example: "\"2026-03-29T03:00:00+02:00\"".to_owned(),
            },
        ),
        Err(LocalTimeError::SameOffset { index }) => (
            Some(index),
            LoadErrorKind::NotAllowed {
                found: changes[index].to_string(),
                allowed: "an offset other than the one in force before it".to_owned(),
                example: "\"2026-03-29T03:00:00+02:00\"".to_owned(),
            },
        ),
        Err(LocalTimeError::Overlaps {
            index,
            begins,
            previous_ends,
        }) => (
            Some(index),
            LoadErrorKind::NotAllowed {
                found: format!(
                    "{}, whose stretch of local time begins at {begins}",
                    changes[index]
                ),
                allowed: format!(
                    "a change whose skipped or repeated local time begins at or after \
                     {previous_ends}, where the stretch of {} ends, so local time never \
                     runs backwards",
                    changes[index - 1]
                ),
                // The same change a week after the one before, past any stretch.
                example: format!(
                    "\"{}\"",
                    Timestamp::from_unix_nanos(
                        changes[index - 1]
                            .instant()
                            .as_unix_nanos()
                            .saturating_add(WEEK_NANOS)
                    )
                    .rfc3339(SourceOffset::Known(changes[index].offset()))
                ),
            },
        ),
        Err(_) => (
            None,
            LoadErrorKind::NotAllowed {
                found: "offset changes".to_owned(),
                allowed: "offset changes after the start, each with a new offset".to_owned(),
                example: "[\"2026-03-29T03:00:00+02:00\"]".to_owned(),
            },
        ),
    };
    Some(error)
}

/// A week in nanoseconds: an example change after the one before is a week later.
const WEEK_NANOS: i64 = 7 * 86_400 * 1_000_000_000;

/// Checks `experiment.offset_changes` against `start` (ADR-0037 §3, §11): `start` beside
/// it, at most [`LocalTime::MAX_CHANGES`], each after the one before with another
/// offset, and local time never running backwards. Records each error and returns
/// `false` on one.
pub(crate) fn offset_changes_fit(
    fields: &mut Fields<'_, '_>,
    start: Option<Start>,
    changes: &[OffsetChange],
) -> bool {
    if changes.is_empty() {
        return true;
    }
    let list_at = fields
        .entry("offset_changes")
        .map_or(Location::new(1, 1), |e| e.value().start());
    let Some(start) = start else {
        let at = fields.node().map_or(list_at, Node::start);
        let kind = LoadErrorKind::MissingField {
            field: "start",
            expected: "the instant simulation time zero stands for, which offset changes \
                       are counted from",
            example: "start: \"2026-03-02T06:00:00+01:00\"",
        };
        fields
            .decoder()
            .within(Segment::Key("start".to_owned()), |cx| cx.error(at, kind));
        return false;
    };
    let item_at = |fields: &Fields<'_, '_>, index: usize| {
        fields
            .entry("offset_changes")
            .and_then(|e| {
                let Value::List(items) = e.value().value() else {
                    return None;
                };
                items.get(index).map(Node::start)
            })
            .unwrap_or(list_at)
    };
    let Some((index, kind)) = offset_change_error(start, changes) else {
        return true;
    };
    let at = index.map_or(list_at, |i| item_at(fields, i));
    fields.decoder().within(
        Segment::Key("offset_changes".to_owned()),
        |cx| match index {
            Some(i) => cx.within(Segment::Index(i), |cx| cx.error(at, kind)),
            None => cx.error(at, kind),
        },
    );
    false
}
