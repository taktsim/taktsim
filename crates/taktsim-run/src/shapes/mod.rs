//! The shapes of a model's stations and units, `line.shapes.yaml` beside `line.yaml`
//! (ADR-0066). A trial: any version may change the format and all that is here. No run
//! reads the file, and no result depends on it.

mod check;
mod motion;
mod part;
mod solid;
mod values;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use taktsim_model::{
    Decode, Decoder, Encode, Entry, Fields, Format, Json, LoadErrorKind, Node, Record, Schemas,
    Segment, Value, decode_str, record_schema, suggest,
};

use self::motion::{AXES, Motion, Placed, on_the_way};
use self::part::{Part, UnitPart};
use self::solid::{Point, Solid, add, numbers, sub};
use self::values::{At, Lit, Room};
use crate::diagnostic::{Diagnostic, Failure, FailureClass};

pub(crate) use self::check::shapes_check_schema;
pub use self::check::{SHAPES_CHECK_FORMAT, ShapesCheck, StationShape, UnitShape, check_shapes};

/// The format of a file of shapes, the only one that this version reads.
const SHAPES_FORMAT: &str = "0.1";

/// The largest file that is read, in bytes.
const MAX_SHAPES_FILE: usize = 1024 * 1024;

/// How many shapes a file has at most, and how many units with one.
const MOST_SHAPES: usize = 64;
/// How many solids a shape has at most, each copy counted.
const MOST_SOLIDS: usize = 64;
/// The same for a unit: there can be thousands of them.
const MOST_UNIT_SOLIDS: usize = 8;
const MOST_MOTIONS: usize = 8;
/// The most room that a station takes, as the numbers of its `size` allow.
const STATION_ROOM: Point = [8.0, 4.0, 4.0];
/// The most room that a unit takes.
const UNIT_ROOM: Point = [0.7, 0.6, 0.6];
/// How far a part may stand out by rounding.
const ROUNDING: f64 = 1e-3;

/// The word of the format, whose error says why another one is not read.
struct ShapesFormat;

impl Decode for ShapesFormat {
    const EXPECTED: &'static str = "\"0.1\", in quotes";
    const EXAMPLE: &'static str = "\"0.1\"";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Str(text) if text == SHAPES_FORMAT => Some(Self),
            Value::Str(text) => {
                cx.not_allowed(
                    node,
                    format!("\"{text}\""),
                    format!(
                        "\"{SHAPES_FORMAT}\", the only format of shapes that this version of taktsim reads; it is a trial, and any version may change it"
                    ),
                    Self::EXAMPLE,
                );
                None
            }
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::List(_)
            | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([("const", Json::from(SHAPES_FORMAT))])
    }
}

/// Records a word that is not among `allowed`.
fn unknown(node: &Node, cx: &mut Decoder, what: &'static str, found: &str, allowed: &[&str]) {
    let kind = LoadErrorKind::UnknownValue {
        what,
        found: found.to_owned(),
        allowed: allowed.iter().map(|word| (*word).to_owned()).collect(),
        suggestion: suggest(found, allowed.iter().copied()),
    };
    cx.error(node.start(), kind);
}

/// Records a name that is used and not among those described under `under`.
fn undescribed(
    node: &Node,
    cx: &mut Decoder,
    what: &'static str,
    under: &str,
    found: &str,
    (known, example): (&[&str], &str),
) {
    if !known.is_empty() {
        unknown(node, cx, what, found, known);
        return;
    }
    let name = Json::from(found);
    cx.not_allowed(
        node,
        name.to_string(),
        format!("the name of a {what} under `{under}`, which has none yet"),
        format!("{under}: {{{name}: {example}}}"),
    );
}

/// `a`, `b` or `c`.
fn choice(keys: &[&str]) -> String {
    let quoted: Vec<String> = keys.iter().map(|key| format!("`{key}`")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} or {last}", others.join(", ")),
        None => String::new(),
    }
}

/// In the schema: a mapping that has `key`.
fn required(key: &str) -> Json {
    Json::object([("required", Json::Array(vec![Json::from(key)]))])
}

/// Whether the mapping has one of `keys` and no second one; `None` with the error if not.
/// That is an error of the mapping, as no value of the second one would do.
fn exactly_one(
    fields: &mut Fields<'_, '_>,
    keys: &[&'static str],
    example: &'static str,
) -> Option<()> {
    let each = keys.iter().map(|key| required(key)).collect();
    fields.rule(Json::object([("oneOf", Json::Array(each))]));
    let node = fields.node()?;
    let there: Vec<_> = keys.iter().filter_map(|key| fields.entry(key)).collect();
    let allowed = format!("one of {}", choice(keys));
    match there.as_slice() {
        [_] => Some(()),
        [] => {
            fields.decoder().not_allowed(node, "none", allowed, example);
            None
        }
        [first, second, ..] => {
            let found = format!("`{}` beside `{}`", second.key(), first.key());
            let node = second.value();
            fields.decoder().not_allowed(node, found, allowed, example);
            None
        }
    }
}

/// Whether the mapping has at most one of two keys; `None` with the error if not.
fn not_both(
    fields: &mut Fields<'_, '_>,
    [one, other]: [&'static str; 2],
    allowed: &str,
    example: &str,
) -> Option<()> {
    let both = Json::Array(vec![Json::from(one), Json::from(other)]);
    fields.rule(Json::object([("not", Json::object([("required", both)]))]));
    fields.node()?;
    let (Some(_), Some(entry)) = (fields.entry(one), fields.entry(other)) else {
        return Some(());
    };
    let (node, found) = (entry.value(), format!("`{other}` beside `{one}`"));
    fields.decoder().not_allowed(node, found, allowed, example);
    None
}

/// Entries by name, in the order of the file.
#[derive(Debug, Clone, PartialEq)]
struct Named<T>(Vec<(String, T)>);

impl<T> Default for Named<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Named<T> {
    fn names(&self) -> Vec<&str> {
        self.0.iter().map(|(name, _)| name.as_str()).collect()
    }

    fn drawn(&self, draw: impl Fn(&T) -> Json) -> Json {
        let entries = self.0.iter();
        Json::Object(entries.map(|(name, of)| (name.clone(), draw(of))).collect())
    }
}

/// What entries by name can be.
trait ByName: Decode {
    /// One valid mapping by name.
    const NAMED: &'static str;
}

impl ByName for Shape {
    const NAMED: &'static str = "{oven: {size: {width: 2.4, depth: 2.4, height: 1}, work: {up: 0.6}, parts: {body: {box: {width: 2.4, depth: 1.2, height: 0.6}}}}}";
}

/// The shape of a station, by the id of that.
impl ByName for String {
    const NAMED: &'static str = "{weld: oven}";
}

impl ByName for Unit {
    const NAMED: &'static str =
        "{housing: {parts: {body: {box: {width: 0.6, depth: 0.4, height: 0.3}}}}}";
}

impl ByName for Motion {
    const NAMED: &'static str = "{lift: {slide: {up: 0.1}}}";
}

impl ByName for Part {
    const NAMED: &'static str = "{body: {box: {width: 0.2, depth: 0.2, height: 0.2}}}";
}

impl ByName for UnitPart {
    const NAMED: &'static str = Part::NAMED;
}

impl<T: ByName> Decode for Named<T> {
    const EXPECTED: &'static str = "a mapping by name";
    const EXAMPLE: &'static str = T::NAMED;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Map(entries) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        // Each entry is read, so that each error is said.
        let read = entries.iter().map(|entry| {
            let name = entry.key().to_owned();
            let value = cx.within(Segment::Key(name.clone()), |cx| {
                T::decode(entry.value(), cx)
            });
            value.map(|value| (name, value))
        });
        let read: Vec<Option<(String, T)>> = read.collect();
        read.into_iter().collect::<Option<_>>().map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            ("additionalProperties", schemas.of::<T>()),
        ])
    }
}

/// The entries at `key`, unless there are too many: it takes long to look at each.
fn few<T: ByName>(fields: &mut Fields<'_, '_>, key: &'static str) -> Option<Named<T>> {
    let read = fields.optional_with::<Named<T>, _>(key, |node, cx| {
        if let Value::Map(entries) = node.value()
            && entries.len() > MOST_SHAPES
        {
            let found = entries.len();
            let allowed = format!("at most {MOST_SHAPES} {key}");
            cx.not_allowed(node, format!("{found} {key}"), allowed, T::NAMED);
            return None;
        }
        Named::decode(node, cx)
    });
    read.map(Option::unwrap_or_default)
}

/// Whether the entries at `key` are at most `most`; `None` with the error if not.
fn at_most<T: ByName>(
    fields: &mut Fields<'_, '_>,
    key: &'static str,
    found: usize,
    most: usize,
    what: &str,
) -> Option<()> {
    let node = fields.entry(key).map(Entry::value);
    let Some(node) = node.filter(|_| found > most) else {
        return Some(());
    };
    fields.decoder().within(Segment::Key(key.to_owned()), |cx| {
        let found = format!("{found} {what}");
        cx.not_allowed(node, found, format!("at most {most} {what}"), T::NAMED);
    });
    None
}

/// The shape of a station.
#[derive(Debug, Clone, PartialEq)]
struct Shape {
    size: Point,
    work: Point,
    motions: Named<Motion>,
    parts: Named<Part>,
}

impl Record for Shape {
    const EXPECTED: &'static str = "a shape, with `size`, `work` and `parts`";
    const EXAMPLE: &'static str = "{size: {width: 2.4, depth: 2.4, height: 1}, work: {up: 0.6}, parts: {table: {box: {width: 2.4, depth: 1.2, height: 0.6}}}}";
    const SCHEMA_NAME: Option<&'static str> = Some("Shape");
    const DESCRIPTION: Option<&'static str> = Some(
        "The shape of a station, as it is seen from above, from its front right corner: only what is on top, at the front and at the right shows. A line of sight falls as fast as it goes back and to the left: through an opening in the front one sees the floor inside, and of the back wall only as much as the opening is higher than the room is deep; what is 1 high hides what lies up to 1 behind it and to its left. A unit is about 0.6 wide, 0.4 deep and 0.4 high. It comes from the left at `front` 0, 0.3 above the floor, goes straight to `work` and later straight on to the right side, through whatever stands there; in a station that only feeds another one it comes from behind and leaves to the front. The viewer adds the name, the units, and in front of the station a plate that shows the state.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let size = fields.required::<Room>("size");
        let work = fields.required::<At>("work");
        fields.describe_key(
            "work",
            "Where a unit lies while it is worked on: the middle of its underside. It stays there until its cycle is over: no part can carry it.",
        );
        let motions = fields.optional::<Named<Motion>>("motions");
        fields.describe_key(
            "motions",
            "What happens in each cycle, by a name that parts give as `moves` to follow it, or as `lit` to shine with it; at most 8.",
        );
        let parts = fields.required::<Named<Part>>("parts");
        fields.describe_key(
            "parts",
            "What it is made of, by any name; at most 64 solids, each copy of a `row` or a `ring` counted.",
        );
        let motions = motions.map(Option::unwrap_or_default);
        let few = motions.as_ref().is_none_or(|motions| {
            let found = motions.0.len();
            at_most::<Motion>(fields, "motions", found, MOST_MOTIONS, "motions").is_some()
        });
        let parts = parts?;
        let solids = parts.0.iter().map(|(_, part)| part.solids.len()).sum();
        has_parts::<Part>(fields, solids, MOST_SOLIDS)?;
        // Names are compared only once there are few of them.
        if !few {
            return None;
        }
        let known = motions.as_ref().map(Named::names);
        let names = known.is_none_or(|known| all_known(fields, &parts, &known));
        let shape = Self {
            size: size?.0,
            work: work?.0,
            motions: motions?,
            parts,
        };
        (names && shape.fits(fields)).then_some(shape)
    }
}

/// Whether there are parts and not too many solids; `None` with the error if not.
fn has_parts<T: ByName>(fields: &mut Fields<'_, '_>, solids: usize, most: usize) -> Option<()> {
    let node = fields.entry("parts")?.value();
    if solids > 0 {
        return at_most::<T>(fields, "parts", solids, most, "solids, each copy counted");
    }
    fields
        .decoder()
        .within(Segment::Key("parts".to_owned()), |cx| {
            cx.not_allowed(node, "no part", "at least one part", T::NAMED);
        });
    None
}

/// What stands at `key` in the mapping `node`, for an error there.
fn inside<'n>(node: &'n Node, key: &str) -> Option<&'n Node> {
    let Value::Map(entries) = node.value() else {
        return None;
    };
    let entry = entries.iter().find(|entry| entry.key() == key)?;
    Some(entry.value())
}

/// The node of the part `name`.
fn part_of<'n>(fields: &Fields<'n, '_>, name: &str) -> Option<&'n Node> {
    inside(fields.entry("parts")?.value(), name)
}

/// What `lit` can be in a shape without motions.
const LIT_WITHOUT_MOTIONS: &str =
    "true, false, or the name of a motion under `motions`, which has none yet";

/// Whether each part moves and shines by motions that there are.
fn all_known(fields: &mut Fields<'_, '_>, parts: &Named<Part>, known: &[&str]) -> bool {
    let mut all = true;
    for (name, part) in &parts.0 {
        let moves = part.moves.iter().map(|motion| ("moves", motion));
        let lit = match &part.lit {
            Lit::With(motion) => Some(("lit", motion)),
            Lit::Never | Lit::Works => None,
        };
        for (key, motion) in moves.chain(lit) {
            if known.contains(&motion.as_str()) {
                continue;
            }
            all = false;
            let node = part_of(fields, name).and_then(|part| inside(part, key));
            let Some(node) = node else { continue };
            within_part(fields, name, |cx| {
                cx.within(Segment::Key(key.to_owned()), |cx| {
                    let described = (known, <Motion as Record>::EXAMPLE);
                    let say = |node: &Node, cx: &mut Decoder| {
                        // Who writes `lit: red` may not want a motion at all.
                        if key == "lit" && known.is_empty() {
                            let found = Json::from(motion.as_str()).to_string();
                            cx.not_allowed(node, found, LIT_WITHOUT_MOTIONS, "true");
                        } else {
                            undescribed(node, cx, "motion", "motions", motion, described);
                        }
                    };
                    // In a list, the name itself is what is wrong.
                    let Value::List(names) = node.value() else {
                        return say(node, cx);
                    };
                    let is =
                        |name: &Node| matches!(name.value(), Value::Str(name) if name == motion);
                    if let Some((at, node)) = names.iter().enumerate().find(|(_, name)| is(name)) {
                        cx.within(Segment::Index(at), |cx| say(node, cx));
                    }
                });
            });
        }
    }
    all
}

fn within_part(fields: &mut Fields<'_, '_>, name: &str, say: impl FnOnce(&mut Decoder)) {
    let parts = Segment::Key("parts".to_owned());
    fields.decoder().within(parts, |cx| {
        cx.within(Segment::Key(name.to_owned()), say);
    });
}

/// The least and the greatest of some points along each axis.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Reach {
    low: Point,
    high: Point,
}

impl Reach {
    fn of(points: impl IntoIterator<Item = Point>) -> Self {
        let nowhere = Self {
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
        };
        nowhere.with(points)
    }

    /// The least and the greatest of these and of more points.
    fn with(self, points: impl IntoIterator<Item = Point>) -> Self {
        points.into_iter().fold(self, |reach, point| Self {
            low: std::array::from_fn(|axis| reach.low[axis].min(point[axis])),
            high: std::array::from_fn(|axis| reach.high[axis].max(point[axis])),
        })
    }

    /// The room of a station, with what a part may be out of it.
    fn room([width, depth, height]: Point) -> Self {
        let [right, front] = [width, depth].map(|size| size / 2.0 + ROUNDING);
        Self {
            low: [-right, -front, -ROUNDING],
            high: [right, front, height + ROUNDING],
        }
    }

    fn holds(&self, other: &Self) -> bool {
        (0..3).all(|axis| self.low[axis] <= other.low[axis] && other.high[axis] <= self.high[axis])
    }

    /// The smallest one along the axes that holds this one where it is moved to.
    fn around(&self, placed: &Placed) -> Self {
        let half = |high: f64, low: f64| f64::midpoint(high, -low);
        let far: Point = std::array::from_fn(|axis| half(self.high[axis], self.low[axis]));
        let middle = placed.point(std::array::from_fn(|axis| self.high[axis] - far[axis]));
        let ways = AXES.map(|axis| placed.way(axis).map(f64::abs));
        let far = std::array::from_fn(|axis| (0..3).map(|way| ways[way][axis] * far[way]).sum());
        Self {
            low: sub(middle, far),
            high: add(middle, far),
        }
    }

    /// The first way in which it leaves a room of `size`, in words.
    fn leaves(&self, size: Point) -> Option<(String, String)> {
        let room = |axis: usize| match axis {
            2 => (0.0, size[2]),
            _ => (-size[axis] / 2.0, size[axis] / 2.0),
        };
        ["right", "front", "up"]
            .iter()
            .enumerate()
            .find_map(|(axis, name)| {
                let (low, high) = room(axis);
                let out = if self.high[axis] > high + ROUNDING {
                    self.high[axis]
                } else if self.low[axis] < low - ROUNDING {
                    self.low[axis]
                } else {
                    return None;
                };
                let allowed = format!("`{name}` from {} to {}", short(low), short(high));
                Some((format!("`{name}` = {}", short(out)), allowed))
            })
    }

    /// The smallest size of a room that it fits in.
    fn size(&self) -> Point {
        let level = |axis: usize| 2.0 * self.high[axis].max(-self.low[axis]);
        [level(0), level(1), self.high[2]]
    }
}

/// The nearest place to `point` in a room of `size`, as it is written.
fn nearest(point: Point, size: Point) -> String {
    let [right, front] = [0, 1].map(|axis| point[axis].clamp(-size[axis] / 2.0, size[axis] / 2.0));
    let place = [
        ("right", right),
        ("front", front),
        ("up", point[2].clamp(0.0, size[2])),
    ];
    let named = place.map(|(name, number)| (name, short(number)));
    let there = named.iter().filter(|(_, number)| number != "0");
    let there: Vec<String> = there
        .map(|(name, number)| format!("{name}: {number}"))
        .collect();
    format!("{{{}}}", there.join(", "))
}

/// A number for a person, to three places.
fn short(number: f64) -> String {
    ((number * 1e3).round() / 1e3 + 0.0).to_string()
}

/// The next larger one with a single place.
fn roomy(number: f64) -> String {
    short(((number - ROUNDING) * 10.0).ceil().max(2.0) / 10.0)
}

/// A part on several joints, and how far it reaches, at rest and on its way.
type Joined<'a> = (&'a Part, &'a mut (Reach, Reach));

impl Shape {
    /// How far each part reaches, at rest and on its way. What several joints do is looked at
    /// closely only where a part may leave `room`: within it, less can be told.
    fn reaches(&self, room: &Reach) -> Vec<(Reach, Reach)> {
        let parts = self.parts.0.iter();
        let mut reaches: Vec<_> = parts.map(|(_, part)| self.reach(part)).collect();
        // What hangs on the same joints goes the same way.
        let mut joined: BTreeMap<Vec<usize>, Vec<Joined>> = BTreeMap::new();
        for ((_, part), reach) in self.parts.0.iter().zip(&mut reaches) {
            if part.moves.len() > 1 {
                let nth = |name| self.motions.0.iter().position(|(known, _)| known == name);
                let joints = part.moves.iter().filter_map(nth).collect();
                joined.entry(joints).or_default().push((part, reach));
            }
        }
        if joined.is_empty() {
            return reaches;
        }
        let motions: Vec<&Motion> = self.motions.0.iter().map(|(_, motion)| motion).collect();
        let course = on_the_way(&motions);
        for (joints, mut parts) in joined {
            let joints: Vec<_> = joints.iter().filter_map(|nth| course.get(*nth)).collect();
            let Some((nearest, others)) = joints.split_first() else {
                continue;
            };
            for (moment, placed) in nearest.iter().enumerate() {
                let others = others.iter().filter_map(|joint| joint.get(moment));
                let placed = others.fold(*placed, |placed, joint| placed.then(joint));
                for (part, (rest, reach)) in &mut parts {
                    let inside = |around: &Reach| room.holds(around) || reach.holds(around);
                    if inside(&rest.around(&placed)) {
                        continue;
                    }
                    let outside = part.solids.iter();
                    let outside = outside.filter(|solid| !inside(&solid.around(&placed)));
                    let points = outside.flat_map(Solid::points);
                    *reach = reach.with(points.map(|point| placed.point(point)));
                }
            }
        }
        reaches
    }

    /// How far the part reaches, at rest and on its way, if it follows one motion at most.
    fn reach(&self, part: &Part) -> (Reach, Reach) {
        let points: Vec<Point> = part.solids.iter().flat_map(Solid::points).collect();
        let rest = Reach::of(points.iter().copied());
        let named = |name: &String| self.motions.0.iter().find(|(known, _)| known == name);
        let on_the_way = match part.moves.as_slice() {
            [only] => named(only).map(|(_, motion)| {
                Reach::of(points.iter().flat_map(|point| motion.farthest(*point)))
            }),
            _ => None,
        };
        (rest, on_the_way.unwrap_or(rest))
    }

    /// Whether the unit and each part are within the station's room. If a part is not, a
    /// room is named that all of them would have.
    fn fits(&self, fields: &mut Fields<'_, '_>) -> bool {
        let mut all = true;
        if let Some((found, allowed)) = Reach::of([self.work]).leaves(self.size)
            && let Some(node) = fields.entry("work").map(Entry::value)
        {
            all = false;
            fields
                .decoder()
                .within(Segment::Key("work".to_owned()), |cx| {
                    let example = nearest(self.work, self.size);
                    let allowed = format!("{allowed}, by `size`");
                    cx.not_allowed(node, format!("a place at {found}"), allowed, example);
                });
        }
        let reaches = self.reaches(&Reach::room(self.size));
        let whole = reaches.iter().fold(self.size, |size, (_, reach)| {
            let wanted = reach.size();
            std::array::from_fn(|axis| size[axis].max(wanted[axis]))
        });
        let [width, depth, height] = whole.map(roomy);
        let larger = format!("size: {{width: {width}, depth: {depth}, height: {height}}}");
        let can_be = (0..3).all(|axis| whole[axis] <= STATION_ROOM[axis] + ROUNDING);
        for ((name, _), (rest, on_the_way)) in self.parts.0.iter().zip(reaches) {
            let leaves = rest.leaves(self.size);
            let moving = if leaves.is_none() { " as it moves" } else { "" };
            let Some((found, allowed)) = leaves.or_else(|| on_the_way.leaves(self.size)) else {
                continue;
            };
            all = false;
            let Some(node) = part_of(fields, name) else {
                continue;
            };
            let found = format!("a part that reaches {found}{moving}");
            // No room goes below the floor.
            let helps = can_be && on_the_way.low[2] >= -ROUNDING;
            let example = if helps {
                &larger
            } else {
                <Part as Record>::EXAMPLE
            };
            within_part(fields, name, |cx| {
                cx.not_allowed(node, found, format!("{allowed}, by `size`"), example);
            });
        }
        all
    }

    fn drawn(&self) -> Json {
        let motions = self.motions.0.iter().map(|(_, motion)| motion.encode());
        let names = self.motions.names();
        let parts = self.parts.0.iter().map(|(_, part)| part.drawn(&names));
        Json::object([
            ("size", numbers([&self.size])),
            ("work", numbers([&self.work])),
            ("motions", Json::Array(motions.collect())),
            ("parts", Json::Array(parts.collect())),
        ])
    }
}

/// The shape of a unit.
#[derive(Debug, Clone, PartialEq)]
struct Unit {
    parts: Named<UnitPart>,
}

impl Record for Unit {
    const EXPECTED: &'static str = "a shape, with `parts`";
    const EXAMPLE: &'static str = "{parts: {body: {box: {width: 0.6, depth: 0.4, height: 0.3}}}}";
    const SCHEMA_NAME: Option<&'static str> = Some("Unit");
    const DESCRIPTION: Option<&'static str> = Some(
        "The shape of a unit, around the middle of its underside: at most 0.7 wide, 0.6 deep and 0.6 high.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let parts = fields.required::<Named<UnitPart>>("parts");
        fields.describe_key(
            "parts",
            "What it is made of, by any name; at most 8 solids, each copy counted.",
        );
        let parts = parts?;
        let solids = parts.0.iter().map(|(_, part)| part.solids.len()).sum();
        has_parts::<UnitPart>(fields, solids, MOST_UNIT_SOLIDS)?;
        let mut all = true;
        for (name, part) in &parts.0 {
            let reach = Reach::of(part.solids.iter().flat_map(solid::Solid::points));
            let Some((found, allowed)) = reach.leaves(UNIT_ROOM) else {
                continue;
            };
            all = false;
            let Some(node) = part_of(fields, name) else {
                continue;
            };
            let found = format!("a part that reaches {found}");
            within_part(fields, name, |cx| {
                let allowed = format!("{allowed}, for a unit");
                cx.not_allowed(node, found, allowed, <UnitPart as Record>::EXAMPLE);
            });
        }
        all.then_some(Self { parts })
    }
}

impl Unit {
    fn drawn(&self) -> Json {
        let parts = self.parts.0.iter().map(|(_, part)| part.drawn());
        Json::object([("parts", Json::Array(parts.collect()))])
    }
}

/// The shapes that a person or an agent gave to stations and units. Those it does not name
/// keep the symbols of the viewer.
///
/// ```
/// use taktsim_run::Shapes;
///
/// let text = "
/// format: \"0.1\"
/// shapes:
///   oven:
///     size: {width: 3, depth: 2, height: 1.5}
///     work: {up: 0.5}
///     parts:
///       body: {box: {width: 3, depth: 2, height: 1.5}}
/// stations: {bake: oven}
/// ";
/// assert_eq!(Shapes::read(text)?.drawn()["stations"]["bake"], "oven");
///
/// let failure = Shapes::read(&text.replace("height: 1.5}}", "height: 1.8}}")).unwrap_err();
/// let line = &failure.diagnostics[0];
/// assert_eq!(line.path.as_deref(), Some("shapes.oven.parts.body"));
/// assert_eq!(line.example.as_deref(), Some("size: {width: 3, depth: 2, height: 1.8}"));
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shapes {
    described: Named<Shape>,
    stations: Named<String>,
    units: Named<Unit>,
    other_units: Option<Unit>,
}

impl Record for Shapes {
    const EXPECTED: &'static str = "a file of shapes";
    const EXAMPLE: &'static str = "{format: \"0.1\", shapes: {}, stations: {}, units: {}}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The shapes of the stations and units of `line.yaml` in the viewer: the file `line.shapes.yaml` beside it. No run reads it. To draw a machine, begin with what people know it by, such as its outline and its tool, and give stations alike one shape. `taktsim shapes line.yaml` checks the file, and `taktsim view line.yaml` shows it and follows each change. The format is a trial: any version of taktsim may change it.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ShapesFormat>("format");
        // What another version meant is not judged by the rules of this one.
        if fields.node().is_some() && format.is_none() {
            fields.skip_rest();
            return None;
        }
        let shapes = few::<Shape>(fields, "shapes");
        fields.describe_key(
            "shapes",
            "The shapes of stations, by a name of your own; at most 64.",
        );
        let stations = fields.optional::<Named<String>>("stations");
        fields.describe_key(
            "stations",
            "Which component has which shape: the `id` of the component, and the name of the shape. A Machine, an Assembly, a Split and an Inspection can have one; the others keep their symbols.",
        );
        let units = few::<Unit>(fields, "units");
        fields.describe_key(
            "units",
            "The shape of a unit of each material or product, by its `id`; at most 64.",
        );
        let other_units = fields.optional::<Unit>("other_units");
        fields.describe_key(
            "other_units",
            "The shape of every unit that `units` does not name, such as all units of a model without materials.",
        );
        let stations = stations.map(Option::unwrap_or_default);
        let named = match (&shapes, &stations) {
            (Some(shapes), Some(stations)) => all_described(fields, stations, &shapes.names()),
            _ => false,
        };
        let (shapes, stations, units) = (shapes?, stations?, units?);
        named.then_some(Self {
            described: shapes,
            stations,
            units,
            other_units: other_units?,
        })
    }
}

/// Whether each station has a shape that is described.
fn all_described(fields: &mut Fields<'_, '_>, stations: &Named<String>, known: &[&str]) -> bool {
    let Some(Value::Map(entries)) = fields.entry("stations").map(|entry| entry.value().value())
    else {
        return true;
    };
    let mut all = true;
    // `stations` has all entries, in their order.
    for ((id, name), entry) in stations.0.iter().zip(entries) {
        if known.contains(&name.as_str()) {
            continue;
        }
        all = false;
        fields
            .decoder()
            .within(Segment::Key("stations".to_owned()), |cx| {
                cx.within(Segment::Key(id.clone()), |cx| {
                    let described = (known, <Shape as Record>::EXAMPLE);
                    undescribed(entry.value(), cx, "shape", "shapes", name, described);
                });
            });
    }
    all
}

impl Shapes {
    /// Reads the text of a file of shapes, which is YAML.
    ///
    /// # Errors
    ///
    /// A [`Failure`] of the class `Invalid` with every error found, each with its path.
    ///
    /// ```
    /// assert!(taktsim_run::Shapes::read("format: \"0.1\"").is_ok());
    /// assert!(taktsim_run::Shapes::read("format: \"0.2\"").is_err());
    /// ```
    pub fn read(text: &str) -> Result<Self, Failure> {
        decode_str(text, Format::Yaml).or_else(|errors| {
            // What the loader says of an empty file is about models.
            if matches!(errors.first().kind(), LoadErrorKind::Empty) {
                return Self::read("{}");
            }
            let lines = errors.iter().map(Diagnostic::from).collect();
            Err(Failure::new(FailureClass::Invalid, lines))
        })
    }

    /// Reads the file at `path`; `None` if there is none.
    ///
    /// # Errors
    ///
    /// A [`Failure`] of the class `Io` if it cannot be read, or as of [`read`](Self::read).
    /// Each error names the file, without its directory.
    ///
    /// ```
    /// use std::path::Path;
    ///
    /// assert_eq!(taktsim_run::Shapes::read_file(Path::new("nowhere.shapes.yaml"))?, None);
    /// # Ok::<(), taktsim_run::Failure>(())
    /// ```
    pub fn read_file(path: &Path) -> Result<Option<Self>, Failure> {
        let invalid = |line| Failure::new(FailureClass::Invalid, vec![line]);
        let read = match read_bytes(path) {
            Ok(bytes) => String::from_utf8(bytes)
                .map_err(|_| {
                    invalid(Diagnostic::error(
                        "model.not_utf8",
                        "the file is not UTF-8 text",
                    ))
                })
                .and_then(|text| Self::read(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => Err(Failure::new(
                FailureClass::Io,
                vec![Diagnostic::error(
                    "model.io",
                    format!("cannot read the file: {error}"),
                )],
            )),
        };
        read.map(Some).map_err(|mut failure| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            for line in &mut failure.diagnostics {
                line.file = Some(name.to_string_lossy().into_owned());
            }
            failure
        })
    }

    /// What the page draws: every shape as solids with numbers for corners, each copy one
    /// of its own. Part of the trial, and known to the page of the same version only.
    ///
    /// ```
    /// use taktsim_model::Json;
    ///
    /// let drawn = taktsim_run::Shapes::default().drawn();
    /// assert_eq!(drawn["shapes"], Json::object([]));
    /// ```
    #[must_use]
    pub fn drawn(&self) -> Json {
        Json::object([
            ("shapes", self.described.drawn(Shape::drawn)),
            (
                "stations",
                self.stations.drawn(|name| Json::from(name.as_str())),
            ),
            ("units", self.units.drawn(Unit::drawn)),
        ])
        .with_optional(
            "other_units",
            self.other_units.as_ref().map(Unit::drawn).as_ref(),
        )
    }
}

/// The bytes of the file at `path`, if it is a file and not too large.
fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    // Opening something else, such as a pipe, could wait for ever.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("it is not a file"));
    }
    let mut bytes = Vec::new();
    let most = MAX_SHAPES_FILE as u64 + 1;
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SHAPES_FILE {
        return Err(io::Error::other("it is over 1 MiB"));
    }
    Ok(bytes)
}

/// The file of shapes of the model at `model`: beside it, with `.shapes.yaml` in the place
/// of the ending.
///
/// ```
/// use std::path::Path;
/// use taktsim_run::shapes_file;
///
/// assert_eq!(shapes_file(Path::new("plant/line.yaml")), Path::new("plant/line.shapes.yaml"));
/// ```
#[must_use]
pub fn shapes_file(model: &Path) -> PathBuf {
    model.with_extension("shapes.yaml")
}

/// The JSON Schema of a file of shapes.
pub(crate) fn shapes_schema() -> Json {
    record_schema::<Shapes>()
}

#[cfg(test)]
mod tests;
