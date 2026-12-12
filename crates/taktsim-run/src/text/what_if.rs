//! The text view of a what-if (ADR-0049, ADR-0038 §13): the answer first, one sentence
//! per value on whether it is higher, lower or no different with the change, with the
//! size of the difference and its `±`; what changed; the share of runs that reach each
//! target, with its range; and the notes that change what a verdict means. `--details`
//! adds the technical lines: the ids, the pairing, each value with its error bar in the
//! document's names, the verdicts' own intervals and what they assume.

use std::fmt::Write as _;

use taktsim_model::Json;
use taktsim_units::SimDuration;

use super::Detail;
use super::numbers::{
    MAX_DECIMALS, decimals_for, duration, duration_places, duration_plain, duration_rounded,
    first_digit, fixed, number, number_plain, percent_places, percent_rounded, rounded,
};
use super::words::{self, count, without_references};
use crate::diagnostic::Diagnostic;
use crate::result::{Accuracy, AccuracyKind};
use crate::what_if::WhatIfResponse;
use crate::what_if_document::{
    ChangeEntry, LabelMap, Pairing, TargetSide, ValueEntry, WhatIfDocument, WhatIfRun,
};

/// The warning of a value not judged: the view says it in the value's sentence.
const NOT_JUDGED: &str = "what_if.not_judged";
/// The warnings of a pair whose one window could not be applied: the view says them in
/// its notes.
const WINDOWS_DIFFER: &str = "what_if.windows_differ";
const FLOOR_NOT_APPLIED: &str = "what_if.floor_not_applied";
/// The labels a value's words already say: its place, its state, its statistic, its
/// OEE factor.
const SAID_LABELS: [&str; 4] = ["resource", "state", "statistic", "factor"];
/// A changed value longer than this is said to have changed; `--details` shows it.
const LONG_VALUE: usize = 40;

/// What the plain view says of one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    /// `higher`.
    Higher,
    /// `lower`.
    Lower,
    /// `no_significant_difference`, with an interval or exact.
    NoDifference,
    /// `not_judged`: no interval could be formed.
    NotJudged,
    /// `no_significant_difference` because every pair's difference is 0.
    Same,
}

impl Said {
    /// The order the plain view says them in: what changed first.
    const ALL: [Self; 5] = [
        Self::Higher,
        Self::Lower,
        Self::NoDifference,
        Self::NotJudged,
        Self::Same,
    ];
}

/// The text view of a what-if, for a person (ADR-0049): the answer in one sentence;
/// when several values are compared, one sentence each, saying whether it is higher,
/// lower or not significantly different with the change, both values and the size of
/// the difference with its `±`; what changed; one sentence per target with the share of
/// runs that reach it and its range; the notes that change what a verdict means; and,
/// with [`Detail::Full`], the technical lines. Every warning of `response` that
/// [`what_if_says`] names is said here, so a client prints none of them again.
///
/// ```
/// use taktsim_model::{Format, decode_str};
/// use taktsim_run::text::{Detail, what_if};
/// use taktsim_run::{WhatIfDocument, WhatIfResponse};
///
/// # let provenance = r#"{"engine": "taktsim-core", "engine_version": "0.1.0",
/// #   "package": "taktsim-components", "package_version": "0.1.0",
/// #   "model_hash": "HASH", "system_hash": "HASH", "platform": "x86_64-linux", "seeds": [1, 2]}"#;
/// # let json = r#"{"format": "taktsim-what-if/1",
/// #   "base": {"id": "exp-1", "complete": true, "stop_reason": "seeds_finished", "replications": 2, "provenance": P},
/// #   "other": {"id": "exp-2", "complete": true, "stop_reason": "seeds_finished", "replications": 2, "provenance": P},
/// #   "changes": [{"path": "components.buffer.capacity", "base": "5 parts", "other": "40 parts"}],
/// #   "pairing": {"paired": true, "seeds": [1, 2], "left_out": {"base": [], "other": []}},
/// #   "streams": {"not_shared": []},
/// #   "values": [{"metric": "throughput(sink)", "labels": {}, "unit": "items/s",
/// #     "base": {"value": 0.01517, "accuracy": [], "values": [0.0151, 0.01524]},
/// #     "other": {"value": 0.01578, "accuracy": [], "values": [0.0157, 0.01586]},
/// #     "over": {"base": {"from": "0s", "to": "8h"}, "other": {"from": "0s", "to": "8h"}},
/// #     "difference": {"value": 0.00061, "accuracy": [{"kind": "paired",
/// #       "interval": {"mean": 0.00061, "half_width": 0.00014, "level": 0.95,
/// #         "standard_error": 0.00001, "degrees_of_freedom": 1}}]},
/// #     "verdict": "higher",
/// #     "verdict_interval": {"level": 0.95, "half_width": 0.00014, "lower": 0.00047, "upper": 0.00075, "degrees_of_freedom": 1},
/// #     "claim": "covered"}],
/// #   "counts": {"higher": 1, "lower": 0, "no_significant_difference": 0, "not_judged": 0},
/// #   "error_rate": {"stated": 0.05, "judged": 1, "covered": 1, "nominal": 0, "per_value": 0.05,
/// #     "correction": "bonferroni", "scope": "one_comparison", "assumes": []},
/// #   "not_compared": [], "targets": [], "taktsim_version": "0.1.0"}"#
/// #     .replace("P", provenance).replace("HASH", &"0".repeat(64));
/// // The what-if document, as `taktsim what-if --format json` prints it.
/// let result: WhatIfDocument = decode_str(&json, Format::Json)?;
/// let response = WhatIfResponse { result, text: String::new(), warnings: vec![] };
/// let text = what_if(&response, Detail::Plain);
/// assert!(text.starts_with(
///     "Higher with the change: sink parts per hour, 54.6 → 56.8, by 2.2 ± 0.5.\n\n\
///      The change: buffer capacity, 5 parts → 40 parts.\n"
/// ));
/// assert!(text.ends_with("what the verdicts assume: --details\n"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn what_if(response: &WhatIfResponse, detail: Detail) -> String {
    let document = &response.result;
    let with = with_phrase(document);
    let mut text = answer(document, &with);
    if document.other.is_some() {
        section(&mut text, &changes_plain(document));
    }
    if document.values.len() > 1 {
        section(&mut text, &value_lines(document, &with));
    }
    if document.other.is_some() {
        section(&mut text, &lines(&target_sentences(document)));
    }
    section(&mut text, &lines(&plain_notes(document)));
    match detail {
        Detail::Plain => section(
            &mut text,
            "Each value with its ±, the ids, the pairing and what the verdicts assume: --details\n",
        ),
        Detail::Full => {
            text.push_str("\nDetails\n");
            text.push_str(&details(response));
        }
    }
    text
}

/// Whether the what-if view says `warning` itself: a value not judged, and a pair
/// whose one window could not be applied, so a client prints them again only with
/// `--format json` (ADR-0049 §5).
///
/// ```
/// use taktsim_run::Diagnostic;
/// use taktsim_run::text::what_if_says;
///
/// assert!(what_if_says(&Diagnostic::warning("what_if.not_judged", "…")));
/// assert!(!what_if_says(&Diagnostic::warning("run.seed_unused", "…")));
/// ```
#[must_use]
pub fn what_if_says(warning: &Diagnostic) -> bool {
    matches!(
        warning.type_name.as_str(),
        NOT_JUDGED | WINDOWS_DIFFER | FLOOR_NOT_APPLIED
    )
}

/// Appends `body` after a blank line, if there is a body.
fn section(text: &mut String, body: &str) {
    if !body.is_empty() {
        text.push('\n');
        text.push_str(body);
    }
}

/// Each line of `sentences`, with its line end.
fn lines(sentences: &[String]) -> String {
    let mut text = String::new();
    for sentence in sentences {
        let _ = writeln!(text, "{sentence}");
    }
    text
}

/// How the other side is named in a verdict: `with the change`, `with the changes`, or
/// `in the other run` for two runs of one model.
fn with_phrase(document: &WhatIfDocument) -> String {
    let runs = document
        .other
        .as_ref()
        .map_or("runs", |o| if o.replications == 1 { "run" } else { "runs" });
    match document.changes.as_deref() {
        Some([_]) => "with the change".to_owned(),
        Some([_, _, ..]) => "with the changes".to_owned(),
        Some([]) | None => format!("in the other {runs}"),
    }
}

/// The answer: the one value's sentence, or how many values are higher, lower and the
/// same; without `<OTHER>`, the targets.
fn answer(document: &WhatIfDocument, with: &str) -> String {
    if document.other.is_none() {
        return lines(&target_sentences(document));
    }
    let sentence = match document.values.as_slice() {
        [] => "No value of the two was compared.".to_owned(),
        [one] => match said(one) {
            Said::Same => same_sentence(&[one]),
            Said::Higher | Said::Lower | Said::NoDifference | Said::NotJudged => {
                sentence(one, with)
            }
        },
        values => {
            let parts: Vec<String> = Said::ALL
                .iter()
                .filter_map(|kind| {
                    let n = values.iter().filter(|v| said(v) == *kind).count();
                    (n > 0).then(|| match kind {
                        Said::Higher => format!("{n} higher {with}"),
                        Said::Lower => format!("{n} lower"),
                        Said::NoDifference => format!("{n} with no significant difference"),
                        Said::NotJudged => format!("{n} not judged"),
                        Said::Same => format!("{n} the same in every pair of runs"),
                    })
                })
                .collect();
            format!(
                "Of {}: {}.",
                count(values.len(), "value", "values"),
                listed(&parts, "and")
            )
        }
    };
    format!("{sentence}\n")
}

/// `a`, `a and b`, `a, b and c`, with `word` before the last.
fn listed(parts: &[String], word: &str) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {word} {last}", rest.join(", ")),
    }
}

/// What the view says of `value`.
fn said(value: &ValueEntry) -> Said {
    match value.verdict.as_str() {
        "higher" => Said::Higher,
        "lower" => Said::Lower,
        "no_significant_difference" if same_in_every_pair(value) => Said::Same,
        "no_significant_difference" => Said::NoDifference,
        // `not_judged`, and a verdict this build does not know.
        _ => Said::NotJudged,
    }
}

/// The reason the document gives for a difference without an interval.
fn no_interval(value: &ValueEntry) -> Option<&str> {
    value
        .difference
        .accuracy
        .iter()
        .find_map(|a| a.reason.as_deref())
}

/// Whether every pair's difference is 0, so the value did not move with the change.
fn same_in_every_pair(value: &ValueEntry) -> bool {
    value.verdict_interval.is_none() && no_interval(value) == Some("no_variation_observed")
}

/// Whether the difference is exact: the models draw no random numbers.
fn exact(value: &ValueEntry) -> bool {
    no_interval(value) == Some("no_random_draws")
}

/// One sentence of the plain view for `value`: its verdict, what it is, both values,
/// and the size of the difference with its `±`, or the range a difference too small to
/// tell lies in, or why it was not judged.
fn sentence(value: &ValueEntry, with: &str) -> String {
    let subject = subject(value);
    let sides = sides_text(value);
    let by = value.difference.value.map(|d| {
        let exactly = if exact(value) { ", exactly" } else { "" };
        format!(
            ", by {}{exactly}",
            size(&value.unit, d, difference_half_width(value))
        )
    });
    match said(value) {
        Said::Higher => format!(
            "Higher {with}: {subject}, {sides}{}.",
            by.unwrap_or_default()
        ),
        Said::Lower => format!(
            "Lower {with}: {subject}, {sides}{}.",
            by.unwrap_or_default()
        ),
        Said::NoDifference => match &value.verdict_interval {
            Some(interval) => {
                let bound = |x: f64| bound(&value.unit, x, interval.half_width);
                format!(
                    "No significant difference: {subject}, {sides}; the difference lies between {} and {}.",
                    bound(interval.lower),
                    bound(interval.upper)
                )
            }
            None => format!("No difference: {subject}, {sides}."),
        },
        Said::NotJudged => {
            let why = not_judged_words(no_interval(value).unwrap_or("no interval"));
            format!("Not judged: {subject}, {sides}: {why}.")
        }
        Said::Same => same_sentence(&[value]),
    }
}

/// The values the same in every pair, in one sentence, each named once: two metrics
/// can say the same in the same words, such as a setup share and the share of the
/// state `setup`.
fn same_sentence(values: &[&ValueEntry]) -> String {
    let mut names: Vec<String> = Vec::new();
    for value in values {
        push_new(&mut names, subject(value));
    }
    match values {
        [one] => format!(
            "The same in every pair of runs: {}, {}.",
            names.join(""),
            side_value(&one.unit, one.base.value, None, None)
        ),
        _ => format!("The same in every pair of runs: {}.", names.join(", ")),
    }
}

/// Appends `line` unless `list` has it: two metrics that say the same in the same
/// words are said once.
fn push_new(list: &mut Vec<String>, line: String) {
    if !list.contains(&line) {
        list.push(line);
    }
}

/// Why a value was not judged, and the fix, in plain words.
fn not_judged_words(reason: &str) -> String {
    match reason {
        "too_few_pairs" => {
            "fewer than two pairs of runs have it; run both with the same --seed list of at least 2 seeds"
                .to_owned()
        }
        "single_replication" => {
            "one side is a single run, so how much it varies is unknown; run both with the same --seed list of at least 2 seeds"
                .to_owned()
        }
        "no_spread" => {
            "every pair differs by the same amount, so there is no spread to judge by; run both with more seeds"
                .to_owned()
        }
        "undefined_in_run" => {
            "one side has no value for it in any run; run longer, or ask about another value"
                .to_owned()
        }
        other => other.replace('_', " "),
    }
}

/// The sentences of the values, when there are several: one per value higher, lower,
/// not significantly different or not judged, in that order, and one for those the same
/// in every pair.
fn value_lines(document: &WhatIfDocument, with: &str) -> String {
    let mut sentences = Vec::new();
    for kind in Said::ALL {
        let values: Vec<&ValueEntry> = document.values.iter().filter(|v| said(v) == kind).collect();
        match kind {
            Said::Same if !values.is_empty() => sentences.push(same_sentence(&values)),
            Said::Same => {}
            Said::Higher | Said::Lower | Said::NoDifference | Said::NotJudged => {
                for value in values {
                    push_new(&mut sentences, sentence(value, with));
                }
            }
        }
    }
    lines(&sentences)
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

/// What a value is, in the shared words: `sink parts per hour`, `weld changing over`,
/// `weld availability`; with a label its words do not say in brackets. A metric without
/// words is named as the document names it.
fn subject(value: &ValueEntry) -> String {
    named(&value.metric, &value.labels, &value.unit)
}

/// What the value of `metric` with `labels`, in `unit`, is, as [`subject`] says it.
fn named(metric: &str, labels: &LabelMap, unit: &str) -> String {
    let (kind, place) = kind_and_place(metric);
    let all = labels;
    let labels = &labels.0;
    let label = |key: &str| labels.get(key).map(String::as_str);
    let what = if kind == "state_shares" {
        label("state").map(|s| words::state(s).to_owned())
    } else {
        words::metric(kind, label("statistic").or_else(|| label("factor")))
    };
    let Some(what) = what else {
        let named = format!("{metric}{}", labels_text(all));
        return if unit.ends_with("/s") {
            format!("{named}, per hour")
        } else {
            named
        };
    };
    let other: Vec<String> = labels
        .iter()
        .filter(|(k, _)| !SAID_LABELS.contains(&k.as_str()))
        .map(|(k, v)| format!("{k} {v}"))
        .collect();
    if other.is_empty() {
        format!("{place} {what}")
    } else {
        format!("{place} {what} ({})", other.join(", "))
    }
}

/// What a value in `unit` is multiplied by to print it: a share as percent, a rate per
/// hour.
fn scale(unit: &str) -> f64 {
    match unit {
        "share" => 100.0,
        unit if unit.ends_with("/s") => 3600.0,
        _ => 1.0,
    }
}

/// The half-width of a side's interval, if it has one above zero.
fn side_half_width(accuracy: &[Accuracy]) -> Option<f64> {
    accuracy.iter().find_map(|a| match &a.kind {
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

/// The half-width of the difference's own 95 % interval, if it has one above zero.
fn difference_half_width(value: &ValueEntry) -> Option<f64> {
    value
        .difference
        .accuracy
        .iter()
        .find_map(|a| a.interval.as_ref())
        .map(|i| i.half_width)
        .filter(|h| *h > 0.0 && h.is_finite())
}

/// A seconds count as a time, if it is one.
fn seconds(x: f64) -> Option<SimDuration> {
    SimDuration::from_secs_f64(x).ok()
}

/// A side's value as the plain view prints it (ADR-0049 §3): without its `±`, to the
/// digits its error bar allows, in the units people use. With `places`, to that many
/// decimal places of the unit printed instead.
fn side_value(unit: &str, x: Option<f64>, half_width: Option<f64>, places: Option<i32>) -> String {
    let Some(x) = x else {
        return "no value".to_owned();
    };
    let number = |x: f64, hw: Option<f64>| places.map_or_else(|| rounded(x, hw), |p| fixed(x, p));
    match unit {
        "share" => places.map_or_else(|| percent_rounded(x), |p| percent_places(x, p)),
        "s" => match seconds(x) {
            Some(time) => places.map_or_else(
                || duration_rounded(time, half_width.and_then(seconds)),
                |p| duration_places(time, p),
            ),
            None => format!("{} s", number(x, half_width)),
        },
        "items" | "" | "1" => number(x, half_width),
        unit if unit.ends_with("/s") => number(x * 3600.0, half_width.map(|h| h * 3600.0)),
        unit => format!("{} {}", number(x, half_width), words::unit(unit)),
    }
}

/// Both values, `base → other`. For a value that is higher or lower, the two never
/// print the same: where the rounding would, both keep the places that first tell them
/// apart. For one with no significant difference that the rounding would print apart,
/// both keep the places of the range the sentence gives, so that `16.5 → 16.6` never
/// stands beside a difference of at most 0.008.
fn sides_text(value: &ValueEntry) -> String {
    let unit = value.unit.as_str();
    let print = |places| {
        (
            side_value(
                unit,
                value.base.value,
                side_half_width(&value.base.accuracy),
                places,
            ),
            side_value(
                unit,
                value.other.value,
                side_half_width(&value.other.accuracy),
                places,
            ),
        )
    };
    let plain = print(None);
    let moved = matches!(said(value), Said::Higher | Said::Lower);
    let (base, other) = match (value.base.value, value.other.value) {
        (Some(a), Some(b)) if moved && plain.0 == plain.1 => first_digit((b - a) * scale(unit))
            .and_then(|first| {
                (first..=MAX_DECIMALS)
                    .map(|places| print(Some(places)))
                    .find(|(base, other)| base != other)
            })
            .unwrap_or(plain),
        (Some(_), Some(_)) if said(value) == Said::NoDifference && plain.0 != plain.1 => value
            .verdict_interval
            .as_ref()
            .and_then(|interval| decimals_for(interval.half_width * scale(unit)))
            .map_or(plain, |places| print(Some(places))),
        _ => plain,
    };
    format!("{base} → {other}")
}

/// The size of a difference `d`, with its `±`, in the units people use: `2.2 ± 0.5`,
/// `6.9 ± 0.4 points` for a share, `1 min 40 s ± 1 min 10 s` for a time.
fn size(unit: &str, d: f64, half_width: Option<f64>) -> String {
    let size = d.abs();
    match unit {
        "share" => format!(
            "{} points",
            number(size * 100.0, half_width.map(|h| h * 100.0))
        ),
        "s" => match seconds(size) {
            Some(time) => duration(time, half_width.and_then(seconds)),
            None => format!("{} s", number(size, half_width)),
        },
        "items" | "" | "1" => number(size, half_width),
        unit if unit.ends_with("/s") => number(size * 3600.0, half_width.map(|h| h * 3600.0)),
        unit => format!("{} {}", number(size, half_width), words::unit(unit)),
    }
}

/// A bound of a difference's range, signed, to the places its half-width allows:
/// `-0.1`, `+3.6`, `+3 min 40 s`, `-0.4 points`.
fn bound(unit: &str, x: f64, half_width: f64) -> String {
    let scaled = x.abs() * scale(unit);
    let places = decimals_for(half_width * scale(unit));
    let magnitude = match (unit, places, seconds(x.abs())) {
        ("s", Some(p), Some(time)) => duration_places(time, p),
        ("s", None, Some(time)) => duration_plain(time),
        (_, Some(p), _) => fixed(scaled, p),
        (_, None, _) => number_plain(scaled),
    };
    let zero = places.map_or(scaled == 0.0, |p| {
        fixed(scaled, p).parse::<f64>().is_ok_and(|v| v == 0.0)
    });
    let sign = match (zero, x < 0.0) {
        (true, _) => "",
        (false, true) => "-",
        (false, false) => "+",
    };
    let suffix = match unit {
        "share" => " points".to_owned(),
        "s" | "items" | "" | "1" => String::new(),
        unit if unit.ends_with("/s") => String::new(),
        unit => format!(" {}", words::unit(unit)),
    };
    format!("{sign}{magnitude}{suffix}")
}

/// A change in plain words: `buffer capacity, 5 parts → 40 parts`; a value too long to
/// read in a sentence, such as a whole shift pattern, is said to have changed.
fn change_plain(change: &ChangeEntry) -> String {
    let name = change_name(&change.path);
    let name = match change.what.as_deref() {
        Some(what) => format!("{name} {what}"),
        None => name,
    };
    if let Some(side) = change.only_in.as_deref() {
        return format!("{name}, only in the {side}");
    }
    let value = |v: Option<&Json>| v.map_or_else(|| "none".to_owned(), json_text);
    let (base, other) = (value(change.base.as_ref()), value(change.other.as_ref()));
    if base.chars().count() > LONG_VALUE || other.chars().count() > LONG_VALUE {
        format!("{name}, changed (--details shows how)")
    } else {
        format!("{name}, {base} → {other}")
    }
}

/// A change's path in words: `components.buffer.capacity` is `buffer capacity`,
/// `experiment.warm_up` is `experiment warm up`.
fn change_name(path: &str) -> String {
    path.strip_prefix("components.")
        .unwrap_or(path)
        .replace(['.', '_'], " ")
}

/// What changed, in one sentence.
fn changes_plain(document: &WhatIfDocument) -> String {
    let Some(changes) = &document.changes else {
        return String::new();
    };
    let said: Vec<String> = changes.iter().map(change_plain).collect();
    match said.as_slice() {
        [] => "No change: both are runs of one model.\n".to_owned(),
        [one] => format!("The change: {one}.\n"),
        several => format!(
            "{} changes, and a difference may come from any of them: {}.\n",
            several.len(),
            several.join("; ")
        ),
    }
}

/// One sentence per target: the share of runs on each side that reach it, with what
/// the runs can tell of it.
fn target_sentences(document: &WhatIfDocument) -> Vec<String> {
    document
        .targets
        .iter()
        .map(|target| {
            let target_text = without_references(&target.target);
            match &target.other {
                Some(other) => format!(
                    "{target_text}: {}, and {}.",
                    share_plain(&target.base, Some("base")),
                    share_plain(other, Some("other"))
                ),
                None => format!("{target_text}: {}.", share_plain(&target.base, None)),
            }
        })
        .collect()
}

/// A side's share of runs that reach a target, in plain words: `in 2 of 20 base runs
/// (10 %; 95 % sure between 1 % and 32 %)`.
fn share_plain(side: &TargetSide, label: Option<&str>) -> String {
    let runs = |n: u32| {
        let noun = if n == 1 { "run" } else { "runs" };
        label.map_or_else(|| noun.to_owned(), |l| format!("{l} {noun}"))
    };
    let Some(value) = side.value else {
        return format!("no {} has a value for it", runs(1));
    };
    let mut range = String::new();
    for accuracy in &side.accuracy {
        match (&accuracy.interval, accuracy.reason.as_deref()) {
            (Some(i), _) => {
                let _ = write!(
                    range,
                    "; {} % sure between {} and {}",
                    trim(100.0 * i.level),
                    percent_rounded(i.lower),
                    percent_rounded(i.upper)
                );
            }
            (None, Some("no_random_draws")) => range.push_str(", exactly"),
            (None, _) => {}
        }
    }
    let mut text = format!(
        "in {} of {} {} ({}{range})",
        side.reached,
        side.of,
        runs(side.of),
        percent_rounded(value)
    );
    if side.undefined > 0 {
        let _ = write!(
            text,
            ", {} without a value left out",
            count(
                usize::try_from(side.undefined).unwrap_or(usize::MAX),
                "run",
                "runs"
            )
        );
    }
    text
}

/// The notes a person needs to read the verdicts: how strict each is when several
/// are judged, a pairing that could not be made, a window that could not be applied,
/// the seeds left out, the components that share no random numbers, and the values in
/// one run only.
fn plain_notes(document: &WhatIfDocument) -> Vec<String> {
    let mut notes = Vec::new();
    let rate = &document.error_rate;
    if rate.judged > 1 {
        notes.push(format!(
            "With {} values judged at once, each verdict is stricter, so that all {} hold together 95 % sure: ask about one with --metric for a sharper verdict.",
            rate.judged, rate.judged
        ));
    }
    if let Some(pairing) = &document.pairing {
        notes.extend(pairing_plain(pairing));
    }
    if let (Some(pairing), Some(other)) = (&document.pairing, &document.other)
        && pairing.paired
        && pairing.left_out.base.len() + pairing.left_out.other.len() > 0
    {
        notes.push(format!(
            "Each difference is over the {} seeds both ran; each side's own value is over all its runs ({} and {}).",
            pairing.seeds.len(),
            document.base.replications,
            other.replications
        ));
    }
    let windowed = document
        .pairing
        .as_ref()
        .and_then(|p| p.window.as_ref())
        .is_some_and(|w| w.not_applied.is_some());
    if rate.nominal > 0 && !windowed {
        notes.push(format!(
            "{} of {} judged at a nominal level, so it may be less sure than it says: --details says what each assumes.",
            rate.nominal,
            count(usize::try_from(rate.judged).unwrap_or(usize::MAX), "value", "values")
        ));
    }
    if let Some(changes) = &document.changes {
        let shared = not_shared_text(&document.streams.not_shared, changes);
        if !shared.is_empty() {
            notes.push(shared);
        }
    }
    for entry in &document.not_compared {
        let side = entry
            .reason
            .strip_prefix("only_in_")
            .unwrap_or(&entry.reason);
        notes.push(format!(
            "{} is only in the {side}, so it is not compared.",
            capitalized(&named(&entry.metric, &entry.labels, ""))
        ));
    }
    notes
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// What the pairing means for a person: runs that could not be paired, models that
/// draw no random numbers, and a window that could not be applied, with the fix.
fn pairing_plain(pairing: &Pairing) -> Vec<String> {
    let mut notes = Vec::new();
    if !pairing.paired {
        match pairing.reason.as_deref() {
            Some("no_common_seeds") => notes.push(
                "The two have no seed in common, so their runs could not be paired, and each difference is less sure than a paired one: run both with the same --seed list."
                    .to_owned(),
            ),
            Some("one_common_seed") => notes.push(
                "The two have only one seed in common, too few to pair, so each difference is less sure than a paired one: run both with the same --seed list of at least 2 seeds."
                    .to_owned(),
            ),
            Some("no_random_draws") => notes.push(
                "The models draw no random numbers, so each difference is exact.".to_owned(),
            ),
            Some(_) | None => {}
        }
    }
    if let Some(window) = &pairing.window
        && window.not_applied.is_some()
    {
        let fix = format!(
            "Give both a warm-up of at least {}: --set experiment.warm_up={}",
            window.from, window.from
        );
        if window.base_warm_up == window.other_warm_up {
            notes.push(format!(
                "Both count from their warm-up, {}, which ends before a tenth of the run ({}), and a run kept no trace to count again from there, so each difference may still hold how the line filled up: its verdict is less sure than it says. {fix}",
                window.base_warm_up, window.floor
            ));
        } else {
            notes.push(format!(
                "The two count from different warm-ups ({} and {}), and a run kept no trace to count both from {}, so each difference also holds what each side had inside at its own start: its verdict is less sure than it says. {fix}",
                window.base_warm_up, window.other_warm_up, window.from
            ));
        }
    }
    notes
}

/// The technical lines (`--details`): the runs and how they pair, what changed, each
/// value with its error bar, its difference and its verdict, the intervals the
/// verdicts read, each target's share, the warnings the plain view rewords, and what
/// the verdicts assume.
fn details(response: &WhatIfResponse) -> String {
    let document = &response.result;
    let mut text = header(document);
    if let Some(pairing) = &document.pairing {
        text.push_str(&pairing_notes(pairing));
    }
    if let Some(changes) = &document.changes {
        text.push_str(&changes_text(changes));
    }
    if !document.values.is_empty() {
        text.push_str(&values_table(&document.values));
        text.push_str(&over_text(document));
        text.push_str(&verdict_notes(document));
    }
    for entry in &document.not_compared {
        let side = entry
            .reason
            .strip_prefix("only_in_")
            .unwrap_or(&entry.reason);
        let _ = writeln!(
            text,
            "not compared: {}{} is only in {side}",
            entry.metric,
            labels_text(&entry.labels)
        );
    }
    for target in &document.targets {
        let _ = writeln!(text, "target {}:", target.target);
        let _ = writeln!(text, "  base   {}", share_text(&target.base));
        if let Some(other) = &target.other {
            let _ = writeln!(text, "  other  {}", share_text(other));
        }
    }
    if document.other.is_some() && !document.targets.is_empty() {
        let shares = if document.targets.len() == 1 {
            "The two shares are"
        } else {
            "Each target's two shares are"
        };
        let _ = writeln!(
            text,
            "{shares} not compared: each is stated with its own interval."
        );
    }
    if document.other.is_some() {
        text.push_str(&closing(document));
    }
    let reworded: Vec<&Diagnostic> = response
        .warnings
        .iter()
        .filter(|w| what_if_says(w))
        .collect();
    if !reworded.is_empty() {
        let _ = writeln!(text, "warnings:");
        for warning in reworded {
            let _ = writeln!(text, "  - {}", without_references(&warning.message));
        }
    }
    if document.other.is_some() && !document.error_rate.assumes.is_empty() {
        let _ = writeln!(text, "assumes:");
        for assumption in &document.error_rate.assumes {
            let _ = writeln!(text, "  - {}", without_references(assumption));
        }
    }
    text
}

/// The first line of the details: the runs and how they pair.
fn header(document: &WhatIfDocument) -> String {
    let run = |label: &str, run: &WhatIfRun| {
        format!(
            "{label} {} ({})",
            run.id,
            count(
                usize::try_from(run.replications).unwrap_or(usize::MAX),
                "run",
                "runs"
            )
        )
    };
    let mut line = format!("what-if · {}", run("base", &document.base));
    if let Some(other) = &document.other {
        let _ = write!(line, " · {}", run("other", other));
    }
    if let Some(pairing) = &document.pairing {
        let _ = write!(line, " · {}", pairing_text(pairing));
    }
    line.push('\n');
    line
}

fn pairing_text(pairing: &Pairing) -> String {
    if pairing.paired {
        let mut text = format!("paired on seeds {}", seeds_text(&pairing.seeds));
        let left = pairing.left_out.base.len() + pairing.left_out.other.len();
        if left > 0 {
            let _ = write!(text, ", {left} seeds of one side only left out");
        }
        return text;
    }
    match pairing.reason.as_deref() {
        Some("no_random_draws") => "exact: a model draws nothing".to_owned(),
        Some("one_common_seed") => {
            "not paired: one seed in common, left out of both; compared as independent samples"
                .to_owned()
        }
        Some(_) | None => {
            "not paired: no seed in common; compared as independent samples".to_owned()
        }
    }
}

/// The window of two paired steady-state experiments, when a side was folded again
/// over it, or when it could not be applied.
fn pairing_notes(pairing: &Pairing) -> String {
    let mut text = String::new();
    if let Some(window) = &pairing.window {
        let why = format!(
            "the later warm-up (base {}, other {}), and no earlier than a tenth of the horizon ({})",
            window.base_warm_up, window.other_warm_up, window.floor
        );
        if window.not_applied.is_some() && window.base_warm_up == window.other_warm_up {
            let _ = writeln!(
                text,
                "both sides are over one window from their warm-up, {}, but it could not start at a tenth of the horizon ({}): a side kept no traces, so each difference may still hold the transient, judged at a nominal level",
                window.base_warm_up, window.floor
            );
        } else if window.not_applied.is_some() {
            let _ = writeln!(
                text,
                "one window from {}, {why}, could not be applied: a side whose warm-up ends earlier keeps no trace, so each difference is over the two sides' own windows, judged at a nominal level",
                window.from
            );
        } else if !window.refolded.is_empty() {
            let sides = match window.refolded.as_slice() {
                [one] => format!("the {one}'s paired runs were"),
                _ => "both sides' paired runs were".to_owned(),
            };
            let _ = writeln!(
                text,
                "differences over one window from {}, {why}: {sides} folded again from their traces; each side's value is over its own window",
                window.from
            );
        }
    }
    text
}

/// The components whose random numbers the two runs do not share.
fn not_shared_text(not_shared: &[String], changes: &[ChangeEntry]) -> String {
    if not_shared.is_empty() {
        return String::new();
    }
    let named: Vec<String> = not_shared
        .iter()
        .map(|id| {
            let path = format!("components.{id}");
            match changes
                .iter()
                .find(|c| c.path == path)
                .and_then(|c| c.only_in.as_deref())
            {
                Some(side) => format!("`{id}` (only in the {side})"),
                None => format!("`{id}`"),
            }
        })
        .collect();
    let verb = if named.len() == 1 { "shares" } else { "share" };
    format!(
        "{} {verb} no random numbers: a renamed component counts as changed.",
        listed(&named, "and")
    )
}

/// When seeds were left out, the differences are over the paired seeds and each side's
/// mean over all of its own.
fn over_text(document: &WhatIfDocument) -> String {
    let (Some(pairing), Some(other)) = (&document.pairing, &document.other) else {
        return String::new();
    };
    if !pairing.paired || pairing.left_out.base.len() + pairing.left_out.other.len() == 0 {
        return String::new();
    }
    format!(
        "differences over {} paired seeds; the means above are over {} and {}\n",
        pairing.seeds.len(),
        document.base.replications,
        other.replications
    )
}

/// How large a difference could hide behind each "no significant difference", why a
/// ± that leaves out 0 can stand beside it, and the rows not counted among the values
/// judged.
fn verdict_notes(document: &WhatIfDocument) -> String {
    let judged = document.error_rate.judged;
    let mut text = String::new();
    let hidden: Vec<&ValueEntry> = document
        .values
        .iter()
        .filter(|v| v.verdict == "no_significant_difference" && v.verdict_interval.is_some())
        .collect();
    let excludes_zero = hidden.iter().any(|v| {
        v.difference
            .accuracy
            .iter()
            .find_map(|a| a.interval.as_ref())
            .is_some_and(|i| (i.mean - i.half_width) * (i.mean + i.half_width) > 0.0)
    });
    if excludes_zero && judged > 1 {
        let _ = writeln!(
            text,
            "The ± above is each difference's own 95 % interval. A verdict reads a wider one, so that all {judged} verdicts hold together at 95 %: a ± that leaves out 0 can still be no significant difference."
        );
    }
    for value in hidden {
        let Some(interval) = &value.verdict_interval else {
            continue;
        };
        let (factor, _, difference_unit) = table_scale(&value.unit);
        let signed = |x: f64| {
            let sign = if x > 0.0 { "+" } else { "" };
            format!("{sign}{}", number_plain(x * factor))
        };
        let at_once = if judged > 1 {
            format!(", {judged} values at once")
        } else {
            String::new()
        };
        let _ = writeln!(
            text,
            "{}{}: no significant difference: the true difference lies between {} and {} {difference_unit} ({} %{at_once})",
            value.metric,
            labels_text(&value.labels),
            signed(interval.lower),
            signed(interval.upper),
            trim(100.0 * interval.level)
        );
    }
    let uncounted: Vec<String> = document
        .values
        .iter()
        .filter(|v| v.verdict != "not_judged" && v.verdict_interval.is_none())
        .map(|v| {
            let why = match no_interval(v) {
                Some("no_variation_observed") => "the same in every pair",
                Some(_) | None => "exact",
            };
            format!("{}{} ({why})", v.metric, labels_text(&v.labels))
        })
        .collect();
    if !uncounted.is_empty() {
        let _ = writeln!(
            text,
            "not counted among the values judged: {}",
            uncounted.join(", ")
        );
    }
    text
}

/// `1..20` for a run of consecutive seeds, else the seeds themselves, or their count.
fn seeds_text(seeds: &[u64]) -> String {
    match (seeds.first(), seeds.last()) {
        (Some(first), Some(last))
            if seeds.len() > 2 && seeds.windows(2).all(|w| w[1] == w[0] + 1) =>
        {
            format!("{first}..{last}")
        }
        _ if seeds.len() <= 5 => seeds
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        _ => format!("({} seeds)", seeds.len()),
    }
}

fn changes_text(changes: &[ChangeEntry]) -> String {
    match changes {
        [] => "no change: the two runs are of one model\n".to_owned(),
        [one] => format!("1 change: {}\n", change_text(one)),
        several => {
            let mut text = format!(
                "{} changes; the differences below may come from any of them\n",
                several.len()
            );
            for change in several {
                let _ = writeln!(text, "  {}", change_text(change));
            }
            text
        }
    }
}

fn change_text(change: &ChangeEntry) -> String {
    let value = |v: Option<&Json>| v.map_or_else(|| "absent".to_owned(), json_text);
    match (change.only_in.as_deref(), change.what.as_deref()) {
        (Some(side), _) => format!("{} only in {side}", change.path),
        (None, Some(what)) => format!(
            "{} {what}: {} → {}",
            change.path,
            value(change.base.as_ref()),
            value(change.other.as_ref())
        ),
        (None, None) => format!(
            "{} {} → {}",
            change.path,
            value(change.base.as_ref()),
            value(change.other.as_ref())
        ),
    }
}

/// A changed value: text as it is, anything else as compact JSON.
fn json_text(value: &Json) -> String {
    match value.as_str() {
        Some(text) => text.to_owned(),
        None => taktsim_model::jcs::canonicalize(value).unwrap_or_else(|_| value.to_pretty()),
    }
}

fn labels_text(labels: &LabelMap) -> String {
    if labels.0.is_empty() {
        String::new()
    } else {
        let pairs: Vec<String> = labels.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("[{}]", pairs.join(","))
    }
}

/// The scale and units the details' table reads a row in: a rate per hour, a share in
/// percent and its difference in points.
fn table_scale(unit: &str) -> (f64, String, String) {
    match unit {
        "share" => (100.0, "%".to_owned(), "points".to_owned()),
        "s" => (1.0, "s".to_owned(), "s".to_owned()),
        unit => match unit.strip_suffix("/s") {
            Some(per) => (3600.0, format!("{per}/h"), format!("{per}/h")),
            None => (1.0, unit.to_owned(), unit.to_owned()),
        },
    }
}

fn values_table(values: &[ValueEntry]) -> String {
    let rows: Vec<[String; 5]> = values
        .iter()
        .map(|v| {
            let (factor, unit, difference_unit) = table_scale(&v.unit);
            let side = |value: Option<f64>, accuracy: &[Accuracy]| {
                value.map_or_else(
                    || "undefined".to_owned(),
                    |x| {
                        let hw = side_half_width(accuracy).map(|h| h * factor);
                        format!("{} {unit}", number(x * factor, hw))
                    },
                )
            };
            let interval = v
                .difference
                .accuracy
                .iter()
                .find_map(|a| a.interval.as_ref());
            let difference = v.difference.value.map_or_else(
                || "undefined".to_owned(),
                |d| {
                    let hw = interval.map(|i| i.half_width * factor).filter(|h| *h > 0.0);
                    let sign = if d > 0.0 { "+" } else { "" };
                    format!("{sign}{} {difference_unit}", number(d * factor, hw))
                },
            );
            let verdict = match v.verdict.as_str() {
                "no_significant_difference" => "no significant difference".to_owned(),
                "not_judged" => {
                    let reason = no_interval(v).unwrap_or("no interval");
                    format!("not judged: {}", reason.replace('_', " "))
                }
                other => other.to_owned(),
            };
            [
                format!("{}{}", v.metric, labels_text(&v.labels)),
                side(v.base.value, &v.base.accuracy),
                side(v.other.value, &v.other.accuracy),
                difference,
                verdict,
            ]
        })
        .collect();
    let head = [
        String::new(),
        "base".to_owned(),
        "other".to_owned(),
        "other − base (95 %)".to_owned(),
        String::new(),
    ];
    let mut widths = [0_usize; 4];
    for row in std::iter::once(&head).chain(&rows) {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut text = String::new();
    for row in std::iter::once(&head).chain(&rows) {
        let mut line = String::new();
        for (width, cell) in widths.iter().zip(row) {
            let pad = width - cell.chars().count();
            let _ = write!(line, "{cell}{}   ", " ".repeat(pad));
        }
        line.push_str(&row[4]);
        let _ = writeln!(text, "{}", line.trim_end());
    }
    text
}

fn share_text(side: &TargetSide) -> String {
    let Some(value) = side.value else {
        return format!(
            "undefined: the row is defined in no run ({} undefined)",
            side.undefined
        );
    };
    let mut text = format!(
        "{} of {} runs reach it ({} %",
        side.reached,
        side.of,
        number_plain(value * 100.0)
    );
    for accuracy in &side.accuracy {
        match (&accuracy.interval, accuracy.reason.as_deref()) {
            (Some(i), _) => {
                let _ = write!(
                    text,
                    "; 95 % from {} to {} %",
                    number_plain(i.lower * 100.0),
                    number_plain(i.upper * 100.0)
                );
            }
            (None, Some("no_random_draws")) => text.push_str("; exact, the model draws nothing"),
            (None, _) => {}
        }
    }
    text.push(')');
    if side.undefined > 0 {
        let _ = write!(text, "; {} runs left out, undefined", side.undefined);
    }
    text
}

fn closing(document: &WhatIfDocument) -> String {
    let rate = &document.error_rate;
    let mut text = String::new();
    let values = if rate.judged == 1 { "value" } else { "values" };
    let _ = write!(
        text,
        "One comparison of two runs, {} {values} judged",
        rate.judged
    );
    if rate.judged > 1 {
        let level = 100.0 * (1.0 - rate.stated / f64::from(rate.judged));
        let _ = write!(
            text,
            ", each verdict at {} % so that all hold together at 95 %; ask about one with --metric for a sharper verdict",
            trim(level)
        );
    }
    text.push_str(".\n");
    if rate.nominal > 0 {
        let _ = writeln!(
            text,
            "{} of them judged at a nominal level: see what the verdicts assume below.",
            rate.nominal
        );
    }
    text
}

/// `x` with up to four decimals and no trailing zeros: `99.375`, `97.5`.
fn trim(x: f64) -> String {
    let text = format!("{x:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consecutive_seeds_are_a_range() {
        assert_eq!(seeds_text(&[1, 2, 3, 4]), "1..4");
        assert_eq!(seeds_text(&[1, 3]), "1, 3");
        assert_eq!(seeds_text(&[1, 3, 5, 7, 9, 11]), "(6 seeds)");
    }

    #[test]
    fn a_change_reads_as_from_to() {
        let change = ChangeEntry {
            path: "components.buffer.capacity".into(),
            base: Some(Json::from("5 parts")),
            other: Some(Json::from("40 parts")),
            only_in: None,
            what: None,
        };
        assert_eq!(
            changes_text(std::slice::from_ref(&change)),
            "1 change: components.buffer.capacity 5 parts → 40 parts\n"
        );
        assert_eq!(change_plain(&change), "buffer capacity, 5 parts → 40 parts");
        assert_eq!(
            changes_text(&[]),
            "no change: the two runs are of one model\n"
        );
    }

    #[test]
    fn levels_are_trimmed() {
        assert_eq!(trim(99.375), "99.375");
        assert_eq!(trim(97.5), "97.5");
        assert_eq!(trim(95.0), "95");
    }

    use taktsim_model::{Format, decode_str};

    /// A value's entry: `metric` with `labels`, in `unit`, the two sides with their
    /// half-widths, the difference with its own interval's half-width, the verdict and,
    /// for `no_significant_difference`, the verdict's interval.
    fn value(
        metric: &str,
        labels: &str,
        unit: &str,
        sides: (f64, f64),
        half_width: f64,
        verdict: &str,
        reason: Option<&str>,
    ) -> String {
        let (base, other) = sides;
        let side = |x: f64| {
            format!(
                r#"{{"value": {x}, "values": [{x}, {x}], "accuracy": [{{"kind": "sampling",
                  "interval": {{"mean": {x}, "half_width": {half_width}, "std_dev": 1, "replications": 20, "level": 0.95}}}}]}}"#
            )
        };
        let d = other - base;
        let accuracy = match reason {
            Some(reason) => format!(r#"{{"kind": "none", "reason": "{reason}"}}"#),
            None => format!(
                r#"{{"kind": "paired", "interval": {{"mean": {d}, "half_width": {h}, "level": 0.95,
                  "standard_error": 1, "degrees_of_freedom": 19}}}}"#,
                h = half_width / 2.0
            ),
        };
        let verdict_interval = match (verdict, reason) {
            ("no_significant_difference", None) => format!(
                r#", "verdict_interval": {{"level": 0.99, "half_width": {h}, "lower": {lo}, "upper": {hi}, "degrees_of_freedom": 19}}"#,
                h = half_width,
                lo = d - half_width,
                hi = d + half_width
            ),
            _ => String::new(),
        };
        format!(
            r#"{{"metric": "{metric}", "labels": {labels}, "unit": "{unit}",
              "base": {b}, "other": {o},
              "over": {{"base": {{"from": "0s", "to": "8h"}}, "other": {{"from": "0s", "to": "8h"}}}},
              "difference": {{"value": {d}, "accuracy": [{accuracy}]}},
              "verdict": "{verdict}"{verdict_interval}, "claim": "covered"}}"#,
            b = side(base),
            o = side(other)
        )
    }

    /// A what-if of `values`, with `changes`, `targets` and `pairing` as given.
    fn document(values: &[String], changes: &str, targets: &str, pairing: &str) -> WhatIfDocument {
        let provenance = format!(
            r#"{{"engine": "taktsim-core", "engine_version": "0.1.0", "package": "taktsim-components",
              "package_version": "0.1.0", "model_hash": "{h}", "system_hash": "{h}",
              "platform": "x86_64-linux", "seeds": [1, 2]}}"#,
            h = "0".repeat(64)
        );
        let run = |id: &str| {
            format!(
                r#"{{"id": "{id}", "complete": true, "stop_reason": "seeds_finished", "replications": 20, "provenance": {provenance}}}"#
            )
        };
        let judged = values.len();
        let json = format!(
            r#"{{"format": "taktsim-what-if/1", "base": {base}, "other": {other},
              "changes": {changes}, "pairing": {pairing}, "streams": {{"not_shared": []}},
              "values": [{values}],
              "counts": {{"higher": 0, "lower": 0, "no_significant_difference": 0, "not_judged": 0}},
              "error_rate": {{"stated": 0.05, "judged": {judged}, "covered": {judged}, "nominal": 0,
                "correction": "bonferroni", "scope": "one_comparison",
                "assumes": ["intervals cover 95 % on long runs (ADR-0027), less on short ones"]}},
              "not_compared": [{{"metric": "state_shares(weld)", "labels": {{"resource": "weld", "state": "stopped"}}, "reason": "only_in_base"}}],
              "targets": {targets}, "taktsim_version": "0.1.0"}}"#,
            base = run("exp-1"),
            other = run("exp-2"),
            values = values.join(", ")
        );
        decode_str(&json, Format::Json).unwrap()
    }

    const PAIRED: &str =
        r#"{"paired": true, "seeds": [1, 2], "left_out": {"base": [], "other": []}}"#;
    const ONE_CHANGE: &str =
        r#"[{"path": "components.buffer.capacity", "base": "5 parts", "other": "40 parts"}]"#;

    fn response(result: WhatIfDocument, warnings: Vec<Diagnostic>) -> WhatIfResponse {
        WhatIfResponse {
            result,
            text: String::new(),
            warnings,
        }
    }

    /// Each verdict in plain words, with both values and the size of the difference;
    /// a value too small to tell with the range it lies in; one not judged with why and
    /// the fix; two metrics that say the same in the same words, once; and the
    /// strictness of judging several at once.
    #[test]
    fn each_verdict_reads_in_plain_words() {
        let values = [
            value(
                "throughput(sink)",
                "{}",
                "items/s",
                (0.015_167, 0.015_778),
                0.00025,
                "higher",
                None,
            ),
            value(
                "state_shares(weld)",
                r#"{"resource": "weld", "state": "setup"}"#,
                "share",
                (0.253, 0.184),
                0.006,
                "lower",
                None,
            ),
            value(
                "lead_time(sink)",
                r#"{"statistic": "mean"}"#,
                "s",
                (145.0, 250.0),
                115.0,
                "no_significant_difference",
                None,
            ),
            value(
                "wip()",
                "{}",
                "items",
                (2.19, 3.9),
                1.0,
                "not_judged",
                Some("too_few_pairs"),
            ),
            value(
                "setup_share(cut)",
                "{}",
                "share",
                (0.0, 0.0),
                0.0,
                "no_significant_difference",
                Some("no_variation_observed"),
            ),
            value(
                "state_shares(cut)",
                r#"{"resource": "cut", "state": "setup"}"#,
                "share",
                (0.0, 0.0),
                0.0,
                "no_significant_difference",
                Some("no_variation_observed"),
            ),
        ];
        let text = what_if(
            &response(document(&values, ONE_CHANGE, "[]", PAIRED), vec![]),
            Detail::Plain,
        );
        assert_eq!(
            text,
            "Of 6 values: 1 higher with the change, 1 lower, 1 with no significant difference, 1 not judged and 2 the same in every pair of runs.\n\
             \n\
             The change: buffer capacity, 5 parts → 40 parts.\n\
             \n\
             Higher with the change: sink parts per hour, 54.6 → 56.8, by 2.2 ± 0.5.\n\
             Lower with the change: weld changing over, 25 % → 18 %, by 6.9 ± 0.3 points.\n\
             No significant difference: sink time from start to finish, 2 min 30 s → 4 min 10 s; the difference lies between -10 s and +3 min 40 s.\n\
             Not judged: line parts inside, 2 → 4: fewer than two pairs of runs have it; run both with the same --seed list of at least 2 seeds.\n\
             The same in every pair of runs: cut changing over.\n\
             \n\
             With 6 values judged at once, each verdict is stricter, so that all 6 hold together 95 % sure: ask about one with --metric for a sharper verdict.\n\
             Weld in a planned stop is only in the base, so it is not compared.\n\
             \n\
             Each value with its ±, the ids, the pairing and what the verdicts assume: --details\n"
        );
    }

    /// A value that is higher never prints its two sides the same: where the rounding
    /// would, both keep the places that first tell them apart.
    #[test]
    fn a_value_that_moved_never_prints_its_sides_the_same() {
        let values = [value(
            "utilization(cut)",
            "{}",
            "share",
            (0.5612, 0.5649),
            0.002,
            "higher",
            None,
        )];
        let text = what_if(
            &response(document(&values, "[]", "[]", PAIRED), vec![]),
            Detail::Plain,
        );
        assert!(
            text.starts_with(
                "Higher in the other runs: utilization(cut), 56.1 % → 56.5 %, by 0.37 ± 0.10 points.\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("\nNo change: both are runs of one model.\n"),
            "{text}"
        );
    }

    /// Each target: the share of runs on each side that reach it, with what the runs
    /// can tell of it; a value too long for a sentence, such as a shift pattern, is said
    /// to have changed.
    #[test]
    fn a_target_says_the_share_of_runs_and_its_range() {
        let side = |reached: u32, lower: f64, upper: f64| {
            format!(
                r#"{{"reached": {reached}, "of": 20, "undefined": 0, "value": {v},
                  "accuracy": [{{"kind": "binomial", "method": "clopper_pearson",
                    "interval": {{"lower": {lower}, "upper": {upper}, "level": 0.95}}}}]}}"#,
                v = f64::from(reached) / 20.0
            )
        };
        let targets = format!(
            r#"[{{"target": "delivered(sink) >= 450 parts", "metric": "delivered(sink)", "labels": {{}},
               "operator": "at_least", "value": 450, "unit": "items",
               "base": {}, "other": {}}}]"#,
            side(2, 0.0123, 0.317),
            side(13, 0.408, 0.846)
        );
        let pattern = format!(
            r#"[{{"shift": "early", "from": "06:00", "to": "14:00", "days": {}}}]"#,
            r#"["mon", "tue", "wed"]"#
        );
        let changes = format!(
            r#"[{{"path": "components.two-shift.pattern", "base": {pattern}, "other": []}}]"#
        );
        let values = [value(
            "throughput(sink)",
            "{}",
            "items/s",
            (0.015, 0.0156),
            0.0001,
            "higher",
            None,
        )];
        let text = what_if(
            &response(document(&values, &changes, &targets, PAIRED), vec![]),
            Detail::Plain,
        );
        assert!(
            text.contains(
                "\nThe change: two-shift pattern, changed (--details shows how).\n\
                 \n\
                 delivered(sink) >= 450 parts: in 2 of 20 base runs (10 %; 95 % sure between 1 % and 32 %), and in 13 of 20 other runs (65 %; 95 % sure between 41 % and 85 %).\n"
            ),
            "{text}"
        );
    }

    /// The pairing, in plain words: runs with no seed in common, and a window that
    /// could not be applied, with the fix; the details keep the technical lines, the
    /// warnings' own words and the assumptions without their references.
    #[test]
    fn a_pairing_that_could_not_be_made_is_said_with_its_fix() {
        let values = [value(
            "throughput(sink)",
            "{}",
            "items/s",
            (0.0981, 0.0972),
            0.004,
            "no_significant_difference",
            None,
        )];
        let unpaired = r#"{"paired": false, "seeds": [], "left_out": {"base": [], "other": []}, "reason": "no_common_seeds"}"#;
        let text = what_if(
            &response(document(&values, ONE_CHANGE, "[]", unpaired), vec![]),
            Detail::Plain,
        );
        assert!(
            text.contains("\nThe two have no seed in common, so their runs could not be paired, and each difference is less sure than a paired one: run both with the same --seed list.\n"),
            "{text}"
        );
        let windowed = r#"{"paired": true, "seeds": [1, 2], "left_out": {"base": [], "other": []},
          "window": {"from": "5min", "base_warm_up": "1min", "other_warm_up": "5min", "floor": "5min",
            "refolded": [], "not_applied": "traces_not_kept"}}"#;
        let warning = Diagnostic::warning(
            WINDOWS_DIFFER,
            "every paired difference should be over one window (ADR-0038 §3)",
        );
        assert!(what_if_says(&warning));
        let response = response(document(&values, ONE_CHANGE, "[]", windowed), vec![warning]);
        let plain = what_if(&response, Detail::Plain);
        assert!(
            plain.contains("\nThe two count from different warm-ups (1min and 5min), and a run kept no trace to count both from 5min, so each difference also holds what each side had inside at its own start: its verdict is less sure than it says. Give both a warm-up of at least 5min: --set experiment.warm_up=5min\n"),
            "{plain}"
        );
        let full = what_if(&response, Detail::Full);
        for said in [
            "\nDetails\nwhat-if · base exp-1 (20 runs) · other exp-2 (20 runs) · paired on seeds 1, 2\n",
            "\nwarnings:\n  - every paired difference should be over one window\n",
            "\nassumes:\n  - intervals cover 95 % on long runs, less on short ones\n",
        ] {
            assert!(full.contains(said), "{said}\n{full}");
        }
        assert!(!full.contains("ADR-"), "{full}");
        assert!(!full.contains("(v0."), "{full}");
    }

    #[test]
    fn the_view_says_the_warnings_it_names() {
        for (kind, said) in [
            (NOT_JUDGED, true),
            (WINDOWS_DIFFER, true),
            (FLOOR_NOT_APPLIED, true),
            ("run.seed_unused", false),
        ] {
            assert_eq!(
                what_if_says(&Diagnostic::warning(kind, "…")),
                said,
                "{kind}"
            );
        }
    }
}
