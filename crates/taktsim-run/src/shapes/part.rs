//! The parts of a shape: one solid each, or a few alike.

use taktsim_model::{Encode, Fields, Json, Record};

use super::solid::{Along, Point, Side, Solid, Turn, scaled};
use super::values::{At, Count, Extent, Lit, Moves, Taper, extents, words};
use super::{exactly_one, not_both};

/// How far a part stands out from the others, in the light theme and in the dark one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Plain,
    Soft,
    Strong,
}

words!(Tone, "tone", "`plain`, `soft` or `strong`", "soft", [
    "plain" => Tone::Plain,
    "soft" => Tone::Soft,
    "strong" => Tone::Strong,
]);

/// What a part of a station is like: a body that stands out so far, or something to look
/// through, of which only the edges and a little more are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Body(Tone),
    Glass,
    Mesh,
}

words!(Face, "tone", "`plain`, `soft`, `strong`, `glass` or `mesh`", "soft", [
    "plain" => Face::Body(Tone::Plain),
    "soft" => Face::Body(Tone::Soft),
    "strong" => Face::Body(Tone::Strong),
    "glass" => Face::Glass,
    "mesh" => Face::Mesh,
]);

/// A part of a station.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Part {
    pub(super) solids: Vec<Solid>,
    face: Face,
    pub(super) lit: Lit,
    signal: bool,
    pub(super) moves: Vec<String>,
}

/// A part of a unit: it neither shines nor moves.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct UnitPart {
    pub(super) solids: Vec<Solid>,
    tone: Tone,
}

struct Cuboid(Solid);

impl Record for Cuboid {
    const EXPECTED: &'static str = "a box such as `{width: 0.4, depth: 0.3, height: 0.2}`";
    const EXAMPLE: &'static str = "{width: 0.4, depth: 0.3, height: 0.2}";
    const SCHEMA_NAME: Option<&'static str> = Some("Box");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let size = extents(fields);
        let taper = fields.optional::<Taper>("taper");
        fields.describe_key(
            "taper",
            "How large the top is, compared with the underside, which has the `width` and `depth` given: 0.5 is narrow at the top, 0 is a point, 2 a funnel. 1 if left out.",
        );
        let taper = taper?.map_or(1.0, |taper| taper.0);
        Some(Self(Solid::cuboid(known(size)?, taper)))
    }
}

struct Cylinder(Solid);

impl Record for Cylinder {
    const EXPECTED: &'static str = "a cylinder such as `{width: 0.3, depth: 0.3, height: 0.5}`";
    const EXAMPLE: &'static str = "{width: 0.3, depth: 0.3, height: 0.5}";
    const SCHEMA_NAME: Option<&'static str> = Some("Cylinder");
    const DESCRIPTION: Option<&'static str> = Some(
        "Without `taper` it fills a box of this size: `width`, `depth` and `height` are those of the box.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let size = extents(fields);
        let along = fields.optional::<Along>("axis");
        fields.describe_key(
            "axis",
            "`up`, if left out: it stands. `right`: it lies along the flow. `front`: one end looks to the front.",
        );
        let taper = fields.optional::<Taper>("taper");
        fields.describe_key(
            "taper",
            "How large the end that `axis` points to is, compared with the other one, which has the size given. 1 if left out.",
        );
        let along = along?.unwrap_or(Along::Up);
        let taper = taper?.map_or(1.0, |taper| taper.0);
        Some(Self(Solid::cylinder(known(size)?, along, taper)))
    }
}

struct Wedge(Solid);

impl Record for Wedge {
    const EXPECTED: &'static str =
        "a wedge such as `{width: 0.4, depth: 0.3, height: 0.2, low: front}`";
    const EXAMPLE: &'static str = "{width: 0.4, depth: 0.3, height: 0.2, low: front}";
    const SCHEMA_NAME: Option<&'static str> = Some("Wedge");
    const DESCRIPTION: Option<&'static str> =
        Some("A box whose top falls to its underside at the side `low`.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let size = extents(fields);
        let low = fields.required::<Side>("low");
        Some(Self(Solid::wedge(known(size)?, low?)))
    }
}

struct Bar(Solid);

impl Record for Bar {
    const EXPECTED: &'static str =
        "a bar such as `{from: {up: 0.1}, to: {right: 0.2, up: 0.5}, thick: 0.1}`";
    const EXAMPLE: &'static str = "{from: {up: 0.1}, to: {right: 0.2, up: 0.5}, thick: 0.1}";
    const SCHEMA_NAME: Option<&'static str> = Some("Bar");
    const DESCRIPTION: Option<&'static str> = Some(
        "A straight bar between two places, such as an arm, a strut or a pipe; with `wide`, a leaning plate. They are the middles of its ends.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required::<At>("from");
        let to = fields.required::<At>("to");
        let thick = fields.required::<Extent>("thick");
        let wide = fields.optional::<Extent>("wide");
        fields.describe_key(
            "wide",
            "Its width, level with the floor; along the flow if the bar stands upright. As `thick` if left out.",
        );
        let (from, to, thick) = (from?.0, to?.0, thick?.0);
        let wide = wide?.map_or(thick, |wide| wide.0);
        let bar = Solid::bar(from, to, thick, wide);
        if bar.is_none()
            && let Some(node) = fields.node()
        {
            fields.decoder().not_allowed(
                node,
                "a bar whose ends are at the same place",
                "two places",
                Self::EXAMPLE,
            );
        }
        Some(Self(bar?))
    }
}

/// Copies along a straight line.
struct Row {
    count: u32,
    step: Point,
}

impl Record for Row {
    const EXPECTED: &'static str = "a row such as `{count: 3, step: {right: 0.1}}`";
    const EXAMPLE: &'static str = "{count: 3, step: {right: 0.1}}";
    const SCHEMA_NAME: Option<&'static str> = Some("Row");
    const DESCRIPTION: Option<&'static str> =
        Some("The part, `count` times: the first where `at` says, each next one a `step` further.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let count = fields.required::<Count>("count");
        let step = fields.required::<At>("step");
        Some(Self {
            count: count?.0,
            step: step?.0,
        })
    }
}

/// Copies around a line.
struct Ring {
    count: u32,
    axis: Along,
    around: Point,
}

impl Record for Ring {
    const EXPECTED: &'static str = "a ring such as `{count: 6}`";
    const EXAMPLE: &'static str = "{count: 6}";
    const SCHEMA_NAME: Option<&'static str> = Some("Ring");
    const DESCRIPTION: Option<&'static str> = Some(
        "The part, `count` times, spread evenly over the full round about a line: the first where `at` says, each next one turned further about that line.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let count = fields.required::<Count>("count");
        let axis = fields.optional::<Along>("axis");
        fields.describe_key("axis", "Where the line points to; `up` if left out.");
        let around = fields.optional::<At>("around");
        fields.describe_key("around", "A place on the line.");
        Some(Self {
            count: count?.0,
            axis: axis?.unwrap_or(Along::Up),
            around: around?.map_or([0.0; 3], |around| around.0),
        })
    }
}

/// Three sizes, if each was read.
fn known([width, depth, height]: [Option<f64>; 3]) -> Option<Point> {
    Some([width?, depth?, height?])
}

const SOLIDS: [&str; 4] = ["box", "cylinder", "wedge", "bar"];

/// The solids of a part: one, or as many as `row` or `ring` says.
fn solids(fields: &mut Fields<'_, '_>, example: &'static str) -> Option<Vec<Solid>> {
    let cuboid = fields.optional::<Cuboid>("box");
    let cylinder = fields.optional::<Cylinder>("cylinder");
    let wedge = fields.optional::<Wedge>("wedge");
    let bar = fields.optional::<Bar>("bar");
    // A bar says itself where it is.
    let at = if fields.entry("bar").is_some() && fields.entry("at").is_none() {
        Some(None)
    } else {
        fields.optional::<At>("at")
    };
    fields.describe_key(
        "at",
        "Where the middle of its underside is; 0 in each direction, if left out. Not for a `bar`.",
    );
    let row = fields.optional::<Row>("row");
    let ring = fields.optional::<Ring>("ring");
    let one = exactly_one(fields, &SOLIDS, example);
    let no_place = not_both(
        fields,
        ["bar", "at"],
        "a `bar`, whose `from` and `to` say where it is, without `at`",
        "{bar: {from: {up: 0.1}, to: {right: 0.2, up: 0.5}, thick: 0.1}}",
    );
    let one_way = not_both(
        fields,
        ["row", "ring"],
        "`row` or `ring`, or neither",
        "{box: {width: 0.1, depth: 0.1, height: 0.1}, row: {count: 3, step: {right: 0.1}}}",
    );
    let at = at?.map_or([0.0; 3], |at| at.0);
    let bar = bar?.map(|bar| bar.0);
    let standing = [
        cuboid?.map(|solid| solid.0),
        cylinder?.map(|solid| solid.0),
        wedge?.map(|solid| solid.0),
    ];
    let (row, ring) = (row?, ring?);
    one?;
    no_place?;
    one_way?;
    let placed = standing.into_iter().flatten().next();
    let first = placed.map(|solid| solid.moved(at)).or(bar)?;
    if let Some(Row { count, step }) = row {
        let copy = |number| first.moved(scaled(step, f64::from(number)));
        return Some((0..count).map(copy).collect());
    }
    if let Some(ring) = ring {
        let copy = |number| {
            first.turned(&Turn {
                axis: ring.axis,
                around: ring.around,
                degrees: f64::from(number) * 360.0 / f64::from(ring.count),
            })
        };
        return Some((0..ring.count).map(copy).collect());
    }
    Some(vec![first])
}

impl Record for Part {
    const EXPECTED: &'static str = "a part such as `{box: {width: 0.2, depth: 0.2, height: 0.2}}`";
    /// It fits in the smallest station.
    const EXAMPLE: &'static str = "{box: {width: 0.2, depth: 0.2, height: 0.2}}";
    const SCHEMA_NAME: Option<&'static str> = Some("Part");
    const DESCRIPTION: Option<&'static str> =
        Some("One solid, `box`, `cylinder`, `wedge` or `bar`, or several alike.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let solids = solids(fields, Self::EXAMPLE);
        let face = fields.optional::<Face>("tone");
        fields.describe_key(
            "tone",
            "How far the part stands out from the plain body; or `glass` or `mesh`, to look through at what stands behind it. `plain` if left out.",
        );
        let lit = fields.optional::<Lit>("lit");
        fields.describe_key(
            "lit",
            "Whether the part shines while the station works, such as its tool or what is hot in it; with the name of a motion, only as far as that is out, such as a flash when a press strikes. A motion that goes nowhere, `slide: {up: 0}`, is for light alone. When the run plays so fast that it would flash, it shines evenly. The light is far stronger than any `tone`, so a few parts are enough, where they can be seen. No, if left out.",
        );
        let signal = fields.optional::<bool>("signal");
        fields.describe_key(
            "signal",
            "Whether the part is a signal lamp: it always has the light and the colour of the station's state, also of a breakdown. No, if left out.",
        );
        let moves = fields.optional::<Moves>("moves");
        fields.describe_key(
            "moves",
            "The name of the motion that the part follows; or, for what hangs on something that moves too, up to three names from the nearest joint to the farthest, such as `[elbow, shoulder, base]` for the hand of a robot, `[shoulder, base]` for its upper arm.",
        );
        let one = not_both(
            fields,
            ["lit", "signal"],
            "`lit` or `signal`, or neither",
            "{box: {width: 0.1, depth: 0.1, height: 0.1}, signal: true}",
        );
        let (solids, face, lit, signal, moves) = (solids?, face?, lit?, signal?, moves?);
        one?;
        Some(Self {
            solids,
            face: face.unwrap_or(Face::Body(Tone::Plain)),
            lit: lit.unwrap_or(Lit::Never),
            signal: signal.unwrap_or(false),
            moves: moves.map_or_else(Vec::new, |moves| moves.0),
        })
    }
}

impl Record for UnitPart {
    const EXPECTED: &'static str = "a part such as `{box: {width: 0.6, depth: 0.4, height: 0.3}}`";
    const EXAMPLE: &'static str = "{box: {width: 0.6, depth: 0.4, height: 0.3}}";
    const SCHEMA_NAME: Option<&'static str> = Some("UnitPart");
    const DESCRIPTION: Option<&'static str> =
        Some("As a part of a station, but it neither shines nor moves.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let solids = solids(fields, Self::EXAMPLE);
        let tone = fields.optional::<Tone>("tone");
        fields.describe_key(
            "tone",
            "How far the part stands out from the plain body. `plain` if left out.",
        );
        Some(Self {
            solids: solids?,
            tone: tone?.unwrap_or(Tone::Plain),
        })
    }
}

/// What the page draws of some solids alike.
fn drawn(solids: &[Solid], face: Face) -> Json {
    let tone = match face {
        Face::Body(Tone::Plain) => 0,
        Face::Body(Tone::Soft) => 1,
        Face::Body(Tone::Strong) => 2,
        Face::Glass => 3,
        Face::Mesh => 4,
    };
    let solids = solids.iter().map(Encode::encode).collect();
    Json::object([("solids", Json::Array(solids)), ("tone", Json::from(tone))])
}

impl Part {
    /// What the page draws: `motions` are the names of the motions, in their order.
    pub(super) fn drawn(&self, motions: &[&str]) -> Json {
        let at = |name: &String| {
            let found = motions.iter().position(|known| known == name);
            // There are at most 8.
            found.and_then(|at| u32::try_from(at).ok()).map(Json::from)
        };
        let lit = match &self.lit {
            Lit::Never => Json::from(false),
            Lit::Works => Json::from(true),
            Lit::With(name) => at(name).unwrap_or(Json::from(true)),
        };
        drawn(&self.solids, self.face)
            .with("lit", &lit)
            .with("signal", &self.signal)
            .with(
                "moves",
                &Json::Array(self.moves.iter().filter_map(at).collect()),
            )
    }
}

impl UnitPart {
    pub(super) fn drawn(&self) -> Json {
        drawn(&self.solids, Face::Body(self.tone))
    }
}
