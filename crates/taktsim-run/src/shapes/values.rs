//! The small values of a file of shapes: numbers within limits, words, points and sizes.

use taktsim_model::{Decode, Decoder, Fields, Json, Node, Record, Schemas, Value};

use super::solid::{Along, Point, Side};

/// A number from `$low` to `$high`.
macro_rules! number {
    ($(#[$doc:meta])* $name:ident, $low:literal, $high:literal, $expected:literal, $example:literal) => {
        $(#[$doc])*
        pub(super) struct $name(pub(super) f64);

        impl Decode for $name {
            const EXPECTED: &'static str = $expected;
            const EXAMPLE: &'static str = $example;

            fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
                let (taktsim_model::Value::Int(_) | taktsim_model::Value::Float(_)) = node.value()
                else {
                    cx.wrong_type::<Self>(node);
                    return None;
                };
                let number = f64::decode(node, cx)?;
                if !($low..=$high).contains(&number) {
                    cx.not_allowed(node, number.to_string(), Self::EXPECTED, Self::EXAMPLE);
                    return None;
                }
                Some(Self(number))
            }

            fn schema(_: &mut Schemas) -> Json {
                Json::object([
                    ("type", Json::from("number")),
                    ("minimum", Json::from($low)),
                    ("maximum", Json::from($high)),
                ])
            }
        }
    };
}

number!(
    /// A place along an axis, or a way along it.
    Coordinate, -10.0, 10.0, "a number from -10 to 10", "0.1"
);
number!(
    /// How wide, deep, high or thick a part is.
    Extent, 0.01, 10.0, "a number from 0.01 to 10", "0.2"
);
number!(
    /// How wide a station is.
    StationWidth, 0.2, 8.0, "a number from 0.2 to 8", "2.4"
);
number!(
    /// How deep a station is, or how high.
    StationExtent, 0.2, 4.0, "a number from 0.2 to 4", "2.4"
);
number!(
    /// How large the top is, compared with the underside.
    Taper, 0.0, 4.0, "a number from 0 to 4", "0.5"
);
number!(
    /// How far a turn goes.
    Degrees, -360.0, 360.0, "a number from -360 to 360, in degrees", "90"
);

number!(
    /// A share of a cycle, of a way or of a size.
    Share, 0.0, 1.0, "a number from 0 to 1", "0.5"
);

/// How often a part is repeated.
pub(super) struct Count(pub(super) u32);

impl Decode for Count {
    const EXPECTED: &'static str = "a whole number from 2 to 64";
    const EXAMPLE: &'static str = "3";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = u32::decode(node, cx)?;
        if !(2..=64).contains(&count) {
            cx.not_allowed(node, count.to_string(), Self::EXPECTED, Self::EXAMPLE);
            return None;
        }
        Some(Self(count))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("integer")),
            ("minimum", Json::from(2)),
            ("maximum", Json::from(64)),
        ])
    }
}

/// One of a few words.
macro_rules! words {
    ($name:ident, $what:literal, $expected:literal, $example:literal, [$($word:literal => $value:expr),+ $(,)?]) => {
        impl ::taktsim_model::Decode for $name {
            const EXPECTED: &'static str = $expected;
            const EXAMPLE: &'static str = $example;

            fn decode(
 node: &::taktsim_model::Node,
 cx: &mut ::taktsim_model::Decoder,
) -> Option<Self> {
                let ::taktsim_model::Value::Str(text) = node.value() else {
                    cx.wrong_type::<Self>(node);
                    return None;
                };
                let words = [$($word),+];
                let found = [$(($word, $value)),+].into_iter().find(|(word, _)| word == text);
                if found.is_none() {
                    $crate::shapes::unknown(node, cx, $what, text, &words);
                }
                found.map(|(_, value)| value)
            }

            fn schema(_: &mut ::taktsim_model::Schemas) -> ::taktsim_model::Json {
                ::taktsim_model::Json::object([(
"enum",
::taktsim_model::Json::Array(vec![$(::taktsim_model::Json::from($word)),+]),
)])
            }
        }
    };
}

pub(super) use words;

words!(Along, "axis", "`right`, `front` or `up`", "up", [
    "right" => Along::Right,
    "front" => Along::Front,
    "up" => Along::Up,
]);

words!(Side, "side", "`left`, `right`, `front` or `back`", "front", [
    "left" => Side::Left,
    "right" => Side::Right,
    "front" => Side::Front,
    "back" => Side::Back,
]);

/// A place, or a way from one to another.
pub(super) struct At(pub(super) Point);

impl Record for At {
    const EXPECTED: &'static str = "a place such as `{right: 0.1, up: 0.2}`";
    const EXAMPLE: &'static str = "{right: 0.1, up: 0.2}";
    const SCHEMA_NAME: Option<&'static str> = Some("Place");
    const DESCRIPTION: Option<&'static str> = Some(
        "How far to the right, to the front and up; a number below 0 goes the other way, and what is left out is 0. In a station, 0 is its middle, on the floor; in a unit, the middle of its underside. A station without a shape of its own is about 2.4 wide and deep.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let [right, front, up] = ["right", "front", "up"].map(|key| {
            let part = fields.optional::<Coordinate>(key);
            part.map(|part| part.map_or(0.0, |part| part.0))
        });
        Some(Self([right?, front?, up?]))
    }
}

/// How wide, deep and high a part is.
pub(super) fn extents(fields: &mut Fields<'_, '_>) -> [Option<f64>; 3] {
    ["width", "depth", "height"].map(|key| fields.required::<Extent>(key).map(|part| part.0))
}

/// The room of a station.
pub(super) struct Room(pub(super) Point);

impl Record for Room {
    const EXPECTED: &'static str = "a size such as `{width: 2.4, depth: 2.4, height: 2}`";
    const EXAMPLE: &'static str = "{width: 2.4, depth: 2.4, height: 2}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The room the station takes. Every part lies within it, also while it moves: half of `width` to each side, half of `depth` to the front and to the back, `height` up from the floor.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let width = fields.required::<StationWidth>("width");
        let depth = fields.required::<StationExtent>("depth");
        let height = fields.required::<StationExtent>("height");
        Some(Self([width?.0, depth?.0, height?.0]))
    }
}

/// How many steps a motion has at most.
const MOST_STEPS: usize = 16;

/// One step of a motion: at which share of the cycle, and how far out it is then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Step {
    pub(super) when: f64,
    pub(super) out: f64,
}

impl Decode for Step {
    const EXPECTED: &'static str = "a step such as `[0.5, 1]`";
    const EXAMPLE: &'static str = "[0.5, 1]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        if !matches!(node.value(), Value::List(_)) {
            cx.wrong_type::<Self>(node);
            return None;
        }
        let pair = Vec::<Share>::decode(node, cx)?;
        if let [when, out] = pair.as_slice() {
            let (when, out) = (when.0, out.0);
            return Some(Self { when, out });
        }
        cx.not_allowed(
            node,
            format!("a list of {}", pair.len()),
            "two numbers: the share of the cycle, and how far out it is then",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Share>()),
            ("minItems", Json::from(2)),
            ("maxItems", Json::from(2)),
        ])
    }
}

/// Steps, one later than the other.
pub(super) struct Steps(pub(super) Vec<Step>);

impl Decode for Steps {
    const EXPECTED: &'static str = "a list of steps such as `[[0, 0], [0.5, 1], [1, 0]]`";
    const EXAMPLE: &'static str = "[[0, 0], [0.5, 1], [1, 0]]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(there) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if !(2..=MOST_STEPS).contains(&there.len()) {
            let (found, most) = (there.len(), MOST_STEPS);
            let allowed = format!("2 to {most} steps");
            cx.not_allowed(node, format!("{found} steps"), allowed, Self::EXAMPLE);
            return None;
        }
        let steps = Vec::<Step>::decode(node, cx)?;
        if let Some([one, next]) = steps
            .array_windows()
            .find(|[one, next]| next.when <= one.when)
        {
            let found = format!("a step at {} after one at {}", next.when, one.when);
            let allowed = "steps each of which is later than the one before";
            cx.not_allowed(node, found, allowed, Self::EXAMPLE);
            return None;
        }
        Some(Self(steps))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Step>()),
            ("minItems", Json::from(2)),
            ("maxItems", Json::from(16)),
        ])
    }
}

/// Whether and when a part shines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lit {
    Never,
    /// While the station works.
    Works,
    /// Then too, and as far as a motion is out.
    With(String),
}

impl Decode for Lit {
    const EXPECTED: &'static str = "true, false or the name of a motion";
    const EXAMPLE: &'static str = "true";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Bool(true) => Some(Self::Works),
            Value::Bool(false) => Some(Self::Never),
            Value::Str(name) => Some(Self::With(name.clone())),
            Value::Null | Value::Int(_) | Value::Float(_) | Value::List(_) | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        let types = ["boolean", "string"].map(Json::from);
        Json::object([("type", Json::Array(types.into()))])
    }
}

/// How many motions a part follows at most: a hand, an arm and what that stands on.
pub(super) const MOST_JOINTS: usize = 3;

/// The motions that a part follows, one after the other.
pub(super) struct Moves(pub(super) Vec<String>);

impl Decode for Moves {
    const EXPECTED: &'static str = "the name of a motion, or a list of up to three";
    const EXAMPLE: &'static str = "lift";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let names = match node.value() {
            Value::Str(name) => return Some(Self(vec![name.clone()])),
            Value::List(_) => Vec::<String>::decode(node, cx)?,
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                return None;
            }
        };
        if !(1..=MOST_JOINTS).contains(&names.len()) {
            let found = format!("a list of {}", names.len());
            cx.not_allowed(node, found, "one to three names", Self::EXAMPLE);
            return None;
        }
        let mut counted = names.iter().enumerate();
        if let Some((_, name)) = counted.find(|(at, name)| names[..*at].contains(name)) {
            cx.not_allowed(
                node,
                format!("`{name}` twice"),
                "each motion once",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(names))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let name = schemas.of::<String>();
        let list = Json::object([
            ("type", Json::from("array")),
            ("items", name.clone()),
            ("minItems", Json::from(1)),
            ("maxItems", Json::from(3)),
            ("uniqueItems", Json::from(true)),
        ]);
        Json::object([("oneOf", Json::Array(vec![name, list]))])
    }
}
