//! The text view of a comparison (ADR-0049, ADR-0036 §8): the answer first, then one
//! row per value in plain words, grouped by what the comparison says of it, and the
//! notes a person needs to read them. `--details` adds the technical lines: the
//! metrics' names and units as in the document, each gap with its interval, what more
//! data would do, the rows not used and what the verdicts assume.

use std::fmt::Write as _;

use taktsim_units::SimDuration;

use super::Detail;
use super::numbers::{duration_rounded, percent_rounded, rounded};
use super::words::{self, Verdict, count, without_references};
use crate::compare::{fixed, row_text, threshold_text};
use crate::compare_advice;
use crate::comparison::{CheckEntry, ComparisonDocument, SideEntry};
use crate::diagnostic::Diagnostic;
use crate::result::AccuracyKind;

/// The warning every value the view prints under "can't tell yet" also gives.
const NOT_SHOWN_WITHIN: &str = "compare.not_shown_within";
/// A warning of a value whose measured shifts vary more than the model's.
const VARIES_MORE: &str = "compare.measured_varies_more";
/// A warning of a check whose shares compare over unequal totals.
const UNEQUAL_TOTALS: &str = "compare.unequal_totals";
/// What a value with no number shows.
const NONE: &str = "–";

/// The text view of a comparison, for a person (ADR-0049): the answer in one
/// sentence; the values grouped under "Doesn't match", "Couldn't check", "Can't tell
/// yet" and "Matches", each with the model's and the measured value in the units
/// people use; the notes that change what a value means; and, with
/// [`Detail::Full`], the technical lines. Every warning of the document is said here,
/// so a client prints none of them again (ADR-0049 §5).
///
/// ```
/// use taktsim_run::ComparisonDocument;
/// use taktsim_run::text::{Detail, comparison};
///
/// fn show(document: &ComparisonDocument) -> String { comparison(document, Detail::Plain) }
/// ```
#[must_use]
pub fn comparison(document: &ComparisonDocument, detail: Detail) -> String {
    let mut text = answer(document);
    let lines: Vec<(Verdict, [String; 5])> = document
        .checks
        .iter()
        .map(|e| (verdict(e), cells(e)))
        .collect();
    let widths = widths(lines.iter().map(|(_, cells)| cells));
    for wanted in Verdict::ALL {
        let mut section = lines.iter().filter(|(v, _)| *v == wanted).peekable();
        if section.peek().is_none() {
            continue;
        }
        let _ = write!(text, "\n{}\n", wanted.heading());
        for (_, cells) in section {
            text.push_str(&row(cells, &widths));
        }
    }
    let notes = notes(document);
    if !notes.is_empty() {
        text.push('\n');
        for note in notes {
            let _ = writeln!(text, "{note}");
        }
    }
    match detail {
        Detail::Plain => {
            text.push_str(
                "\nEvery interval, what more data would do, and what the comparison assumes: --details\n",
            );
        }
        Detail::Full => {
            text.push_str("\nDetails\n");
            text.push_str(&details(document));
        }
    }
    text
}

/// Whether the comparison view says `warning` itself: every warning a comparison
/// gives, so a client prints none of them again as text (ADR-0049 §5). With
/// `--format json`, stderr keeps them all.
///
/// ```
/// use taktsim_run::Diagnostic;
/// use taktsim_run::text::comparison_says;
///
/// assert!(comparison_says(&Diagnostic::warning("compare.not_shown_within", "…")));
/// assert!(!comparison_says(&Diagnostic::warning("run.seed_unused", "…")));
/// ```
#[must_use]
pub fn comparison_says(warning: &Diagnostic) -> bool {
    warning.type_name.starts_with("compare.")
}

/// What the comparison says of `entry`.
fn verdict(entry: &CheckEntry) -> Verdict {
    Verdict::of(&entry.verdict, entry.shown_within_threshold)
}

/// The answer, from the document's counts: one sentence, then a blank line.
fn answer(document: &ComparisonDocument) -> String {
    let c = &document.counts;
    let total = to_usize(c.agrees + c.differs + c.not_judged);
    let (differs, not_judged, not_shown) = (
        to_usize(c.differs),
        to_usize(c.not_judged),
        to_usize(c.agrees_not_shown),
    );
    let of = |n: usize| format!("{n} of {}", count(total, "value", "values"));
    let sentence = if differs > 0 && not_judged > 0 {
        format!(
            "The model does not match the data on {}, and {not_judged} could not be checked.",
            of(differs)
        )
    } else if differs > 0 {
        format!("The model does not match the data on {}.", of(differs))
    } else if not_judged > 0 {
        format!(
            "{} could not be checked, so the comparison does not pass.",
            capitalized(&of(not_judged))
        )
    } else if not_shown > 0 {
        format!(
            "Nothing in the data contradicts the model, but the data are too few to tell for {}.",
            of(not_shown)
        )
    } else if total == 1 {
        "The model matches the data on the one value checked.".to_owned()
    } else {
        format!("The model matches the data on all {total} values.")
    };
    format!("{sentence}\n")
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A count of the document as a count of values.
fn to_usize(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// The kind of a metric and what it is of: `throughput(sink)` is (`throughput`,
/// `sink`), `wip()` (`wip`, `line`).
fn kind_and_place(metric: &str) -> (&str, &str) {
    match metric.split_once('(') {
        Some((kind, rest)) => {
            let place = rest.trim_end_matches(')');
            (kind, if place.is_empty() { "line" } else { place })
        }
        None => (metric, "line"),
    }
}

/// What a value is, in plain words: a state share's states, or the metric's words; a
/// metric without words is named as the document names it.
fn what(entry: &CheckEntry) -> String {
    let (kind, _) = kind_and_place(&entry.metric);
    if kind == "state_shares" {
        return match &entry.row.states {
            Some(states) => states
                .iter()
                .map(|s| words::state(s))
                .collect::<Vec<_>>()
                .join(" or "),
            None => row_text(&entry.row).trim_start().to_owned(),
        };
    }
    let row = entry
        .row
        .statistic
        .as_deref()
        .or(entry.row.factor.as_deref());
    words::metric(kind, row).unwrap_or_else(|| {
        let named = format!("{}{}", entry.metric, row_text(&entry.row));
        if entry.unit.ends_with("/s") {
            format!("{named}, per hour")
        } else {
            named
        }
    })
}

/// The cells of a value's row: where, what, the model's value, the measured value,
/// and a remark: why it was not checked, or, for a value that cannot tell yet, that
/// its gap is over the threshold.
fn cells(entry: &CheckEntry) -> [String; 5] {
    let (_, place) = kind_and_place(&entry.metric);
    let why = match verdict(entry) {
        Verdict::CouldNotCheck => {
            words::not_checked(entry.reason.as_deref().unwrap_or("no interval")).to_owned()
        }
        // The gap itself is beyond the threshold: more data could rather show that it
        // does not match.
        Verdict::CannotTellYet
            if entry
                .gap
                .as_ref()
                .is_some_and(|g| g.value.abs() > entry.threshold.value) =>
        {
            "gap over the threshold".to_owned()
        }
        Verdict::CannotTellYet | Verdict::DoesNotMatch | Verdict::Matches => String::new(),
    };
    [
        place.to_owned(),
        what(entry),
        format!("model {}", value(&entry.unit, &entry.simulated)),
        format!("measured {}", value(&entry.unit, &entry.measured)),
        why,
    ]
}

/// The half-width of a side's interval, if it has one above zero.
fn half_width(side: &SideEntry) -> Option<f64> {
    side.accuracy.iter().find_map(|a| match &a.kind {
        AccuracyKind::Sampling(interval)
            if interval.half_width > 0.0 && interval.half_width.is_finite() =>
        {
            Some(interval.half_width)
        }
        AccuracyKind::Sampling(_)
        | AccuracyKind::None { .. }
        | AccuracyKind::Censored { .. }
        | AccuracyKind::PartlyUndefined { .. }
        | AccuracyKind::IdealTimeNotStated { .. }
        | AccuracyKind::Unknown { .. } => None,
    })
}

/// A side's value in the units people use, rounded to the digits its interval allows
/// (ADR-0049 §3): a share in percent, a time in minutes and seconds, a rate per hour.
fn value(unit: &str, side: &SideEntry) -> String {
    let Some(x) = side.value else {
        return NONE.to_owned();
    };
    let hw = half_width(side);
    match unit {
        "share" => percent_rounded(x),
        "s" => match SimDuration::from_secs_f64(x) {
            Ok(time) => duration_rounded(time, hw.and_then(|h| SimDuration::from_secs_f64(h).ok())),
            Err(_) => format!("{} s", rounded(x, hw)),
        },
        "items" | "" | "1" => rounded(x, hw),
        unit if unit.ends_with("/s") => rounded(x * 3600.0, hw.map(|h| h * 3600.0)),
        unit => format!("{} {unit}", rounded(x, hw)),
    }
}

/// The width of each column but the last, over every row.
fn widths<'a>(rows: impl Iterator<Item = &'a [String; 5]>) -> [usize; 4] {
    let mut widths = [0; 4];
    for cells in rows {
        for (width, cell) in widths.iter_mut().zip(cells) {
            *width = (*width).max(cell.chars().count());
        }
    }
    widths
}

/// One row, its columns aligned, without trailing spaces.
fn row(cells: &[String; 5], widths: &[usize; 4]) -> String {
    let mut line = String::from("  ");
    for (cell, width) in cells.iter().zip(widths) {
        line.push_str(cell);
        for _ in cell.chars().count()..*width {
            line.push(' ');
        }
        line.push_str("   ");
    }
    line.push_str(&cells[4]);
    let mut line = line.trim_end().to_owned();
    line.push('\n');
    line
}

/// The notes a person needs to read the values: an ideal time taken from the model's
/// own mean, each warning of the comparison in plain words, how much data was not
/// used, and what more data would do for the values that cannot tell yet.
fn notes(document: &ComparisonDocument) -> Vec<String> {
    let mut notes = Vec::new();
    let mut ideal: Vec<&str> = Vec::new();
    for entry in &document.checks {
        let stated = entry
            .simulated
            .accuracy
            .iter()
            .any(|a| matches!(a.kind, AccuracyKind::IdealTimeNotStated { .. }));
        let (_, place) = kind_and_place(&entry.metric);
        if stated && !ideal.contains(&place) {
            ideal.push(place);
        }
    }
    for place in ideal {
        notes.push(format!(
            "No ideal cycle time is stated for {place}, so its performance is measured against its own average time: about 100 % by construction, with no speed losses counted. State `ideal_cycle_time` to count them."
        ));
    }
    for warning in &document.warnings {
        if let Some(note) = warning_note(document, warning) {
            push_new(&mut notes, note);
        }
    }
    let o = &document.against.observations;
    if o.unused > 0 {
        notes.push(format!(
            "{} of {} rows of the data were not used.",
            o.unused, o.rows
        ));
    }
    let not_shown = to_usize(document.counts.agrees_not_shown);
    if not_shown > 0 {
        notes.push(format!(
            "More data would decide the \"can't tell yet\" {}.",
            if not_shown == 1 { "line" } else { "lines" }
        ));
    }
    notes
}

fn push_new(list: &mut Vec<String>, note: String) {
    if !list.contains(&note) {
        list.push(note);
    }
}

/// A warning in plain words; none for `compare.not_shown_within`, whose values the
/// view prints under "can't tell yet". A warning this build does not know is its
/// message, without references.
fn warning_note(document: &ComparisonDocument, warning: &Diagnostic) -> Option<String> {
    let value = |e: &CheckEntry| format!("{}{}: ", e.metric, row_text(&e.row));
    match warning.type_name.as_str() {
        NOT_SHOWN_WITHIN => None,
        VARIES_MORE => Some(
            match document
                .checks
                .iter()
                .find(|e| warning.message.starts_with(&value(e)))
            {
                Some(e) => {
                    let (_, place) = kind_and_place(&e.metric);
                    format!(
                        "{place}, {}: the measured shifts vary more than the model's, so the model may be missing something that varies, such as a product mix or a stop.",
                        what(e)
                    )
                }
                None => without_references(&warning.message),
            },
        ),
        UNEQUAL_TOTALS => Some(
            match document
                .checks
                .iter()
                .find(|e| warning.message.starts_with(&format!("{}: ", e.metric)))
            {
                Some(e) => {
                    let (_, place) = kind_and_place(&e.metric);
                    format!(
                        "{place}: the data leave out the time of the codes the checks ignore, while the model counts it, so its shares are compared over different totals."
                    )
                }
                None => without_references(&warning.message),
            },
        ),
        _ => Some(without_references(&warning.message)),
    }
}

/// The technical lines (`--details`): what was compared, each value with its metric's
/// name, the values in the document's units, the gap with its interval, the verdict
/// and, for a value that cannot tell yet, what more data would do; the codes zero on
/// both sides; the rows used and not used; the warnings the plain notes reword; and
/// what the verdicts assume.
fn details(document: &ComparisonDocument) -> String {
    let mut text = String::new();
    let periods = compare_advice::periods_word(document);
    let _ = writeln!(
        text,
        "compared {} ({}) with {} rows over {} {periods}",
        document.compared.id,
        count(to_usize(document.compared.replications), "run", "runs"),
        document.against.observations.rows,
        document.periods.len()
    );
    let mut zeros: Vec<(String, usize)> = Vec::new();
    for (i, entry) in document.checks.iter().enumerate() {
        if zero_on_both_sides(entry) {
            // `3 (down)`, or `6, 8 (off)` for a row of several codes (ADR-0046).
            let row = row_text(&entry.row);
            let row = row.trim_start();
            let codes = entry.row.codes.as_ref().map_or(1, Vec::len);
            zeros.push((
                row.strip_prefix("codes ")
                    .or_else(|| row.strip_prefix("code "))
                    .unwrap_or(row)
                    .to_owned(),
                codes,
            ));
            flush_zeros(&mut text, &mut zeros, document.checks.get(i + 1), entry);
            continue;
        }
        text.push_str(&detail_line(entry));
        flush_zeros(&mut text, &mut zeros, document.checks.get(i + 1), entry);
    }
    let o = &document.against.observations;
    let _ = writeln!(
        text,
        "rows: {} used, {} unused of {}",
        o.used, o.unused, o.rows
    );
    for group in &document.unused {
        let _ = writeln!(
            text,
            "  {} rows {}: {} {} (rows {} to {}){}",
            group.count,
            group.reason,
            group.entity,
            group.signal,
            group.first_row,
            group.last_row,
            group
                .label
                .as_ref()
                .map_or_else(String::new, |l| format!(", {l}"))
        );
    }
    let reworded: Vec<&Diagnostic> = document
        .warnings
        .iter()
        .filter(|w| w.type_name != NOT_SHOWN_WITHIN)
        .collect();
    if !reworded.is_empty() {
        let _ = writeln!(text, "warnings:");
        for warning in reworded {
            let _ = writeln!(text, "  - {}", without_references(&warning.message));
        }
    }
    if !document.error_rate.assumes.is_empty() {
        let _ = writeln!(text, "assumes:");
        for assumption in &document.error_rate.assumes {
            let _ = writeln!(text, "  - {}", without_references(assumption));
        }
    }
    // Shown, not judged (ADR-0037 §10): in the JSON document, not here.
    if document.checks.iter().any(|e| e.per_shift.is_some()) {
        let _ = writeln!(
            text,
            "each value per shift: with --format json, in checks[].per_shift"
        );
    }
    text
}

/// One value's technical line: its metric's name and row, both values in the
/// document's unit, the gap with its interval, and the verdict with its reason.
fn detail_line(entry: &CheckEntry) -> String {
    let number = |v: Option<f64>| v.map_or_else(|| "undefined".to_owned(), fixed);
    let threshold = threshold_text(&entry.threshold, &entry.unit);
    let said = match verdict(entry) {
        Verdict::Matches => format!("matches: shown within {threshold}"),
        Verdict::CannotTellYet => format!(
            "can't tell yet: {}; {}",
            compare_advice::not_shown(entry, &threshold),
            compare_advice::more_data(entry).text
        ),
        Verdict::DoesNotMatch => format!("doesn't match: beyond {threshold}"),
        Verdict::CouldNotCheck => format!(
            "couldn't check: {}",
            entry.reason.as_deref().unwrap_or("no interval")
        ),
    };
    let gap = entry.gap.as_ref().map_or_else(String::new, |g| {
        g.half_width.map_or_else(
            || format!(", gap {}", fixed(g.value)),
            |h| format!(", gap {} ± {}", fixed(g.value), fixed(h)),
        )
    });
    format!(
        "  {}{}: model {}, measured {} {}{gap}: {said}\n",
        entry.metric,
        row_text(&entry.row),
        number(entry.simulated.value),
        number(entry.measured.value),
        entry.unit
    )
}

/// Whether `entry` is a share whose simulated and measured values are both exactly
/// zero, and which agrees: a state neither side was ever in.
fn zero_on_both_sides(entry: &CheckEntry) -> bool {
    entry.row.code.is_some()
        && entry.verdict == "agrees"
        && entry.simulated.value == Some(0.0)
        && entry.measured.value == Some(0.0)
}

/// Whether `next`, the value after `entry`, belongs to the same check: the same metric
/// and data, and a later code. Two checks of one metric each get their own line.
fn same_check(entry: &CheckEntry, next: &CheckEntry) -> bool {
    next.metric == entry.metric
        && next.data == entry.data
        && matches!((entry.row.code, next.row.code), (Some(a), Some(b)) if b > a)
}

/// Writes the codes collected in `zeros` as one line, once `entry` is the last value
/// of its check (`next` is of another check, or there is none).
fn flush_zeros(
    text: &mut String,
    zeros: &mut Vec<(String, usize)>,
    next: Option<&CheckEntry>,
    entry: &CheckEntry,
) {
    if zeros.is_empty() || next.is_some_and(|n| same_check(entry, n)) {
        return;
    }
    let codes: usize = zeros.iter().map(|(_, n)| n).sum();
    let (word, verb) = if codes == 1 {
        ("code", "is")
    } else {
        ("codes", "are")
    };
    // A row of several codes has commas of its own: then rows are kept apart by `; `.
    let several = zeros.iter().any(|(_, n)| *n > 1);
    let rows: Vec<&str> = zeros.iter().map(|(row, _)| row.as_str()).collect();
    let _ = writeln!(
        text,
        "  {}: {word} {} {verb} 0 on both sides",
        entry.metric,
        rows.join(if several { "; " } else { ", " })
    );
    zeros.clear();
}

#[cfg(test)]
mod tests {
    use super::{kind_and_place, row};

    #[test]
    fn a_metric_names_its_place() {
        assert_eq!(kind_and_place("throughput(sink)"), ("throughput", "sink"));
        assert_eq!(kind_and_place("wip()"), ("wip", "line"));
        assert_eq!(kind_and_place("items_alive"), ("items_alive", "line"));
    }

    #[test]
    fn a_row_has_no_trailing_spaces() {
        let cells = [
            "weld".to_owned(),
            "working".to_owned(),
            "model 68 %".to_owned(),
            "measured 82 %".to_owned(),
            String::new(),
        ];
        assert_eq!(
            row(&cells, &[4, 17, 10, 13]),
            "  weld   working             model 68 %   measured 82 %\n"
        );
    }
}
