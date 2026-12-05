//! Lines of any length, for the measurements of the v0.1 release (roadmap M13,
//! ADR-0031): spec §9's reference line of 20 components and ADR-0010's model of
//! 1,000 components are the same line at two lengths.
//!
//! A line is a Source, then pairs of a Buffer and a Machine, then a Sink, so its
//! number of components is even. Every parameter follows from the machine's
//! position alone, so the text is the same on every run and every platform: no
//! random numbers and no clock are used to write it.
//!
//! ```
//! use taktsim_bench::lines;
//!
//! let text = lines::line(6, "1h".parse()?)?;
//! assert!(text.contains("flow:\n  - [source, buffer-1, machine-1, buffer-2, machine-2, sink]\n"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::error::Error;
use std::fmt::{self, Display, Write as _};

use taktsim_components::standard;
use taktsim_model::{Format, Loader, Model};
use taktsim_units::SimDuration;

/// Components of spec §9's reference line model.
///
/// ```
/// assert_eq!(taktsim_bench::lines::REFERENCE_COMPONENTS, 20);
/// ```
pub const REFERENCE_COMPONENTS: usize = 20;

/// Components of ADR-0010's model for the minimum machine.
///
/// ```
/// assert_eq!(taktsim_bench::lines::LARGE_COMPONENTS, 1_000);
/// ```
pub const LARGE_COMPONENTS: usize = 1_000;

/// The fewest components a line has: a Source, one Buffer, one Machine, a Sink.
const FEWEST: usize = 4;

/// A number of components no line has: odd, or fewer than four.
///
/// ```
/// use taktsim_bench::lines;
///
/// let error = lines::line(7, "1h".parse()?).unwrap_err();
/// assert_eq!(error.found, 7);
/// assert!(error.to_string().contains("an even number of at least 4"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineLengthError {
    /// The number asked for.
    pub found: usize,
}

impl Display for LineLengthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "components: found {}; allowed: an even number of at least {FEWEST} \
             (a Source, pairs of a Buffer and a Machine, a Sink); for example 20",
            self.found
        )
    }
}

impl Error for LineLengthError {}

/// The mean cycle time of machine `i` (from 1), in seconds: 38 to 44 s, so no
/// two neighbours are alike and the slowest is faster than the arrivals.
const fn cycle_secs(i: usize) -> usize {
    38 + (i * 5) % 7
}

/// Whether machine `i` fails now and then: every third one.
const fn fails(i: usize) -> bool {
    i.is_multiple_of(3)
}

/// The YAML text of a line of `components` components that runs for `horizon`.
///
/// Parts arrive about every 48 s (exponential) and pass every machine in turn.
/// Each machine takes 38 to 44 s on average (lognormal, σ 0.25); every third one
/// fails about every 4 h and is repaired in about 6 min (both exponential). Each
/// Buffer holds 5 parts. The model's seed is 1.
///
/// # Errors
///
/// A [`LineLengthError`] if `components` is odd or less than four.
///
/// ```
/// use taktsim_bench::lines;
///
/// let text = lines::line(20, "8h".parse()?)?;
/// assert!(text.starts_with("format: \"1.0\"\nmodel: {name: line-20, seed: 1}\n"));
/// assert_eq!(text.matches("type: Machine").count(), 9);
/// assert_eq!(text.matches("mtbf").count(), 3);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn line(components: usize, horizon: SimDuration) -> Result<String, LineLengthError> {
    if components < FEWEST || !components.is_multiple_of(2) {
        return Err(LineLengthError { found: components });
    }
    let machines = (components - 2) / 2;
    let mut text = format!(
        "format: \"1.0\"\nmodel: {{name: line-{components}, seed: 1}}\n\
         experiment: {{type: terminating, horizon: {horizon}}}\ncomponents:\n  \
         - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 48s}}}}\n"
    );
    let mut flow = String::from("source");
    for i in 1..=machines {
        let failures = if fails(i) {
            ", mtbf: {dist: exponential, mean: 4h}, mttr: {dist: exponential, mean: 6min}"
        } else {
            ""
        };
        // Writing to a String cannot fail.
        let _ = write!(
            text,
            "  - {{id: buffer-{i}, type: Buffer, capacity: 5 parts}}\n  \
             - {{id: machine-{i}, type: Machine, \
             cycle_time: {{dist: lognormal, mean: {}s, sigma: 0.25}}{failures}}}\n",
            cycle_secs(i)
        );
        let _ = write!(flow, ", buffer-{i}, machine-{i}");
    }
    let _ = write!(
        text,
        "  - {{id: sink, type: Sink}}\nflow:\n  - [{flow}, sink]\n"
    );
    Ok(text)
}

/// Loads `text` with the standard catalog.
///
/// # Errors
///
/// The loader's errors.
///
/// ```
/// use taktsim_bench::lines;
///
/// let model = lines::load(&lines::line(20, "8h".parse()?)?)?;
/// assert_eq!(model.document().components().len(), lines::REFERENCE_COMPONENTS);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn load(text: &str) -> Result<Model, Box<dyn Error>> {
    let registry = standard()?;
    Ok(Loader::new(registry.catalog()).load_str(text, Format::Yaml)?)
}
