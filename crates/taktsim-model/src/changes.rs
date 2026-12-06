//! What changed between two models (ADR-0038 §8): a diff of their normalized forms, in
//! the path form `--set` reads, so a change can be repeated with an override.

use std::collections::BTreeMap;

use crate::json::{Encode, Json};
use crate::load::Model;
use crate::overrides::path_text;

/// Which model of the two.
///
/// ```
/// use taktsim_model::ModelSide;
///
/// assert_eq!(ModelSide::Other.as_str(), "other");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSide {
    /// The first, the base.
    Base,
    /// The second, the other.
    Other,
}

impl ModelSide {
    /// The side's word: `base` or `other`.
    ///
    /// ```
    /// assert_eq!(taktsim_model::ModelSide::Base.as_str(), "base");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Other => "other",
        }
    }
}

/// What a change is.
///
/// ```
/// use taktsim_model::{ChangeKind, Json};
///
/// let kind = ChangeKind::Value { base: Json::from("5 parts"), other: Json::from("40 parts") };
/// assert!(matches!(kind, ChangeKind::Value { .. }));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeKind {
    /// The value at the path differs.
    Value {
        /// The base's value.
        base: Json,
        /// The other's value.
        other: Json,
    },
    /// The path is in one model only: a key, a section, or a component (by id).
    OnlyIn {
        /// The model that has it.
        side: ModelSide,
        /// Its value there.
        value: Json,
    },
    /// The components both models have appear in another order (`what: order`).
    Order {
        /// The base's component ids, in order.
        base: Vec<String>,
        /// The other's.
        other: Vec<String>,
    },
}

/// One difference between two models.
///
/// ```
/// use taktsim_model::{Change, ChangeKind, Encode, Json};
///
/// let change = Change::new("components.buffer.capacity", ChangeKind::Value {
///     base: Json::from("5 parts"),
///     other: Json::from("40 parts"),
/// });
/// assert_eq!(change.path(), "components.buffer.capacity");
/// assert_eq!(change.encode()["other"], "40 parts");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    path: String,
    kind: ChangeKind,
}

impl Change {
    /// A change at `path`.
    ///
    /// ```
    /// use taktsim_model::{Change, ChangeKind, Encode, Json, ModelSide};
    ///
    /// let change = Change::new("provenance.package_version", ChangeKind::OnlyIn {
    ///     side: ModelSide::Other,
    ///     value: Json::from("0.2.0"),
    /// });
    /// assert_eq!(change.encode()["only_in"], "other");
    /// ```
    #[must_use]
    pub fn new(path: impl Into<String>, kind: ChangeKind) -> Self {
        Self {
            path: path.into(),
            kind,
        }
    }

    /// The path, in `--set`'s form.
    ///
    /// ```
    /// use taktsim_model::{Change, ChangeKind};
    ///
    /// let change = Change::new("components", ChangeKind::Order { base: vec![], other: vec![] });
    /// assert_eq!(change.path(), "components");
    /// ```
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What the change is.
    ///
    /// ```
    /// use taktsim_model::{Change, ChangeKind};
    ///
    /// let change = Change::new("components", ChangeKind::Order { base: vec![], other: vec![] });
    /// assert!(matches!(change.kind(), ChangeKind::Order { .. }));
    /// ```
    #[must_use]
    pub const fn kind(&self) -> &ChangeKind {
        &self.kind
    }
}

impl Encode for Change {
    fn encode(&self) -> Json {
        let path = Json::from(self.path.as_str());
        match &self.kind {
            ChangeKind::Value { base, other } => Json::object([
                ("path", path),
                ("base", base.clone()),
                ("other", other.clone()),
            ]),
            ChangeKind::OnlyIn { side, value } => Json::object([
                ("path", path),
                ("only_in", Json::from(side.as_str())),
                (side.as_str(), value.clone()),
            ]),
            ChangeKind::Order { base, other } => {
                let ids = |ids: &[String]| {
                    Json::Array(ids.iter().map(|id| Json::from(id.as_str())).collect())
                };
                Json::object([
                    ("path", path),
                    ("what", Json::from("order")),
                    ("base", ids(base)),
                    ("other", ids(other)),
                ])
            }
        }
    }
}

/// Every difference between the normalized forms of `base` and `other` (ADR-0038 §8),
/// in byte order of their paths. Components are matched by id; within a component and
/// within `model` and `experiment`, mappings are compared key by key, and a list is
/// compared whole; `format`, `flow`, `control` and `observe` are compared whole.
/// `include` is resolved before the normalized form, so moving entries between files
/// is no change.
///
/// ```
/// use taktsim_model::{Catalog, ComponentParams, Encode, Fields, Format, Json, Loader, changes};
///
/// #[derive(Debug)]
/// struct Station {}
/// impl Encode for Station {
///     fn encode(&self) -> Json { Json::object([]) }
/// }
/// impl ComponentParams for Station {
///     const TYPE: &'static str = "Station";
///     const EXAMPLE: &'static str = "{id: a, type: Station}";
///     fn decode(_: &mut Fields<'_, '_>) -> Option<Self> { Some(Self {}) }
/// }
///
/// let catalog = Catalog::new().with::<Station>()?;
/// let text = |horizon: &str| format!("format: \"1.0\"\nmodel: {{name: m}}\n\
///     experiment: {{type: terminating, horizon: {horizon}}}\n\
///     components: [{{id: a, type: Station}}, {{id: b, type: Station}}]\nflow: [[a, b]]\n");
/// let loader = Loader::new(&catalog);
/// let (one, two) = (loader.load_str(&text("1h"), Format::Yaml)?, loader.load_str(&text("2h"), Format::Yaml)?);
/// let found = changes(&one, &two);
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].path(), "experiment.horizon");
/// assert!(changes(&one, &one).is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn changes(base: &Model, other: &Model) -> Vec<Change> {
    changes_of(&base.normalized_json(), &other.normalized_json())
}

/// The changes between two normalized forms, as [`changes`] finds them.
///
/// ```
/// use taktsim_model::{Json, changes_of};
///
/// let a = Json::object([("format", Json::from("1.0")), ("flow", Json::Array(vec![]))]);
/// let b = Json::object([("format", Json::from("1.0"))]);
/// let found = changes_of(&a, &b);
/// assert_eq!(found[0].path(), "flow");
/// ```
#[must_use]
pub fn changes_of(base: &Json, other: &Json) -> Vec<Change> {
    let empty = BTreeMap::new();
    let (b, o) = (
        base.as_object().unwrap_or(&empty),
        other.as_object().unwrap_or(&empty),
    );
    let mut out = Vec::new();
    for section in sections(b, o) {
        let segments = vec![section.to_owned()];
        match (b.get(section), o.get(section)) {
            (Some(x), Some(y)) => match section {
                "model" | "experiment" => mappings(&segments, x, y, &mut out),
                "components" => components(x, y, &mut out),
                _ => whole(&segments, x, y, &mut out),
            },
            (Some(x), None) => out.push(only_in(&segments, ModelSide::Base, x)),
            (None, Some(y)) => out.push(only_in(&segments, ModelSide::Other, y)),
            (None, None) => {}
        }
    }
    out.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    out
}

/// The keys of either object, once each, in byte order (the objects' own order).
fn sections<'a>(b: &'a BTreeMap<String, Json>, o: &'a BTreeMap<String, Json>) -> Vec<&'a str> {
    let mut keys: Vec<&str> = b.keys().chain(o.keys()).map(String::as_str).collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

fn only_in(segments: &[String], side: ModelSide, value: &Json) -> Change {
    Change::new(
        path_text(segments),
        ChangeKind::OnlyIn {
            side,
            value: value.clone(),
        },
    )
}

fn whole(segments: &[String], x: &Json, y: &Json, out: &mut Vec<Change>) {
    if x != y {
        out.push(Change::new(
            path_text(segments),
            ChangeKind::Value {
                base: x.clone(),
                other: y.clone(),
            },
        ));
    }
}

/// Mappings key by key, nested mappings too; anything else whole.
fn mappings(segments: &[String], x: &Json, y: &Json, out: &mut Vec<Change>) {
    let (Some(b), Some(o)) = (x.as_object(), y.as_object()) else {
        whole(segments, x, y, out);
        return;
    };
    for key in sections(b, o) {
        let mut path = segments.to_vec();
        path.push(key.to_owned());
        match (b.get(key), o.get(key)) {
            (Some(x), Some(y)) => mappings(&path, x, y, out),
            (Some(x), None) => out.push(only_in(&path, ModelSide::Base, x)),
            (None, Some(y)) => out.push(only_in(&path, ModelSide::Other, y)),
            (None, None) => {}
        }
    }
}

/// The id of a normalized component.
fn id_of(component: &Json) -> Option<&str> {
    component["id"].as_str()
}

/// Components matched by id, then the order of those both have.
fn components(x: &Json, y: &Json, out: &mut Vec<Change>) {
    let (Some(b), Some(o)) = (x.as_array(), y.as_array()) else {
        whole(&["components".to_owned()], x, y, out);
        return;
    };
    let ids = |list: &[Json]| -> Vec<String> {
        list.iter().filter_map(id_of).map(str::to_owned).collect()
    };
    let (base_ids, other_ids) = (ids(b), ids(o));
    let find = |list: &'_ [Json], id: &str| list.iter().find(|c| id_of(c) == Some(id)).cloned();
    for component in b {
        let Some(id) = id_of(component) else { continue };
        let segments = vec!["components".to_owned(), id.to_owned()];
        match find(o, id) {
            Some(theirs) => mappings(&segments, component, &theirs, out),
            None => out.push(only_in(&segments, ModelSide::Base, component)),
        }
    }
    for component in o {
        let Some(id) = id_of(component) else { continue };
        if find(b, id).is_none() {
            let segments = vec!["components".to_owned(), id.to_owned()];
            out.push(only_in(&segments, ModelSide::Other, component));
        }
    }
    let shared = |own: &[String], theirs: &[String]| -> Vec<String> {
        own.iter()
            .filter(|id| theirs.contains(id))
            .cloned()
            .collect()
    };
    if shared(&base_ids, &other_ids) != shared(&other_ids, &base_ids) {
        out.push(Change::new(
            "components",
            ChangeKind::Order {
                base: base_ids,
                other: other_ids,
            },
        ));
    }
}
