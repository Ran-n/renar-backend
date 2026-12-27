/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:08:59.895981
+ Revised: 	2026/12/27 21:29:38.423889
*/

//! The wrong secrets of the last minute, by address.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use renar_model_guard::network_of;

pub const MOST_PER_MINUTE: usize = 5;
const MINUTE: Duration = Duration::from_mins(1);
/// Past this many addresses, those with nothing left in the minute are forgotten, so changing
/// addresses can't grow the memory for ever.
const MOST_ADDRESSES: usize = 10_000;

/// See the module.
#[derive(Default)]
pub struct SecretFailures(Mutex<HashMap<String, VecDeque<Instant>>>);

impl SecretFailures {
    /// Counts a failure; whether the address has now had more than it may.
    pub fn is_over(&self, address: &str) -> bool {
        self.is_over_at(address, Instant::now())
    }

    fn is_over_at(&self, address: &str, now: Instant) -> bool {
        let is_old = |failure: &Instant| now.duration_since(*failure) > MINUTE;
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() > MOST_ADDRESSES {
            all.retain(|_, failures| failures.back().is_some_and(|last| !is_old(last)));
        }
        let failures = all.entry(network_of(address)).or_default();
        while failures.front().is_some_and(is_old) {
            failures.pop_front();
        }
        failures.push_back(now);
        failures.len() > MOST_PER_MINUTE
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{MINUTE, MOST_ADDRESSES, SecretFailures};

    #[test]
    fn the_sixth_failure_of_an_address_is_one_too_many() {
        let failures = SecretFailures::default();
        let over: Vec<bool> = (0..7).map(|_| failures.is_over("198.51.100.7")).collect();
        assert_eq!(over, [false, false, false, false, false, true, true]);
        assert!(!failures.is_over("198.51.100.8"));
    }

    #[test]
    fn a_network_is_one_address() {
        let failures = SecretFailures::default();
        let over: Vec<bool> = (1..7)
            .map(|host| failures.is_over(&format!("2001:db8::{host}")))
            .collect();
        assert_eq!(over, [false, false, false, false, false, true]);
    }

    #[test]
    fn failures_older_than_a_minute_and_idle_addresses_are_forgotten() {
        let failures = SecretFailures::default();
        let start = Instant::now();
        for _ in 0..5 {
            failures.is_over_at("198.51.100.7", start);
        }
        assert!(!failures.is_over_at("198.51.100.7", start + 2 * MINUTE));
        for number in 0..MOST_ADDRESSES {
            failures.is_over_at(&number.to_string(), start + 2 * MINUTE);
        }
        failures.is_over_at("another", start + 4 * MINUTE);
        let kept = failures.0.lock().expect("not poisoned").len();
        assert_eq!(kept, 1);
    }
}
