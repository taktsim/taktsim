//! The text view of what each stop of a day cost (ADR-0077 §7): what is missing beside the
//! stops, each stop with its cost, what they cost together, and what this holds for.

use std::fmt::Write as _;

use taktsim_units::SimDuration;

use super::numbers::{duration_plain, fixed, number, trimmed};
use super::run::columns;
use super::sweep::printed_with;
use super::what_if::listed;
use super::words::count;
use crate::comparison::CheckEntry;
use crate::stop_costs::OUTSIDE_DAY;
use crate::stop_costs_document::{CarriedStop, DayParts, StopCost, StopCostsDocument};

/// What a stop of a day cost, for people: it may change in any release.
///
/// ```
/// use taktsim_run::{StopCostsDocument, text};
///
/// fn show(document: &StopCostsDocument) -> String { text::stop_costs(document) }
/// ```
#[must_use]
pub fn stop_costs(document: &StopCostsDocument) -> String {
    let mut parts = vec![head(document), answer(document), table(document)];
    parts.push(lines(&sums(document)));
    parts.push(lines(&notes(document)));
    parts.retain(|part| !part.is_empty());
    parts.join("\n")
}

fn lines(sentences: &[String]) -> String {
    sentences.iter().fold(String::new(), |mut text, line| {
        let _ = writeln!(text, "{line}");
        text
    })
}

/// A number of parts, to a tenth where it is not whole.
fn parts(x: f64) -> String {
    trimmed(x, 1)
}

/// The same with its tenth always, for a column.
fn tenth(x: f64) -> String {
    fixed(x, 1)
}

fn part_or_parts(x: f64) -> &'static str {
    if parts(x) == "1" { "part" } else { "parts" }
}

/// What was made, and what the model makes with the same stops.
fn head(document: &StopCostsDocument) -> String {
    let stops = match document.stops.len() {
        0 if document.warnings.iter().any(|w| w.type_name == OUTSIDE_DAY) => {
            "no stop is recorded in its working time".to_owned()
        }
        0 if document.from_before.is_empty() => "no stop is recorded".to_owned(),
        0 => "no stop began".to_owned(),
        n => format!("{} recorded", count(n, "stop is", "stops are")),
    };
    let mut text = match document.counted.parts {
        Some(made) => format!(
            "On {} the line made {} {}, and {stops}.",
            document.day,
            parts(made),
            part_or_parts(made)
        ),
        None => format!(
            "On {} {stops}, and the data do not count what the line made.",
            document.day
        ),
    };
    if let Some(made) = document.replayed.parts {
        let _ = write!(
            text,
            " With the same stops the model makes {}.",
            parts(made)
        );
    }
    text.push('\n');
    text
}

fn answer(document: &StopCostsDocument) -> String {
    let (Some(missing), Some(usual)) = (&document.missing, &document.usual_gap) else {
        return cannot_tell(document);
    };
    let usually = if usual.parts < 0.0 {
        format!(
            "usually it makes {} more than the model",
            parts(-usual.parts)
        )
    } else {
        format!(
            "usually it makes {} less than the model",
            parts(usual.parts)
        )
    };
    let (more, between) = (missing.value.abs(), interval(missing, missing.value < 0.0));
    match document.answer.as_str() {
        "missing" => format!(
            "{} {} are missing beside these stops, more than usual{between}; {usually}. Look first for a stop that nobody wrote down, then for slower cycles and missing people.\n",
            parts(more),
            part_or_parts(more),
        ),
        "more_than_explained" => format!(
            "The line made {} {} more than the stops and a usual day explain{between}; {usually}. Look first for a stop that was shorter than written down.\n",
            parts(more),
            part_or_parts(more),
        ),
        _ => format!(
            "These stops explain the day. Beside them the line made {} {} {} than usual, which may be chance{between}; {usually}.\n",
            parts(more),
            part_or_parts(more),
            if missing.value < 0.0 { "more" } else { "less" },
        ),
    }
}

/// ` (95 %: 11 to 27)`, with the ends turned round for a value shown without its minus.
fn interval(value: &DayParts, turned: bool) -> String {
    let (Some(lower), Some(upper)) = (value.lower, value.upper) else {
        return String::new();
    };
    let (lower, upper) = if turned {
        (-upper, -lower)
    } else {
        (lower, upper)
    };
    format!(" (95 %: {} to {})", parts(lower), parts(upper))
}

fn cannot_tell(document: &StopCostsDocument) -> String {
    let days = document.ordinary_days.days.len();
    let of = |verdict: &str| -> Vec<String> {
        let checks = document.ordinary_days.checks.iter();
        let found = checks.filter(|check| check.verdict == verdict);
        found.map(said_of).collect()
    };
    let why = match document.reason.as_deref() {
        Some("too_few_days") => format!(
            "Whether the model is right can only be told from at least 10 ordinary days before this one, and the data have {days}. The first day is not one of them if the model states no `fill`, as it then starts empty."
        ),
        Some("differs") => format!(
            "On the {days} ordinary days before, the model does not match the line: {}. Fit the model to the line first.",
            listed(&of("differs"), "and")
        ),
        Some("not_shown_within") => {
            let checks = document.ordinary_days.checks.iter();
            let open: Vec<String> = checks
                .filter(|check| check.verdict != "agrees")
                .map(said_of)
                .collect();
            format!(
                "On the {days} ordinary days before, it is not shown that the model matches the line: {}. More days would help.",
                listed(&open, "and")
            )
        }
        Some("no_count") => "Without a count, nothing can be missing.".to_owned(),
        Some("no_orders") => "The model has no order to work on this day: those released by then were complete before it. If the line had one, add it.".to_owned(),
        _ => "The time ran out before the day was run with its stops. Give it more with `--max-seconds`.".to_owned(),
    };
    format!("So far nothing can be said of what the stops cost. {why}\n")
}

/// `throughput(sink) is 54 and the line's 50`.
fn said_of(check: &CheckEntry) -> String {
    let row = crate::compare::row_text(&check.row);
    let said = |x: Option<f64>| {
        x.map_or_else(
            || "no value".to_owned(),
            |x| printed_with(&check.unit, x, None),
        )
    };
    format!(
        "`{}{row}` is {} in the model and {} on the line",
        check.metric,
        said(check.simulated.value),
        said(check.measured.value)
    )
}

fn table(document: &StopCostsDocument) -> String {
    if document.stops.is_empty() {
        return String::new();
    }
    let tried = document.stops.iter().any(|stop| stop.cost.is_some());
    let mut head = vec!["No.", "Station", "Reason", "From", "Lasted"];
    if tried {
        head.extend(["Cost in parts", "95 %"]);
    }
    let mut rows = vec![head.into_iter().map(str::to_owned).collect::<Vec<String>>()];
    for stop in &document.stops {
        let mut row = vec![
            stop.number.to_string(),
            stop.station.clone(),
            stop.reason.clone(),
            clock(&stop.from, &document.day),
            lasted(stop.lasts),
        ];
        if tried {
            row.extend(cost(stop));
        }
        rows.push(row);
    }
    columns(&rows, 5)
}

/// The time of day, with the date if it is another day's.
fn clock(instant: &str, day: &str) -> String {
    match (instant.get(..10), instant.get(11..16)) {
        (Some(date), Some(time)) if date == day => time.to_owned(),
        (Some(date), Some(time)) => format!("{date} {time}"),
        _ => instant.to_owned(),
    }
}

fn lasted(seconds: f64) -> String {
    SimDuration::from_secs_f64(seconds)
        .map_or_else(|_| format!("{} s", number(seconds, None)), duration_plain)
}

fn cost(stop: &StopCost) -> [String; 2] {
    let Some(cost) = &stop.cost else {
        return ["not tried".to_owned(), String::new()];
    };
    let between = match (cost.lower, cost.upper) {
        (Some(lower), Some(upper)) => format!("{} to {}", tenth(lower), tenth(upper)),
        _ => String::new(),
    };
    [tenth(cost.value), between]
}

/// The second costs, and what the stops cost together.
fn sums(document: &StopCostsDocument) -> Vec<String> {
    let mut said = Vec::new();
    for stop in &document.stops {
        let (Some(cost), Some(waiting)) = (&stop.cost, &stop.if_waiting) else {
            continue;
        };
        let waited: Vec<String> = waiting.waited.iter().map(u32::to_string).collect();
        let (one, its) = if waited.len() == 1 {
            ("stop", "was")
        } else {
            ("stops", "were")
        };
        said.push(format!(
            "Stop {}: {} {}, or {} if {one} {} {its} waiting for its people{}.",
            stop.number,
            parts(cost.value),
            part_or_parts(cost.value),
            parts(waiting.parts.value),
            listed(&waited, "and"),
            interval(&waiting.parts, false),
        ));
    }
    if let Some(all) = document
        .all_together
        .as_ref()
        .filter(|all| all.stops.len() > 1)
    {
        let mut text = format!(
            "All {} stops together cost {} {}{}.",
            all.stops.len(),
            parts(all.parts.value),
            part_or_parts(all.parts.value),
            interval(&all.parts, false)
        );
        if let Some(sum) = all.one_by_one {
            text.push_str(&why_not_the_sum(sum, all.parts.value));
        }
        said.push(text);
    }
    if let Some(some) = &document.without {
        let numbers: Vec<String> = some.stops.iter().map(u32::to_string).collect();
        let mut text = format!(
            "Without {} {} the day makes {} {} more{}.",
            if numbers.len() == 1 { "stop" } else { "stops" },
            listed(&numbers, "and"),
            parts(some.parts.value),
            part_or_parts(some.parts.value),
            interval(&some.parts, false)
        );
        if let Some(sum) = some.one_by_one.filter(|_| numbers.len() > 1) {
            text.push_str(&why_not_the_sum(sum, some.parts.value));
        }
        said.push(text);
    }
    said
}

fn why_not_the_sum(sum: f64, together: f64) -> String {
    let one_by_one = parts(sum);
    if one_by_one == parts(together) {
        String::new()
    } else if sum < together {
        format!(" One by one they add up to {one_by_one}: one stop hid behind another.")
    } else {
        format!(
            " One by one they add up to {one_by_one}: without either of two stops the line wins the same parts."
        )
    }
}

/// A stop from before the day, which is played and not costed.
fn from_before(stop: &CarriedStop) -> String {
    format!(
        "`{}` of `{}` began before this day, at {}, and went on into it (row {} of the data). It is played, and is in neither the costs nor their sum.",
        stop.reason,
        stop.station,
        clock(&stop.from, ""),
        stop.row
    )
}

/// What the answer holds for.
fn notes(document: &StopCostsDocument) -> Vec<String> {
    let mut notes: Vec<String> = document.from_before.iter().map(from_before).collect();
    if document.stops.iter().any(|stop| stop.cost.is_some()) {
        notes.push("A stop's cost is what the day makes more without it, with all others as recorded. It is too high: without the stop the line would have run longer and stopped more often.".to_owned());
        let has_interval = |stop: &StopCost| stop.cost.as_ref().is_some_and(|c| c.lower.is_some());
        if document.stops.iter().any(has_interval) {
            notes.push("Each 95 % range is for this one day, not for an average day.".to_owned());
        }
    }
    for left in &document.not_tried {
        let stops = count(left.stops.len(), "stop", "stops");
        match left.reason.as_str() {
            "max_stops" => notes.push(format!(
                "{stops} were not tried, as they were the shortest. `--max-stops` tries more."
            )),
            "max_seconds" if document.has_an_answer() => notes.push(format!(
                "{stops} were not tried before the time ran out. `--max-seconds` gives more."
            )),
            _ => {}
        }
    }
    if !document.still_drawn.is_empty() {
        let named: Vec<String> = document
            .still_drawn
            .iter()
            .map(|still| match still.stops.as_slice() {
                [] => format!("`{}`, by its `mtbf`", still.station),
                kinds => format!("`{}` ({})", still.station, kinds.join(", ")),
            })
            .collect();
        notes.push(format!(
            "Not known for this day, so drawn by chance as on any other: the stops of {}.",
            listed(&named, "and")
        ));
    }
    if !document.unused_names.is_empty() {
        let named: Vec<String> = document
            .unused_names
            .iter()
            .map(|name| format!("`{}` of `{}`", name.signal, name.entity))
            .collect();
        notes.push(format!(
            "The data of the day also have {}, which no check uses. If one is a reason for a stop, add it to the checks.",
            listed(&named, "and")
        ));
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_another_date_keeps_it() {
        assert_eq!(clock("2026-03-17T07:12:00+01:00", "2026-03-17"), "07:12");
        assert_eq!(
            clock("2026-03-18T01:00:00+01:00", "2026-03-17"),
            "2026-03-18 01:00"
        );
    }

    #[test]
    fn a_sum_says_why_it_is_another() {
        assert_eq!(why_not_the_sum(7.0, 7.0), "");
        assert!(why_not_the_sum(4.0, 9.0).contains("hid behind"));
        assert!(why_not_the_sum(9.0, 4.0).contains("the same parts"));
    }

    #[test]
    fn a_value_below_zero_is_shown_by_its_size() {
        let value = DayParts {
            value: -5.0,
            lower: Some(-9.0),
            upper: Some(-1.0),
            reason: None,
        };
        assert_eq!(interval(&value, true), " (95 %: 1 to 9)");
    }
}
