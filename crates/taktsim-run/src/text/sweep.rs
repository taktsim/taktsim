//! The text view of a sweep (ADR-0070 §5): one line per setting with its values and their
//! `±`, then in one sentence per value which setting is best and which cannot be told from
//! it, and the notes that say what this holds for. `--details` adds the ids, the difference
//! of every two settings and what the verdicts assume.

use std::fmt::Write as _;

use taktsim_units::{Ratio, SimDuration};

use super::Detail;
use super::numbers::{duration, half_width, number, percent, trimmed};
use super::what_if::{capitalized, change_name, kind_and_place, listed, named, push_new};
use super::words;
use crate::diagnostic::Diagnostic;
use crate::result::Accuracy;
use crate::sweep::SweepResponse;
use crate::sweep_document::{SweepDifference, SweepDocument, SweepExtreme, SweepRow, SweepSetting};

/// The view of a sweep, for people: it may change in any release.
///
/// ```
/// use taktsim_run::{SweepResponse, text};
///
/// fn show(response: &SweepResponse) -> String {
///     text::sweep(response, text::Detail::from_flag(false))
/// }
/// ```
#[must_use]
pub fn sweep(response: &SweepResponse, detail: Detail) -> String {
    let document = &response.result;
    let mut parts = vec![head(document), table(document)];
    parts.push(lines(
        rows(document).into_iter().flat_map(ends_of(document)),
    ));
    parts.push(lines(notes(document)));
    match detail {
        Detail::Plain => {}
        Detail::Full => parts.push(details(document)),
    }
    parts.retain(|part| !part.is_empty());
    parts.join("\n")
}

/// Whether the plain view says this warning itself.
///
/// ```
/// use taktsim_run::{Diagnostic, text};
///
/// assert!(text::sweep_says(&Diagnostic::warning("sweep.not_judged", "…")));
/// ```
#[must_use]
pub fn sweep_says(warning: &Diagnostic) -> bool {
    warning.type_name == "sweep.not_judged" || super::run_says(warning)
}

fn lines(all: impl IntoIterator<Item = String>) -> String {
    all.into_iter().map(|line| line + "\n").collect()
}

fn count(n: u32, one: &str, many: &str) -> String {
    words::count(usize::try_from(n).unwrap_or(usize::MAX), one, many)
}

/// The rows, the parts per hour first: what a person asks a line about before all else.
fn rows(document: &SweepDocument) -> Vec<&SweepRow> {
    let (first, rest): (Vec<_>, Vec<_>) = document
        .rows
        .iter()
        .partition(|row| kind_and_place(&row.metric).0 == "throughput");
    first.into_iter().chain(rest).collect()
}

/// `Pallets count at 5 settings, 20 runs each.`
fn head(document: &SweepDocument) -> String {
    let runs: Vec<u32> = document
        .settings
        .iter()
        .filter(|setting| setting.failed.is_none())
        .map(|setting| setting.replications)
        .collect();
    let each = match runs.iter().min().zip(runs.iter().max()) {
        Some((least, most)) if least == most => {
            format!("{} each", count(*least, "run", "runs"))
        }
        Some((least, most)) => format!("{least} to {most} runs each"),
        None => "no run".to_owned(),
    };
    format!(
        "{} at {}, {each}.\n",
        capitalized(&change_name(&document.path)),
        words::count(document.settings.len(), "setting", "settings"),
    )
}

/// One line per setting: its values, or why it has none.
fn table(document: &SweepDocument) -> String {
    let mut header = vec![change_name(&document.path)];
    header.extend(
        rows(document)
            .iter()
            .map(|row| named(&row.metric, &row.labels, &row.unit)),
    );
    let mut table = vec![header];
    for (at, setting) in document.settings.iter().enumerate() {
        let mut cells = vec![setting.value.clone()];
        if setting.failed.is_none() {
            cells.extend(rows(document).iter().map(|row| {
                let here = |value: &&crate::SweepValue| usize::try_from(value.setting) == Ok(at);
                row.values.iter().find(here).map_or_else(
                    || "no value".to_owned(),
                    |value| printed(&row.unit, value.value, &value.accuracy),
                )
            }));
        }
        table.push(cells);
    }
    let columns = document.rows.len() + 1;
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            let cells = table.iter().filter_map(|line| line.get(column));
            cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
        })
        .collect();
    let mut text = String::new();
    let said = std::iter::once(None).chain(document.settings.iter().map(Some));
    for (cells, setting) in table.iter().zip(said) {
        let mut line = String::new();
        for (cell, width) in cells.iter().zip(&widths) {
            let _ = write!(line, "  {cell:<width$}");
        }
        if let Some(why) = setting.and_then(remark) {
            let _ = write!(line, "  {why}");
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

/// What a setting's line says beside its values.
fn remark(setting: &SweepSetting) -> Option<String> {
    match &setting.failed {
        Some(failed) => Some(format!(
            "no result: {}",
            words::without_references(&failed.message)
        )),
        None if setting.complete => None,
        None => Some("(cut short)".to_owned()),
    }
}

/// A value with its `±`, in the units people use.
fn printed(unit: &str, x: Option<f64>, accuracy: &[Accuracy]) -> String {
    let Some(x) = x else {
        return "no value".to_owned();
    };
    let half = half_width(accuracy);
    let time = |x: f64| SimDuration::from_secs_f64(x).ok();
    match unit {
        "share" => {
            let ratio = |x: f64| Ratio::from_percent(100.0 * x).ok();
            ratio(x).map_or_else(
                || number(x, half),
                |share| percent(share, half.and_then(ratio)),
            )
        }
        "s" => match time(x.abs()) {
            Some(length) => {
                let sign = if x < 0.0 { "-" } else { "" };
                format!("{sign}{}", duration(length, half.and_then(time)))
            }
            None => format!("{} s", number(x, half)),
        },
        "items" | "orders" | "" | "1" => number(x, half),
        unit if unit.ends_with("/s") => number(x * 3600.0, half.map(|h| h * 3600.0)),
        unit => format!("{} {}", number(x, half), words::unit(unit)),
    }
}

/// The sentences of a value: more parts per hour and a shorter time are what a person
/// looks for, of anything else both ends.
fn ends_of(document: &SweepDocument) -> impl Fn(&SweepRow) -> Vec<String> {
    move |row| {
        let highest = || end(document, row, row.highest.as_ref(), "highest", "lower");
        let lowest = || end(document, row, row.lowest.as_ref(), "lowest", "higher");
        let ends = match kind_and_place(&row.metric).0 {
            "throughput" | "delivered" => vec![highest()],
            "lead_time" => vec![lowest()],
            _ => vec![highest(), lowest()],
        };
        ends.into_iter().flatten().collect()
    }
}

/// `Sink parts per hour is highest at 6; at 5 it is not significantly lower.`
fn end(
    document: &SweepDocument,
    row: &SweepRow,
    extreme: Option<&SweepExtreme>,
    most: &str,
    less: &str,
) -> Option<String> {
    let extreme = extreme?;
    let value = |setting: u32| {
        let setting = usize::try_from(setting).ok()?;
        document.settings.get(setting).map(|s| s.value.clone())
    };
    let subject = named(&row.metric, &row.labels, &row.unit);
    let level: Vec<String> = extreme
        .level_with
        .iter()
        .filter_map(|s| value(*s))
        .collect();
    let compared = |d: &&SweepDifference| d.base == extreme.setting || d.other == extreme.setting;
    let same = row
        .differences
        .iter()
        .filter(compared)
        .filter(|d| d.verdict == "no_significant_difference")
        .all(|d| d.value == Some(0.0));
    let others = row
        .differences
        .iter()
        .filter(compared)
        .filter(|d| d.verdict != "not_judged")
        .count();
    let rest = if level.is_empty() {
        format!(", and at every other setting it is {less}")
    } else if same && level.len() == others {
        return Some(format!(
            "{} is the same at every setting.",
            capitalized(&subject)
        ));
    } else {
        let at = listed(&level, "and");
        let level_is = if same {
            format!("at {at} it is the same")
        } else {
            format!("at {at} it is not significantly {less}")
        };
        if level.len() == others {
            format!("; {level_is}")
        } else {
            format!("; {level_is}, at the others it is {less}")
        }
    };
    Some(format!(
        "{} is {most} at {}{rest}.",
        capitalized(&subject),
        value(extreme.setting)?
    ))
}

/// What the sentences hold for.
fn notes(document: &SweepDocument) -> Vec<String> {
    let mut notes = Vec::new();
    let differences = || document.rows.iter().flat_map(|row| &row.differences);
    let judged = differences().any(|d| d.verdict != "not_judged");
    let rate = &document.error_rate;
    let level = trimmed(100.0 * (1.0 - rate.stated), 4);
    if rate.judged > 0 {
        notes.push(format!(
            "Every two settings were compared, {}; all these verdicts hold together {level} % sure. Each ± is {level} % sure on its own.",
            count(rate.judged, "difference", "differences")
        ));
        if differences().any(|d| d.verdict == "no_significant_difference") {
            notes.push(
                "Not significant does not mean equal: more seeds can tell them apart.".to_owned(),
            );
        }
    } else if judged {
        notes.push("The model draws no random numbers, so each difference is exact.".to_owned());
    } else if differences().next().is_some() {
        notes.push(
            "No setting is judged better than another: with one run each, how much a value varies is unknown. Add --seed 1..20.".to_owned(),
        );
    }
    let reasons = differences().filter_map(|d| d.claim_reason.as_deref());
    for reason in reasons {
        if matches!(reason, "windows_differ" | "floor_not_applied") {
            push_new(&mut notes, "The runs kept no trace to count all settings from one time on, so a difference may still hold how the line filled up: run without --no-traces, or give a longer warm-up.".to_owned());
        }
    }
    if document
        .settings
        .iter()
        .any(|s| s.failed.is_none() && !s.complete)
    {
        notes.push("A setting that was cut short is compared with no other.".to_owned());
    }
    notes
}

/// The technical lines (`--details`).
fn details(document: &SweepDocument) -> String {
    let mut text = String::from("Details\n");
    for setting in &document.settings {
        let kept = setting.id.as_deref().unwrap_or("not kept");
        let _ = writeln!(text, "  {} = {}: {kept}", document.path, setting.value);
    }
    let value = |setting: u32| {
        usize::try_from(setting)
            .ok()
            .and_then(|at| document.settings.get(at))
            .map_or("", |s| s.value.as_str())
    };
    for row in rows(document) {
        let _ = writeln!(text, "  {}", named(&row.metric, &row.labels, &row.unit));
        for d in &row.differences {
            let half = d.accuracy.iter().find_map(|a| a.interval.as_ref());
            let own = half.map_or_else(String::new, |i| format!(" ± {}", i.half_width));
            let size = d.value.map_or("no value".to_owned(), |x| x.to_string());
            let _ = writeln!(
                text,
                "    {} → {}: {size}{own} {}, {}",
                value(d.base),
                value(d.other),
                row.unit,
                d.verdict
            );
        }
    }
    for line in &document.error_rate.assumes {
        let _ = writeln!(text, "  assumes: {line}");
    }
    text
}
