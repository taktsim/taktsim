//! How far the readings of the data reach across the time compared (ADR-0051): the
//! measure of the compared time before the first reading, after the last, and between
//! two readings that follow each other. Pure arithmetic on whole nanoseconds, so every
//! comparison is exact.

/// The compared time, as disjoint closed spans in time order, and its measure up to
/// each span's end.
pub(crate) struct Compared {
    spans: Vec<(i128, i128)>,
    /// `before[k]`: the measure of the spans before span `k`.
    before: Vec<i128>,
    total: i128,
}

impl Compared {
    /// The union of `spans`; a span whose end is not after its start holds no time.
    pub(crate) fn of(spans: impl IntoIterator<Item = (i128, i128)>) -> Self {
        let mut spans: Vec<(i128, i128)> = spans.into_iter().filter(|(a, b)| b > a).collect();
        spans.sort_unstable();
        let mut merged: Vec<(i128, i128)> = Vec::with_capacity(spans.len());
        for (a, b) in spans {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                Some(_) | None => merged.push((a, b)),
            }
        }
        let mut before = Vec::with_capacity(merged.len());
        let mut total = 0;
        for (a, b) in &merged {
            before.push(total);
            total += b - a;
        }
        Self {
            spans: merged,
            before,
            total,
        }
    }

    /// The whole measure, in nanoseconds.
    pub(crate) const fn total(&self) -> i128 {
        self.total
    }

    /// The measure of the compared time up to `t`.
    pub(crate) fn upto(&self, t: i128) -> i128 {
        let k = self.spans.partition_point(|&(a, _)| a <= t);
        let Some(k) = k.checked_sub(1) else {
            return 0;
        };
        let (a, b) = self.spans[k];
        self.before[k] + (t.min(b) - a)
    }

    /// The time that is in both.
    pub(crate) fn both(&self, other: &Self) -> Self {
        let mut spans = Vec::new();
        let (mut a, mut b) = (self.spans.iter().peekable(), other.spans.iter().peekable());
        while let (Some(&&one), Some(&&two)) = (a.peek(), b.peek()) {
            spans.push((one.0.max(two.0), one.1.min(two.1)));
            if one.1 <= two.1 {
                a.next();
            } else {
                b.next();
            }
        }
        Self::of(spans)
    }

    /// Whether the span from `lo` to `hi` has time in one of the spans, or, if it is one
    /// instant, lies in one or at its bound.
    pub(crate) fn meets(&self, (lo, hi): (i128, i128)) -> bool {
        let inside = |&(a, b): &(i128, i128)| lo < b && hi > a;
        let at = |&(a, b): &(i128, i128)| lo == hi && (a..=b).contains(&lo);
        self.spans.iter().any(|span| inside(span) || at(span))
    }

    /// The measure of the compared time between `lo` and `hi`.
    pub(crate) fn between(&self, lo: i128, hi: i128) -> i128 {
        (self.upto(hi) - self.upto(lo)).max(0)
    }
}

/// The compared time around the readings, in nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Edges {
    pub(crate) first: i128,
    pub(crate) last: i128,
    pub(crate) before_first: i128,
    pub(crate) after_last: i128,
    pub(crate) longest_between: i128,
}

impl Edges {
    /// The edges of `readings`, instants in time order, in `compared`; `None` without a
    /// reading.
    pub(crate) fn of(readings: &[i128], compared: &Compared) -> Option<Self> {
        let (&first, &last) = (readings.first()?, readings.last()?);
        let longest_between = readings
            .windows(2)
            .map(|w| compared.between(w[0], w[1]))
            .max()
            .unwrap_or(0);
        Some(Self {
            first,
            last,
            before_first: compared.upto(first),
            after_last: compared.total() - compared.upto(last),
            longest_between,
        })
    }

    /// Whether the readings fall short of the compared time: some of it lies before the
    /// first or after the last reading, longer than any time between two readings
    /// (ADR-0051 §2).
    pub(crate) const fn fall_short(&self) -> bool {
        self.before_first > self.longest_between || self.after_last > self.longest_between
    }

    /// Whether the file starts so late that a period it starts in is left out: more than
    /// twice the longest silence lies before the first reading (ADR-0052 §2, rule 1).
    pub(crate) const fn starts_late(&self) -> bool {
        self.before_first > 2 * self.longest_between
    }

    /// Whether the file stops so early that a period it stops in is left out: more than
    /// twice the longest silence lies after the last reading (ADR-0052 §2, rule 1).
    pub(crate) const fn stops_early(&self) -> bool {
        self.after_last > 2 * self.longest_between
    }

    /// Whether the window `(a, b)` reaches past the end of the readings that rule 1
    /// found short.
    pub(crate) const fn cuts(&self, (a, b): (i128, i128)) -> bool {
        (self.starts_late() && a < self.first) || (self.stops_early() && b > self.last)
    }
}

#[cfg(test)]
mod tests {
    use super::{Compared, Edges};
    use proptest::prelude::*;

    #[test]
    fn overlapping_spans_count_once() {
        let compared = Compared::of([(10, 20), (0, 5), (15, 30), (40, 40)]);
        assert_eq!(compared.total(), 25);
        assert_eq!(compared.upto(-1), 0);
        assert_eq!(compared.upto(3), 3);
        assert_eq!(compared.upto(7), 5);
        assert_eq!(compared.upto(12), 7);
        assert_eq!(compared.upto(100), 25);
        assert_eq!(compared.between(3, 12), 4);
        assert_eq!(compared.between(12, 3), 0);
    }

    #[test]
    fn the_time_in_both_is_measured_once() {
        let one = Compared::of([(0, 10), (20, 30), (40, 50)]);
        let two = Compared::of([(5, 25), (29, 41)]);
        let both = one.both(&two);
        // 5 to 10, 20 to 25, 29 to 30 and 40 to 41.
        assert_eq!(both.total(), 12);
        assert_eq!(both.between(0, 28), 10);
        assert_eq!(two.both(&one).total(), 12);
        assert_eq!(one.both(&Compared::of([])).total(), 0);
    }

    #[test]
    fn time_outside_the_compared_spans_is_not_counted() {
        // Two shifts of 8 h with a night between: a reading at the end of the first
        // and one at the start of the second are a moment apart in compared time.
        let h = 3_600;
        let compared = Compared::of([(6 * h, 14 * h), (30 * h, 38 * h)]);
        let edges = Edges::of(&[6 * h, 14 * h, 30 * h, 38 * h], &compared).unwrap();
        assert_eq!(edges.longest_between, 8 * h);
        assert_eq!((edges.before_first, edges.after_last), (0, 0));
        assert!(!edges.fall_short());
    }

    #[test]
    fn one_reading_falls_short_of_any_time_around_it() {
        let compared = Compared::of([(0, 100)]);
        let edges = Edges::of(&[0], &compared).unwrap();
        assert_eq!(edges.longest_between, 0);
        assert_eq!(edges.after_last, 100);
        assert!(edges.fall_short());
        // A reading at each end: nothing lies beyond them.
        assert!(!Edges::of(&[0, 100], &compared).unwrap().fall_short());
        assert!(Edges::of(&[], &compared).is_none());
    }

    #[test]
    fn an_edge_as_long_as_the_longest_silence_does_not_fall_short() {
        let compared = Compared::of([(0, 100)]);
        // Readings at 0, 40, 70: silences 40 and 30; after the last, 30.
        assert!(!Edges::of(&[0, 40, 70], &compared).unwrap().fall_short());
        // At 0, 30, 60: silences 30 and 30; after the last, 40.
        assert!(Edges::of(&[0, 30, 60], &compared).unwrap().fall_short());
        // At 40, 70, 100: 40 before the first, longer than 30.
        assert!(Edges::of(&[40, 70, 100], &compared).unwrap().fall_short());
    }

    #[test]
    fn a_window_is_cut_only_past_an_edge_twice_the_longest_silence() {
        let compared = Compared::of([(0, 100), (200, 300)]);
        // Silences of 10 and 90 + 10; 80 after the last: short of nothing.
        let edges = Edges::of(&[0, 10, 210, 220], &compared).unwrap();
        assert!(!edges.starts_late() && !edges.stops_early());
        assert!(!edges.cuts((200, 300)));
        // Silences of 20 at most, but 41 after the last: the second window is cut.
        let readings: Vec<i128> = (0..=100)
            .step_by(20)
            .chain((200..=259).step_by(20))
            .collect();
        let edges = Edges::of(&readings, &compared).unwrap();
        assert_eq!((edges.longest_between, edges.after_last), (20, 60));
        assert!(edges.stops_early() && !edges.starts_late());
        assert!(edges.cuts((200, 300)) && !edges.cuts((0, 100)));
        // Exactly twice is not more than twice.
        let edges = Edges::of(&[0, 20, 40, 60], &Compared::of([(0, 100)])).unwrap();
        assert!(edges.fall_short() && !edges.stops_early());
        assert!(!edges.cuts((0, 100)));
        // Before the first reading.
        let edges = Edges::of(&[70, 90, 100], &Compared::of([(0, 100)])).unwrap();
        assert!(edges.starts_late() && edges.cuts((0, 100)));
    }

    /// The compared time as a set of whole instants `t` with `a <= t < b` for a span:
    /// counting them is the measure, independently of [`Compared`].
    fn count(spans: &[(i128, i128)], lo: i128, hi: i128) -> i128 {
        let n = (lo..hi)
            .filter(|t| spans.iter().any(|&(a, b)| a <= *t && *t < b))
            .count();
        i128::try_from(n).unwrap()
    }

    proptest! {
        /// The statement is absent exactly when the readings reach across the compared
        /// time: no stretch of it before the first or after the last reading is longer
        /// than every stretch between two readings, counted instant by instant.
        #[test]
        fn falls_short_exactly_when_an_edge_is_the_longest_silence(
            spans in prop::collection::vec((0_i128..200, 0_i128..60), 1..5),
            mut readings in prop::collection::vec(-20_i128..280, 1..12),
        ) {
            let spans: Vec<(i128, i128)> = spans.into_iter().map(|(a, len)| (a, a + len)).collect();
            readings.sort_unstable();
            let compared = Compared::of(spans.clone());
            let edges = Edges::of(&readings, &compared).unwrap();
            let (lo, hi) = (-50, 350);
            let first = readings[0];
            let last = *readings.last().unwrap();
            let before = count(&spans, lo, first);
            let after = count(&spans, last, hi);
            let between = readings.windows(2).map(|w| count(&spans, w[0], w[1])).max().unwrap_or(0);
            prop_assert_eq!(edges.before_first, before);
            prop_assert_eq!(edges.after_last, after);
            prop_assert_eq!(edges.longest_between, between);
            prop_assert_eq!(compared.total(), count(&spans, lo, hi));
            prop_assert_eq!(edges.fall_short(), before > between || after > between);
            // Readings at the compared time's two ends always reach across it.
            if let (Some(start), Some(end)) = (
                spans.iter().filter(|(a, b)| b > a).map(|s| s.0).min(),
                spans.iter().filter(|(a, b)| b > a).map(|s| s.1).max(),
            ) {
                let mut reaching = readings.clone();
                reaching.push(start);
                reaching.push(end);
                reaching.sort_unstable();
                let edges = Edges::of(&reaching, &compared).unwrap();
                prop_assert_eq!((edges.before_first, edges.after_last), (0, 0));
                prop_assert!(!edges.fall_short());
            }
        }
    }
}
