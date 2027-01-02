//! Component entries and the catalog of component types (ADR-0020).
//!
//! A component entry in a model is one flat mapping: `id`, `type`, and the
//! parameters of that type. The loader reads `id` and `type` itself; the
//! parameters belong to the component type, which reads them with its own
//! Rust type through [`ComponentParams`] (ADR-0018, deviation 5). Component
//! types are registered in a [`Catalog`] that the caller gives the loader,
//! so this crate knows no component type: Source, Machine, Buffer and Sink
//! arrive with M5, without a change to the document format or the hash.
//!
//! Some keys of an entry belong to the entry itself, not to its type
//! ([`is_reserved_key`]): the envelope that every domain shares. No
//! component type may use them as parameter names.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use crate::decode::{Decode, Decoder, Fields, Schemas};
use crate::document::Document;
use crate::error::{
    FieldPath, LoadError, LoadErrorKind, LoadErrors, Location, NormalizeProblem, Place,
};
use crate::expr::{ComponentId, Signature, TypeEnv};
use crate::json::{Encode, Json};
use crate::syntax::{Entry, Node, Value};

/// The keys of a component entry that belong to the entry itself, the
/// envelope every domain shares, and not to its component type (owner's
/// decision, 2026-11-04; ADR-0020 §6). The loader reads `id` and `type`;
/// `description` is reserved so the envelope can add it later without
/// breaking a component package that would otherwise have used the name.
///
/// ```
/// assert_eq!(taktsim_model::RESERVED_KEYS, ["id", "type", "description"]);
/// ```
pub const RESERVED_KEYS: [&str; 3] = ["id", "type", "description"];

/// The prefix of the keys of a component entry reserved for annotations by
/// tools (a viewer's layout, an agent's note), such as `x-position`. No
/// component type may use such a key; the loader does not accept them yet.
///
/// ```
/// assert_eq!(taktsim_model::RESERVED_PREFIX, "x-");
/// ```
pub const RESERVED_PREFIX: &str = "x-";

/// Whether `key` is reserved for the component entry itself: one of
/// [`RESERVED_KEYS`], or a key starting with [`RESERVED_PREFIX`].
///
/// ```
/// use taktsim_model::is_reserved_key;
///
/// assert!(is_reserved_key("id"));
/// assert!(is_reserved_key("description"));
/// assert!(is_reserved_key("x-position"));
/// assert!(!is_reserved_key("cycle_time"));
/// ```
#[must_use]
pub fn is_reserved_key(key: &str) -> bool {
    RESERVED_KEYS.contains(&key) || key.starts_with(RESERVED_PREFIX)
}

/// A reference to a component by its id, e.g. `rework_to: asm`. The loader
/// checks that the component exists.
///
/// Two references are equal if they name the same id, wherever they were
/// written. The normalized form is the id.
///
/// ```
/// use taktsim_model::{ComponentRef, Format, decode_str};
///
/// let r: ComponentRef = decode_str("weld-1", Format::Yaml)?;
/// assert_eq!(r.id(), "weld-1");
/// assert!(decode_str::<ComponentRef>("weld 1", Format::Yaml).is_err());
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone)]
pub struct ComponentRef {
    id: String,
    place: Place,
    path: FieldPath,
}

impl ComponentRef {
    /// The id referred to.
    ///
    /// ```
    /// use taktsim_model::{ComponentRef, Format, decode_str};
    ///
    /// let r: ComponentRef = decode_str("buf1", Format::Yaml)?;
    /// assert_eq!(r.id(), "buf1");
    /// # Ok::<(), taktsim_model::LoadErrors>(())
    /// ```
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Where the reference is written.
    ///
    /// ```
    /// use taktsim_model::{ComponentRef, Format, decode_str};
    ///
    /// let r: ComponentRef = decode_str("  buf1", Format::Yaml)?;
    /// assert_eq!(r.place().location().column(), 3);
    /// # Ok::<(), taktsim_model::LoadErrors>(())
    /// ```
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// The field path of the reference, e.g. `flow[0].to[1]`, for an error a
    /// catalog's check reports ([`Findings`]).
    ///
    /// ```
    /// use taktsim_model::{ComponentRef, Format, decode_str};
    ///
    /// let r: ComponentRef = decode_str("buf1", Format::Yaml)?;
    /// assert_eq!(r.path().to_string(), "(document)");
    /// # Ok::<(), taktsim_model::LoadErrors>(())
    /// ```
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }
}

impl ComponentRef {
    /// A reference written as the key of a mapping, at the path `cx` is at: for a
    /// mapping from component to something, such as `split` or
    /// `control.dispatch`. `None` if the key is not of the form of an id, with
    /// the error recorded.
    ///
    /// ```
    /// use taktsim_model::{ComponentRef, Decode, Decoder, Format, Json, Node, Schemas, Segment, Value, decode_str};
    ///
    /// /// A mapping from component to a count.
    /// struct Counts(Vec<(ComponentRef, u32)>);
    ///
    /// impl Decode for Counts {
    ///     const EXPECTED: &'static str = "a mapping from component to count";
    ///     const EXAMPLE: &'static str = "{weld-1: 3}";
    ///     fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
    ///         let Value::Map(entries) = node.value() else {
    ///             cx.wrong_type::<Self>(node);
    ///             return None;
    ///         };
    ///         let mut out = Vec::new();
    ///         for entry in entries {
    ///             cx.within(Segment::Key(entry.key().to_owned()), |cx| {
    ///                 let id = ComponentRef::from_key(entry, cx)?;
    ///                 out.push((id, u32::decode(entry.value(), cx)?));
    ///                 Some(())
    ///             })?;
    ///         }
    ///         Some(Self(out))
    ///     }
    ///     fn schema(_: &mut Schemas) -> Json {
    ///         Json::object([("type", Json::from("object"))])
    ///     }
    /// }
    ///
    /// let counts: Counts = decode_str("{weld-1: 3}", Format::Yaml)?;
    /// assert_eq!(counts.0[0].0.path().to_string(), "[\"weld-1\"]");
    /// assert!(decode_str::<Counts>("{\"weld 1\": 3}", Format::Yaml).is_err());
    /// # Ok::<(), taktsim_model::LoadErrors>(())
    /// ```
    pub fn from_key(entry: &Entry, cx: &mut Decoder) -> Option<Self> {
        if ComponentId::new(entry.key()).is_none() {
            let kind = LoadErrorKind::InvalidId {
                what: "component id",
                found: entry.key().to_owned(),
            };
            cx.error(entry.key_start(), kind);
            return None;
        }
        Some(Self {
            id: entry.key().to_owned(),
            place: Place::new(cx.file().map(str::to_owned), entry.key_start()),
            path: cx.path().clone(),
        })
    }
}

impl ComponentRef {
    /// A name of the form of an id; `what` says what it names, for the error.
    pub(crate) fn read(node: &Node, cx: &mut Decoder, what: &'static str) -> Option<Self> {
        let id = read_id(node, cx, what)?;
        Some(Self::at(id, node, cx))
    }

    /// `id`, which the caller has checked, as written at `node`.
    pub(crate) fn at(id: String, node: &Node, cx: &Decoder) -> Self {
        Self {
            id,
            place: Place::new(cx.file().map(str::to_owned), node.start()),
            path: cx.path().clone(),
        }
    }
}

impl PartialEq for ComponentRef {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ComponentRef {}

impl Encode for ComponentRef {
    /// The id.
    fn encode(&self) -> Json {
        self.id.as_str().into()
    }
}

impl fmt::Display for ComponentRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.id)
    }
}

/// Reads an id of the form of ADR-0015 (`[A-Za-z_][A-Za-z0-9_]*`, then
/// `-` and more such characters), so every id can be named in an
/// expression.
pub(crate) fn read_id(node: &Node, cx: &mut Decoder, what: &'static str) -> Option<String> {
    let text = String::decode(node, cx)?;
    if ComponentId::new(&text).is_none() {
        cx.error(node.start(), LoadErrorKind::InvalidId { what, found: text });
        return None;
    }
    Some(text)
}

/// The pattern of a component id (ADR-0015).
pub(crate) const ID_PATTERN: &str = "^[A-Za-z_][A-Za-z0-9_]*(-[A-Za-z0-9_]+)*$";

impl Decode for ComponentRef {
    const EXPECTED: &'static str = "a component id";
    const EXAMPLE: &'static str = "weld-1";
    const SCHEMA_NAME: Option<&'static str> = Some("ComponentId");

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from(ID_PATTERN)),
            (
                "description",
                Json::from(
                    "A component id: letters, digits and `_`, starting with a letter or `_`, \
                     optionally joined by single `-`.",
                ),
            ),
            (
                "examples",
                Json::Array(vec![Json::from("cut"), Json::from("weld-1")]),
            ),
        ])
    }

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Self::read(node, cx, "component id")
    }
}

/// The parameters of one component type: its typed Rust struct (M5).
///
/// A component type reads its parameters with [`Fields`]: the loader has
/// already read `id` and `type`, and reports every key the type did not
/// read as unknown. A parameter may not have a name the entry reserves
/// ([`is_reserved_key`]); the catalog refuses such a type. Its normalized form is its [`Encode`] output, which
/// must be an object that leaves out absent optional parameters (so adding
/// an optional parameter later does not change the hash of any existing
/// model) and writes each value with its own `Encode` (quantities and
/// distributions in their canonical forms).
///
/// ```
/// use taktsim_model::{Catalog, ComponentParams, Distribution, Encode, Fields, Json};
///
/// #[derive(Debug)]
/// struct Delay {
///     time: Distribution,
/// }
///
/// impl Encode for Delay {
///     fn encode(&self) -> Json {
///         Json::object([]).with("time", &self.time)
///     }
/// }
///
/// impl ComponentParams for Delay {
///     const TYPE: &'static str = "Delay";
///     const EXAMPLE: &'static str = "{id: wait, type: Delay, time: 5min}";
///
///     fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
///         Some(Self { time: fields.required("time")? })
///     }
/// }
///
/// let catalog = Catalog::new().with::<Delay>()?;
/// assert_eq!(catalog.types().collect::<Vec<_>>(), ["Delay"]);
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
pub trait ComponentParams: Encode + fmt::Debug + Send + Sync + Sized + 'static {
    /// The `type` value that selects this component type, e.g. `Machine`.
    const TYPE: &'static str;
    /// One valid entry in YAML flow style, for error messages.
    const EXAMPLE: &'static str;

    /// Reads the parameters; returns `None` if any is invalid, with the
    /// errors recorded through `fields`.
    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self>;

    /// The components the parameters refer to, which the loader checks
    /// exist.
    ///
    /// ```
    /// use taktsim_model::{ComponentParams, ComponentRef, Encode, Fields, Json};
    ///
    /// #[derive(Debug)]
    /// struct Inspection {
    ///     rework_to: ComponentRef,
    /// }
    ///
    /// impl Encode for Inspection {
    ///     fn encode(&self) -> Json {
    ///         Json::object([]).with("rework_to", &self.rework_to)
    ///     }
    /// }
    ///
    /// impl ComponentParams for Inspection {
    ///     const TYPE: &'static str = "Inspection";
    ///     const EXAMPLE: &'static str = "{id: qc, type: Inspection, rework_to: asm}";
    ///
    ///     fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
    ///         Some(Self { rework_to: fields.required("rework_to")? })
    ///     }
    ///
    ///     fn references(&self) -> Vec<&ComponentRef> {
    ///         vec![&self.rework_to]
    ///     }
    /// }
    /// ```
    fn references(&self) -> Vec<&ComponentRef> {
        Vec::new()
    }
}

/// Which routing words a catalog honours (ADR-0023 §2). Where a flag is absent the
/// loader reports the key as unknown at its path and the schema leaves it out, so
/// a domain without routing cannot load a rule it ignores, and `control` cannot move
/// a hash with no change in results. The default is none.
///
/// ```
/// use taktsim_model::{Catalog, RoutingWords};
///
/// assert_eq!(Catalog::new().routing(), RoutingWords::NONE);
/// let catalog = Catalog::new().with_routing(RoutingWords::ALL);
/// assert!(catalog.routing().when && catalog.routing().dispatch);
/// ```
// Four words, each on or off by itself: the names are the point (ADR-0023 §2).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RoutingWords {
    /// `when` on an edge.
    pub when: bool,
    /// `choose` on an edge.
    pub choose: bool,
    /// `split` on an edge.
    pub split: bool,
    /// The `control` section with `dispatch`.
    pub dispatch: bool,
}

impl RoutingWords {
    /// None of the words.
    pub const NONE: Self = Self {
        when: false,
        choose: false,
        split: false,
        dispatch: false,
    };

    /// All of the words.
    pub const ALL: Self = Self {
        when: true,
        choose: true,
        split: true,
        dispatch: true,
    };
}

/// A component type with its parameter type erased.
trait Kind: Send + Sync {
    fn example(&self) -> &'static str;
    fn decode(&self, fields: &mut Fields<'_, '_>) -> Option<Arc<dyn Params>>;
    fn schema(&self, schemas: &mut Schemas) -> Json;
}

struct KindOf<P>(PhantomData<fn() -> P>);

impl<P: ComponentParams> Kind for KindOf<P> {
    fn example(&self) -> &'static str {
        P::EXAMPLE
    }

    fn decode(&self, fields: &mut Fields<'_, '_>) -> Option<Arc<dyn Params>> {
        P::decode(fields).map(|p| Arc::new(p) as Arc<dyn Params>)
    }

    /// The entry: the keys `P::decode` reads, plus `id` and `type`.
    fn schema(&self, schemas: &mut Schemas) -> Json {
        let params = schemas.describe(|fields| {
            let _ = P::decode(fields);
        });
        entry_schema(P::TYPE, params, schemas)
    }
}

/// The schema of one component entry of type `name`: the parameters'
/// object schema with `id` and `type` added (and required first).
fn entry_schema(name: &str, params: Json, schemas: &mut Schemas) -> Json {
    let id = schemas.of::<ComponentRef>();
    let Json::Object(mut entry) = params else {
        return params;
    };
    if let Some(Json::Object(properties)) = entry.get_mut("properties") {
        properties.insert("id".to_owned(), id);
        properties.insert(
            "type".to_owned(),
            Json::object([("const", Json::from(name))]),
        );
    }
    let mut required = vec![Json::from("id"), Json::from("type")];
    if let Some(Json::Array(own)) = entry.remove("required") {
        required.extend(own);
    }
    entry.insert("required".to_owned(), Json::Array(required));
    Json::Object(entry)
}

/// Parameters with their type erased.
trait Params: fmt::Debug + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn encode(&self) -> Json;
    fn references(&self) -> Vec<&ComponentRef>;
}

impl<P: ComponentParams> Params for P {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn encode(&self) -> Json {
        Encode::encode(self)
    }

    fn references(&self) -> Vec<&ComponentRef> {
        ComponentParams::references(self)
    }
}

/// Why a component type or observable cannot be added to a catalog.
///
/// ```
/// use taktsim_model::{Catalog, CatalogError, ComponentParams, Fields};
///
/// #[derive(Debug)]
/// struct Sink {}
///
/// impl taktsim_model::Encode for Sink {
///     fn encode(&self) -> taktsim_model::Json {
///         taktsim_model::Json::object([])
///     }
/// }
///
/// impl ComponentParams for Sink {
///     const TYPE: &'static str = "Sink";
///     const EXAMPLE: &'static str = "{id: sink, type: Sink}";
///     fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
///         Some(Self {})
///     }
/// }
///
/// let err = Catalog::new().with::<Sink>()?.with::<Sink>().unwrap_err();
/// assert_eq!(err, CatalogError::Duplicate { name: "Sink".into() });
/// # Ok::<(), CatalogError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    /// The name is registered already.
    #[error("`{name}` is registered twice")]
    Duplicate {
        /// The name.
        name: String,
    },
    /// A component type name that is not an identifier
    /// (`[A-Za-z_][A-Za-z0-9_]*`).
    #[error("`{name}` is not a valid component type name; use letters, digits and `_`")]
    InvalidTypeName {
        /// The name.
        name: String,
    },
    /// An observable that the expression environment rejects.
    #[error("observable `{name}`: {error}")]
    Observable {
        /// The name.
        name: String,
        /// Why.
        error: crate::expr::EnvError,
    },
    /// A component type that reads a parameter whose name is reserved for
    /// the component entry itself ([`is_reserved_key`]).
    #[error(
        "component type `{type_name}` reads the parameter `{key}`, but `id`, `type`, \
         `description` and every key starting with `x-` belong to the component entry \
         itself; rename the parameter, e.g. `{key}` → `{type_name_lower}_{key_suffix}`",
        type_name_lower = type_name.to_lowercase(),
        key_suffix = key.trim_start_matches(RESERVED_PREFIX)
    )]
    ReservedParameter {
        /// The component type.
        type_name: String,
        /// The reserved key it reads.
        key: String,
    },
    /// A component type that can follow a calendar whose states do not end with
    /// `off` (ADR-0037 §1).
    #[error(
        "component type `{type_name}` can follow a calendar, so its states must end with `off`"
    )]
    NoOffState {
        /// The component type.
        type_name: String,
    },
}

/// The component types and observables a model may use.
///
/// The loader is given a catalog; this crate registers nothing. The
/// component package (M5) registers its types, and the statistics (M8)
/// declare the observables, the built-in functions of `observe` and
/// `experiment.precision` with their argument and result types.
///
/// ```
/// use taktsim_model::Catalog;
/// use taktsim_model::expr::{Arity, Dimension, Signature, Type};
///
/// let catalog = Catalog::new().with_observable(
///     "throughput",
///     Signature::new(Arity::Exactly(1), Type::Quantity(Dimension::Rate)).accepting(["Sink"]),
/// )?;
/// assert_eq!(catalog.observables().collect::<Vec<_>>(), ["throughput"]);
/// # Ok::<(), taktsim_model::CatalogError>(())
/// ```
#[derive(Default)]
pub struct Catalog {
    kinds: BTreeMap<&'static str, Box<dyn Kind>>,
    observables: BTreeMap<String, Signature>,
    /// The observables as an expression environment, built as they are
    /// added, so the loader never meets an environment error.
    env: TypeEnv,
    /// The check across the document, if the domain has one.
    check: Option<DocumentCheck>,
    /// The routing words the domain honours.
    routing: RoutingWords,
    /// Whether the domain honours `shifts` (ADR-0037 §1).
    shifts: bool,
    /// Whether the domain honours `materials` and `products` (ADR-0054 §1).
    materials: bool,
    /// Which of the lists that change every week the domain honours.
    weekly: Weekly,
}

/// The lists of what a line has to do and holds in one week, which a domain may honour.
#[derive(Debug, Clone, Copy, Default)]
struct Weekly {
    /// `orders` (ADR-0056 §1).
    orders: bool,
    /// `fill` (ADR-0076 §1).
    fill: bool,
    /// `recorded` (ADR-0077 §1).
    recorded: bool,
}

/// A check over a whole document that a catalog's domain supplies
/// ([`Catalog::with_check`]).
pub type DocumentCheck = Box<dyn Fn(&Document, &mut Findings) + Send + Sync>;

/// What a catalog's check reports: errors at a place and a field path, which
/// the loader returns with its own (ADR-0022 §2).
///
/// ```
/// use taktsim_model::{FieldPath, Findings, LoadErrorKind, Location, Place, Segment};
///
/// let mut findings = Findings::new();
/// assert!(findings.is_empty());
/// findings.error(
///     &Place::new(None, Location::new(2, 3)),
///     &FieldPath::from(vec![Segment::Key("flow".into())]),
///     LoadErrorKind::WarmUpRequired,
/// );
/// let errors = findings.finish().unwrap_err();
/// assert_eq!(errors.first().path().to_string(), "flow");
/// assert_eq!(errors.first().location(), Some(Location::new(2, 3)));
/// ```
#[derive(Debug, Default)]
pub struct Findings {
    errors: Vec<LoadError>,
}

impl Findings {
    /// No errors yet.
    ///
    /// ```
    /// assert!(taktsim_model::Findings::new().is_empty());
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self { errors: Vec::new() }
    }

    /// Records `kind` at `place` and `path`.
    ///
    /// ```
    /// use taktsim_model::{FieldPath, Findings, LoadErrorKind, Location, Place};
    ///
    /// let mut findings = Findings::new();
    /// let kind = LoadErrorKind::NotAllowed {
    ///     found: "a loop".into(),
    ///     allowed: "a directed acyclic graph".into(),
    ///     example: "[source, cut, sink]".into(),
    /// };
    /// findings.error(&Place::new(None, Location::new(1, 1)), &FieldPath::default(), kind);
    /// assert!(!findings.is_empty());
    /// ```
    pub fn error(&mut self, place: &Place, path: &FieldPath, kind: LoadErrorKind) {
        self.errors.push(LoadError::new(
            place.file().map(str::to_owned),
            Some(place.location()),
            path.clone(),
            kind,
        ));
    }

    /// Whether no error was recorded.
    ///
    /// ```
    /// assert!(taktsim_model::Findings::default().is_empty());
    /// ```
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    /// The errors, if any.
    ///
    /// # Errors
    ///
    /// Every recorded error, in the order recorded.
    ///
    /// ```
    /// assert!(taktsim_model::Findings::new().finish().is_ok());
    /// ```
    pub fn finish(self) -> Result<(), LoadErrors> {
        LoadErrors::from_vec(self.errors).map_or(Ok(()), Err)
    }

    pub(crate) fn into_errors(self) -> Vec<LoadError> {
        self.errors
    }
}

impl fmt::Debug for Catalog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Catalog")
            .field("types", &self.kinds.keys().collect::<Vec<_>>())
            .field("observables", &self.observables)
            .field("check", &self.check.is_some())
            .field("routing", &self.routing)
            .field("shifts", &self.shifts)
            .field("materials", &self.materials)
            .field("orders", &self.weekly.orders)
            .field("fill", &self.weekly.fill)
            .field("recorded", &self.weekly.recorded)
            .finish_non_exhaustive()
    }
}

impl Catalog {
    /// A catalog without component types or observables.
    ///
    /// ```
    /// assert_eq!(taktsim_model::Catalog::new().types().count(), 0);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the component type `P`.
    ///
    /// # Errors
    ///
    /// [`CatalogError::Duplicate`] if a type of that name is registered,
    /// [`CatalogError::InvalidTypeName`] if `P::TYPE` is not an identifier,
    /// [`CatalogError::ReservedParameter`] if `P` reads a parameter whose
    /// name is reserved for the entry itself ([`is_reserved_key`]). The
    /// check runs `P`'s reader on an empty entry, so it sees every key the
    /// reader asks for before it gives up; the loader checks again on every
    /// entry it reads.
    ///
    /// ```
    /// use taktsim_model::{Catalog, ComponentParams, Fields};
    ///
    /// #[derive(Debug)]
    /// struct Sink {}
    ///
    /// impl taktsim_model::Encode for Sink {
    ///     fn encode(&self) -> taktsim_model::Json {
    ///         taktsim_model::Json::object([])
    ///     }
    /// }
    ///
    /// impl ComponentParams for Sink {
    ///     const TYPE: &'static str = "Sink";
    ///     const EXAMPLE: &'static str = "{id: sink, type: Sink}";
    ///     fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
    ///         Some(Self {})
    ///     }
    /// }
    ///
    /// assert!(Catalog::new().with::<Sink>().is_ok());
    /// ```
    pub fn with<P: ComponentParams>(mut self) -> Result<Self, CatalogError> {
        let name = P::TYPE;
        let mut bytes = name.bytes();
        let valid = bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
            && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !valid {
            return Err(CatalogError::InvalidTypeName {
                name: name.to_owned(),
            });
        }
        if self.kinds.contains_key(name) {
            return Err(CatalogError::Duplicate {
                name: name.to_owned(),
            });
        }
        if let Some(key) = asked_keys::<P>().into_iter().find(|k| is_reserved_key(k)) {
            return Err(CatalogError::ReservedParameter {
                type_name: name.to_owned(),
                key: key.to_owned(),
            });
        }
        self.kinds.insert(name, Box::new(KindOf::<P>(PhantomData)));
        Ok(self)
    }

    /// Adds the observable `name`: a built-in function of component ids
    /// that `observe` and `experiment.precision` may name (ADR-0015).
    ///
    /// # Errors
    ///
    /// [`CatalogError::Duplicate`] if it is registered,
    /// [`CatalogError::Observable`] if the expression language rejects it
    /// (an invalid name, or a result type it does not know).
    ///
    /// ```
    /// use taktsim_model::Catalog;
    /// use taktsim_model::expr::{Arity, Dimension, Signature, Type};
    ///
    /// let wip = Signature::new(Arity::Exactly(1), Type::Number);
    /// assert!(Catalog::new().with_observable("wip", wip.clone()).is_ok());
    /// assert!(Catalog::new().with_observable("not a name", wip).is_err());
    /// ```
    pub fn with_observable(
        mut self,
        name: &str,
        signature: Signature,
    ) -> Result<Self, CatalogError> {
        if self.observables.contains_key(name) {
            return Err(CatalogError::Duplicate {
                name: name.to_owned(),
            });
        }
        self.env = self
            .env
            .with_function(name, signature.clone())
            .map_err(|error| CatalogError::Observable {
                name: name.to_owned(),
                error,
            })?;
        self.observables.insert(name.to_owned(), signature);
        Ok(self)
    }

    /// Notes that an observable was once called `old`: a model that still says so gets the
    /// error of an unknown function, which suggests `new`.
    ///
    /// ```
    /// use taktsim_model::expr::{Arity, Signature, Type};
    /// use taktsim_model::{Catalog, ComponentParams, Encode, Fields, Format, Json, Loader};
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
    /// let catalog = Catalog::new()
    ///     .with::<Station>()?
    ///     .with_observable("order_on_time", Signature::new(Arity::Exactly(0), Type::Number))?
    ///     .with_renamed_observable("on_time", "order_on_time");
    /// let yaml = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///             components: [{id: a, type: Station}, {id: b, type: Station}]\n\
    ///             flow: [[a, b]]\nobserve: [\"on_time()\"]\n";
    /// let errors = Loader::new(&catalog).load_str(yaml, Format::Yaml).unwrap_err();
    /// assert!(errors.to_string().contains("did you mean `order_on_time`?"), "{errors}");
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn with_renamed_observable(mut self, old: &str, new: &str) -> Self {
        self.env.rename_function(old, new);
        self
    }

    /// Adds what the domain checks across a whole document, e.g. the shape
    /// of the flow, so it fails at load time with a field path, and
    /// `validate` sees it (ADR-0022 §2). The loader runs it after its own
    /// checks, only when those found nothing, and before hashing. Setting a
    /// check again replaces the earlier one.
    ///
    /// ```
    /// use taktsim_model::{Catalog, ComponentParams, Encode, Fields, Findings, Format, Json, LoadErrorKind, Loader};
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
    /// let catalog = Catalog::new().with::<Station>()?.with_check(Box::new(|document, findings| {
    ///     // At most one edge in this domain.
    ///     for edge in document.flow().iter().skip(1) {
    ///         let kind = LoadErrorKind::NotAllowed {
    ///             found: "a second edge".into(),
    ///             allowed: "one edge".into(),
    ///             example: "[a, b]".into(),
    ///         };
    ///         findings.error(edge.from()[0].place(), edge.from()[0].path(), kind);
    ///     }
    /// }));
    /// let yaml = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    ///             components: [{id: a, type: Station}, {id: b, type: Station}, {id: c, type: Station}]\n\
    ///             flow: [[a, b, c]]\n";
    /// let errors = Loader::new(&catalog).load_str(yaml, Format::Yaml).unwrap_err();
    /// assert_eq!(errors.first().path().to_string(), "flow[0][1]");
    /// # Ok::<(), taktsim_model::CatalogError>(())
    /// ```
    #[must_use]
    pub fn with_check(mut self, check: DocumentCheck) -> Self {
        self.check = Some(check);
        self
    }

    /// Honours these routing words: `when`, `choose` and `split` on an edge, and
    /// `control.dispatch` (ADR-0023 §2). Setting them again replaces the earlier
    /// ones.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Format, Loader, RoutingWords, model_schema};
    ///
    /// let words = RoutingWords { when: true, ..RoutingWords::NONE };
    /// let schema = model_schema(&Catalog::new().with_routing(words));
    /// assert!(schema["$defs"]["FlowEntry"].to_string().contains("\"when\""));
    /// assert!(!schema["$defs"]["FlowEntry"].to_string().contains("\"choose\""));
    /// ```
    #[must_use]
    pub const fn with_routing(mut self, words: RoutingWords) -> Self {
        self.routing = words;
        self
    }

    /// The routing words it honours.
    ///
    /// ```
    /// assert!(!taktsim_model::Catalog::new().routing().split);
    /// ```
    #[must_use]
    pub const fn routing(&self) -> RoutingWords {
        self.routing
    }

    /// Honours the `shifts` section (ADR-0037 §1); elsewhere `shifts` is an unknown key
    /// and the model schema leaves it out.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Json, model_schema};
    ///
    /// let schema = model_schema(&Catalog::new().with_shifts());
    /// assert_ne!(schema["properties"]["shifts"], Json::Null);
    /// assert_eq!(model_schema(&Catalog::new())["properties"]["shifts"], Json::Null);
    /// ```
    #[must_use]
    pub const fn with_shifts(mut self) -> Self {
        self.shifts = true;
        self
    }

    /// Whether it honours `shifts`.
    ///
    /// ```
    /// assert!(!taktsim_model::Catalog::new().shifts());
    /// ```
    #[must_use]
    pub const fn shifts(&self) -> bool {
        self.shifts
    }

    /// Honours the `materials` and `products` sections (ADR-0054 §1); elsewhere both are
    /// unknown keys and the model schema leaves them out.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Json, model_schema};
    ///
    /// let schema = model_schema(&Catalog::new().with_materials());
    /// assert_ne!(schema["properties"]["products"], Json::Null);
    /// assert_eq!(model_schema(&Catalog::new())["properties"]["products"], Json::Null);
    /// ```
    #[must_use]
    pub const fn with_materials(mut self) -> Self {
        self.materials = true;
        self
    }

    /// Whether it honours `materials` and `products`.
    ///
    /// ```
    /// assert!(!taktsim_model::Catalog::new().materials());
    /// ```
    #[must_use]
    pub const fn materials(&self) -> bool {
        self.materials
    }

    /// Honours the `orders` section (ADR-0056 §1); elsewhere `orders` is an unknown key
    /// and the model schema leaves it out.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Json, model_schema};
    ///
    /// let schema = model_schema(&Catalog::new().with_orders());
    /// assert_ne!(schema["properties"]["orders"], Json::Null);
    /// assert_eq!(model_schema(&Catalog::new())["properties"]["orders"], Json::Null);
    /// ```
    #[must_use]
    pub const fn with_orders(mut self) -> Self {
        self.weekly.orders = true;
        self
    }

    /// Whether it honours `orders`.
    ///
    /// ```
    /// assert!(!taktsim_model::Catalog::new().orders());
    /// ```
    #[must_use]
    pub const fn orders(&self) -> bool {
        self.weekly.orders
    }

    /// Honours the `fill` section (ADR-0076 §1); elsewhere `fill` is an unknown key and the
    /// model schema leaves it out.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Json, model_schema};
    ///
    /// let schema = model_schema(&Catalog::new().with_fill());
    /// assert_ne!(schema["properties"]["fill"], Json::Null);
    /// assert_eq!(model_schema(&Catalog::new())["properties"]["fill"], Json::Null);
    /// ```
    #[must_use]
    pub const fn with_fill(mut self) -> Self {
        self.weekly.fill = true;
        self
    }

    /// Whether it honours `fill`.
    ///
    /// ```
    /// assert!(!taktsim_model::Catalog::new().fill());
    /// ```
    #[must_use]
    pub const fn fill(&self) -> bool {
        self.weekly.fill
    }

    /// Honours the `recorded` section (ADR-0077 §1); elsewhere `recorded` is an unknown key
    /// and the model schema leaves it out.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Json, model_schema};
    ///
    /// let schema = model_schema(&Catalog::new().with_recorded());
    /// assert_ne!(schema["properties"]["recorded"], Json::Null);
    /// assert_eq!(model_schema(&Catalog::new())["properties"]["recorded"], Json::Null);
    /// ```
    #[must_use]
    pub const fn with_recorded(mut self) -> Self {
        self.weekly.recorded = true;
        self
    }

    /// Whether it honours `recorded`.
    ///
    /// ```
    /// assert!(!taktsim_model::Catalog::new().recorded());
    /// ```
    #[must_use]
    pub const fn recorded(&self) -> bool {
        self.weekly.recorded
    }

    /// Runs the check of [`with_check`](Self::with_check), if there is one,
    /// on `document`. Also for a document loaded with another catalog.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Findings};
    ///
    /// let catalog = Catalog::new();
    /// fn check(catalog: &Catalog, document: &taktsim_model::Document) -> bool {
    ///     let mut findings = Findings::new();
    ///     catalog.check(document, &mut findings);
    ///     findings.is_empty()
    /// }
    /// # let _ = catalog;
    /// ```
    pub fn check(&self, document: &Document, findings: &mut Findings) {
        if let Some(check) = &self.check {
            check(document, findings);
        }
    }

    /// The registered component type names, in sorted order.
    ///
    /// ```
    /// assert!(taktsim_model::Catalog::new().types().next().is_none());
    /// ```
    pub fn types(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.kinds.keys().copied()
    }

    /// The registered observable names, in sorted order.
    ///
    /// ```
    /// assert!(taktsim_model::Catalog::new().observables().next().is_none());
    /// ```
    pub fn observables(&self) -> impl Iterator<Item = &str> {
        self.observables.keys().map(String::as_str)
    }

    /// The schema of an entry of each component type, in sorted order.
    pub(crate) fn entry_schemas(&self, schemas: &mut Schemas) -> Vec<Json> {
        self.kinds
            .values()
            .map(|kind| kind.schema(schemas))
            .collect()
    }

    /// The observables as an expression environment.
    pub(crate) const fn environment(&self) -> &TypeEnv {
        &self.env
    }

    fn kind(&self, name: &str) -> Option<(&'static str, &dyn Kind)> {
        self.kinds
            .get_key_value(name)
            .map(|(name, kind)| (*name, kind.as_ref()))
    }
}

/// One component of a model: its id, its type and its typed parameters.
///
/// ```
/// use taktsim_model::{Catalog, ComponentParams, Encode, Fields, Format, Json, Loader};
/// use taktsim_units::Count;
///
/// #[derive(Debug)]
/// struct Buffer {
///     capacity: Count,
/// }
///
/// impl Encode for Buffer {
///     fn encode(&self) -> Json {
///         Json::object([]).with("capacity", &self.capacity)
///     }
/// }
///
/// impl ComponentParams for Buffer {
///     const TYPE: &'static str = "Buffer";
///     const EXAMPLE: &'static str = "{id: buf1, type: Buffer, capacity: 20 parts}";
///     fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
///         Some(Self { capacity: fields.required("capacity")? })
///     }
/// }
///
/// let catalog = Catalog::new().with::<Buffer>()?;
/// let model = Loader::new(&catalog).load_str(
///     r#"
/// format: "1.0"
/// model: {name: line-a}
/// experiment: {type: terminating, horizon: 8h}
/// components:
///   - {id: a, type: Buffer, capacity: 5 parts}
///   - {id: b, type: Buffer, capacity: 20 parts}
/// flow: [[a, b]]
/// "#,
///     Format::Yaml,
/// )?;
/// let b = &model.document().components()[1];
/// assert_eq!((b.id(), b.type_name()), ("b", "Buffer"));
/// assert_eq!(b.params::<Buffer>().map(|p| p.capacity.get()), Some(20));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Component {
    id: String,
    type_name: &'static str,
    params: Arc<dyn Params>,
    place: Place,
    path: FieldPath,
    id_place: Place,
}

impl Component {
    /// The id.
    ///
    /// ```
    /// fn id(c: &taktsim_model::Component) -> &str {
    ///     c.id()
    /// }
    /// ```
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The component type, e.g. `Machine`.
    ///
    /// ```
    /// fn is_machine(c: &taktsim_model::Component) -> bool {
    ///     c.type_name() == "Machine"
    /// }
    /// ```
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        self.type_name
    }

    /// The parameters, if they are of type `P`.
    ///
    /// ```
    /// use taktsim_model::{Component, ComponentParams};
    ///
    /// fn params<P: ComponentParams>(c: &Component) -> Option<&P> {
    ///     c.params::<P>()
    /// }
    /// ```
    #[must_use]
    pub fn params<P: ComponentParams>(&self) -> Option<&P> {
        self.params.as_any().downcast_ref()
    }

    /// Where the entry starts.
    ///
    /// ```
    /// fn line(c: &taktsim_model::Component) -> usize {
    ///     c.place().location().line()
    /// }
    /// ```
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// The field path of the entry, e.g. `components[2]`, for an error a
    /// catalog's check reports ([`Findings`]).
    ///
    /// ```
    /// fn path(c: &taktsim_model::Component) -> String {
    ///     c.path().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn path(&self) -> &FieldPath {
        &self.path
    }

    /// Where the id is written, and its path.
    pub(crate) fn id_place(&self) -> (&Place, FieldPath) {
        (
            &self.id_place,
            self.path.child(crate::error::Segment::Key("id".to_owned())),
        )
    }

    /// The components its parameters name, such as an Inspection's `rework_to`; each
    /// reference has the path of the key that names it.
    ///
    /// ```
    /// fn names(c: &taktsim_model::Component) -> Vec<&str> {
    ///     c.references().into_iter().map(|r| r.id()).collect()
    /// }
    /// ```
    #[must_use]
    pub fn references(&self) -> Vec<&ComponentRef> {
        self.params.references()
    }

    /// The parameters in their normalized form, without `id` and `type`.
    ///
    /// ```
    /// use taktsim_model::{Component, Json};
    ///
    /// fn has(c: &Component, key: &str) -> bool {
    ///     c.params_json().as_object().is_some_and(|keys| keys.contains_key(key))
    /// }
    /// ```
    #[must_use]
    pub fn params_json(&self) -> Json {
        self.params.encode()
    }

    /// The normalized form: `{id, type, ...parameters}`.
    pub(crate) fn to_json(&self) -> Result<Json, LoadErrorKind> {
        let problem = |problem| LoadErrorKind::Normalize {
            type_name: self.type_name.to_owned(),
            problem,
        };
        let Json::Object(params) = self.params.encode() else {
            return Err(problem(crate::error::NormalizeProblem::NotAMapping));
        };
        let mut entry = Json::object([
            ("id", Json::from(self.id.as_str())),
            ("type", Json::from(self.type_name)),
        ]);
        for (key, value) in params {
            if is_reserved_key(&key) {
                return Err(problem(NormalizeProblem::ReservedKey(key)));
            }
            entry = entry.with(&key, &value);
        }
        Ok(entry)
    }
}

/// The keys a component type asks for when it reads an empty entry.
fn asked_keys<P: ComponentParams>() -> Vec<&'static str> {
    let start = Location::new(1, 1);
    let node = Node::new(Value::Map(Vec::new()), start, start);
    let mut cx = Decoder::new(None);
    let Some(mut fields) = cx.fields::<TypeName>(&node) else {
        return Vec::new();
    };
    let _ = P::decode(&mut fields);
    fields.asked().to_vec()
}

/// The `type` value of an entry.
struct TypeName(String);

impl Decode for TypeName {
    const EXPECTED: &'static str = "a component type such as `Machine`";
    const EXAMPLE: &'static str = "Machine";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        String::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        String::schema(schemas)
    }
}

/// An id read by `Fields::required`.
struct Id(String);

impl Decode for Id {
    const EXPECTED: &'static str = "a component id such as `weld-1`";
    const EXAMPLE: &'static str = "weld-1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        read_id(node, cx, "component id").map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<ComponentRef>()
    }
}

/// A component entry, for messages and the schema: entries are read with
/// a catalog ([`read_component`]), which a `Decode` type does not have.
pub(crate) struct ComponentEntry;

impl Decode for ComponentEntry {
    const EXPECTED: &'static str = "a component: a mapping with `id`, `type` and its parameters";
    const EXAMPLE: &'static str = "{id: cut, type: Machine, cycle_time: 42s}";
    const SCHEMA_NAME: Option<&'static str> = Some("Component");

    /// Not used: entries are read with [`read_component`].
    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        cx.wrong_type::<Self>(node);
        None
    }

    /// One of the catalog's entries; nothing if it registers no type.
    fn schema(schemas: &mut Schemas) -> Json {
        let entries = schemas.components().to_vec();
        if entries.is_empty() {
            return Json::object([
                (
                    "description",
                    Json::from(
                        "A component: `id`, `type` and the parameters of that type. \
                         No component type is registered in this catalog, so none is valid.",
                    ),
                ),
                ("not", Json::object([])),
            ]);
        }
        Json::object([
            (
                "description",
                Json::from("A component: `id`, `type` and the parameters of that type."),
            ),
            ("oneOf", Json::Array(entries)),
        ])
    }
}

/// Reads one component entry with the types of `catalog`.
pub(crate) fn read_component(
    node: &Node,
    cx: &mut Decoder,
    catalog: &Catalog,
) -> Option<Component> {
    let mut fields = cx.fields::<ComponentEntry>(node)?;
    let id = fields.required::<Id>("id");
    let type_name = fields.required::<TypeName>("type");
    let Some(TypeName(type_name)) = type_name else {
        fields.ignore_rest();
        return None;
    };
    let Some((type_name, kind)) = catalog.kind(&type_name) else {
        let at = fields
            .entry("type")
            .map_or(node.start(), |e| e.value().start());
        let registered: Vec<&str> = catalog.types().collect();
        let error = LoadErrorKind::UnknownValue {
            what: "component type",
            suggestion: crate::error::suggest(&type_name, registered.iter().copied()),
            found: type_name,
            allowed: registered.iter().map(|&t| t.to_owned()).collect(),
        };
        fields
            .decoder()
            .within(crate::error::Segment::Key("type".to_owned()), |cx| {
                cx.error(at, error);
            });
        fields.ignore_rest();
        return None;
    };
    let before = fields.decoder().error_count();
    let params = kind.decode(&mut fields);
    // The catalog refused types that ask for a reserved key on an empty
    // entry; one that asks only after other keys is caught here. The loader
    // itself asked for `id` and `type`.
    let reserved = fields
        .asked()
        .iter()
        .find(|&&k| !matches!(k, "id" | "type") && is_reserved_key(k))
        .copied();
    if let Some(key) = reserved {
        let kind = LoadErrorKind::Normalize {
            type_name: type_name.to_owned(),
            problem: NormalizeProblem::ReservedKey(key.to_owned()),
        };
        fields.decoder().error(node.start(), kind);
    }
    if params.is_none() && fields.decoder().error_count() == before {
        // A component type must record why it rejects its parameters.
        let found = node.found().to_string();
        let example = kind.example();
        let cx = fields.decoder();
        cx.not_allowed(
            node,
            found,
            format!("the parameters of {type_name}"),
            example,
        );
    }
    let id_at = fields
        .entry("id")
        .map_or(node.start(), |e| e.value().start());
    fields.finish();
    let file = cx.file().map(str::to_owned);
    Some(Component {
        id: id?.0,
        type_name,
        params: params?,
        place: Place::new(file.clone(), node.start()),
        path: cx.path().clone(),
        id_place: Place::new(file, id_at),
    })
}
