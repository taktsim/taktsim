//! What became of groups of items, such as the units of an order (ADR-0056 §3, §4): how
//! many were released, how many are left, and when the last one left.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_units::SimTime;

use crate::{Fact, StatsError};

/// What became of one group.
///
/// ```
/// use taktsim_stats::GroupKpis;
///
/// let none = GroupKpis::default();
/// assert_eq!((none.released, none.last_left), (0, None));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupKpis {
    /// Items released for it.
    pub released: u64,
    /// Items of it still there: released, or made from what was.
    pub inside: u64,
    /// Items of it that were delivered.
    pub delivered: u64,
    /// Items of it that were removed another way, such as scrap.
    pub removed: u64,
    /// When the last one so far was delivered or removed.
    pub last_left: Option<SimTime>,
}

impl GroupKpis {
    /// When a group of `items` items was complete: all of them released, none left, and
    /// at least one delivered (ADR-0056 §4). `None` if it is not.
    ///
    /// ```
    /// use taktsim_stats::GroupKpis;
    ///
    /// let at = Some("3h".parse()?);
    /// let two = GroupKpis { released: 2, delivered: 1, removed: 1, last_left: at, ..GroupKpis::default() };
    /// assert_eq!(two.complete_at(2), at);
    /// assert_eq!(two.complete_at(3), None);
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub const fn complete_at(&self, items: u64) -> Option<SimTime> {
        if self.released >= items && self.inside == 0 && self.delivered > 0 {
            self.last_left
        } else {
            None
        }
    }
}

/// One pass over the facts of a run for its groups. An item made from others belongs to
/// the groups of all of them.
///
/// ```
/// use taktsim_stats::{Fact, GroupFold};
///
/// let mut fold = GroupFold::new(1);
/// let (start, end) = ("1h".parse()?, "2h".parse()?);
/// fold.push(&Fact::Created { time: start, item: 7, by: 0 });
/// fold.join(7, 0)?;
/// fold.push(&Fact::Delivered { time: end, item: 7, by: 1 });
/// assert_eq!(fold.finish()[0].complete_at(1), Some(end));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct GroupFold {
    groups: Vec<GroupKpis>,
    /// The groups of each item alive that is of any.
    of: BTreeMap<u64, BTreeSet<u32>>,
    /// The last item each place created, and when: what it consumes at that instant
    /// goes into it.
    made: BTreeMap<u32, (u64, SimTime)>,
    /// Items of any group that were removed, each counted once.
    removed: u64,
}

impl GroupFold {
    /// A fold of `count` groups, numbered from 0.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::GroupFold::new(3).finish().len(), 3);
    /// ```
    #[must_use]
    pub fn new(count: usize) -> Self {
        Self {
            groups: vec![GroupKpis::default(); count],
            of: BTreeMap::new(),
            made: BTreeMap::new(),
            removed: 0,
        }
    }

    /// `item`, just created, is released for `group`.
    ///
    /// # Errors
    ///
    /// [`StatsError::UnknownGroup`] for a group beyond the count.
    ///
    /// ```
    /// let mut fold = taktsim_stats::GroupFold::new(1);
    /// assert!(fold.join(0, 0).is_ok());
    /// assert!(fold.join(1, 1).is_err());
    /// ```
    pub fn join(&mut self, item: u64, group: u32) -> Result<(), StatsError> {
        let groups = self.groups.len();
        let Some(kpis) = self.groups.get_mut(group as usize) else {
            return Err(StatsError::UnknownGroup {
                item,
                group,
                groups,
            });
        };
        kpis.released += 1;
        self.enter(item, &BTreeSet::from([group]));
        Ok(())
    }

    /// `item` is of `groups` too.
    fn enter(&mut self, item: u64, groups: &BTreeSet<u32>) {
        if groups.is_empty() {
            return;
        }
        let known = self.of.entry(item).or_default();
        for group in groups {
            if known.insert(*group)
                && let Some(kpis) = self.groups.get_mut(*group as usize)
            {
                kpis.inside += 1;
            }
        }
    }

    /// `item` is gone: `count` says what became of it, to each of its groups.
    fn leave(&mut self, item: u64, mut count: impl FnMut(&mut GroupKpis)) {
        for group in self.of.remove(&item).unwrap_or_default() {
            if let Some(kpis) = self.groups.get_mut(group as usize) {
                kpis.inside = kpis.inside.saturating_sub(1);
                count(kpis);
            }
        }
    }

    /// Reads one fact. Facts that say nothing about groups are ignored.
    ///
    /// ```
    /// use taktsim_stats::{Fact, GroupFold};
    ///
    /// let mut fold = GroupFold::new(1);
    /// fold.push(&Fact::Class { item: 0, dimension: 0, class: 0 });
    /// assert_eq!(fold.finish()[0].inside, 0);
    /// ```
    pub fn push(&mut self, fact: &Fact) {
        match *fact {
            Fact::Created { time, item, by } => {
                self.made.insert(by, (item, time));
            }
            Fact::Assembled { item, main, .. } => {
                let groups = self.of.get(&main).cloned().unwrap_or_default();
                self.enter(item, &groups);
            }
            // Into what its consumer has just made, before it is gone itself, so that no
            // group seems finished in between.
            Fact::Consumed { time, item, by } => {
                if let Some((into, at)) = self.made.get(&by).copied()
                    && at == time
                {
                    let groups = self.of.get(&item).cloned().unwrap_or_default();
                    self.enter(into, &groups);
                }
                self.leave(item, |_| {});
            }
            Fact::Delivered { time, item, .. } => self.leave(item, |kpis| {
                kpis.delivered += 1;
                kpis.last_left = Some(time);
            }),
            Fact::Removed { time, item, .. } => {
                self.removed += u64::from(self.of.contains_key(&item));
                self.leave(item, |kpis| {
                    kpis.removed += 1;
                    kpis.last_left = Some(time);
                });
            }
            Fact::Moved { .. }
            | Fact::State { .. }
            | Fact::Outcome { .. }
            | Fact::Finished { .. }
            | Fact::Change { .. }
            | Fact::HeldUp { .. }
            | Fact::Class { .. } => {}
        }
    }

    /// Items of any group that were removed so far: one of two groups counts once here,
    /// and for each in [`GroupKpis::removed`].
    ///
    /// ```
    /// assert_eq!(taktsim_stats::GroupFold::new(1).removed(), 0);
    /// ```
    #[must_use]
    pub const fn removed(&self) -> u64 {
        self.removed
    }

    /// What became of each group, by its number.
    ///
    /// ```
    /// assert!(taktsim_stats::GroupFold::new(0).finish().is_empty());
    /// ```
    #[must_use]
    pub fn finish(self) -> Vec<GroupKpis> {
        self.groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SimTime {
        SimTime::from_nanos(seconds * 1_000_000_000)
    }

    fn created(time: u64, item: u64, by: u32) -> Fact {
        let time = at(time);
        Fact::Created { time, item, by }
    }

    fn consumed(time: u64, item: u64, by: u32) -> Fact {
        let time = at(time);
        Fact::Consumed { time, item, by }
    }

    fn assembled(time: u64, item: u64, main: u64) -> Fact {
        Fact::Assembled {
            time: at(time),
            item,
            main,
            dimension: 0,
            class: 0,
        }
    }

    fn delivered(time: u64, item: u64) -> Fact {
        Fact::Delivered {
            time: at(time),
            item,
            by: 9,
        }
    }

    /// Items of a group each, created at 0 by place 0.
    fn with(groups: &[u32]) -> GroupFold {
        let mut fold = GroupFold::new(2);
        for (item, group) in (0..).zip(groups) {
            fold.push(&created(0, item, 0));
            fold.join(item, *group).unwrap();
        }
        fold
    }

    #[test]
    fn a_unit_belongs_to_the_groups_of_all_its_parts() {
        let mut fold = with(&[0, 1]);
        // Place 3 makes 10 of item 0, the main part, and item 1; 5 is of no group.
        fold.push(&created(4, 5, 1));
        fold.push(&created(5, 10, 3));
        fold.push(&assembled(5, 10, 0));
        for part in [0, 1, 5] {
            fold.push(&consumed(5, part, 3));
        }
        assert_eq!(fold.groups[0].inside, 1);
        assert_eq!(fold.groups[1].inside, 1);
        fold.push(&delivered(8, 10));
        let groups = fold.finish();
        assert_eq!(groups[0].complete_at(1), Some(at(8)));
        assert_eq!(groups[1].complete_at(1), Some(at(8)));
    }

    #[test]
    fn pieces_belong_to_the_groups_of_what_they_were() {
        let mut fold = with(&[0]);
        for piece in [10, 11] {
            fold.push(&created(5, piece, 3));
        }
        for piece in [10, 11] {
            fold.push(&assembled(5, piece, 0));
        }
        fold.push(&consumed(5, 0, 3));
        fold.push(&delivered(6, 10));
        assert_eq!(fold.groups[0].complete_at(1), None, "one piece is left");
        fold.push(&delivered(9, 11));
        let group = fold.finish()[0];
        assert_eq!((group.delivered, group.complete_at(1)), (2, Some(at(9))));
    }

    #[test]
    fn a_group_with_scrap_completes_short_and_one_all_scrapped_never() {
        let removed = |time, item| Fact::Removed {
            time: at(time),
            item,
            by: 4,
        };
        let mut fold = with(&[0, 0, 1]);
        fold.push(&delivered(1, 0));
        fold.push(&removed(2, 1));
        fold.push(&removed(3, 2));
        assert_eq!(fold.removed(), 2);
        let groups = fold.finish();
        assert_eq!(groups[0].complete_at(2), Some(at(2)), "when the last left");
        assert_eq!((groups[0].delivered, groups[0].removed), (1, 1));
        assert_eq!(groups[1].complete_at(1), None);
    }

    #[test]
    fn a_scrapped_unit_of_two_groups_counts_for_each_and_once_in_all() {
        let mut fold = with(&[0, 1]);
        fold.push(&created(5, 10, 3));
        fold.push(&assembled(5, 10, 0));
        fold.push(&consumed(5, 0, 3));
        fold.push(&consumed(5, 1, 3));
        fold.push(&Fact::Removed {
            time: at(6),
            item: 10,
            by: 3,
        });
        assert_eq!(fold.removed(), 1);
        assert!(fold.finish().iter().all(|group| group.removed == 1));
    }

    #[test]
    fn what_a_place_consumes_later_does_not_go_into_what_it_made_before() {
        let mut fold = with(&[0]);
        fold.push(&created(1, 10, 3));
        fold.push(&consumed(2, 0, 3));
        assert_eq!(fold.finish()[0].inside, 0);
    }
}
