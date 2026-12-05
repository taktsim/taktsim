//! A component's ledger: what its own data structures took in and let go of
//! since the engine last read it, so conservation is checked at a cost per
//! item moved instead of per item held (ADR-0029).

use taktsim_units::Count;

use crate::engine::ItemId;
use crate::error::ConservationProblem;

/// What a component's own data structures took in and let go of since the
/// engine last read it (ADR-0029). A component that keeps one returns it from
/// [`Component::ledger`](crate::Component::ledger); after every event the
/// engine compares it with its own records of the items the component moved,
/// and empties it.
///
/// Write in it where the data structures change, not where the component
/// calls its [`Context`](crate::Context): an entry the structures did not make
/// checks nothing. The standard components do this through containers that
/// write every insertion and removal themselves.
///
/// ```
/// use taktsim_core::{ItemId, Ledger};
///
/// let mut ledger = Ledger::new();
/// ledger.took(ItemId::from_raw(3));
/// ledger.let_go(ItemId::from_raw(3));
/// assert_eq!(ledger.len(), 2);
/// ```
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Ledger {
    /// Each item with +1 for taken in, -1 for let go, in the order written.
    moves: Vec<(ItemId, i64)>,
    /// Set by the engine of a run without checks, which never reads it: then
    /// nothing is written, so it does not grow.
    closed: bool,
}

impl Ledger {
    /// An empty ledger.
    ///
    /// ```
    /// assert!(taktsim_core::Ledger::new().is_empty());
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            moves: Vec::new(),
            closed: false,
        }
    }

    /// The component's data structures took in `item`.
    ///
    /// ```
    /// use taktsim_core::{ItemId, Ledger};
    ///
    /// let mut ledger = Ledger::new();
    /// ledger.took(ItemId::from_raw(0));
    /// assert_eq!(ledger.len(), 1);
    /// ```
    pub fn took(&mut self, item: ItemId) {
        self.write(item, 1);
    }

    /// The component's data structures let go of `item`.
    ///
    /// ```
    /// use taktsim_core::{ItemId, Ledger};
    ///
    /// let mut ledger = Ledger::new();
    /// ledger.let_go(ItemId::from_raw(0));
    /// assert_eq!(ledger.len(), 1);
    /// ```
    pub fn let_go(&mut self, item: ItemId) {
        self.write(item, -1);
    }

    /// The entries written since the engine last read it.
    ///
    /// ```
    /// assert_eq!(taktsim_core::Ledger::new().len(), 0);
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.moves.len()
    }

    /// Whether nothing was written since the engine last read it.
    ///
    /// ```
    /// use taktsim_core::{ItemId, Ledger};
    ///
    /// let mut ledger = Ledger::new();
    /// assert!(ledger.is_empty());
    /// ledger.took(ItemId::from_raw(1));
    /// assert!(!ledger.is_empty());
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    fn write(&mut self, item: ItemId, delta: i64) {
        if !self.closed {
            self.moves.push((item, delta));
        }
    }

    /// No more entries: the run has no checks, so nobody reads them.
    pub(crate) fn close(&mut self) {
        self.closed = true;
    }

    /// The entries, for the engine, which then [`clear`](Self::clear)s them.
    pub(crate) fn moves(&self) -> &[(ItemId, i64)] {
        &self.moves
    }

    /// Forgets the entries, once the engine has compared them.
    pub(crate) fn clear(&mut self) {
        self.moves.clear();
    }
}

/// Compares a component's ledger (`reported`) with the engine's records of
/// the items it moved during the same call (`recorded`), both as +1 for in,
/// -1 for out. `holds` says whether the engine records the component holding
/// an item now, and `held` how many it holds.
///
/// Before the call the component held exactly what the engine recorded,
/// since the same comparison passed after its previous call and it held
/// nothing before its first. So for every item, what its structures hold now
/// is what the engine records now, plus what the ledger says minus what the
/// engine recorded; the problem is the one a full report of those holdings
/// would show (ADR-0018), found by looking only at the items moved: the
/// smallest item held twice, else the smallest held that the engine does not
/// record there, else the count. An item let go more often than held, which
/// no full report can show, comes first. Costs O(m log m) for m entries;
/// `scratch` is reused, so it does not allocate per call.
pub(crate) fn compare(
    reported: &[(ItemId, i64)],
    recorded: &[(ItemId, i64)],
    holds: impl Fn(ItemId) -> bool,
    held: u64,
    scratch: &mut Vec<(ItemId, i64)>,
) -> Option<ConservationProblem> {
    scratch.clear();
    scratch.extend_from_slice(reported);
    scratch.extend(recorded.iter().map(|&(item, delta)| (item, -delta)));
    scratch.sort_unstable();
    // One entry per item, its deltas summed.
    scratch.dedup_by(|next, kept| {
        let same = next.0 == kept.0;
        kept.1 += next.1 * i64::from(same);
        same
    });
    let (mut unheld, mut twice, mut foreign) = (None, None, None);
    let mut missing = 0_i64;
    for &(item, delta) in scratch.iter().filter(|(_, delta)| *delta != 0) {
        let had = i64::from(holds(item));
        let now = had + delta;
        if now < 0 {
            unheld.get_or_insert(item);
        }
        if now > 1 {
            twice.get_or_insert(item);
        }
        // An item core did not count here and whose delta is not zero: if the delta is
        // negative, `unheld` above is set and reported first, so only a positive delta
        // ever reaches the report as `NotHeld`.
        if had == 0 {
            foreign.get_or_insert(item);
        }
        missing += delta;
    }
    if let Some(item) = unheld {
        Some(ConservationProblem::LetGoUnheld { item })
    } else if let Some(item) = twice {
        Some(ConservationProblem::ReportedTwice { item })
    } else if let Some(item) = foreign {
        Some(ConservationProblem::NotHeld { item })
    } else {
        // Every item left differs by one it holds and no longer reports.
        (missing != 0).then(|| ConservationProblem::CountMismatch {
            reported: Count::new(held.saturating_add_signed(missing)),
            recorded: Count::new(held),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(n: u64) -> ItemId {
        ItemId::from_raw(n)
    }

    /// `compare` with the engine holding `now` after the call.
    fn check(
        reported: &[(u64, i64)],
        recorded: &[(u64, i64)],
        now: &[u64],
    ) -> Option<ConservationProblem> {
        let to = |m: &[(u64, i64)]| m.iter().map(|&(n, d)| (i(n), d)).collect::<Vec<_>>();
        let now: Vec<ItemId> = now.iter().copied().map(i).collect();
        compare(
            &to(reported),
            &to(recorded),
            |item| now.contains(&item),
            now.len() as u64,
            &mut Vec::new(),
        )
    }

    #[test]
    fn the_same_moves_in_any_order_agree() {
        assert_eq!(check(&[], &[], &[]), None);
        assert_eq!(check(&[(1, 1), (2, 1)], &[(2, 1), (1, 1)], &[1, 2]), None);
        // Taken in and let go within one call, by both or by neither.
        assert_eq!(check(&[(5, 1), (5, -1)], &[], &[]), None);
        assert_eq!(check(&[], &[(5, 1), (5, -1)], &[]), None);
        // Moves between the component's own structures cancel.
        assert_eq!(check(&[(3, -1), (3, 1)], &[], &[3]), None);
    }

    #[test]
    fn each_problem_is_the_one_a_full_report_shows() {
        // Kept twice: an item it already held, taken in again.
        assert_eq!(
            check(&[(4, 1)], &[], &[4]),
            Some(ConservationProblem::ReportedTwice { item: i(4) })
        );
        // Kept after sending it on: the engine records it gone.
        assert_eq!(
            check(&[], &[(4, -1)], &[]),
            Some(ConservationProblem::NotHeld { item: i(4) })
        );
        // Never kept: the engine records it held.
        assert_eq!(
            check(&[], &[(4, 1)], &[4, 9]),
            Some(ConservationProblem::CountMismatch {
                reported: Count::new(1),
                recorded: Count::new(2),
            })
        );
        // Let go twice.
        assert_eq!(
            check(&[(4, -1), (4, -1)], &[(4, -1)], &[]),
            Some(ConservationProblem::LetGoUnheld { item: i(4) })
        );
    }

    #[test]
    fn the_first_problem_wins_as_in_a_full_report() {
        // Held twice before not held, before the count; the smallest item of each.
        assert_eq!(
            check(&[(9, 1), (8, 1), (7, 1), (7, 1)], &[(6, 1)], &[6, 1]),
            Some(ConservationProblem::ReportedTwice { item: i(7) })
        );
        assert_eq!(
            check(&[(9, 1), (2, 1), (1, 1)], &[], &[1]),
            Some(ConservationProblem::ReportedTwice { item: i(1) })
        );
        assert_eq!(
            check(&[(9, 1), (8, 1)], &[(3, 1)], &[3]),
            Some(ConservationProblem::NotHeld { item: i(8) })
        );
        // An item let go that it never held comes before everything else.
        assert_eq!(
            check(&[(1, 1), (9, -1)], &[], &[1]),
            Some(ConservationProblem::LetGoUnheld { item: i(9) })
        );
    }

    #[test]
    fn a_closed_ledger_writes_nothing() {
        let mut ledger = Ledger::new();
        ledger.close();
        ledger.took(i(1));
        ledger.let_go(i(1));
        assert!(ledger.is_empty());
        let mut open = Ledger::default();
        open.took(i(1));
        assert!(!open.is_empty());
        assert_eq!(open.moves(), [(i(1), 1)]);
        open.clear();
        assert!(open.is_empty());
    }
}
