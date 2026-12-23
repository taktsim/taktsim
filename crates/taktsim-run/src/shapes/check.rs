//! What `taktsim shapes` says of the file beside a model: what is wrong with it, or which
//! stations and units have a shape (ADR-0066 §6).

use std::path::Path;

use taktsim_components::{Domain, Registry};
use taktsim_model::{
    Document, Encode, FieldPath, Fields, Json, Record, Segment, record_schema, suggest,
};

use super::{Shapes, shapes_file};
use crate::ModelSource;
use crate::diagnostic::{Diagnostic, FailureClass};
use crate::result::format_word;

/// The format of a [`ShapesCheck`]. Its `0` says that it is part of a trial: any version
/// may change it.
///
/// ```
/// assert_eq!(taktsim_run::SHAPES_CHECK_FORMAT, "taktsim-shapes-check/0");
/// ```
pub const SHAPES_CHECK_FORMAT: &str = "taktsim-shapes-check/0";

format_word!(ShapesCheckFormat, SHAPES_CHECK_FORMAT);

/// The component types that can have a shape. The others show by their symbol what they
/// hold, or do no work that a shape could show.
const WITH_A_SHAPE: [&str; 4] = ["Machine", "Assembly", "Split", "Inspection"];

/// A station that can have a shape, and the name of the one it has.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::StationShape;
///
/// let station = StationShape { id: "weld".into(), type_name: "Machine".into(), shape: None };
/// assert_eq!(station.encode().to_string(), r#"{"id":"weld","type":"Machine"}"#);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationShape {
    /// The `id` of the component.
    pub id: String,
    /// The type of the component.
    pub type_name: String,
    /// The name of its shape; `None`: it keeps its symbol.
    pub shape: Option<String>,
}

impl Encode for StationShape {
    fn encode(&self) -> Json {
        Json::object([])
            .with("id", &self.id)
            .with("type", &self.type_name)
            .with_optional("shape", self.shape.as_ref())
    }
}

impl Record for StationShape {
    const EXPECTED: &'static str = "a station and its shape";
    const EXAMPLE: &'static str = "{id: weld, type: Machine, shape: robot}";
    const SCHEMA_NAME: Option<&'static str> = Some("StationShape");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let id = fields.required("id");
        let type_name = fields.required("type");
        let shape = fields.optional("shape");
        fields.describe_key(
            "shape",
            "The name of its shape; without one it keeps its symbol.",
        );
        Some(Self {
            id: id?,
            type_name: type_name?,
            shape: shape?,
        })
    }
}

/// A material or product, and whether its units have a shape.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::UnitShape;
///
/// let unit = UnitShape { id: "toaster".into(), has_shape: true };
/// assert_eq!(unit.encode().to_string(), r#"{"has_shape":true,"id":"toaster"}"#);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitShape {
    /// The `id` of the material or product.
    pub id: String,
    /// Whether it is described, by its `id` or as one of `other_units`.
    pub has_shape: bool,
}

impl Encode for UnitShape {
    fn encode(&self) -> Json {
        Json::object([])
            .with("id", &self.id)
            .with("has_shape", &self.has_shape)
    }
}

impl Record for UnitShape {
    const EXPECTED: &'static str = "a material or product and whether its units have a shape";
    const EXAMPLE: &'static str = "{id: toaster, has_shape: true}";
    const SCHEMA_NAME: Option<&'static str> = Some("UnitShape");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let id = fields.required("id");
        let has_shape = fields.required("has_shape");
        fields.describe_key(
            "has_shape",
            "Whether the file describes them, by this `id` or as `other_units`.",
        );
        Some(Self {
            id: id?,
            has_shape: has_shape?,
        })
    }
}

/// What `taktsim shapes` found.
///
/// ```
/// use taktsim_model::Encode;
///
/// let check = taktsim_run::ShapesCheck::default();
/// assert_eq!(check.encode()["format"], "taktsim-shapes-check/0");
/// assert_eq!(check.failure_class(), None);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapesCheck {
    /// The name of the file, without its directory.
    pub file: String,
    /// Whether the model and the file load.
    pub valid: bool,
    /// Every problem found, those of the model first.
    pub errors: Vec<Diagnostic>,
    /// What the file says and may not mean, such as a station that the model does not have.
    pub warnings: Vec<Diagnostic>,
    /// The stations that can have a shape, in the order of the model; none if either
    /// file does not load.
    pub stations: Vec<StationShape>,
    /// The materials and products of the model, in its order.
    pub units: Vec<UnitShape>,
    /// Whether the file describes a unit of all that it does not name: in a model without
    /// materials, every one.
    pub other_units: bool,
}

impl ShapesCheck {
    /// The kind of failure, if there are errors: a file that cannot be read is an I/O
    /// failure, everything else invalid input.
    ///
    /// ```
    /// use taktsim_run::{Diagnostic, FailureClass, ShapesCheck};
    ///
    /// let mut check = ShapesCheck::default();
    /// check.errors.push(Diagnostic::error("shapes.no_file", "there is none"));
    /// assert_eq!(check.failure_class(), Some(FailureClass::Io));
    /// ```
    #[must_use]
    pub fn failure_class(&self) -> Option<FailureClass> {
        let is_io =
            |line: &Diagnostic| ["model.io", "shapes.no_file"].contains(&line.type_name.as_str());
        if self.errors.is_empty() {
            None
        } else if self.errors.iter().any(is_io) {
            Some(FailureClass::Io)
        } else {
            Some(FailureClass::Invalid)
        }
    }

    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// assert!(taktsim_run::ShapesCheck::default().to_text().ends_with("}\n"));
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for ShapesCheck {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &SHAPES_CHECK_FORMAT)
            .with("file", &self.file)
            .with("valid", &self.valid)
            .with("errors", &self.errors)
            .with("warnings", &self.warnings)
            .with("stations", &self.stations)
            .with("units", &self.units)
            .with("other_units", &self.other_units)
    }
}

impl Record for ShapesCheck {
    const EXPECTED: &'static str = "what `taktsim shapes` found";
    const EXAMPLE: &'static str = "{format: taktsim-shapes-check/0, file: line.shapes.yaml, valid: true, errors: [], warnings: [], stations: [], units: [], other_units: false}";
    const DESCRIPTION: Option<&'static str> = Some(
        "What is wrong with the file of shapes beside a model, or which stations and units have a shape. A trial: any version of taktsim may change it. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ShapesCheckFormat>("format");
        let file = fields.required("file");
        fields.describe_key("file", "The name of the file, without its directory.");
        let valid = fields.required("valid");
        fields.describe_key("valid", "Whether the model and the file load.");
        let errors = fields.required("errors");
        fields.describe_key("errors", "Every problem found, those of the model first.");
        let warnings = fields.required("warnings");
        fields.describe_key(
            "warnings",
            "What the file says and may not mean, such as a station that the model does not have.",
        );
        let stations = fields.required("stations");
        fields.describe_key(
            "stations",
            "The stations that can have a shape, in the order of the model; none if either file does not load.",
        );
        let units = fields.required("units");
        fields.describe_key(
            "units",
            "The materials and products of the model, in its order.",
        );
        let other_units = fields.required("other_units");
        fields.describe_key(
            "other_units",
            "Whether the file describes a unit of all that it does not name: in a model without materials, every one.",
        );
        format?;
        Some(Self {
            file: file?,
            valid: valid?,
            errors: errors?,
            warnings: warnings?,
            stations: stations?,
            units: units?,
            other_units: other_units?,
        })
    }
}

/// The JSON Schema of a [`ShapesCheck`].
///
/// ```
/// let schema = taktsim_run::shapes_check_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-shapes-check/0");
/// ```
#[must_use]
pub fn shapes_check_schema() -> Json {
    record_schema::<ShapesCheck>().with("title", &SHAPES_CHECK_FORMAT)
}

/// Checks the file of shapes beside `model`, against that model. Reads only.
///
/// ```
/// use std::path::Path;
///
/// let registry = taktsim_components::standard()?;
/// let check = taktsim_run::check_shapes(&registry, Path::new("nowhere/line.yaml"));
/// assert!(!check.valid);
/// assert_eq!(check.file, "line.shapes.yaml");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn check_shapes<D: Domain>(registry: &Registry<D>, model: &Path) -> ShapesCheck {
    let path = shapes_file(model);
    let file = path.file_name().unwrap_or(path.as_os_str());
    let file = file.to_string_lossy().into_owned();
    let mut errors = Vec::new();
    let loaded = match ModelSource::Path(model).load(registry, &[]) {
        Ok(loaded) => Some(loaded),
        Err(wrong) => {
            errors.extend(wrong.iter().map(Diagnostic::from));
            None
        }
    };
    let shapes = match Shapes::read_file(&path) {
        Ok(Some(shapes)) => Some(shapes),
        Ok(None) => {
            errors.push(no_file(&path, &file));
            None
        }
        Err(failure) => {
            errors.extend(failure.diagnostics);
            None
        }
    };
    let mut check = ShapesCheck {
        file,
        valid: errors.is_empty(),
        errors,
        ..ShapesCheck::default()
    };
    if let (Some(loaded), Some(shapes)) = (&loaded, &shapes) {
        let document = loaded.document();
        check.stations = stations(document, shapes);
        check.units = units(document, shapes);
        check.other_units = shapes.other_units.is_some();
        check.warnings = warnings(document, shapes);
        for line in &mut check.warnings {
            line.file = Some(check.file.clone());
        }
    }
    check
}

fn no_file(path: &Path, name: &str) -> Diagnostic {
    let mut line = Diagnostic::error(
        "shapes.no_file",
        format!(
            "there is no file of shapes beside the model: {}",
            path.display()
        ),
    )
    .found("nothing")
    .allowed(format!("a file `{name}` beside the model"))
    .example("format: \"0.1\"");
    line.file = Some(name.to_owned());
    line
}

fn stations(document: &Document, shapes: &Shapes) -> Vec<StationShape> {
    let components = document.components().iter();
    let can = components.filter(|component| WITH_A_SHAPE.contains(&component.type_name()));
    can.map(|component| {
        let id = component.id().to_owned();
        let shape = shapes.stations.0.iter().find(|(station, _)| *station == id);
        StationShape {
            type_name: component.type_name().to_owned(),
            shape: shape.map(|(_, name)| name.clone()),
            id,
        }
    })
    .collect()
}

/// The ids of the model's materials, then of its products.
fn unit_ids(document: &Document) -> Vec<&str> {
    let materials = document.materials().iter().map(taktsim_model::Material::id);
    let products = document.products().iter().map(taktsim_model::Product::id);
    materials.chain(products).collect()
}

fn units(document: &Document, shapes: &Shapes) -> Vec<UnitShape> {
    let described = shapes.units.names();
    let ids = unit_ids(document).into_iter();
    ids.map(|id| UnitShape {
        id: id.to_owned(),
        has_shape: shapes.other_units.is_some() || described.contains(&id),
    })
    .collect()
}

fn path(under: &str, name: &str) -> String {
    let path = [under, name].map(|key| Segment::Key(key.to_owned()));
    FieldPath::from(path.to_vec()).to_string()
}

/// `; did you mean …?`, if one of `known` is close.
fn meant<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> String {
    suggest(name, known).map_or_else(String::new, |known| format!("; did you mean `{known}`?"))
}

fn warnings(document: &Document, shapes: &Shapes) -> Vec<Diagnostic> {
    let components = document.components();
    let mut all = Vec::new();
    for (id, _) in &shapes.stations.0 {
        let at = path("stations", id);
        match components.iter().find(|component| component.id() == id) {
            None => {
                let ids = components.iter().map(taktsim_model::Component::id);
                let meant = meant(id, ids);
                let line = format!("the model has no component `{id}`{meant}");
                all.push(Diagnostic::warning("shapes.unknown_station", line).at(at));
            }
            Some(component) if !WITH_A_SHAPE.contains(&component.type_name()) => {
                let line = format!(
                    "`{id}` is a {}, which keeps its symbol; only a Machine, an Assembly, a Split and an Inspection can have a shape",
                    component.type_name()
                );
                all.push(Diagnostic::warning("shapes.keeps_symbol", line).at(at));
            }
            Some(_) => {}
        }
    }
    for name in shapes.described.names() {
        if !shapes.stations.0.iter().any(|(_, used)| used == name) {
            let line = format!("no station has the shape `{name}`");
            all.push(Diagnostic::warning("shapes.unused", line).at(path("shapes", name)));
        }
    }
    let known = unit_ids(document);
    for id in shapes.units.names() {
        if !known.contains(&id) {
            let hint = if known.is_empty() {
                ", as it has none; `other_units` describes its units".to_owned()
            } else {
                meant(id, known.iter().copied())
            };
            let line = format!("the model has no material or product `{id}`{hint}");
            all.push(Diagnostic::warning("shapes.unknown_unit", line).at(path("units", id)));
        }
    }
    all
}
