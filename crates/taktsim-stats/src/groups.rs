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

/// A group that an item belongs to from now on, or no longer.
///
/// ```
/// use taktsim_stats::GroupChange;
///
/// const fn is_new(change: GroupChange) -> bool {
///     matches!(change, GroupChange::Joined { .. })
/// }
/// assert!(is_new(GroupChange::Joined { item: 3, group: 0 }));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupChange {
    /// `item` belongs to `group` too.
    Joined {
        /// The item.
        item: u64,
        /// The group.
        group: u32,
    },
    /// `item` is gone, and with it from `group`.
    Left {
        /// The item.
        item: u64,
        /// The group.
        group: u32,
    },
}

/// Which groups each item is of (ADR-0056 §3): the one it was released for, and an item
/// made from others the groups of all of them.
///
/// ```
/// use taktsim_stats::{Fact, GroupChange, ItemGroups};
///
/// let mut groups = ItemGroups::new();
/// let time = "1h".parse()?;
/// // Item 7 is of group 0. Place 1 makes item 8 and consumes item 7 into it.
/// groups.join(7, 0, |_| {});
/// groups.push(&Fact::Created { time, item: 8, by: 1 }, |_| {});
/// let mut changes = Vec::new();
/// groups.push(&Fact::Consumed { time, item: 7, by: 1 }, |change| changes.push(change));
/// let joined = GroupChange::Joined { item: 8, group: 0 };
/// assert_eq!(changes, [joined, GroupChange::Left { item: 7, group: 0 }]);
/// assert!(groups.is_of_any(8) && !groups.is_of_any(7));
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct ItemGroups {
    /// The groups of each item alive that is of any.
    of: BTreeMap<u64, BTreeSet<u32>>,
    /// The last item each place created, and when: what it consumes at that instant
    /// goes into it.
    made: BTreeMap<u32, (u64, SimTime)>,
}

impl ItemGroups {
    /// No item, so none of any group.
    ///
    /// ```
    /// assert!(!taktsim_stats::ItemGroups::new().is_of_any(0));
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            of: BTreeMap::new(),
            made: BTreeMap::new(),
        }
    }

    /// Whether `item` is of any group.
    ///
    /// ```
    /// let mut groups = taktsim_stats::ItemGroups::new();
    /// groups.join(4, 1, |_| {});
    /// assert!(groups.is_of_any(4));
    /// ```
    #[must_use]
    pub fn is_of_any(&self, item: u64) -> bool {
        self.of.contains_key(&item)
    }

    /// `item`, just created, is released for `group`. `changed` hears it if it is new.
    ///
    /// ```
    /// let mut groups = taktsim_stats::ItemGroups::new();
    /// let mut changes = 0;
    /// groups.join(4, 1, |_| changes += 1);
    /// groups.join(4, 1, |_| changes += 1);
    /// assert_eq!(changes, 1);
    /// ```
    pub fn join(&mut self, item: u64, group: u32, mut changed: impl FnMut(GroupChange)) {
        self.enter(item, &BTreeSet::from([group]), &mut changed);
    }

    /// `item` is of `groups` too.
    fn enter(&mut self, item: u64, groups: &BTreeSet<u32>, changed: &mut impl FnMut(GroupChange)) {
        if groups.is_empty() {
            return;
        }
        let known = self.of.entry(item).or_default();
        for group in groups {
            if known.insert(*group) {
                let group = *group;
                changed(GroupChange::Joined { item, group });
            }
        }
    }

    /// What is made from `from` is of its groups.
    fn pass_on(&mut self, from: u64, into: u64, changed: &mut impl FnMut(GroupChange)) {
        let groups = self.of.get(&from).cloned().unwrap_or_default();
        self.enter(into, &groups, changed);
    }

    /// `item` is gone.
    fn leave(&mut self, item: u64, changed: &mut impl FnMut(GroupChange)) {
        for group in self.of.remove(&item).unwrap_or_default() {
            changed(GroupChange::Left { item, group });
        }
    }

    /// Reads one fact, and tells `changed` what it changes, in order. Facts that say
    /// nothing about groups are ignored.
    ///
    /// ```
    /// use taktsim_stats::{Fact, ItemGroups};
    ///
    /// let mut groups = ItemGroups::new();
    /// groups.join(4, 1, |_| {});
    /// groups.push(&Fact::Delivered { time: "1h".parse()?, item: 4, by: 2 }, |_| {});
    /// assert!(!groups.is_of_any(4));
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    pub fn push(&mut self, fact: &Fact, mut changed: impl FnMut(GroupChange)) {
        match *fact {
            Fact::Created { time, item, by } => {
                self.made.insert(by, (item, time));
            }
            Fact::Assembled { item, main, .. } => self.pass_on(main, item, &mut changed),
            // Into what its consumer has just made, before it is gone itself, so that no
            // group seems finished in between.
            Fact::Consumed { time, item, by } => {
                if let Some((into, at)) = self.made.get(&by).copied()
                    && at == time
                {
                    self.pass_on(item, into, &mut changed);
                }
                self.leave(item, &mut changed);
            }
            Fact::Delivered { item, .. } | Fact::Removed { item, .. } => {
                self.leave(item, &mut changed);
            }
            Fact::Moved { .. }
            | Fact::AtStart { .. }
            | Fact::State { .. }
            | Fact::Outcome { .. }
            | Fact::Finished { .. }
            | Fact::Change { .. }
            | Fact::HeldUp { .. }
            | Fact::Stop { .. }
            | Fact::Person { .. }
            | Fact::Class { .. } => {}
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
    items: ItemGroups,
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
            items: ItemGroups::new(),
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
        self.items.join(item, group, |_| kpis.inside += 1);
        Ok(())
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
        let (delivered, removed) = match *fact {
            Fact::Delivered { time, .. } => (Some(time), None),
            Fact::Removed { time, item, .. } => {
                self.removed += u64::from(self.items.is_of_any(item));
                (None, Some(time))
            }
            Fact::Created { .. }
            | Fact::AtStart { .. }
            | Fact::Assembled { .. }
            | Fact::Consumed { .. }
            | Fact::Moved { .. }
            | Fact::State { .. }
            | Fact::Outcome { .. }
            | Fact::Finished { .. }
            | Fact::Change { .. }
            | Fact::HeldUp { .. }
            | Fact::Stop { .. }
            | Fact::Person { .. }
            | Fact::Class { .. } => (None, None),
        };
        let kpis = &mut self.groups;
        self.items.push(fact, |change| match change {
            GroupChange::Joined { group, .. } => {
                if let Some(kpis) = kpis.get_mut(group as usize) {
                    kpis.inside += 1;
                }
            }
            GroupChange::Left { group, .. } => {
                if let Some(kpis) = kpis.get_mut(group as usize) {
                    kpis.inside = kpis.inside.saturating_sub(1);
                    kpis.delivered += u64::from(delivered.is_some());
                    kpis.removed += u64::from(removed.is_some());
                    kpis.last_left = delivered.or(removed).or(kpis.last_left);
                }
            }
        });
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
