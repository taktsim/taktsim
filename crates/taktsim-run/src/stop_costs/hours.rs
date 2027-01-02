//! The working time of a run (ADR-0077 §4): the planned hours of a day, and those of each
//! station.

use taktsim_components::{WorkingTime, stations, working_times};
use taktsim_model::Document;

/// A stretch of simulation time, in nanoseconds.
pub(super) type Span = (u64, u64);

/// When each station and each group of people works.
pub(super) struct Hours {
    times: Vec<WorkingTime>,
    /// The stretches in which any station works, apart from each other and in order.
    any: Vec<Span>,
    stations: Vec<String>,
}

/// The time of `spans` in `window`.
fn within(spans: &[Span], window: Span) -> u64 {
    let part = |&(from, to): &Span| to.min(window.1).saturating_sub(from.max(window.0));
    spans.iter().map(part).sum()
}

impl Hours {
    pub(super) fn of(document: &Document) -> Self {
        let times = working_times(document);
        let stations: Vec<String> = stations(document)
            .iter()
            .map(|station| station.id().to_owned())
            .collect();
        let of_stations = times.iter().filter(|time| stations.contains(&time.id));
        let mut all: Vec<Span> = of_stations.flat_map(|time| time.spans.clone()).collect();
        all.sort_unstable();
        let mut any: Vec<Span> = Vec::new();
        for (from, to) in all {
            match any.last_mut() {
                Some(last) if from <= last.1 => last.1 = last.1.max(to),
                Some(_) | None => any.push((from, to)),
            }
        }
        Self {
            times,
            any,
            stations,
        }
    }

    /// The time of `window` in which any station works.
    pub(super) fn planned(&self, window: Span) -> u64 {
        within(&self.any, window)
    }

    fn of_one(&self, id: &str) -> Option<&WorkingTime> {
        self.times.iter().find(|time| time.id == id)
    }

    /// The end of a stop at `station` from `from`, which takes `lasts` of its working time.
    pub(super) fn end(&self, station: &str, from: u64, lasts: u64) -> u64 {
        let mut left = lasts;
        for &(begin, end) in self.of_one(station).map_or(&[][..], |time| &time.spans) {
            let begin = begin.max(from);
            let here = end.saturating_sub(begin);
            if here >= left {
                return begin + left;
            }
            left -= here;
        }
        // Past the end of the run, in which the rest does not matter.
        self.of_one(station)
            .and_then(|time| time.spans.last())
            .map_or(from, |last| last.1.max(from))
            .saturating_add(left)
    }

    /// Whether `id` works without a break through `window`, with nobody missing.
    pub(super) fn is_there(&self, id: &str, window: Span) -> bool {
        self.of_one(id).is_some_and(|time| {
            let mut spans = time.spans.iter();
            !time.people_missing && spans.any(|&(from, to)| from <= window.0 && window.1 <= to)
        })
    }

    /// The stations whose share of the planned time of `day` is not that of the days
    /// `usual`, each with both shares (ADR-0077 §4): less or more by over a hundredth.
    pub(super) fn uneven(&self, day: Span, usual: &[Span]) -> Vec<(&str, f64, f64)> {
        #[allow(clippy::cast_precision_loss)] // Nanoseconds of a run, for a share.
        let share = |part: u64, of: u64| (of > 0).then(|| part as f64 / of as f64);
        let all: u64 = usual.iter().map(|window| self.planned(*window)).sum();
        let mut found = Vec::new();
        for id in &self.stations {
            let spans = self.of_one(id).map_or(&[][..], |time| &time.spans);
            let here = share(within(spans, day), self.planned(day));
            let before: u64 = usual.iter().map(|window| within(spans, *window)).sum();
            if let (Some(here), Some(before)) = (here, share(before, all))
                && (here - before).abs() > 0.01
            {
                found.push((id.as_str(), here, before));
            }
        }
        found
    }
}
