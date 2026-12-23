//! How parts of a station move while it works.

use taktsim_model::{Encode, Fields, Json, Record};

use super::solid::{Along, Point, Turn, add, numbers, rounded, scaled, sub};
use super::values::{At, Degrees, Share, Step, Steps, words};
use super::{exactly_one, not_both};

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

/// When a motion is how far out: from 0, where its parts are described, to 1.
#[derive(Debug, Clone, PartialEq)]
enum When {
    Course(Course),
    Steps(Vec<Step>),
}

impl When {
    /// The shares of the cycle at which something begins or ends.
    fn marks(&self) -> Vec<f64> {
        match self {
            Self::Course(Course::Swing | Course::Round) => Vec::new(),
            Self::Course(Course::Hold) => vec![0.2, 0.8],
            Self::Steps(steps) => steps.iter().map(|step| step.when).collect(),
        }
    }

    /// How far out it is at a share of the cycle, as the page has it (`viewer/src/motion.ts`).
    fn out(&self, share: f64) -> f64 {
        match self {
            Self::Course(Course::Swing) => {
                (1.0 - libm::cos(share * 2.0 * std::f64::consts::PI)) / 2.0
            }
            Self::Course(Course::Hold) => eased(share.min(1.0 - share) * 5.0),
            Self::Course(Course::Round) => share,
            Self::Steps(steps) => {
                let next = steps.partition_point(|step| step.when <= share);
                match (
                    next.checked_sub(1).and_then(|last| steps.get(last)),
                    steps.get(next),
                ) {
                    (Some(last), Some(next)) => {
                        let way = eased((share - last.when) / (next.when - last.when));
                        last.out + (next.out - last.out) * way
                    }
                    (Some(only), None) | (None, Some(only)) => only.out,
                    (None, None) => 0.0,
                }
            }
        }
    }

    /// The least and the most that it is out.
    fn range(&self) -> [f64; 2] {
        match self {
            Self::Course(_) => [0.0, 1.0],
            Self::Steps(steps) => steps.iter().fold([1.0, 0.0], |[least, most], step| {
                [step.out.min(least), step.out.max(most)]
            }),
        }
    }
}

/// Slowly off, and slowly to the end.
fn eased(way: f64) -> f64 {
    let way = way.clamp(0.0, 1.0);
    way * way * (3.0 - 2.0 * way)
}

/// From a size at rest to the full one, around a place.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Growth {
    from: f64,
    around: Point,
}

impl Record for Growth {
    const EXPECTED: &'static str = "a growth such as `{from: 0, around: {up: 0.1}}`";
    const EXAMPLE: &'static str = "{from: 0, around: {up: 0.1}}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required::<Share>("from");
        fields.describe_key(
            "from",
            "Its size at the start, as a share of the one described: 0 is nothing.",
        );
        let around = fields.required::<At>("around");
        fields.describe_key("around", "The place that it grows out of.");
        Some(Self {
            from: from?.0,
            around: around?.0,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Way {
    Slide(Point),
    Turn(Turn),
    Grow(Growth),
}

/// One motion: where to, and when.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Motion {
    way: Way,
    when: When,
}

impl Record for Turn {
    const EXPECTED: &'static str = "a turn such as `{axis: up, degrees: 90}`";
    const EXAMPLE: &'static str = "{axis: up, degrees: 90}";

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
    const EXPECTED: &'static str = "a motion such as `{slide: {up: 0.1}}`";
    const EXAMPLE: &'static str = "{slide: {up: 0.1}}";
    const SCHEMA_NAME: Option<&'static str> = Some("Motion");
    const DESCRIPTION: Option<&'static str> = Some(
        "What the parts that name it do in each cycle: `slide`, `turn` or `grow`, from where they are described. Without a unit in work they are as at the start of a cycle. In a station that works on several units at once, a cycle goes from one that is ready to the next.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let slide = fields.optional::<At>("slide");
        fields.describe_key("slide", "How far it goes along each axis.");
        let turn = fields.optional::<Turn>("turn");
        let grow = fields.optional::<Growth>("grow");
        fields.describe_key(
            "grow",
            "From a part of its size to the size described, such as sparks or a bar on a screen.",
        );
        let course = fields.optional::<Course>("course");
        fields.describe_key(
            "course",
            "`swing`: out and back. `hold`: out, stays there, and back at the end. `round`: steadily to the end, and the next cycle begins at the start, as for a wheel. `swing` if left out.",
        );
        let steps = fields.optional::<Steps>("steps");
        fields.describe_key(
            "steps",
            "In place of `course`, exactly when it is where: 2 to 16 steps `[when, how far]`, both from 0 to 1. `when` is the share of the cycle; `how far` is 0 where the part is described and 1 at the end of the way. It glides from step to step, and stays before the first and after the last. A press that waits, strikes and lifts: `[[0.5, 0], [0.55, 1], [0.7, 1], [0.9, 0]]`.",
        );
        let one = exactly_one(fields, &["slide", "turn", "grow"], Self::EXAMPLE);
        let one_way = not_both(
            fields,
            ["course", "steps"],
            "`course` or `steps`, or neither",
            "{slide: {up: 0.1}, steps: [[0, 0], [0.5, 1], [1, 0]]}",
        );
        let (slide, turn, grow, course, steps) = (slide?, turn?, grow?, course?, steps?);
        one?;
        one_way?;
        let way = slide.map(|slide| Way::Slide(slide.0));
        let way = way.or_else(|| turn.map(Way::Turn));
        Some(Self {
            way: way.or_else(|| grow.map(Way::Grow))?,
            when: steps.map_or_else(
                || When::Course(course.unwrap_or(Course::Swing)),
                |steps| When::Steps(steps.0),
            ),
        })
    }
}

impl Motion {
    #[cfg(test)]
    pub(super) fn out(&self, share: f64) -> f64 {
        self.when.out(share)
    }

    /// Where `point` is when the motion is so far out.
    fn at(&self, point: Point, out: f64) -> Point {
        match &self.way {
            Way::Slide(way) => add(point, scaled(*way, out)),
            Way::Turn(turn) => turn.part(out).point(point),
            Way::Grow(Growth { from, around }) => {
                let size = from + (1.0 - from) * out;
                add(scaled(*around, 1.0 - size), scaled(point, size))
            }
        }
    }

    /// Where `point` is farthest out on its way.
    pub(super) fn farthest(&self, point: Point) -> Vec<Point> {
        let [least, most] = self.when.range();
        match &self.way {
            Way::Turn(turn) => turn.farthest(point, least, most).collect(),
            Way::Slide(_) | Way::Grow(_) => {
                vec![self.at(point, least), self.at(point, most)]
            }
        }
    }
}

/// How many moments of a cycle are looked at.
const MOMENTS: u32 = 256;
/// The end of each axis.
const AXES: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Where `points` are in the course of a cycle when they follow one motion after the other. Each
/// motion alone goes farther than all together do, so the whole cycle is gone through.
pub(super) fn on_the_way(motions: &[&Motion], points: &[Point]) -> Vec<Point> {
    let even = (0..=MOMENTS).map(|at| f64::from(at) / f64::from(MOMENTS));
    let marks = motions.iter().flat_map(|motion| motion.when.marks());
    let mut moments: Vec<f64> = even.chain(marks).collect();
    moments.sort_by(f64::total_cmp);
    let between: Vec<f64> = moments
        .array_windows()
        .map(|[a, b]| (a + b) / 2.0)
        .collect();
    moments.extend(between);
    let mut all = Vec::with_capacity(moments.len() * points.len());
    for share in moments {
        let outs: Vec<f64> = motions
            .iter()
            .map(|motion| motion.when.out(share))
            .collect();
        let at = |point: Point| {
            let steps = motions.iter().zip(&outs);
            steps.fold(point, |point, (motion, out)| motion.at(point, *out))
        };
        // Slides, turns and growth keep straight lines straight: where the axes go, all goes.
        let middle = at([0.0; 3]);
        let axes = AXES.map(|axis| sub(at(axis), middle));
        all.extend(points.iter().map(|point| {
            let ways = axes.iter().zip(point);
            ways.fold(middle, |sum, (axis, far)| add(sum, scaled(*axis, *far)))
        }));
    }
    all
}

impl Encode for Motion {
    fn encode(&self) -> Json {
        let motion = match &self.when {
            When::Course(course) => Json::object([("course", Json::from(course.as_str()))]),
            When::Steps(steps) => {
                let pairs = steps.iter().flat_map(|step| [step.when, step.out]);
                Json::object([("steps", Json::Array(pairs.map(rounded).collect()))])
            }
        };
        match &self.way {
            Way::Slide(way) => motion.with("slide", &numbers([way])),
            Way::Turn(turn) => motion
                .with("axis", &turn.axis.as_str())
                .with("around", &numbers([&turn.around]))
                .with("degrees", &rounded(turn.degrees)),
            Way::Grow(Growth { from, around }) => motion
                .with("grow", &rounded(*from))
                .with("around", &numbers([around])),
        }
    }
}
