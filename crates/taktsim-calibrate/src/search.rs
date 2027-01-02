//! The search for the factors (ADR-0073 §2).

use libm::{exp, log, round};

use crate::certainty::{Estimate, Seen};
use crate::linear::{normal, solve};
use crate::{Bounds, CalibrateError, Certainty, Check};

/// How far a factor is moved to see what it does.
const TRIAL: f64 = 1.1;
/// The farthest a factor goes in one step, as a logarithm: by about two thirds.
const FARTHEST: f64 = 0.5;
/// A step that changes no gap by more, in standard errors, is the last.
const ENOUGH: f64 = 0.1;
/// How often a step that makes nothing better is shortened.
const SHORTER: u32 = 8;
/// Far more rounds than any search has needed: it ends in any case.
const ROUNDS: u32 = 50;
/// How much a step is held back: at the start, at least, and at least once it was too far.
const HELD: (f64, f64, f64) = (1e-3, 1e-6, 1e-2);

/// What the model gives with some factors.
///
/// ```
/// use taktsim_calibrate::{Answer, Check};
///
/// let answer = Answer::Checks(vec![Check::new(&[Some(1.0)], &[Some(2.0)])?]);
/// assert_ne!(answer, Answer::NoValue);
/// # Ok::<(), taktsim_calibrate::CalibrateError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Its checks, in every answer the same ones in the same order.
    Checks(Vec<Check>),
    /// It does not run with these factors, or a check has no value. The search takes that as a
    /// step too far.
    NoValue,
    /// The budget is used up. The search ends with the best factors so far.
    Stop,
}

/// How a search ended.
///
/// ```
/// assert_eq!(taktsim_calibrate::Ended::Settled.as_str(), "settled");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// A further step would change nothing that chance does not hide.
    Settled,
    /// No step made the score smaller, though one should have.
    NoBetterStep,
    /// The caller said to stop, or the search had too many rounds.
    Stopped,
}

impl Ended {
    /// The word for it in documents.
    ///
    /// ```
    /// assert_eq!(taktsim_calibrate::Ended::Stopped.as_str(), "stopped");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Settled => "settled",
            Self::NoBetterStep => "no_better_step",
            Self::Stopped => "stopped",
        }
    }
}

/// What a search found.
///
/// ```
/// use taktsim_calibrate::{Ended, Fitted};
///
/// fn is_done(fitted: &Fitted) -> bool { fitted.ended() == Ended::Settled }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    factors: Vec<f64>,
    at_bound: Vec<bool>,
    not_told: Vec<usize>,
    checks: Vec<Check>,
    score_before: f64,
    evaluations: u32,
    ended: Ended,
    certainty: Option<Certainty>,
}

impl Fitted {
    /// The factor for each value, in the order of the bounds.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn cycle_time(fitted: &Fitted, before: f64) -> f64 { before * fitted.factors()[0] }
    /// ```
    #[must_use]
    pub fn factors(&self) -> &[f64] {
        &self.factors
    }

    /// For each factor whether it, or its interval, reaches one of its bounds, so that the truth
    /// may lie beyond.
    ///
    /// ```
    /// use taktsim_calibrate::{Answer, Bounds, CalibrateError, Check, search};
    ///
    /// let fitted = search(&[Bounds::new(0.9, 1.1)?], |f| {
    ///     let check = Check::new(&[Some(f[0])], &[Some(1.49), Some(1.51)])?;
    ///     Ok::<_, CalibrateError>(Answer::Checks(vec![check]))
    /// })?;
    /// assert_eq!((fitted.factors()[0], fitted.at_bound()[0]), (1.1, true));
    /// # Ok::<(), CalibrateError>(())
    /// ```
    #[must_use]
    pub fn at_bound(&self) -> &[bool] {
        &self.at_bound
    }

    /// The factors, by position, that the checks do not tell (ADR-0073 §3): those with a growth
    /// above [`MOST_GROWTH`](crate::MOST_GROWTH), and those whose interval covers all that they
    /// may be. Their values are a guess, and so may be those of the others. All of them if the
    /// search was stopped.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn may_be_written(fitted: &Fitted) -> bool { fitted.not_told().is_empty() }
    /// ```
    #[must_use]
    pub fn not_told(&self) -> &[usize] {
        &self.not_told
    }

    /// The checks with these factors, as the caller gave them.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn worst(fitted: &Fitted) -> f64 {
    ///     fitted.checks().iter().map(|check| check.score()).fold(0.0, f64::max)
    /// }
    /// ```
    #[must_use]
    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    /// The score of the model as it was: the root of the mean of the squares of its checks'
    /// scores. 0 is no gap at all, and about 1 is what chance alone makes.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn got_better(fitted: &Fitted) -> bool { fitted.score_after() < fitted.score_before() }
    /// ```
    #[must_use]
    pub const fn score_before(&self) -> f64 {
        self.score_before
    }

    /// The score with the factors found.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn by_chance_alone(fitted: &Fitted) -> bool { fitted.score_after() <= 1.0 }
    /// ```
    #[must_use]
    pub fn score_after(&self) -> f64 {
        score(&self.checks)
    }

    /// How often the caller was asked.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn simulated_runs(fitted: &Fitted, seeds: u32) -> u32 { fitted.evaluations() * seeds }
    /// ```
    #[must_use]
    pub const fn evaluations(&self) -> u32 {
        self.evaluations
    }

    /// How it ended.
    ///
    /// ```
    /// # use taktsim_calibrate::{Ended, Fitted};
    /// fn out_of_budget(fitted: &Fitted) -> bool { fitted.ended() == Ended::Stopped }
    /// ```
    #[must_use]
    pub const fn ended(&self) -> Ended {
        self.ended
    }

    /// How sure the factors are; `None` if the search was stopped.
    ///
    /// ```
    /// # use taktsim_calibrate::Fitted;
    /// fn interval(fitted: &Fitted, factor: usize) -> Option<(f64, f64)> {
    ///     fitted.certainty().map(|sure| sure.intervals()[factor])
    /// }
    /// ```
    #[must_use]
    pub const fn certainty(&self) -> Option<&Certainty> {
        self.certainty.as_ref()
    }
}

fn squares(values: impl Iterator<Item = f64>) -> f64 {
    values.map(|value| value * value).sum()
}

fn score(checks: &[Check]) -> f64 {
    let count = f64::from(u32::try_from(checks.len()).unwrap_or(u32::MAX));
    (squares(checks.iter().map(Check::score)) / count).sqrt()
}

/// Looks for the factors, one for each of `bounds`, with which the model is closest to what was
/// measured: Gauss-Newton steps, held back where they go too far (Levenberg-Marquardt).
///
/// `run` gets one factor per bound and gives what the model then says. It is asked for 1, the
/// model as it is, first. Its answers should come from the same seeds each time, so that a
/// difference is the factors' and not chance's.
///
/// # Errors
///
/// What `run` fails with; [`CalibrateError::NothingToFit`] without bounds;
/// [`CalibrateError::NoStart`] if there are no checks for the model as it is;
/// [`CalibrateError::NoChecks`] and [`CalibrateError::Uneven`] for an answer that does not fit
/// the others.
///
/// ```
/// use taktsim_calibrate::{Answer, Bounds, CalibrateError, search};
///
/// let stopped = search(&[Bounds::new(0.5, 2.0)?], |_| Ok(Answer::Stop));
/// assert_eq!(stopped, Err(CalibrateError::NoStart));
/// # Ok::<(), CalibrateError>(())
/// ```
pub fn search<E, F>(bounds: &[Bounds], run: F) -> Result<Fitted, E>
where
    E: From<CalibrateError>,
    F: FnMut(&[f64]) -> Result<Answer, E>,
{
    if bounds.is_empty() {
        return Err(CalibrateError::NothingToFit.into());
    }
    let mut asked = Asked {
        run,
        bounds,
        evaluations: 0,
        shape: None,
    };
    let start = vec![0.0; bounds.len()];
    let Answer::Checks(checks) = asked.at(&start)? else {
        return Err(CalibrateError::NoStart.into());
    };
    let score_before = score(&checks);
    let mut here = Here {
        at: start,
        checks,
        evaluation: 0,
    };
    let mut slopes = None;
    let mut held = HELD.0;
    let mut ended = Ended::Stopped;
    for _ in 0..ROUNDS {
        let Some(found) = asked.slopes(&here)? else {
            break;
        };
        let step = asked.step(&here, &found.rows, &mut held)?;
        slopes = Some(found);
        match step {
            Step::Further(next) => here = next,
            Step::Last(next) => {
                if let Some(next) = next {
                    here = next;
                }
                ended = Ended::Settled;
                break;
            }
            Step::None => {
                ended = Ended::NoBetterStep;
                break;
            }
            Step::Stop => break,
        }
    }
    let certainty = match slopes {
        Some(slopes) if ended != Ended::Stopped => asked.certainty(&here, &slopes)?,
        _ => None,
    };
    if certainty.is_none() {
        ended = Ended::Stopped;
    }
    let all = || bounds.iter().enumerate();
    Ok(Fitted {
        factors: factors(&here.at, bounds),
        at_bound: all()
            .map(|(i, &bounds)| {
                let (lower, upper) = bounds.logs();
                let reaches = certainty
                    .as_ref()
                    .is_some_and(|sure| sure.reaches(i, bounds));
                here.at[i] <= lower || here.at[i] >= upper || reaches
            })
            .collect(),
        not_told: all()
            .filter(|&(i, &bounds)| {
                certainty
                    .as_ref()
                    .is_none_or(|sure| sure.not_told(i, bounds))
            })
            .map(|(i, _)| i)
            .collect(),
        checks: here.checks,
        score_before,
        evaluations: asked.evaluations,
        ended,
        certainty,
    })
}

/// Where the search is: the logarithm of each factor, and the checks there.
struct Here {
    at: Vec<f64>,
    checks: Vec<Check>,
    /// Which of the caller's answers it is, counted from 0.
    evaluation: u32,
}

/// How the checks change with the factors, and where that was seen.
struct Slopes {
    /// One row per check.
    rows: Vec<Vec<f64>>,
    seen: Vec<Option<Seen>>,
}

enum Step {
    Further(Here),
    /// A step so small that it is the last, if it made anything better.
    Last(Option<Here>),
    None,
    Stop,
}

/// The factors of these logarithms. A bound is given as it was stated, not as `exp(log(…))`.
fn factors(at: &[f64], bounds: &[Bounds]) -> Vec<f64> {
    at.iter()
        .zip(bounds)
        .map(|(&at, bounds)| {
            let (lower, upper) = bounds.logs();
            if at <= lower {
                bounds.lower()
            } else if at >= upper {
                bounds.upper()
            } else {
                exp(at)
            }
        })
        .collect()
}

/// The caller, and what its answers have to look like.
struct Asked<'a, F> {
    run: F,
    bounds: &'a [Bounds],
    evaluations: u32,
    /// Checks, runs and periods of the first answer.
    shape: Option<(usize, usize, usize)>,
}

impl<F> Asked<'_, F> {
    fn at<E>(&mut self, at: &[f64]) -> Result<Answer, E>
    where
        E: From<CalibrateError>,
        F: FnMut(&[f64]) -> Result<Answer, E>,
    {
        let answer = (self.run)(&factors(at, self.bounds))?;
        self.evaluations = self.evaluations.saturating_add(1);
        if let Answer::Checks(checks) = &answer {
            self.hold_to_the_first(checks)?;
        }
        Ok(answer)
    }

    fn hold_to_the_first(&mut self, found: &[Check]) -> Result<(), CalibrateError> {
        let size = |check: &Check| {
            (
                check.simulated().values.len(),
                check.measured().values.len(),
            )
        };
        let (first_runs, first_periods) =
            found.first().map(size).ok_or(CalibrateError::NoChecks)?;
        let (checks, runs, periods) =
            *self
                .shape
                .get_or_insert((found.len(), first_runs, first_periods));
        let uneven = |index: usize, (found_runs, found_periods)| CalibrateError::Uneven {
            index,
            found_runs,
            found_periods,
            checks,
            runs,
            periods,
        };
        for (index, check) in found.iter().enumerate() {
            if size(check) != (runs, periods) || index >= checks {
                return Err(uneven(index, size(check)));
            }
        }
        if found.len() < checks {
            return Err(uneven(found.len(), (0, 0)));
        }
        Ok(())
    }

    /// How each check, in its standard errors, changes with the logarithm of each factor: one
    /// row per check. `None` if the caller said to stop.
    fn slopes<E>(&mut self, here: &Here) -> Result<Option<Slopes>, E>
    where
        E: From<CalibrateError>,
        F: FnMut(&[f64]) -> Result<Answer, E>,
    {
        let mut slopes = vec![vec![0.0; here.at.len()]; here.checks.len()];
        let mut seen = vec![None; here.at.len()];
        for factor in 0..here.at.len() {
            for (to, moved) in trials(here.at[factor], self.bounds[factor]) {
                let mut at = here.at.clone();
                at[factor] = to;
                let evaluation = self.evaluations;
                match self.at(&at)? {
                    Answer::Checks(there) => {
                        seen[factor] = Some(Seen {
                            from: here.evaluation,
                            to: evaluation,
                            moved,
                        });
                        for (row, (before, after)) in
                            slopes.iter_mut().zip(here.checks.iter().zip(&there))
                        {
                            row[factor] = before.in_errors(after.gap() - before.gap()) / moved;
                        }
                        break;
                    }
                    // The other direction; if that has no value either, the factor stays
                    // without a slope, and no check tells it.
                    Answer::NoValue => {}
                    Answer::Stop => return Ok(None),
                }
            }
        }
        Ok(Some(Slopes { rows: slopes, seen }))
    }

    /// How sure the factors are: from the slopes, and from the model with each factor at those of
    /// its bounds that its interval does not reach by itself. `None` if the caller said to stop.
    fn certainty<E>(&mut self, here: &Here, slopes: &Slopes) -> Result<Option<Certainty>, E>
    where
        E: From<CalibrateError>,
        F: FnMut(&[f64]) -> Result<Answer, E>,
    {
        let mut estimate = Estimate::new(&here.at, &here.checks, &slopes.rows, &slopes.seen)?;
        for (i, bounds) in self.bounds.iter().enumerate() {
            let (from, to) = estimate.certainty.intervals()[i];
            let (lower, upper) = bounds.logs();
            for (to_try, limit, reached) in [
                (lower, bounds.lower(), from <= bounds.lower()),
                (upper, bounds.upper(), to >= bounds.upper()),
            ] {
                if reached {
                    continue;
                }
                let mut at = here.at.clone();
                at[i] = to_try;
                let way = to_try - here.at[i];
                match self.at(&at)? {
                    Answer::Checks(there) => {
                        estimate.try_limit(i, (limit, way), &here.checks, &there);
                    }
                    // Nothing was seen there that rules it out.
                    Answer::NoValue => estimate.leave_open(i, limit),
                    Answer::Stop => return Ok(None),
                }
            }
        }
        Ok(Some(estimate.certainty))
    }

    /// The next place, shorter and shorter until the score gets smaller.
    fn step<E>(&mut self, here: &Here, slopes: &[Vec<f64>], held: &mut f64) -> Result<Step, E>
    where
        E: From<CalibrateError>,
        F: FnMut(&[f64]) -> Result<Answer, E>,
    {
        let now = squares(here.checks.iter().map(Check::score));
        let mut small = false;
        for attempt in 0..SHORTER {
            let by = solution(here, slopes, self.bounds, *held);
            if attempt == 0 {
                small = slopes.iter().all(|row| {
                    let changed: f64 = row.iter().zip(&by).map(|(slope, by)| slope * by).sum();
                    changed.abs() < ENOUGH
                });
            }
            if by.iter().all(|&by| by == 0.0) {
                break;
            }
            let at: Vec<f64> = here.at.iter().zip(&by).map(|(at, by)| at + by).collect();
            let evaluation = self.evaluations;
            match self.at(&at)? {
                Answer::Checks(checks) => {
                    // In the standard errors of before, so that a step is not better only
                    // because it made the model vary more.
                    let gaps = here.checks.iter().zip(&checks);
                    let then = squares(gaps.map(|(before, after)| before.in_errors(after.gap())));
                    if then < now {
                        *held = (*held / 10.0).max(HELD.1);
                        let next = Here {
                            at,
                            checks,
                            evaluation,
                        };
                        return Ok(if small {
                            Step::Last(Some(next))
                        } else {
                            Step::Further(next)
                        });
                    }
                }
                Answer::NoValue => {}
                Answer::Stop => return Ok(Step::Stop),
            }
            if small {
                break;
            }
            *held = (*held * 10.0).max(HELD.2);
        }
        Ok(if small { Step::Last(None) } else { Step::None })
    }
}

/// Where to look what a factor does, and how far that is: a tenth up, or else a tenth down; within narrower bounds
/// as far as they go, the farther one first. With room for a tenth it is always up, and not
/// what the last bit of two equal distances says: two factors that do the same have to be
/// tried the same way, or they look told apart. Of a whole number it is at least one more or
/// one less.
fn trials(at: f64, bounds: Bounds) -> Vec<(f64, f64)> {
    let (lower, upper) = bounds.logs();
    let tenth = log(TRIAL);
    // The whole number that a factor makes, as the model rounds it.
    let number = |at: f64| bounds.whole().map(|whole| round(whole * exp(at)).max(1.0));
    let one_off = |by: f64| match (bounds.whole(), number(at)) {
        (Some(whole), Some(number)) => log((number + by).max(1.0) / whole) - at,
        _ => 0.0,
    };
    let (more, less) = (tenth.max(one_off(1.0)), tenth.max(-one_off(-1.0)));
    let up = (at + more).min(upper);
    let down = (at - less).max(lower);
    let to = if at + more <= upper || up - at >= at - down {
        [up, down]
    } else {
        [down, up]
    };
    let moved = |to: f64| match (number(at), number(to)) {
        (Some(from), Some(to)) => log(to / from),
        _ => to - at,
    };
    // Bounds that are met leave no room on their side, and nor does a number that stays.
    to.into_iter()
        .map(|to| (to, moved(to)))
        .filter(|(_, moved)| moved.abs() > 0.0)
        .collect()
}

/// The step that makes the squares of the gaps smallest if the slopes stay as they are. What
/// would go too far goes as far as it may, and the others are solved for again.
fn solution(here: &Here, slopes: &[Vec<f64>], bounds: &[Bounds], held: f64) -> Vec<f64> {
    let count = bounds.len();
    let room: Vec<(f64, f64)> = here
        .at
        .iter()
        .zip(bounds)
        .map(|(at, bounds)| {
            let (lower, upper) = bounds.logs();
            ((lower - at).max(-FARTHEST), (upper - at).min(FARTHEST))
        })
        .collect();
    let mut by = vec![0.0; count];
    let mut free: Vec<usize> = (0..count).collect();
    while !free.is_empty() {
        let rest: Vec<f64> = here
            .checks
            .iter()
            .zip(slopes)
            .map(|(check, row)| {
                let fixed = (0..count).filter(|i| !free.contains(i));
                check.in_errors(check.gap()) + fixed.map(|i| row[i] * by[i]).sum::<f64>()
            })
            .collect();
        let mut equations = normal(slopes, &free);
        for (i, row) in equations.iter_mut().enumerate() {
            row[i] += held;
        }
        let right: Vec<f64> = free
            .iter()
            .map(|&i| {
                let sum: f64 = slopes
                    .iter()
                    .zip(&rest)
                    .map(|(row, rest)| row[i] * rest)
                    .sum();
                -sum
            })
            .collect();
        let Some(found) = solve(&equations, &right) else {
            break;
        };
        for (&i, found) in free.iter().zip(&found) {
            by[i] = found.clamp(room[i].0, room[i].1);
        }
        let inside: Vec<usize> = free
            .iter()
            .zip(&found)
            .filter(|&(&i, &found)| found > room[i].0 && found < room[i].1)
            .map(|(&i, _)| i)
            .collect();
        if inside.len() == free.len() {
            break;
        }
        free = inside;
    }
    by
}
