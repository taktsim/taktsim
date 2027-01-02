//! Which stops waited for the people of another (ADR-0077 §5): from a list that says only
//! when each began and ended.

/// A stop of a task of one group of people, in nanoseconds of simulation time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Turn {
    /// Which stop it is, for the caller.
    pub(super) stop: usize,
    pub(super) from: u64,
    pub(super) end: u64,
}

/// What the list would say without one of its stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Without {
    /// The stops that waited for its people and end sooner, each with by how much.
    pub(super) sooner: Vec<(usize, u64)>,
    /// The turns of its queue, itself among them: each overlaps one before it.
    pub(super) queue: Vec<Turn>,
}

/// Who of a group is free from when.
struct Group(Vec<u64>);

impl Group {
    /// The one who is free first; a group has somebody.
    fn first(&self) -> (usize, u64) {
        let free = self.0.iter().copied().enumerate();
        free.min_by_key(|(_, free)| *free).unwrap_or((0, 0))
    }

    /// The one who is free first is at work until `end`, or longer if they were already.
    fn works_until(&mut self, end: u64) {
        let (who, free) = self.first();
        if let Some(at) = self.0.get_mut(who) {
            *at = free.max(end);
        }
    }
}

/// Plays the queue of a group of `people` with and without the stop `out`. `turns` are all
/// its stops, by when they began.
///
/// A stop waited if it began while the whole group was at earlier ones and ended after the
/// first of them was free; the rest of it is its work. Without `out` the group does the same
/// work in the same order.
pub(super) fn without(turns: &[Turn], people: usize, out: usize) -> Without {
    let mut with = Group(vec![0; people.max(1)]);
    let mut without = Group(vec![0; people.max(1)]);
    let mut sooner = Vec::new();
    for turn in turns {
        let (_, free) = with.first();
        let begins = if free > turn.from && turn.end > free {
            free
        } else {
            turn.from
        };
        with.works_until(turn.end);
        if turn.stop == out {
            continue;
        }
        let end = if begins > turn.from {
            without.first().1.max(turn.from) + (turn.end - begins)
        } else {
            turn.end
        };
        without.works_until(end);
        if end < turn.end {
            sooner.push((turn.stop, turn.end - end));
        }
    }
    Without {
        sooner,
        queue: queue_of(turns, out),
    }
}

/// The turns that hang together with `out`: each begins before one earlier is over.
pub(super) fn queue_of(turns: &[Turn], out: usize) -> Vec<Turn> {
    let mut queue: Vec<Turn> = Vec::new();
    let mut end = 0;
    for turn in turns {
        if turn.from >= end {
            if queue.iter().any(|one| one.stop == out) {
                break;
            }
            queue.clear();
        }
        end = end.max(turn.end);
        queue.push(*turn);
    }
    queue
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn turns(list: &[(u64, u64)]) -> Vec<Turn> {
        let turns = list.iter().enumerate();
        turns
            .map(|(stop, &(from, end))| Turn { stop, from, end })
            .collect()
    }

    /// One fitter: at a stop from 0 to 10; the next began at 4 and ended at 15, so 5 of it
    /// are work; the third began at 12 and ended at 18, 3 of work after 15.
    #[test]
    fn a_stop_waits_for_the_one_fitter() {
        let list = turns(&[(0, 10), (4, 15), (12, 18), (30, 40)]);
        // Without the first: 4 to 9, and 12 to 15.
        assert_eq!(without(&list, 1, 0).sooner, [(1, 6), (2, 3)]);
        // Without the second the third begins as it came.
        assert_eq!(without(&list, 1, 1).sooner, [(2, 3)]);
        assert_eq!(without(&list, 1, 2).sooner, []);
        let queue = without(&list, 1, 0).queue;
        assert_eq!(queue.iter().map(|t| t.stop).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(without(&list, 1, 3).queue.len(), 1);
    }

    /// Two fitters: the third stop waited for the first of them to be free, at 6.
    #[test]
    fn two_fitters_wait_only_when_both_are_busy() {
        let list = turns(&[(0, 10), (1, 6), (2, 8)]);
        assert_eq!(without(&list, 2, 1).sooner, [(2, 4)]);
        assert_eq!(without(&list, 2, 0).sooner, [(2, 4)]);
        let list = turns(&[(0, 10), (1, 6)]);
        assert_eq!(without(&list, 2, 0).sooner, []);
    }

    /// One that ended before the fitter was free waited for nobody: another did it.
    #[test]
    fn one_that_ended_sooner_waited_for_nobody() {
        let list = turns(&[(0, 10), (2, 5)]);
        assert_eq!(without(&list, 1, 0).sooner, []);
    }

    proptest! {
        /// Taking a stop out ends no other later, and none before its own work is done.
        #[test]
        fn nobody_ends_later(
            list in prop::collection::vec((0_u64..500, 1_u64..100), 1..12),
            people in 1_usize..3,
            out in 0_usize..12,
        ) {
            let mut list: Vec<(u64, u64)> = list.iter().map(|&(from, took)| (from, from + took)).collect();
            list.sort_unstable();
            let list = turns(&list);
            let out = out % list.len();
            let found = without(&list, people, out);
            for (stop, by) in found.sooner {
                prop_assert!(stop != out && by > 0);
                prop_assert!(by < list[stop].end - list[stop].from, "some work is left");
            }
            prop_assert!(found.queue.iter().any(|turn| turn.stop == out));
        }
    }
}
