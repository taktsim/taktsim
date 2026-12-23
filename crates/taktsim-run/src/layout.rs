//! The layout file of a model, `line.layout.json` beside `line.yaml` (ADR-0065): where a
//! person put its components in the viewer. No run reads it, and no result depends on it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use taktsim_model::{
    Decode, Decoder, Encode, Fields, Format, Json, Node, Record, Schemas, Segment, Value,
    decode_str, record_schema,
};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::result::format_word;

/// The format of a layout file.
///
/// ```
/// assert_eq!(taktsim_run::LAYOUT_FORMAT, "1.0");
/// ```
pub const LAYOUT_FORMAT: &str = "1.0";

format_word!(LayoutFormat, LAYOUT_FORMAT);

/// The farthest from the middle of the floor that a component can stand.
const FARTHEST: f64 = 10_000.0;

/// Where the middle of a component stands: `x` along the flow, `y` to the front.
///
/// ```
/// use taktsim_run::Position;
///
/// let place = Position::new(12.5, 5.4).ok_or("too far")?;
/// assert_eq!((place.x(), place.y()), (12.5, 5.4));
/// assert_eq!(Position::new(0.0, 10_001.0), None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    x: f64,
    y: f64,
}

impl Position {
    /// A position, if both parts are from -10000 to 10000.
    ///
    /// ```
    /// assert!(taktsim_run::Position::new(f64::NAN, 0.0).is_none());
    /// ```
    #[must_use]
    pub fn new(x: f64, y: f64) -> Option<Self> {
        let is_near = |part: f64| (-FARTHEST..=FARTHEST).contains(&part);
        (is_near(x) && is_near(y)).then_some(Self { x, y })
    }

    /// How far along the flow.
    ///
    /// ```
    /// assert_eq!(taktsim_run::Position::new(1.5, 2.0).map(|place| place.x()), Some(1.5));
    /// ```
    #[must_use]
    pub const fn x(self) -> f64 {
        self.x
    }

    /// How far to the front.
    ///
    /// ```
    /// assert_eq!(taktsim_run::Position::new(1.5, 2.0).map(|place| place.y()), Some(2.0));
    /// ```
    #[must_use]
    pub const fn y(self) -> f64 {
        self.y
    }
}

impl Encode for Position {
    fn encode(&self) -> Json {
        Json::object([("x", Json::from(self.x)), ("y", Json::from(self.y))])
    }
}

/// A part of a position.
struct Part(f64);

impl Decode for Part {
    const EXPECTED: &'static str = "a number from -10000 to 10000";
    const EXAMPLE: &'static str = "12.5";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let (Value::Int(_) | Value::Float(_)) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let part = f64::decode(node, cx)?;
        if part.abs() > FARTHEST {
            cx.not_allowed(node, part.to_string(), Self::EXPECTED, Self::EXAMPLE);
            return None;
        }
        Some(Self(part))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("number")),
            ("minimum", Json::from(-FARTHEST)),
            ("maximum", Json::from(FARTHEST)),
        ])
    }
}

impl Record for Position {
    const EXPECTED: &'static str = "a position such as `{\"x\": 12.5, \"y\": 5.4}`";
    const EXAMPLE: &'static str = "{\"x\": 12.5, \"y\": 5.4}";
    const DESCRIPTION: Option<&'static str> = Some(
        "Where the middle of the component stands, in the viewer's unit of length: a station takes about 2.5 by 2.5.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let x = fields.required::<Part>("x");
        fields.describe_key("x", "How far along the flow.");
        let y = fields.required::<Part>("y");
        fields.describe_key("y", "How far to the front.");
        Self::new(x?.0, y?.0)
    }
}

/// The positions, by the `id` of the component.
struct Positions(BTreeMap<String, Position>);

impl Decode for Positions {
    const EXPECTED: &'static str = "the positions by component id";
    const EXAMPLE: &'static str = "{\"weld\": {\"x\": 12.5, \"y\": 5.4}}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Map(entries) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        // Each entry is read, so that each error is said.
        let read = entries.iter().map(|entry| {
            let key = entry.key().to_owned();
            let position = cx.within(Segment::Key(key.clone()), |cx| {
                Position::decode(entry.value(), cx)
            });
            position.map(|position| (key, position))
        });
        let read: Vec<Option<(String, Position)>> = read.collect();
        read.into_iter().collect::<Option<_>>().map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            ("additionalProperties", schemas.of::<Position>()),
        ])
    }
}

/// The components that a person put somewhere. Those it does not name stand where the
/// viewer puts them; an `id` that the model does not have is no error, as the component may
/// come back.
///
/// ```
/// use taktsim_run::Layout;
///
/// let text = r#"{"format": "1.0", "positions": {"weld": {"x": 12.5, "y": 5.4}}}"#;
/// let layout = Layout::read(text)?;
/// assert_eq!(layout.positions()["weld"].x(), 12.5);
/// assert_eq!(Layout::read(&layout.to_text())?, layout);
///
/// let failure = Layout::read(&text.replace("12.5", "1e5")).unwrap_err();
/// assert_eq!(failure.diagnostics[0].path.as_deref(), Some("positions.weld.x"));
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    positions: BTreeMap<String, Position>,
}

impl Record for Layout {
    const EXPECTED: &'static str = "a layout file";
    const EXAMPLE: &'static str =
        "{\"format\": \"1.0\", \"positions\": {\"weld\": {\"x\": 12.5, \"y\": 5.4}}}";
    const DESCRIPTION: Option<&'static str> = Some(
        "Where a person put the components of `line.yaml` in the viewer: the file `line.layout.json` beside it. No run reads it.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<LayoutFormat>("format");
        let positions = fields.required::<Positions>("positions");
        fields.describe_key(
            "positions",
            "The components that were put somewhere, by `id`; all others stand where the viewer puts them. An `id` that the model does not have is ignored.",
        );
        format?;
        Some(Self {
            positions: positions?.0,
        })
    }
}

impl Encode for Layout {
    fn encode(&self) -> Json {
        Json::object([
            ("format", Json::from(LAYOUT_FORMAT)),
            ("positions", self.encoded_positions()),
        ])
    }
}

impl Layout {
    /// The layout with these positions, by component `id`.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    ///
    /// let layout = taktsim_run::Layout::new(BTreeMap::new());
    /// assert_eq!(layout.to_text(), "{\n  \"format\": \"1.0\",\n  \"positions\": {}\n}\n");
    /// ```
    #[must_use]
    pub const fn new(positions: BTreeMap<String, Position>) -> Self {
        Self { positions }
    }

    /// Reads the text of a layout file, which is JSON.
    ///
    /// # Errors
    ///
    /// A [`Failure`] of the class `Invalid` with every error found, each with its path.
    ///
    /// ```
    /// assert!(taktsim_run::Layout::read("{}").is_err());
    /// ```
    pub fn read(text: &str) -> Result<Self, Failure> {
        decode_str(text, Format::Json).map_err(|errors| {
            let lines = errors.iter().map(Diagnostic::from).collect();
            Failure::new(FailureClass::Invalid, lines)
        })
    }

    /// The layout with positions as [`encoded_positions`](Self::encoded_positions) gives
    /// them.
    ///
    /// # Errors
    ///
    /// A [`Failure`], as of [`read`](Self::read).
    ///
    /// ```
    /// use taktsim_model::{Format, parse};
    /// use taktsim_run::Layout;
    ///
    /// let positions = parse(r#"{"weld": {"x": 1.5, "y": 2.5}}"#, Format::Json)?.to_json();
    /// let layout = Layout::from_positions(&positions)?;
    /// assert_eq!(layout.encoded_positions(), positions);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_positions(positions: &Json) -> Result<Self, Failure> {
        let file = Json::object([
            ("format", Json::from(LAYOUT_FORMAT)),
            ("positions", positions.clone()),
        ]);
        Self::read(&file.to_string())
    }

    /// Where each component stands that was put somewhere.
    ///
    /// ```
    /// assert!(taktsim_run::Layout::default().positions().is_empty());
    /// ```
    #[must_use]
    pub const fn positions(&self) -> &BTreeMap<String, Position> {
        &self.positions
    }

    /// The positions as JSON, as they stand under `positions`.
    ///
    /// ```
    /// assert_eq!(taktsim_run::Layout::default().encoded_positions().to_string(), "{}");
    /// ```
    #[must_use]
    pub fn encoded_positions(&self) -> Json {
        let entries = self.positions.iter();
        Json::Object(entries.map(|(id, at)| (id.clone(), at.encode())).collect())
    }

    /// The text of the file: the same layout always gives the same text.
    ///
    /// ```
    /// assert!(taktsim_run::Layout::default().to_text().ends_with("}\n"));
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

/// The layout file of the model at `model`: beside it, with `.layout.json` in the place of
/// the ending.
///
/// ```
/// use std::path::Path;
/// use taktsim_run::layout_file;
///
/// assert_eq!(layout_file(Path::new("plant/line.yaml")), Path::new("plant/line.layout.json"));
/// ```
#[must_use]
pub fn layout_file(model: &Path) -> PathBuf {
    model.with_extension("layout.json")
}

/// The JSON Schema of a layout file.
pub(crate) fn layout_schema() -> Json {
    record_schema::<Layout>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(text: &str) -> Vec<String> {
        let failure = Layout::read(text).unwrap_err();
        let paths = failure.diagnostics.into_iter().map(|line| line.path);
        paths.map(Option::unwrap).collect()
    }

    fn with(positions: &str) -> String {
        format!("{{\"format\": \"1.0\", \"positions\": {positions}}}")
    }

    /// Every error is said, with its place.
    #[test]
    fn what_is_wrong_is_said_with_its_path() {
        for (positions, wrong) in [
            (r#"{"a": {"x": 10000.5, "y": 0}}"#, vec!["positions.a.x"]),
            (r#"{"a": {"x": 0, "y": -1e9}}"#, vec!["positions.a.y"]),
            (r#"{"a": {"x": "1", "y": 0}}"#, vec!["positions.a.x"]),
            (r#"{"a": {"x": 1}}"#, vec!["positions.a.y"]),
            (r#"{"a": {"x": 1, "y": 2, "z": 3}}"#, vec!["positions.a.z"]),
            (
                r#"{"a": {"x": 1, "y": null}, "b": 7}"#,
                vec!["positions.a.y", "positions.b"],
            ),
            ("[]", vec!["positions"]),
        ] {
            assert_eq!(paths(&with(positions)), wrong, "{positions}");
        }
        assert_eq!(paths(&with("{}").replace("1.0", "2.0")), ["format"]);
        assert_eq!(paths("{\"format\": \"1.0\"}"), ["positions"]);
        let more = with("{}").replace("\"positions\"", "\"zoom\": 1, \"positions\"");
        assert_eq!(paths(&more), ["zoom"]);
        // One missing comma.
        assert!(Layout::read("{\"format\": \"1.0\" \"").is_err());
    }

    #[test]
    fn the_text_reads_back_and_the_borders_are_in() {
        let text = with(r#"{"weld \"2\"": {"x": -10000, "y": 10000}, "a": {"x": 0.1, "y": 3}}"#);
        let layout = Layout::read(&text).unwrap();
        assert_eq!(layout.positions().len(), 2);
        assert_eq!(Layout::read(&layout.to_text()).unwrap(), layout);
    }

    /// The file is never the model, whatever that is called.
    #[test]
    fn the_file_is_beside_the_model_and_never_the_model() {
        for (model, file) in [
            ("line.yaml", "line.layout.json"),
            ("a/line.v2.json", "a/line.v2.layout.json"),
            ("line.layout.json", "line.layout.layout.json"),
        ] {
            assert_eq!(layout_file(Path::new(model)), Path::new(file));
        }
    }
}
