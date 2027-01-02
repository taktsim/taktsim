//! The loader: text → typed, checked, normalized model with its hash
//! (ADR-0002's pipeline; ADR-0020).
//!
//! 1. Parse the YAML subset or JSON into a tree with locations.
//! 2. Decode the model file strictly (unknown keys rejected, every error
//!    with its field path and location), reading component parameters with
//!    the catalog's component types.
//! 3. Resolve `include:`: read, hash and decode each file.
//! 4. Check what spans the document: ids unique, every reference names a
//!    component, the flow graph, the observables.
//! 5. Normalize, canonicalize (RFC 8785) and hash (SHA-256): the whole
//!    model for the model hash, its system sections for the system hash.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use taktsim_units::SimDuration;

use crate::component::{Catalog, Component, Findings};
use crate::decode::{Decode, Decoder, Fields, Schemas};
use crate::document::{
    Control, Document, Edge, MainFile, Observable, Parts, Precision, RawExpr, WARM_UP_OBSERVATIONS,
    WarmUp, read_main, read_parts,
};
use crate::error::{
    FieldPath, LoadError, LoadErrorKind, LoadErrors, Location, Place, Segment, suggest,
};
use crate::expr::{Expected, ExprKind, TypeEnv, check, parse as parse_expr};
use crate::hash::{ModelHash, SYSTEM_SECTIONS, SystemHash};
use crate::include::{DirResolver, Included, Resolver};
use crate::jcs::canonicalize;
use crate::json::Json;
use crate::overrides::{Applied, Override, Pending};
use crate::repair::{Edit, Outcome, Subject, Trial, repair};
use crate::syntax::{self, Format, Node};

/// The longest condition on an edge in bytes (ADR-0023 §1), so its note always
/// fits a record.
const MAX_CONDITION: usize = 4096;

/// A model that loaded: its typed document, canonical form and hashes.
///
/// ```
/// use taktsim_model::{Catalog, ComponentParams, Encode, Fields, Format, Json, Loader};
///
/// #[derive(Debug)]
/// struct Station {}
///
/// impl Encode for Station {
///     fn encode(&self) -> Json {
///         Json::object([])
///     }
/// }
///
/// impl ComponentParams for Station {
///     const TYPE: &'static str = "Station";
///     const EXAMPLE: &'static str = "{id: a, type: Station}";
///     fn decode(_: &mut Fields<'_, '_>) -> Option<Self> {
///         Some(Self {})
///     }
/// }
///
/// let catalog = Catalog::new().with::<Station>()?;
/// let yaml = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 0.5h}\n\
///             components: [{id: a, type: Station}, {id: b, type: Station}]\nflow: [[a, b]]\n";
/// let json = r#"{"flow": [{"from": "a", "to": ["b"]}], "format": "1.0",
///     "experiment": {"horizon": "30min", "type": "terminating"}, "model": {"name": "m"},
///     "components": [{"type": "Station", "id": "a"}, {"id": "b", "type": "Station"}]}"#;
/// let loader = Loader::new(&catalog);
/// let a = loader.load_str(yaml, Format::Yaml)?;
/// let b = loader.load_str(json, Format::Json)?;
/// assert_eq!(a.hash(), b.hash());
/// assert_eq!(a.system_hash(), b.system_hash());
/// assert!(a.canonical_json().starts_with(r#"{"components":[{"id":"a","type":"Station"}"#));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Model {
    document: Document,
    canonical: String,
    hash: ModelHash,
    system_hash: SystemHash,
    includes: Vec<Included>,
}

impl Model {
    /// The typed document.
    ///
    /// ```
    /// fn name(model: &taktsim_model::Model) -> &str {
    ///     model.document().model().name()
    /// }
    /// ```
    #[must_use]
    pub const fn document(&self) -> &Document {
        &self.document
    }

    /// The model hash: SHA-256 of [`canonical_json`](Self::canonical_json),
    /// the whole model. It identifies everything a run needs to be redone
    /// exactly (spec §4, §8).
    ///
    /// ```
    /// fn hash(model: &taktsim_model::Model) -> String {
    ///     model.hash().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn hash(&self) -> ModelHash {
        self.hash
    }

    /// The system hash: SHA-256 of the canonical JSON of only the
    /// [`SYSTEM_SECTIONS`](crate::SYSTEM_SECTIONS) (`format`, `components`,
    /// `flow`, and `control` if present). It identifies the system, and stays
    /// the same when the model's name, seed, time unit, experiment or
    /// observables change (ADR-0020 §8, ADR-0023 §2).
    ///
    /// ```
    /// fn same_system(a: &taktsim_model::Model, b: &taktsim_model::Model) -> bool {
    ///     a.system_hash() == b.system_hash()
    /// }
    /// ```
    #[must_use]
    pub const fn system_hash(&self) -> SystemHash {
        self.system_hash
    }

    /// The normalized model as canonical JSON (RFC 8785): includes
    /// resolved, shorthands expanded, quantities in canonical text, absent
    /// and empty optional sections left out. It is itself a valid model
    /// file with the same hash.
    ///
    /// ```
    /// fn size(model: &taktsim_model::Model) -> usize {
    ///     model.canonical_json().len()
    /// }
    /// ```
    #[must_use]
    pub fn canonical_json(&self) -> &str {
        &self.canonical
    }

    /// The normalized form as a value: [`canonical_json`](Self::canonical_json) read
    /// back. It is itself a valid model with the same hash (ADR-0020 §7).
    ///
    /// ```
    /// fn name(model: &taktsim_model::Model) -> Option<String> {
    ///     model.normalized_json()["model"]["name"].as_str().map(str::to_owned)
    /// }
    /// ```
    #[must_use]
    pub fn normalized_json(&self) -> Json {
        // The canonical text is JSON this crate wrote; it always reads back.
        syntax::parse(&self.canonical, Format::Json).map_or(Json::Null, |node| node.to_json())
    }

    /// A new version of this model with another horizon (ADR-0022 §2): the
    /// document re-normalized and hashed again. Its system hash stays the
    /// same and its model hash changes (ADR-0020 §8), so a run with another
    /// horizon is described by a model that says so. This model is not
    /// changed (principle 5).
    ///
    /// # Errors
    ///
    /// [`LoadErrorKind::NotAllowed`] at `experiment.horizon` for a horizon of
    /// zero, the rule the loader applies to a written one;
    /// [`LoadErrorKind::StartOutOfRange`] for a horizon that ends after the last
    /// instant a timestamp holds, counted from `experiment.start`.
    ///
    /// ```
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
    /// let catalog = Catalog::new().with::<Station>()?;
    /// let model = Loader::new(&catalog).load_str(
    ///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h}\n\
    ///      components: [{id: a, type: Station}, {id: b, type: Station}]\nflow: [[a, b]]\n",
    ///     Format::Yaml,
    /// )?;
    /// let shorter = model.with_horizon("1h".parse()?)?;
    /// assert_eq!(shorter.document().experiment().horizon().to_string(), "1h");
    /// assert_eq!(model.document().experiment().horizon().to_string(), "8h");
    /// assert_eq!(shorter.system_hash(), model.system_hash());
    /// assert_ne!(shorter.hash(), model.hash());
    /// assert!(model.with_horizon("0s".parse()?).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_horizon(&self, horizon: SimDuration) -> Result<Self, LoadErrors> {
        let path = FieldPath::from(vec![
            Segment::Key("experiment".to_owned()),
            Segment::Key("horizon".to_owned()),
        ]);
        let refused = |allowed: String, example: String| {
            let kind = LoadErrorKind::NotAllowed {
                found: horizon.to_string(),
                allowed,
                example,
            };
            Err(LoadErrors::single(LoadError::new(
                None,
                None,
                path.clone(),
                kind,
            )))
        };
        if horizon == SimDuration::ZERO {
            return refused("a duration longer than 0s".to_owned(), "8h".to_owned());
        }
        // The rules between the horizon and the warm-up hold for another horizon too
        // (ADR-0026 §2); the flag that asked for it is what to change.
        match self.document.experiment.warm_up() {
            Some(WarmUp::Fixed(length)) if horizon <= length => {
                let longer = SimDuration::from_nanos(length.as_nanos().saturating_mul(2));
                return refused(
                    format!("a horizon longer than the warm-up, {length}"),
                    longer.to_string(),
                );
            }
            Some(WarmUp::Mser5) if horizon.as_nanos() < WARM_UP_OBSERVATIONS => {
                return refused(
                    format!(
                        "a horizon of at least {}, since MSER-5 reads {WARM_UP_OBSERVATIONS} \
                         observations of it",
                        SimDuration::from_nanos(WARM_UP_OBSERVATIONS)
                    ),
                    "8h".to_owned(),
                );
            }
            Some(WarmUp::Fixed(_) | WarmUp::Mser5) | None => {}
        }
        // A run from the start over the new horizon must end at an instant a
        // timestamp holds, as for a written horizon (ADR-0036 §1).
        if let Some(start) = self.document.experiment.start()
            && start.end_after(horizon).is_none()
        {
            let kind = LoadErrorKind::StartOutOfRange {
                found: start.to_string(),
                horizon: horizon.to_string(),
            };
            return Err(LoadErrors::single(LoadError::new(None, None, path, kind)));
        }
        let mut document = self.document.clone();
        document.experiment.set_horizon(horizon);
        Self::normalized(document, self.includes.clone()).map_err(LoadErrors::single)
    }

    /// Normalizes, canonicalizes and hashes a checked document: the whole
    /// normalized form for the model hash, and the object of only its system
    /// sections for the system hash.
    fn normalized(document: Document, includes: Vec<Included>) -> Result<Self, LoadError> {
        let json = document.to_json().map_err(|(component, kind)| {
            let place = component.place();
            LoadError::new(
                place.file().map(str::to_owned),
                Some(place.location()),
                component.path().clone(),
                kind,
            )
        })?;
        let canonical = canonical_text(&json)?;
        let system = Json::object(
            SYSTEM_SECTIONS
                .into_iter()
                .filter(|key| json[*key] != Json::Null)
                .map(|key| (key, json[key].clone())),
        );
        let system_canonical = canonical_text(&system)?;
        Ok(Self {
            hash: ModelHash::of(canonical.as_bytes()),
            system_hash: SystemHash::of(system_canonical.as_bytes()),
            canonical,
            document,
            includes,
        })
    }

    /// The included files with the SHA-256 of their content, in `include:`
    /// order: the provenance of a model loaded from several files.
    ///
    /// ```
    /// fn files(model: &taktsim_model::Model) -> Vec<&str> {
    ///     model.includes().iter().map(|i| i.path()).collect()
    /// }
    /// ```
    #[must_use]
    pub fn includes(&self) -> &[Included] {
        &self.includes
    }
}

/// What reading a model file gave, from [`Loader::read_file`].
///
/// ```
/// fn is_made_of(read: &taktsim_model::ReadModel) -> usize {
///     read.files.len()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct ReadModel {
    /// The model, or every problem found.
    pub model: Result<Model, LoadErrors>,
    /// The files it is made of, once each: the model file, then each include and the CSV
    /// file of its orders, as far as the reading got. A file that could not be read is
    /// listed too, since the model may load once it is there; one that an error kept from
    /// being reached is not, since that error has to be repaired first.
    ///
    /// While none of them changes, a model that loaded loads the same, and one that did
    /// not has the same errors at the same places. Only the fix or the example that an
    /// error suggests may also depend on a file that is not listed.
    pub files: Vec<PathBuf>,
}

/// Loads models with the component types and observables of a catalog.
///
/// ```
/// use taktsim_model::{Catalog, Format, LoadErrorKind, Loader};
///
/// let catalog = Catalog::new();
/// let errors = Loader::new(&catalog)
///     .load_str("format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: steady_state, horizon: 8h}\n", Format::Yaml)
///     .unwrap_err();
/// let error = errors.iter().find(|e| e.kind() == &LoadErrorKind::WarmUpRequired).ok_or("refused")?;
/// assert_eq!(error.path().to_string(), "experiment.warm_up");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy)]
pub struct Loader<'a> {
    catalog: &'a Catalog,
    resolver: Option<&'a dyn Resolver>,
    overrides: &'a [Override],
}

impl std::fmt::Debug for Loader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loader")
            .field("catalog", self.catalog)
            .field("resolver", &self.resolver.is_some())
            .field("overrides", &self.overrides.len())
            .finish()
    }
}

/// A file being loaded: its name for errors, and its text for locating
/// errors inside expressions.
struct Source {
    name: Option<String>,
    text: String,
    /// The hash of an included file's bytes.
    sha256: Option<String>,
    /// Whether it is the CSV file of the orders.
    orders: bool,
}

impl<'a> Loader<'a> {
    /// A loader for models made of `catalog`'s component types.
    ///
    /// ```
    /// let catalog = taktsim_model::Catalog::new();
    /// let loader = taktsim_model::Loader::new(&catalog);
    /// ```
    #[must_use]
    pub const fn new(catalog: &'a Catalog) -> Self {
        Self {
            catalog,
            resolver: None,
            overrides: &[],
        }
    }

    /// Reads included files with `resolver`, also for models given as
    /// text. Without one, [`load_file`](Self::load_file) reads them from
    /// the model's directory and [`load_str`](Self::load_str) rejects
    /// `include:`.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    ///
    /// let catalog = taktsim_model::Catalog::new();
    /// let files: BTreeMap<String, String> = BTreeMap::new();
    /// let loader = taktsim_model::Loader::new(&catalog).with_resolver(&files);
    /// ```
    #[must_use]
    pub const fn with_resolver(mut self, resolver: &'a dyn Resolver) -> Self {
        self.resolver = Some(resolver);
        self
    }

    /// Applies `overrides` (`--set`, ADR-0038 §7) to each file's parsed tree before
    /// that file is decoded: `model.*` and `experiment.*` to the model file, and
    /// `components.<id>.*` to the file whose `components` list holds that id (ignoring
    /// case), the model file first, then each include as it is read. The model that
    /// loads is a new version with its own hashes, the same as the same edit in the
    /// file; an include's own hash, of its bytes, does not change. A value the rules
    /// refuse is the usual `model.*` error at the usual path, with the override,
    /// `--set[i]`, as its file.
    ///
    /// ```
    /// use taktsim_model::{Catalog, ComponentParams, Encode, Fields, Format, Json, Loader, parse_overrides};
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
    /// let sets = parse_overrides(&["experiment.horizon=2h"])?;
    /// let set = Loader::new(&catalog).with_overrides(&sets).load_str(&text("1h"), Format::Yaml)?;
    /// let edited = Loader::new(&catalog).load_str(&text("2h"), Format::Yaml)?;
    /// assert_eq!(set.hash(), edited.hash());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn with_overrides(mut self, overrides: &'a [Override]) -> Self {
        self.overrides = overrides;
        self
    }

    /// Loads a model from `text`.
    ///
    /// # Errors
    ///
    /// Every problem found, in reading order.
    ///
    /// ```
    /// use taktsim_model::{Catalog, Format, Loader};
    ///
    /// let errors = Loader::new(&Catalog::new()).load_str("{}", Format::Json).unwrap_err();
    /// let paths: Vec<String> = errors.iter().map(|e| e.path().to_string()).collect();
    /// assert_eq!(paths, ["format", "model", "experiment", "components", "flow"]);
    /// ```
    pub fn load_str(&self, text: &str, format: Format) -> Result<Model, LoadErrors> {
        let source = Source {
            name: None,
            text: text.to_owned(),
            sha256: None,
            orders: false,
        };
        self.load(source, format, self.resolver, None).0
    }

    /// Loads the model file at `path`; its format is chosen by its
    /// extension, and included files are read from its directory unless a
    /// resolver is set.
    ///
    /// # Errors
    ///
    /// Every problem found, in reading order; [`LoadErrorKind::Io`] if a
    /// file cannot be read.
    ///
    /// ```
    /// use std::path::Path;
    /// use taktsim_model::{Catalog, LoadErrorKind, Loader};
    ///
    /// let errors = Loader::new(&Catalog::new()).load_file(Path::new("missing.yaml")).unwrap_err();
    /// assert!(errors.first().kind().is_io());
    /// assert_eq!(errors.first().file(), Some("missing.yaml"));
    /// ```
    pub fn load_file(&self, path: &Path) -> Result<Model, LoadErrors> {
        self.read_file(path).model
    }

    /// Loads the model file at `path` as [`load_file`](Self::load_file) does, and
    /// says which files that took, whether the model loaded or not. The files are named
    /// below the directory of `path`, also with a resolver that reads them elsewhere.
    ///
    /// ```
    /// use std::path::Path;
    /// use taktsim_model::{Catalog, Loader};
    ///
    /// let read = Loader::new(&Catalog::new()).read_file(Path::new("missing.yaml"));
    /// assert!(read.model.is_err());
    /// // Loading again can only go another way once this file changes.
    /// assert_eq!(read.files, [Path::new("missing.yaml")]);
    /// ```
    #[must_use]
    pub fn read_file(&self, path: &Path) -> ReadModel {
        let name = path.display().to_string();
        let dir = path.parent().unwrap_or_else(|| Path::new(""));
        let refused = |kind| ReadModel {
            model: Err(LoadErrors::single(LoadError::new(
                Some(name.clone()),
                None,
                FieldPath::default(),
                kind,
            ))),
            files: vec![path.to_owned()],
        };
        let Some(format) = Format::from_path(path) else {
            return refused(LoadErrorKind::NotAllowed {
                found: name.clone(),
                allowed: "a file ending in .yaml, .yml or .json".to_owned(),
                example: "line-a.yaml".to_owned(),
            });
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => return refused(LoadErrorKind::Io { error: e.kind() }),
        };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) => {
                return refused(LoadErrorKind::NotUtf8 {
                    offset: e.utf8_error().valid_up_to(),
                });
            }
        };
        let own = DirResolver::new(dir);
        let resolver = self.resolver.unwrap_or(&own);
        let own_name = path.file_name().and_then(|n| n.to_str());
        let source = Source {
            name: Some(name.clone()),
            text,
            sha256: None,
            orders: false,
        };
        let (model, named) = self.load(source, format, Some(resolver), own_name);
        let mut files = vec![path.to_owned()];
        for name in named {
            let file = crate::include::under(dir, &name);
            if !files.contains(&file) {
                files.push(file);
            }
        }
        ReadModel { model, files }
    }

    /// The model, and the names of the files it asked for beside its own, in the order
    /// it did, those it could not read among them.
    fn load(
        &self,
        main: Source,
        format: Format,
        resolver: Option<&dyn Resolver>,
        own_name: Option<&str>,
    ) -> (Result<Model, LoadErrors>, Vec<String>) {
        let attempt = self.attempt(main, format, resolver, own_name, self.overrides, None);
        let Attempt {
            result,
            mut errors,
            sources,
            applied,
            ..
        } = attempt;
        if !errors.is_empty() {
            self.repair(&mut errors, &sources, format, resolver, own_name);
        }
        // An error at or below a value an override put there is the override's: its
        // file is the flag, and its location is inside the value (ADR-0038 §7).
        for error in &mut errors {
            if error.override_index().is_some() {
                continue;
            }
            let by = applied.iter().find(|applied| {
                applied.file.as_deref() == error.file()
                    && error.path().segments().starts_with(applied.path.segments())
            });
            if let Some(applied) = by {
                error.set_file(format!("--set[{}]", applied.index));
            }
        }
        // Reading order: by file (the model, then its includes), then by
        // location; errors without one first. The sort is stable, so ties
        // keep the order they were found in.
        let file_index = |e: &LoadError| {
            sources
                .iter()
                .position(|s| s.name.as_deref() == e.file())
                .unwrap_or(usize::MAX)
        };
        errors.sort_by_key(|e| (file_index(e), e.sort_key()));
        let model = match (result, LoadErrors::from_vec(errors)) {
            (Some(model), None) => Ok(model),
            (_, Some(errors)) => Err(errors),
            (None, None) => Err(LoadErrors::single(empty())),
        };
        let named = sources.into_iter().skip(1).filter_map(|s| s.name);
        (model, named.collect())
    }

    /// Loads once: `given` holds the files as read before, and what to change in them.
    fn attempt(
        &self,
        main: Source,
        format: Format,
        resolver: Option<&dyn Resolver>,
        own_name: Option<&str>,
        overrides: &[Override],
        given: Option<Given<'_>>,
    ) -> Attempt {
        let mut run = Run {
            catalog: self.catalog,
            sources: vec![],
            errors: vec![],
            pending: Pending::new(overrides),
            given,
            seen: vec![],
            stage: 0,
        };
        let result = run.load(main, format, resolver, own_name);
        Attempt {
            result,
            errors: run.errors,
            applied: run.pending.applied,
            sources: run.sources,
            seen: run.seen,
            stage: run.stage,
        }
    }

    /// Gives each error an example or a fix that works in this model (ADR-0052 §3), by
    /// loading the files as read again with it written in.
    fn repair(
        &self,
        errors: &mut [LoadError],
        sources: &[Source],
        format: Format,
        resolver: Option<&dyn Resolver>,
        own_name: Option<&str>,
    ) {
        let files: Vec<ReadFile> = sources
            .iter()
            .map(|source| ReadFile {
                name: source.name.clone(),
                sha256: source.sha256.clone(),
                tree: if source.orders {
                    crate::orders::csv_tree(&source.text)
                } else {
                    syntax::recover(&source.text)
                },
            })
            .collect();
        let again = |overrides: &[Override], edits: Option<(usize, &[Edit])>| {
            let main = Source {
                name: files.first().and_then(|f| f.name.clone()),
                text: String::new(),
                sha256: None,
                orders: false,
            };
            let given = Given {
                files: &files,
                edits,
            };
            self.attempt(main, format, resolver, own_name, overrides, Some(given))
        };
        // Each file as the overrides leave it: what an edit changes.
        let seen = again(self.overrides, None).seen;
        let trees: Vec<(Option<String>, Option<Node>)> = files
            .iter()
            .map(|file| {
                let tree = seen.iter().find(|(name, _)| *name == file.name);
                (file.name.clone(), tree.map(|(_, tree)| tree.clone()))
            })
            .collect();
        let load = |trial: Trial<'_>| {
            let attempt = match trial {
                Trial::Baseline => again(self.overrides, None),
                Trial::Edits(file, edits) => again(self.overrides, Some((file, edits))),
                Trial::Overrides(overrides) => again(overrides, None),
            };
            Outcome {
                errors: attempt.errors,
                stage: attempt.stage,
                applied: attempt.applied,
            }
        };
        repair(
            errors,
            &Subject {
                files: &trees,
                types: self.catalog.types().collect(),
                overrides: self.overrides,
                load: &load,
            },
        );
    }
}

/// What one load gave.
struct Attempt {
    result: Option<Model>,
    /// As found: in no order, each at its real file.
    errors: Vec<LoadError>,
    applied: Vec<Applied>,
    sources: Vec<Source>,
    seen: Vec<(Option<String>, Node)>,
    stage: u8,
}

/// A file of a model that did not load, as read.
struct ReadFile {
    name: Option<String>,
    sha256: Option<String>,
    /// Its tree with syntax errors passed over; `None` if it has none.
    tree: Option<Node>,
}

/// The files of a load to try again.
#[derive(Clone, Copy)]
struct Given<'g> {
    files: &'g [ReadFile],
    /// Changes to the file at this position.
    edits: Option<(usize, &'g [Edit])>,
}

/// The file at `path` if it was read before, and its position; an example may name another.
fn given_file<'g>(given: Option<Given<'g>>, path: &str) -> Option<(usize, &'g ReadFile)> {
    let files = given?.files.iter().enumerate().skip(1);
    let mut named = files.filter(|(_, file)| file.name.as_deref() == Some(path));
    named.next()
}

/// The lists of the model file and its includes, joined.
struct Merged {
    components: Vec<Component>,
    flow: Vec<Edge>,
    /// Where each edge was written (see `Parts::flow_places`).
    flow_places: Vec<crate::document::EdgePlaces>,
    observe: Vec<RawExpr>,
}

/// The state of one load.
struct Run<'a> {
    catalog: &'a Catalog,
    sources: Vec<Source>,
    errors: Vec<LoadError>,
    pending: Pending<'a>,
    /// Set when a load that failed is tried again.
    given: Option<Given<'a>>,
    /// Each file given, after the overrides and before any change.
    seen: Vec<(Option<String>, Node)>,
    /// How far the load came: 1 the model file is read, 2 every include, 3 the sections
    /// are joined, 4 what spans them holds, so the domain's checks ran.
    stage: u8,
}

impl Run<'_> {
    fn error(&mut self, place: &Place, path: FieldPath, kind: LoadErrorKind) {
        self.errors.push(LoadError::new(
            place.file().map(str::to_owned),
            Some(place.location()),
            path,
            kind,
        ));
    }

    /// Parses the text of source `index`, recording syntax errors.
    fn parse(&mut self, index: usize, format: Format) -> Option<Node> {
        let source = &self.sources[index];
        match syntax::parse(&source.text, format) {
            Ok(node) => Some(node),
            Err(errors) => {
                let name = source.name.clone();
                self.errors.extend(
                    errors
                        .into_iter()
                        .map(|e| LoadError::new(name.clone(), e.location, e.path, e.kind)),
                );
                None
            }
        }
    }

    fn load(
        &mut self,
        main: Source,
        format: Format,
        resolver: Option<&dyn Resolver>,
        own_name: Option<&str>,
    ) -> Option<Model> {
        let name = main.name.clone();
        self.sources.push(main);
        let mut root = match self.given {
            Some(given) => given.files.first()?.tree.clone()?,
            None => self.parse(0, format)?,
        };
        let found = self.pending.apply(&mut root, name.as_deref(), true);
        self.errors.extend(found);
        self.change(&mut root, name.as_deref(), 0);
        let mut cx = Decoder::new(name);
        let main = read_main(&root, &mut cx, self.catalog);
        self.errors.extend(cx.into_errors());
        let main = main?;
        self.stage = 1;

        // If `include:` could not be read, the checks across files would
        // report what its files may hold as missing.
        let specs = main.includes.as_ref()?;
        let (mut parts, included) = self.include_all(specs, resolver, own_name)?;
        self.stage = 2;
        let MainFile {
            model,
            experiment,
            control,
            shifts,
            materials,
            orders,
            exceptions,
            fill,
            recorded,
            parts: own,
            start,
            ..
        } = main;
        parts.push(own);
        let main_place = Place::new(self.sources[0].name.clone(), start);
        // The list's file is read last, so its errors come after those of the includes.
        let orders = orders.and_then(|orders| match orders {
            crate::orders::Orders::File(file) => self.order_file(&file, resolver),
            crate::orders::Orders::List(list) => Some(list),
        });
        let Merged {
            components,
            mut flow,
            flow_places,
            observe,
        } = self.merge(parts, &main_place)?;
        self.stage = 3;

        let control = control.unwrap_or_default();
        let shifts = shifts.unwrap_or_default();
        let exceptions = exceptions.unwrap_or_default();
        let fill = fill.unwrap_or_default();
        let recorded = recorded.unwrap_or_default();
        self.check_ids(&components);
        self.check_references(
            &components,
            &flow,
            &control,
            &shifts,
            (&exceptions, &fill, &recorded),
        );
        let (materials, products) = materials.unwrap_or_default();
        for (place, path, kind) in crate::materials::check(&materials, &products) {
            self.error(&place, path, kind);
        }
        self.check_flow(&flow, &flow_places);
        self.parse_conditions(&mut flow);
        let env = self.environment(&components);
        let observe = self.observables(&observe, &env, Expected::Any);
        let (model, experiment) = (model?, experiment?);
        let precision = self.precision(&experiment, &env)?;
        let observe = observe?;
        let experiment = experiment.finish(precision);
        let ids: Vec<&str> = materials
            .iter()
            .map(crate::materials::Material::id)
            .chain(products.iter().map(crate::materials::Product::id))
            .collect();
        let orders = orders?;
        for (place, path, kind) in crate::orders::check(&orders, &experiment, &main_place, &ids) {
            self.error(&place, path, kind);
        }
        for (place, path, kind) in crate::recorded::check(&recorded, &experiment) {
            self.error(&place, path, kind);
        }
        if !self.errors.is_empty() {
            return None;
        }
        let document = Document {
            model,
            experiment,
            components,
            flow,
            observe,
            control,
            shifts,
            materials,
            products,
            orders,
            exceptions,
            fill,
            recorded,
        };
        self.finish(document, included, &main_place)
    }

    /// Runs what the domain checks across the document (ADR-0022 §2), then
    /// normalizes and hashes it.
    fn finish(
        &mut self,
        document: Document,
        included: Vec<Included>,
        main_place: &Place,
    ) -> Option<Model> {
        self.stage = 4;
        let mut findings = Findings::new();
        self.catalog.check(&document, &mut findings);
        if !findings.is_empty() {
            self.errors.extend(findings.into_errors());
            return None;
        }
        let not_drawn = self.pending.stops_not_drawn(document.recorded());
        if !not_drawn.is_empty() {
            self.errors.extend(not_drawn);
            return None;
        }
        match Model::normalized(document, included) {
            Ok(model) => Some(model),
            Err(error) => {
                // A number with no canonical form has no place of its own:
                // report it at the model file.
                let error = if error.location().is_none() {
                    LoadError::new(
                        main_place.file().map(str::to_owned),
                        Some(main_place.location()),
                        error.path().clone(),
                        error.kind().clone(),
                    )
                } else {
                    error
                };
                self.errors.push(error);
                None
            }
        }
    }

    /// Reads every included file, in order; `None` if one could not be.
    fn include_all(
        &mut self,
        specs: &[crate::include::IncludeSpec],
        resolver: Option<&dyn Resolver>,
        own_name: Option<&str>,
    ) -> Option<(Vec<Parts>, Vec<Included>)> {
        let mut parts = Vec::new();
        let mut included = Vec::new();
        for spec in specs {
            if resolver.is_none() {
                self.error(
                    &spec.place,
                    spec.field.clone(),
                    LoadErrorKind::IncludeUnavailable,
                );
                continue;
            }
            // Ignoring case, like the list's own duplicate check: tier-1
            // targets include case-insensitive file systems.
            if own_name.is_some_and(|name| name.eq_ignore_ascii_case(&spec.path)) {
                let kind = LoadErrorKind::IncludeSelf {
                    path: spec.path.clone(),
                };
                self.error(&spec.place, spec.field.clone(), kind);
                continue;
            }
            let Some(resolver) = resolver else { continue };
            if let Some((fragment, sha256)) = self.include(spec, resolver) {
                parts.push(fragment);
                included.push(Included::new(spec.path.clone(), sha256));
            }
        }
        // If a file could not be included, the checks across files would
        // report what it may have held as missing.
        if included.len() == specs.len() {
            let unknown = self.pending.unknown();
            self.errors.extend(unknown);
        }
        if included.len() != specs.len() {
            return None;
        }
        Some((parts, included))
    }

    /// Reads, hashes and decodes one included file.
    fn include(
        &mut self,
        spec: &crate::include::IncludeSpec,
        resolver: &dyn Resolver,
    ) -> Option<(Parts, String)> {
        let name = Some(spec.path.clone());
        let index = self.add_source(&spec.path, false);
        if let Some((at, file)) = given_file(self.given, &spec.path) {
            let sha256 = file.sha256.clone()?;
            let mut root = file.tree.clone()?;
            if !self.pinned(spec, &sha256) {
                return None;
            }
            let found = self.pending.apply(&mut root, name.as_deref(), false);
            self.errors.extend(found);
            self.change(&mut root, name.as_deref(), at);
            return Some((self.fragment(&root, name)?, sha256));
        }
        let (bytes, sha256) = self.read_bytes(index, &spec.field, resolver)?;
        if !self.pinned(spec, &sha256) {
            return None;
        }
        self.keep_text(index, bytes)?;
        let mut root = self.parse(index, spec.format())?;
        let found = self.pending.apply(&mut root, name.as_deref(), false);
        self.errors.extend(found);
        Some((self.fragment(&root, name)?, sha256))
    }

    /// Reads the file `orders:` names and the list in it (ADR-0056 §1).
    fn order_file(
        &mut self,
        file: &crate::orders::OrderFile,
        resolver: Option<&dyn Resolver>,
    ) -> Option<Vec<crate::orders::Order>> {
        let Some(resolver) = resolver else {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("the file `{}` in a model given as text", file.path),
                allowed: "a list of orders in the model, or a model loaded from a file, whose \
                          directory the path is read from"
                    .to_owned(),
                example: crate::orders::LIST_EXAMPLE.to_owned(),
            };
            self.error(&file.place, file.section.clone(), kind);
            return None;
        };
        let index = self.add_source(&file.path, true);
        let mut cx = Decoder::new(Some(file.path.clone()));
        let orders = if let Some((at, given)) = given_file(self.given, &file.path) {
            let sha256 = given.sha256.clone()?;
            let mut root = given.tree.clone()?;
            if !self.pinned_orders(file, &sha256) {
                return None;
            }
            self.change(&mut root, Some(&file.path), at);
            crate::orders::read_tree(&root, &mut cx)
        } else {
            let (bytes, sha256) = self.read_bytes(index, &file.field, resolver)?;
            if !self.pinned_orders(file, &sha256) {
                return None;
            }
            self.keep_text(index, bytes)?;
            crate::orders::read_csv(&self.sources[index].text, &mut cx)
        };
        self.errors.extend(cx.into_errors());
        orders
    }

    /// Whether the file of the orders has the hash pinned beside it, if there is one.
    fn pinned_orders(&mut self, file: &crate::orders::OrderFile, sha256: &str) -> bool {
        let Some((pinned, place)) = file.sha256.as_ref().filter(|(hash, _)| hash != sha256) else {
            return true;
        };
        let kind = LoadErrorKind::NotAllowed {
            found: format!("{pinned}, but `{}` has SHA-256 {sha256}", file.path),
            allowed: "the SHA-256 of the file".to_owned(),
            example: sha256.to_owned(),
        };
        let path = file.section.child(Segment::Key("sha256".to_owned()));
        self.error(place, path, kind);
        false
    }

    /// Registers a file the model names before it is read, so errors follow the order of
    /// the files even for one that cannot be read; its index.
    fn add_source(&mut self, path: &str, orders: bool) -> usize {
        self.sources.push(Source {
            name: Some(path.to_owned()),
            text: String::new(),
            sha256: None,
            orders,
        });
        self.sources.len() - 1
    }

    /// The bytes of source `index`, which `field` names, and their SHA-256.
    fn read_bytes(
        &mut self,
        index: usize,
        field: &FieldPath,
        resolver: &dyn Resolver,
    ) -> Option<(Vec<u8>, String)> {
        let name = self.sources[index].name.clone();
        match resolver.read(name.as_deref()?) {
            Ok(bytes) => {
                let sha256 = ModelHash::of(&bytes).to_string();
                self.sources[index].sha256 = Some(sha256.clone());
                Some((bytes, sha256))
            }
            Err(e) => {
                // Named by the file it could not read, and placed at the entry
                // that names it, where the fix goes: nothing inside was read.
                let kind = LoadErrorKind::Io { error: e.kind() };
                self.errors
                    .push(LoadError::new(name, None, field.clone(), kind));
                None
            }
        }
    }

    /// Keeps `bytes` as the text of source `index`; `None` if they are not UTF-8.
    fn keep_text(&mut self, index: usize, bytes: Vec<u8>) -> Option<()> {
        match String::from_utf8(bytes) {
            Ok(text) => {
                self.sources[index].text = text;
                Some(())
            }
            Err(e) => {
                let offset = e.utf8_error().valid_up_to();
                let name = self.sources[index].name.clone();
                let kind = LoadErrorKind::NotUtf8 { offset };
                self.errors
                    .push(LoadError::new(name, None, FieldPath::default(), kind));
                None
            }
        }
    }

    /// Whether an included file has the hash its entry pins, if it pins one.
    fn pinned(&mut self, spec: &crate::include::IncludeSpec, sha256: &str) -> bool {
        let Some(pinned) = spec.sha256.as_ref().filter(|pinned| *pinned != sha256) else {
            return true;
        };
        let kind = LoadErrorKind::IncludeHash {
            path: spec.path.clone(),
            pinned: pinned.clone(),
            actual: sha256.to_owned(),
        };
        self.error(&spec.place, spec.field.clone(), kind);
        false
    }

    fn fragment(&mut self, root: &Node, name: Option<String>) -> Option<Parts> {
        let mut cx = Decoder::new(name);
        let parts = read_fragment(root, &mut cx, self.catalog);
        self.errors.extend(cx.into_errors());
        parts
    }

    /// Applies the changes tried to the file at `position`, or notes it unchanged.
    fn change(&mut self, root: &mut Node, name: Option<&str>, position: usize) {
        let Some(given) = self.given else { return };
        match given.edits {
            Some((file, edits)) if file == position => {
                for edit in edits {
                    edit.apply(root);
                }
            }
            Some(_) => {}
            None => self.seen.push((name.map(str::to_owned), root.clone())),
        }
    }

    /// Joins the lists of every file, included files first; checks that
    /// the model has components and a flow.
    fn merge(&mut self, parts: Vec<Parts>, main: &Place) -> Option<Merged> {
        let mut components = Vec::new();
        let mut flow = Vec::new();
        let mut flow_places = Vec::new();
        let mut observe = Vec::new();
        let (mut has_components, mut has_flow, mut complete) = (false, false, true);
        for part in parts {
            has_components |= part.has_components;
            has_flow |= part.has_flow;
            complete &= part.complete;
            components.extend(part.components.unwrap_or_default());
            flow.extend(part.flow.unwrap_or_default());
            flow_places.extend(part.flow_places);
            observe.extend(part.observe.unwrap_or_default());
        }
        for (key, present, empty, expected, example) in [
            (
                "components",
                has_components,
                components.is_empty(),
                "a list of components",
                "[{id: cut, type: Machine, cycle_time: 42s}]",
            ),
            (
                "flow",
                has_flow,
                flow.is_empty(),
                "a list of chains and edges",
                "[[source, cut, sink]]",
            ),
        ] {
            let path = FieldPath::from(vec![Segment::Key(key.to_owned())]);
            if !present {
                let kind = LoadErrorKind::MissingField {
                    field: key,
                    expected,
                    example,
                };
                self.error(main, path, kind);
            } else if empty && complete {
                let kind = LoadErrorKind::TooFew {
                    what: if key == "flow" {
                        "the flow"
                    } else {
                        "the model's components"
                    },
                    min: 1,
                    found: 0,
                    example,
                };
                self.error(main, path, kind);
            }
        }
        // Without components or a flow, the checks across sections would
        // only repeat that error.
        let usable = complete && !components.is_empty() && !flow.is_empty();
        usable.then_some(Merged {
            components,
            flow,
            flow_places,
            observe,
        })
    }

    /// Ids are unique, also ignoring case.
    fn check_ids(&mut self, components: &[Component]) {
        let mut exact: BTreeMap<&str, &Component> = BTreeMap::new();
        let mut folded: BTreeMap<String, &Component> = BTreeMap::new();
        for c in components {
            let (place, path) = c.id_place();
            if let Some(first) = exact.get(c.id()) {
                let kind = LoadErrorKind::DuplicateId {
                    id: c.id().to_owned(),
                    first: first.id_place().0.clone(),
                };
                self.error(place, path, kind);
            } else if let Some(other) = folded.get(&c.id().to_ascii_lowercase()) {
                let (other_place, other_path) = other.id_place();
                let kind = LoadErrorKind::CaseClash {
                    id: c.id().to_owned(),
                    other: other.id().to_owned(),
                    first: other_place.clone(),
                    other_path: Box::new(other_path),
                };
                self.error(place, path, kind);
            } else {
                exact.insert(c.id(), c);
                folded.insert(c.id().to_ascii_lowercase(), c);
            }
        }
    }

    /// Every reference names a component.
    fn check_references(
        &mut self,
        components: &[Component],
        flow: &[Edge],
        control: &Control,
        shifts: &[crate::shifts::ShiftRule],
        (exceptions, filled, recorded): (
            &[crate::exceptions::Exception],
            &[crate::fill::Filled],
            &[crate::recorded::Recorded],
        ),
    ) {
        let known: Vec<&str> = components.iter().map(Component::id).collect();
        let declared: BTreeSet<&str> = known.iter().copied().collect();
        let references = flow
            .iter()
            .flat_map(|e| e.from().iter().chain(e.to()))
            .chain(components.iter().flat_map(Component::references))
            .chain(control.dispatch().iter().map(|(station, _)| station))
            .chain(
                shifts
                    .iter()
                    .flat_map(|s| std::iter::once(s.calendar()).chain(s.applies_to())),
            )
            .chain(exceptions.iter().map(crate::exceptions::Exception::of))
            .chain(filled.iter().map(crate::fill::Filled::at))
            .chain(recorded.iter().map(crate::recorded::Recorded::at));
        // A chain's inner ids belong to two edges: report each place once.
        let mut unknown: Vec<crate::component::ComponentRef> = Vec::new();
        let mut reported = BTreeSet::new();
        for r in references {
            if declared.contains(r.id()) {
                continue;
            }
            let at = r.place().location();
            let file = r.place().file().map(str::to_owned);
            if reported.insert((file, at.line(), at.column(), r.path().clone())) {
                unknown.push(r.clone());
            }
        }
        for r in unknown {
            let kind = LoadErrorKind::UnknownComponent {
                id: r.id().to_owned(),
                // Compared with every id: not again in each trial of a repair.
                suggestion: self
                    .given
                    .is_none()
                    .then(|| suggest(r.id(), known.iter().copied()))
                    .flatten(),
                declared: known.first().map(|id| (*id).to_owned()),
            };
            self.error(r.place(), r.path().clone(), kind);
        }
    }

    /// No edge from a component to itself; each edge once, unless the earlier
    /// one has a condition: first-match can use the pair again (ADR-0023 §1).
    fn check_flow(&mut self, flow: &[Edge], places: &[Vec<(Place, FieldPath)>]) {
        let mut seen: BTreeMap<(&str, &str), (Place, bool)> = BTreeMap::new();
        for (edge, places) in flow.iter().zip(places) {
            for (i, to) in edge.to().iter().enumerate() {
                // The place of each `to` reference follows the entry's.
                let Some((place, path)) = places.get(i + 1).or_else(|| places.first()).cloned()
                else {
                    continue;
                };
                for from in edge.from() {
                    if from.id() == to.id() {
                        let kind = LoadErrorKind::SelfLoop {
                            id: to.id().to_owned(),
                        };
                        self.error(&place, path.clone(), kind);
                    } else if let Some((first, false)) = seen.get(&(from.id(), to.id())) {
                        let kind = LoadErrorKind::DuplicateEdge {
                            from: from.id().to_owned(),
                            to: to.id().to_owned(),
                            first: first.clone(),
                        };
                        self.error(&place, path.clone(), kind);
                    } else {
                        seen.insert((from.id(), to.id()), (place.clone(), edge.has_when()));
                    }
                }
            }
        }
    }

    /// Parses each edge's condition, so its canonical text is its normalized form
    /// (ADR-0023 §2). Its type is the domain's to check: the variant names come
    /// from the document.
    fn parse_conditions(&mut self, flow: &mut [Edge]) {
        for edge in flow {
            let Some((written, expr, place, path)) = edge.take_when() else {
                continue;
            };
            if written.len() > MAX_CONDITION {
                let kind = LoadErrorKind::NotAllowed {
                    found: format!("a condition of {} bytes", written.len()),
                    allowed: format!("at most {MAX_CONDITION} bytes"),
                    example: "variant == 'premium'".to_owned(),
                };
                self.error(place, path.clone(), kind);
                continue;
            }
            match parse_expr(written) {
                Ok(parsed) => *expr = Some(parsed),
                Err(error) => {
                    let at = self.expression_location(place, written, error.span().start);
                    let kind = LoadErrorKind::Condition {
                        text: written.to_owned(),
                        error,
                    };
                    let place = Place::new(place.file().map(str::to_owned), at);
                    self.error(&place, path.clone(), kind);
                }
            }
        }
    }

    /// The targets of `experiment.precision`, checked, in the order of their observables.
    fn precision(
        &mut self,
        experiment: &crate::document::RawExperiment,
        env: &TypeEnv,
    ) -> Option<Vec<Precision>> {
        let targets: Vec<RawExpr> = experiment
            .precision
            .iter()
            .map(|p| p.observable.clone())
            .collect();
        let checked = self.observables(&targets, env, Expected::Numeric)?;
        let mut precision: Vec<Precision> = checked
            .into_iter()
            .zip(&experiment.precision)
            .map(|(observable, raw)| Precision::new(observable, raw.target))
            .collect();
        precision.sort_by(|a, b| a.observable().text().cmp(b.observable().text()));
        Some(precision)
    }

    /// The expression environment: the catalog's observables and the
    /// model's components (each id once).
    fn environment(&self, components: &[Component]) -> TypeEnv {
        let mut env = self.catalog.environment().clone();
        env.add_components(components.iter().map(|c| (c.id(), c.type_name())));
        env
    }

    /// Checks observables: each parses, is a call of a catalog observable
    /// on existing components of accepted types, has the expected type, and
    /// appears once (by canonical text).
    fn observables(
        &mut self,
        raw: &[RawExpr],
        env: &TypeEnv,
        expected: Expected,
    ) -> Option<Vec<Observable>> {
        let mut out = Vec::with_capacity(raw.len());
        let mut seen: BTreeMap<String, Place> = BTreeMap::new();
        let mut ok = true;
        for r in raw {
            let place = r.place.clone();
            let checked = parse_expr(&r.text).and_then(|expr| {
                check(&expr, env, expected)?;
                Ok(expr)
            });
            let expr = match checked {
                Ok(expr) => expr,
                Err(error) => {
                    let at = self.expression_location(&place, &r.text, error.span().start);
                    let kind = LoadErrorKind::Expression {
                        text: r.text.clone(),
                        error,
                    };
                    self.error(
                        &Place::new(place.file().map(str::to_owned), at),
                        r.path.clone(),
                        kind,
                    );
                    ok = false;
                    continue;
                }
            };
            if !matches!(expr.clone().into_kind(), ExprKind::Call(_)) {
                let kind = LoadErrorKind::NotAnObservable {
                    text: r.text.clone(),
                };
                self.error(&place, r.path.clone(), kind);
                ok = false;
                continue;
            }
            let text = expr.to_string();
            if let Some(first) = seen.get(&text) {
                let kind = LoadErrorKind::DuplicateObservable {
                    text,
                    first: first.clone(),
                };
                self.error(&place, r.path.clone(), kind);
                ok = false;
                continue;
            }
            seen.insert(text.clone(), place.clone());
            out.push(Observable::new(text, expr, place));
        }
        ok.then_some(out)
    }

    /// The location of byte `offset` of the expression `text`, written as
    /// a scalar starting at `place`: exact when the scalar is on one line,
    /// plain, quoted without escapes or as a block below its `|` or `>`;
    /// otherwise the scalar's start.
    fn expression_location(&self, place: &Place, text: &str, offset: usize) -> Location {
        let start = place.location();
        let source = self
            .sources
            .iter()
            .find(|s| s.name.as_deref() == place.file());
        let exact = source.and_then(|s| {
            let mut lines = (1..).zip(s.text.split('\n'));
            let (mut row, line) = lines.nth(start.line().checked_sub(1)?)?;
            let mut column = start.column();
            let byte = line.char_indices().nth(column.checked_sub(1)?)?.0;
            let (mut rest, mut text) = (&line[byte..], text);
            if rest.starts_with(['|', '>']) {
                // A block's text begins on the next line, and may end in line
                // breaks and begin with spaces that are not its indent.
                text = text.trim_end_matches('\n');
                if text.is_empty() {
                    return None;
                }
                let (below, line) = lines.next()?;
                let spaces = |s: &str| s.len() - s.trim_start_matches(' ').len();
                let indent = spaces(line).checked_sub(spaces(text))?;
                rest = &line[indent..];
                (row, column) = (below, indent + 1);
            }
            let quote = if rest.starts_with(text) {
                0
            } else if rest.starts_with(['"', '\'']) && rest[1..].starts_with(text) {
                1
            } else {
                return None;
            };
            let prefix = text.get(..offset)?;
            (!prefix.contains('\n'))
                .then(|| Location::new(row, column + quote + prefix.chars().count()))
        });
        exact.unwrap_or(start)
    }
}

/// The canonical JSON of a normalized value; an error without a place if a
/// number has no canonical form.
fn canonical_text(json: &Json) -> Result<String, LoadError> {
    canonicalize(json).map_err(|e| {
        let kind = LoadErrorKind::Normalize {
            type_name: "(document)".to_owned(),
            problem: crate::error::NormalizeProblem::Number(e.to_string()),
        };
        LoadError::new(None, None, FieldPath::default(), kind)
    })
}

/// An included file, for the message when it is not a mapping.
struct Fragment;

impl Decode for Fragment {
    const EXPECTED: &'static str =
        "an included file: a mapping with any of `components`, `flow`, `observe`";
    const EXAMPLE: &'static str = "components: [{id: cut, type: Machine, cycle_time: 42s}]";

    /// Not used: an included file is read with [`read_fragment`], which
    /// needs the catalog.
    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        cx.wrong_type::<Self>(node);
        None
    }

    /// Not used: the schema describes [`read_fragment_fields`].
    fn schema(_: &mut Schemas) -> Json {
        Json::object([("type", Json::from("object"))])
    }
}

/// Reads an included file: any of `components`, `flow`, `observe`.
fn read_fragment(node: &Node, cx: &mut Decoder, catalog: &Catalog) -> Option<Parts> {
    let mut fields = cx.fields::<Fragment>(node)?;
    let parts = read_fragment_fields(&mut fields, catalog);
    fields.finish();
    Some(parts)
}

/// The keys of an included file. Also run to describe it in the schema.
pub(crate) fn read_fragment_fields(fields: &mut Fields<'_, '_>, catalog: &Catalog) -> Parts {
    if let Some(entry) = fields.entry("include") {
        let at = entry.key_start();
        fields.skip("include");
        fields
            .decoder()
            .within(Segment::Key("include".to_owned()), |cx| {
                cx.error(at, LoadErrorKind::NestedInclude);
            });
    }
    read_parts(fields, catalog)
}

/// Parses `text` into a tree with locations, without decoding it: for
/// tools that work on the document as written, such as checking it against
/// the schema ([`model_schema`](crate::model_schema)).
///
/// # Errors
///
/// The syntax errors of `text` (YAML subset or JSON).
///
/// ```
/// use taktsim_model::{Format, parse};
///
/// let node = parse("model: {name: m}", Format::Yaml)?;
/// assert_eq!(node.to_json()["model"]["name"], "m");
/// assert!(parse("a: 1\na: 2\n", Format::Yaml).is_err());
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
pub fn parse(text: &str, format: Format) -> Result<Node, LoadErrors> {
    syntax::parse(text, format).map_err(|errors| {
        let errors = errors
            .into_iter()
            .map(|e| LoadError::new(None, e.location, e.path, e.kind))
            .collect();
        LoadErrors::from_vec(errors).unwrap_or_else(|| LoadErrors::single(empty()))
    })
}

/// Decodes a value of type `T` from `text`: for testing a component type's
/// parameters, or reading one value.
///
/// # Errors
///
/// Every problem found, with paths relative to the value.
///
/// ```
/// use taktsim_model::{Distribution, Format, decode_str};
///
/// let d: Distribution = decode_str("{dist: erlang, mean: 12min, k: 3}", Format::Yaml)?;
/// assert_eq!(d.name(), Some("erlang"));
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
pub fn decode_str<T: Decode>(text: &str, format: Format) -> Result<T, LoadErrors> {
    let node = parse(text, format)?;
    let mut cx = Decoder::new(None);
    let value = T::decode(&node, &mut cx);
    match (value, LoadErrors::from_vec(cx.into_errors())) {
        (Some(value), None) => Ok(value),
        (_, Some(errors)) => Err(errors),
        (None, None) => Err(LoadErrors::single(empty())),
    }
}

/// The error for a value that could not be read without a reason given.
fn empty() -> LoadError {
    LoadError::new(None, None, FieldPath::default(), LoadErrorKind::Empty)
}
