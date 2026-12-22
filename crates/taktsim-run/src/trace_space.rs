//! The disk space traces take (ADR-0033 §7, ADR-0025 §8). A trace's size is known only
//! once a run has written it, so both rules start from the first run a call computes:
//! a call whose runs may keep a lot of trace says so before it computes the others, and
//! runs without traces, which still write one while they run, run at once only as many
//! as the temporary space allows.

use std::cell::RefCell;
use std::num::NonZeroUsize;

use crate::RunRequest;
use crate::diagnostic::Diagnostic;
use crate::id::RunId;
use crate::text::size_text;

/// The name of the warning.
const LARGE_TRACES: &str = "run.large_traces";
/// Bytes in a GiB.
const GIB: u64 = 1024 * 1024 * 1024;

/// The limits, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// The traces a call may keep without saying so.
    pub(crate) kept: u64,
    /// What the traces of runs without traces may take at once, while they run.
    pub(crate) temporary: u64,
}

impl Limits {
    /// What every client gets: 1 GiB kept, 4 GiB while running.
    pub(crate) const DEFAULT: Self = Self {
        kept: GIB,
        temporary: 4 * GIB,
    };
}

/// What a call asks for, and the space its traces may take.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    pub(crate) request: &'a RunRequest<'a>,
    pub(crate) space: &'a TraceSpace<'a>,
}

/// The limits of one call, and its warning once said.
pub(crate) struct TraceSpace<'a> {
    limits: Limits,
    /// Whether the runs may do without their traces: not if MSER-5 reads them.
    avoidable: bool,
    early: &'a dyn Fn(&Diagnostic),
    said: RefCell<Option<Diagnostic>>,
}

impl<'a> TraceSpace<'a> {
    pub(crate) const fn new(
        limits: Limits,
        avoidable: bool,
        early: &'a dyn Fn(&Diagnostic),
    ) -> Self {
        Self {
            limits,
            avoidable,
            early,
            said: RefCell::new(None),
        }
    }

    /// Says once, at once, that `runs` runs with a trace of `bytes` each take a lot of
    /// space, if they do.
    pub(crate) fn before_the_others(&self, bytes: u64, runs: u64) {
        self.check(bytes, runs, |takes| {
            format!(
                "{takes}; stopped and started again with `--no-traces`, the results are the same and the runs not yet stored leave no trace, so `trace query` cannot read them"
            )
        });
    }

    /// Says the same of a single run, `id`, whose trace is in the store already.
    pub(crate) fn after_one(&self, bytes: u64, id: &RunId) {
        self.check(bytes, 1, |takes| {
            format!(
                "{takes}; `taktsim store remove {id}` frees it, and with `--no-traces` a run that is not stored yet gives the same results and leaves no trace, so `trace query` cannot read it"
            )
        });
    }

    fn check(&self, bytes: u64, runs: u64, avoid: impl Fn(&str) -> String) {
        let total = bytes.saturating_mul(runs);
        if total < self.limits.kept || self.said.borrow().is_some() {
            return;
        }
        let takes = if runs == 1 {
            format!("this run's trace takes {} in the store", size_text(bytes))
        } else {
            format!(
                "one run's trace takes {}, so the traces of up to {runs} runs take up to {} in the store",
                size_text(bytes),
                size_text(total)
            )
        };
        let line = if self.avoidable {
            Diagnostic::warning(LARGE_TRACES, avoid(&takes))
                .at("--no-traces")
                .example("--no-traces")
        } else {
            Diagnostic::warning(
                LARGE_TRACES,
                format!(
                    "{takes}; the search for the warm-up reads them, so they can be left out with `--no-traces` only once the model states a fixed warm-up: this call's result gives one to copy, `warm_up.length`"
                ),
            )
            .at("experiment.warm_up")
            .example("warm_up: 2h")
        };
        (self.early)(&line);
        *self.said.borrow_mut() = Some(line);
    }

    /// The most runs at once whose traces, of `bytes` each and not kept, stay within
    /// the temporary space; at least one.
    pub(crate) fn at_once(&self, bytes: u64) -> NonZeroUsize {
        usize::try_from(self.limits.temporary / bytes.max(1))
            .ok()
            .map_or(NonZeroUsize::MAX, |runs| {
                NonZeroUsize::new(runs).unwrap_or(NonZeroUsize::MIN)
            })
    }

    /// The warning, if it was said.
    pub(crate) fn into_warning(self) -> Option<Diagnostic> {
        self.said.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn warning(avoidable: bool, bytes: u64, runs: u64) -> Option<Diagnostic> {
        let space = TraceSpace::new(Limits::DEFAULT, avoidable, &|_| {});
        space.before_the_others(bytes, runs);
        space.into_warning()
    }

    #[test]
    fn a_gibibyte_of_kept_traces_is_said_and_less_is_not() {
        assert_eq!(warning(true, GIB - 1, 1), None);
        assert_eq!(warning(true, 512 * MIB - 1, 2), None);
        let one = warning(true, GIB, 1).unwrap();
        assert!(one.message.starts_with("this run's trace"), "{one:?}");
        let many = warning(true, 512 * MIB, 30).unwrap();
        assert_eq!(many.type_name, "run.large_traces");
        assert!(
            many.message
                .contains("takes 512 MiB, so the traces of up to 30 runs"),
            "{many:?}"
        );
        assert_eq!(many.example.as_deref(), Some("--no-traces"));
        assert!(warning(true, u64::MAX, u64::MAX).is_some(), "saturates");
    }

    /// The trace of one run is stored when it is said, and `--no-traces` leaves it there:
    /// the advice names what frees it.
    #[test]
    fn one_run_is_told_how_to_free_its_trace() {
        let id: RunId = format!("taktsim-core-{}", "0".repeat(64)).parse().unwrap();
        let space = TraceSpace::new(Limits::DEFAULT, true, &|_| {});
        space.after_one(GIB, &id);
        let line = space.into_warning().unwrap();
        assert!(
            line.message
                .contains(&format!("`taktsim store remove {id}` frees it")),
            "{line:?}"
        );
    }

    /// `--no-traces` is refused with a warm-up MSER-5 detects, so it is not the advice.
    #[test]
    fn a_detected_warm_up_gets_the_advice_that_works() {
        let line = warning(false, GIB, 10).unwrap();
        assert_eq!(line.example.as_deref(), Some("warm_up: 2h"));
        assert_eq!(line.path.as_deref(), Some("experiment.warm_up"));
    }

    #[test]
    fn it_is_said_once() {
        let count = std::cell::Cell::new(0);
        let early = |_: &Diagnostic| count.set(count.get() + 1);
        let space = TraceSpace::new(Limits::DEFAULT, true, &early);
        space.before_the_others(GIB, 1);
        space.before_the_others(GIB, 2);
        assert_eq!(count.get(), 1);
    }

    #[test]
    fn temporary_traces_stay_within_the_space_and_one_always_runs() {
        let at_once = |bytes| {
            TraceSpace::new(Limits::DEFAULT, true, &|_| {})
                .at_once(bytes)
                .get()
        };
        // The report of issue #137: twelve traces of 670 MB filled a 16 GB disk.
        assert_eq!(at_once(670_000_000), 6);
        assert_eq!(at_once(GIB), 4);
        assert_eq!(at_once(4 * GIB), 1);
        assert_eq!(at_once(4 * GIB + 1), 1);
        assert_eq!(at_once(u64::MAX), 1);
        assert!(at_once(0) >= 64);
    }
}
