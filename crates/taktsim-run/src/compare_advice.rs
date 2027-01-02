//! The words of a comparison where a reader needs more than the verdict: what its
//! periods are called (issue #138), and, beside a value
//! that is not shown within its threshold, the gap's interval with its ends
//! (issue #135) and whether more seeds could show the value within, and how many
//! (issue #139), in flags the compared model accepts (issue #181, finding 14).
//! Words only: the verdicts stay ADR-0036's.

use std::ops::RangeInclusive;

use taktsim_stats::{
    BothSpreads, ConfidenceLevel, JointFactor, Method, StudentT, variance, welch_df,
};

use crate::compare::{
    FEWEST_READINGS, NOT_SHOWN_WITHIN, READINGS_FALL_SHORT, TOO_FEW_READINGS, fixed, short,
};
use crate::vocabulary::NoIntervalReason;
use taktsim_model::Document;

use crate::comparison::{CheckEntry, ComparisonDocument, CoverageWanted, NextStep};
use crate::metrics::ORDER;
use crate::result::AccuracyKind;
use crate::seeds::{MAX_SEEDS, MAX_SHORT_LIST};

/// The most seeds the advice names, as a multiple of those run; past it, seeds would
/// barely narrow the interval and the advice says so.
const MOST_SEEDS_FACTOR: usize = 100;

/// Why a value cannot be told yet: what these data cannot show, the gap's interval at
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

/// The flag and its value that take a model's precision target away: every advice that
/// names seeds for such a model ends with them.
const SET: &str = "--set";
const WITHOUT_TARGET: &str = "experiment.precision={}";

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

    /// How the result compared in `document` took seeds, from the arguments its values'
    /// next steps carry, which [`SeedsRun::of_model`] decided: a comparison's text view
    /// has the document, not the model. When none names seeds, no advice does.
    pub(crate) fn of_document(document: &ComparisonDocument) -> Self {
        let without_target = document
            .checks
            .iter()
            .filter_map(|e| e.next_step.as_ref()?.run_arguments.as_ref())
            .any(|arguments| arguments.iter().any(|a| a == SET));
        if without_target {
            Self::Precision
        } else {
            Self::List
        }
    }

    /// The arguments that run `seeds` seeds, from 1, one string each.
    pub(crate) fn arguments(self, seeds: usize) -> Vec<String> {
        let mut arguments = vec!["--seed".to_owned(), format!("1..{seeds}")];
        // `run` takes a list this long only with both budgets (ADR-0025 §4).
        if seeds as u64 > MAX_SHORT_LIST {
            arguments.extend(["--max-runs".to_owned(), seeds.to_string()]);
            arguments.extend(["--max-seconds".to_owned(), LONG_LIST_SECONDS.to_string()]);
        }
        match self {
            Self::List => {}
            Self::Precision => arguments.extend([SET.to_owned(), WITHOUT_TARGET.to_owned()]),
        }
        arguments
    }

    /// The flags that run `seeds` seeds, from 1.
    pub(crate) fn flags(self, seeds: usize) -> String {
        self.arguments(seeds).join(" ")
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

/// The arguments that run the model `document` with enough seeds for an error bar: what
/// `run`'s text suggests.
pub(crate) fn some_more_seeds(document: &Document, draws: bool) -> Vec<String> {
    SeedsRun::of_model(document, draws).arguments(20)
}

/// What would help, as [`NextStep`]'s words.
const MORE_SEEDS: &str = "more_seeds";
const MORE_PERIODS: &str = "more_periods";
const MORE_READINGS: &str = "more_readings";
/// The data have no row of the check's entity and signal.
pub(crate) const MATCHING_ENTITY: &str = "matching_entity";
/// All the check's rows lie outside the time the run covers.
pub(crate) const MATCHING_START: &str = "matching_start";
/// The order is finished after the run ends, in the data or in the model.
pub(crate) const LONGER_RUN: &str = "longer_run";
/// The model's time for an order is the same in every run.
pub(crate) const VARYING_TIMES: &str = "varying_times";

/// How many runs finish the order of `e` before they end, and of how many; `None` for
/// another value.
pub(crate) fn runs_that_finish(e: &CheckEntry) -> Option<(usize, usize)> {
    let values = &e.simulated.values;
    is_of_an_order(e).then(|| (values.iter().flatten().count(), values.len()))
}

/// Whether `e` is the time of an order, which happens once: no further period has another.
pub(crate) fn is_of_an_order(e: &CheckEntry) -> bool {
    e.row
        .label
        .as_deref()
        .and_then(|label| label.split_once('='))
        .is_some_and(|(dimension, _)| dimension == ORDER)
}

/// The fewest seeds an advice names that only wants a spread.
const SOME_SEEDS: usize = 10;

/// The time a list of more than [`MAX_SHORT_LIST`] seeds is advised to take at most: an
/// hour, for the reader to change.
const LONG_LIST_SECONDS: u32 = 3_600;

/// The most seeds `run` accepts, [`MAX_SEEDS`]: no advice names more.
fn most_accepted() -> usize {
    usize::try_from(MAX_SEEDS).unwrap_or(usize::MAX)
}

/// The fewest seeds an advice names after `run`: a quarter more. One seed more hardly
/// narrows an interval, whose spreads change a little with every run, so the same advice
/// would come back each time it is followed (issue #181).
const fn next_count(run: usize) -> usize {
    run + run.div_ceil(4)
}

/// A number of seeds past which an interval no longer changes.
const WITHOUT_END: usize = 1_000_000_000;

/// Seeds for a spread, or a narrower one: [`SOME_SEEDS`], or twice those run.
fn more_than(run: usize) -> usize {
    SOME_SEEDS.max(run.saturating_mul(2)).min(most_accepted())
}

/// A step that names only what would help.
fn step(needs: &[&str]) -> NextStep {
    NextStep {
        needs: needs.iter().map(|&need| need.to_owned()).collect(),
        seeds: None,
        seeds_are: None,
        run_arguments: None,
        readings: None,
    }
}

/// The next step of `e`, as fields (ADR-0052 §1, §2): the advice of a value that is not
/// shown within its threshold; for one with too little data, the time the data should
/// cover, or more periods when they cover it already (`incomplete` says they do not); and
/// for one not judged, what would give it a value or a spread. `None` where no data would
/// help.
pub(crate) fn next_step(
    e: &CheckEntry,
    seeds: SeedsRun,
    wanted: &CoverageWanted,
    incomplete: bool,
) -> Option<NextStep> {
    let readings = |needs: &[&str]| NextStep {
        readings: Some(wanted.clone()),
        ..step(needs)
    };
    match e.reason.as_deref()? {
        NOT_SHOWN_WITHIN => Some(more_data(e, seeds).step).filter(|step| !step.needs.is_empty()),
        READINGS_FALL_SHORT | "no_measured_value" => Some(readings(&[MORE_READINGS])),
        TOO_FEW_READINGS if incomplete => Some(readings(&[MORE_READINGS, MORE_PERIODS])),
        TOO_FEW_READINGS => Some(step(&[MORE_PERIODS])),
        "no_spread" => {
            // Two runs or more that all finish an order at one time: no seed changes it.
            let exact = draws_nothing(e)
                || is_of_an_order(e) && e.simulated.values.iter().flatten().count() > 1;
            // Without a measured value, a spread alone would not decide it.
            let unmeasured = e.measured.value.is_none();
            let mut needs = if exact { vec![] } else { vec![MORE_SEEDS] };
            if unmeasured {
                needs.push(MORE_READINGS);
            }
            match (is_of_an_order(e), exact) {
                (false, _) => needs.push(MORE_PERIODS),
                (true, true) => needs.push(VARYING_TIMES),
                (true, false) => {}
            }
            Some(NextStep {
                readings: unmeasured.then(|| wanted.clone()),
                run_arguments: (!exact)
                    .then(|| seeds.arguments(more_than(e.simulated.values.len()))),
                ..step(&needs)
            })
        }
        "undefined_in_run" if is_of_an_order(e) => Some(step(&[LONGER_RUN])),
        _ => None,
    }
}

/// `step` for a value whose check has no data it could read, and `need` says why: more
/// readings or periods would not help (issue #181).
pub(crate) fn misplaced(step: NextStep, need: &str) -> NextStep {
    if !step.needs.iter().any(|n| n == MORE_READINGS) {
        return step;
    }
    let mut needs: Vec<String> = step
        .needs
        .into_iter()
        .filter(|n| n != MORE_READINGS && n != MORE_PERIODS)
        .collect();
    needs.insert(0, need.to_owned());
    NextStep {
        needs,
        readings: None,
        ..step
    }
}

/// Why a value with too little data cannot be told yet, and what would decide it: the
/// line of `--details`.
pub(crate) fn too_little(e: &CheckEntry, readings: Option<u64>) -> String {
    let why = if e.reason.as_deref() == Some(TOO_FEW_READINGS) {
        format!(
            "the periods compared hold {} readings, fewer than the {FEWEST_READINGS} needed",
            readings.unwrap_or_default()
        )
    } else {
        "the data stop or start in the middle of every period they have".to_owned()
    };
    let step = e.next_step.as_ref();
    let data = step
        .and_then(|s| s.readings.as_ref())
        .map(|r| format!("data from {} to {}", r.from, r.to));
    let periods = step
        .is_some_and(|s| s.needs.iter().any(|need| need == MORE_PERIODS))
        .then(|| "more periods".to_owned());
    let wanted: Vec<String> = data.into_iter().chain(periods).collect();
    if wanted.is_empty() {
        why
    } else {
        format!("{why}; {} would decide it", wanted.join(", or "))
    }
}

/// Whether the model draws no random numbers for `e`, so that seeds change nothing.
fn draws_nothing(e: &CheckEntry) -> bool {
    e.simulated.accuracy.iter().any(
        |a| matches!(&a.kind, AccuracyKind::None { reason, .. } if *reason == NoIntervalReason::NoRandomDraws),
    )
}

/// What more data would do for a value that is not shown within its threshold: the end
/// of the warning's message, its example, and the same as fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Advice {
    /// The end of the message, after the clause of [`not_shown`].
    pub(crate) text: String,
    /// The diagnostic's example.
    pub(crate) example: String,
    /// The advice as fields.
    pub(crate) step: NextStep,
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
    /// Over calendar shifts: both spreads, read back from the document, and never
    /// narrower than the prediction with `sx2` (ADR-0042 §2).
    BothSpreads { spreads: BothSpreads, sx2: f64 },
}

impl Form {
    /// Whether [`Form::half_width`] is the half-width itself, not a lower bound.
    const fn exact(self) -> bool {
        match self {
            Self::Welch { .. } | Self::SimulatedOnly { .. } | Self::BothSpreads { .. } => true,
            Self::Prediction { floor, .. } => !floor,
        }
    }

    /// The half-width with `seeds` seeds at `level`: the t quantile at the
    /// degrees of freedom those seeds give, times the standard error. `None` if a t
    /// distribution cannot be formed.
    fn half_width(self, seeds: usize, level: ConfidenceLevel) -> Option<f64> {
        let m = count(seeds);
        let (se2, df) = match self {
            Self::Welch { sx2, b, p } => {
                let a = sx2 / m;
                let df = welch_df(a, b, u32::try_from(seeds).ok()?, u32::try_from(p).ok()?);
                (a + b, df)
            }
            Self::Prediction { sx2, .. } => (sx2 * (1.0 + 1.0 / m), whole(seeds - 1)),
            Self::SimulatedOnly { sx2 } => (sx2 / m, whole(seeds - 1)),
            Self::BothSpreads { spreads, sx2 } => {
                let floor = Self::Prediction { sx2, floor: true }.half_width(seeds, level)?;
                let Some((se, df)) = spreads.with(seeds) else {
                    return Some(floor);
                };
                let t = StudentT::new(df).ok()?.critical_value(level);
                return Some(floor.max(t * se));
            }
        };
        let t = StudentT::new(df).ok()?.critical_value(level);
        Some(t * se2.max(0.0).sqrt())
    }

    /// The half-width as the seeds grow without end: Welch's `t(p − 1)·√b`, a
    /// prediction's `t(∞)·s_x`, none for simulated values against an exact one, and
    /// with both spreads the half-width at [`WITHOUT_END`] seeds.
    fn limit(self, level: ConfidenceLevel) -> Option<f64> {
        let (se2, df) = match self {
            Self::Welch { b, p, .. } => (b, whole(p - 1)),
            Self::Prediction { sx2, .. } => (sx2, u32::MAX),
            Self::SimulatedOnly { .. } => return Some(0.0),
            Self::BothSpreads { .. } => return self.half_width(WITHOUT_END, level),
        };
        let t = StudentT::new(df).ok()?.critical_value(level);
        Some(t * se2.max(0.0).sqrt())
    }

    /// Why the interval stays wide however many seeds run.
    const fn stays(self) -> &'static str {
        match self {
            Self::Welch { .. } | Self::BothSpreads { .. } | Self::SimulatedOnly { .. } => {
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
/// For each seed count n' from a quarter more than those run ([`next_count`]) up to
/// [`MOST_SEEDS_FACTOR`] times them, the
/// half-width is formed as `judge` would form it (`gap.method`): the standard error
/// with n' seeds and the t quantile at the degrees of freedom n' gives. The value
/// would be shown within at the first n' with `|gap| + h' ≤ threshold`. The seeds
/// it names are flags that `run` accepts for the model `run` ran (`seeds`).
pub(crate) fn more_data(e: &CheckEntry, seeds: SeedsRun) -> Advice {
    if is_of_an_order(e) {
        more_data_of_an_order(e, seeds)
    } else {
        more_data_over_periods(e, seeds)
    }
}

/// How many times the fewest runs an advice names for the orders: with the fewest, the run
/// that strays furthest sets every interval, and with five times as many the intervals
/// hardly narrow any more.
const ENOUGH_FOR_ORDERS: usize = 5;

/// [`more_data`] for the time of an order. It is finished once, so no other period can
/// help; and seeds only until the runs say well how far a list strays.
fn more_data_of_an_order(e: &CheckEntry, seeds: SeedsRun) -> Advice {
    let gap = e.gap.as_ref();
    let enough = gap
        .and_then(|gap| ConfidenceLevel::new(gap.level?).ok())
        .map_or(0, enough_for_orders);
    let run = e.simulated.values.len();
    if run < enough {
        return Advice {
            text: format!(
                "{enough} seeds ({}) would say better how much the model's times vary{}",
                seeds.flags(enough),
                seeds.why()
            ),
            example: seeds.flags(enough),
            step: NextStep {
                run_arguments: Some(seeds.arguments(enough)),
                ..step(&[MORE_SEEDS])
            },
        };
    }
    let reach = gap.and_then(|gap| Some((gap.value.abs() + gap.half_width?).ceil()));
    Advice {
        text: "more data would not decide it: an order is finished once, and the rest of the interval is how much the model's own time for it varies from run to run".to_owned(),
        example: reach.map_or_else(
            || "a wider threshold".to_owned(),
            |reach| format!("threshold: {{absolute: {reach}s}}"),
        ),
        step: step(&[]),
    }
}

/// The seeds that judge a list of orders at `level` well.
fn enough_for_orders(level: ConfidenceLevel) -> usize {
    JointFactor::fewest_runs(level)
        .saturating_mul(ENOUGH_FOR_ORDERS)
        .min(most_accepted())
}

/// The next step of an order that too few runs cannot judge at `level`.
pub(crate) fn too_few_runs(e: &CheckEntry, seeds: SeedsRun, level: ConfidenceLevel) -> NextStep {
    let run = e.simulated.values.len();
    let fewest = JointFactor::fewest_runs(level);
    let wanted = enough_for_orders(level).max(more_than(run));
    NextStep {
        seeds: Some(fewest.max(run + 1) as u64),
        seeds_are: Some("at_least".to_owned()),
        run_arguments: Some(seeds.arguments(wanted)),
        ..step(&[MORE_SEEDS])
    }
}

/// [`more_data`] for a value that every period has anew.
fn more_data_over_periods(e: &CheckEntry, seeds: SeedsRun) -> Advice {
    let run = e.simulated.values.len();
    let generic = Advice {
        text: format!("run more seeds or compare more periods{}", seeds.why()),
        example: format!(
            "more seeds ({}) or more periods",
            seeds.flags(more_than(run))
        ),
        step: NextStep {
            run_arguments: Some(seeds.arguments(more_than(run))),
            ..step(&[MORE_SEEDS, MORE_PERIODS])
        },
    };
    let Some(gap) = &e.gap else {
        return generic;
    };
    if gap.half_width.is_none_or(|h| h <= 0.0) {
        return generic;
    }
    let Some(threshold) = e.threshold.value else {
        return generic;
    };
    let room = threshold - gap.value.abs();
    if room <= 0.0 {
        let (words, needs): (_, &[&str]) = if seeds_could_show_a_difference(e, -room) {
            ("more seeds or more periods", &[MORE_SEEDS, MORE_PERIODS])
        } else {
            ("more periods", &[MORE_PERIODS])
        };
        return Advice {
            text: format!(
                "more data would not show it within: the gap itself, {} {}, is beyond the threshold, so {words} could rather show that it differs",
                short(gap.value.abs()),
                e.unit
            ),
            example: format!("{words}, to show whether it differs"),
            step: step(needs),
        };
    }
    let (Some(method), Some(level)) = (
        gap.method.as_deref().and_then(method_of),
        gap.level.and_then(|l| ConfidenceLevel::new(l).ok()),
    ) else {
        return generic;
    };
    match method {
        Method::MeasuredOnly => {
            return periods(": the model draws nothing here, so seeds change nothing");
        }
        Method::PredictionFromMeasured => {
            return Advice {
                text: format!(
                    "run more seeds: one replication gives the model no spread of its own{}",
                    seeds.why()
                ),
                example: seeds.flags(SOME_SEEDS),
                step: NextStep {
                    run_arguments: Some(seeds.arguments(SOME_SEEDS)),
                    ..step(&[MORE_SEEDS])
                },
            };
        }
        Method::Welch
        | Method::PredictionFromSimulated
        | Method::SimulatedOnly
        | Method::PredictionBothSpreads
        | Method::PredictionJoint => {}
    }
    let n = e.simulated.values.iter().flatten().count();
    form_of(e, method, level)
        .and_then(|form| advise(form, n, room, level, seeds))
        .unwrap_or(generic)
}

/// Whether a run accepts so many more seeds that they could show that `e` differs, whose
/// gap is `over` more than the threshold, if the gap and the spreads stayed where they
/// are. `true` where that cannot be worked out.
fn seeds_could_show_a_difference(e: &CheckEntry, over: f64) -> bool {
    let Some(gap) = &e.gap else { return true };
    let Some(method) = gap.method.as_deref().and_then(method_of) else {
        return true;
    };
    if method == Method::MeasuredOnly {
        // A model that draws nothing gives the same answer for every seed.
        return false;
    }
    let Some(level) = gap.level.and_then(|l| ConfidenceLevel::new(l).ok()) else {
        return true;
    };
    let Some(form) = form_of(e, method, level) else {
        return true;
    };
    let n = e.simulated.values.iter().flatten().count();
    seeds_to_try(n).any(|seeds| form.half_width(seeds, level).is_none_or(|h| h < over))
}

/// The seed counts an advice considers after `n`: from a quarter more up to
/// [`MOST_SEEDS_FACTOR`] times as many, or to the most one run accepts.
fn seeds_to_try(n: usize) -> RangeInclusive<usize> {
    let most = n
        .max(1)
        .saturating_mul(MOST_SEEDS_FACTOR)
        .min(most_accepted());
    next_count(n).min(most).max(n + 1)..=most
}

/// The form of the interval of `e`, judged by `method` at `level`; `None` where it does
/// not follow the seeds, or cannot be read from the document.
fn form_of(e: &CheckEntry, method: Method, level: ConfidenceLevel) -> Option<Form> {
    let simulated: Vec<f64> = e.simulated.values.iter().flatten().copied().collect();
    let measured: Vec<f64> = e.measured.values.iter().flatten().copied().collect();
    match method {
        Method::Welch => Some(Form::Welch {
            sx2: variance(&simulated)?,
            b: variance(&measured)? / count(measured.len()),
            p: measured.len(),
        }),
        Method::PredictionFromSimulated => Some(Form::Prediction {
            sx2: variance(&simulated)?,
            floor: e.per_shift.as_ref().is_some_and(|shifts| shifts.len() >= 2),
        }),
        Method::SimulatedOnly => Some(Form::SimulatedOnly {
            sx2: variance(&simulated)?,
        }),
        // The document's values hold the replications with a value in every compared
        // shift, as the judgement does.
        Method::PredictionBothSpreads => both_spreads(e, &simulated, level),
        Method::MeasuredOnly | Method::PredictionFromMeasured | Method::PredictionJoint => None,
    }
}

/// The spreads over the calendar shifts of `e`, whose replications gave `simulated`, read
/// back from its interval at `level` and the values of each shift.
fn both_spreads(e: &CheckEntry, simulated: &[f64], level: ConfidenceLevel) -> Option<Form> {
    let gap = e.gap.as_ref()?;
    let t = StudentT::new(gap.degrees_of_freedom?).ok()?;
    let standard_error = gap.half_width? / t.critical_value(level);
    let gaps: Vec<f64> = e
        .per_shift
        .as_ref()?
        .iter()
        .map(|shift| shift.simulated.map(|x| shift.measured - x))
        .collect::<Option<_>>()?;
    Some(Form::BothSpreads {
        spreads: BothSpreads::behind(standard_error, simulated, &gaps)?,
        sx2: variance(simulated)?,
    })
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
        "prediction_joint" => Some(Method::PredictionJoint),
        _ => None,
    }
}

/// The advice to compare more periods, since seeds would not do; `why` follows
/// "more seeds would not show it within", with its own punctuation.
fn periods(why: &str) -> Advice {
    Advice {
        text: format!("more seeds would not show it within{why}; compare more periods"),
        example: "more periods".to_owned(),
        step: step(&[MORE_PERIODS]),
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
    let factor = n.max(1).saturating_mul(MOST_SEEDS_FACTOR);
    let most = factor.min(most_accepted());
    for seeds in seeds_to_try(n) {
        if form.half_width(seeds, level)? <= room {
            let (words, are) = if form.exact() {
                ("about", "about")
            } else {
                ("at least", "at_least")
            };
            return Some(Advice {
                text: format!(
                    "{words} {seeds} seeds ({}) could show it within, if the gap and the spreads stay where they are{}",
                    run.flags(seeds),
                    run.why()
                ),
                example: run.flags(seeds),
                step: NextStep {
                    seeds: Some(seeds as u64),
                    seeds_are: Some(are.to_owned()),
                    run_arguments: Some(run.arguments(seeds)),
                    ..step(&[MORE_SEEDS])
                },
            });
        }
    }
    if form.limit(level)? > room {
        return Some(periods(&format!(
            ", even {MOST_SEEDS_FACTOR} times those run, if the gap and the spreads stay where they are: {}",
            form.stays()
        )));
    }
    Some(periods(&if most < factor {
        format!(": it would take more than {most}, the most one run accepts")
    } else {
        format!(": it would take more than {MOST_SEEDS_FACTOR} times those run")
    }))
}

/// A count as whole degrees of freedom; past `u32::MAX`, `u32::MAX`, which the t
/// distribution reads as all but infinite.
fn whole(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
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
    use proptest::prelude::*;
    use taktsim_stats::{BothSpreads, ConfidenceLevel, StudentT, variance};

    use super::{
        Advice, Form, MORE_PERIODS, MORE_SEEDS, SeedsRun, advise, more_data, more_than, next_step,
        not_shown, seeds_to_try, step, too_little,
    };
    use crate::comparison::{
        CheckEntry, CoverageWanted, DataEntry, Gap, NextStep, RowEntry, ShiftValue, SideEntry,
        ThresholdEntry,
    };
    use crate::result::Accuracy;
    use crate::vocabulary::NoIntervalReason;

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
                signals: None,
                kind: "counter".into(),
            },
            row: RowEntry {
                statistic: None,
                factor: None,
                label: None,
                code: None,
                codes: None,
                states: None,
            },
            unit: "items/s".into(),
            simulated: side(simulated),
            measured: side(measured),
            gap: Some(Gap {
                value: gap,
                lower: Some(gap - half),
                upper: Some(gap + half),
                half_width: Some(half),
                level: Some(0.99),
                degrees_of_freedom: Some(9),
                method: Some(method.into()),
                spread_ratio: None,
            }),
            threshold: ThresholdEntry {
                relative: None,
                absolute: Some(0.05),
                value: Some(0.05),
            },
            over: None,
            verdict: "cannot_tell_yet".into(),
            score: None,
            gap_beyond_threshold: Some(gap.abs() > 0.05),
            next_step: None,
            differs_beyond: Some(0.05 + half),
            reason: Some("not_shown_within".into()),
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
            "more seeds would not show it within, even 100 times those run, if the gap and the spreads stay where they are: with one measured period, the rest of the interval is the model's own spread from run to run; compare more periods"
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

    /// Issue #181: with a gap over the threshold, more seeds are advised only if they
    /// could show that it differs. Two measured periods far apart keep the interval wide;
    /// two close ones leave it to the seeds.
    #[test]
    fn seeds_that_cannot_show_a_difference_are_not_advised() {
        let sims: Vec<f64> = (0..10).map(|i| f64::from(i % 2)).collect();
        for (measured, needs) in [
            ([0.0, 5.0], &["more_periods"][..]),
            ([1.0, 1.000_001], &["more_seeds", "more_periods"]),
        ] {
            let e = entry(0.2, 0.9, "welch", &sims, &measured);
            let advice = more_data(&e, SeedsRun::List);
            assert_eq!(advice.step.needs, needs);
            assert_eq!(advice.text.contains("seeds"), needs.len() == 2);
        }
    }

    /// Near the most seeds one run accepts, all that are left are looked at.
    #[test]
    fn the_last_seeds_a_run_accepts_are_considered() {
        assert_eq!(seeds_to_try(8), 10..=800);
        assert_eq!(seeds_to_try(95_000), 100_000..=100_000);
        assert!(seeds_to_try(100_000).is_empty());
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
        let at_38 = welch.half_width(38, level).unwrap();
        assert!((at_38 - 4.17).abs() < 0.01, "{at_38}");
        // With many seeds: t(4) = 4.604 times √b = 1.
        let limit = welch.limit(level).unwrap();
        assert!((limit - 4.604).abs() < 0.001, "{limit}");
        assert_eq!(
            advise(welch, 10, 3.5, level, SeedsRun::List),
            Some(Advice {
                text: "more seeds would not show it within, even 100 times those run, if the gap and the spreads stay where they are: the rest of the interval comes from the spread over the periods compared; compare more periods".into(),
                example: "more periods".into(),
                step: step(&["more_periods"]),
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
        let at_30 = prediction.half_width(30, level).unwrap();
        let at_31 = prediction.half_width(31, level).unwrap();
        assert!((at_30 - 2.8020).abs() < 1e-4 && at_30 > 2.8, "{at_30}");
        assert!((at_31 - 2.7940).abs() < 1e-4 && at_31 <= 2.8, "{at_31}");
        assert_eq!(
            advise(prediction, 10, 2.8, level, SeedsRun::List),
            Some(Advice {
                text: "about 31 seeds (--seed 1..31) could show it within, if the gap and the spreads stay where they are".into(),
                example: "--seed 1..31".into(),
                step: NextStep {
                    seeds: Some(31),
                    seeds_are: Some("about".into()),
                    run_arguments: Some(vec!["--seed".into(), "1..31".into()]),
                    ..step(&["more_seeds"])
                },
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
            "more seeds would not show it within, even 100 times those run, if the gap and the spreads stay where they are: over the shifts compared, the rest of the interval is the spread of the model's mean over them from run to run; compare more periods"
        );
    }

    /// A value over the shifts whose gaps are `gaps`, judged with both spreads: `model` is
    /// the model's variance within a run, per shift.
    fn over_shifts(simulated: &[f64], gaps: &[f64], model: f64, threshold: f64) -> CheckEntry {
        let inflate = 1.0 + 1.0 / super::count(simulated.len());
        let extra = variance(gaps).unwrap() - inflate * model;
        let c = extra / super::count(gaps.len());
        let se = (inflate * variance(simulated).unwrap() + c).sqrt();
        let (_, df) = BothSpreads::behind(se, simulated, gaps)
            .unwrap()
            .with(simulated.len())
            .unwrap();
        let t = StudentT::new(df).unwrap().critical_value(level_99());
        let mut e = entry(0.0, t * se, "prediction_both_spreads", simulated, &[1.0]);
        e.gap.as_mut().unwrap().degrees_of_freedom = Some(df);
        e.threshold.value = Some(threshold);
        e.per_shift = Some(
            gaps.iter()
                .zip(0..)
                .map(|(gap, number)| ShiftValue {
                    number,
                    shift: "day".into(),
                    from: "2026-03-23T06:00:00+01:00".into(),
                    to: "2026-03-23T14:00:00+01:00".into(),
                    measured: 1.0 + gap,
                    simulated: Some(1.0),
                    accuracy: vec![],
                })
                .collect(),
        );
        e
    }

    /// `n` values with a mean of 1 and a sample variance of `sx2`.
    fn spread(n: usize, sx2: f64) -> Vec<f64> {
        let step = (sx2 * (super::count(n) - 1.0) / super::count(n)).sqrt();
        (0..n)
            .map(|i| if i % 2 == 0 { 1.0 + step } else { 1.0 - step })
            .collect()
    }

    /// Issue #181: over calendar shifts the advice was "at least 61 seeds", then "at least
    /// 62", without end, though the measured shifts were what kept the interval wide.
    /// Followed, it now ends: within, or with more periods. With the same spreads that
    /// takes one step at most, as the measured shifts scatter less around the means of more
    /// runs; a few, if they happen to scatter as before.
    #[test]
    fn the_advice_over_shifts_ends_when_it_is_followed() {
        let gaps = [0.3, -0.2, 0.1, -0.4, 0.2, 0.1, -0.1, 0.3, -0.3, 0.0];
        let model = 0.01;
        let mut ends = Vec::new();
        for (percent, settles) in (40..130_u32).flat_map(|p| [(p, true), (p, false)]) {
            let threshold = f64::from(percent) / 100.0;
            let mut n = 10;
            let mut rounds = 0;
            let end = loop {
                let less = if settles {
                    (0.1 - 1.0 / super::count(n)) * model
                } else {
                    0.0
                };
                let scale = (1.0 - less / variance(&gaps).unwrap()).sqrt();
                let gaps = gaps.map(|gap| gap * scale);
                let e = over_shifts(&spread(n, 0.04), &gaps, model, threshold);
                if e.gap.as_ref().unwrap().half_width.unwrap() <= threshold {
                    break "within";
                }
                let step = more_data(&e, SeedsRun::List).step;
                let Some(seeds) = step.seeds else {
                    assert_eq!(step.needs, [MORE_PERIODS]);
                    break "periods";
                };
                assert_eq!(step.seeds_are.as_deref(), Some("about"));
                let seeds = usize::try_from(seeds).unwrap();
                assert!(seeds >= n + n.div_ceil(4), "{seeds} after {n}");
                n = seeds;
                rounds += 1;
            };
            let most = if settles { 1 } else { 5 };
            assert!(rounds <= most, "threshold {threshold}: {rounds} rounds");
            ends.push((end, rounds));
        }
        for wanted in [("within", 0), ("within", 1), ("periods", 0)] {
            assert!(ends.contains(&wanted), "{wanted:?} in {ends:?}");
        }
    }

    /// Without each shift's values there is nothing to read the spreads from.
    #[test]
    fn both_spreads_without_the_shifts_give_the_general_advice() {
        let mut e = over_shifts(&spread(10, 0.04), &[0.5, -0.5, 0.2], 0.01, 0.1);
        e.per_shift = None;
        assert!(
            more_data(&e, SeedsRun::List)
                .text
                .starts_with("run more seeds or compare more periods")
        );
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
                step: NextStep {
                    seeds: Some(31),
                    seeds_are: Some("about".into()),
                    run_arguments: Some(
                        ["--seed", "1..31", "--set", "experiment.precision={}"]
                            .map(str::to_owned)
                            .to_vec()
                    ),
                    ..step(&["more_seeds"])
                },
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
            "more seeds (--seed 1..10 --set experiment.precision={}) or more periods"
        );
        assert_eq!(
            more_data(&generic, SeedsRun::List).example,
            "more seeds (--seed 1..10) or more periods"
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

    /// No advice names more seeds than `run` accepts: 100 times 2,000 would be.
    #[test]
    fn no_advice_past_the_most_seeds_a_run_accepts() {
        let form = Form::SimulatedOnly { sx2: 1.0 };
        let advice = advise(form, 2_000, 0.005, level_99(), SeedsRun::List).unwrap();
        assert_eq!(advice.step, step(&[MORE_PERIODS]));
        assert!(
            advice
                .text
                .contains("it would take more than 100000, the most one run accepts"),
            "{}",
            advice.text
        );
        assert_eq!(more_than(80_000), 100_000);
    }

    /// A small list gets no advice of one seed more, which changes next to nothing.
    #[test]
    fn an_advice_names_a_quarter_more_seeds_at_least() {
        let form = Form::SimulatedOnly { sx2: 1.0 };
        let level = level_99();
        let room = form.half_width(61, level).unwrap();
        let advice = advise(form, 60, room, level, SeedsRun::List).unwrap();
        assert_eq!(advice.step.seeds, Some(75));
    }

    /// Where a check has no data at all, more of them would not help (issue #181).
    #[test]
    fn data_that_do_not_match_replace_the_readings() {
        let step = NextStep {
            readings: Some(CoverageWanted {
                from: "2026-03-02T06:00:00+01:00".into(),
                to: "2026-03-06T14:00:00+01:00".into(),
            }),
            ..step(&["more_seeds", "more_readings", "more_periods"])
        };
        let named = super::misplaced(step, super::MATCHING_ENTITY);
        assert_eq!(named, super::step(&["matching_entity", "more_seeds"]));
        let seeds = super::step(&["more_seeds"]);
        assert_eq!(
            super::misplaced(seeds.clone(), super::MATCHING_ENTITY),
            seeds
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

        /// C16 (ADR-0052): whatever the spreads and the room, a list of seeds the advice
        /// names is one `run` accepts, and longer than the one run.
        #[test]
        fn a_list_of_seeds_advised_is_accepted(
            n in 2_usize..40,
            sx2 in 0.01_f64..10.0,
            b in 0.0_f64..1.0,
            room in 0.001_f64..5.0,
            which in 0_u8..4,
        ) {
            let form = match which {
                0 => Form::Welch { sx2, b, p: 5 },
                1 => Form::Prediction { sx2, floor: b > 0.5 },
                2 => Form::SimulatedOnly { sx2 },
                _ => {
                    let runs = spread(n, sx2);
                    let gaps = [3.0, -3.0, 3.0, -3.0];
                    let se = ((1.0 + 1.0 / super::count(n)) * sx2 + b + 0.1).sqrt();
                    let spreads = BothSpreads::behind(se, &runs, &gaps).unwrap();
                    Form::BothSpreads { spreads, sx2 }
                }
            };
            let advice = advise(form, n, room, level_99(), SeedsRun::List).unwrap();
            prop_assert_eq!(
                advice.step.seeds.is_some(),
                advice.step.needs == [MORE_SEEDS]
            );
            if let Some(arguments) = advice.step.run_arguments {
                let after = |flag: &str| {
                    let place = arguments.iter().position(|a| a == flag)?;
                    Some(arguments[place + 1].as_str())
                };
                let list: crate::SeedSpec = after("--seed").unwrap().parse().unwrap();
                let budget = crate::Budget {
                    max_runs: after("--max-runs").map(|n| n.parse().unwrap()),
                    max_seconds: after("--max-seconds").map(|n| n.parse().unwrap()),
                };
                let seeds = crate::expand_seeds(&[list], budget).unwrap();
                prop_assert!(seeds.len() > n);
                prop_assert_eq!(Some(seeds.len() as u64), advice.step.seeds);
            }
        }
    }

    /// One seed against a file cut in its only period: seeds alone would give
    /// `readings_fall_short`, so the readings are named too.
    #[test]
    fn no_spread_without_a_measured_value_also_needs_readings() {
        let wanted = CoverageWanted {
            from: "2026-03-02T06:00:00+01:00".into(),
            to: "2026-03-06T14:00:00+01:00".into(),
        };
        let mut e = entry(0.01, 0.03, "welch", &[0.5], &[]);
        e.reason = Some("no_spread".into());
        e.measured.value = None;
        let found = next_step(&e, SeedsRun::List, &wanted, true).unwrap();
        assert_eq!(found.needs, ["more_seeds", "more_readings", "more_periods"]);
        assert_eq!(found.readings, Some(wanted.clone()));
        e.measured.value = Some(0.4);
        let found = next_step(&e, SeedsRun::List, &wanted, true).unwrap();
        assert_eq!(found.needs, ["more_seeds", "more_periods"]);
        assert_eq!(found.readings, None);
    }

    /// The step of a value with too little data, or not judged, for each reason
    /// (ADR-0052 §2): the dates the data should cover, more periods where they cover
    /// them already, more seeds only for a model that draws, and nothing where no data
    /// would help.
    #[test]
    fn each_reason_has_its_step() {
        let wanted = CoverageWanted {
            from: "2026-03-02T06:00:00+01:00".into(),
            to: "2026-03-06T14:00:00+01:00".into(),
        };
        let mut e = entry(0.01, 0.03, "welch", &[0.5], &[0.4]);
        e.measured.value = Some(0.4);
        let mut of = |reason: &str, incomplete: bool, exact: bool| {
            e.reason = Some(reason.into());
            e.simulated.accuracy = if exact {
                vec![Accuracy::none(NoIntervalReason::NoRandomDraws, "…")]
            } else {
                vec![]
            };
            let found = next_step(&e, SeedsRun::List, &wanted, incomplete);
            e.next_step.clone_from(&found);
            (found, too_little(&e, Some(4)))
        };
        let (cut, text) = of("readings_fall_short", true, false);
        assert_eq!(
            cut,
            Some(NextStep {
                readings: Some(wanted.clone()),
                ..step(&["more_readings"])
            })
        );
        assert!(
            text.ends_with(
                "; data from 2026-03-02T06:00:00+01:00 to 2026-03-06T14:00:00+01:00 would decide it"
            ),
            "{text}"
        );
        let (few, text) = of("too_few_readings", true, false);
        let few = few.unwrap();
        assert_eq!(few.needs, ["more_readings", "more_periods"]);
        assert_eq!(few.readings, Some(wanted.clone()));
        assert!(
            text.ends_with(", or more periods would decide it"),
            "{text}"
        );
        let (covered, text) = of("too_few_readings", false, false);
        assert_eq!(covered, Some(step(&["more_periods"])));
        assert_eq!(
            text,
            "the periods compared hold 4 readings, fewer than the 10 needed; more periods would decide it"
        );
        assert_eq!(
            of("no_spread", false, true).0,
            Some(step(&["more_periods"]))
        );
        let seeds = of("no_spread", false, false).0.unwrap();
        assert_eq!(seeds.needs, ["more_seeds", "more_periods"]);
        assert_eq!(seeds.run_arguments.unwrap(), ["--seed", "1..10"]);
        assert_eq!(
            of("no_measured_value", false, false).0.unwrap().readings,
            Some(wanted.clone())
        );
        assert_eq!(of("undefined_in_run", false, false).0, None);
    }

    /// A gap beyond the threshold names no seeds, and for a model that draws nothing
    /// only periods: every seed would give the same answer.
    #[test]
    fn a_gap_beyond_the_threshold_names_what_could_show_it() {
        let e = entry(0.08, 0.05, "welch", &[1.0, 1.1], &[1.0, 1.000_1]);
        assert_eq!(
            more_data(&e, SeedsRun::List).step,
            step(&["more_seeds", "more_periods"])
        );
        let e = entry(0.08, 0.05, "measured_only", &[1.0], &[1.0, 2.0]);
        assert_eq!(more_data(&e, SeedsRun::List).step, step(&["more_periods"]));
    }
}
