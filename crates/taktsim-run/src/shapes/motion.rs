//! How parts of a station move while it works.

use taktsim_model::{Encode, Fields, Json, Record};

use super::solid::{Along, Point, Turn, add, numbers, rounded};
use super::values::{At, Degrees, words};

/// What a motion does within a cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Course {
    /// Out and back.
    Swing,
    /// Out, stays there, and back.
    Hold,
    /// Steadily to the end, and the next cycle begins at the start.
    Round,
}

impl Course {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Swing => "swing",
            Self::Hold => "hold",
            Self::Round => "round",
        }
    }
}

words!(Course, "course", "`swing`, `hold` or `round`", "swing", [
    "swing" => Course::Swing,
    "hold" => Course::Hold,
    "round" => Course::Round,
]);

#[derive(Debug, Clone, PartialEq)]
enum Way {
    Slide(Point),
    Turn(Turn),
}

/// One motion: where to, and when.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Motion {
    way: Way,
    course: Course,
}

impl Record for Turn {
    const EXPECTED: &'static str = "a turn such as `{axis: up, degrees: 90}`";
    const EXAMPLE: &'static str = "{axis: up, around: {right: 0.5}, degrees: 90}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let axis = fields.required::<Along>("axis");
        fields.describe_key("axis", "Where the line points to that it turns around.");
        let around = fields.optional::<At>("around");
        fields.describe_key("around", "A place on that line.");
        let degrees = fields.required::<Degrees>("degrees");
        fields.describe_key(
            "degrees",
            "How far, clockwise as seen from where `axis` points to; below 0 the other way.",
        );
        Some(Self {
            axis: axis?,
            around: around?.map_or([0.0; 3], |around| around.0),
            degrees: degrees?.0,
        })
    }
}

impl Record for Motion {
    const EXPECTED: &'static str = "a motion such as `{slide: {up: -0.6}}`";
    const EXAMPLE: &'static str = "{slide: {up: -0.6}, course: swing}";
    const SCHEMA_NAME: Option<&'static str> = Some("Motion");
    const DESCRIPTION: Option<&'static str> = Some(
        "What the parts that name it do in each cycle: `slide` or `turn`, from where they are described.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let slide = fields.optional::<At>("slide");
        fields.describe_key("slide", "How far it goes along each axis.");
        let turn = fields.optional::<Turn>("turn");
        let course = fields.optional::<Course>("course");
        fields.describe_key(
            "course",
            "`swing`: out and back. `hold`: out, stays there, and back at the end. `round`: steadily to the end, and the next cycle begins at the start, as for a wheel. `swing` if left out.",
        );
        let one = super::exactly_one(fields, &["slide", "turn"], Self::EXAMPLE);
        let (slide, turn, course) = (slide?, turn?, course?);
        one?;
        let way = slide.map(|slide| Way::Slide(slide.0));
        Some(Self {
            way: way.or_else(|| turn.map(Way::Turn))?,
            course: course.unwrap_or(Course::Swing),
        })
    }
}

impl Motion {
    /// Where `point` is farthest out on its way.
    pub(super) fn farthest(&self, point: Point) -> Vec<Point> {
        match &self.way {
            Way::Slide(way) => vec![point, add(point, *way)],
            Way::Turn(turn) => turn.farthest(point).collect(),
        }
    }
}

impl Encode for Motion {
    fn encode(&self) -> Json {
        let motion = Json::object([("course", Json::from(self.course.as_str()))]);
        match &self.way {
            Way::Slide(way) => motion.with("slide", &numbers([way])),
            Way::Turn(turn) => motion
                .with("axis", &turn.axis.as_str())
                .with("around", &numbers([&turn.around]))
                .with("degrees", &rounded(turn.degrees)),
        }
    }
}
