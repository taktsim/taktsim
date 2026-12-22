//! The sentences of a run's progress lines: where its runs are kept, and how it ended.

use super::words;
use crate::RunResponse;

/// How `response` ended, for its `run.ended` line: how many runs count of how many could
/// have, and what stopped it, if anything did (ADR-0025 §5).
///
/// ```
/// use taktsim_run::RunResponse;
/// use taktsim_run::text::run_ended;
///
/// // "14 of 100 runs counted; --max-runs ended it before every target was reached"
/// fn last_line(response: &RunResponse) -> String { run_ended(response) }
/// ```
#[must_use]
pub fn run_ended(response: &RunResponse) -> String {
    let (counted, spent) = match response.progress {
        Some(progress) => (
            format!("{} of {} runs", progress.counted, progress.planned),
            progress.spent,
        ),
        None => (
            words::count(response.result.runs.len(), "run", "runs"),
            None,
        ),
    };
    format!("{counted} counted; {}", words::ended(response.ended, spent))
}

/// Where the runs of `response` went or came from, for its `run.store` line: how many of
/// them were reused, and that nothing is kept of a run that did not reach its end (issue
/// #181, findings 29 and 31). `store` is the store's path.
///
/// ```
/// use taktsim_run::RunResponse;
/// use taktsim_run::text::run_store;
///
/// // "reused 3 of 5 runs and ran 2 in the store .taktsim"
/// fn first_line(response: &RunResponse) -> String { run_store(response, ".taktsim") }
/// ```
#[must_use]
pub fn run_store(response: &RunResponse, store: &str) -> String {
    let counted = response.runs_kept;
    match response.runs_reused {
        _ if counted == 0 => format!(
            "ran, and nothing is kept in the store {store}: only a run that reaches its end is stored"
        ),
        0 => format!("ran in the store {store}"),
        reused if reused == counted && response.reused => format!("reused in the store {store}"),
        reused if reused == counted => format!(
            "reused {reused} of the runs in the store {store}; nothing is kept of the others, which did not reach their end"
        ),
        reused => format!(
            "reused {reused} of {counted} runs and ran {} in the store {store}",
            counted - reused
        ),
    }
}
