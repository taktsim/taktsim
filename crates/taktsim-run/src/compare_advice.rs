//! The words of a comparison where a reader needs more than the verdict: what its
//! periods are called (issue #138), and, beside a value
//! that agrees but is not shown within its threshold, the gap's interval with its ends
//! (issue #135) and whether more seeds could show the value within, and how many
//! (issue #139), in flags the compared model accepts (issue #181, finding 14).
//! Words only: the verdicts stay ADR-0036's.

use taktsim_stats::{ConfidenceLevel, Method, StudentT, welch_df};

use crate::compare::{fixed, short};
use taktsim_model::Document;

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

/// How the compared result ran its seeds, which decides the flags that run more of
/// them (issue #181, finding 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SeedsRun {
    /// A seed list, or one run: more seeds are a longer list.
    List,
    /// A sequence under the model's `experiment.precision`, which refuses a seed list
    /// (ADR-0025 §4, `run.seed_list_with_precision`): a list of more seeds runs once
    /// `--set experiment.precision={}` takes the target away.
    Precision,
}

/// The flag that takes a model's precision target away: every advice that names seeds
/// for such a model ends with it.
const WITHOUT_TARGET: &str = "--set experiment.precision={}";

impl SeedsRun {
    /// How `run` takes seeds for the model `document`, as ADR-0025 §4's table decides:
    /// a model that draws (`draws`) and states `experiment.precision` refuses a seed
    /// list. It is the same for a stored run or experiment of that model.
    pub(crate) fn of_model(document: &Document, draws: bool) -> Self {
        if draws && !document.experiment().precision().is_empty() {
            Self::Precision
        } else {
            Self::List
        }
    }

    /// How the result compared in `document` took seeds, from the advice its warnings
    /// carry, which [`SeedsRun::of_model`] decided: a comparison's text view has the
    /// document, not the model. When no warning names seeds, no advice does.
    pub(crate) fn of_document(document: &ComparisonDocument) -> Self {
        let named = document.warnings.iter().any(|w| {
            w.type_name == "compare.not_shown_within"
                && w.example
                    .as_deref()
                    .is_some_and(|e| e.contains(WITHOUT_TARGET))
        });
        if named { Self::Precision } else { Self::List }
    }

    /// The flags that run `seeds` seeds, from 1.
    pub(crate) fn flags(self, seeds: usize) -> String {
        match self {
            Self::List => format!("--seed 1..{seeds}"),
            Self::Precision => format!("--seed 1..{seeds} {WITHOUT_TARGET}"),
        }
    }

    /// What the advice adds after the flags are named: why the precision target goes.
    const fn why(self) -> &'static str {
        match self {
            Self::List => "",
            Self::Precision => {
                "; a list of seeds runs without the model's experiment.precision, which --set experiment.precision={} takes away"
            }
        }
    }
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

/// How the gap's standard error and degrees of freedom follow the number of seeds n'
/// (ADR-0036 §7, ADR-0042 §2), read from the document.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Form {
    /// Welch: `s_x²/n' + b` with `b = s_y²/p`, Welch–Satterthwaite's degrees of freedom.
    Welch { sx2: f64, b: f64, p: usize },
    /// A prediction of one measured value, one period or, as the floor, the plant's mean
    /// over the shifts compared: `s_x² (1 + 1/n')`, n' − 1. With `floor`,
    /// over two or more calendar shifts, it is the floor that won (ADR-0043): the
    /// judgement reports the wider of it and the both-spreads interval, which can take
    /// over as the seeds grow, so its half-width is a lower bound.
    Prediction { sx2: f64, floor: bool },
    /// Simulated values against an exact measured one: `s_x²/n'`, n' − 1.
    SimulatedOnly { sx2: f64 },
    /// Over calendar shifts, where the document gives the whole variance `v` but not
    /// its parts: the seeds' part is at most v/(n + 1), so with n' seeds the variance
    /// is at least `v − v/(n + 1) · (1 − n/n')`, and t at df = ∞ is the smallest t
    /// there is. The half-width is a lower bound, so "at least" and "would not" hold
    /// whatever the degrees of freedom become (ADR-0043 may change them).
    Bound { v: f64 },
}

impl Form {
    /// Whether [`Form::half_width`] is the half-width itself, not a lower bound.
    const fn exact(self) -> bool {
        match self {
            Self::Welch { .. } | Self::SimulatedOnly { .. } => true,
            Self::Prediction { floor, .. } => !floor,
            Self::Bound { .. } => false,
        }
    }

    /// The half-width with `seeds` seeds, `n` run, at `level`: the t quantile at the
    /// degrees of freedom those seeds give, times the standard error. `None` if a t
    /// distribution cannot be formed.
    fn half_width(self, seeds: usize, n: usize, level: ConfidenceLevel) -> Option<f64> {
        let m = count(seeds);
        let (se2, df) = match self {
            Self::Welch { sx2, b, p } => {
                let a = sx2 / m;
                let df = welch_df(a, b, u32::try_from(seeds).ok()?, u32::try_from(p).ok()?);
                (a + b, df)
            }
            Self::Prediction { sx2, .. } => (sx2 * (1.0 + 1.0 / m), whole(seeds - 1)),
            Self::SimulatedOnly { sx2 } => (sx2 / m, whole(seeds - 1)),
            Self::Bound { v } => (v - v / (count(n) + 1.0) * (1.0 - count(n) / m), u32::MAX),
        };
        let t = StudentT::new(df).ok()?.critical_value(level);
        Some(t * se2.max(0.0).sqrt())
    }

    /// The half-width as the seeds grow without end: Welch's `t(p − 1)·√b`, a
    /// prediction's `t(∞)·s_x`, none for simulated values against an exact one, and
    /// the bound's `t(∞)·√(v − v/(n + 1))`.
    fn limit(self, n: usize, level: ConfidenceLevel) -> Option<f64> {
        let (se2, df) = match self {
            Self::Welch { b, p, .. } => (b, whole(p - 1)),
            Self::Prediction { sx2, .. } => (sx2, u32::MAX),
            Self::SimulatedOnly { .. } => return Some(0.0),
            Self::Bound { v } => (v - v / (count(n) + 1.0), u32::MAX),
        };
        let t = StudentT::new(df).ok()?.critical_value(level);
        Some(t * se2.max(0.0).sqrt())
    }

    /// Why the interval stays wide however many seeds run.
    const fn stays(self) -> &'static str {
        match self {
            Self::Welch { .. } | Self::Bound { .. } | Self::SimulatedOnly { .. } => {
                "the rest of the interval comes from the spread over the periods compared"
            }
            Self::Prediction { floor: false, .. } => {
                "with one measured period, the rest of the interval is the model's own spread from run to run"
            }
            // The floor over shifts (ADR-0043): the plant's mean over them is one value.
            Self::Prediction { floor: true, .. } => {
                "over the shifts compared, the rest of the interval is the spread of the model's mean over them from run to run"
            }
        }
    }
}

/// Whether more seeds could show `e` within its threshold, and how many, if the gap
/// and the spreads stayed where they are.
///
/// For each seed count n' past those run, up to [`MOST_SEEDS_FACTOR`] times them, the
/// half-width is formed as `judge` would form it (`gap.method`): the standard error
/// with n' seeds and the t quantile at the degrees of freedom n' gives. The value
/// would be shown within at the first n' with `|gap| + h' ≤ threshold`. The seeds
/// it names are flags that `run` accepts for the model `run` ran (`seeds`).
pub(crate) fn more_data(e: &CheckEntry, seeds: SeedsRun) -> Advice {
    let generic = Advice {
        text: format!("run more seeds or compare more periods{}", seeds.why()),
        example: format!("more seeds ({}) or more periods", seeds.flags(30)),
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
    let (Some(method), Some(level)) = (
        gap.method.as_deref().and_then(method_of),
        gap.level.and_then(|l| ConfidenceLevel::new(l).ok()),
    ) else {
        return generic;
    };
    let simulated: Vec<f64> = e.simulated.values.iter().flatten().copied().collect();
    let measured: Vec<f64> = e.measured.values.iter().flatten().copied().collect();
    let form = match method {
        Method::Welch => match (variance(&simulated), variance(&measured)) {
            (Some(sx2), Some(sy2)) => Form::Welch {
                sx2,
                b: sy2 / count(measured.len()),
                p: measured.len(),
            },
            _ => return generic,
        },
        Method::PredictionFromSimulated => match variance(&simulated) {
            Some(sx2) => Form::Prediction {
                sx2,
                floor: e.per_shift.as_ref().is_some_and(|shifts| shifts.len() >= 2),
            },
            None => return generic,
        },
        Method::SimulatedOnly => match variance(&simulated) {
            Some(sx2) => Form::SimulatedOnly { sx2 },
            None => return generic,
        },
        // n counts the replications with a value; the judgement uses those with a value
        // in every compared shift, which is all of them unless a shift lacks one.
        Method::PredictionBothSpreads => {
            let Some(t) = gap.degrees_of_freedom.and_then(|df| StudentT::new(df).ok()) else {
                return generic;
            };
            let se = half / t.critical_value(level);
            Form::Bound { v: se * se }
        }
        Method::MeasuredOnly => {
            return periods(": the model draws nothing here, so seeds change nothing");
        }
        Method::PredictionFromMeasured => {
            return Advice {
                text: format!(
                    "run more seeds: one replication gives the model no spread of its own{}",
                    seeds.why()
                ),
                example: seeds.flags(10),
            };
        }
    };
    advise(form, simulated.len(), room, level, seeds).unwrap_or(generic)
}

/// The method named `word` in the document.
fn method_of(word: &str) -> Option<Method> {
    match word {
        "welch" => Some(Method::Welch),
        "prediction_from_simulated" => Some(Method::PredictionFromSimulated),
        "prediction_from_measured" => Some(Method::PredictionFromMeasured),
        "measured_only" => Some(Method::MeasuredOnly),
        "simulated_only" => Some(Method::SimulatedOnly),
        "prediction_both_spreads" => Some(Method::PredictionBothSpreads),
        _ => None,
    }
}

/// The advice to compare more periods, since seeds would not do; `why` follows
/// "more seeds would not show it within", with its own punctuation.
fn periods(why: &str) -> Advice {
    Advice {
        text: format!("more seeds would not show it within{why}; compare more periods"),
        example: "more periods".to_owned(),
    }
}

/// The advice for the gap's form `form`, with `n` seeds run as `run`, `room` the
/// half-width that would show the value within, at `level`.
fn advise(
    form: Form,
    n: usize,
    room: f64,
    level: ConfidenceLevel,
    run: SeedsRun,
) -> Option<Advice> {
    let most = n.max(1).saturating_mul(MOST_SEEDS_FACTOR);
    for seeds in n + 1..=most {
        if form.half_width(seeds, n, level)? <= room {
            let words = if form.exact() { "about" } else { "at least" };
            return Some(Advice {
                text: format!(
                    "{words} {seeds} seeds ({}) could show it within, if the gap and the spreads stay where they are{}",
                    run.flags(seeds),
                    run.why()
                ),
                example: run.flags(seeds),
            });
        }
    }
    if form.limit(n, level)? > room {
        return Some(periods(&format!(
            ", even {MOST_SEEDS_FACTOR} times those run: {}",
            form.stays()
        )));
    }
    Some(periods(&format!(
        ": it would take more than {MOST_SEEDS_FACTOR} times those run"
    )))
}

/// A count as whole degrees of freedom; past `u32::MAX`, `u32::MAX`, which the t
/// distribution reads as all but infinite.
fn whole(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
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

/// A count as a number. Counts here are replications and periods, far below 2⁵³.
#[allow(clippy::cast_precision_loss)] // Below 2⁵³, so exact.
fn count(n: usize) -> f64 {
    n as f64
}

#[cfg(test)]
mod tests {
    use taktsim_stats::ConfidenceLevel;

    use super::{Advice, Form, SeedsRun, advise, more_data, not_shown};
    use crate::comparison::{
        CheckEntry, DataEntry, Gap, RowEntry, ShiftValue, SideEntry, ThresholdEntry,
    };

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
                codes: None,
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

    fn level_99() -> ConfidenceLevel {
        ConfidenceLevel::new(0.99).unwrap()
    }

    /// Issue #139, a prediction over 30 seeds: its standard error tends to `s_x`, far
    /// beyond the room, so seeds would not do.
    #[test]
    fn seeds_cannot_narrow_a_prediction() {
        let sims: Vec<f64> = (0..30).map(f64::from).collect();
        let e = entry(0.02, 0.05, "prediction_from_simulated", &sims, &[1.0]);
        let advice = more_data(&e, SeedsRun::List);
        assert_eq!(advice.example, "more periods");
        assert_eq!(
            advice.text,
            "more seeds would not show it within, even 100 times those run: with one measured period, the rest of the interval is the model's own spread from run to run; compare more periods"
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
        let advice = more_data(&e, SeedsRun::List);
        assert!(
            advice.text.starts_with(
                "more data would not show it within: the gap itself, 0.074068 items/s"
            ),
            "{}",
            advice.text
        );
    }

    /// The review of #145, case (a): Welch with 10 seeds and 5 periods, equal parts
    /// (`s_x²/n = s_y²/p = 1`), room 3.5 at 99 %. Holding t would say "about 38 seeds",
    /// but the degrees of freedom fall toward p − 1 = 4 as the seeds grow, and the
    /// half-width never gets within.
    #[test]
    fn welch_degrees_of_freedom_fall_with_more_seeds() {
        let welch = Form::Welch {
            sx2: 10.0,
            b: 1.0,
            p: 5,
        };
        let level = level_99();
        // At 38 seeds, a = 10/38: Welch–Satterthwaite gives 6, t(6) = 3.707, h = 4.17.
        let at_38 = welch.half_width(38, 10, level).unwrap();
        assert!((at_38 - 4.17).abs() < 0.01, "{at_38}");
        // With many seeds: t(4) = 4.604 times √b = 1.
        let limit = welch.limit(10, level).unwrap();
        assert!((limit - 4.604).abs() < 0.001, "{limit}");
        assert_eq!(
            advise(welch, 10, 3.5, level, SeedsRun::List),
            Some(Advice {
                text: "more seeds would not show it within, even 100 times those run: the rest of the interval comes from the spread over the periods compared; compare more periods".into(),
                example: "more periods".into(),
            })
        );
    }

    /// The review of #145, case (b): a prediction from 10 seeds, `s_x = 1`, threshold 3,
    /// gap 0.2, so room 2.8 at 99 %. Holding t (df 9, h = 3.41) would say seeds cannot
    /// do; but the degrees of freedom grow with the seeds. By hand, at 99 %:
    /// t(29) = 2.7564, × √(1 + 1/30) = 2.8020 > 2.8; t(30) = 2.7500,
    /// × √(1 + 1/31) = 2.7940 ≤ 2.8. So 31 seeds.
    #[test]
    fn prediction_degrees_of_freedom_grow_with_more_seeds() {
        let prediction = Form::Prediction {
            sx2: 1.0,
            floor: false,
        };
        let level = level_99();
        let at_30 = prediction.half_width(30, 10, level).unwrap();
        let at_31 = prediction.half_width(31, 10, level).unwrap();
        assert!((at_30 - 2.8020).abs() < 1e-4 && at_30 > 2.8, "{at_30}");
        assert!((at_31 - 2.7940).abs() < 1e-4 && at_31 <= 2.8, "{at_31}");
        assert_eq!(
            advise(prediction, 10, 2.8, level, SeedsRun::List),
            Some(Advice {
                text: "about 31 seeds (--seed 1..31) could show it within, if the gap and the spreads stay where they are".into(),
                example: "--seed 1..31".into(),
            })
        );
    }

    /// Over two or more calendar shifts, a prediction is the floor that won (ADR-0043):
    /// the both-spreads interval can take over as the seeds grow, so the count is a
    /// lower bound, "at least". The review's case (b) as a floor: at least 31 seeds.
    #[test]
    fn a_floor_over_shifts_gives_at_least() {
        let floor = Form::Prediction {
            sx2: 1.0,
            floor: true,
        };
        let advice = advise(floor, 10, 2.8, level_99(), SeedsRun::List).unwrap();
        assert!(
            advice.text.starts_with("at least 31 seeds (--seed 1..31)"),
            "{}",
            advice.text
        );
        // From the document: a prediction over two shifts is a floor.
        let sims = [0.0, 0.002, 0.0, 0.002, 0.0, 0.002, 0.0, 0.002, 0.0, 0.002];
        let mut e = entry(0.01, 0.05, "prediction_from_simulated", &sims, &[0.3, 0.4]);
        let shift = |number| ShiftValue {
            number,
            shift: "day".into(),
            from: "2026-03-23T06:00:00+01:00".into(),
            to: "2026-03-23T14:00:00+01:00".into(),
            measured: 0.3,
            simulated: Some(0.001),
            accuracy: vec![],
        };
        e.per_shift = Some(vec![shift(0), shift(1)]);
        assert!(
            more_data(&e, SeedsRun::List).text.starts_with("at least "),
            "{}",
            more_data(&e, SeedsRun::List).text
        );
        // One shift: the prediction is the method itself.
        e.per_shift = Some(vec![shift(0)]);
        assert!(
            more_data(&e, SeedsRun::List).text.starts_with("about "),
            "{}",
            more_data(&e, SeedsRun::List).text
        );
    }

    /// The floor over ten shifts, when no seed count would do: the reason names the
    /// shifts, not "one measured period" (found by the tutorial's check weeks).
    #[test]
    fn a_floor_over_shifts_that_seeds_cannot_narrow_names_the_shifts() {
        let sims: Vec<f64> = (0..30).map(f64::from).collect();
        let mut e = entry(0.02, 0.05, "prediction_from_simulated", &sims, &[1.0; 10]);
        e.per_shift = Some(
            (0..10)
                .map(|number| ShiftValue {
                    number,
                    shift: "day".into(),
                    from: "2026-03-23T06:00:00+01:00".into(),
                    to: "2026-03-23T14:00:00+01:00".into(),
                    measured: 1.0,
                    simulated: Some(14.5),
                    accuracy: vec![],
                })
                .collect(),
        );
        assert_eq!(
            more_data(&e, SeedsRun::List).text,
            "more seeds would not show it within, even 100 times those run: over the shifts compared, the rest of the interval is the spread of the model's mean over them from run to run; compare more periods"
        );
    }

    /// Over calendar shifts, a lower bound: t at df = ∞, and the seeds' part of the
    /// variance at most v/(n + 1). With v = 1 and n = 30 it tends to
    /// 2.5758 · √(30/31) = 2.534 at 99 %.
    #[test]
    fn over_shifts_the_advice_is_a_bound() {
        let bound = Form::Bound { v: 1.0 };
        let level = level_99();
        let limit = bound.limit(30, level).unwrap();
        assert!((limit - 2.534).abs() < 0.001, "{limit}");
        assert!(
            advise(bound, 30, 2.0, level, SeedsRun::List)
                .unwrap()
                .text
                .contains("would not show it within, even 100 times those run")
        );
        let advice = advise(bound, 30, 2.55, level, SeedsRun::List).unwrap();
        let seeds: usize = advice
            .example
            .strip_prefix("--seed 1..")
            .unwrap()
            .parse()
            .unwrap();
        // By hand: 1 − (1 − 30/m)/31 ≤ (2.55/2.5758)², so m ≥ 78.6.
        assert_eq!(seeds, 79);
        assert!(
            advice.text.starts_with("at least 79 seeds"),
            "{}",
            advice.text
        );
        assert!(bound.half_width(seeds, 30, level).unwrap() <= 2.55);
        assert!(bound.half_width(seeds - 1, 30, level).unwrap() > 2.55);
    }

    /// Issue #181, finding 14: on a model with `experiment.precision`, `run` refuses a
    /// seed list (`run.seed_list_with_precision`), so the seeds are named with the
    /// `--set` that takes the target away; a list's advice is as before. The review
    /// of #145's case (b) gives 31 seeds either way.
    #[test]
    fn under_a_precision_target_the_seeds_take_it_away() {
        let prediction = Form::Prediction {
            sx2: 1.0,
            floor: false,
        };
        assert_eq!(
            advise(prediction, 10, 2.8, level_99(), SeedsRun::Precision),
            Some(Advice {
                text: "about 31 seeds (--seed 1..31 --set experiment.precision={}) could show it within, if the gap and the spreads stay where they are; a list of seeds runs without the model's experiment.precision, which --set experiment.precision={} takes away".into(),
                example: "--seed 1..31 --set experiment.precision={}".into(),
            })
        );
        // Each advice that names seeds names them so; advice for periods is the same.
        let one = entry(0.01, 0.03, "prediction_from_measured", &[0.5], &[0.4, 0.6]);
        assert_eq!(
            more_data(&one, SeedsRun::Precision).example,
            "--seed 1..10 --set experiment.precision={}"
        );
        let mut generic = entry(0.01, 0.03, "welch", &[0.5], &[0.4, 0.6]);
        generic.gap = None;
        assert!(
            more_data(&generic, SeedsRun::Precision)
                .text
                .ends_with("which --set experiment.precision={} takes away"),
        );
        assert_eq!(
            more_data(&generic, SeedsRun::Precision).example,
            "more seeds (--seed 1..30 --set experiment.precision={}) or more periods"
        );
        assert_eq!(
            more_data(&generic, SeedsRun::List).example,
            "more seeds (--seed 1..30) or more periods"
        );
        let sims: Vec<f64> = (0..30).map(f64::from).collect();
        let periods = entry(0.02, 0.05, "prediction_from_simulated", &sims, &[1.0]);
        assert_eq!(
            more_data(&periods, SeedsRun::Precision),
            more_data(&periods, SeedsRun::List)
        );
    }

    /// Which way `run` takes seeds for a model, as ADR-0025 §4 decides: a precision
    /// target refuses a list only in a model that draws.
    #[test]
    fn a_model_refuses_a_list_under_a_precision_target_when_it_draws() {
        let model = |experiment: &str| {
            let text = format!(
                "format: \"1.0\"\nmodel: {{name: m, seed: 1}}\nexperiment: {experiment}\ncomponents:\n  - {{id: source, type: Source, interarrival: {{dist: exponential, mean: 1min}}}}\n  - {{id: sink, type: Sink}}\nflow: [[source, sink]]\n"
            );
            let registry = taktsim_components::standard().unwrap();
            taktsim_model::Loader::new(registry.catalog())
                .load_str(&text, taktsim_model::Format::Yaml)
                .unwrap()
        };
        let precise =
            model("{type: terminating, horizon: 1h, precision: {\"throughput(sink)\": 2%}}");
        let plain = model("{type: terminating, horizon: 1h}");
        assert_eq!(
            SeedsRun::of_model(precise.document(), true),
            SeedsRun::Precision
        );
        assert_eq!(
            SeedsRun::of_model(precise.document(), false),
            SeedsRun::List
        );
        assert_eq!(SeedsRun::of_model(plain.document(), true), SeedsRun::List);
    }

    /// Seeds that would do, but only past 100 times those run; and an exact model.
    #[test]
    fn too_many_seeds_and_an_exact_model() {
        let advice = advise(
            Form::SimulatedOnly { sx2: 1.0 },
            2,
            0.05,
            level_99(),
            SeedsRun::List,
        )
        .unwrap();
        assert!(
            advice
                .text
                .contains("it would take more than 100 times those run"),
            "{}",
            advice.text
        );
        let e = entry(0.01, 0.03, "measured_only", &[0.5], &[0.4, 0.6, 0.5]);
        assert!(
            more_data(&e, SeedsRun::List)
                .text
                .contains("the model draws nothing here, so seeds change nothing")
        );
    }
}
