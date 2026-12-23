//! How parts of a station move while it works.

use taktsim_model::{Encode, Fields, Json, Record};

use super::solid::{Along, Point, Turn, add, numbers, rounded, scaled, sub};
use super::values::{At, Degrees, MOST_JOINTS, Share, Step, Steps, words};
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
        "What the parts that name it do in each cycle: `slide`, `turn` or `grow`, from where they are described. Every place is given with all motions at their start, also `around` of a joint that hangs on another. Without a unit in work they are as at the start of a cycle. In a station that works on several units at once, a cycle goes from one that is ready to the next.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let slide = fields.optional::<At>("slide");
        fields.describe_key("slide", "How far it goes along each axis.");
        let turn = fields.optional::<Turn>("turn");
        let grow = fields.optional::<Growth>("grow");
        fields.describe_key(
            "grow",
            "From a part of its size to the size described, alike in all directions, such as sparks, or a bar on a screen that fills up with `course: round`.",
        );
        let course = fields.optional::<Course>("course");
        fields.describe_key(
            "course",
            "`swing`: out and back. `hold`: out, stays there, and back at the end. `round`: steadily to the end, and the next cycle begins at the start, as for a wheel. `swing` if left out.",
        );
        let steps = fields.optional::<Steps>("steps");
        fields.describe_key(
            "steps",
            "In place of `course`, exactly when it is where: 2 to 16 steps `[when, how far]`, both from 0 to 1. `when` is the share of the cycle; `how far` is 0 at the start of the way, where the part is described, and 1 at its end; for `grow`, 0 is the size `from` and 1 the size described. From step to step it sets off slowly and arrives slowly, and it stays before the first and after the last. A press that waits, strikes and lifts: `[[0.5, 0], [0.55, 1], [0.7, 1], [0.9, 0]]`.",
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

/// The end of each axis.
pub(super) const AXES: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Where all that follows some motions is at one moment. Slides, turns and growth keep straight
/// lines straight: where the axes go, all goes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placed {
    middle: Point,
    axes: [Point; 3],
}

impl Placed {
    fn by(motion: &Motion, share: f64) -> Self {
        let out = motion.when.out(share);
        let middle = motion.at([0.0; 3], out);
        let axes = AXES.map(|axis| sub(motion.at(axis, out), middle));
        Self { middle, axes }
    }

    /// First this, and then what `next` does.
    pub(super) fn then(&self, next: &Self) -> Self {
        Self {
            middle: next.point(self.middle),
            axes: self.axes.map(|axis| next.way(axis)),
        }
    }

    /// Where a way from one place to another leads.
    pub(super) fn way(&self, [right, front, up]: Point) -> Point {
        let [first, second, third] = &self.axes;
        std::array::from_fn(|axis| first[axis] * right + second[axis] * front + third[axis] * up)
    }

    pub(super) fn point(&self, point: Point) -> Point {
        add(self.middle, self.way(point))
    }
}

/// The most moments of a cycle that are looked at.
const MOST_MOMENTS: f64 = 8192.0;

/// The course of a cycle for a shape with parts on several joints: where each of its motions is,
/// moment by moment, the same moments for all. Each motion alone goes farther than all together
/// do, so the whole cycle is gone through: between two steps of any motion at least 32 moments,
/// and one for each degree that a part turns, thinned out alike where that makes too many.
pub(super) fn on_the_way(motions: &[&Motion]) -> Vec<Vec<Placed>> {
    let mut marks: Vec<f64> = motions
        .iter()
        .flat_map(|motion| motion.when.marks())
        .chain([0.0, 0.5, 1.0])
        .collect();
    marks.sort_by(f64::total_cmp);
    marks.dedup();
    let moments = |[from, to]: [f64; 2]| {
        let turned = motions.iter().map(|motion| match &motion.way {
            Way::Turn(Turn { degrees, .. }) => {
                (degrees * (motion.when.out(to) - motion.when.out(from))).abs()
            }
            Way::Slide(_) | Way::Grow(_) => 0.0,
        });
        let mut turned: Vec<f64> = turned.collect();
        turned.sort_by(|one, other| other.total_cmp(one));
        turned.iter().take(MOST_JOINTS).sum::<f64>().max(32.0)
    };
    let stretches: Vec<([f64; 2], f64)> = marks
        .array_windows()
        .map(|stretch| (*stretch, moments(*stretch)))
        .collect();
    let all: f64 = stretches.iter().map(|(_, moments)| moments).sum();
    let share = (MOST_MOMENTS / all).min(1.0);
    let shares: Vec<f64> = stretches
        .into_iter()
        .flat_map(|([from, to], moments)| {
            let moments = (moments * share).ceil();
            let parts = (0_u32..).map(f64::from).take_while(move |at| *at < moments);
            parts.map(move |at| from + (to - from) * at / moments)
        })
        .chain([1.0])
        .collect();
    let course = |motion: &&Motion| {
        shares
            .iter()
            .map(|share| Placed::by(motion, *share))
            .collect()
    };
    motions.iter().map(course).collect()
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
