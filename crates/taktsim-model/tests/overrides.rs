//! `--set` through the loader (ADR-0038 §7) and `changes` (§8).

mod support;

use std::collections::BTreeMap;

use support::catalog;
use taktsim_model::{
    ChangeKind, Format, LoadErrors, Loader, Model, ModelHash, ModelSide, changes, parse_overrides,
};

const LINE: &str = "format: \"1.0\"\nmodel: {name: line}\n\
    experiment: {type: terminating, horizon: 8h, precision: {throughput(sink): 5%}}\n\
    components:\n\
    \x20 - {id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}\n\
    \x20 - {id: buffer, type: Buffer, capacity: 5 parts}\n\
    \x20 - {id: weld, type: Machine, cycle_time: 42s}\n\
    \x20 - {id: sink, type: Sink}\n\
    flow: [[source, buffer, weld, sink]]\n";

fn load(text: &str, sets: &[&str]) -> Result<Model, LoadErrors> {
    let catalog = catalog();
    let overrides = parse_overrides(sets)?;
    Loader::new(&catalog)
        .with_overrides(&overrides)
        .load_str(text, Format::Yaml)
}

/// Each error as `type path file line:column`.
#[allow(clippy::unwrap_used)] // test helper: every caller expects errors
fn errors(text: &str, sets: &[&str]) -> Vec<String> {
    load(text, sets)
        .unwrap_err()
        .iter()
        .map(|e| {
            let at = e
                .location()
                .map_or_else(|| "-".to_owned(), |l| l.to_string());
            let path = e
                .override_index()
                .map_or_else(|| e.path().to_string(), |i| format!("--set[{i}]"));
            format!(
                "{} {path} {} {at}",
                e.kind().name(),
                e.file().unwrap_or("-")
            )
        })
        .collect()
}

#[test]
fn an_override_equals_the_same_edit_in_the_file() {
    for (set, edited) in [
        (
            "components.buffer.capacity=40 parts",
            LINE.replace("capacity: 5 parts", "capacity: 40 parts"),
        ),
        (
            "components.weld.cycle_time={dist: normal, mean: 40s, sd: 5s}",
            LINE.replace(
                "cycle_time: 42s",
                "cycle_time: {dist: normal, mean: 40s, sd: 5s}",
            ),
        ),
        (
            "components.source.interarrival.mean=50s",
            LINE.replace("mean: 1min}", "mean: 50s}"),
        ),
        (
            "model.name=bigger",
            LINE.replace("name: line", "name: bigger"),
        ),
        (
            "experiment.horizon=10h",
            LINE.replace("horizon: 8h", "horizon: 10h"),
        ),
        // A new key, added to an existing mapping.
        (
            "components.weld.capacity=2 parts",
            LINE.replace("cycle_time: 42s}", "cycle_time: 42s, capacity: 2 parts}"),
        ),
        // An expression key, matched in its canonical text.
        (
            r#"experiment.precision["throughput( sink )"]=2%"#,
            LINE.replace("throughput(sink): 5%", "throughput(sink): 2%"),
        ),
        // Ids ignore case, as `model.duplicate_id` does.
        (
            "components.BUFFER.capacity=40 parts",
            LINE.replace("capacity: 5 parts", "capacity: 40 parts"),
        ),
    ] {
        let set_model = load(LINE, &[set]).unwrap();
        let file_model = load(&edited, &[]).unwrap();
        assert_eq!(
            set_model.canonical_json(),
            file_model.canonical_json(),
            "{set}"
        );
        assert_eq!(set_model.hash(), file_model.hash(), "{set}");
        assert_eq!(set_model.system_hash(), file_model.system_hash(), "{set}");
        assert_ne!(set_model.hash(), load(LINE, &[]).unwrap().hash(), "{set}");
    }
}

#[test]
fn overrides_apply_in_order_and_to_each_their_value() {
    let both = load(
        LINE,
        &["components.buffer.capacity=40 parts", "model.name=b"],
    )
    .unwrap();
    let edited = LINE
        .replace("capacity: 5 parts", "capacity: 40 parts")
        .replace("name: line", "name: b");
    assert_eq!(both.hash(), load(&edited, &[]).unwrap().hash());
}

#[test]
fn set_errors_name_the_flag() {
    // A value the rules refuse is the loader's own error, at the model path, with the
    // flag as its file and the column inside the value.
    assert_eq!(
        errors(LINE, &["components.buffer.capacity=-3 parts"]),
        ["model.unit components[1].capacity --set[0] 1:1"]
    );
    assert_eq!(
        errors(
            LINE,
            &[
                "model.name=a",
                "components.weld.cycle_time={dist: normal, mean: 40s}"
            ]
        ),
        ["model.missing_field components[2].cycle_time.sd --set[1] 1:1"]
    );
    // The refusals of §7.
    assert_eq!(
        errors(LINE, &["components.press.capacity=4 parts"]),
        ["set.unknown_component --set[0] - -"]
    );
    assert_eq!(
        errors(LINE, &["components.weld.cycle_time.mean=40s"]),
        ["set.not_a_mapping --set[0] - -"]
    );
    assert_eq!(
        errors(LINE, &["experiment.warm_up.detect=mser5"]),
        ["set.no_such_key --set[0] - -"]
    );
    for (set, name) in [
        ("components.buffer.capacity", "set.syntax"),
        ("=1", "set.syntax"),
        ("components..capacity=1", "set.syntax"),
        ("components.buffer[3]=1", "set.syntax"),
        ("components=[]", "set.syntax"),
        ("nothing.here=1", "set.syntax"),
        ("model.name=a: b", "set.syntax"),
        ("model.name=[a, b", "set.syntax"),
        ("flow.0=[a, b]", "set.not_settable"),
        ("include=[x.yaml]", "set.not_settable"),
        ("observe=[]", "set.not_settable"),
        ("control={}", "set.not_settable"),
        ("format=\"1.0\"", "set.not_settable"),
        ("components.weld.id=press", "set.not_settable"),
        ("components.weld.type=Buffer", "set.not_settable"),
        ("components.weld={id: weld, type: Sink}", "set.not_settable"),
    ] {
        let errors = parse_overrides(&[set]).unwrap_err();
        let first = errors.first();
        assert_eq!(first.kind().name(), name, "{set}");
        assert_eq!(first.override_index(), Some(0), "{set}");
        assert!(first.kind().found().is_some(), "{set}");
        assert!(first.kind().allowed().is_some(), "{set}");
        assert!(first.kind().example().is_some(), "{set}");
    }
}

/// An unquoted date-time is refused, and the fix the message offers is that same
/// value quoted, which then loads (issue #151; before, it offered a bare date).
#[test]
fn an_unquoted_date_time_is_offered_quoted() {
    let stamp = "2026-03-16T06:00:00+01:00";
    let errors = parse_overrides(&[&format!("experiment.start={stamp}")]).unwrap_err();
    let kind = errors.first().kind();
    assert_eq!(kind.name(), "set.syntax");
    let quoted = format!("\"{stamp}\"");
    assert!(
        kind.to_string()
            .ends_with(&format!("write a JSON string: \"{stamp}\"")),
        "{kind}"
    );
    let model = load(LINE, &[&format!("experiment.start={quoted}")]).unwrap();
    let start = model.document().experiment().start().unwrap();
    assert_eq!(start.to_string(), stamp);
}

#[test]
fn the_same_path_twice_overlaps() {
    for sets in [
        ["experiment.horizon=1h", "experiment.horizon=2h"],
        [
            "experiment.horizon=1h",
            "experiment={type: terminating, horizon: 2h}",
        ],
        [
            "components.weld.cycle_time=1s",
            "components.WELD.cycle_time=2s",
        ],
    ] {
        let errors = parse_overrides(&sets).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors.first().kind().name(), "set.overlap");
        assert_eq!(errors.first().override_index(), Some(1));
    }
    assert!(
        parse_overrides(&[
            "components.weld.cycle_time=1s",
            "components.buffer.capacity=2 parts"
        ])
        .is_ok()
    );
}

#[test]
fn null_is_judged_as_in_a_file() {
    let set = errors(LINE, &["components.weld.cycle_time=null"]);
    let file = load(&LINE.replace("cycle_time: 42s", "cycle_time: null"), &[])
        .unwrap_err()
        .iter()
        .map(|e| e.kind().name())
        .collect::<Vec<_>>();
    assert_eq!(set.len(), 1);
    assert!(set[0].starts_with(file[0]), "{set:?} vs {file:?}");
    assert!(set[0].contains("--set[0]"), "{set:?}");
}

const MAIN: &str = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
                    include: [lib/line.yaml]\ncomponents: [{id: sink, type: Sink}]\n";
const PART: &str = "components:\n  - {id: source, type: Source, interarrival: 1min}\n  \
                    - {id: weld, type: Machine, cycle_time: 42s}\nflow: [[source, weld, sink]]\n";

fn load_with(main: &str, part: &str, sets: &[&str]) -> Result<Model, LoadErrors> {
    let files = BTreeMap::from([("lib/line.yaml".to_owned(), part.to_owned())]);
    let catalog = catalog();
    let overrides = parse_overrides(sets)?;
    Loader::new(&catalog)
        .with_resolver(&files)
        .with_overrides(&overrides)
        .load_str(main, Format::Yaml)
}

#[test]
fn an_override_in_an_include_changes_that_file_only() {
    let base = load_with(MAIN, PART, &[]).unwrap();
    let set = load_with(MAIN, PART, &["components.weld.cycle_time=40s"]).unwrap();
    let edited = load_with(MAIN, &PART.replace("42s", "40s"), &[]).unwrap();
    // The include's own hash, of its bytes, is unchanged; both model hashes change.
    assert_eq!(set.includes()[0].sha256(), base.includes()[0].sha256());
    assert_eq!(
        set.includes()[0].sha256(),
        ModelHash::of(PART.as_bytes()).to_string()
    );
    assert_ne!(set.hash(), base.hash());
    assert_ne!(set.system_hash(), base.system_hash());
    assert_eq!(set.canonical_json(), edited.canonical_json());
    // A value the rules refuse in an include names the flag too.
    let errors = load_with(MAIN, PART, &["components.weld.cycle_time=-1s"]).unwrap_err();
    assert_eq!(errors.first().file(), Some("--set[0]"));
    assert_eq!(
        errors.first().path().to_string(),
        "components[1].cycle_time"
    );
}

#[test]
fn a_duplicate_id_is_not_guessed() {
    // Within one file: the override applies to neither, beside the model's own error.
    let twice = LINE.replace(
        "  - {id: sink, type: Sink}\n",
        "  - {id: sink, type: Sink}\n  - {id: Weld, type: Sink}\n",
    );
    let names: Vec<String> = load(&twice, &["components.weld.cycle_time=40s"])
        .unwrap_err()
        .iter()
        .map(|e| e.kind().name().to_owned())
        .collect();
    assert!(
        names.contains(&"set.ambiguous_component".to_owned()),
        "{names:?}"
    );
    assert!(
        names.contains(&"model.case_clash".to_owned())
            || names.contains(&"model.duplicate_id".to_owned()),
        "{names:?}"
    );
    // Across the model file and an include: both errors.
    let main = MAIN.replace(
        "[{id: sink, type: Sink}]",
        "[{id: sink, type: Sink}, {id: weld, type: Sink}]",
    );
    let names: Vec<String> = load_with(&main, PART, &["components.weld.cycle_time=40s"])
        .unwrap_err()
        .iter()
        .map(|e| e.kind().name().to_owned())
        .collect();
    assert!(
        names.contains(&"set.ambiguous_component".to_owned()),
        "{names:?}"
    );
    assert!(
        names.contains(&"model.duplicate_id".to_owned()),
        "{names:?}"
    );
}

#[test]
fn an_unknown_component_is_reported_once_every_file_is_read() {
    let errors = load_with(MAIN, PART, &["components.press.capacity=1 parts"]).unwrap_err();
    assert_eq!(errors.len(), 1);
    let first = errors.first();
    assert_eq!(first.kind().name(), "set.unknown_component");
    assert_eq!(
        first.kind().allowed().as_deref(),
        Some("sink, source, weld")
    );
}

#[test]
fn changes_list_every_difference_in_path_order() {
    let base = load(LINE, &[]).unwrap();
    assert_eq!(changes(&base, &base), []);

    let one = load(LINE, &["components.buffer.capacity=40 parts"]).unwrap();
    let found = changes(&base, &one);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path(), "components.buffer.capacity");
    assert!(matches!(found[0].kind(), ChangeKind::Value { .. }));

    // A nested key.
    let nested = load(LINE, &["components.source.interarrival.mean=50s"]).unwrap();
    let paths: Vec<String> = changes(&base, &nested)
        .iter()
        .map(|c| c.path().to_owned())
        .collect();
    assert_eq!(paths, ["components.source.interarrival.mean"]);

    // A component only in one: renamed.
    let renamed = load(
        &LINE
            .replace("id: weld", "id: press")
            .replace("buffer, weld, sink", "buffer, press, sink"),
        &[],
    )
    .unwrap();
    let found = changes(&base, &renamed);
    let summary: Vec<(String, String)> = found
        .iter()
        .map(|c| {
            let what = match c.kind() {
                ChangeKind::OnlyIn { side, .. } => side.as_str().to_owned(),
                ChangeKind::Value { .. } => "value".to_owned(),
                ChangeKind::Order { .. } => "order".to_owned(),
            };
            (c.path().to_owned(), what)
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "components.press".to_owned(),
                ModelSide::Other.as_str().to_owned()
            ),
            ("components.weld".to_owned(), "base".to_owned()),
            ("flow".to_owned(), "value".to_owned()),
        ]
    );

    // A reordering, which is part of the model.
    let reordered = load(
        &LINE.replace(
            "  - {id: buffer, type: Buffer, capacity: 5 parts}\n  - {id: weld, type: Machine, cycle_time: 42s}\n",
            "  - {id: weld, type: Machine, cycle_time: 42s}\n  - {id: buffer, type: Buffer, capacity: 5 parts}\n",
        ),
        &[],
    )
    .unwrap();
    let found = changes(&base, &reordered);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path(), "components");
    assert!(matches!(found[0].kind(), ChangeKind::Order { .. }));

    // A list compared whole, and a key in one model only.
    let more = load(
        &LINE
            .replace("horizon: 8h", "horizon: 8h, warm_up: 1h")
            .replace("terminating", "steady_state"),
        &[],
    )
    .unwrap();
    let paths: Vec<String> = changes(&base, &more)
        .iter()
        .map(|c| c.path().to_owned())
        .collect();
    assert_eq!(paths, ["experiment.type", "experiment.warm_up"]);
}

/// What each error offers for `--set`: a text for the same flag that is accepted
/// (ADR-0052 §3).
#[test]
fn the_example_of_an_override_error_is_accepted_in_its_place() {
    let example = |sets: &[&str]| {
        let refused = load(LINE, sets).unwrap_err();
        let error = refused
            .iter()
            .find(|e| e.override_index() == Some(0))
            .unwrap_or_else(|| panic!("{sets:?}: {refused}"));
        assert!(error.fix().is_none(), "{sets:?}");
        error.example()
    };
    for (set, wanted) in [
        (
            "components.wled.cycle_time=40s",
            "components.weld.cycle_time=40s",
        ),
        // No id is close: the component that has the key.
        (
            "components.x.capacity=9 parts",
            "components.buffer.capacity=9 parts",
        ),
        ("nonsense", "model.name=line-b"),
    ] {
        let given = example(&[set]).unwrap();
        assert_eq!(given, wanted, "{set}");
        load(LINE, &[&given]).unwrap();
    }
    // Not one that another `--set` already changes; nothing else has a cycle time.
    let sets = [
        "components.wled.cycle_time=40s",
        "components.weld.cycle_time=50s",
    ];
    assert_eq!(example(&sets), None);
    // Two for one path: which one is meant is not for the loader to say.
    let twice = load(LINE, &["model.seed=1", "model.seed=2"]).unwrap_err();
    assert!(
        twice
            .iter()
            .all(|e| e.example().is_none() && e.fix().is_none()),
        "{twice}"
    );
}
