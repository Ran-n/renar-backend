/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.123980
+ Revised: 	2026/12/27 18:12:52.864731
*/

//! Telling the open sessions of an account that something about it changed, through `/events`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{Receiver, Sender, channel};

/// How many events wait for a slow reader before it misses some.
const WAITING: usize = 8;

#[derive(Default)]
struct Open {
    /// Only accounts with an open session are here.
    by_account: HashMap<i32, Vec<Sender<&'static str>>>,
    /// The server is stopping: nothing more will be told.
    is_over: bool,
}

/// The sessions that listen, by account. It is in memory: a restart closes every one, and the
/// apps connect again. Whatever is done here looks at one account only, however many listen.
#[derive(Clone, Default)]
pub struct Events(Arc<Mutex<Open>>);

/// An open session. Dropping it closes it and frees its place.
pub struct Listening {
    told: Receiver<&'static str>,
    user_id: i32,
    events: Events,
}

impl Listening {
    /// The next event; none when the server is stopping.
    pub async fn recv(&mut self) -> Option<&'static str> {
        self.told.recv().await
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.told.close();
        let mut open = self.events.open();
        let Some(sessions) = open.by_account.get_mut(&self.user_id) else {
            return;
        };
        sessions.retain(|session| !session.is_closed());
        if sessions.is_empty() {
            open.by_account.remove(&self.user_id);
        }
    }
}

impl Events {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a session, unless the account has `most` already.
    pub fn listen(&self, user_id: i32, most: usize) -> Option<Listening> {
        let mut open = self.open();
        if open.by_account.get(&user_id).map_or(0, Vec::len) >= most {
            return None;
        }
        let (tell, told) = channel(WAITING);
        if !open.is_over {
            open.by_account.entry(user_id).or_default().push(tell);
        }
        drop(open);
        Some(Listening {
            told,
            user_id,
            events: self.clone(),
        })
    }

    /// Ends every session, also those opened from now on: the server is stopping, and would wait
    /// for readers that never go. The apps connect again.
    pub fn close(&self) {
        let mut open = self.open();
        open.is_over = true;
        open.by_account.clear();
    }

    /// Tells every session of an account. One that is too far behind misses it: a request never
    /// waits for a reader.
    pub fn publish(&self, user_id: i32, event: &'static str) {
        for session in self.open().by_account.get(&user_id).into_iter().flatten() {
            if let Err(TrySendError::Full(_)) = session.try_send(event) {
                tracing::info!(
                    "the event {event} is dropped: a session of its account lags behind"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Events, WAITING};

    #[tokio::test]
    async fn an_event_reaches_every_session_of_its_account_only() {
        let events = Events::default();
        let listen = |user| events.listen(user, 2).expect("a session");
        let (mut phone, mut desktop, mut stranger) = (listen(1), listen(1), listen(2));
        events.publish(1, "library_changed");
        events.publish(2, "settings_changed");
        assert_eq!(phone.recv().await, Some("library_changed"));
        assert_eq!(desktop.recv().await, Some("library_changed"));
        assert_eq!(stranger.recv().await, Some("settings_changed"));
    }

    #[test]
    fn a_dropped_session_leaves_nothing_behind() {
        let events = Events::default();
        let first = events.listen(1, 2).expect("a session");
        let second = events.listen(1, 2).expect("a session");
        assert!(events.listen(1, 2).is_none());
        drop(first);
        assert_eq!(events.open().by_account[&1].len(), 1);
        drop(second);
        assert!(events.open().by_account.is_empty());
    }

    #[tokio::test]
    async fn a_session_that_lags_behind_misses_the_newest() {
        let events = Events::default();
        let mut slow = events.listen(1, 1).expect("a session");
        for _ in 0..=WAITING {
            events.publish(1, "library_changed");
        }
        for _ in 0..WAITING {
            assert_eq!(slow.recv().await, Some("library_changed"));
        }
        events.publish(1, "settings_changed");
        assert_eq!(slow.recv().await, Some("settings_changed"));
    }

    #[tokio::test]
    async fn closing_ends_the_sessions_open_and_those_to_come() {
        let events = Events::default();
        let mut before = events.listen(1, 1).expect("a session");
        events.close();
        let mut after = events.listen(1, 1).expect("a session");
        assert_eq!((before.recv().await, after.recv().await), (None, None));
    }
}
