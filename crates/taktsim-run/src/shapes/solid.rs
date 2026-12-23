//! What a part is made of: solids with flat or round sides, placed in the station, and how
//! far they reach. The page draws exactly these points and checks nothing.

use taktsim_model::{Encode, Json};

use super::Reach;
use super::motion::Placed;

/// How far to the right, to the front and up.
pub(super) type Point = [f64; 3];

/// How many corners stand for a round edge.
const RIM: u32 = 24;

/// A direction that a solid lies or turns along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Along {
    Right,
    Front,
    Up,
}

impl Along {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Front => "front",
            Self::Up => "up",
        }
    }

    /// The axis itself, and the two that a turn leads from and to: clockwise, seen from
    /// where the axis points to, which is the right, the front or above.
    const fn axes(self) -> (usize, usize, usize) {
        match self {
            Self::Right => (0, 1, 2),
            Self::Front => (1, 2, 0),
            Self::Up => (2, 0, 1),
        }
    }
}

/// A turn around a line through a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Turn {
    pub(super) axis: Along,
    pub(super) around: Point,
    pub(super) degrees: f64,
}

impl Turn {
    /// Turns the direction `way`.
    fn way(&self, way: Point) -> Point {
        let (axis, from, to) = self.axis.axes();
        let angle = self.degrees.to_radians();
        let (sin, cos) = (libm::sin(angle), libm::cos(angle));
        let mut turned = [0.0; 3];
        turned[axis] = way[axis];
        turned[from] = way[from] * cos - way[to] * sin;
        turned[to] = way[from] * sin + way[to] * cos;
        turned
    }

    pub(super) fn point(&self, point: Point) -> Point {
        add(self.around, self.way(sub(point, self.around)))
    }

    /// The same turn as far as a share of it.
    pub(super) fn part(&self, share: f64) -> Self {
        let degrees = self.degrees * share;
        Self { degrees, ..*self }
    }

    /// The places where `point` is farthest out between two shares of its way: at both, and
    /// wherever it passes an axis.
    pub(super) fn farthest(
        &self,
        point: Point,
        least: f64,
        most: f64,
    ) -> impl Iterator<Item = Point> {
        let (_, from, to) = self.axis.axes();
        let out = sub(point, self.around);
        let stands = libm::atan2(out[to], out[from]).to_degrees();
        let quarters = (-8_i32..=8).map(move |quarter| f64::from(quarter) * 90.0 - stands);
        let [one, other] = [least, most].map(|share| self.degrees * share);
        let passed = quarters.filter(move |at| (one.min(other)..=one.max(other)).contains(at));
        [one, other]
            .into_iter()
            .chain(passed)
            .map(move |degrees| Self { degrees, ..*self }.point(point))
    }
}

pub(super) fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: Point, b: Point) -> Point {
    add(a, scaled(b, -1.0))
}

pub(super) fn scaled(a: Point, by: f64) -> Point {
    a.map(|part| part * by)
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: Point) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// The side of a wedge whose top is at the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
    Front,
    Back,
}

/// One solid.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Solid {
    /// Six flat sides: four corners in a round, and the four that they lead to.
    Block([Point; 8]),
    /// Round: an ellipse at each end, given by its middle and by the ways from there to
    /// its edge. The second one is `taper` times as large.
    Round {
        from: Point,
        to: Point,
        across: Point,
        up: Point,
        taper: f64,
    },
}

/// The corners of an underside around its middle, in a round.
fn corners(width: f64, depth: f64, z: f64) -> [Point; 4] {
    let (x, y) = (width / 2.0, depth / 2.0);
    [[-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]]
}

fn block(low: [Point; 4], high: [Point; 4]) -> Solid {
    let corner = |nth: usize| if nth < 4 { low[nth] } else { high[nth - 4] };
    Solid::Block(std::array::from_fn(corner))
}

impl Solid {
    /// A box on the middle of its underside, whose top is `taper` times as large.
    pub(super) fn cuboid([width, depth, height]: Point, taper: f64) -> Self {
        let top = corners(width * taper, depth * taper, height);
        block(corners(width, depth, 0.0), top)
    }

    /// A box whose top falls to the floor at the side `low`.
    pub(super) fn wedge([width, depth, height]: Point, low: Side) -> Self {
        let is_low = |corner: Point| match low {
            Side::Left => corner[0] < 0.0,
            Side::Right => corner[0] > 0.0,
            Side::Front => corner[1] > 0.0,
            Side::Back => corner[1] < 0.0,
        };
        let top = corners(width, depth, 0.0).map(|corner| {
            let height = if is_low(corner) { 0.0 } else { height };
            add(corner, [0.0, 0.0, height])
        });
        block(corners(width, depth, 0.0), top)
    }

    /// A cylinder that fills a box of this size on the middle of its underside.
    pub(super) fn cylinder(size: Point, along: Along, taper: f64) -> Self {
        let (axis, across, up) = along.axes();
        let way = |axis: usize| {
            let mut way = [0.0; 3];
            way[axis] = size[axis] / 2.0;
            way
        };
        let middle = [0.0, 0.0, size[2] / 2.0];
        Self::Round {
            from: sub(middle, way(axis)),
            to: add(middle, way(axis)),
            across: way(across),
            up: way(up),
            taper,
        }
    }

    /// A straight bar between the middles of its ends, `wide` level with the floor. One
    /// that stands upright is `wide` along the flow. `None` if it has no length.
    pub(super) fn bar(from: Point, to: Point, thick: f64, wide: f64) -> Option<Self> {
        let way = sub(to, from);
        let long = length(way);
        if long < 1e-6 {
            return None;
        }
        let level = cross(way, [0.0, 0.0, 1.0]);
        let across = if length(level) < long * 1e-6 {
            [1.0, 0.0, 0.0]
        } else {
            scaled(level, 1.0 / length(level))
        };
        let up = scaled(cross(across, way), 1.0 / long);
        let end = |middle: Point| {
            [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].map(|(a, b)| {
                let corner = add(middle, scaled(across, a * wide / 2.0));
                add(corner, scaled(up, b * thick / 2.0))
            })
        };
        Some(block(end(from), end(to)))
    }

    pub(super) fn moved(&self, by: Point) -> Self {
        match self {
            Self::Block(corners) => Self::Block(corners.map(|corner| add(corner, by))),
            Self::Round {
                from,
                to,
                across,
                up,
                taper,
            } => Self::Round {
                from: add(*from, by),
                to: add(*to, by),
                across: *across,
                up: *up,
                taper: *taper,
            },
        }
    }

    pub(super) fn turned(&self, turn: &Turn) -> Self {
        match self {
            Self::Block(corners) => Self::Block(corners.map(|corner| turn.point(corner))),
            Self::Round {
                from,
                to,
                across,
                up,
                taper,
            } => Self::Round {
                from: turn.point(*from),
                to: turn.point(*to),
                across: turn.way(*across),
                up: turn.way(*up),
                taper: *taper,
            },
        }
    }

    /// How far it reaches at most where it is moved to: a round end as a full round.
    pub(super) fn around(&self, placed: &Placed) -> Reach {
        match self {
            Self::Block(corners) => Reach::of(corners.iter().map(|corner| placed.point(*corner))),
            Self::Round {
                from,
                to,
                across,
                up,
                taper,
            } => {
                let [across, up] = [across, up].map(|way| placed.way(*way));
                let far: Point = std::array::from_fn(|axis| {
                    (across[axis] * across[axis] + up[axis] * up[axis]).sqrt()
                });
                let ends = [(from, far), (to, scaled(far, *taper))];
                Reach::of(ends.into_iter().flat_map(|(middle, far)| {
                    let middle = placed.point(*middle);
                    [sub(middle, far), add(middle, far)]
                }))
            }
        }
    }

    /// Its corners; those of a round end stand for its edge.
    pub(super) fn points(&self) -> Vec<Point> {
        match self {
            Self::Block(corners) => corners.to_vec(),
            Self::Round {
                from,
                to,
                across,
                up,
                taper,
            } => (0..RIM)
                .flat_map(|step| {
                    let angle = (f64::from(step) * 360.0 / f64::from(RIM)).to_radians();
                    let out = add(
                        scaled(*across, libm::cos(angle)),
                        scaled(*up, libm::sin(angle)),
                    );
                    [add(*from, out), add(*to, scaled(out, *taper))]
                })
                .collect(),
        }
    }
}

/// A number for the page: finer than anyone can see, and short.
pub(super) fn rounded(number: f64) -> Json {
    // Adding 0 makes a zero of a negative one.
    Json::from((number * 1e4).round() / 1e4 + 0.0)
}

/// The numbers of some points, one after the other.
pub(super) fn numbers<'a>(points: impl IntoIterator<Item = &'a Point>) -> Json {
    let all = points.into_iter().flatten().map(|part| rounded(*part));
    Json::Array(all.collect())
}

impl Encode for Solid {
    fn encode(&self) -> Json {
        match self {
            Self::Block(corners) => Json::object([("block", numbers(corners))]),
            Self::Round {
                from,
                to,
                across,
                up,
                taper,
            } => Json::object([
                ("round", numbers([from, to, across, up])),
                ("taper", rounded(*taper)),
            ]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;

    /// The least and the greatest of each axis.
    fn reach(points: &[Point]) -> [(f64, f64); 3] {
        [0, 1, 2].map(|axis| {
            let along = points.iter().map(|point| point[axis]);
            let low = along.clone().fold(f64::INFINITY, f64::min);
            (low, along.fold(f64::NEG_INFINITY, f64::max))
        })
    }

    fn assert_near(found: [(f64, f64); 3], wanted: [(f64, f64); 3]) {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let all = found.iter().zip(wanted);
        let all_near = all
            .into_iter()
            .all(|(found, wanted)| near(found.0, wanted.0) && near(found.1, wanted.1));
        assert!(all_near, "{found:?}, not {wanted:?}");
    }

    #[test]
    fn solids_stand_on_the_middle_of_their_underside() {
        let size = [2.0, 1.0, 3.0];
        let upright = [(-1.0, 1.0), (-0.5, 0.5), (0.0, 3.0)];
        let solids = [
            Solid::cuboid(size, 1.0),
            Solid::cuboid(size, 0.2),
            Solid::wedge(size, Side::Left),
            Solid::cylinder(size, Along::Up, 1.0),
            Solid::cylinder(size, Along::Right, 1.0),
            Solid::cylinder(size, Along::Front, 1.0),
        ];
        for solid in solids {
            assert_near(reach(&solid.points()), upright);
        }
        let funnel = Solid::cuboid(size, 2.0);
        assert_near(
            reach(&funnel.points()),
            [(-2.0, 2.0), (-1.0, 1.0), (0.0, 3.0)],
        );
    }

    /// The low side has no height, the other one all of it.
    #[test]
    fn a_wedge_falls_to_the_side_it_names() {
        for (low, axis, sign) in [
            (Side::Left, 0, -1.0),
            (Side::Right, 0, 1.0),
            (Side::Front, 1, 1.0),
            (Side::Back, 1, -1.0),
        ] {
            let points = Solid::wedge([1.0; 3], low).points();
            for corner in &points[4..] {
                let height = if corner[axis] * sign > 0.0 { 0.0 } else { 1.0 };
                assert_eq!(corner[2], height, "{low:?} {corner:?}");
            }
        }
    }

    #[test]
    fn a_bar_is_as_thick_and_wide_as_it_says() {
        let bar = |to: Point| Solid::bar([0.0; 3], to, 0.2, 0.6).map(|bar| reach(&bar.points()));
        let level = [(0.0, 2.0), (-0.3, 0.3), (-0.1, 0.1)];
        assert_near(bar([2.0, 0.0, 0.0]).unwrap(), level);
        let upright = [(-0.3, 0.3), (-0.1, 0.1), (0.0, 2.0)];
        assert_near(bar([0.0, 0.0, 2.0]).unwrap(), upright);
        // Leaning, it stays level across.
        let leaning = bar([1.0, 0.0, 1.0]).unwrap();
        let (low, high) = (-0.1 * HALF, 1.0 + 0.1 * HALF);
        assert_near(leaning, [(low, high), (-0.3, 0.3), (low, high)]);
        assert_eq!(bar([0.0; 3]), None);
    }

    /// Clockwise, seen from where the axis points to.
    #[test]
    fn turns_go_from_one_axis_to_the_next() {
        for (axis, from, to) in [
            (Along::Up, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            (Along::Right, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            (Along::Front, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ] {
            let around = [0.5, 0.25, 2.0];
            let turn = Turn {
                axis,
                around,
                degrees: 90.0,
            };
            let turned = turn.point(add(around, from));
            assert!(length(sub(turned, add(around, to))) < 1e-9, "{axis:?}");
        }
    }

    /// A pointer that turns past the top reaches farther there than at both ends.
    #[test]
    fn a_turn_reaches_farthest_where_it_passes_an_axis() {
        let reach_of = |degrees: f64, point: Point| {
            let turn = Turn {
                axis: Along::Front,
                around: [0.0; 3],
                degrees,
            };
            reach(&turn.farthest(point, 0.0, 1.0).collect::<Vec<_>>())
        };
        let left_up = [-HALF, 0.0, HALF];
        assert_near(
            reach_of(90.0, left_up),
            [(-HALF, HALF), (0.0, 0.0), (HALF, 1.0)],
        );
        assert_near(
            reach_of(-90.0, left_up),
            [(-1.0, -HALF), (0.0, 0.0), (-HALF, HALF)],
        );
        let whole = [(-1.0, 1.0), (0.0, 0.0), (-1.0, 1.0)];
        assert_near(reach_of(360.0, left_up), whole);
        assert_near(reach_of(-360.0, left_up), whole);
    }

    /// Turned or moved, a round solid reaches as far as its drawn corners do.
    #[test]
    fn a_round_solid_moves_and_turns_as_a_whole() {
        let lying = Solid::cylinder([2.0, 1.0, 1.0], Along::Right, 1.0);
        let turn = Turn {
            axis: Along::Up,
            around: [0.0; 3],
            degrees: 90.0,
        };
        let turned = lying.turned(&turn).moved([1.0, 0.0, 0.5]);
        assert_near(
            reach(&turned.points()),
            [(0.5, 1.5), (-1.0, 1.0), (0.5, 1.5)],
        );
        let cone = Solid::cylinder([1.0, 1.0, 1.0], Along::Up, 3.0);
        assert_near(
            reach(&cone.points()),
            [(-1.5, 1.5), (-1.5, 1.5), (0.0, 1.0)],
        );
    }
}
