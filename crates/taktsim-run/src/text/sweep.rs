//! The text view of a sweep (ADR-0070 §5): one line per setting with its values and their
//! `±`, then in one sentence per value which setting is best and which cannot be told from
//! it, and the notes that say what this holds for. `--details` adds the ids, the difference
//! of every two settings and what the verdicts assume.

use std::fmt::Write as _;

use taktsim_units::{Ratio, SimDuration};

use super::Detail;
use super::numbers::{duration, half_width, number, percent, trimmed};
use super::what_if::{
    capitalized, change_name, kind_and_place, listed, named, nominal_note, push_new,
};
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
    parts.push(lines(without_a_value(response).chain(notes(document))));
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
    matches!(
        warning.type_name.as_str(),
        "sweep.not_judged" | "sweep.no_value"
    ) || super::run_says(warning)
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
pub(super) fn printed(unit: &str, x: Option<f64>, accuracy: &[Accuracy]) -> String {
    x.map_or_else(
        || "no value".to_owned(),
        |x| printed_with(unit, x, half_width(accuracy)),
    )
}

/// The same with the half-width `half`, if there is one.
pub(super) fn printed_with(unit: &str, x: f64, half: Option<f64>) -> String {
    let time = |x: f64| SimDuration::from_secs_f64(x).ok();
    match unit {
        "share" => {
            let ratio = |x: f64| Ratio::from_percent(100.0 * x).ok();
            ratio(x.abs()).map_or_else(
                || number(x, half),
                |share| signed(x, percent(share, half.and_then(ratio))),
            )
        }
        "s" => match time(x.abs()) {
            Some(length) => signed(x, duration(length, half.and_then(time))),
            None => format!("{} s", number(x, half)),
        },
        "items" | "orders" | "" | "1" => number(x, half),
        unit if unit.ends_with("/s") => number(x * 3600.0, half.map(|h| h * 3600.0)),
        unit => format!("{} {}", number(x, half), words::unit(unit)),
    }
}

/// The `size` of `x` with its minus, if it has one: none before a value that is rounded to
/// nothing.
fn signed(x: f64, size: String) -> String {
    if x < 0.0 {
        // Of a share without an error: between nothing and one percent less.
        if let Some(rest) = size.strip_prefix('<') {
            return format!(">-{rest}");
        }
        if let Some(rest) = size.strip_prefix('>') {
            return format!("<-{rest}");
        }
    }
    let value = size.split(" ± ").next().unwrap_or_default();
    if x < 0.0 && value.contains(|c| matches!(c, '1'..='9')) {
        format!("-{size}")
    } else {
        size
    }
}

/// One end of a value, as a person asks for it.
struct Asked<'d> {
    extreme: Option<&'d SweepExtreme>,
    most: &'static str,
    less: &'static str,
}

/// The ends of a value that are said: more parts per hour and a shorter time are what a
/// person looks for, of anything else both.
fn asked(row: &SweepRow) -> Vec<Asked<'_>> {
    let highest = Asked {
        extreme: row.highest.as_ref(),
        most: "highest",
        less: "lower",
    };
    let lowest = Asked {
        extreme: row.lowest.as_ref(),
        most: "lowest",
        less: "higher",
    };
    match kind_and_place(&row.metric).0 {
        "throughput" | "delivered" => vec![highest],
        "lead_time" => vec![lowest],
        _ => vec![highest, lowest],
    }
}

/// The sentences of a value, each once.
fn ends_of(document: &SweepDocument) -> impl Fn(&SweepRow) -> Vec<String> {
    move |row| {
        let mut all = Vec::new();
        for one in asked(row) {
            if let Some(line) = end(document, row, &one) {
                push_new(&mut all, line);
            }
        }
        all
    }
}

/// `Sink parts per hour is highest at 6; at 5 it is not significantly lower.` Of a setting
/// without a verdict it says so, and `None` if no two settings have one.
fn end(document: &SweepDocument, row: &SweepRow, asked: &Asked<'_>) -> Option<String> {
    let (most, less) = (asked.most, asked.less);
    let subject = named(&row.metric, &row.labels, &row.unit);
    let Some(extreme) = asked.extreme else {
        let mut verdicts = row.differences.iter().map(|d| d.verdict.as_str());
        return verdicts.any(|v| v != "not_judged").then(|| {
            format!(
                "For {subject} no setting is {most}: each that is judged is significantly {less} than another."
            )
        });
    };
    let setting = |at: &u32| document.settings.get(usize::try_from(*at).ok()?);
    let values = |of: &[u32]| -> Vec<String> {
        let finished = of.iter().filter_map(setting).filter(|s| has_result(s));
        finished.map(|s| s.value.clone()).collect()
    };
    let (level, not_judged) = (values(&extreme.level_with), values(&extreme.not_judged));
    let finished = document.settings.iter().filter(|s| has_result(s)).count();
    let that_finished = if finished < document.settings.len() {
        " that has a result"
    } else {
        ""
    };
    let others = finished > 1 + level.len() + not_judged.len();
    let same = row
        .differences
        .iter()
        .filter(|d| d.base == extreme.setting || d.other == extreme.setting)
        .filter(|d| d.verdict == "no_significant_difference")
        .all(|d| d.value == Some(0.0));
    if same && !others && not_judged.is_empty() {
        return Some(format!(
            "{} is the same at every setting{that_finished}.",
            capitalized(&subject)
        ));
    }
    let mut parts = Vec::new();
    if !level.is_empty() {
        let at = listed(&level, "and");
        parts.push(if same {
            format!("at {at} it is the same")
        } else {
            format!("at {at} it is not significantly {less}")
        });
    }
    if !not_judged.is_empty() {
        let at = listed(&not_judged, "and");
        parts.push(format!("at {at} the difference is not judged"));
    }
    let rest = if parts.is_empty() {
        format!(", and at every other setting{that_finished} it is {less}")
    } else {
        if others {
            parts.push(format!("at the others it is {less}"));
        }
        format!("; {}", parts.join(", "))
    };
    Some(format!(
        "{} is {most} at {}{rest}.",
        capitalized(&subject),
        setting(&extreme.setting)?.value
    ))
}

/// Whether a setting ran to its end, so that it is compared.
fn has_result(setting: &SweepSetting) -> bool {
    setting.complete && setting.failed.is_none()
}

/// Whether the table shows a value beyond the one that is said to be the best, although a
/// verdict puts it behind that one or another.
fn is_not_the_mean(row: &SweepRow, asked: &Asked<'_>) -> bool {
    let Some(best) = asked.extreme else {
        return false;
    };
    let of = |setting: u32| {
        let mut values = row.values.iter();
        values.find(|v| v.setting == setting).and_then(|v| v.value)
    };
    let Some(said) = of(best.setting) else {
        return false;
    };
    row.values.iter().any(|v| {
        let known = best.not_judged.contains(&v.setting);
        !known
            && v.value.is_some_and(|x| match asked.most {
                "highest" => x > said,
                _ => x < said,
            })
    })
}

/// What the sentences hold for.
fn notes(document: &SweepDocument) -> Vec<String> {
    let mut notes = Vec::new();
    let differences = || document.rows.iter().flat_map(|row| &row.differences);
    let rate = &document.error_rate;
    let level = trimmed(100.0 * (1.0 - rate.stated), 4);
    if rate.judged > 0 {
        notes.push(format!(
            "Every two settings were compared, {}; all these verdicts hold together {level} % sure. Each ± is {level} % sure on its own.",
            count(rate.judged, "difference", "differences")
        ));
        notes.extend(less_sure(document, &level));
        if differences().any(|d| d.verdict == "no_significant_difference") {
            notes.push(
                "Not significant does not mean equal: more seeds can tell them apart.".to_owned(),
            );
        }
    } else {
        let has = |d: &SweepDifference, why: &str| reasons(d).any(|(reason, _)| reason == why);
        if differences().any(|d| has(d, "no_random_draws")) {
            let note = if differences().all(|d| has(d, "no_random_draws")) {
                "The model draws no random numbers, so each difference is exact."
            } else {
                "The difference of two settings that draw no random numbers is exact."
            };
            notes.push(note.to_owned());
        }
        if differences().any(|d| has(d, "no_variation_observed")) {
            notes.push(
                "Where a value is the same at two settings, it is the same in every run."
                    .to_owned(),
            );
        }
    }
    notes.extend(why_not_judged(document));
    let mut ends = document
        .rows
        .iter()
        .flat_map(|row| asked(row).into_iter().map(move |one| (row, one)));
    if ends.any(|(row, one)| is_not_the_mean(row, &one)) {
        notes.push("Two settings are compared over the seeds and the time that both have, so the best one need not have the best value in the table.".to_owned());
    }
    let filling = || differences().filter(|d| holds_the_filling(d));
    if filling().next().is_some() {
        // As a what-if says it of a window it could not apply.
        let less_sure = if filling().any(|d| d.verdict_interval.is_some()) {
            ", and its verdict is less sure than it says"
        } else {
            ""
        };
        notes.push(format!("The runs kept no trace to count all settings from one time on, so a difference may still hold how the line filled up{less_sure}: run without --no-traces, or give a longer warm-up."));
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

/// Whether its settings could not be counted from one time on.
fn holds_the_filling(d: &SweepDifference) -> bool {
    matches!(
        d.claim_reason.as_deref(),
        Some("windows_differ" | "floor_not_applied")
    )
}

/// How many of the verdicts may be less sure than they say, in the words of a what-if. Those of
/// settings that could not be counted from one time on have a note of their own.
fn less_sure(document: &SweepDocument, level: &str) -> Option<String> {
    let differences = document.rows.iter().flat_map(|row| &row.differences);
    let nominal: Vec<Option<&str>> = differences
        .filter(|d| d.verdict_interval.is_some() && d.claim == "nominal")
        .filter(|d| !holds_the_filling(d))
        .map(|d| d.claim_reason.as_deref())
        .collect();
    nominal_note(
        &format!("{level} %"),
        document.error_rate.judged,
        u32::try_from(nominal.len()).unwrap_or(u32::MAX),
        nominal,
        ("difference", "differences"),
    )
}

/// What was asked for and no setting has, with what the metric has.
fn without_a_value(response: &SweepResponse) -> impl Iterator<Item = String> {
    let warnings = response.warnings.iter();
    warnings
        .filter(|warning| warning.type_name == "sweep.no_value")
        .map(|warning| {
            let there = warning.allowed.as_ref();
            let there = there.map_or_else(String::new, |rows| format!(" It has: {rows}."));
            format!("{}.{there}", capitalized(&warning.message))
        })
}

/// Why a difference has no interval: the word and what it means.
fn reasons(d: &SweepDifference) -> impl Iterator<Item = (&str, &str)> {
    d.accuracy
        .iter()
        .filter_map(|a| Some((a.reason.as_deref()?, a.detail.as_deref()?)))
}

/// Why some differences have no verdict, each reason once.
fn why_not_judged(document: &SweepDocument) -> Vec<String> {
    let mut notes = Vec::new();
    let differences = document.rows.iter().flat_map(|row| &row.differences);
    let single = document.needs_more_runs();
    if single {
        let note = if differences.clone().any(|d| d.verdict != "not_judged") {
            "A difference with a setting that has one run is not judged where that run draws random numbers: how much its value varies is unknown. Add --seed 1..20."
        } else {
            "No setting is judged better than another: with one run each, how much a value varies is unknown. Add --seed 1..20."
        };
        notes.push(note.to_owned());
    }
    for d in differences.filter(|d| d.verdict == "not_judged") {
        for (reason, detail) in reasons(d) {
            let fix = match reason {
                "single_replication" | "too_few_pairs" if single => continue,
                "no_spread" => " Run with more seeds.",
                _ => "",
            };
            push_new(
                &mut notes,
                format!("A difference is not judged where {detail}.{fix}"),
            );
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The page of `explain --view` rounds by itself: `viewer/test/amount.test.ts` has the same
    /// list.
    #[test]
    fn printed_is_what_the_page_says() {
        for (unit, x, half, text) in [
            ("items/s", 0.01595, Some(0.000_047_2), "57.42 ± 0.17"),
            ("items/s", 0.0152, None, "54.7"),
            ("items/s", -0.4, Some(0.05), "-1440 ± 180"),
            ("items", 0.0, None, "0"),
            ("items", 438.0, None, "438"),
            ("items", 0.0123, None, "0.012"),
            ("items", -0.01, Some(0.4), "0.0 ± 0.4"),
            ("share", 0.326, None, "33 %"),
            ("share", 0.004, None, "<1 %"),
            ("share", 0.7362, Some(0.0008), "73.62 ± 0.08 %"),
            ("share", -0.0123, Some(0.002), "-1.2 ± 0.2 %"),
            ("s", 212.41, Some(0.66), "3 min 32.4 s ± 0.7 s"),
            ("s", -27.0, Some(637.0), "0 s ± 10 min"),
            ("s", -210.0, Some(12.0), "-3 min 30 s ± 12 s"),
            ("s", 3630.0, Some(2.0), "1 h 0 min 30 s ± 2 s"),
            ("s", 9000.0, Some(700.0), "2 h 30 min ± 11 min 40 s"),
            ("s", 7384.0, None, "2 h 3 min"),
            ("s", 59.6, None, "1 min"),
            ("share", -0.004, None, ">-1 %"),
            ("share", -0.995, None, "<-99 %"),
            ("share", 0.625, None, "62 %"),
            ("items", 0.25, Some(0.5), "0.2 ± 0.5"),
            ("items", -250.0, Some(200.0), "-300 ± 200"),
            ("items", 1.0, Some(4e-15), "1.000000000000 ± 0.000000000000"),
            ("s", -1.800_000_000_000_003, Some(4e-15), "-1.8 s"),
            ("s", 1.0, None, "1.0 s"),
            ("s", 1.25, Some(0.04), "1.25 s ± 0.04 s"),
            ("s", 0.0123, None, "0.012 s"),
        ] {
            assert_eq!(printed_with(unit, x, half), text, "{unit} {x}");
        }
    }
}
