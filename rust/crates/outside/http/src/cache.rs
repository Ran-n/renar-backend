/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.570103
+ Revised: 	2026/12/25 16:38:39.252516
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
}

struct Held<K, V> {
    kept: HashMap<K, Kept<V>>,
    turn: u64,
}

/// At most so many values, each for so long. When it is full, what is out of date goes first and
/// then what was asked for longest ago.
pub struct Cache<K, V> {
    held: Mutex<Held<K, V>>,
    keep: Duration,
    most: usize,
}

impl<K: Eq + Hash + Clone, V: Clone> Cache<K, V> {
    /// An empty one.
    #[must_use]
    pub fn new(keep: Duration, most: usize) -> Self {
        let held = Held {
            kept: HashMap::new(),
            turn: 0,
        };
        Self {
            held: Mutex::new(held),
            keep,
            most,
        }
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
            held.kept.remove(key);
            return None;
        }
        kept.used = turn;
        Some(kept.value.clone())
    }

    /// Keeps a value, in place of the one the key had.
    pub fn put(&self, key: K, value: V) {
        let mut held = self.open();
        held.turn += 1;
        let (until, used) = (Instant::now() + self.keep, held.turn);
        held.kept.insert(key, Kept { value, until, used });
        if held.kept.len() > self.most {
            self.make_room(&mut held.kept);
        }
    }

    fn make_room(&self, kept: &mut HashMap<K, Kept<V>>) {
        let now = Instant::now();
        kept.retain(|_, one| one.until > now);
        while kept.len() > self.most {
            let oldest = kept.iter().min_by_key(|(_, one)| one.used);
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                return;
            };
            kept.remove(&oldest);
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
    fn an_old_value_isnt_given() {
        let cache = Cache::new(Duration::ZERO, 2);
        cache.put("a", 1);
        assert_eq!(cache.get("a"), None);
    }
}
