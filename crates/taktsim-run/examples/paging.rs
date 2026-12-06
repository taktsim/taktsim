//! What paging through a trace costs (ADR-0033 §3): runs a model once into a store
//! of its own, then walks its whole trace a page at a time, with and without `age`
//! in the filter, and prints the time of the first page, the deepest page, the
//! slowest page and the whole walk. Its numbers are evidence only from the CI proxy
//! runner (ADR-0010); ADR-0033 §3 records them and says how to measure again.
//!
//! ```text
//! cargo run --release -p taktsim-run --example paging -- <model> [limit]
//!     limit: records per page, default 100
//! ```
//!
//! Prints a Markdown table.

use std::error::Error;
use std::io::{self, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use taktsim_components::standard;
use taktsim_run::{
    DEFAULT_PAGE_LIMIT, Failure, ModelSource, RunRequest, Store, TraceQuery, query_trace, run,
};

/// A failure of the run layer as an error of this program.
fn failed(failure: &Failure) -> Box<dyn Error> {
    failure
        .diagnostics
        .iter()
        .map(|d| format!("{}: {}", d.type_name, d.message))
        .collect::<Vec<_>>()
        .join("; ")
        .into()
}

/// A directory removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The time of each page of one walk through the trace.
struct Walk {
    pages: Vec<Duration>,
    matched: u64,
}

fn walk(
    registry: &taktsim_components::Registry<taktsim_components::Flow>,
    store: &Store,
    id: &taktsim_run::RunId,
    filter: Option<&str>,
    limit: NonZeroU32,
) -> Result<Walk, Box<dyn Error>> {
    let mut pages = Vec::new();
    let mut matched = 0;
    let mut cursor: Option<String> = None;
    loop {
        let query = TraceQuery {
            filter,
            limit,
            cursor: cursor.as_deref(),
        };
        let start = Instant::now();
        let page = query_trace(registry, store, id, &query).map_err(|f| failed(&f))?;
        pages.push(start.elapsed());
        matched += page.records.len() as u64;
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(Walk { pages, matched });
        }
    }
}

fn millis(duration: Duration) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1000.0)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (model, limit) = match args.as_slice() {
        [model] => (model, DEFAULT_PAGE_LIMIT),
        [model, limit] => (
            model,
            NonZeroU32::new(limit.parse()?).ok_or("the limit is at least 1")?,
        ),
        _ => return Err("usage: paging <model> [limit]".into()),
    };
    let registry = standard()?;
    let scratch =
        Scratch(std::env::temp_dir().join(format!("taktsim-paging-{}", std::process::id())));
    let store = Store::open(&scratch.0).map_err(|f| failed(&f))?;
    let response = run(
        &registry,
        ModelSource::Path(Path::new(model)),
        &RunRequest::new(),
        &store,
    )
    .map_err(|f| failed(&f))?;
    let entry = response.result.runs.first().ok_or("no run")?;
    let id = entry.run_id.clone().ok_or("the run was not kept")?;
    let bytes = entry
        .trace
        .as_ref()
        .and_then(|t| std::fs::metadata(store.root().join(&t.path)).ok())
        .map_or(0, |m| m.len());

    let mut out = io::stdout().lock();
    writeln!(
        out,
        "### Trace paging: {model}, {} records, {} KiB, {limit} records a page\n",
        entry.records,
        bytes / 1024
    )?;
    writeln!(
        out,
        "| filter | pages | records | first page (ms) | deepest page (ms) | slowest page (ms) | whole walk (s) |"
    )?;
    writeln!(out, "| --- | ---: | ---: | ---: | ---: | ---: | ---: |")?;
    for (label, filter) in [
        ("every record, no `age`", None),
        ("every record, `age` named", Some("age >= 0s or index >= 0")),
    ] {
        let walk = walk(&registry, &store, &id, filter, limit)?;
        let first = walk.pages.first().copied().unwrap_or_default();
        let deepest = walk.pages.last().copied().unwrap_or_default();
        let slowest = walk.pages.iter().max().copied().unwrap_or_default();
        let whole: Duration = walk.pages.iter().sum();
        writeln!(
            out,
            "| {label} | {} | {} | {} | {} | {} | {:.2} |",
            walk.pages.len(),
            walk.matched,
            millis(first),
            millis(deepest),
            millis(slowest),
            whole.as_secs_f64()
        )?;
    }
    Ok(())
}
