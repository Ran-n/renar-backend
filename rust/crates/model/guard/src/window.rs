/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.603267
+ Revised: 	2026/12/25 18:17:07.765090
*/

//! Sliding windows: when each key's last hits came.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

use chrono::{DateTime, TimeDelta, Utc};

/// Past this many keys, the ones with nothing recent are forgotten.
const MANY_KEYS: usize = 10_000;

/// The moments of one key's hits, oldest first.
pub(crate) type Hits = VecDeque<DateTime<Utc>>;

/// Drops the hits older than `since`.
pub(crate) fn prune(hits: &mut Hits, since: DateTime<Utc>) {
    while hits.front().is_some_and(|hit| *hit < since) {
        hits.pop_front();
    }
}

/// Whole seconds from `now` until a hit is `window` old, and one more: what a `Retry-After` says.
pub(crate) fn wait_s(hit: DateTime<Utc>, window: TimeDelta, now: DateTime<Utc>) -> i64 {
    (hit + window - now).num_seconds() + 1
}

/// The hits of many keys within a window of time.
pub(crate) struct Windows<K> {
    hits: HashMap<K, Hits>,
}

impl<K> Default for Windows<K> {
    fn default() -> Self {
        Self {
            hits: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash> Windows<K> {
    /// Records a hit; the key's hits within the window, this one last.
    pub(crate) fn note(&mut self, key: K, window: TimeDelta, now: DateTime<Utc>) -> &Hits {
        let hits = self.within(key, window, now);
        hits.push_back(now);
        hits
    }

    /// The key's hits within the window.
    pub(crate) fn within(&mut self, key: K, window: TimeDelta, now: DateTime<Utc>) -> &mut Hits {
        let hits = self.hits.entry(key).or_default();
        prune(hits, now - window);
        hits
    }

    /// The key's hits, however old, if it ever had any.
    pub(crate) fn known(&mut self, key: &K) -> Option<&mut Hits> {
        self.hits.get_mut(key)
    }

    pub(crate) fn forget(&mut self, key: &K) {
        self.hits.remove(key);
    }

    pub(crate) fn forget_all(&mut self, which: impl Fn(&K) -> bool) {
        self.hits.retain(|key, _| !which(key));
    }

    /// Keeps the memory bounded while many addresses come by.
    pub(crate) fn sweep(&mut self, window: TimeDelta, now: DateTime<Utc>) {
        if self.hits.len() > MANY_KEYS {
            self.hits
                .retain(|_, hits| hits.back().is_some_and(|hit| *hit >= now - window));
        }
    }
}
