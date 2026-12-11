//! A what-if for a person (ADR-0038 §13): the runs and how they pair, what changed,
//! one line per value with each side, the difference and its verdict, and each
//! target's share. `--format json` prints the document itself.

use std::fmt::Write as _;

use taktsim_model::Json;
use taktsim_run::{
    Accuracy, AccuracyKind, ChangeEntry, LabelMap, Pairing, TargetSide, ValueEntry, WhatIfDocument,
    WhatIfRun,
};

use taktsim_run::text::numbers::{number, number_plain};

/// The what-if as text.
pub(crate) fn what_if_text(document: &WhatIfDocument) -> String {
    let mut text = header(document);
    if let Some(pairing) = &document.pairing {
        text.push_str(&pairing_notes(pairing));
    }
    if let Some(changes) = &document.changes {
        text.push_str(&changes_text(changes));
        text.push_str(&not_shared_text(&document.streams.not_shared, changes));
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
    text
}

/// The first line: the runs and how they pair.
fn header(document: &WhatIfDocument) -> String {
    let run = |label: &str, run: &WhatIfRun| {
        let runs = if run.replications == 1 {
            "1 run".to_owned()
        } else {
            format!("{} runs", run.replications)
        };
        format!("{label} {} ({runs})", run.id)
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

/// What a person needs to know of the pairing beyond the first line: the fix for runs
/// that could not pair (ADR-0038 §3), and the one window of two paired steady-state
/// experiments, when a side was folded again over it (amended by PR #120).
fn pairing_notes(pairing: &Pairing) -> String {
    let mut text = String::new();
    if !pairing.paired {
        match pairing.reason.as_deref() {
            Some("no_common_seeds") => text.push_str(
                "could not pair: the runs have no seed in common; the interval is wider than a paired one. Run both with the same --seed list.\n",
            ),
            Some("one_common_seed") => text.push_str(
                "could not pair: the runs have one seed in common, too few to pair, so it is left out of both; the interval is wider than a paired one. Run both with the same --seed list of at least 2 seeds.\n",
            ),
            Some(_) | None => {}
        }
    }
    if let Some(window) = &pairing.window {
        let why = format!(
            "the later warm-up (base {}, other {}), and no earlier than a tenth of the horizon ({})",
            window.base_warm_up, window.other_warm_up, window.floor
        );
        if window.not_applied.is_some() && window.base_warm_up == window.other_warm_up {
            let _ = writeln!(
                text,
                "both sides are over one window from their warm-up, {}, but it could not start at a tenth of the horizon ({}): a side kept no traces, so each difference may still hold the transient, judged at a nominal level. Give both a warm-up of at least {}: --set experiment.warm_up={}",
                window.base_warm_up, window.floor, window.from, window.from
            );
        } else if window.not_applied.is_some() {
            let _ = writeln!(
                text,
                "one window from {}, {why}, could not be applied: a side whose warm-up ends earlier keeps no trace, so each difference is over the two sides' own windows, judged at a nominal level. Give both a warm-up of at least {}: --set experiment.warm_up={}",
                window.from, window.from, window.from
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

/// ADR-0038 §3: the components whose random numbers the two runs do not share.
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
                Some(side) => format!("`{id}` (only in {side})"),
                None => format!("`{id}`"),
            }
        })
        .collect();
    let list = match named.as_slice() {
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    };
    let verb = if named.len() == 1 { "shares" } else { "share" };
    format!("{list} {verb} no random numbers: a renamed component counts as changed.\n")
}

/// ADR-0038 §4: when seeds were left out, the differences are over the paired seeds and
/// each side's mean over all of its own.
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

/// ADR-0038 §5: how large a difference could hide behind each "no significant
/// difference", why a ± that leaves out 0 can stand beside it, and the rows not counted
/// among the values judged.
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
        let (factor, _, difference_unit) = scale(&value.unit);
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
            let why = match v
                .difference
                .accuracy
                .iter()
                .find_map(|a| a.reason.as_deref())
            {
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

/// The scale and unit a person reads a row in: a rate per hour, a share in percent.
fn scale(unit: &str) -> (f64, String, String) {
    match unit {
        "share" => (100.0, "%".to_owned(), "points".to_owned()),
        "s" => (1.0, "s".to_owned(), "s".to_owned()),
        unit => match unit.strip_suffix("/s") {
            Some(per) => (3600.0, format!("{per}/h"), format!("{per}/h")),
            None => (1.0, unit.to_owned(), unit.to_owned()),
        },
    }
}

fn sampling_half_width(accuracy: &[Accuracy]) -> Option<f64> {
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

fn values_table(values: &[ValueEntry]) -> String {
    let rows: Vec<[String; 5]> = values
        .iter()
        .map(|v| {
            let (factor, unit, difference_unit) = scale(&v.unit);
            let side = |value: Option<f64>, accuracy: &[Accuracy]| {
                value.map_or_else(
                    || "undefined".to_owned(),
                    |x| {
                        let hw = sampling_half_width(accuracy).map(|h| h * factor);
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
                    let reason = v
                        .difference
                        .accuracy
                        .iter()
                        .find_map(|a| a.reason.as_deref())
                        .unwrap_or("no interval");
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
            "undefined: the row is defined in no replication ({} undefined)",
            side.undefined
        );
    };
    let mut text = format!(
        "{} of {} replications reach it ({} %",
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
        let _ = write!(
            text,
            "; {} replications left out, undefined",
            side.undefined
        );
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
    text.push_str(". Comparing many designs at once waits for experiment (v0.4).\n");
    if rate.nominal > 0 {
        let _ = writeln!(
            text,
            "{} of them judged at a nominal level: see error_rate.assumes in --format json.",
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
            changes_text(&[change]),
            "1 change: components.buffer.capacity 5 parts → 40 parts\n"
        );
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
}
