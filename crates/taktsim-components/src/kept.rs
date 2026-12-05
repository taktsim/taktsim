//! Containers of parts that write every part they take in or let go of in their
//! component's [`Ledger`] (ADR-0029). A component keeps the parts it holds only in
//! these, so its ledger is written where its data structures change, not beside
//! them, and the engine's conservation check costs a fixed amount per part moved
//! while still reading what the component's own structures hold.
//!
//! They give no mutable access to what carries the item: reading goes through
//! `Deref`, changing through the methods here, each of which writes the ledger.

use std::collections::btree_map::{self, IterMut, ValuesMut};
use std::collections::{BTreeMap, VecDeque};
use std::ops::Deref;

use taktsim_core::{ItemId, Ledger};

/// A unit of a [`KeptQueue`]: it carries one item.
pub(crate) trait Carries {
    /// The item.
    fn item(&self) -> ItemId;
}

/// An entry of a [`KeptMap`]: it carries one item, in its key or its value.
pub(crate) trait Entry<K> {
    /// The item of the entry with `key` and this value.
    fn item(key: &K, value: &Self) -> ItemId;
}

/// A queue of parts that writes in the ledger.
#[derive(Debug)]
pub(crate) struct KeptQueue<T>(VecDeque<T>);

impl<T> Default for KeptQueue<T> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<T> Deref for KeptQueue<T> {
    type Target = VecDeque<T>;

    fn deref(&self) -> &VecDeque<T> {
        &self.0
    }
}

impl<T: Carries> KeptQueue<T> {
    pub(crate) fn push_back(&mut self, unit: T, ledger: &mut Ledger) {
        ledger.took(unit.item());
        self.0.push_back(unit);
    }

    pub(crate) fn pop_front(&mut self, ledger: &mut Ledger) -> Option<T> {
        self.0
            .pop_front()
            .inspect(|unit| ledger.let_go(unit.item()))
    }

    pub(crate) fn pop_back(&mut self, ledger: &mut Ledger) -> Option<T> {
        self.0.pop_back().inspect(|unit| ledger.let_go(unit.item()))
    }

    pub(crate) fn remove(&mut self, at: usize, ledger: &mut Ledger) -> Option<T> {
        self.0.remove(at).inspect(|unit| ledger.let_go(unit.item()))
    }
}

/// A map of parts that writes in the ledger.
#[derive(Debug)]
pub(crate) struct KeptMap<K, V>(BTreeMap<K, V>);

impl<K, V> Default for KeptMap<K, V> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K, V> Deref for KeptMap<K, V> {
    type Target = BTreeMap<K, V>;

    fn deref(&self) -> &BTreeMap<K, V> {
        &self.0
    }
}

impl<K: Ord, V: Entry<K>> KeptMap<K, V> {
    /// Adds the entry; one already at `key` leaves. One search of the map.
    pub(crate) fn insert(&mut self, key: K, value: V, ledger: &mut Ledger) {
        ledger.took(V::item(&key, &value));
        match self.0.entry(key) {
            btree_map::Entry::Vacant(place) => {
                place.insert(value);
            }
            btree_map::Entry::Occupied(mut place) => {
                let old = place.insert(value);
                ledger.let_go(V::item(place.key(), &old));
            }
        }
    }

    pub(crate) fn pop_first(&mut self, ledger: &mut Ledger) -> Option<(K, V)> {
        self.0
            .pop_first()
            .inspect(|(key, value)| ledger.let_go(V::item(key, value)))
    }

    pub(crate) fn remove(&mut self, key: &K, ledger: &mut Ledger) -> Option<V> {
        self.0
            .remove(key)
            .inspect(|value| ledger.let_go(V::item(key, value)))
    }
}

/// Where the key is the item, the values can change: the item stays.
impl<V> KeptMap<ItemId, V> {
    pub(crate) fn values_mut(&mut self) -> ValuesMut<'_, ItemId, V> {
        self.0.values_mut()
    }

    pub(crate) fn iter_mut(&mut self) -> IterMut<'_, ItemId, V> {
        self.0.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Carries for ItemId {
        fn item(&self) -> ItemId {
            *self
        }
    }

    impl Entry<ItemId> for u8 {
        fn item(key: &ItemId, _: &Self) -> ItemId {
            *key
        }
    }

    fn i(n: u64) -> ItemId {
        ItemId::from_raw(n)
    }

    #[test]
    fn every_change_to_a_queue_is_written_and_reading_is_not() {
        let mut ledger = Ledger::new();
        let mut q = KeptQueue::default();
        q.push_back(i(1), &mut ledger);
        q.push_back(i(2), &mut ledger);
        q.push_back(i(3), &mut ledger);
        assert_eq!(ledger.len(), 3);
        assert_eq!(q.front(), Some(&i(1)));
        assert_eq!(q.len(), 3);
        assert_eq!(ledger.len(), 3);
        assert_eq!(q.pop_front(&mut ledger), Some(i(1)));
        assert_eq!(q.pop_back(&mut ledger), Some(i(3)));
        assert_eq!(q.remove(0, &mut ledger), Some(i(2)));
        assert_eq!(ledger.len(), 6);
        // Nothing to let go: nothing written.
        assert_eq!(q.pop_front(&mut ledger), None);
        assert_eq!(q.pop_back(&mut ledger), None);
        assert_eq!(q.remove(0, &mut ledger), None);
        assert_eq!(ledger.len(), 6);
    }

    #[test]
    fn every_change_to_a_map_is_written_and_reading_is_not() {
        let mut ledger = Ledger::new();
        let mut m = KeptMap::default();
        m.insert(i(1), 10_u8, &mut ledger);
        m.insert(i(2), 20, &mut ledger);
        assert_eq!(ledger.len(), 2);
        // A second entry at a key replaces the first: out, then in.
        m.insert(i(2), 21, &mut ledger);
        assert_eq!(ledger.len(), 4);
        assert_eq!(m.get(&i(2)), Some(&21));
        for value in m.values_mut() {
            *value += 1;
        }
        for (_, value) in m.iter_mut() {
            *value += 1;
        }
        assert_eq!(m.values().copied().collect::<Vec<_>>(), [12, 23]);
        assert_eq!(ledger.len(), 4);
        assert_eq!(m.remove(&i(2), &mut ledger), Some(23));
        assert_eq!(m.pop_first(&mut ledger), Some((i(1), 12)));
        assert_eq!(ledger.len(), 6);
        assert_eq!(m.remove(&i(2), &mut ledger), None);
        assert_eq!(m.pop_first(&mut ledger), None);
        assert_eq!(ledger.len(), 6);
    }
}
