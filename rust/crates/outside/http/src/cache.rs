/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.570103
+ Revised: 	2026/12/28 04:21:24.620838
*/

//! Answers kept in memory for a while.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

struct Kept<V> {
    value: V,
    until: Instant,
    /// The turn it was last asked for in.
    used: u64,
    weight: usize,
}

struct Held<K, V> {
    kept: HashMap<K, Kept<V>>,
    turn: u64,
    /// Of all that is kept.
    weight: usize,
}

impl<K: Eq + Hash, V> Held<K, V> {
    fn remove<Q: Eq + Hash + ?Sized>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
    {
        if let Some(gone) = self.kept.remove(key) {
            self.weight -= gone.weight;
        }
    }
}

/// At most so many values, each for so long. When it is full, what is out of date goes first and
/// then what was asked for longest ago.
pub struct Cache<K, V> {
    held: Mutex<Held<K, V>>,
    keep: Duration,
    most: usize,
    heaviest: usize,
}

impl<K: Eq + Hash + Clone, V: Clone> Cache<K, V> {
    /// An empty one.
    #[must_use]
    pub fn new(keep: Duration, most: usize) -> Self {
        let held = Held {
            kept: HashMap::new(),
            turn: 0,
            weight: 0,
        };
        Self {
            held: Mutex::new(held),
            keep,
            most,
            heaviest: usize::MAX,
        }
    }

    /// The same, whose values may weigh so much in all: those put with [`Cache::put_weighing`].
    #[must_use]
    pub const fn weighing_at_most(mut self, heaviest: usize) -> Self {
        self.heaviest = heaviest;
        self
    }

    fn open(&self) -> MutexGuard<'_, Held<K, V>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The value, unless it is out of date.
    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let mut held = self.open();
        held.turn += 1;
        let turn = held.turn;
        let kept = held.kept.get_mut(key)?;
        if kept.until <= Instant::now() {
            held.remove(key);
            return None;
        }
        kept.used = turn;
        Some(kept.value.clone())
    }

    /// Keeps a value, in place of the one the key had.
    pub fn put(&self, key: K, value: V) {
        self.put_weighing(key, (value, 0));
    }

    /// The same for a value of a known weight. One that is too heavy by itself isn't kept.
    pub fn put_weighing(&self, key: K, (value, weight): (V, usize)) {
        let mut held = self.open();
        held.turn += 1;
        held.remove(&key);
        if weight > self.heaviest {
            return;
        }
        let kept = Kept {
            value,
            until: Instant::now() + self.keep,
            used: held.turn,
            weight,
        };
        held.weight += weight;
        held.kept.insert(key, kept);
        if self.is_full(&held) {
            self.make_room(&mut held);
        }
    }

    fn is_full(&self, held: &Held<K, V>) -> bool {
        held.kept.len() > self.most || held.weight > self.heaviest
    }

    fn make_room(&self, held: &mut Held<K, V>) {
        let now = Instant::now();
        held.kept.retain(|_, one| one.until > now);
        held.weight = held.kept.values().map(|one| one.weight).sum();
        while self.is_full(held) {
            let oldest = held.kept.iter().min_by_key(|(_, one)| one.used);
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                return;
            };
            held.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Cache;

    #[test]
    fn what_was_asked_for_longest_ago_makes_room() {
        let cache = Cache::new(Duration::from_mins(1), 2);
        cache.put("a", 1);
        cache.put("b", 2);
        assert_eq!(cache.get("a"), Some(1));
        cache.put("c", 3);
        assert_eq!(
            [cache.get("a"), cache.get("b"), cache.get("c")],
            [Some(1), None, Some(3)]
        );
    }

    #[test]
    fn heavy_values_make_room_for_each_other() {
        let cache = Cache::new(Duration::from_mins(1), 10).weighing_at_most(100);
        cache.put_weighing("a", (1, 40));
        cache.put_weighing("a", (2, 40));
        cache.put_weighing("b", (3, 60));
        assert_eq!([cache.get("a"), cache.get("b")], [Some(2), Some(3)]);
        cache.put_weighing("c", (4, 30));
        assert_eq!([cache.get("a"), cache.get("b")], [None, Some(3)]);
        cache.put_weighing("d", (5, 101));
        let kept = [cache.get("b"), cache.get("c"), cache.get("d")];
        assert_eq!(kept, [Some(3), Some(4), None], "it would drive all out");
    }

    #[test]
    fn an_old_value_isnt_given() {
        let cache = Cache::new(Duration::ZERO, 2);
        cache.put("a", 1);
        assert_eq!(cache.get("a"), None);
    }
}
