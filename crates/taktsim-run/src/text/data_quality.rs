//! `check-data` for a person: whether the data can be used, then each kind of fault
//! with its rows and its fix.

use std::fmt::Write as _;

use super::words::count;
use crate::data_quality_document::{CheckQuality, DataFault, DataQualityDocument};
use crate::text::numbers::{MAX_DECIMALS, percent_places, percent_rounded};

/// How many faults of a kind are printed.
const SHOWN: usize = 5;

/// What is wrong with the data, for a person: whether enough of them can be used, the
/// values that lose some, and what was found, the certain faults first.
///
/// ```
/// use taktsim_run::DataQualityDocument;
/// use taktsim_run::text::data_quality;
///
/// fn print(document: &DataQualityDocument) -> String { data_quality(document) }
/// ```
#[must_use]
pub fn data_quality(document: &DataQualityDocument) -> String {
    let mut text = answer(document);
    for check in document.checks.iter().filter(|check| check.score < 1.0) {
        let _ = writeln!(
            text,
            "  {}: {} can be used{}",
            check.metric,
            percent_rounded(check.score),
            reason(check)
        );
    }
    let certain = "Wrong, or missing for a check:";
    let uncertain = "Look at these; they can be how the plant was:";
    for (heading, is_certain) in [(certain, true), (uncertain, false)] {
        let faults: Vec<&DataFault> = document
            .faults
            .iter()
            .filter(|fault| fault.certain == is_certain)
            .collect();
        if !faults.is_empty() {
            let _ = write!(text, "\n{heading}\n");
        }
        for of_kind in faults.chunk_by(|a, b| a.kind == b.kind) {
            for fault in of_kind.iter().take(SHOWN) {
                text.push_str(&line(fault));
            }
            let all = of_kind.first().map_or(0, |first| {
                let counted = document.counts.iter().find(|c| c.kind == first.kind);
                counted.map_or(0, |c| usize::try_from(c.count).unwrap_or(usize::MAX))
            });
            if all > SHOWN {
                let _ = writeln!(
                    text,
                    "  and {} more like these; `--format json` lists up to 100",
                    all - SHOWN
                );
            }
            if let Some(first) = of_kind.first() {
                let _ = writeln!(text, "    {}", first.fix);
            }
        }
    }
    text
}

fn answer(document: &DataQualityDocument) -> String {
    let rows = usize::try_from(document.observations.rows_checked).unwrap_or(usize::MAX);
    let rows = count(rows, "row", "rows");
    let share = percent_rounded(document.score);
    let wanted = percent_rounded(document.wanted);
    let share = if document.passed || share != wanted {
        share
    } else {
        just_below(document.score, document.wanted)
    };
    if document.faults.is_empty() {
        format!("The data can be used: nothing wrong found in the {rows} that the checks read.\n")
    } else if document.passed && document.checks.iter().all(|check| check.score >= 1.0) {
        format!("The data can be used. The checks read {rows}.\n")
    } else if document.passed {
        format!(
            "The data can be used: of every value at least {share}, and {wanted} is enough. The checks read {rows}.\n"
        )
    } else {
        format!(
            "Too little of the data can be used: of one value only {share}, and {wanted} is needed. The checks read {rows}.\n"
        )
    }
}

/// What a check lost, in brackets.
fn reason(check: &CheckQuality) -> String {
    let mut lost = Vec::new();
    if check.seconds_lost > 0.0 && check.seconds > 0.0 {
        lost.push(format!(
            "{} of the time cannot be used",
            percent_rounded(check.seconds_lost / check.seconds)
        ));
    }
    if check.faulty_rows > 0 {
        let rows = usize::try_from(check.rows).unwrap_or(usize::MAX);
        lost.push(format!(
            "{} of {} cannot be used",
            check.faulty_rows,
            count(rows, "row", "rows")
        ));
    }
    if lost.is_empty() {
        String::new()
    } else {
        format!(" ({})", lost.join(", "))
    }
}

fn line(fault: &DataFault) -> String {
    match fault.row {
        Some(row) => format!("  row {row}: {}\n", fault.message),
        None => format!("  {}\n", fault.message),
    }
}

/// A share that rounds to the one `wanted` and is below it, with the decimals that show it.
fn just_below(share: f64, wanted: f64) -> String {
    (1..MAX_DECIMALS)
        .map(|places| {
            (
                percent_places(share, places),
                percent_places(wanted, places),
            )
        })
        .find(|(share, wanted)| share != wanted)
        .map_or_else(|| percent_rounded(share), |(share, _)| share)
}
