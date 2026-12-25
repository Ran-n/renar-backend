/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.208090
+ Revised: 	2026/12/25 14:35:50.208090
*/

//! Counts the calls of each route, in memory: a chore writes them down every few seconds, so no
//! request waits for it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::Utc;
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
