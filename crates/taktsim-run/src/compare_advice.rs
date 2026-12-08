//! The words of a comparison where a reader needs more than the verdict: why it
//! failed (issue #134), what its periods are called (issue #138), and, beside a value
//! that agrees but is not shown within its threshold, the gap's interval with its ends
//! (issue #135) and whether more seeds could show the value within, and how many
//! (issue #139). Words only: the verdicts stay ADR-0036's.

use crate::comparison::{CheckEntry, ComparisonDocument};

/// The most seeds the advice names, as a multiple of those run; past it, seeds would
/// barely narrow the interval and the advice says so.
const MOST_SEEDS_FACTOR: usize = 100;

/// The clause after "agrees, but": what these data cannot show, the gap's interval at
/// its level with its ends and on which side of zero it lies, and the largest gap that
/// would not show. `threshold` is the threshold in words.
pub(crate) fn not_shown(e: &CheckEntry, threshold: &str) -> String {
    let beyond = format!(
        "a gap up to {} {} would not show",
        short(e.differs_beyond.unwrap_or_default()),
        e.unit
    );
    let Some((value, half, level)) = e
        .gap
        .as_ref()
        .and_then(|g| Some((g.value, g.half_width?, g.level)))
    else {
        return format!("these data cannot show it is within {threshold}: {beyond}");
    };
    let (low, high) = (value - half, value + half);
    let level = level.map_or_else(String::new, |l| format!("{} % ", short(l * 100.0)));
    let side = if low > 0.0 {
        ", above zero: the model is higher than the plant"
    } else if high < 0.0 {
        ", below zero: the model is lower than the plant"
    } else {
        ""
    };
    format!(
        "these data cannot show it is within {threshold}: the gap's {level}interval is {} to {} {}{side}; {beyond}",
        fixed(low),
        fixed(high),
        e.unit
    )
}

/// What more data would do for a value that agrees but is not shown within its
/// threshold: the end of the warning's message, and its example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Advice {
    /// The end of the message, after the clause of [`not_shown`].
    pub(crate) text: String,
    /// The diagnostic's example.
    pub(crate) example: String,
}

/// The part of the gap's variance that falls as 1/n with n seeds: known, or at most
/// this much.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SeedShare {
    Exact(f64),
    AtMost(f64),
}

/// Whether more seeds could show `e` within its threshold, and how many, if the gap
/// stayed where it is.
///
/// The gap's variance is a part that seeds narrow, as 1/n, and a part they do not (the
/// plant's periods, or a measured period's own spread). Its form (`gap.method`) says
/// which: Welch's `s_x²/n + s_y²/p`; a prediction from the simulated values,
/// `s_x² (1 + 1/n)`; over calendar shifts, `(1 + 1/n) s_x̄² + c` (ADR-0042 §2), whose
/// seed part is at most 1/(n + 1) of the whole; none for an exact model. With the t
/// quantile held, n' seeds give the half-width `h √(share · n/n' + 1 − share)`, and
/// the value is shown within once `|gap| + h' ≤ threshold`.
pub(crate) fn more_data(e: &CheckEntry) -> Advice {
    let generic = Advice {
        text: "run more seeds or compare more periods".to_owned(),
        example: "more seeds (--seed 1..30) or more periods".to_owned(),
    };
    let Some(gap) = &e.gap else {
        return generic;
    };
    let Some(half) = gap.half_width.filter(|h| *h > 0.0) else {
        return generic;
    };
    let room = e.threshold.value - gap.value.abs();
    if room <= 0.0 {
        return Advice {
            text: format!(
                "more data would not show it within: the gap itself, {} {}, is beyond the threshold, so more seeds or periods could rather show that it differs",
                short(gap.value.abs()),
                e.unit
            ),
            example: "more seeds or more periods, to show whether it differs".to_owned(),
        };
    }
    let simulated: Vec<f64> = e.simulated.values.iter().flatten().copied().collect();
    let measured: Vec<f64> = e.measured.values.iter().flatten().copied().collect();
    let n = simulated.len();
    let share = match gap.method.as_deref() {
        Some("welch") => match welch_share(&simulated, &measured) {
            Some(share) => SeedShare::Exact(share),
            None => return generic,
        },
        Some("prediction_from_simulated") => SeedShare::Exact(1.0 / (count(n) + 1.0)),
        // n counts the replications with a value; the judgement uses those with a value
        // in every compared shift, which is all of them unless a shift lacks one.
        Some("prediction_both_spreads") => SeedShare::AtMost(1.0 / (count(n) + 1.0)),
        Some("measured_only") => SeedShare::Exact(0.0),
        Some("simulated_only") => SeedShare::Exact(1.0),
        Some("prediction_from_measured") => {
            return Advice {
                text: "run more seeds: one replication gives the model no spread of its own"
                    .to_owned(),
                example: "--seed 1..10".to_owned(),
            };
        }
        _ => return generic,
    };
    advise(share, n, half, room)
}

/// The advice for a seed share `share` of the variance, with `n` seeds run, the
/// half-width `half` and `room`, the half-width that would show the value within.
fn advise(share: SeedShare, n: usize, half: f64, room: f64) -> Advice {
    let periods = |why: &str| Advice {
        text: format!("more seeds would not show it within: {why}; compare more periods"),
        example: "more periods".to_owned(),
    };
    let (SeedShare::Exact(fraction) | SeedShare::AtMost(fraction)) = share;
    if fraction <= 0.0 {
        return periods("the model draws nothing here, so seeds change nothing");
    }
    let kept = 1.0 - fraction;
    let ratio = room / half;
    let reachable = ratio * ratio - kept;
    if reachable <= 0.0 {
        return periods("the rest of the interval comes from the spread over the periods compared");
    }
    let seeds = (fraction * count(n) / reachable).ceil();
    let most = n.max(1).saturating_mul(MOST_SEEDS_FACTOR);
    if seeds > count(most) {
        return periods(&format!(
            "about {} seeds would be needed, more than {MOST_SEEDS_FACTOR} times those run",
            short(seeds)
        ));
    }
    let words = match share {
        SeedShare::Exact(_) => "about",
        SeedShare::AtMost(_) => "at least",
    };
    let seeds = short(seeds);
    Advice {
        text: format!(
            "{words} {seeds} seeds (--seed 1..{seeds}) could show it within, if the gap stays where it is"
        ),
        example: format!("--seed 1..{seeds}"),
    }
}

/// Welch's seed share `(s_x²/n) / (s_x²/n + s_y²/p)`, if both sides have two values and
/// a spread.
fn welch_share(simulated: &[f64], measured: &[f64]) -> Option<f64> {
    let a = variance(simulated)? / count(simulated.len());
    let b = variance(measured)? / count(measured.len());
    let total = a + b;
    (total > 0.0).then(|| a / total)
}

/// The sample variance of `values`, if there are two.
fn variance(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let n = count(values.len());
    let mean = values.iter().sum::<f64>() / n;
    let squares: f64 = values.iter().map(|v| (v - mean) * (v - mean)).sum();
    Some(squares / (n - 1.0))
}

/// The first line of a comparison's text: passed or failed, and, when a value is not
/// judged, why (issue #134), since a value not judged fails the comparison.
pub(crate) fn headline(document: &ComparisonDocument) -> String {
    let c = &document.counts;
    let total = c.agree + c.differ + c.not_judged;
    if document.passed && c.agree_not_shown > 0 {
        format!(
            "passed, but {} of {total} values could not be shown within their thresholds\n",
            c.agree_not_shown
        )
    } else if document.passed {
        format!("passed: all {total} values agree\n")
    } else if c.not_judged > 0 {
        // Issue #134: name why, since a value not judged fails the comparison.
        format!(
            "failed: {} of {total} values differ, {} not judged ({}); a value not judged fails the comparison\n",
            c.differ,
            c.not_judged,
            not_judged_reasons(document)
        )
    } else {
        format!(
            "failed: {} of {total} values differ, {} not judged\n",
            c.differ, c.not_judged
        )
    }
}

/// What the compared periods are called, by kind and count: `shift`, `shifts`,
/// `period` or `periods`.
pub(crate) fn periods_word(document: &ComparisonDocument) -> &'static str {
    // Issue #138: one shift, not "1 shifts".
    match (
        document.periods.iter().any(|p| p.shift.is_some()),
        document.periods.len(),
    ) {
        (true, 1) => "shift",
        (true, _) => "shifts",
        (false, 1) => "period",
        (false, _) => "periods",
    }
}

/// The reasons of the values not judged, each once, in the order of the checks:
/// `no_spread`, or `no_spread, no_measured_value`.
fn not_judged_reasons(document: &ComparisonDocument) -> String {
    let mut reasons: Vec<&str> = Vec::new();
    for entry in &document.checks {
        if entry.verdict == "not_judged" {
            let reason = entry.reason.as_deref().unwrap_or("no interval");
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
    }
    reasons.join(", ")
}

/// A count as a number. Counts here are replications and periods, far below 2⁵³.
#[allow(clippy::cast_precision_loss)] // Below 2⁵³, so exact.
fn count(n: usize) -> f64 {
    n as f64
}

/// `v` to six decimals, without a minus on zero.
fn fixed(v: f64) -> String {
    let text = format!("{v:.6}");
    if text
        .trim_start_matches('-')
        .bytes()
        .all(|b| b == b'0' || b == b'.')
    {
        text.trim_start_matches('-').to_owned()
    } else {
        text
    }
}

/// `v` to six decimals without trailing zeros.
fn short(v: f64) -> String {
    let text = format!("{v:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{Advice, SeedShare, advise, more_data, not_shown, welch_share};
    use crate::comparison::{CheckEntry, DataEntry, Gap, RowEntry, SideEntry, ThresholdEntry};

    fn entry(gap: f64, half: f64, method: &str, simulated: &[f64], measured: &[f64]) -> CheckEntry {
        let side = |values: &[f64]| SideEntry {
            value: None,
            values: values.iter().map(|v| Some(*v)).collect(),
            accuracy: vec![],
            undefined: None,
            ignored: None,
        };
        CheckEntry {
            metric: "throughput(sink)".into(),
            data: DataEntry {
                entity: "Line".into(),
                signal: "good".into(),
                kind: "counter".into(),
            },
            row: RowEntry {
                statistic: None,
                factor: None,
                code: None,
                states: None,
            },
            unit: "items/s".into(),
            simulated: side(simulated),
            measured: side(measured),
            gap: Some(Gap {
                value: gap,
                half_width: Some(half),
                level: Some(0.99),
                degrees_of_freedom: Some(9),
                method: Some(method.into()),
                spread_ratio: None,
            }),
            threshold: ThresholdEntry {
                relative: None,
                absolute: Some(0.05),
                value: 0.05,
            },
            verdict: "agrees".into(),
            shown_within_threshold: Some(false),
            differs_beyond: Some(0.05 + half),
            reason: None,
            per_shift: None,
        }
    }

    /// Issue #135: the ends of the interval, and the side of zero when it is shown.
    #[test]
    fn the_interval_is_given_with_its_ends() {
        let e = entry(0.074_068, 0.057_181, "welch", &[1.0, 2.0], &[1.0, 2.0]);
        assert_eq!(
            not_shown(&e, "0.05 items/s"),
            "these data cannot show it is within 0.05 items/s: the gap's 99 % interval is 0.016887 to 0.131249 items/s, above zero: the model is higher than the plant; a gap up to 0.107181 items/s would not show"
        );
        let e = entry(-0.074_068, 0.057_181, "welch", &[1.0, 2.0], &[1.0, 2.0]);
        assert!(not_shown(&e, "t").contains(
            "-0.131249 to -0.016887 items/s, below zero: the model is lower than the plant;"
        ));
        let e = entry(0.01, 0.057_181, "welch", &[1.0, 2.0], &[1.0, 2.0]);
        assert!(not_shown(&e, "t").contains("interval is -0.047181 to 0.067181 items/s; a gap"));
    }

    /// Issue #139, a prediction over 30 seeds: seeds narrow 1/31 of the variance, so
    /// they cannot halve the interval.
    #[test]
    fn seeds_cannot_narrow_a_prediction() {
        let sims: Vec<f64> = (0..30).map(f64::from).collect();
        let e = entry(0.02, 0.05, "prediction_from_simulated", &sims, &[1.0]);
        let advice = more_data(&e);
        assert_eq!(advice.example, "more periods");
        assert!(
            advice.text.contains(
                "the rest of the interval comes from the spread over the periods compared"
            ),
            "{}",
            advice.text
        );
    }

    /// Issue #139: a gap beyond the threshold cannot be shown within by any data.
    #[test]
    fn a_gap_beyond_the_threshold_gets_no_seeds() {
        let e = entry(
            0.074_068,
            0.057_181,
            "prediction_both_spreads",
            &[1.0, 2.0],
            &[1.0, 2.0],
        );
        let advice = more_data(&e);
        assert!(
            advice.text.starts_with(
                "more data would not show it within: the gap itself, 0.074068 items/s"
            ),
            "{}",
            advice.text
        );
    }

    /// Issue #139, Welch: the seed share read from both sides' values.
    #[test]
    fn welch_reads_the_share_from_both_sides() {
        // s_x² = 1 over n = 3 (a = 1/3); s_y² = 8 over p = 2 (b = 4): share 1/13.
        let share = welch_share(&[1.0, 2.0, 3.0], &[1.0, 5.0]).unwrap();
        assert!((share - 1.0 / 13.0).abs() < 1e-15, "{share}");
        // One measured value has no spread of its own: no Welch share.
        assert_eq!(welch_share(&[1.0, 2.0, 3.0], &[1.0]), None);
    }

    /// Issue #139: the number of seeds that would show it within, worked out by hand.
    #[test]
    fn the_seeds_that_would_do() {
        assert_eq!(
            advise(SeedShare::Exact(5.0 / 6.0), 4, 0.05, 0.03),
            // ratio² = 0.36, kept = 1/6: reachable = 0.36 − 1/6 = 0.19333…;
            // seeds = (5/6 · 4) / 0.19333… = 17.24… → 18.
            Advice {
                text: "about 18 seeds (--seed 1..18) could show it within, if the gap stays where it is".into(),
                example: "--seed 1..18".into(),
            }
        );
        // An upper bound on the share gives a lower bound on the seeds.
        assert!(
            advise(SeedShare::AtMost(5.0 / 6.0), 4, 0.05, 0.03)
                .text
                .starts_with("at least 18 seeds")
        );
        // Too many seeds: past 100 times those run.
        let far = advise(SeedShare::Exact(0.5), 4, 0.05, 0.0355);
        assert!(
            far.text.contains("more than 100 times those run"),
            "{}",
            far.text
        );
        // An exact model: seeds change nothing.
        assert!(
            advise(SeedShare::Exact(0.0), 4, 0.05, 0.04)
                .text
                .contains("the model draws nothing here")
        );
    }
}
