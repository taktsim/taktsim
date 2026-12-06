//! The measurements of the releases (roadmap M13 and M20, ADR-0031, ADR-0040).
//! `ci/perf-baseline.sh`, `ci/model-size.sh` and `ci/min-machine.sh` run it on the
//! CI proxy runner (ADR-0010); its numbers are evidence only from there.
//!
//! ```text
//! measure events <model> <checks|unchecked> <replications>
//!     runs the model's experiment once per seed 1..=replications, one after the
//!     other on one thread, with no trace; times the runs only, not loading or
//!     building
//! measure line <components> <horizon> <path>
//!     writes the line of that many components (taktsim_bench::lines) to <path>,
//!     after checking that it loads with exactly that many
//! ```
//!
//! Prints one line of `key=value` pairs, ending with the process's peak resident
//! memory (`VmHWM` from `/proc/self/status`, Linux only).

use std::error::Error;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use taktsim_bench::lines;
use taktsim_components::{RunOptions, standard};
use taktsim_core::NoTrace;
use taktsim_model::Loader;
use taktsim_units::SimDuration;

fn usage() -> Box<dyn Error> {
    "usage: measure events <model> <checks|unchecked> <replications> | \
     line <components> <horizon> <path>"
        .into()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let report = match words.as_slice() {
        ["events", path, checks, replications] => {
            let checks = match *checks {
                "checks" => true,
                "unchecked" => false,
                _ => return Err(usage()),
            };
            events(path, checks, replications.parse()?)?
        }
        ["line", components, horizon, path] => {
            let components: usize = components.parse()?;
            let horizon: SimDuration = horizon.parse()?;
            let text = lines::line(components, horizon)?;
            let found = lines::load(&text)?.document().components().len();
            if found != components {
                return Err(format!("the line has {found} components, not {components}").into());
            }
            std::fs::write(path, &text)?;
            format!(
                "mode=line components={found} horizon={horizon} bytes={}",
                text.len()
            )
        }
        _ => return Err(usage()),
    };
    let peak = peak_rss_kib().map_or_else(|| "unknown".to_owned(), |kib| kib.to_string());
    writeln!(io::stdout(), "{report} peak_rss_kib={peak}")?;
    Ok(())
}

/// Runs the model at `path` once per seed `1..=replications`, and reports the
/// events and the time spent in the runs.
fn events(path: &str, checks: bool, replications: u64) -> Result<String, Box<dyn Error>> {
    let registry = standard()?;
    let model = Loader::new(registry.catalog()).load_file(std::path::Path::new(path))?;
    let mut events = 0_u64;
    let mut spent = Duration::ZERO;
    for seed in 1..=replications {
        let options = RunOptions::new().seed(seed);
        let options = if checks {
            options
        } else {
            options.without_checks()
        };
        let prepared = registry.prepare(&model, options)?;
        let start = Instant::now();
        let report = prepared.run(&mut NoTrace)?;
        spent += start.elapsed();
        events += report.summary.events;
    }
    let seconds = spent.as_secs_f64();
    // Event counts stay far below 2^53, where an f64 is exact.
    #[allow(clippy::cast_precision_loss)]
    let rate = events as f64 / seconds;
    Ok(format!(
        "mode=events checks={checks} components={} replications={replications} \
         events={events} seconds={seconds:.4} events_per_second={rate:.0}",
        model.document().components().len()
    ))
}

/// The process's peak resident set size in KiB, where the OS reports it.
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}
