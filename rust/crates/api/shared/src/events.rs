/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.123980
+ Revised: 	2026/12/25 18:28:59.588271
*/

//! Telling the open sessions of an account that something about it changed, through `/events`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::mpsc::{Receiver, Sender, channel};

/// How many events wait for a slow reader before it misses some.
const WAITING: usize = 8;

/// The sessions that listen, by account. It is in memory: a restart closes every one, and the
/// apps connect again.
#[derive(Default)]
pub struct Events {
    open: Mutex<HashMap<i32, Vec<Sender<&'static str>>>>,
    /// The server is stopping: nothing more will be told.
    is_over: AtomicBool,
}

impl Events {
    /// The sessions, without those that hung up.
    fn listeners(&self) -> MutexGuard<'_, HashMap<i32, Vec<Sender<&'static str>>>> {
        let mut listeners = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        listeners.retain(|_, open| {
            open.retain(|session| !session.is_closed());
            !open.is_empty()
        });
        listeners
    }

    /// Opens a session, unless the account has `most` already. Dropping what it gives closes it.
    pub fn listen(&self, user_id: i32, most: usize) -> Option<Receiver<&'static str>> {
        let mut listeners = self.listeners();
        let open = listeners.entry(user_id).or_default();
        if open.len() >= most {
            return None;
        }
        let (tell, told) = channel(WAITING);
        if !self.is_over.load(Ordering::Relaxed) {
            open.push(tell);
        }
        Some(told)
    }

    /// Ends every session, also those opened from now on: the server is stopping, and would wait
    /// for readers that never go. The apps connect again.
    pub fn close(&self) {
        let mut listeners = self.listeners();
        self.is_over.store(true, Ordering::Relaxed);
        listeners.clear();
    }

    /// Tells every session of an account. One that is too far behind misses it: a request never
    /// waits for a reader.
    pub fn publish(&self, user_id: i32, event: &'static str) {
        for session in self.listeners().get(&user_id).into_iter().flatten() {
            if session.try_send(event).is_err() {
                tracing::info!(
                    "the event {event} is dropped: a session of its account lags behind"
                );
            }
        }
    }
}
