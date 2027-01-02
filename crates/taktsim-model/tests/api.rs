//! The loader's contract with component types (M5) and with the CLI (M7):
//! what happens when a component type's code misbehaves, and that every
//! error variant gives a message, what was found, what is allowed and,
//! where one exists, an example.

mod support;

use std::io;

use support::{catalog, summary};
use taktsim_core::random::DistributionError;
use taktsim_model::expr::parse;
use taktsim_model::{
    Ambiguity, Catalog, CatalogError, ComponentParams, Encode, Fields, Format, Found,
    IncludePathProblem, Json, JsonProblem, LoadErrorKind, Loader, Location, NormalizeProblem,
    Place, Resolver, StartError,
};
use taktsim_units::UnitError;

const MODEL: &str = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
                     components: [{id: a, type: Odd}, {id: b, type: Odd}]\nflow: [[a, b]]\n";

/// Loads `MODEL` with the component type `P` as `Odd`.
#[allow(clippy::unwrap_used)] // Test helper: `P` is a valid type.
fn errors_with<P: ComponentParams>() -> Vec<String> {
    let catalog = Catalog::new().with::<P>().unwrap();
    match Loader::new(&catalog).load_str(MODEL, Format::Yaml) {
        Ok(_) => vec!["(loaded)".to_owned()],
        Err(errors) => errors
            .iter()
            .map(|e| format!("{} {}", summary_one(e), e.kind()))
            .collect(),
    }
}

fn summary_one(e: &taktsim_model::LoadError) -> String {
    format!(
        "{} @ {}",
        e.path(),
        e.location().map(|l| l.to_string()).unwrap_or_default()
    )
}

#[derive(Debug)]
struct NotAMap(u32);

impl Encode for NotAMap {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

impl ComponentParams for NotAMap {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self(1))
    }
}

#[derive(Debug)]
struct Reserved {
    id: u32,
}

impl Encode for Reserved {
    fn encode(&self) -> Json {
        Json::object([]).with("id", &self.id)
    }
}

impl ComponentParams for Reserved {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self { id: 1 })
    }
}

/// Encodes a number canonical JSON cannot write.
#[derive(Debug)]
struct NotFinite;

impl Encode for NotFinite {
    fn encode(&self) -> Json {
        Json::object([]).with("x", &f64::NAN)
    }
}

impl ComponentParams for NotFinite {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self)
    }
}

#[derive(Debug)]
struct Huge {
    n: u64,
}

impl Encode for Huge {
    fn encode(&self) -> Json {
        Json::object([]).with("n", &self.n)
    }
}

impl ComponentParams for Huge {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self { n: u64::MAX })
    }
}

#[derive(Debug)]
struct Silent;

impl Encode for Silent {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl ComponentParams for Silent {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd, size: 1}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        None
    }
}

/// Writes an annotation key, which the entry reserves.
#[derive(Debug)]
struct WritesAnnotation;

impl Encode for WritesAnnotation {
    fn encode(&self) -> Json {
        Json::object([]).with("x-layout", &1_u32)
    }
}

impl ComponentParams for WritesAnnotation {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self)
    }
}

/// A component type that reads the optional parameter `KEY`.
#[derive(Debug)]
struct Reads<const KEY: u8>;

impl<const KEY: u8> Reads<KEY> {
    const NAMES: [&'static str; 4] = ["id", "type", "description", "x-position"];
}

impl<const KEY: u8> Encode for Reads<KEY> {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl<const KEY: u8> ComponentParams for Reads<KEY> {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let _ = fields.optional::<String>(Self::NAMES[usize::from(KEY)])?;
        Some(Self)
    }
}

/// Asks for `description` only after a required parameter, so reading an
/// empty entry gives up before it: the loader has to catch it.
#[derive(Debug)]
struct LateReserved;

impl Encode for LateReserved {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl ComponentParams for LateReserved {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd, size: big}";
    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let _ = fields.required::<String>("size")?;
        let _ = fields.optional::<String>("description")?;
        Some(Self)
    }
}

/// Reads nothing: a valid component type.
#[derive(Debug)]
struct Plain;

impl Encode for Plain {
    fn encode(&self) -> Json {
        Json::object([])
    }
}

impl ComponentParams for Plain {
    const TYPE: &'static str = "Odd";
    const EXAMPLE: &'static str = "{id: a, type: Odd}";
    fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self)
    }
}

/// The keys of the entry itself (`id`, `type`, `description`, `x-…`) are
/// refused as parameter names when a component type registers (ADR-0020
/// §6; owner's decision, 2026-11-04).
#[test]
fn a_component_type_cannot_read_a_key_the_entry_reserves() {
    let refused = [
        (Catalog::new().with::<Reads<0>>().map(|_| ()), "id"),
        (Catalog::new().with::<Reads<1>>().map(|_| ()), "type"),
        (Catalog::new().with::<Reads<2>>().map(|_| ()), "description"),
        (Catalog::new().with::<Reads<3>>().map(|_| ()), "x-position"),
    ];
    for (result, key) in refused {
        let expected = CatalogError::ReservedParameter {
            type_name: "Odd".to_owned(),
            key: key.to_owned(),
        };
        assert_eq!(result.unwrap_err().to_string(), expected.to_string());
    }
    assert_eq!(
        Catalog::new().with::<Reads<3>>().unwrap_err().to_string(),
        "component type `Odd` reads the parameter `x-position`, but `id`, `type`, \
         `description` and every key starting with `x-` belong to the component entry \
         itself; rename the parameter, e.g. `x-position` → `odd_position`"
    );
}

/// A type that asks for a reserved key only after another parameter passes
/// registration, and is caught on every entry the loader reads.
#[test]
fn a_reserved_key_asked_late_is_caught_when_loading() {
    let catalog = Catalog::new().with::<LateReserved>().unwrap();
    let model = MODEL.replace("type: Odd}", "type: Odd, size: big}");
    let errors = Loader::new(&catalog)
        .load_str(&model, Format::Yaml)
        .unwrap_err();
    let texts: Vec<String> = errors
        .iter()
        .map(|e| format!("{} {}", summary_one(e), e.kind()))
        .collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert_eq!(
        texts[0],
        "components[0] @ 4:14 the parameters of component type `Odd` cannot be normalized: \
         the parameters use the reserved key `description`"
    );
    assert!(texts[1].starts_with("components[1] @ "), "{texts:?}");
}

/// The envelope does not accept `description` or `x-` keys yet: a model
/// writer gets the unknown-key error, so accepting them later is additive.
#[test]
fn a_model_cannot_use_a_reserved_key_yet() {
    let catalog = Catalog::new().with::<Plain>().unwrap();
    for key in ["description", "x-position"] {
        let model = MODEL.replacen("type: Odd}", &format!("type: Odd, {key}: hi}}"), 1);
        let errors = Loader::new(&catalog)
            .load_str(&model, Format::Yaml)
            .unwrap_err();
        let first = errors.first();
        assert_eq!(
            first.path().to_string(),
            format!("components[0].{key}").replace(".x-position", "[\"x-position\"]")
        );
        assert!(
            matches!(first.kind(), LoadErrorKind::UnknownField { .. }),
            "{key}: {}",
            first.kind()
        );
    }
}

#[test]
fn parameters_without_a_normalized_form_are_errors_not_panics() {
    assert_eq!(
        errors_with::<NotAMap>(),
        [
            "components[0] @ 4:14 the parameters of component type `Odd` cannot be normalized: \
          the parameters did not serialize to a mapping"
        ]
    );
    assert_eq!(
        errors_with::<Reserved>(),
        [
            "components[0] @ 4:14 the parameters of component type `Odd` cannot be normalized: \
          the parameters use the reserved key `id`"
        ]
    );
    assert_eq!(
        errors_with::<WritesAnnotation>(),
        [
            "components[0] @ 4:14 the parameters of component type `Odd` cannot be normalized: \
          the parameters use the reserved key `x-layout`"
        ]
    );
    let not_finite = errors_with::<NotFinite>();
    assert_eq!(not_finite.len(), 1);
    assert!(
        not_finite[0].starts_with("(document) @ 1:1 the parameters of component type `(document)` cannot be normalized: the number"),
        "{not_finite:?}"
    );
    let huge = errors_with::<Huge>();
    assert_eq!(huge.len(), 1);
    assert!(huge[0].starts_with("(document) @ 1:1 the parameters of component type `(document)` cannot be normalized: the number"), "{huge:?}");
}

#[test]
fn a_component_type_that_rejects_without_a_reason_still_gives_one() {
    assert_eq!(
        errors_with::<Silent>(),
        [
            "components[0] @ 4:14 a mapping is not allowed; allowed: the parameters of Odd",
            "components[1] @ 4:34 a mapping is not allowed; allowed: the parameters of Odd",
        ]
    );
}

/// A resolver whose file is not UTF-8.
struct Latin1;

impl Resolver for Latin1 {
    fn read(&self, _: &str) -> io::Result<Vec<u8>> {
        Ok(b"observe: [caf\xe9]\n".to_vec())
    }
}

#[test]
fn an_included_file_that_is_not_utf8() {
    let catalog = support::catalog();
    let text = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\ninclude: [x.yaml]\n";
    let errors = Loader::new(&catalog)
        .with_resolver(&Latin1)
        .load_str(text, Format::Yaml)
        .unwrap_err();
    assert_eq!(errors.first().file(), Some("x.yaml"));
    assert_eq!(
        errors.first().kind(),
        &LoadErrorKind::NotUtf8 { offset: 13 }
    );
}

#[test]
fn expression_errors_in_scalars_with_escapes_point_at_the_scalar() {
    let catalog = support::catalog();
    let model = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
                 components: [{id: s, type: Sink}, {id: t, type: Sink}]\nflow: [[s, t]]\n\
                 observe:\n  - \"thr\\x6Fughput(snk)\"\n  - >-\n    throughput(\n    tt)\n  - >- # why\n    throughput(uu)\n";
    let errors = Loader::new(&catalog)
        .load_str(model, Format::Yaml)
        .unwrap_err();
    // Exact columns where the text is as written, also below a `>`; the
    // scalar's start where escapes or folding change it (for a block scalar,
    // its `|` or `>`).
    assert_eq!(
        summary(&errors),
        [
            "observe[0] @ 7:5 Expression",
            "observe[1] @ 8:5 Expression",
            "observe[2] @ 12:16 Expression"
        ]
    );
}

#[test]
fn expression_errors_in_block_scalars_point_into_the_text() {
    let catalog = support::catalog();
    let head = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
                components: [{id: s, type: Sink}, {id: t, type: Sink}]\nflow: [[s, t]]\nobserve:\n";
    let at = |observe: &str| {
        let errors = Loader::new(&catalog)
            .load_str(&format!("{head}{observe}"), Format::Yaml)
            .unwrap_err();
        summary(&errors)
    };
    for (observe, place) in [
        ("  - >\n    throughput(uu)\n", "8:16"),
        ("  - |\n    throughput(uu)\n", "8:16"),
        ("  - |+\n    throughput(uu)\n\n", "8:16"),
        ("  - >\r\n    throughput(uu)\r\n", "8:16"),
        // Two spaces of the text's own, below an indent of four.
        ("  - >2-\n      throughput(uu)\n", "8:18"),
        // Nothing to point into: the indicator, not the line below.
        ("  - >-\n", "7:5"),
        ("  - |\n\n", "7:5"),
        ("  - >\n\n    throughput(uu)\n", "7:5"),
    ] {
        assert_eq!(
            at(observe),
            [format!("observe[0] @ {place} Expression")],
            "{observe:?}"
        );
    }
    assert_eq!(
        at("  - >-\n  - throughput(uu)\n"),
        [
            "observe[0] @ 7:5 Expression",
            "observe[1] @ 8:16 Expression"
        ]
    );
}

/// One value of every syntax-level variant.
#[allow(clippy::unwrap_used)] // Test helper: the inputs are fixed.
fn syntax_kinds() -> Vec<LoadErrorKind> {
    let at = Location::new(1, 1);
    vec![
        LoadErrorKind::Io {
            error: io::ErrorKind::NotFound,
        },
        LoadErrorKind::NotUtf8 { offset: 3 },
        LoadErrorKind::Yaml {
            problem: "bad".into(),
        },
        LoadErrorKind::Json {
            problem: JsonProblem::TrailingComma,
        },
        LoadErrorKind::TooDeep { limit: 64 },
        LoadErrorKind::Empty,
        LoadErrorKind::MultipleDocuments,
        LoadErrorKind::Anchor,
        LoadErrorKind::Alias,
        LoadErrorKind::Tag { tag: "!x".into() },
        LoadErrorKind::MergeKey,
        LoadErrorKind::ComplexKey,
        LoadErrorKind::NonStringKey {
            found: Found::Int(1),
        },
        LoadErrorKind::DuplicateKey {
            key: "a".into(),
            first: at,
        },
        LoadErrorKind::Ambiguous {
            text: "yes".into(),
            reading: Ambiguity::Boolean,
        },
        LoadErrorKind::Ambiguous {
            text: "012".into(),
            reading: Ambiguity::Number,
        },
        LoadErrorKind::Ambiguous {
            text: "2026-10-26".into(),
            reading: Ambiguity::Timestamp,
        },
        LoadErrorKind::IntegerRange {
            text: "9007199254740992".into(),
        },
        LoadErrorKind::NotFinite {
            text: "1e999".into(),
        },
    ]
}

/// One value of every variant after parsing.
#[allow(clippy::unwrap_used)] // Test helper: the inputs are fixed.
fn document_kinds() -> Vec<LoadErrorKind> {
    let at = Location::new(1, 1);
    let place = Place::new(Some("a.yaml".into()), at);
    vec![
        LoadErrorKind::WrongType {
            expected: "text",
            example: "a",
            found: Found::Null,
        },
        LoadErrorKind::MissingField {
            field: "a",
            expected: "text",
            example: "a",
        },
        LoadErrorKind::UnknownField {
            field: "b".into(),
            allowed: vec!["a".into()],
            suggestion: Some("a".into()),
        },
        LoadErrorKind::UnknownField {
            field: "zz".into(),
            allowed: vec!["a".into()],
            suggestion: None,
        },
        LoadErrorKind::UnknownValue {
            what: "component type",
            found: "X".into(),
            allowed: vec![],
            suggestion: None,
        },
        LoadErrorKind::Unit("42sec".parse::<taktsim_units::SimDuration>().unwrap_err()),
        LoadErrorKind::Unit("2.5 parts".parse::<taktsim_units::Count>().unwrap_err()),
        LoadErrorKind::Unit(
            "0.0000000001s"
                .parse::<taktsim_units::SimDuration>()
                .unwrap_err(),
        ),
        LoadErrorKind::Unit("x".parse::<taktsim_units::SimDuration>().unwrap_err()),
        LoadErrorKind::Unit(UnitError::ZeroDuration),
        LoadErrorKind::Distribution(DistributionError::NoPhases {
            example: "{dist: erlang, mean: 1min, k: 2}",
        }),
        LoadErrorKind::Expression {
            text: "a +".into(),
            error: parse("a +").unwrap_err(),
        },
        LoadErrorKind::Condition {
            text: "variant =".into(),
            error: parse("variant =").unwrap_err(),
        },
        LoadErrorKind::NotAllowed {
            found: "0s".into(),
            allowed: "> 0s".into(),
            example: "8h".into(),
        },
        LoadErrorKind::UnsupportedFormat {
            found: "2.0".into(),
        },
        LoadErrorKind::InvalidId {
            what: "component id",
            found: "a b".into(),
        },
        LoadErrorKind::DuplicateId {
            id: "a".into(),
            first: place.clone(),
        },
        LoadErrorKind::CaseClash {
            id: "A".into(),
            other: "a".into(),
            first: place.clone(),
            other_path: Box::default(),
        },
        LoadErrorKind::BareShare {
            found: "0.02".into(),
            fix: "2%".into(),
        },
        LoadErrorKind::UnknownComponent {
            id: "snk".into(),
            suggestion: Some("sink".into()),
            declared: Some("source".into()),
        },
        LoadErrorKind::TooFew {
            what: "a chain",
            min: 2,
            found: 1,
            example: "[a, b]",
        },
        LoadErrorKind::Repeated { id: "a".into() },
        LoadErrorKind::SelfLoop { id: "a".into() },
        LoadErrorKind::DuplicateEdge {
            from: "a".into(),
            to: "b".into(),
            first: place.clone(),
        },
        LoadErrorKind::DuplicateObservable {
            text: "wip(b)".into(),
            first: place.clone(),
        },
        LoadErrorKind::NotAnObservable { text: "1".into() },
        LoadErrorKind::WarmUpRequired,
    ]
}

/// One value of every variant about `include:`, normalizing, and the start.
fn include_kinds() -> Vec<LoadErrorKind> {
    let place = Place::new(Some("a.yaml".into()), Location::new(1, 1));
    vec![
        LoadErrorKind::IncludePath {
            path: "../a.yaml".into(),
            problem: IncludePathProblem::ParentDirectory,
        },
        LoadErrorKind::IncludeUnavailable,
        LoadErrorKind::NestedInclude,
        LoadErrorKind::IncludeSelf {
            path: "a.yaml".into(),
        },
        LoadErrorKind::DuplicateInclude {
            path: "a.yaml".into(),
            first: place,
        },
        LoadErrorKind::IncludeHash {
            path: "a.yaml".into(),
            pinned: "ab".into(),
            actual: "cd".into(),
        },
        LoadErrorKind::Normalize {
            type_name: "X".into(),
            problem: NormalizeProblem::Number("1e30".into()),
        },
        LoadErrorKind::InvalidStart {
            found: "2026-03-02T06:00:00".into(),
            reason: StartError::UnknownOffset,
        },
        LoadErrorKind::StartOutOfRange {
            found: "2262-04-01T00:00:00Z".into(),
            horizon: "30d".into(),
        },
        LoadErrorKind::InvalidTime {
            found: "24:00".into(),
        },
        LoadErrorKind::InvalidDate {
            found: "2026-02-30".into(),
        },
        LoadErrorKind::Overlap {
            found: "late on mon, 14:00 to 22:00".into(),
            other: "early on mon, 06:00 to 15:00".into(),
            example: "from: \"15:00\"".into(),
        },
        LoadErrorKind::InvalidOffsetChange {
            found: "2026-03-29T03:00:00-00:00".into(),
            reason: StartError::UnknownOffset,
        },
        LoadErrorKind::TooManyShifts {
            calendar: "two-shift".into(),
            horizon: "100000d".into(),
            count: 10_001,
            limit: 10_000,
            longest: "5000d".into(),
        },
    ]
}

/// One `set.*` error of each problem (ADR-0038 §12).
fn override_kinds() -> Vec<LoadErrorKind> {
    use taktsim_model::OverrideProblem;
    [
        OverrideProblem::Syntax {
            found: "experiment.horizon".into(),
            reason: "no `=`".into(),
        },
        OverrideProblem::NotSettable {
            path: "flow".into(),
        },
        OverrideProblem::UnknownComponent {
            id: "press".into(),
            ids: vec!["source".into(), "sink".into()],
        },
        OverrideProblem::AmbiguousComponent { id: "weld".into() },
        OverrideProblem::NoSuchKey {
            key: "warm_up".into(),
            at: "experiment".into(),
            keys: vec!["type".into(), "horizon".into()],
            fix: "experiment.warm_up={detect: mser5}".into(),
        },
        OverrideProblem::NoSuchEntry {
            path: "components.weld.stops.tool".into(),
            names: vec!["jam".into()],
            fix: "components.weld.stops.jam.duration=5min".into(),
        },
        OverrideProblem::NotAMapping {
            key: "mean".into(),
            at: "components.weld.cycle_time".into(),
            found: "the text `42s`".into(),
        },
        OverrideProblem::Overlap {
            path: "experiment.horizon".into(),
            other: "--horizon".into(),
        },
    ]
    .into_iter()
    .map(|problem| LoadErrorKind::Override { index: 0, problem })
    .collect()
}

/// One value of every variant: adding a variant fails to compile until it
/// is listed in `listed`, and the test below fails until it is in one of
/// the lists.
fn every_kind() -> Vec<LoadErrorKind> {
    let kinds: Vec<LoadErrorKind> = syntax_kinds()
        .into_iter()
        .chain(document_kinds())
        .chain(include_kinds())
        .chain(override_kinds())
        .collect();
    for kind in &kinds {
        listed(kind);
    }
    kinds
}

/// Compiles only while `every_kind` can list every variant.
fn listed(kind: &LoadErrorKind) {
    match kind {
        LoadErrorKind::Io { .. }
        | LoadErrorKind::NotUtf8 { .. }
        | LoadErrorKind::Yaml { .. }
        | LoadErrorKind::Json { .. }
        | LoadErrorKind::TooDeep { .. }
        | LoadErrorKind::Empty
        | LoadErrorKind::MultipleDocuments
        | LoadErrorKind::Anchor
        | LoadErrorKind::Alias
        | LoadErrorKind::Tag { .. }
        | LoadErrorKind::MergeKey
        | LoadErrorKind::ComplexKey
        | LoadErrorKind::NonStringKey { .. }
        | LoadErrorKind::DuplicateKey { .. }
        | LoadErrorKind::Ambiguous { .. }
        | LoadErrorKind::IntegerRange { .. }
        | LoadErrorKind::NotFinite { .. }
        | LoadErrorKind::WrongType { .. }
        | LoadErrorKind::MissingField { .. }
        | LoadErrorKind::UnknownField { .. }
        | LoadErrorKind::UnknownValue { .. }
        | LoadErrorKind::Unit(_)
        | LoadErrorKind::Distribution(_)
        | LoadErrorKind::Expression { .. }
        | LoadErrorKind::Condition { .. }
        | LoadErrorKind::NotAllowed { .. }
        | LoadErrorKind::BareShare { .. }
        | LoadErrorKind::UnsupportedFormat { .. }
        | LoadErrorKind::InvalidId { .. }
        | LoadErrorKind::DuplicateId { .. }
        | LoadErrorKind::CaseClash { .. }
        | LoadErrorKind::UnknownComponent { .. }
        | LoadErrorKind::TooFew { .. }
        | LoadErrorKind::Repeated { .. }
        | LoadErrorKind::SelfLoop { .. }
        | LoadErrorKind::DuplicateEdge { .. }
        | LoadErrorKind::DuplicateObservable { .. }
        | LoadErrorKind::NotAnObservable { .. }
        | LoadErrorKind::WarmUpRequired
        | LoadErrorKind::IncludePath { .. }
        | LoadErrorKind::IncludeUnavailable
        | LoadErrorKind::NestedInclude
        | LoadErrorKind::IncludeSelf { .. }
        | LoadErrorKind::DuplicateInclude { .. }
        | LoadErrorKind::IncludeHash { .. }
        | LoadErrorKind::Normalize { .. }
        | LoadErrorKind::InvalidStart { .. }
        | LoadErrorKind::StartOutOfRange { .. }
        | LoadErrorKind::InvalidTime { .. }
        | LoadErrorKind::InvalidDate { .. }
        | LoadErrorKind::Overlap { .. }
        | LoadErrorKind::InvalidOffsetChange { .. }
        | LoadErrorKind::TooManyShifts { .. }
        | LoadErrorKind::StopNotDrawn { .. }
        | LoadErrorKind::Override { .. } => {}
    }
}

#[test]
fn every_error_kind_has_a_message_what_was_found_and_what_is_allowed() {
    for kind in every_kind() {
        let message = kind.to_string();
        assert!(!message.is_empty(), "{kind:?}");
        assert!(kind.found().is_some_and(|f| !f.is_empty()), "{kind:?}");
        assert!(kind.allowed().is_some(), "{kind:?}");
        // An example, if given, is never empty.
        assert!(kind.example().is_none_or(|e| !e.is_empty()), "{kind:?}");
        assert_eq!(kind.is_io(), matches!(kind, LoadErrorKind::Io { .. }));
    }
}

#[test]
fn messages_name_the_fix() {
    let text = |k: LoadErrorKind| k.to_string();
    // A date-time read as a timestamp: the fix is the value itself, quoted (issue #151).
    let stamp = LoadErrorKind::Ambiguous {
        text: "2026-03-16T06:00:00+01:00".into(),
        reading: Ambiguity::Timestamp,
    };
    assert_eq!(
        stamp.example().as_deref(),
        Some("\"2026-03-16T06:00:00+01:00\"")
    );
    assert!(
        text(stamp).ends_with("write a JSON string: \"2026-03-16T06:00:00+01:00\""),
        "the fix is the value quoted"
    );
    // A day alone, quoted, is no start: the message leaves the value to the example.
    assert!(
        text(LoadErrorKind::Ambiguous {
            text: "2026-03-16".into(),
            reading: Ambiguity::Timestamp,
        })
        .ends_with("write a JSON string")
    );
    assert_eq!(
        text(LoadErrorKind::Ambiguous {
            text: "no".into(),
            reading: Ambiguity::Boolean
        }),
        "`no` is read as a boolean by some YAML parsers and as text by others; quote it for text, \
         or write a JSON boolean: true or false"
    );
    assert_eq!(
        text(LoadErrorKind::UnknownValue {
            what: "component type",
            found: "X".into(),
            allowed: vec![],
            suggestion: None
        }),
        "unknown component type `X`; allowed: none (no component types are registered)"
    );
    assert_eq!(
        text(LoadErrorKind::IncludeHash {
            path: "a.yaml".into(),
            pinned: "ab".into(),
            actual: "cd".into()
        }),
        "`a.yaml` has SHA-256 cd, but `include:` pins ab"
    );
    let hash = LoadErrorKind::IncludeHash {
        path: "a.yaml".into(),
        pinned: "ab".into(),
        actual: "cd".into(),
    };
    assert_eq!(
        hash.example().as_deref(),
        Some("{path: a.yaml, sha256: cd}")
    );
    for problem in [
        IncludePathProblem::Absolute,
        IncludePathProblem::Backslash,
        IncludePathProblem::ParentDirectory,
        IncludePathProblem::EmptySegment,
        IncludePathProblem::Character('*'),
        IncludePathProblem::Extension,
    ] {
        assert_ne!(problem.to_string(), "");
    }
    for problem in [
        JsonProblem::UnexpectedEnd,
        JsonProblem::UnexpectedChar('x'),
        JsonProblem::TrailingComma,
        JsonProblem::InvalidNumber,
        JsonProblem::InvalidEscape,
        JsonProblem::LoneSurrogate,
        JsonProblem::ControlCharacter,
        JsonProblem::InvalidLiteral,
        JsonProblem::TrailingContent,
    ] {
        assert_ne!(problem.to_string(), "");
    }
    for found in [
        Found::Null,
        Found::Bool(true),
        Found::Float(0.5),
        Found::List,
    ] {
        assert_ne!(found.to_string(), "");
    }
}

mod catalog_checks {
    use taktsim_model::{Catalog, Findings, Format, LoadErrorKind, Loader};

    use crate::support::catalog as stand_ins;

    const LINE: &str = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
                        components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
                        flow: [[source, sink]]\n";

    fn rejecting() -> Catalog {
        stand_ins().with_check(Box::new(|document, findings: &mut Findings| {
            let c = &document.components()[1];
            let kind = LoadErrorKind::NotAllowed {
                found: "this sink".to_owned(),
                allowed: "another".to_owned(),
                example: "{id: sink, type: Sink}".to_owned(),
            };
            findings.error(c.place(), c.path(), kind);
        }))
    }

    #[test]
    fn a_catalog_check_is_reported_with_its_path() {
        let catalog = rejecting();
        let errors = Loader::new(&catalog)
            .load_str(LINE, Format::Yaml)
            .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors.first().path().to_string(), "components[1]");
        assert!(matches!(
            errors.first().kind(),
            LoadErrorKind::NotAllowed { .. }
        ));
    }

    #[test]
    fn no_check_runs_when_the_loader_found_errors() {
        let catalog = rejecting();
        let text = LINE.replace("[[source, sink]]", "[[source, nowhere]]");
        let errors = Loader::new(&catalog)
            .load_str(&text, Format::Yaml)
            .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(matches!(
            errors.first().kind(),
            LoadErrorKind::UnknownComponent { .. }
        ));
    }

    /// Every kind gives, "where a valid alternative exists, `example()`" (ADR-0020):
    /// for a reference, any declared id is one, close to what was written or not. A
    /// model with no components gets that error instead, and no reference is checked.
    #[test]
    fn an_unknown_reference_has_an_example_wherever_a_component_exists() {
        let example = |text: &str| {
            let catalog = stand_ins();
            let errors = Loader::new(&catalog)
                .load_str(text, Format::Yaml)
                .unwrap_err();
            let reference = errors
                .iter()
                .find(|e| matches!(e.kind(), LoadErrorKind::UnknownComponent { .. }))
                .unwrap_or_else(|| panic!("{errors}"));
            reference.kind().example()
        };
        let closest = LINE.replace("[[source, sink]]", "[[source, sinkk]]");
        assert_eq!(example(&closest).as_deref(), Some("sink"));
        let none_close = LINE.replace("[[source, sink]]", "[[source, nowhere]]");
        assert_eq!(example(&none_close).as_deref(), Some("source"));
    }

    #[test]
    fn setting_a_check_again_replaces_it() {
        let catalog = rejecting().with_check(Box::new(|_, _| {}));
        assert!(Loader::new(&catalog).load_str(LINE, Format::Yaml).is_ok());
    }

    #[test]
    fn a_check_can_be_run_on_a_document_from_elsewhere() {
        let plain = stand_ins();
        let model = Loader::new(&plain).load_str(LINE, Format::Yaml).unwrap();
        let mut findings = Findings::new();
        rejecting().check(model.document(), &mut findings);
        let errors = findings.finish().unwrap_err();
        assert_eq!(errors.first().path().to_string(), "components[1]");
    }

    #[test]
    fn with_horizon_returns_a_new_version() {
        let catalog = stand_ins();
        let model = Loader::new(&catalog).load_str(LINE, Format::Yaml).unwrap();
        let shorter = model.with_horizon("1h".parse().unwrap()).unwrap();
        // The original is untouched.
        assert_eq!(model.document().experiment().horizon().to_string(), "8h");
        assert_eq!(shorter.document().experiment().horizon().to_string(), "1h");
        // The system stays, the model hash changes (ADR-0020 §8).
        assert_eq!(shorter.system_hash(), model.system_hash());
        assert_ne!(shorter.hash(), model.hash());
        // The new version is what a file with that horizon says.
        let written = Loader::new(&catalog)
            .load_str(&LINE.replace("horizon: 8h", "horizon: 1h"), Format::Yaml)
            .unwrap();
        assert_eq!(shorter.hash(), written.hash());
        assert_eq!(shorter.canonical_json(), written.canonical_json());
        // The same horizon gives the same model.
        let same = model.with_horizon("8h".parse().unwrap()).unwrap();
        assert_eq!(same.hash(), model.hash());
        // A horizon of zero is refused, as in a file.
        let err = model.with_horizon("0s".parse().unwrap()).unwrap_err();
        assert_eq!(err.first().path().to_string(), "experiment.horizon");
    }
}

/// The errors of a model, with what each offers, are the same at every load.
#[test]
fn the_same_model_gives_the_same_examples_and_fixes() {
    let catalog = catalog();
    let text = "format: \"1.0\"\nmodel: {name: m, colour: red}\n\
        experiment: {type: terminating, horizon: fast}\ncomponents:\n\
        \x20 - {id: source, type: Source}\n  - {id: source, type: Sink}\n\
        flow: [[source, nobody], [source, nobody]]\n";
    let offered = || {
        let errors = Loader::new(&catalog)
            .load_str(text, Format::Yaml)
            .unwrap_err();
        errors
            .iter()
            .map(|e| (e.to_string(), e.example(), format!("{:?}", e.fix())))
            .collect::<Vec<_>>()
    };
    let first = offered();
    assert!(first.len() >= 4, "{first:?}");
    assert_eq!(first, offered());
}

/// An unknown key: `fix` removes it, or writes its value under the key meant.
#[test]
fn an_unknown_key_has_a_fix() {
    let catalog = catalog();
    let steps = |key: &str| {
        let text = format!(
            "format: \"1.0\"\nmodel: {{name: m, {key}: 3}}\n\
             experiment: {{type: terminating, horizon: 8h}}\ncomponents:\n\
             \x20 - {{id: source, type: Source}}\n  - {{id: sink, type: Sink}}\n\
             flow: [[source, sink]]\n"
        );
        let errors = Loader::new(&catalog)
            .load_str(&text, Format::Yaml)
            .unwrap_err();
        assert_eq!(errors.first().example(), None);
        let steps = errors.first().fix().unwrap();
        steps
            .iter()
            .map(|s| {
                let value = s.value().map(ToString::to_string).unwrap_or_default();
                format!("{} {} {value}", s.action().as_str(), s.path())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(steps("seeds"), ["set model.seed 3", "remove model.seeds "]);
    assert_eq!(steps("colour"), ["remove model.colour "]);
}
