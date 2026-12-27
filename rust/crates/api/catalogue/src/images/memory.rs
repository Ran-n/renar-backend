/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.179170
+ Revised: 	2026/12/27 21:29:36.990014
*/

//! What is remembered of who fetched pictures, and of which there are none.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use renar_model_guard::network_of;
use renar_outside_http::Cache;
use tokio::sync::{OnceCell, Semaphore};

const HOUR: Duration = Duration::from_hours(1);
/// How many new pictures an address may cause to be fetched in an hour. A first look through a
/// large library stays well under it; whoever copies a whole catalogue doesn't.
const MOST_AN_HOUR: usize = 2000;
/// How many bytes of new pictures an address may have kept in an hour: 2000 posters take less.
const MOST_KEPT_AN_HOUR: u64 = 150 * 1024 * 1024;
/// How many addresses are remembered, so that changing them all the time can't fill the memory.
const MOST_ADDRESSES: usize = 10_000;
const MOST_MISSING: usize = 4096;
/// How many are fetched at once.
const AT_ONCE: usize = 40;
/// How many that aren't kept are on their way to a reader at once. Each is in memory until it is
/// read, up to 6 MB.
const PASSED_ON_AT_ONCE: usize = 20;

/// See the module.
pub struct Memory {
    /// Who fetched how many.
    pub fetches: Fetches,
    /// The pictures no catalogue has.
    pub missing: Cache<String, ()>,
    /// Room to fetch one.
    pub turns: Semaphore,
    /// Room to pass one on that isn't kept.
    pub in_hand: Arc<Semaphore>,
    /// How many bytes all that are kept take, once it was asked for.
    pub kept: OnceCell<AtomicU64>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            fetches: Fetches::new((MOST_AN_HOUR, MOST_KEPT_AN_HOUR), MOST_ADDRESSES),
            missing: Cache::new(HOUR, MOST_MISSING),
            turns: Semaphore::new(AT_ONCE),
            in_hand: Arc::new(Semaphore::new(PASSED_ON_AT_ONCE)),
            kept: OnceCell::new(),
        }
    }
}

/// An address's fetches in the last hour, with the bytes kept of each, and its last try.
struct Spent {
    fetches: VecDeque<(Instant, u64)>,
    last_try: Instant,
}

/// How many fetches each address caused.
pub struct Fetches {
    most: usize,
    most_bytes: u64,
    most_addresses: usize,
    spent: Mutex<HashMap<String, Spent>>,
}

impl Fetches {
    /// Room for `most` an hour with `most_bytes` kept of them, for so many addresses at a time.
    pub fn new((most, most_bytes): (usize, u64), most_addresses: usize) -> Self {
        Self {
            most,
            most_bytes,
            most_addresses,
            spent: Mutex::default(),
        }
    }

    /// Counts one more for an address; false when it had its share.
    pub fn take(&self, address: &str) -> bool {
        let now = Instant::now();
        let mut addresses = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        let spent = addresses.entry(network_of(address)).or_insert(Spent {
            fetches: VecDeque::new(),
            last_try: now,
        });
        spent.last_try = now;
        while spent
            .fetches
            .front()
            .is_some_and(|(fetch, _)| now - *fetch >= HOUR)
        {
            spent.fetches.pop_front();
        }
        if spent.fetches.len() >= self.most {
            return false;
        }
        spent.fetches.push_back((now, 0));
        if addresses.len() > self.most_addresses {
            let oldest = addresses.iter().min_by_key(|(_, spent)| spent.last_try);
            let oldest = oldest.map(|(address, _)| address.clone());
            oldest.and_then(|address| addresses.remove(&address));
        }
        true
    }

    /// Counts the bytes of a picture an address caused to be kept; false when it had its share,
    /// and the picture isn't to be kept.
    pub fn keep(&self, address: &str, bytes: u64) -> bool {
        let mut addresses = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(spent) = addresses.get_mut(&network_of(address)) else {
            // Forgotten since it fetched, because so many others came.
            return true;
        };
        let before: u64 = spent.fetches.iter().map(|(_, bytes)| bytes).sum();
        if before.saturating_add(bytes) > self.most_bytes {
            return false;
        }
        if let Some((_, kept)) = spent.fetches.back_mut() {
            *kept += bytes;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Fetches;

    #[test]
    fn an_address_has_its_share_and_no_more() {
        let fetches = Fetches::new((2, 0), 10);
        let taken = ["a", "a", "a", "b"].map(|address| fetches.take(address));
        assert_eq!(taken, [true, true, false, true]);
    }

    #[test]
    fn an_address_has_so_many_bytes_kept_and_no_more() {
        let fetches = Fetches::new((10, 100), 10);
        for address in ["a", "b"] {
            assert!(fetches.take(address));
            let kept = [60, 60, 40, 1].map(|bytes| fetches.keep(address, bytes));
            assert_eq!(kept, [true, false, true, false], "{address}");
        }
    }

    #[test]
    fn a_network_is_one_address() {
        let fetches = Fetches::new((1, 100), 10);
        let taken = ["2001:db8::1", "2001:db8::2"].map(|address| fetches.take(address));
        assert_eq!(taken, [true, false]);
        let kept = ["2001:db8::3", "2001:db8::4"].map(|address| fetches.keep(address, 60));
        assert_eq!(kept, [true, false]);
    }

    #[test]
    fn the_address_seen_longest_ago_is_forgotten_first() {
        let fetches = Fetches::new((1, 0), 2);
        for address in ["a", "b", "c"] {
            assert!(fetches.take(address));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!fetches.take("c"));
        assert!(fetches.take("a"));
    }
}
