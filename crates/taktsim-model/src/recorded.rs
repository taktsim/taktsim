//! The `recorded` section: the stops that stations had at stated times (ADR-0077).
//!
//! An entry says at which station, of which kind, when each stop began and how long it took;
//! or that one kind of a station is still drawn. A station with an entry draws none of its
//! other stops. Whether the station can stop and has the kind is the domain's to check
//! ([`Catalog::with_recorded`](crate::Catalog::with_recorded)).

use std::collections::{BTreeMap, BTreeSet};

use taktsim_units::SimDuration;
use taktsim_units::instant::Timestamp;

use crate::component::ComponentRef;
use crate::decode::{Decode, Decoder, Fields, Record, Schemas, text};
use crate::document::{Experiment, Start};
use crate::error::{FieldPath, LoadErrorKind, Location, Place, Segment};
use crate::json::{Encode, Json};
use crate::syntax::{Node, Value};

/// The most entries of a model, and the most stops of one.
const MOST: usize = 65_535;

/// How long a stop took: not nothing.
struct Lasts(SimDuration);

impl Decode for Lasts {
    const EXPECTED: &'static str = "how long the stop took, such as `14min`";
    const EXAMPLE: &'static str = "14min";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let time = SimDuration::decode(node, cx)?;
        if time == SimDuration::ZERO {
            cx.not_allowed(
                node,
                time.to_string(),
                "longer than 0s: a stop that took no time is none",
                Self::EXAMPLE,
            );
            return None;
        }
        if time > RecordedStop::LONGEST {
            cx.not_allowed(
                node,
                time.to_string(),
                format!(
                    "at most {}; a stop that goes on past the end of the run has the same \
                     effect, however long it is",
                    RecordedStop::LONGEST
                ),
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(time))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<SimDuration>()
    }
}

/// A stop that a station had.
///
/// ```
/// fn is_long(stop: &taktsim_model::RecordedStop) -> bool {
///     stop.lasts().as_secs_f64() > 600.0
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedStop {
    from: Start,
    lasts: SimDuration,
}

impl RecordedStop {
    /// The longest that a stop can be: a hundred years of 365 days. A run with a start lasts
    /// 292 years at most, and the clock goes on to 584, so each stop's end is on it.
    ///
    /// ```
    /// assert_eq!(taktsim_model::RecordedStop::LONGEST.to_string(), "36500d");
    /// ```
    pub const LONGEST: SimDuration = SimDuration::from_nanos(36_500 * 86_400_000_000_000);

    /// The instant it began.
    ///
    /// ```
    /// fn began(stop: &taktsim_model::RecordedStop) -> String {
    ///     stop.from().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn from(&self) -> Timestamp {
        self.from.instant()
    }

    /// How long it took, without the station's time off.
    ///
    /// ```
    /// fn minutes(stop: &taktsim_model::RecordedStop) -> f64 {
    ///     stop.lasts().as_secs_f64() / 60.0
    /// }
    /// ```
    #[must_use]
    pub const fn lasts(&self) -> SimDuration {
        self.lasts
    }
}

impl Encode for RecordedStop {
    fn encode(&self) -> Json {
        Json::object([])
            .with("from", &self.from)
            .with("lasts", &self.lasts)
    }
}

impl Record for RecordedStop {
    const EXPECTED: &'static str = "a stop: a mapping with `from` and `lasts`";
    const EXAMPLE: &'static str = "{from: \"2026-03-17T07:12:00+01:00\", lasts: 14min}";
    const SCHEMA_NAME: Option<&'static str> = Some("RecordedStop");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required::<Start>("from");
        let lasts = fields.required::<Lasts>("lasts");
        fields.describe_key(
            "from",
            "When the stop began. One in the station's time off is played when that is over.",
        );
        fields.describe_key(
            "lasts",
            "How long the station stood, without its time off and with any wait for people; at most 36500d.",
        );
        Some(Self {
            from: from?,
            lasts: lasts?.0,
        })
    }
}

/// The stops of an entry, each with a place in the list.
struct Times(Vec<RecordedStop>);

impl Decode for Times {
    const EXPECTED: &'static str = "a list of stops, empty for none";
    const EXAMPLE: &'static str = "[{from: \"2026-03-17T07:12:00+01:00\", lasts: 14min}]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let list = Vec::<RecordedStop>::decode(node, cx)?;
        if list.len() > MOST {
            cx.not_allowed(
                node,
                format!("{} stops", list.len()),
                "at most 65535 stops of one kind",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(list))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<RecordedStop>()),
            ("maxItems", Json::from(MOST as u64)),
            (
                "description",
                Json::from(
                    "The stops, each as the plant lists it. Empty: the station had none. One \
                     outside the run is not played.",
                ),
            ),
        ])
    }
}

/// `drawn`, which is only ever true.
struct Drawn;

impl Decode for Drawn {
    const EXPECTED: &'static str = "true";
    const EXAMPLE: &'static str = "true";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        if bool::decode(node, cx)? {
            return Some(Self);
        }
        cx.not_allowed(
            node,
            "false",
            "`drawn: true`, or `times` in its place: a kind without an entry is not drawn",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("const", Json::from(true)),
            (
                "description",
                Json::from(
                    "This kind is drawn as in a model without `recorded`: for stops that the \
                     plant never lists, such as those under two minutes.",
                ),
            ),
        ])
    }
}

/// One entry of `recorded`: the stops that a station had, of one kind or of none.
///
/// ```
/// fn stops(doc: &taktsim_model::Document) -> usize {
///     doc.recorded().iter().map(|entry| entry.times().len()).sum()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Recorded {
    at: ComponentRef,
    stop: Option<String>,
    /// `None` for a kind that is drawn.
    times: Option<Vec<RecordedStop>>,
    place: Place,
    path: FieldPath,
    /// Where the value of each key was written.
    values: BTreeMap<String, Location>,
}

impl Recorded {
    /// The station.
    ///
    /// ```
    /// fn at(entry: &taktsim_model::Recorded) -> &str {
    ///     entry.at().id()
    /// }
    /// ```
    #[must_use]
    pub const fn at(&self) -> &ComponentRef {
        &self.at
    }

    /// The kind of its stops, as the station's `stops` names it; `None` for stops of no kind.
    ///
    /// ```
    /// fn has_a_kind(entry: &taktsim_model::Recorded) -> bool {
    ///     entry.stop().is_some()
    /// }
    /// ```
    #[must_use]
    pub fn stop(&self) -> Option<&str> {
        self.stop.as_deref()
    }

    /// The stops, in the order written; none for a kind that [is drawn](Self::is_drawn).
    ///
    /// ```
    /// fn first(entry: &taktsim_model::Recorded) -> Option<String> {
    ///     entry.times().first().map(|stop| stop.from().to_string())
    /// }
    /// ```
    #[must_use]
    pub fn times(&self) -> &[RecordedStop] {
        self.times.as_deref().unwrap_or_default()
    }

    /// Whether the kind is still drawn, `drawn: true`, in place of stated times.
    ///
    /// ```
    /// fn states_times(entry: &taktsim_model::Recorded) -> bool {
    ///     !entry.is_drawn()
    /// }
    /// ```
    #[must_use]
    pub const fn is_drawn(&self) -> bool {
        self.times.is_none()
    }

    /// Where the entry was written.
    ///
    /// ```
    /// fn line(entry: &taktsim_model::Recorded) -> usize {
    ///     entry.place().location().line()
    /// }
    /// ```
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// The entry's path, `recorded[i]`.
    ///
    /// ```
    /// fn path(entry: &taktsim_model::Recorded) -> String {
    ///     entry.path().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// Where the value of `key` was written, and its path, `recorded[i].<key>`; the place is
    /// the entry's if it has no such key.
    ///
    /// ```
    /// fn path_of_times(entry: &taktsim_model::Recorded) -> String {
    ///     entry.value("times").1.to_string()
    /// }
    /// ```
    #[must_use]
    pub fn value(&self, key: &str) -> (Place, FieldPath) {
        let at = self.values.get(key).copied();
        (
            Place::new(
                self.place.file().map(str::to_owned),
                at.unwrap_or(self.place.location()),
            ),
            self.path.child(Segment::Key(key.to_owned())),
        )
    }
}

impl Encode for Recorded {
    /// `{at, stop?, times}` or `{at, stop, drawn}`.
    fn encode(&self) -> Json {
        let stop = self.stop.as_deref().map(Json::from);
        let entry = Json::object([])
            .with("at", &self.at)
            .with_optional("stop", stop.as_ref());
        match &self.times {
            Some(times) => entry.with("times", times),
            None => entry.with("drawn", &Json::from(true)),
        }
    }
}

impl Record for Recorded {
    const EXPECTED: &'static str = "the stops of one station: a mapping with `at` and `times`, and with `stop` for one kind \
         of them";
    const EXAMPLE: &'static str =
        "{at: weld, stop: jam, times: [{from: \"2026-03-17T07:12:00+01:00\", lasts: 14min}]}";
    const SCHEMA_NAME: Option<&'static str> = Some("Recorded");
    const DESCRIPTION: Option<&'static str> = Some(
        "The stops that one station had, of one kind, or of none without `stop`. A station \
         with an entry draws none of its own stops in the whole run: what the entries list are \
         all it had, except a kind with `drawn: true`.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let place = Place::new(
            fields.decoder().file().map(str::to_owned),
            fields.node().map_or(Location::new(1, 1), Node::start),
        );
        let path = fields.decoder().path().clone();
        let values = fields.node().map(values).unwrap_or_default();
        let at = fields.required::<ComponentRef>("at");
        let stop = fields.optional::<KindOfStop>("stop");
        let times = fields.optional::<Times>("times");
        let drawn = fields.optional::<Drawn>("drawn");
        fields.describe_key("at", "The Machine, Assembly, Inspection or Split.");
        let alone = |key: &str| Json::object([("required", Json::Array(vec![Json::from(key)]))]);
        let one = ["times", "drawn"].map(alone);
        fields.rule(Json::object([("oneOf", Json::Array(one.into()))]));
        fields.needs("drawn", &["stop"]);
        let (stop, times, drawn) = (stop?, times?, drawn?);
        let refused = match (&times, &drawn, &stop) {
            (Some(_), None, _) | (None, Some(Drawn), Some(_)) => None,
            (Some(_), Some(Drawn), _) => Some((
                "`times` and `drawn`",
                "one of the two: the stops that are listed, or a kind that is drawn",
            )),
            (None, None, _) => Some((
                "neither `times` nor `drawn`",
                "`times`, the stops that the station had, `[]` for none; or `drawn: true` for a \
                 kind that is still drawn",
            )),
            (None, Some(Drawn), None) => Some((
                "`drawn` without `stop`",
                "`drawn` beside the `stop` that is drawn; a station of which every stop is \
                 drawn has no entry",
            )),
        };
        if let (Some((found, allowed)), Some(node)) = (refused, fields.node()) {
            fields
                .decoder()
                .not_allowed(node, found, allowed, <Self as Record>::EXAMPLE);
            return None;
        }
        Some(Self {
            at: at?,
            stop: stop.map(|stop| stop.0),
            times: times.map(|times| times.0),
            place,
            path,
            values,
        })
    }
}

/// The name of a kind of stop.
struct KindOfStop(String);

impl Decode for KindOfStop {
    const EXPECTED: &'static str = "the name of a kind of stop, such as `jam`";
    const EXAMPLE: &'static str = "jam";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        text(node, cx, Self::EXAMPLE).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<ComponentRef>().with(
            "description",
            &"The kind, as the station's `stops` names it. Left out: stops of no kind.",
        )
    }
}

/// Where the value of each key of `node`, a mapping, was written.
fn values(node: &Node) -> BTreeMap<String, Location> {
    let Value::Map(entries) = node.value() else {
        return BTreeMap::new();
    };
    entries
        .iter()
        .map(|entry| (entry.key().to_owned(), entry.value().start()))
        .collect()
}

/// The `recorded` section.
#[derive(Debug, Clone, Default)]
pub(crate) struct RecordedStops(pub(crate) Vec<Recorded>);

impl Decode for RecordedStops {
    const EXPECTED: &'static str = "the recorded section: a list of the stops that stations had";
    const EXAMPLE: &'static str =
        "[{at: weld, times: [{from: \"2026-03-17T07:12:00+01:00\", lasts: 14min}]}]";
    const SCHEMA_NAME: Option<&'static str> = Some("RecordedStops");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let list = Vec::<Recorded>::decode(node, cx)?;
        if list.len() > MOST {
            cx.not_allowed(
                node,
                format!("{} entries", list.len()),
                "at most 65535 entries",
                "one entry for all stops of a kind, in its `times`",
            );
            return None;
        }
        Some(Self(list))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Recorded>()),
            (
                "description",
                Json::from(
                    "The stops that stations had at stated times, played as they were. It is \
                     not part of the system hash, as another day is not another line. Needs \
                     `experiment.start`.",
                ),
            ),
        ])
    }
}

/// What the section needs of the rest of the document: a start, and one entry for each kind
/// of a station.
pub(crate) fn check(
    recorded: &[Recorded],
    experiment: &Experiment,
) -> Vec<(Place, FieldPath, LoadErrorKind)> {
    let mut broken = Vec::new();
    if let (Some(first), None) = (recorded.first(), experiment.start()) {
        let path = FieldPath::from(vec![
            Segment::Key("experiment".to_owned()),
            Segment::Key("start".to_owned()),
        ]);
        let kind = LoadErrorKind::MissingField {
            field: "start",
            expected: "the instant simulation time zero stands for, which the times of \
                       `recorded` are counted from",
            example: "start: \"2026-03-02T06:00:00+01:00\"",
        };
        broken.push((first.place.clone(), path, kind));
    }
    let mut seen = BTreeSet::new();
    for entry in recorded {
        if !seen.insert((entry.at.id(), entry.stop())) {
            let of = entry
                .stop()
                .map_or_else(|| "of no kind".to_owned(), |stop| format!("`{stop}`"));
            let kind = LoadErrorKind::NotAllowed {
                found: format!("a second entry for the stops {of} of `{}`", entry.at.id()),
                allowed: "one entry for each kind of a station, with all its stops in `times`"
                    .to_owned(),
                example: <Recorded as Record>::EXAMPLE.to_owned(),
            };
            broken.push((entry.place.clone(), entry.path.clone(), kind));
        }
    }
    broken
}
