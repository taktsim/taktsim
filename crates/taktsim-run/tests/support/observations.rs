//! "Measured" data made from runs (ADR-0036 §12): Sink deliveries and lead times as
//! events, machine states as held codes, buffer levels as held counts, written with
//! ADR-0017's `write_observations`, so a comparison reads them through the same reader
//! as a user's file. A test helper, not a command.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)] // Each test crate uses a part.

use std::num::NonZeroU32;

use taktsim_adapters::csv::write_observations;
use taktsim_adapters::observation::{
    Measurement, Name, Observation, ObservationTable, SourceOffset, Timestamp, Unit,
};
use taktsim_components::{Flow, Registry};
use taktsim_run::{MAX_PAGE_LIMIT, RunId, Store, TraceQuery, query_trace};
use taktsim_units::SimDuration;

/// What the data call each part of the line.
pub struct Naming<'a> {
    /// The Sink's id and the entity its deliveries and lead times are written under.
    pub sink: (&'a str, &'a str),
    /// Each machine's id, its entity, and its states' codes in order: the first state
    /// is code 1.
    pub machines: &'a [(&'a str, &'a str)],
    /// Each buffer's id and its entity.
    pub buffers: &'a [(&'a str, &'a str)],
    /// The states of a machine, in code order.
    pub states: &'a [&'a str],
}

/// The line of `benchmarks/compare/line.yaml`, as its checks file names it.
pub const LINE: Naming<'static> = Naming {
    sink: ("sink", "Line 1"),
    machines: &[("cut", "Cut"), ("weld", "Weld")],
    buffers: &[("buf1", "Buffer")],
    states: &["busy", "idle", "starved", "blocked", "down"],
};

/// The line of `benchmarks/try-it/measured-week/line.yaml` (docs/try-it.md step 4): its
/// throughput, lead times and the welder's states.
pub const TRY_IT: Naming<'static> = Naming {
    sink: ("sink", "Line 1"),
    machines: &[("weld", "Weld")],
    buffers: &[],
    states: &["busy", "idle", "starved", "blocked", "down"],
};

/// The line of `benchmarks/compare/two_shifts.yaml` (ADR-0037 §10): as [`LINE`], with
/// code 6 for planned time off.
pub const TWO_SHIFTS: Naming<'static> = Naming {
    sink: ("sink", "Line 1"),
    machines: &[("cut", "Cut"), ("weld", "Weld")],
    buffers: &[("buf1", "Buffer")],
    states: &["busy", "idle", "starved", "blocked", "down", "off"],
};

/// The packing line of `docs/tutorial.md` (`benchmarks/tutorial/line.md`): its good
/// parts and lead times, the press's and the packing station's states, code 6 off.
pub const TUTORIAL: Naming<'static> = Naming {
    sink: ("packed", "Line"),
    machines: &[("press", "Press"), ("pack", "Pack")],
    buffers: &[],
    states: &["busy", "idle", "starved", "blocked", "down", "off"],
};

/// The code of `state` under `naming`: its place from 1.
pub fn code(naming: &Naming<'_>, state: &str) -> u32 {
    let place = naming.states.iter().position(|s| *s == state);
    u32::try_from(place.unwrap_or_else(|| panic!("no code for state {state}")) + 1).unwrap()
}

struct Row {
    t: i64,
    entity: String,
    signal: &'static str,
    value: f64,
    unit: Unit,
}

/// The rows of the stored run `run`, its time 0 at `start` (Unix nanoseconds).
fn rows_of(
    registry: &Registry<Flow>,
    store: &Store,
    run: &RunId,
    start: i64,
    naming: &Naming<'_>,
) -> Vec<Row> {
    let at = |time: SimDuration| start + i64::try_from(time.as_nanos()).unwrap();
    let mut rows = Vec::new();
    let mut levels: Vec<i64> = vec![0; naming.buffers.len()];
    for (b, (_, entity)) in naming.buffers.iter().enumerate() {
        rows.push(Row {
            t: start,
            entity: (*entity).to_owned(),
            signal: "level",
            value: 0.0,
            unit: Unit::Parts,
        });
        let _ = b;
    }
    let mut cursor: Option<String> = None;
    loop {
        let query = TraceQuery {
            filter: Some("kind != 'item_disposed' or age >= 0s"),
            limit: NonZeroU32::new(MAX_PAGE_LIMIT).unwrap(),
            cursor: cursor.as_deref(),
        };
        let page = query_trace(registry, store, run, &query).unwrap();
        for record in &page.records {
            let component = record.component.as_str();
            if record.kind == "item_disposed"
                && component == naming.sink.0
                && record.how.as_deref() == Some("delivered")
            {
                let entity = naming.sink.1.to_owned();
                rows.push(Row {
                    t: at(record.time),
                    entity: entity.clone(),
                    signal: "good",
                    value: 1.0,
                    unit: Unit::Parts,
                });
                let age = record.age.unwrap().as_secs_f64();
                rows.push(Row {
                    t: at(record.time),
                    entity,
                    signal: "lead_time",
                    value: age,
                    unit: Unit::Second,
                });
            }
            if let Some(state) = &record.state
                && let Some((_, entity)) = naming.machines.iter().find(|(id, _)| *id == component)
                && naming.states.contains(&state.as_str())
            {
                rows.push(Row {
                    t: at(record.time),
                    entity: (*entity).to_owned(),
                    signal: "state",
                    value: f64::from(code(naming, state)),
                    unit: Unit::One,
                });
            }
            if record.kind == "event"
                && record.message.as_deref() == Some("arrive")
                && record.item.is_some()
            {
                for (b, (id, entity)) in naming.buffers.iter().enumerate() {
                    let change = i64::from(component == *id)
                        - i64::from(record.from.as_deref() == Some(*id));
                    if change != 0 {
                        levels[b] += change;
                        #[allow(clippy::cast_precision_loss)]
                        rows.push(Row {
                            t: at(record.time),
                            entity: (*entity).to_owned(),
                            signal: "level",
                            value: levels[b] as f64,
                            unit: Unit::Parts,
                        });
                    }
                }
            }
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    rows
}

/// The CSV of the stored runs `runs`, run j as period j, starting at `start + j ×
/// every`, written in `offset`.
pub fn observations_csv(
    registry: &Registry<Flow>,
    store: &Store,
    runs: &[RunId],
    start: Timestamp,
    every: SimDuration,
    offset: SourceOffset,
    naming: &Naming<'_>,
) -> String {
    let every = i64::try_from(every.as_nanos()).unwrap();
    let mut rows = Vec::new();
    for (j, run) in runs.iter().enumerate() {
        let period_start = start.as_unix_nanos() + i64::try_from(j).unwrap() * every;
        rows.extend(rows_of(registry, store, run, period_start, naming));
    }
    let names: Vec<(Name, Name)> = rows
        .iter()
        .map(|r| (Name::new(&r.entity).unwrap(), Name::new(r.signal).unwrap()))
        .collect();
    let table: ObservationTable = rows
        .iter()
        .zip(&names)
        .map(|(row, (entity, signal))| Observation {
            timestamp: Timestamp::from_unix_nanos(row.t),
            source_offset: offset,
            entity,
            signal,
            measurement: Measurement::new(row.value, row.unit).unwrap(),
        })
        .collect();
    String::from_utf8(write_observations(&table, Vec::new()).unwrap()).unwrap()
}
