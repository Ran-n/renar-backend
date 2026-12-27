/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.251088
+ Revised: 	2026/12/27 23:59:15.534064
*/

//! How many codes an account may have mailed.
//!
//! Every way to ask for one draws on the same budget: each is an e-mail to an address the caller
//! chose, and a fresh set of guesses.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::{ApiError, App};

const WINDOW: TimeDelta = TimeDelta::minutes(5);
const MOST: usize = 3;
const REFUSED: &str = "Too many resend requests. Please wait before trying again.";

/// The codes mailed lately, by account.
#[derive(Default)]
struct Mailed(Mutex<HashMap<i32, VecDeque<DateTime<Utc>>>>);

impl Mailed {
    /// Whether an account has had as many as it may, counting none.
    fn is_spent(&self, user_id: i32, now: DateTime<Utc>) -> bool {
        let mailed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let lately =
            |times: &VecDeque<_>| times.iter().filter(|time| **time >= now - WINDOW).count();
        mailed
            .get(&user_id)
            .is_some_and(|times| lately(times) >= MOST)
    }

    /// Counts one, or gives the seconds to wait.
    fn reserve(&self, user_id: i32, now: DateTime<Utc>) -> Result<(), i64> {
        let mut mailed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        mailed.retain(|_, times| {
            times.retain(|time| *time >= now - WINDOW);
            !times.is_empty()
        });
        let times = mailed.entry(user_id).or_default();
        match times.front() {
            Some(first) if times.len() >= MOST => Err((*first + WINDOW - now).num_seconds() + 1),
            _ => {
                times.push_back(now);
                Ok(())
            }
        }
    }
}

/// Whether [`claim_send_slot`] would refuse an account now, so that no code need be made for it.
pub(super) fn is_spent(app: &App, user_id: i32) -> bool {
    app.settings.abuse_guard_enabled && app.memory::<Mailed>().is_spent(user_id, Utc::now())
}

/// Counts one code against an account's budget. With the guard off nothing is counted.
///
/// # Errors
///
/// When the budget is spent.
pub fn claim_send_slot(app: &App, user_id: i32) -> Result<(), ApiError> {
    if !app.settings.abuse_guard_enabled {
        return Ok(());
    }
    let reserved = app.memory::<Mailed>().reserve(user_id, Utc::now());
    reserved.map_err(|wait| ApiError::Throttled(REFUSED, wait))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fourth_code_waits_until_the_first_is_five_minutes_old() {
        let (mailed, start) = (Mailed::default(), Utc::now());
        for second in 0..3 {
            assert_eq!(
                mailed.reserve(1, start + TimeDelta::seconds(second)),
                Ok(())
            );
        }
        assert_eq!(mailed.reserve(1, start + TimeDelta::seconds(10)), Err(291));
        assert!(mailed.is_spent(1, start + TimeDelta::seconds(10)));
        assert!(!mailed.is_spent(1, start + TimeDelta::seconds(301)) && !mailed.is_spent(2, start));
        assert_eq!(
            mailed.reserve(2, start),
            Ok(()),
            "another account has its own"
        );
        assert_eq!(mailed.reserve(1, start + TimeDelta::seconds(301)), Ok(()));
    }
}
