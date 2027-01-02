//! The text view of a calibration (ADR-0073 §5): the verdict in a sentence, what stands
//! against it, each fitted value before and after with its interval, and how the fitted model
//! compares with the periods held out. `--details` adds how the search went and every check.

use std::fmt::Write as _;

use taktsim_model::Override;
use taktsim_units::SimDuration;

use super::Detail;
use super::compare::{answer, notes as comparison_notes, sections};
use super::data_quality::longest_hole;
use super::numbers::{duration_plain, trimmed};
use super::run::columns;
use super::sweep::printed_with;
use super::what_if::{kind_and_place, listed};
use super::words::{self, Verdict};
use crate::calibrate::CalibrateResponse;
use crate::calibration_document::{CalibratedValue, CalibrationDocument, FittedPlaceEntry};
use crate::compare_advice::periods_word;
use crate::comparison::{ComparisonDocument, RowEntry};

/// The view of a calibration, for people: it may change in any release.
///
/// ```
/// use taktsim_run::{CalibrateResponse, text};
///
/// fn show(response: &CalibrateResponse) -> String {
///     text::calibrate(response, text::Detail::from_flag(false))
/// }
/// ```
#[must_use]
pub fn calibrate(response: &CalibrateResponse, detail: Detail) -> String {
    let document = &response.result;
    let mut parts = vec![
        lines([verdict(document)].into_iter().chain(cautions(document))),
        values(document),
        lines(untold(document)),
    ];
    for (judged, which) in [
        (&document.held_out_periods, "held out"),
        (&document.fitted_periods, "it was fitted to"),
    ] {
        parts.extend(judged.as_ref().map(|judged| compared(judged, which)));
    }
    parts.push(lines(next(response)));
    match detail {
        Detail::Plain => {}
        Detail::Full => parts.push(details(document)),
    }
    parts.retain(|part| !part.is_empty());
    parts.join("\n")
}

fn lines(all: impl IntoIterator<Item = String>) -> String {
    all.into_iter().map(|line| line + "\n").collect()
}

fn count(n: u32, one: &str, many: &str) -> String {
    words::count(usize::try_from(n).unwrap_or(usize::MAX), one, many)
}

/// The answer, in a sentence or two.
fn verdict(document: &CalibrationDocument) -> String {
    let (fitted, held_out) = (document.periods.fitted, document.periods.held_out);
    let both = format!("the {fitted} periods it was fitted to and the {held_out} held out");
    let runs = document.runs.search;
    match document.reason.as_deref() {
        None => format!("The fitted model matches the data on every value, on {both}."),
        Some("differs") => "The fitted model does not match the data: other numbers for these values are not enough to explain what was measured.".to_owned(),
        Some("at_bound") => "Nothing in the data contradicts the fitted model, but the interval of a value reaches a limit of `within`, so it can still be off.".to_owned(),
        Some("not_shown_within") => "Nothing in the data contradicts the fitted model, but the data are too few to show that it matches on every value, so it can still be off.".to_owned(),
        Some("not_told_apart") => {
            let names: Vec<String> = document
                .values
                .iter()
                .filter(|value| !value.told)
                .map(name)
                .collect();
            format!(
                "No fitted model: the data do not tell {}, so any number for {} would be a guess.",
                listed(&names, "and"),
                if names.len() == 1 { "it" } else { "them" }
            )
        }
        Some("budget") => format!(
            "No verdict: the budget ended the fit after {}. Give it more runs or more time.",
            count(runs, "run", "runs")
        ),
        Some("cancelled") => format!(
            "No verdict: it was stopped after {}.",
            count(runs, "run", "runs")
        ),
        Some("not_settled") => format!(
            "No verdict: the search still crept on after its 50 rounds ({}). More budget does not help; fewer values, or narrower limits in `within`, can.",
            count(runs, "run", "runs")
        ),
        Some(_) => format!("The fitted model could not be judged on {both}."),
    }
}

/// What everyone has to read beside the verdict.
fn cautions(document: &CalibrationDocument) -> Vec<String> {
    let mut all = Vec::new();
    if let Some((longest, more)) = longest_hole(&document.data.perhaps_wrong) {
        let more = match more {
            0 => String::new(),
            more => format!(" ({more} more: `taktsim check-data`)"),
        };
        all.push(format!(
            "Only the plant can say whether data are missing: {longest}{more}. If they are, the values are fitted to a plant that stood still."
        ));
    }
    let others = document
        .data
        .perhaps_wrong
        .iter()
        .filter(|fault| !matches!(fault.kind.as_str(), "silence" | "unchanged"))
        .count();
    if others > 0 {
        all.push(format!(
            "The data have {} that only the plant can judge: `taktsim check-data` names each.",
            words::count(others, "other oddity", "other oddities")
        ));
    }
    let at_limit: Vec<String> = document
        .values
        .iter()
        .filter(|value| value.reaches_limit && value.told)
        .map(name)
        .collect();
    if !at_limit.is_empty() && document.values.len() > 1 {
        all.push(format!(
            "The interval of {} reaches a limit, where the data no longer say much. Those of the other values may then be too narrow as well.",
            listed(&at_limit, "and")
        ));
    }
    all
}

/// `weld's cycle time`, or the first of several that changed together.
fn name(value: &CalibratedValue) -> String {
    let Some(first) = value.places.first() else {
        return String::new();
    };
    let more = match value.places.len() {
        1 => String::new(),
        n => format!(" and {} with it", n - 1),
    };
    match place_name(&first.path) {
        Some((component, what)) => format!("{component}'s {what}{more}"),
        None => format!("{}{more}", first.path),
    }
}

/// `weld` and `length of jam` for `components.weld.stops.jam.duration`.
fn place_name(path: &str) -> Option<(String, String)> {
    let segments = Override::parse(0, &format!("{path}=0"))
        .map(|set| set.segments().to_vec())
        .unwrap_or_default();
    let keys: Vec<&str> = segments.iter().map(String::as_str).collect();
    let [_, component, keys @ ..] = keys.as_slice() else {
        return None;
    };
    let what = match keys {
        ["cycle_time"] => "cycle time".to_owned(),
        ["inspection_time"] => "inspection time".to_owned(),
        ["setup", ..] => "changeover time".to_owned(),
        ["mtbf"] => "time between breakdowns".to_owned(),
        ["mttr"] => "repair time".to_owned(),
        ["stops", stop, "every"] => format!("work between two of {stop}"),
        ["stops", stop, "duration"] => format!("length of {stop}"),
        ["stops", stop, "duration", shape] => format!("spread of {stop} (`{shape}`)"),
        ["scrap_rate"] => "scrap".to_owned(),
        ["rework_rate"] => "rework".to_owned(),
        ["retest", "scrap_rate"] => "scrap after rework".to_owned(),
        ["retest", "rework_rate"] => "rework after rework".to_owned(),
        [key, variant] => {
            let what = key.trim_end_matches("_by_variant").replace('_', " ");
            format!("{what} of {variant}")
        }
        _ => return None,
    };
    Some(((*component).to_owned(), what))
}

/// `41.2s` as `41.2 s`, and a longer time as people say it.
fn plain(text: &str) -> String {
    match text.parse::<SimDuration>() {
        Ok(time) if time.as_secs_f64() >= 600.0 => duration_plain(time),
        Ok(time) => format!("{} s", trimmed(time.as_secs_f64(), 9)),
        Err(_) => text.replace('%', " %"),
    }
}

/// Each value before and after.
fn values(document: &CalibrationDocument) -> String {
    let mut table = Vec::new();
    for value in &document.values {
        for (i, place) in value.places.iter().enumerate() {
            let (change, interval) = match &place.size {
                Some(size) => (
                    format!("{} → {}", plain(&size.before), plain(&size.after)),
                    size.from
                        .as_ref()
                        .zip(size.to.as_ref())
                        .map(|(from, to)| (plain(from), plain(to))),
                ),
                None => (
                    format!("{} times as long", trimmed(value.factor, 3)),
                    value
                        .interval
                        .as_deref()
                        .and_then(|interval| match interval {
                            [from, to] => Some((trimmed(*from, 3), trimmed(*to, 3))),
                            _ => None,
                        }),
                ),
            };
            let said = match (value.told, interval) {
                (false, _) => "a guess: the data do not tell it".to_owned(),
                (true, Some((from, to))) => format!("between {from} and {to}"),
                (true, None) => String::new(),
            };
            let limit = match (value.told && value.reaches_limit, i) {
                (true, 0) => "reaches its limit".to_owned(),
                _ => String::new(),
            };
            let named = place_name(&place.path);
            let named =
                named.map_or_else(|| place.path.clone(), |(of, what)| format!("{of}: {what}"));
            table.push(vec![named, change, said, limit]);
        }
    }
    let mut text = String::new();
    for line in columns(&table, 3).lines() {
        let _ = writeln!(text, "  {}", line.trim_end());
    }
    text
}

/// What would tell the values that are not told.
fn untold(document: &CalibrationDocument) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for value in document.values.iter().filter(|value| !value.told) {
        let name = name(value);
        let said = match (&value.would_tell, &value.told_by, value.growth) {
            (Some(metric), _, _) => format!("A check of `{metric}` would tell {name}."),
            (None, None, _) => format!(
                "No check reacts to {name}: check something of its station, or leave it out of `fit`."
            ),
            (None, Some(_), Some(growth)) if growth <= taktsim_calibrate::MOST_GROWTH => format!(
                "The data rule out no number within the limits for {name}: fit more periods, or leave it out of `fit`."
            ),
            (None, Some(_), _) => format!(
                "Another value can make up for {name}: check something that only one of them changes, or fit one of them."
            ),
        };
        if !all.contains(&said) {
            all.push(said);
        }
    }
    all
}

/// The comparison with one part: all of it for the periods held out, and for the others only
/// what does not match.
fn compared(document: &ComparisonDocument, which: &str) -> String {
    let count = words::count(document.periods.len(), "period", periods_word(document));
    let all = which == "held out";
    let verdicts: &[Verdict] = if all {
        &Verdict::ALL
    } else {
        &[Verdict::DoesNotMatch, Verdict::CouldNotCheck]
    };
    let sections = sections(document, verdicts);
    if !all && sections.is_empty() {
        return String::new();
    }
    let mut text = format!("On the {count} {which}: {}{sections}", answer(document));
    if all {
        let notes = comparison_notes(document);
        if !notes.is_empty() {
            text.push('\n');
            text.push_str(&lines(notes));
        }
    }
    text
}

/// What was written, and where to go on.
fn next(response: &CalibrateResponse) -> Vec<String> {
    let document = &response.result;
    let mut all = Vec::new();
    match (&response.written, &response.model) {
        (Some(path), _) => all.push(format!("The fitted model is in {}.", path.display())),
        (None, Some(_)) => {
            all.push("The fitted model was not written: give a file with --out.".to_owned());
        }
        (None, None) => {}
    }
    if let Some(experiment) = &document.experiment {
        all.push(format!(
            "`taktsim compare {experiment}` with the same data and checks file shows every interval on the periods held out: --details"
        ));
    }
    all
}

fn row_words(row: &RowEntry) -> String {
    let code = row.code.map(|code| format!("code {code}"));
    let words = [&row.statistic, &row.factor, &row.label, &code];
    let words: Vec<&str> = words.into_iter().flatten().map(String::as_str).collect();
    if words.is_empty() {
        String::new()
    } else {
        format!(" {}", words.join(" "))
    }
}

/// How the search went, every check before and after, and what each value rests on.
fn details(document: &CalibrationDocument) -> String {
    let runs = &document.runs;
    let mut text = String::from("Details\n");
    let _ = writeln!(
        text,
        "search: {} ({} sets of values, {} runs); then {} runs with new seeds",
        document.search_ended, runs.rounds_of_runs, runs.search, runs.judging
    );
    if let (Some(before), Some(after)) = (document.score_before, document.score_after) {
        let _ = writeln!(
            text,
            "gap to the data, in standard errors on average: {} before, {} after (chance alone makes about 1)",
            trimmed(before, 1),
            trimmed(after, 1)
        );
    }
    let _ = writeln!(
        text,
        "data: {} % usable, {} % wanted",
        trimmed(document.data.score * 100.0, 1),
        trimmed(document.data.wanted * 100.0, 1)
    );
    let off = |score: Option<f64>| {
        score.map_or_else(String::new, |score| {
            format!(" ({} standard errors off)", trimmed(score, 1))
        })
    };
    for check in &document.checks {
        let (kind, place) = kind_and_place(&check.metric);
        let of = |x: f64| printed_with(&check.unit, x, None);
        let _ = writeln!(
            text,
            "  {kind}({place}){}: measured {}, model {} before{}, {} after{}",
            row_words(&check.row),
            of(check.measured),
            of(check.before),
            off(check.score_before),
            of(check.after),
            off(check.score_after)
        );
    }
    for value in &document.values {
        let _ = write!(
            text,
            "  {}: {} times as much",
            name(value),
            trimmed(value.factor, 4)
        );
        if let Some(by) = &value.told_by {
            let _ = write!(text, ", told by {}{}", by.metric, row_words(&by.row));
        }
        if let Some(stops) = value.from_lengths {
            let _ = write!(text, ", from {}", count(stops, "stop", "stops"));
        }
        if let Some(growth) = value.growth {
            let _ = write!(
                text,
                ", interval {} times as wide because of the others",
                trimmed(growth, 1)
            );
        }
        text.push('\n');
    }
    let places = || document.values.iter().flat_map(|value| &value.places);
    for place in places() {
        // A shape is in the value of the duration that changes with it.
        let whole = |other: &FittedPlaceEntry| {
            let rest = place.path.strip_prefix(&other.path);
            rest.is_some_and(|rest| rest.starts_with('.'))
        };
        if places().any(whole) {
            continue;
        }
        let _ = writeln!(text, "  --set '{}={}'", place.path, place.after);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_reads_in_plain_words() {
        for (path, said) in [
            ("components.weld.cycle_time", "weld: cycle time"),
            (
                "components.weld.cycle_time_by_variant.red",
                "weld: cycle time of red",
            ),
            (
                "components.weld.stops.jam.every",
                "weld: work between two of jam",
            ),
            (
                "components.weld.stops[\"foil jam\"].duration",
                "weld: length of foil jam",
            ),
            (
                "components.weld.stops.jam.duration.sigma",
                "weld: spread of jam (`sigma`)",
            ),
            (
                "components.test.retest.scrap_rate",
                "test: scrap after rework",
            ),
        ] {
            let (of, what) = place_name(path).unwrap();
            assert_eq!(format!("{of}: {what}"), said);
        }
        assert_eq!(plain("41.2s"), "41.2 s");
        assert_eq!(plain("2.1%"), "2.1 %");
        assert_eq!(plain("750"), "750");
    }
}
