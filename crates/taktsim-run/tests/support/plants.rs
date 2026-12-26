//! Plants drawn from a number, for what must hold in every model.

use std::fmt::Write as _;

/// A plant drawn from `seed`: a supplier that sends variant `a` one way and `b` another,
/// three to six stations and three, some with Buffers, breakdowns or two places, one of them a Line
/// with a takt or a joint changeover.
pub fn drawn(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut draw = |of: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 20) % of
    };
    let (a, b) = (1 + draw(6), 1 + draw(6));
    let sequence = format!("{{variant: a, count: {a} parts}}, {{variant: b, count: {b} parts}}");
    let line = ["takt: 60s", "setup: {per_variant: 3min}"][usize::from(draw(3) == 0)];
    let paced = line.starts_with("takt");
    let mut parts = vec![format!(
        "{{id: source, type: Source, sequence: [{sequence}]}}"
    )];
    let length = 3 + draw(4);
    let mut ways = Vec::new();
    for way in ["p", "q"] {
        let mut path = Vec::new();
        for station in 1..=if way == "p" { length } else { 3 } {
            let id = format!("{way}{station}");
            let mut keys = format!("cycle_time: {}s", 5 + draw(80));
            if draw(3) == 0 {
                let mean = 5 + draw(40);
                write!(
                    keys,
                    ", mtbf: {{dist: exponential, mean: {mean}min}}, mttr: 4min"
                )
                .unwrap();
            }
            if way == "q" && draw(3) == 0 {
                keys += ", capacity: 2 parts";
            }
            if (way == "q" || station == 1) && draw(2) == 0 {
                let shelf = format!("shelf-{id}");
                parts.push(format!(
                    "{{id: {shelf}, type: Buffer, capacity: {} parts}}",
                    1 + draw(4)
                ));
                path.push(shelf);
            }
            parts.push(format!("{{id: {id}, type: Machine, {keys}}}"));
            path.push(id);
        }
        ways.push(path);
    }
    let stations: Vec<_> = (1..=length).map(|at| format!("p{at}")).collect();
    parts.push(format!(
        "{{id: line, type: Line, stations: [{}], {line}}}",
        stations.join(", ")
    ));
    parts.push(format!(
        "{{id: cut, type: Machine, cycle_time: {}s}}",
        5 + draw(60)
    ));
    parts.push(format!(
        "{{id: after, type: Machine, cycle_time: {}s}}",
        5 + draw(60)
    ));
    parts.push("{id: sink, type: Sink}".to_owned());
    // A joint changeover needs both variants, so there each unit goes where there is room.
    let (first, second) = (&ways[0], &ways[1]);
    let branch = if paced {
        let (a, b) = (&first[0], &second[0]);
        format!("{{from: cut, to: {a}, when: \"variant == 'a'\"}}\n- {{from: cut, to: {b}}}")
    } else {
        format!("{{from: cut, to: [{}, {}]}}", first[0], second[0])
    };
    let parts = parts.join("\n- ");
    let (first, second) = (first.join(", "), second.join(", "));
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: 40h}}\n\
         components:\n- {parts}\nflow:\n- [source, cut]\n- {branch}\n- [{first}, after]\n\
         - [{second}, after]\n- [after, sink]\n"
    )
}

/// A Line with a takt drawn from `seed`: one to three ways into its first station, each a
/// Source, a machine or a machine and a Buffer, with breakdowns or two places; half of them
/// with an Inspection behind the Line that sends units back to that station, and of the
/// others half with an Assembly there.
pub fn entrance(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut draw = |of: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 20) % of
    };
    let sends_back = draw(2) == 0;
    let assembles = !sends_back && draw(2) == 0;
    let (mut parts, mut ways) = (Vec::new(), Vec::new());
    for way in 1..=1 + draw(3) {
        let every = match draw(3) {
            0 => String::new(),
            _ => format!(
                ", interarrival: {{dist: exponential, mean: {}s}}",
                40 + draw(200)
            ),
        };
        parts.push(format!(
            "{{id: s{way}, type: Source, material: body{every}}}"
        ));
        let mut path = vec![format!("s{way}")];
        if draw(4) > 0 {
            let mean = 5 + draw(20);
            let places = 1 + draw(2);
            parts.push(format!(
                "{{id: m{way}, type: Machine, cycle_time: {}s, capacity: {places} parts, \
                 mtbf: {{dist: exponential, mean: {mean}min}}, mttr: 4min}}",
                5 + draw(90)
            ));
            path.push(format!("m{way}"));
            if draw(3) == 0 {
                parts.push(format!("{{id: b{way}, type: Buffer, capacity: 2 parts}}"));
                path.push(format!("b{way}"));
            }
        }
        ways.push(format!("[{}, one]", path.join(", ")));
    }
    let mut out = "[one, two, sink]";
    let mut head = "materials: [{id: body, unit: parts}, {id: screw, unit: parts}]\n".to_owned();
    let mut first = "type: Machine";
    if assembles {
        head += "products: [{id: car, bom: [{material: body, qty: 1 parts}, {material: screw, qty: 1 parts}]}]\n";
        parts.push(format!(
            "{{id: screws, type: Source, material: screw, interarrival: {}s}}",
            20 + draw(60)
        ));
        ways.push("[screws, one]".to_owned());
        first = "type: Assembly, produces: car";
    }
    if sends_back {
        parts.push(
            "{id: test, type: Inspection, inspection_time: 5s, rework_rate: 40%, \
             max_reworks: 1, rework_to: one}"
                .to_owned(),
        );
        out = "[one, two, test, sink]";
    }
    ways.push(out.to_owned());
    let (parts, ways) = (parts.join("\n- "), ways.join("\n- "));
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {{type: terminating, horizon: 40h}}\n{head}\
         components:\n- {{id: one, {first}, cycle_time: 20s}}\n\
         - {{id: two, type: Machine, cycle_time: 30s}}\n\
         - {{id: line, type: Line, stations: [one, two], takt: 60s}}\n\
         - {{id: sink, type: Sink}}\n- {parts}\nflow:\n- {ways}\n"
    )
}

/// A plant of [`drawn`] or [`entrance`] whose breakdowns `people` people repair, who walk a
/// minute.
pub fn with_people(plant: &str, people: u64) -> String {
    let group = format!(
        "components:\n- {{id: fitters, type: Operator, people: {people}, walking_time: 1min}}\n"
    );
    plant
        .replace("mttr: 4min", "mttr: 4min, repair_by: fitters")
        .replacen("components:\n", &group, 1)
}
