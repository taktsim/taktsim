//! Text for people, from the same typed values as the JSON (ADR-0019 item 2), and
//! the exit codes, from `complete` and the failure class, never from a word in a
//! `stop_reason`.

use std::fmt::Write as _;

use taktsim_model::Encode;
use taktsim_run::{
    Diagnostic, Ended, FailureClass, PageRecord, Progress, Removal, Spent, StoreListing, TracePage,
    ValidationReport,
};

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

/// One record of a page as a line for a person: index, time, kind, component, then
/// every other field it has.
fn record_line(record: &PageRecord) -> String {
    let mut line = format!(
        "#{} {} {} {}",
        record.index, record.time, record.kind, record.component
    );
    let fields: [(&str, Option<String>); 7] = [
        ("from", record.from.clone()),
        ("seq", record.seq.map(|n| n.to_string())),
        ("item", record.item.map(|n| n.to_string())),
        ("age", record.age.map(|d| d.to_string())),
        ("how", record.how.clone()),
        ("message", record.message.clone()),
        ("state", record.state.clone()),
    ];
    for (name, value) in fields {
        if let Some(value) = value {
            let _ = write!(line, ", {name} {value}");
        }
    }
    line
}

/// A page of a trace for a person: one line per record, then what was scanned and
/// how to get the next page.
pub(crate) fn trace_page_text(page: &TracePage) -> String {
    let mut text = format!("run {}", page.run_id);
    if let Some(filter) = &page.filter {
        let _ = write!(text, ", records where {filter}");
    }
    text.push('\n');
    for record in &page.records {
        text.push_str(&record_line(record));
        text.push('\n');
    }
    let _ = writeln!(
        text,
        "{} records matched in records {} to before {} of {}",
        page.records.len(),
        page.scanned.from,
        page.scanned.to,
        page.trace_records
    );
    match &page.next_cursor {
        Some(cursor) => {
            let _ = writeln!(text, "next page: --cursor {cursor}");
        }
        None => text.push_str("the end of the trace\n"),
    }
    text
}

/// A size for a person, in whole KiB, MiB or GiB below 10,000 of the unit.
fn size_text(bytes: u64) -> String {
    let mut value = bytes;
    for unit in ["bytes", "KiB", "MiB", "GiB"] {
        if value < 10_000 {
            return format!("{value} {unit}");
        }
        value /= 1024;
    }
    format!("{value} TiB")
}

/// A store listing for a person: one line per experiment and per run, in the
/// listing's order.
pub(crate) fn store_listing_text(listing: &StoreListing) -> String {
    let mut text = String::new();
    for e in &listing.experiments {
        let pilot = if e.pilot_runs > 0 {
            format!(" + {} pilot runs", e.pilot_runs)
        } else {
            String::new()
        };
        let _ = writeln!(
            text,
            "{} · {} · {} runs{pilot} · {} traces kept · {} · {} · engine {}",
            e.experiment_id,
            e.model_name,
            e.runs,
            e.traces_kept,
            e.stop_reason,
            size_text(e.bytes),
            e.engine_version
        );
    }
    for r in &listing.runs {
        let seed = r
            .seed
            .map_or_else(|| "no seed".to_owned(), |s| format!("seed {s}"));
        let trace = if r.trace_kept {
            "trace kept"
        } else {
            "no trace"
        };
        let _ = writeln!(
            text,
            "{} · {} · {seed} · {} · {trace} · {} · engine {}",
            r.run_id,
            r.model_name,
            r.stop_reason,
            size_text(r.bytes),
            r.engine_version
        );
    }
    for u in &listing.unreadable {
        let _ = writeln!(text, "unreadable: {}: {}", u.path, u.reason);
    }
    let _ = writeln!(
        text,
        "{} experiments, {} runs outside experiments; tmp/ holds {} entries, {}",
        listing.experiments.len(),
        listing.runs.len(),
        listing.tmp.entries,
        size_text(listing.tmp.bytes)
    );
    text
}

/// A removal for a person: what went, what stayed and why, and the bytes freed.
pub(crate) fn removal_text(removal: &Removal) -> String {
    let mut text = String::new();
    for id in &removal.removed.experiments {
        let _ = writeln!(text, "removed experiment {id}");
    }
    for id in &removal.removed.runs {
        let _ = writeln!(text, "removed run {id}");
    }
    for kept in &removal.kept {
        let owners = kept
            .experiments
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(text, "kept run {}: it belongs to {owners}", kept.run_id);
    }
    let _ = writeln!(text, "{} freed", size_text(removal.bytes));
    text
}

/// A line of stderr in `format`.
pub(crate) fn line(diagnostic: &Diagnostic, format: Format) -> String {
    match format {
        Format::Json => {
            let mut text = diagnostic.encode().to_string();
            text.push('\n');
            text
        }
        Format::Text => diagnostic_text(diagnostic),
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

/// A validation report for a person. The errors themselves go to stderr.
pub(crate) fn validation_text(report: &ValidationReport) -> String {
    match (report.valid, report.model_hash, report.system_hash) {
        (true, Some(model), Some(system)) => format!(
            "valid · model hash {} · system hash {}\n",
            short(&model.to_string()),
            short(&system.to_string())
        ),
        (true, _, _) => "valid\n".to_owned(),
        (false, _, _) => format!("invalid; errors: {}\n", report.errors.len()),
    }
}

/// A hash with its first eight hex digits and `…`; a prefix such as `exp-` is kept.
/// For a fingerprint the reader compares, never for an id they pass on: those are
/// printed in full.
fn short(id: &str) -> String {
    let start = id.rfind('-').map_or(0, |dash| dash + 1);
    match id.get(..start + 8) {
        Some(head) if head.len() < id.len() => format!("{head}…"),
        Some(_) | None => id.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_short() {
        let run = format!("taktsim-core-{}", "ab".repeat(32));
        assert_eq!(short(&run), "taktsim-core-abababab…");
        assert_eq!(short(&"0f".repeat(32)), "0f0f0f0f…");
        assert_eq!(short("exp-12"), "exp-12");
    }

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

    #[test]
    fn a_report_says_valid_or_how_many_errors() {
        let mut report = ValidationReport {
            valid: true,
            errors: vec![],
            model_hash: None,
            system_hash: None,
            model: None,
        };
        assert_eq!(validation_text(&report), "valid\n");
        let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        report.model_hash = Some(hash.parse().unwrap());
        report.system_hash = Some(hash.parse().unwrap());
        assert_eq!(
            validation_text(&report),
            "valid · model hash e3b0c442… · system hash e3b0c442…\n"
        );
        report.valid = false;
        assert!(validation_text(&report).starts_with("invalid"));
    }
}
