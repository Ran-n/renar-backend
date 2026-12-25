/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.629164
+ Revised: 	2026/12/25 22:37:53.049022
*/

//! Who waits for an export. One is made at a time, those of premium accounts first and otherwise
//! in the order they were asked for.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use renar_api_shared::{ApiError, App};
use renar_platform_database::Failure;

use super::{build, delete_export};

const FAILED: &str = "Export failed due to an internal error. Please try again or contact support.";

/// How an export under way stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    /// It waits for its turn.
    Waiting,
    /// It is being made.
    Building,
}

#[derive(Debug, Default)]
struct State {
    /// Those whose request is being answered: not waiting yet, but nobody else may ask for them.
    asking: HashSet<i32>,
    live: HashMap<i32, Live>,
    /// By turn: premium before the others, then by number.
    waiting: BTreeSet<(Turn, u64, i32)>,
    next: u64,
    is_working: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    Premium,
    Free,
}

/// The exports under way.
#[derive(Debug, Default)]
pub struct Exports(Mutex<State>);

/// The one request for someone's export that is being answered, until it is dropped.
#[derive(Debug)]
pub struct Asking<'a> {
    exports: &'a Exports,
    user: i32,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.exports.state().asking.remove(&self.user);
    }
}

impl Exports {
    /// Has nobody else ask for someone's export meanwhile. None when it is under way already, or
    /// another request for it is being answered.
    pub fn ask(&self, user: i32) -> Option<Asking<'_>> {
        let mut state = self.state();
        let is_free = !state.live.contains_key(&user) && state.asking.insert(user);
        // Made only when it holds: dropping one lets the next request in.
        is_free.then(|| Asking {
            exports: self,
            user,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How someone's export stands, if one is under way.
    #[must_use]
    pub fn live(&self, user: i32) -> Option<Live> {
        self.state().live.get(&user).copied()
    }

    /// Has someone wait, unless they do. Whether a worker has to be started.
    fn add(&self, user: i32, turn: Turn) -> bool {
        let mut state = self.state();
        if !state.waiting.iter().any(|(_, _, waiting)| *waiting == user) {
            let number = state.next;
            state.next += 1;
            state.waiting.insert((turn, number, user));
            state.live.insert(user, Live::Waiting);
        }
        !std::mem::replace(&mut state.is_working, true)
    }

    /// Whose turn it is. With nobody left the worker is done.
    fn next(&self) -> Option<i32> {
        let mut state = self.state();
        let next = state.waiting.pop_first().map(|(_, _, user)| user);
        match next {
            Some(user) => drop(state.live.insert(user, Live::Building)),
            None => state.is_working = false,
        }
        next
    }

    fn done(&self, user: i32) {
        let mut state = self.state();
        if state.live.get(&user) == Some(&Live::Building) {
            state.live.remove(&user);
        }
    }
}

/// Has someone wait for their export.
pub fn add(app: &App, (user, is_premium): (i32, bool)) {
    let turn = if is_premium {
        Turn::Premium
    } else {
        Turn::Free
    };
    if app.memory::<Exports>().add(user, turn) {
        app.later(work_off(app.clone()));
    }
}

async fn work_off(app: App) {
    let exports = app.memory::<Exports>();
    while let Some(user) = exports.next() {
        make(&app, user).await;
        exports.done(user);
    }
}

/// Makes one, whatever comes of it: a failure, even a panic, must not keep the others from theirs.
async fn make(app: &App, user: i32) {
    let of_its_own = app.clone();
    let made = tokio::spawn(async move { build::build(&of_its_own, user).await }).await;
    let made = made.unwrap_or_else(|_| Err(ApiError::Crash("it panicked".to_owned())));
    let Err(error) = made else {
        return;
    };
    tracing::error!("export failed for user_id={user}: {error:?}");
    // An earlier one may still be there: a failed export has no file.
    delete_export(app, user).await;
    if let Err(failure) = finish(app, (user, Some(FAILED))).await {
        tracing::error!("could not record the failed export of user_id={user}: {failure}");
    }
}

/// Writes down that an export ended. False when nobody waits for it any more.
pub async fn finish(app: &App, (user, error): (i32, Option<&str>)) -> Result<bool, Failure> {
    let mut work = app.database.begin().await?;
    let is_waited_for = work.finish_export_job(user, error).await?;
    work.commit().await?;
    Ok(is_waited_for)
}

#[cfg(test)]
mod tests {
    use super::{Exports, Live, Turn};

    #[test]
    fn one_request_at_a_time_asks_for_an_export() {
        let exports = Exports::default();
        let first = exports.ask(1).expect("nobody else asks");
        assert!(exports.ask(1).is_none(), "the first isn't answered yet");
        assert!(exports.ask(2).is_some(), "another's");
        drop(first);
        let again = exports.ask(1).expect("the first gave up");
        exports.add(1, Turn::Free);
        drop(again);
        assert!(exports.ask(1).is_none(), "it waits");
    }

    #[test]
    fn premium_goes_first_and_the_rest_in_order() {
        let exports = Exports::default();
        assert!(exports.add(1, Turn::Free), "the first one needs a worker");
        for (user, turn) in [(2, Turn::Free), (3, Turn::Premium), (4, Turn::Premium)] {
            assert!(!exports.add(user, turn));
        }
        assert!(!exports.add(1, Turn::Premium), "asked twice, made once");
        assert_eq!(exports.live(3), Some(Live::Waiting));
        let order: Vec<i32> = std::iter::from_fn(|| exports.next()).collect();
        assert_eq!(order, [3, 4, 1, 2]);
        assert_eq!(exports.live(3), Some(Live::Building));
        exports.done(3);
        assert_eq!(exports.live(3), None);
        assert!(exports.add(5, Turn::Free), "the worker had ended");
    }
}
