//! Steady-state experiments (spec §6, ADR-0026): the model's warm-up rule applied to a
//! run and to an experiment. A fixed warm-up starts every KPI window at its end. MSER-5
//! reads the system WIP averaged over each thousandth of the horizon, from one run for
//! that run's own result, and for an experiment the mean of ten runs it does not count,
//! its pilot (ADR-0030), whose seeds follow from its first seed. So the experiment's
//! window is one window, depends only on its seeds, and is not chosen on the runs it
//! then averages.

use taktsim_model::{Document, WarmUp};
use taktsim_stats::{ReplicationPlan, StatsError, mser5};
use taktsim_units::{SimDuration, SimTime};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::metrics::{Fold, Window};
use crate::result::{Mser5Report, WarmUpReport};

/// The series MSER-5 reads, as an observable: the system WIP.
pub(crate) const SERIES: &str = "wip()";

/// How many runs an experiment's MSER-5 series is the mean of, its pilot: `n₀`, the
/// fewest replications a precision target stops at (ADR-0026 §3, ADR-0030).
pub(crate) const PILOT: u32 = ReplicationPlan::DEFAULT_MIN_REPLICATIONS;

/// How far a pilot's seeds lie from the experiment's first seed: half the seed space,
/// 2^52, so they are never among the at most 100,000 seeds of a sequence (ADR-0030).
pub(crate) const PILOT_OFFSET: u64 = 1 << 52;

/// The seeds a run id states exactly, 0 to 2^53 − 1, as a mask (ADR-0024 §5).
const SEED_MASK: u64 = (1 << 53) - 1;

/// The seeds of the pilot of an experiment whose first seed is `first` (ADR-0030): the
/// [`PILOT`] seeds `first + 2^52 + j`, for j = 0, 1, …, taken modulo 2^53 so each is a
/// seed, skipping any for which `counted` is true, so no counted run is also read.
/// In increasing `j`, the order MSER-5's mean is summed in.
pub(crate) fn pilot_seeds(first: u64, counted: impl Fn(u64) -> bool) -> Vec<u64> {
    (0..=SEED_MASK)
        .map(|j| first.wrapping_add(PILOT_OFFSET).wrapping_add(j) & SEED_MASK)
        .filter(|seed| !counted(*seed))
        .take(PILOT as usize)
        .collect()
}

/// A model's warm-up rule, as a run applies it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rule {
    /// Leave out this much from every run.
    Fixed(SimDuration),
    /// Find the end with MSER-5 in the system WIP averaged over each `interval`.
    Mser5 { interval: SimDuration },
}

impl Rule {
    /// The rule of `document`; `None` for a terminating experiment.
    pub(crate) fn of(document: &Document) -> Option<Self> {
        let experiment = document.experiment();
        experiment.warm_up().map(|rule| match rule {
            WarmUp::Fixed(length) => Self::Fixed(length),
            WarmUp::Mser5 => Self::Mser5 {
                interval: WarmUp::interval(experiment.horizon()),
            },
        })
    }
}

/// The report of a fixed warm-up in a run that ended at `end`: a warm-up past the end
/// of a cut run takes the whole run.
pub(crate) fn fixed(length: SimDuration, end: SimTime) -> WarmUpReport {
    WarmUpReport {
        rule: WarmUp::Fixed(length).rule().to_owned(),
        length: SimDuration::from_nanos(length.as_nanos().min(end.as_nanos())),
        mser5: None,
    }
}

/// MSER-5 on the mean of `series`, one per run, in seed order, in runs that ended at
/// `end`. Every run's series has the same intervals; a shorter one shortens the mean
/// to its length. A mean too short to search gives a warm-up of the whole run, so no
/// KPI has a value, and says so.
///
/// # Errors
///
/// `internal.stats` if MSER-5 refuses a mean of whole-number levels, which cannot be
/// infinite or overflow.
pub(crate) fn detect(
    series: &[Vec<f64>],
    interval: SimDuration,
    end: SimTime,
) -> Result<WarmUpReport, Failure> {
    let observations = series.iter().map(Vec::len).min().unwrap_or(0);
    let mut mean = vec![0.0_f64; observations];
    // In seed order, so the sum's last bits are the same on every target.
    for one in series {
        for (sum, value) in mean.iter_mut().zip(one) {
            *sum += value;
        }
    }
    let replications = u32::try_from(series.len()).unwrap_or(u32::MAX);
    let divisor = f64::from(replications);
    for sum in &mut mean {
        *sum /= divisor;
    }
    let observations_u64 = u64::try_from(observations).unwrap_or(u64::MAX);
    let mut report = Mser5Report {
        series: SERIES.to_owned(),
        interval,
        replications,
        pilot_seeds: None,
        observations: observations_u64,
        batches: observations_u64 / 5,
        deleted_batches: None,
        at_search_limit: None,
    };
    let length = match mser5(&mean) {
        Ok(cut) => {
            let deleted = u64::try_from(cut.deleted_observations()).unwrap_or(u64::MAX);
            report.deleted_batches = Some(u64::try_from(cut.deleted_batches()).unwrap_or(0));
            report.at_search_limit = Some(cut.reached_search_limit());
            SimDuration::from_nanos(deleted.saturating_mul(interval.as_nanos()))
        }
        Err(StatsError::SeriesTooShort { .. }) => SimDuration::from_nanos(end.as_nanos()),
        Err(error) => {
            return Err(Failure::one(
                FailureClass::RunFailed,
                Diagnostic::error("internal.stats", error.to_string()),
            ));
        }
    };
    Ok(WarmUpReport {
        rule: WarmUp::Mser5.rule().to_owned(),
        length,
        mser5: Some(report),
    })
}

/// The window a run's first pass folds: a fixed warm-up's at once, since the run's end
/// is known; MSER-5's from zero with the series.
pub(crate) fn first_window(rule: Option<Rule>, end: SimTime) -> Window {
    match rule {
        None => Window::WHOLE,
        Some(Rule::Fixed(length)) => {
            Window::from(SimTime::from_nanos(length.as_nanos().min(end.as_nanos())))
        }
        Some(Rule::Mser5 { interval }) => Window {
            start: SimTime::START,
            sample: Some(interval),
        },
    }
}

/// A run's fold with its own warm-up: the first pass, `first`, with `first_window`; for
/// MSER-5 a second pass from the end it found, through `fold_at`. Returns the fold the
/// KPIs come from and what the result says of the warm-up.
pub(crate) fn own_warm_up(
    rule: Option<Rule>,
    first: Fold,
    fold_at: impl FnOnce(SimTime) -> Result<Fold, Failure>,
) -> Result<(Fold, Option<WarmUpReport>), Failure> {
    let end = first.end_time();
    match rule {
        None => Ok((first, None)),
        Some(Rule::Fixed(length)) => Ok((first, Some(fixed(length, end)))),
        Some(Rule::Mser5 { interval }) => {
            let series = first.wip_means().unwrap_or_default();
            let report = detect(&[series], interval, end)?;
            let fold = if report.length == SimDuration::ZERO {
                first
            } else {
                fold_at(SimTime::from_nanos(report.length.as_nanos()))?
            };
            Ok((fold, Some(report)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minutes(n: u64) -> SimDuration {
        SimDuration::from_nanos(n * 60_000_000_000)
    }

    #[test]
    fn the_mean_of_the_series_is_searched() {
        // Two runs whose transient lasts 20 and 40 observations; their mean is biased
        // for 40, so MSER-5 deletes at least 8 batches of the mean.
        let run = |transient: u32| -> Vec<f64> {
            (0..200_u32)
                .map(|i| {
                    if i < transient {
                        50.0
                    } else {
                        10.0 + f64::from(i % 3)
                    }
                })
                .collect()
        };
        let report = detect(&[run(20), run(40)], minutes(1), SimTime::from_nanos(0)).unwrap();
        let mser5 = report.mser5.unwrap();
        assert_eq!(mser5.replications, 2);
        assert_eq!(mser5.observations, 200);
        assert_eq!(mser5.batches, 40);
        assert_eq!(mser5.deleted_batches, Some(8));
        assert_eq!(mser5.at_search_limit, Some(false));
        assert_eq!(report.length, minutes(40));
        assert_eq!(report.rule, "mser5");
    }

    #[test]
    fn a_shorter_series_shortens_the_mean() {
        let report = detect(
            &[vec![1.0; 30], vec![1.0; 20]],
            minutes(1),
            SimTime::from_nanos(0),
        )
        .unwrap();
        assert_eq!(report.mser5.unwrap().observations, 20);
        assert_eq!(report.length, SimDuration::ZERO);
    }

    #[test]
    fn a_series_too_short_takes_the_whole_run() {
        let end = SimTime::from_nanos(14 * 60_000_000_000);
        let report = detect(&[vec![3.0; 14]], minutes(1), end).unwrap();
        assert_eq!(report.length, minutes(14));
        let mser5 = report.mser5.unwrap();
        assert_eq!((mser5.observations, mser5.batches), (14, 2));
        assert_eq!(mser5.deleted_batches, None);
        assert_eq!(mser5.at_search_limit, None);
    }

    #[test]
    fn a_pilot_lies_half_the_seed_space_away() {
        let pilot = pilot_seeds(1, |_| false);
        let expected: Vec<u64> = (0..10).map(|j| (1 << 52) + 1 + j).collect();
        assert_eq!(pilot, expected);
        // The pilot of a sequence never meets the sequence: at most 100,000 seeds.
        let sequence = |seed: u64| (7..7 + 100_000).contains(&seed);
        assert_eq!(pilot_seeds(7, sequence), pilot_seeds(7, |_| false));
    }

    #[test]
    fn a_pilot_wraps_at_the_largest_seed_and_skips_counted_ones() {
        let max = (1_u64 << 53) - 1;
        // From the top half, the pilot is in the bottom half.
        assert_eq!(
            pilot_seeds(max - 3, |_| false)[..2],
            [(1 << 52) - 4, (1 << 52) - 3]
        );
        // Wrapping past 2^53 − 1 continues at 0.
        let top = max - (1 << 52);
        let wrapped = pilot_seeds(top - 4, |_| false);
        assert_eq!(wrapped[..6], [max - 4, max - 3, max - 2, max - 1, max, 0]);
        // A list that names some of the pilot's seeds: they are skipped, and the pilot
        // still has ten, none of them counted.
        let list = [3, (1 << 52) + 3, (1 << 52) + 5];
        let pilot = pilot_seeds(3, |seed| list.contains(&seed));
        assert_eq!(pilot.len(), 10);
        assert_eq!(pilot[0], (1 << 52) + 4);
        assert_eq!(pilot[1], (1 << 52) + 6);
        assert_eq!(pilot[9], (1 << 52) + 14);
        assert!(
            pilot
                .iter()
                .all(|seed| !list.contains(seed) && *seed <= max)
        );
    }

    #[test]
    fn a_fixed_warm_up_past_the_end_takes_the_run() {
        let report = fixed(minutes(90), SimTime::from_nanos(minutes(60).as_nanos()));
        assert_eq!(report.length, minutes(60));
        assert_eq!(report.rule, "fixed");
        assert_eq!(report.mser5, None);
    }
}
