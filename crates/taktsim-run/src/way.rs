//! How far a station is on its way from one unit that is ready to the next, for the parts
//! that move in the shapes of a page (ADR-0066 §4).

use std::collections::{BTreeMap, BTreeSet};

/// How far a way is in whole numbers.
const WHOLE: f64 = 1e9;

/// The way of one station. All its cycles go on together while it works, so what it has
/// worked, in nanoseconds, is its clock, and the cycle with the least work left is over
/// first. When one begins that will be over sooner, the rest of the way is gone faster, but
/// none is gone back.
#[derive(Debug, Clone, Default)]
struct Way {
    /// When each cycle will be over, and its unit.
    goals: BTreeSet<(u64, u64)>,
    /// How far it was at `at`, from 0 to 1.
    far: f64,
    at: u64,
    /// How long all of it was to take when it began.
    lasts: u64,
}

impl Way {
    #[allow(clippy::cast_precision_loss)] // It is only drawn.
    fn far(&self, clock: u64) -> f64 {
        let Some((goal, _)) = self.goals.first() else {
            return 0.0;
        };
        let [gone, left] = [clock, *goal].map(|to| to.saturating_sub(self.at));
        if gone >= left {
            return 1.0;
        }
        self.far + (1.0 - self.far) * (gone as f64 / left as f64)
    }

    fn start(&mut self, clock: u64, goal: u64, unit: u64) {
        self.far = self.far(clock);
        self.at = clock;
        self.goals.insert((goal, unit));
        if self.far <= 0.0 {
            self.begin(clock);
        }
    }

    fn begin(&mut self, clock: u64) {
        self.far = 0.0;
        self.at = clock;
        let first = self.goals.first();
        self.lasts = first.map_or(0, |(goal, _)| goal.saturating_sub(clock));
    }
}

/// The ways of all stations.
#[derive(Debug, Default)]
pub(crate) struct Ways {
    stations: Vec<Way>,
    /// Per unit in work the station, and when its cycle will be over.
    units: BTreeMap<u64, (usize, u64)>,
}

impl Ways {
    pub(crate) fn new(stations: usize) -> Self {
        Self {
            stations: vec![Way::default(); stations],
            units: BTreeMap::new(),
        }
    }

    /// `unit` begins a cycle that takes `work`, when its station has worked `clock`.
    pub(crate) fn start(&mut self, station: usize, unit: u64, clock: u64, work: u64) {
        let goal = clock.saturating_add(work);
        if let Some(way) = self.stations.get_mut(station) {
            way.start(clock, goal, unit);
            self.units.insert(unit, (station, goal));
        }
    }

    /// The station that works on `unit`.
    pub(crate) fn station_of(&self, unit: u64) -> Option<usize> {
        self.units.get(&unit).map(|(station, _)| *station)
    }

    /// The cycle of `unit` is over, when its station has worked `clock`.
    pub(crate) fn finish(&mut self, unit: u64, clock: u64) {
        if let Some((station, goal)) = self.units.remove(&unit)
            && let Some(way) = self.stations.get_mut(station)
        {
            way.goals.remove(&(goal, unit));
            way.begin(clock);
        }
    }

    /// How far `station` is, in billionths, and how long all of the way was to take when it
    /// began, in nanoseconds of work; 0 and 0 with nothing in work.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // From 0 to 1e9.
    pub(crate) fn at(&self, station: usize, clock: u64) -> [u64; 2] {
        self.stations.get(station).map_or([0, 0], |way| {
            [(way.far(clock) * WHOLE).round() as u64, way.lasts]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Ways;

    fn far(ways: &Ways, clock: u64) -> u64 {
        ways.at(0, clock)[0] / 1_000_000
    }

    #[test]
    fn a_way_goes_from_one_unit_that_is_ready_to_the_next() {
        let mut ways = Ways::new(1);
        assert_eq!(ways.at(0, 5), [0, 0]);
        ways.start(0, 1, 100, 20);
        assert_eq!((ways.at(0, 100), far(&ways, 105)), ([0, 20], 250));
        ways.start(0, 2, 110, 20);
        assert_eq!(far(&ways, 110), 500);
        assert_eq!((far(&ways, 119), far(&ways, 120)), (950, 1000));
        ways.finish(1, 120);
        // The second is half done, but from here it is a whole way to its end.
        assert_eq!((ways.at(0, 120), far(&ways, 125)), ([0, 10], 500));
        ways.finish(2, 130);
        assert_eq!(ways.at(0, 140), [0, 0]);
        // Nothing goes on with a unit that is not in work.
        ways.finish(2, 150);
        assert_eq!(ways.station_of(2), None);
    }

    #[test]
    fn a_unit_that_overtakes_makes_the_rest_of_the_way_faster() {
        let mut ways = Ways::new(1);
        ways.start(0, 1, 0, 100);
        ways.start(0, 2, 50, 10);
        assert_eq!(far(&ways, 50), 500);
        assert_eq!(far(&ways, 55), 750);
        assert_eq!(far(&ways, 60), 1000);
        // How long it was to take is what was known when it began.
        assert_eq!(ways.at(0, 60)[1], 100);
        ways.finish(2, 60);
        assert_eq!(ways.at(0, 60), [0, 40]);
    }
}
