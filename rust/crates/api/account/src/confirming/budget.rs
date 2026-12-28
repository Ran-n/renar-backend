/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.251088
+ Revised: 	2026/12/28 07:24:32.812061
*/

//! How many codes an account may have mailed, and an address may get.
//!
//! Every way to ask for one draws on the same budgets: each is an e-mail to an address the caller
//! chose, and a fresh set of guesses. Those of a few minutes and a day are counted in memory when
//! somebody asks, also when nothing is mailed in the end. The codes of a day are in the database, so
//! they are counted there too when one is mailed: a restart forgets none, and an address has one
//! count whichever accounts ask.
//!
//! Anybody can ask for a code to an address that isn't theirs. So a part of what an address gets is kept
//! for whoever signs up with it or has it: moves to it can't use that up, and nor can one account.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::{ApiError, App};
use renar_model_auth::email_hash;
use renar_platform_database::{MailLimits, Mailing, Work};

use super::{Purpose, Recipient};

const DAY: TimeDelta = TimeDelta::days(1);
/// The most codes of one account in a day. Confirming an address takes one and changing it two.
const MOST_A_DAY: usize = 10;
/// So many of an account within so long.
const LIMITS: [(usize, TimeDelta); 2] = [(3, TimeDelta::minutes(5)), (MOST_A_DAY, DAY)];
/// The most codes to one address in a day, whoever asks for them and whatever for.
const MOST_TO_ADDRESS: i64 = 8;
/// Of those, the most that one account asks for before it has proven that the address is its owner's.
const MOST_UNPROVEN: i64 = 3;
/// Of those, the most for accounts with another address that want to move to it, all together. The
/// others stay for the account that has the address and for a sign-up with it.
const MOST_OF_MOVES: i64 = 3;
/// More codes than this in a day, of the whole site, are worth a look: the mail service's free plan
/// sends 300 e-mails a day.
const MANY_IN_ALL: i64 = 200;
const REFUSED: &str = "Too many resend requests. Please wait before trying again.";

type Times = VecDeque<DateTime<Utc>>;

/// Whole seconds until a moment is `window` old, and one more.
fn wait_s(moment: DateTime<Utc>, window: TimeDelta, now: DateTime<Utc>) -> i64 {
    (moment + window - now).num_seconds() + 1
}

/// The seconds an account with these codes has to wait, if it does.
fn wait_of(times: &Times, now: DateTime<Utc>) -> Option<i64> {
    let waits = LIMITS.iter().filter_map(|(most, window)| {
        let first = times.iter().rev().nth(most - 1)?;
        (*first >= now - *window).then(|| wait_s(*first, *window, now))
    });
    waits.max()
}

#[derive(Default)]
struct State {
    /// When each account asked for its codes of the last day, the oldest first.
    asked: HashMap<i32, Times>,
    /// When those of no use any more were forgotten.
    swept_at: DateTime<Utc>,
    /// When the log was told of very many codes.
    warned_at: DateTime<Utc>,
}

/// The codes asked for lately.
#[derive(Default)]
struct Mailed(Mutex<State>);

impl Mailed {
    /// Whether an account has had as many as it may, counting none.
    fn is_spent(&self, user_id: i32, now: DateTime<Utc>) -> bool {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let times = state.asked.get(&user_id);
        times.is_some_and(|times| wait_of(times, now).is_some())
    }

    /// Counts one, or gives the seconds to wait.
    fn reserve(&self, user_id: i32, now: DateTime<Utc>) -> Result<(), i64> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if now - state.swept_at > LIMITS[0].1 {
            state.swept_at = now;
            let is_recent = |time: &DateTime<Utc>| *time >= now - DAY;
            let asked = &mut state.asked;
            asked.retain(|_, times| times.back().is_some_and(is_recent));
        }
        let times = state.asked.entry(user_id).or_default();
        if let Some(wait) = wait_of(times, now) {
            return Err(wait);
        }
        times.push_back(now);
        if times.len() > MOST_A_DAY {
            times.pop_front();
        }
        drop(state);
        Ok(())
    }

    /// Whether the log wasn't told of very many codes for a day.
    fn may_warn(&self, now: DateTime<Utc>) -> bool {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now - state.warned_at > DAY
    }

    fn note_warned(&self, now: DateTime<Utc>) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.warned_at = now;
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

/// Refuses a code that would be one too many of a day, for its account or for the address it goes
/// to. Call it in the transaction that stores the code; [`super::mail_code`] does.
///
/// # Errors
///
/// The refusal, or the database's failure.
pub async fn check_day(
    app: &App,
    work: &mut Work,
    (to, purpose): (&Recipient, Purpose),
) -> Result<(), ApiError> {
    if !app.settings.abuse_guard_enabled {
        return Ok(());
    }
    let now = Utc::now();
    let address_hash = email_hash(&to.address);
    let mailing = Mailing {
        user_id: to.user_id,
        address_hash: &address_hash,
        purpose: purpose.name(),
    };
    let or_all = |is_limited, most| if is_limited { most } else { MOST_TO_ADDRESS };
    let limits = MailLimits {
        since: now - DAY,
        of_account: i64::try_from(MOST_A_DAY).unwrap_or(i64::MAX),
        to_address: MOST_TO_ADDRESS,
        to_address_of_account: or_all(!to.is_proven, MOST_UNPROVEN),
        to_address_for_purpose: or_all(purpose == Purpose::ChangeConfirm, MOST_OF_MOVES),
    };
    if let Some(first) = work.mail_spent_since(mailing, limits).await? {
        let id = to.user_id;
        tracing::warn!("a code of account {id} isn't mailed: too many in a day");
        return Err(ApiError::Throttled(REFUSED, wait_s(first, DAY, now)));
    }
    Ok(())
}

/// Tells the log once a day when the whole site mails very many codes. Call it once one is stored.
///
/// # Errors
///
/// When the database fails.
pub(super) async fn note_many(app: &App, work: &mut Work) -> Result<(), ApiError> {
    let (now, mailed) = (Utc::now(), app.memory::<Mailed>());
    if mailed.may_warn(now) && work.mailed_more_than(MANY_IN_ALL, now - DAY).await? {
        mailed.note_warned(now);
        tracing::warn!("over {MANY_IN_ALL} confirmation codes were mailed in a day");
    }
    Ok(())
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

    #[test]
    fn an_eleventh_code_waits_until_the_first_is_a_day_old() {
        let (mailed, start) = (Mailed::default(), Utc::now());
        for hour in 0..10 {
            let now = start + TimeDelta::hours(hour);
            assert_eq!(mailed.reserve(1, now), Ok(()), "{hour}");
        }
        let hour = 60 * 60;
        let eleventh = mailed.reserve(1, start + TimeDelta::hours(10));
        assert_eq!(eleventh, Err(14 * hour + 1));
        let next_day = start + DAY + TimeDelta::seconds(1);
        assert_eq!(mailed.reserve(1, next_day), Ok(()));
        assert!(mailed.is_spent(1, next_day), "the second is no day old");
    }
}
