//! **An internal part of taktsim.** Use the `taktsim` command (crate
//! [`taktsim-cli`](https://crates.io/crates/taktsim-cli)); this crate's API may
//! change in any release before 1.0.
//!
//! Production components built on the engine's primitives: Source, Machine,
//! Assembly, Buffer, Sink, Inspection and Line, the protocol between them, routing and control, and
//! one way to run a model (ADR-0022, ADR-0023, ADR-0035, roadmap M5, M6, M17). The engine knows nothing about
//! machines; this crate is the first domain package, and later ones copy its shape.
//!
//! ```
//! use taktsim_components::{RunOptions, standard};
//! use taktsim_model::{Format, Loader};
//! use taktsim_trace::{TraceReader, replay};
//!
//! let registry = standard()?;
//! let model = Loader::new(registry.catalog()).load_str(
//!     r#"
//! format: "1.0"
//! model: {name: line-a, seed: 42}
//! experiment: {type: terminating, horizon: 8h}
//! components:
//!   - {id: source, type: Source}
//!   - {id: cut, type: Machine, cycle_time: 42s}
//!   - {id: buf1, type: Buffer, capacity: 5 parts}
//!   - {id: weld, type: Machine, cycle_time: 45s}
//!   - {id: sink, type: Sink}
//! flow:
//!   - [source, cut, buf1, weld, sink]
//! "#,
//!     Format::Yaml,
//! )?;
//! let (trace, report) = registry
//!     .prepare(&model, RunOptions::new())?
//!     .run_traced(Vec::new())?;
//! // The bottleneck sets the pace: the first part leaves after 87 s, and one
//! // more every 45 s until the 8 hours are over.
//! assert_eq!(report.items.delivered.get(), 639);
//!
//! // The trace is the run: re-execute it and compare every record.
//! let mut engine = registry.build(model.document(), taktsim_core::EngineConfig::new(42))?;
//! replay(TraceReader::new(trace.as_slice())?, &mut engine)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Part of [taktsim](https://github.com/taktsim/taktsim).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The Rust example of the page on scrap and rework is tested here.
#[doc = include_str!("../../../docs/concepts/12-scrap-rework.md")]
#[cfg(doctest)]
struct ReworkPage;

mod assembly;
mod buffer;
mod by_hand;
mod calendar;
mod clock;
mod conserve;
mod dated;
mod dispatch;
mod equipment;
mod equipment_message;
mod fill;
mod fit;
mod flow;
mod improve;
mod inspection;
mod kept;
mod kit;
mod line;
mod machine;
mod message;
mod missing;
mod operator;
mod ordered;
mod params;
mod people;
mod port;
mod quality;
mod route;
mod run;
mod sequence;
mod shifts;
mod sink;
mod source;
mod split;
mod state;
mod stops;

pub use assembly::Assembly;
pub use buffer::{Buffer, Discipline};
pub use calendar::{PlannedStopTime, ShiftCalendar, StopAtStart};
pub use dated::exceptions_outside_the_run;
pub use equipment::Equipment;
pub use equipment_message::{EquipmentMessage, PieceStateNote};
pub use flow::{
    Flow, FlowShared, IdealTime, MeanTimes, RENAMED_KPIS, SetupMeans, StationFacts, StatusFact,
    recorded_outside_the_run, sources_without_orders, standard, standard_schema, stations,
    stops_drawn, stops_not_drawn,
};
pub use inspection::Inspection;
pub use line::Line;
pub use machine::{Machine, Setup};
pub use message::{
    CalendarStateNote, DispatchCandidate, DispatchDecision, FlowMessage, InspectionDecision,
    ItemAttrs, JointSetup, MachineStateNote, MaterialId, OfferedUnit, PersonStateNote, Rest,
    RouteCandidate, RouteDecision, RouteRule, ShiftRef, SourceStateNote, StationReport,
    StationTask, StationUnit, StopStep, TargetStatus, VariantId,
};
pub use operator::Operator;
pub use quality::{Outcome, OutcomeBounds, Quality, QualityState};
pub use run::{
    Audit, BuildError, CalendarShifts, ClassesAt, ClockEnd, ComponentType, Creation, Domain,
    EquipmentNeed, Evidence, FitNumber, FitPart, FitShape, FitStep, FitValue, ImprovedValue,
    Improvement, ItemGroup, Kpi, MAX_ITEMS_ALIVE, MakesAt, MessageFact, Need, OwnStop,
    PlaceClasses, Ports, Prepared, Registry, Roles, RunFailure, RunOptions, RunReport, ShiftWindow,
    TIMERS_PER_INSTANT, TaskOfPeople, TimeRoles, WaitRoles, Wiring,
};
pub use shifts::{WorkingTime, stops_due_at_the_start, unused_calendars, working_times};
pub use sink::Sink;
pub use source::Source;
pub use split::Split;
pub use state::{CalendarState, LineState, MachineState, PersonState, PieceState, SourceState};
pub use stops::NO_KIND_NAME;
