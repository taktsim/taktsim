//! **An internal part of taktsim.** Use the `taktsim` command (crate
//! [`taktsim-cli`](https://crates.io/crates/taktsim-cli)); this crate's API may
//! change in any release before 1.0.
//!
//! Data adapters, each behind its own Cargo feature (spec §8). v0.2: `csv`, which
//! reads a CSV of observations.
//!
//! Every adapter converts outside data into one internal format, the
//! [observation table](observation::ObservationTable) with the columns
//! `timestamp`, `entity`, `signal`, `value` and `unit`, so calibration and
//! comparison never depend on where data came from. Adapters are read-only
//! toward production systems, and library code does no network or file
//! access of its own: it reads only the [`BufRead`](std::io::BufRead) values the
//! caller passes in. Decisions: ADR-0017.
//!
//! Without features the crate is empty. With `csv`:
//!
//! ```
//! # #[cfg(feature = "csv")]
//! # {
//! use taktsim_adapters::csv::{ReadOptions, read_observations};
//!
//! let input = "timestamp,entity,signal,value,unit\n\
//!              2026-03-02T06:00:00+01:00,M1,good_count,1520,parts\n";
//! let import = read_observations(input.as_bytes(), &ReadOptions::default())?;
//! assert_eq!(import.table.len(), 1);
//! assert!(import.flags.is_empty());
//! let row = import.table.iter().next().ok_or("one row")?;
//! assert_eq!(row.measurement.value(), 1520.0);
//! # }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Part of [taktsim](https://github.com/taktsim/taktsim).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(feature = "csv")]
pub mod csv;
#[cfg(feature = "csv")]
pub mod observation;
