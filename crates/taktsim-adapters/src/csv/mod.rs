//! The CSV adapter (spec §8, roadmap M11, ADR-0017): CSV import into the
//! [observation table](crate::observation::ObservationTable).
//!
//! There is no CSV export in v0.2 (spec §8, ADR-0036 §12). The module holds a
//! writer, which taktsim's own tests use to write the "measured" files they read
//! back; it is hidden from these docs and not part of the published interface: it
//! may change or go in any version.
//!
//! The dialect is strict RFC 4180: `,` between fields, `\n` or `\r\n`
//! between rows, fields quoted with `"` when needed, UTF-8. A malformed
//! field is reported with its row and column, never silently changed.
//!
//! ```
//! use taktsim_adapters::csv::{ReadOptions, read_observations};
//!
//! let csv = "timestamp,entity,signal,value,unit\n\
//!            2026-03-02T06:00:00+01:00,M1,state,1,1\n\
//!            2026-03-02T06:00:00+01:00,M1,good_count,0,parts\n";
//! let import = read_observations(csv.as_bytes(), &ReadOptions::default())?;
//! assert_eq!(import.table.len(), 2);
//! // Rows with the same timestamp and entity are sorted by signal.
//! let signals: Vec<&str> = import.table.iter().map(|o| o.signal.as_str()).collect();
//! assert_eq!(signals, ["good_count", "state"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod read;
mod record;
mod write;

pub use read::{
    Column, FieldError, FieldRef, Import, Problem, QualityFlag, QualityIssue, ReadError,
    ReadOptions, Stopped, read_observations,
};
// For taktsim's tests only, not the published interface (above): no CSV export in
// v0.2. Hidden rather than private because taktsim-run's tests write with it.
#[doc(hidden)]
pub use write::{Cell, CsvWriter, WriteError, write_observations};
