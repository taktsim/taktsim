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
    let two = part(&format!("{{box: {size}, cylinder: {size}}}"));
    assert_eq!(two[0].0, ".cylinder");
    let bar = "bar: {from: {}, to: {up: 1}, thick: 0.1}";
    assert_eq!(part(&format!("{{{bar}, at: {{up: 1}}}}"))[0].0, ".at");
    assert_eq!(
        part("{bar: {from: {right: 1}, to: {right: 1}, thick: 0.1}}")[0].0,
        ".bar"
    );
    let both = format!("{{box: {size}, row: {{count: 2, step: {{}}}}, ring: {{count: 2}}}}");
    assert_eq!(part(&both)[0].0, ".ring");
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
    ] {
        assert!(Shapes::read(&moving(inside)).is_ok(), "{inside}");
    }
    for outside in [
        "{slide: {right: 0.1}}",
        "{turn: {axis: up, around: {right: -0.9}, degrees: 90}}",
        "{turn: {axis: front, around: {right: 1, up: 1}, degrees: -200}}",
    ] {
        let (path, message) = wrong(&moving(outside)).remove(0);
        assert_eq!(path, "shapes.s.parts.p", "{outside}");
        assert!(message.contains("as it moves"), "{message}");
    }
}

#[test]
fn a_motion_is_a_slide_or_a_turn() {
    let moving = |motion: &str| paths(&with(TABLE, &format!("    motions: {{m: {motion}}}\n")));
    assert_eq!(moving("{course: swing}"), ["shapes.s.motions.m"]);
    let both = "{slide: {right: 1}, turn: {axis: right, degrees: 9}}";
    assert_eq!(moving(both), ["shapes.s.motions.m.turn"]);
    assert_eq!(
        moving("{turn: {axis: up, degrees: 361}}"),
        ["shapes.s.motions.m.turn.degrees"]
    );
    assert_eq!(
        moving("{slide: {right: 1}, course: loop}"),
        ["shapes.s.motions.m.course"]
    );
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
    parts:
      a: {box: {width: 1, depth: 1, height: 1, taper: 0.5}, at: {up: 1}, lit: true, moves: spin}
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
