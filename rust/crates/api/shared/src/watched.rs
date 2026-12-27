/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 17:10:29.609674
+ Revised: 	2026/12/27 18:04:51.346025
*/

//! Whose watches changed, for what is worked out from them after the answer, such as badges.
//!
//! The queue is only a wake-up call: who is due is written down in the database, so whoever doesn't
//! fit here, or waits when the server stops, is found there later.

use std::collections::{HashSet, VecDeque};
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::sync::{Mutex, MutexGuard, PoisonError};

use futures_util::FutureExt;

use crate::App;

/// How many accounts may wait. More would only grow while the database is slow.
const MOST: usize = 10_000;
/// How many are looked at at the same time: they share the database with the requests.
const AT_ONCE: usize = 4;

/// What is called when someone's watches changed: with the server's parts and their number.
pub type WatchListener = fn(App, i32) -> Pin<Box<dyn Future<Output = ()> + Send>>;

/// The accounts that wait, each once, and those being looked at.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<i32>,
    known: HashSet<i32>,
    busy: HashSet<i32>,
    workers: usize,
}

impl Queue {
    /// Lets an account wait, and says whether another worker is needed.
    fn add(&mut self, user: i32) -> bool {
        if self.waiting.len() >= MOST && !self.known.contains(&user) {
            tracing::warn!(
                "too many accounts wait for their badges: user={user} is looked at later"
            );
            return false;
        }
        if self.known.insert(user) {
            self.waiting.push_back(user);
        }
        let is_needed = self.workers < AT_ONCE;
        self.workers += usize::from(is_needed);
        is_needed
    }

    /// The next that nobody is looking at. With none, the worker is done: whoever is looking at one
    /// that waits takes it up again.
    fn next(&mut self) -> Option<i32> {
        let place = self
            .waiting
            .iter()
            .position(|user| !self.busy.contains(user));
        let next = place.and_then(|place| self.waiting.remove(place));
        match next {
            Some(user) => {
                self.known.remove(&user);
                self.busy.insert(user);
            }
            None => self.workers -= 1,
        }
        next
    }
}

/// See the module.
#[derive(Default)]
pub(crate) struct Watched {
    listeners: Mutex<Vec<WatchListener>>,
    queue: Mutex<Queue>,
}

impl Watched {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn listeners(&self) -> MutexGuard<'_, Vec<WatchListener>> {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl App {
    /// Has a function called each time someone's watches changed ([`App::watched`]).
    pub fn on_watch(&self, listener: WatchListener) {
        self.watched.listeners().push(listener);
    }

    /// Has what depends on someone's watches worked out, once they changed. Call it when the change is
    /// committed. It doesn't wait: what comes of it, such as a badge, is told by a live event, and
    /// what fails there never undoes the watch. An account is looked at once at a time, and once for
    /// all the changes made while it waits.
    pub fn watched(&self, user: i32) {
        if self.watched.queue().add(user) {
            self.later(look(self.clone()));
        }
    }
}

/// Looks at those who wait until nobody does.
async fn look(app: App) {
    loop {
        let Some(user) = app.watched.queue().next() else {
            return;
        };
        let listeners = app.watched.listeners().clone();
        for listener in listeners {
            let done = AssertUnwindSafe(listener(app.clone(), user)).catch_unwind();
            if done.await.is_err() {
                tracing::error!("what follows a watch of user={user} panicked");
            }
        }
        app.watched.queue().busy.remove(&user);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_waits_once_however_often_it_changes() {
        let mut queue = Queue::default();
        assert!(queue.add(1));
        queue.add(1);
        assert_eq!((queue.next(), queue.next()), (Some(1), None));
    }

    #[test]
    fn one_that_is_looked_at_waits_for_its_turn_to_end() {
        let mut queue = Queue::default();
        for user in [1, 2] {
            queue.add(user);
        }
        assert_eq!(queue.next(), Some(1));
        queue.add(1);
        assert_eq!((queue.next(), queue.next()), (Some(2), None));
        queue.busy.remove(&1);
        assert_eq!(queue.next(), Some(1), "it changed meanwhile");
    }

    #[test]
    fn there_are_only_so_many_workers() {
        let mut queue = Queue::default();
        let needed = (0..10).filter(|user| queue.add(*user)).count();
        assert_eq!(needed, AT_ONCE);
    }

    #[test]
    fn a_full_queue_takes_nobody_else() {
        let mut queue = Queue::default();
        for user in 0..20_000 {
            queue.add(user);
        }
        assert_eq!(queue.waiting.len(), MOST);
    }
}
