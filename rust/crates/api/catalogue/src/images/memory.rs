/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.179170
+ Revised: 	2026/12/25 16:38:29.324355
*/

//! What is remembered of who fetched pictures, and of which there are none.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use renar_outside_http::Cache;
use tokio::sync::Semaphore;

const HOUR: Duration = Duration::from_hours(1);
/// How many new pictures an address may cause to be fetched in an hour. A first look through a
/// large library stays well under it; whoever copies a whole catalogue doesn't.
const MOST_AN_HOUR: usize = 2000;
/// How many addresses are remembered, so that changing them all the time can't fill the memory.
const MOST_ADDRESSES: usize = 10_000;
const MOST_MISSING: usize = 4096;
/// How many are fetched at once.
const AT_ONCE: usize = 40;

/// See the module.
pub struct Memory {
    /// Who fetched how many.
    pub fetches: Fetches,
    /// The pictures no catalogue has.
    pub missing: Cache<String, ()>,
    /// Room to fetch one.
    pub turns: Semaphore,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            fetches: Fetches::new(MOST_AN_HOUR, MOST_ADDRESSES),
            missing: Cache::new(HOUR, MOST_MISSING),
            turns: Semaphore::new(AT_ONCE),
        }
    }
}

/// The moments of an address's fetches in the last hour, and its last try.
struct Spent {
    fetches: VecDeque<Instant>,
    last_try: Instant,
}

/// How many fetches each address caused.
pub struct Fetches {
    most: usize,
    most_addresses: usize,
    spent: Mutex<HashMap<String, Spent>>,
}

impl Fetches {
    fn new(most: usize, most_addresses: usize) -> Self {
        Self {
            most,
            most_addresses,
            spent: Mutex::default(),
        }
    }

    /// Counts one more for an address; false when it had its share.
    pub fn take(&self, address: &str) -> bool {
        let now = Instant::now();
        let mut addresses = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        let spent = addresses.entry(address.to_owned()).or_insert(Spent {
            fetches: VecDeque::new(),
            last_try: now,
        });
        spent.last_try = now;
        while spent
            .fetches
            .front()
            .is_some_and(|fetch| now - *fetch >= HOUR)
        {
            spent.fetches.pop_front();
        }
        if spent.fetches.len() >= self.most {
            return false;
        }
        spent.fetches.push_back(now);
        if addresses.len() > self.most_addresses {
            let oldest = addresses.iter().min_by_key(|(_, spent)| spent.last_try);
            let oldest = oldest.map(|(address, _)| address.clone());
            oldest.and_then(|address| addresses.remove(&address));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Fetches;

    #[test]
    fn an_address_has_its_share_and_no_more() {
        let fetches = Fetches::new(2, 10);
        let taken = ["a", "a", "a", "b"].map(|address| fetches.take(address));
        assert_eq!(taken, [true, true, false, true]);
    }

    #[test]
    fn the_address_seen_longest_ago_is_forgotten_first() {
        let fetches = Fetches::new(1, 2);
        for address in ["a", "b", "c"] {
            assert!(fetches.take(address));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!fetches.take("c"));
        assert!(fetches.take("a"));
    }
}
