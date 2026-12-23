//! The small values of a file of shapes: numbers within limits, words, points and sizes.

use taktsim_model::{Decode, Decoder, Fields, Json, Node, Record, Schemas};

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
