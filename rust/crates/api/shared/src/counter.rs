/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.208090
+ Revised: 	2026/12/27 18:04:51.265213
*/

//! Counts the calls of each route, in memory: a chore writes them down every few seconds, or every
//! minute on a busy server, so no request waits for it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{Datelike, Utc};
use renar_platform_database::{Calls, Usage};

use crate::headers::is_admin;
use crate::{App, Asked};

/// Paths that aren't use of the product.
const UNCOUNTED: [&str; 7] = [
    "/",
    "/health",
    "/robots.txt",
    "/openapi.json",
    "/docs",
    "/redoc",
    "/favicon.ico",
];
/// Batches that failed to be written and wait for the next try. One more drops the oldest.
const KEPT: usize = 2;

pub(crate) type Batch = BTreeMap<Calls, Usage>;

/// How many calls a batch holds.
pub(crate) fn size(batch: &Batch) -> i64 {
    batch.values().map(|usage| i64::from(usage.count)).sum()
}

fn add(batch: &mut Batch, calls: Calls, usage: Usage) {
    batch
        .entry(calls)
        .and_modify(|sum| *sum = sum.and(usage))
        .or_insert(usage);
}

/// Which accounts a day is counted for when there are too many: the same on every server, and others
/// the next day.
fn turn(calls: &Calls) -> u64 {
    let user = u64::from(calls.user_id.unwrap_or_default().unsigned_abs());
    let day = u64::from(calls.day.num_days_from_ce().unsigned_abs());
    // Knuth's multiplier: neighbours land far apart.
    (user + day * 7919).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// The batch with at most `most` rows about accounts. The calls of the others count as nobody's, so
/// each route's total stays right and one write stays small however many people there are.
pub(crate) fn narrowed(batch: Batch, most: usize) -> Batch {
    let rows = batch.keys().filter(|calls| calls.user_id.is_some());
    let mut turns: Vec<u64> = rows.map(turn).collect();
    if turns.len() <= most {
        return batch;
    }
    tracing::debug!(
        "{} rows of usage wait, of which {most} keep their account",
        turns.len()
    );
    let (_, first_out, _) = turns.select_nth_unstable(most);
    let first_out = *first_out;
    let mut narrow = Batch::new();
    for (mut calls, usage) in batch {
        if turn(&calls) >= first_out {
            calls.user_id = None;
        }
        add(&mut narrow, calls, usage);
    }
    narrow
}

/// The calls not written down yet.
#[derive(Default)]
pub(crate) struct Counter {
    current: Mutex<Batch>,
    kept: Mutex<VecDeque<Batch>>,
}

impl Counter {
    fn current(&self) -> MutexGuard<'_, Batch> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kept(&self) -> MutexGuard<'_, VecDeque<Batch>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many calls came since the last batch.
    pub(crate) fn waiting(&self) -> i64 {
        size(&self.current())
    }

    /// Puts the present batch behind those that wait, and gives them all as one.
    pub(crate) fn take(&self) -> Batch {
        let current = std::mem::take(&mut *self.current());
        let mut kept = self.kept();
        if !current.is_empty() {
            kept.push_back(current);
        }
        let mut whole = Batch::new();
        for (calls, usage) in kept.iter().flatten() {
            add(&mut whole, calls.clone(), *usage);
        }
        whole
    }

    /// After [`Counter::take`]: the calls are written, and forgotten here.
    pub(crate) fn written(&self) {
        self.kept().clear();
    }

    /// After [`Counter::take`]: they couldn't be written. The batches too many to keep.
    pub(crate) fn failed(&self) -> Vec<Batch> {
        let mut kept = self.kept();
        let extra = kept.len().saturating_sub(KEPT);
        kept.drain(..extra).collect()
    }
}

impl App {
    /// Counts a call of a route, by its template.
    pub(crate) fn count_call(&self, asked: &Asked, template: &'static str) {
        if UNCOUNTED.contains(&template) || is_admin(self, template) {
            return;
        }
        let last_at = Utc::now();
        let calls = Calls {
            method: asked.method.to_string(),
            path: template,
            user_id: self.token_user(asked),
            day: last_at.date_naive(),
        };
        add(
            &mut self.counter.current(),
            calls,
            Usage { count: 1, last_at },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use chrono::NaiveDate;

    use super::*;

    /// Two calls of each of `routes` by each of `users`, and by nobody.
    fn batch(users: i32, routes: &[&'static str]) -> Batch {
        let day = NaiveDate::from_ymd_opt(2026, 12, 27).expect("a day");
        let last_at = Utc::now();
        let by = |path, user_id| Calls {
            method: "GET".to_owned(),
            path,
            user_id,
            day,
        };
        let callers = || std::iter::once(None).chain((1..=users).map(Some));
        let calls = routes
            .iter()
            .flat_map(|path| callers().map(|user| by(path, user)));
        calls
            .map(|calls| (calls, Usage { count: 2, last_at }))
            .collect()
    }

    #[test]
    fn a_small_batch_is_written_as_it_is() {
        let small = batch(5, &["/a", "/b"]);
        assert_eq!(narrowed(small.clone(), 10), small);
    }

    #[test]
    fn a_big_one_keeps_every_routes_total() {
        let big = batch(1000, &["/a", "/b"]);
        let narrow = narrowed(big.clone(), 100);
        assert_eq!(size(&narrow), size(&big));
        assert!(narrow.len() <= 100 + 2);
    }

    #[test]
    fn an_account_is_counted_whole_or_not_at_all() {
        let narrow = narrowed(batch(1000, &["/a", "/b"]), 100);
        let of = |path| {
            let calls = narrow.keys().filter(|calls| calls.path == path);
            calls
                .filter_map(|calls| calls.user_id)
                .collect::<HashSet<_>>()
        };
        assert!(!of("/a").is_empty());
        assert_eq!(of("/a"), of("/b"));
    }
}
