//! What a file of shapes may say, and what is said of one that is wrong.

use super::*;

const TABLE: &str = "table: {box: {width: 2, depth: 1, height: 0.5}}";

/// A file whose one shape has these `parts`, and `more` in the shape.
fn with(parts: &str, more: &str) -> String {
    format!(
        "format: \"0.1\"\nshapes:\n  s:\n    size: {{width: 2, depth: 2, height: 2}}\n    work: {{up: 0.5}}\n{more}    parts: {{{parts}}}\n"
    )
}

fn wrong(text: &str) -> Vec<(String, String)> {
    let failure = Shapes::read(text).unwrap_err();
    let lines = failure.diagnostics.into_iter();
    let lines = lines.map(|line| {
        assert!(line.line.is_some(), "{line:?}");
        assert!(line.example.is_some(), "{line:?}");
        (line.path.unwrap(), line.message)
    });
    lines.collect()
}

fn paths(text: &str) -> Vec<String> {
    wrong(text).into_iter().map(|(path, _)| path).collect()
}

fn part(part: &str) -> Vec<(String, String)> {
    let mut wrong = wrong(&with(&format!("p: {part}"), ""));
    for (path, _) in &mut wrong {
        *path = path.strip_prefix("shapes.s.parts.p").unwrap().to_owned();
    }
    wrong
}

/// What the page draws of the only shape.
fn drawn(text: &str) -> Json {
    Shapes::read(text).unwrap().drawn()["shapes"]["s"].clone()
}

/// The first number of each solid of the first part: where its first corner is, to the right.
fn first_corners(parts: &str) -> Vec<f64> {
    let shape = drawn(&with(parts, ""));
    let solids = shape["parts"].as_array().unwrap()[0]["solids"].clone();
    let solids = solids.as_array().unwrap().iter();
    let first = solids.map(|solid| solid["block"].as_array().unwrap()[0].clone());
    first
        .map(|number| number.to_string().parse().unwrap())
        .collect()
}

#[test]
fn a_file_may_leave_out_everything_but_its_format() {
    let shapes = Shapes::read("format: \"0.1\"").unwrap();
    assert_eq!(shapes, Shapes::default());
    let names = shapes.drawn();
    let names: Vec<&String> = names.as_object().unwrap().keys().collect();
    assert_eq!(names, ["shapes", "stations", "units"]);
}

/// What another version meant is not judged by the rules of this one.
#[test]
fn the_format_is_judged_before_all_else() {
    for format in ["\"0.2\"", "\"1.0\"", "0.1", "null"] {
        let text = with(TABLE, "    new: 1\n").replace("\"0.1\"", format);
        assert_eq!(paths(&text), ["format"], "{format}");
    }
    let (_, message) = wrong("format: \"0.2\"").remove(0);
    assert!(message.contains("\"0.2\"") && message.contains("\"0.1\", the only format"));
    assert!(message.contains("trial"));
    assert_eq!(paths("shapes: 3\n"), ["format"]);
}

#[test]
fn an_unknown_key_is_an_error_wherever_it_stands() {
    assert_eq!(paths("format: \"0.1\"\ncolours: {}"), ["colours"]);
    assert_eq!(
        paths(&with(TABLE, "    colour: red\n")),
        ["shapes.s.colour"]
    );
    let table = "{box: {width: 1, depth: 1, height: 1, colour: red}, colour: red}";
    let paths: Vec<String> = part(table).into_iter().map(|(path, _)| path).collect();
    assert_eq!(paths, [".box.colour", ".colour"]);
}

#[test]
fn a_part_is_one_solid() {
    let size = "{width: 1, depth: 1, height: 1}";
    assert_eq!(part("{at: {up: 1}}")[0].0, "");
    assert!(
        part("{}")[0]
            .1
            .contains("`box`, `cylinder`, `wedge` or `bar`")
    );
    // Of a second key no value would do, so it is the part that is wrong.
    let two = part(&format!("{{box: {size}, cylinder: {size}}}"));
    assert_eq!(two[0].0, "");
    assert!(two[0].1.contains("`cylinder` beside `box`"), "{two:?}");
    let bar = "bar: {from: {}, to: {up: 1}, thick: 0.1}";
    let two = part(&format!("{{{bar}, at: {{up: 1}}}}"));
    assert_eq!(two[0].0, "");
    assert!(two[0].1.contains("`at` beside `bar`"), "{two:?}");
    assert_eq!(
        part("{bar: {from: {right: 1}, to: {right: 1}, thick: 0.1}}")[0].0,
        ".bar"
    );
    let both = format!("{{box: {size}, row: {{count: 2, step: {{}}}}, ring: {{count: 2}}}}");
    let two = part(&both);
    assert_eq!(two[0].0, "");
    assert!(two[0].1.contains("`ring` beside `row`"), "{two:?}");
}

/// Each number has its limits, and each word its few choices.
#[test]
fn values_have_limits() {
    let sized = |more: &str| format!("{{box: {{width: 1, depth: 1, height: 1}}, {more}}}");
    for (text, path) in [
        (
            "{box: {width: 0, depth: 1, height: 1}}".to_owned(),
            ".box.width",
        ),
        (
            "{box: {width: 1, depth: -1, height: 1}}".to_owned(),
            ".box.depth",
        ),
        ("{box: {width: 1, depth: 1}}".to_owned(), ".box.height"),
        (
            "{box: {width: 1, depth: 1, height: 1, taper: 4.1}}".to_owned(),
            ".box.taper",
        ),
        (
            "{cylinder: {width: 1, depth: 1, height: 1, axis: side}}".to_owned(),
            ".cylinder.axis",
        ),
        (
            "{wedge: {width: 1, depth: 1, height: 1}}".to_owned(),
            ".wedge.low",
        ),
        (
            "{wedge: {width: 1, depth: 1, height: 1, low: top}}".to_owned(),
            ".wedge.low",
        ),
        (sized("at: {right: 11}"), ".at.right"),
        (sized("at: {right: \"1\"}"), ".at.right"),
        (sized("tone: dark"), ".tone"),
        (sized("lit: 1"), ".lit"),
        (sized("tone: net"), ".tone"),
        (sized("row: {count: 1, step: {right: 1}}"), ".row.count"),
        (sized("row: {count: 3}"), ".row.step"),
        (sized("ring: {count: 65}"), ".ring.count"),
    ] {
        let found: Vec<String> = part(&text).into_iter().map(|(path, _)| path).collect();
        assert_eq!(found, [path], "{text}");
    }
    let size = |size: &str| with(TABLE, "").replace("{width: 2, depth: 2, height: 2}", size);
    assert_eq!(
        paths(&size("{width: 8.1, depth: 2, height: 2}")),
        ["shapes.s.size.width"]
    );
    assert_eq!(paths(&size("{width: 2, depth: 4.1, height: 0.1}")).len(), 2);
}

/// Copies are placed as if each were a part of its own.
#[test]
fn a_part_is_repeated_in_a_row_or_a_ring() {
    let cube = "box: {width: 0.2, depth: 0.2, height: 0.2}";
    let row = first_corners(&format!(
        "p: {{{cube}, at: {{right: -0.5}}, row: {{count: 3, step: {{right: 0.5}}}}}}"
    ));
    assert_eq!(row, [-0.6, -0.1, 0.4]);
    // Around the middle: the corner at the back left goes right, to the front, and left.
    let ring = first_corners(&format!(
        "p: {{{cube}, at: {{right: 0.5}}, ring: {{count: 4}}}}"
    ));
    assert_eq!(ring, [0.4, 0.1, -0.4, -0.1]);
}

#[test]
fn a_shape_has_as_many_solids_as_a_picture_can_bear() {
    let row = |name: &str, count: u32| {
        format!(
            "{name}: {{box: {{width: 0.1, depth: 0.1, height: 0.1}}, row: {{count: {count}, step: {{}}}}}}"
        )
    };
    let parts = format!("{}, {}", row("a", 32), row("b", 32));
    assert!(Shapes::read(&with(&parts, "")).is_ok());
    let more = format!("{parts}, {TABLE}");
    assert_eq!(paths(&with(&more, "")), ["shapes.s.parts"]);
    assert_eq!(paths(&with("", "")), ["shapes.s.parts"]);
    let motions = |count: u32| {
        let motions: Vec<String> = (0..count)
            .map(|n| format!("m{n}: {{slide: {{}}}}"))
            .collect();
        with(TABLE, &format!("    motions: {{{}}}\n", motions.join(", ")))
    };
    assert!(Shapes::read(&motions(8)).is_ok());
    assert_eq!(paths(&motions(9)), ["shapes.s.motions"]);

    let many = |count: u32| {
        let one = with(TABLE, "");
        let (head, shape) = one.split_once("  s:\n").unwrap();
        let shapes = (0..count).map(|n| format!("  s{n}:\n{shape}"));
        [head.to_owned()]
            .into_iter()
            .chain(shapes)
            .collect::<Vec<_>>()
            .concat()
    };
    assert!(Shapes::read(&many(64)).is_ok());
    assert_eq!(paths(&many(65)), ["shapes"]);
}

/// Standing out by rounding is no error.
#[test]
fn a_part_stays_within_the_size() {
    let at = |at: &str| format!("p: {{box: {{width: 1, depth: 1, height: 1}}, at: {{{at}}}}}");
    for inside in ["right: 0.5", "right: -0.5009, front: 0.5", "up: 1"] {
        assert!(Shapes::read(&with(&at(inside), "")).is_ok(), "{inside}");
    }
    for (outside, reaches, size) in [
        (
            "right: 0.52",
            "`right` = 1.02",
            "{width: 2.1, depth: 2, height: 2}",
        ),
        (
            "right: -0.6",
            "`right` = -1.1",
            "{width: 2.2, depth: 2, height: 2}",
        ),
        (
            "front: 0.55",
            "`front` = 1.05",
            "{width: 2, depth: 2.1, height: 2}",
        ),
        ("up: 1.5", "`up` = 2.5", "{width: 2, depth: 2, height: 2.5}"),
    ] {
        let failure = Shapes::read(&with(&at(outside), "")).unwrap_err();
        let line = &failure.diagnostics[0];
        assert_eq!(line.path.as_deref(), Some("shapes.s.parts.p"));
        assert!(line.message.contains(reaches), "{}", line.message);
        assert_eq!(line.example.as_deref(), Some(&*format!("size: {size}")));
        // The size that is named holds it.
        let larger = with(&at(outside), "").replace("{width: 2, depth: 2, height: 2}", size);
        assert!(Shapes::read(&larger).is_ok(), "{larger}");
    }
    // No size helps: below the floor, or farther out than any station reaches.
    for (outside, reaches) in [("up: -0.1", "`up` = -0.1"), ("right: 5", "`right` = 5.5")] {
        let failure = Shapes::read(&with(&at(outside), "")).unwrap_err();
        let line = &failure.diagnostics[0];
        assert!(line.message.contains(reaches), "{}", line.message);
        assert_eq!(line.example.as_deref(), Some(<Part as Record>::EXAMPLE));
    }
    let far = with(TABLE, "").replace("work: {up: 0.5}", "work: {right: 1.5}");
    assert_eq!(paths(&far), ["shapes.s.work"]);
}

/// A part must not swing into the neighbour either.
#[test]
fn a_part_stays_within_the_size_while_it_moves() {
    let moving = |motion: &str| {
        let parts =
            "p: {box: {width: 0.98, depth: 0.1, height: 0.1}, at: {right: 0.5, up: 1}, moves: m}";
        with(parts, &format!("    motions: {{m: {motion}}}\n"))
    };
    for inside in [
        "{slide: {right: -1}}",
        "{slide: {up: 0.8}, course: hold}",
        "{turn: {axis: up, around: {right: 0.5}, degrees: 360}, course: round}",
        // As far as its steps go, and no farther.
        "{slide: {up: 5}, steps: [[0, 0], [0.5, 0.17], [1, 0.1]]}",
        "{grow: {from: 0, around: {right: 1, up: 2}}}",
    ] {
        assert!(Shapes::read(&moving(inside)).is_ok(), "{inside}");
    }
    for outside in [
        "{slide: {right: 0.1}}",
        "{turn: {axis: up, around: {right: -0.9}, degrees: 90}}",
        "{turn: {axis: front, around: {right: 1, up: 1}, degrees: -200}}",
        "{slide: {right: 0.1}, steps: [[0, 0.5], [1, 0]]}",
    ] {
        let (path, message) = wrong(&moving(outside)).remove(0);
        assert_eq!(path, "shapes.s.parts.p", "{outside}");
        assert!(message.contains("as it moves"), "{message}");
    }
}

/// An arm: what hangs on several joints reaches as far as all of them together do, in the course
/// of a cycle. Each by itself would go farther.
#[test]
fn a_part_on_several_joints_stays_within_the_size() {
    let arm = |elbow: &str, moves: &str| {
        let hand = "hand: {box: {width: 0.1, depth: 0.1, height: 0.1}, at: {right: 0.8, up: 1}";
        let motions = format!(
            "    motions: {{shoulder: {{slide: {{right: -0.5}}, steps: [[0, 0], [0.5, 1], [1, 0]]}}, elbow: {{slide: {{right: 0.5}}, steps: {elbow}}}, base: {{turn: {{axis: up, degrees: 90}}, course: hold}}}}\n"
        );
        with(&format!("{hand}, moves: {moves}}}"), &motions)
    };
    let together = "[[0, 0], [0.5, 1], [1, 0]]";
    assert!(Shapes::read(&arm(together, "[elbow, shoulder, base]")).is_ok());
    assert!(Shapes::read(&arm(together, "[elbow, base]")).is_err());
    // It goes out before the other comes back.
    let early = arm("[[0, 0], [0.2, 1], [1, 0]]", "[elbow, shoulder, base]");
    let (path, message) = wrong(&early).remove(0);
    assert_eq!(path, "shapes.s.parts.hand");
    assert!(message.contains("as it moves"), "{message}");
}

/// It is out for a moment only, between two steps that are close to each other.
#[test]
fn a_part_on_several_joints_cannot_slip_out_between_two_moments() {
    let motions = "    motions: {round: {turn: {axis: up, degrees: 360}, steps: [[0.5005, 0], [0.503, 1]]}, still: {slide: {}}}\n";
    let hand =
        "hand: {box: {width: 0.1, depth: 0.1, height: 0.1}, at: {right: 0.7, front: 0.7}, moves: ";
    let alone = with(&format!("{hand}round}}"), motions);
    let joined = with(&format!("{hand}[round, still]}}"), motions);
    for text in [alone, joined] {
        let (path, message) = wrong(&text).remove(0);
        assert_eq!(path, "shapes.s.parts.hand");
        assert!(message.contains("as it moves"), "{message}");
    }
}

/// Only what may leave the room is looked at point by point: the rest is told from what holds it.
#[test]
fn what_is_passed_over_changes_no_answer() {
    let motions = "    motions: {base: {turn: {axis: up, degrees: 300}, steps: [[0, 0.1], [0.3, 1], [1, 0]]}, arm: {turn: {axis: right, degrees: -80, around: {up: 1}}}, out: {slide: {right: 0.6, up: 0.2}, course: hold}, wide: {grow: {from: 0.3, around: {front: 0.2}}, course: round}}\n";
    let parts = "a: {cylinder: {width: 0.8, depth: 0.5, height: 0.6, taper: 0.4}, at: {right: 0.2, up: 0.5}, row: {count: 2, step: {front: 0.3}}, moves: [out, arm, base]}, b: {wedge: {width: 0.7, depth: 0.4, height: 0.3, low: front}, at: {up: 1}, moves: [wide, arm]}, c: {bar: {from: {up: 1}, to: {right: 0.8, front: 0.3, up: 1.4}, thick: 0.1}, moves: [arm, out, wide]}, d: {box: {width: 0.1, depth: 0.1, height: 0.1}, at: {up: 1}, moves: [arm, base]}";
    let text = with(parts, motions).replace("height: 2}", "height: 4}");
    let text = text.replace("width: 2, depth: 2", "width: 8, depth: 4");
    let shapes = Shapes::read(&text).unwrap();
    let shape = &shapes.described.0[0].1;
    let every = |part: &Part| {
        let motion = |name: &String| shape.motions.0.iter().position(|(known, _)| known == name);
        let joints: Vec<usize> = part.moves.iter().filter_map(motion).collect();
        let motions: Vec<&Motion> = shape.motions.0.iter().map(|(_, motion)| motion).collect();
        let course = on_the_way(&motions);
        let points: Vec<Point> = part.solids.iter().flat_map(Solid::points).collect();
        let moved = (0..course[0].len()).flat_map(|moment| {
            let along = |point, nth: &usize| course[*nth][moment].point(point);
            let points = points.iter();
            points
                .map(|point| joints.iter().fold(*point, along))
                .collect::<Vec<_>>()
        });
        Reach::of(points.iter().copied()).with(moved)
    };
    let near = |one: &Reach, other: &Reach| {
        let all = |reach: &Reach| [reach.low, reach.high].concat();
        let both = all(one).into_iter().zip(all(other));
        both.into_iter()
            .all(|(one, other)| (one - other).abs() < 1e-9)
    };
    let exact: Vec<Reach> = shape.parts.0.iter().map(|(_, part)| every(part)).collect();
    for (found, exact) in shape.reaches(&Reach::of([])).iter().zip(&exact) {
        assert!(near(&found.1, exact), "{found:?}, but {exact:?}");
    }
    // In a room that is too small for some, all that is out of it is found as exactly.
    let room = Reach::room([1.7, 1.7, 1.7]);
    let held: Vec<bool> = exact.iter().map(|exact| room.holds(exact)).collect();
    assert_eq!(held, [false, true, false, true]);
    for (found, exact) in shape.reaches(&room).iter().zip(&exact) {
        let [found, exact] = [&found.1, exact].map(|reach| room.with([reach.low, reach.high]));
        assert!(near(&found, &exact), "{found:?}, but {exact:?}");
    }
}

/// The joint named first is the nearest: the farther ones carry it along.
#[test]
fn joints_follow_one_after_the_other() {
    let moved = |moves: &str| {
        let motions = "    motions: {out: {slide: {right: 0.5}, course: round}, round: {turn: {axis: up, degrees: 90}, course: round}}\n";
        let part = "p: {box: {width: 0.2, depth: 0.2, height: 0.2}, moves: ";
        let shapes = Shapes::read(&with(&format!("{part}{moves}}}"), motions)).unwrap();
        let shape = &shapes.described.0[0].1;
        let nowhere = Reach::of([]);
        shape.reaches(&nowhere)[0]
            .1
            .high
            .map(|n| (n * 1e3).round() / 1e3)
    };
    // Out to the right, and then a quarter round to the front.
    let [right, front, _] = moved("[out, round]");
    assert!(right < 0.5 && front > 0.59, "{right} {front}");
    // First round on the spot, and then out to the right.
    let [right, front, _] = moved("[round, out]");
    assert!(right > 0.59 && front < 0.2, "{right} {front}");
}

#[test]
fn a_motion_is_a_slide_a_turn_or_a_growth() {
    let moving = |motion: &str| paths(&with(TABLE, &format!("    motions: {{m: {motion}}}\n")));
    assert_eq!(moving("{course: swing}"), ["shapes.s.motions.m"]);
    let both = "{slide: {right: 1}, turn: {axis: right, degrees: 9}}";
    assert_eq!(moving(both), ["shapes.s.motions.m"]);
    assert_eq!(
        moving("{turn: {axis: up, degrees: 361}}"),
        ["shapes.s.motions.m.turn.degrees"]
    );
    assert_eq!(
        moving("{slide: {right: 1}, course: loop}"),
        ["shapes.s.motions.m.course"]
    );
    let twice = "{slide: {right: 1}, course: hold, steps: [[0, 0], [1, 1]]}";
    assert_eq!(moving(twice), ["shapes.s.motions.m"]);
    for (growth, key) in [
        ("{from: 0}", ".around"),
        ("{around: {}}", ".from"),
        ("{from: 1.1, around: {}}", ".from"),
    ] {
        let path = format!("shapes.s.motions.m.grow{key}");
        assert_eq!(moving(&format!("{{grow: {growth}}}")), [path]);
    }
}

#[test]
fn steps_are_pairs_one_later_than_the_other() {
    let stepping = |steps: &str| {
        let motions = format!("    motions: {{m: {{slide: {{up: 0.1}}, steps: {steps}}}}}\n");
        with(TABLE, &motions)
    };
    let many = |count: u32| {
        let step = |at: u32| format!("[{}, 0]", f64::from(at) / 100.0);
        format!("[{}]", (0..count).map(step).collect::<Vec<_>>().join(", "))
    };
    for right in ["[[0.5, 0], [0.55, 1]]", "[[0, 1], [1, 1]]", &many(16)] {
        assert!(Shapes::read(&stepping(right)).is_ok(), "{right}");
    }
    let steps = "shapes.s.motions.m.steps";
    for (wrong, path) in [
        ("3", steps),
        ("[]", steps),
        ("[[0, 0]]", steps),
        (&many(17), steps),
        ("[[0.5, 0], [0.5, 1]]", steps),
        ("[[0, 0], [0.7, 1], [0.6, 0]]", steps),
        ("[[0, 0], 1]", "shapes.s.motions.m.steps[1]"),
        ("[[0, 0], [1]]", "shapes.s.motions.m.steps[1]"),
        ("[[0, 0], [0.5, 1, 1]]", "shapes.s.motions.m.steps[1]"),
        ("[[0, 0], [0.5, 1.5]]", "shapes.s.motions.m.steps[1][1]"),
        ("[[-0.1, 0], [0.5, 1]]", "shapes.s.motions.m.steps[0][0]"),
    ] {
        assert_eq!(paths(&stepping(wrong)), [path], "{wrong}");
    }
}

/// How far out a motion is, as the page has it too (`viewer/test/motion.test.ts`).
#[test]
fn a_motion_glides_from_step_to_step() {
    let of = |motion: &str| {
        let text = with(
            TABLE,
            &format!("    motions: {{m: {{slide: {{up: 0.1}}, {motion}}}}}\n"),
        );
        let shapes = Shapes::read(&text).unwrap();
        let motion = &shapes.described.0[0].1.motions.0[0].1;
        [0.0, 0.1, 0.25, 0.5, 0.9, 1.0].map(|share| (motion.out(share) * 1e4).round() / 1e4)
    };
    assert_eq!(of("course: swing"), [0.0, 0.0955, 0.5, 1.0, 0.0955, 0.0]);
    assert_eq!(of("course: hold"), [0.0, 0.5, 1.0, 1.0, 0.5, 0.0]);
    assert_eq!(of("course: round"), [0.0, 0.1, 0.25, 0.5, 0.9, 1.0]);
    assert_eq!(
        of("steps: [[0.2, 1], [0.3, 0], [0.8, 0.5]]"),
        [1.0, 1.0, 0.5, 0.176, 0.5, 0.5]
    );
}

#[test]
fn a_part_shines_by_itself_with_a_motion_or_with_the_state() {
    let shining = |more: &str| {
        with(
            &format!("p: {{box: {{width: 1, depth: 1, height: 1}}, {more}}}"),
            "    motions: {dip: {slide: {up: 0.1}}, flash: {slide: {}}}\n",
        )
    };
    let lit = |more: &str| drawn(&shining(more))["parts"].as_array().unwrap()[0]["lit"].to_string();
    assert_eq!(lit("lit: false"), "false");
    assert_eq!(lit("lit: true"), "true");
    assert_eq!(lit("lit: flash"), "1");
    for (wrong, path) in [
        ("lit: flsh", ".lit"),
        ("lit: [flash]", ".lit"),
        ("signal: red", ".signal"),
        // Neither value would do.
        ("lit: true, signal: true", ""),
        ("moves: []", ".moves"),
        ("moves: [dip, dip]", ".moves"),
        ("moves: [dip, flash, dip, flash]", ".moves"),
        ("moves: [dip, flsh]", ".moves[1]"),
        ("moves: 3", ".moves"),
    ] {
        let found = paths(&shining(wrong));
        assert_eq!(found, [format!("shapes.s.parts.p{path}")], "{wrong}");
    }
}

/// A name that is used is described; the nearest one is named.
#[test]
fn names_that_are_used_are_described() {
    let moving = with(
        "p: {box: {width: 1, depth: 1, height: 1}, moves: rm}",
        "    motions: {ram: {slide: {up: 0.1}}}\n",
    );
    let (path, message) = wrong(&moving).remove(0);
    assert_eq!(path, "shapes.s.parts.p.moves");
    assert!(message.contains("did you mean `ram`?"), "{message}");

    let stations = format!("{}stations: {{a: s, \"b 1\": t}}\n", with(TABLE, ""));
    let (path, message) = wrong(&stations).remove(0);
    assert_eq!(path, "stations[\"b 1\"]");
    assert!(message.contains("unknown shape `t`"), "{message}");
}

/// `text` with the example of its only error in the place where that is.
fn pasted(text: &str) -> String {
    let errors = decode_str::<Shapes>(text, Format::Yaml).unwrap_err();
    let error = errors.iter().next().unwrap();
    assert_eq!(errors.iter().count(), 1, "{errors:?}");
    let example = error.example().unwrap();
    // One such as `size: …` says what to write at another key around it.
    let keys = error.path().segments().iter().map(|segment| match segment {
        Segment::Key(key) => key.clone(),
        Segment::Index(at) => at.to_string(),
    });
    let mut keys: Vec<String> = keys.collect();
    let mut value = taktsim_model::parse(&example, Format::Yaml)
        .unwrap()
        .to_json();
    let elsewhere = ["size", "motions", "shapes"].into_iter().find_map(|key| {
        example.strip_prefix(key)?.strip_prefix(':')?;
        Some((key, value.as_object()?.get(key)?.clone()))
    });
    if let Some((key, there)) = elsewhere {
        keys.truncate(if key == "shapes" { 0 } else { 2 });
        keys.push(key.to_owned());
        value = there;
    }
    let file = taktsim_model::parse(text, Format::Yaml).unwrap().to_json();
    placed(&file, &keys, value).to_string()
}

fn placed(file: &Json, keys: &[String], value: Json) -> Json {
    let Some((key, others)) = keys.split_first() else {
        return value;
    };
    if let Json::Array(list) = file {
        let at: usize = key.parse().unwrap();
        let mut list = list.clone();
        list[at] = placed(&list[at], others, value);
        return Json::Array(list);
    }
    let mut entries = file.as_object().unwrap().clone();
    let old = entries.get(key).cloned().unwrap_or(Json::Null);
    entries.insert(key.clone(), placed(&old, others, value));
    Json::Object(entries)
}

/// Files with one error each, most of them in the smallest station.
fn files_with_an_error() -> Vec<String> {
    let small = |parts: &str| {
        format!(
            "{{oven: {{size: {{width: 0.2, depth: 0.2, height: 0.2}}, work: {{}}, parts: {{{parts}}}}}}}"
        )
    };
    let body = "body: {box: {width: 0.2, depth: 0.2, height: 0.2}}";
    let whole = small(body);
    let shapes = |shapes: &str| format!("format: \"0.1\"\nshapes: {shapes}\n");
    let many = |count: u32, of: &dyn Fn(u32) -> String| {
        let all: Vec<String> = (0..count).map(of).collect();
        all.join(", ")
    };
    vec![
        "{}".to_owned(),
        "shapes: {}\n".to_owned(),
        "format: 0.1\n".to_owned(),
        "format: \"0.2\"\n".to_owned(),
        // Entries by name.
        shapes("3"),
        shapes(&whole) + "stations: [oven]\n",
        shapes(&whole) + "stations: {weld: ovn}\n",
        "format: \"0.1\"\nstations: {weld: oven}\n".to_owned(),
        "format: \"0.1\"\nstations: {weld: \"new oven\"}\n".to_owned(),
        "format: \"0.1\"\nunits: 3\n".to_owned(),
        "format: \"0.1\"\nother_units: 3\n".to_owned(),
        // Too many of them.
        shapes(&format!(
            "{{{}}}",
            many(65, &|n| format!("s{n}: {}", &whole[7..whole.len() - 1]))
        )),
        format!(
            "format: \"0.1\"\nunits: {{{}}}\n",
            many(65, &|n| format!("u{n}: {{parts: {{{body}}}}}"))
        ),
        shapes(&small(&many(65, &|n| {
            body.replace("body", &format!("p{n}"))
        }))),
        shapes(&small(&format!(
            "{body}}}, motions: {{{}",
            many(9, &|n| format!("m{n}: {{slide: {{up: 0.1}}}}"))
        ))),
        // A shape, and its room.
        shapes("{oven: 3}"),
        shapes(&small("")),
        shapes(&small("body: 3")),
        shapes(&whole.replace(
            "depth: 0.2, height: 0.2}, work",
            "depth: 0.2, height: 9}, work",
        )),
        shapes(&whole.replace("work: {}", "work: {right: 0.4, front: -0.05, up: -3}")),
        shapes(&small("body: {box: {width: 0.2, depth: 0.2, height: 0.7}}")),
        shapes(&small(
            "body: {box: {width: 0.2, depth: 0.2, height: 0.2}, at: {up: -0.1}}",
        )),
        shapes(&small("body: {box: {width: 9, depth: 0.2, height: 0.2}}")),
        // Motions.
        shapes(&small(
            "body: {box: {width: 0.2, depth: 0.2, height: 0.1}, moves: dip}",
        )),
        shapes(&small(&format!("{body}}}, motions: 3")).replace("3}}}", "3}}")),
    ]
}

/// The same for a part of a unit.
fn parts_with_an_error() -> Vec<String> {
    let size = "{width: 0.1, depth: 0.1, height: 0.1}";
    let bar = "bar: {from: {}, to: {up: 0.5}, thick: 0.1}";
    let parts = [
        "3",
        "{}",
        "{box: 3}",
        "{cylinder: 3}",
        "{wedge: 3}",
        "{bar: 3}",
        &format!("{{box: {size}, bar: {{from: {{}}, to: {{up: 0.5}}, thick: 0.1}}}}"),
        &format!("{{{bar}, at: {{}}}}"),
        &format!("{{box: {size}, row: {{count: 2, step: {{}}}}, ring: {{count: 2}}}}"),
        &format!("{{box: {size}, row: 3}}"),
        &format!("{{box: {size}, ring: 3}}"),
        &format!("{{box: {size}, row: {{count: 1, step: {{}}}}}}"),
        &format!("{{box: {size}, row: {{count: 9, step: {{}}}}}}"),
        &format!("{{box: {size}, at: 3}}"),
        &format!("{{box: {size}, at: {{right: 11}}}}"),
        &format!("{{box: {size}, at: {{right: 0.4}}}}"),
        &format!("{{box: {size}, tone: dark}}"),
        &format!("{{box: {size}, tone: 3}}"),
        "{box: {width: 0.1, depth: 0.1}}",
        "{box: {width: 0.1, depth: 0.1, height: 0}}",
        "{box: {width: 0.1, depth: 0.1, height: 0.1, taper: 5}}",
        "{cylinder: {width: 0.1, depth: 0.1, height: 0.1, axis: side}}",
        "{wedge: {width: 0.1, depth: 0.1, height: 0.1}}",
        "{bar: {from: {up: 0.1}, to: {up: 0.1}, thick: 0.1}}",
    ];
    let file = |part: &str| format!("format: \"0.1\"\nunits: {{a: {{parts: {{p: {part}}}}}}}\n");
    parts.map(file).into()
}

/// The same for a motion.
fn motions_with_an_error() -> Vec<String> {
    let file = |motion: &str| {
        let moving = "body: {box: {width: 0.2, depth: 0.2, height: 0.2}, moves: m}";
        let shape = format!("work: {{}}, motions: {{m: {motion}}}, parts: {{{moving}}}");
        format!(
            "format: \"0.1\"\nshapes: {{oven: {{size: {{width: 2, depth: 2, height: 2}}, {shape}}}}}\n"
        )
    };
    [
        "3",
        "{}",
        "{slide: 3}",
        "{slide: {up: 0.1}, turn: {axis: up, degrees: 9}}",
        "{slide: {up: 0.1}, course: loop}",
        "{slide: {up: 3}}",
        "{turn: 3}",
        "{turn: {axis: up}}",
        "{turn: {axis: up, degrees: 400}}",
        "{grow: 3}",
        "{grow: {from: 0}}",
        "{grow: {from: 2, around: {}}}",
        "{slide: {up: 0.1}, course: hold, steps: [[0, 0], [1, 1]]}",
        "{slide: {up: 0.1}, steps: 3}",
        "{slide: {up: 0.1}, steps: [[0, 0]]}",
        "{slide: {up: 0.1}, steps: [[0, 0], [0, 1]]}",
        "{slide: {up: 0.1}, steps: [[0, 0], [1]]}",
        "{slide: {up: 0.1}, steps: [[0, 0], 3]}",
        "{slide: {up: 0.1}, steps: [[0, 0], [1, 2]]}",
    ]
    .map(file)
    .into()
}

/// The same for how a part of a station shines and moves.
fn moving_parts_with_an_error() -> Vec<String> {
    let file = |more: &str| {
        let part = format!("p: {{box: {{width: 1, depth: 1, height: 1}}, {more}}}");
        with(&part, "    motions: {lift: {slide: {up: 0.1}}}\n")
    };
    [
        "tone: net",
        "tone: 3",
        "lit: 3",
        "lit: lft",
        "signal: 3",
        "lit: true, signal: true",
        "moves: 3",
        "moves: []",
        "moves: [lift, lift]",
        "moves: [lft]",
    ]
    .map(file)
    .into()
}

/// Every error gives an example that is right when it is put where the error is.
#[test]
fn every_example_can_be_pasted_in() {
    let files = [
        files_with_an_error(),
        parts_with_an_error(),
        motions_with_an_error(),
        moving_parts_with_an_error(),
    ];
    for text in files.concat() {
        let whole = pasted(&text);
        if let Err(failure) = Shapes::read(&whole) {
            panic!("{text}\n{whole}\n{:?}", failure.diagnostics);
        }
    }
}

/// A file of nothing is told what a file of shapes starts with, not what a model does.
#[test]
fn an_empty_file_lacks_its_format() {
    for text in ["", "# Nothing yet.\n", "{}"] {
        let (path, message) = wrong(text).remove(0);
        assert_eq!(path, "format");
        assert!(message.contains("`format` is missing"), "{message}");
    }
}

/// Else a small file could take minutes.
#[test]
fn names_are_not_compared_when_there_are_too_many() {
    let shape = "size: {width: 2, depth: 2, height: 2}, work: {}";
    let part = "box: {width: 1, depth: 1, height: 1}";
    let many = |count: u32, name: &str, of: &str| {
        let all: Vec<String> = (0..count).map(|n| format!("{name}{n}: {{{of}}}")).collect();
        all.join(", ")
    };
    let shapes = many(65, "s", &format!("{shape}, parts: {{p: {{{part}}}}}"));
    let text = format!("format: \"0.1\"\nshapes: {{{shapes}}}\nstations: {{weld: robot}}");
    assert_eq!(paths(&text), ["shapes"]);
    let moving = format!("{part}, moves: dip");
    assert_eq!(
        paths(&with(&many(65, "p", &moving), "")),
        ["shapes.s.parts"]
    );
    let motions = many(9, "m", "slide: {up: 0.1}");
    let motions = format!("    motions: {{{motions}}}\n");
    assert_eq!(
        paths(&with(&many(1, "p", &moving), &motions)),
        ["shapes.s.motions"]
    );
}

/// It takes long to see whether each shape stays in its room, so they are counted first.
#[test]
fn too_many_shapes_are_not_looked_at() {
    let many = |key: &str, count: u32| {
        let all: Vec<String> = (0..count).map(|n| format!("s{n}: {{size: 1}}")).collect();
        format!("format: \"0.1\"\n{key}: {{{}}}\n", all.join(", "))
    };
    for key in ["shapes", "units"] {
        assert_eq!(paths(&many(key, 65)), [key]);
        assert!(paths(&many(key, 64)).len() > 64);
    }
}

#[test]
fn a_unit_is_small_and_plain() {
    let unit = |parts: &str| format!("format: \"0.1\"\nunits: {{a: {{parts: {{{parts}}}}}}}\n");
    let boxed = |more: &str| {
        unit(&format!(
            "p: {{box: {{width: 0.7, depth: 0.6, height: 0.6}}{more}}}"
        ))
    };
    assert!(Shapes::read(&boxed("")).is_ok());
    assert_eq!(paths(&boxed(", at: {right: 0.1}")), ["units.a.parts.p"]);
    assert_eq!(paths(&boxed(", lit: true")), ["units.a.parts.p.lit"]);
    assert_eq!(paths(&boxed(", tone: glass")), ["units.a.parts.p.tone"]);
    assert_eq!(paths(&unit("")), ["units.a.parts"]);
    let small = "box: {width: 0.1, depth: 0.1, height: 0.1}";
    let row = |count: u32| {
        unit(&format!(
            "p: {{{small}, row: {{count: {count}, step: {{}}}}}}"
        ))
    };
    assert!(Shapes::read(&row(8)).is_ok());
    assert_eq!(paths(&row(9)), ["units.a.parts"]);
}

/// The numbers that the page gets, once in full.
#[test]
fn what_the_page_draws() {
    let text = r#"
format: "0.1"
shapes:
  s:
    size: {width: 3, depth: 2, height: 3}
    work: {right: 0.5, up: 0.5}
    motions:
      up: {slide: {up: 1}}
      spin: {turn: {axis: front, around: {up: 1.5}, degrees: -90}, course: round}
      burst: {grow: {from: 0.1, around: {up: 1}}, steps: [[0.5, 0], [0.55, 1]]}
    parts:
      a: {box: {width: 1, depth: 1, height: 1, taper: 0.5}, at: {up: 1}, lit: true, moves: spin}
      c: {box: {width: 0.1, depth: 0.1, height: 0.1}, at: {up: 1}, lit: burst, moves: [burst, up]}
      d: {box: {width: 0.1, depth: 0.1, height: 0.1}, tone: glass, signal: true}
      e: {box: {width: 0.1, depth: 0.1, height: 0.1}, tone: mesh}
      b: {cylinder: {width: 0.5, depth: 1, height: 0.5, axis: front}, at: {up: 1}, tone: strong}
stations: {weld: s}
units: {part: {parts: {p: {box: {width: 0.2, depth: 0.2, height: 0.2}}}}}
other_units: {parts: {p: {wedge: {width: 0.2, depth: 0.2, height: 0.2, low: left}, tone: soft}}}
"#;
    insta::assert_snapshot!(Shapes::read(text).unwrap().drawn().to_string());
}

/// The file is never the model, whatever that is called.
#[test]
fn the_file_is_beside_the_model_and_never_the_model() {
    for (model, file) in [
        ("line.yaml", "line.shapes.yaml"),
        ("a/line.v2.json", "a/line.v2.shapes.yaml"),
        ("line.shapes.yaml", "line.shapes.shapes.yaml"),
    ] {
        assert_eq!(shapes_file(Path::new(model)), Path::new(file));
    }
}

/// Only a file is read, and only one that is not too large; its errors name it.
#[test]
fn a_file_that_cannot_be_read_says_so() {
    let dir = std::env::temp_dir().join(format!("taktsim-shapes-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("line.shapes.yaml");
    assert_eq!(Shapes::read_file(&path), Ok(None));
    let of = |content: &[u8]| {
        fs::write(&path, content).unwrap();
        Shapes::read_file(&path).map_err(|failure| {
            let line = failure.diagnostics.into_iter().next().unwrap();
            assert_eq!(line.file.as_deref(), Some("line.shapes.yaml"));
            (failure.class, line.type_name)
        })
    };
    assert_eq!(of(b"format: \"0.1\""), Ok(Some(Shapes::default())));
    let invalid = |name: &str| Err((FailureClass::Invalid, name.to_owned()));
    assert_eq!(of(b"\xff"), invalid("model.not_utf8"));
    assert_eq!(of(b"format: \"0.3\""), invalid("model.not_allowed"));
    let mut long = b"format: \"0.1\"\n".to_vec();
    long.resize(MAX_SHAPES_FILE, b'#');
    assert_eq!(of(&long), Ok(Some(Shapes::default())));
    long.push(b'#');
    assert_eq!(of(&long), Err((FailureClass::Io, "model.io".to_owned())));
    fs::remove_dir_all(&dir).unwrap();
}

/// The example of ADR-0066, as it stands there.
#[test]
fn the_example_of_the_adr_loads() {
    let adr = include_str!("../../../../docs/adr/0066-shapes-of-ones-own.md");
    let (_, rest) = adr.split_once("```yaml\n").unwrap();
    let (example, _) = rest.split_once("```").unwrap();
    let shapes = Shapes::read(example).unwrap().drawn();
    assert_eq!(shapes["stations"]["test"], "toast-test");
}
