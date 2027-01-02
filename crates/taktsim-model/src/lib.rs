//! **An internal part of taktsim.** Use the `taktsim` command (crate
//! [`taktsim-cli`](https://crates.io/crates/taktsim-cli)); this crate's API may
//! change in any release before 1.0.
//!
//! Model document types, loader, expression language and JSON Schema
//! generation. Roadmap M4 and M6.
//!
//! Part of [taktsim](https://github.com/taktsim/taktsim). A model is a YAML
//! or JSON document (spec §4). The [`Loader`] reads one strictly (ADR-0002,
//! ADR-0020):
//!
//! - the YAML 1.2 subset of ADR-0002, or JSON, into a tree with lines and
//!   columns;
//! - typed decoding: unknown keys are errors, quantities carry units,
//!   distributions follow ADR-0003, and every error says where it is (file,
//!   line, column, field path), what was found, what is allowed and one
//!   valid example ([`LoadError`]); all errors are reported together;
//! - `include:` with content hashing; ids unique; every reference checked;
//!   observables type-checked with the expression language ([`expr`],
//!   ADR-0009);
//! - normalization and the model hash: SHA-256 of the canonical JSON
//!   (RFC 8785, [`jcs`]) of the normalized document ([`Encode`], [`Json`]),
//!   the same for every spelling of a model.
//!
//! Component types are not part of this crate: the caller registers them,
//! with the observables, in a [`Catalog`] (see [`ComponentParams`]).
//!
//! ```
//! use taktsim_model::{Catalog, ComponentParams, Distribution, Encode, Fields, Format, Json, Loader};
//!
//! #[derive(Debug)]
//! struct Machine {
//!     cycle_time: Distribution,
//! }
//!
//! impl Encode for Machine {
//!     fn encode(&self) -> Json {
//!         Json::object([]).with("cycle_time", &self.cycle_time)
//!     }
//! }
//!
//! impl ComponentParams for Machine {
//!     const TYPE: &'static str = "Machine";
//!     const EXAMPLE: &'static str = "{id: cut, type: Machine, cycle_time: 42s}";
//!     fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
//!         Some(Self { cycle_time: fields.required("cycle_time")? })
//!     }
//! }
//!
//! let catalog = Catalog::new().with::<Machine>()?;
//! let model = Loader::new(&catalog).load_str(
//!     r#"
//! format: "1.0"
//! model: {name: line-a}
//! experiment: {type: terminating, horizon: 8h}
//! components:
//!   - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}}
//!   - {id: weld, type: Machine, cycle_time: 45s}
//! flow:
//!   - [cut, weld]
//! "#,
//!     Format::Yaml,
//! )?;
//! assert_eq!(model.document().components().len(), 2);
//! assert_eq!(model.hash().to_string().len(), 64);
//!
//! let errors = Loader::new(&catalog)
//!     .load_str(&model.canonical_json().replace("42s", "42"), Format::Json)
//!     .unwrap_err();
//! assert_eq!(errors.first().path().to_string(), "components[0].cycle_time.mean");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod changes;
mod component;
mod decode;
mod distribution;
mod document;
mod error;
mod exceptions;
pub mod expr;
mod fill;
mod hash;
mod include;
pub mod jcs;
mod json;
mod load;
mod materials;
mod orders;
mod overrides;
mod recorded;
mod repair;
mod schema;
mod shifts;
mod syntax;

pub use changes::{Change, ChangeKind, ModelSide, changes, changes_of};
pub use component::{
    Catalog, CatalogError, Component, ComponentParams, ComponentRef, DocumentCheck, Findings,
    RESERVED_KEYS, RESERVED_PREFIX, RoutingWords, is_reserved_key,
};
pub use decode::{Decode, Decoder, Fields, Record, Schemas};
pub use distribution::{DISTRIBUTIONS, Distribution};
pub use document::{
    ChoiceRule, Control, DispatchRule, Document, Edge, Experiment, ExperimentKind, FORMAT_VERSION,
    ModelInfo, Observable, Precision, Start, StartError, TimeUnit, WARM_UP_OBSERVATIONS, WarmUp,
};
pub use error::{
    Ambiguity, FieldPath, FixAction, FixStep, Found, IncludePathProblem, JsonProblem, LoadError,
    LoadErrorKind, LoadErrors, Location, MAX_INTEGER, NormalizeProblem, Place, Segment, suggest,
    suggest_part,
};
pub use exceptions::{Break, Difference, Exception};
pub use fill::Filled;
pub use hash::{ModelHash, ParseHashError, SYSTEM_SECTIONS, SystemHash};
pub use include::{DirResolver, Included, Resolver};
pub use json::{Encode, Json};
pub use load::{Loader, Model, ReadModel, decode_str, parse};
pub use materials::{BomLine, Material, Product};
pub use orders::{Order, OrderDate};
pub use overrides::{Override, OverrideProblem, parse_overrides};
pub use recorded::{Recorded, RecordedStop};
pub use schema::{model_schema, record_schema};
pub use shifts::{ClockRule, OffsetChange, ShiftRule, WorkRule};
pub use syntax::{Entry, Format, MAX_NESTING, Node, Value};
