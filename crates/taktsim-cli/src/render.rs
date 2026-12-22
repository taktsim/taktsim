//! The lines of stderr, as text or as JSON Lines, and the exit codes, from `complete`
//! and the failure class, never from a word in a `stop_reason`. The views of a
//! result for people are in `taktsim_run::text` (ADR-0049 §8), so every client prints
//! the same.

use std::fmt::Write as _;

use taktsim_model::Encode;
use taktsim_run::{Diagnostic, Ended, FailureClass, Progress, RunResponse, Spent};

use crate::args::Format;

/// The exit code of a failure (ADR-0019 item 3).
pub(crate) const fn exit_for_failure(class: FailureClass) -> u8 {
    match class {
        FailureClass::Invalid => 1,
        FailureClass::RunFailed => 2,
        FailureClass::Io => 7,
        FailureClass::Internal => 101,
    }
}

/// The exit code of a result that was printed: how it ended decides (ADR-0025 §5).
pub(crate) const fn exit_for_result(ended: Ended) -> u8 {
    match ended {
        Ended::Complete => 0,
        Ended::BudgetExhausted | Ended::EventLimit => 3,
        Ended::Cancelled => 4,
    }
}

/// How a command ended, for a person; `spent` names the budget that ended it.
const fn ended_text(ended: Ended, spent: Option<Spent>) -> &'static str {
    match ended {
        Ended::Complete => "complete",
        Ended::BudgetExhausted => match spent {
            Some(Spent::MaxRuns) => "--max-runs ended it before every target was reached",
            Some(Spent::MaxSeconds) => "--max-seconds ended it",
            None => "a budget ended it",
        },
        Ended::EventLimit => "a replication reached --max-events",
        Ended::Cancelled => "interrupted; only finished replications count",
    }
}

/// The `run.ended` line: how many replications count of how many could have, and how
/// it ended (ADR-0025 §5). `runs` is the document's, for one run.
pub(crate) fn ended_line(runs: usize, ended: Ended, progress: Option<Progress>) -> String {
    match progress {
        Some(progress) => format!(
            "{} of {} replications counted; {}",
            progress.counted,
            progress.planned,
            ended_text(ended, progress.spent)
        ),
        None => format!("{runs} replications counted; {}", ended_text(ended, None)),
    }
}

/// A line of stderr in `format`.
pub(crate) fn line(diagnostic: &Diagnostic, format: Format) -> String {
    match format {
        Format::Json | Format::JsonSummary => {
            let mut text = diagnostic.encode().to_string();
            text.push('\n');
            text
        }
        Format::Text => diagnostic_text(diagnostic),
    }
}

/// Where the runs of `response` went or came from, for its `run.store` line: how many of
/// them were reused, and that nothing is kept of a run that did not reach its end (issue
/// #181, findings 29 and 31).
pub(crate) fn store_line(response: &RunResponse, store: &str) -> String {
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

/// A diagnostic for a person: its type, where, what, and what to do.
fn diagnostic_text(d: &Diagnostic) -> String {
    let mut text = format!("{}[{}]", d.kind.as_str(), d.type_name);
    if let Some(path) = &d.path {
        let _ = write!(text, " {path}");
    }
    let _ = writeln!(text, ": {}", d.message);
    match (&d.file, d.line, d.column) {
        (Some(file), Some(line), Some(column)) => {
            let _ = writeln!(text, "  at: {file}:{line}:{column}");
        }
        (Some(file), _, _) => {
            let _ = writeln!(text, "  at: {file}");
        }
        (None, _, _) => {}
    }
    for (label, value) in [
        ("found", &d.found),
        ("allowed", &d.allowed),
        ("example", &d.example),
    ] {
        if let Some(value) = value {
            let _ = writeln!(text, "  {label}: {value}");
        }
    }
    if !d.fix.is_empty() {
        let steps: Vec<String> = d.fix.iter().map(ToString::to_string).collect();
        let _ = writeln!(text, "  fix: {}", steps.join(", then "));
    }
    // A progress line's message names the store itself.
    if let Some(store) = d.store.as_ref().filter(|store| !d.message.contains(*store)) {
        let _ = writeln!(text, "  store: {store}");
    }
    if let Some(time) = d.time {
        let _ = writeln!(text, "  time: {time}");
    }
    if let Some(items) = d.items_alive {
        let _ = writeln!(text, "  items alive: {items}");
    }
    if !d.recent.is_empty() {
        let _ = writeln!(text, "  last records:");
        for line in &d.recent {
            let _ = writeln!(text, "    {line}");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_codes_of_adr_0019() {
        assert_eq!(exit_for_failure(FailureClass::Invalid), 1);
        assert_eq!(exit_for_failure(FailureClass::RunFailed), 2);
        assert_eq!(exit_for_failure(FailureClass::Io), 7);
        assert_eq!(exit_for_failure(FailureClass::Internal), 101);
        assert_eq!(exit_for_result(Ended::Complete), 0);
        assert_eq!(exit_for_result(Ended::BudgetExhausted), 3);
        assert_eq!(exit_for_result(Ended::EventLimit), 3);
        assert_eq!(exit_for_result(Ended::Cancelled), 4);
    }

    #[test]
    fn a_diagnostic_says_all_it_has_in_text_and_as_one_json_line() {
        let mut d = Diagnostic::error("run.stalled", "items are left")
            .at("components[1]")
            .found("3 items")
            .allowed("none")
            .example("x")
            .at_time("1h".parse().unwrap());
        d.file = Some("m.yaml".to_owned());
        d.line = Some(4);
        d.column = Some(2);
        d.items_alive = Some(3);
        d.recent = vec!["1h event".to_owned()];
        let text = line(&d, Format::Text);
        for part in [
            "error[run.stalled] components[1]: items are left",
            "at: m.yaml:4:2",
            "found: 3 items",
            "allowed: none",
            "example: x",
            "time: 1h",
            "items alive: 3",
            "1h event",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        let json = line(&d, Format::Json);
        assert_eq!(json.lines().count(), 1);
        assert!(json.starts_with('{') && json.ends_with("}\n"));
        d.line = None;
        assert!(line(&d, Format::Text).contains("at: m.yaml\n"));
    }

    #[test]
    fn how_a_command_ended_in_words() {
        assert_eq!(ended_text(Ended::Complete, None), "complete");
        assert_eq!(
            ended_text(Ended::Cancelled, None),
            "interrupted; only finished replications count"
        );
        assert_eq!(
            ended_text(Ended::BudgetExhausted, Some(Spent::MaxSeconds)),
            "--max-seconds ended it"
        );
        assert_eq!(
            ended_text(Ended::BudgetExhausted, None),
            "a budget ended it"
        );
        let progress = Progress {
            counted: 14,
            planned: 100,
            at_once: None,
            spent: Some(Spent::MaxRuns),
        };
        assert_eq!(
            ended_line(14, Ended::BudgetExhausted, Some(progress)),
            "14 of 100 replications counted; --max-runs ended it before every target was reached"
        );
        assert_eq!(
            ended_line(1, Ended::EventLimit, None),
            "1 replications counted; a replication reached --max-events"
        );
    }
}
