//! A whole-number level averaged over consecutive intervals of one length from time
//! zero: the series that MSER-5 reads for a steady-state experiment (ADR-0026 §3).
//!
//! The integral of each interval is exact, in integer item-nanoseconds in a `u128`, as
//! in the KPI fold; only reading a mean turns it into an `f64`, with one IEEE division.
//! So the series has the same bits on every target.

use taktsim_units::{SimDuration, SimTime};

use crate::StatsError;

/// The time-weighted mean of a level over each complete interval
/// `[i·interval, (i+1)·interval)` from time zero, before the end of a run. An interval
/// cut by the end is not in it.
///
/// ```
/// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
/// use taktsim_units::SimTime;
///
/// // A creator that releases at once, and a sink: one item in the system from 15 s to 35 s.
/// let places = [
///     PlaceSpec { states: 0, creation: Creation::InSystem, outcomes: 0 },
///     PlaceSpec { states: 0, creation: Creation::Never, outcomes: 0 },
/// ];
/// let mut fold = KpiFold::new(&places, SimTime::START).sample_wip("10s".parse()?)?;
/// fold.push(Fact::Created { time: "15s".parse()?, item: 1, by: 0 })?;
/// fold.push(Fact::Moved { time: "20s".parse()?, item: 1, from: 0, to: 1 })?;
/// fold.push(Fact::Delivered { time: "35s".parse()?, item: 1, by: 1 })?;
/// let report = fold.finish("45s".parse()?)?;
/// let series = report.wip_series().ok_or("sampled")?;
/// // [0, 10) empty, [10, 20) half, [20, 30) full, [30, 40) half; [40, 45) is cut.
/// assert_eq!(series.means(), [0.0, 0.5, 1.0, 0.5]);
/// assert_eq!(series.interval().to_string(), "10s");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelSeries {
    interval: u64,
    integrals: Vec<u128>,
}

impl LevelSeries {
    /// The length of each interval.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1min".parse()?)?.finish("1h".parse()?)?;
    /// assert_eq!(report.wip_series().map(|s| s.interval().to_string()), Some("1min".to_owned()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn interval(&self) -> SimDuration {
        SimDuration::from_nanos(self.interval)
    }

    /// The number of complete intervals.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1min".parse()?)?.finish("90s".parse()?)?;
    /// assert_eq!(report.wip_series().map(|s| s.len()), Some(1));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.integrals.len()
    }

    /// Whether no interval is complete.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1min".parse()?)?.finish("30s".parse()?)?;
    /// assert_eq!(report.wip_series().map(|s| s.is_empty()), Some(true));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.integrals.is_empty()
    }

    /// The exact integral of each interval, in item-nanoseconds.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1s".parse()?)?.finish("2s".parse()?)?;
    /// assert_eq!(report.wip_series().map(|s| s.integrals().to_vec()), Some(vec![0, 0]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn integrals(&self) -> &[u128] {
        &self.integrals
    }

    /// The mean level of each interval: its integral divided by its length.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1s".parse()?)?.finish("3s".parse()?)?;
    /// assert_eq!(report.wip_series().map(|s| s.means()), Some(vec![0.0; 3]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn means(&self) -> Vec<f64> {
        let length = crate::kpi::to_f64(u128::from(self.interval));
        self.integrals
            .iter()
            .map(|&integral| crate::kpi::to_f64(integral) / length)
            .collect()
    }

    /// The start of the interval at `index`, where an observation of it is placed in
    /// time: `index · interval`. `None` past the largest time.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1min".parse()?)?.finish("1h".parse()?)?;
    /// let series = report.wip_series().ok_or("sampled")?;
    /// assert_eq!(series.start_of(20).map(|t| t.to_string()), Some("20min".to_owned()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn start_of(&self, index: usize) -> Option<SimTime> {
        u64::try_from(index)
            .ok()
            .and_then(|i| i.checked_mul(self.interval))
            .map(SimTime::from_nanos)
    }
}

/// Builds a [`LevelSeries`] from the changes of a level, in time order.
#[derive(Debug, Clone)]
pub(crate) struct SeriesBuilder {
    interval: u64,
    value: u64,
    since: u64,
    current: u128,
    integrals: Vec<u128>,
}

impl SeriesBuilder {
    /// A series of intervals of `interval`, from a level of zero at time zero.
    pub(crate) fn new(interval: SimDuration) -> Result<Self, StatsError> {
        let interval = interval.as_nanos();
        if interval == 0 {
            return Err(StatsError::Zero {
                parameter: "the interval of a level series, in nanoseconds",
                example: "60000000000",
            });
        }
        Ok(Self {
            interval,
            value: 0,
            since: 0,
            current: 0,
            integrals: Vec::new(),
        })
    }

    /// Integrates the current value up to `to`, closing every interval that ends by
    /// then. Times never go back: the fold checks that before.
    fn advance(&mut self, to: u64) {
        let to = u128::from(to);
        loop {
            let count = u128::try_from(self.integrals.len()).unwrap_or(u128::MAX);
            let boundary = count.saturating_add(1) * u128::from(self.interval);
            if to < boundary {
                break;
            }
            let span = boundary - u128::from(self.since);
            self.current += u128::from(self.value) * span;
            self.integrals.push(self.current);
            self.current = 0;
            // A boundary at or below `to` fits in a `u64`.
            self.since = u64::try_from(boundary).unwrap_or(u64::MAX);
        }
        let since = u128::from(self.since);
        if to > since {
            self.current += u128::from(self.value) * (to - since);
            self.since = u64::try_from(to).unwrap_or(u64::MAX);
        }
    }

    /// The level is `value` from `time` on.
    pub(crate) fn set(&mut self, time: SimTime, value: u64) {
        self.advance(time.as_nanos());
        self.value = value;
    }

    /// The series of the intervals complete by `end`.
    pub(crate) fn finish(mut self, end: SimTime) -> LevelSeries {
        self.advance(end.as_nanos());
        LevelSeries {
            interval: self.interval,
            integrals: self.integrals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(nanos: u64) -> SimTime {
        SimTime::from_nanos(nanos)
    }

    #[test]
    fn a_zero_interval_is_refused() {
        assert!(matches!(
            SeriesBuilder::new(SimDuration::ZERO),
            Err(StatsError::Zero { .. })
        ));
    }

    #[test]
    fn changes_at_a_boundary_and_inside_one() {
        // Interval 10: level 3 on [0, 10), 1 on [10, 14), 5 on [14, 30), 0 after.
        let mut builder = SeriesBuilder::new(SimDuration::from_nanos(10)).unwrap();
        builder.set(t(0), 3);
        builder.set(t(10), 1);
        builder.set(t(14), 5);
        builder.set(t(30), 0);
        let series = builder.finish(t(45));
        // [0,10): 30; [10,20): 4 + 30 = 34; [20,30): 50; [30,40): 0; [40,45) cut.
        assert_eq!(series.integrals(), [30, 34, 50, 0]);
        assert_eq!(series.means(), [3.0, 3.4, 5.0, 0.0]);
    }

    #[test]
    fn a_long_constant_stretch_fills_every_interval() {
        let mut builder = SeriesBuilder::new(SimDuration::from_nanos(4)).unwrap();
        builder.set(t(2), 7);
        let series = builder.finish(t(20));
        // [0,4): 7 · 2; then 7 · 4 in each of four more.
        assert_eq!(series.integrals(), [14, 28, 28, 28, 28]);
    }

    #[test]
    fn a_blip_of_no_length_changes_nothing() {
        let mut flat = SeriesBuilder::new(SimDuration::from_nanos(5)).unwrap();
        flat.set(t(1), 2);
        let mut blip = flat.clone();
        blip.set(t(3), 9);
        blip.set(t(3), 2);
        assert_eq!(flat.finish(t(10)), blip.finish(t(10)));
    }

    #[test]
    fn start_of_overflows_to_none() {
        let series = SeriesBuilder::new(SimDuration::from_nanos(u64::MAX))
            .unwrap()
            .finish(t(0));
        assert!(series.is_empty());
        assert_eq!(series.start_of(1), Some(t(u64::MAX)));
        assert_eq!(series.start_of(2), None);
    }
}
