//! The factors of OEE and the share of changeovers, from what the fold counted at a place
//! (ADR-0039 §1 to §5, §7).

use crate::kpi::ratio;
use crate::{KpiReport, PlaceKpis};

/// Availability, performance and quality of a place, and their product. Each is `None`
/// where it is undefined: a place that was never busy has no performance.
///
/// ```
/// use taktsim_stats::OeeFactors;
///
/// let none = OeeFactors::default();
/// assert_eq!((none.availability, none.oee), (None, None));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OeeFactors {
    /// The busy share of planned time.
    pub availability: Option<f64>,
    /// The ideal time of the cycles over the busy time.
    pub performance: Option<f64>,
    /// The good share of the cycles that were judged; where the place decides outcomes, the
    /// share of its first one.
    pub quality: Option<f64>,
    /// The product of the three rounded factors, in that order. 0 when the
    /// window has planned time and no cycle ended in it, whatever the others are.
    pub oee: Option<f64>,
}

impl PlaceKpis {
    /// The factors of OEE of a place that works on `capacity` units at once (ADR-0039 §2 to
    /// §5).
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StateRoles};
    /// use taktsim_units::SimTime;
    ///
    /// let spec = PlaceSpec {
    ///     roles: StateRoles { productive: Some(0), changeover: None, off: Some(1) },
    ///     ..PlaceSpec::new(3, Creation::Never, 0)
    /// };
    /// let mut fold = KpiFold::new(&[spec], SimTime::START);
    /// // Busy for 6 s, idle for 2 s, off for 2 s, and no cycle ended.
    /// for (time, state) in [("0s", 0), ("6s", 2), ("8s", 1)] {
    ///     fold.push(Fact::State { time: time.parse()?, resource: 0, state, in_progress: 0 })?;
    /// }
    /// let report = fold.finish("10s".parse()?)?;
    /// let factors = report.place(0).ok_or("the place")?.oee(&report, 1);
    /// assert_eq!(factors.availability, Some(0.75));
    /// assert_eq!((factors.performance, factors.quality), (Some(0.0), None));
    /// assert_eq!(factors.oee, Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn oee(&self, report: &KpiReport, capacity: u32) -> OeeFactors {
        let planned = u128::from(self.planned_nanos(report));
        let busy = u128::from(self.productive_nanos());
        let availability = ratio(busy, planned);
        let performance = ratio(self.ideal_nanos(), u128::from(capacity) * busy);
        let quality = match self.outcomes() {
            [] => {
                let (judged, good) = self.judged();
                ratio(u128::from(good), u128::from(judged))
            }
            // An Inspection's own quality is its passed share (ADR-0039 §4).
            counts @ [passed, ..] => {
                let total: u64 = counts.iter().sum();
                ratio(u128::from(*passed), u128::from(total))
            }
        };
        let oee = if planned > 0 && self.cycles() == 0 {
            Some(0.0)
        } else {
            match (availability, performance, quality) {
                (Some(a), Some(p), Some(q)) => Some(a * p * q),
                (None | Some(_), None | Some(_), None | Some(_)) => None,
            }
        };
        OeeFactors {
            availability,
            performance,
            quality,
            oee,
        }
    }

    /// The share of its planned time spent on changeovers; `None` for a window without
    /// planned time (ADR-0039 §7).
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StateRoles};
    /// use taktsim_units::SimTime;
    ///
    /// let spec = PlaceSpec {
    ///     roles: StateRoles { productive: Some(0), changeover: Some(1), off: None },
    ///     ..PlaceSpec::new(2, Creation::Never, 0)
    /// };
    /// let mut fold = KpiFold::new(&[spec], SimTime::START);
    /// fold.push(Fact::State { time: SimTime::START, resource: 0, state: 1, in_progress: 0 })?;
    /// fold.push(Fact::State { time: "1s".parse()?, resource: 0, state: 0, in_progress: 1 })?;
    /// let report = fold.finish("4s".parse()?)?;
    /// let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.changeover_share(&report), Some(0.25));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn changeover_share(&self, report: &KpiReport) -> Option<f64> {
        let planned = u128::from(self.planned_nanos(report));
        ratio(u128::from(self.changeover_nanos()), planned)
    }
}

#[cfg(test)]
mod tests {
    use taktsim_units::SimTime;

    use super::OeeFactors;
    use crate::{Creation, Fact, Ideal, KpiFold, PlaceSpec, StateRoles};

    /// The factors of a place with the states busy, off and idle, over 100 s: busy for
    /// 40 s, off for 20 s, with an ideal time of 5 s, and what `facts` says.
    fn factors(outcomes: u16, capacity: u32, facts: &[Fact]) -> OeeFactors {
        let spec = PlaceSpec {
            roles: StateRoles {
                productive: Some(0),
                changeover: None,
                off: Some(1),
            },
            ideal: Some(Ideal {
                dimension: 0,
                default: 5_000_000_000,
                by_class: Vec::new(),
            }),
            decides: outcomes > 0,
            ..PlaceSpec::new(3, Creation::InSystem, outcomes)
        };
        let mut fold = KpiFold::new(&[spec], SimTime::START);
        for (time, state) in [("0s", 0), ("40s", 1), ("60s", 2)] {
            fold.push(Fact::State {
                time: time.parse().unwrap(),
                resource: 0,
                state,
                in_progress: 0,
            })
            .unwrap();
        }
        for fact in facts {
            fold.push(*fact).unwrap();
        }
        let report = fold.finish("100s".parse().unwrap()).unwrap();
        report.place(0).unwrap().oee(&report, capacity)
    }

    /// Four items that exist, each finished at the place.
    fn four_cycles() -> Vec<Fact> {
        let time = "70s".parse().unwrap();
        let made = (1..=4).map(|item| Fact::Created { time, item, by: 0 });
        let finished = (1..=4).map(|item| Fact::Finished {
            time,
            item,
            resource: 0,
        });
        made.chain(finished).collect()
    }

    #[test]
    fn the_factors_by_hand() {
        // 40 s busy of 80 s planned; 4 × 5 s ideal in 2 × 40 s; every cycle good.
        let of = factors(0, 2, &four_cycles());
        assert_eq!(of.availability, Some(0.5));
        assert_eq!(of.performance, Some(0.25));
        assert_eq!(of.quality, Some(1.0));
        assert_eq!(of.oee, Some(0.125));
    }

    #[test]
    fn a_place_that_decides_has_the_share_it_passes_as_its_quality() {
        let time = "80s".parse().unwrap();
        let outcomes = [0, 1, 0, 0].into_iter().zip(1..);
        let facts: Vec<Fact> = four_cycles()
            .into_iter()
            .chain(outcomes.map(|(outcome, item)| Fact::Outcome {
                time,
                item,
                resource: 0,
                outcome,
            }))
            .collect();
        let of = factors(2, 1, &facts);
        assert_eq!(of.quality, Some(0.75));
        assert_eq!(of.oee, Some(0.5 * 0.5 * 0.75));
    }

    #[test]
    fn a_place_that_ended_no_cycle_has_an_oee_of_zero_and_no_quality() {
        for outcomes in [0, 2] {
            let of = factors(outcomes, 1, &[]);
            assert_eq!((of.quality, of.oee), (None, Some(0.0)));
        }
    }
}
