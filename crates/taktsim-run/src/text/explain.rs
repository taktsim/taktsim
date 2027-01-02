//! The text view of what to change first (ADR-0071 §5): the best changes with what each
//! gains, the answer in a sentence, what the run shows of the first, and the notes that say
//! what this holds for. `--details` adds every change with its values and its run.

use std::fmt::Write as _;

use super::Detail;
use super::numbers::{duration_plain, trimmed};
use super::run::columns;
use super::sweep::printed;
use super::what_if::{capitalized, kind_and_place, listed, named, nominal_note};
use super::words;
use crate::diagnostic::Diagnostic;
use crate::explain::ExplainResponse;
use crate::explain_document::{
    ExplainChange, ExplainDocument, ExplainEvidence, ExplainGain, ExplainValue,
};
use crate::vocabulary::NoIntervalReason;

/// How many changes the plain view shows, if no more are leading.
const SHOWN: usize = 5;

/// Why a change may be chance whose own `±` leaves out 0.
const STRICTER: &str = "\"May be chance\" is judged for all these changes together. That is stricter than a sweep or a what-if of one change, which may call the same difference more than chance.";

/// The view of what to change first, for people: it may change in any release.
///
/// ```
/// use taktsim_run::{ExplainResponse, text};
///
/// fn show(response: &ExplainResponse) -> String {
///     text::explain(response, text::Detail::from_flag(false))
/// }
/// ```
#[must_use]
pub fn explain(response: &ExplainResponse, detail: Detail) -> String {
    let document = &response.result;
    let mut parts = vec![head(document), table(document), answer(document)];
    parts.push(evidence(document));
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
/// assert!(text::explain_says(&Diagnostic::warning("explain.not_judged", "…")));
/// ```
#[must_use]
pub fn explain_says(warning: &Diagnostic) -> bool {
    warning.type_name == "explain.not_judged"
}

fn lines(all: impl IntoIterator<Item = String>) -> String {
    all.into_iter().map(|line| line + "\n").collect()
}

fn count(n: u32, one: &str, many: &str) -> String {
    words::count(usize::try_from(n).unwrap_or(usize::MAX), one, many)
}

fn head(document: &ExplainDocument) -> String {
    let more = if document.better == "lower" {
        "less"
    } else {
        "more"
    };
    format!(
        "What to change first, for {more} {}: {} tried, {} each.\n",
        named(&document.metric, &document.labels, &document.unit),
        words::count(document.changes.len(), "change", "changes"),
        count(document.replications, "run", "runs"),
    )
}

/// The changes shown without `--details`: the leading ones, and up to [`SHOWN`].
fn shown(document: &ExplainDocument) -> &[ExplainChange] {
    let leading = document
        .changes
        .iter()
        .filter(|change| change.standing == "leading")
        .count();
    let most = leading.clamp(SHOWN, 2 * SHOWN).min(document.changes.len());
    &document.changes[..most]
}

fn table(document: &ExplainDocument) -> String {
    let mut table = vec![vec![
        String::new(),
        "today".to_owned(),
        printed(&document.unit, document.value, &document.accuracy),
    ]];
    for (place, change) in shown(document).iter().enumerate() {
        table.push(vec![
            (place + 1).to_string(),
            change_words(change),
            gained(document, change),
        ]);
    }
    let mut text = String::new();
    for line in columns(&table, 3).lines() {
        let _ = writeln!(text, "  {line}");
    }
    let shown = shown(document);
    let hidden = document.changes.get(shown.len()..).unwrap_or_default();
    if !hidden.is_empty() {
        // One that is not judged may stand last and gain more.
        let least = shown.iter().map(|change| good(document, change));
        let least = least.fold(f64::INFINITY, f64::min);
        let most = hidden.iter().map(|change| good(document, change));
        let most = most.fold(f64::NEG_INFINITY, f64::max);
        let (one, many) = if most < least {
            ("other that gains less", "others that gain less")
        } else if most <= least {
            (
                "other that gains no more than these",
                "others that gain no more than these",
            )
        } else {
            ("other", "others")
        };
        let _ = writeln!(
            text,
            "  and {}: --details",
            words::count(hidden.len(), one, many)
        );
    }
    text
}

/// How far a change moves the value to the good side; below all others without a value.
fn good(document: &ExplainDocument, change: &ExplainChange) -> f64 {
    let gain = change.gain.as_ref().and_then(|gain| gain.value);
    gain.map_or(f64::NEG_INFINITY, |x| {
        if document.better == "lower" { -x } else { x }
    })
}

/// The changes that gain, though nobody can say how sure that is.
fn unjudged(document: &ExplainDocument) -> Vec<String> {
    let mut all = Vec::new();
    for change in &document.changes {
        let verdict = change.gain.as_ref().map(|gain| gain.verdict.as_str());
        if verdict == Some("not_judged") && good(document, change) > 0.0 {
            all.push(change_words(change));
        }
    }
    all
}

/// `+5.46 ± 0.15`, or why there is nothing to say.
fn gained(document: &ExplainDocument, change: &ExplainChange) -> String {
    if let Some(failed) = &change.failed {
        return format!("no result: {}", words::without_references(&failed.message));
    }
    let Some((gain, x)) = change
        .gain
        .as_ref()
        .and_then(|gain| Some((gain, gain.value?)))
    else {
        return "no value".to_owned();
    };
    let half = gain
        .accuracy
        .iter()
        .find_map(|a| a.interval.as_ref())
        .map(|interval| interval.half_width);
    let size = super::sweep::printed_with(&document.unit, x, half);
    let sign = if x > 0.0 { "+" } else { "" };
    let mark = match gain.verdict.as_str() {
        "no_significant_difference" if x == 0.0 => "  no difference",
        "no_significant_difference" => "  may be chance",
        "worse" => "  worse",
        "not_judged" => "  not judged",
        _ => "",
    };
    format!("{sign}{size}{mark}")
}

/// A change in words: `gripper: 1 → 2 pieces`, `load: cycle time 40 s → 36 s`,
/// `mill: repairs 10 % shorter`.
fn change_words(change: &ExplainChange) -> String {
    let what = match change.what.as_str() {
        "cycle_time" => "cycle time",
        "inspection_time" => "inspection time",
        "load" => "loading",
        "unload" => "unloading",
        "setup" => "changeovers",
        "mttr" => "repairs",
        "stops" => "stops",
        "scrap_rate" => "scrap",
        "rework_rate" => "rework",
        "walking_time" => "walking",
        "return_time" => "way back",
        "interarrival" => "time between arrivals",
        "capacity" => "places",
        "count" => "pieces",
        other => other,
    };
    let of = change
        .of
        .as_ref()
        .map_or_else(String::new, |of| format!(" ({of})"));
    let step = match (change.values.as_slice(), change.what.as_str()) {
        ([one], _) if simple(one).is_some() => simple(one).unwrap_or_default(),
        (_, "scrap_rate" | "rework_rate") => "10 % lower".to_owned(),
        _ => "10 % shorter".to_owned(),
    };
    format!("{}: {what}{of} {step}", change.component)
}

/// `40 s → 36 s`, for a value that is one number.
fn simple(value: &ExplainValue) -> Option<String> {
    let side = |text: &str| {
        if text.starts_with('{') || text.starts_with('[') {
            return None;
        }
        let time = text.parse::<taktsim_units::SimDuration>().ok();
        let text = text.strip_suffix(" parts").unwrap_or(text);
        Some(time.map_or_else(|| text.replace('%', " %"), duration_plain))
    };
    Some(format!("{} → {}", side(&value.from)?, side(&value.to)?))
}

fn answer(document: &ExplainDocument) -> String {
    let leading: Vec<String> = document
        .changes
        .iter()
        .filter(|change| change.standing == "leading")
        .map(change_words)
        .collect();
    let mut text = match (document.answer.as_str(), document.changes.first()) {
        ("one", Some(first)) => {
            format!(
                "This brings most of what was tried: {}.\n",
                change_words(first)
            )
        }
        ("several", _) if leading.len() > 2 * SHOWN => format!(
            "One of {} changes brings most, but they cannot be told apart. Run the model with more seeds and explain that.\n",
            leading.len()
        ),
        ("several", _) => format!(
            "One of these brings most, but they cannot be told apart: {}. Run the model with more seeds and explain that.\n",
            listed(&leading, "and")
        ),
        ("none", _) if document.changes.is_empty() && document.not_tried.is_empty() => {
            "There is nothing to try.\n".to_owned()
        }
        ("none", _) if document.changes.is_empty() => "Nothing was tried.\n".to_owned(),
        ("none", _) => "None of these changes is shown to gain anything.\n".to_owned(),
        _ if document.replications > 1 && !unjudged(document).is_empty() => format!(
            "What gains is not judged: {}. It gains the same in every run, or is known from too few, so nothing says how much that varies.\n",
            listed(&unjudged(document), "and")
        ),
        _ => "No change is judged better than another.\n".to_owned(),
    };
    if document.answer == "one"
        && document
            .changes
            .first()
            .is_some_and(|first| first.what == "interarrival")
    {
        text.push_str("The line waits for work: it would make more if more arrived, and no change of a station does as much.\n");
    }
    text
}

/// What the run shows of the first change.
fn evidence(document: &ExplainDocument) -> String {
    let first = document
        .changes
        .first()
        .filter(|_| matches!(document.answer.as_str(), "one" | "several"));
    let Some(first) = first.filter(|first| !first.evidence.is_empty()) else {
        return String::new();
    };
    let mut text = format!("What the run shows of {}:\n", first.component);
    let table: Vec<Vec<String>> = evidence_rows(first);
    for line in columns(&table, 2).lines() {
        let _ = writeln!(text, "  {line}");
    }
    text
}

fn evidence_rows(change: &ExplainChange) -> Vec<Vec<String>> {
    change
        .evidence
        .iter()
        .map(|row| {
            vec![
                capitalized(&shows(row)),
                printed(&row.unit, row.value, &row.accuracy),
            ]
        })
        .collect()
}

/// What a row of the run is, such as `cut changeovers` or `check scrap`.
fn shows(row: &ExplainEvidence) -> String {
    let (kind, place) = kind_and_place(&row.metric);
    match (kind, row.labels.0.get("outcome")) {
        ("setups", _) => format!("{place} changeovers"),
        ("outcome_shares", Some(outcome)) => format!("{place} {outcome}"),
        _ => named(&row.metric, &row.labels, &row.unit),
    }
}

fn notes(document: &ExplainDocument) -> Vec<String> {
    let mut notes = Vec::new();
    if !document.changes.is_empty() {
        notes.push("Each change is one small step: a tenth less time or scrap, or a tenth more people, pieces or places, by one at least. What it costs is not counted.".to_owned());
    }
    let rate = &document.error_rate;
    let level = trimmed(100.0 * (1.0 - rate.stated), 4);
    if rate.judged > 0 {
        let what = if document.answer == "not_judged" {
            "The gains that are judged hold"
        } else {
            "The answer and the gains hold"
        };
        notes.push(format!(
            "{what} together {level} % sure. Each ± is {level} % sure on its own."
        ));
        notes.extend(less_sure(document, &level));
        if shown(document).iter().any(is_stricter) {
            notes.push(STRICTER.to_owned());
        }
    } else if document.replications == 1 && document.answer == "not_judged" {
        notes.push("With one run, how much a value varies is unknown: run the model with --seed 1..20 and explain that experiment.".to_owned());
    } else if is_exact(document) {
        notes.push("The model draws no random numbers: each gain is exact.".to_owned());
    }
    let unjudged: Vec<String> = document
        .changes
        .iter()
        .filter(|change| change.standing == "not_judged")
        .map(change_words)
        .collect();
    if document.answer != "not_judged" && !unjudged.is_empty() {
        notes.push(format!(
            "Not judged against the others: {}.",
            listed(&unjudged, "and")
        ));
    }
    let gains = || document.changes.iter().filter_map(|c| c.gain.as_ref());
    let filling = || gains().filter(|gain| holds_the_filling(gain));
    if filling().next().is_some() {
        // As a what-if says it of a window it could not apply.
        let less_sure = if filling().any(|gain| gain.verdict_interval.is_some()) {
            ", and its verdict is less sure than it says"
        } else {
            ""
        };
        notes.push(format!("The runs kept no trace to count all changes from one time on, so a gain may still hold how the line filled up{less_sure}: explain without --no-traces, or give a longer warm-up."));
    }
    for left in &document.not_tried {
        let changes = count(left.count, "change", "changes");
        notes.push(match left.reason.as_str() {
            "no_time_lost" => {
                format!("Not tried: {changes} where the run shows no time lost.")
            }
            "budget" if document.complete => format!(
                "Not tried: {changes} where the run shows no larger share of time than in those tried. --details names them, --max-changes tries more."
            ),
            "budget" => format!("Not tried, since it ended early: {changes}."),
            "too_many_runs" => format!(
                "Left out: {}. After ten times the runs of the experiment it was not as precise as asked.",
                listed(&left.changes, "and")
            ),
            "not_allowed" => format!("Not tried: {changes} that the model does not allow."),
            "recorded" => format!(
                "Not tried: {changes} of stops that `recorded` lists: {}.",
                listed(&left.changes, "and")
            ),
            other => format!("Not tried: {changes} ({other})."),
        });
    }
    notes
}

/// Whether the change could not be counted from one time on with the run.
fn holds_the_filling(gain: &ExplainGain) -> bool {
    matches!(
        gain.claim_reason.as_deref(),
        Some("windows_differ" | "floor_not_applied")
    )
}

/// How many of the gains may be less sure than they say, in the words of a what-if. Those of
/// changes that could not be counted from one time on have a note of their own.
fn less_sure(document: &ExplainDocument, level: &str) -> Option<String> {
    let gains = document.changes.iter().filter_map(|c| c.gain.as_ref());
    let judged: Vec<&ExplainGain> = gains.filter(|g| g.verdict_interval.is_some()).collect();
    let nominal: Vec<Option<&str>> = judged
        .iter()
        .filter(|gain| gain.claim == "nominal" && !holds_the_filling(gain))
        .map(|gain| gain.claim_reason.as_deref())
        .collect();
    nominal_note(
        &format!("{level} %"),
        u32::try_from(judged.len()).unwrap_or(u32::MAX),
        u32::try_from(nominal.len()).unwrap_or(u32::MAX),
        nominal,
        ("gain", "gains"),
    )
}

/// Whether a difference may be chance among all that were tried, although its own `±` leaves out 0.
fn is_stricter(change: &ExplainChange) -> bool {
    let Some(gain) = &change.gain else {
        return false;
    };
    let interval = gain.accuracy.iter().find_map(|a| a.interval.as_ref());
    gain.verdict == "no_significant_difference"
        && gain
            .value
            .zip(interval)
            .is_some_and(|(x, interval)| x.abs() > interval.half_width)
}

/// Whether the model draws no random numbers, neither as it is nor with a change.
fn is_exact(document: &ExplainDocument) -> bool {
    let mut gains = document.changes.iter().filter_map(|c| c.gain.as_ref());
    let is_drawn = |gain: &ExplainGain| {
        let mut reasons = gain.accuracy.iter().filter_map(|a| a.reason.as_ref());
        !reasons.any(|reason| *reason == NoIntervalReason::NoRandomDraws)
    };
    document.changes.iter().any(|change| change.gain.is_some()) && !gains.any(is_drawn)
}

/// The technical lines (`--details`).
fn details(document: &ExplainDocument) -> String {
    let mut text = String::from("Details\n");
    let _ = writeln!(text, "  today: {}", document.base);
    for (place, change) in document.changes.iter().enumerate() {
        let _ = writeln!(
            text,
            "  {} {}: {} ({})",
            place + 1,
            change_words(change),
            gained(document, change),
            change.standing
        );
        for value in &change.values {
            let _ = writeln!(text, "    --set '{}={}'", value.path, value.to);
        }
        if let Some(id) = &change.id {
            let _ = writeln!(text, "    {id}");
        }
        for row in evidence_rows(change) {
            let _ = writeln!(text, "    {}", row.join(": "));
        }
    }
    for left in &document.not_tried {
        let _ = writeln!(
            text,
            "  not tried, {}: {}",
            left.reason,
            left.changes.join(", ")
        );
    }
    // Above it is said only of the changes shown there.
    if document.changes.iter().any(is_stricter) && !shown(document).iter().any(is_stricter) {
        let _ = writeln!(text, "  {STRICTER}");
    }
    for line in &document.error_rate.assumes {
        let _ = writeln!(text, "  assumes: {line}");
    }
    text
}
