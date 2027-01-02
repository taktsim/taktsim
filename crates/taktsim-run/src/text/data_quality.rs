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
            "  {}: {} can be used, {} is needed{}",
            check.metric,
            share_below(check.score, check.wanted),
            percent_rounded(check.wanted),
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
            let mut fixes: Vec<&str> = Vec::new();
            for fault in of_kind.iter().take(SHOWN) {
                if !fixes.contains(&fault.fix.as_str()) {
                    fixes.push(&fault.fix);
                    let _ = writeln!(text, "    {}", fault.fix);
                }
            }
        }
    }
    text
}

fn answer(document: &DataQualityDocument) -> String {
    let rows = usize::try_from(document.observations.rows_checked).unwrap_or(usize::MAX);
    let rows = count(rows, "row", "rows");
    if document.faults.is_empty() {
        return format!(
            "The data can be used: nothing wrong found in the {rows} that the checks read.\n"
        );
    }
    if !document.passed {
        return format!(
            "Too little of the data can be used: of one value only {}, and {} is needed. The checks read {rows}.\n",
            share_below(document.score, document.wanted),
            percent_rounded(document.wanted)
        );
    }
    let whole = document.checks.iter().all(|check| check.score >= 1.0);
    match (perhaps_missing(&document.faults), whole) {
        (None, true) => format!("The data can be used. The checks read {rows}.\n"),
        (None, false) => format!(
            "The data can be used: enough is left of every value. The checks read {rows}.\n"
        ),
        (Some(times), true) => {
            format!("The data can be used if nothing is missing {times} The checks read {rows}.\n")
        }
        (Some(times), false) => format!(
            "The data can be used if nothing is missing {times} Enough is left of every value. The checks read {rows}.\n"
        ),
    }
}

/// The longest time that can be a hole and that no share counts, and how many more there
/// are: whoever reads only the first line must not miss it.
fn perhaps_missing(faults: &[DataFault]) -> Option<String> {
    let (_, longest, more) = longest_hole(faults)?;
    let (more, these) = match more {
        0 => (String::new(), "this time"),
        more => (format!(", and {more} more below"), "these times"),
    };
    Some(format!(
        "in {these}: {longest}{more}. taktsim cannot tell, and the percentages leave it out."
    ))
}

/// That time, in words `Weld state has no usable row from … to …`, and the number of others.
pub(super) fn longest_hole(faults: &[DataFault]) -> Option<(&DataFault, String, usize)> {
    let times = || {
        faults.iter().filter_map(|fault| {
            let what = match fault.kind.as_str() {
                "silence" => "has no usable row",
                "unchanged" => "does not change",
                _ => return None,
            };
            let time = (fault.seconds?, fault.from.as_ref()?, fault.to.as_ref()?);
            fault.worked_on.is_none().then_some((fault, what, time))
        })
    };
    // The first one of the longest.
    let (fault, what, (_, from, to)) = times().reduce(|a, b| if b.2.0 > a.2.0 { b } else { a })?;
    let words = format!(
        "{} {} {what} from {} to {}",
        fault.entity.as_deref().unwrap_or_default(),
        fault.signal.as_deref().unwrap_or_default(),
        to_the_second(from),
        to_the_second(to)
    );
    Some((fault, words, times().count() - 1))
}

/// An instant of the document without the fraction of its second, as the faults name it.
fn to_the_second(instant: &str) -> String {
    match instant.split_once('.') {
        Some((whole, rest)) => {
            format!(
                "{whole}{}",
                rest.trim_start_matches(|c: char| c.is_ascii_digit())
            )
        }
        None => instant.to_owned(),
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

/// The share that is left: with the decimals that show it where it is below the one
/// `wanted` and would round to it.
pub(crate) fn share_below(share: f64, wanted: f64) -> String {
    let rounded = percent_rounded(share);
    if share >= wanted || rounded != percent_rounded(wanted) {
        return rounded;
    }
    (1..MAX_DECIMALS)
        .map(|places| {
            (
                percent_places(share, places),
                percent_places(wanted, places),
            )
        })
        .find(|(share, wanted)| share != wanted)
        .map_or(rounded, |(share, _)| share)
}
